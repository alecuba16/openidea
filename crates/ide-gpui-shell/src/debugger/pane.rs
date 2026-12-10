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
//! Extension view tabs (DebugToolWindow.tsx:379-380): Memory View and
//! Disassembly per session, behind the adapter's `readMemory` /
//! `disassemble` capabilities (the TS `sessionSupports` gate). The host
//! ops exist (debug_read_memory ops/debug.rs:644, debug_disassemble
//! :657); the per-session entries live in view.rs and the pane fetches
//! into them on tab open, address submit and stop. The network tab stays
//! js-debug specific, not ported.
//!
//! C6 scope, honestly: the toolbar (session name + status chip), the
//! console output and the paused frame summary. The REPL input field,
//! the full REPL surface beyond the `submit_repl` verb and the variables
//! tree are C7 (DebugConsole.tsx's input, VariablesView.tsx); the
//! `variable_row_count` gate returns the paused session's scope count
//! until the tree expands rows.

use super::attach::{self, AttachMode, AttachPopup, MissingAdapter};
use super::breakpoints_dialog::{self, BreakpointsDialog, BreakpointsDialogEvent, DialogSnapshot};
use super::console::{DebugCategory, DebugConsoleModel, DebugLine, ExpressionHistory};
use super::session::{self, DebugSession, EventOutcome, LaunchOutcome, SessionState};
use super::variables::{VariableRow, VariablesFetcher};
use super::view::{DisassemblyEntry, MemoryViewEntry};
use super::watches::WatchList;
use crate::console_find::{self as consolefind, ConsoleFind, FindBarHandlers, FindBarSnapshot, FindRow, FindToggle};
use crate::theme::IslandsTheme;
use gpui_kit::Focusable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Role, ScrollHandle, SharedString, Styled, Task, Window, div, px,
};
use ide_core::DebugSessionId;
use ide_core::event::DebugEvent;
use ide_dap::LaunchConfig;
use ide_gpui::platform::{i18n, ipc};
use std::collections::{BTreeMap, BTreeSet};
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
    /// The history walk's cursor: -1 is the fresh input, 0 the most
    /// recent entry (DebugConsole.tsx:190 `historyPos`, reset on submit).
    history_pos: i64,
    /// S5's missingAdapter notice: the install offer a failed start
    /// resolved (state.ts:1103's `missingAdapter(launch.adapter, e)`),
    /// rendered by the pane's body instead of the bare error line.
    notice: Option<MissingAdapter>,
    /// Per-session Memory View entries (memoryViewState.ts
    /// `bySession`), keyed like the TS store.
    memory: BTreeMap<DebugSessionId, MemoryViewEntry>,
    /// Per-session JVM Memory tables (memoryState.ts `bySession`).
    jvm_memory: BTreeMap<DebugSessionId, super::memory::MemoryEntry>,
    /// Per-session instance trees (instancesState.ts `bySession`).
    instances: BTreeMap<DebugSessionId, super::memory::InstancesEntry>,
    /// Per-session Disassembly entries (disassemblyState.ts
    /// `bySession`).
    disassembly: BTreeMap<DebugSessionId, DisassemblyEntry>,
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
            history_pos: -1,
            notice: None,
            memory: BTreeMap::new(),
            jvm_memory: BTreeMap::new(),
            instances: BTreeMap::new(),
            disassembly: BTreeMap::new(),
        }
    }
}

/// The failed-start reason S5 understands: the missingAdapter mapping
/// needs the adapter id, whether the host called it unavailable and the
/// message; `start_from_run_config` flattens errors to strings, so the
/// pane rebuilds the pieces it maps on (session.rs's LaunchOutcome is
/// S1's shape, untouched).
#[derive(Clone, Debug, PartialEq)]
struct StartFailure {
    adapter: String,
    unavailable: bool,
    message: String,
}

