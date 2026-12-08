//! Notifications: the shell-local notification center plus the Notifications
//! tool window (workbench/notificationStore.ts, Notifications.tsx). Errors
//! from host ops route here instead of the log-only swallow.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use std::sync::{Arc, LazyLock, Mutex};

/// Row height, the problems pane's --h-row rhythm.
pub const ROW_HEIGHT: f32 = 24.0;

/// notificationStore.ts NotificationLevel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationLevel {
    Info,
    Warning,
    Error,
}

/// One notification action (notificationStore.ts's `actions` rows): the
/// label shown in the balloon and the closure its click runs.
pub struct NotificationAction {
    pub label: String,
    pub run: std::sync::Arc<dyn Fn() + Send + Sync>,
}

impl std::fmt::Debug for NotificationAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationAction").field("label", &self.label).finish()
    }
}

/// One notification, notificationStore.ts IdeNotification minus the
/// React-only pieces (the balloon's hover/blur clock pause is a port
/// gap): level, title, body, read state, balloon visibility, a stable id,
/// the notification's own actions and its group for Don't Show Again.
#[derive(Clone, Debug)]
pub struct Notification {
    pub id: u64,
    pub level: NotificationLevel,
    pub title: String,
    pub body: Option<String>,
    /// `time`, notificationStore.ts:194: Date.now() at push; the timeline
    /// row shows its local HH:MM (Notifications.tsx timeLabel).
    pub time: u64,
    pub read: bool,
    /// Whether the balloon stack still shows it (dismissBalloon flips it
    /// false; the history row keeps living in the store).
    pub balloon: bool,
    /// The notification's own action buttons (Notify's actions, sorted
    /// before Don't Show Again; empty = none).
    pub actions: Vec<Arc<NotificationAction>>,
    /// The group a Don't Show Again turns off (Notify's group).
    pub group: String,
    /// canSuppress: errors always show, so they never offer it.
    pub suppress_group_action: bool,
}

/// The queued store the shell owns; tool windows and error sites push into
/// it, the Notifications tool window lists it. notificationStore.ts's
/// `items` with the id counter.
#[derive(Default)]
pub struct NotificationStore {
    items: Vec<Notification>,
    next_id: u64,
}

impl NotificationStore {
    /// Reference cap: the queue keeps the newest 200, drops from the tail.
    pub const MAX_ITEMS: usize = 200;

    pub fn new() -> Self {
        Self::default()
    }

    /// Pushes a notification; errors always unread so the badge counts them.
    /// Items cap at MAX_ITEMS: the oldest beyond the cap drop from the tail,
    /// so an unread one falling off decrements the badge (accepted: the
    /// notificationStore.ts list never grows without bound).
    /// The notification the push returns, for callers that want its id.
    pub fn push(
        &mut self,
        level: NotificationLevel,
        title: String,
        body: Option<String>,
        actions: Vec<Arc<NotificationAction>>,
        group: String,
        suppress_group_action: bool,
    ) -> Notification {
        self.next_id += 1;
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let notification = Notification {
            id: self.next_id,
            level,
            title,
            body,
            time,
            read: level != NotificationLevel::Error,
            balloon: true,
            actions,
            group,
            suppress_group_action,
        };
        self.items.insert(0, notification.clone());
        self.items.truncate(Self::MAX_ITEMS);
        notification
    }

    pub fn items(&self) -> &[Notification] {
        &self.items
    }

    pub fn unread_count(&self) -> usize {
        self.items.iter().filter(|n| !n.read).count()
    }

    /// Mark one notification read.
    pub fn mark_read(&mut self, id: u64) {
        if let Some(item) = self.items.iter_mut().find(|n| n.id == id) {
            item.read = true;
        }
    }

