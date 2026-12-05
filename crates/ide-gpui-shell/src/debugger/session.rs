//! Debug session core loop: launch via `debug_start`, stop, pause/continue,
//! threads, stack frames, scopes, and the event-driven state updates.
//! React reference: src/features/debugger/state.ts (the zustand store:
//! `SessionStatus`:64, `blank`:310, the `onIdeEvent("debug", …)` arm at
//! state.ts:176) and the launch mapping in src/features/debugger/launch.ts
//! (`launchConfigFor`:536, `cargoLaunch`:54).
//!
//! Model-first like breakpoints.rs: the pure state machine and the
//! host-type-to-row mappings are built and unit-tested here; every host op
//! (async) runs on the host runtime's `Handle` through the Arc<Host> the
//! shell's `ipc::host(cx)` carries, the hover/completion pattern
//! (editor/hover.rs:80 `hover_at`, run/session.rs:144 `start_run`). Kit/UI
//! paint is NOT this chunk: the tool window registration goes in the
//! rhino hookpoint spec (see scratch/wave6-gap/c6/report.md).
//!
//! The TS store keeps per-session maps (threads, selectedThread, frames,
//! state.ts:99-102); the port's pane model is one session at a time (the
//! Run pane's one-run shape), with child sessions folded onto the same
//! session entry the `Started { parent }` event names.

use ide_core::{DebugSessionId, IdeResult};
use ide_dap::{LaunchConfig, Scope, StackFrame, StepKind, ThreadInfo};
use ide_host::Host;
use ide_host::ops::debug::{
    debug_pause, debug_resume, debug_scopes, debug_stack_trace, debug_start, debug_step, debug_stop, debug_threads,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Session lifecycle the tool window reports, `SessionStatus` in
/// state.ts:64 minus `stopping` (the port's stop path observes the
/// `Terminated` event, no intermediate state) and `starting` is folded
/// into `Starting` here for the launch await.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionState {
    /// `debug_start` has not answered yet.
    Starting,
    /// Live and running (the `Initialized`/`Continued` state).
    Running,
    /// Stopped at a breakpoint or pause: `Stopped`'s thread is the
    /// current one until another stop or resume replaces it.
    Paused { thread: i64, reason: String },
    /// The session ended (`Terminated`/`Exited`/stop).
    Terminated,
    /// The launch failed with the host's message.
    Failed(String),
}

impl SessionState {
    /// Whether the session is live, state.ts's `isLive`:270 (anything but
    /// terminated/failed).
    pub fn is_live(&self) -> bool {
        matches!(self, SessionState::Starting | SessionState::Running | SessionState::Paused { .. })
    }

    /// Whether the session is stopped and step/resume/scopes make sense
    /// (the TS `debugSessionPaused` context, state.ts:566).
    pub fn is_paused(&self) -> bool {
        matches!(self, SessionState::Paused { .. })
    }

    /// The pure transition for a `Stopped` event: any live session pauses
    /// with the stopped thread; a dead one ignores it (a late event after
    /// Terminated must not resurrect a tab).
    pub fn on_stopped(self, thread: i64, reason: String) -> Self {
        match self {
            SessionState::Starting | SessionState::Running => SessionState::Paused { thread, reason },
            state => state,
        }
    }

    /// The pure transition for a `Continued` event: a paused session
    /// resumes, anything else stays.
    pub fn on_continued(self) -> Self {
        match self {
            SessionState::Paused { .. } => SessionState::Running,
            state => state,
        }
    }

    /// The pure transition for `Terminated`/`Exited`/a stop: any live
    /// session ends; a terminal state is idempotent (a second exit event
    /// changes nothing).
    pub fn on_terminated(self) -> Self {
        match self {
            SessionState::Starting | SessionState::Running | SessionState::Paused { .. } => SessionState::Terminated,
            state => state,
        }
    }

    /// The pure transition for a failed launch: only `Starting` can fail,
    /// like RunState::on_start_failure (run/session.rs:97).
    pub fn on_start_failure(self, message: String) -> Self {
        match self {
            SessionState::Starting => SessionState::Failed(message),
            state => state,
        }
    }
}

/// One frame row the frames view paints, `StackFrame` reduced to the
/// name+place the UI shows (TS renders frame.name and the file:line,
/// frames.ts's row model). `line` stays 0-based, the IPC rule; paint adds 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameRow {
    pub id: i64,
    pub name: String,
    pub path: Option<PathBuf>,
    /// 0-based, the IPC rule.
    pub line: u32,
    pub column: u32,
    /// `subtle` frames (library/generated) are collapsed in the UI.
    pub subtle: bool,
}

