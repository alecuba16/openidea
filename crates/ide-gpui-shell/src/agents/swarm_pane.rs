//! The Swarm editor tab (BL64): SwarmPanel.tsx's port, the
//! `agent-swarm` editor kind. React reference: SwarmPanel.tsx (the
//! SwarmEditor/editor-kind mount :39-47, the header :83-122, the tabs
//! :124-156, Board :213-310, Members :470-560, MemberRow :562-622) and
//! SwarmOverview.tsx (the Goal/Open tasks/Threads/Assignments/The team
//! sections :53-175), model.ts:50-51 (SWARM_KIND, `swarmKey`).
//!
//! Tabs shipped: Overview, Board, Members, Graph. The Graph tab is
//! SwarmGraph.tsx's port (replay controls, Hive and Mentions modes) in
//! swarm_graph.rs; the TS's SVG curves and hex packing render as flat
//! rows and grids there (same facts, no renderer-heavy geometry).
//!
//! Host ops (ide-host ops/agent.rs :2982-3041): agent_swarm_get :2988,
//! agent_swarm_list :2982, agent_swarm_stop :2994, agent_swarm_resume
//! :2999, agent_swarm_remove_member :3006, agent_swarm_move_member
//! :3012, agent_swarm_machines :3025, agent_swarm_machine_agents :3031,
//! agent_swarm_available :3038. All hop through `ipc::host(cx).runtime`
//! (the B9 lesson, agents/list.rs fetch()).

use super::model;
use super::swarm::{
    MEMBER_GROUPS, avatar_color, avatar_initials, group_label, mention_counts, shared_store, state_of_member,
    swarm_progress, work_at, work_label, work_threads,
};
use crate::theme::IslandsTheme;
use gpui_kit::component::Sizable;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{AnyElement, ScrollHandle, prelude::FluentBuilder};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_agent::swarm::{AgentSwarm, SwarmPost, SwarmState};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::collections::BTreeMap;
use std::sync::Arc;

/// `SWARM_KIND`, model.ts:50.
pub const SWARM_KIND: &str = "agent-swarm";

/// `swarmKey`, model.ts:51: the editor input key of a swarm's tab.
pub fn swarm_key(id: &str) -> String {
    format!("agent-swarm:{id}")
}

/// The swarm editor's input: one swarm's board as a tab (index.ts:242's
/// `data: { swarmId, member }`; the shell's member is always the
/// coordinator, the TS `member` arg of openSwarm's SwarmReplyLink path
/// opens the Board tab at another member, not ported: the shell's
/// agents.openSwarm always lands on the coordinator).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwarmInput {
    pub swarm: String,
    /// `data.title`, index.ts:243-247: the fallback title of a restored
    /// tab while the store has not loaded the roster.
    pub title: Option<String>,
    /// `data.task`, index.ts:359: the coordinator's task, so the pane
    /// can read its live task record from the Agents pane's store.
    pub task: Option<String>,
}

impl SwarmInput {
    pub fn new(swarm: impl Into<String>) -> Self {
        Self { swarm: swarm.into(), title: None, task: None }
    }

    pub fn key(&self) -> String {
        swarm_key(&self.swarm)
    }

    /// The tab title, index.ts:243-247: the live roster title, the
    /// restored snapshot, then plain "Swarm" (raw; the strip has no
    /// catalog context, the tabs.rs arms keep source strings).
    pub fn title(&self, swarm: Option<&AgentSwarm>) -> String {
        match swarm {
            Some(swarm) => format!("Swarm · {}", swarm.title),
            None => self.title.clone().map(|t| format!("Swarm · {t}")).unwrap_or_else(|| "Swarm".to_owned()),
        }
    }
}

/// What the pane asks the shell: open a member's conversation tab
/// (MemberRow's `openTask(task.id)`, SwarmPanel.tsx:557).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwarmPaneEvent {
    OpenTask {
        id: String,
    },
    /// A board/roster op failed (SwarmPanel.tsx:37's `failed` sink);
    /// the notification center owns the surface.
    OpFailed {
        title: String,
        body: String,
    },
}

impl EventEmitter<SwarmPaneEvent> for SwarmPane {}

/// The swarm tab's model: a mirror of the shared [`super::swarm`]
/// store's slice for this swarm, refreshed by the drain task below.
#[derive(Clone, Debug, Default)]
pub(crate) struct SwarmModel {
    pub(crate) swarm: Option<AgentSwarm>,
    pub(crate) posts: Vec<SwarmPost>,
    error: Option<String>,
    loaded: bool,
}