    pub fn mark_all_read(&mut self) {
        for item in &mut self.items {
            item.read = true;
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Dismiss one notification (its balloon X / the row's clear).
    pub fn dismiss(&mut self, id: u64) {
        self.items.retain(|n| n.id != id);
    }

    /// dismissBalloon (Notifications.tsx): the balloon leaves the stack,
    /// the history row keeps living.
    pub fn dismiss_balloon(&mut self, id: u64) {
        if let Some(item) = self.items.iter_mut().find(|n| n.id == id) {
            item.balloon = false;
        }
    }

    /// The items the balloon stack would show: balloon-marked, newest
    /// first, at most MAX_BALLOONS (Notifications.tsx:107-111).
    pub fn balloon_items(&self) -> Vec<Notification> {
        self.items.iter().filter(|n| n.balloon).take(BalloonStack::MAX_BALLOONS).cloned().collect()
    }
}

/// The process-wide store; host-op error sites on async spawns hold no
/// entity handle, so a global is the one shareable surface.
pub fn global_store() -> &'static Mutex<NotificationStore> {
    static STORE: LazyLock<Mutex<NotificationStore>> = LazyLock::new(|| Mutex::new(NotificationStore::new()));
    &STORE
}

/// Unread count for the stripe badge, `0` when the lock is unavailable.
pub fn store_unread_count() -> usize {
    global_store().lock().map(|store| store.unread_count()).unwrap_or(0)
}

/// The group ids notificationStore.ts NOTIFICATION_GROUPS lists; a
/// notify without one lands in "system" like the TS default.
pub const DEFAULT_GROUP: &str = "system";

/// Pushes into the global store; the error-site one-liner.
pub fn notify(level: NotificationLevel, title: &str, body: Option<String>) {
    notify_grouped(level, title, body, Vec::new(), DEFAULT_GROUP, true);
}

/// Push with actions and a group (NotificationService.notify): the
/// actions render in the balloon, the group feeds Don't Show Again.
pub fn notify_grouped(
    level: NotificationLevel,
    title: &str,
    body: Option<String>,
    actions: Vec<Arc<NotificationAction>>,
    group: &str,
    suppress_group_action: bool,
) {
    let _ = global_store()
        .lock()
        .map(|mut store| store.push(level, title.to_string(), body, actions, group.to_string(), suppress_group_action));
}

/// canSuppress (notificationStore.ts:64): the notification offers Don't
/// Show Again unless it says not to, is an error, or the group's balloons
/// are already off.
pub fn can_suppress(n: &Notification, host: &std::sync::Arc<ide_host::Host>) -> bool {
    n.suppress_group_action && n.level != NotificationLevel::Error && !group_suppressed(&n.group, host)
}

/// The group's `display: "none"` (notificationPrefs over
/// notifications.groups, the settings map settings_set writes).
fn group_suppressed(group: &str, host: &std::sync::Arc<ide_host::Host>) -> bool {
    use ide_host::ops::project::settings_get_global;
    settings_get_global(host).notifications.groups.get(group).is_some_and(|g| g.display == "none")
}

/// suppressGroup (notificationStore.ts:80-89): the group's balloons turn
/// off (display "none" keeps the log true), the live balloons of that
/// group drop from the stack. The whole map is replaced on write, the
/// same convention the statusbar widget map uses.
pub fn suppress_group(group: &str, host: std::sync::Arc<ide_host::Host>) {
    use ide_host::ops::project::{settings_get_global, settings_set};
    use ide_workspace::settings::SettingsScope;
    let group = group.to_string();
    let runtime = host.runtime.clone();
    let write_host = host.clone();
    runtime.spawn_blocking(move || {
        let mut settings = settings_get_global(&write_host);
        let entry = settings.notifications.groups.entry(group.clone()).or_default();
        entry.display = "none".to_string();
        entry.log = true;
        let raw = serde_json::to_string(&settings.notifications.groups).unwrap_or_else(|_| "{}".to_string());
        let _ = settings_set(
            &write_host,
            ide_gpui::platform::window::WindowRegistry::MAIN,
            SettingsScope::Global,
            "notifications.groups".to_string(),
            raw,
        );
        // The store's live balloons of the group drop; the history rows stay.
        let _ = global_store().lock().map(|mut store| {
            for item in &mut store.items {
                if item.group == group && item.balloon {
                    item.balloon = false;
                }
            }
        });
    });
}

/// IDEA fades balloons out after 10 s; errors are sticky (as IDEA's error
/// groups), notificationStore.ts BALLOON_TIMEOUT.
const BALLOON_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// The bottom-right balloon stack (Notifications.tsx Balloons): newest
/// first, at most 3 visible, X dismisses, info/warning auto-fade after
/// 10 s while errors stay until dismissed. The fade clock pauses while a
/// balloon is hovered or the window inactive (Notifications.tsx:67-82,
/// useWindowActive + the hover gate) and re-arms with the remaining time.
pub struct BalloonStack {
    theme: IslandsTheme,
    /// The ids the stack last rendered, so a refresh can diff what is new
    /// (the store is the single source; the entity holds no copy).
    shown: Vec<u64>,
    /// The balloon under the pointer, pausing its fade clock (hover).
    hovered: Option<u64>,
    /// The window's active state (blur pauses every fade clock).
    window_active: bool,
    /// The running fade timer; each arm replaces the previous one (one
    /// clock per stack, the newest batch's).
    _fade: Option<gpui_kit::Task<()>>,
}

impl BalloonStack {
    /// Notifications.tsx MAX_BALLOONS = 3.
    pub const MAX_BALLOONS: usize = 3;

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // useWindowActive (Notifications.tsx:27-35): blur stops every fade
        // clock, focus re-arms it with the remaining time.
        cx.observe_window_activation(window, |stack, window, cx| {
            stack.window_active = window.is_window_active();
            if stack.window_active {
                stack.refresh(window, cx);
            } else {
                cx.notify();
            }
        })
        .detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            shown: Vec::new(),
            hovered: None,
            window_active: true,
            _fade: None,
        }
    }

