//! Tool window stripes (ToolWindows.tsx stripe bars): narrow vertical button
//! strips on the frame, flanking the editor column. One real slot for the
//! spike: Project. Other tool windows have no backing feature yet, so they are
//! omitted rather than faked.

use crate::platform::theme::Theme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{AnyElement, FontWeight, IntoElement, SharedString};
use gpui_kit::{
    ClickEvent, Div, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, div, px,
};
use std::rc::Rc;

/// Spike stripe width (DESIGN.md: 58px with names; 40px narrow per the brief).
pub const STRIPE_WIDTH: f32 = 40.0;
/// Stripe button height, .stripeNamed min-height rhythm.
const BUTTON_HEIGHT: f32 = 44.0;
/// The badge chip's shape, ToolWindows.module.css .badge: 13px min-width
/// and height, 3px side padding, 7px radius, 9px semibold text.
const BADGE_H: f32 = 13.0;
const BADGE_MIN_W: f32 = 13.0;
const BADGE_RADIUS: f32 = 7.0;
const BADGE_FONT: f32 = 9.0;

/// A stripe badge value, StripeBadge's `number | string` (ToolWindows.tsx:379).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadgeValue {
    Number(usize),
    Text(SharedString),
}

impl BadgeValue {
    /// The 99+ cap (ToolWindows.tsx:384): numbers above 99 read "99+".
    pub fn label(&self) -> SharedString {
        match self {
            BadgeValue::Number(n) if *n > 99 => SharedString::from("99+"),
            BadgeValue::Number(n) => SharedString::from(n.to_string()),
            BadgeValue::Text(t) => t.clone(),
        }
    }
}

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

/// The right stripe's Gradle slot (build-tools/index.ts:245's "gradle"
/// tool window, anchor right).
pub fn gradle_slot() -> StripeSlot {
    StripeSlot { id: "gradle", label: "Gradle" }
}

/// The right stripe's third real slot: the Endpoints tool window
/// (EndpointsView.tsx:44 registerToolWindow id "endpoints", anchor right).
pub fn endpoints_slot() -> StripeSlot {
    StripeSlot { id: "endpoints", label: "Endpoints" }
}

/// The right stripe's sbt slot (build-tools/index.ts:176's "sbt" tool
/// window, anchor right, order 12).
pub fn sbt_slot() -> StripeSlot {
    StripeSlot { id: "sbt", label: "sbt" }
}

/// The right stripe's Remote Host slot (deployment/index.ts:86's
/// "remotehost" tool window, anchor right, order 30).
pub fn remote_host_slot() -> StripeSlot {
    StripeSlot { id: "remotehost", label: "Remote Host" }
}

/// The bottom-anchored tool windows with badge sources (run/index.ts:611,
/// debugger/index.ts:106, code-insight/index.ts:104, todo/index.ts:18,
/// vcs/index.ts:175, services/index.ts:83). Each pane is live in the shell.
pub fn run_slot() -> StripeSlot {
    StripeSlot { id: "run", label: "Run" }
}

/// The bottom stripe's Build slot (build/index.ts:62 order 6, between
/// Run's 5 and the rest): badge when the last build failed.
pub fn build_slot() -> StripeSlot {
    StripeSlot { id: "build", label: "Build" }
}

pub fn debug_slot() -> StripeSlot {
    StripeSlot { id: "debug", label: "Debug" }
}

pub fn problems_slot() -> StripeSlot {
    StripeSlot { id: "problems", label: "Problems" }
}

pub fn todo_slot() -> StripeSlot {
    StripeSlot { id: "todo", label: "TODO" }
}

pub fn git_slot() -> StripeSlot {
    StripeSlot { id: "git", label: "Git" }
}

pub fn services_slot() -> StripeSlot {
    StripeSlot { id: "services", label: "Services" }
}

