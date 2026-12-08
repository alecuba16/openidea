//! Title bar strip (TitleBar.tsx, main-window variant): 40px high on the
//! frame colour, project name left in title typography, the contributed
//! widgets right (mainToolbar.ts's default right group: the Run widget,
//! the Search Everywhere action entry, priority order).
//! The window opens with `appears_transparent` (the kit's counterpart of TS's
//! titleBarStyle "Overlay"), so the native traffic lights overlay this strip's
//! left edge; the name sits clear of them.

use crate::platform::theme::Theme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{App, ClickEvent, FontWeight, IntoElement, Window};
use gpui_kit::{InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, div, px};
use std::rc::Rc;

/// --h-titlebar (DESIGN.md: titlebar with the main toolbar, 40px).
pub const TITLEBAR_HEIGHT: f32 = 40.0;

/// Room for the native macOS traffic lights overlaying the strip's left edge
/// (TitleBar.module.css `.overlay`: padding-left 83px).
#[cfg(target_os = "macos")]
pub const TRAFFIC_LIGHT_CLEARANCE: f32 = 83.0;

/// A click the widget's shell owner runs. GPUI click handlers are plain
/// window/app closures, so the bar stays renderable without a Shell context.
pub type TitlebarClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One right-side widget button: label, optional tooltip, click handler.
/// The TS BarButton's shell counterpart; the chevron flag renders the
/// dropdown affordance after the label (TitleBar.tsx's chevron-down).
pub struct TitlebarWidget {
    pub id: &'static str,
    pub label: String,
    pub tooltip: Option<String>,
    pub chevron: bool,
    pub on_click: TitlebarClick,
}

/// Renders the strip without widgets: the project name alone (the frame
/// used before wave 2). `project` is the opened project's name.
pub fn title_bar(theme: Theme, project: &str) -> impl IntoElement {
    title_bar_with_widgets(theme, project, Vec::new())
}

/// Renders the strip with the right-side widgets, priority order preserved
/// by the caller (mainToolbar.ts resolveToolbar's right list). A widget with
/// an empty label is skipped: the Run widget hides without a selection.
pub fn title_bar_with_widgets(theme: Theme, project: &str, widgets: Vec<TitlebarWidget>) -> impl IntoElement {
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
    bar = bar
        .child(
            Label::new(project)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.ink()),
        )
        .child(div().id("title-bar-spacer").flex_1())
        .child(div().id("title-bar-right").flex().flex_none().items_center().gap(px(spacing.two)).children(
            widgets.into_iter().filter_map(|widget| {
                let label = widget.label;
                if label.is_empty() {
                    return None;
                }
                let tooltip = widget.tooltip;
                let on_click = widget.on_click;
                let mut button = div()
                    .id(widget.id)
                    .role(gpui_kit::gpui::accesskit::Role::Button)
                    .tab_index(0)
                    .h(px(TITLEBAR_HEIGHT - spacing.two - spacing.two))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .rounded(px(Theme::RADIUS.toolbar_button))
                    .hover(|b| b.bg(theme.palette.bg_toolbar_hover))
                    .on_click(move |event: &ClickEvent, window, cx| on_click(event, window, cx));
                if let Some(tip) = tooltip {
                    button = button.aria_label(tip.clone());
                }
                button = button.child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_secondary()),
                );
                Some(if widget.chevron {
                    button
                        .child(
                            Label::new("▾")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                        .into_any_element()
                } else {
                    button.into_any_element()
                })
            }),
        ));
    bar
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titlebar_height_matches_design() {
        assert_eq!(TITLEBAR_HEIGHT, 40.0);
    }
}
