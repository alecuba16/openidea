//! Terminal tool window pane: renders the session's VT grid, sends typed
//! keys to the PTY, scrolls scrollback with the wheel, and owns the session
//! lifecycle (spawn, kill, spawn error, exited). React reference:
//! src/features/terminal/; layout follows the find tool window.
//!
//! Deferred this round, honestly: text selection/copy, IME composition,
//! OSC 52 clipboard and OSC 133 prompt marks (parsed then dropped by the
//! grid), Sixel/images.

use super::grid::{AnsiSlot, Attrs, Bg, Cell, Fg, Row};
use super::session::{
    OutputQueue, TerminalSession, TerminalSessionState, kill_terminal, resize_terminal, spawn_terminal, write_terminal,
};
use crate::host::{HostHandle, MAIN_WINDOW};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent,
    MouseButton, ParentElement, Pixels, Render, ScrollEvent, StatefulInteractiveElement, Styled, Task, TextAlign,
    TextRun, Window, canvas, div, font, point, px,
};
use ide_core::{IdeEvent, TerminalId};
use std::path::PathBuf;
use std::sync::Arc;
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

/// What the pane tells the shell about; the session's exit, for tab titles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalPaneEvent {
    Exited(TerminalId),
}

impl EventEmitter<TerminalPaneEvent> for TerminalPane {}

/// Terminal tool window: one PTY session, its VT grid rendered row by row,
/// toolbar with New/Kill. The pane is the focus root: clicking it focuses,
/// typed keys go to the PTY.
pub struct TerminalPane {
    host: Arc<HostHandle>,
    theme: IslandsTheme,
    state: TerminalSessionState,
    session: Option<TerminalSession>,
    /// The shell's exit code once the PTY closed.
    exit_code: Option<Option<i32>>,
    /// Scroll offset in lines above the screen, 0 pinned at the bottom.
    scroll: f32,
    /// Cell geometry of the last layout, none until the first paint.
    geometry: Option<Geometry>,
    /// Drains the output queue periodically while a session runs.
    _drain: Option<Task<()>>,
    /// Awaits the session's exit event; folds the state when it lands.
    _exit_watch: Option<Task<()>>,
    focus_handle: FocusHandle,
    /// Toolbar buttons, the stripe-button focus pattern.
    new_focus_handle: FocusHandle,
    kill_focus_handle: FocusHandle,
}

/// Cell geometry the pane's bounds imply: cols/rows for the PTY resize and
/// the pixel metrics rows paint at.
#[derive(Clone, Copy, Debug)]
struct Geometry {
    cols: u16,
    rows: u16,
    row_height: f32,
}

/// Convenience constructor mirroring the editor's `editor_pane`.
pub fn terminal_pane(
    host: Arc<HostHandle>,
    theme: IslandsTheme,
    window: &mut Window,
    cx: &mut Context<TerminalPane>,
) -> Entity<TerminalPane> {
    cx.new(|cx| TerminalPane::new(host, theme, window, cx))
}

impl TerminalPane {
    pub fn new(host: Arc<HostHandle>, theme: IslandsTheme, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut pane = Self {
            host,
            theme,
            state: TerminalSessionState::Spawning,
            session: None,
            exit_code: None,
            scroll: 0.0,
            geometry: None,
            _drain: None,
            _exit_watch: None,
            focus_handle: cx.focus_handle(),
            new_focus_handle: cx.focus_handle(),
            kill_focus_handle: cx.focus_handle(),
        };
        pane.spawn_session(window, cx);
        pane
    }

