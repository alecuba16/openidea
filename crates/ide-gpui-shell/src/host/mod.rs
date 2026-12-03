//! In-process host bootstrap: the GPUI shell owns the [`ide_host::Host`] runtime.
//!
//! D1 (ADR-001): no IPC, ops are called in-process. D1 caveat: the host needs a
//! multi-thread tokio runtime; this module spawns one on a dedicated thread and
//! keeps its `Handle`, so the render thread never enters blocking code. The
//! async methods below run their body on the host's runtime (via
//! `Host::blocking`) and may be awaited from any async context, including GPUI's.

use ide_core::{EventSink, IdeError, IdeEvent, IdeResult, SharedSink};
use ide_host::{Host, HostConfig};
use ide_language::LanguageRegistry;
use ide_vfs::FileEntry;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{Notify, broadcast};

/// The single window label of the spike shell.
pub const MAIN_WINDOW: &str = "main";

/// Broadcast capacity: large enough that a busy indexing burst does not lag a
/// subscribed UI entity, small enough not to buffer unbounded diagnostics.
const EVENT_CAPACITY: usize = 1024;

/// Forwards every `IdeEvent` of every window to broadcast subscribers, the
/// in-process counterpart of the Tauri event bridge (`src-tauri/src/events.rs`).
struct BroadcastSink {
    tx: broadcast::Sender<IdeEvent>,
}

impl EventSink for BroadcastSink {
    fn emit(&self, event: IdeEvent) {
        // A lagged or dropped subscriber must not affect the host's workers.
        let _ = self.tx.send(event);
    }
}

/// The project opened in the window, as the tree and title bar first need it.
#[derive(Clone, Debug)]
pub struct ProjectSnapshot {
    pub name: String,
    pub root: PathBuf,
    pub trusted: bool,
}

/// An `ide_host::Host` on a runtime this handle owns.
///
/// [`HostHandle::open_project`] and [`HostHandle::list_dir`] are async and must
/// not be made blocking wrappers on the render thread (ADR-001 D1): they hop to
/// the host's runtime and disk work runs on its blocking pool. [`HostHandle::subscribe`]
/// and the accessors are synchronous and cheap.
pub struct HostHandle {
    host: Arc<Host>,
    events: broadcast::Sender<IdeEvent>,
    runtime: tokio::runtime::Handle,
    /// Stops the runtime thread; the thread then shuts the host down and drops the runtime.
    stop: Arc<Notify>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl HostHandle {
    /// Builds the host under `base` (`config/`, `data/`), on a multi-thread runtime
    /// spawned on its own thread. Mirrors `ide-host/src/bin/server.rs` minimally:
    /// built-in language definitions under `config/languages`, no remote plugins,
    /// no MCP stdio link, no login-shell environment inheritance, no project
    /// environment; those are not needed to open a project headless.
    pub fn new(base: &Path) -> IdeResult<Self> {
        let base = base.to_path_buf();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<IdeResult<(Arc<Host>, broadcast::Sender<IdeEvent>)>>();
        let stop = Arc::new(Notify::new());
        let thread_stop = stop.clone();
        let thread = std::thread::Builder::new()
            .name("ide-host-runtime".into())
            .spawn(move || {
                let worker_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(2, 8);
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(worker_threads)
                    .max_blocking_threads(32)
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                runtime.block_on(async move {
                    let result = (|| -> IdeResult<(Arc<Host>, broadcast::Sender<IdeEvent>)> {
                        let (config_dir, data_dir) = (base.join("config"), base.join("data"));
                        for dir in [&config_dir, &data_dir] {
                            std::fs::create_dir_all(dir)
                                .map_err(|e| IdeError::internal(format!("cannot create {}: {e}", dir.display())))?;
                        }
                        let languages = Arc::new(LanguageRegistry::load(Some(&config_dir.join("languages")))?);
                        let events = broadcast::channel(EVENT_CAPACITY).0;
                        let sink_events = events.clone();
                        let sink_for: Box<dyn Fn(&str) -> SharedSink + Send + Sync> =
                            Box::new(move |_| Arc::new(BroadcastSink { tx: sink_events.clone() }));
                        let host = Arc::new(Host::new(HostConfig {
                            config_dir,
                            local_data_dir: data_dir.clone(),
                            data_dir,
                            languages,
                            syntax: Arc::default(),
                            sink_for,
                            owner: |w| w,
                            runtime: tokio::runtime::Handle::current(),
                            project_environment: false,
                        }));
                        Ok((host, events))
                    })();
                    match result {
                        Ok((host, events)) => {
                            let _ = done_tx.send(Ok((host.clone(), events)));
                            thread_stop.notified().await;
                            host.shutdown().await;
                        }
                        Err(e) => {
                            let _ = done_tx.send(Err(e));
                        }
                    }
                });
            })
            .map_err(|e| IdeError::internal(format!("cannot spawn host runtime thread: {e}")))?;
        let (host, events) =
            done_rx.recv().map_err(|_| IdeError::internal("host runtime thread exited before construction"))??;
        let runtime = host.runtime.clone();
        Ok(Self { host, events, runtime, stop, thread: Some(thread) })
    }

    pub fn host(&self) -> &Arc<Host> {
        &self.host
    }

    pub fn runtime(&self) -> &tokio::runtime::Handle {
        &self.runtime
    }

    /// Every `IdeEvent` of every window, broadcast-style. Subscribe before
    /// `open_project` to also see the events the open itself emits.
    pub fn subscribe(&self) -> broadcast::Receiver<IdeEvent> {
        self.events.subscribe()
    }

    /// Opens `path` in [`MAIN_WINDOW`], the same path the ops take
    /// (`ops::project::open` -> `host.open_project` on the blocking pool).
    /// Async: awaits are safe from the render thread, the disk walk is not on it.
    pub async fn open_project(&self, path: PathBuf) -> IdeResult<ProjectSnapshot> {
        let host = self.host.clone();
        let opener = host.clone();
        let project = host.blocking(move || opener.open_project(MAIN_WINDOW, &path)).await?;
        Ok(ProjectSnapshot {
            name: project
                .root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| project.root.to_string_lossy().into_owned()),
            root: project.root.clone(),
            trusted: project.is_trusted(),
        })
    }

