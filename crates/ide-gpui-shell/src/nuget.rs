//! The NuGet Packages tool window (dotnet/index.ts:48-56
//! registerToolWindow id "nuget", title "NuGet Packages", anchor
//! "bottom", order 29, component NugetView).
//!
//! NugetView.tsx: a project picker (:107-114 label ".NET project", the
//! empty option "Select a .NET project") and the toolbar buttons
//! "Refresh packages" (:69), "Check for updates" (:72), "Include
//! prereleases" (:81) and "Audit packages" (:84). No dotnet package
//! backend is ported yet: the buttons render inert and the pane keeps
//! its empty state.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Window, div, px,
};
use ide_gpui::platform::i18n;

/// The toolbar's four buttons (NugetView.tsx:69/:72/:81/:84).
pub const NUGET_ACTIONS: &[&str] = &["Refresh packages", "Check for updates", "Include prereleases", "Audit packages"];

/// The pane: project picker and the four inert toolbar buttons.
pub struct NugetPane {
    theme: IslandsTheme,
    focus_handle: FocusHandle,
}

/// Convenience constructor mirroring ports.rs's pane construction.
pub fn nuget_pane(window: &mut Window, cx: &mut App) -> Entity<NugetPane> {
    cx.new(|cx| NugetPane::new(window, cx))
}

impl NugetPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { theme: ide_gpui::platform::theme::theme(cx).clone(), focus_handle: cx.focus_handle() }
    }

    /// The pane's root focus handle.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for NugetPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let tx = i18n::text_catalogs(cx);
        let mut toolbar = div()
            .id("nuget-toolbar")
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .py(px(spacing.one));
        for (index, action) in NUGET_ACTIONS.iter().enumerate() {
            // The four buttons render inert: no dotnet backend answers
            // refresh / update / audit yet, so the click does nothing
            // beyond the button state itself.
            toolbar = toolbar.child(
                div()
                    .id(("nuget-action", index))
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(tx.tx(action, &[]))
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .rounded(px(radius.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(|_: &ClickEvent, _window, _cx| {})
                    .on_key_down(|_: &KeyDownEvent, _window, _cx| {})
                    .child(
                        Label::new(tx.tx(action, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            );
        }
        div()
            .id("nuget-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(
                // The project picker (NugetView.tsx:107-114): the label
                // ".NET project" and the empty option "Select a .NET
                // project"; no project list arrives without the backend.
                div()
                    .id("nuget-project-picker")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .child(
                        Label::new(tx.tx(".NET project", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(tx.tx("Select a .NET project", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    ),
            )
            .child(toolbar)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_lists_the_four_reference_buttons() {
        // NugetView.tsx:69/:72/:81/:84, in the reference's order.
        assert_eq!(NUGET_ACTIONS, &["Refresh packages", "Check for updates", "Include prereleases", "Audit packages"]);
    }
}
