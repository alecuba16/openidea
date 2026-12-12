//! The centered modal overlay frame, the shell port of the reference's
//! Dialog geometry (Dialog.tsx, Dialog.module.css): a full-window
//! backdrop flex-centering a dialog window panel. The shell keeps its
//! scrim (the reference blocks the workbench without dimming it,
//! Dialog.module.css:1-11, because its dialogs are separate windows;
//! the shell has one window, so the scrim is what reads as modal).
//!
//! Window chrome per `.window` (Dialog.module.css:36-40): --radius-dialog
//! corners, 1px --border-dialog hairline frame, --shadow-dialog's
//! three-layer window shadow. The panel caps to the window (`.dialog`
//! max-width/max-height :27-28) so narrow windows keep the centered
//! geometry instead of overflowing.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{BoxShadow, Hsla, Window, px};
use gpui_kit::prelude::*;
use gpui_kit::{InteractiveElement, ParentElement, Styled, div};

/// The backdrop's inset, `.backdrop` padding 24px (Dialog.module.css:9).
pub const BACKDROP_INSET: f32 = 24.0;

/// The `--shadow-dialog` stack (tokens.css:418 light / :833 dark): a
/// 0.5px contact ring, a 24px mid layer and a 72px ambient one. The
/// single shell shadow ink (`--shadow-popup`) carries the layer alphas
/// at the reference's ratios.
fn shadow_stack(theme: &IslandsTheme) -> Vec<BoxShadow> {
    let ink = theme.shadow_popup();
    let ring = Hsla { a: (ink.a * 3.0).min(1.0), ..ink };
    let ambient = Hsla { a: (ink.a * 1.3).min(1.0), ..ink };
    vec![
        BoxShadow::new(px(0.), px(0.), ring).spread_radius(px(0.5)),
        BoxShadow::new(px(0.), px(10.), ink).blur_radius(px(24.)),
        BoxShadow::new(px(0.), px(24.), ambient).blur_radius(px(72.)),
    ]
}

/// The centered dialog window on its scrim (Dialog.tsx:530-634):
/// full-window backdrop, 24px inset, panel clamped to what is left.
/// `height` is the caller's content-sized panel height; None sizes the
/// panel by its content with the same cap.
pub fn dialog_window(
    theme: &IslandsTheme,
    window: &mut Window,
    id: &'static str,
    width: f32,
    height: Option<f32>,
    child: impl IntoElement,
) -> gpui_kit::gpui::AnyElement {
    let vw = window.bounds().size.width.as_f32();
    let vh = window.bounds().size.height.as_f32();
    let max_w = (vw - 2.0 * BACKDROP_INSET).max(0.0);
    let max_h = (vh - 2.0 * BACKDROP_INSET).max(0.0);
    let mut panel = div()
        .id(id)
        .w(px(width.min(max_w)))
        .max_h(px(max_h))
        .flex()
        .flex_col()
        .bg(theme.palette.bg_dialog)
        .border_1()
        .border_color(theme.palette.border_popup)
        .rounded(px(IslandsTheme::RADIUS.dialog))
        .overflow_hidden()
        .shadow(shadow_stack(theme))
        .child(child);
    if let Some(height) = height {
        panel = panel.h(px(height.min(max_h)));
    }
    div()
        .id("dialog-backdrop")
        .absolute()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(BACKDROP_INSET))
        .child(panel)
        .into_any_element()
}

/// The macOS sheet title bar (`.macTitleBar`, Dialog.module.css:140-143):
/// 40px, 16px side padding, semibold fs_ui title, no border of its own.
pub fn dialog_header(theme: &IslandsTheme, id: &'static str, title: &str) -> impl IntoElement {
    let typography = IslandsTheme::TYPOGRAPHY;
    div().id(id).flex().flex_none().items_center().h(px(40.0)).px(px(IslandsTheme::SPACING.four)).child(
        Label::new(title)
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
            .text_color(theme.ink()),
    )
}

/// Clamps a caller's wanted panel height to the window (the same
/// max-height cap `dialog_window` paints), for callers that size list
/// bodies by row counts.
pub fn clamp_height(window: &Window, height: f32) -> f32 {
    let vh = window.bounds().size.height.as_f32();
    height.min((vh - 2.0 * BACKDROP_INSET).max(0.0))
}
