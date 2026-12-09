//! Run session bridge: `run_start` on the host runtime, its output Channel
//! drained into the pane's console model, `run_stop` wrapper hopping off
//! the UI thread. The ops run in-process (ADR-001 D1).
//!
//! Reference invocation surface (src/bindings.ts:2034-2036):
//! `runStart(config, onOutput: Channel<OutputChunk>, request) -> RunInfo`,
//! `runStop(id)`, `runStdin(id, data)`. `RunInfo` (bindings.ts:15961):
//! `{ id, configId, name, pid, running, pty }`. The exit arrives as the
//! `RunExited { run, code }` host event (ide-core event.rs), the same
//! broadcast the terminal pane watches `TerminalExited` on.

use super::console::OutputQueue;
use gpui_kit::App;
use ide_core::RunId;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::run::{run_close_stdin, run_start, run_stdin, run_stop};
use ide_run::{OutputChunk, RunConfig, RunInfo};
use std::sync::Arc;

/// A live run handle owned by the pane: the host id, the info `run_start`
/// answered with, the queue the output stream pushes chunks into, and the
/// stream subscription (RAII: dropping it stops delivery; the request id
/// passed to `run_start` keeps `run_stop`/cancel semantics as today).
pub struct RunSession {
    pub info: RunInfo,
    pub queue: Arc<OutputQueue>,
    pub _output: Option<ipc::StreamSubscription>,
}

impl RunSession {
    pub fn id(&self) -> RunId {
        self.info.id
    }
    /// Whether typed stdin makes sense: the process runs and its stdin is
    /// open (reference `acceptsInput`, store.ts:1924; a config redirecting
    /// input from a file starts closed, store.ts:357).
    pub fn accepts_input(&self) -> bool {
        self.info.running
    }
}

/// Sends one line to the run's process: the reference appends the newline
/// itself (`runStdin(session.runId, text + "\n")`, store.ts:1942), the echo
/// is the caller's job. `run_stdin` is a sync host op, it runs on the host
/// runtime so a blocked pipe never freezes the render thread.
pub fn send_stdin(host: &Arc<ide_host::Host>, runtime: &tokio::runtime::Handle, id: RunId, data: String) {
    runtime.spawn({
        let host = host.clone();
        async move {
            let _ = run_stdin(&host, id, data);
        }
    });
}

/// Closes the run's stdin (EOF, ConsoleView.tsx:701 `onEof` -> `closeStdin`,
/// store.ts:1959). Off-thread for the same reason as `send_stdin`.
pub fn close_stdin(host: &Arc<ide_host::Host>, runtime: &tokio::runtime::Handle, id: RunId) {
    runtime.spawn({
        let host = host.clone();
        async move {
            let _ = run_close_stdin(&host, id);
        }
    });
}

/// Session lifecycle the pane reports: starting, running, exited (with the
/// shell's exit code), or the start failed with the host's message. Mirrors
/// the reference's `SessionStatus` minus the states its richer lifecycle
/// needs (stopping, watching) that this module's stop path cannot observe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunState {
    Starting,
    Running,
    Exited { code: Option<i32> },
    Failed(String),
}

impl RunState {
    /// Whether a run is live and a Stop makes sense (the reference's
    /// `isLive`: starting/running/stopping).
    pub fn is_live(&self) -> bool {
        matches!(self, RunState::Starting | RunState::Running)
    }

    /// The state machine's transitions, pure so tests can pin them:
    /// only live states can exit or fail, exit keeps the code, failure only
    /// from starting (a start can fail, a running process cannot).
    pub fn on_exit(&self, code: Option<i32>) -> Self {
        match self {
            RunState::Starting | RunState::Running => RunState::Exited { code },
            state => state.clone(),
        }
    }

    pub fn on_start_failure(&self, message: String) -> Self {
        match self {
            RunState::Starting => RunState::Failed(message),
            state => state.clone(),
        }
    }
}

/// What a start attempt produced: the session on success, or the host's
/// error verbatim so the pane can show it honestly.
pub type StartOutcome = Result<RunSession, String>;

/// The config the tool window starts with no picker open, the port of the
/// reference's `defaultSelection` (store.ts:377-388): score every config,
/// highest wins. Tests score 1, spring-boot/root-xcode 4, a name that says
/// run/serve/dev 3, build/lint/clean 0, everything else 2.
pub fn default_selection(configs: &[RunConfig]) -> Option<RunConfig> {
    fn score(config: &RunConfig) -> u32 {
        if config.is_test {
            return 1;
        }
        if config.kind == "spring-boot" || (config.kind == "xcode" && config.cwd.is_none()) {
            return 4;
        }
        let s = format!("{} {}", config.id, config.name).to_lowercase();
        if ["bootrun", "spring-boot:run", ":run", "run:", "dev", "start", "serve", "runserver"]
            .iter()
            .any(|needle| s.contains(needle))
        {
            return 3;
        }
        if ["build", "package", "lint", "check", "format", "clean"].iter().any(|needle| s.contains(needle)) {
            return 0;
        }
        2
    }
    configs.iter().max_by_key(|config| score(config)).cloned()
}