/// `StackFrame` → row, the frames view's mapping. A frame without source
/// keeps `path: None` and the view renders the name alone.
pub fn frame_row(frame: &StackFrame) -> FrameRow {
    FrameRow {
        id: frame.id,
        name: frame.name.clone(),
        path: frame.path.as_ref().map(|p| p.clone().into_path_buf()),
        line: frame.line,
        column: frame.column,
        subtle: frame.presentation_hint.as_deref() == Some("subtle"),
    }
}

/// One thread row the threads view paints, `ThreadInfo` plus the
/// running/stopped state TS threads rows carry (Threads.tsx paints the
/// stopped thread first and bold).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadRow {
    pub id: i64,
    pub name: String,
    /// Whether this is the thread the session stopped in.
    pub current: bool,
}

/// Threads sorted with the current one first, TS's thread-row order.
pub fn thread_rows(threads: &[ThreadInfo], current: Option<i64>) -> Vec<ThreadRow> {
    let mut rows: Vec<ThreadRow> =
        threads.iter().map(|t| ThreadRow { id: t.id, name: t.name.clone(), current: Some(t.id) == current }).collect();
    rows.sort_by(|a, b| {
        // The current thread leads; the rest keep the adapter's order
        // (sort_by is stable, so equal keys never reshuffle).
        b.current.cmp(&a.current)
    });
    rows
}

/// One scope row the variables view paints (C7 owns the tree below it;
/// this row is the scopes half of its data, `Scope` plus nothing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeRow {
    pub name: String,
    pub variables_reference: i64,
    pub expensive: bool,
}

pub fn scope_row(scope: &Scope) -> ScopeRow {
    ScopeRow { name: scope.name.clone(), variables_reference: scope.variables_reference, expensive: scope.expensive }
}

/// The debug event's path in session shape: `(session, inner event)` for
/// `IdeEvent::Debug` (ide-core event.rs:294), `None` for every other
/// event. The drain arm hands the inner `DebugEvent` back with its
/// session id so the machine can route it.
pub fn debug_event(event: &ide_core::IdeEvent) -> Option<(DebugSessionId, &ide_core::event::DebugEvent)> {
    match event {
        ide_core::IdeEvent::Debug { session, event } => Some((*session, event)),
        _ => None,
    }
}

/// One live debug session the pane/tool window owns: the host id, the
/// name the `Started` event carried, the state machine, and the
/// thread/frames data refreshed after each stop (state.ts:99-102's maps,
/// per-session here like the Run pane's one-run shape).
#[derive(Clone, Debug)]
pub struct DebugSession {
    pub id: DebugSessionId,
    pub name: String,
    pub adapter: String,
    pub state: SessionState,
    /// The thread the last `Stopped` named; `None` while running.
    pub current_thread: Option<i64>,
    /// The current thread's frames (cleared on resume, refetched per
    /// stop, state.ts:101 `frames`).
    pub frames: Vec<FrameRow>,
    /// The top frame's scopes (C7 reads them for the variables tree).
    pub scopes: Vec<ScopeRow>,
    /// Adapter console output, `Output` events concatenated (the pane
    /// feeds its own console model from these; kept here so the drain can
    /// batch them, state.ts's `console` map).
    pub output: String,
}

impl DebugSession {
    /// `blank` (state.ts:310) as the port holds it: starting, no threads,
    /// no frames. The name arrives with the `Started` event.
    pub fn starting(id: DebugSessionId) -> Self {
        Self {
            id,
            name: String::new(),
            adapter: String::new(),
            state: SessionState::Starting,
            current_thread: None,
            frames: Vec::new(),
            scopes: Vec::new(),
            output: String::new(),
        }
    }

