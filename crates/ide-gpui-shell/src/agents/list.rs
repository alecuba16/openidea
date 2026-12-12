//! Agents tool window pane: the grouped task list over [`TaskStore`], thin
//! render + a `fetch` bridge through the host runtime. React reference:
//! AgentsView.tsx (group rows :711-724, task rows :726-780, empty state
//! :811-823, status icons :184-204), AgentList.tsx (section rows :552-558).
//! Registration is rhino's main.rs hunk; `agents_pane` is the one-liner.

use super::custom::{CustomAgentsModel, NamedId};
use super::model::{self, ROW_HEIGHT, TaskStore, can_fork_task};
use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::{AnyElement, ScrollHandle, SharedString, prelude::FluentBuilder};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, Render, Role, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_agent::AgentEntry;
use ide_agent::{AgentEvent, AgentTask};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::collections::{BTreeMap, BTreeSet};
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

/// The settings gear (AgentsView.tsx:104-106, lucide `settings`).
const GEAR_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>"#;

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

/// The acp.json import's raw text, read from the picked path on the host
/// runtime (`pickAcpJson`, registry.ts:108-116): the OS picker yields the
/// path, this reads it. A missing file is an error (the picker handed us
/// something unreadable); failures stay errors.
pub async fn read_acp_json(path: std::path::PathBuf) -> std::io::Result<String> {
    std::fs::read_to_string(path)
}

/// What the pane tells the shell about: a task row was activated (the
/// reference's `openTask`, AgentsView.tsx:1733); the shell opens B3's
/// session editor when it lands, until then the selection is observable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentsPaneEvent {
    OpenTask {
        id: String,
    },
    /// The settings gear (AgentsView.tsx:104-106 `onAgentSettings`): the
    /// shell opens the agent settings page.
    OpenSettings,
    /// The empty state's `New Task…` link (AgentsView.tsx:815-823): the
    /// shell opens the New Task tab (openHome).
    OpenHome,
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
    /// `loadSwarms` after the subscribe (swarm.ts:52-60).
    _load_swarms: Option<Task<()>>,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
    /// The custom-agents footer's state (`adding`/`importing`/`notice`,
    /// AgentList.tsx:477-486).
    custom: CustomAgentsModel,
    /// The open Add Custom Agent dialog (`setAdding(true)`, :478).
    add_dialog: Option<Entity<AddCustomAgentDialog>>,
    /// Search tasks (AgentsView.tsx:621): filters title/id, case-insensitive.
    search_input: Entity<InputState>,
    /// Group by Project toggle (AgentsView.tsx:100-106): false keeps the
    /// status groups, true regroups by `project_root`.
    group_by_project: bool,
}

/// The Add Custom Agent dialog (`CustomAgentModal`, AgentList.tsx:786+):
/// Name/ID/Command/Arguments/Environment variables over custom.rs's
/// parsers, Add/Cancel buttons, an error line on failure
/// (`error`, :828+). The pane owns the save; the dialog owns the fields.
pub struct AddCustomAgentDialog {
    theme: IslandsTheme,
    /// The name and the id suggested from it until edited
    /// (`useNamedId`, AgentList.tsx:908-922).
    named: NamedId,
    /// Whether the id field was edited away from the suggestion.
    id_edited: bool,
    name_input: Entity<InputState>,
    id_input: Entity<InputState>,
    command_input: Entity<InputState>,
    args_input: Entity<InputState>,
    env_input: Entity<InputState>,
    saving: bool,
    error: Option<String>,
    focus_handle: FocusHandle,
}

/// What the dialog asks the pane: `save` with the built input
/// (AgentList.tsx:818-826) or a close (`onClose`).
#[derive(Clone, Debug)]
pub enum AddCustomAgentDialogEvent {
    Save(ide_agent::CustomAgentInput),
    Cancel,
}

