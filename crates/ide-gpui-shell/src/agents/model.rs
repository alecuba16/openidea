//! Agents task store: the project's agent tasks, their status transitions and
//! unread/attention flags, GPUI-free so unit tests construct real event shapes
//! directly. React reference: src/features/agents — store.ts (tasks map, unread
//! set, the switch over `agent_subscribe`'s events at store.ts:838), model.ts
//! (GROUPS, `taskGroupStatus`, `isInterrupted`, `isBusy`, sorting at
//! model.ts:108-190), AgentsView.tsx (group rows + unread dot rendering at
//! AgentsView.tsx:711-780).
//!
//! Host ops consumed (ops/agent.rs): `agent_subscribe` :30 (initial task list
//! and the AgentEvent stream), `agent_entries` :468 (conversation entries, the
//! store carries the op for B3's session stream), `agent_mark_read` :724.
//! None are called from here: the model folds data the shell bridges in.

use ide_agent::{AgentEvent, AgentStatus, AgentTask, Isolation};
use std::collections::BTreeMap;

/// Row height of one task row, run/pane.rs's ROW_HEIGHT (24px normal density).
pub const ROW_HEIGHT: f32 = 24.0;

/// `isBusy`, model.ts:99: a turn is in flight.
pub fn is_busy(status: AgentStatus) -> bool {
    matches!(status, AgentStatus::Running | AgentStatus::Starting | AgentStatus::NeedsInput)
}

/// `isInterrupted`, model.ts:101: Ready but the last turn was cut short.
pub fn is_interrupted(task: &AgentTask) -> bool {
    task.status == AgentStatus::Ready && task.interrupted.is_some()
}

/// `isWaitingForNetwork`, model.ts:104: busy with an active network retry window.
pub fn is_waiting_for_network(task: &AgentTask) -> bool {
    is_busy(task.status) && task.retry.as_ref().is_some_and(|r| r.deadline_ms.is_some())
}

/// `isUrgentTask`, model.ts:131: automated tasks that escalate out of
/// `Automations` into their status group.
fn is_urgent(task: &AgentTask) -> bool {
    matches!(task.status, AgentStatus::NeedsInput | AgentStatus::Failed | AgentStatus::Limited)
}

/// A task list group. TS `TaskGroup` (model.ts:108); `status` is the group id,
/// `label` the TS label (exact catalog text, list.rs renders it through tx()).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupId {
    NeedsInput,
    Failed,
    Limited,
    Running,
    Interrupted,
    Ready,
    Automated,
    Archived,
}

impl GroupId {
    /// GROUPS, model.ts:116-125, in attention order.
    pub const ALL: [GroupId; 8] = [
        GroupId::NeedsInput,
        GroupId::Failed,
        GroupId::Limited,
        GroupId::Running,
        GroupId::Interrupted,
        GroupId::Ready,
        GroupId::Automated,
        GroupId::Archived,
    ];

    /// The group's label text, GROUPS' second column (model.ts:116).
    pub fn label(self) -> &'static str {
        match self {
            GroupId::NeedsInput => "Needs Input",
            GroupId::Failed => "Failed",
            GroupId::Limited => "Usage Limit",
            GroupId::Running => "Running",
            GroupId::Interrupted => "Interrupted",
            GroupId::Ready => "Ready to Review",
            GroupId::Automated => "Automations",
            GroupId::Archived => "Archived",
        }
    }
}

/// `taskGroupStatus`, model.ts:140: archived first, non-urgent automated runs
/// keep to `Automations`, interrupted `ready` tasks go to `Interrupted`,
/// everything else lands in its status group (`starting` runs).
pub fn group_of(task: &AgentTask) -> GroupId {
    if task.status == AgentStatus::Archived {
        return GroupId::Archived;
    }
    if task.automation.is_some() && !is_urgent(task) {
        return GroupId::Automated;
    }
    if is_interrupted(task) {
        return GroupId::Interrupted;
    }
    match task.status {
        AgentStatus::NeedsInput => GroupId::NeedsInput,
        AgentStatus::Failed => GroupId::Failed,
        AgentStatus::Limited => GroupId::Limited,
        AgentStatus::Running | AgentStatus::Starting => GroupId::Running,
        AgentStatus::Ready => GroupId::Ready,
        AgentStatus::Archived => GroupId::Archived,
    }
}