    /// Applies one host `DebugEvent` to the session, the port of the
    /// `onIdeEvent("debug", …)` arm (state.ts:176). Pure state only: the
    /// refetches (threads/frames/scopes) the TS arm performs are the
    /// pane's job, this returns what went stale.
    pub fn apply(&mut self, event: &ide_core::event::DebugEvent) -> EventOutcome {
        use ide_core::event::DebugEvent;
        match event {
            DebugEvent::Started { name, adapter, .. } => {
                self.name = name.clone();
                self.adapter = adapter.clone();
                EventOutcome::Unchanged
            }
            DebugEvent::Initialized => {
                // Initialized means the adapter is ready and the program
                // about to run (or already at an early breakpoint): the
                // running state is safe for both.
                if self.state == SessionState::Starting {
                    self.state = SessionState::Running;
                    return EventOutcome::Running;
                }
                EventOutcome::Unchanged
            }
            DebugEvent::Stopped { thread_id, reason, .. } => {
                let new_state = self.state.clone().on_stopped(*thread_id, reason.clone());
                if new_state != self.state {
                    self.state = new_state;
                    self.current_thread = Some(*thread_id);
                    self.frames.clear();
                    self.scopes.clear();
                    return EventOutcome::Paused;
                }
                EventOutcome::Unchanged
            }
            DebugEvent::Continued { .. } => {
                let new_state = self.state.clone().on_continued();
                if new_state != self.state {
                    self.state = new_state;
                    self.current_thread = None;
                    self.frames.clear();
                    self.scopes.clear();
                    return EventOutcome::Running;
                }
                EventOutcome::Unchanged
            }
            DebugEvent::Thread { .. } => EventOutcome::ThreadsStale,
            DebugEvent::Output { output, .. } => {
                self.output.push_str(output);
                EventOutcome::Unchanged
            }
            DebugEvent::BreakpointsChanged { .. } => EventOutcome::BreakpointsStale,
            DebugEvent::Invalidated { areas } => EventOutcome::Invalidated { areas: areas.clone() },
            DebugEvent::Terminated | DebugEvent::Exited { .. } => {
                self.state = self.state.clone().on_terminated();
                EventOutcome::Terminated
            }
            // C7+ surfaces: the console (evaluate, ProgramInput) and the
            // JVM/Flutter/js extras ride their chunks; no state moves.
            DebugEvent::ProgramInput
            | DebugEvent::Capabilities
            | DebugEvent::HotCodeReplace { .. }
            | DebugEvent::FlutterAppStarted
            | DebugEvent::FlutterVmService { .. }
            | DebugEvent::FlutterNavigate { .. }
            | DebugEvent::JvmBackend { .. }
            | DebugEvent::JsNetwork { .. }
            | DebugEvent::JsNetworkUnavailable => EventOutcome::Unchanged,
        }
    }
}

/// What an applied event asks the owner to refresh, so the pane knows
/// which host refetch (threads/stack/scopes) to issue without re-reading
/// the whole session.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum EventOutcome {
    /// No visible change (output, name, late events on a dead session).
    #[default]
    Unchanged,
    /// The session runs now.
    Running,
    /// The session stopped in `current_thread`: refetch stack + scopes.
    Paused,
    /// A thread started/ended: refetch the thread list.
    ThreadsStale,
    /// Breakpoint verification states moved: refetch the file's states.
    BreakpointsStale,
    /// The adapter invalidated areas: `stacks` refetches frames,
    /// `variables` scopes, `threads` both.
    Invalidated { areas: Vec<String> },
    /// The session ended: drop it from the live list.
    Terminated,
}

/// The window every debug op in this lane goes through (the breakpoints
/// module's MAIN_WINDOW, ops/debug.rs keys sessions by owner window).
pub const MAIN_WINDOW: &str = ide_gpui::platform::window::WindowRegistry::MAIN;

/// A run configuration → DAP launch, the `launchConfigFor` port
/// (launch.ts:536) for the adapters the port's fixture surface uses
/// today. `None` when the config names no adapter (nothing to debug, the
/// TS "Debugger is not available" path) or one whose mapping needs TS
/// surfaces this chunk does not port (dart, godot, netcoredbg: the
/// flutter/unity/... chunks own them).
pub fn launch_config_for(config: &ide_run::RunConfig, root: &std::path::Path) -> Option<LaunchConfig> {
    let adapter = config.debug_adapter.as_deref()?;
    let cwd = config.cwd.as_ref().map(|c| c.0.clone()).unwrap_or_else(|| root.to_path_buf());
    match adapter {
        "codelldb" | "lldb-dap" | "gdb" => Some(if config.kind == "cargo" {
            cargo_launch(config, cwd, adapter)
        } else {
            native_launch(config, cwd, adapter)
        }),
        "delve" => Some(native_launch(config, cwd, adapter)),
        "js-debug" | "bun-dap" => Some(js_debug_launch(config, cwd, adapter)),
        _ => None,
    }
}