    /// The store's balloon rows; also arms the auto-fade timer for ids the
    /// stack had not shown yet (BALLOON_TIMEOUT, info/warning only - errors
    /// are sticky per notificationStore.ts).
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = global_store().lock().map(|store| store.balloon_items()).unwrap_or_default();
        let now: Vec<u64> = items.iter().map(|n| n.id).collect();
        let fresh = items.iter().any(|n| !self.shown.contains(&n.id));
        self.shown = now;
        if fresh {
            // The newest unread info/warning starts its fade clock. One
            // timer covers the batch: the stack re-renders on every refresh
            // and the oldest balloons leave first (take(MAX)).
            let newest_fade = items.iter().find_map(|n| match n.level {
                NotificationLevel::Error => None,
                _ => Some(n.id),
            });
            if let Some(id) = newest_fade {
                self.arm_fade(id, BALLOON_TIMEOUT, window, cx);
            }
        }
        cx.notify();
    }

    /// Arms (or re-arms) one balloon's fade clock with the time left. The
    /// timer callback re-checks the pause gates before dismissing: a
    /// hovered balloon or an inactive window reschedules the remainder
    /// instead (Notifications.tsx:71-82's clearTimeout/remaining dance).
    fn arm_fade(&mut self, id: u64, remaining: std::time::Duration, window: &mut Window, cx: &mut Context<Self>) {
        self._fade = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(remaining).await;
            let _ = this.update_in(cx, |stack: &mut BalloonStack, window, cx| {
                let still_shown = stack.shown.contains(&id);
                let level = global_store()
                    .lock()
                    .ok()
                    .and_then(|store| store.balloon_items().into_iter().find(|n| n.id == id))
                    .map(|n| n.level);
                if !still_shown || level == Some(NotificationLevel::Error) {
                    return;
                }
                if stack.hovered == Some(id) || !stack.window_active {
                    // Paused: re-check in a beat so an unhover/refocus can
                    // land before the dismiss (the TS resumes from the
                    // stored remaining; a short re-arm keeps the seam
                    // simple and the pause honest).
                    stack.arm_fade(id, std::time::Duration::from_millis(500), window, cx);
                    return;
                }
                let _ = global_store().lock().map(|mut store| store.dismiss_balloon(id));
                stack.shown.retain(|shown| *shown != id);
                cx.notify();
            });
        }));
    }

    fn balloon(&self, index: usize, item: &Notification, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let id = item.id;
        let level_ink = match item.level {
            NotificationLevel::Info => theme.ink_secondary(),
            NotificationLevel::Warning => theme.warning(),
            NotificationLevel::Error => theme.danger(),
        };
        let close_label = i18n::text_catalogs(cx).tx("Close", &[]);
        // notificationActions (Notifications.tsx:47-53): the notification's
        // own rows, then Don't Show Again for its group; a click dismisses
        // the balloon first, then runs (the TS balloon's run wrapper).
        let host = ide_gpui::platform::ipc::host(cx);
        let mut action_rows: Vec<(String, std::sync::Arc<dyn Fn() + Send + Sync>)> =
            item.actions.iter().map(|a| (a.label.clone(), a.run.clone())).collect();
        if can_suppress(item, &host) {
            let group = item.group.clone();
            action_rows.push((
                i18n::text_catalogs(cx).tx("Don't Show Again", &[]).to_string(),
                std::sync::Arc::new(move || suppress_group(&group, host.clone())),
            ));
        }
        let hovered = cx.listener(move |stack: &mut BalloonStack, hovered: &bool, _, cx| {
            // Notifications.tsx:67-69: the balloon's own hover state pauses
            // its fade clock; leaving re-arms it via refresh.
            stack.hovered = hovered.then_some(id);
            cx.notify();
        });
        div()
            .id(("notification-balloon", index))
            .role(gpui_kit::gpui::accesskit::Role::Alert)
            .on_hover(hovered)
            .w(px(360.0))
            .flex()
            .flex_none()
            .items_start()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .py(px(spacing.one_half))
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.popup))
            .shadow_lg()
            .child(
                div()
                    .id(("notification-balloon-level", index))
                    .flex_none()
                    .mt(px(spacing.one_half))
                    .size(px(8.0))
                    .rounded_full()
                    .bg(level_ink)
                    .aria_label(level_label(item.level, cx)),
            )
            .child(
                div()
                    .id(("notification-balloon-body", index))
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    .child(
                        Label::new(item.title.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .children(item.body.clone().map(|body| {
                        Label::new(body)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted())
                    }))
                    // The action row (Notifications.tsx:88-90, Toast's
                    // actions): each button dismisses the balloon then runs.
                    .children((!action_rows.is_empty()).then(|| {
                        div()
                            .id(("notification-balloon-actions", index))
                            .flex()
                            .flex_wrap()
                            .mt(px(spacing.one_half))
                            .gap(px(spacing.one))
                            .children(
                                action_rows
                                    .iter()
                                    .map(|(label, run)| {
                                        let run = run.clone();
                                        let label = label.clone();
                                        div()
                                            .id(("notification-balloon-action", index))
                                            .role(gpui_kit::gpui::accesskit::Role::Button)
                                            .tab_index(0)
                                            .flex_none()
                                            .h(px(20.0))
                                            .px(px(spacing.one + spacing.half))
                                            .flex()
                                            .items_center()
                                            .rounded(px(IslandsTheme::RADIUS.small))
                                            .bg(theme.palette.bg_stripe_hover)
                                            .hover(|s| s.bg(theme.palette.bg_stripe_selected))
                                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                                let _ =
                                                    global_store().lock().map(|mut store| store.dismiss_balloon(id));
                                                this.shown.retain(|shown| *shown != id);
                                                this.refresh(window, cx);
                                                run();
                                            }))
                                            .child(
                                                Label::new(label)
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink_secondary()),
                                            )
                                    })
                                    .collect::<Vec<_>>(),
                            )
                    })),
            )
            .child(
                div()
                    .id(("notification-balloon-close", index))
                    .role(gpui_kit::gpui::accesskit::Role::Button)
                    .tab_index(0)
                    .ml_auto()
                    .flex_none()
                    .px(px(spacing.one))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .aria_label(close_label)
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let _ = global_store().lock().map(|mut store| store.dismiss_balloon(id));
                        this.shown.retain(|shown| *shown != id);
                        this.refresh(window, cx);
                    }))
                    .child(
                        Label::new("\u{00d7}")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    ),
            )
            .into_any_element()
    }
}

