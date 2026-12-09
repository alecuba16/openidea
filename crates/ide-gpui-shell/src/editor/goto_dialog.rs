//! Goto Line:Column dialog, the port of the React `GotoLineDialog.tsx`
//! (⌘L/⌘G window chrome the workbench owns). The overlay accepts `line`,
//! `line:col` or `line,col` (1-based, JetBrains style) and emits
//! [`GotoLineDialogEvent::GotoRequested`] with 0-based coordinates ready for
//! `EditorPane::goto_position`. Invalid input shows an honest inline error;
//! Enter never emits a fake accept.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;

/// What the dialog tells the workbench about; the shell closes the overlay
/// on either variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GotoLineDialogEvent {
    /// 0-based line and column, ready for `EditorPane::goto_position`.
    GotoRequested(usize, usize),
    /// Escape or the close button.
    Closed,
}

impl EventEmitter<GotoLineDialogEvent> for GotoLineDialog {}

/// Parses `line`, `line:col` or `line,col` (1-based, whitespace tolerated,
/// the React `parseLineCol` contract) into 0-based coordinates. A column
/// without a line, zero, negative or garbage input is `None`; a line without
/// a column keeps column 1 (0-based col 0).
pub fn parse_line_col(text: &str) -> Option<(usize, usize)> {
    let text = text.trim();
    let (line, col) = match text.split_once([':', ',']) {
        Some((line, col)) => (line, col),
        None => (text, ""),
    };
    if col.contains([':', ',']) {
        return None;
    }
    let line: usize = line.trim().parse().ok()?;
    let col: usize = if col.trim().is_empty() { 1 } else { col.trim().parse().ok()? };
    if line == 0 || col == 0 {
        return None;
    }
    Some((line - 1, col - 1))
}

/// Panel width, the React dialog's 340px.
const PANEL_WIDTH: f32 = 340.0;
const INPUT_HEIGHT: f32 = 26.0;

pub struct GotoLineDialog {
    input: Entity<InputState>,
    /// Total document line count for the "of N lines" hint; rendered only
    /// when the caller knows it.
    total_lines: Option<usize>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
}

impl GotoLineDialog {
    /// `total_lines` is the "of N lines" context the React reference does not
    /// show but the coordinator asked for; pass `None` when the document is
    /// unknown and the hint is omitted.
    pub fn new(
        total_lines: Option<usize>,
        initial: Option<(usize, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Prefill with the current 0-based position, like the React dialog's
        // `${status.line + 1}:${status.col + 1}`.
        let prefill = initial.map(|(line, col)| format!("{}:{}", line + 1, col + 1)).unwrap_or_default();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            // GotoLineDialog.tsx:57: the empty-input placeholder spells the
            // accepted form, `line[:column]`.
            state.set_placeholder(i18n::text_catalogs(cx).tx("line[:column]", &[]).to_string(), window, cx);
            state.set_value(prefill, window, cx);
            state
        });
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();

