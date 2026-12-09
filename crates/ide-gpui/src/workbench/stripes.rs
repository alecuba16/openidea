//! Tool window stripes (ToolWindows.tsx stripe bars): narrow vertical button
//! strips on the frame, flanking the editor column. One real slot for the
//! spike: Project. Other tool windows have no backing feature yet, so they are
//! omitted rather than faked.

use crate::platform::theme::Theme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{AnyElement, FontWeight, IntoElement};
use gpui_kit::{
    ClickEvent, Div, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, div, px,
};
use std::rc::Rc;

/// Spike stripe width (DESIGN.md: 58px with names; 40px narrow per the brief).
pub const STRIPE_WIDTH: f32 = 40.0;
/// Stripe button height, .stripeNamed min-height rhythm.
const BUTTON_HEIGHT: f32 = 44.0;

/// A stripe slot. Only slots whose tool window is real exist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StripeSlot {
    pub id: &'static str,
    pub label: &'static str,
}

/// The left stripe's only real slot: the Project tool window, whose island
/// is live in the shell.
pub fn project_slot() -> StripeSlot {
    StripeSlot { id: "project", label: "Project" }
}

/// The right stripe's first real slot: the Agents tool window (index.ts:149
/// registerToolWindow id "agents", anchor right, order 0.5).
pub fn agents_slot() -> StripeSlot {
    StripeSlot { id: "agents", label: "Agents" }
}

/// The right stripe's second real slot: the Notifications tool window
/// (activate.ts:98 registerToolWindow id "notifications", anchor right).
pub fn notifications_slot() -> StripeSlot {
    StripeSlot { id: "notifications", label: "Notifications" }
}

/// The right stripe's Maven slot (build-tools/index.ts:194's "maven"
/// tool window, anchor right).
pub fn maven_slot() -> StripeSlot {
    StripeSlot { id: "maven", label: "Maven" }
}

/// Whether `slot` is the active tool window. The Project island is docked
/// permanently in the spike, so it is active by construction; the Agents
/// window reports the shell's right-slot state instead.
pub fn is_active(slot: &StripeSlot) -> bool {
    slot.id == "project"
}

/// Keyboard activation for a stripe button, the tree's Enter rule: Enter or
/// space activates, anything else is left alone.
pub fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

/// Shared click/key activation so both input paths run the same action.
type Activate = Rc<dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)>;

/// The slot a click/key activation refers to, or none when the stripe has no
/// such slot (honest: unknown ids activate nothing).
pub fn slot_by_id(id: &str) -> Option<StripeSlot> {
    match id {
        "project" => Some(project_slot()),
        "agents" => Some(agents_slot()),
        "notifications" => Some(notifications_slot()),
        "maven" => Some(maven_slot()),
        _ => None,
    }
}

/// Renders the Project stripe button. IDEA stripe states: muted at rest, hover
/// wash, Workbench Blue fill with island-coloured content when active. The
/// label carries the slot (the icon set is a later port); the button is a tab
/// stop with its own focus handle, so it is keyboard reachable.
pub fn project_stripe_button(
    theme: Theme,
    focus: &FocusHandle,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> Stateful<Div> {
    let on_activate: Activate = Rc::new(on_activate);
    let click_activate = on_activate.clone();
    let key_activate = on_activate.clone();
    let typography = Theme::TYPOGRAPHY;
    let radius = Theme::RADIUS.toolbar_button;
    let slot = project_slot();
    let active = is_active(&slot);
    let mut button = div()
        .id("stripe-project")
        .track_focus(focus)
        .tab_index(0)
        .w(px(STRIPE_WIDTH))
        .min_h(px(BUTTON_HEIGHT))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .rounded(px(radius))
        .on_click(move |_: &ClickEvent, window, cx| click_activate(window, cx))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if key_activates(event) {
                key_activate(window, cx);
            }
        })
        .child(
            Label::new(slot.label)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_tiny))
                .font_weight(FontWeight::SEMIBOLD),
        );
    if active {
        button = button.bg(theme.accent()).text_color(theme.island());
    } else {
        button = button
            .text_color(theme.ink_muted())
            .hover(|s| s.bg(theme.palette.bg_stripe_hover).text_color(theme.ink_secondary()));
    }
    // Focus visible: the accent wash on the button, keyboard-only (DESIGN.md
    // focus ring; a true 2px outline is a kit/style gap to report).
    button.focus_visible(|s| {
        s.bg(theme.palette.bg_stripe_hover).text_color(theme.ink()).border_1().border_color(theme.focus_ring())
    })
}

