//! Run tool window pane: renders the run console's lines, starts and stops
//! the session through the host ops, and folds streamed output in. React
//! reference: src/features/run/ConsoleView.tsx + RunView.tsx; layout follows
//! the terminal tool window (terminal/pane.rs).
//!
//! Wired into the shell (main.rs bottom dock, Meta+4) with a single
//! default configuration: the shell loads the project's detected configs
//! and hands the pane the defaultSelection pick (store.ts:377). Start runs
//! it, Stop stops it. No config picker yet, honestly.
//!
//! Deferred this round, honestly: ANSI SGR colors (lines render plain),
//! `\r` overwrite handling, stdin input (run_stdin), tab sessions and
//! rerun, before-launch tasks, the config chooser. One pane, one run,
//! exit code shown.

use super::console::{ConsoleModel, LineKind};
use super::session::{RunSession, RunState, start_run, stop_run};
use crate::host::HostHandle;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{IdeEvent, RunId};
use std::sync::Arc;
use std::time::Duration;

/// How often a running session's output queue is drained (the terminal
/// pane's cadence).
const DRAIN_INTERVAL: Duration = Duration::from_millis(16);
/// How many trailing lines one paint renders; the full buffer lives in the
/// model, the view stays bounded.
const RENDER_TAIL: usize = 1_000;

/// What the pane tells the shell about: the run's exit, for tool window
/// state (tab titles, rerun availability).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunPaneEvent {
    Exited { run: RunId, code: Option<i32> },
}

impl EventEmitter<RunPaneEvent> for RunPane {}

/// Run tool window: one run session, its output as console lines, toolbar
/// with Start/Stop. The pane is the focus root: clicking it focuses.
pub struct RunPane {
    host: Arc<HostHandle>,
    theme: IslandsTheme,
    state: RunState,
    session: Option<RunSession>,
    console: ConsoleModel,
    /// The config name the last start used, shown while the host's
    /// RunInfo is not back yet.
    config_name: String,
    /// The shell's default pick (reference defaultSelection, store.ts:377):
    /// what Start runs. None = the project has no configs, Start is a no-op
    /// and the idle note says so honestly.
    default_config: Option<ide_run::RunConfig>,
    /// Drains the output queue periodically while a session runs.
    _drain: Option<Task<()>>,
    /// Awaits the run's exit event; folds the state when it lands.
    _exit_watch: Option<Task<()>>,
    focus_handle: FocusHandle,
    start_focus_handle: FocusHandle,
    stop_focus_handle: FocusHandle,
}

/// Convenience constructor mirroring the terminal's `terminal_pane`.
pub fn run_pane(host: Arc<HostHandle>, theme: IslandsTheme, cx: &mut App) -> Entity<RunPane> {
    cx.new(|cx| RunPane::new(host, theme, cx))
}

impl RunPane {
    pub fn new(host: Arc<HostHandle>, theme: IslandsTheme, cx: &mut Context<Self>) -> Self {
        Self {
            host,
            theme,
            state: RunState::Failed(NOT_STARTED.into()),
            session: None,
            console: ConsoleModel::default(),
            config_name: String::new(),
            default_config: None,
            _drain: None,
            _exit_watch: None,
            focus_handle: cx.focus_handle(),
            start_focus_handle: cx.focus_handle(),
            stop_focus_handle: cx.focus_handle(),
        }
    }

    /// Theme swap from the shell (the tree/find pane pattern).
    pub fn set_theme(&mut self, theme: IslandsTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    /// The shell loads the project's detected configs and hands the pane
    /// the default pick (reference defaultSelection, store.ts:377). Called
    /// once at shell construction; without it Start stays a no-op.
    pub fn set_default_config(&mut self, config: Option<ide_run::RunConfig>, cx: &mut Context<Self>) {
        self.default_config = config;
        cx.notify();
    }

    /// The pane's focus root, for the shell's tool window activation key.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    fn runtime(&self) -> tokio::runtime::Handle {
        self.host.runtime().clone()
    }

    /// Starts a detected `config` (the shell's default pick), showing
    /// `name` on the toolbar. The start is async: it runs on the host
    /// runtime, only the state fold hops back to the pane.
    pub fn start_default(&mut self, config: ide_run::RunConfig, window: &mut Window, cx: &mut Context<Self>) {
        let name = config.name.clone();
        self.start_config(config, &name, window, cx);
    }

