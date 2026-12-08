//! The local-changes review dialog (LocalChangesReviewDialog.tsx:95):
//! the changed files an operation (checkout/merge) would overwrite, a
//! selectable file list with Show Diff and Rollback…, and the decision
//! buttons (Smart/regular proceed vs Don't). The shell port is the
//! blocked-merge/checkout form: the shell has no in-dialog diff chain,
//! so Show Diff routes to the shell's DiffView through the event, and
//! Rollback… routes to the VCS tool window's rollback confirm.
//!
//! Keyboard: up/down move within the file list, Enter opens the diff of
//! the selected row (the TS tree's onActivate), Escape cancels the
//! operation; the footer buttons are tabbable and the decision button
//! is the dialog's default.

use std::path::PathBuf;

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::AnyElement;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Window, div, px};

const LIST_HEIGHT: f32 = 260.0;

/// One affected file: repo-relative display path + absolute path, the
/// `FileRow` shape the VCS tool window already carries.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewFileRow {
    pub rel: String,
    pub path: PathBuf,
}

/// What the operation would do, the TS dialog's `operationText` titles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewKind {
    /// "Git Checkout Problem" (operationText.checkout.title).
    Checkout,
    /// "Git Merge Problem" (operationText.merge.title).
    Merge,
    /// "Local Changes Prevent Merge" (blockedMerge, review-only Close).
    BlockedMerge,
    /// "Subversion Local Changes" (operationText.svnMerge.title).
    SvnMerge,
}

impl ReviewKind {
    fn title_key(self) -> &'static str {
        match self {
            ReviewKind::Checkout => "Git Checkout Problem",
            ReviewKind::Merge => "Git Merge Problem",
            ReviewKind::BlockedMerge => "Local Changes Prevent Merge",
            ReviewKind::SvnMerge => "Subversion Local Changes",
        }
    }

    fn would_overwrite_key(self) -> &'static str {
        match self {
            ReviewKind::SvnMerge => {
                "There are uncommitted local changes in this working copy. Review or roll them back before merging, or continue anyway."
            }
            _ => "would overwrite the local changes in these files",
        }
    }

    fn smart_key(self) -> &'static str {
        match self {
            ReviewKind::Checkout => "Smart Checkout",
            _ => "Smart Merge",
        }
    }

    fn regular_key(self) -> &'static str {
        match self {
            ReviewKind::Checkout => "Checkout",
            _ => "Merge",
        }
    }

    fn cancel_key(self) -> &'static str {
        match self {
            ReviewKind::Checkout => "Don't Checkout",
            _ => "Don't Merge",
        }
    }

    /// reviewOnly (operation === "blockedMerge"): only Close, no decision.
    fn review_only(self) -> bool {
        self == ReviewKind::BlockedMerge
    }
}

/// How the review resolves: the TS `ReviewDecision` (null = cancel) or
/// a per-file action routed to the shell.
#[derive(Clone, Debug, PartialEq)]
pub enum ReviewEvent {
    /// The decision button: proceed anyway (`smart` when files are
    /// listed, else the regular mode). The shell decides what to run.
    Proceed { smart: bool },
    /// Cancel / Escape / the Don't button.
    Cancelled,
    /// Show Diff on a file (the tree's onActivate): open the DiffView.
    ShowDiff { path: PathBuf },
    /// Rollback… on the selected files: route to the rollback confirm.
    Rollback { paths: Vec<PathBuf> },
}

pub struct LocalChangesReviewDialog {
    kind: ReviewKind,
    rows: Vec<ReviewFileRow>,
    selected: Option<PathBuf>,
    event: Option<ReviewEvent>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    list_focus_handle: FocusHandle,
}

impl LocalChangesReviewDialog {
    /// `rows` are the affected local changes (the TS `affected` pairs
    /// flattened); empty rows show the "cleared" form.
    pub fn new(kind: ReviewKind, rows: Vec<ReviewFileRow>, cx: &mut Context<Self>) -> Self {
        let selected = rows.first().map(|row| row.path.clone());
        Self {
            kind,
            rows,
            selected,
            event: None,
            focus_handle: cx.focus_handle(),
            close_focus_handle: cx.focus_handle(),
            list_focus_handle: cx.focus_handle(),
        }
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        match &self.selected {
            Some(path) => vec![path.clone()],
            None => Vec::new(),
        }
    }

