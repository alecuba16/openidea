//! Conflicts dialog, the shell port of the reference's
//! `src/features/vcs/conflictsUi.tsx` `ConflictsDialog` (:219): the
//! stopped operation's conflicted files in two groups (Unresolved, then
//! the resolved leftovers), per-file resolve actions - Accept Yours /
//! Accept Theirs (vcs_accept_conflict_side), Merge (opens the file in
//! the editor pane whose merge toolbar takes over), and Mark resolved -
//! plus the operation's continue control. Enter runs the selected row's
//! merge-open, Escape returns focus to the workbench through the
//! shell's overlay close handler (the goto F2 pattern).

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::AnyElement;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Task, Window, div, px,
};
use ide_gpui::platform::ipc;
use ide_gpui::platform::theme::theme;
use ide_gpui::platform::window::WindowRegistry;
use std::path::PathBuf;

/// How the dialog tells the workbench about progress; the shell closes
/// the overlay on `Closed` and opens the editor on `OpenFile`.
#[derive(Clone, Debug, PartialEq)]
pub enum ConflictsEvent {
    /// Open `path` in the editor pane (the Merge action): the merge
    /// toolbar renders from the buffer's conflict markers.
    OpenFile(PathBuf),
    /// The dialog finished (Escape, close, or all rows resolved) or an
    /// action failed; `message` carries the failure for the shell to show.
    Closed { message: Option<String> },
}

/// One conflict row: the file's repo-relative path and its absolute path.
#[derive(Clone, Debug, PartialEq)]
pub struct ConflictRow {
    pub rel: String,
    pub path: PathBuf,
}

/// The row list in two groups: unresolved conflicts first (Unresolved),
/// then the resolved leftover paths (Resolved), the TS dialog's `rows`
/// (conflictsUi.tsx:259-266).
pub fn rows(unresolved: &[ConflictRow], resolved: &[ConflictRow]) -> Vec<(&'static str, Vec<ConflictRow>)> {
    let mut out = Vec::new();
    if !unresolved.is_empty() {
        out.push(("Unresolved", unresolved.to_vec()));
    }
    if !resolved.is_empty() {
        out.push(("Resolved", resolved.to_vec()));
    }
    out
}

const PANEL_WIDTH: f32 = 560.0;
const LIST_HEIGHT: f32 = 260.0;
const BUTTON_HEIGHT: f32 = 26.0;

pub struct ConflictsDialog {
    unresolved: Vec<ConflictRow>,
    resolved: Vec<ConflictRow>,
    selected: Option<PathBuf>,
    busy: bool,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    _action: Option<Task<()>>,
}

impl EventEmitter<ConflictsEvent> for ConflictsDialog {}

impl ConflictsDialog {
    pub fn new(unresolved: Vec<ConflictRow>, resolved: Vec<ConflictRow>, cx: &mut Context<Self>) -> Self {
        let selected = unresolved.first().or_else(|| resolved.first()).map(|r| r.path.clone());
        Self {
            unresolved,
            resolved,
            selected,
            busy: false,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            _action: None,
        }
    }

    pub fn selected_path(&self) -> Option<&PathBuf> {
        self.selected.as_ref()
    }

    fn flat_rows(&self) -> Vec<&ConflictRow> {
        self.unresolved.iter().chain(self.resolved.iter()).collect()
    }

    /// Enter / double-click on a row (the TS `activate`, conflictsUi.tsx:295):
    /// open the file in the merge editor.
    fn activate(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.selected.clone() {
            cx.stop_propagation();
            cx.emit(ConflictsEvent::OpenFile(path));
        }
    }

