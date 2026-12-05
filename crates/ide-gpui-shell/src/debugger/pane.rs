//! Debug tool window pane (C6): the session list, the debug console body
//! and the launch/stop routes. React reference:
//! src/features/debugger/ui/DebugToolWindow.tsx (the tool window shell and
//! the session status chip) and src/features/debugger/state.ts (the
//! sessions map and the event arm at :176 this pane's `apply_event`
//! ports; the fold itself lives in session.rs `DebugSession::apply`).
//!
//! Model-first like session.rs: the pure half (`DebugModel`) owns the
//! sessions, the console buffer and the REPL history and is unit-tested
//! without a window; every host op (launch, evaluate, the paused
//! refetch) hops through the host runtime and folds back on the main
//! thread, the run pane's start_config/started pattern (run/pane.rs).
//!
//! C6 scope, honestly: the toolbar (session name + status chip), the
//! console output and the paused frame summary. The REPL input field,
//! the full REPL surface beyond the `submit_repl` verb and the variables
//! tree are C7 (DebugConsole.tsx's input, VariablesView.tsx); the
//! `variable_row_count` gate returns the paused session's scope count
//! until the tree expands rows.

use super::console::{DebugCategory, DebugConsoleModel, DebugLine, ExpressionHistory};
use super::session::{self, DebugSession, EventOutcome, LaunchOutcome, SessionState};
use super::variables::VariablesFetcher;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, FocusHandle, InteractiveElement, ParentElement, Render, ScrollHandle, Styled, Task,
    Window, div, px,
};
use ide_core::DebugSessionId;
use ide_core::event::DebugEvent;
use ide_gpui::platform::{i18n, ipc};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The pure half of the pane: the session list, the console buffer and
/// the REPL history, no gpui types, so the fold logic is testable like
/// session.rs's own tests (plain `#[test]`, no window). The pane owns one
/// and every pub accessor forwards to it.
struct DebugModel {
    sessions: Vec<DebugSession>,
    console: DebugConsoleModel,
    history: ExpressionHistory,
    /// The config list the shell hands over (the run pane's shape); the
    /// Debug action starts the selected one.
    configs: Vec<ide_run::RunConfig>,
    selected: usize,
    /// The config name the last start used, shown until the `Started`
    /// event names the session.
    config_name: String,
}

impl Default for DebugModel {
    fn default() -> Self {
        Self {
            sessions: Vec::new(),
            console: DebugConsoleModel::default(),
            history: ExpressionHistory::new(),
            configs: Vec::new(),
            selected: 0,
            config_name: String::new(),
        }
    }
}

/// What the REPL's pure half resolved: the paused session, its top frame
/// and the trimmed expression. `None` from `DebugModel::submit_repl`
/// means no paused frame to evaluate under.
struct ReplRequest {
    session: DebugSessionId,
    frame_id: i64,
    expression: String,
}

impl DebugModel {
    /// The pure event fold, the port of state.ts's `onIdeEvent("debug")`
    /// arm (:176): ensure the session exists (`Started` races the launch
    /// fold), feed Output events to the console, apply the event to the
    /// session and report what went stale. Removal on `Terminated`
    /// happens here so both the event path and the safety stop path see
    /// the same list.
    fn apply_event(&mut self, id: DebugSessionId, event: &DebugEvent) -> EventOutcome {
        if let DebugEvent::Output { category, output } = event {
            let category = DebugCategory::from_name(category).unwrap_or(DebugCategory::System);
            self.console.append_output(category, output);
        }
        if !self.sessions.iter().any(|s| s.id == id) {
            self.sessions.push(DebugSession::starting(id));
        }
        let Some(entry) = self.sessions.iter_mut().find(|s| s.id == id) else { return EventOutcome::Unchanged };
        let outcome = entry.apply(event);
        if outcome == EventOutcome::Terminated {
            self.sessions.retain(|s| s.id != id);
        }
        outcome
    }

    /// The launch fold (run pane's `started` shape): a live session id
    /// joins the list (unless the event arm already inserted it), a
    /// failure pushes the host's message as a System console line
    /// (state.ts's launch-error toast rendered in the console instead).
    fn started(&mut self, outcome: LaunchOutcome) {
        match outcome {
            Ok(id) => {
                if !self.sessions.iter().any(|s| s.id == id) {
                    self.sessions.push(DebugSession::starting(id));
                }
            }
            Err(message) => self.console.push_line(DebugCategory::System, &message),
        }
    }

