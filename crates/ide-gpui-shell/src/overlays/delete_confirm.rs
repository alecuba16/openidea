//! The Project view's Delete confirm dialog, operations.ts deleteSelection's
//! `confirmChecked`: "Delete '<name>'?", the Trash note, the remembered
//! "Safe delete (with usage search)" checkbox, Cancel / Delete. The tree
//! arms the pending Delete as the modal's backing; the answer drains
//! through the tree's own run_op (the same fs_delete path the inline
//! confirm ran).

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, KeyDownEvent, ParentElement, Render, Role, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::theme;
use std::path::Path;

/// deleteQuestion's title (operations.ts:377-385): the single-path form
/// with or without folder contents, the count form for selections.
pub fn delete_question(cx: &gpui_kit::App, path: &Path, folders: bool) -> String {
    let tx = i18n::text_catalogs(cx);
    let name = display_name(path);
    let key = if folders { "Delete '{name}' and its contents?" } else { "Delete '{name}'?" };
    tx.tx(key, &[("name", name.as_str())]).to_string()
}

/// The path's file name (nameOf), or the whole path when it has none.
fn display_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

/// What the dialog answers the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeleteConfirmEvent {
    /// Delete clicked (or Enter on it): the pending op runs.
    Confirmed,
    /// Cancel, Escape or dialog close: the pending op drops.
    Cancelled,
}

pub struct DeleteConfirmDialog {
    /// confirmChecked's title: "Delete" (operations.ts:518); the
    /// question and the Trash note are the body below it.
    title: String,
    /// The Delete dialog's question (deleteQuestion, operations.ts:377-385).
    question: String,
    /// The Safe delete checkbox's state (SAFE_DELETE_KEY's remembered
    /// value; the port keeps it session-local, an honest gap of the
    /// localStorage persistence).
    safe_delete: bool,
    /// Only file rows offer Safe delete: TS's `searchable` needs
    /// `files.length > 0`, and a folder selection contributes none
    /// (operations.ts:507, SAFE_DELETE_MAX_FILES gates multi-file
    /// selections; the port's tree confirms one row per Delete).
    searchable: bool,
    focus_handle: FocusHandle,
    delete_focus_handle: FocusHandle,
}

impl EventEmitter<DeleteConfirmEvent> for DeleteConfirmDialog {}

const PANEL_WIDTH: f32 = 440.0;
const BUTTON_HEIGHT: f32 = 26.0;

impl DeleteConfirmDialog {
    pub fn new(cx: &mut gpui_kit::App, path: &Path, is_dir: bool) -> Self {
        let question = delete_question(cx, path, is_dir);
        Self {
            title: i18n::text_catalogs(cx).tx("Delete", &[]).to_string(),
            question,
            safe_delete: true,
            searchable: !is_dir,
            focus_handle: cx.focus_handle(),
            delete_focus_handle: crate::tabbable(cx),
        }
    }

    /// Focus lands on Delete, the default button (confirmChecked's ok).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let delete = self.delete_focus_handle.clone();
        window.focus(&delete, cx);
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(DeleteConfirmEvent::Cancelled);
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(DeleteConfirmEvent::Confirmed);
    }

    fn toggle_safe_delete(&mut self, cx: &mut Context<Self>) {
        self.safe_delete = !self.safe_delete;
        cx.notify();
    }

    fn button(
        &mut self,
        id: &'static str,
        label: String,
        accent: bool,
        focus: &FocusHandle,
        confirm: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = focus.clone();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label.clone())
            .track_focus(&focus)
            .tab_index(0)
            .h(px(BUTTON_HEIGHT))
            .px(px(IslandsTheme::SPACING.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .when(accent, |s| s.bg(theme.accent()).text_color(theme.palette.fg_on_accent))
            .when(!accent, |s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
            .hover(|s| if accent { s.opacity(0.9) } else { s.bg(theme.palette.bg_stripe_hover) })
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if confirm {
                    this.confirm(cx);
                } else {
                    this.cancel(cx);
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    if confirm {
                        this.confirm(cx);
                    } else {
                        this.cancel(cx);
                    }
                }
            }))
            .child(Label::new(label))
            .into_any_element()
    }
}

impl Render for DeleteConfirmDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        // confirmChecked's body: deleteQuestion, then the Trash note
        // (operations.ts:519-524, the br carries the second line).
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let delete_label = tx.tx("Delete", &[]).to_string();
        let trash_note = tx.tx("Items are moved to the Trash.", &[]).to_string();
        let checkbox_label = tx.tx("Safe delete (with usage search)", &[]).to_string();
        let panel_title = self.title.clone();
        let panel_question = self.question.clone();
        let safe_delete = self.safe_delete;
        let delete_focus = self.delete_focus_handle.clone();
        let cancel = self.button("delete-confirm-cancel", cancel_label, false, &crate::tabbable(cx), false, cx);
        let delete = self.button("delete-confirm-delete", delete_label, true, &delete_focus, true, cx);
        let checkbox = div()
            .id("delete-confirm-safe-delete")
            .role(Role::CheckBox)
            .aria_label(checkbox_label.clone())
            .aria_toggled(gpui_kit::gpui::accesskit::Toggled::from(safe_delete))
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.toggle_safe_delete(cx)))
            .child(
                div()
                    .id("delete-confirm-safe-delete-box")
                    .w(px(12.0))
                    .h(px(12.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(theme.hairline())
                    .when(safe_delete, |s| s.bg(theme.accent()))
                    .child(Label::new(if safe_delete { "\u{2713}" } else { "" }).text_size(px(9.0))),
            )
            .child(
                Label::new(checkbox_label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            );
        let body = div()
            .id("delete-confirm-body")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .p(px(spacing.two))
            .child(
                Label::new(panel_title)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(panel_question)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(trash_note)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .when(self.searchable, |body| body.child(checkbox));
        let footer = div()
            .id("delete-confirm-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .children(vec![cancel, delete]);

        let panel = div()
            .id("delete-confirm-panel")
            .w(px(PANEL_WIDTH))
            .flex()
            .flex_col()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .overflow_hidden()
            .shadow_lg()
            .child(body)
            .child(footer);

        div()
            .id("delete-confirm-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.cancel(cx);
                }
            }))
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
    use super::*;

    #[test]
    fn the_display_name_is_the_file_name() {
        // nameOf: the quoted form carries the file name, the whole path
        // only for root-less paths.
        assert_eq!(display_name(Path::new("/tmp/build.gradle.kts")), "build.gradle.kts");
        assert_eq!(display_name(Path::new("/")), "/");
    }
}
