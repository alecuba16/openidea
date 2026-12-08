//! Paste-from-History dialog, the shell port of
//! `src/editor/core/view/PasteHistoryDialog.tsx`: the in-app clipboard
//! ring (`src/editor/core/clipboardHistory.ts`, MAX 30 entries, newest
//! first, an equal entry moves up instead of repeating) as a list; Enter
//! or click inserts the entry at the caret through the pane's kit editor
//! (`EditorState::insert`), Delete removes it. The ring is shared
//! process state (the TS module is a window singleton); the shell hands
//! the pane's recorded entries in and gets the pick back as an event.
//! Escape closes without pasting (the goto F2 focus pattern on close).

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Window, div, px,
};
use ide_gpui::platform::theme::theme;

/// The TS ring's cap (`MAX_CLIPBOARD_ENTRIES`, clipboardHistory.ts:15).
pub const MAX_CLIPBOARD_ENTRIES: usize = 30;

/// One ring entry: text plus whether the copy was linewise.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipboardEntry {
    pub text: String,
    pub linewise: bool,
}

/// Adds `text` on top; an existing equal entry moves up instead of
/// repeating; the cap trims the tail (`recordClipboard`,
/// clipboardHistory.ts:22). Pure, unit-testable.
pub fn record(entries: &mut Vec<ClipboardEntry>, text: &str, linewise: bool) {
    if text.is_empty() && !linewise {
        return;
    }
    entries.retain(|e| e.text != text);
    entries.insert(0, ClipboardEntry { text: text.to_string(), linewise });
    entries.truncate(MAX_CLIPBOARD_ENTRIES);
}

/// Removes the given texts (`removeClipboardEntries`,
/// clipboardHistory.ts:45).
pub fn remove(entries: &mut Vec<ClipboardEntry>, texts: &[String]) {
    entries.retain(|e| !texts.contains(&e.text));
}

/// The preview label of an entry: the first line, truncated, with the
/// entry count of lines when it spans more (the TS dialog's row label).
pub fn preview(entry: &ClipboardEntry) -> String {
    let first = entry.text.lines().next().unwrap_or("");
    let truncated: String = first.chars().take(60).collect();
    let lines = entry.text.lines().count();
    if lines > 1 { format!("{truncated} … ({lines})") } else { truncated.to_string() }
}

/// How the dialog tells the workbench it is done; the shell closes the
/// overlay on both variants and restores focus.
#[derive(Clone, Debug, PartialEq)]
pub enum PasteHistoryEvent {
    /// Enter or click: insert this entry at the caret.
    Picked(ClipboardEntry),
    /// Escape or close. A removed entry still reports Picked-free close;
    /// the shell re-syncs the ring from `entries_snapshot`.
    Closed,
}

const PANEL_WIDTH: f32 = 420.0;
const LIST_HEIGHT: f32 = 240.0;
const ROW_HEIGHT: f32 = 28.0;

pub struct PasteHistoryDialog {
    entries: Vec<ClipboardEntry>,
    selected: usize,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
}

impl EventEmitter<PasteHistoryEvent> for PasteHistoryDialog {}

impl PasteHistoryDialog {
    pub fn new(entries: Vec<ClipboardEntry>, cx: &mut Context<Self>) -> Self {
        Self { entries, selected: 0, focus_handle: cx.focus_handle(), close_focus_handle: tabbable(cx) }
    }

    /// The current ring after in-dialog removes, for the shell to sync
    /// back on close.
    pub fn entries_snapshot(&self) -> &[ClipboardEntry] {
        &self.entries
    }

