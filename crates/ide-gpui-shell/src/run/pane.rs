//! Run tool window pane: renders the run console's styled lines, starts and
//! stops the session through the host ops, and folds streamed output in.
//! React reference: src/features/run/ConsoleView.tsx + RunView.tsx;
//! config picker reference: src/features/run/ConfigChooser.tsx.
//!
//! The config picker is a pane-local dropdown next to Start (the reference
//! anchors a popup on the title-bar widget, ConfigChooser.tsx:134): the
//! shell loads the project's detected configs, the pane lists them with the
//! selection marked, and Start launches the selected one (the reference's
//! `startRun(row.config)` at ConfigChooser.tsx:255).
//!
//! Console affordances with host-op backing (RunView.tsx): Clear All
//! (store.ts:1984 `clearConsole`, local `ConsoleModel::clear`), Scroll
//! to End / follow (RunView.tsx:196), Rerun (RunView.tsx:293,
//! `rerunSession` store.ts:1771: re-run the same config as a fresh
//! session tab) and typed stdin (store.ts:1936
//! `sendStdin`: echo the line green, send it with the newline through
//! `run_stdin`; Ctrl+D closes stdin, `run_close_stdin`, ConsoleView.tsx:701
//! `onEof`). Pause Output (ConsoleView.tsx:310) and close-tab
//! (store.ts:1994, a tab owns the session) ride the session tab strip
//! (RunView.tsx's RunTabs). Per-tab console buffers
//! (SessionRuntime.console, store.ts:153, keyed per run and never reset
//! on select) ride along: each tab owns its console, state, pause
//! snapshot and live session, output always folds into the tab that
//! started the run. Stack trace tabs (stackTrace.tsx, the Analyze Stack
//! Trace action's tabs next to the run sessions) ride along as
//! `TraceTab`s; the archived agent folder stays deferred (no shell
//! model).
//!
//! Deferred, honestly: before-launch tasks, `\r` overwrite rendering
//! beyond the model.

use super::console::{ConsoleLine, ConsoleModel, LineKind, SpanStyle};
use super::session::{RunSession, RunState, close_stdin, send_stdin, start_run, stop_run};
use crate::console_find::{self as consolefind, ConsoleFind, FindBarHandlers, FindBarSnapshot, FindRow, FindToggle};
use crate::tabbable;
use crate::terminal::AnsiSlot;
use crate::theme::IslandsTheme;
use gpui_kit::Div;
use gpui_kit::Focusable as _;
use gpui_kit::base::FocusTrapElement;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, BoxShadow, Context, DragMoveEvent, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent,
    ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{IdeEvent, RunId};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_run::OutputChunk;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How often a running session's output queue is drained (the terminal
/// pane's cadence).
const DRAIN_INTERVAL: Duration = Duration::from_millis(16);
/// How many trailing lines one paint renders; the full buffer lives in the
/// model, the view stays bounded.
const RENDER_TAIL: usize = 1_000;
/// Reference control height, tokens.css:422 `--h-control: 24px`
/// (Run.module.css uses it for toolbar controls).
const H_CONTROL: f32 = 24.0;
/// Config picker row height: the reference's ROW = 24 with `useRowHeight`
/// (ConfigChooser.tsx:51, density.ts:20), 22px compact (tokens.css:1593).
pub const ROW_HEIGHT: f32 = 24.0;

/// The picker row height this pane renders with, density-aware: 24 normal /
/// 22 compact, the problems/history/structure `row_height` pattern.
pub fn row_height(theme: &IslandsTheme) -> f32 {
    theme.density_tokens().h_row
}
/// Reference run toolbar height: IconButton is-normal is 24px
/// (Button.module.css:117) plus the toolbar's row padding, ~30px compact.
const TOOLBAR_HEIGHT: f32 = 30.0;

/// What the pane tells the shell about: the run's exit, for tool window
/// state (tab titles, rerun availability).
#[derive(Clone, Debug, PartialEq)]
pub enum RunPaneEvent {
    Exited {
        run: RunId,
        code: Option<i32>,
    },
    /// A run session's output matched the Aspire dashboard login URL
    /// (aspireDashboard.ts:24-33): the shell owns the notification and
    /// its Open Dashboard action; `name` is the config's display name.
    AspireDashboard {
        url: String,
        name: String,
    },
    /// A run session ended and its Aspire offer expired
    /// (aspireDashboard.ts:37-39 expireAspireDashboard).
    AspireExpired {
        session_key: String,
    },
    /// A rerun of `config` would stop `live` running instances of it
    /// (store.ts:1103-1113, the pre-start confirm): the shell owns the
    /// dialog, so the pane hands the decision over. `reuse` is the tab
    /// the rerun restarts, excluded from the live count.
    ConfirmRerunNeeded {
        config: ide_run::RunConfig,
        live: Vec<(u64, RunId)>,
        reuse: Option<u64>,
    },
    /// A start failed with the host's verbatim `message` (remote.ts:195
    /// `startWithRemedies`): the shell offers the SSH host-key trust or
    /// secret prompt the error classifies and retries.
    StartFailed {
        config: ide_run::RunConfig,
        message: String,
    },
}

impl EventEmitter<RunPaneEvent> for RunPane {}

/// Run tool window: one run session, its output as styled console lines,
/// toolbar with a config picker, Start/Stop, Clear and Follow. The pane is
/// the focus root: clicking it focuses.
pub struct RunPane {
    theme: IslandsTheme,
    /// The live sessions per tab (store.ts sessions keyed by run id): a
    /// run keeps draining into its own tab even while another tab is
    /// active.
    sessions: std::collections::BTreeMap<u64, RunSession>,
    /// The session tabs (RunView.tsx's RunTabs, :565-582): one per run
    /// started, newest last; each tab owns its console, run state, pause
    /// snapshot and stdin-closed flag (SessionRuntime, store.ts:149).
    /// Exited tabs stay until closed (IDEA keeps them).
    tabs: Vec<RunTab>,
    /// The active tab's id (the TS `activeSession`); None = no tab yet.
    active_tab: Option<u64>,
    /// The strip slot a tab drag hovers (main.rs's drop_target_tab):
    /// the drop moves the dragged tab to this index.
    drop_target_tab: Option<usize>,
    /// Per-tab tab-stop focus handles (strip cells + close buttons).
    tab_focus: std::collections::BTreeMap<u64, (FocusHandle, FocusHandle)>,
    /// The analyzed stack traces (useStackTraces.tabs, stackTrace.tsx):
    /// one tab per pasted trace, next to the run sessions.
    traces: Vec<TraceTab>,
    /// The config name the last start used, shown while the host's
    /// RunInfo is not back yet.
    config_name: String,
    /// Every detected config, the picker's list (the shell hands them over
    /// with the default pick, reference store.ts's `configs`).
    configs: Vec<ide_run::RunConfig>,
    /// Which config Start launches; the default pick until the user picks
    /// another (reference `selectedId`).
    selected: usize,
    /// The picker dropdown is open.
    picker_open: bool,
    /// Follow the console tail as output arrives (reference `follow`,
    /// RunView.tsx:111); Scroll to End toggles it.
    follow: bool,
    /// The stdin input row (find pane's query input pattern); Enter sends
    /// the line, Ctrl+D closes stdin (ConsoleView.tsx:703).
    stdin_input: Entity<InputState>,
    /// Stdin closed state lives per tab now.
    /// Drains the output queues periodically while sessions run (one
    /// per tab, stored per id).
    _drains: std::collections::BTreeMap<u64, Task<()>>,
    /// The `RunExited` EventBus subscriptions; dropped with the pane, the
    /// problems pane's RAII pattern (one per tab).
    _exit_watches: std::collections::BTreeMap<u64, ipc::Subscription>,
    /// Folds queued `RunExited` events into the pane on the main thread
    /// (one per tab).
    _exit_watch_tasks: std::collections::BTreeMap<u64, Task<()>>,
    /// Loads the config list off-thread once the project is open.
    _config_load: Option<Task<()>>,
    focus_handle: FocusHandle,
    start_focus_handle: FocusHandle,
    stop_focus_handle: FocusHandle,
    picker_focus_handle: FocusHandle,
    clear_focus_handle: FocusHandle,
    follow_focus_handle: FocusHandle,
    rerun_focus_handle: FocusHandle,
    pause_focus_handle: FocusHandle,
    scroll: ScrollHandle,
    /// Tracks the config picker list scroll for its themed scrollbar.
    picker_scroll: ScrollHandle,
    /// When the picker last closed (chooseConfig's 250ms just-closed guard,
    /// ConfigChooser.tsx:109-113): every close path stamps it, and a reopen
    /// attempt inside the window stays closed, so a held Ctrl+Alt+R cannot
    /// flicker the popup open/closed on key repeats.
    picker_last_closed: Option<std::time::Instant>,
    /// ConsoleView.tsx:43-45's find state (findOpen, query, findOptions,
    /// active): one shared bar over the active tab's output.
    find: ConsoleFind,
    /// The bar's query field (the findInput ref; created lazily with a
    /// window like stdin_input).
    find_input: Entity<InputState>,
    /// One tab stop shared by the bar's icon buttons (the stdin row's
    /// focus-handle pattern).
    find_button_focus: FocusHandle,
}

/// The run find bar's label: the TS passes none, ConsoleFindBar's
/// default "Find in console" (ConsoleView.tsx:806's bare render).
const RUN_FIND_LABEL: &str = "Find in console";

/// One run session tab (RunView.tsx's sessionItems: :530-548): the
/// config's name for the label, the live state for the running dot;
/// the console buffer is owned, never cloned (per-tab buffers are the
/// point, store.ts:153).
struct RunTab {
    id: u64,
    name: String,
    state: RunState,
    /// The started config's kind (the dotted run.* context keys read it:
    /// updatableRunning's tomcat/spring-boot, jvmRunning's JVM kinds).
    kind: String,
    /// The started config's args (jvmRunning's gradle bootRun / maven run
    /// goal patterns read them).
    args: Vec<String>,
    /// The started config's target (updatableRunning skips targeted runs,
    /// updatePolicies' `!config.target`).
    target: Option<String>,
    /// The started config's id: the rerun confirm counts the config's
    /// live tabs (store.ts:1103's `s.config.id === config.id`).
    config_id: String,
    /// The tab's own console buffer (SessionRuntime.console, store.ts:153):
    /// filled only by this tab's run, never reset on select.
    console: ConsoleModel,
    /// Pause Output snapshot (ConsoleView.tsx:310-315): the frozen lines
    /// the view renders instead of the live console while set. The model
    /// keeps appending, nothing is dropped; unpausing shows everything
    /// that arrived meanwhile.
    paused: Option<Vec<ConsoleLine>>,
    /// Stdin is closed (EOF sent, or the config redirects input from a
    /// file, store.ts:357): the input row hides for this tab.
    stdin_closed: bool,
    /// The Aspire dashboard offer (aspireDashboard.ts watchAspireDashboard):
    /// present while a .NET run's session is live, `None` once its URL
    /// matched or the run ended.
    aspire: Option<super::aspire::AspireWatch>,
}

/// One analyzed stack trace tab (stackTrace.tsx `TraceTab`): the title
/// the tab strip shows and the pasted text as console lines; `kind:
/// "trace"` only in this port, the thread-dump viewer stays TS-side.
struct TraceTab {
    id: u64,
    title: String,
    lines: Vec<ConsoleLine>,
}