/// STATUS_RANK, model.ts:127: attention rank inside the automated group.
fn attention_rank(task: &AgentTask) -> u8 {
    if is_interrupted(task) {
        return 4;
    }
    match task.status {
        AgentStatus::NeedsInput => 0,
        AgentStatus::Failed => 1,
        AgentStatus::Limited => 2,
        AgentStatus::Running | AgentStatus::Starting => 3,
        AgentStatus::Ready => 5,
        AgentStatus::Archived => 6,
    }
}

/// `compareTaskCreated`, model.ts:170: active groups sort by creation time,
/// newest first, so turns do not reshuffle rows.
fn compare_created(a: &AgentTask, b: &AgentTask) -> std::cmp::Ordering {
    b.created_ms.total_cmp(&a.created_ms).then_with(|| b.updated_ms.total_cmp(&a.updated_ms))
}

/// `compareTaskUpdated`, model.ts:172: archived by last update so a
/// just-archived task appears at the top.
fn compare_updated(a: &AgentTask, b: &AgentTask) -> std::cmp::Ordering {
    b.updated_ms.total_cmp(&a.updated_ms)
}

/// `taskDisplayTitle`, model.ts:153: strips the auto-generated `(#N)` suffix
/// of automated tasks (the run number renders separately).
pub fn display_title(task: &AgentTask) -> &str {
    let Some(auto) = task.automation.as_deref() else {
        return &task.title;
    };
    let prefix = format!("{} (#", auto.automation_name);
    if task.title.starts_with(&prefix) && task.title.ends_with(')') {
        let num = &task.title[prefix.len()..task.title.len() - 1];
        if !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) {
            return &auto.automation_name;
        }
    }
    &task.title
}

/// One rendered group: its id and member tasks in display order.
#[derive(Clone, Debug)]
pub struct Group {
    pub id: GroupId,
    pub tasks: Vec<AgentTask>,
}

/// The task store. TS's `useAgents` slice: `tasks` map, `unread` set
/// (store.ts:124), the subscribe fold (store.ts:838). `viewing` carries the
/// "the user sees this task now" bit the TS side reads from the DOM
/// (`viewing()` at store.ts:397); the pane sets it on focus.
#[derive(Default)]
pub struct TaskStore {
    tasks: BTreeMap<String, AgentTask>,
    unread: Vec<String>,
    viewing: Vec<String>,
    loaded: bool,
    error: Option<String>,
}