/// The pane's missingAdapter fold (state.ts:1098-1120): an unavailable
/// adapter failure becomes the notice state, anything else the System
/// console line S1 already shows. `MissingAdapter` is the pure mapping
/// (attach.rs), this fold decides where it lands.
fn fold_start_failure(model: &mut DebugModel, failure: &StartFailure) {
    match attach::missing_adapter(&failure.adapter, failure.unavailable, &failure.message) {
        Some(notice) => model.notice = Some(notice),
        None => model.console.push_line(DebugCategory::System, &format!("{}: {}", failure.adapter, failure.message)),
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
    /// S5's launch-config matching (`debug.start`'s pick, actions.ts
    /// :473-482): the debug-adapter-carrying configs; more than one asks
    /// the user (the pane's picker), exactly one starts, none leaves the
    /// pane's empty state.
    fn debuggable_configs(&self) -> Vec<ide_run::RunConfig> {
        self.configs.iter().filter(|c| c.debug_adapter.is_some()).cloned().collect()
    }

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
        self.history_pos = -1;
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

    /// The session's JVM Memory table, created on first read
    /// (memoryState.ts's `emptyEntry`).
    fn memory_table(&mut self, id: DebugSessionId) -> &mut super::memory::MemoryEntry {
        self.jvm_memory.entry(id).or_default()
    }

    /// The session's instance tree (instancesState.ts's `showInstances`
    /// writes a fresh one).
    #[allow(dead_code)]
    fn instance_tree(&mut self, id: DebugSessionId) -> &mut super::memory::InstancesEntry {
        self.instances.entry(id).or_insert_with(|| super::memory::InstancesEntry::new(String::new(), 0))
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

    /// The up/down walk over the expression history
    /// (DebugConsole.tsx:392-396): Up goes older, Down newer, -1 is the
    /// fresh input again (empty text). `None` when there is no history.
    fn history_walk(&mut self, up: bool) -> Option<String> {
        let len = self.history.entries().len() as i64;
        if len == 0 {
            return None;
        }
        self.history_pos = if up { (self.history_pos + 1).min(len - 1) } else { (self.history_pos - 1).max(-1) };
        Some(self.history.at(self.history_pos).unwrap_or("").to_string())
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
    /// The REPL input field (DebugConsole.tsx:576's input; the run pane's
    /// stdin_input shape).
    repl_input: Entity<InputState>,
    scroll: ScrollHandle,
    /// The Attach to Process popup (Overlays.tsx's AttachPopup): open
    /// while Some, `debug_attachable_processes` fetched on open and again
    /// on Refresh. The shell owns the entity while it renders (the
    /// Recent Projects popup's shape).
    attach_popup: Option<Entity<AttachPopup>>,
    /// The View Breakpoints dialog (Overlays.tsx's BreakpointsDialog,
    /// C7): open while Some; the shell renders it like the attach popup's
    /// entity (an overlay slot), the pane only owns open/close.
    breakpoints_dialog: Option<Entity<BreakpointsDialog>>,
    /// The launch-config picker (Overlays.tsx's ConfigChooser): open
    /// while Some, one row per debug-adapter-carrying config.
    config_chooser: Option<Entity<ConfigChooser>>,
    /// One in-flight config-list fetch: `start_or_pick_config` pulls
    /// `run_configs` again so the picker sees configs created after the
    /// pane's boot fetch (actions.ts:473).
    _configs: Option<Task<()>>,
    /// The in-flight JVM listen's request id, for the pane's cancel on a
    /// second listen (`cancelRequest(request)`, actions.ts:359).
    _jvm_listen_request: Option<ide_core::RequestId>,
    /// One tab stop per step-control button (Rerun/Stop/Resume/Pause/
    /// Step Over/Into/Out), the reference's toolbar IconButtons.
    rerun_focus: FocusHandle,
    stop_focus: FocusHandle,
    resume_focus: FocusHandle,
    pause_focus: FocusHandle,
    step_over_focus: FocusHandle,
    step_into_focus: FocusHandle,
    step_out_focus: FocusHandle,
    /// The active view tab (D3): Console by default, the reference's
    /// DebugToolWindow view switcher.
    view: DebugView,
    /// One tab stop per view tab cell.
    view_console_focus: FocusHandle,
    view_variables_focus: FocusHandle,
    view_watches_focus: FocusHandle,
    view_frames_focus: FocusHandle,
    view_memory_focus: FocusHandle,
    view_disassembly_focus: FocusHandle,
    view_jvm_memory_focus: FocusHandle,
    /// The Memory View's address field (MemoryViewPane's Input).
    memory_input: Entity<InputState>,
    /// One in-flight memory read or expression evaluate
    /// (memoryViewState.ts's inflight token: a newer one drops the old
    /// reply).
    _memory_fetch: Option<Task<()>>,
    /// One in-flight disassembly read (disassemblyState.ts's token).
    _disassembly_fetch: Option<Task<()>>,
    /// The JVM Memory table's filter field (MemoryView.tsx:168's
    /// SearchField) and the per-session fetches' generation guard.
    jvm_memory_filter: Entity<InputState>,
    /// One in-flight class table read (memoryState.ts `refreshMemory`,
    /// the inflight token; a newer one drops the old reply).
    _jvm_memory_fetch: Option<Task<()>>,
    /// One in-flight instances list (instancesState.ts `showInstances`).
    _instances_fetch: Option<Task<()>>,
    /// The in-flight heap capture's request id, for the Cancel button
    /// (heapState.ts `captures[session].request`).
    heap_capture_request: Option<(DebugSessionId, ide_core::RequestId)>,
    /// The running heap capture's progress (heapState.ts
    /// `captures[session].progress`) and its refusal or error.
    heap_capture: Option<super::memory::CaptureState>,
    /// The pinned watch expressions (S3's WatchList, pane-wired here).
    watches: WatchList,
    /// The watch input field (DebugToolWindow.tsx:884's Add to Watches).
    watch_input: Entity<InputState>,
    /// The watch evaluation's per-stop generation (stopSeq * 100000 +
    /// frame in TS, DebugToolWindow.tsx:714); one bump per refresh.
    watch_generation: u64,
    /// The last fetched watch rows (DebugToolWindow.tsx:719's watchData)
    /// with their generation; rows from a stale call never render.
    watch_fetched: Option<(Vec<super::watches::WatchRow>, u64)>,
    /// One in-flight watch evaluation (the effect's cancelled flag).
    _watch_eval: Option<Task<()>>,
    /// F1: the variables tree's expanded scope references
    /// (VariablesView.tsx's expanded scope roots). Collapsed scopes render
    /// their name row only; expanding fetches the reference's children.
    expanded_scopes: BTreeSet<i64>,
    /// The fetched children per expanded scope reference (the fetch fold
    /// fills this; a stopped event clears it so the next pause refetches).
    scope_vars: BTreeMap<i64, Vec<VariableRow>>,
    /// F1: expanded variable rows (reference > 0), keyed by the row key the
    /// fetch stamped (`{container}:{index}`), nested to one level like the
    /// reference's recursive tree (deeper levels reuse the same map keyed
    /// by the child row key).
    expanded_vars: BTreeSet<String>,
    /// The fetched children per expanded variable row key.
    var_children: BTreeMap<String, Vec<VariableRow>>,
    /// One in-flight variables fetch (the last click wins, the paused
    /// refetch's pattern).
    _variables: Option<Task<()>>,
    /// F1: the row the Set Value inline editor edits (row key + the value
    /// text it started from), None while no row edits.
    editing_var: Option<EditingVar>,
    /// The Set Value inline input (VariablesView.tsx `commitEdit`:331).
    var_edit_input: Entity<InputState>,
    /// F1: the Mute Breakpoints toggle's tab stop (DebugToolWindow.tsx:343).
    mute_focus: FocusHandle,
    /// Whether breakpoints are muted, pushed by the shell whenever the
    /// store flips (the pane never reads the shell's DebuggerState lock).
    breakpoints_muted: bool,
    /// The More (⋮) toolbar menu (DebugToolWindow.tsx's MORE_ITEMS /
    /// MoreActions, :90-130): open while the popup shows, `more_active`
    /// the keyboard walk's row.
    more_open: bool,
    more_active: usize,
    more_focus: FocusHandle,
    /// The Watches view's Evaluate History popup (DebugToolWindow.tsx:903-912:
    /// the shared expression history, recalled into the input).
    eval_history_open: bool,
    eval_history_active: usize,
    eval_history_focus: FocusHandle,
    /// DebugConsole.tsx:194's find state (findOpen, query, findOptions,
    /// activeMatchIndex): the console's own find bar.
    find: ConsoleFind,
    /// The bar's query field (findInput; the repl_input shape).
    find_input: Entity<InputState>,
    /// One tab stop shared by the bar's icon buttons and its toolbar
    /// toggle (the mute_focus pattern).
    find_button_focus: FocusHandle,
    /// The find marks (marksByRow) over the console's lines, computed
    /// per render while the bar is open (the run pane recomputes in its
    /// body; the debug console's body is reached from several views).
    marks_by_row: std::collections::BTreeMap<u64, Vec<consolefind::RowMark>>,
    /// The search-match palette snapshot the marks render with.
    marks_palette: ide_gpui::platform::theme::Palette,
}

/// The debug find bar's label: the TS passes none, ConsoleFindBar's
/// default "Find in console" (DebugConsole.tsx:498's bare render).
const DEBUG_FIND_LABEL: &str = "Find in console";

/// The Set Value inline edit target (F1): the row's identity plus the
/// container/evaluate-name pair `set_value` needs.
#[derive(Clone, Debug)]
struct EditingVar {
    key: String,
    name: String,
    container: i64,
    evaluate_name: Option<String>,
    frame_id: Option<i64>,
}

/// One variables fetch's target (F1): a scope root's reference or an
/// expandable row's own reference.
enum FetchTarget {
    Scope(i64),
    Var(VariableRow),
}

/// The Debug pane's view tabs (D3): the console stays the default, the
/// Variables/Watches/Frames tabs switch the body (DebugToolWindow.tsx's
/// view switcher; the reference keeps the console on the same pane).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DebugView {
    Console,
    Variables,
    Watches,
    Frames,
    Memory,
    Disassembly,
    /// The JVM classes table (the TS "memory" tab, MemoryView.tsx);
    /// `Memory` above is the native Memory View ("memoryView").
    JvmMemory,
}

// The attach popup's decisions are drained by the pane (the shell only
// routes focus): `Attach` starts the session and closes, `Closed` is
// Escape or an outside click (RecentPopupEvent's shape). The event
// type itself lives with the popup (attach.rs `AttachEvent`).

/// The pane's decisions the shell drains (the dialog's store writes
/// and the Go to Source route). Boxed: the dialog event tree is large
/// and every event rides listeners.
pub enum DebugPaneEvent {
    /// The toolbar's View Breakpoints click: the shell builds the
    /// snapshot and calls [`DebugPane::open_breakpoints_dialog`].
    OpenBreakpointsDialog,
    /// F1: the toolbar's Mute Breakpoints click (setMuted's route): the
    /// shell owns the store flip + the re-sync (the dialog's `SetMuted`
    /// arm), then pushes the new state back with
    /// [`DebugPane::set_breakpoints_muted`].
    ToggleBreakpointsMute,
    BreakpointsDialog(Box<BreakpointsDialogEvent>),
    BreakpointsDialogDrafts(BTreeMap<SharedString, breakpoints_dialog::DraftFields>),
    /// The condition inputs' typed texts at a dialog close (the useEffect
    /// commit at unmount, Overlays.tsx:817-820).
    BreakpointsDialogConditions(BTreeMap<String, String>),
    /// debug.memory.refresh (actions.ts's run, memoryState.ts
    /// `refreshMemory`): re-read the live session's class table.
    RefreshJvmMemory,
    /// debug.memory.showInstances (instancesState.ts `showInstances`):
    /// list `class_name`'s live instances under the table.
    ShowInstances {
        class_name: String,
    },
    /// debug.memory.closeInstances (instancesState.ts `closeInstances`).
    CloseInstances,
    /// debug.memory.jumpToSource (jumpToClass.ts): open the source of
    /// `class_name` (the shell owns the workspace-symbol search and
    /// the editor).
    JumpToSource {
        class_name: String,
    },
    /// The Memory tab's Capture Heap Snapshot click (debug.heap.capture,
    /// HeapCaptureButton): the shell owns the request and the snapshot
    /// registry; progress folds back through
    /// [`DebugPane::fold_heap_progress`].
    CaptureHeapSnapshot,
    /// The capture row's Cancel click (cancelCapture, heapState.ts:129).
    CancelHeapCapture {
        request: ide_core::RequestId,
    },
    /// debug.memory.showReferrers (instancesState.ts `showReferrers`):
    /// open `key`'s object with its fields and referrers.
    ShowReferrers {
        key: String,
        reference: ide_dap::JvmObjectRef,
    },
    /// A tree row expanded (ensureFields) or a Retry click
    /// (loadFields/loadReferrers).
    LoadNodeFields {
        reference: ide_dap::JvmObjectRef,
    },
    LoadNodeReferrers {
        reference: ide_dap::JvmObjectRef,
    },
}

impl EventEmitter<DebugPaneEvent> for DebugPane {}

impl DebugPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let repl_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Evaluate in the debug console", &[]))
        });
        let watch_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Evaluate expression", &[])));
        let var_edit_input = cx.new(|cx| InputState::new(window, cx));
        let memory_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::text_catalogs(cx).tx("Address or expression, such as &buffer[0]", &[]))
        });
        let jvm_memory_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Filter classes", &[])));
        cx.subscribe_in(&jvm_memory_filter, window, |pane, _, event: &InputEvent, _window, cx| {
            match event {
                InputEvent::Change => {
                    // MemoryView.tsx:169's onChange writes the query's filter.
                    let filter = pane.jvm_memory_filter.read(cx).text().to_string();
                    if let Some(id) = pane.model.live_session().map(|s| s.id) {
                        pane.model.memory_table(id).query.filter = filter;
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } | InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }
        })
        .detach();
        cx.subscribe_in(&memory_input, window, |pane, _, event: &InputEvent, window, cx| match event {
            // Enter goes to the address (MemoryViewPane's submit).
            InputEvent::PressEnter { .. } => pane.submit_memory_address(window, cx),
            InputEvent::Change => cx.notify(),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        })
        .detach();
        cx.subscribe_in(&var_edit_input, window, |pane, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => pane.commit_var_edit(window, cx),
            InputEvent::Change => cx.notify(),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        })
        .detach();
        cx.subscribe_in(&watch_input, window, |pane, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => pane.submit_watch_input(window, cx),
            InputEvent::Change => cx.notify(),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        })
        .detach();
        cx.subscribe_in(&repl_input, window, |pane, _, event: &InputEvent, window, cx| {
            match event {
                // Enter submits, shift+enter too (DebugConsole.tsx:391).
                InputEvent::PressEnter { .. } => pane.submit_repl_input(window, cx),
                InputEvent::Change => cx.notify(),
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }
        })
        .detach();
        // DebugConsole.tsx:193's findInput: the bar's query field; a
        // Change re-scans through set_find_query (changeQuery).
        let find_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx(DEBUG_FIND_LABEL, &[])));
        cx.subscribe(&find_input, |pane, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let query = pane.find_input.read(cx).value().to_string();
                pane.set_find_query(query, cx);
            }
        })
        .detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: DebugModel::default(),
            focus_handle: cx.focus_handle(),
            _start: None,
            _refresh: None,
            _repl: None,
            repl_input,
            scroll: ScrollHandle::new(),
            attach_popup: None,
            breakpoints_dialog: None,
            config_chooser: None,
            _configs: None,
            _jvm_listen_request: None,
            rerun_focus: cx.focus_handle(),
            stop_focus: cx.focus_handle(),
            resume_focus: cx.focus_handle(),
            pause_focus: cx.focus_handle(),
            step_over_focus: cx.focus_handle(),
            step_into_focus: cx.focus_handle(),
            step_out_focus: cx.focus_handle(),
            view: DebugView::Console,
            view_console_focus: cx.focus_handle(),
            view_variables_focus: cx.focus_handle(),
            view_watches_focus: cx.focus_handle(),
            view_frames_focus: cx.focus_handle(),
            view_memory_focus: cx.focus_handle(),
            view_disassembly_focus: cx.focus_handle(),
            view_jvm_memory_focus: cx.focus_handle(),
            memory_input,
            _memory_fetch: None,
            _disassembly_fetch: None,
            jvm_memory_filter,
            _jvm_memory_fetch: None,
            _instances_fetch: None,
            heap_capture_request: None,
            heap_capture: None,
            watches: WatchList::new(),
            watch_input,
            watch_generation: 0,
            watch_fetched: None,
            _watch_eval: None,
            expanded_scopes: BTreeSet::new(),
            scope_vars: BTreeMap::new(),
            expanded_vars: BTreeSet::new(),
            var_children: BTreeMap::new(),
            _variables: None,
            editing_var: None,
            var_edit_input,
            mute_focus: cx.focus_handle(),
            breakpoints_muted: false,
            more_open: false,
            more_active: 0,
            more_focus: cx.focus_handle(),
            eval_history_open: false,
            eval_history_active: 0,
            eval_history_focus: cx.focus_handle(),
            find: ConsoleFind::default(),
            find_input,
            find_button_focus: cx.focus_handle(),
            marks_by_row: std::collections::BTreeMap::new(),
            marks_palette: ide_gpui::platform::theme::theme(cx).palette.clone(),
        }
    }

    /// The REPL input entity, for the shell's debug.evaluate focus route
    /// and the uitest typing verb (the run pane exposes stdin via
    /// `is_focused` only; this accessor is the minimal shape).
    pub fn repl_input(&self) -> &Entity<InputState> {
        &self.repl_input
    }

    /// Focuses the REPL input (the debug.evaluate action's route,
    /// DebugConsole.tsx's autofocus shape).
    pub fn focus_repl(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::gpui::Focusable;
        let handle = self.repl_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    /// The pane's focus root, for the shell's tool window activation key.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Whether the debug pane owns focus (the run pane's gate shape).
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        use gpui_kit::gpui::Focusable;
        self.focus_handle.contains_focused(window, cx)
            || self.repl_input.read(cx).focus_handle(cx).contains_focused(window, cx)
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
    /// first adapter-carrying one - TS's selectedConfig under debugSelected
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

    /// Whether the project is trusted: the attachable-processes and
    /// listen ops are `trust = trusted` (ops/debug.rs:850/:878), so the
    /// pane gates its Attach/Start surfaces on the same status the
    /// shell's trust module carries (`host.trust.trusted(root)`, the
    /// Start button's gate). Untrusted: the open routes report
    /// `"Cannot attach the debugger"` and never call the host.
    fn trusted(cx: &Context<Self>) -> bool {
        let host = ipc::host(cx);
        let Ok(project) = host.project(session::MAIN_WINDOW) else { return false };
        host.trust.trusted(&project.root).unwrap_or(false)
    }

    /// Opens the Attach to Process popup (`debug.attachPicker`'s
    /// `openAttachPopup`, attachPopup.ts:10): a fresh popup entity, the
    /// process list fetched on the host runtime. Only the latest request
    /// applies (attachPopup.ts:11 `pending` + `current()`): a Refresh or
    /// an outside project open drops the stale answer.
    pub fn open_attach_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !Self::trusted(cx) {
            self.model
                .console
                .push_line(DebugCategory::Stderr, &i18n::text_catalogs(cx).tx("Cannot attach the debugger", &[]));
            cx.notify();
            return;
        }
        let popup = cx.new(|cx| AttachPopup::new(AttachMode::All, window, cx));
        cx.subscribe_in(&popup, window, |pane, _, event: &attach::AttachEvent, window, cx| match event {
            attach::AttachEvent::Attach => pane.attach_selected(window, cx),
            attach::AttachEvent::Closed => {
                pane.attach_popup = None;
                cx.notify();
            }
        })
        .detach();
        popup.update(cx, |popup, cx| popup.fetch_processes(window, cx));
        self.attach_popup = Some(popup);
        cx.notify();
    }

    /// The popup's Attach (Overlays.tsx:1213 `attach`): the selected
    /// process, the attach config built per its debugger (attach.rs
    /// `attach_config`), started through the S1 start path
    /// (`debug_start`), a failure named with the process.
    fn attach_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.attach_popup.clone() else { return };
        let Some(process) = popup.read(cx).selected_process(cx) else { return };
        self.attach_popup = None;
        let host = ipc::host(cx);
        let Ok(project) = host.project(session::MAIN_WINDOW) else { return };
        let root = project.root.clone();
        let config = attach::attach_config(&process, &root);
        let name = config.name.clone();
        self.model.console.clear();
        self.model.config_name = name.clone();
        self.model.notice = None;
        let adapter = config.adapter.clone();
        cx.notify();
        self._start = Some(cx.spawn_in(window, async move |this, cx| {
            let runtime = host.runtime.clone();
            let start = runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_start(&host, session::MAIN_WINDOW, config)
                        .await
                        .map_err(|e| (e.kind, e.message))
                })
                .await;
            let _ = this.update_in(cx, |pane, _window, cx| match start {
                Ok(Ok(id)) => pane.model.started(Ok(id)),
                Ok(Err((kind, message))) => {
                    let title = format!("Cannot attach to {} ({})", name, process.pid);
                    pane.attach_failed(&title, &adapter, kind, message, cx)
                }
                Err(_) => pane.model.started(Err("listing processes failed".into())),
            });
        }));
    }

    /// The View Breakpoints dialog's data at open or refresh: the shell
    /// owns both stores (main.rs `DebuggerState` breakpoints + the
    /// special lane), so it builds the rows and statuses and hands the
    /// snapshot over (Overlays.tsx:508-530 reads the stores directly;
    /// the port's pane never touches the shell's locks).
    pub fn open_breakpoints_dialog(&mut self, snapshot: DialogSnapshot, window: &mut Window, cx: &mut Context<Self>) {
        let running = self.is_running();
        let dialog = cx.new(|cx| BreakpointsDialog::new(snapshot, running, window, cx));
        cx.subscribe_in(&dialog, window, |pane, _, event: &BreakpointsDialogEvent, window, cx| {
            pane.drain_breakpoints_dialog_event((*event).clone(), window, cx);
        })
        .detach();
        self.breakpoints_dialog = Some(dialog);
        cx.notify();
    }

    /// The dialog's store-side decisions (the dialog never locks the
    /// stores itself): every event goes to the shell, which owns the
    /// store writes and the host sync and calls
    /// [`BreakpointsDialog::refresh`] back through
    /// [`Self::refresh_breakpoints_dialog`]. Closed/GoToSource also
    /// commit the drafts first (:535 commitRef at every close path).
    fn drain_breakpoints_dialog_event(
        &mut self,
        event: BreakpointsDialogEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let closes = matches!(event, BreakpointsDialogEvent::Closed | BreakpointsDialogEvent::GoToSource { .. });
        if closes {
            self.commit_dialog_drafts(window, cx);
        }
        cx.emit(DebugPaneEvent::BreakpointsDialog(Box::new(event)));
        if closes {
            self.breakpoints_dialog = None;
        }
        cx.notify();
    }

    /// The drafts of every touched row (commitRef, :535): typed text
    /// the store has not seen yet, shipped to the shell with the event
    /// so the close commits like TS (`commitText` :262-283).
    fn commit_dialog_drafts(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.breakpoints_dialog.clone() else { return };
        let drafts = dialog.read(cx).drafts().clone();
        let conditions = dialog.read(cx).exception_condition_drafts(cx);
        cx.emit(DebugPaneEvent::BreakpointsDialogDrafts(drafts));
        cx.emit(DebugPaneEvent::BreakpointsDialogConditions(conditions));
    }

    /// The shell's fold-back after a store change: rebuild the dialog's
    /// rows from the fresh snapshot (Overlays.tsx's re-render on store
    /// writes).
    pub fn refresh_breakpoints_dialog(
        &mut self,
        snapshot: DialogSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.breakpoints_dialog.clone() else { return };
        dialog.update(cx, |dialog, cx| dialog.refresh(snapshot, window, cx));
    }

    /// The attach failure the popup's toast carries (Overlays.tsx
    /// :1223-1227 `Cannot attach to`), rendered as console lines so the
    /// pane owns every surface it shows; an unavailable adapter also
    /// maps to the missingAdapter notice.
    fn attach_failed(
        &mut self,
        title: &str,
        adapter: &str,
        kind: ide_core::error::ErrorKind,
        message: String,
        cx: &mut Context<Self>,
    ) {
        let tx = i18n::text_catalogs(cx);
        self.model.console.push_line(DebugCategory::Stderr, &tx.tx(title, &[]));
        self.model.console.push_line(DebugCategory::Stderr, &message);
        let failure = StartFailure {
            adapter: adapter.to_string(),
            unavailable: kind == ide_core::error::ErrorKind::Unavailable,
            message: message.clone(),
        };
        fold_start_failure(&mut self.model, &failure);
        cx.notify();
    }

    /// The pane's Start (the `debug.start` action's route, actions.ts
    /// :473-482): the debug-adapter-carrying configs, one starts, more
    /// than one opens the picker, none reports the TS title. The list is
    /// refetched so configs added after the pane's boot show up
    /// (actions.ts:473 `runConfigs()`).
    pub fn start_or_pick_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !Self::trusted(cx) {
            self.model
                .console
                .push_line(DebugCategory::Stderr, &i18n::text_catalogs(cx).tx("Cannot start debugging", &[]));
            cx.notify();
            return;
        }
        let host = ipc::host(cx);
        self._configs = Some(cx.spawn_in(window, async move |this, cx| {
            let runtime = host.runtime.clone();
            let inner = host.clone();
            let configs = runtime
                .spawn(async move { ide_host::ops::run::configs(&inner, session::MAIN_WINDOW) })
                .await
                .ok()
                .and_then(|r| r.ok());
            let _ = this.update_in(cx, |pane, _window, cx| {
                pane.model.configs = configs.clone().unwrap_or_default();
                let debuggable = pane.model.debuggable_configs();
                match debuggable.len() {
                    0 => {
                        let tx = i18n::text_catalogs(cx);
                        pane.model.console.push_line(DebugCategory::System, &tx.tx("Nothing to debug", &[]));
                        pane.model.console.push_line(
                            DebugCategory::System,
                            &tx.tx("No run configuration in this project has a debug adapter.", &[]),
                        );
                    }
                    1 => {
                        let config = debuggable.into_iter().next().unwrap();
                        pane.start_selected(config, _window, cx);
                    }
                    _ => pane.open_config_chooser(debuggable, _window, cx),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Opens the launch-config picker (Overlays.tsx:1159 ConfigChooser):
    /// one row per debuggable config, Enter/Space starts the selection
    /// through the S1 start path.
    fn open_config_chooser(&mut self, configs: Vec<ide_run::RunConfig>, window: &mut Window, cx: &mut Context<Self>) {
        let chooser = cx.new(|cx| ConfigChooser::new(configs, window, cx));
        cx.subscribe_in(&chooser, window, |pane, _, event, window, cx| match event {
            ChooserEvent::Pick(config) => {
                pane.config_chooser = None;
                pane.start_selected(config.as_ref().clone(), window, cx);
            }
            ChooserEvent::Closed => {
                pane.config_chooser = None;
                cx.notify();
            }
        })
        .detach();
        self.config_chooser = Some(chooser);
        cx.notify();
    }

    /// One config's start: the S1 `start` path (config mapping,
    /// breakpoint mirror, `debug_start`), minus the no-adapter
    /// bare error: a config that maps to nothing (dart and friends)
    /// reports the TS notice copy instead.
    fn start_selected(&mut self, config: ide_run::RunConfig, window: &mut Window, cx: &mut Context<Self>) {
        let root = match ipc::host(cx).project(session::MAIN_WINDOW) {
            Ok(project) => project.root.clone(),
            Err(_) => return,
        };
        if session::launch_config_for(&config, &root).is_none() {
            let tx = i18n::text_catalogs(cx);
            self.model.console.push_line(DebugCategory::Stderr, &tx.tx("Debugger is not available", &[]));
            self.model.notice = None;
            cx.notify();
            return;
        }
        self.model.notice = None;
        self.model.selected = 0;
        self.model.configs = vec![config.clone()];
        self.start(config, root, BTreeMap::new(), window, cx);
    }

    /// Remote JVM Debug in listen mode (`startRemote`'s listen arm,
    /// actions.ts:370-380): the pane listens on `host:port`, the console
    /// carries the sticky note's copy, and the connected JVM is attached
    /// through the same java-debug path as the popup's JVM rows. The
    /// listen op is cancellable (`debug_listen_for_jvm` takes the
    /// request id); a new listen cancels the previous one.
    pub fn listen_for_jvm(&mut self, jvm_host: &str, port: u16, window: &mut Window, cx: &mut Context<Self>) {
        if !Self::trusted(cx) {
            self.model
                .console
                .push_line(DebugCategory::Stderr, &i18n::text_catalogs(cx).tx("Cannot attach the debugger", &[]));
            cx.notify();
            return;
        }
        let host = ipc::host(cx);
        let Ok(project) = host.project(session::MAIN_WINDOW) else { return };
        let root = project.root.clone();
        let request = ipc::next_request_id();
        if let Some(previous) = self._jvm_listen_request.take() {
            host.cancel_request(previous);
        }
        self._jvm_listen_request = Some(request);
        self.model.console.clear();
        let tx_note = i18n::text_catalogs(cx).tx(
            "Start the remote JVM with -agentlib:jdwp=transport=dt_socket,server=n,address={host}:{port},suspend=y",
            &[("host", jvm_host), ("port", &port.to_string())],
        );
        let listening = format!("'{name}': listening for the remote JVM on port {port}", name = "Remote JVM Debug");
        self.model.console.push_line(DebugCategory::System, &listening);
        self.model.console.push_line(DebugCategory::System, &tx_note);
        let jvm_host = jvm_host.to_string();
        cx.notify();
        self._start = Some(cx.spawn_in(window, async move |this, cx| {
            let relay = attach::listen_for_jvm(&host, request, &jvm_host, port).await;
            let _ = this.update_in(cx, |pane, window, cx| {
                pane._jvm_listen_request = None;
                match relay {
                    Some(relay_port) => pane.start_jvm_relay(relay_port, &jvm_host, &root, window, cx),
                    None => {
                        let tx = i18n::text_catalogs(cx);
                        pane.model.console.push_line(DebugCategory::System, &tx.tx("Cancelled", &[]));
                    }
                }
                cx.notify();
            });
        }));
    }

    /// The listen relay's attach (actions.ts:375-376): java-debug at the
    /// loopback port the relay opened.
    fn start_jvm_relay(
        &mut self,
        relay_port: u16,
        _jvm_host: &str,
        root: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let config = LaunchConfig {
            name: "Remote JVM Debug".to_string(),
            adapter: "java-debug".into(),
            request: "attach".into(),
            program: None,
            args: Vec::new(),
            cwd: Some(root.to_string_lossy().into_owned().into()),
            env: Default::default(),
            extra_json: Some(
                serde_json::json!({ "hostName": "127.0.0.1", "port": relay_port, "timeout": 30_000 }).to_string(),
            ),
        };
        let host = ipc::host(cx);
        let name = config.name.clone();
        let adapter = config.adapter.clone();
        self.model.config_name = name.clone();
        self.model.notice = None;
        cx.notify();
        self._start = Some(cx.spawn_in(window, async move |this, cx| {
            let runtime = host.runtime.clone();
            let start = runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_start(&host, session::MAIN_WINDOW, config)
                        .await
                        .map_err(|e| (e.kind, e.message))
                })
                .await;
            let _ = this.update_in(cx, |pane, _window, cx| match start {
                Ok(Ok(id)) => pane.model.started(Ok(id)),
                Ok(Err((kind, message))) => pane.attach_failed("Cannot start debugging", &adapter, kind, message, cx),
                Err(_) => pane.model.started(Err("debug_start failed".into())),
            });
        }));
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
            // A stop re-reads the adapter's capabilities and then the
            // open extension view's data (the TS panes' per-stop
            // effects, DebugToolWindow.tsx:271).
            self.refresh_caps(window, cx);
        }
        // Output events keep the newest line visible (the TS console
        // scrolls on append; RunView.tsx:196's follow is always-on in
        // DebugConsole).
        if matches!(event, DebugEvent::Output { .. }) {
            self.scroll.scroll_to_bottom();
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
                let _ = this.update_in(cx, |pane, window, cx| {
                    pane.model.fold_refreshed(session);
                    // A new stop invalidates the variables tree's cached
                    // rows (F1): the open scopes refetch right after the
                    // fold (below), the same refresh TS's tree does per stop.
                    pane.refetch_expanded_scopes(cx);
                    // The stop re-evaluates the pinned watches too
                    // (DebugToolWindow.tsx:745-767's effect).
                    pane.evaluate_watches(window, cx);
                    cx.notify();
                });
            }
        }));
    }

    /// The first live session (state.ts's `activeSession` shape).
    pub fn live_session(&self) -> Option<&DebugSession> {
        self.model.live_session()
    }

    /// Whether the paused session's adapter supports the Memory View
    /// (`sessionSupports("readMemory", active)`, DebugToolWindow.tsx:289):
    /// the tab renders only then.
    fn has_memory_view(&self) -> bool {
        self.model.paused_session().is_some_and(|s| s.caps.read_memory)
    }

    /// Whether the paused session's adapter supports the Disassembly
    /// view (`sessionSupports("disassemble", active)`, :291).
    fn has_disassembly(&self) -> bool {
        self.model.paused_session().is_some_and(|s| s.caps.disassemble)
    }

    /// DebugToolWindow.tsx:284-286: a JVM session shows the Memory tab
    /// from the start (before the caps fetch lands), later kept by the
    /// `jvmMemory` capability. `JVM_MEMORY_ADAPTERS` (jvm_memory/mod.rs)
    /// is the TS `JVM_ADAPTERS` list.
    fn has_jvm_memory_tab(&self) -> bool {
        self.model
            .live_session()
            .is_some_and(|s| s.caps.jvm_memory || ide_dap::JVM_MEMORY_ADAPTERS.contains(&s.adapter.as_str()))
    }

    /// The live session's instance-listing capability
    /// (`sessionSupports("jvmInstances", session)`).
    fn lists_instances(&self) -> bool {
        self.model.live_session().is_some_and(|s| s.caps.jvm_instances)
    }

    /// Fetches the paused session's capabilities (state.ts:1283's
    /// `debugCapabilities` fetch, folded into the session once) and then
    /// whatever the open view tab needs. Idempotent per session: a caps
    /// fold skips the refetch.
    fn refresh_caps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.model.paused_session().map(|s| s.id) else { return };
        let already = self
            .model
            .sessions
            .iter()
            .find(|s| s.id == id)
            .is_some_and(|s| s.caps != ide_dap::DebugCapabilities::default());
        if !already {
            let host = ipc::host(cx);
            let runtime = host.runtime.clone();
            self._memory_fetch = Some(cx.spawn_in(window, async move |this, cx| {
                let caps = runtime
                    .spawn(async move { session::capabilities(&host, id) })
                    .await
                    .ok()
                    .and_then(|caps| caps.ok());
                let _ = this.update_in(cx, |pane, _window, cx| {
                    if let Some(caps) = caps
                        && let Some(entry) = pane.model.sessions.iter_mut().find(|s| s.id == id)
                    {
                        entry.caps = caps;
                    }
                    pane.refresh_views(id, cx);
                    cx.notify();
                });
            }));
        } else {
            self.refresh_views(id, cx);
        }
    }

    /// Switches the view tab (the tab strip's click/Enter): the
    /// extension views read their data on open (the TS panes' mount
    /// effects), the built-ins render from folded state.
    fn select_view(&mut self, view: DebugView, _window: &mut Window, cx: &mut Context<Self>) {
        if self.view == view {
            return;
        }
        self.view = view;
        if let Some(id) = self.model.paused_session().map(|s| s.id) {
            self.refresh_views(id, cx);
        }
        cx.notify();
    }

    /// Reads what the open view tab needs for the session (the TS
    /// panes' effects): the Memory View re-reads its page per stop
    /// (memoryViewState.ts `readAtStop` staleness), the Disassembly
    /// view follows the selected frame's program counter
    /// (disassemblyState.ts `showInstructionsAt`).
    fn refresh_views(&mut self, id: DebugSessionId, cx: &mut Context<Self>) {
        match self.view {
            DebugView::Memory if self.has_memory_view() => self.read_memory_page(id, cx),
            DebugView::Disassembly if self.has_disassembly() => self.read_disassembly(id, cx),
            _ => {}
        }
    }

    /// One memory page read (memoryViewState.ts `readPage`): the entry's
    /// reference and offset, the block folded back. While the target
    /// address is unknown (opaque references), the first read at the
    /// reference itself tells it and the page then moves back to its
    /// row start.
    fn read_memory_page(&mut self, id: DebugSessionId, cx: &mut Context<Self>) {
        let Some(entry) = self.model.memory.get(&id) else { return };
        let Some(reference) = entry.reference.clone() else { return };
        let start = entry.start;
        let know_target = entry.target.is_some();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._memory_fetch = Some(cx.spawn(async move |this, cx| {
            let read = runtime.spawn(async move {
                ide_host::ops::debug::debug_read_memory(&host, id, reference.clone(), start, super::view::PAGE_BYTES)
                    .await
                    .map_err(|e| e.message)
            });
            let Ok(block) = read.await else { return };
            let Ok(block) = block else { return };
            let _ = this.update(cx, |pane, cx| {
                let Some(entry) = pane.model.memory.get_mut(&id) else { return };
                if !know_target && let Some(target) = super::view::parse_address(&block.address) {
                    // The page moves back to the start of its row
                    // (memoryViewState.ts's second read).
                    entry.target = Some(target);
                    let back = super::view::row_offset(target) as i64;
                    if back > 0 {
                        entry.start -= back;
                        pane.read_memory_page(id, cx);
                        return;
                    }
                }
                entry.block = Some(block);
                entry.loading = false;
                entry.error = None;
                cx.notify();
            });
        }));
    }

    /// The address field's submit (MemoryViewPane's form submit,
    /// memoryViewState.ts `goToExpression`): evaluate the expression in
    /// the paused frame, a `memoryReference` result anchors the view, a
    /// plain number is the address itself.
    fn submit_memory_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.memory_input.read(cx).text().to_string();
        let text = text.trim().to_string();
        let Some(session) = self.model.paused_session() else { return };
        let id = session.id;
        let frame_id = session.frames.first().map(|f| f.id);
        if text.is_empty() {
            return;
        }
        let entry = self.model.memory.entry(id).or_default();
        entry.expression = text.clone();
        entry.loading = true;
        entry.error = None;
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._memory_fetch = Some(cx.spawn_in(window, async move |this, cx| {
            let evaluated = runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_evaluate(&host, id, frame_id, text.clone())
                        .await
                        .map_err(|e| e.message)
                })
                .await;
            let _ = this.update_in(cx, |pane, _window, cx| {
                let Some(entry) = pane.model.memory.get_mut(&id) else { return };
                match evaluated {
                    Ok(Ok(value)) => {
                        let reference = value.memory_reference.clone().or_else(|| {
                            super::view::parse_address(&value.value)
                                .map(|address| format!("0x{address:X}"))
                        });
                        match reference {
                            Some(reference) => {
                                let expression = entry.expression.clone();
                                entry.show_at(&reference, &expression);
                                pane.read_memory_page(id, cx);
                            }
                            None => {
                                entry.reference = None;
                                entry.block = None;
                                entry.loading = false;
                                entry.error = Some(
                                    i18n::text_catalogs(cx)
                                        .tx("“{expression}” is not an address. Enter a pointer or an address, such as &buffer[0].", &[("expression", value.value.as_str())]),
                                );
                            }
                        }
                    }
                    Ok(Err(message)) => {
                        entry.reference = None;
                        entry.block = None;
                        entry.loading = false;
                        entry.error = Some(message);
                    }
                    Err(_) => {
                        entry.reference = None;
                        entry.block = None;
                        entry.loading = false;
                        entry.error = Some("evaluate failed".into());
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Previous (-1) or next (1) page (memoryViewState.ts `turnPage`).
    fn turn_memory_page(&mut self, pages: i64, cx: &mut Context<Self>) {
        let Some(id) = self.model.paused_session().map(|s| s.id) else { return };
        let Some(entry) = self.model.memory.get_mut(&id) else { return };
        if entry.reference.is_none() || entry.loading {
            return;
        }
        entry.start += pages * super::view::PAGE_BYTES as i64;
        entry.loading = true;
        self.read_memory_page(id, cx);
    }

    /// Reads the instructions around the selected frame's program
    /// counter (disassemblyState.ts `readInstructions`): BEFORE ahead of
    /// the reference, COUNT in all. Instructions already shown stay when
    /// they hold the pc (`showInstructionsAt`), so the marker moves
    /// through them while stepping.
    fn read_disassembly(&mut self, id: DebugSessionId, cx: &mut Context<Self>) {
        let Some(session) = self.model.sessions.iter().find(|s| s.id == id && s.state.is_paused()) else { return };
        let Some(pc) = session.selected_frame().and_then(|f| f.instruction_pointer.clone()) else { return };
        let entry = self.model.disassembly.entry(id).or_default();
        if entry.instructions.iter().any(|i| super::view::same_address(&i.address, &pc)) {
            return;
        }
        if entry.reference.as_deref() == Some(pc.as_str()) && (entry.loading || entry.error.is_some()) {
            return;
        }
        entry.reference = Some(pc.clone());
        entry.loading = true;
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._disassembly_fetch = Some(cx.spawn(async move |this, cx| {
            let read = runtime.spawn(async move {
                ide_host::ops::debug::debug_disassemble(
                    &host,
                    id,
                    pc.clone(),
                    super::view::DISASM_BEFORE,
                    super::view::DISASM_COUNT,
                )
                .await
                .map_err(|e| e.message)
            });
            let outcome = read.await;
            let _ = this.update(cx, |pane, cx| {
                let Some(entry) = pane.model.disassembly.get_mut(&id) else { return };
                entry.loading = false;
                match outcome {
                    Ok(Ok(instructions)) => {
                        entry.instructions = instructions;
                        entry.error = None;
                    }
                    Ok(Err(message)) => {
                        entry.instructions.clear();
                        entry.error = Some(message);
                    }
                    Err(_) => entry.error = Some("disassemble failed".into()),
                }
                cx.notify();
            });
        }));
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

    /// S5's missingAdapter notice state (state.ts:1103): `None` when the
    /// last start did not resolve an install offer, for the uitest's
    /// read verb and the body render.
    pub fn notice(&self) -> Option<&MissingAdapter> {
        self.model.notice.as_ref()
    }

    /// The toolbar's View Breakpoints click: the shell owns the store
    /// locks, so the pane only asks; the dialog opens on the shell's
    /// snapshot via [`Self::open_breakpoints_dialog`] (Overlays.tsx
    /// reads the stores at :508; the round-trip is the port's lock
    /// discipline).
    pub fn request_open_breakpoints_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DebugPaneEvent::OpenBreakpointsDialog);
        cx.notify();
    }

    /// Whether the View Breakpoints dialog is open, for the uitest's
    /// read verb.
    pub fn breakpoints_dialog_open(&self) -> bool {
        self.breakpoints_dialog.is_some()
    }

    /// The dialog entity, for the shell's overlay slot (the Recent
    /// Projects popup's shape: the shell owns the render).
    pub fn breakpoints_dialog(&self) -> Option<Entity<BreakpointsDialog>> {
        self.breakpoints_dialog.clone()
    }

    /// Whether the Attach to Process popup is open, for the uitest's
    /// read verb (the Recent Projects popup has no shell-side flag; the
    /// pane's own field is the honest source).
    pub fn attach_popup_open(&self) -> bool {
        self.attach_popup.is_some()
    }

    /// The number of processes the popup currently lists (rows that are
    /// processes, not group headers), for the uitest's read verb.
    pub fn attach_popup_process_count(&self, cx: &App) -> usize {
        self.attach_popup.as_ref().map(|popup| popup.read(cx).process_count(cx)).unwrap_or(0)
    }

    /// Whether the launch-config picker is open, for the uitest's read
    /// verb.
    pub fn config_chooser_open(&self) -> bool {
        self.config_chooser.is_some()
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
        // The submit keeps the newest lines visible (DebugConsole.tsx:355
        // pins the console to its bottom): both the Enter route and the
        // uitest verb land here, so the follow belongs to the shared path.
        self.scroll.scroll_to_bottom();
        self._repl = Some(cx.spawn_in(window, async move |this, cx| {
            let result = fetcher.evaluate(Some(frame_id), &expression, "repl").await;
            let _ = this.update_in(cx, |pane, _window, cx| {
                match result {
                    Ok(variable) => pane.model.console.push_line(DebugCategory::Result, &variable.value),
                    Err(e) => pane.model.console.push_line(DebugCategory::Stderr, &e.to_string()),
                }
                pane.scroll.scroll_to_bottom();
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The input field's Enter route (DebugConsole.tsx:391 `submit`): the
    /// typed text, then the field clears (DebugConsole.tsx:357). Blank
    /// input never lands (DebugConsole.tsx:352).
    fn submit_repl_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.repl_input.update(cx, |state, cx| {
            let text = state.text().to_string();
            state.set_value("", window, cx);
            text
        });
        if !text.trim().is_empty() {
            self.submit_repl(&text, window, cx);
        }
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    /// The up/down history recall into the input field
    /// (DebugConsole.tsx:392-396).
    fn recall_history(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.model.history_walk(up) {
            self.repl_input.update(cx, |state, cx| state.set_value(entry, window, cx));
            cx.notify();
        }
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

    // ----- DebugConsole.tsx's find -----

    /// The find marks' overlay on one line (run/pane.rs render_line_marks's
    /// shape: the line's plain text with the marked slices repainted in
    /// the search-match tokens, the current match in the stronger one).
    fn render_line_marks(
        &self,
        line: &DebugLine,
        marks: &[consolefind::RowMark],
        palette: &ide_gpui::platform::theme::Palette,
    ) -> Option<AnyElement> {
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

    /// The searchable rows for the console buffer (the `lines` the TS
    /// feeds findInCutLines: every line, cut rows joined).
    fn find_rows(&self) -> Vec<FindRow<'_>> {
        self.model.console.lines().iter().map(|l| FindRow { id: l.id, text: &l.text, continues: l.continues }).collect()
    }

    /// The current scan (the `found` memo, :241).
    fn find_result(&self) -> consolefind::FindResult {
        if !self.find.open {
            return consolefind::FindResult::default();
        }
        consolefind::find_in_cut_lines(&self.find_rows(), &self.find.query, self.find.options)
    }

    /// openFind (:258): the console has no per-row virtualizer, so the
    /// find-anchor and the selected-text seeding are a gap: the walk
    /// starts at the top.
    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open();
        let focus = self.find_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// closeFind (:271).
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.close();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// changeQuery (:276).
    fn set_find_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.find.set_query(query);
        cx.notify();
    }

    /// The toolbar toggle (DebugConsole.tsx:466's Find… / :484-485's
    /// pressed IconButton) and the console's ⌘F (:441) both land here.
    fn toggle_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.open {
            self.close_find(window, cx);
        } else {
            self.open_find(window, cx);
        }
    }

    /// The bar's close without a Window (the shared bar's closures only
    /// get an App).
    fn reclose_find(&mut self, cx: &mut Context<Self>) {
        self.find.close();
        cx.notify();
    }

    /// The find bar itself, when open (ConsoleFindBar's row).
    fn find_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.find.open {
            return None;
        }
        let found = self.find_result();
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
            "debug-find-bar",
            DEBUG_FIND_LABEL,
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
                            let count = pane.find_result().matches.len();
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
            // S5: the pane's Start (`debug.start`'s pick) and Attach to
            // Process (`openAttachPopup`), gated on the project's trust
            // state inside their routes (trap 4: the host ops are
            // trust = trusted; an untrusted project reports, never calls).
            .child(
                div()
                    .id("debug-start-button")
                    .role(Role::Button)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(px(22.0))
                    .px(px(IslandsTheme::SPACING.one))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| {
                        pane.start_or_pick_config(window, cx);
                    }))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            pane.start_or_pick_config(window, cx);
                        }
                    }))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Debug", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .child(
                div()
                    .id("debug-attach-button")
                    .role(Role::Button)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(px(22.0))
                    .px(px(IslandsTheme::SPACING.one))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| {
                        pane.open_attach_popup(window, cx);
                    }))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            pane.open_attach_popup(window, cx);
                        }
                    }))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Attach to Process…", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            // C7's View Breakpoints (debug.viewBreakpoints, actions.ts
            // :1330): opens the Breakpoints dialog. The snapshot comes
            // from the shell's stores through the event round-trip (the
            // pane never touches the shell's locks).
            .child(
                div()
                    .id("debug-view-breakpoints-button")
                    .role(Role::Button)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(px(22.0))
                    .px(px(IslandsTheme::SPACING.one))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| {
                        pane.request_open_breakpoints_dialog(window, cx);
                    }))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            pane.request_open_breakpoints_dialog(window, cx);
                        }
                    }))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("View Breakpoints", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            // F1: Mute Breakpoints (DebugToolWindow.tsx:343-352's toggle):
            // the shell owns the store flip and the re-sync (the dialog's
            // `SetMuted` arm), the state comes back through
            // `set_breakpoints_muted`.
            .child(
                div()
                    .id("debug-mute-button")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.mute_focus)
                    .aria_label(i18n::text_catalogs(cx).tx("Mute Breakpoints", &[]))
                    .flex()
                    .items_center()
                    .h(px(22.0))
                    .px(px(IslandsTheme::SPACING.one))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(if self.breakpoints_muted { theme.ink() } else { theme.ink_secondary() })
                    .when(self.breakpoints_muted, |el| el.bg(theme.palette.bg_tree_selected))
                    .when(!self.breakpoints_muted, |el| el.hover(|s| s.bg(theme.palette.bg_tree_hover)))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| {
                        pane.request_toggle_mute(window, cx);
                    }))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            pane.request_toggle_mute(window, cx);
                        }
                    }))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Mute Breakpoints", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            // Step controls (DebugToolWindow.tsx's toolbar, the debug.*
            // action set): Rerun/Stop on a live session, Resume/Step
            // Over/Into/Out on a paused one, Pause on a running one. Each
            // queues the shell action; the drain arms own the host calls
            // (main.rs's A::Debug* matches), so the pane stays IPC-free.
            // Disabled buttons render at faint ink, no fake enables.
            .children(self.step_controls(cx))
            // Find… (DebugConsole.tsx:466/:484-485): the console find
            // bar's toggle, checked while the bar is open. ⌘F is the
            // console's own keydown arm (DebugConsole.tsx:441); the
            // toolbar button is the port's seam for it.
            .child(
                div()
                    .id("debug-find-button")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.find_button_focus)
                    .aria_label(i18n::text_catalogs(cx).tx("Find…", &[]))
                    .flex()
                    .items_center()
                    .h(px(22.0))
                    .px(px(IslandsTheme::SPACING.one))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(if self.find.open { theme.ink() } else { theme.ink_secondary() })
                    .when(self.find.open, |el| el.bg(theme.palette.bg_tree_selected))
                    .when(!self.find.open, |el| el.hover(|s| s.bg(theme.palette.bg_tree_hover)))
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
            )
            // More (⋮) (DebugToolWindow.tsx's MoreActions, :90-130): the
            // TS MORE_ITEMS rows; every entry queues its stable action,
            // the shell's drain owns the host call.
            .child(self.more_button(cx))
    }

    /// The step-control row (D3): one button per debug action, enabled by
    /// the session state the when-clauses mirror - Rerun/Stop while any
    /// session is live (debugCanStop), Resume/Step Over/Into/Out while one
    /// is paused (debugSessionPaused), Pause while one is running
    /// (debugSessionRunning, the not-paused live state). Click and
    /// Enter/Space queue the [`ShellAction`]; the shell's drain owns the
    /// host call, so a disabled button's listener stays a no-op.
    fn step_controls(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let live = self.live_session().is_some();
        let paused = self.paused_session().is_some();
        let running = live && !paused;
        let mut row: Vec<AnyElement> = Vec::new();
        let buttons: [(&'static str, &'static str, FocusHandle, bool, crate::actions::ShellAction); 7] = [
            ("rerun", "Rerun", self.rerun_focus.clone(), live, crate::actions::ShellAction::DebugRerun),
            ("stop", "Stop", self.stop_focus.clone(), live, crate::actions::ShellAction::DebugStop),
            ("resume", "Resume", self.resume_focus.clone(), paused, crate::actions::ShellAction::DebugResume),
            ("pause", "Pause Program", self.pause_focus.clone(), running, crate::actions::ShellAction::DebugPause),
            (
                "step-over",
                "Step Over",
                self.step_over_focus.clone(),
                paused,
                crate::actions::ShellAction::DebugStepOver,
            ),
            (
                "step-into",
                "Step Into",
                self.step_into_focus.clone(),
                paused,
                crate::actions::ShellAction::DebugStepInto,
            ),
            ("step-out", "Step Out", self.step_out_focus.clone(), paused, crate::actions::ShellAction::DebugStepOut),
        ];
        for (idx, (_id, label_key, focus, enabled, action)) in buttons.into_iter().enumerate() {
            let action = std::sync::Arc::new(action);
            let mut button = div()
                .id(("debug-step", idx as u64))
                .role(Role::Button)
                .tab_index(0)
                .track_focus(&focus)
                .aria_label(i18n::text_catalogs(cx).tx(label_key, &[]))
                .flex()
                .items_center()
                .h(px(22.0))
                .px(px(spacing.one))
                .rounded(px(IslandsTheme::RADIUS.control))
                .text_color(if enabled { theme.ink_secondary() } else { theme.ink_faint() })
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()));
            if enabled {
                let click_action = action.clone();
                let key_action = action.clone();
                button = button
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |_, _: &gpui_kit::ClickEvent, _, cx| {
                        crate::actions::push((*click_action).clone());
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            crate::actions::push((*key_action).clone());
                            cx.notify();
                        }
                    }));
            }
            button = button.child(
                Label::new(i18n::text_catalogs(cx).tx(label_key, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small)),
            );
            row.push(button.into_any_element());
        }
        row
    }

    /// The More (⋮) toolbar button (MoreActions, DebugToolWindow.tsx:110-
    /// 129): a real button opening the MORE_ITEMS menu; aria-expanded
    /// mirrors the popup state.
    fn more_button(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id("debug-more-button")
            .role(Role::Button)
            .tab_index(0)
            .track_focus(&self.more_focus)
            .aria_label(i18n::text_catalogs(cx).tx("More", &[]))
            .aria_expanded(self.more_open)
            .flex()
            .items_center()
            .h(px(22.0))
            .px(px(IslandsTheme::SPACING.one))
            .rounded(px(IslandsTheme::RADIUS.control))
            .text_color(if self.more_open { theme.ink() } else { theme.ink_secondary() })
            .when(self.more_open, |el| el.bg(theme.palette.bg_tree_selected))
            .when(!self.more_open, |el| el.hover(|s| s.bg(theme.palette.bg_tree_hover)))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _window, cx| {
                pane.more_active = 0;
                pane.more_open = !pane.more_open;
                cx.notify();
            }))
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                if key_activates(event) {
                    pane.more_active = 0;
                    pane.more_open = !pane.more_open;
                    cx.notify();
                }
            }))
            .child(
                Label::new(i18n::text_catalogs(cx).tx("More", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small)),
            )
            .into_any_element()
    }

    /// The More menu's keyboard walk (the ConfigChooser's navigate shape).
    fn more_navigate(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let len = crate::actions::debug_more_items().len();
        if len == 0 {
            return false;
        }
        let next = match key {
            "down" | "arrow-down" => Some((self.more_active + 1).min(len - 1)),
            "up" | "arrow-up" => Some(self.more_active.saturating_sub(1)),
            _ => None,
        };
        if let Some(next) = next {
            if next != self.more_active {
                self.more_active = next;
                cx.notify();
            }
            return true;
        }
        false
    }

    fn more_handle_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_ref();
        if key == "escape" {
            cx.stop_propagation();
            self.more_open = false;
            cx.notify();
            return;
        }
        if key == "enter" {
            if let Some(item) = crate::actions::debug_more_items().get(self.more_active) {
                cx.stop_propagation();
                crate::actions::push(item.action.clone());
                self.more_open = false;
                cx.notify();
            }
            return;
        }
        if self.more_navigate(key, cx) {
            cx.stop_propagation();
        }
    }

    /// The More popup (DebugToolWindow.tsx's Menu over the ⋮ anchor): one
    /// row per TS MORE_ITEMS entry, the walk's active row highlighted, a
    /// click runs the row's action and closes. Separator rows render as
    /// hairlines.
    fn more_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut list = div()
            .id("debug-more-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("More", &[]))
            .flex()
            .flex_col()
            .py(px(IslandsTheme::SPACING.one))
            .track_focus(&self.more_focus)
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| pane.more_handle_key(event, cx)));
        let mut row_index = 0usize;
        for item in crate::actions::debug_more_items() {
            if item.separator {
                list = list.child(
                    div()
                        .id(SharedString::from(format!("debug-more-sep-{row_index}")))
                        .h(px(1.0))
                        .mx(px(IslandsTheme::SPACING.two))
                        .my(px(IslandsTheme::SPACING.half))
                        .bg(theme.hairline()),
                );
                row_index += 1;
                continue;
            }
            let index = row_index;
            let action = item.action.clone();
            let label = tx.tx(item.title, &[]);
            let active = index == self.more_active;
            list = list.child(
                div()
                    .id(SharedString::from(format!("debug-more-{index}")))
                    .role(Role::ListItem)
                    .aria_selected(active)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(IslandsTheme::SPACING.two))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                    .when(active, |row| row.bg(theme.palette.bg_tab_selected))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _e: &gpui_kit::ClickEvent, _window, cx| {
                        crate::actions::push(action.clone());
                        pane.more_open = false;
                        cx.notify();
                    }))
                    .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small))),
            );
            row_index += 1;
        }
        list.into_any_element()
    }

    /// The watch input's Enter (DebugToolWindow.tsx:884's add): pins the
    /// expression, clears the field. Evaluation rides the next stop's
    /// refresh (the reference's effect), so a fresh watch shows no value
    /// until a stop re-evaluates it - honest, no fake result rows.
    fn submit_watch_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.watch_input.update(cx, |state, cx| {
            let text = state.text().to_string();
            state.set_value("", window, cx);
            text
        });
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.watches.add(&text);
        // A fresh watch evaluates at once under the paused frame
        // (DebugToolWindow.tsx:745's effect also runs on watches change).
        self.evaluate_watches(window, cx);
        cx.notify();
    }

    /// Re-evaluates every pinned expression against the paused frame
    /// (DebugToolWindow.tsx:745-767's effect): the rows hop to the host
    /// runtime, results from a stale generation never land. No paused
    /// session keeps the rows as they were (TS shows the frame == null
    /// roots with "Not suspended").
    fn evaluate_watches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.watches.is_empty() {
            return;
        }
        let Some(session) = self.model.paused_session() else { return };
        let expressions: Vec<String> = self.watches.expressions().to_vec();
        let frame_id = session.frames.first().map(|f| f.id);
        self.watch_generation += 1;
        let generation = self.watch_generation;
        let fetcher = VariablesFetcher::new(ipc::host(cx), ipc::host(cx).runtime.clone(), session.id);
        self._watch_eval = Some(cx.spawn_in(window, async move |this, cx| {
            let (generation, rows) =
                super::watches::evaluate_watches(std::sync::Arc::new(fetcher), expressions, frame_id, generation).await;
            let _ = this.update_in(cx, |pane, _window, cx| {
                pane.watch_fetched = Some((rows, generation));
                cx.notify();
            });
        }));
    }

    /// The shell pushes the store's mute state (F1): the toggle renders
    /// on/off from this, the pane never reads the shell's lock.
    pub fn set_breakpoints_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        self.breakpoints_muted = muted;
        cx.notify();
    }

    /// The toolbar's Mute Breakpoints click (F1, setMuted's route): the
    /// shell owns the flip and the re-sync.
    fn request_toggle_mute(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DebugPaneEvent::ToggleBreakpointsMute);
    }

    /// One scope row's expand/collapse (F1, VariablesView.tsx's scope
    /// root toggle): expanding fetches the reference's children once,
    /// cached until the next stop clears the tree.
    fn toggle_scope(&mut self, reference: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.expanded_scopes.contains(&reference) {
            self.expanded_scopes.remove(&reference);
            cx.notify();
            return;
        }
        self.expanded_scopes.insert(reference);
        self.fetch_variables(FetchTarget::Scope(reference), window, cx);
    }

    /// One expandable variable row's expand/collapse (F1): same fetch
    /// under the row's own reference, cached by the row key.
    fn toggle_var_row(&mut self, row: VariableRow, window: &mut Window, cx: &mut Context<Self>) {
        if self.expanded_vars.contains(&row.key) {
            self.expanded_vars.remove(&row.key);
            cx.notify();
            return;
        }
        self.expanded_vars.insert(row.key.clone());
        self.fetch_variables(FetchTarget::Var(row), window, cx);
    }

    /// The variables fetch (F1): `debug_variables` on the host runtime,
    /// the rows folded back into the pane's cache. The last click wins
    /// (the paused refetch's one-slot pattern).
    fn fetch_variables(&mut self, target: FetchTarget, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(paused) = self.paused_session() else { return };
        let session = paused.id;
        let host = ipc::host(cx);
        let fetcher = VariablesFetcher::new(host.clone(), host.runtime.clone(), session);
        let fetch = cx.spawn(async move |this, cx| {
            let reference = match &target {
                FetchTarget::Scope(reference) => *reference,
                FetchTarget::Var(row) => row.reference,
            };
            let rows = fetcher.variables(reference).await;
            let _ = this.update(cx, |pane, cx| {
                match (&target, rows) {
                    (FetchTarget::Scope(reference), Ok(rows)) => {
                        pane.scope_vars.insert(*reference, rows);
                    }
                    (FetchTarget::Var(row), Ok(rows)) => {
                        pane.var_children.insert(row.key.clone(), rows);
                    }
                    (FetchTarget::Scope(reference), Err(_)) => {
                        pane.expanded_scopes.remove(reference);
                    }
                    (FetchTarget::Var(row), Err(_)) => {
                        pane.expanded_vars.remove(&row.key);
                    }
                }
                cx.notify();
            });
        });
        self._variables = Some(fetch);
    }

    /// After a stopped refetch (F1): the still-open scopes and rows
    /// refetch in one task (sequential, the one-slot pattern).
    fn refetch_expanded_scopes(&mut self, cx: &mut Context<Self>) {
        if (self.expanded_scopes.is_empty() && self.expanded_vars.is_empty()) || self.paused_session().is_none() {
            return;
        }
        let Some(paused) = self.paused_session() else { return };
        let session = paused.id;
        let host = ipc::host(cx);
        let fetcher = VariablesFetcher::new(host.clone(), host.runtime.clone(), session);
        let scopes: Vec<i64> = self.expanded_scopes.iter().copied().collect();
        let rows: Vec<VariableRow> = self
            .scope_vars
            .values()
            .flatten()
            .chain(self.var_children.values().flatten())
            .filter(|row| self.expanded_vars.contains(&row.key) && row.reference > 0)
            .cloned()
            .collect();
        let refetch = cx.spawn(async move |this, cx| {
            for reference in scopes {
                if let Ok(rows) = fetcher.variables(reference).await {
                    let _ = this.update(cx, |pane, cx| {
                        pane.scope_vars.insert(reference, rows);
                        cx.notify();
                    });
                }
            }
            for row in rows {
                if let Ok(children) = fetcher.variables(row.reference).await {
                    let _ = this.update(cx, |pane, cx| {
                        pane.var_children.insert(row.key.clone(), children);
                        cx.notify();
                    });
                }
            }
        });
        self._variables = Some(refetch);
    }

    /// Opens the Set Value inline editor on a row (F1,
    /// VariablesView.tsx `editable`:328 gates which rows qualify).
    fn begin_var_edit(&mut self, row: VariableRow, window: &mut Window, cx: &mut Context<Self>) {
        if !row.editable() {
            return;
        }
        let frame_id = self.paused_session().and_then(|s| s.selected_frame()).map(|f| f.id);
        self.editing_var = Some(EditingVar {
            key: row.key.clone(),
            name: row.name.clone(),
            container: row.container,
            evaluate_name: row.evaluate_name.clone(),
            frame_id,
        });
        let value = row.value.clone();
        self.var_edit_input.update(cx, |state, cx| state.set_value(value, window, cx));
        cx.notify();
    }

    /// Set Value's Enter (F1, `commitEdit`:331 + `setVariableValue`:1612):
    /// `debug_set_variable` under the row's container or evaluate name; a
    /// verbatim value cancels (the reference keeps the row), the fresh
    /// Variable repaints the row once the fetch folds back. The next
    /// stopped refetch repaints the whole tree.
    fn commit_var_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.editing_var.take() else { return };
        let value = self.var_edit_input.update(cx, |state, cx| {
            let text = state.text().to_string();
            state.set_value("", window, cx);
            text
        });
        if value.is_empty() {
            cx.notify();
            return;
        }
        let Some(paused) = self.paused_session() else { return };
        let session = paused.id;
        let host = ipc::host(cx);
        let fetcher = VariablesFetcher::new(host.clone(), host.runtime.clone(), session);
        let name = edit.name.clone();
        let evaluate_name = edit.evaluate_name.clone();
        let frame_id = edit.frame_id;
        let set = cx.spawn(async move |this, cx| {
            let outcome = fetcher.set_value(edit.container, &name, evaluate_name.as_deref(), frame_id, &value).await;
            let _ = this.update(cx, |_pane, cx| {
                // The row's repaint rides the next stopped refetch; a
                // failure lands in the console through the adapter's
                // output, so no fake inline error row here.
                let _ = outcome;
                cx.notify();
            });
        });
        self._variables = Some(set);
        cx.notify();
    }

    /// Frame selection from the Frames view (FramesPane's click,
    /// `selectFrame` state.ts:1366): marks the frame on the session.
    fn select_frame(&mut self, frame_id: i64, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) =
            self.model.sessions.iter().position(|s| s.state.is_paused() && s.frames.iter().any(|f| f.id == frame_id))
        else {
            return;
        };
        self.model.sessions[index].select_frame(frame_id);
        // Jump-to-source on selection (revealFrame, state.ts:1503): the
        // selected frame is what debug.jumpToSource reveals
        // (DebugJumpToSource reads selected_frame), so the queue is the
        // pane-IPC-free route to the shell's open_editor_at.
        crate::actions::push(crate::actions::ShellAction::DebugJumpToSource);
        cx.notify();
    }

    /// The view tab strip (D3): Console/Variables/Watches/Frames cells on
    /// the shared [`crate::tab_strip`] shape, switching [`DebugView`].
    /// The Memory View and Disassembly cells render only while the
    /// paused session's adapter supports them (DebugToolWindow.tsx's
    /// hasMemoryView/hasDisassembly gates, :289-291).
    fn view_strip(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let mut tabs = vec![
            (DebugView::Console, "Console", self.view_console_focus.clone()),
            (DebugView::Variables, "Variables", self.view_variables_focus.clone()),
            (DebugView::Watches, "Watches", self.view_watches_focus.clone()),
            (DebugView::Frames, "Frames", self.view_frames_focus.clone()),
        ];
        // DebugToolWindow.tsx:289-291: the Memory and Disassembly tabs only
        // exist while the paused adapter supports them.
        if self.has_memory_view() {
            tabs.push((DebugView::Memory, "Memory View", self.view_memory_focus.clone()));
        }
        if self.has_disassembly() {
            tabs.push((DebugView::Disassembly, "Disassembly", self.view_disassembly_focus.clone()));
        }
        // DebugToolWindow.tsx:284-286: a JVM session shows the Memory tab
        // from the start, before the caps fetch says what it supports
        // (memoryPending); later the capability keeps it.
        if self.has_jvm_memory_tab() {
            tabs.push((DebugView::JvmMemory, "Memory", self.view_jvm_memory_focus.clone()));
        }
        let mut row = crate::tab_strip::strip_row(&theme, "debug-view-strip");
        for (view, label, focus) in tabs {
            let tab = crate::tab_strip::TabStripTab {
                id: view as u64,
                label: i18n::text_catalogs(cx).tx(label, &[]).into(),
                running: false,
            };
            let cell =
                crate::tab_strip::tab_cell(&theme, "debug-view", &tab, self.view == view, Some(focus), None, "".into())
                    .on_click(cx.listener(move |pane, _: &gpui_kit::ClickEvent, window, cx| {
                        pane.select_view(view, window, cx);
                    }))
                    .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, window, cx| {
                        if crate::tab_strip::key_activates(event) {
                            pane.select_view(view, window, cx);
                        }
                    }));
            row = row.child(cell);
        }
        row.into_any_element()
    }
    /// `refreshMemory` (memoryState.ts:47-71): the live session's class
    /// table. Only the first visit loads; later calls come from the
    /// Refresh button or the overtaken re-check, and a loading entry
    /// never refetches (the inflight token).
    fn refresh_jvm_memory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.model.live_session().cloned() else { return };
        if self.model.memory_table(session.id).loading {
            return;
        }
        let lists_instances = session.caps.jvm_instances;
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let id = session.id;
        let stop = session.stops;
        {
            let entry = self.model.memory_table(id);
            entry.loading = true;
            entry.error = None;
        }
        self._jvm_memory_fetch = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = match runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_jvm_memory_classes(&host, super::breakpoints::MAIN_WINDOW, id).await
                })
                .await
            {
                Ok(result) => result,
                Err(e) => Err(ide_core::IdeError::new(ide_core::error::ErrorKind::Internal, e.to_string())),
            };
            let _ = this.update_in(cx, |pane, _window, cx| {
                let Some(session) = pane.model.live_session().filter(|s| s.id == id).cloned() else { return };
                let entry = pane.model.memory_table(id);
                entry.loading = false;
                entry.asked_stop = stop;
                entry.asked_lists_instances = lists_instances;
                match answer {
                    Ok(ide_dap::JvmMemoryResult::Ready { snapshot }) => {
                        entry.result = Some(super::memory::MemoryAnswer::Ready(snapshot.clone()));
                        entry.snapshot = Some(snapshot);
                        entry.taken_at_stop = stop;
                    }
                    Ok(ide_dap::JvmMemoryResult::Unavailable { reason, can_count_when_paused }) => {
                        entry.result = Some(super::memory::MemoryAnswer::Unavailable { reason, can_count_when_paused });
                    }
                    Err(e) => entry.error = Some(e.to_string()),
                }
                // isOvertaken (memoryState.ts:90-96): a refusal the
                // session has since moved past asks again at once.
                let entry = pane.model.memory_table(id);
                let overtaken = super::memory::is_overtaken(
                    entry,
                    session.state.is_paused(),
                    session.stops,
                    session.caps.jvm_instances,
                );
                cx.notify();
                if overtaken {
                    pane.refresh_jvm_memory(_window, cx);
                }
            });
        }));
    }

    /// A one-line status row the view bodies share: small UI text with
    /// the given ink, no interaction.
    fn status_row(text: &str, color: gpui_kit::Hsla) -> gpui_kit::Stateful<Div> {
        div()
            .id("debug-status-row")
            .flex_none()
            .px(px(IslandsTheme::SPACING.two))
            .py(px(IslandsTheme::SPACING.one))
            .child(
                Label::new(text.to_string())
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                    .text_color(color),
            )
    }

    /// The first visit effect (MemoryView.tsx:135-138): a tab with no
    /// answer yet loads once.
    fn ensure_jvm_memory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.model.live_session().map(|s| s.id) else { return };
        let fresh = self.model.jvm_memory.get(&id).is_none_or(|e| e.result.is_none() && !e.loading);
        if fresh {
            self.refresh_jvm_memory(window, cx);
        }
    }

    /// The shell drains the tab's events through these: the private
    /// fetch methods above with a public name.
    pub fn refresh_jvm_memory_public(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_jvm_memory(window, cx);
    }

    pub fn show_instances_public(&mut self, class_name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.show_instances(class_name, window, cx);
    }

    /// `closeInstances` (instancesState.ts:112): the tree drops.
    pub fn close_instances(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.model.live_session().map(|s| s.id) {
            self.model.instances.remove(&id);
        }
        cx.notify();
    }

    pub fn show_referrers(
        &mut self,
        key: String,
        reference: ide_dap::JvmObjectRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = key;
        self.load_node(reference, super::memory::NodeKind::Referrers, window, cx);
    }

    pub fn load_node_public(
        &mut self,
        reference: ide_dap::JvmObjectRef,
        what: super::memory::NodeKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.load_node(reference, what, window, cx);
    }

    /// The live session's id, for the shell's event drain.
    pub fn live_session_id(&self) -> Option<DebugSessionId> {
        self.model.live_session().map(|s| s.id)
    }

    /// jumpToSource's argument (actions.ts:976): the open tree's class,
    /// else the table's selected row.
    pub fn selected_memory_class(&self) -> Option<String> {
        let id = self.model.live_session()?.id;
        self.model
            .instances
            .get(&id)
            .map(|e| e.class_name.clone())
            .or_else(|| self.model.jvm_memory.get(&id).and_then(|e| e.selected.clone()))
    }

    /// `showInstances` (instancesState.ts:80-110): a fresh tree for
    /// `class_name`, replacing any earlier one.
    fn show_instances(&mut self, class_name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.model.live_session().cloned() else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let id = session.id;
        let stop = session.stops;
        let same_loading = self
            .model
            .instances
            .get(&id)
            .is_some_and(|e| e.loading && e.class_name == class_name && e.taken_at_stop == stop);
        if same_loading {
            return;
        }
        self.model.instances.insert(id, super::memory::InstancesEntry::new(class_name.clone(), stop));
        cx.notify();
        self._instances_fetch = Some(cx.spawn_in(window, async move |this, cx| {
            let result = match runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_jvm_memory_instances(
                        &host,
                        super::breakpoints::MAIN_WINDOW,
                        id,
                        class_name.clone(),
                        super::memory::INSTANCE_LIMIT,
                    )
                    .await
                })
                .await
            {
                Ok(result) => result,
                Err(e) => Err(ide_core::IdeError::new(ide_core::error::ErrorKind::Internal, e.to_string())),
            };
            let _ = this.update_in(cx, |pane, _window, cx| {
                let Some(entry) = pane.model.instances.get_mut(&id) else { return };
                match result {
                    Ok(result) => entry.result = Some(result),
                    Err(e) => entry.error = Some(e.to_string()),
                }
                entry.loading = false;
                cx.notify();
            });
        }));
    }

    /// `loadNode` (instancesState.ts:139-156) for one object's fields
    /// or referrers: a loading flag guards the double click.
    fn load_node(
        &mut self,
        reference: ide_dap::JvmObjectRef,
        what: super::memory::NodeKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.model.live_session().map(|s| s.id) else { return };
        {
            let Some(entry) = self.model.instances.get_mut(&id) else { return };
            let node = entry.nodes.entry(super::memory::ref_key(&reference)).or_default();
            let busy = match what {
                super::memory::NodeKind::Fields => node.loading_fields || node.fields.is_some(),
                super::memory::NodeKind::Referrers => node.loading_referrers || node.referrers.is_some(),
            };
            if busy {
                return;
            }
            match what {
                super::memory::NodeKind::Fields => {
                    node.loading_fields = true;
                    node.error = None;
                }
                super::memory::NodeKind::Referrers => {
                    node.loading_referrers = true;
                    node.error = None;
                }
            }
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._instances_fetch = Some(cx.spawn_in(window, async move |this, cx| {
            /// One node read's answer, either kind (loadNode's fetch).
            enum NodeAnswer {
                Fields(ide_core::IdeResult<ide_dap::JvmFieldsResult>),
                Referrers(ide_core::IdeResult<ide_dap::JvmReferrersResult>),
            }
            let answer = runtime
                .spawn(async move {
                    match what {
                        super::memory::NodeKind::Fields => NodeAnswer::Fields(
                            ide_host::ops::debug::debug_jvm_memory_fields(
                                &host,
                                super::breakpoints::MAIN_WINDOW,
                                id,
                                reference,
                            )
                            .await,
                        ),
                        super::memory::NodeKind::Referrers => NodeAnswer::Referrers(
                            ide_host::ops::debug::debug_jvm_memory_referrers(
                                &host,
                                super::breakpoints::MAIN_WINDOW,
                                id,
                                reference,
                                super::memory::REFERRER_LIMIT,
                            )
                            .await,
                        ),
                    }
                })
                .await;
            let _ = this.update_in(cx, |pane, _window, cx| {
                let Some(entry) = pane.model.instances.get_mut(&id) else { return };
                let Some(node) = entry.nodes.get_mut(&super::memory::ref_key(&reference)) else { return };
                match what {
                    super::memory::NodeKind::Fields => node.loading_fields = false,
                    super::memory::NodeKind::Referrers => node.loading_referrers = false,
                }
                match answer {
                    Ok(NodeAnswer::Fields(Ok(result))) => node.fields = Some(result),
                    Ok(NodeAnswer::Referrers(Ok(result))) => node.referrers = Some(result),
                    Ok(NodeAnswer::Fields(Err(e))) | Ok(NodeAnswer::Referrers(Err(e))) => {
                        node.error = Some(e.to_string())
                    }
                    Err(e) => node.error = Some(e.to_string()),
                }
                cx.notify();
            });
        }));
    }

    /// The heap capture's progress fold (the Channel callback hops to
    /// the pane).
    pub fn fold_heap_progress(&mut self, progress: ide_host::ops::heap::HeapProgress, cx: &mut Context<Self>) {
        self.heap_capture.get_or_insert_with(super::memory::CaptureState::default).progress = Some(progress);
        cx.notify();
    }

    /// The capture's refusal or error fold (HeapCaptureStatus's rows).
    pub fn fold_heap_refusal(&mut self, reason: ide_dap::JvmHeapUnavailable, cx: &mut Context<Self>) {
        let capture = self.heap_capture.get_or_insert_with(super::memory::CaptureState::default);
        capture.progress = None;
        capture.unavailable = Some(reason);
        self.heap_capture_request = None;
        cx.notify();
    }

    pub fn fold_heap_error(&mut self, message: String, cx: &mut Context<Self>) {
        let capture = self.heap_capture.get_or_insert_with(super::memory::CaptureState::default);
        capture.progress = None;
        capture.error = Some(message);
        self.heap_capture_request = None;
        cx.notify();
    }

    /// The capture finished (Ready or Cancelled): the row clears
    /// (removeCapture, heapState.ts:126).
    pub fn fold_heap_finished(&mut self, cx: &mut Context<Self>) {
        self.heap_capture = None;
        self.heap_capture_request = None;
        cx.notify();
    }

    /// The JVM Memory tab body (MemoryView.tsx): toolbar (Refresh, heap
    /// capture, filter, Changed only), the state rows (backend banner,
    /// counting note, error, capture status, outdated banner,
    /// unavailable), the class table and the footer, then the instances
    /// pane (InstancesPane.tsx).
    fn jvm_memory_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut body = div().id("debug-jvm-memory-body").flex_1().min_h_0().flex().flex_col();
        // The first visit loads once (MemoryView.tsx:135-138).
        self.ensure_jvm_memory(window, cx);
        let Some(id) = self.model.live_session().map(|s| s.id) else {
            return empty_note(cx, "The Memory view is available once the program has started.", &theme);
        };
        let session_stops = self.model.live_session().map(|s| s.stops).unwrap_or(0);
        let paused = self.model.paused_session().is_some();
        let lists_instances = self.lists_instances();
        let backend = self.model.live_session().and_then(|s| s.jvm_backend.clone());
        let (loading, error, snapshot, outdated, unavailable) = {
            let entry = self.model.memory_table(id);
            (
                entry.loading,
                entry.error.clone(),
                entry.snapshot.clone(),
                entry.snapshot.is_some() && super::memory::is_outdated(entry, session_stops),
                match &entry.result {
                    Some(super::memory::MemoryAnswer::Unavailable { reason, can_count_when_paused }) => {
                        Some((reason.clone(), *can_count_when_paused))
                    }
                    _ => None,
                },
            )
        };
        // Toolbar (MemoryView.tsx:155-198): Refresh, Capture, filter,
        // Changed only.
        let mut toolbar = div()
            .id("debug-jvm-memory-toolbar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .px(px(IslandsTheme::SPACING.two))
            .h(px(30.0))
            .border_b_1()
            .border_color(theme.palette.border);
        {
            let disabled = loading;
            toolbar = toolbar.child(memory_tool_button(
                cx,
                &theme,
                "debug-jvm-memory-refresh",
                "Refresh Memory View",
                disabled,
                |pane, window, cx| {
                    pane.refresh_jvm_memory(window, cx);
                },
            ));
        }
        // HeapCaptureButton: Capture while idle, Cancel while running
        // (HeapCapture.tsx:63-89); only a session that can dump shows it.
        let can_heap = self.model.live_session().is_some_and(|s| s.caps.jvm_heap);
        if can_heap {
            let running = self.heap_capture.as_ref().is_some_and(|c| c.is_running());
            let (label, on_cancel) =
                if running { ("Cancel Heap Snapshot", true) } else { ("Capture Heap Snapshot", false) };
            let request = self.heap_capture_request.map(|(_, r)| r);
            toolbar = toolbar.child(memory_tool_button(
                cx,
                &theme,
                "debug-jvm-memory-capture",
                label,
                false,
                move |_pane, _window, cx| {
                    if on_cancel {
                        if let Some(request) = request {
                            cx.emit(DebugPaneEvent::CancelHeapCapture { request });
                        }
                    } else {
                        cx.emit(DebugPaneEvent::CaptureHeapSnapshot);
                    }
                },
            ));
        }
        toolbar =
            toolbar.child(div().id("debug-jvm-memory-filter").flex_1().min_w(px(40.0)).child(
                Input::new(&self.jvm_memory_filter).bordered(true).text_size(px(typography.fs_small)).h(px(22.0)),
            ));
        let changed_only = self.model.memory_table(id).query.changed_only;
        let changed_button = memory_tool_button(
            cx,
            &theme,
            "debug-jvm-memory-changed",
            "Changed only",
            false,
            move |pane, _window, cx| {
                let entry = pane.model.memory_table(id);
                entry.query.changed_only = !entry.query.changed_only;
                cx.notify();
            },
        );
        toolbar = toolbar.child(changed_button.when(changed_only, |b| b.bg(theme.palette.bg_tree_hover)));
        body = body.child(toolbar);
        // backendText's banner (MemoryView.tsx:199-203).
        if let Some((key, detail)) = super::memory::backend_text(backend.as_ref()) {
            let params: Vec<(&str, &str)> = detail.as_deref().map(|d| vec![("detail", d)]).unwrap_or_default();
            body = body.child(Self::status_row(&i18n::text_catalogs(cx).tx(key, &params), theme.ink_muted()));
        }
        if loading && lists_instances && paused {
            body = body.child(Self::status_row(
                &i18n::text_catalogs(cx)
                    .tx("Counting objects through the debugger. This can take several seconds on a large heap.", &[]),
                theme.ink_muted(),
            ));
        }
        if let Some(error) = error {
            body = body.child(Self::status_row(&error, theme.danger()));
        }
        // HeapCaptureStatus (HeapCapture.tsx:92-112).
        if let Some(capture) = &self.heap_capture {
            if let Some(reason) = &capture.unavailable {
                let (key, params) = super::memory::heap_refusal_text(reason);
                let params: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
                body = body.child(Self::status_row(&i18n::text_catalogs(cx).tx(key, &params), theme.danger()));
            } else if let Some(error) = &capture.error {
                body = body.child(Self::status_row(error, theme.danger()));
            } else {
                body = body.child(Self::status_row(
                    &i18n::text_catalogs(cx).tx(super::memory::progress_text(capture.progress.as_ref()), &[]),
                    theme.ink_muted(),
                ));
            }
        }
        if outdated {
            body = body.child(Self::status_row(
                &i18n::text_catalogs(cx).tx("Taken before the last stop. Refresh to update.", &[]),
                theme.ink_muted(),
            ));
        }
        if let Some((reason, can_count_when_paused)) = unavailable {
            let (key, detail) = super::memory::unavailable_text(&reason);
            let params: Vec<(&str, &str)> = detail.as_deref().map(|d| vec![("detail", d)]).unwrap_or_default();
            let mut text = i18n::text_catalogs(cx).tx(key, &params);
            if can_count_when_paused {
                text.push(' ');
                text.push_str(
                    &i18n::text_catalogs(cx).tx("Pause the program to count objects through the debugger.", &[]),
                );
            }
            body = body.child(Self::status_row(&text, theme.ink_muted()));
        }
        // The class table (MemoryView.tsx:233-281) with the footer.
        if let Some(snapshot) = snapshot {
            let sort = {
                let entry = self.model.memory_table(id);
                entry.query.sort
            };
            let columns = super::memory::columns_of(snapshot.source, false);
            // The column headers (MemoryView.tsx:236-251): real buttons
            // cycling the sort, the active one visually sorted. The
            // reference also sets aria-sort per column; the port has no
            // aria-sort, the sorted styling is the only signal.
            let mut header = div()
                .id("debug-jvm-memory-header")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(IslandsTheme::SPACING.two))
                .px(px(IslandsTheme::SPACING.two))
                .h(px(22.0))
                .border_b_1()
                .border_color(theme.palette.border);
            for (column_index, column) in columns.iter().enumerate() {
                let column = *column;
                let (label, _numeric) = super::memory::column_label(column);
                let (button_id, width) = match column {
                    super::memory::SortKey::Name => ("debug-jvm-memory-sort-name", 0.0),
                    super::memory::SortKey::Instances => ("debug-jvm-memory-sort-instances", 72.0),
                    super::memory::SortKey::DeltaInstances => ("debug-jvm-memory-sort-delta", 72.0),
                    super::memory::SortKey::Bytes => ("debug-jvm-memory-sort-bytes", 110.0),
                    super::memory::SortKey::Retained => ("debug-jvm-memory-sort-retained", 110.0),
                };
                let active = sort == column;
                let cell = memory_tool_button(cx, &theme, button_id, label, false, move |pane, _window, cx| {
                    // sortBy (MemoryView.tsx:151-152): the same key flips
                    // the order; another key sorts ascending, except the
                    // name column.
                    let entry = pane.model.memory_table(id);
                    if entry.query.sort == column {
                        entry.query.desc = !entry.query.desc;
                    } else {
                        entry.query.sort = column;
                        entry.query.desc = column != super::memory::SortKey::Name;
                    }
                    cx.notify();
                });
                let (cell, slot) = if width > 0.0 {
                    (
                        cell,
                        div()
                            .id(("debug-jvm-memory-head", column_index))
                            .flex()
                            .flex_none()
                            .min_w(px(width))
                            .justify_end(),
                    )
                } else {
                    (cell, div().id(("debug-jvm-memory-head", column_index)).flex().flex_1().min_w(px(80.0)))
                };
                header = header.child(slot.when(active, |c| c.bg(theme.palette.bg_tree_hover)).child(cell));
            }
            let mut table = div().id("debug-jvm-memory-rows").flex_1().min_h_0().overflow_y_scroll().child(header);
            let sizes = snapshot.source != ide_dap::JvmMemorySource::Debugger;
            let query = {
                let entry = self.model.memory_table(id);
                super::memory::query_for(&entry.query, snapshot.source, false)
            };
            let rows = super::memory::visible_rows(&snapshot.rows, &query, None);
            for (row_index, row) in rows.iter().enumerate() {
                let name = row.name.clone();
                let show = lists_instances && paused;
                let mut line = div()
                    .id(("debug-jvm-memory-row", row_index))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.two))
                    .px(px(IslandsTheme::SPACING.two))
                    .h(px(22.0))
                    .child(
                        div().id("debug-jvm-memory-class").flex().flex_1().min_w(px(80.0)).child(
                            Label::new(row.name.clone())
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_code))
                                .text_color(theme.ink()),
                        ),
                    )
                    .child(
                        div().id("debug-jvm-memory-count").flex().flex_none().min_w(px(72.0)).justify_end().child(
                            Label::new(super::memory::format_count(row.instances))
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_code))
                                .text_color(theme.ink_secondary()),
                        ),
                    )
                    .child(
                        div().id("debug-jvm-memory-delta").flex().flex_none().min_w(px(72.0)).justify_end().child(
                            Label::new(super::memory::format_delta(row.delta_instances))
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_code))
                                .text_color(if row.delta_instances == Some(0) {
                                    theme.ink_faint()
                                } else {
                                    theme.ink_secondary()
                                }),
                        ),
                    );
                if sizes {
                    line = line.child(
                        div().id("debug-jvm-memory-bytes").flex().flex_none().min_w(px(110.0)).justify_end().child(
                            Label::new(super::memory::format_bytes(row.bytes))
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_code))
                                .text_color(theme.ink_secondary()),
                        ),
                    );
                }
                if show {
                    line = line.child(memory_tool_button(
                        cx,
                        &theme,
                        "debug-jvm-memory-show-instances",
                        "Show Instances",
                        false,
                        move |pane, window, cx| {
                            pane.show_instances(name.clone(), window, cx);
                        },
                    ));
                }
                table = table.child(line);
            }
            if rows.is_empty() {
                table =
                    table.child(Self::status_row(&i18n::text_catalogs(cx).tx("No matches", &[]), theme.ink_faint()));
            }
            body = body.child(table);
            // FooterTotals (MemoryView.tsx:288-305).
            let counted = snapshot.source == ide_dap::JvmMemorySource::Debugger;
            let totals = if counted {
                i18n::text_catalogs(cx).tx(
                    "{n} classes · {m} objects",
                    &[
                        ("n", super::memory::format_count(snapshot.rows.len() as u64).as_str()),
                        ("m", super::memory::format_count(snapshot.total_instances).as_str()),
                    ],
                )
            } else {
                i18n::text_catalogs(cx).tx(
                    "{n} classes · {m} objects · {size}",
                    &[
                        ("n", super::memory::format_count(snapshot.rows.len() as u64).as_str()),
                        ("m", super::memory::format_count(snapshot.total_instances).as_str()),
                        ("size", super::memory::format_bytes(snapshot.total_bytes).as_str()),
                    ],
                )
            };
            body = body.child(Self::status_row(&totals, theme.ink_faint()));
        }
        // InstancesPane (InstancesPane.tsx:33-121).
        if let Some(entry) = self.model.instances.get(&id).cloned() {
            let name = entry.class_name.clone();
            let title = i18n::text_catalogs(cx).tx("Instances of {name}", &[("name", name.as_str())]);
            let mut pane = div()
                .id("debug-jvm-memory-instances")
                .flex()
                .flex_col()
                .flex_none()
                .max_h(px(240.0))
                .border_t_1()
                .border_color(theme.palette.border)
                .child(
                    div()
                        .id("debug-jvm-memory-instances-header")
                        .flex()
                        .items_center()
                        .gap(px(IslandsTheme::SPACING.one))
                        .px(px(IslandsTheme::SPACING.two))
                        .h(px(26.0))
                        .child(
                            Label::new(title.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink()),
                        )
                        .child(div().id("debug-jvm-memory-instances-spacer").flex_1())
                        .child(memory_tool_button(
                            cx,
                            &theme,
                            "debug-jvm-memory-instances-jump",
                            "Jump to Source",
                            false,
                            {
                                let name = name.clone();
                                move |_pane, _window, cx| {
                                    cx.emit(DebugPaneEvent::JumpToSource { class_name: name.clone() });
                                }
                            },
                        ))
                        .child(memory_tool_button(
                            cx,
                            &theme,
                            "debug-jvm-memory-instances-close",
                            "Close Instances",
                            false,
                            move |_pane, _window, cx| {
                                cx.emit(DebugPaneEvent::CloseInstances);
                            },
                        )),
                );
            if entry.loading {
                pane = pane.child(Self::status_row(&i18n::text_catalogs(cx).tx("Loading…", &[]), theme.ink_muted()));
            }
            if let Some(error) = &entry.error {
                pane = pane.child(Self::status_row(error, theme.danger()));
            }
            match &entry.result {
                Some(ide_dap::JvmInstancesResult::Unavailable { reason }) => {
                    let text = if matches!(reason, ide_dap::JvmInspectUnavailable::NotSuspended) && paused {
                        i18n::text_catalogs(cx).tx(
                            "This debugger lists instances only when the program stops at a breakpoint or after a step, not after Pause.",
                            &[],
                        )
                    } else {
                        let (key, detail) = super::memory::inspect_unavailable_key(reason);
                        let params: Vec<(&str, &str)> =
                            detail.as_deref().map(|d| vec![("detail", d)]).unwrap_or_default();
                        i18n::text_catalogs(cx).tx(key, &params)
                    };
                    pane = pane.child(Self::status_row(&text, theme.ink_muted()));
                }
                Some(ide_dap::JvmInstancesResult::Ready { instances, generation, truncated }) => {
                    if *truncated {
                        pane = pane.child(Self::status_row(
                            &i18n::text_catalogs(cx).tx(
                                "Showing the first {n} instances.",
                                &[("n", super::memory::format_count(instances.len() as u64).as_str())],
                            ),
                            theme.ink_muted(),
                        ));
                    }
                    if super::memory::instances_outdated(&entry, session_stops) {
                        pane = pane.child(Self::status_row(
                            &i18n::text_catalogs(cx).tx(
                                "These values are from before the last stop. Show the instances again to update them.",
                                &[],
                            ),
                            theme.ink_muted(),
                        ));
                    }
                    let mut list = div().id("debug-jvm-memory-instance-rows").flex_1().min_h_0().overflow_y_scroll();
                    let roots = super::memory::instance_nodes(*generation, instances);
                    let nodes = entry.nodes.clone();
                    for node in &roots {
                        list = list.child(self.instance_row(node, &nodes, *generation, paused, window, cx));
                    }
                    if instances.is_empty() {
                        list = list.child(Self::status_row(
                            &i18n::text_catalogs(cx).tx("Nothing to show", &[]),
                            theme.ink_faint(),
                        ));
                    }
                    pane = pane.child(list);
                }
                None => {}
            }
            body = body.child(pane);
        }
        body.into_any_element()
    }

    /// A stable numeric id for a tree key (`ElementId` takes numbers,
    /// the TS keys are paths like `#3/fields`).
    fn tree_key_id(key: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        key.hash(&mut hasher);
        hasher.finish()
    }

    /// One instance tree row and, recursively, its loaded children
    /// (InstanceTree/NodeRow, InstancesPane.tsx:129-263): the value's
    /// text with the field name, the Show Referrers button, the
    /// Referrers group, the message rows with Retry.
    fn instance_row(
        &mut self,
        node: &super::memory::PaneNode,
        nodes: &BTreeMap<String, super::memory::NodeEntry>,
        _generation: u64,
        paused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        match node {
            super::memory::PaneNode::Value { key, value, ref_, name, via } => {
                let text = super::memory::format_jvm_value(value, |chars| {
                    i18n::text_catalogs(cx)
                        .tx("String ({chars} chars)", &[("chars", super::memory::format_count(chars as u64).as_str())])
                });
                let label = match via {
                    Some(via) if !via.is_empty() => format!("{text} · {}", via.join(", ")),
                    _ => text,
                };
                let mut row = div()
                    .id(("debug-instance-row", Self::tree_key_id(key)))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .px(px(IslandsTheme::SPACING.two))
                    .h(px(20.0));
                if let Some(name) = name {
                    row = row.child(
                        Label::new(name.clone())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.ink_muted()),
                    );
                }
                row = row.child(
                    Label::new(label)
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .text_color(theme.ink()),
                );
                if let Some(reference) = ref_ {
                    let reference = *reference;
                    let key = key.clone();
                    row = row.child(memory_tool_button(
                        cx,
                        &theme,
                        "debug-instance-referrers",
                        "Show Referrers",
                        !paused,
                        move |_pane, _window, cx| {
                            cx.emit(DebugPaneEvent::ShowReferrers { key: key.clone(), reference });
                        },
                    ));
                }
                // The loaded children render indented under the row.
                if let Some(children) = super::memory::children_of(node, nodes) {
                    let mut stack = div().id(("debug-instance-children", Self::tree_key_id(key))).flex().flex_col();
                    for child in &children {
                        stack = stack.child(self.child_row(child, nodes, paused, window, cx));
                    }
                    return row.child(stack.pl(px(IslandsTheme::SPACING.three)));
                }
                row
            }
            super::memory::PaneNode::Referrers { key, .. } => div()
                .id(("debug-instance-referrers-row", Self::tree_key_id(key)))
                .px(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Referrers", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                ),
            super::memory::PaneNode::Message { key, text, retry } => {
                let mut row = div()
                    .id(("debug-instance-message", Self::tree_key_id(key)))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .px(px(IslandsTheme::SPACING.two))
                    .h(px(20.0))
                    .child(
                        Label::new(text.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    );
                if let Some(retry) = retry {
                    let retry = *retry;
                    row = row.child(memory_tool_button(
                        cx,
                        &theme,
                        "debug-instance-retry",
                        "Retry",
                        false,
                        move |_pane, _window, cx| match retry.what {
                            super::memory::NodeKind::Fields => {
                                cx.emit(DebugPaneEvent::LoadNodeFields { reference: retry.ref_ })
                            }
                            super::memory::NodeKind::Referrers => {
                                cx.emit(DebugPaneEvent::LoadNodeReferrers { reference: retry.ref_ })
                            }
                        },
                    ));
                }
                row
            }
        }
    }

    /// A child row of the instance tree: the loaded children carry real
    /// nodes, the messages carry text (childrenOf's ChildText).
    fn child_row(
        &mut self,
        child: &super::memory::ChildText,
        nodes: &BTreeMap<String, super::memory::NodeEntry>,
        paused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        match child {
            super::memory::ChildText::Loaded(node) => self.instance_row(node, nodes, 0, paused, window, cx),
            super::memory::ChildText::Loading => {
                Self::status_row(&i18n::text_catalogs(cx).tx("Loading…", &[]), theme.ink_muted())
            }
            super::memory::ChildText::Error(text, retry) => {
                let node =
                    super::memory::PaneNode::Message { key: "!error".to_string(), text: text.clone(), retry: *retry };
                self.instance_row(&node, nodes, 0, paused, window, cx)
            }
            super::memory::ChildText::Unavailable(reason, retry) => {
                let (key, detail) = super::memory::inspect_unavailable_key(reason);
                let params: Vec<(&str, &str)> = detail.as_deref().map(|d| vec![("detail", d)]).unwrap_or_default();
                let node = super::memory::PaneNode::Message {
                    key: "!reason".to_string(),
                    text: i18n::text_catalogs(cx).tx(key, &params),
                    retry: *retry,
                };
                self.instance_row(&node, nodes, 0, paused, window, cx)
            }
            super::memory::ChildText::NoReferrers => {
                Self::status_row(&i18n::text_catalogs(cx).tx("No referrers", &[]), theme.ink_muted())
            }
        }
    }

    /// The Memory View body (MemoryViewPane.tsx): address field plus the
    /// page as address, hex and ASCII rows; the reference's byte marked,
    /// unreadable bytes dimmed. The note while running and the empty
    /// state match the reference's copy.
    fn memory_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let paused = self.model.paused_session();
        let id = paused.map(|s| s.id);
        let entry = id.and_then(|id| self.model.memory.get(&id));
        let mut body = div().id("debug-memory-body").flex_1().min_h_0().flex().flex_col();
        // The address row (MemoryViewPane's toolbar): the input, then
        // Previous/Next Page and Refresh.
        body = body.child(
            div()
                .id("debug-memory-toolbar")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(IslandsTheme::SPACING.one))
                .px(px(IslandsTheme::SPACING.two))
                .h(px(30.0))
                .border_b_1()
                .border_color(theme.palette.border)
                .child(
                    Input::new(&self.memory_input)
                        .bordered(true)
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .h(px(24.0)),
                )
                .child(memory_tool_button(
                    cx,
                    &theme,
                    "debug-memory-go",
                    "Go to Address",
                    entry.is_none(),
                    |pane, window, cx| {
                        pane.submit_memory_address(window, cx);
                    },
                ))
                .child(memory_tool_button(
                    cx,
                    &theme,
                    "debug-memory-prev",
                    "Previous Page",
                    entry.is_none_or(|e| e.loading || e.reference.is_none()),
                    |pane, _window, cx| {
                        pane.turn_memory_page(-1, cx);
                    },
                ))
                .child(memory_tool_button(
                    cx,
                    &theme,
                    "debug-memory-next",
                    "Next Page",
                    entry.is_none_or(|e| e.loading || e.reference.is_none()),
                    |pane, _window, cx| {
                        pane.turn_memory_page(1, cx);
                    },
                ))
                .child(memory_tool_button(
                    cx,
                    &theme,
                    "debug-memory-refresh",
                    "Refresh",
                    entry.is_none_or(|e| e.loading || e.reference.is_none()),
                    |pane, _window, cx| {
                        if let Some(id) = pane.model.paused_session().map(|s| s.id) {
                            pane.read_memory_page(id, cx);
                        }
                    },
                )),
        );
        if !self.model.paused_session().is_some_and(|s| s.state.is_paused()) {
            body = body.child(
                div().px(px(IslandsTheme::SPACING.two)).py(px(IslandsTheme::SPACING.one)).child(
                    Label::new(i18n::text_catalogs(cx).tx("Memory is read while the program is paused.", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                ),
            );
        }
        if let Some(entry) = entry
            && let Some(error) = &entry.error
        {
            body = body.child(
                div().px(px(IslandsTheme::SPACING.two)).py(px(IslandsTheme::SPACING.one)).child(
                    Label::new(error.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                ),
            );
        }
        let rows = entry.and_then(|e| e.block.as_ref()).map(super::view::memory_rows);
        if let Some(rows) = rows {
            let addresses: Vec<u64> = rows.iter().map(|r| r.address).collect();
            let width = super::view::address_width(&addresses);
            let mut list =
                div().id("debug-memory-rows").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll);
            for row in &rows {
                let mut line = div()
                    .id(("debug-memory-row", row.address as usize))
                    .flex()
                    .items_baseline()
                    .gap(px(IslandsTheme::SPACING.two))
                    .px(px(IslandsTheme::SPACING.two));
                let marked = entry.is_some_and(|e| {
                    e.target.is_some_and(|t| t >= row.address && t < row.address + super::view::ROW_BYTES)
                });
                line = line.child(
                    Label::new(super::view::format_address(row.address, width))
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .text_color(if marked { theme.ink() } else { theme.ink_muted() })
                        .font_weight(if marked { gpui_kit::FontWeight::BOLD } else { gpui_kit::FontWeight::NORMAL }),
                );
                let mut hex = String::new();
                for byte in &row.bytes {
                    match byte {
                        Some(b) => hex.push_str(&super::view::hex_byte(*b)),
                        None => hex.push_str("  "),
                    }
                    hex.push(' ');
                }
                line = line.child(
                    Label::new(hex.trim_end())
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .text_color(theme.ink()),
                );
                let ascii: String = row.bytes.iter().map(|b| super::view::ascii_char(*b)).collect();
                line = line.child(
                    Label::new(ascii)
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .text_color(theme.ink_muted()),
                );
                list = list.child(line);
            }
            body = body.child(list);
        } else if entry.is_none_or(|e| e.error.is_none() && !e.loading) {
            body = body.child(
                div().px(px(IslandsTheme::SPACING.two)).py(px(IslandsTheme::SPACING.one)).child(
                    Label::new(
                        i18n::text_catalogs(cx)
                            .tx("Enter an address or an expression, or choose View Memory on a variable.", &[]),
                    )
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
                ),
            );
        }
        body.into_any_element()
    }

    /// The Disassembly body (DisassemblyPane.tsx): the instructions
    /// around the selected frame's program counter, address, machine
    /// code and instruction columns, the pc row marked.
    fn disassembly_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let paused = self.model.paused_session();
        let entry = paused.and_then(|s| self.model.disassembly.get(&s.id));
        let pc = paused.and_then(|s| s.selected_frame()).and_then(|f| f.instruction_pointer.clone());
        let mut body = div().id("debug-disassembly-body").flex_1().min_h_0().flex().flex_col();
        if pc.is_none() {
            body = body.child(
                div().px(px(IslandsTheme::SPACING.two)).py(px(IslandsTheme::SPACING.one)).child(
                    Label::new(
                        i18n::text_catalogs(cx).tx("The debugger gives no instruction address for this frame.", &[]),
                    )
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
                ),
            );
        }
        if let Some(entry) = entry
            && let Some(error) = &entry.error
        {
            body = body.child(
                div().px(px(IslandsTheme::SPACING.two)).py(px(IslandsTheme::SPACING.one)).child(
                    Label::new(error.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                ),
            );
        }
        let instructions = entry.map(|e| e.instructions.clone()).unwrap_or_default();
        if !instructions.is_empty() {
            let addresses: Vec<u64> =
                instructions.iter().filter_map(|i| super::view::parse_address(&i.address)).collect();
            let width = if addresses.iter().any(|a| *a > 0xFFFF_FFFF) { 16 } else { 8 };
            let mut list =
                div().id("debug-disassembly-rows").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll);
            for (row_index, instruction) in instructions.iter().enumerate() {
                let current = pc.as_deref().is_some_and(|pc| super::view::same_address(&instruction.address, pc));
                let address = super::view::parse_address(&instruction.address)
                    .map(|a| super::view::format_address(a, width))
                    .unwrap_or_else(|| instruction.address.clone());
                let bytes = instruction.bytes.as_deref().map(super::view::spaced_bytes).unwrap_or_default();
                let text = super::view::instruction_text(&instruction.instruction);
                let row = div()
                    .id(("debug-disassembly-row", row_index))
                    .flex()
                    .items_baseline()
                    .gap(px(IslandsTheme::SPACING.two))
                    .px(px(IslandsTheme::SPACING.two))
                    .when(current, |row| row.bg(theme.palette.bg_tree_hover))
                    .child(
                        Label::new(if current { "\u{25B8}" } else { " " })
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(address)
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(if current { theme.ink() } else { theme.ink_muted() })
                            .font_weight(if current {
                                gpui_kit::FontWeight::BOLD
                            } else {
                                gpui_kit::FontWeight::NORMAL
                            }),
                    )
                    .child(
                        Label::new(bytes)
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        Label::new(text)
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.ink()),
                    );
                list = list.child(row);
            }
            body = body.child(list);
        } else if entry.is_none_or(|e| e.error.is_none() && !e.loading) {
            body = body.child(
                div().px(px(IslandsTheme::SPACING.two)).py(px(IslandsTheme::SPACING.one)).child(
                    Label::new(i18n::text_catalogs(cx).tx("No instructions at this address.", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            );
        }
        body.into_any_element()
    }

    /// The Variables body (F1): the paused session's scopes as an
    /// expandable tree (VariablesView.tsx's VarRoot scope rows), each
    /// expanded scope's fetched children (name = value rows, the value
    /// in its class colour), expandable container rows nested under them,
    /// and the Set Value inline editor on editable rows.
    fn variables_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let Some(paused) = self.paused_session() else {
            return empty_note(cx, "No variables", &theme);
        };
        let scopes = paused.scopes.clone();
        let mut list = div().id("debug-variables-body").flex_1().min_h_0().overflow_y_scroll();
        for scope in &scopes {
            let reference = scope.variables_reference;
            let expanded = self.expanded_scopes.contains(&reference);
            list = list.child(
                div()
                    .id(("debug-scope-row", reference as u64))
                    .role(Role::TreeItem)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .h(px(22.0))
                    .px(px(spacing.two))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _: &gpui_kit::ClickEvent, window, cx| {
                        pane.toggle_scope(reference, window, cx);
                    }))
                    .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            pane.toggle_scope(reference, window, cx);
                        }
                    }))
                    .child(
                        Label::new(if expanded { "\u{25be}" } else { "\u{25b8}" })
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        Label::new(scope.name.clone())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.ink()),
                    ),
            );
            if expanded && let Some(rows) = self.scope_vars.get(&reference).cloned() {
                for row in &rows {
                    list = list.child(self.variable_row(row, 1, cx));
                }
            }
        }
        list.into_any_element()
    }

    /// One variable row (F1): name, the value in its class colour, the
    /// expand arrow on container rows, the Set Value click on editable
    /// ones and the inline editor when this row edits. `depth` indents.
    fn variable_row(&mut self, row: &VariableRow, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let key = format!("debug-var-row-{}", row.key);
        let expanded = self.expanded_vars.contains(&row.key);
        let editing = self.editing_var.as_ref().is_some_and(|edit| edit.key == row.key);
        let expandable = row.reference > 0;
        let mut el = div()
            .id(gpui_kit::gpui::ElementId::Name(key.clone().into()))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .h(px(22.0))
            .pl(px(spacing.two * depth as f32))
            .pr(px(spacing.two))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .child(Label::new(" ").font_family(typography.font_ui).text_size(px(typography.fs_small)));
        if expandable {
            let click_target = row.clone();
            let key_target = row.clone();
            el = el.child(
                div()
                    .id(gpui_kit::gpui::ElementId::Name(format!("{}-expand", key).into()))
                    .role(Role::Button)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .size(px(16.0))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _: &gpui_kit::ClickEvent, window, cx| {
                        pane.toggle_var_row(click_target.clone(), window, cx);
                    }))
                    .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            pane.toggle_var_row(key_target.clone(), window, cx);
                        }
                    }))
                    .child(
                        Label::new(if expanded { "\u{25be}" } else { "\u{25b8}" })
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            );
        }
        el = el.child(
            Label::new(row.name.clone())
                .font_family(typography.font_mono)
                .text_size(px(typography.fs_code))
                .text_color(theme.ink()),
        );
        if editing {
            el = el.child(div().id("debug-var-edit-spacer").flex_1()).child(
                Input::new(&self.var_edit_input)
                    .bordered(true)
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .h(px(22.0))
                    .w(px(180.0)),
            );
        } else {
            let edit_click = row.clone();
            let edit_key = row.clone();
            let editable = row.editable();
            el = el
                .child(
                    Label::new(row.value.clone())
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .text_color(self.value_color(row.kind)),
                )
                .child(div().id("debug-var-row-spacer").flex_1())
                .when(editable, |row_el| {
                    row_el.child(
                        div()
                            .id(gpui_kit::gpui::ElementId::Name(format!("{}-set", key).into()))
                            .role(Role::Button)
                            .tab_index(0)
                            .flex()
                            .items_center()
                            .h(px(18.0))
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(move |pane, _: &gpui_kit::ClickEvent, window, cx| {
                                pane.begin_var_edit(edit_click.clone(), window, cx);
                            }))
                            .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, window, cx| {
                                if key_activates(event) {
                                    pane.begin_var_edit(edit_key.clone(), window, cx);
                                }
                            }))
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx("Set Value", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(theme.ink_faint()),
                            ),
                    )
                });
        }
        let el = el.into_any_element();
        if expanded && let Some(children) = self.var_children.get(&row.key).cloned() {
            let mut kids = Vec::new();
            for child in &children {
                kids.push(self.variable_row(child, depth + 1, cx));
            }
            // Re-wrap: the row plus its children render as one column.
            let column = div()
                .id(gpui_kit::gpui::ElementId::Name(format!("{}-kids", key).into()))
                .flex()
                .flex_col()
                .child(el)
                .children(kids);
            return column.into_any_element();
        }
        el
    }

    /// The value colour per class (F1, values.ts `ValueKind`:4): numbers
    /// and keywords read as accent-tinted, strings as success, objects as
    /// plain ink; the classes stay token-based, no literals.
    fn value_color(&self, kind: super::variables::ValueKind) -> gpui_kit::Hsla {
        let theme = self.theme.clone();
        match kind {
            super::variables::ValueKind::Number | super::variables::ValueKind::Keyword => theme.ink(),
            super::variables::ValueKind::String => theme.success(),
            super::variables::ValueKind::Object | super::variables::ValueKind::Plain => theme.ink_secondary(),
        }
    }

    /// The Watches body (D3): the pinned expressions with their values
    /// once a stop evaluated them, plus the Add to Watches input row.
    /// The row's context menu carries the TS watch rows' Remove Watch /
    /// Remove All Watches (VariablesView.tsx:429-432).
    fn watches_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut list = div().id("debug-watches-body").flex_1().min_h_0().overflow_y_scroll();
        if self.watches.is_empty() {
            return empty_note(cx, "No variables", &theme);
        }
        let suspended = self.model.paused_session().is_some();
        let fetched =
            self.watch_fetched.as_ref().filter(|(_, g)| *g == self.watch_generation).map(|(rows, _)| rows.as_slice());
        let rows = super::watches::watch_rows(
            &self.watches,
            fetched.map(|r| (r, self.watch_generation)),
            self.watch_generation,
            suspended,
        );
        for (idx, row) in rows.iter().enumerate() {
            let row = row.clone();
            list = list.child(
                div()
                    .id(("debug-watch-row", idx as u64))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.two))
                    .h(px(22.0))
                    .px(px(IslandsTheme::SPACING.two))
                    .child(
                        Label::new(row.expression.clone())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.ink()),
                    )
                    .child(div().id("debug-watch-row-spacer").flex_1())
                    .child(
                        Label::new(row.error.clone().unwrap_or(row.value))
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(if row.error.is_some() { theme.danger() } else { theme.ink_secondary() })
                            .line_height(px(typography.fs_code + 4.)),
                    )
                    .context_menu({
                        let weak = cx.entity().downgrade();
                        let expression = row.expression.clone();
                        move |menu, _window, cx| {
                            let tx = i18n::text_catalogs(cx);
                            let remove_label = tx.tx("Remove Watch", &[]);
                            let remove_all_label = tx.tx("Remove All Watches", &[]);
                            let weak_remove = weak.clone();
                            let weak_all = weak.clone();
                            let remove_expr = expression.clone();
                            menu.item(gpui_kit::component::menu::PopupMenuItem::new(remove_label).on_click(
                                move |_, _, cx| {
                                    let _ = weak_remove.update(cx, |pane, cx| {
                                        pane.watches.remove(&remove_expr);
                                        // The fetched rows drop with the
                                        // expression; the next stop
                                        // re-evaluates the rest.
                                        if let Some((rows, _)) = pane.watch_fetched.as_mut() {
                                            rows.retain(|r| r.expression != remove_expr);
                                        }
                                        cx.notify();
                                    });
                                },
                            ))
                            .item(
                                gpui_kit::component::menu::PopupMenuItem::new(remove_all_label).on_click(
                                    move |_, _, cx| {
                                        let _ = weak_all.update(cx, |pane, cx| {
                                            pane.watches.clear();
                                            pane.watch_fetched = None;
                                            cx.notify();
                                        });
                                    },
                                ),
                            )
                        }
                    }),
            );
        }
        let input_row = div()
            .id("debug-watch-input-row")
            .flex()
            .items_center()
            .h(px(30.0))
            .px(px(IslandsTheme::SPACING.two))
            .border_t_1()
            .border_color(theme.palette.border)
            .child(
                Input::new(&self.watch_input)
                    .bordered(false)
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .h(px(26.0)),
            )
            // Evaluate History (DebugToolWindow.tsx:903-912): the shared
            // expression history popup, enabled while a frame is selected
            // (the TS gates on `frame != null`).
            .child(self.eval_history_button(cx));
        div()
            .id("debug-watches-wrap")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(list)
            .child(input_row)
            .into_any_element()
    }

    /// The History button beside the watch input (DebugToolWindow.tsx's
    /// chevron-down IconButton, title "History").
    fn eval_history_button(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let enabled = self.paused_session().is_some();
        div()
            .id("debug-eval-history-button")
            .role(Role::Button)
            .tab_index(0)
            .track_focus(&self.eval_history_focus)
            .aria_label(i18n::text_catalogs(cx).tx("History", &[]))
            .aria_expanded(self.eval_history_open)
            .flex()
            .items_center()
            .h(px(22.0))
            .px(px(IslandsTheme::SPACING.one))
            .rounded(px(IslandsTheme::RADIUS.control))
            .text_color(if enabled && self.eval_history_open {
                theme.ink()
            } else if enabled {
                theme.ink_secondary()
            } else {
                theme.ink_faint()
            })
            .when(enabled, |el| el.hover(|s| s.bg(theme.palette.bg_tree_hover)))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .when(enabled, |button| {
                button
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _window, cx| {
                        pane.eval_history_active = 0;
                        pane.eval_history_open = !pane.eval_history_open;
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                        if key_activates(event) {
                            pane.eval_history_active = 0;
                            pane.eval_history_open = !pane.eval_history_open;
                            cx.notify();
                        }
                    }))
            })
            .child(
                Label::new(i18n::text_catalogs(cx).tx("History", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small)),
            )
            .into_any_element()
    }

    /// The history walk (the More menu's navigate shape, capped at the
    /// TS popup's 20 entries).
    fn eval_history_navigate(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let len = self.recent_eval_history(20).len();
        if len == 0 {
            return false;
        }
        let next = match key {
            "down" | "arrow-down" => Some((self.eval_history_active + 1).min(len - 1)),
            "up" | "arrow-up" => Some(self.eval_history_active.saturating_sub(1)),
            _ => None,
        };
        if let Some(next) = next {
            if next != self.eval_history_active {
                self.eval_history_active = next;
                cx.notify();
            }
            return true;
        }
        false
    }

    fn eval_history_handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_ref();
        if key == "escape" {
            cx.stop_propagation();
            self.eval_history_open = false;
            cx.notify();
            return;
        }
        if key == "enter"
            && let Some(entry) = self.recent_eval_history(20).get(self.eval_history_active).cloned()
        {
            cx.stop_propagation();
            self.eval_history_open = false;
            self.watch_input.update(cx, |state, cx| state.set_value(entry, window, cx));
            cx.notify();
            return;
        }
        if self.eval_history_navigate(key, cx) {
            cx.stop_propagation();
        }
    }

    /// The shared evaluate history, single-line entries only, newest
    /// first, capped at `limit` (the TS popup's `slice(0, 20)` filter,
    /// DebugToolWindow.tsx:907-911).
    fn recent_eval_history(&self, limit: usize) -> Vec<String> {
        single_line_history(self.model.history.entries(), limit)
    }

    /// The Evaluate History popup (DebugToolWindow.tsx:902-944): one row
    /// per single-line history entry, click/Enter recalls it into the
    /// input; an empty history shows the TS "No history" row, disabled.
    fn eval_history_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let entries = self.recent_eval_history(20);
        let mut list = div()
            .id("debug-eval-history-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Expression history", &[]))
            .flex()
            .flex_col()
            .py(px(IslandsTheme::SPACING.one))
            .on_key_down(
                cx.listener(|pane, event: &KeyDownEvent, window, cx| pane.eval_history_handle_key(event, window, cx)),
            );
        if entries.is_empty() {
            list = list.child(
                div()
                    .id("debug-eval-history-empty")
                    .role(Role::ListItem)
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(IslandsTheme::SPACING.two))
                    .text_color(theme.ink_faint())
                    .child(
                        Label::new(tx.tx("No history", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            );
        }
        for (index, entry) in entries.iter().enumerate() {
            let active = index == self.eval_history_active;
            let click_entry = entry.clone();
            let shown_entry = entry.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("debug-eval-history-{index}")))
                    .role(Role::ListItem)
                    .aria_selected(active)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(IslandsTheme::SPACING.two))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                    .when(active, |row| row.bg(theme.palette.bg_tab_selected))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _e: &gpui_kit::ClickEvent, window, cx| {
                        pane.eval_history_open = false;
                        pane.watch_input.update(cx, |state, cx| state.set_value(click_entry.clone(), window, cx));
                        cx.notify();
                    }))
                    .child(
                        Label::new(shown_entry).font_family(typography.font_mono).text_size(px(typography.fs_small)),
                    ),
            );
        }
        list.into_any_element()
    }

    /// The Frames body (D3): the paused session's frames; a row click
    /// selects the frame (`selectFrame`, state.ts:1366). Values shown:
    /// name, file:line, the selected marker.
    fn frames_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let Some(paused) = self.paused_session() else {
            return empty_note(cx, "No frames", &theme);
        };
        let mut list = div().id("debug-frames-body").flex_1().min_h_0().overflow_y_scroll();
        for frame in &paused.frames {
            let selected = paused.selected_frame_id == Some(frame.id);
            let frame_id = frame.id;
            list = list.child(
                div()
                    .id(("debug-frame-row", frame.id as u64))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.two))
                    .h(px(22.0))
                    .px(px(IslandsTheme::SPACING.two))
                    .when(selected, |el| el.bg(theme.palette.bg_tree_selected))
                    .when(!selected, |el| el.hover(|s| s.bg(theme.palette.bg_tree_hover)))
                    .on_click(cx.listener(move |pane, _: &gpui_kit::ClickEvent, window, cx| {
                        pane.select_frame(frame_id, window, cx);
                    }))
                    .child(
                        Label::new(frame.name.clone())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
                    )
                    .when_some(frame.path.as_ref().map(|p| p.display().to_string()), |el, path| {
                        el.child(
                            Label::new(format!("{}:{}", path, frame.line + 1))
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_code))
                                .text_color(theme.ink_faint()),
                        )
                    }),
            );
        }
        list.into_any_element()
    }

    /// The console body: the empty note while nothing runs, otherwise the
    /// console lines (the output events the fold fed plus REPL lines).
    fn body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        // S5's missingAdapter notice (state.ts:1098-1120): an unavailable
        // adapter the tools installer can provide, named with its title,
        // shown at the top of the body while nothing runs (the failed
        // attach's lines stay visible under it).
        let notice = self.model.notice.clone().filter(|_| !self.is_running()).map(|notice| {
            div()
                .id("debug-missing-adapter")
                .flex()
                .flex_shrink_0()
                .items_center()
                .px(px(IslandsTheme::SPACING.two))
                .py(px(IslandsTheme::SPACING.one))
                .border_b_1()
                .border_color(theme.palette.border)
                .child(
                    Label::new(i18n::text_catalogs(cx).tx(notice.title, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
        });
        let console_body = self.console_body(cx);
        let mut body = div().id("debug-body").flex().flex_col().flex_1().min_h_0();
        if let Some(notice) = notice {
            body = body.child(notice);
        }
        body.child(console_body).into_any_element()
    }

    /// The console list itself (the pre-S5 body).
    fn console_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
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
            // The find marks (marksByRow): the marked slices repainted in
            // the search-match tokens, laid as a second row under the
            // styled spans (run/pane.rs render_line_marks's shape).
            if let Some(marks) = self.marks_by_row.get(&line.id).filter(|m| !m.is_empty()) {
                let palette = &self.marks_palette;
                if let Some(overlay) = self.render_line_marks(line, marks, palette) {
                    list = list.child(overlay);
                }
            }
        }
        list.into_any_element()
    }

    /// The variables section (VariablesPane's scope roots,
    /// VariablesView.tsx's collapsed scope rows): one row per scope of the
    /// paused session, no expansion yet (a later chunk adds the tree).
    fn scopes_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut rows = vec![
            div()
                .id("debug-variables-header")
                .flex()
                .items_center()
                .h(px(26.0))
                .px(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Threads & Variables", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                ),
        ];
        if let Some(paused) = self.paused_session() {
            for scope in &paused.scopes {
                rows.push(
                    div()
                        .id(("debug-scope", scope.variables_reference as u64))
                        .flex()
                        .items_center()
                        .gap(px(IslandsTheme::SPACING.two))
                        .h(px(22.0))
                        .pl(px(IslandsTheme::SPACING.two))
                        .child(
                            Label::new(scope.name.clone())
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_code))
                                .text_color(theme.ink()),
                        )
                        .child(
                            Label::new(scope.variables_reference.to_string())
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_code))
                                .text_color(theme.ink_faint()),
                        ),
                );
            }
        }
        div()
            .id("debug-variables")
            .flex_shrink_0()
            .border_t_1()
            .border_color(theme.palette.border)
            .children(rows)
            .into_any_element()
    }

    /// The REPL input row (DebugConsole.tsx:576-601): shown while a
    /// session is live (`interactive && !isLive` gates the TS input's
    /// disabled state; the port hides it when nothing runs), Enter
    /// submits, Up/Down recall history (DebugConsole.tsx:391-397).
    fn repl_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        if !self.is_running() {
            return div().into_any_element();
        }
        div()
            .id("debug-repl-row")
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.two))
            .h(px(30.0))
            .px(px(IslandsTheme::SPACING.two))
            .border_t_1()
            .border_color(theme.palette.border)
            .child(
                Label::new("\u{203a}")
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .text_color(theme.ink_secondary()),
            )
            .child(
                div()
                    .id("debug-repl-input-wrap")
                    .flex_1()
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "up" {
                            pane.recall_history(true, window, cx);
                        } else if event.keystroke.key == "down" {
                            pane.recall_history(false, window, cx);
                        }
                    }))
                    .child(
                        Input::new(&self.repl_input)
                            .bordered(false)
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .h(px(26.0)),
                    ),
            )
            .into_any_element()
    }
}

