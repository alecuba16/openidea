//! The web feature (`src/features/web`): the built-in server's `/api/file`
//! endpoint, its untrusted-origin confirmation flow (`fileApiConfirm.ts` +
//! `FileApiConfirmDialog.tsx`), the installed-browser list (`browsers.ts`)
//! and `web_open` (`web.openInBrowser`), plus `system_open_target`-checked
//! handoff to the OS default application (main.rs already routes that).
//!
//! Desktop parity notes: the TS app wires `BuiltInServer.apply` at startup
//! (src-tauri/built_in_server.rs) and the frontend answers the
//! `IdeEvent::FileApiConfirm` prompt with `web_file_api_confirm`. The GPUI
//! port keeps the same architecture: a coordinator holds the pending
//! confirmations, the host's `WebServer` asks it, and the shell's overlay
//! dialog answers through it. The port has one window today, so
//! `open_projects` reports the open project and the confirm dialog renders
//! there (multiple project windows would need window routing, a later
//! slice).

use ide_core::{IdeResult, SharedSink};
use ide_host::Host;
use ide_web::FileApiHandler;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::oneshot;

/// How long `/api/file` waits for a confirm before denying (built_in_server.rs CONFIRM_TIMEOUT).
const CONFIRM_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// A pending `/api/file` confirmation, what `IdeEvent::FileApiConfirm`
/// carries to the dialog (fileApiConfirm.ts's queued prompt).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileConfirmPrompt {
    pub id: u64,
    pub source: String,
    pub path: PathBuf,
    pub line: Option<u32>,
}

/// The coordinator the shell owns: pending confirmations by id, answered
/// by the overlay dialog (`BuiltInServer` in the TS desktop app).
#[derive(Clone, Default)]
pub struct FileApiConfirmations {
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<bool>>>>,
}

impl ShellFileApi {
    /// The registered open hook, set by [`start_file_api`].
    fn current_open() -> Option<OpenFileHook> {
        OPEN_FILE_HOOK.lock().clone()
    }
}

impl FileApiConfirmations {
    /// Resolves prompt `id` (`web_file_api_confirm`: true opens, false denies).
    pub fn answer(&self, id: u64, allowed: bool) {
        if let Some(tx) = self.pending.lock().remove(&id) {
            let _ = tx.send(allowed);
        }
    }

    fn insert(&self, id: u64) -> oneshot::Receiver<bool> {
        let (tx, rx) = oneshot::channel();
        self.pending.lock().insert(id, tx);
        rx
    }
}

/// What the shell's `/api/file` handler needs: the host (projects, index,
/// web server) and the sink plus the confirmation queue the dialog drains.
struct ShellFileApi {
    host: Arc<Host>,
    sink: SharedSink,
    confirms: FileApiConfirmations,
    next_id: AtomicU64,
}

impl FileApiHandler for ShellFileApi {
    fn open_projects(&self) -> Vec<PathBuf> {
        self.host.projects().into_iter().map(|p| p.root.clone()).collect()
    }

    fn files_named(&self, project_root: &Path, name: &str) -> Vec<PathBuf> {
        self.host
            .projects()
            .into_iter()
            .find(|p| p.root == project_root)
            .map(|p| p.index.files_named(name))
            .unwrap_or_default()
    }

    fn confirm_untrusted(
        &self,
        _project_root: PathBuf,
        source: String,
        file: PathBuf,
        line: Option<u32>,
    ) -> Pin<Box<dyn Future<Output = bool> + Send>> {
        // BuiltInServer's flow: id, prompt to the window, wait with a
        // timeout, deny (and clear the prompt) when it expires.
        let sink = self.sink.clone();
        let confirms = self.confirms.clone();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        Box::pin(async move {
            let rx = confirms.insert(id);
            sink.emit(ide_core::IdeEvent::FileApiConfirm { id, source, path: ide_core::IpcPath::from(file), line });
            match tokio::time::timeout(CONFIRM_TIMEOUT, rx).await {
                Ok(Ok(allowed)) => allowed,
                _ => {
                    confirms.pending.lock().remove(&id);
                    sink.emit(ide_core::IdeEvent::FileApiConfirmDone { id });
                    false
                }
            }
        })
    }