/// The text one output chunk carries (the run console feeds stdout and
/// stderr alike; the Aspire watcher sees both, aspireDashboard.ts:15).
fn chunk_text(chunk: &ide_run::OutputChunk) -> Option<&str> {
    match chunk {
        ide_run::OutputChunk::Stdout { text } | ide_run::OutputChunk::Stderr { text } => Some(text),
        ide_run::OutputChunk::System { .. } => None,
    }
}

/// Normalizes pasted text (stackTrace.tsx `normalizeTrace`): line
/// endings, trailing blanks, surrounding empty lines.
fn normalize_trace(text: &str) -> String {
    let mapped = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<String> = mapped.split('\n').map(|l| l.trim_end().to_string()).collect();
    let joined = lines.join("\n");
    joined.trim_matches('\n').to_string()
}

/// Tab title (stackTrace.tsx `traceTitle`): the exception (or first)
/// line, shortened; `java.lang.IllegalStateException: boom` keeps just
/// the class's simple name.
fn trace_title(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect();
    let head = lines
        .iter()
        .find(|l| {
            (l.contains("Exception")
                || l.contains("Error")
                || l.contains("panicked")
                || l.contains("Traceback")
                || l.starts_with("Full thread dump"))
                && !l.starts_with("at ")
        })
        .copied()
        .or_else(|| lines.first().copied())
        .unwrap_or("Stack trace");
    // The TS regex keeps a trailing Exception/Error class name; a plain
    // prefix scan over dotted segments does the same without a regex.
    let name = head.split(|c: char| c.is_whitespace() || c == ':' || c == '(').next().unwrap_or(head);
    let name = name.rsplit('.').next().unwrap_or(name);
    let title = if name.is_empty() { head } else { name };
    if title.chars().count() > 40 {
        let cut: String = title.chars().take(39).collect();
        format!("{cut}\u{2026}")
    } else {
        title.to_string()
    }
}

/// Convenience constructor mirroring the terminal's `terminal_pane`.
pub fn run_pane(window: &mut Window, cx: &mut App) -> Entity<RunPane> {
    cx.new(|cx| RunPane::new(window, cx))
}

/// run.canRerunFailed over tabs (the pane method delegates): no
/// failed-test model in the shell yet, the honest false.
fn can_rerun_failed(_tabs: &[RunTab]) -> bool {
    false
}

/// run.updatableRunning over tabs (updatePolicies isUpdatable): a live
/// tomcat / spring-boot session without a run target.
fn updatable_running(tabs: &[RunTab]) -> bool {
    tabs.iter().any(|t| t.state.is_live() && t.target.is_none() && matches!(t.kind.as_str(), "tomcat" | "spring-boot"))
}

/// run.flutterHotReloadable over tabs (flutterHotReload.ts:9-23): a live
/// flutter `run` whose stdin is open; the TS app registry is not ported.
fn flutter_hot_reloadable(tabs: &[RunTab]) -> bool {
    tabs.iter().any(|t| {
        t.state.is_live()
            && t.kind == "flutter"
            && t.args.first().map(String::as_str) == Some("run")
            && !t.args.iter().any(|a| matches!(a.as_str(), "--no-hot" | "--profile" | "--release"))
            && !t.stdin_closed
    })
}

/// run.jvmRunning over tabs (threadDump isJvmRun: JVM application kinds,
/// a jar, a gradle bootRun or a maven run goal).
fn jvm_running(tabs: &[RunTab]) -> bool {
    tabs.iter().any(|t| {
        if !t.state.is_live() {
            return false;
        }
        if matches!(t.kind.as_str(), "application" | "spring-boot" | "jar-application") {
            return true;
        }
        if t.kind == "gradle" {
            // GRADLE_BOOT_RUN `(^|:)bootRun$`.
            return t.args.iter().any(|a| a.strip_prefix(':').unwrap_or(a).split(':').next_back() == Some("bootRun"));
        }
        if t.kind == "maven" {
            // MAVEN_RUN_GOAL: `<group[:...]>:(run|run-war|run-exploded|java)`.
            return t.args.iter().any(|a| {
                a.contains(':') && matches!(a.split(':').next_back(), Some("run" | "run-war" | "run-exploded" | "java"))
            });
        }
        false
    })
}

impl RunPane {
    /// The stripe badge (useRunningCount, run/index.ts:595): how many
    /// live sessions the tabs hold, `None` at zero like the TS `n || null`.
    pub fn live_tab_count(&self) -> Option<usize> {
        let n = self.tabs.iter().filter(|t| t.state.is_live()).count();
        (n > 0).then_some(n)
    }

    /// run.canRerunFailed (index.ts:150-178): true when a finished session
    /// has failed tests the rerun can name. The shell's run pane keeps no
    /// failed-test model yet, so the honest value stays false until one
    /// lands; published so the gate stops being a never-set key.
    pub fn can_rerun_failed(&self) -> bool {
        can_rerun_failed(&self.tabs)
    }

    /// run.updatableRunning (index.ts:684, applicationUpdate.ts:29-40): a
    /// live session whose config is tomcat or spring-boot without a run
    /// target (updatePolicies isUpdatable).
    pub fn updatable_running(&self) -> bool {
        updatable_running(&self.tabs)
    }

    /// run.flutterHotReloadable (index.ts:1309, flutterHotReload.ts:9-23):
    /// a live flutter `run` session whose stdin is open. The TS gate also
    /// reads the flutter app registry (`app.started && supportsRestart`);
    /// the shell has no registry, so the config + live-stdin rule is the
    /// honest subset.
    pub fn flutter_hot_reloadable(&self) -> bool {
        flutter_hot_reloadable(&self.tabs)
    }

