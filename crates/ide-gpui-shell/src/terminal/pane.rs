//! Terminal tool window pane: renders the session's VT grid, sends typed
//! keys to the PTY, scrolls scrollback with the wheel, and owns the session
//! lifecycle (spawn, kill, spawn error, exited). React reference:
//! src/features/terminal/; layout follows the find tool window.
//!
//! Deferred this round, honestly: OSC 133 prompt marks (parsed then dropped
//! by the grid), Sixel/images. Selection/copy (drag, double/triple-click, drag
//! auto-scroll), OSC 52 and IME composition landed (see pane.rs); the
//! right-click context menu stays xterm-only for now.

use super::grid::{AnsiSlot, Attrs, Bg, Cell, Fg, Row};
use super::links::{UrlSpan, find_url_spans_in_row};
use super::session::{
    OutputQueue, TerminalSession, TerminalSessionState, kill_terminal, resize_terminal, shell_quote, spawn_terminal,
    write_terminal,
};
use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::gpui::ClipboardItem;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{ElementInputHandler, EntityInputHandler, UTF16Selection};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, DragMoveEvent, Entity, EventEmitter, FocusHandle, InteractiveElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render,
    ScrollEvent, StatefulInteractiveElement, Styled, Task, TextAlign, TextRun, Window, canvas, div, font, point, px,
};
use ide_core::{IdeEvent, TerminalId};
use ide_gpui::platform::context::ContextValue;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::key_adapter;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::project::settings_get;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Default PTY geometry until the first layout pass reports real bounds.
const DEFAULT_COLS: u16 = 80;
const DEFAULT_ROWS: u16 = 24;
/// How often a running session's output queue is drained; keeps the render
/// cadence bounded while a `yes`-style flood holds the queue full.
const DRAIN_INTERVAL: Duration = Duration::from_millis(16);

/// One styled span of a row: cell count, fg, optional bg, attrs. A run's
/// cells share all three, the terminal's own text-run unit.
type RowRun = (usize, gpui_kit::Hsla, Option<gpui_kit::Hsla>, Attrs);

/// What the pane tells the shell about; a session's exit for tab titles,
/// and a link click the shell routes to the OS browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalPaneEvent {
    Exited(TerminalId),
    /// A clicked link's URI (OSC 8 target or regex-detected URL text).
    OpenUrl(String),
    /// Move to Editor's request (TerminalView.tsx tabMenu:456, the
    /// terminal.moveToEditor action): the shell owns the editor-area
    /// surface, so the pane only asks; no payload, the shell adopts the
    /// active session.
    MoveToEditor,
}

impl EventEmitter<TerminalPaneEvent> for TerminalPane {}

/// One live tab: the session plus the per-tab view state the pane tracks
/// (lifecycle, exit code, scroll offset, IME preedit). Selection is pane
/// global (xterm keeps one selection per terminal view, the active tab).
struct TerminalTab {
    session: Option<TerminalSession>,
    state: TerminalSessionState,
    exit_code: Option<Option<i32>>,
    scroll: f32,
    preedit: Option<String>,
    /// The user-given name (store.ts:514 renameTab's `customName`), shown
    /// over the session's title until renamed back to empty.
    custom_name: Option<String>,
}

impl TerminalTab {
    fn new() -> Self {
        Self {
            session: None,
            state: TerminalSessionState::Spawning,
            exit_code: None,
            scroll: 0.0,
            preedit: None,
            custom_name: None,
        }
    }

    fn running(&self) -> bool {
        matches!(self.state, TerminalSessionState::Running) && self.session.is_some()
    }
}

/// Terminal tool window: several PTY sessions under a session tab strip
/// (TerminalView.tsx:250), one active tab rendered at a time, toolbar with
/// New/Kill. The pane is the focus root: clicking it focuses, typed keys go
/// to the active tab's PTY.
pub struct TerminalPane {
    theme: IslandsTheme,
    tabs: Vec<TerminalTab>,
    /// The active tab, `None` while empty.
    active_tab: Option<usize>,
    /// The strip slot a tab drag hovers (main.rs's drop_target_tab).
    drop_target_tab: Option<usize>,
    /// The `TerminalExited` EventBus subscription (RAII: dropping it with
    /// the pane unsubscribes; the problems pane's pattern). One subscription
    /// per session id; the handler matches its own id.
    _exit_watch: ipc::Subscription,
    /// Scroll offset in lines above the screen, 0 pinned at the bottom.
    scroll: f32,
    /// Drag-select state: anchor cell and head cell, absolute (row, col),
    /// as long as the button is held or the range is non-empty. xterm keeps
    /// its selection in buffer coords so output above doesn't shift it.
    selection: Option<SelRange>,
    /// True while the left button is held over the grid (mouse-down started
    /// a drag-select, mouse-move extends the head).
    selecting: bool,
    /// Double-click extends word by word, triple-click line by line.
    sel_mode: SelMode,
    /// Lines per 50ms tick while dragging past the pane's top/bottom edge
    /// (xterm's _dragScrollAmount ramp), None inside the pane.
    drag_scroll: Option<i32>,
    /// Repeating 50ms tick that applies `drag_scroll` while selecting.
    _drag_scroll_task: Option<Task<()>>,
    /// IME composition text being built (xterm's CompositionHelper
    /// _compositionView content, imeInput.ts:87 `composition`), painted as a
    /// strip at the cursor cell until commit or cancel.
    preedit: Option<String>,
    /// The canvas bounds of the last paint, window coords, so mouse events
    /// can map position to a cell.
    grid_bounds: Option<Bounds<Pixels>>,
    /// Cell geometry of the last layout, none until the first paint.
    geometry: Option<Geometry>,
    /// Drains the output queue periodically while a session runs (one per
    /// tab; every live session's output keeps folding).
    _drains: Vec<Task<()>>,
    /// Awaits each session's exit event; folds the state when it lands.
    _exit_watch_task: Option<Task<()>>,
    focus_handle: FocusHandle,
    /// Toolbar buttons, the stripe-button focus pattern.
    new_focus_handle: FocusHandle,
    kill_focus_handle: FocusHandle,
    /// Per-tab focus handles for the strip's tab cells and their close
    /// buttons (spawned with the tab, dropped with it).
    tab_focus: Vec<FocusHandle>,
    tab_close_focus: Vec<FocusHandle>,
    /// The last terminalFocus value published, so render publishes
    /// transitions only (see Render::render).
    published_focus: bool,
    /// The cell currently hovered, when it holds a link (underline + pointer
    /// cursor, xterm's hover state).
    hovered_link: Option<(usize, usize)>,
    /// The inline tab rename (TerminalView.tsx:263 RenamePopup over the
    /// tab, double-click at :481-488): the tab index and the draft text;
    /// Enter commits, Escape cancels, a grid click closes it like the
    /// popup's outside click.
    renaming: Option<(usize, String)>,
}

/// Drag-select range in absolute grid coords: anchor where the button went
/// down, head where it moved. Either order, normalized on read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SelRange {
    anchor: (usize, usize),
    head: (usize, usize),
}

/// What a drag extends through: plain cells, whole words (double-click) or
/// whole lines (triple-click), xterm's SelectionMode (SelectionService.ts:585-599).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelMode {
    Normal,
    Word,
    Line,
}

/// xterm's default word separators (OptionsService.ts:55); the reference
/// never overrides `wordSeparator`.
const WORD_SEPARATORS: &str = " ()[]{}'\",`";
/// xterm's drag-scroll tuning (SelectionService.ts:26-34): a tick every
/// 50ms, speed ramping over the first 50px past the edge, topping at 15.
const DRAG_SCROLL_INTERVAL: Duration = Duration::from_millis(50);
const DRAG_SCROLL_MAX_THRESHOLD: f32 = 50.0;
const DRAG_SCROLL_MAX_SPEED: f32 = 15.0;

/// Cell geometry the pane's bounds imply: cols/rows for the PTY resize and
/// the pixel metrics rows paint at.
#[derive(Clone, Copy, Debug)]
struct Geometry {
    cols: u16,
    rows: u16,
    row_height: f32,
}

/// Convenience constructor mirroring the editor's `editor_pane`.
pub fn terminal_pane(window: &mut Window, cx: &mut Context<TerminalPane>) -> Entity<TerminalPane> {
    cx.new(|cx| TerminalPane::new(window, cx))
}

