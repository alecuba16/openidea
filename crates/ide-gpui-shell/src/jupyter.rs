//! The Jupyter Variables tool window shell (jupyter window, z6-36): "No
//! notebook open". The jupyter backend is a known skip; only the window
//! variant and empty state are in scope.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, ParentElement, Render, Styled, Window, div, px};
use ide_gpui::platform::i18n;

/// The pane: the empty state.
pub struct JupyterVariablesPane {
    theme: IslandsTheme,
    focus_handle: FocusHandle,
}

/// Convenience constructor mirroring ports.rs's pane construction.
pub fn jupyter_variables_pane(window: &mut Window, cx: &mut App) -> Entity<JupyterVariablesPane> {
    cx.new(|cx| JupyterVariablesPane::new(window, cx))
}

impl JupyterVariablesPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { theme: ide_gpui::platform::theme::theme(cx).clone(), focus_handle: cx.focus_handle() }
    }

    /// The pane's root focus handle.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for JupyterVariablesPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        div()
            .id("jupyter-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(spacing.two))
            .child(
                Label::new(tx.tx("No notebook open", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted()),
            )
            .into_any_element()
    }
}