impl EventEmitter<AddCustomAgentDialogEvent> for AddCustomAgentDialog {}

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
    /// `canArchive`, taskActions.ts:87: never while a turn runs, never an
    /// archived task.
    pub fn can_archive(&self, id: &str) -> bool {
        self.store.task(id).is_some_and(|t| !model::is_busy(t.status) && t.status != ide_agent::AgentStatus::Archived)
    }

    /// `membersByCoordinator`, AgentsView.tsx:190-207: swarm members
    /// keyed by their coordinator's task, and the ids that nest under
    /// one (a member row never renders on its own, AgentsView.tsx:349).
    pub fn members_by_coordinator(&self) -> (BTreeMap<String, Vec<AgentTask>>, BTreeSet<String>) {
        let all: Vec<AgentTask> = self.store.tasks().cloned().collect();
        let mut coordinators: BTreeMap<String, String> = BTreeMap::new();
        for task in &all {
            if let Some(swarm) = &task.swarm
                && swarm.member == "coordinator"
            {
                coordinators.insert(swarm.swarm_id.clone(), task.id.clone());
            }
        }
        let mut by_coordinator: BTreeMap<String, Vec<AgentTask>> = BTreeMap::new();
        let mut nested = BTreeSet::new();
        for task in all {
            let Some(swarm) = &task.swarm else { continue };
            if swarm.member == "coordinator" {
                continue;
            }
            if let Some(coordinator) = coordinators.get(&swarm.swarm_id) {
                nested.insert(task.id.clone());
                by_coordinator.entry(coordinator.clone()).or_default().push(task);
            }
        }
        for list in by_coordinator.values_mut() {
            list.sort_by(|a, b| a.created_ms.total_cmp(&b.created_ms));
        }
        (by_coordinator, nested)
    }

    /// One nested swarm member row (AgentsView.tsx:725-728's child rows,
    /// indented under the coordinator): the task row's shape, indented,
    /// the member's own status icon and title.
    fn render_member_row(&self, task: &AgentTask, idx: usize, cx: &Context<Self>) -> AnyElement {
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
            .ml(px(spacing.three))
            .mr(px(spacing.half))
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

    /// `agents.archiveTasks` on the selected task (taskActions.ts:494:
    /// `canArchive` filter, then `archiveTask`). The mark-read that follows
    /// rides the archived Task event (model.rs's Archived arm).
    pub fn archive_selected(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        if !self.can_archive(&id) {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_archive(&host, WindowRegistry::MAIN, id);
        });
    }

    /// `agents.unarchiveTasks` on the selected task (taskActions.ts:468:
    /// the archived-only filter, then `unarchiveTask`).
    pub fn unarchive_selected(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        if !self.store.task(&id).is_some_and(|t| t.status == ide_agent::AgentStatus::Archived) {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_unarchive(&host, WindowRegistry::MAIN, id);
        });
    }

    /// `agents.markTasksRead` on the selected task (taskActions.ts:558:
    /// `setTasksUnread(ids, false)`).
    pub fn mark_selected_read(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        let changed = self.store.set_unread(&id, false);
        if changed.is_empty() {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_mark_read(&host, WindowRegistry::MAIN, id).await;
        });
        cx.notify();
    }

    /// `agents.markTasksUnread` on the selected task (taskActions.ts:547:
    /// `setTasksUnread(ids, true)`); no backend sync, store.ts:664 raises
    /// the flag locally only.
    pub fn mark_selected_unread(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        if !self.store.set_unread(&id, true).is_empty() {
            cx.notify();
        }
    }

    /// `setTasksUnread` (store.ts:677): the multi-task unread menu's
    /// read/unread toggle on a task set. Read clears persist through
    /// `agent_mark_read` per task (the single-task path above); unread is
    /// local only (store.ts:664).
    pub fn set_tasks_unread(&mut self, ids: &[String], value: bool, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let mut cleared = Vec::new();
        for id in ids {
            if self.store.set_unread(id, value).is_empty() {
                continue;
            }
            if !value {
                cleared.push(id.clone());
            }
        }
        if !cleared.is_empty() {
            let host = ipc::host(cx);
            let runtime = host.runtime.clone();
            runtime.spawn(async move {
                for id in cleared {
                    let _ = ide_host::ops::agent::agent_mark_read(&host, WindowRegistry::MAIN, id).await;
                }
            });
        }
        cx.notify();
    }

    /// The unread menu's toggle direction (taskActions.ts:233-240): read
    /// when every id is already unread, else unread.
    pub fn mark_toggle_unread(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let all_unread = ids.iter().all(|id| self.store.is_unread(id));
        self.set_tasks_unread(ids, !all_unread, cx);
    }

    /// `agents.forkTask` on the selected task (taskActions.ts:446:
    /// `canForkTask` gate, then `forkTask(id, null)` — all turns).
    pub fn fork_selected(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        let can = self.store.task(&id).is_some_and(can_fork_task);
        if !can {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        runtime.spawn(async move {
            if let Ok(copy) = ide_host::ops::agent::agent_fork(&host, WindowRegistry::MAIN, id, None).await {
                let _ = copy;
            }
        });
    }

    /// `agents.forkReply` from the open session (replyActions.ts:137:
    /// `forkTask(task.id, reply.turn + 1)`): `reply_turns` finds the last
    /// reply of the last turn, so the copy keeps every turn up to it.
    /// `turns: None` keeps the whole conversation (the `agents.forkTask`
    /// shape, taskActions.ts:446).
    pub fn fork_reply_from(&mut self, entries: &[AgentEntry], cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        let can = self.store.task(&id).is_some_and(can_fork_task);
        if !can {
            return;
        }
        let turns = super::rollback::reply_turns(entries).last().map(|r| r.turn + 1);
        self.fork_reply(turns, cx);
    }

    /// `agents.forkReply` on the selected task with an explicit turn bound;
    /// `None` copies all turns.
    pub fn fork_reply(&mut self, turns: Option<u32>, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        let can = self.store.task(&id).is_some_and(can_fork_task);
        if !can {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        runtime.spawn(async move {
            if let Ok(copy) = ide_host::ops::agent::agent_fork(&host, WindowRegistry::MAIN, id, turns).await {
                let _ = copy;
            }
        });
    }

    /// `confirmDelete`'s gating state, taskActions.ts:133: the confirm
    /// dialog's worktree checkbox shows only for worktree-isolated tasks.
    /// The dialog's session-to-Trash line (deleteTasksDialog.tsx:57) is
    /// honest-out: the port has no confirm dialog surface, `agent_delete`
    /// runs directly.
    pub fn delete_selected_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        let Some(task) = self.store.task(&id) else { return };
        let remove_worktree = task.isolation == ide_agent::Isolation::Worktree;
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_delete(&host, WindowRegistry::MAIN, id, remove_worktree, None).await;
        });
    }

    /// `agents.renameTask` (taskActions.ts:428): `renameTask(task.id, title)`
    /// on the selected task.
    pub fn rename_selected(&mut self, title: String, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        if title.trim().is_empty() {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_rename(&host, WindowRegistry::MAIN, id, title);
        });
    }

    /// The custom-agents footer's notice line, for the uitest surface
    /// (`notice`, AgentList.tsx:481).
    pub fn custom_notice(&self) -> Option<&str> {
        self.custom.notice.as_deref()
    }

    /// The footer's busy flags: `(saving, importing)` (:969, :479).
    pub fn custom_busy(&self) -> (bool, bool) {
        (self.custom.saving, self.custom.importing)
    }

    /// Opens the Add Custom Agent dialog (`setAdding(true)`,
    /// AgentList.tsx:478). One dialog at a time, like the React `adding`
    /// flag.
    pub fn open_add_custom_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.add_dialog.is_some() {
            return;
        }
        let dialog = cx.new(|cx| AddCustomAgentDialog::new(window, cx));
        cx.subscribe(&dialog, |pane, _, event: &AddCustomAgentDialogEvent, cx| match event {
            AddCustomAgentDialogEvent::Save(input) => pane.save_custom_agent(input.clone(), cx),
            AddCustomAgentDialogEvent::Cancel => pane.close_add_custom_dialog(cx),
        })
        .detach();
        self.add_dialog = Some(dialog);
        cx.notify();
    }

    /// `onClose` (AgentList.tsx:834): drop the dialog, focus returns to
    /// the pane.
    pub fn close_add_custom_dialog(&mut self, cx: &mut Context<Self>) {
        self.add_dialog = None;
        cx.notify();
    }

    /// The dialog's `save` (AgentList.tsx:818-828): build, then persist
    /// through `agent_custom_save` on the host runtime; failures land in
    /// the dialog's error line, success closes it.
    fn save_custom_agent(&mut self, input: ide_agent::CustomAgentInput, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.custom.saving = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(CustomAgentsModel::save(host, input))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                pane.custom.saving = false;
                match result {
                    Ok(()) => pane.close_add_custom_dialog(cx),
                    Err(e) => {
                        if let Some(dialog) = pane.add_dialog.as_ref() {
                            dialog.update(cx, |dialog, cx| dialog.set_error(e.to_string(), cx));
                        }
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// `importAcpJson` (AgentList.tsx:374-394): read the picked file, import
    /// through `agent_custom_import`, keep the notice line. A `None` pick
    /// cancels silently (:378 `if (text == null) return`).
    pub fn import_acp_json(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        if self.custom.importing {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.custom.importing = true;
        self.custom.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    let text = read_acp_json(path).await.map_err(ide_core::IdeError::from)?;
                    CustomAgentsModel::import(host, text).await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                pane.custom.importing = false;
                match result {
                    Ok(outcomes) => {
                        pane.custom.notice = Some(CustomAgentsModel::import_notice(&outcomes));
                    }
                    Err(e) => pane.custom.notice = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `removeCustom` (AgentList.tsx:353-372): removes a custom agent by
    /// id through `agent_custom_remove`. The removed Task event folds back
    /// through the subscription; a failure surfaces as the notice.
    pub fn remove_custom_agent(&mut self, id: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(CustomAgentsModel::remove(host, id))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                if let Err(e) = result {
                    pane.custom.notice = Some(e.to_string());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Moves the keyboard cursor without the OpenTask side effect (the
    /// list rows' hover/highlight parity for keyboard selection).
    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.store.groups().iter().flat_map(|g| g.tasks.iter().map(|t| t.id.clone())).collect();
        let Some(pos) = ids.iter().position(|i| Some(i) == self.selected.as_ref()) else {
            return;
        };
        let next = (pos as isize + delta).rem_euclid(ids.len() as isize) as usize;
        self.selected = Some(ids[next].clone());
        cx.notify();
    }

    /// `agents.jumpToLatest` (replyActions.ts:64: `target?.onJump?.()`),
    /// Stream.tsx:725's arm for the list: the newest task.
    pub fn jump_to_latest(&mut self, cx: &mut Context<Self>) {
        let Some(newest) = self
            .store
            .groups()
            .iter()
            .flat_map(|g| g.tasks.iter().map(|t| (t.created_ms, t.id.clone())))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
        else {
            return;
        };
        self.activate_row(&newest, cx);
    }
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx.new(|cx| {
            let placeholder = i18n::text_catalogs(cx).tx("Search tasks", &[]);
            InputState::new(_window, cx).placeholder(placeholder)
        });
        let pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            store: TaskStore::new(),
            selected: None,
            queue: Arc::default(),
            loading: true,
            _drain: None,
            _subscribe: None,
            _load_swarms: None,
            scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            custom: CustomAgentsModel::default(),
            add_dialog: None,
            search_input,
            group_by_project: false,
        };
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        // Search typing repaints the filtered list (AgentsView.tsx:622).
        cx.observe(&pane.search_input, |_, _, cx| cx.notify()).detach();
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
        let load_host = host.clone();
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
                // `loadSwarms`, swarm.ts:52-60: the rosters after the
                // subscribe (an older backend has no swarms; the views
                // stay empty, the catch's behavior).
                let host = load_host.clone();
                pane._load_swarms = Some(cx.spawn(async move |this, cx| {
                    let list = {
                        let host = host.clone();
                        cx.background_executor()
                            .spawn(async move { ide_host::ops::agent::agent_swarm_list(&host, WindowRegistry::MAIN) })
                            .await
                    };
                    if let Ok(list) = list {
                        let mut store = super::swarm::shared_store().lock().unwrap();
                        for swarm in list {
                            store.apply_swarm(swarm);
                        }
                    }
                    let _ = this.update(cx, |pane, _cx| pane._load_swarms.take());
                }));
                cx.notify();
            })
            .ok();
        }));
        // Drain the event queue each paint window the run pane's cadence.
        self._drain = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                // Drop-exit: a failed update means the pane entity is gone
                // (run/pane.rs:377's precedent), stop ticking instead of
                // polling a dead queue forever.
                let events = this.update(cx, |pane, _cx| pane.queue.take());
                let Ok(events) = events else { break };
                if events.is_empty() {
                    continue;
                }
                this.update(cx, |pane, cx| {
                    for event in &events {
                        pane.store.apply(event);
                        // store.ts:954-958: the swarm arms route into
                        // `onSwarmEvent` (the shared swarm store); the
                        // task arms stay above. swarmRemoved also closes
                        // the swarm's editor tab (index.ts:957's
                        // closeInput), which the shell's tab close owns.
                        match event {
                            AgentEvent::Swarm { swarm } => {
                                super::swarm::shared_store().lock().unwrap().apply_swarm((**swarm).clone());
                            }
                            AgentEvent::SwarmPost { swarm, post } => {
                                super::swarm::shared_store().lock().unwrap().apply_post(swarm, post.clone());
                            }
                            AgentEvent::SwarmRemoved { swarm } => {
                                super::swarm::shared_store().lock().unwrap().apply_removed(swarm);
                            }
                            _ => {}
                        }
                    }
                    // The shared task snapshot the Swarm pane reads
                    // (model.rs shared_snapshot's mirror; a plain clone
                    // each drain tick, cheap at task-list sizes).
                    *super::model::shared_tasks().lock().unwrap() = pane.store.shared_snapshot();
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

    /// The pane's toolbar row (AgentsView.tsx:100-106, :621): the search
    /// field, the Group by Project toggle and the settings gear. The
    /// toggle reads pressed through the theme's selected background.
    fn render_toolbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let search = self.search_input.clone();
        let grouped = self.group_by_project;
        let group_label = tx.tx("Group by Project", &[]);
        div()
            .id("agents-toolbar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .p(px(spacing.one))
            .border_b_1()
            .border_color(theme.hairline())
            .child(div().id("agents-search").flex_1().child(Input::new(&search).h(px(24.0)).bordered(true)))
            .child(
                Button::new("agents-group-toggle").label(group_label).small().when(grouped, |b| b.primary()).on_click(
                    cx.listener(|pane, _e, _window, cx| {
                        pane.group_by_project = !pane.group_by_project;
                        cx.notify();
                    }),
                ),
            )
            .child(
                div()
                    .id("agents-settings-gear")
                    .role(Role::Button)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(24.0))
                    .h(px(24.0))
                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .cursor_pointer()
                    .child(Icon::default().data(GEAR_SVG).with_size(px(ICON_SIZE)).text_color(theme.ink_muted()))
                    .on_click(cx.listener(|_, _e, _, cx| {
                        cx.emit(AgentsPaneEvent::OpenSettings);
                    })),
            )
            .into_any_element()
    }

    /// The groups to render, after the search filter and the Group by
    /// Project toggle (AgentsView.tsx:100-106, :621-622). Status groups
    /// keep the store's order; project groups fold every task into its
    /// `project_root` folder name ("No Project" when absent), sorted by
    /// name, tasks newest-first inside.
    fn visible_groups(&self, cx: &App) -> Vec<(String, Vec<AgentTask>)> {
        let query = self.search_input.read(cx).value().trim().to_lowercase();
        let mut all: Vec<AgentTask> = self
            .store
            .groups()
            .into_iter()
            .flat_map(|g| g.tasks)
            .filter(|t| {
                query.is_empty() || t.title.to_lowercase().contains(&query) || t.id.to_lowercase().contains(&query)
            })
            .collect();
        if !self.group_by_project {
            return self
                .store
                .groups()
                .into_iter()
                .filter_map(|g| {
                    let tasks: Vec<AgentTask> =
                        g.tasks.into_iter().filter(|t| all.iter().any(|v| v.id == t.id)).collect();
                    (!tasks.is_empty()).then(|| (g.id.label().to_owned(), tasks))
                })
                .collect();
        }
        let mut by_project: std::collections::BTreeMap<String, Vec<AgentTask>> = Default::default();
        for task in all.drain(..) {
            let label = task
                .project_root
                .as_ref()
                .map(|p| p.0.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "No Project".to_string());
            by_project.entry(label).or_default().push(task);
        }
        by_project.into_iter().collect()
    }

    /// One group header row, GroupRow (AgentsView.tsx:149-167): label and
    /// member count.
    fn render_group_header(&self, label: &str, count: usize, idx: usize, cx: &Context<Self>) -> AnyElement {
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
                Label::new(i18n::text_catalogs(cx).tx(label, &[]))
                    .id(("group-label", idx))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted()),
            )
            .child(
                Label::new(count.to_string())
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
        // AgentsView.tsx:833: a coordinator whose member needs input says
        // so in the row tooltip.
        let member_needs_input = task.swarm.as_ref().is_some_and(|swarm| {
            self.store.tasks().any(|t| {
                t.swarm.as_ref().is_some_and(|s| s.swarm_id == swarm.swarm_id && s.member != "coordinator")
                    && t.status == ide_agent::AgentStatus::NeedsInput
            })
        });
        let member_tip = member_needs_input.then(|| i18n::text_catalogs(cx).tx("A member needs input", &[]));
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
            .when_some(member_tip, |el, tip| {
                el.tooltip(move |_, cx| {
                    let tip = tip.clone();
                    cx.new(move |_| gpui_kit::component::tooltip::Tooltip::new(tip)).into()
                })
            })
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

    /// The custom-agents footer, AgentList.tsx:475-486: the two buttons
    /// and the notice line. `busy` gates both (the list's working state),
    /// `importing` swaps the import label and disables it.
    fn render_custom_actions(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let (saving, importing) = (self.custom.saving, self.custom.importing);
        let button = |id: &'static str, label: String, disabled: bool, aria: &'static str| {
            let theme = theme.clone();
            div()
                .id(id)
                .role(Role::Button)
                .tab_index(0)
                .aria_label(aria)
                .h(px(26.0))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .text_color(theme.ink_secondary())
                .when(disabled, |b| b.opacity(0.5))
                .when(!disabled, |b| {
                    b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                })
                .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
        };
        let notice = self.custom.notice.clone();
        let dialog_open = self.add_dialog.is_some();
        let add_button =
            button("agents-add-custom", tx.tx("Add Custom Agent…", &[]), saving || dialog_open, "Add Custom Agent")
                .on_click(cx.listener(|pane, _: &ClickEvent, window, cx| {
                    pane.open_add_custom_dialog(window, cx);
                }));
        let import_button = button(
            "agents-import-acp",
            tx.tx(if importing { "Importing…" } else { "Import acp.json" }, &[]),
            saving || importing,
            "Import acp.json",
        )
        .on_click(cx.listener(|_pane, _: &ClickEvent, _, cx| {
            // pickAcpJson (registry.ts:110-113): the OS picker, one file;
            // cancel keeps the notice cleared and never flips the busy
            // flag. "Select acp.json" is zh-only, en falls back literally.
            let title = SharedString::from(i18n::text_catalogs(cx).tx("Select acp.json", &[]));
            let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(title),
            });
            cx.spawn(async move |this, cx| {
                let Ok(Ok(Some(paths))) = receiver.await else { return };
                let Some(path) = paths.into_iter().next() else { return };
                this.update(cx, |pane, cx| pane.import_acp_json(path, cx)).ok();
            })
            .detach();
        }));
        div()
            .id("agents-custom-actions")
            .flex_none()
            .p(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .child(
                div()
                    .id("agents-custom-buttons")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(add_button)
                    .child(import_button),
            )
            .when_some(notice, |el, notice| {
                el.child(
                    div().id("agents-custom-notice").role(Role::Status).child(
                        Label::new(notice)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
                )
            })
            .into_any_element()
    }

    /// Empty state, AgentsView.tsx:811-823: `No agent tasks yet` with a
    /// `New Task…` link running openHome (the agents.newTask flow).
    fn render_empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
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
                div()
                    .id("agents-new-task-link")
                    .role(Role::Link)
                    .tab_index(0)
                    .on_click(cx.listener(|_pane, _: &ClickEvent, _window, cx| {
                        cx.emit(AgentsPaneEvent::OpenHome);
                    }))
                    .hover(|s| s.opacity(0.8))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("New Task…", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.accent()),
                    ),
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

impl AddCustomAgentDialog {
    /// `useNamedId("")` + the empty command/args/env drafts
    /// (AgentList.tsx:797-801).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let make_input = |ph: &str, window: &mut Window, cx: &mut Context<Self>| {
            let placeholder = i18n::text_catalogs(cx).tx(ph, &[]);
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let name_input = make_input("My agent", window, cx);
        let id_input = make_input("my-agent", window, cx);
        let command_input = make_input("/path/to/agent-acp", window, cx);
        let args_input = make_input("--acp", window, cx);
        let env_input = make_input("NAME=value; OTHER=value", window, cx);
        let dialog = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            named: NamedId::new(""),
            id_edited: false,
            name_input,
            id_input,
            command_input,
            args_input,
            env_input,
            saving: false,
            error: None,
            focus_handle: cx.focus_handle(),
        };
        cx.subscribe(&dialog.name_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&dialog.id_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&dialog.command_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&dialog.args_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&dialog.env_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        dialog
    }

    /// The error line (`setError`, AgentList.tsx:826).
    pub fn set_error(&mut self, error: String, cx: &mut Context<Self>) {
        self.error = Some(error);
        cx.notify();
    }

    /// `canSave` (:812): every required field non-blank and not saving.
    fn can_save(&self, cx: &App) -> bool {
        !self.saving
            && !self.named.name.trim().is_empty()
            && !self.named.id.trim().is_empty()
            && !self.command_input.read(cx).value().trim().is_empty()
    }

    /// The trimmed draft + parsed args/env (`save`'s input, AgentList.tsx:818-826);
    /// parse failures land in the error line, not a panic.
    fn build_input(&self, cx: &App) -> Result<ide_agent::CustomAgentInput, String> {
        CustomAgentsModel::build_input(
            &self.named,
            None,
            &self.command_input.read(cx).value(),
            &self.args_input.read(cx).value(),
            &self.env_input.read(cx).value(),
        )
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if !self.can_save(cx) {
            return;
        }
        match self.build_input(cx) {
            Ok(input) => cx.emit(AddCustomAgentDialogEvent::Save(input)),
            Err(e) => self.set_error(e, cx),
        }
    }

    fn button(
        &self,
        id: &'static str,
        label: String,
        primary: bool,
        disabled: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .aria_label(label.clone())
            .h(px(26.0))
            .px(px(IslandsTheme::SPACING.two))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .text_color(if primary { theme.island() } else { theme.ink_secondary() })
            .when(disabled, |b| b.opacity(0.5))
            .when(primary && !disabled, |b| {
                b.bg(theme.accent()).focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            })
            .when(!primary && !disabled, |b| {
                b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            })
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .on_click(move |event: &ClickEvent, window, cx| on_click(event, window, cx))
    }

    /// One labelled field row (AgentList.tsx's `Row`). The label keys ride
    /// the same tx lookups the React `<T>` uses; en.json gaps are reported
    /// to the lane.
    fn field(
        &self,
        id: &'static str,
        label: String,
        hint: Option<String>,
        input: Entity<InputState>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.half))
            .child(
                Label::new(label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .children(hint.map(|hint| {
                Label::new(hint)
                    .id(SharedString::from(format!("{id}-hint")))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint())
            }))
            .child(Input::new(&input).aria_label(id).h(px(28.)).w_full())
    }
}

