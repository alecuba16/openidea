//! The Profiler tool window shell (profiler window, z6-31): "No profiler
//! snapshots" with the "Profile a run configuration to see where it
//! spends its time." hint and the "Open Snapshot…" action. The profiler
//! backend is a known skip; only the window shell and empty state are in
//! scope.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, ParentElement, Render, Styled, Window, div, px};
use ide_gpui::platform::i18n;

/// The pane: the empty state plus the inert Open Snapshot action.
pub struct ProfilerPane {
    theme: IslandsTheme,
    focus_handle: FocusHandle,
}

/// Convenience constructor mirroring ports.rs's pane construction.
pub fn profiler_pane(window: &mut Window, cx: &mut App) -> Entity<ProfilerPane> {
    cx.new(|cx| ProfilerPane::new(window, cx))
}

impl ProfilerPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { theme: ide_gpui::platform::theme::theme(cx).clone(), focus_handle: cx.focus_handle() }
    }

    /// The pane's root focus handle.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ProfilerPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        div()
            .id("profiler-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(spacing.one))
            .p(px(spacing.two))
            .child(
                Label::new(tx.tx("No profiler snapshots", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted()),
            )
            .child(
                Label::new(tx.tx("Profile a run configuration to see where it spends its time.", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            // Open Snapshot stays inert: no snapshot reader exists yet.
            .child(
                Label::new(tx.tx("Open Snapshot…", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            )
            .into_any_element()
    }
}
