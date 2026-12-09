//! A terminal session mounted as an editor tab: the shell side of
//! moveTerminalToEditor (cliSessions.ts / terminal/index.ts:192), which
//! re-parents a Terminal tool-window tab, running session included, into
//! the editor area. The entity owns the adopted session (grid, queue,
//! host id), keeps the pane.rs render/keyboard shape (grid canvas, PTY
//! writes, scrollback, exit watch) and the exit note the pane shows; the
//! shell swaps it in as the tab's visible child exactly like the kind
//! surfaces.

use super::grid::{AnsiSlot, Attrs, Bg, Cell, Fg};
use super::session::{OutputQueue, TerminalSession, kill_terminal, resize_terminal, write_terminal};
use crate::theme::IslandsTheme;
use gpui_kit::gpui::ClipboardItem;
use gpui_kit::gpui::{ElementInputHandler, EntityInputHandler, UTF16Selection};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement, Pixels, Render, ScrollEvent, Styled, Task, TextAlign, TextRun, Window,
    canvas, div, font, px,
};
use ide_core::{IdeEvent, TerminalId};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How often the session's output queue drains (pane.rs's DRAIN_INTERVAL).
const DRAIN_INTERVAL: Duration = Duration::from_millis(16);

/// What the editor tells the shell about the adopted session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalEditorEvent {
    /// The PTY closed; `terminalExited`'s port shape (pane.rs:54-56).
    Exited(TerminalId),
    /// A clicked link's URI (OSC 8 target or regex-detected URL text).
    OpenUrl(String),
}

impl EventEmitter<TerminalEditorEvent> for TerminalEditor {}

/// One styled span of a row (pane.rs's RowRun unit).
type RowRun = (usize, gpui_kit::Hsla, Option<gpui_kit::Hsla>, Attrs);

/// Grid geometry from the layout pass (pane.rs's Geometry).
#[derive(Clone, Copy)]
struct Geometry {
    cols: u16,
    rows: u16,
    row_height: f32,
}

fn geometry_from_bounds(bounds: Bounds<Pixels>, row_height: f32) -> Geometry {
    // pane.rs:1756: cols from the cell width, rows from the row height.
    let fs = IslandsTheme::TYPOGRAPHY.fs_code;
    let cell = (fs * 0.6).round().max(1.0);
    Geometry {
        cols: (bounds.size.width.as_f32() / cell).floor().max(1.0) as u16,
        rows: (bounds.size.height.as_f32() / row_height.max(1.0)).floor().max(1.0) as u16,
        row_height,
    }
}

pub struct TerminalEditor {
    theme: IslandsTheme,
    session: Option<TerminalSession>,
    state: super::session::TerminalSessionState,
    exit_code: Option<Option<i32>>,
    scroll: f32,
    selection: Option<((usize, usize), (usize, usize))>,
    preedit: Option<String>,
    geometry: Option<Geometry>,
    grid_bounds: Option<Bounds<Pixels>>,
    focus_handle: FocusHandle,
    _drain: Option<Task<()>>,
    _exit_task: Option<Task<()>>,
}

impl Focusable for TerminalEditor {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TerminalEditor {
    /// Adopts `session` (pane.rs hands its TerminalSession over; the pane's
    /// stream subscription moves with it, so output keeps flowing here).
    pub fn adopt(session: TerminalSession, theme: IslandsTheme, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut editor = Self {
            theme,
            session: None,
            state: super::session::TerminalSessionState::Running,
            exit_code: None,
            scroll: 0.0,
            selection: None,
            preedit: None,
            geometry: None,
            grid_bounds: None,
            focus_handle: cx.focus_handle(),
            _drain: None,
            _exit_task: None,
        };
        let queue = session.queue.clone();
        let id = session.id;
        editor.session = Some(session);
        editor.start_drain(queue, window, cx);
        editor.watch_exit(id, window, cx);
        editor
    }

    /// The tab's label, the pane strip's default: the session's own title
    /// (pane.rs:1557 default_tab_label).
    pub fn title(&self) -> String {
        self.session.as_ref().map(|s| s.title.clone()).unwrap_or_else(|| "Terminal".into())
    }

    /// The session's host id, the tab's key in the pane's re-parent back
    /// (moveEditorToTerminal's input key, index.ts:203).
    pub fn session_id(&self) -> Option<TerminalId> {
        self.session.as_ref().map(|s| s.id)
    }

    fn running(&self) -> bool {
        matches!(self.state, super::session::TerminalSessionState::Running)
    }