impl TaskStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Seeds from `agent_subscribe`'s initial list, store.ts:614-637: every
    /// task into the map, `unread && status != archived` into the unread set
    /// (the `viewing` half of the TS check is the caller's: mark_read
    /// the ones the user sees).
    pub fn seed(&mut self, tasks: Vec<AgentTask>) {
        self.loaded = true;
        self.error = None;
        self.tasks = tasks.into_iter().map(|t| (t.id.clone(), t)).collect();
        self.unread.retain(|id| self.tasks.contains_key(id));
        for task in self.tasks.values() {
            if task.unread && task.status != AgentStatus::Archived && !self.unread.contains(&task.id) {
                self.unread.push(task.id.clone());
            }
        }
    }

    /// Failed subscribe, store.ts:606: loaded with the error string.
    pub fn seed_error(&mut self, error: String) {
        self.loaded = true;
        self.error = Some(error);
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn task(&self, id: &str) -> Option<&AgentTask> {
        self.tasks.get(id)
    }

    pub fn tasks(&self) -> impl Iterator<Item = &AgentTask> {
        self.tasks.values()
    }

    /// The shared snapshot of the live task records, mirrored by the
    /// Agents pane's drain for the panes without their own subscription
    /// (the Swarm pane's member states, Stream.tsx's task mirror's
    /// honesty note; list.rs's drain owns the writes).
    pub fn shared_snapshot(&self) -> BTreeMap<String, AgentTask> {
        self.tasks.clone()
    }

    pub fn task_count(&self) -> usize {
        self.tasks.len()
    }

    /// The unread set, store.ts:124 (`unread.has(id)` at AgentsView.tsx:779).
    pub fn is_unread(&self, id: &str) -> bool {
        self.unread.iter().any(|u| u == id)
    }

    pub fn unread_count(&self) -> usize {
        self.unread.len()
    }

    /// `setUnread(task, value)` (store.ts:399), the list menu's mark
    /// read/unread. Returns the tasks whose unread state changed.
    pub fn set_unread(&mut self, id: &str, value: bool) -> Vec<String> {
        let has = self.is_unread(id);
        if has == value {
            return Vec::new();
        }
        let mut changed = Vec::new();
        if value {
            self.unread.push(id.to_owned());
        } else if let Some(pos) = self.unread.iter().position(|u| u == id) {
            self.unread.remove(pos);
        }
        changed.push(id.to_owned());
        changed
    }

    /// `markVisible`/`viewing`, store.ts:397: the user is looking at the task,
    /// so an attention episode does not unread it and a read clears the flag.
    pub fn set_viewing(&mut self, id: &str, viewing: bool) {
        if viewing && !self.viewing.contains(&id.to_owned()) {
            self.viewing.push(id.to_owned());
        } else if !viewing {
            self.viewing.retain(|v| v != id);
        }
    }

    fn is_viewing(&self, id: &str) -> bool {
        self.viewing.iter().any(|v| v == id)
    }

    /// `markUnread`, store.ts:416: attention on a live, non-archived task the
    /// user is not viewing unread-marks it. Returns true when the flag moved.
    fn mark_unread(&mut self, id: &str) -> bool {
        let marks = self.tasks.get(id).is_some_and(|t| t.status != AgentStatus::Archived) && !self.is_viewing(id);
        if !marks {
            return false;
        }
        self.set_unread(id, true).len() == 1
    }

    /// The `agent_subscribe` event fold, store.ts:838's switch. Only the
    /// task-list arms: Task/Attention/Removed (Entry/Append/ToolOutput are
    /// B3's conversation store; Limits/ModelCatalog/Providers are B5's).
    /// Returns the ids whose unread state changed, so the bridge can
    /// `agent_mark_read` sync (ops/agent.rs:724).
    pub fn apply(&mut self, event: &AgentEvent) -> Vec<String> {
        match event {
            AgentEvent::Task { task } => {
                let id = task.id.clone();
                let prev = self.tasks.get(&id);
                let prev_unread = prev.is_some_and(|p| p.unread);
                self.tasks.insert(id.clone(), (**task).clone());
                // Task arm, store.ts:853-855: backend unread rises into the
                // local set; a busy task that reported read drops the flag
                // without syncing (the backend already knows).
                let mut changed = Vec::new();
                if task.unread && !prev_unread && self.mark_unread(&id) {
                    changed.push(id.clone());
                } else if prev_unread && !task.unread && is_busy(task.status) {
                    changed.extend(self.set_unread(&id, false));
                }
                // Archived clears the flag, store.ts:861.
                if task.status == AgentStatus::Archived {
                    changed.extend(self.set_unread(&id, false));
                }
                changed
            }
            // Attention arm, store.ts:873-875: one unread mark whatever the
            // reason; the notification body is B2's status item, not here.
            AgentEvent::Attention { task, .. } => {
                let mut changed = Vec::new();
                if self.mark_unread(task) {
                    changed.push(task.clone());
                }
                changed
            }
            // Removed arm, store.ts:879-893: drop the task and its flags.
            AgentEvent::Removed { id } => {
                self.tasks.remove(id);
                self.set_unread(id, false);
                self.viewing.retain(|v| v != id);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// `groupTasks` + statusGroups, model.ts:175-189 / organize.ts:244: every
    /// group in GROUPS order, empty groups skipped, members in display order
    /// (created-desc active, attention-rank + updated-desc automated,
    /// updated-desc archived).
    pub fn groups(&self) -> Vec<Group> {
        let mut groups = Vec::new();
        for id in GroupId::ALL {
            let mut tasks: Vec<AgentTask> = self.tasks.values().filter(|t| group_of(t) == id).cloned().collect();
            if tasks.is_empty() {
                continue;
            }
            match id {
                GroupId::Archived => tasks.sort_by(compare_updated),
                GroupId::Automated => {
                    tasks.sort_by(|a, b| attention_rank(a).cmp(&attention_rank(b)).then_with(|| compare_updated(a, b)))
                }
                _ => tasks.sort_by(compare_created),
            }
            groups.push(Group { id, tasks });
        }
        groups
    }
}

/// The shared task snapshot the Swarm pane reads (the Agents pane's
/// drain owns the writes; see [`TaskStore::shared_snapshot`]).
pub fn shared_tasks() -> &'static std::sync::Mutex<BTreeMap<String, AgentTask>> {
    static TASKS: std::sync::OnceLock<std::sync::Mutex<BTreeMap<String, AgentTask>>> = std::sync::OnceLock::new();
    TASKS.get_or_init(|| std::sync::Mutex::new(BTreeMap::new()))
}

/// `agent_entries`'s op shape (ops/agent.rs:468) carried for B3's session
/// stream; the bridge calls it, the store only remembers per-task entries
/// once a session renders them (upsertEntry, model.ts:197).
pub fn subagent_key(task: &str, subagent: Option<&str>) -> String {
    match subagent {
        Some(s) => format!("{task}:{s}"),
        None => task.to_owned(),
    }
}

/// A store helper for tests and the future fetch bridge: builds the
/// `AgentEvent::Task` shape the host emits (model.rs:962).
pub fn task_event(task: AgentTask) -> AgentEvent {
    AgentEvent::Task { task: Box::new(task) }
}

/// `canForkTask`, model.ts:367: while a turn runs the copy drops it, so
/// it needs rollback; archived tasks never fork.
pub fn can_fork_task(task: &AgentTask) -> bool {
    let (fork, rollback) = (task.capabilities.fork, task.capabilities.rollback);
    task.status != AgentStatus::Archived && fork && (!is_busy(task.status) || rollback)
}

/// A minimal `AgentTask` for tests: the fields the store reads, defaults
/// elsewhere. Real events come from `agent_subscribe`'s shapes; this only
/// fills them.
pub fn test_task(id: &str, status: AgentStatus) -> AgentTask {
    AgentTask {
        project_root: None,
        id: id.to_owned(),
        title: id.to_owned(),
        provider: "test".to_owned(),
        previous_agents: Box::default(),
        model: None,
        status,
        isolation: Isolation::Local,
        cwd: ide_core::IpcPath(std::path::PathBuf::from("/tmp")),
        prompt_suggestions: Box::default(),
        branch: None,
        base: None,
        base_commit: None,
        error: None,
        created_ms: 0.0,
        updated_ms: 0.0,
        swarm: None,
        config: Vec::new(),
        commands: Vec::new(),
        usage: None,
        queue: Vec::new(),
        capabilities: Default::default(),
        expired_checkpoints: None,
        resets_ms: None,
        retry: None,
        background: Box::default(),
        mcp_overrides: BTreeMap::new(),
        skill_overrides: BTreeMap::new(),
        memory_overrides: None,
        stats: Box::default(),
        interrupted: None,
        unread: false,
        recovery_window_mins: None,
        automation: None,
        batch: None,
        applied: false,
        remote: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_agent::{AgentAttentionReason, AgentInterrupted, InterruptionReason};

    // model.ts:367-370 canForkTask: capabilities gate + archived/busy rules.
    #[test]
    fn can_fork_task_matches_model_ts() {
        let mut task = test_task("t", AgentStatus::Ready);
        assert!(!can_fork_task(&task));
        task.capabilities.fork = true;
        assert!(can_fork_task(&task));
        task.status = AgentStatus::Archived;
        assert!(!can_fork_task(&task));
        task.status = AgentStatus::Running;
        assert!(!can_fork_task(&task));
        task.capabilities.rollback = true;
        assert!(can_fork_task(&task));
    }

    fn store_with(tasks: Vec<AgentTask>) -> TaskStore {
        let mut store = TaskStore::new();
        store.seed(tasks);
        store
    }

    fn interrupted_task(id: &str) -> AgentTask {
        let mut task = test_task(id, AgentStatus::Ready);
        task.interrupted = Some(Box::new(AgentInterrupted {
            reason: InterruptionReason::Restart,
            at_ms: 1.0,
            was_waiting_for_input: false,
            approval_mode: None,
            auto_resume_once: false,
        }));
        task
    }

    #[test]
    fn busy_statuses_match_model_ts() {
        assert!(is_busy(AgentStatus::Running));
        assert!(is_busy(AgentStatus::Starting));
        assert!(is_busy(AgentStatus::NeedsInput));
        assert!(!is_busy(AgentStatus::Ready));
        assert!(!is_busy(AgentStatus::Failed));
        assert!(!is_busy(AgentStatus::Archived));
    }

    #[test]
    fn interrupted_is_ready_with_interruption() {
        assert!(is_interrupted(&interrupted_task("a")));
        assert!(!is_interrupted(&test_task("a", AgentStatus::Ready)));
        assert!(!is_interrupted(&test_task("a", AgentStatus::Running)));
    }

    #[test]
    fn seed_unread_skips_archived() {
        let mut unread_live = test_task("live", AgentStatus::Ready);
        unread_live.unread = true;
        let mut unread_archived = test_task("gone", AgentStatus::Archived);
        unread_archived.unread = true;
        let store = store_with(vec![unread_live, unread_archived]);
        assert!(store.is_unread("live"));
        assert!(!store.is_unread("gone"));
        assert_eq!(store.unread_count(), 1);
    }

    #[test]
    fn group_of_follows_task_group_status() {
        assert_eq!(group_of(&test_task("a", AgentStatus::NeedsInput)), GroupId::NeedsInput);
        assert_eq!(group_of(&test_task("a", AgentStatus::Failed)), GroupId::Failed);
        assert_eq!(group_of(&test_task("a", AgentStatus::Limited)), GroupId::Limited);
        assert_eq!(group_of(&test_task("a", AgentStatus::Running)), GroupId::Running);
        assert_eq!(group_of(&test_task("a", AgentStatus::Starting)), GroupId::Running);
        assert_eq!(group_of(&test_task("a", AgentStatus::Ready)), GroupId::Ready);
        assert_eq!(group_of(&interrupted_task("a")), GroupId::Interrupted);
        assert_eq!(group_of(&test_task("a", AgentStatus::Archived)), GroupId::Archived);
    }

    #[test]
    fn automated_non_urgent_tasks_group_away() {
        let mut auto = test_task("auto", AgentStatus::Ready);
        auto.automation = Some(Box::new(ide_agent::AgentTaskAutomation {
            automation_id: "id".to_owned(),
            automation_name: "Nightly".to_owned(),
            run_id: "r1".to_owned(),
            run_number: 3,
            trigger_summary: "schedule".to_owned(),
            permissions: None,
            scheduled_for_ms: None,
            catch_up: false,
        }));
        assert_eq!(group_of(&auto), GroupId::Automated);
        auto.status = AgentStatus::NeedsInput;
        assert_eq!(group_of(&auto), GroupId::NeedsInput);
        auto.status = AgentStatus::Failed;
        assert_eq!(group_of(&auto), GroupId::Failed);
    }

    #[test]
    fn groups_skip_empty_and_keep_attention_order() {
        let store =
            store_with(vec![test_task("running", AgentStatus::Running), test_task("needs", AgentStatus::NeedsInput)]);
        let groups = store.groups();
        let ids: Vec<GroupId> = groups.iter().map(|g| g.id).collect();
        assert_eq!(ids, vec![GroupId::NeedsInput, GroupId::Running]);
    }

    #[test]
    fn active_groups_sort_created_desc() {
        let mut older = test_task("older", AgentStatus::Running);
        older.created_ms = 1.0;
        let mut newer = test_task("newer", AgentStatus::Starting);
        newer.created_ms = 2.0;
        let store = store_with(vec![older, newer]);
        let group = store.groups().into_iter().find(|g| g.id == GroupId::Running).unwrap();
        let titles: Vec<&str> = group.tasks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, vec!["newer", "older"]);
    }

    #[test]
    fn archived_sorts_updated_desc() {
        let mut a = test_task("a", AgentStatus::Archived);
        a.updated_ms = 5.0;
        let mut b = test_task("b", AgentStatus::Archived);
        b.updated_ms = 9.0;
        let store = store_with(vec![a, b]);
        let group = store.groups().into_iter().find(|g| g.id == GroupId::Archived).unwrap();
        let titles: Vec<&str> = group.tasks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, vec!["b", "a"]);
    }

    #[test]
    fn display_title_strips_automation_run_suffix() {
        let mut auto = test_task("auto", AgentStatus::Ready);
        auto.automation = Some(Box::new(ide_agent::AgentTaskAutomation {
            automation_id: "id".to_owned(),
            automation_name: "Nightly".to_owned(),
            run_id: "r1".to_owned(),
            run_number: 3,
            trigger_summary: "schedule".to_owned(),
            permissions: None,
            scheduled_for_ms: None,
            catch_up: false,
        }));
        auto.title = "Nightly (#3)".to_owned();
        assert_eq!(display_title(&auto), "Nightly");
        auto.title = "Custom name".to_owned();
        assert_eq!(display_title(&auto), "Custom name");
    }

    #[test]
    fn task_event_folds_into_the_map_and_unread_follows_backend() {
        let mut store = TaskStore::new();
        let mut task = test_task("t1", AgentStatus::Running);
        task.unread = true;
        // Backend unread rises into the local set on the first Task event
        // too (store.ts:853).
        assert_eq!(store.apply(&task_event(task.clone())), vec!["t1"]);
        assert!(store.is_unread("t1"));

        // The task reports read while busy: the flag drops without a sync
        // (store.ts:854).
        let mut read = task.clone();
        read.unread = false;
        let changed = store.apply(&task_event(read));
        assert_eq!(changed, vec!["t1"]);
        assert!(!store.is_unread("t1"));
    }

    #[test]
    fn task_archived_clears_unread() {
        let mut store = TaskStore::new();
        let mut task = test_task("t1", AgentStatus::Ready);
        task.unread = true;
        store.apply(&task_event(task.clone()));
        task.status = AgentStatus::Archived;
        store.apply(&task_event(task));
        assert!(!store.is_unread("t1"));
        assert_eq!(store.groups()[0].id, GroupId::Archived);
    }

    #[test]
    fn attention_marks_unread_once() {
        let mut store = store_with(vec![test_task("t1", AgentStatus::Running)]);
        let event = AgentEvent::Attention {
            task: "t1".to_owned(),
            event_id: "e1".to_owned(),
            reason: AgentAttentionReason::Finished,
        };
        assert_eq!(store.apply(&event), vec!["t1"]);
        assert!(store.is_unread("t1"));
        // A second episode does not double-mark.
        assert!(store.apply(&event).is_empty());
    }

    #[test]
    fn attention_on_archived_task_does_not_mark() {
        let mut store = store_with(vec![test_task("t1", AgentStatus::Archived)]);
        let event = AgentEvent::Attention {
            task: "t1".to_owned(),
            event_id: "e1".to_owned(),
            reason: AgentAttentionReason::Failed,
        };
        assert!(store.apply(&event).is_empty());
        assert!(!store.is_unread("t1"));
    }

    #[test]
    fn viewing_task_blocks_attention_unread() {
        let mut store = store_with(vec![test_task("t1", AgentStatus::Running)]);
        store.set_viewing("t1", true);
        let event = AgentEvent::Attention {
            task: "t1".to_owned(),
            event_id: "e1".to_owned(),
            reason: AgentAttentionReason::Input,
        };
        assert!(store.apply(&event).is_empty());
        store.set_viewing("t1", false);
        assert_eq!(store.apply(&event), vec!["t1"]);
    }

    #[test]
    fn removed_drops_task_and_flags() {
        let mut store = TaskStore::new();
        let mut task = test_task("t1", AgentStatus::Ready);
        task.unread = true;
        store.apply(&task_event(task));
        store.apply(&AgentEvent::Removed { id: "t1".to_owned() });
        assert!(store.task("t1").is_none());
        assert!(!store.is_unread("t1"));
        assert!(store.groups().is_empty());
    }

    #[test]
    fn set_unread_reports_changed_ids_only() {
        let mut store = store_with(vec![test_task("t1", AgentStatus::Ready)]);
        assert!(store.set_unread("t1", true).contains(&"t1".to_owned()));
        assert!(store.set_unread("t1", true).is_empty());
        assert_eq!(store.set_unread("t1", false), vec!["t1"]);
    }

    #[test]
    fn subagent_key_namespaces_subagent_entries() {
        assert_eq!(subagent_key("t1", None), "t1");
        assert_eq!(subagent_key("t1", Some("sub")), "t1:sub");
    }
}