impl Render for BalloonStack {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = global_store().lock().map(|store| store.balloon_items()).unwrap_or_default();
        self.shown = items.iter().map(|n| n.id).collect();
        div()
            .id("balloon-stack")
            .absolute()
            .bottom(px(IslandsTheme::SPACING.two + IslandsTheme::SPACING.two))
            .right(px(IslandsTheme::SPACING.two + IslandsTheme::SPACING.two))
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .children(items.iter().enumerate().map(|(index, item)| self.balloon(index, item, cx)).collect::<Vec<_>>())
    }
}

/// What the tool window tells the shell about; nothing today (rows have no
/// navigation targets yet), kept so the shell subscription lands in place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationsEvent {
    OpenFile(std::path::PathBuf, u32, u32),
}

impl EventEmitter<NotificationsEvent> for NotificationsToolWindow {}

/// The Notifications tool window (Notifications.tsx): Timeline header
/// with Clear All, newest first with HH:MM times, per-entry actions and
/// Dismiss, the default agent's model picker, Mark All Read.
pub struct NotificationsToolWindow {
    theme: IslandsTheme,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    selected: usize,
    /// The default agent's provider id and model option
    /// (`agent_providers`, `agents.defaultAgent`), once loaded.
    model_provider: Option<String>,
    model_option: Option<ide_agent::AgentConfigOption>,
    /// The model choice's name shown on the chip (`agents.defaults`).
    model_picked: Option<String>,
    model_loading: bool,
    _load: Option<gpui_kit::Task<()>>,
}