    /// Notify-driven drain of the output queue (pane.rs:start_drain): wake
    /// on push, batch a burst over one DRAIN_INTERVAL, fold into the grid.
    fn start_drain(&mut self, queue: Arc<OutputQueue>, window: &mut Window, cx: &mut Context<Self>) {
        let drain = cx.spawn_in(window, async move |this, cx| {
            loop {
                queue.notified().await;
                cx.background_executor().timer(DRAIN_INTERVAL).await;
                let chunks = queue.take();
                let stopped = this.update_in(cx, |editor, _window, cx| {
                    if !editor.running() {
                        return true;
                    }
                    let Some(session) = &mut editor.session else { return true };
                    if !chunks.is_empty() {
                        for chunk in &chunks {
                            session.grid.feed(chunk.as_bytes());
                        }
                    }
                    if let Some(text) = session.grid.take_osc52() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    editor.scroll = 0.0;
                    cx.notify();
                    false
                });
                match stopped {
                    Ok(true) | Err(_) => break,
                    Ok(false) => {}
                }
            }
        });
        self._drain = Some(drain);
    }

    /// The exit watch (pane.rs:watch_exit): the EventBus tag queues the
    /// code, the task folds it into the state and reports Exited.
    fn watch_exit(&mut self, id: TerminalId, window: &mut Window, cx: &mut Context<Self>) {
        let exit_code: Arc<Mutex<Option<Option<i32>>>> = Arc::new(Mutex::new(None));
        let notify = Arc::new(tokio::sync::Notify::new());
        let handler_code = exit_code.clone();
        let handler_notify = notify.clone();
        let _watch = cx.global::<ipc::EventBus>().subscribe(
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
                let _ = this.update_in(cx, |editor, _window, cx| {
                    editor.exit_code = Some(code);
                    if editor.running() {
                        editor.state = super::session::TerminalSessionState::Exited;
                        cx.emit(TerminalEditorEvent::Exited(id));
                    }
                    cx.notify();
                });
            }
        });
        self._exit_task = Some(drain);
    }

    /// The exit note's text (pane.rs:pane_exit_text's keys).
    fn exit_note(&self, tx: &i18n::TextCatalogs) -> Option<(String, gpui_kit::Hsla)> {
        match (&self.state, self.exit_code) {
            (super::session::TerminalSessionState::Spawning, _) => {
                Some((tx.tx("Starting terminal…", &[]).to_string(), self.theme.ink_muted()))
            }
            (super::session::TerminalSessionState::Failed(message), _) => Some((
                tx.tx("Cannot start terminal: {message}", &[("message", message.as_str())]).to_string(),
                self.theme.danger(),
            )),
            (super::session::TerminalSessionState::Exited, exit_code) => {
                let text = match exit_code {
                    Some(Some(0)) | None => tx.tx("Terminal exited", &[]).to_string(),
                    Some(Some(code)) => {
                        tx.tx("Terminal exited with code {code}", &[("code", &code.to_string())]).to_string()
                    }
                    Some(None) => tx.tx("Terminal exited", &[]).to_string(),
                };
                Some((text, self.theme.ink_muted()))
            }
            (super::session::TerminalSessionState::Running, _) => None,
        }
    }

    fn layout_geometry(&mut self, geo: Geometry, cx: &mut Context<Self>) {
        let changed = self.geometry.is_none_or(|g| g.cols != geo.cols || g.rows != geo.rows);
        self.geometry = Some(geo);
        if changed {
            let host = ipc::host(cx);
            if let Some(session) = &mut self.session
                && (session.grid.cols() != geo.cols as usize || session.grid.rows() != geo.rows as usize)
            {
                session.grid.resize(geo.cols as usize, geo.rows as usize);
                let runtime = ipc::host(cx).runtime.clone();
                resize_terminal(&host, &runtime, session.id, geo.cols, geo.rows);
            }
            cx.notify();
        }
    }

    fn paint_rows(&mut self, bounds: Bounds<Pixels>, geo: Geometry, window: &mut Window, cx: &mut App) {
        self.grid_bounds = Some(bounds);
        let Some(session) = self.session.as_ref() else { return };
        let sel = self.selection;
        let total = session.grid.total_rows();
        let end = total.saturating_sub(self.scroll.round() as usize);
        let start = end.saturating_sub(session.grid.rows());
        let fs_code = IslandsTheme::TYPOGRAPHY.fs_code;
        let (cx_cell, cy) = session.grid.cursor();
        let screen_start = session.grid.scrollback_len();
        let show_cursor = self.running();
        for (i, idx) in (start..end).enumerate() {
            let (text, runs) = self.row_runs(session, idx, sel, (cx_cell, cy), screen_start, show_cursor);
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
            let origin = gpui_kit::point(bounds.origin.x, bounds.origin.y + px(geo.row_height * i as f32));
            let _ = shaped.paint(origin, px(geo.row_height), TextAlign::Left, None, window, cx);
        }
    }

    /// One row as text plus style runs (pane.rs:row_runs), the cursor
    /// reverse-video block folded in instead of the pane's tab probe.
    #[allow(clippy::too_many_arguments)]
    fn row_runs(
        &self,
        session: &TerminalSession,
        idx: usize,
        sel: Option<((usize, usize), (usize, usize))>,
        cursor: (usize, usize),
        screen_start: usize,
        show_cursor: bool,
    ) -> (String, Vec<RowRun>) {
        let row: &super::grid::Row = session.grid.row(idx).expect("row within total_rows");
        let mut text = String::new();
        let mut runs: Vec<RowRun> = Vec::new();
        for (col, cell) in row.cells.iter().enumerate() {
            if cell.spacer {
                continue;
            }
            let mut cell: Cell = *cell;
            let on_cursor = show_cursor && idx >= screen_start && idx - screen_start == cursor.1 && col == cursor.0;
            if on_cursor {
                cell.attrs.reverse = !cell.attrs.reverse;
            }
            let selected = sel.is_some_and(|((y0, x0), (y1, x1))| (idx, col) >= (y0, x0) && (idx, col) <= (y1, x1));
            let (fg, bg, attrs) = if selected {
                (self.fg_color(cell.fg), Some(self.theme.selection_wash()), cell.attrs)
            } else if cell.attrs.reverse {
                let bg = self.bg_color(cell.bg).unwrap_or_else(|| self.theme.ink());
                (self.theme.island(), Some(bg), cell.attrs)
            } else {
                (self.fg_color(cell.fg), self.bg_color(cell.bg), cell.attrs)
            };
            let attrs = if cell.link.is_some() { Attrs { underline: true, ..cell.attrs } } else { attrs };
            text.push(cell.ch);
            match runs.last_mut() {
                Some(last) if last.1 == fg && last.2 == bg && last.3 == attrs => last.0 += cell.ch.len_utf8(),
                _ => runs.push((cell.ch.len_utf8(), fg, bg, attrs)),
            }
        }
        (text, runs)
    }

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

    fn handle_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(session) = self.session.as_ref() else { return };
        if !self.running() {
            return;
        }
        if event.keystroke.modifiers.platform && !event.keystroke.modifiers.shift && event.keystroke.key == "c" {
            if let Some(sel) = self.selection {
                let Some(session) = self.session.as_ref() else { return };
                let text = flatten_selection(&session.grid, sel);
                if let Some(text) = text {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            cx.notify();
            return;
        }
        if event.keystroke.key == "escape" && self.selection.is_some() && !event.keystroke.modifiers.shift {
            self.selection = None;
            cx.notify();
            return;
        }
        if self.preedit.is_some() {
            if event.keystroke.key == "escape" {
                self.preedit = None;
                cx.notify();
            }
            return;
        }
        let app_cursor_keys = session.grid.cursor_key_mode();
        let data = keystroke_to_bytes(&event.keystroke, app_cursor_keys);
        if !data.is_empty() {
            let host = ipc::host(cx);
            let runtime = ipc::host(cx).runtime.clone();
            write_terminal(&host, &runtime, session.id, data);
            self.scroll = 0.0;
            self.selection = None;
            cx.notify();
        }
    }

    fn handle_scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let row_height = self.geometry.map(|g| g.row_height).unwrap_or(IslandsTheme::TYPOGRAPHY.lh_code);
        let lines = event.delta.pixel_delta(px(row_height)).y.as_f32() / row_height.max(1.0);
        if let Some(session) = self.session.as_ref() {
            self.scroll = session.grid.clamp_scroll(self.scroll - lines);
        }
        cx.notify();
    }

    /// Kills the session when its tab closes (pane.rs:close_tab's kill on
    /// running sessions; the reference keeps the session alive only while
    /// a surface owns it).
    pub fn close(&mut self, cx: &mut App) {
        if let Some(session) = self.session.as_ref()
            && self.running()
        {
            kill_terminal(&ipc::host(cx), &ipc::host(cx).runtime.clone(), session.id);
        }
        self._drain = None;
        self._exit_task = None;
    }
}