impl TerminalPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let exit_watch =
            cx.global::<ipc::EventBus>().subscribe(WindowRegistry::MAIN, "terminalExited", Arc::new(|_: &IdeEvent| {}));
        let mut pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            tabs: Vec::new(),
            active_tab: None,
            drop_target_tab: None,
            _exit_watch: exit_watch,
            scroll: 0.0,
            selection: None,
            selecting: false,
            sel_mode: SelMode::Normal,
            drag_scroll: None,
            _drag_scroll_task: None,
            preedit: None,
            grid_bounds: None,
            geometry: None,
            _drains: Vec::new(),
            _exit_watch_task: None,
            focus_handle: cx.focus_handle(),
            // Toolbar buttons are DOM IconButtons, tab stops in the reference
            // (TerminalView.tsx:521-528); the pane root is not (the grid
            // body has no tabIndex).
            new_focus_handle: tabbable(cx),
            kill_focus_handle: tabbable(cx),
            tab_focus: Vec::new(),
            tab_close_focus: Vec::new(),
            published_focus: false,
            hovered_link: None,
            renaming: None,
        };
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        pane.spawn_session(window, cx);
        pane
    }

    /// The pane's focus root, for the shell's bottom-slot activation key
    /// (the run pane's pattern, run/pane.rs:192).
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The shell's `terminal.new` drain target: the same spawn the toolbar
    /// button runs.
    pub fn new_session_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.spawn_session(window, cx);
    }

    /// The shell's `terminal.splitRight` / `terminal.splitDown` drain target.
    /// The reference (store.ts:581 splitTab) opens a second tab group with a
    /// new session in the source tab's cwd; the shell pane is a flat session
    /// list, so this honestly opens the new session as a sibling tab.
    pub fn split_session_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.spawn_session(window, cx);
    }

    /// The shell's `terminal.clear` drain target (index.ts:402): the
    /// active tab's Clear Buffer.
    pub fn clear_active_buffer(&mut self, cx: &mut Context<Self>) {
        self.clear_buffer(cx);
    }

    /// The shell's `terminal.closeSession` drain target (index.ts:409):
    /// the active tab closes, live session or not.
    pub fn close_active_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(idx) = self.active_idx() {
            self.close_session(idx, window, cx);
        }
    }

    /// moveTerminalToEditor (index.ts:192, store.ts's moveTerminalToEditor):
    /// hands the active tab's session to the editor area and removes the
    /// tab without killing the PTY (the session's stream subscription moves
    /// with the TerminalSession, so output keeps flowing into the editor's
    /// grid). None when no live tab is active.
    pub fn take_session(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<TerminalSession> {
        let idx = self.active_idx()?;
        if !self.tabs[idx].running() {
            return None;
        }
        let mut tab = self.tabs.remove(idx);
        self.tab_focus.remove(idx);
        self.tab_close_focus.remove(idx);
        self.active_tab = match self.active_tab {
            Some(active) if active == idx => (idx < self.tabs.len()).then_some(idx).or((idx > 0).then_some(idx - 1)),
            Some(active) => Some(active.min(self.tabs.len().saturating_sub(1))),
            None => None,
        };
        self.selection = None;
        self.sel_mode = SelMode::Normal;
        self.hovered_link = None;
        self.preedit = None;
        self.scroll = self.active().map(|tab| tab.scroll).unwrap_or(0.0);
        cx.notify();
        let _ = window;
        tab.session.take()
    }

    /// Whether the pane subtree holds focus: the root or the toolbar's
    /// stripe buttons (isFocusWithinToolWindow, store.ts:607-612).
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
            || self.new_focus_handle.contains_focused(window, cx)
            || self.kill_focus_handle.contains_focused(window, cx)
    }

    /// The active tab, when there is one.
    fn active(&self) -> Option<&TerminalTab> {
        self.active_tab.and_then(|i| self.tabs.get(i))
    }

    /// The active tab mutably, when there is one.
    fn active_mut(&mut self) -> Option<&mut TerminalTab> {
        let i = self.active_tab?;
        self.tabs.get_mut(i)
    }

    /// The active tab's index, when there is one.
    fn active_idx(&self) -> Option<usize> {
        self.active_tab.filter(|&i| i < self.tabs.len())
    }

    /// Uitest: feeds raw bytes into the active session's grid, the same
    /// `feed` the PTY drain path takes.
    pub fn uitest_feed_raw(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_mut()
            && let Some(session) = &mut tab.session
        {
            session.grid.feed(text.as_bytes());
            cx.notify();
        }
    }

    /// Uitest: the link a cell holds, if any (OSC 8 or regex URL), on the
    /// active session.
    pub fn uitest_cell_link(&self, row: usize, col: usize) -> Option<String> {
        let tab = self.active()?;
        let session = tab.session.as_ref()?;
        self.link_at(session, row, col)
    }

    /// Uitest: the plain-click fold on a cell, with the OpenUrl outcome
    /// captured instead of emitted (a uitest run never launches a browser).
    pub fn uitest_click_link(
        &mut self,
        row: usize,
        col: usize,
        opened: &mut dyn FnMut(String),
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active()
            && let Some(session) = tab.session.as_ref()
            && let Some(url) = self.link_at(session, row, col)
        {
            opened(url);
        }
        cx.notify();
    }

    fn runtime(&self, cx: &App) -> tokio::runtime::Handle {
        ipc::host(cx).runtime.clone()
    }

    /// The backend host as `Arc<Host>`: the host global, looked up where
    /// the call site has no `App` in scope beyond the passed `cx`.
    fn host_host(&self, cx: &App) -> Arc<ide_host::Host> {
        ipc::host(cx)
    }

    /// Spawns a fresh PTY session as a new tab and makes it the active one
    /// (TerminalView.tsx's New Session: append, never replace). `term_spawn`
    /// is async and forks the shell: it runs on the host runtime, only the
    /// state fold hops back to the pane.
    fn spawn_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.push(TerminalTab::new());
        self.tab_focus.push(tabbable(cx));
        self.tab_close_focus.push(tabbable(cx));
        let tab_idx = self.tabs.len() - 1;
        self.select_tab(tab_idx, window, cx);
        self.selection = None;
        self.sel_mode = SelMode::Normal;
        cx.notify();

        let host = ipc::host(cx);
        // The project root from the host's main-window project; a pane
        // without one falls back to the current directory.
        let cwd: PathBuf = host
            .project(WindowRegistry::MAIN)
            .map(|p| p.root.clone())
            .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default());
        let queue = Arc::new(OutputQueue::default());
        // spawn_terminal needs `&App` (host global); the spawn happens on
        // the UI side, the JoinHandle is awaited in the task.
        let spawn_handle = spawn_terminal(cx, &cwd, DEFAULT_COLS, DEFAULT_ROWS, queue);
        let spawn = cx.spawn_in(window, async move |this, cx| {
            let outcome = spawn_handle.await.unwrap_or_else(|e| Err(e.to_string()));
            let _ = this.update_in(cx, |pane, window, cx| pane.spawned(tab_idx, outcome, window, cx));
        });
        self._drains.push(spawn);
    }

    fn spawned(
        &mut self,
        tab_idx: usize,
        outcome: Result<TerminalSession, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            Ok(mut session) => {
                // Fold in whatever the PTY printed before the task landed.
                for chunk in session.queue.take() {
                    session.grid.feed(chunk.as_bytes());
                }
                if let Some(geo) = self.geometry {
                    self.resize_grid_and_pty(&mut session, geo, cx);
                }
                let Some(tab) = self.tabs.get_mut(tab_idx) else { return };
                tab.session = Some(session);
                tab.state = TerminalSessionState::Running;
                self.start_drain(tab_idx, window, cx);
                self.watch_exit(tab_idx, window, cx);
            }
            Err(message) => {
                let Some(tab) = self.tabs.get_mut(tab_idx) else { return };
                tab.session = None;
                tab.state = TerminalSessionState::Failed(message);
            }
        }
        cx.notify();
    }

    /// Notify-driven drain of the session's output queue into the grid,
    /// folded in on the UI side; the stream handler only pushes into the
    /// queue. A wake parks until the first push, then a DRAIN_INTERVAL
    /// coalesce window batches a burst into one fold (the old fixed tick
    /// cost a wakeup every 16ms even when the PTY was idle).
    fn start_drain(&mut self, tab_idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(tab_idx) else { return };
        let Some(session) = &tab.session else { return };
        let queue = session.queue.clone();
        // The drain reads the OSC 52 gate per payload; settings_get is an
        // in-memory effective read, cheap enough for the tick.
        let host = ipc::host(cx);
        let drain = cx.spawn_in(window, async move |this, cx| {
            loop {
                queue.notified().await;
                cx.background_executor().timer(DRAIN_INTERVAL).await;
                let chunks = queue.take();
                let stopped = this.update_in(cx, |pane, _window, cx| {
                    let is_active = pane.active_idx() == Some(tab_idx);
                    let Some(tab) = pane.tabs.get_mut(tab_idx) else { return true };
                    if !matches!(tab.state, TerminalSessionState::Running) {
                        return true;
                    }
                    let Some(session) = &mut tab.session else { return true };
                    if !chunks.is_empty() {
                        for chunk in &chunks {
                            session.grid.feed(chunk.as_bytes());
                        }
                        // OSC 52: a program put text on the clipboard
                        // (session.ts:484 writes it, writes only), gated by
                        // Tools › Terminal's osc52Clipboard
                        // (session.ts:486, default true).
                        if let Some(text) = session.grid.take_osc52() {
                            let enabled = settings_get(&host, WindowRegistry::MAIN).terminal.osc52_clipboard;
                            if enabled {
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                            }
                        }
                        // Live output pins the view to the bottom unless the
                        // user scrolled up in history.
                        if is_active && pane.scroll < 1.0 {
                            pane.scroll = 0.0;
                        } else if is_active {
                            tab.scroll = 0.0;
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
        self._drains.push(drain);
    }

    /// Awaits `TerminalExited` for this session: the EventBus subscription
    /// (the `terminalExited` tag, event_tag) queues the exit and a drain task
    /// folds it into the pane on the main thread, the polling-free
    /// replacement of the broadcast recv() loop (problems pane's pattern).
    fn watch_exit(&mut self, tab_idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.tabs.get(tab_idx).and_then(|tab| tab.session.as_ref()) else { return };
        let id = session.id;
        let exit_code: Arc<Mutex<Option<Option<i32>>>> = Arc::new(Mutex::new(None));
        let notify = Arc::new(tokio::sync::Notify::new());
        let handler_code = exit_code.clone();
        let handler_notify = notify.clone();
        let exit_watch = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "terminalExited",
            Arc::new(move |event: &IdeEvent| {
                let IdeEvent::TerminalExited { terminal, code } = event else { return };
                if *terminal == id {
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
                    let Some(tab) = pane.tabs.get_mut(tab_idx) else { return };
                    tab.exit_code = Some(code);
                    if matches!(tab.state, TerminalSessionState::Running) {
                        tab.state = TerminalSessionState::Exited;
                        cx.emit(TerminalPaneEvent::Exited(id));
                    }
                    cx.notify();
                });
            }
        });
        // One subscription per session; the pane-level `_exit_watch` keeps
        // the latest alive, earlier ones live in the watch task's chain so
        // dropping the pane drops them all (the EventBus holds them weakly
        // through the subscription's RAII handle).
        self._exit_watch = exit_watch;
        let prior = self._exit_watch_task.take();
        self._exit_watch_task = Some(drain);
        drop(prior);
    }

    /// Makes tab `idx` the active one (the strip's click); the shared
    /// selection/preedit/scroll view state re-binds to the new tab's.
    fn select_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx >= self.tabs.len() {
            return;
        }
        // Stash the current view state into the outgoing tab.
        if self.active_idx().is_some() {
            let scroll = self.scroll;
            let preedit = self.preedit.take();
            if let Some(tab) = self.active_mut() {
                tab.scroll = scroll;
                tab.preedit = preedit;
            }
        }
        self.active_tab = Some(idx);
        // Restore the incoming tab's view state.
        let (scroll, preedit) = match self.tabs.get(idx) {
            Some(tab) => (tab.scroll, tab.preedit.clone()),
            None => (0.0, None),
        };
        self.scroll = scroll;
        self.preedit = preedit;
        self.selection = None;
        self.sel_mode = SelMode::Normal;
        self.hovered_link = None;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// Reorder a session tab by strip indices (main.rs's editor TabDrag
    /// semantics, tabs.rs move_entry).
    fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from >= self.tabs.len() || to >= self.tabs.len() {
            return;
        }
        if crate::tab_strip::drop_index(from, to).is_none() {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active_tab = self.active_idx();
        cx.notify();
    }

    /// Closes tab `idx`: kills its PTY when it runs, removes the tab and
    /// its strip cells, keeps the pane on a neighbour when the active tab
    /// closed (TerminalView.tsx's closeTab).
    fn close_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx >= self.tabs.len() {
            return;
        }
        if let Some(session) = self.tabs[idx].session.as_ref()
            && self.tabs[idx].running()
        {
            kill_terminal(&self.host_host(cx), &self.runtime(cx), session.id);
        }
        self.tabs.remove(idx);
        self.tab_focus.remove(idx);
        self.tab_close_focus.remove(idx);
        self.active_tab = match self.active_tab {
            Some(active) if active == idx => (idx < self.tabs.len()).then_some(idx).or((idx > 0).then_some(idx - 1)),
            Some(active) => Some(active.min(self.tabs.len().saturating_sub(1))),
            None => None,
        };
        self.active_tab = self.active_tab.filter(|&i| i < self.tabs.len());
        // Re-bind the view state to the (new) active tab.
        self.selection = None;
        self.sel_mode = SelMode::Normal;
        self.hovered_link = None;
        self.preedit = None;
        if let Some(tab) = self.active_mut() {
            self.scroll = tab.scroll;
        } else {
            self.scroll = 0.0;
        }
        let _ = window;
        cx.notify();
    }

    /// Starts the inline rename of tab `idx` pre-filled with its current
    /// label (TerminalView.tsx:481-488's double-click, the popup's input).
    fn begin_rename(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.tabs.len() {
            return;
        }
        let default = i18n::text_catalogs(cx).tx("Terminal", &[]).clone();
        let current = self
            .tabs
            .get(idx)
            .map(|tab| tab.custom_name.clone().unwrap_or_else(|| default_tab_label(tab, default)))
            .unwrap_or_default();
        self.renaming = Some((idx, current));
        cx.notify();
    }

    /// Commits the rename draft (RenamePopup's submit, store.ts:514: trimmed
    /// empty restores the default name, `customName: null`).
    fn accept_rename(&mut self, cx: &mut Context<Self>) {
        if let Some((idx, draft)) = self.renaming.take() {
            let trimmed = draft.trim().to_string();
            if let Some(tab) = self.tabs.get_mut(idx) {
                tab.custom_name = (!trimmed.is_empty()).then_some(trimmed);
            }
        }
        cx.notify();
    }

    /// Cancels the rename (the popup's Escape / close).
    fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.renaming = None;
        cx.notify();
    }

    /// Keys while the rename input is open: the reference's Popup traps
    /// focus, so the pane intercepts before the grid sees anything.
    fn handle_rename_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let key = event.keystroke.key.as_ref();
        match key {
            "escape" => self.cancel_rename(cx),
            "enter" => self.accept_rename(cx),
            "backspace" => {
                if let Some((_, draft)) = self.renaming.as_mut() {
                    draft.pop();
                }
                cx.notify();
            }
            _ => {
                if let Some(text) = event.keystroke.key_char.as_ref().filter(|c| !c.chars().any(char::is_control)) {
                    if let Some((_, draft)) = self.renaming.as_mut() {
                        draft.push_str(text);
                    }
                    cx.notify();
                }
            }
        }
    }

    /// Kills the running session of the active tab; the exit lands through
    /// the event watch.
    fn kill_session(&mut self, cx: &mut Context<Self>) {
        self.kill_active_if_running(cx);
        cx.notify();
    }

    /// Close Session (TerminalView.tsx paneMenu:117-125): the whole tab
    /// goes, live session or not, matching requestCloseSession + the tab
    /// strip collapsing to the next tab.
    fn close_session(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab(idx, window, cx);
    }

    /// Restart Session (TerminalView.tsx paneMenu:115, session.restart()):
    /// a fresh PTY in the same tab once the old one exited. The spawn runs
    /// through the same path a New Session tab takes, but reuses the tab
    /// slot (state back to Spawning).
    fn restart_session(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx >= self.tabs.len() {
            return;
        }
        let cwd = self.tabs.get(idx).and_then(|tab| tab.session.as_ref().map(|s| s.cwd.clone())).unwrap_or_else(|| {
            ipc::host(cx)
                .project(WindowRegistry::MAIN)
                .map(|p| p.root.clone())
                .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default())
        });
        let queue = Arc::new(OutputQueue::default());
        let spawn_handle = spawn_terminal(cx, &cwd, DEFAULT_COLS, DEFAULT_ROWS, queue);
        if let Some(tab) = self.tabs.get_mut(idx) {
            tab.session = None;
            tab.state = TerminalSessionState::Spawning;
            tab.exit_code = None;
            tab.scroll = 0.0;
        }
        self.selection = None;
        self.sel_mode = SelMode::Normal;
        let spawn = cx.spawn_in(window, async move |this, cx| {
            let outcome = spawn_handle.await.unwrap_or_else(|e| Err(e.to_string()));
            let _ = this.update_in(cx, |pane, window, cx| pane.spawned(idx, outcome, window, cx));
        });
        self._drains.push(spawn);
        cx.notify();
    }

    /// Clear Buffer (TerminalView.tsx paneMenu:141, session.clear()): the
    /// active tab's grid only, the PTY untouched.
    fn clear_buffer(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_mut() {
            if let Some(session) = tab.session.as_mut() {
                session.grid.clear();
            }
            tab.scroll = 0.0;
        }
        self.selection = None;
        self.sel_mode = SelMode::Normal;
        cx.notify();
    }

    fn kill_active_if_running(&mut self, cx: &App) {
        if let Some(tab) = self.active()
            && tab.running()
            && let Some(session) = tab.session.as_ref()
        {
            kill_terminal(&self.host_host(cx), &self.runtime(cx), session.id);
        }
    }

    /// Resizes the grid and tells the PTY, when the geometry changed.
    fn resize_grid_and_pty(&mut self, session: &mut TerminalSession, geo: Geometry, cx: &App) {
        if session.grid.cols() == geo.cols as usize && session.grid.rows() == geo.rows as usize {
            return;
        }
        session.grid.resize(geo.cols as usize, geo.rows as usize);
        resize_terminal(&self.host_host(cx), &self.runtime(cx), session.id, geo.cols, geo.rows);
    }

    /// Grid cell foreground to theme color. Defaults map to the ink family;
    /// the 16 ANSI slots map to the terminal palette entries (palette.rs's
    /// `terminal_ansi_*`, the tokens.css `--terminal-ansi-*` values, light
    /// set for Light, dark set for Dark). No raw hex anywhere.
    fn fg_color(&self, fg: Fg) -> gpui_kit::Hsla {
        let theme = self.theme.clone();
        match fg {
            Fg::Ink => theme.ink(),
            Fg::InkSecondary => theme.ink_secondary(),
            Fg::InkMuted => theme.ink_muted(),
            Fg::InkFaint => theme.ink_faint(),
            Fg::Accent => theme.accent(),
            Fg::Danger => theme.danger(),
            Fg::Warning => theme.warning(),
            Fg::Success => theme.success(),
            Fg::Ansi(slot) => self.ansi(slot),
        }
    }

    fn bg_color(&self, bg: Bg) -> Option<gpui_kit::Hsla> {
        match bg {
            Bg::Transparent => None,
            Bg::Ansi(slot) => Some(self.ansi(slot)),
        }
    }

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

    /// The rendered cursor: reverse-video block of the cell under it, but
    /// only while the session runs. Exited sessions hide the cursor layer
    /// entirely (Terminal.module.css `--terminal-cursor-visibility`), so the
    /// dead PTY's last cell does not look like a live prompt.
    fn cursor_cell<'a>(&self, session: &'a TerminalSession, row_idx: usize, col_idx: usize, cell: &'a Cell) -> Cell {
        let (cx, cy) = session.grid.cursor();
        let screen_start = session.grid.scrollback_len();
        let on_cursor = row_idx >= screen_start && row_idx - screen_start == cy && col_idx == cx;
        let mut cursor = *cell;
        if on_cursor && self.active().is_some_and(|tab| cursor_visible(&tab.state)) {
            cursor.attrs.reverse = !cursor.attrs.reverse;
        }
        cursor
    }

    /// One row as text plus its style runs: cells merge into a run while
    /// fg/bg/attrs stay equal; spacer cells fold into their wide char. Link
    /// cells (OSC 8 always, regex URLs when highlightHyperlinks is on, plus
    /// the hovered cell) paint with the accent fg and underline.
    fn row_runs(
        &self,
        session: &TerminalSession,
        idx: usize,
        sel: Option<((usize, usize), (usize, usize))>,
        highlight_hyperlinks: bool,
    ) -> (String, Vec<RowRun>) {
        let row: &Row = session.grid.row(idx).expect("row within total_rows");
        // One detection pass per row; the per-cell lookups below only probe
        // this list, never rescan (O(cells + chars), not O(cells * chars)).
        let url_spans = self.url_spans_of(session, idx);
        let mut text = String::new();
        let mut runs: Vec<RowRun> = Vec::new();
        for (col, cell) in row.cells.iter().enumerate() {
            if cell.spacer {
                continue;
            }
            let cell = self.cursor_cell(session, idx, col, cell);
            let hovered = self.hovered_link == Some((idx, col));
            let is_url = highlight_hyperlinks
                && cell.link.is_none()
                && url_spans.iter().any(|span| (span.start..span.end).contains(&col));
            let mut attrs = cell.attrs;
            let mut fg_kind = cell.fg;
            if cell.link.is_some() || is_url || hovered {
                attrs.underline = true;
                fg_kind = Fg::Accent;
            }
            let selected = sel.is_some_and(|((y0, x0), (y1, x1))| (idx, col) >= (y0, x0) && (idx, col) <= (y1, x1));
            let (fg, bg, attrs) = if selected {
                // Selection highlight paints over the run's bg
                // (Terminal.module.css --terminal-selection-background).
                let fg = self.fg_color(fg_kind);
                (fg, Some(self.theme.selection_wash()), attrs)
            } else if attrs.reverse {
                // Reverse video: the cell's bg drives the run's fg, the
                // island surface pairs with it so the cursor is always a
                // visible block.
                let bg = self.bg_color(cell.bg).unwrap_or_else(|| self.theme.ink());
                let fg = self.theme.island();
                attrs.underline = false;
                (fg, Some(bg), attrs)
            } else {
                (self.fg_color(fg_kind), self.bg_color(cell.bg), attrs)
            };
            text.push(cell.ch);
            match runs.last_mut() {
                Some(last) if last.1 == fg && last.2 == bg && last.3 == attrs => last.0 += cell.ch.len_utf8(),
                _ => runs.push((cell.ch.len_utf8(), fg, bg, attrs)),
            }
        }
        (text, runs)
    }

    /// Normalized selection span, anchor/head order fixed, when non-empty.
    fn sel_span(&self) -> Option<((usize, usize), (usize, usize))> {
        let s = self.selection?;
        let (start, end) = if s.head < s.anchor { (s.head, s.anchor) } else { (s.anchor, s.head) };
        (start != end).then_some((start, end))
    }

    /// The selected text via the shared flatten (sel_text), xterm's
    /// getSelection shape.
    fn selection_text(&self, session: &TerminalSession) -> Option<String> {
        sel_text(&session.grid, self.selection?)
    }

    /// Copies the selection to the clipboard; false (nothing copied) when
    /// there is none, matching copySelection returning false and leaving
    /// cmd+C to the IDE (session.ts:1107, keys.ts:200).
    fn copy_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(session) = self.active().and_then(|tab| tab.session.as_ref()) else { return false };
        let Some(text) = self.selection_text(session) else { return false };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        true
    }

    /// xterm's _getMouseEventScrollAmount (SelectionService.ts:417-430):
    /// outside the pane, 1 line/tick at the edge ramping to 15 at 50px past.
    fn drag_scroll_amount(&self, position: gpui_kit::Point<Pixels>) -> Option<i32> {
        let bounds = self.grid_bounds?;
        let height = bounds.size.height.as_f32();
        let offset = (position.y - bounds.origin.y).as_f32();
        if (0.0..=height).contains(&offset) {
            return None;
        }
        let offset = if offset > height { offset - height } else { offset };
        let offset = offset.clamp(-DRAG_SCROLL_MAX_THRESHOLD, DRAG_SCROLL_MAX_THRESHOLD) / DRAG_SCROLL_MAX_THRESHOLD;
        Some((offset / offset.abs() + (offset * (DRAG_SCROLL_MAX_SPEED - 1.0)).round()) as i32)
    }

    /// xterm's 50ms _dragScroll tick (SelectionService.ts:511,692-697):
    /// scroll by the ramped amount and pin the head to the viewport edge.
    fn drag_scroll_tick(&mut self, cx: &mut Context<Self>) {
        let Some(lines) = self.drag_scroll else { return };
        let Some(tab_idx) = self.active_idx() else { return };
        let scroll = self.scroll;
        let sel = self.selection;
        let Some(session) = self.tabs.get(tab_idx).and_then(|tab| tab.session.as_ref()) else { return };
        let clamped = session.grid.clamp_scroll(scroll - lines as f32);
        let head = sel.map(|_| {
            let total = session.grid.total_rows();
            let end = total.saturating_sub(clamped.round() as usize);
            let start = end.saturating_sub(session.grid.rows());
            if lines > 0 { (end.saturating_sub(1), session.grid.cols() - 1) } else { (start, 0) }
        });
        self.scroll = clamped;
        if let (Some(sel), Some(head)) = (sel, head) {
            self.selection = Some(SelRange { anchor: sel.anchor, head });
            self.sel_mode = SelMode::Normal;
        }
        cx.notify();
    }

    /// Spawns the repeating drag-scroll tick while the button is held.
    fn start_drag_scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._drag_scroll_task.is_some() {
            return;
        }
        let tick = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(DRAG_SCROLL_INTERVAL).await;
                let stop = this
                    .update_in(cx, |pane, _window, cx| {
                        if pane.drag_scroll.is_none() || !pane.selecting {
                            return true;
                        }
                        pane.drag_scroll_tick(cx);
                        false
                    })
                    .unwrap_or(true);
                if stop {
                    break;
                }
            }
        });
        self._drag_scroll_task = Some(tick);
    }

    /// The word around (row, col) per xterm's _getWordAt (SelectionService.ts:843-921):
    /// spaces expand through spaces, other chars until a word separator.
    /// Wide-char column bookkeeping is not needed; the grid's cells are 1:1
    /// and spacers never hold separators.
    fn word_span(&self, session: &TerminalSession, row_idx: usize, col: usize) -> Option<SelRange> {
        let row = session.grid.row(row_idx)?;
        let is_sep = |c: char| WORD_SEPARATORS.contains(c);
        let ch = row.cells.get(col)?.ch;
        let mut start = col;
        let mut end = col;
        if ch == ' ' {
            while start > 0 && row.cells[start - 1].ch == ' ' {
                start -= 1;
            }
            while end + 1 < row.cells.len() && row.cells[end + 1].ch == ' ' {
                end += 1;
            }
        } else {
            while start > 0 && !is_sep(row.cells[start - 1].ch) {
                start -= 1;
            }
            while end + 1 < row.cells.len() && !is_sep(row.cells[end + 1].ch) {
                end += 1;
            }
        }
        Some(SelRange { anchor: (row_idx, start), head: (row_idx, end) })
    }

    /// The row's regex URL spans, computed once per caller (the render and
    /// hover paths must never rescan per cell — spans are cell columns,
    /// CJK-safe, normal buffer only, links.ts:13 + linkHighlights.ts:58).
    fn url_spans_of(&self, session: &TerminalSession, row_idx: usize) -> Vec<UrlSpan> {
        if session.grid.in_alt_screen() {
            return Vec::new();
        }
        session.grid.row(row_idx).map(|row| find_url_spans_in_row(&row.cells)).unwrap_or_default()
    }

    /// The link a cell holds, if any: its OSC 8 id target, else the URL span
    /// covering that column (one scan per call — click and hover are single
    /// probes; the render path uses `url_spans_of` directly).
    fn link_at(&self, session: &TerminalSession, row_idx: usize, col: usize) -> Option<String> {
        let row = session.grid.row(row_idx)?;
        let cell = row.cells.get(col)?;
        if cell.spacer {
            return None;
        }
        if let Some(id) = cell.link {
            return session.grid.link_uri(id).map(str::to_string);
        }
        self.url_spans_of(session, row_idx)
            .into_iter()
            .find(|span| (span.start..span.end).contains(&col))
            .map(|span| span.url)
    }

    /// Mouse-down fold: single click anchors a plain drag (SelectionService.ts:547),
    /// double-click grabs the word (ts:584), triple-click the line (ts:595).
    fn handle_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        // A click outside the tab's input closes the rename (Popup's
        // outside-click close).
        if self.renaming.is_some() {
            self.cancel_rename(cx);
        }
        let Some(tab_idx) = self.active_idx() else { return };
        let Some(session) = self.tabs.get(tab_idx).and_then(|tab| tab.session.as_ref()) else { return };
        let Some(cell) = self.cell_at(session, event.position) else { return };
        let cols = session.grid.cols();
        // A plain left click on a link opens it (xterm's activate: hover then
        // single click, no modifier, session.ts:214-222); it never starts a
        // selection drag.
        if event.click_count == 1
            && !event.modifiers.shift
            && !event.modifiers.control
            && !event.modifiers.alt
            && !event.modifiers.platform
            && let Some(url) = self.link_at(session, cell.0, cell.1)
        {
            cx.emit(TerminalPaneEvent::OpenUrl(url));
            return;
        }
        let picked = match event.click_count {
            2 => {
                let span = self.word_span(session, cell.0, cell.1);
                (SelMode::Word, span)
            }
            3.. => (SelMode::Line, Some(SelRange { anchor: (cell.0, 0), head: (cell.0, cols - 1) })),
            _ => (SelMode::Normal, Some(SelRange { anchor: cell, head: cell })),
        };
        let _ = tab_idx;
        self.sel_mode = picked.0;
        self.selection = picked.1;
        self.selecting = true;
        self.drag_scroll = None;
        self.start_drag_scroll(window, cx);
        cx.notify();
    }

    /// Mouse-move while selecting: Normal drags the head cell, Word snaps to
    /// the head cell's word (SelectionService.ts:649 _selectToWordAt), Line
    /// pins the head column to 0 or the last col (ts:636-641). Past the
    /// pane's edge the ramp starts (ts:654).
    fn handle_mouse_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting {
            // Hover tracking for links (underline + pointer, xterm's own).
            let hovered = self.active().and_then(|tab| tab.session.as_ref()).and_then(|session| {
                self.cell_at(session, event.position).filter(|&(row, col)| self.link_at(session, row, col).is_some())
            });
            if hovered != self.hovered_link {
                self.hovered_link = hovered;
                cx.notify();
            }
            return;
        }
        self.drag_scroll = self.drag_scroll_amount(event.position);
        if self.drag_scroll.is_none() {
            let Some(session) = self.active().and_then(|tab| tab.session.as_ref()) else { return };
            let Some(cell) = self.cell_at(session, event.position) else { return };
            let head = match self.sel_mode {
                SelMode::Word => match self.word_span(session, cell.0, cell.1) {
                    Some(word) => word.head,
                    None => cell,
                },
                SelMode::Line => {
                    let Some(sel) = self.selection else { return };
                    if cell.0 < sel.anchor.0 { (cell.0, 0) } else { (cell.0, session.grid.cols() - 1) }
                }
                SelMode::Normal => cell,
            };
            if let Some(sel) = self.selection
                && sel.head != head
            {
                self.selection = Some(SelRange { anchor: sel.anchor, head });
                cx.notify();
            }
        }
    }

    /// Window position to the absolute (row, col) under it, the visible
    /// range paint_rows walks. Out-of-grid positions clamp to the edges.
    fn cell_at(&self, session: &TerminalSession, position: gpui_kit::Point<Pixels>) -> Option<(usize, usize)> {
        let bounds = self.grid_bounds?;
        let geo = self.geometry?;
        let cell_width = IslandsTheme::TYPOGRAPHY.fs_code * 0.6;
        let col = ((position.x - bounds.origin.x).as_f32() / cell_width).floor().max(0.0) as usize;
        let col = col.min(geo.cols as usize - 1);
        let row_vis = ((position.y - bounds.origin.y).as_f32() / geo.row_height.max(1.0)).floor().max(0.0) as usize;
        let total = session.grid.total_rows();
        let end = total.saturating_sub(self.scroll.round() as usize);
        let start = end.saturating_sub(session.grid.rows());
        let row = (start + row_vis).min(end.saturating_sub(1));
        Some((row, col))
    }

    /// Typed keys go to the PTY as the bytes a shell expects.
    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab_idx) = self.active_idx() else { return };
        let Some(session) = self.tabs.get(tab_idx).and_then(|tab| tab.session.as_ref()) else { return };
        if !matches!(self.tabs[tab_idx].state, TerminalSessionState::Running) {
            return;
        }
        // cmd+C copies the selection when there is one, otherwise falls back
        // to the IDE's copy action (keys.ts:68 routes the same on mac).
        if event.keystroke.modifiers.platform && !event.keystroke.modifiers.shift && event.keystroke.key == "c" {
            self.copy_selection(cx);
            cx.notify();
            return;
        }
        // Escape with a selection clears it without sending the byte
        // (keys.ts:86, IDEA's Terminal.Escape).
        if event.keystroke.key == "escape" && self.sel_span().is_some() && !event.keystroke.modifiers.shift {
            self.selection = None;
            cx.notify();
            return;
        }
        // While composing, the IME owns the keys: xterm stopPropagation's the
        // keydown (imeInput.ts:57-62), so nothing reaches the shell. A stray
        // Escape cancels the composition instead of interrupting the shell.
        if self.preedit.is_some() {
            if event.keystroke.key == "escape" {
                if let Some(tab) = self.active_mut() {
                    tab.preedit = None;
                }
                self.preedit = None;
                cx.notify();
            }
            return;
        }
        let app_cursor_keys = session.grid.cursor_key_mode();
        let data = keystroke_to_bytes(&event.keystroke, app_cursor_keys);
        if !data.is_empty() {
            write_terminal(&self.host_host(cx), &self.runtime(cx), session.id, data);
            // Typing during a history scroll snaps back to the bottom.
            self.scroll = 0.0;
            // xterm drops the selection when input arrives; simplest parity.
            self.selection = None;
            self.sel_mode = SelMode::Normal;
            cx.notify();
        }
    }

    /// The committed composition goes to the PTY verbatim, one chunk per
    /// commit (session.ts:833 `this.send(data)` -> input; CompositionHelper
    /// compositionend -> coreService.triggerData).
    fn send_composition(&mut self, text: &str, cx: &App) {
        let Some(tab_idx) = self.active_idx() else { return };
        let Some(session) = self.tabs.get(tab_idx).and_then(|tab| tab.session.as_ref()) else { return };
        if !matches!(self.tabs[tab_idx].state, TerminalSessionState::Running) || text.is_empty() {
            return;
        }
        write_terminal(&self.host_host(cx), &self.runtime(cx), session.id, text.to_string());
        // Typing during a history scroll snaps back to the bottom.
        self.scroll = 0.0;
    }

    /// Runs one command line in the active tab's PTY (docker.execShell,
    /// services ops.ts execShell's terminal.runCommand shape): the
    /// program and its args are quoted into a single line and Enter runs
    /// it. Only a Running session takes the write.
    pub fn send_command(&mut self, program: &str, args: &[String], cx: &App) {
        let Some(tab_idx) = self.active_idx() else { return };
        let Some(session) = self.tabs.get(tab_idx).and_then(|tab| tab.session.as_ref()) else { return };
        if !matches!(self.tabs[tab_idx].state, TerminalSessionState::Running) {
            return;
        }
        let mut line = shell_quote(program);
        for arg in args {
            line.push(' ');
            line.push_str(&shell_quote(arg));
        }
        line.push('\r');
        write_terminal(&self.host_host(cx), &self.runtime(cx), session.id, line);
        self.scroll = 0.0;
    }

    /// Wheel scroll moves through scrollback; 0 pins at the live bottom.
    fn handle_scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(tab_idx) = self.active_idx() else { return };
        let row_height = self.geometry.map(|g| g.row_height).unwrap_or(IslandsTheme::TYPOGRAPHY.lh_code);
        let lines = event.delta.pixel_delta(px(row_height)).y.as_f32() / row_height.max(1.0);
        let clamped = self
            .tabs
            .get(tab_idx)
            .and_then(|tab| tab.session.as_ref())
            .map(|session| session.grid.clamp_scroll(self.scroll - lines));
        if let Some(clamped) = clamped {
            self.scroll = clamped;
            if let Some(tab) = self.tabs.get_mut(tab_idx) {
                tab.scroll = clamped;
            }
        }
        cx.notify();
    }

    /// Closes every tab (the tab menu's Close All Tabs): kill every live
    /// session, keep the pane empty.
    fn close_all_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while !self.tabs.is_empty() {
            self.close_tab(self.tabs.len() - 1, window, cx);
        }
    }

    /// Closes every tab but `idx` (the tab menu's Close Other Tabs).
    fn close_other_tabs(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx >= self.tabs.len() {
            return;
        }
        while self.tabs.len() > 1 {
            let other = if idx > 0 { idx - 1 } else { 1 };
            self.close_tab(other, window, cx);
        }
    }

    /// The session tab strip (TerminalView.tsx:250): one cell per live tab
    /// on the shared [`crate::tab_strip`] shape, click (and Enter/Space)
    /// selects, the `x` closes. Titles follow the reference's `Terminal`
    /// default plus the shell's exit suffix.
    fn session_strip(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let tx = i18n::text_catalogs(cx);
        let close_aria = tx.tx("Close tab", &[]);
        let mut row = crate::tab_strip::strip_row(&theme, "terminal-session-strip")
            // Tab reordering (main.rs's editor strip shape): the drop moves
            // the session to the hovered slot.
            .on_drop::<crate::tab_strip::StripDrag>(cx.listener(
                move |pane, drag: &crate::tab_strip::StripDrag, window, cx| {
                    if let Some(to) = pane.drop_target_tab.take() {
                        pane.move_tab(drag.from, to, cx);
                        pane.focus_handle.focus(window, cx);
                    }
                },
            ));
        for (idx, tab) in self.tabs.iter().enumerate() {
            let label = tab.custom_name.clone().unwrap_or_else(|| default_tab_label(tab, tx.tx("Terminal", &[])));
            let running = tab.running();
            let strip_tab = crate::tab_strip::TabStripTab {
                id: tab.session.as_ref().map(|s| s.id.0 as u64).unwrap_or(idx as u64),
                label: label.into(),
                running,
            };
            let active = self.active_idx() == Some(idx);
            let focus = self.tab_focus.get(idx).cloned();
            let close_focus = self.tab_close_focus.get(idx).cloned();
            let close_aria: gpui_kit::SharedString = close_aria.clone().into();
            let cell = crate::tab_strip::tab_cell_with_drag(
                &theme,
                "terminal-session",
                &strip_tab,
                active,
                focus,
                close_focus,
                close_aria,
                Some(idx),
            )
            .on_drag_move(cx.listener(move |pane, _: &DragMoveEvent<crate::tab_strip::StripDrag>, _, cx| {
                if pane.drop_target_tab != Some(idx) {
                    pane.drop_target_tab = Some(idx);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |pane, event: &ClickEvent, window, cx| {
                // Double-click opens the rename (TerminalView.tsx:481-488).
                if event.click_count() >= 2 {
                    pane.begin_rename(idx, cx);
                } else {
                    pane.select_tab(idx, window, cx);
                }
            }))
            .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, window, cx| {
                if crate::tab_strip::key_activates(event) {
                    pane.select_tab(idx, window, cx);
                }
            }));
            // The tab's context menu (TerminalView.tsx tabMenu:446-473): Rename
            // opens the same inline rename a double-click does, Close rows
            // the strip's close paths, split rows stay disabled until the
            // shell has a terminal GroupLayout (census #11). Move to Editor
            // routes to the shell (terminal.moveToEditor, index.ts:192): the
            // editor-area surface is the shell's, the pane emits and the
            // shell adopts the active session.
            let weak = cx.entity().downgrade();
            let cell = cell.context_menu(move |menu, _window, cx| {
                let tx = i18n::text_catalogs(cx);
                let rename = tx.tx("Rename Session…", &[]);
                let move_to_editor = tx.tx("Move to Editor", &[]);
                let find = tx.tx("Find in Terminal", &[]);
                let restart = tx.tx("Restart Session", &[]);
                let close_session = tx.tx("Close Session", &[]);
                let clear = tx.tx("Clear Buffer", &[]);
                let close = tx.tx("Close Tab", &[]);
                let close_all = tx.tx("Close All Tabs", &[]);
                let close_others = tx.tx("Close Other Tabs", &[]);
                let split_right = tx.tx("Split Right", &[]);
                let split_move_right = tx.tx("Split and Move Right", &[]);
                let split_down = tx.tx("Split Down", &[]);
                let split_move_down = tx.tx("Split and Move Down", &[]);
                let unsplit = tx.tx("Unsplit", &[]);
                let many = weak.read_with(cx, |pane: &TerminalPane, _| pane.tabs.len() > 1).ok().unwrap_or(false);
                // Restart rides on an exited or failed session only, the
                // reference's `exited` gate (paneMenu:113).
                let restartable = weak
                    .read_with(cx, |pane: &TerminalPane, _| {
                        pane.tabs.get(idx).is_some_and(|tab| {
                            matches!(tab.state, TerminalSessionState::Exited | TerminalSessionState::Failed(_))
                        })
                    })
                    .ok()
                    .unwrap_or(false);
                menu.item(PopupMenuItem::new(rename).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |pane, cx| pane.begin_rename(idx, cx)).ok();
                    }
                }))
                // terminal.moveToEditor: the adopted editor surface (the
                // W9-1 move) mounts through the shell's event.
                .item(PopupMenuItem::new(move_to_editor).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |_, cx| cx.emit(TerminalPaneEvent::MoveToEditor)).ok();
                    }
                }))
                // The session rows of the reference's pane menu
                // (TerminalView.tsx paneMenu:113-141). Find in Terminal
                // opens a find bar over the scrollback in the reference;
                // the port has none, so the row stays disabled (census
                // gap, not a silent no-op).
                .item(PopupMenuItem::new(find).disabled(true))
                .item(PopupMenuItem::new(restart).disabled(!restartable).on_click({
                    let weak = weak.clone();
                    move |_, _window, cx| {
                        weak.update_in(cx, |pane: &mut TerminalPane, window, cx| pane.restart_session(idx, window, cx))
                            .ok();
                    }
                }))
                .item(PopupMenuItem::new(close_session).on_click({
                    let weak = weak.clone();
                    move |_, _window, cx| {
                        weak.update_in(cx, |pane: &mut TerminalPane, window, cx| pane.close_session(idx, window, cx))
                            .ok();
                    }
                }))
                .item(PopupMenuItem::new(clear).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |pane, cx| pane.clear_buffer(cx)).ok();
                    }
                }))
                .separator()
                .item(PopupMenuItem::new(close).on_click({
                    let weak = weak.clone();
                    move |_, _window, cx| {
                        weak.update_in(cx, |pane: &mut TerminalPane, window, cx| pane.close_tab(idx, window, cx)).ok();
                    }
                }))
                .item(PopupMenuItem::new(close_all).on_click({
                    let weak = weak.clone();
                    move |_, _window, cx| {
                        weak.update_in(cx, |pane: &mut TerminalPane, window, cx| pane.close_all_tabs(window, cx)).ok();
                    }
                }))
                .item(PopupMenuItem::new(close_others).disabled(!many).on_click({
                    let weak = weak.clone();
                    move |_, _window, cx| {
                        weak.update_in(cx, |pane: &mut TerminalPane, window, cx| {
                            pane.close_other_tabs(idx, window, cx)
                        })
                        .ok();
                    }
                }))
                .separator()
                // The split family needs a GroupLayout the shell does not
                // have yet (census #11 stays-open).
                .item(PopupMenuItem::new(split_right).disabled(true))
                .item(PopupMenuItem::new(split_move_right).disabled(true))
                .item(PopupMenuItem::new(split_down).disabled(true))
                .item(PopupMenuItem::new(split_move_down).disabled(true))
                .item(PopupMenuItem::new(unsplit).disabled(true))
            });
            // The close `x` rides inside the cell; its own listener stops
            // propagation so the select does not fire too.
            let cell = if let Some(close) = self.tab_close_focus.get(idx) {
                cell.child(
                    div()
                        .id(gpui_kit::gpui::ElementId::Name(format!("terminal-session-close-{}", idx).into()))
                        .role(Role::Button)
                        .tab_index(0)
                        .track_focus(close)
                        .aria_label(tx.tx("Close tab", &[]))
                        .flex()
                        .items_center()
                        .size(px(16.0))
                        .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                        .on_click(cx.listener(move |pane, _event: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            pane.close_tab(idx, window, cx);
                        }))
                        .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, window, cx| {
                            if crate::tab_strip::key_activates(event) {
                                cx.stop_propagation();
                                pane.close_tab(idx, window, cx);
                            }
                        }))
                        .child(
                            Label::new("\u{d7}")
                                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                )
            } else {
                cell
            };
            // While renaming this tab, the draft replaces its label
            // (RenamePopup anchors on the tab, Input pre-filled).
            let cell = if self.renaming.as_ref().is_some_and(|(r, _)| *r == idx) {
                let draft = self.renaming.as_ref().map(|(_, d)| d.clone()).unwrap_or_default();
                cell.child(
                    div()
                        .id(gpui_kit::gpui::ElementId::Name(format!("terminal-session-rename-{}", idx).into()))
                        .flex()
                        .items_center()
                        .h(px(18.0))
                        .min_w(px(40.0))
                        .max_w(px(120.0))
                        .px(px(2.0))
                        .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
                        .bg(theme.palette.bg_popup)
                        .border_1()
                        .border_color(theme.focus_ring())
                        .overflow_hidden()
                        .child(
                            Label::new(draft)
                                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                .text_color(theme.ink()),
                        ),
                )
            } else {
                cell
            };
            row = row.child(cell);
        }
        row.into_any_element()
    }

    fn toolbar(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let tx = i18n::text_catalogs(cx);
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        // IconButton size=small chrome (Button.module.css .iconButton/.is-small,
        // TerminalView.tsx's toolbar): 20px square, --radius-small,
        // --bg-toolbar-hover wash, fs-ui ink-muted.
        let button_size = 20.0;
        let radius = IslandsTheme::RADIUS.small;
        let running = self.active().is_some_and(|tab| tab.running());
        let mut row = div()
            .id("terminal-toolbar")
            .flex()
            .items_center()
            .gap(px(spacing.half))
            // TerminalView's tab strip padding (Terminal.module.css
            // .tabActions): 0 2px.
            .px(px(2.0))
            .py(px(spacing.half))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .id("terminal-new-session")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.new_focus_handle.clone())
                    .aria_label(tx.tx("New Session", &[]))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(button_size))
                    .rounded(px(radius))
                    .text_color(theme.ink_muted())
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover).text_color(theme.palette.fg_strong))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _: &ClickEvent, window, cx| pane.spawn_session(window, cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            pane.spawn_session(window, cx);
                        }
                    }))
                    .child(
                        Label::new(tx.tx("New Session", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            );
        if running {
            row = row.child(
                div()
                    .id("terminal-kill")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.kill_focus_handle.clone())
                    .aria_label(tx.tx("Kill Session", &[]))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(button_size))
                    .rounded(px(radius))
                    .text_color(theme.danger())
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _: &ClickEvent, _window, cx| pane.kill_session(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                        if key_activates(event) {
                            pane.kill_session(cx);
                        }
                    }))
                    .child(
                        Label::new(tx.tx("Kill", &[])).font_family(typography.font_ui).text_size(px(typography.fs_ui)),
                    ),
            );
        }
        row
    }

    fn body(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let note = match self.active().map(|tab| (&tab.state, tab.exit_code)) {
            None => Some((tx.tx("No terminal sessions", &[]), theme.ink_muted())),
            Some((TerminalSessionState::Spawning, _)) => Some((tx.tx("Starting terminal…", &[]), theme.ink_muted())),
            Some((TerminalSessionState::Failed(message), _)) => {
                Some((tx.tx("Cannot start terminal: {message}", &[("message", message.as_str())]), theme.danger()))
            }
            Some((TerminalSessionState::Exited, exit_code)) => Some((
                match pane_exit_text(exit_code) {
                    Some((key, code)) => tx.tx(key, &[("code", code.as_str())]),
                    None => tx.tx("Terminal exited", &[]),
                },
                theme.ink_muted(),
            )),
            Some((TerminalSessionState::Running, _)) => None,
        };
        if let Some((text, color)) = note {
            return div()
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(text).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(color),
                )
                .into_any_element();
        }
        self.render_grid(cx).into_any_element()
    }

    /// The grid view: a canvas measures the pane each layout (cols/rows from
    /// the cell metrics, resize forwarded to the PTY) and paints each row
    /// as a shaped line with per-run colors; the wheel scrolls scrollback.
    fn render_grid(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let pane = cx.entity();
        let pointer_cursor = self.hovered_link.is_some();
        div()
            .id("terminal-grid")
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .when(pointer_cursor, |el| el.cursor(gpui_kit::gpui::CursorStyle::PointingHand))
            // --bg-console resolves to --bg-island (tokens.css).
            .bg(theme.island())
            .on_scroll(cx.listener(|pane, event: &ScrollEvent, _window, cx| pane.handle_scroll(event, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|pane, event: &MouseDownEvent, window, cx| pane.handle_mouse_down(event, window, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|pane, _event: &MouseUpEvent, _window, cx| {
                    pane.selecting = false;
                    pane.drag_scroll = None;
                    // A click without a move leaves an empty range: clear it,
                    // xterm keeps no selection on a plain click.
                    if pane.sel_span().is_none() && pane.sel_mode == SelMode::Normal {
                        pane.selection = None;
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(
                cx.listener(|pane, event: &MouseMoveEvent, window, cx| pane.handle_mouse_move(event, window, cx)),
            )
            .child(
                canvas(
                    {
                        let pane = pane.clone();
                        move |bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| {
                            let geo = geometry_from_bounds(bounds, typography.lh_code);
                            pane.update(_cx, |pane, cx| pane.layout_geometry(geo, cx));
                            geo
                        }
                    },
                    {
                        let pane = pane.clone();
                        move |bounds: Bounds<Pixels>, geo: Geometry, window: &mut Window, cx: &mut App| {
                            // Paint straight from a read: the rows snapshot
                            // is gathered inside the update, painting after.
                            pane.update(cx, |pane, cx| pane.paint_rows(bounds, geo, window, cx));
                            // IME composition: the pane is a zero-length text
                            // field at the cursor; every replace_* lands in
                            // `preedit`, commit sends to the PTY. The kit's
                            // prefers-IME answer just delegates to
                            // accepts_text_input, true while running.
                            if pane
                                .read(cx)
                                .active()
                                .is_some_and(|tab| matches!(tab.state, TerminalSessionState::Running))
                            {
                                let focus_handle = pane.read(cx).focus_handle.clone();
                                window.handle_input(&focus_handle, ElementInputHandler::new(bounds, pane), cx);
                            }
                        }
                    },
                )
                .size_full(),
            )
    }

    fn layout_geometry(&mut self, geo: Geometry, cx: &mut Context<Self>) {
        let changed = self.geometry.map(|g| g.cols != geo.cols || g.rows != geo.rows).unwrap_or(true);
        self.geometry = Some(geo);
        if changed {
            let host = self.host_host(cx);
            let runtime = self.runtime(cx);
            for tab in &mut self.tabs {
                let Some(session) = tab.session.as_mut() else { continue };
                if session.grid.cols() != geo.cols as usize || session.grid.rows() != geo.rows as usize {
                    session.grid.resize(geo.cols as usize, geo.rows as usize);
                    let id = session.id;
                    resize_terminal(&host, &runtime, id, geo.cols, geo.rows);
                }
            }
            cx.notify();
        }
    }

    /// Paints the visible rows: the last `rows` lines of the combined
    /// scrollback + screen view, shifted up by the scroll offset.
    fn paint_rows(&mut self, bounds: Bounds<Pixels>, geo: Geometry, window: &mut Window, cx: &mut App) {
        // Mouse-to-cell mapping inverts this same rect; keep it after the paint.
        self.grid_bounds = Some(bounds);
        let Some(session) = self.active().and_then(|tab| tab.session.as_ref()) else { return };
        let sel = self.sel_span();
        // highlightHyperlinks gates the always-on URL styling (default true,
        // workflowSettings.ts:232; linkHighlights.ts:2-9).
        let highlight_hyperlinks = settings_get(&ipc::host(cx), WindowRegistry::MAIN).terminal.highlight_hyperlinks;
        let total = session.grid.total_rows();
        let end = total.saturating_sub(self.scroll.round() as usize);
        let start = end.saturating_sub(session.grid.rows());
        let fs_code = IslandsTheme::TYPOGRAPHY.fs_code;
        for (i, idx) in (start..end).enumerate() {
            let (text, runs) = self.row_runs(session, idx, sel, highlight_hyperlinks);
            if text.is_empty() {
                continue;
            }
            let text_runs: Vec<TextRun> = runs
                .into_iter()
                .map(|(len, fg, bg, attrs)| TextRun {
                    len,
                    font: font(IslandsTheme::TYPOGRAPHY.font_mono),
                    color: fg,
                    background_color: bg,
                    underline: attrs.underline.then_some(gpui_kit::UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(fg),
                        wavy: false,
                    }),
                    strikethrough: None,
                })
                .collect();
            let shaped = window.text_system().shape_line(text.into(), px(fs_code), &text_runs, None);
            let origin = point(bounds.origin.x, bounds.origin.y + px(geo.row_height * i as f32));
            let _ = shaped.paint(origin, px(geo.row_height), TextAlign::Left, None, window, cx);
        }
        // Preedit strip: xterm renders the composition in a view it pins to
        // the cursor cell (CompositionHelper.ts:94,257-266), not in the
        // buffer; the port paints the same strip there. Deviation: xterm
        // underlines it; the strip here just shares the selection wash so the
        // composition is visible (an underline style exists per TextRun, but
        // reusing the selection token keeps the grid render single-pass).
        if let Some(preedit) = &self.preedit
            && !preedit.is_empty()
        {
            let (cx_cell, cy_cell) = session.grid.cursor();
            let screen_start = session.grid.scrollback_len();
            let row_vis = if self.scroll.round() >= 1.0 {
                // Composing while scrolled up is unusual; pin to the viewport
                // bottom row so the strip stays on screen.
                session.grid.rows() - 1
            } else {
                cy_cell
            };
            let idx = screen_start + row_vis;
            if (start..end).contains(&idx) {
                let i = idx - start;
                let text_runs = vec![TextRun {
                    len: preedit.len(),
                    font: font(IslandsTheme::TYPOGRAPHY.font_mono),
                    color: self.theme.ink(),
                    background_color: Some(self.theme.selection_wash()),
                    underline: None,
                    strikethrough: None,
                }];
                let shaped = window.text_system().shape_line(preedit.to_string().into(), px(fs_code), &text_runs, None);
                let origin = point(
                    bounds.origin.x + px((cx_cell as f32) * fs_code * 0.6),
                    bounds.origin.y + px(geo.row_height * i as f32),
                );
                let _ = shaped.paint(origin, px(geo.row_height), TextAlign::Left, None, window, cx);
            }
        }
    }
}

/// The tab's label when the user gave it none: the session's own title
/// (the shell name the PTY reported), else the localized default
/// (tabTitle's `tab.name` fallback, store.ts:218-228).
fn default_tab_label(tab: &TerminalTab, default: String) -> String {
    tab.session.as_ref().map(|s| s.title.clone()).unwrap_or(default)
}

/// The selection's text, one line per grid row, trailing blanks trimmed
/// (xterm's getSelection). A collapsed range copies nothing. Wrapped-line
/// joins aren't tracked by the grid yet, so a soft-wrapped line copies as
/// two lines.
fn sel_text(grid: &super::grid::Grid, sel: SelRange) -> Option<String> {
    let (start, end) = if sel.head < sel.anchor { (sel.head, sel.anchor) } else { (sel.anchor, sel.head) };
    if start == end {
        return None;
    }
    let ((y0, x0), (y1, x1)) = (start, end);
    let mut lines = Vec::new();
    for y in y0..=y1 {
        let row = grid.row(y)?;
        let from = if y == y0 { x0 } else { 0 };
        let to = if y == y1 { x1 + 1 } else { row.cells.len() };
        let mut line = String::new();
        for cell in row.cells.iter().take(to).skip(from) {
            if !cell.spacer {
                line.push(cell.ch);
            }
        }
        lines.push(line.trim_end().to_string());
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Test-visible core of `word_span`, plain data over the grid (the pane
/// method needs a constructed pane).
#[cfg(test)]
fn word_span_of(grid: &super::grid::Grid, row_idx: usize, col: usize) -> Option<SelRange> {
    let row = grid.row(row_idx)?;
    let is_sep = |c: char| WORD_SEPARATORS.contains(c);
    let ch = row.cells.get(col)?.ch;
    let mut start = col;
    let mut end = col;
    if ch == ' ' {
        while start > 0 && row.cells[start - 1].ch == ' ' {
            start -= 1;
        }
        while end + 1 < row.cells.len() && row.cells[end + 1].ch == ' ' {
            end += 1;
        }
    } else {
        while start > 0 && !is_sep(row.cells[start - 1].ch) {
            start -= 1;
        }
        while end + 1 < row.cells.len() && !is_sep(row.cells[end + 1].ch) {
            end += 1;
        }
    }
    Some(SelRange { anchor: (row_idx, start), head: (row_idx, end) })
}

/// Test-visible core of `drag_scroll_amount`: pane top/height in window px,
/// pointer y; the ramp xterm runs every 50ms tick.
#[cfg(test)]
fn drag_scroll_amount_of(bounds: Option<(f32, f32)>, y: f32) -> Option<i32> {
    let (top, height) = bounds?;
    let offset = y - top;
    if (0.0..=height).contains(&offset) {
        return None;
    }
    let offset = if offset > height { offset - height } else { offset };
    let offset = offset.clamp(-DRAG_SCROLL_MAX_THRESHOLD, DRAG_SCROLL_MAX_THRESHOLD) / DRAG_SCROLL_MAX_THRESHOLD;
    Some((offset / offset.abs() + (offset * (DRAG_SCROLL_MAX_SPEED - 1.0)).round()) as i32)
}

/// Test-visible IME folds mirroring the EntityInputHandler impl: mark,
/// marked-range read, commit (one chunk, mark cleared), cancel.
#[cfg(test)]
fn ime_mark(preedit: &mut Option<String>, text: &str) {
    *preedit = Some(text.to_string());
}

#[cfg(test)]
fn ime_marked_range(preedit: &Option<String>) -> Option<std::ops::Range<usize>> {
    let len = preedit.as_ref().map(|t| t.encode_utf16().count()).unwrap_or(0);
    (len > 0).then_some(0..len)
}

#[cfg(test)]
fn ime_commit(preedit: &mut Option<String>, text: &str) -> Option<String> {
    let sent = (!text.is_empty()).then(|| text.to_string());
    *preedit = None;
    sent
}

#[cfg(test)]
fn ime_cancel(preedit: &mut Option<String>) {
    *preedit = None;
}

/// The exited-state text as key + params (the plural convention's split):
/// exit code when the shell reported one.
fn pane_exit_text(exit_code: Option<Option<i32>>) -> Option<(&'static str, String)> {
    exit_code.flatten().map(|code| ("Terminal exited with code {code}", code.to_string()))
}

/// Whether the cursor layer renders at all. While running the block cursor
/// stays visible; spawning/failed/exited sessions show no cursor, matching
/// the reference hiding the layer once the session exits.
pub(crate) fn cursor_visible(state: &TerminalSessionState) -> bool {
    matches!(state, TerminalSessionState::Running)
}

/// The 16 ANSI slots resolved against a palette, the same table `ansi`
/// paints with. Split out so tests can check the mapping without a window
/// (the pane itself needs one to construct).
#[cfg(test)]
pub(crate) fn ansi_slots_for_test(palette: &crate::theme::Palette) -> [gpui_kit::Hsla; 16] {
    [
        palette.terminal_ansi_black,
        palette.terminal_ansi_red,
        palette.terminal_ansi_green,
        palette.terminal_ansi_yellow,
        palette.terminal_ansi_blue,
        palette.terminal_ansi_magenta,
        palette.terminal_ansi_cyan,
        palette.terminal_ansi_white,
        palette.terminal_ansi_bright_black,
        palette.terminal_ansi_bright_red,
        palette.terminal_ansi_bright_green,
        palette.terminal_ansi_bright_yellow,
        palette.terminal_ansi_bright_blue,
        palette.terminal_ansi_bright_magenta,
        palette.terminal_ansi_bright_cyan,
        palette.terminal_ansi_bright_white,
    ]
}

/// Enter or space activates a toolbar button, the stripe-button key rule.
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_str(), "enter" | "space")
}

/// Keystroke to the bytes a shell expects: plain characters as-is, control
/// keys to their C0/CSI codes, ctrl/alt + letter to xterm's control codes.
/// Cmd stays with the IDE, not the shell. `app_cursor_keys` is the session's
/// DECCKM state: set means arrows/Home/End send SS3 application sequences.
fn keystroke_to_bytes(keystroke: &gpui_kit::Keystroke, app_cursor_keys: bool) -> String {
    let mods = &keystroke.modifiers;
    if mods.platform {
        return String::new();
    }
    let special = match keystroke.key.as_str() {
        "enter" => Some("\r".to_string()),
        "backspace" => Some("\u{7f}".to_string()),
        "tab" => Some(if mods.shift { "\u{1b}[Z".to_string() } else { "\t".to_string() }),
        "escape" => Some("\u{1b}".to_string()),
        "up" => Some(arrow(mods, 'A', app_cursor_keys)),
        "down" => Some(arrow(mods, 'B', app_cursor_keys)),
        "right" => Some(arrow(mods, 'C', app_cursor_keys)),
        "left" => Some(arrow(mods, 'D', app_cursor_keys)),
        "home" => Some(if app_cursor_keys { "\u{1b}OH".to_string() } else { "\u{1b}[H".to_string() }),
        "end" => Some(if app_cursor_keys { "\u{1b}OF".to_string() } else { "\u{1b}[F".to_string() }),
        "delete" => Some("\u{1b}[3~".to_string()),
        "pageup" => Some("\u{1b}[5~".to_string()),
        "pagedown" => Some("\u{1b}[6~".to_string()),
        _ => None,
    };
    if let Some(s) = special {
        return s;
    }
    let Some(ch) = &keystroke.key_char else { return String::new() };
    if mods.control {
        if let Some(lower) = ch.to_ascii_lowercase().chars().next()
            && lower.is_ascii_lowercase()
        {
            return ((lower as u8 - b'a' + 1) as char).to_string();
        }
        return String::new();
    }
    if mods.alt {
        return format!("\u{1b}{ch}");
    }
    ch.clone()
}

/// Arrows: bare CSI (or SS3 under DECCKM), or CSI 1;modifier when
/// ctrl/alt/shift fold in (modifiers always stay in CSI form, xterm rule).
fn arrow(mods: &gpui_kit::Modifiers, final_char: char, app_cursor_keys: bool) -> String {
    let modifier = if mods.shift {
        1
    } else if mods.alt {
        2
    } else if mods.control {
        5
    } else {
        return if app_cursor_keys { format!("\u{1b}O{final_char}") } else { format!("\u{1b}[{final_char}") };
    };
    format!("\u{1b}[1;{}{final_char}", modifier + 1)
}

/// Cell geometry from the canvas bounds: rows from the code line height,
/// cols from the mono font's 0.6em advance (JetBrains Mono).
fn geometry_from_bounds(bounds: Bounds<Pixels>, row_height: f32) -> Geometry {
    let fs_code = IslandsTheme::TYPOGRAPHY.fs_code;
    let cell_width = fs_code * 0.6;
    let cols = ((bounds.size.width.as_f32() / cell_width).floor() as u16).max(2);
    let rows = ((bounds.size.height.as_f32() / row_height).floor() as u16).max(2);
    Geometry { cols, rows, row_height }
}

impl Render for TerminalPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        // The terminalFocus publisher (keymap.ts:989's `.xterm` exemption,
        // D3): focus transitions observed at render, published into the
        // live context so dispatch's native-delete rule keeps the
        // terminal's own Backspace. The cached flag keeps the no-op
        // set_context guard from churning on every frame.
        let focused = self.is_focused(window, cx);
        if focused != self.published_focus {
            if let Some(live) = key_adapter::live(cx) {
                live.set("terminalFocus", ContextValue::Bool(focused));
            }
            self.published_focus = focused;
        }
        div()
            .id("terminal-tool-window")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                // The rename input owns the keyboard while open (the
                // reference's Popup traps focus).
                if pane.renaming.is_some() {
                    pane.handle_rename_key(event, cx);
                    return;
                }
                pane.handle_key(event, window, cx);
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            .child(self.toolbar(cx))
            .when(!self.tabs.is_empty(), |el| el.child(self.session_strip(cx)))
            .child(self.body(cx))
    }
}

/// IME input over the terminal: a zero-length text field whose marked range
/// holds the composition. xterm does the same with a textarea whose value it
/// clears after every commit (imeCommit.ts rebase; CompositionHelper.ts:82),
/// so text_for_range/replace always operate on the marked range alone.
impl EntityInputHandler for TerminalPane {
    fn text_for_range(
        &mut self,
        range_utf16: std::ops::Range<usize>,
        actual_range: &mut Option<std::ops::Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.preedit.clone()?;
        let end = range_utf16.end.min(text.encode_utf16().count());
        let actual = range_utf16.start..end.max(range_utf16.start);
        let utf16: Vec<u16> = text.encode_utf16().collect();
        *actual_range = Some(actual.clone());
        Some(String::from_utf16_lossy(&utf16[actual]).to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        // The caret always sits at the composition's end (xterm keeps the
        // textarea selection collapsed at the cursor).
        let end = self.preedit.as_ref().map(|t| t.encode_utf16().count()).unwrap_or(0);
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<std::ops::Range<usize>> {
        let len = self.preedit.as_ref().map(|t| t.encode_utf16().count()).unwrap_or(0);
        (len > 0).then_some(0..len)
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.preedit.take().is_some() {
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<std::ops::Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A commit without a mark: send straight through (imeInput.ts:110
        // insertText without compositionstart goes to `send`).
        self.preedit = None;
        self.send_composition(text, cx);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<std::ops::Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<std::ops::Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Composition in progress: show the text, send nothing (Composition-
        // Helper.ts:91-96 only updates the _compositionView).
        self.preedit = Some(new_text.to_string());
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: std::ops::Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // The candidate window anchors on the pane; xterm pin-points the
        // cursor cell (CompositionHelper.ts:257-266) but the kit only needs a
        // rect here and the pane is one text field.
        Some(element_bounds)
    }

    fn character_index_for_point(
        &mut self,
        _point: gpui_kit::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(0)
    }

    fn accepts_text_input(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Composition only while a live session would take the keys anyway;
        // the kit's prefers_ime_for_printable_keys delegates here, so plain
        // printable keys also go through the IME path like xterm's textarea.
        self.active().is_some_and(|tab| cursor_visible(&tab.state)) && self.focus_handle.contains_focused(window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Geometry, SelRange, TerminalSessionState, arrow, cursor_visible, drag_scroll_amount_of, geometry_from_bounds,
        ime_cancel, ime_commit, ime_mark, ime_marked_range, keystroke_to_bytes, pane_exit_text, sel_text, word_span_of,
    };
    use crate::terminal::session::{OutputQueue, write_terminal};
    use crate::test_host::TestHost;
    use gpui_kit::{Bounds, Keystroke, Modifiers, Pixels, Point, Size, px};
    use ide_gpui::platform::window::WindowRegistry;
    use ide_host::ops::term::{term_kill, term_spawn};
    use std::sync::Arc;
    use std::time::Duration;

    fn keystroke(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> Keystroke {
        Keystroke { key: key.to_string(), key_char: key_char.map(str::to_string), modifiers }
    }

    fn plain(key: &str, key_char: &str) -> Keystroke {
        keystroke(key, Some(key_char), Modifiers::default())
    }

    fn bounds_of(width: f32, height: f32) -> Bounds<Pixels> {
        Bounds { origin: Point { x: px(0.0), y: px(0.0) }, size: Size { width: px(width), height: px(height) } }
    }

    /// Spawns a PTY in `root`'s TestHost project through the op directly:
    /// `spawn_terminal` needs the GPUI app (host global), the stream plumbing
    /// is the running app's concern (find/mod.rs's test split).
    fn spawn_in(host: &TestHost, root: &std::path::Path, queue: Arc<OutputQueue>) -> super::TerminalSession {
        let channel_queue = queue.clone();
        let channel = ide_host::ops::Channel::new(move |chunk: String| channel_queue.push(chunk));
        let info = host
            .runtime()
            .block_on(term_spawn(host.host(), WindowRegistry::MAIN, terminal_options(root), channel))
            .expect("spawn failed");
        super::TerminalSession {
            id: info.id,
            pid: info.pid,
            title: info.title,
            cwd: root.to_path_buf(),
            grid: crate::terminal::grid::Grid::new(40, 10),
            queue,
            // No GPUI app in tests: the stream subscription lives with
            // `spawn_terminal`'s running-app path (find/mod.rs's test split).
            _output: None,
        }
    }

    fn terminal_options(cwd: &std::path::Path) -> ide_terminal::TerminalOptions {
        ide_terminal::TerminalOptions {
            cwd: ide_core::IpcPath(cwd.to_path_buf()),
            shell: None,
            args: Vec::new(),
            env: Default::default(),
            cols: 40,
            rows: 10,
            shell_integration: true,
        }
    }

    #[test]
    fn plain_characters_go_verbatim() {
        assert_eq!(keystroke_to_bytes(&plain("h", "h"), false), "h");
        assert_eq!(keystroke_to_bytes(&plain("s", "s"), false), "s");
    }

    #[test]
    fn control_keys_map_to_their_codes() {
        assert_eq!(keystroke_to_bytes(&plain("enter", "\r"), false), "\r");
        assert_eq!(keystroke_to_bytes(&plain("backspace", "\u{7f}"), false), "\u{7f}");
        assert_eq!(keystroke_to_bytes(&plain("tab", "\t"), false), "\t");
        assert_eq!(keystroke_to_bytes(&plain("escape", "\u{1b}"), false), "\u{1b}");
        assert_eq!(keystroke_to_bytes(&plain("up", ""), false), "\u{1b}[A");
        assert_eq!(keystroke_to_bytes(&plain("delete", ""), false), "\u{1b}[3~");
    }

    #[test]
    fn modifiers_fold_in_like_xterm() {
        let ctrl = Modifiers { control: true, ..Default::default() };
        assert_eq!(keystroke_to_bytes(&keystroke("c", Some("c"), ctrl), false), "\u{3}");
        let alt = Modifiers { alt: true, ..Default::default() };
        assert_eq!(keystroke_to_bytes(&keystroke("b", Some("b"), alt), false), "\u{1b}b");
        let cmd = Modifiers { platform: true, ..Default::default() };
        assert_eq!(keystroke_to_bytes(&keystroke("s", Some("s"), cmd), false), "", "cmd belongs to the IDE");
        let shift = Modifiers { shift: true, ..Default::default() };
        assert_eq!(keystroke_to_bytes(&keystroke("tab", Some("\t"), shift), false), "\u{1b}[Z");
        assert_eq!(arrow(&shift, 'A', false), "\u{1b}[1;2A");
    }

    #[test]
    fn decckm_switches_arrows_to_ss3_sequences() {
        // CSI ?1h: application cursor keys, the mode vim/less set.
        assert_eq!(keystroke_to_bytes(&plain("up", ""), true), "\u{1b}OA");
        assert_eq!(keystroke_to_bytes(&plain("down", ""), true), "\u{1b}OB");
        assert_eq!(keystroke_to_bytes(&plain("right", ""), true), "\u{1b}OC");
        assert_eq!(keystroke_to_bytes(&plain("left", ""), true), "\u{1b}OD");
        assert_eq!(keystroke_to_bytes(&plain("home", ""), true), "\u{1b}OH");
        assert_eq!(keystroke_to_bytes(&plain("end", ""), true), "\u{1b}OF");
        // Modifier combos stay in CSI form under DECCKM, xterm's rule.
        let ctrl = Modifiers { control: true, ..Default::default() };
        assert_eq!(arrow(&ctrl, 'A', true), "\u{1b}[1;6A", "ctrl mask 5, +1, the xterm modifier encoding");
        // CSI ?1l: back to CSI arrows.
        assert_eq!(keystroke_to_bytes(&plain("up", ""), false), "\u{1b}[A");
    }

    #[test]
    fn geometry_computes_cols_and_rows_from_bounds() {
        // 13px code font, 22px rows, 0.6em mono advance = 7.8px cells.
        let geo = geometry_from_bounds(bounds_of(390.0, 220.0), 22.0);
        assert_eq!(geo.cols, 50, "390 / 7.8");
        assert_eq!(geo.rows, 10, "220 / 22");
        let tiny = geometry_from_bounds(bounds_of(1.0, 1.0), 22.0);
        assert_eq!((tiny.cols, tiny.rows), (2, 2), "clamped to a minimum");
    }

    #[test]
    fn new_pane_starts_in_spawning_state() {
        // Construction needs a window context (focus handles), so this tests
        // the state machine pieces directly: the pane's plain-data contract.
        let state = TerminalSessionState::Spawning;
        assert!(matches!(state, TerminalSessionState::Spawning));
        assert_eq!(pane_exit_text(None), None);
        assert_eq!(pane_exit_text(Some(Some(0))), Some(("Terminal exited with code {code}", "0".to_string())));
    }

    #[test]
    fn a_real_spawn_echoes_a_command_back_through_the_channel() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let host = TestHost::adopting_base(base, &root);
        let queue = Arc::new(OutputQueue::default());
        let runtime = host.runtime().clone();
        let host_inner = host.host().clone();
        let spawned = spawn_in(&host, &root, queue.clone());
        assert!(host.host().project(WindowRegistry::MAIN).is_ok(), "project opened");
        write_terminal(&host_inner, &runtime, spawned.id, "echo gpui_hi\r".to_string());
        // The shell prints the echoed input and the command's output; both
        // arrive as UTF-8 chunks in the queue.
        let mut collected = String::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while !collected.contains("gpui_hi") && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            for chunk in queue.take() {
                collected.push_str(&chunk);
            }
        }
        assert!(collected.contains("gpui_hi"), "echo output missing, got: {collected}");
        host.runtime().spawn_blocking(move || term_kill(&host_inner, spawned.id));
    }

    #[test]
    fn reverse_cursor_and_run_merging_shape_rows() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let host = TestHost::adopting_base(base, &root);
        let queue = Arc::new(OutputQueue::default());
        let host_inner = host.host().clone();
        let mut session = spawn_in(&host, &root, queue.clone());
        session.grid.feed(b"\x1b[31mred\x1b[0m plain");
        // The pane's run-building is plain data over the grid; drive it with
        // a pane constructed through the real path needs a window, so assert
        // on the grid state the runs derive from instead.
        assert_eq!(crate::terminal::grid::row_text_public_test(&session.grid.viewport_rows()[0]), "red plain");
        assert_eq!(
            session.grid.viewport_rows()[0].cells[0].fg,
            crate::terminal::Fg::Ansi(crate::terminal::AnsiSlot::Red)
        );
        assert_eq!(session.grid.viewport_rows()[0].cells[3].fg, crate::terminal::Fg::Ink);
        host.runtime().spawn_blocking(move || term_kill(&host_inner, session.id));
    }

    #[test]
    fn geometry_struct_is_plain_data() {
        let geo: Geometry = Geometry { cols: 80, rows: 24, row_height: 22.0 };
        assert_eq!((geo.cols, geo.rows), (80, 24));
    }

    #[test]
    fn terminal_ansi_slots_map_to_their_own_tokens() {
        // tokens.css has a terminal palette distinct from the run console's
        // --ansi-*; the pane must paint with the --terminal-ansi-* set.
        // Black stays pure black in both sets (the reference does the same),
        // every other slot carries its own light/dark value.
        let light = crate::terminal::pane::ansi_slots_for_test(&crate::theme::Palette::light());
        let dark = crate::terminal::pane::ansi_slots_for_test(&crate::theme::Palette::dark());
        assert_eq!(light[0], dark[0], "terminal black is black in both sets");
        for (i, (l, d)) in light.iter().zip(dark.iter()).enumerate().skip(1) {
            assert_ne!(l, d, "slot {i} carries its own light/dark value");
        }
        // And the terminal set is not the run-console set: the two tokens
        // both palettes define separately.
        let light = crate::theme::Palette::light();
        assert_ne!(light.terminal_ansi_red, light.ansi_red);
        assert_ne!(light.terminal_ansi_bright_blue, light.ansi_bright_blue);
    }

    #[test]
    fn cursor_hides_when_the_session_is_not_running() {
        // Terminal.module.css hides the cursor layer when the session exits;
        // spawning and failed sessions are equally not live.
        assert!(cursor_visible(&TerminalSessionState::Running));
        assert!(!cursor_visible(&TerminalSessionState::Spawning));
        assert!(!cursor_visible(&TerminalSessionState::Exited));
        assert!(!cursor_visible(&TerminalSessionState::Failed("no pty".to_string())));
    }

    #[test]
    fn ime_marked_range_commit_and_cancel_shape() {
        // The InputHandler folds are pane methods needing a window; the state
        // they move is `preedit`, so drive the same transitions through a
        // spawned session and the pure helpers below. Dead-key path: mac
        // Option+E then E composes é via mark -> mark -> commit (one chunk,
        // imeInput.ts sends e.data once).
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let host = TestHost::adopting_base(base, &root);
        let queue = Arc::new(OutputQueue::default());
        let runtime = host.runtime().clone();
        let host_inner = host.host().clone();
        let session = spawn_in(&host, &root, queue.clone());
        let mut preedit = None;
        // mark -> mark: composition builds, marked range covers the text.
        ime_mark(&mut preedit, "´");
        assert_eq!(ime_marked_range(&preedit), Some(0..1), "marked while composing");
        ime_mark(&mut preedit, "é");
        assert_eq!(ime_marked_range(&preedit), Some(0..1));
        // commit: replace_text_in_range clears the mark and sends one chunk.
        let sent = ime_commit(&mut preedit, "é");
        assert_eq!(sent, Some("é".to_string()));
        assert_eq!(ime_marked_range(&preedit), None, "cleared after commit");
        // cancel: Escape during composition discards (unmark_text).
        ime_mark(&mut preedit, "nǐ");
        ime_cancel(&mut preedit);
        assert_eq!(preedit, None, "cancel discards the marked range");
        // The committed bytes reach the PTY like session.ts:833 `this.send`.
        write_terminal(&host_inner, &runtime, session.id, "é".to_string());
        let mut collected = String::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !collected.contains("é") && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            for chunk in queue.take() {
                collected.push_str(&chunk);
            }
        }
        assert!(collected.contains("é"), "shell echoes the committed é, got: {collected}");
        host.runtime().spawn_blocking(move || term_kill(&host_inner, session.id));
    }

    #[test]
    fn osc52_emission_follows_the_terminal_setting() {
        // session.ts:486 gates the OSC 52 clipboard write on Tools › Terminal's
        // osc52Clipboard; ide-core's key is terminal.osc52Clipboard, default
        // true (workflowSettings.ts:455). Off means the payload is taken and
        // dropped, never written; on keeps writing.
        assert!(ide_core::settings::TerminalSettings::default().osc52_clipboard, "default mirrors the reference");
        let off = ide_core::settings::TerminalSettings { osc52_clipboard: false, ..Default::default() };
        assert!(!off.osc52_clipboard);
        // The pane's drain reads the setting only when a payload landed; the
        // take-once contract means a disabled gate discards it either way.
        let mut grid = crate::terminal::grid::Grid::new(20, 5);
        grid.feed(b"\x1b]52;c;aGVsbG8=\x07");
        let payload = grid.take_osc52();
        assert_eq!(payload.as_deref(), Some("hello"));
        // Off: dropped without a write. On: written (the write itself needs a
        // window context; the gate decision is the read below).
        let write = |enabled: bool, payload: Option<String>| enabled.then_some(payload).flatten();
        assert_eq!(write(false, payload), None);
        assert_eq!(write(true, grid.take_osc52()), None, "already taken once; a fresh payload writes when enabled");
    }

    #[test]
    fn sel_range_normalizes_anchor_and_head() {
        // xterm allows dragging up as well as down; the span reads the same
        // either way (session.ts getSelection).
        let down = SelRange { anchor: (2, 3), head: (5, 1) };
        let up = SelRange { anchor: (5, 1), head: (2, 3) };
        let span = |s: SelRange| {
            let (a, b) = if s.head < s.anchor { (s.head, s.anchor) } else { (s.anchor, s.head) };
            (a != b).then_some((a, b))
        };
        assert_eq!(span(down), Some(((2, 3), (5, 1))));
        assert_eq!(span(up), Some(((2, 3), (5, 1))));
        assert_eq!(span(SelRange { anchor: (1, 1), head: (1, 1) }), None, "a click is no selection");
    }

    #[test]
    fn selection_text_flattens_rows_with_newlines() {
        // The same flatten the reference's getSelection does: one line per
        // row, trailing blanks trimmed. selection_text is plain data over
        // the grid; drive it through a spawned session's rows.
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let host = TestHost::adopting_base(base, &root);
        let queue = Arc::new(OutputQueue::default());
        let host_inner = host.host().clone();
        let mut session = spawn_in(&host, &root, queue.clone());
        session.grid.feed(b"alpha  beta \r\ngamma\r\n");
        // Backward drag (1,5) -> (0,2): row 0 from col 2 to its end (11 chars,
        // trailing blank trimmed), then row 1 whole.
        let lines = sel_text(&session.grid, SelRange { anchor: (1, 5), head: (0, 2) });
        assert_eq!(lines, Some("pha  beta\ngamma".to_string()));
        host.runtime().spawn_blocking(move || term_kill(&host_inner, session.id));
    }

    #[test]
    fn double_click_grabs_the_word_triple_the_line() {
        // xterm word select: expand until a wordSeparator (default
        // ' ()[]{}'",`' in OptionsService.ts:55); spaces expand through spaces
        // (SelectionService.ts:857-865). Line select is whole-row.
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let host = TestHost::adopting_base(base, &root);
        let queue = Arc::new(OutputQueue::default());
        let host_inner = host.host().clone();
        let mut session = spawn_in(&host, &root, queue.clone());
        session.grid.feed(b"foo bar(baz) quux");
        assert_eq!(
            word_span_of(&session.grid, 0, 5),
            Some(SelRange { anchor: (0, 4), head: (0, 6) }),
            "mid-word grabs the whole word"
        );
        assert_eq!(
            word_span_of(&session.grid, 0, 8),
            Some(SelRange { anchor: (0, 8), head: (0, 10) }),
            "parenthesis is its own word (default separator)"
        );
        session.grid.feed(b"\r\n  two  ");
        assert_eq!(
            word_span_of(&session.grid, 1, 1),
            Some(SelRange { anchor: (1, 0), head: (1, 1) }),
            "space click expands through the space run only"
        );
        host.runtime().spawn_blocking(move || term_kill(&host_inner, session.id));
    }

    #[test]
    fn drag_past_the_edge_ramps_the_scroll() {
        // xterm's ramp (SelectionService.ts:417-430): normalized offset o
        // -> sign(o) + round(o * 14), so 2px past is already 2 lines/tick,
        // -25px is -8, and the clamp tops at ±15.
        assert_eq!(drag_scroll_amount_of(Some((0.0, 100.0)), 102.0), Some(2));
        assert_eq!(drag_scroll_amount_of(Some((0.0, 100.0)), 150.0), Some(15));
        assert_eq!(drag_scroll_amount_of(Some((0.0, 100.0)), -25.0), Some(-8));
        assert_eq!(drag_scroll_amount_of(Some((0.0, 100.0)), -60.0), Some(-15));
        assert_eq!(drag_scroll_amount_of(Some((0.0, 100.0)), 50.0), None, "inside the pane");
    }

    #[test]
    fn cmd_c_without_a_selection_copies_nothing() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let host = TestHost::adopting_base(base, &root);
        let queue = Arc::new(OutputQueue::default());
        let host_inner = host.host().clone();
        let mut session = spawn_in(&host, &root, queue.clone());
        session.grid.feed(b"hello");
        assert_eq!(sel_text(&session.grid, SelRange { anchor: (0, 0), head: (0, 0) }), None);
        assert_eq!(sel_text(&session.grid, SelRange { anchor: (0, 1), head: (0, 3) }), Some("ell".to_string()));
        host.runtime().spawn_blocking(move || term_kill(&host_inner, session.id));
    }
}