/// Starts `config` through `run_start`, on the host runtime: the op is
/// async and spawns the process, it must not run on the render thread.
/// The output stream forwards each chunk into `queue`; the request id the
/// op receives is the stream's, so cancelling it stops both producer and
/// delivery (find/mod.rs `spawn_search` shape: sync fn, JoinHandle out).
///
/// No before-launch handling here: the caller passes the config the host
/// should run as-is. The reference's `prepareLaunch` (before launch tasks,
/// cmake build fallback) is the store's job, not this bridge's.
pub fn start_run(cx: &App, config: RunConfig) -> tokio::task::JoinHandle<StartOutcome> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    let queue = Arc::new(OutputQueue::default());
    let request = ipc::next_request_id();
    let stream = ipc::Stream::new(cx, request);
    let channel_queue = queue.clone();
    let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
        let Ok(chunk) = serde_json::from_value::<OutputChunk>(value.clone()) else { return };
        channel_queue.push(chunk);
    }));
    let channel = stream.ops_channel::<OutputChunk>();
    runtime.spawn(async move {
        let info = match run_start(&host, WindowRegistry::MAIN, config, channel, Some(request)).await {
            Ok(info) => info,
            // The host's message verbatim (remote.ts:199 startRemedy reads
            // it: the SSH host-key / password / passphrase prefixes the
            // secret prompts classify).
            Err(error) => return Err(error.message),
        };
        Ok(RunSession { info, queue, _output: Some(subscription) })
    })
}

/// Stops the run `id`. `run_stop` is a sync host op; it runs on the host
/// runtime so the signal never blocks the render thread. The exit itself
/// lands later through the `RunExited` event the pane watches.
pub fn stop_run(host: &Arc<ide_host::Host>, runtime: &tokio::runtime::Handle, id: RunId) {
    runtime.spawn({
        let host = host.clone();
        async move {
            let _ = run_stop(&host, WindowRegistry::MAIN, id);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_states_can_exit_and_fail() {
        assert!(RunState::Starting.is_live());
        assert!(RunState::Running.is_live());
        assert!(!RunState::Exited { code: Some(0) }.is_live());
        assert!(!RunState::Failed("no".into()).is_live());
    }

    #[test]
    fn exit_keeps_the_code_from_live_states_only() {
        let exited = RunState::Running.on_exit(Some(3));
        assert_eq!(exited, RunState::Exited { code: Some(3) });
        let none = RunState::Starting.on_exit(None);
        assert_eq!(none, RunState::Exited { code: None });
        // A second exit or a failure on a terminal state changes nothing.
        let dead = RunState::Exited { code: Some(0) }.on_exit(Some(9));
        assert_eq!(dead, RunState::Exited { code: Some(0) });
        let still_dead = RunState::Exited { code: Some(0) }.on_start_failure("late".into());
        assert_eq!(still_dead, RunState::Exited { code: Some(0) });
    }

    #[test]
    fn start_failure_only_from_starting() {
        let failed = RunState::Starting.on_start_failure("no such command".into());
        assert_eq!(failed, RunState::Failed("no such command".into()));
        // A running session cannot transition to Failed.
        let running = RunState::Running.on_start_failure("too late".into());
        assert!(matches!(running, RunState::Running));
    }

    fn config(id: &str, name: &str, kind: &str) -> RunConfig {
        ide_run::RunConfig {
            id: id.into(),
            name: name.into(),
            kind: kind.into(),
            command: String::new(),
            args: Vec::new(),
            cwd: None,
            env: Default::default(),
            detected: true,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        }
    }

    #[test]
    fn default_selection_scores_like_the_reference() {
        let configs = vec![config("cargo:build", "Build", "cargo"), config("cargo:run:app", "Run app", "cargo")];
        // `:run` beats a plain build (store.ts:383's regex scores run 3,
        // build 0, the plain 2 fallback never reached).
        assert_eq!(default_selection(&configs).unwrap().id, "cargo:run:app");
        // A lone build-only list still picks its best (score 0 vs nothing).
        let builds = vec![config("npm:build", "Build", "npm")];
        assert!(default_selection(&builds).is_some());
        assert!(default_selection(&[]).is_none(), "no configs, no default, no fake run");
    }
}
