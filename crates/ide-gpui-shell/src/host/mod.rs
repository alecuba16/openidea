//! In-process host bootstrap: the GPUI shell owns the [`ide_host::Host`] runtime.
//!
//! D1 (ADR-001): no IPC, ops are called in-process. D1 caveat: the host needs a
//! multi-thread tokio runtime; this module spawns one on a dedicated thread and
//! keeps its `Handle`, so the render thread never enters blocking code. The
//! async methods below run their body on the host's runtime (via
//! `Host::blocking`) and may be awaited from any async context, including GPUI's.

use crate::tree::ProjectSnapshot;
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

// The project opened in the window, as the tree and title bar first need
// it. Moved to tree/mod.rs (step 6); open_project returns it from there
// until this module's deletion (step 7).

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
        // The reference asks on the splash (project-trust/index.tsx:162) and
        // `project_trust_set` -> `refresh_project_trust` flips
        // `lsp.set_execution_allowed` (trust.rs:349/365); without it
        // `language_servers()` is empty (ide-lsp lib.rs:907) and no server can
        // start, so diagnostics/completion/hover stay honest-empty forever.
        // The spike has no prompt: the project it was pointed at is trusted as
        // a one-project decision, never a folder-wide one.
        if !project.is_trusted() {
            // Async op (refresh_project_trust awaits), so it is awaited here,
            // not wrapped in the sync blocking closure.
            ide_host::ops::project::project_trust_set(&host, project.root.clone(), true, false).await?;
        }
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

    /// Wraps a host built elsewhere (the main-thread leaked runtime the
    /// platform boot uses, openidea_gpui.rs:73-139): no own thread, no
    /// shutdown — the boot leaks the runtime by design, `drop` is a no-op.
    /// [`HostHandle::open_project`]/[`HostHandle::list_dir`]/`subscribe` still
    /// work: the ops hop through `Host::blocking` on the entered runtime.
    /// Transitional, for the Phase-2 sweep: feature constructors keep taking
    /// `Arc<HostHandle>` until their file's own item swaps them to `ipc::host`.
    /// Tests keep [`HostHandle::new`]: only tests need the Notify teardown
    /// (VERIFY-2, host-sweep-plan §1.8).
    pub fn adopt(host: Arc<Host>) -> Self {
        Self {
            events: broadcast::channel(EVENT_CAPACITY).0,
            runtime: host.runtime.clone(),
            host,
            stop: Arc::new(Notify::new()),
            thread: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HostHandle, MAIN_WINDOW};
    use ide_core::IdeEvent;
    use ide_core::event::ServerStatus;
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

    /// The reference starts servers lazily on doc open (ide-lsp lib.rs:3),
    /// but only when the project is trusted (`language_servers()` gates on
    /// execution_allowed, ide-lsp lib.rs:907; set by refresh_project_trust,
    /// trust.rs:365). The spike auto-trusts in open_project, so opening a
    /// .rs doc must reach a running rust-analyzer (or at least emit its
    /// LanguageServer event) on the same broadcast the UI subscribes to.
    #[test]
    fn opening_a_rust_doc_in_a_trusted_project_starts_a_language_server() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("rustproj");
        std::fs::create_dir_all(&root).unwrap();
        // A Cargo.toml so rust-analyzer's root marker matches (rust.toml
        // root-markers, ide-lsp launch::marked_root).
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2021\"\n")
            .unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src").join("main.rs"), "fn main() { let x: u32 = \"oops\"; }\n").unwrap();

        let host = HostHandle::new(base.path()).unwrap();
        let mut events = host.subscribe();
        let snapshot = host.runtime().block_on(host.open_project(root.clone())).unwrap();
        // The trust wiring is what this test pins: open_project trusts the
        // project itself (the splash prompt's `project_trust_set`).
        assert!(snapshot.trusted, "open_project must trust the project so LSP can run");

        let doc = host
            .runtime()
            .block_on(ide_host::ops::doc::doc_open(host.host(), MAIN_WINDOW, snapshot.root.join("src").join("main.rs")))
            .expect("doc_open");
        assert_eq!(doc.language.as_str(), "rust");

        // Doc open attaches the doc and lazily starts the servers it needs;
        // wait for the first LanguageServer event (or Diagnostics, whichever
        // lands first) on the broadcast. rust-analyzer is slow to boot, so
        // the wait is generous but bounded.
        let saw_server = host.runtime().block_on(async {
            let deadline = tokio::time::Instant::now() + Duration::from_secs(45);
            loop {
                let Ok(Ok(event)) = tokio::time::timeout_at(deadline, events.recv()).await else { break false };
                match event {
                    // Only the server's own event proves the spawn; native
                    // diagnostics could arrive from non-LSP providers.
                    IdeEvent::LanguageServer { name, status, .. } => {
                        // "starting" already proves the spawn decision was made.
                        if name.contains("rust-analyzer")
                            && matches!(status, ServerStatus::Starting | ServerStatus::Ready | ServerStatus::Busy)
                        {
                            break true;
                        }
                    }
                    _ => continue,
                }
            }
        });
        assert!(saw_server, "no rust-analyzer startup event within 45s");

        host.shutdown();
    }
}