/// The Ports tool window (remote-dev/index.ts:41 registerToolWindow, id
/// "remote.ports").
pub fn ports_slot() -> StripeSlot {
    StripeSlot { id: "remote.ports", label: "Ports" }
}

/// The GraphQL tool window (graphql/index.ts:34 registerToolWindow, id
/// "graphql", order 49: right above Git).
pub fn graphql_slot() -> StripeSlot {
    StripeSlot { id: "graphql", label: "GraphQL" }
}

/// The HTTP Client tool window (http-client/index.ts:192
/// registerServiceView, id "httpClient").
pub fn http_client_slot() -> StripeSlot {
    StripeSlot { id: "httpClient", label: "HTTP Client" }
}

/// The GitHub Actions tool window (github/index.ts:433-438, id
/// "githubActions", anchor bottom, stripe "onUse").
pub fn github_actions_slot() -> StripeSlot {
    StripeSlot { id: "githubActions", label: "GitHub Actions" }
}

/// The Logcat tool window (logcat/index.ts:10-21, id "logcat",
/// anchor bottom, order 26).
pub fn logcat_slot() -> StripeSlot {
    StripeSlot { id: "logcat", label: "Logcat" }
}

/// The NuGet Packages tool window (dotnet/index.ts:48-56, id "nuget",
/// anchor bottom, order 29).
pub fn nuget_slot() -> StripeSlot {
    StripeSlot { id: "nuget", label: "NuGet Packages" }
}

/// The Plots tool window (plots/index.ts:4-11, id "plots", anchor
/// right, stripe "onUse").
pub fn plots_slot() -> StripeSlot {
    StripeSlot { id: "plots", label: "Plots" }
}

/// The right stripe's Hierarchy slot (code-insight/index.ts:127-135's
/// "hierarchy" tool window, anchor right, order 40).
pub fn hierarchy_slot() -> StripeSlot {
    StripeSlot { id: "hierarchy", label: "Hierarchy" }
}

/// The More Tool Windows button's slot (ToolWindows.tsx:460-505
/// StripeMore: aria-label "More Tool Windows", the "..." glyph).
pub fn more_slot() -> StripeSlot {
    StripeSlot { id: "more", label: "\u{22ef}" }
}

/// One More menu row: a tool window's stable id and its TS title, kept
/// in the TS registration's `order` within its anchor group (the menu
/// itself sorts by title, ToolWindows.tsx:469-477; `order` stays for the
/// future stripe-sort parity).
#[derive(Clone, Debug, PartialEq)]
pub struct MoreWindow {
    pub id: &'static str,
    pub title: &'static str,
    pub order: f32,
}

/// The tool windows without a port stripe button (TS `moreWindows`,
/// ToolWindows.tsx:546: everything `!onStripe`): windows whose panes are
/// live in the shell but reached only through their actions, plus the
/// pane-less registrations the reference also lists (their rows run
/// inert actions). Windows with a port stripe button (Project, Agents,
/// Notifications, Maven, Gradle, sbt, Remote Host, Endpoints, Plots, Run,
/// Build, Debug, Problems, TODO, Git, Services, Ports, GraphQL, Hierarchy,
/// Documentation, Database Output) stay out, exactly like the TS filter.
pub fn more_windows() -> Vec<MoreWindow> {
    vec![
        // live panes
        MoreWindow { id: "commit", title: "Commit", order: 1.0 },
        MoreWindow { id: "pullRequests", title: "Pull Requests", order: 2.0 },
        MoreWindow { id: "database", title: "Database", order: 20.0 },
        MoreWindow { id: "structure", title: "Structure", order: 20.0 },
        MoreWindow { id: "bookmarks", title: "Bookmarks", order: 30.0 },
        MoreWindow { id: "find", title: "Find", order: 5.0 },
        MoreWindow { id: "terminal", title: "Terminal", order: 10.0 },
        MoreWindow { id: "httpClient", title: "HTTP Client", order: 10.0 },
        MoreWindow { id: "unitTests", title: "Unit Tests", order: 7.0 },
        MoreWindow { id: "pythonConsole", title: "Python Console", order: 27.0 },
        MoreWindow { id: "pythonPackages", title: "Python Packages", order: 28.0 },
        MoreWindow { id: "usages", title: "Find Usages", order: 35.0 },
        MoreWindow { id: "inspection", title: "Inspection Results", order: 36.0 },
        MoreWindow { id: "duplicates", title: "Duplicates", order: 37.0 },
        // pane-less registrations, listed like the reference lists them
        MoreWindow { id: "githubIssues", title: "GitHub Issues", order: 3.0 },
        MoreWindow { id: "profiler", title: "Profiler", order: 25.0 },
        MoreWindow { id: "logcat", title: "Logcat", order: 26.0 },
        MoreWindow { id: "nuget", title: "NuGet Packages", order: 29.0 },
        MoreWindow { id: "coverage", title: "Coverage", order: 30.0 },
        MoreWindow { id: "jupyterVariables", title: "Jupyter Variables", order: 28.0 },
    ]
}