/// `cargoLaunch` (launch.ts:54): build with cargo, launch the produced
/// binary. `cargo run` splits at `--` into cargo args and program args;
/// `--bin <name>` (or the plain default) becomes the build filter.
fn cargo_launch(rc: &ide_run::RunConfig, cwd: PathBuf, adapter: &str) -> LaunchConfig {
    let (cargo_args, program_args) = split_at_dash_dash(&rc.args);
    // rc.args[0] is the subcommand (`run`/`test`/…); `rest` its options.
    let rest = if cargo_args.is_empty() { Vec::new() } else { cargo_args[1..].to_vec() };
    let mut args = vec!["build".to_string()];
    args.extend(rest.iter().cloned());
    let filter = rest
        .windows(2)
        .find(|w| w[0] == "--bin" || w[0] == "--example")
        .map(|w| serde_json::json!({ "name": w[1], "kind": if w[0] == "--bin" { "bin" } else { "example" } }))
        .unwrap_or_else(|| serde_json::json!({ "kind": "bin" }));
    let mut extra = serde_json::Map::new();
    extra.insert("cargo".into(), serde_json::json!({ "args": args, "filter": filter }));
    if adapter == "codelldb" {
        extra.insert("sourceLanguages".into(), serde_json::json!(["rust"]));
    }
    if adapter == "lldb-dap" {
        extra.insert(
            "env".into(),
            serde_json::Value::Array(
                rc.env.iter().map(|(k, v)| serde_json::Value::String(format!("{k}={v}"))).collect(),
            ),
        );
    }
    LaunchConfig {
        args: program_args,
        cwd: Some(ide_core::ipc_path::to_ipc(&cwd).into()),
        extra_json: Some(serde_json::Value::Object(extra).to_string()),
        ..base_launch(rc, adapter, cwd)
    }
}

/// `nativeLaunch` (launch.ts:399): the program is the config's command
/// resolved against cwd, args verbatim.
fn native_launch(rc: &ide_run::RunConfig, cwd: PathBuf, adapter: &str) -> LaunchConfig {
    let mut extra = serde_json::Map::new();
    if adapter == "lldb-dap" {
        extra.insert(
            "env".into(),
            serde_json::Value::Array(
                rc.env.iter().map(|(k, v)| serde_json::Value::String(format!("{k}={v}"))).collect(),
            ),
        );
    }
    LaunchConfig {
        program: Some(resolve_command(&rc.command, &cwd)),
        args: rc.args.clone(),
        extra_json: (!extra.is_empty()).then(|| serde_json::Value::Object(extra).to_string()),
        ..base_launch(rc, adapter, cwd)
    }
}

/// `jsDebugLaunch` (launch.ts:233): node and console scripts run through
/// js-debug's runtime executable, `node script.js` gets the script as the
/// program.
fn js_debug_launch(rc: &ide_run::RunConfig, cwd: PathBuf, adapter: &str) -> LaunchConfig {
    let mut extra = serde_json::Map::new();
    extra.insert("type".into(), serde_json::json!("pwa-node"));
    extra.insert("console".into(), serde_json::json!("integratedTerminal"));
    extra.insert("autoAttachChildProcesses".into(), serde_json::json!(true));
    let name = command_name(&rc.command);
    let mut out = base_launch(rc, adapter, cwd.clone());
    if name == "node" && rc.args.first().is_some_and(|a| !a.starts_with('-')) {
        out.program = Some(join(&cwd_string(&out), &rc.args[0]));
        out.args = rc.args[1..].to_vec();
    } else {
        extra.insert("runtimeExecutable".into(), serde_json::json!(resolve_command(&rc.command, &cwd)));
        extra.insert("runtimeArgs".into(), serde_json::json!(rc.args));
    }
    out.extra_json = Some(serde_json::Value::Object(extra).to_string());
    out
}

/// `base` (launch.ts:29): the fields every per-adapter mapping starts from.
fn base_launch(rc: &ide_run::RunConfig, adapter: &str, cwd: PathBuf) -> LaunchConfig {
    LaunchConfig {
        name: rc.name.clone(),
        adapter: adapter.to_string(),
        request: "launch".to_string(),
        program: None,
        args: Vec::new(),
        cwd: Some(ide_core::ipc_path::to_ipc(&cwd).into()),
        env: rc.env.clone(),
        extra_json: None,
    }
}