    fn pick(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.entries.get(self.selected).cloned() {
            cx.stop_propagation();
            cx.emit(PasteHistoryEvent::Picked(entry));
        }
    }

    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        if self.entries.is_empty() {
            return;
        }
        self.entries.remove(self.selected);
        if self.selected >= self.entries.len() {
            self.selected = self.entries.len().saturating_sub(1);
        }
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_ref() {
            "escape" => {
                cx.stop_propagation();
                cx.emit(PasteHistoryEvent::Closed);
            }
            "enter" => {
                cx.stop_propagation();
                self.pick(window, cx);
            }
            "up" => {
                cx.stop_propagation();
                self.selected = self.selected.saturating_sub(1);
                cx.notify();
            }
            "down" => {
                cx.stop_propagation();
                self.selected = (self.selected + 1).min(self.entries.len().saturating_sub(1));
                cx.notify();
            }
            "backspace" | "delete" => {
                cx.stop_propagation();
                self.remove_selected(cx);
            }
            _ => {}
        }
    }

    /// Focuses the list so up/down/enter/delete work the moment the dialog
    /// opens (the TS dialog's autofocus list, PasteHistoryDialog.tsx:57).
    pub fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.focus_handle.clone();
        window.focus(&handle, cx);
    }
}

impl Render for PasteHistoryDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let close_focus = self.close_focus_handle.clone();

        let list = if self.entries.is_empty() {
            div().id("paste-history-empty").flex().flex_1().items_center().justify_center().child(
                Label::new(tx.tx("No entries in the clipboard history", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
            )
        } else {
            div()
                .id("paste-history-list")
                .flex()
                .flex_col()
                .h(px(LIST_HEIGHT))
                .overflow_y_scroll()
                .px(px(spacing.two))
                .children(self.entries.iter().enumerate().map(|(index, entry)| {
                    let selected = index == self.selected;
                    let text = preview(entry);
                    div()
                        .id(SharedString::from(format!("paste-history-row-{index}")))
                        .flex()
                        .items_center()
                        .h(px(ROW_HEIGHT))
                        .px(px(spacing.two))
                        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                        .when(selected, |s| s.bg(theme.palette.bg_stripe_hover))
                        .when(!selected, |s| s.hover(|s| s.bg(theme.palette.bg_tree_hover)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.selected = index;
                            cx.notify();
                            let entry = this.entries.get(index).cloned();
                            if let Some(entry) = entry {
                                cx.stop_propagation();
                                cx.emit(PasteHistoryEvent::Picked(entry));
                            }
                        }))
                        .child(
                            Label::new(text)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
                        )
                }))
        };

        let panel = div()
            .id("paste-history-panel")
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
                    .id("paste-history-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(tx.tx("Paste from History", &[]))
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id("paste-history-close")
                            .role(Role::Button)
                            .aria_label(tx.tx("Close", &[]).to_string())
                            .track_focus(&close_focus)
                            .tab_index(0)
                            .h(px(ROW_HEIGHT - 2.0))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| {
                                s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring())
                            })
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(PasteHistoryEvent::Closed);
                            }))
                            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                    cx.emit(PasteHistoryEvent::Closed);
                                }
                            }))
                            .child(
                                Label::new(tx.tx("Close", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            )
            .child(list);

        div()
            .id("paste-history-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::{ClipboardEntry, preview, record, remove};

    fn entry(text: &str) -> ClipboardEntry {
        ClipboardEntry { text: text.into(), linewise: false }
    }

    #[test]
    fn record_moves_equal_entry_up() {
        let mut entries = vec![entry("a"), entry("b")];
        record(&mut entries, "b", false);
        assert_eq!(entries, vec![entry("b"), entry("a")]);
    }

    #[test]
    fn record_trims_to_cap() {
        let mut entries = Vec::new();
        for i in 0..super::MAX_CLIPBOARD_ENTRIES + 5 {
            record(&mut entries, &format!("e{i}"), false);
        }
        assert_eq!(entries.len(), super::MAX_CLIPBOARD_ENTRIES);
        assert_eq!(entries[0].text, format!("e{}", super::MAX_CLIPBOARD_ENTRIES + 4));
    }

    #[test]
    fn record_skips_empty_text() {
        let mut entries = Vec::new();
        record(&mut entries, "", false);
        assert!(entries.is_empty());
    }

    #[test]
    fn remove_drops_matching_texts() {
        let mut entries = vec![entry("a"), entry("b"), entry("c")];
        remove(&mut entries, &["b".into()]);
        assert_eq!(entries, vec![entry("a"), entry("c")]);
    }

    #[test]
    fn preview_marks_multiline_count() {
        let entry = ClipboardEntry { text: "one\ntwo\nthree".into(), linewise: false };
        assert!(preview(&entry).ends_with("(3)"));
    }
}
