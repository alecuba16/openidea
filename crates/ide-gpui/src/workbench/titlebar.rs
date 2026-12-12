//! Title bar strip (TitleBar.tsx, main-window variant): 40px high on the
//! frame colour, project name left in title typography with its avatar
//! tile, the contributed widgets right (mainToolbar.ts's default right
//! group: the Run widget, the Search Everywhere action entry, priority
//! order).
//! The window opens with `appears_transparent` (the kit's counterpart of TS's
//! titleBarStyle "Overlay"), so the native traffic lights overlay this strip's
//! left edge; the name sits clear of them.

use crate::platform::theme::Theme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::linear_color_stop;
use gpui_kit::gpui::linear_gradient;
use gpui_kit::gpui::{App, ClickEvent, FontWeight, Hsla, IntoElement, Window};
use gpui_kit::{InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, div, px};
use std::rc::Rc;

/// --h-titlebar (DESIGN.md: titlebar with the main toolbar, 40px).
pub const TITLEBAR_HEIGHT: f32 = 40.0;

/// --titlebar-pad-top: the bar's top inset (TitleBar.module.css `.bar`).
pub const TITLEBAR_PAD_TOP: f32 = 2.0;

/// --toolbar-item-gap: the gap between the bar's flex items.
pub const TOOLBAR_ITEM_GAP: f32 = 10.0;

/// Room for the native macOS traffic lights overlaying the strip's left edge
/// (TitleBar.module.css `.overlay`: padding-left 83px).
#[cfg(target_os = "macos")]
pub const TRAFFIC_LIGHT_CLEARANCE: f32 = 83.0;

/// --project-color-N count (tokens.css: RecentProject.ColorN slots, 1-based).
pub const PROJECT_COLOR_COUNT: usize = 9;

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

/// projectColor.ts projectColorIndex: stable 1-based slot for a name.
fn project_color_index(name: &str) -> usize {
    let mut h: i32 = 0;
    for b in name.bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as i32);
    }
    (h.unsigned_abs() as usize % PROJECT_COLOR_COUNT) + 1
}

/// projectColor.ts projectInitials (IDEA AvatarUtils.initials): two
/// camel-case capitals, else the first letters of the first and last
/// words, else one letter. "MyProject" -> "MP", "py-demo" -> "PD",
/// "idea" -> "I".
pub fn project_initials(name: &str) -> String {
    let text = name.trim();
    let camel = camel_initials(text);
    if camel.chars().count() == 2 {
        return camel;
    }
    for separators in [" ", ",", "-", "_", ".", "`'\""] {
        let words: Vec<&str> = text.split(|c| separators.contains(c)).filter(|w| !w.is_empty()).collect();
        if words.len() >= 2 {
            let first = words[0].chars().next().unwrap_or('?');
            let last = words[words.len() - 1].chars().next().unwrap_or('?');
            return [first, last].iter().map(|c| c.to_uppercase().collect::<String>()).collect();
        }
    }
    if camel.is_empty() { "?".to_string() } else { camel }
}

/// First letter plus the next capital of the leading word.
fn camel_initials(text: &str) -> String {
    let word: String = text
        .chars()
        .skip_while(|c| !(c.is_alphanumeric() || *c == '_'))
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let mut chars = word.chars();
    let Some(first) = chars.next() else { return String::new() };
    let capital = chars.find(|c| c.is_uppercase());
    let mut out: String = first.to_uppercase().collect();
    if let Some(c) = capital {
        out.extend(c.to_uppercase());
    }
    out
}

/// The avatar's gradient ends (projectColor.ts FALLBACK map): the theme
/// slot tokens are the same hues in both Islands themes, so the semantic
/// palette carries them.
fn project_gradient(theme: &Theme, name: &str) -> (Hsla, Hsla) {
    let p = &theme.palette;
    match project_color_index(name) {
        1 => (p.number, p.danger),
        2 => (p.warning, p.type_),
        3 => (p.success, p.vcs_added),
        4 => (p.info, p.link),
        5 => (p.accent, p.annotation),
        6 => (p.danger, p.annotation),
        7 => (p.annotation, p.accent),
        8 => (p.success, p.info),
        _ => (p.vcs_added, p.success),
    }
}

/// The project widget's gradient avatar tile (TitleBar.module.css `.avatar`:
/// 20px, --radius-small, 135deg --project-color to --project-color-end, mono
/// initials at fs-ui on --fg-button-primary; ProjectBadge.tsx ProjectAvatar).
pub fn project_avatar(theme: Theme, name: &str) -> impl IntoElement {
    let typography = Theme::TYPOGRAPHY;
    let (from, to) = project_gradient(&theme, name);
    div()
        .id("titlebar-avatar")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded(px(Theme::RADIUS.small))
        .bg(linear_gradient(135.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0)))
        .child(
            Label::new(project_initials(name))
                .font_family(typography.font_mono)
                .text_size(px(typography.fs_ui))
                .font_weight(FontWeight::NORMAL)
                .text_color(theme.palette.fg_button_primary),
        )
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
        // TitleBar.module.css `.bar`: --titlebar-pad-top top, 10px left
        // (macOS traffic lights take 83 instead), 8px right.
        .pt(px(TITLEBAR_PAD_TOP))
        .pr(px(spacing.two))
        .pl(px(10.0))
        // --toolbar-item-gap.
        .gap(px(TOOLBAR_ITEM_GAP));
    // macOS overlay titlebar: the native buttons sit on the strip, so the
    // name starts after them (TS keeps the same 83px clearance).
    #[cfg(target_os = "macos")]
    {
        bar = bar.pl(px(TRAFFIC_LIGHT_CLEARANCE));
    }
    bar = bar
        .child(
            div()
                .id("titlebar-project")
                .flex()
                .flex_none()
                .items_center()
                // BarButton variant="title": --toolbar-dropdown-gap.
                .gap(px(spacing.one + spacing.half))
                .child(project_avatar(theme.clone(), project))
                .child(
                    Label::new(project)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.ink()),
                ),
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

    #[test]
    fn project_initials_match_idea_avatar_utils() {
        // projectInitials cases from projectColor.ts.
        assert_eq!(project_initials("MyProject"), "MP");
        assert_eq!(project_initials("py-demo"), "PD");
        assert_eq!(project_initials("idea"), "I");
        assert_eq!(project_initials("my project"), "MP");
        assert_eq!(project_initials("a_b"), "AB");
        assert_eq!(project_initials(""), "?");
        assert_eq!(project_initials("  "), "?");
    }

    #[test]
    fn project_color_index_is_stable_and_in_range() {
        assert_eq!(project_color_index("proj"), project_color_index("proj"));
        assert!((1..=PROJECT_COLOR_COUNT).contains(&project_color_index("any name")));
    }
}