    fn open_file(
        &self,
        _project_root: PathBuf,
        file: PathBuf,
        line: Option<u32>,
        column: Option<u32>,
    ) -> IdeResult<()> {
        if let Some(on_open) = Self::current_open() {
            on_open(file, line, column);
        }
        Ok(())
    }
}

/// The bridge from the file API into the GPUI window thread: the shell
/// installs one hook when it starts the file API (`open_file_in_window`).
/// The TS app routes through `open_file_in_project_window`; GPUI's
/// single-window model crosses threads with a callback instead of a
/// window handle.
type OpenFileHook = Arc<dyn Fn(PathBuf, Option<u32>, Option<u32>) + Send + Sync>;
static OPEN_FILE_HOOK: Mutex<Option<OpenFileHook>> = Mutex::new(None);

/// Starts the built-in server's `/api/file` endpoint on `preferred_port`
/// (falling back to consecutive ports, as `BuiltInServer.apply` does) and
/// registers the confirm dialog's queue. `on_open` runs on a server thread:
/// it must hand the open to the window thread, not block.
pub fn start_file_api(
    host: &Arc<Host>,
    preferred_port: u16,
    sink: SharedSink,
    confirms: FileApiConfirmations,
    on_open: OpenFileHook,
) {
    *OPEN_FILE_HOOK.lock() = Some(on_open);
    let handler = Arc::new(ShellFileApi { host: host.clone(), sink, confirms, next_id: AtomicU64::new(0) });
    let runtime = host.runtime.clone();
    let host = host.clone();
    runtime.spawn(async move {
        if let Err(error) = host.web.start_file_api(preferred_port, handler).await {
            tracing::warn!(port = preferred_port, %error, "could not start built-in web server");
        }
    });
}

/// The browsers installed on this machine, in the fixed order of
/// `ide_web::installed` (browsers.ts `web_browsers`).
pub fn installed_browsers() -> Vec<ide_web::Browser> {
    ide_web::installed()
}

/// Opens `url` in `browser` (an id from [`installed_browsers`]), or the
/// default browser (`web_open`, the `web.openInBrowser` action).
pub fn open_in_browser(url: &str, browser: Option<&str>) -> IdeResult<()> {
    ide_web::open(url, browser)
}

/// The target the OS default application may open (commands/fs.rs
/// `system_open_target`): only a file inside an open project, resolved.
pub fn system_open_target(host: &Host, window: &str, path: PathBuf) -> IdeResult<PathBuf> {
    ide_host::ops::fs::system_open_target(host, window, path)
}

/// The menu group the Open In submenu shows: the built-in server's page
/// preview entry plus each installed browser (`web.openIn`, browsers.ts).
/// Each item's id matches `ide_web::Browser::id`, or `None` for the
/// default browser row.
pub fn browser_menu_rows(url: String) -> Vec<(Option<String>, String)> {
    let mut rows = Vec::new();
    // The built-in preview surface is a declared gap in the GPUI port
    // (web.togglePreview has no surface yet), so the "Built-in Preview"
    // row is only offered when a preview exists later. Browsers come
    // through now.
    for browser in installed_browsers() {
        let _ = &url;
        rows.push((Some(browser.id), browser.name));
    }
    rows.push((None, "Default Browser".into()));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answering_a_pending_confirm_unblocks_it() {
        let confirms = FileApiConfirmations::default();
        let rx = confirms.insert(7);
        confirms.answer(7, true);
        assert!(rx.blocking_recv().unwrap());
    }

    #[test]
    fn answering_twice_is_a_no_op() {
        let confirms = FileApiConfirmations::default();
        let rx = confirms.insert(1);
        drop(rx);
        confirms.answer(1, false);
        confirms.answer(1, true);
        assert!(confirms.pending.lock().is_empty());
    }

    #[test]
    fn browser_rows_cover_installed_and_default() {
        let rows = browser_menu_rows("http://localhost:8080".into());
        assert!(rows.iter().any(|(id, _)| id.is_none()));
        assert_eq!(rows.last().map(|(id, name)| (id.is_none(), name.clone())), Some((true, "Default Browser".into())));
    }
}