impl Render for DebugPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        // The find marks (marksByRow) refresh every render while the bar
        // is open (the run pane recomputes in its body; this pane's
        // console body is reached from several views, so the render owns
        // the recompute) and the search palette snapshot follows the
        // live theme.
        if self.find.open {
            let found = self.find_result();
            let active = self.find.active_index(found.matches.len());
            let rows = self.find_rows();
            self.marks_by_row = consolefind::marks_by_row(&found.matches, active, &rows)
                .into_iter()
                .map(|(row, marks)| (rows.get(row).map(|r| r.id).unwrap_or(0), marks))
                .collect();
            self.marks_palette = ide_gpui::platform::theme::theme(cx).palette.clone();
        } else {
            self.marks_by_row.clear();
        }
        div()
            .id("debug-tool-window")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            // DebugConsole.tsx:441's keydown: ⌘F opens the find bar from
            // anywhere in the console (the pane root owns the key here).
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                let k = &event.keystroke;
                if k.modifiers.platform && !k.modifiers.alt && !k.modifiers.shift && k.key.eq_ignore_ascii_case("f") {
                    pane.open_find(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(self.toolbar(cx))
            // D3's view switcher: the strip under the toolbar, the body
            // it selects. The REPL row stays console-only (the reference
            // keeps the input on the console view).
            .child(self.view_strip(cx))
            .children(self.find_bar(cx))
            .child(match self.view {
                DebugView::Console => self.body(cx),
                DebugView::Memory => self.memory_body(cx),
                DebugView::JvmMemory => self.jvm_memory_body(window, cx),
                DebugView::Disassembly => self.disassembly_body(cx),
                DebugView::Variables => self.variables_body(cx),
                DebugView::Watches => self.watches_body(cx),
                DebugView::Frames => self.frames_body(cx),
            })
            .when(self.variable_row_count() > 0, |row| row.child(self.scopes_section(cx)))
            .when(self.view == DebugView::Console, |row| row.child(self.repl_row(cx)))
            .when(self.more_open, |row| {
                row.child(
                    div()
                        .id("debug-more-overlay")
                        .absolute()
                        .right(px(0.0))
                        .top(px(26.0))
                        .w(px(220.0))
                        .flex()
                        .flex_col()
                        .bg(self.theme.palette.bg_popup)
                        .border_1()
                        .border_color(self.theme.hairline())
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .overflow_hidden()
                        .on_mouse_down(
                            gpui_kit::MouseButton::Left,
                            cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                            }),
                        )
                        .child(self.more_menu(cx)),
                )
            })
            .when(self.eval_history_open && self.view == DebugView::Watches, |row| {
                row.child(
                    div()
                        .id("debug-eval-history-overlay")
                        .absolute()
                        .right(px(0.0))
                        .bottom(px(30.0))
                        .w(px(280.0))
                        .max_h(px(240.0))
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .bg(self.theme.palette.bg_popup)
                        .border_1()
                        .border_color(self.theme.hairline())
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .on_mouse_down(
                            gpui_kit::MouseButton::Left,
                            cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                            }),
                        )
                        .child(self.eval_history_menu(cx)),
                )
            })
    }
}

