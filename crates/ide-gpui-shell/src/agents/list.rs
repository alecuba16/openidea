//! Agents tool window pane: the grouped task list over [`TaskStore`], thin
//! render + a `fetch` bridge through the host runtime. React reference:
//! AgentsView.tsx (group rows :711-724, task rows :726-780, empty state
//! :811-823, status icons :184-204), AgentList.tsx (section rows :552-558).
//! Registration is rhino's main.rs hunk; `agents_pane` is the one-liner.

use super::model::{self, Group, ROW_HEIGHT, TaskStore};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::{AnyElement, ScrollHandle, prelude::FluentBuilder};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_agent::{AgentEvent, AgentTask};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::sync::{Arc, Mutex};

/// Group header height, the reference's `sectionHeight={26}` (AgentList.tsx:459).
const GROUP_HEADER_HEIGHT: f32 = 26.0;

/// Unread dot diameter, AgentsView.tsx's `.unreadDot` 6px.
const UNREAD_DOT: f32 = 6.0;

/// Icon size, AgentsView.tsx task rows' 16px agent icon / 13px status icon.
const ICON_SIZE: f32 = 13.0;

/// Status icons, AgentsView.tsx:184-204 (lucide clock/pause/warning/check/
/// close/minus): embedded as SVG data like tree/mod.rs, the app registers no
/// asset source.
const CLOCK_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/></svg>"#;
const PAUSE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="14" y="4" width="4" height="16" rx="1"/><rect x="6" y="4" width="4" height="16" rx="1"/></svg>"#;
const WARNING_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/></svg>"#;
const SPINNER_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2v4"/><path d="m16.2 7.8 2.9-2.9"/><path d="M18 12h4"/><path d="m16.2 16.2 2.9 2.9"/><path d="M12 18v4"/><path d="m4.9 19.1 2.9-2.9"/><path d="M2 12h4"/><path d="m4.9 4.9 2.9 2.9"/></svg>"#;
const CHECK_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;
const CLOSE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;
const MINUS_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/></svg>"#;

/// Events the host streams to the pane's Channel, queued here from the host
/// runtime and drained on the UI side (run/console.rs `OutputQueue` pattern).
#[derive(Default)]
pub struct EventQueue {
    events: Mutex<Vec<AgentEvent>>,
}

impl EventQueue {
    pub fn push(&self, event: AgentEvent) {
        self.events.lock().unwrap().push(event);
    }

    /// Takes everything buffered, oldest first.
    pub fn take(&self) -> Vec<AgentEvent> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}

/// What the pane tells the shell about: a task row was activated (the
/// reference's `openTask`, AgentsView.tsx:1733); the shell opens B3's
/// session editor when it lands, until then the selection is observable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentsPaneEvent {
    OpenTask { id: String },
}

impl EventEmitter<AgentsPaneEvent> for AgentsPane {}

/// Agents tool window: the grouped task list. The model holds all state;
/// render reads it. Host ops (`agent_subscribe` ops/agent.rs:30,
/// `agent_mark_read` :724) run through `fetch` on the host runtime, never
/// from render.
pub struct AgentsPane {
    theme: IslandsTheme,
    store: TaskStore,
    selected: Option<String>,
    queue: Arc<EventQueue>,
    /// True while the initial subscribe is in flight.
    loading: bool,
    /// Folds queued events into the store on the main thread.
    _drain: Option<Task<()>>,
    _subscribe: Option<Task<()>>,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
}

/// Convenience constructor mirroring run/pane.rs's `run_pane`; registration
/// in main.rs is one line.
pub fn agents_pane(window: &mut Window, cx: &mut App) -> Entity<AgentsPane> {
    cx.new(|cx| AgentsPane::new(window, cx))
}

/// The `agent_subscribe` call, store.ts:570's `connect`: the initial task
/// list plus every event the subscription streams, queued from the host
/// runtime. Pure bridge, model-first: the fold lives in `TaskStore::apply`.
async fn subscribe(host: Arc<Host>, queue: Arc<EventQueue>) -> ide_core::IdeResult<Vec<AgentTask>> {
    let channel = ide_host::ops::Channel::new(move |event: AgentEvent| queue.push(event));
    ide_host::ops::agent::agent_subscribe(&host, WindowRegistry::MAIN, channel, "gpui".to_owned())
}

