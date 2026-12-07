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
use std::sync::{LazyLock, Mutex};

/// Row height, the problems pane's --h-row rhythm.
pub const ROW_HEIGHT: f32 = 24.0;

/// notificationStore.ts NotificationLevel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationLevel {
    Info,
    Warning,
    Error,
}

/// One notification, notificationStore.ts IdeNotification minus the
/// React-only pieces (actions, balloon layout policy): level, title,
/// body, read state, a stable id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub id: u64,
    pub level: NotificationLevel,
    pub title: String,
    pub body: Option<String>,
    pub read: bool,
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
    pub fn push(&mut self, level: NotificationLevel, title: String, body: Option<String>) -> Notification {
        self.next_id += 1;
        let notification =
            Notification { id: self.next_id, level, title, body, read: level != NotificationLevel::Error };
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

/// Pushes into the global store; the error-site one-liner.
pub fn notify(level: NotificationLevel, title: &str, body: Option<String>) {
    let _ = global_store().lock().map(|mut store| store.push(level, title.to_string(), body));
}

/// What the tool window tells the shell about; nothing today (rows have no
/// navigation targets yet), kept so the shell subscription lands in place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationsEvent {
    OpenFile(std::path::PathBuf, u32, u32),
}

impl EventEmitter<NotificationsEvent> for NotificationsToolWindow {}

/// The Notifications tool window (Notifications.tsx): newest first, unread
/// marker, Mark All Read and Clear.
pub struct NotificationsToolWindow {
    theme: IslandsTheme,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    selected: usize,
}

impl NotificationsToolWindow {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            selected: 0,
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
                    })),
            )
            .when(!item.read, |s| {
                s.child(
                    div().id(("notification-unread", index)).flex_1().child(
                        div()
                            .id(("notification-unread-dot", index))
                            .ml_auto()
                            .flex_none()
                            .size(px(8.0))
                            .rounded_full()
                            .bg(theme.accent())
                            .aria_label(i18n::text_catalogs(cx).tx("Unread", &[])),
                    ),
                )
            })
            .into_any_element()
    }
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
            .child(
                div()
                    .id("notifications-list")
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
        store.push(NotificationLevel::Info, "one".into(), None);
        store.push(NotificationLevel::Error, "two".into(), Some("boom".into()));
        let items = store.items();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "two");
        assert_eq!(items[0].id, 2);
        assert_eq!(items[1].id, 1);
    }

    #[test]
    fn errors_start_unread_others_read() {
        let mut store = NotificationStore::new();
        store.push(NotificationLevel::Info, "info".into(), None);
        store.push(NotificationLevel::Error, "err".into(), None);
        store.push(NotificationLevel::Warning, "warn".into(), None);
        assert_eq!(store.unread_count(), 1);
    }

    #[test]
    fn mark_read_and_mark_all() {
        let mut store = NotificationStore::new();
        let a = store.push(NotificationLevel::Error, "a".into(), None).id;
        store.push(NotificationLevel::Error, "b".into(), None);
        store.mark_read(a);
        assert_eq!(store.unread_count(), 1);
        store.mark_all_read();
        assert_eq!(store.unread_count(), 0);
    }

    #[test]
    fn dismiss_removes_only_that_item() {
        let mut store = NotificationStore::new();
        let a = store.push(NotificationLevel::Info, "a".into(), None).id;
        store.push(NotificationLevel::Info, "b".into(), None);
        store.dismiss(a);
        let items = store.items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "b");
    }

    #[test]
    fn clear_empties_the_store() {
        let mut store = NotificationStore::new();
        store.push(NotificationLevel::Error, "a".into(), None);
        store.clear();
        assert!(store.items().is_empty());
        assert_eq!(store.unread_count(), 0);
    }

    #[test]
    fn push_beyond_cap_keeps_newest_200() {
        let mut store = NotificationStore::new();
        for i in 0..250 {
            store.push(NotificationLevel::Info, format!("note {i}"), None);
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
}
