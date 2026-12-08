//! Title bar strip (TitleBar.tsx, main-window variant): 40px high on the frame
//! colour, project name left in title typography, nothing invented on the right.
//! The window opens with `appears_transparent` (the kit's counterpart of TS's
//! titleBarStyle "Overlay"), so the native traffic lights overlay this strip's
//! left edge; the name sits clear of them.

use crate::platform::theme::Theme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{FontWeight, IntoElement};
use gpui_kit::{InteractiveElement, ParentElement, Styled, div, px};

/// --h-titlebar (DESIGN.md: titlebar with the main toolbar, 40px).
pub const TITLEBAR_HEIGHT: f32 = 40.0;

/// Room for the native macOS traffic lights overlaying the strip's left edge
/// (TitleBar.module.css `.overlay`: padding-left 83px).
#[cfg(target_os = "macos")]
pub const TRAFFIC_LIGHT_CLEARANCE: f32 = 83.0;

/// Renders the strip. `project` is the opened project's name; the right side
/// stays empty until a real widget exists (search, VCS dropdown) to put there.
pub fn title_bar(theme: Theme, project: &str) -> impl IntoElement {
    let typography = Theme::TYPOGRAPHY;
    let spacing = Theme::SPACING;
    let mut bar = div()
        .id("title-bar")
        .flex()
        .flex_none()
        .h(px(TITLEBAR_HEIGHT))
        .items_center()
        .gap(px(spacing.one))
        .px(px(spacing.two + spacing.two));
    // macOS overlay titlebar: the native buttons sit on the strip, so the
    // name starts after them (TS keeps the same 83px clearance).
    #[cfg(target_os = "macos")]
    {
        bar = bar.pl(px(TRAFFIC_LIGHT_CLEARANCE));
    }
    bar.child(
        Label::new(project)
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.ink()),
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