impl NotificationsToolWindow {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            selected: 0,
            model_provider: None,
            model_option: None,
            model_picked: None,
            model_loading: false,
            _load: None,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        cx.notify();
        pane
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// Loads the default agent's model picker data (AgentList.tsx
    /// AgentDefaults): `agent_providers` for the model option and values,
    /// `agents.defaultAgent` picks the provider (the first installed one
    /// when unset), `agents.defaults.<provider>.<option>` the choice. Host
    /// op + settings read run on the host runtime; only the latest load
    /// lands.
    pub fn load_model_picker(&mut self, cx: &mut Context<Self>) {
        if self._load.is_some() {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model_loading = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    let providers =
                        ide_host::ops::agent::agent_providers(&host, ide_gpui::platform::window::WindowRegistry::MAIN)
                            .await?;
                    let settings = ide_host::ops::project::settings_get_global(&host);
                    Ok::<_, ide_core::IdeError>((providers, settings))
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            let _ = this.update(cx, |pane, cx| {
                pane.model_loading = false;
                pane._load = None;
                if let Ok((providers, settings)) = result {
                    let provider = providers
                        .iter()
                        .find(|p| !settings.agents.default_agent.is_empty() && p.id == settings.agents.default_agent)
                        .or_else(|| providers.iter().find(|p| p.installed))
                        .or_else(|| providers.first());
                    pane.model_provider = provider.map(|p| p.id.clone());
                    pane.model_option = provider
                        .and_then(|p| p.config.iter().find(|o| o.category.as_deref() == Some("model")).cloned());
                    let option = pane.model_option.as_ref();
                    pane.model_picked = provider
                        .zip(option)
                        .and_then(|(p, o)| settings.agents.defaults.get(&p.id).and_then(|m| m.get(&o.id)))
                        .cloned()
                        .or_else(|| option.and_then(|o| o.current.clone()));
                }
                cx.notify();
            });
        }));
    }

    /// Writes the default model choice (AgentList.tsx `choose`):
    /// `agents.defaults.<provider>.<option>` in user settings, the same
    /// settings_set path Don't Show Again uses.
    fn pick_model(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(provider) = self.model_provider.clone() else { return };
        let Some(option) = self.model_option.as_ref() else { return };
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let key = format!("agents.defaults.{provider}.{}", option.id);
        let value = value.to_owned();
        self.model_picked =
            option.values.iter().find(|v| v.value == value).map(|v| v.name.clone()).or_else(|| Some(value.clone()));
        cx.notify();
        runtime.spawn_blocking(move || {
            let _ = ide_host::ops::project::settings_set(
                &host,
                ide_gpui::platform::window::WindowRegistry::MAIN,
                ide_workspace::settings::SettingsScope::Global,
                key,
                format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\"")),
            );
        });
    }

    /// The model picker chip (the census' picker over the default agent's
    /// values): `Model: <name>`, click cycles the provider's values
    /// (nextValue, composerModel.ts:704 - HomePane's chip pattern). Only
    /// a provider with a model option renders a chip.
    fn model_chip(&self, cx: &Context<Self>) -> Option<gpui_kit::gpui::AnyElement> {
        let option = self.model_option.as_ref()?;
        if option.values.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let shown = self
            .model_picked
            .as_deref()
            .and_then(|value| option.values.iter().find(|v| v.value == value).map(|v| v.name.clone()))
            .or_else(|| self.model_picked.clone())
            .unwrap_or_else(|| tx.tx("Default", &[]).to_string());
        let label = format!("{}: {}", tx.tx("Model", &[]), shown);
        let values: Vec<(String, String)> = option.values.iter().map(|v| (v.value.clone(), v.name.clone())).collect();
        Some(
            div()
                .id("notifications-model")
                .role(Role::Button)
                .tab_index(0)
                .flex_none()
                .flex()
                .items_center()
                .h(px(20.0))
                .px(px(IslandsTheme::SPACING.one))
                .rounded(px(IslandsTheme::RADIUS.control))
                .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                .aria_label(label.clone())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    // Shift+Tab / click: the value after the current one.
                    let current = this.model_picked.clone();
                    let at =
                        current.as_deref().and_then(|c| values.iter().position(|(value, _)| value == c)).unwrap_or(0);
                    let next = values[(at + 1) % values.len()].0.clone();
                    this.pick_model(&next, cx);
                }))
                .child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .into_any_element(),
        )
    }

    fn items(&self) -> Vec<Notification> {
        global_store().lock().map(|store| store.items().to_vec()).unwrap_or_default()
    }

    fn unread_count(&self) -> usize {
        global_store().lock().map(|store| store.unread_count()).unwrap_or(0)
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let count = self.items().len();
        if count == 0 {
            return;
        }
        match event.keystroke.key.as_ref() {
            "down" => {
                self.selected = (self.selected + 1).min(count - 1);
                cx.notify();
            }
            "up" => {
                self.selected = self.selected.saturating_sub(1);
                cx.notify();
            }
            "enter" => {
                let id = self.items().get(self.selected).map(|n| n.id).unwrap_or(0);
                let _ = global_store().lock().map(|mut store| store.mark_read(id));
                cx.notify();
            }
            _ => {}
        }
    }

    fn row(&self, index: usize, item: &Notification, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let selected = index == self.selected;
        let id = item.id;
        let level_ink = match item.level {
            NotificationLevel::Info => theme.ink_secondary(),
            NotificationLevel::Warning => theme.warning(),
            NotificationLevel::Error => theme.danger(),
        };
        let title = item.title.clone();
        let body = item.body.clone();
        let time = time_label(item.time);
        // notificationActions (Notifications.tsx:47-53): the notification's
        // own rows, then Don't Show Again for its group; Toast's onClose is
        // the row's Dismiss (removeNotification).
        let host = ide_gpui::platform::ipc::host(cx);
        let mut action_rows: Vec<(String, std::sync::Arc<dyn Fn() + Send + Sync>)> =
            item.actions.iter().map(|a| (a.label.clone(), a.run.clone())).collect();
        if can_suppress(item, &host) {
            let group = item.group.clone();
            action_rows.push((
                i18n::text_catalogs(cx).tx("Don't Show Again", &[]).to_string(),
                std::sync::Arc::new(move || suppress_group(&group, host.clone())),
            ));
        }
        let dismiss_label = i18n::text_catalogs(cx).tx("Dismiss", &[]);
        let has_actions = !action_rows.is_empty();
        div()
            .id(("notification-row", index))
            .role(Role::ListItem)
            .flex()
            .flex_none()
            .min_h(px(ROW_HEIGHT))
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .py(px(spacing.one_half))
            .rounded(px(IslandsTheme::RADIUS.small))
            .when(selected, |s| s.bg(theme.palette.bg_stripe_hover))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = index;
                let _ = global_store().lock().map(|mut store| store.mark_read(id));
                cx.notify();
            }))
            .child(
                div()
                    .id(("notification-level", index))
                    .flex_none()
                    .mt(px(spacing.one_half))
                    .size(px(8.0))
                    .rounded_full()
                    .bg(level_ink)
                    .aria_label(level_label(item.level, cx)),
            )
            .child(
                div()
                    .id(("notification-body", index))
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .children(body.map(|body| {
                        Label::new(body)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted())
                    }))
                    // The row's action buttons (Toast's actions): each runs
                    // its closure; Dismiss (onClose) removes the row.
                    .when(has_actions, |row| {
                        row.child(
                            div()
                                .id(("notification-row-actions", index))
                                .flex()
                                .flex_wrap()
                                .mt(px(spacing.one_half))
                                .gap(px(spacing.one))
                                .children(
                                    action_rows
                                        .iter()
                                        .map(|(label, run)| {
                                            let run = run.clone();
                                            let label = label.clone();
                                            div()
                                                .id(("notification-row-action", index))
                                                .role(Role::Button)
                                                .tab_index(0)
                                                .flex_none()
                                                .h(px(20.0))
                                                .px(px(spacing.one + spacing.half))
                                                .flex()
                                                .items_center()
                                                .rounded(px(IslandsTheme::RADIUS.small))
                                                .bg(theme.palette.bg_stripe_hover)
                                                .hover(|s| s.bg(theme.palette.bg_stripe_selected))
                                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                                    let _ = global_store().lock().map(|mut store| store.dismiss(id));
                                                    this.selected =
                                                        this.selected.min(this.items().len().saturating_sub(1));
                                                    cx.notify();
                                                    run();
                                                }))
                                                .child(
                                                    Label::new(label)
                                                        .font_family(typography.font_ui)
                                                        .text_size(px(typography.fs_small))
                                                        .text_color(theme.ink_secondary()),
                                                )
                                        })
                                        .collect::<Vec<_>>(),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .id(("notification-row-tail", index))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(
                        Label::new(time)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        div()
                            .id(("notification-dismiss", index))
                            .role(Role::Button)
                            .tab_index(0)
                            .flex_none()
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .aria_label(dismiss_label.clone())
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                let _ = global_store().lock().map(|mut store| store.dismiss(id));
                                this.selected = this.selected.min(this.items().len().saturating_sub(1));
                                cx.notify();
                            }))
                            .child(
                                Label::new(dismiss_label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            ),
                    )
                    .when(!item.read, |s| {
                        s.child(
                            div()
                                .id(("notification-unread", index))
                                .flex_none()
                                .size(px(8.0))
                                .rounded_full()
                                .bg(theme.accent())
                                .aria_label(i18n::text_catalogs(cx).tx("Unread", &[])),
                        )
                    }),
            )
            .into_any_element()
    }
}