    /// The REPL's pure half (DebugConsole.tsx `submit`:341-367): history
    /// push, the `> expression` echo on the Input category, and the
    /// paused session's top frame the evaluate runs under. Returns `None`
    /// when no session is paused with a frame (the pane reports that).
    fn submit_repl(&mut self, expression: &str) -> Option<ReplRequest> {
        let expression = expression.trim();
        if expression.is_empty() {
            return None;
        }
        self.history.push(expression);
        self.console.push_line(DebugCategory::Input, &format!("> {expression}"));
        let paused = self.sessions.iter().find(|s| s.state.is_paused())?;
        let frame_id = paused.frames.first()?.id;
        Some(ReplRequest { session: paused.id, frame_id, expression: expression.to_string() })
    }

    /// Folds a completed paused refetch (`session::refresh_paused` on a
    /// snapshot) back into the live entry: frames, scopes and the stopped
    /// thread. A session that ended while the fetch ran is dropped.
    fn fold_refreshed(&mut self, refreshed: DebugSession) {
        let Some(entry) = self.sessions.iter_mut().find(|s| s.id == refreshed.id && s.state.is_live()) else { return };
        entry.current_thread = refreshed.current_thread;
        entry.frames = refreshed.frames;
        entry.scopes = refreshed.scopes;
    }

    fn live_session(&self) -> Option<&DebugSession> {
        self.sessions.iter().find(|s| s.state.is_live())
    }

    fn paused_session(&self) -> Option<&DebugSession> {
        self.sessions.iter().find(|s| s.state.is_paused())
    }

    fn session_count(&self) -> usize {
        self.sessions.len()
    }

    fn is_running(&self) -> bool {
        self.sessions.iter().any(|s| s.state.is_live())
    }

    /// The C7 variables-tree gate: the paused session's scope roots.
    /// C7's tree expands each scope's children into rows, so the count
    /// grows there; today the honest number is the scopes the last stop
    /// fetched (state.ts:101's `scopes` map, one entry per scope).
    fn variable_row_count(&self) -> usize {
        self.paused_session().map(|s| s.scopes.len()).unwrap_or(0)
    }
}

/// The toolbar chip's catalog key for a state (free fn so tests drive it
/// without a pane); the keys ride the English fallback like the run
/// pane's own toolbar keys (run/pane.rs "No configuration" et al.).
fn status_key(state: &SessionState) -> &'static str {
    match state {
        SessionState::Starting => "Starting debug session…",
        SessionState::Running => "Running",
        SessionState::Paused { .. } => "Paused",
        SessionState::Terminated => "Ended",
        SessionState::Failed(_) => "Failed",
    }
}

/// Debug tool window: the session list, the debug console and the launch
/// routes. The pane is the focus root; the shell's debug-event drain
/// calls `apply_event` per event (the main.rs EventBus "debug" tag's
/// queue + Notify pattern).
pub struct DebugPane {
    theme: IslandsTheme,
    model: DebugModel,
    focus_handle: FocusHandle,
    /// The launch task; awaited on the UI side, the host op inside runs
    /// on the host runtime (start_from_run_config is async).
    _start: Option<Task<()>>,
    /// One in-flight paused refetch (the last Stopped wins, state.ts's
    /// arm refetches per stop).
    _refresh: Option<Task<()>>,
    /// One in-flight REPL evaluate (fire-and-forget like send_stdin).
    _repl: Option<Task<()>>,
    scroll: ScrollHandle,
}