fn cwd_string(config: &LaunchConfig) -> String {
    config.cwd.as_ref().map(|c| ide_core::ipc_path::to_ipc(&c.0)).unwrap_or_default()
}

fn command_name(cmd: &str) -> String {
    cmd.rsplit(['/', '\\']).next().unwrap_or(cmd).to_lowercase()
}

/// `resolveCommand` (launch.ts:22): a command with a directory part
/// resolves against cwd; bare names stay for PATH lookup.
fn resolve_command(cmd: &str, cwd: &std::path::Path) -> String {
    let path = std::path::Path::new(cmd);
    if cmd.contains('/') || cmd.contains('\\') {
        if path.is_absolute() { cmd.to_string() } else { join(&cwd.to_string_lossy(), cmd) }
    } else {
        cmd.to_string()
    }
}

fn join(base: &str, p: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    format!("{trimmed}/{}", p.trim_start_matches("./"))
}

fn split_at_dash_dash(args: &[String]) -> (Vec<String>, Vec<String>) {
    match args.iter().position(|a| a == "--") {
        Some(i) => (args[..i].to_vec(), args[i + 1..].to_vec()),
        None => (args.to_vec(), Vec::new()),
    }
}

// --- host bridge: every op on the host runtime, never the render thread ----

/// Launch outcome for the owner: the id on success, the host's message
/// verbatim on failure (RunSession's StartOutcome shape).
pub type LaunchOutcome = Result<DebugSessionId, String>;

/// Starts a debug session (`debug_start` at ops/debug.rs:16) on the host
/// runtime, the `start_run` pattern (run/session.rs:144): the async op
/// hops through the handle, the pane folds the answer in on the main
/// thread. Breakpoints must be mirrored before this (TS flushes them,
/// state.ts:1025 `flushBreakpoints`): the caller runs
/// `BreakpointStore::replace_all` first.
pub fn start_session(
    host: &Arc<Host>,
    runtime: &tokio::runtime::Handle,
    config: LaunchConfig,
) -> tokio::task::JoinHandle<LaunchOutcome> {
    let host = host.clone();
    runtime.spawn(async move { debug_start(&host, MAIN_WINDOW, config).await.map_err(|e| e.to_string()) })
}

/// Stops the session (`debug_stop` at ops/debug.rs:606). The `Terminated`
/// state lands through the event watch; this only sends the op, the
/// stop_run shape (run/session.rs:167).
pub fn stop_session(host: &Arc<Host>, runtime: &tokio::runtime::Handle, session: DebugSessionId) {
    let host = host.clone();
    runtime.spawn(async move {
        let _ = debug_stop(&host, session).await;
    });
}

/// Resumes the stopped thread (`debug_resume` at ops/debug.rs:554,
/// the `debug.resume` action's body actions.ts:1021-1032).
pub fn resume(host: &Arc<Host>, runtime: &tokio::runtime::Handle, session: DebugSessionId, thread: i64) {
    let host = host.clone();
    runtime.spawn(async move {
        let _ = debug_resume(&host, session, thread).await;
    });
}

/// Steps the stopped thread (the `step` factory's body, actions.ts:564-577:
/// one of the `debug.stepOver/Into/Out` actions routes `debug_step` on the
/// paused target's thread).
pub fn step(host: &Arc<Host>, runtime: &tokio::runtime::Handle, session: DebugSessionId, thread: i64, kind: StepKind) {
    let host = host.clone();
    runtime.spawn(async move {
        let _ = debug_step(&host, session, thread, kind).await;
    });
}

/// Pauses a running thread (`debug_pause` at ops/debug.rs:559, the
/// `debug.pause` body actions.ts:1036-1051: the selected thread, or the
/// first one when none is selected).
pub fn pause(host: &Arc<Host>, runtime: &tokio::runtime::Handle, session: DebugSessionId, thread: i64) {
    let host = host.clone();
    runtime.spawn(async move {
        let _ = debug_pause(&host, session, thread).await;
    });
}

/// One call's threads (`debug_threads` at ops/debug.rs:519), awaited on
/// the host runtime like hover_at (editor/hover.rs:80): the pane's drain
/// task owns the fold, this is the pure bridge.
pub async fn threads(host: &Host, session: DebugSessionId) -> IdeResult<Vec<ThreadInfo>> {
    debug_threads(host, session).await
}

/// The thread's frames (`debug_stack_trace` at ops/debug.rs:524).
pub async fn stack_trace(host: &Host, session: DebugSessionId, thread_id: i64) -> IdeResult<Vec<StackFrame>> {
    debug_stack_trace(host, session, thread_id).await
}

