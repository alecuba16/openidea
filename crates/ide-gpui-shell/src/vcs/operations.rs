//! VCS Operations quick list (vcs.operations, actions.tsx:467
//! showOperations): the TS popup menus the OPERATIONS array — change and
//! file entries, Git's own, Local History. The shell lists the ids of
//! that array the registry carries, executing them from it so titles and
//! enabled-state stay the registry's; ids the shell has not registered
//! drop out (the same rule the TS list applies to missing actions).

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{
    Context, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseDownEvent, SharedString,
    Window,
};
use gpui_kit::prelude::*;
use gpui_kit::{MouseButton, ParentElement, Render, Styled, div, px};
use ide_gpui::platform::i18n;

/// actions.tsx's OPERATIONS, the ids in order (the shell drops the ones
/// it has not registered).
pub const OPERATIONS: [&str; 16] = [
    "vcs.commit",
    "vcs.rollback",
    "vcs.showHistory",
    "vcs.annotate",
    "vcs.showDiff",
    "vcs.compareWithBranch",
    "vcs.branches",
    "vcs.copyBranchName",
    "vcs.push",
    "vcs.stash",
    "vcs.unstash",
    "vcs.worktrees",
    "vcs.addToVcs",
    "vcs.resolveConflicts",
    "vcs.revertResolved",
    "vcs.localHistory",
];

/// What the popup tells the shell about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OperationsMenuEvent {
    Run(String),
    Closed,
}

impl EventEmitter<OperationsMenuEvent> for OperationsMenu {}

pub struct OperationsMenu {
    theme: IslandsTheme,
    rows: Vec<(String, String)>,
    focus_handle: FocusHandle,
}

impl OperationsMenu {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let registry = ide_gpui::platform::actions::registry(cx);
        let mut rows = Vec::new();
        for id in OPERATIONS {
            if id.is_empty() {
                continue;
            }
            if let Some(title) = registry.with_action(id, |a| a.title()) {
                rows.push((id.to_string(), title));
            }
        }
        Self { theme, rows, focus_handle: cx.focus_handle() }
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }
}

impl Render for OperationsMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id("vcs-operations-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(IslandsTheme::SPACING.four + IslandsTheme::SPACING.two))
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(OperationsMenuEvent::Closed)),
            )
            .on_key_down(cx.listener(|_this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(OperationsMenuEvent::Closed);
                }
            }))
            .child(
                div()
                    .id("vcs-operations-menu")
                    .w(px(320.0))
                    .max_h(px(480.0))
                    .flex()
                    .flex_col()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded_lg()
                    .shadow_lg()
                    .child(
                        div()
                            .id("vcs-operations-header")
                            .px(px(IslandsTheme::SPACING.two))
                            .py(px(IslandsTheme::SPACING.two))
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx("VCS Operations", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .children(self.rows.iter().map(|(id, title)| {
                        let id = id.clone();
                        div()
                            .id(SharedString::from(format!("vcs-operations-row-{id}")))
                            .role(Role::Button)
                            .aria_label(title.clone())
                            .px(px(IslandsTheme::SPACING.two))
                            .py(px(IslandsTheme::SPACING.one))
                            .text_color(theme.ink())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(move |_, _: &gpui_kit::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                cx.emit(OperationsMenuEvent::Run(id.clone()));
                            }))
                            .child(
                                Label::new(title.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            )
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operations_match_the_ts_list_ids() {
        assert_eq!(OPERATIONS.len(), 16);
        assert_eq!(OPERATIONS[0], "vcs.commit");
        assert_eq!(OPERATIONS[10], "vcs.unstash");
        assert_eq!(OPERATIONS[15], "vcs.localHistory");
    }
}