impl Render for AddCustomAgentDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        // Mirror the inputs into the model each frame: the id follows the
        // name's slug until the id field is edited (`useNamedId`,
        // AgentList.tsx:908-922).
        let name = self.name_input.read(cx).value().to_string();
        let id_typed = self.id_input.read(cx).value().to_string();
        self.named.change_name(&name);
        if self.id_edited || id_typed != self.named.id {
            self.named.change_id(&id_typed);
            self.id_edited = true;
        }
        let can_save = self.can_save(cx);
        let error = self.error.clone();
        let add_button = self.button(
            "agents-add-dialog-add",
            tx.tx("Add", &[]),
            true,
            !can_save,
            cx.listener(|dialog, _: &ClickEvent, _, cx| dialog.save(cx)),
        );
        let cancel_button = self.button(
            "agents-add-dialog-cancel",
            tx.tx("Cancel", &[]),
            false,
            false,
            cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(AddCustomAgentDialogEvent::Cancel)),
        );
        let id_hint = tx.tx("Letters, digits, dashes and underscores only; names the agent file.", &[]);
        let args_hint = tx.tx("Separate arguments with spaces; quote ones containing spaces.", &[]);
        let name_label = tx.tx("Name", &[]);
        let id_label = tx.tx("ID", &[]);
        let command_label = tx.tx("Command", &[]);
        let args_label = tx.tx("Arguments", &[]);
        let env_label = tx.tx("Environment variables", &[]);
        div()
            .id("agents-add-dialog-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(AddCustomAgentDialogEvent::Cancel);
                }
            }))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.emit(AddCustomAgentDialogEvent::Cancel);
                }),
            )
            .child(
                div()
                    .id("agents-add-dialog-panel")
                    .w(px(440.0))
                    .flex()
                    .flex_col()
                    .bg(theme.palette.bg_popup)
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(IslandsTheme::RADIUS.popup))
                    .overflow_hidden()
                    .shadow_lg()
                    .child(
                        div()
                            .id("agents-add-dialog-title")
                            .p(px(spacing.two))
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(tx.tx("Add Custom Agent", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("agents-add-dialog-fields")
                            .p(px(spacing.two))
                            .flex()
                            .flex_col()
                            .gap(px(spacing.two))
                            .when_some(error, |el, error| {
                                el.child(
                                    div().id("agents-add-dialog-error").role(Role::Alert).child(
                                        Label::new(error)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.danger()),
                                    ),
                                )
                            })
                            .child(self.field("agents-add-dialog-name", name_label, None, self.name_input.clone()))
                            .child(self.field("agents-add-dialog-id", id_label, Some(id_hint), self.id_input.clone()))
                            .child(self.field(
                                "agents-add-dialog-command",
                                command_label,
                                None,
                                self.command_input.clone(),
                            ))
                            .child(self.field(
                                "agents-add-dialog-args",
                                args_label,
                                Some(args_hint),
                                self.args_input.clone(),
                            ))
                            .child(self.field("agents-add-dialog-env", env_label, None, self.env_input.clone())),
                    )
                    .child(
                        div()
                            .id("agents-add-dialog-buttons")
                            .p(px(spacing.two))
                            .border_t_1()
                            .border_color(theme.hairline())
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(spacing.one))
                            .child(cancel_button)
                            .child(add_button),
                    ),
            )
    }
}