/// timeLabel (Notifications.tsx:21-24): the notification's local HH:MM.
fn time_label(time_ms: u64) -> String {
    jiff::Timestamp::from_millisecond(time_ms as i64)
        .map(|ts| {
            let zoned = ts.to_zoned(jiff::tz::TimeZone::system());
            format!("{:02}:{:02}", zoned.hour(), zoned.minute())
        })
        .unwrap_or_default()
}

fn level_label(level: NotificationLevel, cx: &gpui_kit::App) -> String {
    let key = match level {
        NotificationLevel::Info => "Info",
        NotificationLevel::Warning => "Warning",
        NotificationLevel::Error => "Error",
    };
    i18n::text_catalogs(cx).tx(key, &[])
}

impl Render for NotificationsToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        // The model picker loads once (its data is settings+registry, not
        // per-render); a first render with no data arms the load.
        if self.model_option.is_none() && !self.model_loading {
            self.load_model_picker(cx);
        }
        let tx = i18n::text_catalogs(cx);
        let items = self.items();
        let unread = self.unread_count();
        let title = tx.tx("Notifications", &[]);
        let count_text = if items.is_empty() {
            tx.tx("No notifications", &[])
        } else {
            format!("{} {}", items.len(), title.as_str())
        };
        let rows: Vec<_> = items.iter().enumerate().map(|(i, item)| self.row(i, item, cx)).collect();
        div()
            .id("notifications-tool-window")
            .role(Role::Group)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            .child(
                div()
                    .id("notifications-header")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .h(px(28.0))
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.ink()),
                    )
                    .child(
                        div().flex_1().child(
                            Label::new(count_text)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_muted()),
                        ),
                    )
                    // The model picker chip (the census' Auto/Default/…
                    // picker): the default agent's model, click cycles
                    // (HomePane's chip pattern; registration asks give it
                    // an action id later).
                    .children(self.model_chip(cx))
                    .child(
                        div()
                            .id("notifications-mark-all")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Mark All Read", &[]))
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                let _ = global_store().lock().map(|mut store| store.mark_all_read());
                                this.selected = 0;
                                cx.notify();
                            }))
                            .child(
                                Label::new(tx.tx("Mark All Read", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink_secondary()),
                            ),
                    )
                    .child(
                        div()
                            .id("notifications-clear")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Clear All", &[]))
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                let _ = global_store().lock().map(|mut store| store.clear());
                                this.selected = 0;
                                cx.notify();
                            }))
                            .child(
                                Label::new(tx.tx("Clear All", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
            // The timeline list (Notifications.tsx timelineHeader + ol):
            // one heading row over the entries, newest first.
            .child(
                div()
                    .id("notifications-timeline-header")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .h(px(ROW_HEIGHT))
                    .child(
                        Label::new(tx.tx("Timeline", &[]))
                            .id("notification-timeline")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
            )
            .child(
                div()
                    .id("notifications-list")
                    .role(Role::List)
                    .aria_label(tx.tx("Timeline", &[]))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .py(px(spacing.one_half))
                    .when(items.is_empty(), |list| {
                        list.child(
                            div().id("notifications-empty").px(px(spacing.two)).child(
                                Label::new(tx.tx("No notifications", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink_faint()),
                            ),
                        )
                    })
                    .children(rows)
                    .child(
                        div().id("notifications-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            Scrollbar::vertical(&self.scroll_handle)
                                .id("notifications-scrollbar-thumb")
                                .styles(|styles| {
                                    styles
                                        .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                        .thumb(|thumb| {
                                            thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb)
                                        })
                                        .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                        .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                })
                                .viewport_from_layout(),
                        ),
                    ),
            )
            .child(
                div()
                    .id("notifications-unread-count")
                    .flex_none()
                    .px(px(spacing.two))
                    .h(px(20.0))
                    .flex()
                    .items_center()
                    .child(
                        Label::new(tx.tx("Unread: {count}", &[("count", &unread.to_string())]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_faint()),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_assigns_ids_newest_first() {
        let mut store = NotificationStore::new();
        store.push(NotificationLevel::Info, "one".into(), None, Vec::new(), DEFAULT_GROUP.to_string(), true);
        store.push(
            NotificationLevel::Error,
            "two".into(),
            Some("boom".into()),
            Vec::new(),
            DEFAULT_GROUP.to_string(),
            true,
        );
        let items = store.items();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "two");
        assert_eq!(items[0].id, 2);
        assert_eq!(items[1].id, 1);
    }

    #[test]
    fn errors_start_unread_others_read() {
        let mut store = NotificationStore::new();
        store.push(NotificationLevel::Info, "info".into(), None, Vec::new(), DEFAULT_GROUP.to_string(), true);
        store.push(NotificationLevel::Error, "err".into(), None, Vec::new(), DEFAULT_GROUP.to_string(), true);
        store.push(NotificationLevel::Warning, "warn".into(), None, Vec::new(), DEFAULT_GROUP.to_string(), true);
        assert_eq!(store.unread_count(), 1);
    }

    #[test]
    fn mark_read_and_mark_all() {
        let mut store = NotificationStore::new();
        let a = store.push(NotificationLevel::Error, "a".into(), None, Vec::new(), DEFAULT_GROUP.to_string(), true).id;
        store.push(NotificationLevel::Error, "b".into(), None, Vec::new(), DEFAULT_GROUP.to_string(), true);
        store.mark_read(a);
        assert_eq!(store.unread_count(), 1);
        store.mark_all_read();
        assert_eq!(store.unread_count(), 0);
    }

    #[test]
    fn dismiss_removes_only_that_item() {
        let mut store = NotificationStore::new();
        let a = store.push(NotificationLevel::Info, "a".into(), None, Vec::new(), DEFAULT_GROUP.to_string(), true).id;
        store.push(NotificationLevel::Info, "b".into(), None, Vec::new(), DEFAULT_GROUP.to_string(), true);
        store.dismiss(a);
        let items = store.items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "b");
    }

    #[test]
    fn clear_empties_the_store() {
        let mut store = NotificationStore::new();
        store.push(NotificationLevel::Error, "a".into(), None, Vec::new(), DEFAULT_GROUP.to_string(), true);
        store.clear();
        assert!(store.items().is_empty());
        assert_eq!(store.unread_count(), 0);
    }

    #[test]
    fn push_beyond_cap_keeps_newest_200() {
        let mut store = NotificationStore::new();
        for i in 0..250 {
            store.push(NotificationLevel::Info, format!("note {i}"), None, Vec::new(), DEFAULT_GROUP.to_string(), true);
        }
        let items = store.items();
        assert_eq!(items.len(), NotificationStore::MAX_ITEMS);
        // Newest first, so ids 51..=250 are the survivors, id 250 on top.
        assert_eq!(items[0].id, 250);
        assert_eq!(items[0].title, "note 249");
        assert_eq!(items.last().unwrap().id, 51);
    }

    #[test]
    fn global_notify_lands_in_the_store() {
        notify(NotificationLevel::Error, "global failure", Some("detail".into()));
        let store = global_store().lock().unwrap();
        assert!(store.items().iter().any(|n| n.title == "global failure"));
    }

    #[test]
    fn balloon_items_cap_at_three_newest_first() {
        let mut store = NotificationStore::new();
        for i in 0..5 {
            store.push(NotificationLevel::Info, format!("note {i}"), None, Vec::new(), DEFAULT_GROUP.to_string(), true);
        }
        let balloons = store.balloon_items();
        assert_eq!(balloons.len(), BalloonStack::MAX_BALLOONS);
        // Newest first: ids 5, 4, 3.
        assert_eq!(balloons.iter().map(|n| n.id).collect::<Vec<_>>(), vec![5, 4, 3]);
    }

    #[test]
    fn dismiss_balloon_hides_it_but_keeps_the_history_row() {
        let mut store = NotificationStore::new();
        let id =
            store.push(NotificationLevel::Warning, "warn".into(), None, Vec::new(), DEFAULT_GROUP.to_string(), true).id;
        store.dismiss_balloon(id);
        assert!(store.balloon_items().is_empty());
        assert_eq!(store.items().len(), 1);
    }

    #[test]
    fn push_keeps_the_actions_and_group() {
        let mut store = NotificationStore::new();
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = hits.clone();
        let action = NotificationAction {
            label: "Retry".to_string(),
            run: std::sync::Arc::new(move || {
                counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }),
        };
        store.push(NotificationLevel::Warning, "w".into(), None, vec![Arc::new(action)], "run".to_string(), false);
        let item = &store.items()[0];
        assert_eq!(item.actions.len(), 1);
        assert_eq!(item.actions[0].label, "Retry");
        assert_eq!(item.group, "run");
        assert!(!item.suppress_group_action);
        (item.actions[0].run)();
        assert_eq!(hits.load(std::sync::atomic::Ordering::Relaxed), 1);
    }

    #[test]
    fn push_stamps_a_time() {
        let mut store = NotificationStore::new();
        let before = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        store.push(NotificationLevel::Info, "timed".into(), None, Vec::new(), DEFAULT_GROUP.to_string(), true);
        let after = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let time = store.items()[0].time;
        assert!(time >= before && time <= after);
        // timeLabel shape: HH:MM of the local zone.
        let label = time_label(time);
        assert_eq!(label.len(), 5);
        assert_eq!(label.as_bytes()[2], b':');
    }

    #[test]
    fn default_notify_lands_in_the_system_group_with_no_actions() {
        notify(NotificationLevel::Info, "plain", None);
        let store = global_store().lock().unwrap();
        let item = store.items().iter().find(|n| n.title == "plain").unwrap();
        assert_eq!(item.group, DEFAULT_GROUP);
        assert!(item.actions.is_empty());
    }
}