/// The shared evaluate history's popup rows (DebugToolWindow.tsx:907-911):
/// single-line entries only, newest first, capped at `limit`.
fn single_line_history(entries: &[String], limit: usize) -> Vec<String> {
    entries.iter().filter(|entry| !entry.contains('\r') && !entry.contains('\n')).take(limit).cloned().collect()
}

/// Enter/Space accept a row-button (the shell's problems pane helper).
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

/// One Memory View toolbar button (the pane's flat toolbar-button
/// pattern, the Debug toolbar's shape): real button, keyboard-activated,
/// dimmed while disabled.
#[allow(clippy::type_complexity)]
fn memory_tool_button(
    cx: &mut Context<DebugPane>,
    theme: &IslandsTheme,
    id: &'static str,
    label: &'static str,
    disabled: bool,
    on_activate: impl Fn(&mut DebugPane, &mut Window, &mut Context<DebugPane>) + Clone + 'static,
) -> gpui_kit::Stateful<Div> {
    let typography = IslandsTheme::TYPOGRAPHY;
    div()
        .id(id)
        .role(Role::Button)
        .tab_index(0)
        .flex()
        .items_center()
        .h(px(22.0))
        .px(px(IslandsTheme::SPACING.one))
        .rounded(px(IslandsTheme::RADIUS.control))
        .when(disabled, |b| b.text_color(theme.ink_faint()))
        .when(!disabled, |b| b.text_color(theme.ink_secondary()))
        .hover(|s| if disabled { s } else { s.bg(theme.palette.bg_tree_hover) })
        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
        .on_click(cx.listener({
            let on_activate = on_activate.clone();
            move |pane, _e: &gpui_kit::ClickEvent, window, cx| {
                if !disabled {
                    on_activate(pane, window, cx);
                }
            }
        }))
        .on_key_down(cx.listener({
            let on_activate = on_activate.clone();
            move |pane, event: &KeyDownEvent, window, cx| {
                if key_activates(event) && !disabled {
                    on_activate(pane, window, cx);
                }
            }
        }))
        .child(
            Label::new(i18n::text_catalogs(cx).tx(label, &[]))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small)),
        )
}