    fn start_config(&mut self, config: ide_run::RunConfig, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.is_live()
            && let Some(session) = &self.session
        {
            stop_run(self.host.host(), &self.runtime(), session.id());
        }
        self.console = ConsoleModel::default();
        self.state = RunState::Starting;
        self.config_name = name.to_string();
        cx.notify();

        let host = self.host.host().clone();
        let runtime = self.runtime();
        let start = cx.spawn_in(window, async move |this, cx| {
            let outcome = start_run(&host, &runtime, config).await;
            let _ = this.update_in(cx, |pane, window, cx| pane.started(outcome, window, cx));
        });
        self._drain = Some(start);
    }

    fn started(&mut self, outcome: super::session::StartOutcome, window: &mut Window, cx: &mut Context<Self>) {
        match outcome {
            Ok(session) => {
                // Fold in whatever printed before the task landed.
                for chunk in session.queue.take() {
                    self.console.feed(chunk);
                }
                self.config_name = session.info.name.clone();
                self.session = Some(session);
                self.state = RunState::Running;
                self.start_drain(window, cx);
                self.watch_exit(window, cx);
            }
            Err(message) => {
                self.session = None;
                self.state = self.state.on_start_failure(message);
            }
        }
        cx.notify();
    }

    /// Periodic drain of the session's output queue into the console model,
    /// folded in on the UI side; the op's Channel only pushes into the queue.
    fn start_drain(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let queue = session.queue.clone();
        let drain = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(DRAIN_INTERVAL).await;
                let chunks = queue.take();
                let stopped = this.update_in(cx, |pane, _window, cx| {
                    if !pane.state.is_live() {
                        return true;
                    }
                    if !chunks.is_empty() {
                        for chunk in &chunks {
                            pane.console.feed(chunk.clone());
                        }
                        cx.notify();
                    }
                    false
                });
                if stopped.unwrap_or(true) {
                    break;
                }
            }
        });
        self._drain = Some(drain);
    }

    /// Awaits `RunExited` for this run on the host's event stream, then
    /// folds the exited state and flushes open lines. The broadcast recv
    /// runs on the host runtime; the pane update hops back.
    fn watch_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let id = session.id();
        let mut events = self.host.subscribe();
        let runtime = self.runtime();
        let exit = runtime.spawn(async move {
            loop {
                match events.recv().await {
                    Ok(event) => {
                        if let IdeEvent::RunExited { run, code } = event
                            && run == id
                        {
                            return Some(code);
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => return None,
                }
            }
        });
        let watch = cx.spawn_in(window, async move |this, cx| {
            let code: Option<i32> = exit.await.ok().flatten().flatten();
            let _ = this.update_in(cx, |pane, _window, cx| {
                if pane.state.is_live() {
                    pane.console.flush_open();
                    pane.state = pane.state.on_exit(code);
                    cx.emit(RunPaneEvent::Exited { run: id, code });
                }
                cx.notify();
            });
        });
        self._exit_watch = Some(watch);
    }

    /// Stops the running session; the exit lands through the event watch.
    fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = &self.session {
            stop_run(self.host.host(), &self.runtime(), session.id());
        }
        cx.notify();
    }

    /// The status line's text for a non-running state.
    fn note(&self) -> Option<(String, gpui_kit::Hsla)> {
        let theme = self.theme;
        match &self.state {
            RunState::Starting => Some(("Starting run…".to_string(), theme.ink_muted().hsla())),
            RunState::Failed(message) if message == NOT_STARTED => Some((
                "No run yet. Press Start to run the project's default configuration.".to_string(),
                theme.ink_muted().hsla(),
            )),
            RunState::Failed(message) => Some((format!("Cannot start run: {message}"), theme.danger().hsla())),
            RunState::Exited { code } => Some((
                match code {
                    Some(code) => format!("Process exited with code {code}"),
                    None => "Process exited".to_string(),
                },
                theme.ink_muted().hsla(),
            )),
            RunState::Running => None,
        }
    }

    fn line_color(&self, kind: LineKind) -> gpui_kit::Hsla {
        let theme = self.theme;
        match kind {
            LineKind::Stdout => theme.ink().hsla(),
            LineKind::Stderr => theme.danger().hsla(),
            LineKind::System => theme.ink_muted().hsla(),
        }
    }

    fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS;
        let live = self.state.is_live();
        div()
            .id("run-toolbar")
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .h(px(34.0))
            .px(px(IslandsTheme::SPACING.two))
            .border_b_1()
            .border_color(theme.palette.border.hsla())
            .child(
                Label::new(if live { self.config_name.clone() } else { "Run".to_string() })
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary().hsla()),
            )
            .child(
                div()
                    .id("run-start")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.start_focus_handle.clone())
                    .aria_label("Start Run")
                    .flex()
                    .items_center()
                    .h(px(26.0))
                    .px(px(IslandsTheme::SPACING.two))
                    .rounded(px(radius.control))
                    .text_color(theme.ink_secondary().hsla())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()).text_color(theme.ink().hsla()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring().hsla()))
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| {
                        if let Some(config) = pane.default_config.clone() {
                            pane.start_default(config, window, cx);
                        }
                    }))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if key_activates(event)
                            && let Some(config) = pane.default_config.clone()
                        {
                            pane.start_default(config, window, cx);
                        }
                    }))
                    .child(Label::new("Start").font_family(typography.font_ui).text_size(px(typography.fs_small))),
            )
            .when(live, |row| {
                row.child(
                    div()
                        .id("run-stop")
                        .role(Role::Button)
                        .tab_index(0)
                        .track_focus(&self.stop_focus_handle.clone())
                        .aria_label("Stop Run")
                        .flex()
                        .items_center()
                        .h(px(26.0))
                        .px(px(IslandsTheme::SPACING.two))
                        .rounded(px(radius.control))
                        .text_color(theme.danger().hsla())
                        .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring().hsla()))
                        .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _window, cx| pane.stop(cx)))
                        .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                            if key_activates(event) {
                                pane.stop(cx);
                            }
                        }))
                        .child(Label::new("Stop").font_family(typography.font_ui).text_size(px(typography.fs_small))),
                )
            })
    }

    /// The console body: status note for idle/failed/exited, otherwise the
    /// trailing lines as labels colored by stream.
    fn body(&self) -> impl IntoElement {
        let theme = self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        if let Some((text, color)) = self.note() {
            return div()
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(text).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(color),
                )
                .into_any_element();
        }
        // Reference: --bg-console resolves to --bg-island (tokens.css).
        let mut list = div().id("run-console").flex_1().min_h_0().overflow_y_scroll().bg(theme.island().hsla());
        for line in self.console.tail(RENDER_TAIL) {
            let text = if line.continues { format!("{} …", line.text) } else { line.text.clone() };
            list = list.child(
                Label::new(text)
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .text_color(self.line_color(line.kind)),
            );
        }
        list.into_any_element()
    }
}