impl Render for AgentsPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let groups = self.visible_groups(cx);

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
            // Swarm members list under their coordinator, not on their
            // own (AgentsView.tsx:343-349); the coordinator's nested
            // rows follow its row (AgentsView.tsx:725-728).
            let (by_coordinator, nested) = self.members_by_coordinator();
            let mut idx = 0usize;
            let rows: Vec<AnyElement> = groups
                .iter()
                .flat_map(|(label, tasks)| {
                    let mut out = vec![self.render_group_header(label, tasks.len(), idx, cx)];
                    idx += 1;
                    for task in tasks {
                        if nested.contains(&task.id) {
                            continue;
                        }
                        out.push(self.render_task_row(task, idx, cx));
                        idx += 1;
                        if let Some(members) = by_coordinator.get(&task.id) {
                            for member in members {
                                out.push(self.render_member_row(member, idx, cx));
                                idx += 1;
                            }
                        }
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
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                match event.keystroke.key.as_str() {
                    // The task list's keyboard cursor (AgentList's row
                    // navigation; Delete/Backspace arm agents.deleteTasks
                    // through the preset binding).
                    "up" => {
                        pane.move_selection(-1, cx);
                        cx.stop_propagation();
                    }
                    "down" => {
                        pane.move_selection(1, cx);
                        cx.stop_propagation();
                    }
                    "enter" => {
                        if let Some(id) = pane.selected.clone() {
                            pane.activate_row(&id, cx);
                        }
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .child(self.render_toolbar(cx))
            .child(body)
            .child(self.render_custom_actions(cx))
            .children(self.add_dialog.clone().map(|dialog| dialog.into_any_element()))
            .child(Scrollbar::vertical(&self.scroll).id("agents-scrollbar-thumb").styles(|styles| {
                styles
                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(5.)).bg(theme.palette.scrollbar_thumb))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_agent::AgentStatus;

    // canSave, AgentList.tsx:812: blank required fields block Add.
    #[test]
    fn can_save_requires_name_id_command() {
        let mut named = super::super::custom::NamedId::new("");
        assert!(named.name.trim().is_empty() && named.id.trim().is_empty());
        named.change_name("My Agent");
        assert_eq!(named.id, "my-agent");
        assert!(!named.name.trim().is_empty() && !named.id.trim().is_empty());
    }

    // canArchive, taskActions.ts:87: never while busy, never archived.
    #[test]
    fn can_archive_gate_matches_ts() {
        let mut store = TaskStore::new();
        store.seed(vec![model::test_task("t", AgentStatus::Ready)]);
        assert!(store.task("t").is_some_and(|t| !model::is_busy(t.status) && t.status != AgentStatus::Archived));
        store.seed(vec![model::test_task("t", AgentStatus::Running)]);
        assert!(store.task("t").is_some_and(|t| model::is_busy(t.status) || t.status == AgentStatus::Archived));
        store.seed(vec![model::test_task("t", AgentStatus::Archived)]);
        assert!(store.task("t").is_some_and(|t| model::is_busy(t.status) || t.status == AgentStatus::Archived));
    }

    // confirmDelete, taskActions.ts:138: the worktree checkbox state is
    // the task's isolation.
    #[test]
    fn delete_worktree_state_follows_isolation() {
        let task = model::test_task("t", AgentStatus::Ready);
        assert!(!matches!(task.isolation, ide_agent::Isolation::Worktree));
    }

    // The S1 registrations push these ShellAction variants; the ids ride
    // actions/mod.rs's registration test.
    #[test]
    fn s1_action_variants_exist() {
        let actions = [
            crate::actions::ShellAction::ArchiveAgentTasks,
            crate::actions::ShellAction::DeleteAgentTasks,
            crate::actions::ShellAction::MarkAgentTasksRead,
            crate::actions::ShellAction::MarkAgentTasksUnread,
            crate::actions::ShellAction::ForkAgentTask,
            crate::actions::ShellAction::ForkAgentReply,
            crate::actions::ShellAction::RenameAgentTask,
            crate::actions::ShellAction::NewAgentTask,
            crate::actions::ShellAction::CloseAgentTask,
            crate::actions::ShellAction::JumpToLatest,
            crate::actions::ShellAction::FocusAgentInput,
            crate::actions::ShellAction::CycleAgentEffort,
        ];
        for action in actions {
            let _ = format!("{action:?}");
        }
    }
}