/// Renders the Agents stripe button (right stripe). Same states as the
/// Project button; `active` and the badge come from the shell's right-slot
/// state (useBadge: needsInput/interrupted/unread count, index.ts:163).
pub fn agents_stripe_button(
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<usize>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> Stateful<Div> {
    stripe_slot_button(agents_slot(), theme, focus, active, badge, on_activate)
}

/// Any right-stripe slot rendered as a stripe button: Agents and
/// Notifications share the same states and badge rule.
fn stripe_slot_button(
    slot: StripeSlot,
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<usize>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> Stateful<Div> {
    let on_activate: Activate = Rc::new(on_activate);
    let click_activate = on_activate.clone();
    let key_activate = on_activate.clone();
    let typography = Theme::TYPOGRAPHY;
    let radius = Theme::RADIUS.toolbar_button;
    let mut button = div()
        .id(format!("stripe-{}", slot.id))
        .track_focus(focus)
        .tab_index(0)
        .w(px(STRIPE_WIDTH))
        .min_h(px(BUTTON_HEIGHT))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .rounded(px(radius))
        .on_click(move |_: &ClickEvent, window, cx| click_activate(window, cx))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if key_activates(event) {
                key_activate(window, cx);
            }
        })
        .child(
            Label::new(slot.label)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_tiny))
                .font_weight(FontWeight::SEMIBOLD),
        );
    if let Some(n) = badge {
        button = button.child(
            Label::new(n.to_string())
                .font_family(typography.font_mono)
                .text_size(px(typography.fs_tiny))
                .text_color(if active { theme.island() } else { theme.accent() }),
        );
    }
    if active {
        button = button.bg(theme.accent()).text_color(theme.island());
    } else {
        button = button
            .text_color(theme.ink_muted())
            .hover(|s| s.bg(theme.palette.bg_stripe_hover).text_color(theme.ink_secondary()));
    }
    button.focus_visible(|s| {
        s.bg(theme.palette.bg_stripe_hover).text_color(theme.ink()).border_1().border_color(theme.focus_ring())
    })
}

/// The left stripe column: the Project button at the top, frame-transparent
/// below (.stripe sits on the frame colour).
pub fn left_stripe(
    theme: Theme,
    focus: &FocusHandle,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    let spacing = Theme::SPACING;
    div()
        .id("left-stripe")
        .w(px(STRIPE_WIDTH))
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(spacing.one))
        .pt(px(spacing.half))
        .child(project_stripe_button(theme, focus, on_activate))
        .into_any_element()
}

/// The right stripe column: the Agents button at the top (the spike's first
/// right-anchored tool window), frame-transparent below like the left.
pub fn right_stripe(
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<usize>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    right_stripe_with_notifications(theme, focus, active, badge, on_activate, false, None, |_window, _cx| {})
}

/// The full right stripe: the Agents button plus, when the Notifications
/// tool window exists, a Notifications button with its own active state,
/// unread-count badge and activation handler.
#[allow(clippy::too_many_arguments)]
pub fn right_stripe_with_notifications(
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<usize>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    notifications_active: bool,
    notifications_badge: Option<usize>,
    on_notifications_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    right_stripe_with_maven(
        theme,
        focus,
        active,
        badge,
        on_activate,
        notifications_active,
        notifications_badge,
        on_notifications_activate,
        false,
        |_window, _cx| {},
    )
}

/// The full right stripe including the Maven tool window's button.
#[allow(clippy::too_many_arguments)]
fn right_stripe_with_maven(
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<usize>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    notifications_active: bool,
    notifications_badge: Option<usize>,
    on_notifications_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    maven_active: bool,
    on_maven_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    let spacing = Theme::SPACING;
    div()
        .id("right-stripe")
        .w(px(STRIPE_WIDTH))
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(spacing.one))
        .pt(px(spacing.half))
        .child(agents_stripe_button(theme.clone(), focus, active, badge, on_activate))
        .child(stripe_slot_button(
            notifications_slot(),
            theme.clone(),
            focus,
            notifications_active,
            notifications_badge,
            on_notifications_activate,
        ))
        .child(stripe_slot_button(maven_slot(), theme, focus, maven_active, None, on_maven_activate))
        .into_any_element()
}

/// The full right stripe's Maven extension: [`right_stripe_with_notifications`]
/// plus the Maven button with its own active state and activation handler.
#[allow(clippy::too_many_arguments)]
pub fn right_stripe_with_build_tools(
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<usize>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    notifications_active: bool,
    notifications_badge: Option<usize>,
    on_notifications_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    maven_active: bool,
    on_maven_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    right_stripe_with_maven(
        theme,
        focus,
        active,
        badge,
        on_activate,
        notifications_active,
        notifications_badge,
        on_notifications_activate,
        maven_active,
        on_maven_activate,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_slot_is_the_only_real_slot() {
        let slot = project_slot();
        assert_eq!(slot.id, "project");
        assert_eq!(slot.label, "Project");
        assert!(is_active(&slot));
    }

    #[test]
    fn agents_slot_joins_the_right_stripe() {
        let slot = agents_slot();
        assert_eq!(slot.id, "agents");
        assert_eq!(slot.label, "Agents");
        assert!(!is_active(&slot)); // active state is the shell's, not the slot's
    }

    #[test]
    fn unknown_slot_ids_activate_nothing() {
        assert_eq!(slot_by_id("project"), Some(project_slot()));
        assert_eq!(slot_by_id("agents"), Some(agents_slot()));
        assert_eq!(slot_by_id("terminal"), None);
        assert_eq!(slot_by_id("vcs"), None);
        assert_eq!(slot_by_id("run"), None);
    }

    #[test]
    fn stripe_width_is_narrow_per_brief() {
        assert_eq!(STRIPE_WIDTH, 40.0);
    }
}