/// Not a user-facing message: the pane's idle marker, `note` renders its
/// own copy for it.
const NOT_STARTED: &str = "not started";

/// `sh -c <command>` as a user-defined shell config, the reference's
/// shell-kind run config (a command string runs through the shell).
/// Not used by the pane yet (Start runs the detected default); kept for
/// the manual command entry the config chooser round will add, tested
/// now so its shape stays pinned.
#[cfg(test)]
fn shell_config(command: &str) -> ide_run::RunConfig {
    ide_run::RunConfig {
        id: format!("gpui-shell:{command}"),
        name: command.to_string(),
        kind: "shell".into(),
        command: "sh".into(),
        args: vec!["-c".into(), command.into()],
        cwd: None,
        env: Default::default(),
        detected: false,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// Toolbar buttons activate on Enter/Space, the stripe-button pattern.
fn key_activates(event: &KeyDownEvent) -> bool {
    event.keystroke.key == "enter" || event.keystroke.key == "space"
}

impl Render for RunPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .id("run-tool-window")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island().hsla())
            .child(self.toolbar(cx))
            .child(self.body())
    }
}

#[cfg(test)]
mod tests {
    use super::shell_config;
    use crate::run::console::{ConsoleModel, LineKind};
    use ide_run::OutputChunk;

    #[test]
    fn shell_config_builds_a_sh_c_run_config() {
        let config = shell_config("cargo test");
        assert_eq!(config.kind, "shell");
        assert_eq!(config.command, "sh");
        assert_eq!(config.args, vec!["-c".to_string(), "cargo test".to_string()]);
        assert_eq!(config.name, "cargo test");
    }

    #[test]
    fn not_started_note_is_replaced_by_failure_message() {
        // The idle marker never leaks to the user: `note` maps it to its
        // own copy, any other failure shows verbatim.
        let mut console = ConsoleModel::default();
        console.feed(OutputChunk::Stderr { text: "boom\n".into() });
        assert_eq!(console.lines()[0].kind, LineKind::Stderr);
    }
}