impl Render for TerminalEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let tx = i18n::text_catalogs(cx);
        let typography = IslandsTheme::TYPOGRAPHY;
        let editor = cx.entity();
        let note = self.exit_note(tx);
        let body: AnyElement = match note {
            Some((text, color)) => div()
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    gpui_kit::component::label::Label::new(text)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(color),
                )
                .into_any_element(),
            None => div()
                .id("terminal-editor-grid")
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .bg(theme.island())
                .on_scroll(cx.listener(|editor, event: &ScrollEvent, _window, cx| editor.handle_scroll(event, cx)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|editor, _event: &MouseDownEvent, window, cx| {
                        window.focus(&editor.focus_handle(cx), cx);
                    }),
                )
                .child(
                    canvas(
                        {
                            let editor = editor.clone();
                            move |bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| {
                                let geo = geometry_from_bounds(bounds, typography.lh_code);
                                editor.update(_cx, |editor, cx| editor.layout_geometry(geo, cx));
                                geo
                            }
                        },
                        {
                            let editor = editor.clone();
                            move |bounds: Bounds<Pixels>, geo: Geometry, window: &mut Window, cx: &mut App| {
                                editor.update(cx, |editor, cx| editor.paint_rows(bounds, geo, window, cx));
                                if editor.read(cx).running() {
                                    let focus_handle = editor.read(cx).focus_handle.clone();
                                    window.handle_input(&focus_handle, ElementInputHandler::new(bounds, editor), cx);
                                }
                            }
                        },
                    )
                    .size_full(),
                )
                .into_any_element(),
        };
        div()
            .id("terminal-editor")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|editor, event: &KeyDownEvent, _window, cx| {
                editor.handle_key(event, cx);
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            .child(body)
    }
}