    /// Accept Yours / Accept Theirs (vcs_accept_conflict_side, the TS
    /// rows' two accept buttons): the selected file takes the side, then
    /// the row leaves the unresolved list.
    fn accept_side(&mut self, side: ide_vcs::ConflictSide, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(path) = self.selected.clone() else { return };
        if !self.unresolved.iter().any(|r| r.path == path) {
            return; // only unresolved rows have sides to accept
        }
        self.busy = true;
        cx.notify();
        let host = ipc::host(cx);
        self._action = Some(cx.spawn_in(window, async move |this, cx| {
            let result =
                ide_host::ops::vcs::vcs_accept_conflict_side(&host, WindowRegistry::MAIN, vec![path.clone()], side)
                    .await;
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog.busy = false;
                match result {
                    Ok(()) => {
                        if let Some(row) = dialog.unresolved.iter().position(|r| r.path == path) {
                            let row = dialog.unresolved.remove(row);
                            dialog.resolved.push(row);
                        }
                        if dialog.unresolved.is_empty() && dialog.resolved.is_empty() {
                            cx.emit(ConflictsEvent::Closed { message: None });
                        }
                    }
                    Err(e) => {
                        cx.emit(ConflictsEvent::Closed { message: Some(e.to_string()) });
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Mark resolved (vcs_mark_resolved, the merge editor saved its
    /// result): the selected row leaves the unresolved list.
    fn mark_resolved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(path) = self.selected.clone() else { return };
        if !self.unresolved.iter().any(|r| r.path == path) {
            return;
        }
        self.busy = true;
        cx.notify();
        let host = ipc::host(cx);
        self._action = Some(cx.spawn_in(window, async move |this, cx| {
            let result = ide_host::ops::vcs::vcs_mark_resolved(&host, WindowRegistry::MAIN, vec![path.clone()]).await;
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog.busy = false;
                match result {
                    Ok(()) => {
                        if let Some(row) = dialog.unresolved.iter().position(|r| r.path == path) {
                            let row = dialog.unresolved.remove(row);
                            dialog.resolved.push(row);
                        }
                        if dialog.unresolved.is_empty() {
                            cx.emit(ConflictsEvent::Closed { message: None });
                        }
                    }
                    Err(e) => {
                        cx.emit(ConflictsEvent::Closed { message: Some(e.to_string()) });
                    }
                }
                cx.notify();
            });
        }));
    }

    fn move_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        let flat = self.flat_rows();
        if flat.is_empty() {
            return;
        }
        let index = self.selected.as_ref().and_then(|p| flat.iter().position(|r| &r.path == p));
        let next = match index {
            Some(i) => {
                if down {
                    (i + 1).min(flat.len() - 1)
                } else {
                    i.saturating_sub(1)
                }
            }
            None => 0,
        };
        self.selected = Some(flat[next].path.clone());
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_ref() {
            "escape" => {
                cx.stop_propagation();
                cx.emit(ConflictsEvent::Closed { message: None });
            }
            "enter" => {
                cx.stop_propagation();
                self.activate(window, cx);
            }
            "up" => {
                cx.stop_propagation();
                self.move_selection(false, cx);
            }
            "down" => {
                cx.stop_propagation();
                self.move_selection(true, cx);
            }
            _ => {}
        }
    }

    /// Focuses the list so up/down/enter work the moment the dialog opens
    /// (the TS dialog's data-autofocus list).
    pub fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.focus_handle.clone();
        window.focus(&handle, cx);
    }

    fn action_button(
        &mut self,
        id: &'static str,
        label: &str,
        accent: bool,
        disabled: bool,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static + Clone,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on_click_key = on_click.clone();
        let theme = theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = tabbable(cx);
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .track_focus(&focus)
            .tab_index(0)
            .h(px(BUTTON_HEIGHT))
            .px(px(IslandsTheme::SPACING.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .when(accent, |s| {
                s.bg(if disabled { theme.palette.bg_stripe } else { theme.accent() }).text_color(if disabled {
                    theme.ink_faint()
                } else {
                    theme.palette.fg_on_accent
                })
            })
            .when(!accent, |s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
            .when(disabled, |s| s.cursor_not_allowed())
            .hover(|s| {
                if disabled {
                    s
                } else if accent {
                    s.opacity(0.9)
                } else {
                    s.bg(theme.palette.bg_stripe_hover)
                }
            })
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if disabled {
                    return;
                }
                on_click(this, window, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if disabled {
                    return;
                }
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    on_click_key(this, window, cx);
                }
            }))
            .child(Label::new(label))
            .into_any_element()
    }

    fn row(&mut self, row: &ConflictRow, group: &'static str, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let path = row.path.clone();
        let selected = self.selected.as_ref() == Some(&path);
        let group_label = ide_gpui::platform::i18n::text_catalogs(cx)
            .tx(if group == "Unresolved" { "Unresolved" } else { "Resolved" }, &[])
            .to_string();
        div()
            .id(SharedString::from(format!("conflict-row-{group}-{index}")))
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.two))
            .h(px(BUTTON_HEIGHT + 4.0))
            .px(px(IslandsTheme::SPACING.two))
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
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
                cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                        cx.stop_propagation();
                        this.selected = Some(path.clone());
                        this.activate(window, cx);
                    }
                })
            })
            .child(
                Label::new(row.rel.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
            )
            .child(div().id("conflict-row-spacer").flex_1())
            .child(
                Label::new(group_label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            .into_any_element()
    }
}

impl Render for ConflictsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let overlay_focus = self.focus_handle.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let label_conflicts = tx.tx("Conflicts", &[]).to_string();
        let label_close = tx.tx("Close", &[]).to_string();
        let label_unresolved = tx.tx("Unresolved", &[]).to_string();
        let label_resolved = tx.tx("Resolved", &[]).to_string();
        let label_no_conflicts = tx.tx("No merge conflicts", &[]).to_string();
        let mark_label = tx.tx("Mark resolved", &[]).to_string();
        let theirs_label = tx.tx("Accept theirs", &[]).to_string();
        let yours_label = tx.tx("Accept yours", &[]).to_string();
        let merge_label = tx.tx("Merge", &[]).to_string();
        let row_groups: Vec<(&'static str, Vec<ConflictRow>)> = rows(&self.unresolved, &self.resolved);
        let close_focus = self.close_focus_handle.clone();
        let unresolved_empty = self.unresolved.is_empty();
        let selected_unresolved =
            self.selected.as_ref().map(|p| self.unresolved.iter().any(|r| &r.path == p)).unwrap_or(false);

        let groups = div()
            .id("conflicts-list")
            .flex()
            .flex_col()
            .h(px(LIST_HEIGHT))
            .overflow_y_scroll()
            .px(px(spacing.two))
            .children({
                let mut items: Vec<AnyElement> = Vec::new();
                for (group, group_rows) in &row_groups {
                    let group_label =
                        if *group == "Unresolved" { label_unresolved.clone() } else { label_resolved.clone() };
                    items.push(
                        div()
                            .id(SharedString::from(format!("conflict-group-{group}")))
                            .py(px(spacing.one))
                            .child(
                                Label::new(group_label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                            .into_any_element(),
                    );
                    for (index, row) in group_rows.iter().enumerate() {
                        items.push(self.row(row, group, index, cx));
                    }
                }
                items
            });

        let merge_disabled = self.selected.is_none();
        let footer = div()
            .id("conflicts-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .child(self.action_button(
                "conflicts-mark-resolved",
                &mark_label,
                false,
                !selected_unresolved,
                |this, window, cx| {
                    this.mark_resolved(window, cx);
                },
                cx,
            ))
            .child(self.action_button(
                "conflicts-accept-theirs",
                &theirs_label,
                false,
                !selected_unresolved,
                |this, window, cx| {
                    this.accept_side(ide_vcs::ConflictSide::Theirs, window, cx);
                },
                cx,
            ))
            .child(self.action_button(
                "conflicts-accept-yours",
                &yours_label,
                false,
                !selected_unresolved,
                |this, window, cx| {
                    this.accept_side(ide_vcs::ConflictSide::Ours, window, cx);
                },
                cx,
            ))
            .child(self.action_button(
                "conflicts-merge",
                &merge_label,
                true,
                merge_disabled,
                |this, window, cx| {
                    this.activate(window, cx);
                },
                cx,
            ));

        let panel = div()
            .id("conflicts-panel")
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
                    .id("conflicts-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(label_conflicts)
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id("conflicts-close")
                            .role(Role::Button)
                            .aria_label(label_close.clone())
                            .track_focus(&close_focus)
                            .tab_index(0)
                            .h(px(BUTTON_HEIGHT))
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
                                cx.emit(ConflictsEvent::Closed { message: None });
                            }))
                            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                    cx.emit(ConflictsEvent::Closed { message: None });
                                }
                            }))
                            .child(
                                Label::new(label_close)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            )
            .child(if unresolved_empty && self.resolved.is_empty() {
                div().id("conflicts-empty").flex().flex_1().items_center().justify_center().child(
                    Label::new(label_no_conflicts)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                )
            } else {
                groups
            })
            .child(footer);

        // Modal overlay: scrim, centered panel, Escape at the root (the
        // goto dialog's pattern, editor/goto_dialog.rs).
        div()
            .id("conflicts-overlay")
            .track_focus(&overlay_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(panel)
    }

    // The overlay root: rendered by the shell's overlay layer (main.rs).
}

#[cfg(test)]
mod tests {
    use super::{ConflictRow, rows};
    use std::path::PathBuf;

    #[test]
    fn rows_groups_unresolved_then_resolved() {
        let unresolved = vec![ConflictRow { rel: "a.txt".into(), path: PathBuf::from("/r/a.txt") }];
        let resolved = vec![ConflictRow { rel: "b.txt".into(), path: PathBuf::from("/r/b.txt") }];
        let groups = rows(&unresolved, &resolved);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "Unresolved");
        assert_eq!(groups[1].0, "Resolved");
    }

    #[test]
    fn empty_rows_render_nothing() {
        assert!(rows(&[], &[]).is_empty());
    }
}