impl DebugPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: DebugModel::default(),
            focus_handle: cx.focus_handle(),
            _start: None,
            _refresh: None,
            _repl: None,
            scroll: ScrollHandle::new(),
        }
    }

    /// The pane's focus root, for the shell's tool window activation key.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Whether the debug pane owns focus (the run pane's gate shape).
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// The shell hands the pane the debug-adapter-carrying RunConfig for
    /// the Debug action; the run pane's set_default_config shape.
    pub fn set_default_config(&mut self, config: Option<ide_run::RunConfig>, cx: &mut Context<Self>) {
        if let Some(config) = config {
            self.model.configs.push(config);
        }
        self.model.selected = 0;
        cx.notify();
    }

    /// The config the Debug action starts: the selected entry when it
    /// names a debug adapter (launch_config_for's `Some` side), else the
    /// first adapter-carrying one — TS's selectedConfig under debugSelected
    /// (run/index.ts:328-340) with the pane's no-picker honesty: a config
    /// with no adapter would only surface "Debugger is not available".
    pub fn held_config(&self) -> Option<ide_run::RunConfig> {
        self.model
            .configs
            .get(self.model.selected)
            .filter(|c| c.debug_adapter.is_some())
            .or_else(|| self.model.configs.iter().find(|c| c.debug_adapter.is_some()))
            .cloned()
    }

    /// Starts a debug session from a run configuration (state.ts's
    /// launch flow via launch.ts): a fresh console, the Starting chip,
    /// then `start_from_run_config` (config mapping, breakpoint mirror,
    /// `debug_start`) awaited on the UI side with the fold on the main
    /// thread. Breakpoints arrive as the DAP map (breakpoints.rs
    /// `to_backend_all`'s shape); the pane never reads the shell's
    /// DebuggerState itself.
    pub fn start(
        &mut self,
        config: ide_run::RunConfig,
        root: PathBuf,
        breakpoints: BTreeMap<PathBuf, Vec<ide_dap::Breakpoint>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = ipc::host(cx);
        self.model.console.clear();
        self.model.config_name = config.name.clone();
        cx.notify();
        let start = cx.spawn_in(window, async move |this, cx| {
            let outcome = session::start_from_run_config(&host, &config, &root, &breakpoints).await;
            let _ = this.update_in(cx, |pane, _window, cx| {
                pane.model.started(outcome);
                cx.notify();
            });
        });
        self._start = Some(start);
    }

    /// Stops the live session (`debug_stop`); the `Terminated` event does
    /// the removal through `apply_event`, the stop_run shape.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.live_session() {
            let id = live.id;
            session::stop_session(&ipc::host(cx), &ipc::host(cx).runtime.clone(), id);
        }
        cx.notify();
    }

    /// The shell's debug-event drain entry point: fold one event into the
    /// session list (state.ts:176's arm). On `Paused` the paused refetch
    /// (frames + top frame's scopes) hops to the host runtime and folds
    /// back on the main thread; on `Terminated` the fold removes the
    /// session.
    pub fn apply_event(
        &mut self,
        session: DebugSessionId,
        event: &DebugEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model.apply_event(session, event) == EventOutcome::Paused {
            self.refresh_paused_session(session, window, cx);
        }
        cx.notify();
    }

    /// Refetches the paused session's frames and top frame's scopes
    /// (session::refresh_paused, one place so the drain stays thin): a
    /// snapshot hops to the host runtime, the refreshed rows fold back
    /// into the live entry.
    fn refresh_paused_session(&mut self, id: DebugSessionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snapshot) = self.model.sessions.iter().find(|s| s.id == id).cloned() else { return };
        if !snapshot.state.is_paused() {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._refresh = Some(cx.spawn_in(window, async move |this, cx| {
            // The DAP ops' request timeouts need the host runtime's context
            // (GPUI executor threads have none), so the refetch hops through
            // the handle; only the fold-back lands on the main thread.
            let refreshed = runtime
                .spawn(async move {
                    let mut session = snapshot;
                    let result = session::refresh_paused(&host, &mut session).await;
                    (session, result)
                })
                .await;
            if let Ok((session, _)) = refreshed {
                let _ = this.update_in(cx, |pane, _window, cx| {
                    pane.model.fold_refreshed(session);
                    cx.notify();
                });
            }
        }));
    }

    /// The first live session (state.ts's `activeSession` shape).
    pub fn live_session(&self) -> Option<&DebugSession> {
        self.model.live_session()
    }

    /// The first paused session, for step/resume/scopes surfaces.
    pub fn paused_session(&self) -> Option<&DebugSession> {
        self.model.paused_session()
    }

    pub fn session_count(&self) -> usize {
        self.model.session_count()
    }

    /// Whether any session is live, the pane-side read of the flag the
    /// shell's drain mirrors into `DebuggerState::set_running`.
    pub fn is_running(&self) -> bool {
        self.model.is_running()
    }

    pub fn sessions(&self) -> &[DebugSession] {
        &self.model.sessions
    }

    /// The REPL input history, most recent first (C7's input field walks
    /// it; exposed for its uitest verbs).
    pub fn history(&self) -> &ExpressionHistory {
        &self.model.history
    }

    /// The console buffer, for the uitest's read access.
    pub fn console_lines(&self) -> &[DebugLine] {
        self.model.console.lines()
    }

    /// The C7 variables-tree gate (see `DebugModel::variable_row_count`).
    pub fn variable_row_count(&self) -> usize {
        self.model.variable_row_count()
    }

    /// The REPL verb (DebugConsole.tsx `submit`:341-367): the pure half
    /// (history, echo) lands now; the evaluate runs on the host runtime
    /// through `VariablesFetcher::evaluate` ("repl" context, the paused
    /// session's top frame) and the result folds back as a Result line,
    /// an error as a Stderr line, the send_stdin fire-and-forget shape.
    /// The input field itself is C7; this is the route it will call.
    pub fn submit_repl(&mut self, expression: &str, window: &mut Window, cx: &mut Context<Self>) {
        if expression.trim().is_empty() {
            return;
        }
        let Some(request) = self.model.submit_repl(expression) else {
            // Host data and authored copy both land as console lines; the
            // not-paused note rides the English fallback like the run
            // pane's toolbar keys.
            self.model.console.push_line(DebugCategory::Stderr, &i18n::text_catalogs(cx).tx("Not paused", &[]));
            cx.notify();
            return;
        };
        let fetcher = VariablesFetcher::new(ipc::host(cx), ipc::host(cx).runtime.clone(), request.session);
        let frame_id = request.frame_id;
        let expression = request.expression;
        self._repl = Some(cx.spawn_in(window, async move |this, cx| {
            let result = fetcher.evaluate(Some(frame_id), &expression, "repl").await;
            let _ = this.update_in(cx, |pane, _window, cx| {
                match result {
                    Ok(variable) => pane.model.console.push_line(DebugCategory::Result, &variable.value),
                    Err(e) => pane.model.console.push_line(DebugCategory::Stderr, &e.to_string()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn line_color(&self, category: DebugCategory) -> gpui_kit::Hsla {
        let theme = self.theme.clone();
        match category {
            DebugCategory::Stdout => theme.ink(),
            DebugCategory::Stderr => theme.danger(),
            DebugCategory::System => theme.ink_muted(),
            DebugCategory::Input => theme.ink_secondary(),
            DebugCategory::Result => theme.ink(),
        }
    }

    /// One console line as a row of span runs (run/pane.rs render_line's
    /// shape). The debug console's spans carry the debuggee's SGR
    /// colors; painting those palette slots and the themed scrollbar ride
    /// C7's console polish with the input field.
    fn render_line(&self, line: &DebugLine) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut row = div().id(("debug-line", line.id)).flex().items_baseline().px(px(IslandsTheme::SPACING.one));
        if line.spans.is_empty() {
            return row
                .child(
                    Label::new(String::new())
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .text_color(self.line_color(line.category)),
                )
                .into_any_element();
        }
        for span in &line.spans {
            let mut label = Label::new(span.text.clone())
                .font_family(typography.font_mono)
                .text_size(px(typography.fs_code))
                .text_color(self.line_color(line.category));
            if span.style.bold {
                label = label.font_weight(gpui_kit::FontWeight::BOLD);
            }
            if span.style.italic {
                label = label.italic();
            }
            if span.style.underline {
                label = label.underline();
            }
            row = row.child(label);
        }
        if line.continues {
            row = row.child(
                Label::new(" …")
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .text_color(theme.ink_muted()),
            );
        }
        row.into_any_element()
    }

    /// The toolbar: the pane title, the live session's name (the launch's
    /// config name until `Started` names it), the status chip and the
    /// paused session's top frame summary (DebugToolWindow.tsx's session
    /// row). No REPL input field in C6; C7 adds it under the console.
    fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let live = self.live_session();
        let name =
            live.map(|s| s.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| self.model.config_name.clone());
        let (chip_key, chip_color) = match live {
            Some(session) => (Some(status_key(&session.state)), theme.ink()),
            None if self.model.session_count() > 0 => (Some(status_key(&SessionState::Terminated)), theme.ink_faint()),
            None => (None, theme.ink_faint()),
        };
        let frame_summary =
            self.paused_session().and_then(|s| s.frames.first()).map(|f| f.name.clone()).unwrap_or_default();
        div()
            .id("debug-toolbar")
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.two))
            .h(px(30.0))
            .px(px(IslandsTheme::SPACING.two))
            .border_b_1()
            .border_color(theme.palette.border)
            .child(
                Label::new(i18n::text_catalogs(cx).tx("Debug", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .when(!name.is_empty(), |row| {
                row.child(
                    Label::new(name)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink()),
                )
            })
            .when_some(chip_key, |row, key| {
                row.child(
                    Label::new(i18n::text_catalogs(cx).tx(key, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(chip_color),
                )
            })
            .when(!frame_summary.is_empty(), |row| {
                row.child(
                    Label::new(frame_summary)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
            })
    }

    /// The console body: the empty note while nothing runs, otherwise the
    /// console lines (the output events the fold fed plus REPL lines).
    fn body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        if self.console_lines().is_empty() && !self.is_running() {
            return div()
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("No debug session.", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element();
        }
        let mut list = div()
            .id("debug-console")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(theme.island());
        for line in self.model.console.lines() {
            list = list.child(self.render_line(line));
        }
        list.into_any_element()
    }
}

impl Render for DebugPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        div()
            .id("debug-tool-window")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            .child(self.toolbar(cx))
            .child(self.body(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::super::session::SessionState;
    use super::*;
    use ide_core::event::DebugEvent;

    fn stopped(thread: i64) -> DebugEvent {
        DebugEvent::Stopped {
            thread_id: thread,
            reason: "breakpoint".into(),
            description: None,
            all_threads_stopped: false,
        }
    }

    #[test]
    fn apply_event_pauses_then_terminates_the_session() {
        let mut model = DebugModel::default();
        let id = DebugSessionId(7);
        assert_eq!(model.apply_event(id, &DebugEvent::Initialized), EventOutcome::Running);
        assert_eq!(model.apply_event(id, &stopped(2)), EventOutcome::Paused);
        assert!(model.paused_session().is_some());
        assert_eq!(model.paused_session().unwrap().current_thread, Some(2));
        assert_eq!(model.apply_event(id, &DebugEvent::Terminated), EventOutcome::Terminated);
        assert_eq!(model.session_count(), 0, "Terminated removes the session");
        assert!(model.live_session().is_none());
    }

    #[test]
    fn apply_event_inserts_a_missing_session_for_the_started_race() {
        let mut model = DebugModel::default();
        let id = DebugSessionId(3);
        // The Started event can beat the launch fold; the fold inserts first.
        model.apply_event(
            id,
            &DebugEvent::Started { name: "cargo run".into(), adapter: "codelldb".into(), parent: None },
        );
        assert_eq!(model.session_count(), 1);
        assert_eq!(model.live_session().unwrap().name, "cargo run");
    }

    #[test]
    fn output_events_feed_the_console_by_category() {
        let mut model = DebugModel::default();
        let id = DebugSessionId(1);
        model.apply_event(id, &DebugEvent::Output { category: "stdout".into(), output: "hello\n".into() });
        model.apply_event(id, &DebugEvent::Output { category: "telemetry".into(), output: "odd\n".into() });
        let lines = model.console.lines();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].category, DebugCategory::Stdout);
        assert_eq!(lines[0].text, "hello");
        assert_eq!(lines[1].category, DebugCategory::System, "unknown categories fall back to System");
    }

    #[test]
    fn start_failure_pushes_a_system_line() {
        let mut model = DebugModel::default();
        model.started(Err("no such command".into()));
        assert!(model.live_session().is_none());
        let lines = model.console.lines();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].category, DebugCategory::System);
        assert_eq!(lines[0].text, "no such command");
    }

    #[test]
    fn start_success_adds_the_session_once() {
        let mut model = DebugModel::default();
        let id = DebugSessionId(9);
        model.started(Ok(id));
        assert_eq!(model.session_count(), 1);
        // The event arm may have inserted it first; the fold stays idempotent.
        model.started(Ok(id));
        assert_eq!(model.session_count(), 1);
    }

    #[test]
    fn session_count_and_running_flip_with_the_session_list() {
        let mut model = DebugModel::default();
        assert!(!model.is_running());
        let id = DebugSessionId(4);
        model.apply_event(id, &DebugEvent::Initialized);
        assert!(model.is_running());
        model.apply_event(id, &stopped(1));
        assert!(model.is_running(), "paused is still live");
        model.apply_event(id, &DebugEvent::Terminated);
        assert!(!model.is_running());
    }

    #[test]
    fn repl_pure_half_pushes_history_and_echo() {
        let mut model = DebugModel::default();
        let id = DebugSessionId(2);
        model.apply_event(id, &stopped(1));
        model.sessions[0].frames = vec![super::super::session::FrameRow {
            id: 11,
            name: "main".into(),
            path: None,
            line: 3,
            column: 0,
            subtle: false,
        }];
        let request = model.submit_repl("1 + 1").expect("paused with a frame resolves");
        assert_eq!(request.session, id);
        assert_eq!(request.frame_id, 11);
        assert_eq!(request.expression, "1 + 1");
        assert_eq!(model.history.entries(), &["1 + 1".to_string()]);
        let lines = model.console.lines();
        assert_eq!(lines[0].category, DebugCategory::Input);
        assert_eq!(lines[0].text, "> 1 + 1");
    }

    #[test]
    fn repl_without_a_paused_frame_reports_nothing_to_evaluate() {
        let mut model = DebugModel::default();
        let id = DebugSessionId(5);
        model.apply_event(id, &DebugEvent::Initialized);
        assert!(model.submit_repl("x").is_none());
        // The echo and history still landed; the pane reports the miss.
        assert_eq!(model.history.entries(), &["x".to_string()]);
        assert_eq!(model.console.lines()[0].text, "> x");
        assert!(model.submit_repl("   ").is_none(), "blank input never lands");
        assert_eq!(model.history.entries().len(), 1);
    }

    #[test]
    fn variable_row_count_is_the_paused_scopes_count() {
        let mut model = DebugModel::default();
        assert_eq!(model.variable_row_count(), 0);
        let id = DebugSessionId(6);
        model.apply_event(id, &stopped(1));
        model.sessions[0].scopes = vec![
            super::super::session::ScopeRow { name: "Locals".into(), variables_reference: 1, expensive: false },
            super::super::session::ScopeRow { name: "Registers".into(), variables_reference: 2, expensive: true },
        ];
        assert_eq!(model.variable_row_count(), 2);
    }

    #[test]
    fn fold_refreshed_replaces_a_live_session_only() {
        let mut model = DebugModel::default();
        let id = DebugSessionId(8);
        model.apply_event(id, &stopped(1));
        let mut refreshed = DebugSession::starting(id);
        refreshed.state = SessionState::Paused { thread: 1, reason: "breakpoint".into() };
        refreshed.frames = vec![super::super::session::FrameRow {
            id: 21,
            name: "handler".into(),
            path: None,
            line: 9,
            column: 0,
            subtle: false,
        }];
        model.fold_refreshed(refreshed);
        assert_eq!(model.paused_session().unwrap().frames[0].name, "handler");
        // A refresh for a session that ended meanwhile is dropped.
        let mut late = DebugSession::starting(DebugSessionId(99));
        late.state = SessionState::Running;
        model.fold_refreshed(late);
        assert_eq!(model.session_count(), 1);
    }

    #[test]
    fn status_keys_cover_every_state() {
        assert_eq!(status_key(&SessionState::Starting), "Starting debug session…");
        assert_eq!(status_key(&SessionState::Running), "Running");
        assert_eq!(status_key(&SessionState::Paused { thread: 1, reason: String::new() }), "Paused");
        assert_eq!(status_key(&SessionState::Terminated), "Ended");
        assert_eq!(status_key(&SessionState::Failed("boom".into())), "Failed");
    }
}