impl AgentsPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            store: TaskStore::new(),
            selected: None,
            queue: Arc::default(),
            loading: true,
            _drain: None,
            _subscribe: None,
            scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        };
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        pane
    }

    /// The selected task id, if any; tests assert keyboard selection landed.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// The pane's focus root (the DebugPane accessors' shape): the shell's
    /// right-slot focus and context-key queries go through it.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// The store, read-only, for the uitest runner's task-list assertions.
    pub fn store(&self) -> &TaskStore {
        &self.store
    }

    pub fn store_mut(&mut self) -> &mut TaskStore {
        &mut self.store
    }

    /// Starts the subscribe + drain cycle. Called by the registration hunk
    /// (or a test) once the host global is on the main loop: the ops hop
    /// through host.runtime, debugger/session.rs resume()'s pattern.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let queue = self.queue.clone();
        self.loading = true;
        cx.notify();
        self._subscribe = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(subscribe(host, queue))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                pane.loading = false;
                match result {
                    Ok(tasks) => {
                        pane.store.seed(tasks);
                        pane.clamp_selection();
                    }
                    Err(e) => pane.store.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
        // Drain the event queue each paint window the run pane's cadence.
        self._drain = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                let events = this.update(cx, |pane, _cx| pane.queue.take()).ok();
                let Some(events) = events else { continue };
                if events.is_empty() {
                    continue;
                }
                this.update(cx, |pane, cx| {
                    for event in &events {
                        pane.store.apply(event);
                    }
                    pane.clamp_selection();
                    cx.notify();
                })
                .ok();
            }
        }));
    }

    /// Keeps the selection on a task that still exists (Removed handling).
    fn clamp_selection(&mut self) {
        if let Some(id) = self.selected.clone()
            && self.store.task(&id).is_none()
        {
            self.selected = self.store.groups().first().and_then(|g| g.tasks.first().map(|t| t.id.clone()));
        } else if self.selected.is_none() {
            self.selected = self.store.groups().first().and_then(|g| g.tasks.first().map(|t| t.id.clone()));
        }
    }

    /// Click / Enter on a row: the selection, and `OpenTask` for the shell
    /// (the reference's `openTask`, AgentsView.tsx:1733).
    fn activate_row(&mut self, id: &str, cx: &mut Context<Self>) {
        self.selected = Some(id.to_owned());
        // The user is viewing it: the unread flag clears (store.ts:430
        // markVisible) and syncs back (`agent_mark_read`, ops/agent.rs:724).
        let sync = self.store.set_unread(id, false);
        self.store.set_viewing(id, true);
        if !sync.is_empty() {
            let host = ipc::host(cx);
            let runtime = host.runtime.clone();
            let task = id.to_owned();
            runtime.spawn(async move {
                let _ = ide_host::ops::agent::agent_mark_read(&host, WindowRegistry::MAIN, task).await;
            });
        }
        cx.emit(AgentsPaneEvent::OpenTask { id: id.to_owned() });
        cx.notify();
    }

    /// The status icon of a task row, TaskStatusIcon (AgentsView.tsx:184).
    fn status_icon(&self, task: &AgentTask) -> (&'static [u8], gpui_kit::Hsla) {
        let theme = &self.theme;
        if model::is_waiting_for_network(task) {
            (CLOCK_SVG, theme.ink_faint())
        } else if model::is_interrupted(task) {
            (PAUSE_SVG, theme.ink_faint())
        } else {
            match task.status {
                ide_agent::AgentStatus::NeedsInput => (WARNING_SVG, theme.ink_muted()),
                ide_agent::AgentStatus::Running | ide_agent::AgentStatus::Starting => (SPINNER_SVG, theme.ink_muted()),
                ide_agent::AgentStatus::Ready => (CHECK_SVG, theme.accent()),
                ide_agent::AgentStatus::Failed => (CLOSE_SVG, theme.danger()),
                ide_agent::AgentStatus::Limited => (CLOCK_SVG, theme.danger()),
                ide_agent::AgentStatus::Archived => (MINUS_SVG, theme.ink_faint()),
            }
        }
    }

    /// One group header row, GroupRow (AgentsView.tsx:149-167): label and
    /// member count.
    fn render_group_header(&self, group: &Group, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(("group-header", idx))
            .h(px(GROUP_HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .child(
                Label::new(i18n::text_catalogs(cx).tx(group.id.label(), &[]))
                    .id(("group-label", idx))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted()),
            )
            .child(
                Label::new(group.tasks.len().to_string())
                    .id(("group-count", idx))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
            )
            .into_any_element()
    }

    /// One task row, AgentsView.tsx:726-780: status icon, display title,
    /// unread dot.
    fn render_task_row(&self, task: &AgentTask, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let selected = self.selected.as_deref() == Some(task.id.as_str());
        let (icon, ink) = self.status_icon(task);
        let id = task.id.clone();
        let unread = self.store.is_unread(&task.id);
        let title = model::display_title(task).to_owned();
        div()
            .id(("task-row", idx))
            .h(px(ROW_HEIGHT))
            .flex_none()
            .rounded(px(5.0))
            .px(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .overflow_hidden()
            .when(selected, |el| el.bg(theme.selection_wash()))
            .hover(|s| if selected { s } else { s.bg(theme.palette.bg_tree_hover) })
            .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                pane.activate_row(&id.clone(), cx);
            }))
            .child(Icon::default().data(icon).with_size(px(ICON_SIZE)).text_color(ink))
            .child(
                Label::new(title)
                    .id(("task-title", idx))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if unread { theme.palette.fg_strong } else { theme.ink_muted() }),
            )
            .when(unread, |el| {
                el.child(
                    div()
                        .id(("unread-dot", idx))
                        .flex_none()
                        .ml_auto()
                        .size(px(UNREAD_DOT))
                        .rounded_full()
                        .bg(theme.accent())
                        .aria_label(i18n::text_catalogs(cx).tx("Unread", &[])),
                )
            })
            .into_any_element()
    }

    /// Empty state, AgentsView.tsx:811-823: `No agent tasks yet` with a
    /// `New Task…` link (the link's action is B4's page; the label renders).
    fn render_empty(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id("agents-empty")
            .flex_1()
            .p(px(IslandsTheme::SPACING.two))
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .child(
                Label::new(i18n::text_catalogs(cx).tx("No agent tasks yet", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
            )
            .child(
                Label::new(i18n::text_catalogs(cx).tx("New Task…", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.accent()),
            )
            .into_any_element()
    }

    /// Failed subscribe, AgentsView.tsx:488's `EmptyState title="Cannot load
    /// agent tasks"`.
    fn render_error(&self, message: &str, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id("agents-error")
            .flex_1()
            .p(px(IslandsTheme::SPACING.two))
            .child(
                Label::new(i18n::text_catalogs(cx).tx("Cannot load agent tasks", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.danger()),
            )
            .child(
                Label::new(message.to_owned())
                    .id("agents-error-detail")
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
            )
            .into_any_element()
    }
}

impl Render for AgentsPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let groups = self.store.groups();

        let body: AnyElement = if let Some(error) = self.store.error() {
            self.render_error(error, cx)
        } else if self.loading {
            div()
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Loading…", &[]))
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element()
        } else if groups.is_empty() {
            self.render_empty(cx)
        } else {
            let mut idx = 0usize;
            let rows: Vec<AnyElement> = groups
                .iter()
                .flat_map(|group| {
                    let mut out = vec![self.render_group_header(group, idx, cx)];
                    idx += 1;
                    for task in &group.tasks {
                        out.push(self.render_task_row(task, idx, cx));
                        idx += 1;
                    }
                    out
                })
                .collect();
            div()
                .id("agents-list-body")
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .py(px(spacing.half))
                .px(px(6.0))
                .children(rows)
                .into_any_element()
        };

        div()
            .id("agents-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(body)
            .child(Scrollbar::vertical(&self.scroll).id("agents-scrollbar-thumb").styles(|styles| {
                styles
                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(5.)).bg(theme.palette.scrollbar_thumb))
            }))
    }
}