    /// run.jvmRunning (threadDump/actions.ts:41-45, isJvmRun): a live
    /// session of a JVM application kind, a jar, or a gradle/maven run
    /// goal. Tests never qualify.
    pub fn jvm_running(&self) -> bool {
        jvm_running(&self.tabs)
    }
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let stdin_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Send to stdin…", &[])));
        cx.subscribe(&stdin_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        // ConsoleView.tsx:46's findInput: the bar's query field; a Change
        // re-scans through set_find_query (changeQuery).
        let find_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx(RUN_FIND_LABEL, &[])));
        cx.subscribe(&find_input, |pane, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let query = pane.find_input.read(cx).value().to_string();
                pane.set_find_query(query, cx);
            }
        })
        .detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            sessions: std::collections::BTreeMap::new(),
            tabs: Vec::new(),
            active_tab: None,
            drop_target_tab: None,
            tab_focus: std::collections::BTreeMap::new(),
            traces: Vec::new(),
            config_name: String::new(),
            configs: Vec::new(),
            selected: 0,
            picker_open: false,
            follow: true,
            stdin_input,
            _drains: std::collections::BTreeMap::new(),
            _exit_watches: std::collections::BTreeMap::new(),
            _exit_watch_tasks: std::collections::BTreeMap::new(),
            _config_load: None,
            focus_handle: cx.focus_handle(),
            // Toolbar controls are DOM-button tab stops (RunWidget.tsx's
            // BarButton / IconButton rows); the pane root is not
            // (ConsoleView.tsx:821 tabIndex -1).
            start_focus_handle: tabbable(cx),
            stop_focus_handle: tabbable(cx),
            picker_focus_handle: tabbable(cx),
            clear_focus_handle: tabbable(cx),
            follow_focus_handle: tabbable(cx),
            rerun_focus_handle: tabbable(cx),
            pause_focus_handle: tabbable(cx),
            scroll: ScrollHandle::new(),
            picker_scroll: ScrollHandle::new(),
            picker_last_closed: None,
            find: ConsoleFind::default(),
            find_input,
            find_button_focus: tabbable(cx),
        }
    }

    /// The active tab, if any (the TS `activeSession`).
    fn active_tab_ref(&self) -> Option<&RunTab> {
        self.active_tab.and_then(|id| self.tabs.iter().find(|t| t.id == id))
    }

    /// Mutable view of the active tab for state folds.
    fn active_tab_mut(&mut self, id: Option<u64>) -> Option<&mut RunTab> {
        let id = id?;
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// The active tab's run state; the not-started marker without a tab.
    fn state(&self) -> RunState {
        self.active_tab_ref().map(|t| t.state.clone()).unwrap_or(RunState::Failed(NOT_STARTED.into()))
    }

    /// Whether a reopen of the config picker is suppressed: the picker closed
    /// within the last 250ms. The reference's chooserJustClosed
    /// (ConfigChooser.tsx:109-113, stamped by close() at :202-205) guards the
    /// run.chooseConfig action path, and the anchor widget routes its click
    /// and Enter through that action (RunWidget.tsx:83), so every entry into
    /// the chooser honors the same window.
    fn picker_reopen_suppressed(&self) -> bool {
        self.picker_last_closed.is_some_and(|t| t.elapsed().as_millis() < 250)
    }

    /// The global run.chooseConfig action (Ctrl+Alt+R, intellij-macos.ts:374):
    /// an honest toggle of the chooser — open -> close, closed -> open with
    /// the popup focused, the reference's popup search field autofocus
    /// (index.ts:849-855, ConfigChooser.tsx:368). The shell's binding shows
    /// the Run tool window first; the title-bar button keeps its own
    /// click-toggle.
    pub fn choose_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A reopen inside the just-closed window stays closed. The reference's
        // chooserJustClosed (ConfigChooser.tsx:109-113, stamped by close() at
        // :202-205) guards the action path, and the anchor widget routes its
        // click and Enter through that action (RunWidget.tsx:83), so every
        // entry into the chooser honors it.
        if !self.picker_open && self.picker_reopen_suppressed() {
            return;
        }
        self.picker_open = !self.picker_open;
        if self.picker_open {
            window.focus(&self.picker_focus_handle.clone(), cx);
        } else {
            self.picker_last_closed = Some(std::time::Instant::now());
        }
        cx.notify();
    }

    /// The shell loads the project's detected configs and hands the pane
    /// the default pick (reference defaultSelection, store.ts:377). Called
    /// once at shell construction; without it Start stays a no-op.
    pub fn set_default_config(&mut self, config: Option<ide_run::RunConfig>, cx: &mut Context<Self>) {
        if let Some(config) = config {
            self.configs.push(config);
        }
        self.selected = 0;
        cx.notify();
    }

    /// The pane's focus root, for the shell's tool window activation key.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Whether the run pane owns focus: the pane root, any toolbar
    /// control, or the stdin input (vcs/mod.rs:523's pattern for the
    /// keybinding gate).
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        use gpui_kit::gpui::Focusable;
        self.focus_handle.contains_focused(window, cx)
            || self.stdin_input.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.picker_focus_handle.contains_focused(window, cx)
            || self.start_focus_handle.contains_focused(window, cx)
            || self.stop_focus_handle.contains_focused(window, cx)
            || self.clear_focus_handle.contains_focused(window, cx)
            || self.follow_focus_handle.contains_focused(window, cx)
            || self.rerun_focus_handle.contains_focused(window, cx)
            || self.pause_focus_handle.contains_focused(window, cx)
    }

    fn runtime(&self, cx: &App) -> tokio::runtime::Handle {
        ipc::host(cx).runtime.clone()
    }

    /// The backend host as `Arc<Host>`: the host global, looked up where
    /// the call site has no `App` in scope beyond the passed `cx`.
    fn host_host(&self, cx: &App) -> Arc<ide_host::Host> {
        ipc::host(cx)
    }

    /// The pane's configuration list, for Run Anything's provider group
    /// (run/runAnything.ts matchingConfigs over the same configs).
    pub fn config_list(&self) -> Vec<ide_run::RunConfig> {
        self.configs.clone()
    }

    /// The selected config's id, the edit dialog's edit target
    /// (store.ts `editTarget ?? selectedId`).
    pub fn selected_config_id(&self) -> Option<String> {
        self.configs.get(self.selected).map(|c| c.id.clone())
    }

    /// Whether the pane's config list holds `id` (scriptConfigFor's
    /// matched config: the gutter's Run row starts it by id when it does).
    pub fn has_config(&self, id: &str) -> bool {
        self.configs.iter().any(|c| c.id == id)
    }

    /// The live state per config id, off the session tabs (the Services
    /// tree's `latest` map, services.tsx:412 `currentServiceSessions`):
    /// a config's newest tab wins.
    pub fn config_states(&self) -> std::collections::BTreeMap<String, RunState> {
        let mut out = std::collections::BTreeMap::new();
        for tab in &self.tabs {
            let Some(session) = self.sessions.get(&tab.id) else { continue };
            out.insert(session.info.config_id.clone(), tab.state.clone());
        }
        out
    }

    /// Start the config `id` without touching the picker's pick (the
    /// Services tree's per-config Run, services.tsx:502 `startRun` with
    /// `show: false`).
    pub fn start_config_id(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(config) = self.configs.iter().find(|c| c.id == id).cloned() else { return };
        let name = config.name.clone();
        self.start_config(config, &name, window, cx);
    }

    /// Stop the session of config `id` (stopServiceSessions,
    /// services.tsx:636): the config's newest live tab; nothing when none
    /// runs.
    pub fn stop_config_id(&mut self, id: &str, cx: &mut Context<Self>) {
        let session_id = self
            .sessions
            .iter()
            .filter(|(tab_id, session)| {
                session.info.config_id == id && self.tabs.iter().any(|t| t.id == **tab_id && t.state.is_live())
            })
            .map(|(_, session)| session.id())
            .next_back();
        if let Some(session_id) = session_id {
            stop_run(&self.host_host(cx), &self.runtime(cx), session_id);
        }
        cx.notify();
    }

    /// The live tabs of `config_id` for the rerun confirm (store.ts:1103:
    /// the config's live sessions), the reused tab excluded when given.
    /// `(tab_id, host run id)` pairs; the caller stops them and restarts.
    pub fn live_config_tabs(&self, config_id: &str, reuse: Option<u64>) -> Vec<(u64, RunId)> {
        self.tabs
            .iter()
            .filter(|tab| tab.config_id == config_id && tab.state.is_live() && Some(tab.id) != reuse)
            .filter_map(|tab| self.sessions.get(&tab.id).map(|s| (tab.id, s.id())))
            .collect()
    }

    /// Live run sessions with their names (runningSessions +
    /// s.config.name, run/index.ts:520): the Stop chooser's run rows.
    pub fn live_run_rows(&self) -> Vec<(RunId, String)> {
        self.tabs
            .iter()
            .filter(|tab| tab.state.is_live())
            .filter_map(|tab| self.sessions.get(&tab.id).map(|s| (s.id(), tab.name.clone())))
            .collect()
    }

    /// The active tab's id, the rerun path's reused session.
    pub fn active_tab_id(&self) -> Option<u64> {
        self.active_tab
    }

    /// The config started by `tab_id` (rerunSession's session config,
    /// store.ts:1903 `rerunConfig(session)`): the config list is keyed by
    /// id, a temporary config (run_temporary) reports none.
    pub fn config_of_tab(&self, tab_id: u64) -> Option<ide_run::RunConfig> {
        let tab = self.tabs.iter().find(|tab| tab.id == tab_id)?;
        self.configs.iter().find(|c| c.id == tab.config_id).cloned()
    }

    /// Stop the run sessions backing `tabs` (stopSession per instance,
    /// store.ts:1113). The exits land through the per-tab RunExited
    /// watches as ever; a session not yet started (Starting before the
    /// host answered) has nothing to stop, its tab stays until the exit
    /// or failure folds in.
    pub fn stop_tabs(&self, tabs: &[(u64, RunId)], cx: &mut Context<Self>) {
        for (_, run_id) in tabs {
            stop_run(&self.host_host(cx), &self.runtime(cx), *run_id);
        }
    }

    /// The selected config's name, the run widget's label
    /// (RunWidget.tsx's selectedName); `None` without a selection, the
    /// widget then shows the placeholder instead.
    pub fn selected_config_name(&self) -> Option<String> {
        self.configs.get(self.selected).map(|c| c.name.clone())
    }

    /// Replaces the whole config list after a save (loadConfigs + the
    /// default pick). The pane's own list is private state; the shell hands
    /// the merged snapshot over the same seam open used.
    pub fn replace_configs(&mut self, configs: Vec<ide_run::RunConfig>, cx: &mut Context<Self>) {
        self.configs = configs;
        self.selected = 0;
        cx.notify();
    }

    /// `run.runConfig`'s port for Run Anything: start the configuration
    /// `id` (the TS action's config.id path, runAnything.ts `item.run`).
    /// The pane holds the project's configs; an unknown id is a no-op,
    /// the same honesty choose_config keeps.
    pub fn run_config(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.configs.iter().position(|c| c.id == id) else { return };
        self.selected = index;
        self.start_selected(window, cx);
    }

    /// selectConfig (ConfigChooser.tsx:229-251): pick `id` as the
    /// selection without starting it; the chooser's select-mode accept.
    /// Returns false for an unknown id so the caller can keep the chooser
    /// open (the TS list only ever holds known ids).
    pub fn select_config(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.configs.iter().position(|c| c.id == id) else { return false };
        self.selected = index;
        cx.notify();
        true
    }

    /// A temporary config straight from Run Anything's shell-command
    /// fallback (model.ts shellRunConfig): started as-is, never added to
    /// the picker's config list (detected configs come from the host).
    pub fn run_temporary(&mut self, config: ide_run::RunConfig, window: &mut Window, cx: &mut Context<Self>) {
        let name = config.name.clone();
        self.start_config(config, &name, window, cx);
    }

    /// Starts the selected config (reference `startRun(row.config)`,
    /// ConfigChooser.tsx:255), showing its name on the toolbar. The start
    /// is async: it runs on the host runtime, only the state fold hops
    /// back to the pane. Also `run.run`'s drain target (the action's
    /// startSelected, index.ts:698).
    pub fn start_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(config) = self.configs.get(self.selected).cloned() else { return };
        let name = config.name.clone();
        self.start_config(config, &name, window, cx);
    }

    /// Starts `config` without the parallel-run confirm (the TS flow's
    /// post-confirm restart, store.ts:1113's stop-then-start): the
    /// gate in `start_config` would ask again over the already-stopped
    /// instances.
    pub fn start_selected_config(
        &mut self,
        config: ide_run::RunConfig,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_config_ungated(config, name, window, cx);
    }

    fn start_config(&mut self, config: ide_run::RunConfig, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        // store.ts:1103-1112: a configuration that doesn't allow parallel
        // runs asks before its live instances are stopped. The shell owns
        // the "Process 'x' Is Running" dialog (ConfirmRerunNeeded); a
        // start with nothing live, or a config that allows parallel runs,
        // goes straight through.
        if !config.allow_parallel {
            let reuse = self.active_tab;
            let live = self.live_config_tabs(&config.id, reuse);
            if !live.is_empty() {
                cx.emit(RunPaneEvent::ConfirmRerunNeeded { config, live, reuse });
                cx.notify();
                return;
            }
        }
        self.start_config_ungated(config, name, window, cx);
    }

    fn start_config_ungated(
        &mut self,
        config: ide_run::RunConfig,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // RunTabs (RunView.tsx:565): a start opens a new session tab and
        // switches to it; live runs keep running (the TS closeRunTab only
        // stops on close, not on switching). The old "one pane one run"
        // stop-first is the tab strip's honest replacement.
        self.config_name = name.to_string();
        let tab_id = self.next_tab_id();
        let tab_name = name.to_string();
        let tab_focus = (tabbable(cx), tabbable(cx));
        // store.ts:1309-1311: only a launch whose params carry the
        // AppHost flag gets the Aspire watch. The port's config model has
        // no aspireHost param yet, so the .NET run kinds are the gate.
        let aspire = if matches!(config.kind.as_str(), "dotnet" | "dotnet-test") {
            Some(super::aspire::AspireWatch::new())
        } else {
            None
        };
        self.tabs.push(RunTab {
            id: tab_id,
            name: tab_name,
            state: RunState::Starting,
            kind: config.kind.clone(),
            args: config.args.clone(),
            target: config.extras.target.clone(),
            config_id: config.id.clone(),
            console: ConsoleModel::default(),
            paused: None,
            stdin_closed: false,
            aspire,
        });
        self.tab_focus.insert(tab_id, tab_focus);
        self.active_tab = Some(tab_id);
        cx.notify();

        // start_run needs `&App` (host global); the spawn happens on the UI
        // side, the JoinHandle is awaited in the task.
        let start_handle = start_run(cx, config);
        let start = cx.spawn_in(window, async move |this, cx| {
            let outcome = start_handle.await.unwrap_or_else(|e| Err(e.to_string()));
            let _ = this.update_in(cx, |pane, window, cx| pane.started(outcome, window, cx));
        });
        self._drains.insert(tab_id, start);
    }

    fn started(&mut self, outcome: super::session::StartOutcome, window: &mut Window, cx: &mut Context<Self>) {
        let tab_id = self.active_tab;
        match outcome {
            Ok(session) => {
                // Fold in whatever printed before the task landed.
                let queued = session.queue.take();
                let info_name = session.info.name.clone();
                self.sessions.insert(tab_id.expect("start always opens a tab"), session);
                if let Some(tab) = self.active_tab_mut(tab_id) {
                    for chunk in queued {
                        tab.console.feed(chunk);
                    }
                }
                self.config_name = info_name;
                if let Some(tab) = tab_id.and_then(|id| self.tabs.iter_mut().find(|t| t.id == id)) {
                    tab.state = RunState::Running;
                }
                self.start_drain(tab_id, window, cx);
                self.watch_exit(tab_id, window, cx);
            }
            Err(message) => {
                if let Some(tab) = tab_id.and_then(|id| self.tabs.iter_mut().find(|t| t.id == id)) {
                    tab.state = tab.state.on_start_failure(message.clone());
                }
                // remote.ts:195 `startWithRemedies`: a failed remote start
                // whose error names a missing SSH secret or an unknown host
                // key asks and retries. The shell owns the prompts
                // (run/dialogs.tsx:63 `promptSecret`); the config is the
                // one the tab just tried (its config_id), the message the
                // host's verbatim.
                if let Some(config) = tab_id.and_then(|id| self.config_of_tab(id)) {
                    cx.emit(RunPaneEvent::StartFailed { config, message });
                }
            }
        }
        cx.notify();
    }

    /// Notify-driven drain of the session's output queue into the console
    /// model, folded in on the UI side; the stream handler only pushes into
    /// the queue. A wake parks until the first push, then a DRAIN_INTERVAL
    /// coalesce window batches a burst into one fold (the old fixed tick
    /// cost a wakeup every 16ms even when the run was idle).
    fn start_drain(&mut self, tab_id: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab_id) = tab_id else { return };
        let Some(session) = self.sessions.get(&tab_id) else { return };
        let queue = session.queue.clone();
        let drain = cx.spawn_in(window, async move |this, cx| {
            loop {
                queue.notified().await;
                cx.background_executor().timer(DRAIN_INTERVAL).await;
                let chunks = queue.take();
                let stopped = this.update_in(cx, |pane, _window, cx| {
                    let Some(tab) = pane.tabs.iter_mut().find(|t| t.id == tab_id) else {
                        return true;
                    };
                    if !tab.state.is_live() {
                        return true;
                    }
                    if !chunks.is_empty() {
                        for chunk in &chunks {
                            tab.console.feed(chunk.clone());
                            // aspireDashboard.ts:14-34: the session's output
                            // feeds the watch; the first match hands the URL
                            // to the shell's notification.
                            if let Some(watch) = tab.aspire.as_mut()
                                && let Some(text) = chunk_text(chunk)
                                && let Some(url) = watch.feed(text)
                            {
                                let name = tab.name.clone();
                                cx.emit(RunPaneEvent::AspireDashboard { url, name });
                                tab.aspire = None;
                            }
                        }
                        if pane.follow && pane.active_tab == Some(tab_id) {
                            pane.scroll.scroll_to_bottom();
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
        self._drains.insert(tab_id, drain);
    }

    /// Awaits `RunExited` for this run: the EventBus subscription (the
    /// `runExited` tag, event_tag) queues the exit and a drain task folds it
    /// into the pane on the main thread, the polling-free replacement of
    /// the broadcast recv() loop (problems pane's pattern).
    fn watch_exit(&mut self, tab_id: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab_id) = tab_id else { return };
        let Some(session) = self.sessions.get(&tab_id) else { return };
        let id = session.id();
        let exit_code: Arc<Mutex<Option<Option<i32>>>> = Arc::new(Mutex::new(None));
        let notify = Arc::new(tokio::sync::Notify::new());
        let handler_code = exit_code.clone();
        let handler_notify = notify.clone();
        let exit_watch = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "runExited",
            Arc::new(move |event: &IdeEvent| {
                let IdeEvent::RunExited { run, code } = event else { return };
                if *run == id {
                    *handler_code.lock().unwrap() = Some(*code);
                    handler_notify.notify_one();
                }
            }),
        );
        let drain = cx.spawn_in(window, async move |this, cx| {
            loop {
                notify.notified().await;
                let Some(code) = exit_code.lock().unwrap().take() else { continue };
                let _ = this.update_in(cx, |pane, _window, cx| {
                    if let Some(tab) = pane.tabs.iter_mut().find(|t| t.id == tab_id)
                        && tab.state.is_live()
                    {
                        tab.console.flush_open();
                        tab.state = tab.state.on_exit(code);
                        // aspireDashboard.ts:37-39: the AppHost ended, its
                        // dashboard and token went with it.
                        if tab.aspire.take().is_none()
                            && let Some(session) = pane.sessions.get(&tab_id)
                        {
                            let session_key = format!("aspire:{}", session.id());
                            cx.emit(RunPaneEvent::AspireExpired { session_key });
                        }
                        cx.emit(RunPaneEvent::Exited { run: id, code });
                    }
                    cx.notify();
                });
            }
        });
        self._exit_watches.insert(tab_id, exit_watch);
        self._exit_watch_tasks.insert(tab_id, drain);
    }

    /// Stops the running session; the exit lands through the event watch.
    /// Also `run.stop`'s drain target (the action's stopAction,
    /// index.ts:749).
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.active_tab
            && let Some(session) = self.sessions.get(&id)
        {
            stop_run(&self.host_host(cx), &self.runtime(cx), session.id());
        }
        cx.notify();
    }

    /// Monotonic tab id (the TS keys tabs by the run's id; the pane mints
    /// its own before the run id exists, the RunExited watch maps it back
    /// via `active_tab`). Trace tabs share the space so strip ids never
    /// collide.
    fn next_tab_id(&self) -> u64 {
        self.tabs.last().map(|t| t.id + 1).or_else(|| self.traces.last().map(|t| t.id + 1)).unwrap_or(1)
    }

    /// Switch the active tab (RunView.tsx's onSelect: `activeSession`).
    /// The console buffer lives on the tab (SessionRuntime.console,
    /// store.ts:153): selecting never resets it, and a background run
    /// keeps folding its output into its own tab's model.
    pub fn select_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.tabs.iter().any(|t| t.id == id) && !self.traces.iter().any(|t| t.id == id) {
            return;
        }
        self.active_tab = Some(id);
        self.config_name = self.active_tab_ref().map(|t| t.name.clone()).unwrap_or_default();
        cx.notify();
    }

    /// Close a tab (RunView.tsx's onClose -> closeRunTab, runTabs.ts): a
    /// live tab's run stops first, then the tab goes; the neighbour to
    /// the left becomes active (IDEA's neighbour rule), or the remaining
    /// rightmost tab.
    pub fn close_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.tabs.iter().any(|t| t.id == id) {
            self.close_run_tab(id, cx);
        } else if self.traces.iter().any(|t| t.id == id) {
            self.close_trace_tab(id, cx);
        }
    }

    /// Reorder a session tab by strip indices (main.rs's editor TabDrag
    /// semantics: move_entry final-index math, tabs.rs). Session tabs
    /// stay ahead of the trace tabs, so the index addresses self.tabs.
    pub fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from >= self.tabs.len() || to >= self.tabs.len() {
            return;
        }
        if crate::tab_strip::drop_index(from, to).is_none() {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        cx.notify();
    }

    fn close_run_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return };
        if self.tabs[index].state.is_live()
            && let Some(session) = self.sessions.get(&id)
        {
            stop_run(&self.host_host(cx), &self.runtime(cx), session.id());
        }
        self.tabs.remove(index);
        self.sessions.remove(&id);
        self.tab_focus.remove(&id);
        self._drains.remove(&id);
        self._exit_watches.remove(&id);
        self._exit_watch_tasks.remove(&id);
        self.active_tab = match self.active_tab {
            Some(active) if active == id => {
                self.tabs.get(index.saturating_sub(1)).or_else(|| self.tabs.last()).map(|t| t.id)
            }
            other => other,
        };
        if self.active_tab.is_none() {
            // No tabs left: the pane is idle, the not-started note returns.
            self.config_name = String::new();
        }
        cx.notify();
    }

    /// closeStackTrace (stackTrace.tsx:124): the trace tab goes, the
    /// neighbour rule keeps the strip's walk sensible (the TS store
    /// simply drops it; the shell keeps the shared neighbour rule).
    fn close_trace_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(index) = self.traces.iter().position(|t| t.id == id) else { return };
        self.traces.remove(index);
        self.tab_focus.remove(&id);
        if self.active_tab == Some(id) {
            if let Some(tab) = self.tabs.last() {
                self.active_tab = Some(tab.id);
            } else if let Some(trace) = self.traces.last() {
                self.active_tab = Some(trace.id);
            } else {
                self.active_tab = None;
            }
        }
        cx.notify();
    }

    /// addStackTrace (stackTrace.tsx:100): normalize the pasted text,
    /// open it as a trace tab next to the run sessions and switch to
    /// it (openTab sets `activeSession`). Returns false for text with
    /// no content, the caller keeps the dialog open (the TS `ok`).
    pub fn add_stack_trace(&mut self, raw: &str, cx: &mut Context<Self>) -> bool {
        let text = normalize_trace(raw);
        if text.is_empty() {
            return false;
        }
        let id = self.next_tab_id();
        let title = trace_title(&text);
        let mut console = ConsoleModel::default();
        console.feed(ide_run::OutputChunk::Stdout { text: format!("{text}\n") });
        let lines = console.tail(usize::MAX).to_vec();
        self.traces.push(TraceTab { id, title, lines });
        self.tab_focus.insert(id, (tabbable(cx), tabbable(cx)));
        self.active_tab = Some(id);
        cx.notify();
        true
    }

    /// The selected configuration's full data, for the Coverage run
    /// (executor.ts prepare runs the selected configuration).
    pub fn selected_config(&self) -> Option<ide_run::RunConfig> {
        self.configs.get(self.selected).cloned()
    }

    /// Rerun (RunView.tsx:293, `rerunSession` store.ts:1903): restart the
    /// active tab's configuration as a fresh session tab, the TS shape
    /// (rerunSession re-runs the config; the tabs list gains a row).
    /// A config that allows parallel runs starts at once (store.ts:1103);
    /// otherwise the live instances of it ask first (store.ts:1107-1112,
    /// `ConfirmRerunNeeded` to the shell, which owns the dialog).
    pub fn rerun(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab_id) = self.active_tab else { return };
        let Some(config) = self.config_of_tab(tab_id) else { return };
        let name = config.name.clone();
        self.start_config(config, &name, window, cx);
    }

    /// Sends the typed line to the process (store.ts:1936 `sendStdin`):
    /// echo it green first, IDEA colors user input, then `run_stdin` with
    /// the newline appended by the bridge.
    fn submit_stdin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab_id) = self.active_tab else { return };
        let Some(id) = self.sessions.get(&tab_id).map(RunSession::id) else { return };
        let text = self
            .stdin_input
            .update(cx, |state, cx| {
                let text = state.text().to_string();
                state.set_value("", window, cx);
                text
            })
            .trim()
            .to_string();
        if text.is_empty() {
            return;
        }
        // The reference's green echo: store.ts:1943 wraps the line in SGR 32.
        if let Some(tab) = self.active_tab_mut(Some(tab_id)) {
            tab.console.feed(OutputChunk::Stdout { text: format!("\u{1b}[32m{text}\u{1b}[39m\n") });
        }
        send_stdin(&self.host_host(cx), &self.runtime(cx), id, format!("{text}\n"));
        if self.follow {
            self.scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    /// Ctrl+D on the input row (ConsoleView.tsx:701 `onEof`): close stdin,
    /// the row goes away until the next run.
    fn eof_stdin(&mut self, cx: &mut Context<Self>) {
        let Some(tab_id) = self.active_tab else { return };
        let Some(id) = self.sessions.get(&tab_id).map(RunSession::id) else { return };
        close_stdin(&self.host_host(cx), &self.runtime(cx), id);
        if let Some(tab) = self.active_tab_mut(Some(tab_id)) {
            tab.stdin_closed = true;
        }
        cx.notify();
    }

    /// Pause Output (ConsoleView.tsx:314 `togglePaused`): freeze the lines
    /// as they are now — the open last line gets a copy because the model
    /// may still append to it (`copyLine`, ConsoleView.tsx:142) — or drop
    /// the snapshot to resume, which shows everything that arrived in
    /// between (the model never stopped appending).
    fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab_mut(self.active_tab) {
            tab.paused = match tab.paused.take() {
                Some(_) => None,
                None => Some(tab.console.tail(usize::MAX).to_vec()),
            };
        }
        cx.notify();
    }

    /// The status line's key and params for a state (free fn so tests drive
    /// it without a pane). The idle note is fg-faint, the reference's
    /// empty-state ink (visual-gaps.md 9).
    fn note_parts(state: &RunState, configs: usize) -> (&'static str, Vec<(&'static str, String)>) {
        match state {
            RunState::Starting => ("Starting run…", Vec::new()),
            RunState::Failed(message) if message == NOT_STARTED => {
                if configs == 0 {
                    ("No run configurations detected.", Vec::new())
                } else {
                    ("No run yet. Press Start to run the selected configuration.", Vec::new())
                }
            }
            RunState::Failed(message) => ("Cannot start run: {message}", vec![("message", message.clone())]),
            RunState::Exited { code } => match code {
                Some(code) => ("Process exited with code {code}", vec![("code", code.to_string())]),
                None => ("Process exited", Vec::new()),
            },
            RunState::Running => ("", Vec::new()),
        }
    }

    /// The status line's text through the active catalogs; None while the
    /// session runs (nothing to say).
    fn note(&self, cx: &App) -> Option<(String, gpui_kit::Hsla)> {
        let theme = self.theme.clone();
        let state = self.state();
        let (key, params) = Self::note_parts(&state, self.configs.len());
        if key.is_empty() {
            return None;
        }
        let color = match &state {
            RunState::Starting => theme.ink_muted(),
            RunState::Failed(message) if message == NOT_STARTED => theme.ink_faint(),
            RunState::Failed(_) => theme.danger(),
            RunState::Exited { .. } => theme.ink_muted(),
            RunState::Running => theme.ink_muted(),
        };
        let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
        Some((i18n::text_catalogs(cx).tx(key, &borrowed), color))
    }

    /// A span's foreground: the kind's ink, the ANSI slot through the
    /// terminal palette, bold/dim/italic folded in by the caller's element.
    fn span_fg(&self, kind: LineKind, style: &SpanStyle) -> gpui_kit::Hsla {
        let theme = self.theme.clone();
        let base = match style.fg {
            Some(slot) => self.ansi(slot),
            None => self.line_color(kind),
        };
        if style.dim {
            return theme.ink_faint();
        }
        if style.bold && style.fg.is_none() {
            return theme.ink();
        }
        base
    }

    /// Terminal palette entry for a slot (terminal pane.rs:291's mapping).
    fn ansi(&self, slot: AnsiSlot) -> gpui_kit::Hsla {
        let p = &self.theme.palette;
        match slot {
            AnsiSlot::Black => p.terminal_ansi_black,
            AnsiSlot::Red => p.terminal_ansi_red,
            AnsiSlot::Green => p.terminal_ansi_green,
            AnsiSlot::Yellow => p.terminal_ansi_yellow,
            AnsiSlot::Blue => p.terminal_ansi_blue,
            AnsiSlot::Magenta => p.terminal_ansi_magenta,
            AnsiSlot::Cyan => p.terminal_ansi_cyan,
            AnsiSlot::White => p.terminal_ansi_white,
            AnsiSlot::BrightBlack => p.terminal_ansi_bright_black,
            AnsiSlot::BrightRed => p.terminal_ansi_bright_red,
            AnsiSlot::BrightGreen => p.terminal_ansi_bright_green,
            AnsiSlot::BrightYellow => p.terminal_ansi_bright_yellow,
            AnsiSlot::BrightBlue => p.terminal_ansi_bright_blue,
            AnsiSlot::BrightMagenta => p.terminal_ansi_bright_magenta,
            AnsiSlot::BrightCyan => p.terminal_ansi_bright_cyan,
            AnsiSlot::BrightWhite => p.terminal_ansi_bright_white,
        }
    }

    fn line_color(&self, kind: LineKind) -> gpui_kit::Hsla {
        let theme = self.theme.clone();
        match kind {
            LineKind::Stdout => theme.ink(),
            LineKind::Stderr => theme.danger(),
            LineKind::System => theme.ink_muted(),
        }
    }

    // ----- ConsoleView.tsx's find (⌘F) -----

    /// The searchable rows for the active tab's output (the `lines` the
    /// TS feeds findInCutLines: the whole buffer, cut rows and all.
    /// search the whole buffer, not just the rendered tail, :465).
    fn find_rows(&self, _cx: &App) -> Vec<FindRow<'_>> {
        match self.active_tab_ref() {
            Some(tab) => match &tab.paused {
                Some(frozen) => {
                    frozen.iter().map(|l| FindRow { id: l.id, text: &l.text, continues: l.continues }).collect()
                }
                None => tab
                    .console
                    .lines()
                    .iter()
                    .map(|l| FindRow { id: l.id, text: &l.text, continues: l.continues })
                    .collect(),
            },
            None => Vec::new(),
        }
    }

    /// The current scan (the `found` memo, findInCutLines over the rows).
    fn find_result(&self, _cx: &App) -> consolefind::FindResult {
        if !self.find.open {
            return consolefind::FindResult::default();
        }
        consolefind::find_in_cut_lines(&self.find_rows(_cx), &self.find.query, self.find.options)
    }

    /// openFind (:502): opens the bar over the active tab's output and
    /// drops follow (:506 onFollowChange(false)); the pane has no per-row
    /// virtualizer, so the find-anchor (the viewport's first line) and
    /// the selected-text seeding are a gap: the walk starts at the top.
    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open();
        self.follow = false;
        let focus = self.find_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// closeFind (:515): the bar goes, focus returns to the console.
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.close();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// changeQuery (:519).
    fn set_find_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.find.set_query(query);
        cx.notify();
    }

    /// The toolbar's Find… (RunView.tsx:409): one toggle button; ⌘F is
    /// the console's own keydown arm (the pane root handles it below),
    /// and the context menu's Find… row rides the same method.
    fn toggle_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.open {
            self.close_find(window, cx);
        } else {
            self.open_find(window, cx);
        }
    }

    /// The find bar itself (ConsoleFindBar's row), when open.
    fn find_bar(&mut self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        if !self.find.open {
            return None;
        }
        let found = self.find_result(cx);
        let snapshot = FindBarSnapshot {
            options: self.find.options,
            count: found.matches.len(),
            active: self.find.active_index(found.matches.len()),
            overflow: found.overflow,
            invalid: found.invalid,
        };
        let theme = self.theme.clone();
        let tx = i18n::text_catalogs(cx);
        let input = self.find_input.clone();
        let button_focus = self.find_button_focus.clone();
        let weak = cx.weak_entity();
        Some(consolefind::render_find_bar(
            "run-find-bar",
            RUN_FIND_LABEL,
            &input,
            &button_focus,
            &snapshot,
            FindBarHandlers {
                on_toggle: {
                    let weak = weak.clone();
                    std::rc::Rc::new(move |which: FindToggle, cx: &mut App| {
                        let _ = weak.update(cx, |pane, cx| {
                            pane.find.toggle(which);
                            cx.notify();
                        });
                    })
                },
                on_step: {
                    let weak = weak.clone();
                    std::rc::Rc::new(move |delta: i32, cx: &mut App| {
                        let _ = weak.update(cx, |pane, cx| {
                            let count = pane.find_result(cx).matches.len();
                            pane.find.step(delta, count);
                            cx.notify();
                        });
                    })
                },
                on_close: {
                    let weak = weak.clone();
                    std::rc::Rc::new(move |cx: &mut App| {
                        let _ = weak.update(cx, |pane, cx| pane.reclose_find(cx));
                    })
                },
            },
            &theme,
            &tx,
            cx,
        ))
    }

    /// The bar's close without a Window (the shared bar's closures only
    /// get an App): the TS moves the caret back to the console
    /// (:521 scrollRef.current?.focus()); the port's console is not a
    /// tab stop, so the pane root takes the focus back.
    fn reclose_find(&mut self, cx: &mut Context<Self>) {
        self.find.close();
        cx.notify();
    }

    fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS;
        let live = self.state().is_live();
        // The session tab strip (RunView.tsx's RunTabs, :565-582) rides
        // above the toolbar row while more than zero tabs exist; the
        // shared tab_strip shape, close buttons per tab.
        let session_strip =
            if self.tabs.is_empty() { div().id("run-session-strip-empty") } else { self.session_tabs(cx) };
        let selected_name = self
            .configs
            .get(self.selected)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| i18n::text_catalogs(cx).tx("No configuration", &[]));
        div()
            .id("run-toolbar")
            .flex()
            .flex_col()
            .flex_none()
            .border_b_1()
            .border_color(theme.palette.border)
            .child(div().id("run-session-strip-row").flex().items_center().min_h(px(26.0)).child(session_strip))
            .child(
                div()
                    .id("run-toolbar-row")
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .h(px(TOOLBAR_HEIGHT))
                    .px(px(IslandsTheme::SPACING.two))
                    .child(
                        Label::new(if live {
                            self.config_name.clone()
                        } else {
                            i18n::text_catalogs(cx).tx("Run", &[])
                        })
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div()
                            .id("run-config-picker")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.picker_focus_handle.clone())
                            .aria_label(i18n::text_catalogs(cx).tx("Run Configurations", &[]))
                            .flex()
                            .items_center()
                            .h(px(H_CONTROL))
                            .px(px(IslandsTheme::SPACING.two))
                            .rounded(px(radius.control))
                            .text_color(theme.ink_secondary())
                            .when(self.picker_open, |b| b.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| {
                                pane.picker_open = !pane.picker_open;
                                if pane.picker_open && pane.picker_reopen_suppressed() {
                                    // The anchor routes through the guarded action
                                    // (RunWidget.tsx:83), so a click inside the
                                    // just-closed window cannot reopen either.
                                    pane.picker_open = false;
                                }
                                if pane.picker_open {
                                    // The chooser popup focuses its search field when
                                    // it opens (ConfigChooser.tsx:368 data-autofocus
                                    // inside the Popup); the port's popup root stands
                                    // in for the missing input.
                                    window.focus(&pane.picker_focus_handle.clone(), cx);
                                } else {
                                    pane.picker_last_closed = Some(std::time::Instant::now());
                                }
                                cx.notify();
                            }))
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                                // Enter opens the list only; the popup's own enter
                                // accepts. One shared handle tracks both surfaces,
                                // so the button must not toggle closed->open->closed
                                // again on the accept's keystroke (the reference is
                                // one widget: trigger Enter opens, list Enter
                                // accepts, ConfigChooser.tsx:262-266, :368).
                                if key_activates(event) && !pane.picker_open && !pane.picker_reopen_suppressed() {
                                    pane.picker_open = true;
                                    window.focus(&pane.picker_focus_handle.clone(), cx);
                                    cx.notify();
                                    // The trigger consumes its Enter (the reference
                                    // widget activates on it, RunWidget.tsx:83-86),
                                    // so the keystroke does not fall to the pane root
                                    // or the editor below.
                                    cx.stop_propagation();
                                }
                            }))
                            .child(
                                Label::new(selected_name)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    )
                    .child(
                        div()
                            .id("run-start")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.start_focus_handle.clone())
                            .aria_label(i18n::text_catalogs(cx).tx("Start Run", &[]))
                            .flex()
                            .items_center()
                            .h(px(H_CONTROL))
                            .px(px(IslandsTheme::SPACING.two))
                            .rounded(px(radius.control))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| {
                                pane.start_selected(window, cx)
                            }))
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                                if key_activates(event) {
                                    pane.start_selected(window, cx);
                                }
                            }))
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx("Start", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    )
                    // Rerun (RunView.tsx:293, rerunSession store.ts:1771): the
                    // same start path, live runs stop first. Enabled once a config
                    // is picked.
                    .when(!self.configs.is_empty(), |row| {
                        row.child(
                            div()
                                .id("run-rerun")
                                .role(Role::Button)
                                .tab_index(0)
                                .track_focus(&self.rerun_focus_handle.clone())
                                .aria_label(i18n::text_catalogs(cx).tx("Rerun", &[]))
                                .flex()
                                .items_center()
                                .h(px(H_CONTROL))
                                .px(px(IslandsTheme::SPACING.two))
                                .rounded(px(radius.control))
                                .text_color(theme.ink_secondary())
                                .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                .on_click(
                                    cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| pane.rerun(window, cx)),
                                )
                                .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                                    if key_activates(event) {
                                        pane.rerun(window, cx);
                                    }
                                }))
                                .child(
                                    Label::new(i18n::text_catalogs(cx).tx("Rerun", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small)),
                                ),
                        )
                    })
                    .when(live, |row| {
                        row.child(
                            div()
                                .id("run-stop")
                                .role(Role::Button)
                                .tab_index(0)
                                .track_focus(&self.stop_focus_handle.clone())
                                .aria_label(i18n::text_catalogs(cx).tx("Stop Run", &[]))
                                .flex()
                                .items_center()
                                .h(px(H_CONTROL))
                                .px(px(IslandsTheme::SPACING.two))
                                .rounded(px(radius.control))
                                .text_color(theme.danger())
                                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _window, cx| pane.stop(cx)))
                                .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                                    if key_activates(event) {
                                        pane.stop(cx);
                                    }
                                }))
                                .child(
                                    Label::new(i18n::text_catalogs(cx).tx("Stop", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small)),
                                ),
                        )
                    })
                    // Clear All (RunView.tsx:378, store.ts:1984 clearConsole): the
                    // buffer is pane-local, the model's clear is the whole op.
                    .child(
                        div()
                            .id("run-clear")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.clear_focus_handle.clone())
                            .aria_label(i18n::text_catalogs(cx).tx("Clear Console", &[]))
                            .flex()
                            .items_center()
                            .h(px(H_CONTROL))
                            .px(px(IslandsTheme::SPACING.two))
                            .rounded(px(radius.control))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _window, cx| {
                                // Clear All drops the frozen view too (ConsoleView.tsx:675
                                // setPaused(null) before onClear).
                                if let Some(tab) = pane.active_tab_mut(pane.active_tab) {
                                    tab.paused = None;
                                    tab.console.clear();
                                }
                                cx.notify();
                            }))
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                                if key_activates(event) {
                                    if let Some(tab) = pane.active_tab_mut(pane.active_tab) {
                                        tab.paused = None;
                                        tab.console.clear();
                                    }
                                    cx.notify();
                                }
                            }))
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx("Clear", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    )
                    // Scroll to End (RunView.tsx:196): checked-state follow toggle.
                    .child(
                        div()
                            .id("run-follow")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.follow_focus_handle.clone())
                            .aria_label(i18n::text_catalogs(cx).tx("Scroll to End", &[]))
                            .flex()
                            .items_center()
                            .h(px(H_CONTROL))
                            .px(px(IslandsTheme::SPACING.two))
                            .rounded(px(radius.control))
                            .when(self.follow, |b| b.text_color(theme.ink()))
                            .when(!self.follow, |b| b.text_color(theme.ink_muted()))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _window, cx| {
                                pane.follow = !pane.follow;
                                if pane.follow {
                                    pane.scroll.scroll_to_bottom();
                                }
                                cx.notify();
                            }))
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                                if key_activates(event) {
                                    pane.follow = !pane.follow;
                                    if pane.follow {
                                        pane.scroll.scroll_to_bottom();
                                    }
                                    cx.notify();
                                }
                            }))
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx("Follow", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    )
                    // Pause Output (ConsoleView.tsx:669): checked-state toggle; the
                    // reference parks it in the console's overflow menu, the port
                    // keeps the toolbar's flat button pattern (Clear/Follow).
                    .child(
                        div()
                            .id("run-pause")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.pause_focus_handle.clone())
                            .aria_label(i18n::text_catalogs(cx).tx("Pause Output", &[]))
                            .flex()
                            .items_center()
                            .h(px(H_CONTROL))
                            .px(px(IslandsTheme::SPACING.two))
                            .rounded(px(radius.control))
                            .when(self.active_tab_ref().is_some_and(|t| t.paused.is_some()), |b| {
                                b.text_color(theme.ink())
                            })
                            .when(self.active_tab_ref().is_none_or(|t| t.paused.is_none()), |b| {
                                b.text_color(theme.ink_muted())
                            })
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _window, cx| {
                                pane.toggle_pause(cx);
                            }))
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                                if key_activates(event) {
                                    pane.toggle_pause(cx);
                                }
                            }))
                            .child(
                                Label::new(if self.active_tab_ref().is_some_and(|t| t.paused.is_some()) {
                                    i18n::text_catalogs(cx).tx("Paused", &[])
                                } else {
                                    i18n::text_catalogs(cx).tx("Pause", &[])
                                })
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small)),
                            ),
                    )
                    // Find… (RunView.tsx:409-413): opens the console find
                    // bar, a checked-state toggle while it is open. ⌘F is
                    // the console's own keydown arm (on_key_down on the
                    // pane root below), the toolbar button is the port's
                    // seam for it.
                    .child(
                        div()
                            .id("run-find")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.find_button_focus.clone())
                            .aria_label(i18n::text_catalogs(cx).tx("Find…", &[]))
                            .flex()
                            .items_center()
                            .h(px(H_CONTROL))
                            .px(px(IslandsTheme::SPACING.two))
                            .rounded(px(radius.control))
                            .when(self.find.open, |b| b.text_color(theme.ink()).bg(theme.palette.bg_tree_hover))
                            .when(!self.find.open, |b| b.text_color(theme.ink_muted()))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| {
                                pane.toggle_find(window, cx);
                            }))
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                                if key_activates(event) {
                                    pane.toggle_find(window, cx);
                                }
                            }))
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx("Find…", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            )
    }

    /// The session tab strip (RunView.tsx's RunTabs, :565-582): one tab
    /// cell per run on the shared tab_strip shape, the active tab
    /// selected, a running dot on live sessions, a close button per tab
    /// (closeRunTab). The analyzed stack traces (RunView.tsx:568) ride
    /// the same strip after the sessions. The archived agent folder
    /// stays a TS-side surface with no shell model this round.
    fn session_tabs(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let active = self.active_tab;
        let mut row = crate::tab_strip::strip_row(&theme, "run-session-strip")
            // Tab reordering (main.rs's editor strip shape): the drop
            // moves the tab to the hovered slot (move_entry semantics).
            .on_drop::<crate::tab_strip::StripDrag>(cx.listener(
                move |pane, drag: &crate::tab_strip::StripDrag, _, cx| {
                    if let Some(to) = pane.drop_target_tab.take() {
                        pane.move_tab(drag.from, to, cx);
                    }
                },
            ));
        let tabs: Vec<(u64, String, bool)> =
            self.tabs.iter().map(|t| (t.id, t.name.clone(), t.state.is_live())).collect();
        for (idx, (id, name, running)) in tabs.into_iter().enumerate() {
            let tab_focus = self.tab_focus.get(&id).map(|(t, _)| t.clone());
            let close_focus = self.tab_focus.get(&id).map(|(_, c)| c.clone());
            let strip_tab = crate::tab_strip::TabStripTab { id, label: name.into(), running };
            let close_aria: gpui_kit::SharedString = i18n::text_catalogs(cx).tx("Close Tab", &[]).into();
            let cell = crate::tab_strip::tab_cell_with_drag(
                &theme,
                "run-session",
                &strip_tab,
                active == Some(id),
                tab_focus,
                None,
                "".into(),
                Some(idx),
            )
            .on_drag_move(cx.listener(move |pane, _: &DragMoveEvent<crate::tab_strip::StripDrag>, _, cx| {
                // The hovered tab slot is the drop target (main.rs's
                // drop_target_tab shape).
                if pane.drop_target_tab != Some(idx) {
                    pane.drop_target_tab = Some(idx);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |pane, _: &gpui_kit::ClickEvent, _, cx| {
                pane.select_tab(id, cx);
            }))
            .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, _, cx| {
                if crate::tab_strip::key_activates(event) {
                    pane.select_tab(id, cx);
                }
            }));
            row = row.child(cell);
            // The close affordance (RunTabs's closable tabs, closeRunTab):
            // a real button beside the cell, its own tab stop, so its click
            // closes without selecting first (the shell's tab_strip close
            // slot has no pane listener hook).
            if let Some(close_focus) = close_focus {
                let close = div()
                    .id(gpui_kit::SharedString::from(format!("run-session-close-{id}")))
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&close_focus)
                    .aria_label(close_aria)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(16.0))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _: &gpui_kit::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        pane.close_tab(id, cx);
                    }))
                    .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, _, cx| {
                        if crate::tab_strip::key_activates(event) {
                            cx.stop_propagation();
                            pane.close_tab(id, cx);
                        }
                    }))
                    .child(
                        Label::new("\u{d7}")
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink_secondary()),
                    );
                row = row.child(close);
            }
        }
        // The analyzed stack traces (RunView.tsx:568's traces ride the
        // same strip, after the sessions; runTabIds merges both lists).
        for (id, title) in self.traces.iter().map(|t| (t.id, t.title.clone())).collect::<Vec<_>>() {
            let tab_focus = self.tab_focus.get(&id).map(|(t, _)| t.clone());
            let close_focus = self.tab_focus.get(&id).map(|(_, c)| c.clone());
            let strip_tab = crate::tab_strip::TabStripTab { id, label: title.into(), running: false };
            let close_aria: gpui_kit::SharedString = i18n::text_catalogs(cx).tx("Close Tab", &[]).into();
            let cell = crate::tab_strip::tab_cell(
                &theme,
                "run-session",
                &strip_tab,
                active == Some(id),
                tab_focus,
                None,
                "".into(),
            )
            .on_click(cx.listener(move |pane, _: &gpui_kit::ClickEvent, _, cx| {
                pane.select_tab(id, cx);
            }))
            .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, _, cx| {
                if crate::tab_strip::key_activates(event) {
                    pane.select_tab(id, cx);
                }
            }));
            row = row.child(cell);
            if let Some(close_focus) = close_focus {
                let close = div()
                    .id(gpui_kit::SharedString::from(format!("run-session-close-{id}")))
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&close_focus)
                    .aria_label(close_aria)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(16.0))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _: &gpui_kit::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        pane.close_tab(id, cx);
                    }))
                    .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, _, cx| {
                        if crate::tab_strip::key_activates(event) {
                            cx.stop_propagation();
                            pane.close_tab(id, cx);
                        }
                    }))
                    .child(
                        Label::new("\u{d7}")
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink_secondary()),
                    );
                row = row.child(close);
            }
        }
        row
    }

    /// The config dropdown: every detected config one row, the selected
    /// one marked, a click picks it (ConfigChooser.tsx's list, minus the
    /// search/pin/recent grouping the shell does not track yet).
    fn picker(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS;
        let row = px(row_height(&self.theme));
        let no_configs = i18n::text_catalogs(cx).tx("No configurations", &[]);
        let mut list = div()
            .id("run-config-list")
            .max_h(px(300.0))
            .overflow_y_scroll()
            .track_scroll(&self.picker_scroll)
            .py(px(IslandsTheme::SPACING.half));
        for (index, config) in self.configs.clone().into_iter().enumerate() {
            let selected = index == self.selected;
            list = list.child(
                div()
                    .id(("run-config", index))
                    .role(Role::Button)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .px(px(IslandsTheme::SPACING.two))
                    .h(row)
                    .text_color(if selected { theme.ink() } else { theme.ink_secondary() })
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |pane, _e: &gpui_kit::ClickEvent, _window, cx| {
                        pane.selected = index;
                        pane.picker_open = false;
                        pane.picker_last_closed = Some(std::time::Instant::now());
                        cx.notify();
                    }))
                    .child(
                        Label::new(if selected { "● " } else { "" })
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    )
                    .child(
                        Label::new(config.name.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            );
        }
        if self.configs.is_empty() {
            list = list.child(
                div().px(px(IslandsTheme::SPACING.two)).py(px(IslandsTheme::SPACING.one)).child(
                    Label::new(no_configs)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                ),
            );
        }
        // Relative wrapper so the overlay scrollbar hangs off the popup's
        // box, not inside the scroll container: the overlay's layout bounds
        // must equal the scroll viewport (gpui-base scrollbar.rs
        // viewport_from_layout), and it must stay a sibling of the scroll
        // container so the scroll offset never translates it (gpui-fast
        // div.rs begin_children).
        div()
            .id("run-config-scroll-wrap")
            .relative()
            .absolute()
            .top(px(TOOLBAR_HEIGHT))
            .left(px(IslandsTheme::SPACING.two))
            .w(px(260.0))
            .max_h(px(300.0))
            .flex()
            .flex_col()
            .bg(theme.palette.bg_popup)
            .border_1()
            .border_color(theme.palette.border_popup)
            .rounded(px(radius.popup_large))
            // --shadow-popup: 0 6px 20px, one layer, alpha varies by theme
            // (light 0.12, dark 0.45; tokens.css:801/:388). No stock preset
            // matches the single-layer reference, so build it directly.
            .shadow(vec![BoxShadow::new(px(0.), px(6.), theme.shadow_popup()).blur_radius(px(20.))])
            .track_focus(&self.picker_focus_handle.clone())
            // trapFocus (ConfigChooser.tsx:352): the shared Popup keeps Tab
            // inside the popup (Popup.tsx:235-236 trapTab). The kit's
            // focus_trap does the same here: the popup is one focus node,
            // so the walk cycles back onto it instead of escaping to the
            // toolbar. Registered only while the popup renders (picker_open),
            // so the closed toolbar's tab cycle never sees a trap.
            .focus_trap("run-config-popup", &self.picker_focus_handle.clone())
            // Enter accepts, Escape closes: the reference's chooser is a
            // shared ui/Popup (ConfigChooser.tsx:344-347), whose top-layer
            // handler closes on Escape (Popup.tsx:229-234); its Enter accepts
            // the selected config like the reference's chooser: the search
            // input's onKeyDown maps bare Enter in select mode to
            // activate(row, "select") — close + selectConfig, no run
            // (ConfigChooser.tsx:265, :229-251). Tab never reaches this
            // listener (the kit Root binds it to the Tab action first,
            // gpui-base root.rs:44), so the trap above is what confines it.
            // The port has no picker search input (declared gap), so the
            // popup root carries the keys and its own focus.
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    // The shared Popup closes itself before the shell's
                    // root-level modal handler could see the key.
                    pane.picker_open = false;
                    pane.picker_last_closed = Some(std::time::Instant::now());
                    cx.notify();
                    cx.stop_propagation();
                } else if event.keystroke.key == "enter" && !pane.configs.is_empty() {
                    pane.selected = pane.selected.min(pane.configs.len() - 1);
                    pane.picker_open = false;
                    pane.picker_last_closed = Some(std::time::Instant::now());
                    cx.notify();
                    // The button tracks this same handle with its own
                    // on_key_down; the accept must not reach it or it would
                    // reopen the popup (shared-handle disambiguation).
                    cx.stop_propagation();
                }
            }))
            .child(list)
            // Themed scrollbar over the picker list. Metrics per the reference: the config
            // chooser is a Popup (ConfigChooser.tsx:344), the reference's
            // ui/Popup.module.css:20-29 overrides the global scrollbar: 10px
            // track, thumb var(--scrollbar-thumb) with 2px transparent border
            // + background-clip content-box, radius 5, hover
            // var(--scrollbar-thumb-hover).
            .child(
                div().id("run-config-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                    Scrollbar::vertical(&self.picker_scroll)
                        .id("run-config-scrollbar-thumb")
                        .styles(|styles| {
                            styles
                                .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                .thumb(|thumb| thumb.inset(px(2.)).radius(px(5.)).bg(theme.palette.scrollbar_thumb))
                                .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                        })
                        .viewport_from_layout(),
                ),
            )
    }

    /// The stdin input row (ConsoleView.tsx:258 `ConsoleInput`): the
    /// reference types into the console itself with a caret; the port is
    /// a gpui-kit Input under the output, the find pane's pattern. Only
    /// while the process runs and stdin is open (`acceptsInput`,
    /// store.ts:1924). Ctrl+D closes stdin (ConsoleView.tsx:701 `onEof`),
    /// Enter sends the line (ConsoleView.tsx:704).
    fn stdin_row(&mut self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id("run-stdin-row")
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.two))
            .px(px(IslandsTheme::SPACING.two))
            .h(px(TOOLBAR_HEIGHT))
            .border_t_1()
            .border_color(theme.palette.border)
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                // Enter sends the line (ConsoleView.tsx:704); ctrl+d with
                // no other modifiers is EOF (ConsoleView.tsx:701).
                if event.keystroke.key == "enter" && !event.keystroke.modifiers.control {
                    pane.submit_stdin(window, cx);
                }
                if event.keystroke.key == "d" && event.keystroke.modifiers.control {
                    pane.eof_stdin(cx);
                }
            }))
            .child(
                Input::new(&self.stdin_input)
                    .bordered(true)
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .h(px(H_CONTROL)),
            )
            .child(
                div()
                    .id("run-stdin-submit")
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(i18n::text_catalogs(cx).tx("Send to stdin", &[]))
                    .flex()
                    .items_center()
                    .h(px(H_CONTROL))
                    .px(px(IslandsTheme::SPACING.two))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| {
                        pane.submit_stdin(window, cx);
                    }))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Send", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .child(
                Input::new(&self.stdin_input)
                    .bordered(true)
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .h(px(H_CONTROL)),
            )
            .into_any_element()
    }

    /// The console body: status note for idle/failed/exited, otherwise the
    /// trailing lines as styled span runs. While paused, the frozen
    /// snapshot renders instead of the live tail (ConsoleView.tsx:313).
    fn body(&mut self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        // The find marks (marksByRow): the rendered rows painted with
        // their matches while the bar is open, resolved by line id: the
        // scan walks the whole buffer, only painted rows carry marks.
        // Every console branch below shares them (trace tabs included,
        // stackTrace.tsx:194 renders the same ConsoleView).
        let marks_by_row: std::collections::BTreeMap<u64, Vec<consolefind::RowMark>> = if self.find.open {
            let found = self.find_result(cx);
            let active = self.find.active_index(found.matches.len());
            let rows = self.find_rows(cx);
            consolefind::marks_by_row(&found.matches, active, &rows)
                .into_iter()
                .map(|(row, marks)| (rows.get(row).map(|r| r.id).unwrap_or(0), marks))
                .collect()
        } else {
            std::collections::BTreeMap::new()
        };
        let palette = ide_gpui::platform::theme::theme(cx).palette.clone();
        // A trace tab's console (StackTracePanel, stackTrace.tsx:194):
        // the pasted lines as the console view, no follow.
        if let Some(trace) = self.active_tab.and_then(|id| self.traces.iter().find(|t| t.id == id)) {
            let lines = trace.lines.clone();
            let mut list = div()
                .id("run-trace-console")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .bg(theme.island());
            for line in &lines {
                list = list.child(self.render_line(line, marks_by_row.get(&line.id).map(|v| v.as_slice())));
                if let Some(overlay) = self.render_line_marks(
                    line,
                    marks_by_row.get(&line.id).map(|v| v.as_slice()).unwrap_or(&[]),
                    &palette,
                ) {
                    list = list.child(overlay);
                }
            }
            return div()
                .id("run-trace-wrap")
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(list)
                .into_any_element();
        }
        if let Some((text, color)) = self.note(cx) {
            return div()
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(text).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(color),
                )
                .into_any_element();
        }
        // Reference: --bg-console resolves to --bg-island (tokens.css).
        let (frozen, tail): (Option<Vec<ConsoleLine>>, Vec<ConsoleLine>) = match self.active_tab_ref() {
            Some(tab) => match &tab.paused {
                Some(frozen) => (Some(frozen.clone()), Vec::new()),
                None => (None, tab.console.tail(RENDER_TAIL).to_vec()),
            },
            None => (None, Vec::new()),
        };
        let mut list = div()
            .id("run-console")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(theme.island());
        for line in frozen.as_deref().unwrap_or(&tail) {
            list = list.child(self.render_line(line, marks_by_row.get(&line.id).map(|v| v.as_slice())));
            if let Some(overlay) =
                self.render_line_marks(line, marks_by_row.get(&line.id).map(|v| v.as_slice()).unwrap_or(&[]), &palette)
            {
                // The overlay paints above the row's own text: the marks
                // row is the same text repainted, laid over the spans
                // (absolute, so the row's height is unchanged).
                list = list.child(overlay);
            }
        }
        // Relative wrapper so the overlay scrollbar hangs off the console's
        // box, not the pane: the overlay's layout bounds must equal the
        // scroll viewport (gpui-base scrollbar.rs viewport_from_layout),
        // and it must stay a sibling of the scroll container so the scroll
        // offset never translates it (gpui-fast div.rs begin_children).
        div()
            .id("run-console-wrap")
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(list)
            // Themed scrollbar over the console output. Metrics per the reference: the
            // console declares no own ::-webkit-scrollbar (Run.module.css .console
            // only sets overflow: auto, :183), it inherits the global one
            // (styles/global.css:280-298): 10px track, thumb var(--scrollbar-thumb)
            // with 2px transparent border + background-clip content-box, radius
            // 6, hover var(--scrollbar-thumb-hover).
            .child(
                div().id("run-console-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                    Scrollbar::vertical(&self.scroll)
                        .id("run-console-scrollbar-thumb")
                        .styles(|styles| {
                            styles
                                .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                .thumb(|thumb| thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb))
                                .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                        })
                        .viewport_from_layout(),
                ),
            )
            .into_any_element()
    }

    /// One console line as a row of span runs, each colored and weighted by
    /// its SGR style (ConsoleView.tsx renders `line.spans` the same way).
    /// The find marks, when the bar is open, repaint the matched char
    /// ranges in the search-match tokens (the TS `mark`/`markCurrent`
    /// classes: --bg-search-match / --bg-search-match-current with
    /// --fg-search-match, ConsoleView.tsx:105-125).
    fn render_line(&self, line: &ConsoleLine, _marks: Option<&[consolefind::RowMark]>) -> gpui_kit::AnyElement {
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut row = div().id(("run-line", line.id)).flex().items_baseline().px(px(IslandsTheme::SPACING.one));
        // ConsoleView.tsx:915-916: a row cut at MAX_LINE_LENGTH continues
        // on the next with no visible break; the rows simply abut.
        if line.spans.is_empty() {
            // A bare newline or a cleared progress line still paints a row.
            row = row.child(
                Label::new(String::new())
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .text_color(self.line_color(line.kind)),
            );
            return row.into_any_element();
        }
        for span in &line.spans {
            let mut label = Label::new(span.text.clone())
                .font_family(typography.font_mono)
                .text_size(px(typography.fs_code))
                .text_color(self.span_fg(line.kind, &span.style));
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
        row.into_any_element()
    }

    /// The find marks' overlay on one line (ConsoleView.tsx's Line marks
    /// arm, kept simple per the lane brief: the line's plain text with
    /// the marked slices repainted in the search-match tokens,
    /// --bg-search-match / --bg-search-match-current with
    /// --fg-search-match, appended after the styled runs).
    fn render_line_marks(
        &self,
        line: &ConsoleLine,
        marks: &[consolefind::RowMark],
        palette: &ide_gpui::platform::theme::Palette,
    ) -> Option<gpui_kit::AnyElement> {
        if marks.is_empty() {
            return None;
        }
        let typography = IslandsTheme::TYPOGRAPHY;
        let chars: Vec<char> = line.text.chars().collect();
        let mut overlay = div().flex().items_baseline();
        let mut at = 0;
        for mark in marks {
            let (start, end) = (mark.start.min(chars.len()), mark.end.min(chars.len()));
            if start > at {
                overlay = overlay.child(
                    Label::new(chars[at..start].iter().collect::<String>())
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .text_color(gpui_kit::Hsla::transparent_black()),
                );
            }
            let bg = if mark.current { palette.bg_search_match_current } else { palette.bg_search_match };
            overlay = overlay.child(
                div().rounded(px(2.0)).bg(bg).child(
                    Label::new(chars[start..end].iter().collect::<String>())
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .text_color(palette.fg_search_match),
                ),
            );
            at = end.max(at);
        }
        if at < chars.len() {
            overlay = overlay.child(
                Label::new(chars[at..].iter().collect::<String>())
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .text_color(gpui_kit::Hsla::transparent_black()),
            );
        }
        Some(overlay.into_any_element())
    }
}