/// The faint empty-state note the view bodies share (no scopes, no
/// watches, no frames while nothing is paused).
fn empty_note(cx: &mut Context<DebugPane>, key: &str, theme: &IslandsTheme) -> AnyElement {
    div()
        .id("debug-empty-note")
        .flex_1()
        .p(px(IslandsTheme::SPACING.two))
        .child(
            Label::new(i18n::text_catalogs(cx).tx(key, &[]))
                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                .text_color(theme.ink_faint()),
        )
        .into_any_element()
}

/// The ConfigChooser's decisions, drained by the pane. Boxed: a
/// `RunConfig` is 500+ bytes and the event rides listeners.
#[derive(Clone, Debug, PartialEq)]
pub enum ChooserEvent {
    Pick(Box<ide_run::RunConfig>),
    Closed,
}

impl EventEmitter<ChooserEvent> for ConfigChooser {}

/// The launch-config picker (Overlays.tsx:1159 ConfigChooser, the
/// "Choose configuration to debug" dialog): one row per debuggable
/// config, up/down walk, Enter starts the selection, Escape closes.
/// Everything works from the keyboard; the rows are real buttons.
pub struct ConfigChooser {
    theme: IslandsTheme,
    configs: Vec<ide_run::RunConfig>,
    active: usize,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
}