/// IME composition over the terminal (pane.rs's EntityInputHandler).
impl EntityInputHandler for TerminalEditor {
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
        let end = self.preedit.as_ref().map(|t| t.encode_utf16().count()).unwrap_or(0);
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn replace_text_in_range(
        &mut self,
        _range_utf16: Option<std::ops::Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // pane.rs: the commit goes to the PTY, the marked range clears.
        self.preedit = None;
        if let Some(session) = self.session.as_ref()
            && self.running()
            && !text.is_empty()
        {
            let host = ipc::host(cx);
            let runtime = ipc::host(cx).runtime.clone();
            write_terminal(&host, &runtime, session.id, text.to_string());
            self.scroll = 0.0;
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range_utf16: Option<std::ops::Range<usize>>,
        text: &str,
        _new_selected_range: Option<std::ops::Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preedit = Some(text.to_string());
        cx.notify();
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<std::ops::Range<usize>> {
        let end = self.preedit.as_ref().map(|t| t.encode_utf16().count()).unwrap_or(0);
        Some(end..end)
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.preedit.take().is_some() {
            cx.notify();
        }
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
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
        // pane.rs: composition only while a live session would take keys.
        self.running() && self.focus_handle.contains_focused(window, cx)
    }
}

/// sel_text's flatten (pane.rs:1565): one line per grid row, trimmed.
fn flatten_selection(grid: &super::grid::Grid, sel: ((usize, usize), (usize, usize))) -> Option<String> {
    let (start, end) = if sel.1 < sel.0 { (sel.1, sel.0) } else { (sel.0, sel.1) };
    if start == end {
        return None;
    }
    let mut text = String::new();
    for idx in start.0..=end.0 {
        let Some(row) = grid.row(idx) else { continue };
        let mut from = 0;
        let mut to = row.cells.len();
        if idx == start.0 {
            from = start.1;
        }
        if idx == end.0 {
            to = (end.1 + 1).min(to);
        }
        let line: String = row.cells[from..to].iter().map(|c| c.ch).collect();
        text.push_str(line.trim_end());
        text.push('\n');
    }
    Some(text.trim_end_matches('\n').to_string()).filter(|t| !t.is_empty())
}

/// pane.rs:1700's keystroke-to-bytes, the same PTY byte grammar.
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
    if mods.control
        && let Some(lower) = ch.to_ascii_lowercase().chars().next()
        && lower.is_ascii_lowercase()
    {
        return ((lower as u8 - b'a' + 1) as char).to_string();
    }
    if mods.alt {
        return format!("\u{1b}{ch}");
    }
    ch.to_string()
}

fn arrow(mods: &gpui_kit::Modifiers, letter: char, app_cursor_keys: bool) -> String {
    if app_cursor_keys {
        return format!("\u{1b}O{letter}");
    }
    let modifier = match (mods.shift, mods.control, mods.alt) {
        (true, false, false) => '1',
        (false, true, false) => '5',
        (false, false, true) => '2',
        (true, true, false) => '6',
        (true, false, true) => '3',
        (false, true, true) => '4',
        _ => return format!("\u{1b}[{letter}"),
    };
    format!("\u{1b}[1;{modifier}{letter}")
}