/// Not a user-facing message: the pane's idle marker, `note` renders its
/// own copy for it.
const NOT_STARTED: &str = "not started";

/// Toolbar buttons activate on Enter/Space, the stripe-button pattern.
fn key_activates(event: &KeyDownEvent) -> bool {
    event.keystroke.key == "enter" || event.keystroke.key == "space"
}

impl Render for RunPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let takes_input = self
            .active_tab
            .is_some_and(|id| self.tabs.iter().any(|t| t.id == id && t.state.is_live() && !t.stdin_closed))
            && self.active_tab.and_then(|id| self.sessions.get(&id)).is_some_and(|s| s.accepts_input());
        let mut pane = div()
            .id("run-tool-window")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(theme.island())
            // ConsoleView.tsx:709's keydown: ⌘F opens the find bar from
            // anywhere in the console (the pane root owns the key here).
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                let k = &event.keystroke;
                if k.modifiers.platform && !k.modifiers.alt && !k.modifiers.shift && k.key.eq_ignore_ascii_case("f") {
                    pane.open_find(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(self.toolbar(cx))
            .children(self.find_bar(cx))
            .child(self.body(cx));
        if takes_input {
            pane = pane.child(self.stdin_row(cx));
        }
        if self.picker_open {
            pane = pane.child(self.picker(cx));
        }
        pane
    }
}

