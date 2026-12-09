//! The Coverage tool window shell (coverage window, z6-30): "No coverage
//! data" with the "Run a configuration with coverage to see which lines
//! its tests execute." hint and the two inert actions "Run with
//! Coverage" and "Import a report collected in CI from disk".
//!
//! Port gaps vs src/features/coverage (the suites surface stays out):
//! the suite tree (CoverageView.tsx), the editor gutter contribution
//! (gutter.ts, `coverage.gutter`), the import/manage-reports flows
//! (reports.tsx) and the run-with-coverage executor all need the
//! coverage-suite store the shell does not own; ide-host's ops
//! (coverage_prepare/collect/import) have no consumer yet, so the pane
//! keeps the empty state and the actions stay inert here.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, ParentElement, Render, Styled, Window, div, px};
use ide_gpui::platform::i18n;

/// The pane: the empty state plus the two inert actions.
pub struct CoveragePane {
    theme: IslandsTheme,
    focus_handle: FocusHandle,
}

/// Convenience constructor mirroring ports.rs's pane construction.
pub fn coverage_pane(window: &mut Window, cx: &mut App) -> Entity<CoveragePane> {
    cx.new(|cx| CoveragePane::new(window, cx))
}

impl CoveragePane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { theme: ide_gpui::platform::theme::theme(cx).clone(), focus_handle: cx.focus_handle() }
    }

    /// The pane's root focus handle.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for CoveragePane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        div()
            .id("coverage-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(spacing.one))
            .p(px(spacing.two))
            .child(
                Label::new(tx.tx("No coverage data", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted()),
            )
            .child(
                Label::new(tx.tx("Run a configuration with coverage to see which lines its tests execute.", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            // The two actions (Run with Coverage / Import a report
            // collected in CI from disk) stay inert: no coverage backend
            // runs a configuration with coverage yet.
            .child(
                div()
                    .id("coverage-actions")
                    .flex()
                    .gap(px(spacing.two))
                    .child(
                        Label::new(tx.tx("Run with Coverage", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    )
                    .child(
                        Label::new(tx.tx("Import a report collected in CI from disk", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
            )
            .into_any_element()
    }
}