    /// Focus lands on the file list first (the TS tree's autofocus).
    pub fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.list_focus_handle, cx);
        cx.notify();
    }

    fn move_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let index = self.rows.iter().position(|row| Some(&row.path) == self.selected.as_ref());
        let next = match index {
            Some(i) => {
                if down {
                    (i + 1).min(self.rows.len() - 1)
                } else {
                    i.saturating_sub(1)
                }
            }
            None => 0,
        };
        self.selected = Some(self.rows[next].path.clone());
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.event = Some(ReviewEvent::Cancelled);
        cx.emit(ReviewEvent::Cancelled);
    }

    fn row(&mut self, row: &ReviewFileRow, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let path = row.path.clone();
        let selected = self.selected.as_ref() == Some(&path);
        div()
            .id(SharedString::from(format!("review-row-{index}")))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .h(px(24.0))
            .px(px(spacing.two))
            .when(selected, |s| s.bg(theme.palette.bg_stripe_hover))
            .when(!selected, |s| s.hover(|s| s.bg(theme.palette.bg_tree_hover)))
            .on_click({
                let path = path.clone();
                cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.selected = Some(path.clone());
                    cx.notify();
                })
            })
            .on_key_down({
                let path = path.clone();
                cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                    if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                        cx.stop_propagation();
                        this.selected = Some(path.clone());
                        cx.emit(ReviewEvent::ShowDiff { path: path.clone() });
                    }
                })
            })
            .child(
                Label::new(row.rel.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
            )
            .into_any_element()
    }
}

