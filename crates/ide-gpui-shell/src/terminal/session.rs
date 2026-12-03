//! PTY session bridge: `term_spawn` on the host runtime, its output Channel
//! drained into the pane's grid, `term_write`/`term_kill`/`term_resize`
//! wrappers that hop off the UI thread. The ops run in-process (ADR-001 D1).

use super::grid::Grid;
use crate::host::MAIN_WINDOW;
use ide_core::TerminalId;
use ide_host::ops::Channel;
use ide_host::ops::term::{term_kill, term_resize, term_spawn, term_write};
use ide_terminal::TerminalOptions;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Pending PTY output the pane has not folded into its grid yet: the op's
/// Channel pushes here from the host runtime, the pane drains it in its
/// executor context (the find/mod.rs bridge pattern).
#[derive(Default)]
pub struct OutputQueue {
    chunks: Mutex<Vec<String>>,
}

impl OutputQueue {
    pub fn push(&self, chunk: String) {
        self.chunks.lock().unwrap().push(chunk);
    }

    /// Takes everything buffered, oldest first.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.chunks.lock().unwrap())
    }
}

/// What a spawn attempt produced: the session on success, or the host's error
/// verbatim so the pane can show it honestly.
pub type TerminalSpawnOutcome = Result<TerminalSession, String>;

/// A live PTY session handle owned by the pane: the host id, the grid its
/// output feeds, and the queue the Channel pushes into.
pub struct TerminalSession {
    pub id: TerminalId,
    pub pid: Option<u32>,
    pub title: String,
    pub cwd: PathBuf,
    pub grid: Grid,
    pub queue: Arc<OutputQueue>,
}

/// Session lifecycle the pane reports: running, exited (PTY closed), or the
/// spawn failed with the host's message.
pub enum TerminalSessionState {
    Spawning,
    Running,
    Exited,
    Failed(String),
}

/// Spawns a PTY in the project `cwd` through `term_spawn`, running on the
/// host runtime: the op is async and forks the shell, it must not run on the
/// render thread. The output Channel forwards each UTF-8 chunk into `queue`.
pub async fn spawn_terminal(
    host: &Arc<ide_host::Host>,
    runtime: &tokio::runtime::Handle,
    cwd: &Path,
    cols: u16,
    rows: u16,
    queue: Arc<OutputQueue>,
) -> TerminalSpawnOutcome {
    let options = TerminalOptions {
        cwd: ide_core::IpcPath(cwd.to_path_buf()),
        shell: None,
        args: Vec::new(),
        env: Default::default(),
        cols,
        rows,
        shell_integration: true,
    };
    let spawn = runtime
        .spawn({
            let host = host.clone();
            let channel_queue = queue.clone();
            async move {
                let on_output = Channel::new(move |chunk: String| channel_queue.push(chunk));
                term_spawn(&host, MAIN_WINDOW, options, on_output).await
            }
        })
        .await;
    match spawn {
        Ok(Ok(info)) => Ok(TerminalSession {
            id: info.id,
            pid: info.pid,
            title: info.title,
            cwd: cwd.to_path_buf(),
            grid: Grid::new(cols as usize, rows as usize),
            queue,
        }),
        Ok(Err(e)) => Err(e.to_string()),
        Err(e) => Err(e.to_string()),
    }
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