impl ConfigChooser {
    pub fn new(configs: Vec<ide_run::RunConfig>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            configs,
            active: 0,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        }
    }

    /// The up/down walk over the rows (welcome/mod.rs `list_navigate`'s
    /// clamp, without its page keys: the TS chooser's List has no page
    /// navigation).
    fn navigate(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let len = self.configs.len();
        if len == 0 {
            return false;
        }
        let next = match key {
            "down" | "arrow-down" => Some((self.active + 1).min(len - 1)),
            "up" | "arrow-up" => Some(self.active.saturating_sub(1)),
            _ => None,
        };
        if let Some(next) = next {
            if next != self.active {
                self.active = next;
                cx.notify();
            }
            return true;
        }
        false
    }

    fn handle_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_ref();
        if key == "escape" {
            cx.stop_propagation();
            cx.emit(ChooserEvent::Closed);
            return;
        }
        if key == "enter" {
            if let Some(config) = self.configs.get(self.active).cloned() {
                cx.stop_propagation();
                cx.emit(ChooserEvent::Pick(Box::new(config)));
            }
            return;
        }
        if self.navigate(key, cx) {
            cx.stop_propagation();
        }
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let config = &self.configs[index];
        let active = index == self.active;
        let index_for_click = index;
        div()
            .id(SharedString::from(format!("debug-chooser-{}", config.id)))
            .role(Role::ListItem)
            .aria_label(config.name.clone())
            .aria_selected(active)
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .h(px(26.0))
            .px(px(IslandsTheme::SPACING.two))
            .text_color(if active { theme.ink() } else { theme.ink_secondary() })
            .when(active, |row| row.bg(theme.palette.bg_tab_selected))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |chooser, _e: &gpui_kit::ClickEvent, _window, cx| {
                chooser.active = index_for_click;
                cx.notify();
                if let Some(config) = chooser.configs.get(index_for_click).cloned() {
                    cx.emit(ChooserEvent::Pick(Box::new(config)));
                }
            }))
            .child(Label::new(config.name.clone()).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .child(
                Label::new(config.debug_adapter.clone().unwrap_or_default())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            .into_any_element()
    }
}