/// A frame's scopes (`debug_scopes` at ops/debug.rs:529).
pub async fn scopes(host: &Host, session: DebugSessionId, frame_id: i64) -> IdeResult<Vec<Scope>> {
    debug_scopes(host, session, frame_id).await
}

/// Folds the current thread's frames and the top frame's scopes into the
/// session after a stop, the refetch half of TS's Stopped arm
/// (state.ts:176's arm fetches threads, then the selected thread's
/// frames, then scopes). One place so the pane's drain stays thin.
pub async fn refresh_paused(host: &Host, session: &mut DebugSession) -> IdeResult<()> {
    let thread = session.current_thread.ok_or_else(|| ide_core::IdeError::invalid("no stopped thread"))?;
    let frames = stack_trace(host, session.id, thread).await?;
    session.frames = frames.iter().map(frame_row).collect();
    if let Some(top) = frames.first() {
        let scope_list = scopes(host, session.id, top.id).await?;
        session.scopes = scope_list.iter().map(scope_row).collect();
    } else {
        session.scopes.clear();
    }
    Ok(())
}

/// The run surface's Debug route (R26): the run pane's start path passes
/// `debug: false` today (run/pane.rs `start_config` -> `start_run`, no
/// launch mapping); this is the additive entry it calls for a debug
/// start. Maps the config, mirrors the breakpoints, launches, and hands
/// back the session the pane tracks.
pub async fn start_from_run_config(
    host: &Arc<Host>,
    config: &ide_run::RunConfig,
    root: &std::path::Path,
    breakpoints: &BTreeMap<PathBuf, Vec<ide_dap::Breakpoint>>,
) -> LaunchOutcome {
    let Some(launch) = launch_config_for(config, root) else {
        return Err("Debugger is not available".to_string());
    };
    let host = host.clone();
    let breakpoints = breakpoints.clone();
    let runtime = host.runtime.clone();
    match runtime
        .spawn(async move {
            // On the host runtime: `debug_start` installs a coalescing sink
            // that needs `Handle::current()` (ops/debug/output.rs:38).
            if !breakpoints.is_empty() {
                let _ = ide_host::ops::debug::debug_replace_breakpoints(&host, MAIN_WINDOW, breakpoints.clone()).await;
            }
            debug_start(&host, MAIN_WINDOW, launch).await.map_err(|e| e.to_string())
        })
        .await
    {
        Ok(outcome) => outcome,
        Err(join) => Err(join.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::event::DebugEvent;

    fn session(state: SessionState) -> DebugSession {
        DebugSession { state, ..DebugSession::starting(DebugSessionId(7)) }
    }

    #[test]
    fn live_and_paused_predicates_match_the_reference() {
        assert!(SessionState::Starting.is_live());
        assert!(SessionState::Running.is_live());
        assert!(SessionState::Paused { thread: 1, reason: "breakpoint".into() }.is_live());
        assert!(!SessionState::Terminated.is_live());
        assert!(!SessionState::Failed("no adapter".into()).is_live());
        assert!(SessionState::Paused { thread: 1, reason: String::new() }.is_paused());
        assert!(!SessionState::Running.is_paused());
    }

    #[test]
    fn stop_resume_and_terminate_transitions() {
        let running = SessionState::Running;
        let paused = running.clone().on_stopped(3, "breakpoint".into());
        assert_eq!(paused, SessionState::Paused { thread: 3, reason: "breakpoint".into() });
        assert_eq!(paused.clone().on_continued(), SessionState::Running);
        assert_eq!(paused.clone().on_terminated(), SessionState::Terminated);
        // A dead session ignores late events.
        let dead = SessionState::Terminated;
        assert_eq!(dead.clone().on_stopped(1, "x".into()), SessionState::Terminated);
        assert_eq!(dead.clone().on_continued(), SessionState::Terminated);
        assert_eq!(dead.clone().on_terminated(), SessionState::Terminated);
    }

    #[test]
    fn start_failure_only_from_starting() {
        assert_eq!(
            SessionState::Starting.on_start_failure("no binary".into()),
            SessionState::Failed("no binary".into())
        );
        assert_eq!(
            SessionState::Running.on_start_failure("late".into()),
            SessionState::Running,
            "a running session cannot fail its start"
        );
    }

    #[test]
    fn apply_routes_stopped_and_continued() {
        let mut s = session(SessionState::Starting);
        assert_eq!(s.apply(&DebugEvent::Initialized), EventOutcome::Running);
        assert_eq!(s.state, SessionState::Running);
        assert_eq!(
            s.apply(&DebugEvent::Stopped {
                thread_id: 2,
                reason: "breakpoint".into(),
                description: None,
                all_threads_stopped: false
            }),
            EventOutcome::Paused
        );
        assert_eq!(s.current_thread, Some(2));
        assert_eq!(
            s.apply(&DebugEvent::Continued { thread_id: 2, all_threads_continued: false }),
            EventOutcome::Running
        );
        assert_eq!(s.current_thread, None);
    }

    #[test]
    fn apply_ignores_late_events_on_dead_sessions() {
        let mut s = session(SessionState::Terminated);
        assert_eq!(
            s.apply(&DebugEvent::Stopped {
                thread_id: 1,
                reason: "breakpoint".into(),
                description: None,
                all_threads_stopped: false
            }),
            EventOutcome::Unchanged
        );
        assert_eq!(s.state, SessionState::Terminated);
    }

    #[test]
    fn apply_collects_output_and_names_the_session() {
        let mut s = session(SessionState::Starting);
        s.apply(&DebugEvent::Started { name: "cargo run inventory".into(), adapter: "codelldb".into(), parent: None });
        assert_eq!(s.name, "cargo run inventory");
        assert_eq!(s.adapter, "codelldb");
        s.apply(&DebugEvent::Output { category: "stdout".into(), output: "hello\n".into() });
        s.apply(&DebugEvent::Output { category: "stdout".into(), output: "world\n".into() });
        assert_eq!(s.output, "hello\nworld\n");
    }

    #[test]
    fn apply_reports_stale_threads_and_terminated() {
        let mut s = session(SessionState::Running);
        assert_eq!(s.apply(&DebugEvent::Thread { thread_id: 9, started: true }), EventOutcome::ThreadsStale);
        assert_eq!(s.apply(&DebugEvent::Terminated), EventOutcome::Terminated);
        assert_eq!(s.state, SessionState::Terminated);
        let mut s = session(SessionState::Running);
        assert_eq!(
            s.apply(&DebugEvent::Exited { code: 0 }),
            EventOutcome::Terminated,
            "Exited ends the session like Terminated"
        );
        assert_eq!(
            s.apply(&DebugEvent::Invalidated { areas: vec!["stacks".into()] }),
            EventOutcome::Invalidated { areas: vec!["stacks".into()] }
        );
    }

    #[test]
    fn frame_rows_keep_zero_based_lines_and_flag_subtle() {
        let frame = StackFrame {
            id: 12,
            name: "inventory::main".into(),
            path: Some(ide_core::IpcPath(std::path::PathBuf::from("/p/src/main.rs"))),
            line: 25,
            column: 4,
            presentation_hint: Some("subtle".into()),
            instruction_pointer_reference: None,
        };
        let row = frame_row(&frame);
        assert_eq!(row.line, 25, "0-based, the IPC rule");
        assert!(row.subtle);
        assert_eq!(row.path.as_deref(), Some(std::path::Path::new("/p/src/main.rs")));
    }

    #[test]
    fn thread_rows_lead_with_the_current_thread() {
        let threads = vec![
            ThreadInfo { id: 1, name: "main".into() },
            ThreadInfo { id: 3, name: "worker".into() },
            ThreadInfo { id: 2, name: "io".into() },
        ];
        let rows = thread_rows(&threads, Some(3));
        assert_eq!(rows[0].id, 3);
        assert!(rows[0].current);
        assert!(!rows.iter().skip(1).any(|r| r.current));
        // Without a current thread the adapter's order is kept.
        let plain = thread_rows(&threads, None);
        assert_eq!(plain.iter().map(|r| r.id).collect::<Vec<_>>(), vec![1, 3, 2]);
    }

    #[test]
    fn debug_event_extracts_only_the_debug_variant() {
        let (id, event) = (DebugSessionId(4), DebugEvent::Initialized);
        let wrapped = ide_core::IdeEvent::Debug { session: id, event };
        let (session, inner) = debug_event(&wrapped).unwrap();
        assert_eq!(session, id);
        assert!(matches!(inner, DebugEvent::Initialized));
        assert!(debug_event(&ide_core::IdeEvent::DbSourcesChanged).is_none());
    }

    fn run_config(kind: &str, adapter: Option<&str>, command: &str, args: &[&str]) -> ide_run::RunConfig {
        ide_run::RunConfig {
            id: "cargo:run:inventory".into(),
            name: "cargo run inventory".into(),
            kind: kind.into(),
            command: command.into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            cwd: None,
            env: BTreeMap::new(),
            detected: true,
            is_test: false,
            debug_adapter: adapter.map(str::to_owned),
            allow_parallel: false,
            extras: Default::default(),
        }
    }

    #[test]
    fn cargo_run_config_maps_to_the_build_filter_launch() {
        let rc = run_config("cargo", Some("codelldb"), "cargo", &["run", "--bin", "inventory", "--", "--fast"]);
        let launch = launch_config_for(&rc, std::path::Path::new("/p")).unwrap();
        assert_eq!(launch.adapter, "codelldb");
        assert_eq!(launch.request, "launch");
        assert_eq!(launch.args, vec!["--fast"], "program args split at --");
        assert_eq!(launch.cwd.as_ref().map(|c| ide_core::ipc_path::to_ipc(&c.0)), Some("/p".to_string()));
        let extra: serde_json::Value = serde_json::from_str(launch.extra_json.as_deref().unwrap()).unwrap();
        assert_eq!(extra["cargo"]["args"][0], "build");
        assert_eq!(extra["cargo"]["filter"]["name"], "inventory");
        assert_eq!(extra["cargo"]["filter"]["kind"], "bin");
        assert_eq!(extra["sourceLanguages"][0], "rust");
    }

    #[test]
    fn plain_cargo_run_defaults_to_the_bin_filter() {
        let rc = run_config("cargo", Some("codelldb"), "cargo", &["run"]);
        let launch = launch_config_for(&rc, std::path::Path::new("/p")).unwrap();
        let extra: serde_json::Value = serde_json::from_str(launch.extra_json.as_deref().unwrap()).unwrap();
        assert_eq!(extra["cargo"]["filter"]["kind"], "bin");
        assert!(extra.get("sourceLanguages").is_some());
    }

    #[test]
    fn configs_without_an_adapter_have_nothing_to_debug() {
        let rc = run_config("make", None, "make", &["app-c"]);
        assert!(launch_config_for(&rc, std::path::Path::new("/p")).is_none());
        // And adapters this chunk does not port stay unmapped, not faked.
        let dart = run_config("flutter", Some("dart"), "flutter", &["run"]);
        assert!(launch_config_for(&dart, std::path::Path::new("/p")).is_none());
    }

    #[test]
    fn native_and_node_launches_resolve_programs() {
        let rc = run_config("go", Some("delve"), "/usr/local/bin/dlv", &["debug"]);
        let launch = launch_config_for(&rc, std::path::Path::new("/p")).unwrap();
        assert_eq!(launch.program.as_deref(), Some("/usr/local/bin/dlv"), "dir-ful command resolves");
        assert_eq!(launch.args, vec!["debug"]);
        let node = run_config("npm", Some("js-debug"), "node", &["server.js", "--port", "8080"]);
        let launch = launch_config_for(&node, std::path::Path::new("/p")).unwrap();
        assert_eq!(launch.program.as_deref(), Some("/p/server.js"), "node script joins cwd");
        assert_eq!(launch.args, vec!["--port", "8080"]);
        let npm = run_config("npm", Some("js-debug"), "npm", &["run", "dev"]);
        let launch = launch_config_for(&npm, std::path::Path::new("/p")).unwrap();
        assert!(launch.program.is_none(), "a console script runs through runtimeExecutable");
        let extra: serde_json::Value = serde_json::from_str(launch.extra_json.as_deref().unwrap()).unwrap();
        assert_eq!(extra["runtimeExecutable"], "npm");
        assert_eq!(extra["runtimeArgs"][0], "run");
    }

    #[test]
    fn split_at_dash_dash_matches_the_reference() {
        let a = vec!["run".to_string(), "--bin".into(), "app".into(), "--".into(), "--flag".into()];
        let (before, after) = split_at_dash_dash(&a);
        assert_eq!(before, vec!["run", "--bin", "app"]);
        assert_eq!(after, vec!["--flag"]);
        let b = vec!["run".to_string()];
        let (before, after) = split_at_dash_dash(&b);
        assert_eq!(before, vec!["run"]);
        assert!(after.is_empty());
    }
}