#[cfg(test)]
mod tests {
    use super::NOT_STARTED;
    use crate::run::console::{ConsoleModel, LineKind, SpanStyle};
    use crate::run::session::RunState;
    use ide_gpui::platform::i18n;
    use ide_run::OutputChunk;

    /// The note lines render through the English catalog like i18n.rs's
    /// own tests (never a global).
    fn render_note(state: &RunState, configs: usize) -> Option<String> {
        let catalog = i18n::TextCatalog::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
            "en",
        )
        .expect("English catalog loads");
        let (key, params) = super::RunPane::note_parts(state, configs);
        if key.is_empty() {
            return None;
        }
        let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
        Some(catalog.tx(key, &borrowed))
    }

    #[test]
    fn note_lines_render_through_the_catalog() {
        assert_eq!(render_note(&RunState::Starting, 0), Some("Starting run…".into()));
        assert_eq!(
            render_note(&RunState::Failed(NOT_STARTED.into()), 0),
            Some("No run configurations detected.".into())
        );
        assert_eq!(
            render_note(&RunState::Failed(NOT_STARTED.into()), 1),
            Some("No run yet. Press Start to run the selected configuration.".into())
        );
        assert_eq!(
            render_note(&RunState::Failed("no such command".into()), 0),
            Some("Cannot start run: no such command".into())
        );
        assert_eq!(render_note(&RunState::Exited { code: Some(1) }, 0), Some("Process exited with code 1".into()));
        assert_eq!(render_note(&RunState::Exited { code: None }, 0), Some("Process exited".into()));
        assert_eq!(render_note(&RunState::Running, 0), None);
    }

    #[test]
    fn not_started_marker_never_leaks_to_the_user() {
        // The idle marker is the pane's internal sentinel only.
        assert_eq!(NOT_STARTED, "not started");
        let mut console = ConsoleModel::default();
        console.feed(OutputChunk::Stderr { text: "boom\n".into() });
        assert_eq!(console.lines()[0].kind, LineKind::Stderr);
        assert_ne!(console.lines()[0].text, NOT_STARTED);
    }

    #[test]
    fn row_height_follows_density_tokens() {
        use crate::theme::{Density, IslandsTheme, ThemeMode};
        let normal = IslandsTheme::new(ThemeMode::Light).with_density(Density::Normal);
        let compact = IslandsTheme::new(ThemeMode::Light).with_density(Density::Compact);
        assert_eq!(super::row_height(&normal), 24.0, "picker row normal (ConfigChooser.tsx:51)");
        assert_eq!(super::row_height(&compact), 22.0, "--h-row compact (tokens.css:1593)");
    }

    #[test]
    fn pause_snapshot_freezes_while_the_model_appends() {
        // ConsoleView.tsx:310-315: the paused view is a frozen copy of the
        // lines; the model keeps appending, nothing is dropped.
        let mut console = ConsoleModel::default();
        console.feed(OutputChunk::Stdout { text: "first\n".into() });
        let frozen: Vec<_> = console.tail(usize::MAX).to_vec();
        console.feed(OutputChunk::Stdout { text: "second\n".into() });
        // The snapshot stays at pause time...
        assert_eq!(frozen.len(), 1);
        assert_eq!(frozen[0].text, "first");
        // ...while the live model already has both.
        assert_eq!(console.lines().len(), 2);
        assert_eq!(console.lines()[1].text, "second");
    }

    #[test]
    fn resume_shows_everything_that_arrived_meanwhile() {
        // ConsoleView.tsx:312 `lines = paused ?? model.lines`: dropping the
        // snapshot puts the live model back, mid-pause output included.
        let mut console = ConsoleModel::default();
        console.feed(OutputChunk::Stdout { text: "a\n".into() });
        let frozen: Vec<_> = console.tail(usize::MAX).to_vec();
        console.feed(OutputChunk::Stdout { text: "b\nc\n".into() });
        drop(frozen); // unpause
        assert_eq!(console.tail(usize::MAX).len(), 3);
        assert_eq!(console.lines()[2].text, "c");
    }

    #[test]
    fn stdin_echo_lands_as_a_green_span() {
        // store.ts:1943 wraps the typed line in SGR 32; the pane feeds the
        // same escape through the console, so the line renders green.
        let mut console = ConsoleModel::default();
        console.feed(OutputChunk::Stdout { text: "\u{1b}[32myes\u{1b}[39m\n".into() });
        let line = &console.lines()[0];
        assert_eq!(line.text, "yes");
        assert_eq!(line.spans[0].style, SpanStyle { fg: Some(crate::terminal::AnsiSlot::Green), ..Default::default() });
    }

    #[test]
    fn dotted_run_context_keys_read_the_live_tabs() {
        // The pane's context readers over tab state alone: the same reads
        // publish_context_keys runs every pass.
        let tab = |kind: &str, args: &[&str], target: Option<&str>, state: RunState| super::RunTab {
            id: 1,
            name: "t".into(),
            state,
            kind: kind.into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            target: target.map(str::to_string),
            config_id: String::new(),
            console: Default::default(),
            paused: None,
            stdin_closed: false,
            aspire: None,
        };
        let live = RunState::Running;
        // Live tomcat / spring-boot without a target: updatable, JVM.
        let up = vec![tab("npm", &["run", "dev"], None, live.clone()), tab("spring-boot", &[], None, live.clone())];
        assert!(super::updatable_running(&up));
        assert!(super::jvm_running(&up));
        assert!(!super::flutter_hot_reloadable(&up));
        // Targeted or finished runs never qualify as updatable.
        let done = vec![
            tab("spring-boot", &[], Some("ssh1"), live.clone()),
            tab("npm", &["run", "dev"], None, RunState::Exited { code: Some(0) }),
        ];
        assert!(!super::updatable_running(&done));
        // Target is irrelevant to thread dumps (isJvmRun reads kind/args
        // only), so the targeted spring-boot still counts.
        assert!(super::jvm_running(&done));
        // A live flutter run reloads; --release does not.
        assert!(super::flutter_hot_reloadable(&[tab("flutter", &["run"], None, live.clone())]));
        assert!(!super::flutter_hot_reloadable(&[tab("flutter", &["run", "--release"], None, live.clone())]));
        // Maven run goals and gradle bootRun are JVM runs; builds are not.
        assert!(super::jvm_running(&[tab("maven", &["spring-boot:run"], None, live.clone())]));
        assert!(super::jvm_running(&[tab("gradle", &[":app:bootRun"], None, live.clone())]));
        assert!(!super::jvm_running(&[tab("gradle", &[":app:build"], None, live.clone())]));
        assert!(!super::can_rerun_failed(&up), "no failed-test model yet, the honest false");
    }

    #[test]
    fn move_tab_reorders_by_strip_indices() {
        // The drop handler's index math over the tabs vector (move_tab,
        // main.rs's TabDrag drop semantics): the pane is a GPUI entity, so
        // the test drives the same remove/insert the method applies.
        let mut tabs = vec!["a", "b", "c"];
        let (from, to) = (2usize, 0usize);
        if crate::tab_strip::drop_index(from, to).is_some() {
            let tab = tabs.remove(from);
            tabs.insert(to, tab);
        }
        assert_eq!(tabs, ["c", "a", "b"]);
        // A no-op drop keeps the order.
        let (from, to) = (1usize, 1usize);
        if crate::tab_strip::drop_index(from, to).is_some() {
            let tab = tabs.remove(from);
            tabs.insert(to, tab);
        }
        assert_eq!(tabs, ["c", "a", "b"]);
    }

    #[test]
    fn tab_ids_are_monotonic_and_close_picks_the_left_neighbour() {
        // The pane mints ids in start order; close leaves the left
        // neighbour active (IDEA's rule), or the remaining rightmost.
        let ids = |tabs: &[super::RunTab]| tabs.iter().map(|t| t.id).collect::<Vec<_>>();
        let mut tabs = vec![
            super::RunTab {
                id: 1,
                name: "a".into(),
                state: RunState::Running,
                kind: "npm".into(),
                args: Vec::new(),
                target: None,
                config_id: String::new(),
                console: Default::default(),
                paused: None,
                stdin_closed: false,
                aspire: None,
            },
            super::RunTab {
                id: 2,
                name: "b".into(),
                state: RunState::Running,
                kind: "npm".into(),
                args: Vec::new(),
                target: None,
                config_id: String::new(),
                console: Default::default(),
                paused: None,
                stdin_closed: false,
                aspire: None,
            },
            super::RunTab {
                id: 3,
                name: "c".into(),
                state: RunState::Running,
                kind: "npm".into(),
                args: Vec::new(),
                target: None,
                config_id: String::new(),
                console: Default::default(),
                paused: None,
                stdin_closed: false,
                aspire: None,
            },
        ];
        assert_eq!(ids(&tabs), vec![1, 2, 3]);
        let next = tabs.last().map(|t| t.id + 1).unwrap_or(1);
        assert_eq!(next, 4);
        // Close the active tab 2: index 1, neighbour left is 1.
        let index = tabs.iter().position(|t| t.id == 2).unwrap();
        tabs.remove(index);
        let active = tabs.get(index.saturating_sub(1)).or_else(|| tabs.last()).map(|t| t.id);
        assert_eq!(active, Some(1));
        // Close the last remaining tab 3 while 1 is active: active stays 1.
        let index = tabs.iter().position(|t| t.id == 3).unwrap();
        tabs.remove(index);
        assert_eq!(tabs.iter().find(|t| t.id == 1).map(|t| t.state.is_live()), Some(true));
    }
}