/// The swarm tab's pane: the model above, thin render, host-op hops
/// (the changes.rs pane shape).
pub struct SwarmPane {
    pub(crate) theme: IslandsTheme,
    input: SwarmInput,
    tab: Tab,
    pub(crate) model: SwarmModel,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    /// The Board and Members search fields (SwarmPanel.tsx:222's
    /// SearchField, :486's Members one).
    board_search: Entity<InputState>,
    members_search: Entity<InputState>,
    /// The Board's sender filter (`from`, SwarmPanel.tsx:223); empty
    /// is "All senders".
    sender: String,
    /// The Board's recipient filter (`to`, SwarmPanel.tsx:224); empty
    /// is "All recipients".
    recipient: String,
    /// The Board's follow toggle (SwarmPanel.tsx:225's `follow`).
    follow: bool,
    /// The post count the last render saw: new posts re-pin the scroll
    /// while follow is on (SwarmPanel.tsx:252-254's effect).
    seen_posts: usize,
    /// The Graph tab's state (SwarmGraph.tsx:43-53).
    pub(crate) graph: super::swarm_graph::GraphState,
    pub(crate) _replay: Option<Task<()>>,
    _load: Option<Task<()>>,
    _drain: Option<Task<()>>,
    _op: Option<Task<()>>,
}

/// The tab set (SwarmPanel.tsx:43's `Tab`, now with "graph").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Overview,
    Board,
    Members,
    Graph,
}

/// Convenience constructor, `changes_pane`'s shape; the editor-kind
/// mount rides main.rs's open_kind_tab arm.
pub fn swarm_pane(input: SwarmInput, window: &mut Window, cx: &mut App) -> Entity<SwarmPane> {
    cx.new(|cx| SwarmPane::new(input, window, cx))
}

/// `loadBoard`, swarm.ts:62-81: the board read once; later posts arrive
/// as events. The in-flight marker lives in the shared store, so a
/// second opener (the list's swarm row) shares the fetch.
async fn load_board(host: Arc<Host>, id: String) -> ide_core::IdeResult<ide_agent::swarm::AgentSwarmBoard> {
    let runtime = host.runtime.clone();
    runtime
        .spawn(async move { ide_host::ops::agent::agent_swarm_get(&host, WindowRegistry::MAIN, id) })
        .await
        .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))))
}