impl Focusable for LocalChangesReviewDialog {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<ReviewEvent> for LocalChangesReviewDialog {}

impl Render for LocalChangesReviewDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let blocked = !self.rows.is_empty();
        let title = tx.tx(self.kind.title_key(), &[]).to_string();
        let intro = if blocked {
            tx.tx(self.kind.would_overwrite_key(), &[]).to_string()
        } else {
            tx.tx("The listed local changes are gone. You can retry.", &[]).to_string()
        };
        let close_label = tx.tx("Close", &[]).to_string();
        let proceed_label =
            tx.tx(if blocked { self.kind.smart_key() } else { self.kind.regular_key() }, &[]).to_string();
        let cancel_label = tx.tx(self.kind.cancel_key(), &[]).to_string();
        let diff_label = tx.tx("Show Diff", &[]).to_string();
        let rollback_label = tx.tx("Rollback…", &[]).to_string();
        let empty_label = tx.tx("No files", &[]).to_string();
        let review_only = self.kind.review_only();
        let close_focus = self.close_focus_handle.clone();
        let list_focus = self.list_focus_handle.clone();
        let rows: Vec<ReviewFileRow> = self.rows.clone();
        let mut items: Vec<AnyElement> = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            items.push(self.row(row, index, cx));
        }

        let list = div()
            .id("review-files")
            .flex()
            .flex_col()
            .h(px(LIST_HEIGHT))
            .overflow_y_scroll()
            .px(px(spacing.one))
            .track_focus(&list_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| match event.keystroke.key.as_ref() {
                "escape" => {
                    cx.stop_propagation();
                    this.cancel(cx);
                }
                "down" => {
                    cx.stop_propagation();
                    this.move_selection(true, cx);
                }
                "up" => {
                    cx.stop_propagation();
                    this.move_selection(false, cx);
                }
                _ => {}
            }))
            .when(items.is_empty(), |s| {
                s.child(
                    div().id("review-empty").flex().items_center().h(px(24.0)).px(px(spacing.two)).child(
                        Label::new(empty_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_faint()),
                    ),
                )
            })
            .children(items);

        let footer_left = if review_only {
            None
        } else {
            Some(
                div()
                    .id("review-tools")
                    .flex()
                    .gap(px(spacing.one))
                    .child(
                        div()
                            .id("review-diff")
                            .role(Role::Button)
                            .aria_label(diff_label.clone())
                            .track_focus(&tabbable(cx))
                            .tab_index(0)
                            .h(px(24.0))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                if let Some(path) = this.selected.clone() {
                                    cx.emit(ReviewEvent::ShowDiff { path });
                                }
                            }))
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                    cx.stop_propagation();
                                    window.prevent_default();
                                    if let Some(path) = this.selected.clone() {
                                        cx.emit(ReviewEvent::ShowDiff { path });
                                    }
                                }
                            }))
                            .child(
                                Label::new(diff_label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("review-rollback")
                            .role(Role::Button)
                            .aria_label(rollback_label.clone())
                            .track_focus(&tabbable(cx))
                            .tab_index(0)
                            .h(px(24.0))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                let paths = this.selected_paths();
                                if !paths.is_empty() {
                                    cx.emit(ReviewEvent::Rollback { paths });
                                }
                            }))
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                    cx.stop_propagation();
                                    window.prevent_default();
                                    let paths = this.selected_paths();
                                    if !paths.is_empty() {
                                        cx.emit(ReviewEvent::Rollback { paths });
                                    }
                                }
                            }))
                            .child(
                                Label::new(rollback_label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    ),
            )
        };

        let cancel_button = div()
            .id("review-cancel")
            .role(Role::Button)
            .aria_label(cancel_label.clone())
            .track_focus(&tabbable(cx))
            .tab_index(0)
            .h(px(28.0))
            .px(px(spacing.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .bg(theme.palette.bg_tree_hover)
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.cancel(cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    this.cancel(cx);
                }
            }))
            .child(
                Label::new(cancel_label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            );

        let smart = blocked;
        let proceed_button = if review_only {
            None
        } else {
            Some(
                div()
                    .id("review-proceed")
                    .role(Role::Button)
                    .aria_label(proceed_label.clone())
                    .track_focus(&tabbable(cx))
                    .tab_index(0)
                    .h(px(28.0))
                    .px(px(spacing.three))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                    .bg(theme.accent())
                    .hover(|s| s.opacity(0.9))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _window, cx| {
                        cx.emit(ReviewEvent::Proceed { smart });
                    }))
                    .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _window, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            cx.stop_propagation();
                            cx.emit(ReviewEvent::Proceed { smart });
                        }
                    }))
                    .child(
                        Label::new(proceed_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.palette.fg_on_accent),
                    ),
            )
        };

        let panel = div()
            .id("review-panel")
            .w(px(480.0))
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
                    .id("review-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title)
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id("review-close")
                            .role(Role::Button)
                            .aria_label(close_label.clone())
                            .track_focus(&close_focus)
                            .tab_index(0)
                            .flex()
                            .items_center()
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.cancel(cx)))
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                    cx.stop_propagation();
                                    this.cancel(cx);
                                }
                            }))
                            .child(
                                Label::new(close_label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
            .child(
                div()
                    .id("review-body")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.two))
                    .p(px(spacing.two))
                    .child(
                        div().id("review-intro").child(
                            Label::new(intro)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        ),
                    )
                    .child(list),
            )
            .child(
                div()
                    .id("review-footer")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .py(px(spacing.two))
                    .border_t_1()
                    .border_color(theme.hairline())
                    .when_some(footer_left, |s, left| s.child(left).child(div().id("review-footer-spacer").flex_1()))
                    .child(div().id("review-footer-spacer2").flex_1())
                    .child(cancel_button)
                    .when_some(proceed_button, |s, button| s.child(button)),
            );

        let overlay_focus = self.focus_handle.clone();
        div()
            .id("review-overlay")
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(spacing.four * 2.0))
            .bg(theme.frame().opacity(0.5))
            .track_focus(&overlay_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key.as_str() == "escape" {
                    cx.stop_propagation();
                    this.cancel(cx);
                }
            }))
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_kind_titles_map_the_ts_operation_text() {
        assert_eq!(ReviewKind::Checkout.title_key(), "Git Checkout Problem");
        assert_eq!(ReviewKind::Merge.title_key(), "Git Merge Problem");
        assert_eq!(ReviewKind::BlockedMerge.title_key(), "Local Changes Prevent Merge");
        assert_eq!(ReviewKind::SvnMerge.title_key(), "Subversion Local Changes");
        assert!(ReviewKind::BlockedMerge.review_only());
        assert!(!ReviewKind::Merge.review_only());
    }
}