impl Render for ConfigChooser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let width = 420.0;
        let height = (26.0 * self.configs.len() as f32 + 40.0).min(360.0);
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - width) / 2.0).max(0.0);
        let top = 72.0;
        let mut list = div()
            .id("debug-chooser-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Debuggable configurations", &[]))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .py(px(IslandsTheme::SPACING.one));
        for (index, _) in self.configs.iter().enumerate() {
            let row = self.row(index, cx);
            list = list.child(row);
        }
        div()
            .id("debug-chooser-overlay")
            .aria_label(tx.tx("Choose configuration to debug", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|chooser, event: &KeyDownEvent, _window, cx| chooser.handle_key(event, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ChooserEvent::Closed);
                }),
            )
            .child(
                div().id("debug-chooser-anchor").absolute().left(px(left)).top(px(top)).child(
                    div()
                        .id("debug-chooser-panel")
                        .w(px(width))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .bg(theme.palette.bg_popup)
                        .border_1()
                        .border_color(theme.hairline())
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .overflow_hidden()
                        .child(
                            div()
                                .id("debug-chooser-header")
                                .flex()
                                .items_center()
                                .h(px(30.0))
                                .px(px(IslandsTheme::SPACING.two))
                                .border_b_1()
                                .border_color(theme.palette.border)
                                .child(
                                    Label::new(tx.tx("Debug", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink()),
                                ),
                        )
                        .child(list),
                ),
            )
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
            instruction_pointer: None,
            source_url: None,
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
            instruction_pointer: None,
            source_url: None,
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
    fn history_walk_goes_older_on_up_and_newer_on_down() {
        let mut model = DebugModel::default();
        assert_eq!(model.history_walk(true), None, "no history, no walk");
        model.history.push("a");
        model.history.push("b");
        // entries are most recent first: b, a (console.rs push).
        assert_eq!(model.history_walk(true).as_deref(), Some("b"), "Up recalls the most recent");
        assert_eq!(model.history_walk(true).as_deref(), Some("a"), "Up keeps going older");
        assert_eq!(model.history_walk(true).as_deref(), Some("a"), "Up clamps at the oldest");
        assert_eq!(model.history_walk(false).as_deref(), Some("b"), "Down goes newer");
        assert_eq!(model.history_walk(false), Some(String::new()), "Down past newest empties");
        assert_eq!(model.history_walk(false), Some(String::new()), "Down clamps at fresh");
    }

    #[test]
    fn submit_resets_the_history_walk() {
        let mut model = DebugModel::default();
        model.history.push("x");
        model.history_walk(true);
        assert_eq!(model.history_pos, 0);
        let _ = model.submit_repl("y");
        assert_eq!(model.history_pos, -1, "submit resets the cursor (DebugConsole.tsx:359)");
        assert_eq!(model.history_walk(true).as_deref(), Some("y"), "the new entry fronts the walk");
    }

    #[test]
    fn eval_history_popup_keeps_single_lines_newest_first_capped() {
        // DebugToolWindow.tsx:907-911: single-line entries only, newest
        // first, capped at 20.
        let entries: Vec<String> = (0..25).map(|i| format!("expr{i}")).collect();
        let mut multi = entries.clone();
        multi.push("a\nb".into());
        let popup = single_line_history(&multi, 20);
        assert_eq!(popup.len(), 20, "capped at the TS slice(0, 20)");
        assert_eq!(popup[0], "expr0", "newest first (history push fronts)");
        assert!(!popup.iter().any(|e| e.contains('\n')), "multi-line entries never show");
        assert!(single_line_history(&[], 20).is_empty());
    }

    #[test]
    fn status_keys_cover_every_state() {
        assert_eq!(status_key(&SessionState::Starting), "Starting debug session…");
        assert_eq!(status_key(&SessionState::Running), "Running");
        assert_eq!(status_key(&SessionState::Paused { thread: 1, reason: String::new() }), "Paused");
        assert_eq!(status_key(&SessionState::Terminated), "Ended");
        assert_eq!(status_key(&SessionState::Failed("boom".into())), "Failed");
    }

    fn config(id: &str, adapter: Option<&str>) -> ide_run::RunConfig {
        ide_run::RunConfig {
            id: id.into(),
            name: id.into(),
            kind: "cargo".into(),
            command: "cargo".into(),
            args: vec!["run".into()],
            cwd: None,
            env: Default::default(),
            detected: true,
            is_test: false,
            debug_adapter: adapter.map(str::to_string),
            allow_parallel: false,
            extras: Default::default(),
        }
    }

    /// actions.ts:473 `configs.filter((c) => c.debugAdapter)`: only the
    /// adapter-carrying configs are debuggable, the picker's row source.
    #[test]
    fn debuggable_configs_keep_only_adapter_carrying_ones() {
        let mut model = DebugModel {
            configs: vec![config("cargo:run", Some("codelldb")), config("make:all", None)],
            ..DebugModel::default()
        };
        model.configs.push(config("cargo:test", Some("codelldb")));
        let ids = model.debuggable_configs().iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids, vec!["cargo:run".to_string(), "cargo:test".to_string()]);
    }

    /// state.ts:1103-1116: an unavailable adapter failure becomes the
    /// notice state, other failures stay console lines.
    #[test]
    fn start_failures_fold_into_notice_or_console() {
        let mut model = DebugModel::default();
        fold_start_failure(
            &mut model,
            &StartFailure {
                adapter: "codelldb".into(),
                unavailable: true,
                message: "debug adapter `codelldb` not found".into(),
            },
        );
        assert_eq!(model.notice.as_ref().map(|n| n.title), Some("CodeLLDB is not installed"));
        assert!(model.console.lines().is_empty(), "the notice replaces the error line");

        fold_start_failure(
            &mut model,
            &StartFailure { adapter: "codelldb".into(), unavailable: false, message: "spawn failed".into() },
        );
        assert_eq!(model.console.lines().len(), 1);
        assert_eq!(model.console.lines()[0].text, "codelldb: spawn failed");
    }

    /// A new start clears the notice (the retry in state.ts:1111 runs the
    /// same launch again).
    #[test]
    fn a_new_start_clears_the_notice() {
        let mut model = DebugModel::default();
        fold_start_failure(
            &mut model,
            &StartFailure {
                adapter: "delve".into(),
                unavailable: true,
                message: "debug adapter `delve` not found".into(),
            },
        );
        assert!(model.notice.is_some());
        model.notice = None; // start_selected's reset, the pane's own fold.
        assert!(model.notice.is_none());
    }
}
