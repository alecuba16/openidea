//! Title bar strip (TitleBar.tsx, main-window variant): 40px high on the frame
//! colour, project name left in title typography, nothing invented on the right.
//! This is not a frameless window in the spike, so there are no window controls.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{FontWeight, IntoElement};
use gpui_kit::{InteractiveElement, ParentElement, Styled, div, px};

/// --h-titlebar (DESIGN.md: titlebar with the main toolbar, 40px).
pub const TITLEBAR_HEIGHT: f32 = 40.0;

/// Renders the strip. `project` is the opened project's name; the right side
/// stays empty until a real widget exists (search, VCS dropdown) to put there.
pub fn title_bar(theme: IslandsTheme, project: &str) -> impl IntoElement {
    let typography = IslandsTheme::TYPOGRAPHY;
    let spacing = IslandsTheme::SPACING;
    div()
        .id("title-bar")
        .flex()
        .flex_none()
        .h(px(TITLEBAR_HEIGHT))
        .items_center()
        .gap(px(spacing.one))
        .px(px(spacing.two + spacing.two))
        .child(
            Label::new(project)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.ink().hsla()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titlebar_height_matches_design() {
        assert_eq!(TITLEBAR_HEIGHT, 40.0);
    }
}