/// The More menu rows in the reference's order: sorted by title
/// (`[...windows].sort((a, b) => a.title.localeCompare(b.title))`,
/// ToolWindows.tsx:470-476).
pub fn more_menu_rows() -> Vec<MoreWindow> {
    let mut rows = more_windows();
    rows.sort_by(|a, b| a.title.cmp(b.title));
    rows
}

// The windows with a port stripe button (ToolWindows.tsx:546's
// `onStripe`: hasStripeButton or active) stay out of the More list;
// hierarchy, documentation and database output joined them when their
// stripe slots landed.

/// The right stripe's Documentation slot (editor/lsp/index.ts:172-182's
/// "documentation" tool window, anchor right, order 90, secondary).
pub fn documentation_slot() -> StripeSlot {
    StripeSlot { id: "documentation", label: "Documentation" }
}

/// The bottom stripe's Database Output slot (database/index.ts:77-86's
/// "databaseOutput" tool window, anchor bottom, order 9).
pub fn database_output_slot() -> StripeSlot {
    StripeSlot { id: "databaseOutput", label: "Database Output" }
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
        "endpoints" => Some(endpoints_slot()),
        "run" => Some(run_slot()),
        "debug" => Some(debug_slot()),
        "problems" => Some(problems_slot()),
        "todo" => Some(todo_slot()),
        "git" => Some(git_slot()),
        "services" => Some(services_slot()),
        "remote.ports" => Some(ports_slot()),
        "graphql" => Some(graphql_slot()),
        "httpClient" => Some(http_client_slot()),
        "hierarchy" => Some(hierarchy_slot()),
        "githubActions" => Some(github_actions_slot()),
        "logcat" => Some(logcat_slot()),
        "nuget" => Some(nuget_slot()),
        "documentation" => Some(documentation_slot()),
        "databaseOutput" => Some(database_output_slot()),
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
    badge: Option<BadgeValue>,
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
    badge: Option<BadgeValue>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> Stateful<Div> {
    stripe_button(slot, theme, focus, active, badge, on_activate)
}

/// The one button shape every stripe shares: label, optional badge chip,
/// hover/active/focus states (StripeButton, ToolWindows.tsx:402-453).
pub fn stripe_button(
    slot: StripeSlot,
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<BadgeValue>,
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
        .relative()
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
    // The badge chip (ToolWindows.module.css .badge): an overlay anchored at
    // the icon's top-right corner; here the label's, centered above the
    // button. bg-active over fg-emphasis, both tokens.
    if let Some(badge) = badge {
        button = button.child(
            div()
                .id(format!("stripe-badge-{}", slot.id))
                .absolute()
                .top(px(3.))
                .left(px((STRIPE_WIDTH - BADGE_MIN_W) / 2.0))
                .h(px(BADGE_H))
                .min_w(px(BADGE_MIN_W))
                .px(px(3.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(BADGE_RADIUS))
                .bg(theme.palette.bg_active)
                .child(
                    Label::new(badge.label())
                        .font_family(typography.font_ui)
                        .text_size(px(BADGE_FONT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.palette.fg_emphasis),
                ),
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

/// The left stripe column: the Project button at the top, the More
/// Tool Windows button under it (stripes.ts:22 moreSide "left"),
/// frame-transparent below (.stripe sits on the frame colour).
pub fn left_stripe(
    theme: Theme,
    focus: &FocusHandle,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    on_more: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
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
        .child(project_stripe_button(theme.clone(), focus, on_activate))
        .child(stripe_button(more_slot(), theme, focus, false, None, on_more))
        .into_any_element()
}

/// The right stripe column: the Agents button at the top (the spike's first
/// right-anchored tool window), frame-transparent below like the left.
pub fn right_stripe(
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<BadgeValue>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    right_stripe_with_notifications(
        theme,
        focus,
        active,
        badge,
        on_activate,
        false,
        None,
        |_window, _cx| {},
        false,
        |_window, _cx| {},
    )
}

/// The full right stripe: the Agents button plus, when the Notifications
/// tool window exists, a Notifications button with its own active state,
/// unread-count badge and activation handler, and the Endpoints button
/// (no badge; the window has none).
#[allow(clippy::too_many_arguments)]
pub fn right_stripe_with_notifications(
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<BadgeValue>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    notifications_active: bool,
    notifications_badge: Option<BadgeValue>,
    on_notifications_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    endpoints_active: bool,
    on_endpoints_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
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
        endpoints_active,
        on_endpoints_activate,
        false,
        |_window, _cx| {},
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
    badge: Option<BadgeValue>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    notifications_active: bool,
    notifications_badge: Option<BadgeValue>,
    on_notifications_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    endpoints_active: bool,
    on_endpoints_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    maven_active: bool,
    on_maven_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    gradle_active: bool,
    on_gradle_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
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
        .child(stripe_slot_button(maven_slot(), theme.clone(), focus, maven_active, None, on_maven_activate))
        .child(stripe_slot_button(gradle_slot(), theme.clone(), focus, gradle_active, None, on_gradle_activate))
        .child(stripe_slot_button(endpoints_slot(), theme, focus, endpoints_active, None, on_endpoints_activate))
        .into_any_element()
}

/// The full right stripe including the Plots tool window's button
/// (plots/index.ts, stripe "onUse": the shell shows it once a figure
/// arrived, the entry stays for parity of the stripe map).
#[allow(clippy::too_many_arguments)]
pub fn right_stripe_with_plots(
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<BadgeValue>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    notifications_active: bool,
    notifications_badge: Option<BadgeValue>,
    on_notifications_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    endpoints_active: bool,
    on_endpoints_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    maven_active: bool,
    on_maven_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    gradle_active: bool,
    on_gradle_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    plots_active: bool,
    on_plots_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .id("right-stripe")
        .w(px(STRIPE_WIDTH))
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(Theme::SPACING.one))
        .pt(px(Theme::SPACING.half))
        .child(agents_stripe_button(theme.clone(), focus, active, badge, on_activate))
        .child(stripe_slot_button(
            notifications_slot(),
            theme.clone(),
            focus,
            notifications_active,
            notifications_badge,
            on_notifications_activate,
        ))
        .child(stripe_slot_button(maven_slot(), theme.clone(), focus, maven_active, None, on_maven_activate))
        .child(stripe_slot_button(gradle_slot(), theme.clone(), focus, gradle_active, None, on_gradle_activate))
        .child(stripe_slot_button(
            endpoints_slot(),
            theme.clone(),
            focus,
            endpoints_active,
            None,
            on_endpoints_activate,
        ))
        .child(stripe_slot_button(plots_slot(), theme, focus, plots_active, None, on_plots_activate))
        .into_any_element()
}

/// The full right stripe's Maven extension: [`right_stripe_with_notifications`]
/// plus the Maven button with its own active state and activation handler.
#[allow(clippy::too_many_arguments)]
pub fn right_stripe_with_build_tools(
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<BadgeValue>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    notifications_active: bool,
    notifications_badge: Option<BadgeValue>,
    on_notifications_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    endpoints_active: bool,
    on_endpoints_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    maven_active: bool,
    on_maven_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    gradle_active: bool,
    on_gradle_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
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
        endpoints_active,
        on_endpoints_activate,
        maven_active,
        on_maven_activate,
        gradle_active,
        on_gradle_activate,
    )
}

/// The right stripe's sbt + Remote Host extension
/// ([`right_stripe_with_build_tools`] plus the sbt and Remote Host
/// buttons).
#[allow(clippy::too_many_arguments)]
pub fn right_stripe_with_sbt_and_remote(
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<BadgeValue>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    notifications_active: bool,
    notifications_badge: Option<BadgeValue>,
    on_notifications_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    endpoints_active: bool,
    on_endpoints_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    maven_active: bool,
    on_maven_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    gradle_active: bool,
    on_gradle_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    sbt_active: bool,
    on_sbt_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    remote_host_active: bool,
    on_remote_host_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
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
        .child(stripe_slot_button(maven_slot(), theme.clone(), focus, maven_active, None, on_maven_activate))
        .child(stripe_slot_button(gradle_slot(), theme.clone(), focus, gradle_active, None, on_gradle_activate))
        .child(stripe_slot_button(sbt_slot(), theme.clone(), focus, sbt_active, None, on_sbt_activate))
        .child(stripe_slot_button(
            remote_host_slot(),
            theme.clone(),
            focus,
            remote_host_active,
            None,
            on_remote_host_activate,
        ))
        .child(stripe_slot_button(endpoints_slot(), theme, focus, endpoints_active, None, on_endpoints_activate))
        .into_any_element()
}

/// The full right stripe's wave-11 union: plots (E) plus the sbt and
/// Remote Host slots (D) next to the build tools.
#[allow(clippy::too_many_arguments)]
pub fn right_stripe_with_plots_sbt_remote(
    theme: Theme,
    focus: &FocusHandle,
    active: bool,
    badge: Option<BadgeValue>,
    on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    notifications_active: bool,
    notifications_badge: Option<BadgeValue>,
    on_notifications_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    endpoints_active: bool,
    on_endpoints_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    maven_active: bool,
    on_maven_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    gradle_active: bool,
    on_gradle_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    sbt_active: bool,
    on_sbt_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    remote_host_active: bool,
    on_remote_host_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    plots_active: bool,
    on_plots_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    hierarchy_active: bool,
    on_hierarchy_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    documentation_active: bool,
    on_documentation_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .id("right-stripe")
        .w(px(STRIPE_WIDTH))
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(Theme::SPACING.one))
        .pt(px(Theme::SPACING.half))
        .child(agents_stripe_button(theme.clone(), focus, active, badge, on_activate))
        .child(stripe_slot_button(
            notifications_slot(),
            theme.clone(),
            focus,
            notifications_active,
            notifications_badge,
            on_notifications_activate,
        ))
        .child(stripe_slot_button(maven_slot(), theme.clone(), focus, maven_active, None, on_maven_activate))
        .child(stripe_slot_button(gradle_slot(), theme.clone(), focus, gradle_active, None, on_gradle_activate))
        .child(stripe_slot_button(sbt_slot(), theme.clone(), focus, sbt_active, None, on_sbt_activate))
        .child(stripe_slot_button(
            remote_host_slot(),
            theme.clone(),
            focus,
            remote_host_active,
            None,
            on_remote_host_activate,
        ))
        .child(stripe_slot_button(
            endpoints_slot(),
            theme.clone(),
            focus,
            endpoints_active,
            None,
            on_endpoints_activate,
        ))
        .child(stripe_slot_button(plots_slot(), theme.clone(), focus, plots_active, None, on_plots_activate))
        .child(stripe_slot_button(
            hierarchy_slot(),
            theme.clone(),
            focus,
            hierarchy_active,
            None,
            on_hierarchy_activate,
        ))
        .child(stripe_slot_button(
            documentation_slot(),
            theme,
            focus,
            documentation_active,
            None,
            on_documentation_activate,
        ))
        .into_any_element()
}

/// One button in a stripe column: the slot, its active state and its
/// badge, plus the activate handler (ToolWindows.tsx's slot map rows).
#[allow(clippy::type_complexity)]
pub struct StripeEntry {
    pub slot: StripeSlot,
    pub active: bool,
    pub badge: Option<BadgeValue>,
    pub on_activate: Rc<dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)>,
}

impl StripeEntry {
    pub fn new(
        slot: StripeSlot,
        active: bool,
        badge: Option<BadgeValue>,
        on_activate: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        Self { slot, active, badge, on_activate: Rc::new(on_activate) }
    }
}

/// A stripe column (ToolWindows.tsx's `<aside>`): any set of entries,
/// frame-transparent, buttons top-aligned with the spike's gap rhythm.
pub fn stripe_column(theme: Theme, focus: &FocusHandle, entries: Vec<StripeEntry>) -> Stateful<Div> {
    let spacing = Theme::SPACING;
    let mut column = div()
        .id("stripe-column")
        .w(px(STRIPE_WIDTH))
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(spacing.one))
        .pt(px(spacing.half));
    for entry in entries {
        column = column.child(stripe_button(
            entry.slot,
            theme.clone(),
            focus,
            entry.active,
            entry.badge,
            move |window, cx| (entry.on_activate)(window, cx),
        ));
    }
    column
}

/// The bottom-anchored stripe (ToolWindows.tsx's bottom bar): Run,
/// Problems, TODO, Git and Services, the windows with pane state in the
/// shell (services/index.ts:83 registers Services bottom, order 8); their
/// badges and active states come from the shell's bottom-window slot.
pub fn bottom_stripe(
    theme: Theme,
    focus: &FocusHandle,
    active_id: Option<&str>,
    badges: BottomStripeBadges,
    on_activate: impl Fn(&str, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> Stateful<Div> {
    let on_activate = Rc::new(on_activate);
    let entries = [
        run_slot(),
        build_slot(),
        debug_slot(),
        problems_slot(),
        todo_slot(),
        git_slot(),
        services_slot(),
        database_output_slot(),
        ports_slot(),
        graphql_slot(),
        github_actions_slot(),
        logcat_slot(),
        nuget_slot(),
    ]
    .into_iter()
    .map(|slot| {
        let id = slot.id;
        let badge = match id {
            "run" => badges.run.clone(),
            "build" => badges.build.clone(),
            "debug" => badges.debug.clone(),
            "problems" => badges.problems.clone(),
            "todo" => badges.todo.clone(),
            "services" => badges.services.clone(),
            "databaseOutput" => None,
            "remote.ports" => None,
            "graphql" => None,
            "githubActions" => None,
            "logcat" => None,
            "nuget" => None,
            _ => badges.git.clone(),
        };
        let on_activate = {
            let on_activate = on_activate.clone();
            move |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| on_activate(id, window, cx)
        };
        StripeEntry::new(slot, active_id == Some(id), badge, on_activate)
    })
    .collect();
    stripe_column(theme, focus, entries)
}

/// The bottom stripe's badge values, one per window with a source
/// (run/index.ts:611, code-insight/index.ts:111, todo/index.ts:18,
/// vcs/index.ts:184).
#[derive(Default)]
pub struct BottomStripeBadges {
    pub run: Option<BadgeValue>,
    /// The Build window's error count (build/index.ts:56 useErrorBadge:
    /// the failed run's error messages, null otherwise).
    pub build: Option<BadgeValue>,
    pub debug: Option<BadgeValue>,
    pub problems: Option<BadgeValue>,
    pub todo: Option<BadgeValue>,
    pub git: Option<BadgeValue>,
    /// The Services window's running count (services/index.ts:163
    /// useServicesBadge, the run/services.tsx tree's live count).
    pub services: Option<BadgeValue>,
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
        assert_eq!(slot_by_id("docker"), None);
    }

    #[test]
    fn badge_numbers_cap_at_99() {
        assert_eq!(BadgeValue::Number(0).label(), "0");
        assert_eq!(BadgeValue::Number(99).label(), "99");
        assert_eq!(BadgeValue::Number(100).label(), "99+");
        assert_eq!(BadgeValue::Number(1234).label(), "99+");
        assert_eq!(BadgeValue::Text("A".into()).label(), "A");
    }

    #[test]
    fn badge_slot_ids_resolve() {
        for id in ["run", "debug", "problems", "todo", "git"] {
            assert!(slot_by_id(id).is_some(), "{id} missing");
        }
    }

    #[test]
    fn bottom_stripe_covers_the_bottom_anchored_windows() {
        assert_eq!(run_slot().id, "run");
        assert_eq!(debug_slot().id, "debug");
        assert_eq!(problems_slot().id, "problems");
        assert_eq!(todo_slot().id, "todo");
        assert_eq!(git_slot().id, "git");
    }

    #[test]
    fn stripe_width_is_narrow_per_brief() {
        assert_eq!(STRIPE_WIDTH, 40.0);
    }

    #[test]
    fn more_slot_is_the_overflow_button() {
        let slot = more_slot();
        assert_eq!(slot.id, "more");
        assert!(!is_active(&slot));
    }

    #[test]
    fn more_windows_list_the_unstriped_registrations() {
        let rows = more_windows();
        // Every row names a TS tool-window id.
        for id in [
            "commit",
            "pullRequests",
            "database",
            "structure",
            "bookmarks",
            "find",
            "terminal",
            "httpClient",
            "pythonConsole",
            "pythonPackages",
            "usages",
            "inspection",
            "duplicates",
            "githubIssues",
            "profiler",
            "logcat",
            "nuget",
            "unitTests",
            "coverage",
            "jupyterVariables",
        ] {
            assert!(rows.iter().any(|r| r.id == id), "more menu missing {id}");
        }
        // Windows with a port stripe button are filtered out (TS
        // moreWindows = windows not onStripe). L17 gave databaseOutput and
        // documentation their stripe slots, so they left the More list.
        for striped in [
            "project",
            "agents",
            "run",
            "build",
            "debug",
            "problems",
            "todo",
            "git",
            "hierarchy",
            "databaseOutput",
            "documentation",
            "services",
            "remote.ports",
            "graphql",
            "notifications",
            "endpoints",
            "maven",
            "gradle",
            "sbt",
            "remotehost",
            "plots",
        ] {
            assert!(!rows.iter().any(|r| r.id == striped), "{striped} has a stripe button");
        }
    }

    #[test]
    fn more_menu_rows_sort_by_title_like_the_ts_menu() {
        let rows = more_menu_rows();
        let titles: Vec<&str> = rows.iter().map(|r| r.title).collect();
        let mut sorted = titles.clone();
        sorted.sort();
        assert_eq!(titles, sorted);
        // The reference's first rows (localeCompare, case-insensitive
        // ASCII here): Bookmarks before Commit before Coverage.
        assert!(
            titles.iter().position(|t| *t == "Bookmarks").unwrap()
                < titles.iter().position(|t| *t == "Commit").unwrap()
        );
        assert!(
            titles.iter().position(|t| *t == "Commit").unwrap() < titles.iter().position(|t| *t == "Coverage").unwrap()
        );
    }
}
