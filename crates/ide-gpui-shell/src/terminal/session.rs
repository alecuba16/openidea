//! PTY session bridge: `term_spawn` on the host runtime, its output stream
//! drained into the pane's grid, `term_write`/`term_kill`/`term_resize`
//! wrappers that hop off the UI thread. The ops run in-process (ADR-001 D1).

use super::grid::Grid;
use gpui_kit::App;
use ide_core::TerminalId;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::term::{term_kill, term_resize, term_spawn, term_write};
use ide_terminal::TerminalOptions;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Pending PTY output the pane has not folded into its grid yet: the op's
/// Channel pushes here from the host runtime, the pane drains it in its
/// executor context (the find/mod.rs bridge pattern). The Notify wakes the
/// pane's drain task on the first push (no idle tick); `notify_one`'s
/// stored permit means a push racing the drain's take cannot be missed.
#[derive(Default)]
pub struct OutputQueue {
    chunks: Mutex<Vec<String>>,
    notify: tokio::sync::Notify,
}

impl OutputQueue {
    pub fn push(&self, chunk: String) {
        self.chunks.lock().unwrap().push(chunk);
        self.notify.notify_one();
    }

    /// Takes everything buffered, oldest first.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.chunks.lock().unwrap())
    }

    /// The drain task's wake signal: fires after the first push.
    pub async fn notified(&self) {
        self.notify.notified().await;
    }
}

/// What a spawn attempt produced: the session on success, or the host's error
/// verbatim so the pane can show it honestly.
pub type TerminalSpawnOutcome = Result<TerminalSession, String>;

/// A live PTY session handle owned by the pane: the host id, the grid its
/// output feeds, and the queue the output stream pushes into. The stream
/// subscription is held here: dropping the session stops delivery (GAP-1:
/// `term_kill` stays the real stop, same as the TS UI).
pub struct TerminalSession {
    pub id: TerminalId,
    pub pid: Option<u32>,
    pub title: String,
    pub cwd: PathBuf,
    pub grid: Grid,
    pub queue: Arc<OutputQueue>,
    pub _output: Option<ipc::StreamSubscription>,
}

/// Session lifecycle the pane reports: running, exited (PTY closed), or the
/// spawn failed with the host's message.
pub enum TerminalSessionState {
    Spawning,
    Running,
    Exited,
    Failed(String),
}

/// Spawns a PTY in the project `cwd` through `term_spawn`, on the host
/// runtime: the op is async and forks the shell, it must not run on the
/// render thread. The output stream forwards each UTF-8 chunk into `queue`;
/// `term_spawn` takes no request id (GAP-1), so a dropped subscription
/// stops delivery only and `term_kill` stays the real stop, same as the TS
/// UI. The find/mod.rs `spawn_search` shape: sync fn, JoinHandle out.
pub fn spawn_terminal(
    cx: &App,
    cwd: &Path,
    cols: u16,
    rows: u16,
    queue: Arc<OutputQueue>,
) -> tokio::task::JoinHandle<TerminalSpawnOutcome> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    // Own the path before the spawn: `cwd` is borrowed from the caller and
    // cannot be captured by the runtime's task.
    let cwd = cwd.to_path_buf();
    // The stream id is the delivery key, the ops channel is what the op
    // sends through.
    let stream = ipc::Stream::new(cx, ipc::next_request_id());
    let channel_queue = queue.clone();
    let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
        if let Some(chunk) = value.as_str() {
            channel_queue.push(chunk.to_string());
        }
    }));
    let options = TerminalOptions {
        cwd: ide_core::IpcPath(cwd.clone()),
        shell: None,
        args: Vec::new(),
        env: Default::default(),
        cols,
        rows,
        shell_integration: true,
    };
    let channel = stream.ops_channel::<String>();
    runtime.spawn(async move {
        let Ok(info) = term_spawn(&host, WindowRegistry::MAIN, options, channel).await else {
            return Err("term_spawn failed".to_string());
        };
        Ok(TerminalSession {
            id: info.id,
            pid: info.pid,
            title: info.title,
            cwd,
            grid: Grid::new(cols as usize, rows as usize),
            queue,
            _output: Some(subscription),
        })
    })
}

/// Writes `data` to the session's PTY. `term_write` is a sync host op; it runs
/// on the host runtime so PTY I/O never blocks the render thread.
pub fn write_terminal(host: &Arc<ide_host::Host>, runtime: &tokio::runtime::Handle, id: TerminalId, data: String) {
    let host = host.clone();
    runtime.spawn_blocking(move || term_write(&host, id, data));
}

/// Kills the session's PTY; the exited event then reports the close.
pub fn kill_terminal(host: &Arc<ide_host::Host>, runtime: &tokio::runtime::Handle, id: TerminalId) {
    let host = host.clone();
    runtime.spawn_blocking(move || term_kill(&host, id));
}

/// One POSIX shell word (the exec line's quoting): a plain word stays
/// bare, anything else goes single-quoted with embedded quotes escaped.
pub(crate) fn shell_quote(word: &str) -> String {
    if !word.is_empty()
        && word.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || c == '-'
                || c == '_'
                || c == '.'
                || c == '/'
                || c == ':'
                || c == '='
                || c == '@'
        })
    {
        return word.to_string();
    }
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// Resizes the session's PTY to the pane's new cell geometry.
pub fn resize_terminal(
    host: &Arc<ide_host::Host>,
    runtime: &tokio::runtime::Handle,
    id: TerminalId,
    cols: u16,
    rows: u16,
) {
    let host = host.clone();
    runtime.spawn_blocking(move || term_resize(&host, id, cols, rows));
}