    /// Lists `path` for the project tree, mirroring the `fs_read_dir` op:
    /// the project's exclude globs, off-thread via `Host::blocking`.
    /// Async for the same reason as [`HostHandle::open_project`].
    pub async fn list_dir(&self, path: PathBuf) -> IdeResult<Vec<FileEntry>> {
        let host = self.host.clone();
        let lister = host.clone();
        host.blocking(move || {
            let globs = lister.project(MAIN_WINDOW).map(|p| p.exclude_globs()).unwrap_or_default();
            ide_vfs::read_dir(&path, &globs)
        })
        .await
    }

    /// Stops the runtime thread: shuts the host down and joins. Consumes the
    /// handle; the broadcast sender dies with it.
    pub fn shutdown(mut self) {
        if let Some(thread) = self.thread.take() {
            self.stop.notify_waiters();
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HostHandle, MAIN_WINDOW};
    use std::time::Duration;

    #[test]
    fn headless_host_opens_a_project_lists_it_and_forwards_events() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("a.rs"), "fn main() {}").unwrap();
        std::fs::write(root.join("sub").join("b.txt"), "hi").unwrap();

        let host = HostHandle::new(base.path()).unwrap();
        // Subscribe first: open_project emits its own events (IndexState, roots, VCS).
        let mut events = host.subscribe();

        let snapshot = host.runtime().block_on(host.open_project(root.clone())).unwrap();
        assert_eq!(snapshot.name, "project");
        assert_eq!(snapshot.root, dunce::canonicalize(&root).unwrap());
        assert_eq!(snapshot.trusted, host.host().project(MAIN_WINDOW).unwrap().is_trusted());

        let entries = host.runtime().block_on(host.list_dir(snapshot.root.clone())).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"a.rs"), "got {names:?}");
        assert!(names.contains(&"sub"), "got {names:?}");

        // There is no dedicated ProjectOpened IdeEvent variant; the open is
        // observable through the events it does emit, so assert the forwarder
        // delivers at least one of them.
        let first = host
            .runtime()
            .block_on(async { tokio::time::timeout(Duration::from_secs(10), events.recv()).await })
            .expect("no event within 10s")
            .expect("event channel closed");
        assert!(host.host().project(MAIN_WINDOW).is_ok(), "event was {first:?}");

        host.shutdown();
    }
}
