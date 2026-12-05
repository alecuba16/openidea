//! The shared test host: one fixture every feature test imports instead of
//! each file rebuilding its own host + runtime thread (host-sweep-plan §1.8,
//! VERIFY-2).
//!
//! Test-only by design: unlike the boot path, which leaks its runtime
//! (DECISION-1, TS has no backend shutdown), a test must not leak one
//! runtime + host per case. [`TestHost`] therefore owns the runtime thread
//! and joins it in Drop.

use ide_core::{IdeError, IdeResult, NullSink};
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::project::{open_project, project_trust_set};
use ide_host::{Host, HostConfig};
use ide_language::LanguageRegistry;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Notify;

/// The host plus its thread plumbing, as [`TestHost::spawn_host_thread`] returns it.
type SpawnedHost = (Arc<Host>, tokio::runtime::Handle, Arc<Notify>, std::thread::JoinHandle<()>);

/// Host plus the pieces that keep it alive. Dropping stops the runtime
/// thread and joins it, so a leaked runtime never accumulates across a
/// suite (VERIFY-2).
pub struct TestHost {
    host: Arc<Host>,
    runtime: tokio::runtime::Handle,
    stop: Arc<Notify>,
    thread: Option<std::thread::JoinHandle<()>>,
    _base: Option<tempfile::TempDir>,
}

impl Drop for TestHost {
    fn drop(&mut self) {
        // BARRIER (bonehound hazard 3): notify_waiters releases the
        // thread's `stop.notified().await`; the thread then awaits
        // `host.shutdown().await` BEFORE parking, and join() waits for all
        // of it. shutdown().await runs ON the runtime, so fire-and-forget
        // `spawn_blocking` work (the PTY tests' term_kill) queued before
        // this moment is driven to completion by the still-live runtime
        // before block_on returns — the flush HostHandle::shutdown
        // provided. No PTY shell outlives the test.
        if let Some(thread) = self.thread.take() {
            self.stop.notify_waiters();
            let _ = thread.join();
        }
    }
}

impl TestHost {
    /// The live host.
    pub fn host(&self) -> &Arc<Host> {
        &self.host
    }

    /// The host's runtime handle.
    pub fn runtime(&self) -> &tokio::runtime::Handle {
        &self.runtime
    }

    /// Temp base, a `project/` dir with one `a.rs`, project opened + trusted.
    /// The returned path is the opened project root.
    pub fn with_temp_base() -> (Self, PathBuf) {
        let base = tempfile::tempdir().expect("temp base dir");
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).expect("project dir");
        std::fs::write(root.join("a.rs"), "fn main() {}").expect("sample file");
        let (host, runtime, stop, thread) = Self::opening(base.path(), &root).expect("host build");
        (Self { host, runtime, stop, thread: Some(thread), _base: Some(base) }, root)
    }

    /// A host over a caller-owned `root` (the caller built the project tree:
    /// find's fixtures, vcs's `temp_repo`). The base dir is leaked to
    /// outlive the host, matching the `open_host` helpers this replaces.
    pub fn adopting_base(root: &Path) -> Self {
        let base = tempfile::tempdir().expect("temp base dir");
        // The host's config/data dirs live under the base: a TempDir
        // dropping here would delete them mid-test.
        let base_path = base.path().to_path_buf();
        std::mem::forget(base);
        let (host, runtime, stop, thread) = Self::opening(&base_path, root).expect("host build");
        Self { host, runtime, stop, thread: Some(thread), _base: None }
    }

    /// Builds the host under `base` and opens `root` in the main window with
    /// the same auto-trust the shell's boot path applies (`open_boot_project`).
    fn opening(base: &Path, root: &Path) -> IdeResult<SpawnedHost> {
        let (host, runtime, stop, thread) = Self::spawn_host_thread(base)?;
        let opened = runtime.block_on(open_project(&host, WindowRegistry::MAIN, root.to_path_buf()))?;
        if !opened.trusted {
            runtime.block_on(project_trust_set(&host, opened.root.clone().into_path_buf(), true, false))?;
        }
        Ok((host, runtime, stop, thread))
    }

    /// `HostHandle::new`'s thread body minus the events half: a
    /// multi-thread runtime on a dedicated thread (2..8 workers,
    /// max_blocking_threads 32), the host built with a no-op sink (tests
    /// do not read events), then parked until the stop notify. The shutdown
    /// await happens inside `block_on` so the runtime drives
    /// fire-and-forget blocking work to completion before the thread ends.
    fn spawn_host_thread(base: &Path) -> IdeResult<SpawnedHost> {
        let base = base.to_path_buf();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<IdeResult<(Arc<Host>, tokio::runtime::Handle)>>();
        let stop = Arc::new(Notify::new());
        let thread_stop = stop.clone();
        let thread = std::thread::Builder::new()
            .name("test-host-runtime".into())
            .spawn(move || {
                let worker_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(2, 8);
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(worker_threads)
                    .max_blocking_threads(32)
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                let handle = runtime.handle().clone();
                runtime.block_on(async move {
                    let result = (|| -> IdeResult<Arc<Host>> {
                        let (config_dir, data_dir) = (base.join("config"), base.join("data"));
                        for dir in [&config_dir, &data_dir] {
                            std::fs::create_dir_all(dir)
                                .map_err(|e| IdeError::internal(format!("cannot create {}: {e}", dir.display())))?;
                        }
                        let languages = Arc::new(LanguageRegistry::load(Some(&config_dir.join("languages")))?);
                        let sink_for: Box<dyn Fn(&str) -> ide_core::SharedSink + Send + Sync> =
                            Box::new(|_| Arc::new(NullSink));
                        Ok(Arc::new(Host::new(HostConfig {
                            config_dir,
                            local_data_dir: data_dir.clone(),
                            data_dir,
                            languages,
                            syntax: Arc::default(),
                            sink_for,
                            owner: |w| w,
                            runtime: tokio::runtime::Handle::current(),
                            project_environment: false,
                        })))
                    })();
                    match result {
                        Ok(host) => {
                            let _ = done_tx.send(Ok((host.clone(), handle)));
                            thread_stop.notified().await;
                            host.shutdown().await;
                        }
                        Err(e) => {
                            let _ = done_tx.send(Err(e));
                        }
                    }
                });
            })
            .map_err(|e| IdeError::internal(format!("cannot spawn test host thread: {e}")))?;
        let (host, runtime) =
            done_rx.recv().map_err(|_| IdeError::internal("test host thread exited before construction"))??;
        Ok((host, runtime, stop, thread))
    }
}

impl std::ops::Deref for TestHost {
    type Target = Arc<Host>;

    fn deref(&self) -> &Arc<Host> {
        self.host()
    }
}