        Self {
            input,
            total_lines,
            focus_handle: cx.focus_handle(),
            // The close button is a DOM control, a tab stop in the reference
            // (Dialog's buttons, GotoLineDialog.tsx:40-43); the input owns its
            // own tab behavior.
            close_focus_handle: tabbable(cx),
        }
    }

    fn current_value(&self, cx: &Context<Self>) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Enter on valid input: emits the 0-based target and lets the shell
    /// close the overlay. Invalid input emits nothing; the inline error
    /// already says why.
    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let text = self.current_value(cx);
        if let Some((line, col)) = parse_line_col(&text) {
            cx.emit(GotoLineDialogEvent::GotoRequested(line, col));
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            // The dialog owns the key: it closes and consumes it, the same
            // stop the settings overlay's esc handler does. Without this the
            // keystroke reports unhandled through real dispatch after the
            // dialog is already gone.
            cx.stop_propagation();
            cx.emit(GotoLineDialogEvent::Closed);
        }
    }

    /// Focuses the input so the dialog is keyboard-operable the moment it
    /// opens, like the React dialog's data-autofocus.
    /// Selects the whole prefill (the React dialog's select(),
    /// GotoLineDialog.tsx input autoFocus + select) so a typed digit
    /// replaces `line:col` instead of landing after it: dispatch_input
    /// replaces the platform-reported selected range, and a fresh InputState
    /// leaves the caret at the end of the set value (base state.rs
    /// set_value/reset_selection), which made `3` append to `1:6` and parse
    /// as line 1. Same selection the kit's own search panel seeds
    /// (search.rs selects the query on open).
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| {
            state.focus(window, cx);
            let len = state.value().len();
            state.set_selected_range(0..len, cx);
        });
    }

    /// The note under the input: the accepted-form hint when the input is
    /// invalid (danger color), the "of N lines" hint when known, nothing
    /// otherwise. GotoLineDialog.tsx has no invalid note text of its own
    /// (only the red border); the hint reuses the dialog's own catalog key
    /// so the wording matches the reference.
    fn note(&self, invalid: bool, cx: &App) -> Option<(String, bool)> {
        if invalid {
            return Some((i18n::text_catalogs(cx).tx("line[:column]", &[]).to_string(), true));
        }
        self.total_lines.map(|n| {
            // One key per plural variant, C1's find conventions; no TS sibling
            // carries the "of" prefix, so the hint keeps the port wording.
            // key/params stay literal here so the stale scan keeps both keys
            // counted as used; the tx runs at render, matching the dialog's
            // per-render note build.
            let (key, params): (&str, Vec<(&str, String)>) =
                if n == 1 { ("of 1 line", Vec::new()) } else { ("of {n} lines", vec![("n", n.to_string())]) };
            let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
            let text = i18n::text_catalogs(cx).tx(key, &borrowed);
            (text, false)
        })
    }

    fn panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let text = self.current_value(cx);
        let parsed = parse_line_col(&text);
        let invalid = !text.is_empty() && parsed.is_none();
        let note = self.note(invalid, cx);
        let close_focus = self.close_focus_handle.clone();
        div()
            .id("goto-line-panel")
            .w(px(PANEL_WIDTH))
            .flex()
            .flex_col()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .overflow_hidden()
            .shadow_lg()
            .child(
                div()
                    .id("goto-line-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Go to Line:Column", &[]))
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id("goto-line-close")
                            .role(Role::Button)
                            .aria_label(i18n::text_catalogs(cx).tx("Close goto line dialog", &[]))
                            .track_focus(&close_focus)
                            .tab_index(0)
                            .h(px(INPUT_HEIGHT))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(GotoLineDialogEvent::Closed)))
                            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                    cx.emit(GotoLineDialogEvent::Closed);
                                }
                            }))
                            .focus_visible(|s| {
                                s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring())
                            })
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx("Close", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            )
            .child(
                div()
                    .id("goto-line-body")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .p(px(spacing.two))
                    .child(
                        div()
                            .id("goto-line-label")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink())
                            .child(Label::new(i18n::text_catalogs(cx).tx("Line and column", &[]))),
                    )
                    .child(
                        div()
                            .id("goto-line-input-wrap")
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key == "enter" {
                                    this.submit(window, cx);
                                }
                            }))
                            .child(
                                Input::new(&self.input)
                                    .h(px(INPUT_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                    )
                    .children(note.map(|(text, is_error)| {
                        div()
                            .id(SharedString::from(if is_error {
                                "goto-line-error".to_string()
                            } else {
                                "goto-line-hint".to_string()
                            }))
                            .child(
                                Label::new(text)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(if is_error { theme.danger() } else { theme.ink_faint() }),
                            )
                    })),
            )
    }
}

impl Render for GotoLineDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        // Modal overlay: frame scrim, centered panel, the settings window's
        // pattern. Escape closes at the root; the panel keeps its own
        // focusable controls.
        div()
            .id("goto-line-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(self.panel(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::parse_line_col;

    #[test]
    fn plain_line_parses_to_zero_based_line_and_default_col() {
        assert_eq!(parse_line_col("42"), Some((41, 0)));
        assert_eq!(parse_line_col("1"), Some((0, 0)));
    }

    #[test]
    fn line_col_pairs_parse_with_colon_or_comma_and_whitespace() {
        assert_eq!(parse_line_col("12:34"), Some((11, 33)));
        assert_eq!(parse_line_col("12,34"), Some((11, 33)));
        assert_eq!(parse_line_col(" 12 : 34 "), Some((11, 33)));
    }

    #[test]
    fn invalid_input_is_none_not_a_fake_accept() {
        // Empty, zero, negative, garbage, col without line, double separators.
        assert_eq!(parse_line_col(""), None);
        assert_eq!(parse_line_col("0"), None);
        assert_eq!(parse_line_col("42:0"), None);
        assert_eq!(parse_line_col("-3"), None);
        assert_eq!(parse_line_col("abc"), None);
        assert_eq!(parse_line_col(":34"), None);
        assert_eq!(parse_line_col(",34"), None);
        assert_eq!(parse_line_col("12:34:56"), None);
        assert_eq!(parse_line_col("12..3"), None);
    }
}
