//! The shared test host: one fixture every feature test imports instead of
//! each file rebuilding its own `HostHandle::new` + `open_project` pair
//! (host-sweep-plan §1.8, VERIFY-2).
//!
//! Test-only by design: unlike the boot path, which leaks its runtime
//! (DECISION-1, TS has no backend shutdown), a test must not leak one
//! runtime + host per test case. [`TestHost`] therefore keeps the
//! `HostHandle::new` Notify teardown and every test drops it at its end.
//!
//! `TestHost::with_temp_base()` mirrors `editor/mod.rs`'s `test_host()`:
//! temp base under the system tempdir, a project dir with one `a.rs` file,
//! host built on its own runtime thread, project opened + trusted in
//! `MAIN_WINDOW`. `TestHost::adopting_base()` covers the find/vcs/terminal
//! shape where the caller owns the project tree (and the base dir stays
//! alive by leak, matching those tests' `std::mem::forget(base)` today).

use crate::host::{HostHandle, MAIN_WINDOW};
use ide_core::IdeResult;
use ide_host::ops::project::{open_project, project_trust_set};
use std::path::{Path, PathBuf};

/// The host plus the base dir keeping it alive: dropping the [`TestHost`]
/// runs `HostHandle::shutdown`, so a leaked runtime never accumulates
/// across a suite (VERIFY-2).
pub struct TestHost {
    host: Option<HostHandle>,
    _base: Option<tempfile::TempDir>,
}

impl Drop for TestHost {
    fn drop(&mut self) {
        // `shutdown` consumes the handle; the Option is the Drop-friendly
        // take so every test tears down without an explicit call.
        if let Some(host) = self.host.take() {
            host.shutdown();
        }
    }
}

impl TestHost {
    /// The live handle. Only absent mid-`drop`, so tests never see None.
    pub fn handle(&self) -> &HostHandle {
        self.host.as_ref().expect("host alive")
    }
    /// Temp base, a `project/` dir with one `a.rs`, project opened + trusted.
    /// The returned path is the opened project root.
    pub fn with_temp_base() -> (Self, PathBuf) {
        let base = tempfile::tempdir().expect("temp base dir");
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).expect("project dir");
        std::fs::write(root.join("a.rs"), "fn main() {}").expect("sample file");
        let host = Self::opening(base.path(), &root).expect("host build");
        (Self { host: Some(host), _base: Some(base) }, root)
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
        let host = Self::opening(&base_path, root).expect("host build");
        Self { host: Some(host), _base: None }
    }

    /// Builds the host under `base` and opens `root` in `MAIN_WINDOW` with
    /// the auto-trust the shell's `HostHandle::open_project` applies
    /// (host/mod.rs:142-167, §1.3).
    fn opening(base: &Path, root: &Path) -> IdeResult<HostHandle> {
        let host = HostHandle::new(base)?;
        let opened = host.runtime().block_on(open_project(host.host(), MAIN_WINDOW, root.to_path_buf()))?;
        if !opened.trusted {
            host.runtime().block_on(project_trust_set(
                host.host(),
                opened.root.clone().into_path_buf(),
                true,
                false,
            ))?;
        }
        Ok(host)
    }
}

impl std::ops::Deref for TestHost {
    type Target = HostHandle;

    fn deref(&self) -> &HostHandle {
        self.handle()
    }
}