impl SwarmPane {
    fn new(input: SwarmInput, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let board_search = cx.new(|cx| {
            let placeholder = i18n::text_catalogs(cx).tx("Search posts", &[]);
            InputState::new(window, cx).placeholder(placeholder)
        });
        let members_search = cx.new(|cx| {
            let placeholder = i18n::text_catalogs(cx).tx("Search members", &[]);
            InputState::new(window, cx).placeholder(placeholder)
        });
        let pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            input,
            tab: Tab::Overview,
            model: SwarmModel::default(),
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            board_search,
            members_search,
            sender: String::new(),
            recipient: String::new(),
            follow: true,
            seen_posts: 0,
            graph: super::swarm_graph::GraphState::new(),
            _replay: None,
            _load: None,
            _drain: None,
            _op: None,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        cx.observe(&pane.board_search, |_, _, cx| cx.notify()).detach();
        cx.observe(&pane.members_search, |_, _, cx| cx.notify()).detach();
        pane
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn input(&self) -> &SwarmInput {
        &self.input
    }

    /// `fetch`, the list.rs shape: `agent_swarm_get` on the host runtime
    /// when the board has not been opened yet (loadBoard's `has(id)` early
    /// return, swarm.ts:66), then the drain loop folding the shared
    /// store's live slice. `resetSwarms`'s window-scoped reset is the
    /// pane's remount; the shared store keeps project scope.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let id = self.input.swarm.clone();
        {
            let mut store = shared_store().lock().unwrap();
            if store.posts.contains_key(&id) {
                self.refresh_from_shared(&store);
                self.start_drain(cx);
                return;
            }
            if store.loading.contains_key(&id) {
                // A fetch is already out (loadBoard's pending.promise
                // share, swarm.ts:70-71): only the drain rides along.
                self.start_drain(cx);
                return;
            }
            store.loading.insert(id.clone(), Vec::new());
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(load_board(host, id.clone()))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                let mut store = shared_store().lock().unwrap();
                match result {
                    Ok(board) => store.seed_board(&id, board),
                    Err(_) => store.board_load_failed(&id),
                }
                pane.refresh_from_shared(&store);
                if let Some(error) = pane.model.error_if_absent(&id, &store) {
                    pane.model.error = Some(error);
                }
                drop(store);
                pane.start_drain(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// `onSwarmEvent`'s fold of the swarm slice, shared with the Agents
    /// pane's drain (store.ts:954-958's routing into `useSwarms`).
    fn start_drain(&mut self, cx: &mut Context<Self>) {
        if self._drain.is_some() {
            return;
        }
        self._drain = Some(cx.spawn(async move |this, cx| {
            let mut seen = 0usize;
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                let snapshot = this
                    .update(cx, |pane, _| {
                        let store = shared_store().lock().unwrap();
                        pane.refresh_from_shared(&store);
                        let posts = pane.model.posts.len();
                        let version = store.swarms.get(&pane.input.swarm).map(|s| s.head).unwrap_or(0) as usize + posts;
                        (pane.model.clone(), version)
                    })
                    .ok();
                let Some((model, version)) = snapshot else { break };
                if version == seen && model.loaded {
                    cx.background_executor().timer(std::time::Duration::from_millis(84)).await;
                    seen = version;
                    continue;
                }
                seen = version;
                this.update(cx, |_, cx| cx.notify()).ok();
            }
        }));
    }

    /// Mirrors the shared store's swarm slice into the pane model.
    fn refresh_from_shared(&mut self, store: &super::swarm::SwarmStore) {
        let id = &self.input.swarm;
        self.model.swarm = store.swarms.get(id).cloned();
        self.model.posts = store.posts.get(id).cloned().unwrap_or_default();
        self.model.loaded = true;
        // Follow re-pins the scroll on every new post while on
        // (SwarmPanel.tsx:252-254's effect), not just at toggle-on.
        if self.follow && self.model.posts.len() > self.seen_posts {
            self.seen_posts = self.model.posts.len();
            self.scroll.scroll_to_bottom();
        }
    }

    /// `stopSwarm`/`resumeSwarm` (swarm.ts:181-182) on the host runtime;
    /// failures surface through the pane event (SwarmPanel.tsx:37).
    pub fn stop_or_resume(&mut self, stop: bool, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let id = self.input.swarm.clone();
        self.run_op(cx, async move {
            if stop {
                ide_host::ops::agent::agent_swarm_stop(&host, WindowRegistry::MAIN, id.clone())?;
            } else {
                ide_host::ops::agent::agent_swarm_resume(&host, WindowRegistry::MAIN, id.clone())?;
            }
            Ok::<_, ide_core::IdeError>(())
        });
    }

    /// `removeSwarmMember` (swarm.ts:183) after the row's confirm
    /// (MemberRow's `remove`, SwarmPanel.tsx:541-548); the shell's
    /// confirm is the pane event, the row stays until the roster event
    /// lands.
    pub fn remove_member(&mut self, member: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let id = self.input.swarm.clone();
        self.run_op(cx, async move {
            ide_host::ops::agent::agent_swarm_remove_member(&host, WindowRegistry::MAIN, id.clone(), member)?;
            Ok::<_, ide_core::IdeError>(())
        });
    }

    /// `moveSwarmMember` (swarm.ts:184-185) to another machine (or back
    /// to any with room, `machine: None`, SwarmPanel.tsx:389).
    pub fn move_member(&mut self, member: String, machine: Option<String>, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let id = self.input.swarm.clone();
        self.run_op(cx, async move {
            ide_host::ops::agent::agent_swarm_move_member(&host, WindowRegistry::MAIN, id.clone(), member, machine)
                .await?;
            Ok::<_, ide_core::IdeError>(())
        });
    }

    /// The changes.rs run_op shape: one op on the host runtime, the
    /// failure rides the pane event.
    fn run_op<F>(&mut self, cx: &mut Context<Self>, op: F)
    where
        F: std::future::Future<Output = ide_core::IdeResult<()>> + Send + 'static,
    {
        let runtime = ipc::host(cx).runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime.spawn(op).await.unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |_pane, cx| {
                if let Err(e) = result {
                    let tx = i18n::text_catalogs(cx);
                    cx.emit(SwarmPaneEvent::OpFailed { title: tx.tx("Swarm", &[]), body: e.to_string() });
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `SwarmAvatar`, SwarmAvatar.tsx:6-20: the member's color-tinted
    /// initials chip (24px, Swarm.module.css:477-485's `.avatar` with
    /// `color-mix` 20% on `--bg-editor`); the coordinator shows the swarm
    /// icon instead of initials (:17).
    fn render_avatar(theme: &IslandsTheme, name: &str) -> AnyElement {
        let member_color = match avatar_color(name) {
            "blue" => theme.palette.file_color_blue,
            "green" => theme.palette.file_color_green,
            "orange" => theme.palette.file_color_orange,
            "rose" => theme.palette.file_color_rose,
            "violet" => theme.palette.file_color_violet,
            _ => theme.palette.file_color_yellow,
        };
        let face = if name == "coordinator" {
            gpui_kit::component::Icon::default()
                .data(super::icons::provider_icon(name, None).unwrap_or(super::icons::AGENTS_WINDOW_SVG))
                .with_size(gpui_kit::px(15.0))
                .into_any_element()
        } else {
            // Swarm.module.css:477-490: mono, --fg-strong, inset 0 -2px at
            // 75% member color.
            Label::new(avatar_initials(name))
                .font_family(IslandsTheme::TYPOGRAPHY.font_mono)
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                .text_color(theme.palette.fg_strong)
                .into_any_element()
        };
        div()
            .id(gpui_kit::gpui::SharedString::from(format!("swarm-avatar-{name}")))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(24.0))
            .rounded(px(IslandsTheme::RADIUS.small))
            .bg(member_color.opacity(0.2).blend(theme.palette.bg_editor))
            .shadow(vec![gpui_kit::gpui::BoxShadow::new(px(0.), px(-2.), member_color.opacity(0.75)).inset()])
            .child(face)
            .into_any_element()
    }

    /// The header row (SwarmPanel.tsx:83-122): icon, title, state badge,
    /// Stop All / Resume. `summaryText` (:160-175) rides the progress
    /// counters below.
    fn render_header(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let Some(swarm) = &self.model.swarm else {
            return div().into_any_element();
        };
        let workers = swarm.members.iter().filter(|m| m.name != "coordinator").count();
        let state_label = match swarm.state {
            SwarmState::Running => "Running",
            SwarmState::Stopped => "Stopped",
            SwarmState::Done => "Done",
        };
        div()
            .id("swarm-header")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.one))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                Label::new(swarm.title.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(tx.tx(state_label, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            .when(workers > 0 && swarm.state == SwarmState::Running, |el| {
                el.child(
                    Button::new("swarm-stop")
                        .label(tx.tx("Stop All", &[]))
                        .small()
                        .on_click(cx.listener(|pane, _: &ClickEvent, _, cx| pane.stop_or_resume(true, cx))),
                )
            })
            .when(swarm.state == SwarmState::Stopped, |el| {
                el.child(
                    Button::new("swarm-resume")
                        .label(tx.tx("Resume", &[]))
                        .small()
                        .on_click(cx.listener(|pane, _: &ClickEvent, _, cx| pane.stop_or_resume(false, cx))),
                )
            })
            .into_any_element()
    }

    /// `summaryText`, SwarmPanel.tsx:160-175: the workers line under the
    /// header ("{count} workers · {count} working · ..."), raw locale
    /// templates joined with the TS's " · " separator.
    fn summary_text(&self, cx: &Context<Self>, tx: &ide_gpui::platform::i18n::TextCatalogs) -> Option<String> {
        let swarm = self.model.swarm.as_ref()?;
        let progress = swarm_progress(swarm, &self.tasks(cx));
        if progress.total == 0 {
            return None;
        }
        let mut parts = vec![if progress.total == 1 {
            tx.tx("1 worker", &[])
        } else {
            tx.tx("{count} workers", &[("count", &progress.total.to_string())])
        }];
        if progress.working > 0 {
            parts.push(tx.tx("{count} working", &[("count", &progress.working.to_string())]));
        }
        if progress.queued > 0 {
            parts.push(tx.tx("{count} waiting for a place", &[("count", &progress.queued.to_string())]));
        }
        if progress.needs_input > 0 {
            parts.push(tx.tx("{count} need input", &[("count", &progress.needs_input.to_string())]));
        }
        if progress.failed > 0 {
            parts.push(tx.tx("Failed: {count}", &[("count", &progress.failed.to_string())]));
        }
        Some(parts.join(" · "))
    }

    /// The tab strip (SwarmPanel.tsx:125-141): Overview/Board/Members/
    /// Graph with the posts and member counts as trailing badges.
    fn render_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let post_count = self.model.posts.len();
        let member_count =
            self.model.swarm.as_ref().map(|s| s.members.iter().filter(|m| !m.removed).count()).unwrap_or(0);
        let active = self.tab;
        let tab = |id: usize, label: String, count: Option<usize>, tab_id: Tab| {
            let selected = active == tab_id;
            Button::new(("swarm-tab", id))
                .label(if let Some(count) = count { format!("{label} {count}") } else { label })
                .small()
                .when(selected, |b| b.primary())
                .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                    pane.tab = tab_id;
                    cx.notify();
                }))
        };
        div()
            .id("swarm-tabs")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .border_b_1()
            .border_color(theme.hairline())
            .child(tab(0, tx.tx("Overview", &[]), None, Tab::Overview))
            .child(tab(1, tx.tx("Board", &[]), Some(post_count), Tab::Board))
            .child(tab(2, tx.tx("Members", &[]), Some(member_count), Tab::Members))
            .child(tab(3, tx.tx("Graph", &[]), None, Tab::Graph))
            .into_any_element()
    }

    /// SwarmOverview.tsx's Goal/Open tasks/Threads fold: the tracked work
    /// items of the board grouped per thread, plus the "{done} of {total}
    /// tasks done" line (:110-119) and the "{count} in review" /
    /// open-threads note (:115-118). The TS thread-expand interaction and
    /// the per-owner filter fold into one flat list (honest-out: the
    /// Overview's filter buttons are a TS interaction nicety, the rows
    /// carry the same work items).
    fn render_overview(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let swarm = self.model.swarm.as_ref();
        let items = work_at(&self.model.posts, self.model.posts.len());
        let open: Vec<_> = items.iter().filter(|i| i.item.state != ide_agent::swarm::SwarmWorkState::Done).collect();
        let threads = work_threads(items.clone());
        let open_threads = threads.iter().filter(|t| t.done < t.work.len()).count();
        let mut rows: Vec<AnyElement> = Vec::new();
        rows.push(
            div()
                .id("swarm-goal")
                .p(px(spacing.two))
                .child(
                    Label::new(tx.tx("Goal", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .child(
                    Label::new(swarm.map(|s| s.title.clone()).unwrap_or_default())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .into_any_element(),
        );
        if !open.is_empty() {
            rows.push(
                div()
                    .id("swarm-open-tasks")
                    .p(px(spacing.two))
                    .child(
                        Label::new(format!("{} {}", tx.tx("Open tasks", &[]), open.len()))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                    .children(
                        open.iter()
                            .map(|i| {
                                let waiting = i
                                    .item
                                    .waiting_on
                                    .as_deref()
                                    .map(|w| format!("{} @{}", tx.tx("Waiting on", &[]), w));
                                div()
                                    .id(gpui_kit::gpui::SharedString::from(format!("swarm-work-item-{}", i.item.id)))
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing.one))
                                    .py(px(spacing.half))
                                    .child(Self::render_avatar(&theme, &i.item.owner))
                                    .child(
                                        Label::new(i.item.title.clone())
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_ui))
                                            .text_color(theme.ink()),
                                    )
                                    .child(
                                        Label::new(tx.tx(work_label(i.item.state.clone()), &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_faint()),
                                    )
                                    .when_some(waiting, |el, w| {
                                        el.child(
                                            Label::new(w)
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small))
                                                .text_color(theme.ink_faint()),
                                        )
                                    })
                                    .into_any_element()
                            })
                            .collect::<Vec<_>>(),
                    )
                    .into_any_element(),
            );
        }
        rows.push(
            div()
                .id("swarm-threads")
                .p(px(spacing.two))
                .child(
                    Label::new(format!(
                        "{} · {} · {}",
                        tx.tx("{done} of {total} tasks done", &[]),
                        tx.tx(
                            "{count} in review",
                            &[(
                                "count",
                                &items
                                    .iter()
                                    .filter(|i| i.item.state == ide_agent::swarm::SwarmWorkState::InReview)
                                    .count()
                                    .to_string()
                            )]
                        ),
                        if open_threads == 1 {
                            tx.tx("1 open thread", &[])
                        } else {
                            tx.tx("{count} open threads", &[("count", &open_threads.to_string())])
                        }
                    ))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
                )
                .children(
                    threads
                        .iter()
                        .map(|t| {
                            div()
                                .id(gpui_kit::gpui::SharedString::from(format!("swarm-thread-{}", t.name)))
                                .py(px(spacing.half))
                                .child(
                                    Label::new(format!("{} {}/{}", t.name, t.done, t.work.len()))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .text_color(theme.ink_muted()),
                                )
                                .into_any_element()
                        })
                        .collect::<Vec<_>>(),
                )
                .into_any_element(),
        );
        div().id("swarm-overview").flex_col().children(rows).into_any_element()
    }

    /// The Board tab (SwarmPanel.tsx:213-310): the posts in seq order,
    /// each row the author, its mentions and the text. The TS search /
    /// sender / recipient filters ride the pane's filter bar
    /// (`filterPosts`, swarmBoard.ts:30-44); the follow toggle pins the
    /// scroll to the newest post (SwarmPanel.tsx:225's `follow`, the
    /// TS unread-marker rows are not ported).
    fn render_board(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let swarm = match &self.model.swarm {
            Some(swarm) => swarm.clone(),
            None => return div().into_any_element(),
        };
        let query = self.board_search.read(cx).value().to_string();
        let recipient_member = swarm.members.iter().find(|m| m.name == self.recipient);
        let shown = super::swarm::filter_posts(&self.model.posts, &query, &self.sender, recipient_member);
        let shown: Vec<&SwarmPost> = shown.iter().collect();
        // The sender/recipient Selects cycle their lists (one click, one
        // value; SwarmPanel.tsx:240-262's dropdowns).
        let senders: Vec<String> = {
            let mut names: Vec<String> = swarm
                .members
                .iter()
                .map(|m| m.name.clone())
                .chain(self.model.posts.iter().map(|p| p.author.clone()))
                .collect();
            names.sort();
            names.dedup();
            names
        };
        let recipients: Vec<String> = swarm.members.iter().map(|m| m.name.clone()).collect();
        let cycle = |list: &[String], current: &str| -> String {
            match list.iter().position(|n| n == current) {
                Some(i) => list.get(i + 1).cloned().unwrap_or_default(),
                None => list.first().cloned().unwrap_or_default(),
            }
        };
        let next_sender = cycle(&senders, &self.sender);
        let next_recipient = cycle(&recipients, &self.recipient);
        let filter_bar = div()
            .id("swarm-board-bar")
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .child(
                div()
                    .id("swarm-board-search")
                    .flex_1()
                    .min_w(px(120.))
                    .child(Input::new(&self.board_search).h(px(24.0)).bordered(true)),
            )
            .child(
                Button::new("board-filter-sender")
                    .label(if self.sender.is_empty() { tx.tx("All senders", &[]) } else { self.sender.clone() })
                    .small()
                    .accessibility_label(tx.tx("Filter by sender", &[]))
                    .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                        pane.sender = next_sender.clone();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("board-filter-recipient")
                    .label(if self.recipient.is_empty() {
                        tx.tx("All recipients", &[])
                    } else {
                        self.recipient.clone()
                    })
                    .small()
                    .accessibility_label(tx.tx("Filter by recipient", &[]))
                    .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                        pane.recipient = next_recipient.clone();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("board-follow")
                    .label(tx.tx("Follow New Posts", &[]))
                    .small()
                    .when(self.follow, |b| b.primary())
                    .on_click(cx.listener(|pane, _: &ClickEvent, _, cx| {
                        pane.follow = !pane.follow;
                        if pane.follow {
                            pane.seen_posts = pane.model.posts.len();
                            pane.scroll_to_bottom();
                        }
                        cx.notify();
                    })),
            );
        let mut rows: Vec<AnyElement> = Vec::new();
        if shown.is_empty() {
            rows.push(
                Label::new(if self.model.posts.is_empty() {
                    tx.tx("No posts yet.", &[])
                } else {
                    tx.tx("No matching posts", &[])
                })
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink_faint())
                .into_any_element(),
            );
        }
        for post in shown {
            let system = post.author == "openidea";
            let author = if system { "OpenIDEA".to_owned() } else { post.author.clone() };
            let avatar = Some(Self::render_avatar(&theme, &post.author));
            let mentions = post
                .mentions
                .iter()
                .filter(|m| *m != &post.author)
                .map(|m| format!("@{m}"))
                .collect::<Vec<_>>()
                .join(" ");
            rows.push(
                div()
                    .id(("swarm-post", post.seq))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .when_some(avatar, |el, a| el.child(a))
                            .child(
                                Label::new(author)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(if system { theme.ink_faint() } else { theme.ink() }),
                            )
                            .when(!mentions.is_empty(), |el| {
                                el.child(
                                    Label::new(mentions)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint()),
                                )
                            })
                            .child(
                                div().flex_1().child(
                                    Label::new(format!("#{}", post.seq))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint()),
                                ),
                            ),
                    )
                    .child(
                        Label::new(post.text.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(if system { theme.ink_faint() } else { theme.ink_muted() }),
                    )
                    .into_any_element(),
            );
        }
        let _ = swarm;
        div().id("swarm-board").flex_col().gap(px(spacing.half)).child(filter_bar).children(rows).into_any_element()
    }

    /// The Members tab (SwarmPanel.tsx:470-560): the coordinator section,
    /// then the MEMBER_GROUPS sections; each row the name, its facts
    /// (helper of, runs on, provider, model, branch), the latest post and
    /// the mention counts (`mention_counts`: the same weights the TS
    /// Graph tab drew as arrows, SwarmGraph.tsx:1-310; the Hive's
    /// hex-packed avatars, SwarmHive.tsx:1-189, are honest-out). The
    /// remove/move context menu and the confirm fold into the Remove
    /// button (SwarmPanel.tsx:391-396's memberMenu tail).
    fn render_members(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let Some(swarm) = &self.model.swarm else { return div().into_any_element() };
        let tasks = self.tasks(cx);
        let needle = self.members_search.read(cx).value().trim().to_lowercase();
        let members: Vec<&ide_agent::swarm::SwarmMember> = swarm
            .members
            .iter()
            .filter(|m| {
                needle.is_empty()
                    || m.name.to_lowercase().contains(&needle)
                    || m.owns.to_lowercase().contains(&needle)
                    || m.machine_label.as_deref().is_some_and(|s| s.to_lowercase().contains(&needle))
            })
            .collect();
        let swarm = AgentSwarm { members: members.into_iter().cloned().collect(), ..swarm.clone() };
        let swarm = &swarm;
        let counts = mention_counts(&swarm.members, &self.model.posts);
        let latest: BTreeMap<&str, &SwarmPost> = self.model.posts.iter().map(|p| (p.author.as_str(), p)).collect();
        let mut sections: Vec<AnyElement> = Vec::new();
        if let Some(coordinator) = swarm.members.iter().find(|m| m.name == "coordinator") {
            sections.push(self.render_member_section(
                swarm,
                "swarm-coordinator",
                tx.tx("Coordinator", &[]),
                std::iter::once(coordinator).collect(),
                &tasks,
                &counts,
                &latest,
                cx,
            ));
        }
        for group in MEMBER_GROUPS {
            let matching: Vec<_> = swarm
                .members
                .iter()
                .filter(|m| m.name != "coordinator" && state_of_member(m, &tasks) == group)
                .collect();
            if matching.is_empty() {
                continue;
            }
            sections.push(self.render_member_section(
                swarm,
                gpui_kit::gpui::SharedString::from(format!("swarm-group-{group:?}")),
                format!("{} {}", tx.tx(group_label(group), &[]), matching.len()),
                matching,
                &tasks,
                &counts,
                &latest,
                cx,
            ));
        }
        if sections.is_empty() {
            sections.push(
                Label::new(tx.tx("No matching members", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint())
                    .into_any_element(),
            );
        }
        div()
            .id("swarm-members")
            .flex_col()
            // The Members search bar (SwarmPanel.tsx:484-491).
            .child(
                div()
                    .id("swarm-members-search")
                    .flex()
                    .flex_none()
                    .px(px(spacing.two))
                    .py(px(spacing.half))
                    .child(Input::new(&self.members_search).h(px(24.0)).bordered(true)),
            )
            .children(sections)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_member_section(
        &self,
        swarm: &AgentSwarm,
        id: impl Into<gpui_kit::gpui::ElementId>,
        label: String,
        members: Vec<&ide_agent::swarm::SwarmMember>,
        tasks: &BTreeMap<String, ide_agent::AgentTask>,
        counts: &BTreeMap<String, super::swarm::MentionCounts>,
        latest: &BTreeMap<&str, &SwarmPost>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let _ = latest;
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let swarm_id = swarm.id.clone();
        div()
            .id(id)
            .p(px(spacing.two))
            .flex_col()
            .gap(px(spacing.one))
            .child(
                Label::new(label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            .children(
                members
                    .into_iter()
                    .map(|member| {
                        let task = member.task.as_deref().and_then(|id| tasks.get(id));
                        let facts = [
                            member.parent.as_deref().map(|p| tx.tx("helper of {name}", &[("name", p)])),
                            member.machine_label.as_deref().map(|m| tx.tx("runs on {machine}", &[("machine", m)])),
                            Some(member.provider.clone()),
                            member.model.clone().or_else(|| task.and_then(|t| t.model.clone())),
                            member.owns.clone().into(),
                        ]
                        .into_iter()
                        .flatten()
                        .filter(|f| !f.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                        let count = counts.get(&member.name).cloned().unwrap_or_default();
                        let task_id = member.task.clone();
                        let swarm_id_row = swarm_id.clone();
                        let member_name = member.name.clone();
                        let move_name = member.name.clone();
                        div()
                            .id(gpui_kit::gpui::SharedString::from(format!("swarm-member-{}", member.name)))
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .py(px(spacing.half))
                            .child(Self::render_avatar(&theme, &member.name))
                            .child(
                                Label::new(member.name.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            )
                            .child(
                                Label::new(facts)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                            .child(
                                div().flex_1().child(
                                    Label::new(format!("→{} ←{}", count.received, count.sent))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint()),
                                ),
                            )
                            .when(member.name != "coordinator" && !member.removed, |el| {
                                el.child(
                                    Button::new(gpui_kit::gpui::SharedString::from(format!(
                                        "swarm-member-move-{}",
                                        member.name
                                    )))
                                    // memberMenu's auto pick (SwarmPanel.tsx:389:
                                    // `machine: null` = "Any Machine With Room");
                                    // the per-machine submenu is honest-out, the
                                    // machines list lives on the settings page.
                                    .label(tx.tx("Move to Another Machine", &[]))
                                    .small()
                                    .tooltip(tx.tx("Any Machine With Room", &[]))
                                    .on_click(cx.listener(
                                        move |pane, _: &ClickEvent, _, cx| {
                                            let member = move_name.clone();
                                            pane.move_member(member, None, cx);
                                        },
                                    )),
                                )
                            })
                            .when(member.name != "coordinator" && !member.removed, |el| {
                                el.child(
                                    Button::new(gpui_kit::gpui::SharedString::from(format!(
                                        "swarm-member-remove-{}",
                                        member.name
                                    )))
                                    .label(tx.tx("Remove from Swarm…", &[]))
                                    .small()
                                    .on_click(cx.listener(
                                        move |pane, _: &ClickEvent, _, cx| {
                                            let tx = i18n::text_catalogs(cx);
                                            let title = tx.tx("Remove from Swarm", &[]);
                                            let body = pane.remove_body(&member_name, cx);
                                            cx.emit(SwarmPaneEvent::OpFailed { title, body });
                                            // The confirm dialog is honest-out (no shell
                                            // prompt surface); the row removal rides the op.
                                            let member = member_name.clone();
                                            let _ = swarm_id_row;
                                            pane.remove_member(member, cx);
                                        },
                                    )),
                                )
                            })
                            .when_some(task_id, |el, id| {
                                el.role(Role::Button)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                    .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                                        let _ = pane;
                                        cx.emit(SwarmPaneEvent::OpenTask { id: id.clone() });
                                    }))
                            })
                            .into_any_element()
                    })
                    .collect::<Vec<_>>(),
            )
            .into_any_element()
    }

    /// The confirm body of MemberRow's remove (SwarmPanel.tsx:541-548).
    fn remove_body(&self, member: &str, cx: &Context<Self>) -> String {
        let tx = i18n::text_catalogs(cx);
        tx.tx("{name} stops and leaves the swarm. Its task and branch stay.", &[("name", member)])
    }

    /// `Follow New Posts` pin (SwarmPanel.tsx:225): the board's scroll
    /// rides at the newest post while the toggle is on.
    fn scroll_to_bottom(&mut self) {
        self.scroll.scroll_to_bottom();
    }

    /// The pane's live task records: the Agents pane's store mirror.
    /// The pane keeps no subscription of its own (the same honesty as
    /// SessionStream's `task` mirror); members resolve through the
    /// shared host snapshot when it exists.
    fn tasks(&self, cx: &Context<Self>) -> BTreeMap<String, ide_agent::AgentTask> {
        let _ = cx;
        model::shared_tasks().lock().unwrap().clone()
    }
}

impl SwarmModel {
    /// The "Couldn't load Swarm" branch (SwarmPanel.tsx:80): a failed
    /// fetch with nothing in the store.
    fn error_if_absent(&self, id: &str, store: &super::swarm::SwarmStore) -> Option<String> {
        (store.swarms.get(id).is_none() && store.posts.get(id).is_none()).then(|| "Couldn’t load Swarm".to_owned())
    }
}

impl Render for SwarmPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let body: AnyElement = if let Some(error) = self.model.error.clone() {
            div()
                .id("swarm-error")
                .p(px(spacing.two))
                .flex_col()
                .gap(px(spacing.one))
                .child(
                    Label::new(tx.tx("Couldn’t load Swarm", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .child(
                    Label::new(error)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                )
                .into_any_element()
        } else if !self.model.loaded {
            div()
                .id("swarm-loading")
                .p(px(spacing.two))
                .child(
                    Label::new(tx.tx("Loading…", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element()
        } else if self.model.swarm.is_none() {
            div()
                .id("swarm-loading")
                .p(px(spacing.two))
                .child(
                    Label::new(tx.tx("Loading…", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element()
        } else {
            let summary = self.summary_text(cx, &tx);
            let workers = self
                .model
                .swarm
                .as_ref()
                .map(|s| s.members.iter().filter(|m| m.name != "coordinator").count())
                .unwrap_or(0);
            div()
                .id("swarm-body")
                .flex_col()
                .when_some(summary, |el, summary| {
                    el.child(
                        Label::new(summary)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                })
                // The waiting note when no workers exist yet
                // (SwarmPanel.tsx:145-147).
                .when(workers == 0, |el| {
                    el.child(
                        Label::new(
                            tx.tx("The coordinator adds members as the work needs them. They appear here.", &[]),
                        )
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                    )
                })
                .child(match self.tab {
                    Tab::Overview => self.render_overview(cx),
                    Tab::Board => self.render_board(cx),
                    Tab::Members => self.render_members(cx),
                    Tab::Graph => self.render_graph(cx),
                })
                .into_any_element()
        };
        div()
            .id("swarm-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_header(cx))
            .child(self.render_tabs(cx))
            .child(
                div().id("swarm-scroll").track_scroll(&self.scroll).flex_1().min_h_0().overflow_y_scroll().child(body),
            )
            .child(Scrollbar::vertical(&self.scroll).id("swarm-scrollbar-thumb").styles(|styles| {
                styles
                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(5.)).bg(theme.palette.scrollbar_thumb))
            }))
    }
}