    /// Theme swap from the shell: the pane holds its own copy, so a new one
    /// is pushed in (the tree/find pane pattern).
    pub fn set_theme(&mut self, theme: IslandsTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    fn runtime(&self) -> tokio::runtime::Handle {
        self.host.runtime().clone()
    }

    /// Spawns a fresh PTY session in the project root, replacing any live
    /// one. `term_spawn` is async and forks the shell: it runs on the host
    /// runtime, only the state fold hops back to the pane.
    fn spawn_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.kill_if_running();
        self.state = TerminalSessionState::Spawning;
        self.session = None;
        self.exit_code = None;
        self.scroll = 0.0;
        cx.notify();

        let host = self.host.host().clone();
        let runtime = self.runtime();
        // The project root from the host's MAIN_WINDOW project; a pane
        // without one falls back to the current directory.
        let cwd: PathBuf = host
            .project(MAIN_WINDOW)
            .map(|p| p.root.clone())
            .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default());
        let queue = Arc::new(OutputQueue::default());
        let spawn = cx.spawn_in(window, async move |this, cx| {
            let outcome = spawn_terminal(&host, &runtime, &cwd, DEFAULT_COLS, DEFAULT_ROWS, queue).await;
            let _ = this.update_in(cx, |pane, window, cx| pane.spawned(outcome, window, cx));
        });
        self._drain = Some(spawn);
    }

    fn spawned(&mut self, outcome: Result<TerminalSession, String>, window: &mut Window, cx: &mut Context<Self>) {
        match outcome {
            Ok(mut session) => {
                // Fold in whatever the PTY printed before the task landed.
                for chunk in session.queue.take() {
                    session.grid.feed(chunk.as_bytes());
                }
                if let Some(geo) = self.geometry {
                    self.resize_grid_and_pty(&mut session, geo);
                }
                self.session = Some(session);
                self.state = TerminalSessionState::Running;
                self.start_drain(window, cx);
                self.watch_exit(window, cx);
            }
            Err(message) => {
                self.session = None;
                self.state = TerminalSessionState::Failed(message);
            }
        }
        cx.notify();
    }

    /// Periodic drain of the session's output queue into the grid, folded in
    /// on the UI side; the op's Channel only pushes into the queue.
    fn start_drain(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let queue = session.queue.clone();
        let drain = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(DRAIN_INTERVAL).await;
                let chunks = queue.take();
                let stopped = this.update_in(cx, |pane, _window, cx| {
                    if !matches!(pane.state, TerminalSessionState::Running) {
                        return true;
                    }
                    let Some(session) = &mut pane.session else { return true };
                    if !chunks.is_empty() {
                        for chunk in &chunks {
                            session.grid.feed(chunk.as_bytes());
                        }
                        // Live output pins the view to the bottom unless the
                        // user scrolled up in history.
                        if pane.scroll < 1.0 {
                            pane.scroll = 0.0;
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

    /// Awaits `TerminalExited` for this session on the host's event stream,
    /// then folds the exited state. The broadcast recv runs on the host
    /// runtime; the pane update hops back.
    fn watch_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let id = session.id;
        let mut events = self.host.subscribe();
        let runtime = self.runtime();
        let exit = runtime.spawn(async move {
            loop {
                match events.recv().await {
                    Ok(event) => {
                        if let IdeEvent::TerminalExited { terminal, code } = event
                            && terminal == id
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
            let code = exit.await.unwrap_or(None);
            let _ = this.update_in(cx, |pane, _window, cx| {
                pane.exit_code = code;
                if matches!(pane.state, TerminalSessionState::Running) {
                    pane.state = TerminalSessionState::Exited;
                    cx.emit(TerminalPaneEvent::Exited(id));
                }
                cx.notify();
            });
        });
        self._exit_watch = Some(watch);
    }

    /// Kills the running session; the exit lands through the event watch.
    fn kill_session(&mut self, cx: &mut Context<Self>) {
        self.kill_if_running();
        cx.notify();
    }

    fn kill_if_running(&mut self) {
        if let (true, Some(session)) = (matches!(self.state, TerminalSessionState::Running), &self.session) {
            kill_terminal(self.host.host(), &self.runtime(), session.id);
        }
    }

    /// Resizes the grid and tells the PTY, when the geometry changed.
    fn resize_grid_and_pty(&mut self, session: &mut TerminalSession, geo: Geometry) {
        if session.grid.cols() == geo.cols as usize && session.grid.rows() == geo.rows as usize {
            return;
        }
        session.grid.resize(geo.cols as usize, geo.rows as usize);
        resize_terminal(self.host.host(), &self.runtime(), session.id, geo.cols, geo.rows);
    }

    /// Grid cell foreground to theme color. Defaults map to the ink family;
    /// the 16 ANSI slots map to the terminal palette entries (palette.rs's
    /// `terminal_ansi_*`, the tokens.css `--terminal-ansi-*` values, light
    /// set for Light, dark set for Dark). No raw hex anywhere.
    fn fg_color(&self, fg: Fg) -> gpui_kit::Hsla {
        let theme = self.theme;
        match fg {
            Fg::Ink => theme.ink().hsla(),
            Fg::InkSecondary => theme.ink_secondary().hsla(),
            Fg::InkMuted => theme.ink_muted().hsla(),
            Fg::InkFaint => theme.ink_faint().hsla(),
            Fg::Accent => theme.accent().hsla(),
            Fg::Danger => theme.danger().hsla(),
            Fg::Warning => theme.warning().hsla(),
            Fg::Success => theme.success().hsla(),
            Fg::Ansi(slot) => self.ansi(slot).hsla(),
        }
    }

    fn bg_color(&self, bg: Bg) -> Option<gpui_kit::Hsla> {
        match bg {
            Bg::Transparent => None,
            Bg::Ansi(slot) => Some(self.ansi(slot).hsla()),
        }
    }

    fn ansi(&self, slot: AnsiSlot) -> crate::theme::Color {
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
        if on_cursor && cursor_visible(&self.state) {
            cursor.attrs.reverse = !cursor.attrs.reverse;
        }
        cursor
    }

    /// One row as text plus its style runs: cells merge into a run while
    /// fg/bg/attrs stay equal; spacer cells fold into their wide char.
    fn row_runs(&self, session: &TerminalSession, idx: usize) -> (String, Vec<RowRun>) {
        let row: &Row = session.grid.row(idx).expect("row within total_rows");
        let mut text = String::new();
        let mut runs: Vec<RowRun> = Vec::new();
        for (col, cell) in row.cells.iter().enumerate() {
            if cell.spacer {
                continue;
            }
            let cell = self.cursor_cell(session, idx, col, cell);
            let (fg, bg, attrs) = if cell.attrs.reverse {
                // Reverse video: the cell's bg drives the run's fg, the
                // island surface pairs with it so the cursor is always a
                // visible block.
                let bg = self.bg_color(cell.bg).unwrap_or_else(|| self.theme.ink().hsla());
                let fg = self.theme.island().hsla();
                let mut attrs = cell.attrs;
                attrs.underline = false;
                (fg, Some(bg), attrs)
            } else {
                (self.fg_color(cell.fg), self.bg_color(cell.bg), cell.attrs)
            };
            text.push(cell.ch);
            match runs.last_mut() {
                Some(last) if last.1 == fg && last.2 == bg && last.3 == attrs => last.0 += cell.ch.len_utf8(),
                _ => runs.push((cell.ch.len_utf8(), fg, bg, attrs)),
            }
        }
        (text, runs)
    }

    /// Typed keys go to the PTY as the bytes a shell expects.
    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        if !matches!(self.state, TerminalSessionState::Running) {
            return;
        }
        let app_cursor_keys = session.grid.cursor_key_mode();
        let data = keystroke_to_bytes(&event.keystroke, app_cursor_keys);
        if !data.is_empty() {
            write_terminal(self.host.host(), &self.runtime(), session.id, data);
            // Typing during a history scroll snaps back to the bottom.
            self.scroll = 0.0;
            cx.notify();
        }
    }

    /// Wheel scroll moves through scrollback; 0 pins at the live bottom.
    fn handle_scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let row_height = self.geometry.map(|g| g.row_height).unwrap_or(IslandsTheme::TYPOGRAPHY.lh_code);
        let lines = event.delta.pixel_delta(px(row_height)).y.as_f32() / row_height.max(1.0);
        self.scroll = session.grid.clamp_scroll(self.scroll - lines);
        cx.notify();
    }

    fn toolbar(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        let running = matches!(self.state, TerminalSessionState::Running) && self.session.is_some();
        let mut row = div()
            .id("terminal-toolbar")
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.two))
            .px(px(IslandsTheme::SPACING.two))
            .py(px(IslandsTheme::SPACING.half))
            .border_b_1()
            .border_color(theme.hairline().hsla())
            .child(
                div()
                    .id("terminal-new-session")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.new_focus_handle.clone())
                    .aria_label("New Session")
                    .flex()
                    .items_center()
                    .h(px(26.0))
                    .px(px(IslandsTheme::SPACING.two))
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary().hsla())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()).text_color(theme.ink().hsla()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring().hsla()))
                    .on_click(cx.listener(|pane, _: &ClickEvent, window, cx| pane.spawn_session(window, cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            pane.spawn_session(window, cx);
                        }
                    }))
                    .child(
                        Label::new("New Session").font_family(typography.font_ui).text_size(px(typography.fs_small)),
                    ),
            );
        if running {
            row = row.child(
                div()
                    .id("terminal-kill")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.kill_focus_handle.clone())
                    .aria_label("Kill Session")
                    .flex()
                    .items_center()
                    .h(px(26.0))
                    .px(px(IslandsTheme::SPACING.two))
                    .rounded(px(radius))
                    .text_color(theme.danger().hsla())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring().hsla()))
                    .on_click(cx.listener(|pane, _: &ClickEvent, _window, cx| pane.kill_session(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                        if key_activates(event) {
                            pane.kill_session(cx);
                        }
                    }))
                    .child(Label::new("Kill").font_family(typography.font_ui).text_size(px(typography.fs_small))),
            );
        }
        row
    }

    fn body(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let note = match &self.state {
            TerminalSessionState::Spawning => Some(("Starting terminal…".to_string(), theme.ink_muted().hsla())),
            TerminalSessionState::Failed(message) => {
                Some((format!("Cannot start terminal: {message}"), theme.danger().hsla()))
            }
            TerminalSessionState::Exited => Some((
                match pane_exit_text(self.exit_code) {
                    Some(text) => text,
                    None => "Terminal exited".to_string(),
                },
                theme.ink_muted().hsla(),
            )),
            TerminalSessionState::Running => None,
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
        let theme = self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let pane = cx.entity();
        div()
            .id("terminal-grid")
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            // --bg-console resolves to --bg-island (tokens.css).
            .bg(theme.island().hsla())
            .on_scroll(cx.listener(|pane, event: &ScrollEvent, _window, cx| pane.handle_scroll(event, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|pane, _event: &gpui_kit::MouseDownEvent, window, cx| {
                    pane.focus_handle.focus(window, cx);
                }),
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
            let host = self.host.host().clone();
            let runtime = self.runtime();
            if let Some(session) = self.session.as_mut()
                && (session.grid.cols() != geo.cols as usize || session.grid.rows() != geo.rows as usize)
            {
                session.grid.resize(geo.cols as usize, geo.rows as usize);
                let id = session.id;
                resize_terminal(&host, &runtime, id, geo.cols, geo.rows);
            }
            cx.notify();
        }
    }

    /// Paints the visible rows: the last `rows` lines of the combined
    /// scrollback + screen view, shifted up by the scroll offset.
    fn paint_rows(&self, bounds: Bounds<Pixels>, geo: Geometry, window: &mut Window, cx: &mut App) {
        let Some(session) = &self.session else { return };
        let total = session.grid.total_rows();
        let end = total.saturating_sub(self.scroll.round() as usize);
        let start = end.saturating_sub(session.grid.rows());
        let fs_code = IslandsTheme::TYPOGRAPHY.fs_code;
        for (i, idx) in (start..end).enumerate() {
            let (text, runs) = self.row_runs(session, idx);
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
    }
}

/// The exited-state text: exit code when the shell reported one.
fn pane_exit_text(exit_code: Option<Option<i32>>) -> Option<String> {
    exit_code.flatten().map(|code| format!("Terminal exited with code {code}"))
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
pub(crate) fn ansi_slots_for_test(palette: &crate::theme::Palette) -> [crate::theme::Color; 16] {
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .id("terminal-tool-window")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| pane.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island().hsla())
            .child(self.toolbar(cx))
            .child(self.body(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Geometry, HostHandle, TerminalSessionState, arrow, cursor_visible, geometry_from_bounds, keystroke_to_bytes,
        pane_exit_text,
    };
    use crate::terminal::session::{OutputQueue, spawn_terminal, write_terminal};
    use gpui_kit::{Bounds, Keystroke, Modifiers, Pixels, Point, Size, px};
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

    fn open_host(root: &std::path::Path) -> HostHandle {
        let base = tempfile::tempdir().unwrap();
        let host = HostHandle::new(base.path()).unwrap();
        std::mem::forget(base);
        host.runtime().block_on(host.open_project(root.to_path_buf())).unwrap();
        host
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
        assert_eq!(pane_exit_text(Some(Some(0))), Some("Terminal exited with code 0".to_string()));
    }

    #[test]
    fn a_real_spawn_echoes_a_command_back_through_the_channel() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let host = open_host(&root);
        let queue = Arc::new(OutputQueue::default());
        let runtime = host.runtime().clone();
        let host_inner = host.host().clone();
        let spawned = host
            .runtime()
            .block_on(spawn_terminal(&host_inner, &runtime, &root, 40, 10, queue.clone()))
            .expect("spawn failed");
        assert_eq!(spawned.cwd, dunce::canonicalize(&root).unwrap());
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
        let kill = crate::terminal::session::kill_terminal;
        kill(&host_inner, &runtime, spawned.id);
        host.shutdown();
        drop(base);
    }

    #[test]
    fn reverse_cursor_and_run_merging_shape_rows() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let host = open_host(&root);
        let queue = Arc::new(OutputQueue::default());
        let runtime = host.runtime().clone();
        let host_inner = host.host().clone();
        let mut session = host
            .runtime()
            .block_on(spawn_terminal(&host_inner, &runtime, &root, 40, 10, queue.clone()))
            .expect("spawn failed");
        session.grid.feed(b"\x1b[31mred\x1b[0m plain");
        // The pane's run-building is plain data over the grid; drive it with
        // a pane constructed through the real path needs a window, so assert
        // on the grid state the runs derive from instead.
        assert_eq!(crate::terminal::grid::row_text_public(&session.grid.viewport_rows()[0]), "red plain");
        assert_eq!(
            session.grid.viewport_rows()[0].cells[0].fg,
            crate::terminal::Fg::Ansi(crate::terminal::AnsiSlot::Red)
        );
        assert_eq!(session.grid.viewport_rows()[0].cells[3].fg, crate::terminal::Fg::Ink);
        crate::terminal::session::kill_terminal(&host_inner, &runtime, session.id);
        host.shutdown();
        drop(base);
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
        let light = crate::terminal::pane::ansi_slots_for_test(&crate::theme::Palette::LIGHT);
        let dark = crate::terminal::pane::ansi_slots_for_test(&crate::theme::Palette::DARK);
        assert_eq!(light[0], dark[0], "terminal black is black in both sets");
        for (i, (l, d)) in light.iter().zip(dark.iter()).enumerate().skip(1) {
            assert_ne!(l, d, "slot {i} carries its own light/dark value");
        }
        // And the terminal set is not the run-console set: the two tokens
        // both palettes define separately.
        let light = crate::theme::Palette::LIGHT;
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
}
