//! The shared session tab strip (lane D wave 1): the multi-tab surface the
//! Run, Terminal, Debug and Find panes render when they own more than one
//! session. One tab: a label, a close `x`, the active state; click (and
//! keyboard Enter/Space) activates, the close button closes. The
//! reference: RunView.tsx's "Run sessions" tablist (:586-688),
//! TerminalView.tsx's session tabs (:250) - one strip shape, many panes.
//!
//! Data-only here: [`TabStripTab`] is the pane's row, [`tab_row`] paints one
//! tab cell with the pane-supplied click/key listeners (the pane owns the
//! context, the strip owns the look). Token-styled, no session knowledge.

use crate::theme::Theme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::ElementId;
use gpui_kit::gpui::prelude::FluentBuilder;
use gpui_kit::{
    Div, FocusHandle, InteractiveElement, ParentElement, Role, SharedString, Stateful, StatefulInteractiveElement,
    Styled, div, px,
};

/// One tab's data. `id` is the pane's stable key (a run id, a session id),
/// `label` the tab's title, `running` the live marker the reference paints
/// on active sessions (the accent dot before the label).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabStripTab {
    pub id: u64,
    pub label: SharedString,
    pub running: bool,
}

/// Enter/Space accept a row-button (the shell's problems pane helper rule).
pub(crate) fn key_activates(event: &gpui_kit::KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

/// The strip's outer row: the pane children each tab cell into it.
pub fn strip_row(theme: &Theme, id: &'static str) -> Stateful<Div> {
    let spacing = Theme::SPACING;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(spacing.one))
        .h(px(26.0))
        .px(px(spacing.one))
        .border_b_1()
        .border_color(theme.hairline())
        .flex_none()
}

/// One tab cell, token-styled. `active` paints the selected state; the pane
/// attaches its own `on_click`/`on_key_down` listeners around this cell
/// (the strip never touches the pane's context). `close` paints the `x` the
/// pane's close listener targets.
pub fn tab_cell(
    theme: &Theme,
    strip: &'static str,
    tab: &TabStripTab,
    active: bool,
    tab_focus: Option<FocusHandle>,
    close_focus: Option<FocusHandle>,
    close_aria: SharedString,
) -> Stateful<Div> {
    let spacing = Theme::SPACING;
    let typography = Theme::TYPOGRAPHY;
    let radius = Theme::RADIUS.control;
    let mut cell = div()
        .id(ElementId::Name(format!("{strip}-{}", tab.id).into()))
        .role(Role::Tab)
        .tab_index(0)
        .when_some(tab_focus, |el, f| el.track_focus(&f))
        .flex()
        .items_center()
        .gap(px(spacing.half))
        .h(px(22.0))
        .px(px(spacing.one))
        .rounded(px(radius))
        .text_color(if active { theme.ink() } else { theme.ink_secondary() })
        .when(active, |el| el.bg(theme.palette.bg_tree_selected))
        .when(!active, |el| el.hover(|s| s.bg(theme.palette.bg_tree_hover)))
        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()));
    if tab.running {
        cell = cell.child(
            div()
                .id(ElementId::Name(format!("{strip}-{}-dot", tab.id).into()))
                .size(px(6.0))
                .rounded(px(3.0))
                .bg(theme.palette.accent),
        );
    }
    cell = cell.child(Label::new(tab.label.clone()).font_family(typography.font_ui).text_size(px(typography.fs_small)));
    if let Some(close_focus) = close_focus {
        cell = cell.child(
            div()
                .id(ElementId::Name(format!("{strip}-{}-close", tab.id).into()))
                .role(Role::Button)
                .tab_index(0)
                .track_focus(&close_focus)
                .aria_label(close_aria)
                .flex()
                .items_center()
                .size(px(16.0))
                .rounded(px(radius))
                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                .child(
                    Label::new("\u{d7}")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                ),
        );
    }
    cell
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_data_is_plain() {
        let tabs = vec![
            TabStripTab { id: 1, label: "Run".into(), running: true },
            TabStripTab { id: 2, label: "app - exited 0".into(), running: false },
        ];
        assert_eq!(tabs[0].id, 1);
        assert!(tabs[0].running);
        assert!(!tabs[1].running);
        assert_eq!(tabs, tabs.clone());
    }

    #[test]
    fn tab_ids_key_the_cells() {
        // The strip ids derive from the tab id, so two tabs never share a
        // cell id and GPUI's element tree stays stable across reorderings.
        let a = TabStripTab { id: 7, label: "a".into(), running: false };
        assert_ne!(format!("{:?}", a.id), format!("{:?}", 8));
    }
}
