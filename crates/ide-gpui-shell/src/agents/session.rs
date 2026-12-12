//! Task-as-editor-tab: the session editor's input model and lifecycle
//! (wave 6b B3). React reference: index.ts:189-221 (the `agent-session`
//! kind registration: title from the store's task, the TaskStatusMark
//! trailing slot, restorable + keepAlive, `canNavigate` on task existence),
//! model.ts:5-40 (SESSION_KIND, `sessionKey`), TaskStatusMark.tsx:10-40
//! (spinner while busy, a dot while something waits for you), model.ts:240
//! (`statusLabel`).
//!
//! The shell's editor registry is rhino's (main.rs); this file owns the
//! GPUI-free model the registry asks: the input key, the tab title, the
//! status-mark state, and which tab the task's lifecycle leaves standing
//! (store.ts:762 `closeTaskTabs` on removed/archived).

use super::model::{is_interrupted, is_waiting_for_network};
use ide_agent::{AgentStatus, AgentTask};
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::sync::Arc;

/// `SESSION_KIND`, model.ts:5.
pub const SESSION_KIND: &str = "agent-session";

/// `sessionKey`, model.ts:36: the editor input key of a task's tab.
pub fn session_key(task: &str) -> String {
    format!("agent:{task}")
}

/// The uitest verb arm's canned session input: a task whose tab the
/// `open_agent_task` verb opens. Seeding the conversation is the shell's
/// `SessionStream::store_mut().seed(&task, None, canned_session_entries())`
/// after mounting — the stream starts empty, the verb fills it (rhino's
/// main.rs arm owns that call sequence).
pub fn canned_agent_session(task: &str) -> SessionInput {
    SessionInput { task: task.to_owned(), title: Some("Fix the failing test".to_owned()) }
}

/// The session editor's input: one task's conversation as a tab.
/// index.ts:190's `data: { task }`, plus the title snapshot a restored
/// tab carries when the store has not loaded yet (`data.title`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInput {
    pub task: String,
    /// `data.title`, index.ts:194: the fallback title of a restored tab.
    pub title: Option<String>,
}

impl SessionInput {
    pub fn new(task: impl Into<String>) -> Self {
        Self { task: task.into(), title: None }
    }

    /// The editor input key (index.ts:190 `key: sessionKey(task)`).
    pub fn key(&self) -> String {
        session_key(&self.task)
    }

    /// `title`, index.ts:192-196: the live task title, the restored tab's
    /// snapshot, then "Agent Task" (raw, model.ts:197's fallback order).
    pub fn title(&self, task: Option<&AgentTask>) -> String {
        match task {
            Some(t) => t.title.clone(),
            None => self.title.clone().unwrap_or_else(|| "Agent Task".to_owned()),
        }
    }
}

/// `statusLabel`, model.ts:240. Raw strings: the TS site passes them to
/// `tx` (TaskStatusMark.tsx:29) and the GPUI render tx()'s them too.
pub fn status_label(status: AgentStatus) -> &'static str {
    match status {
        AgentStatus::Starting => "Starting",
        AgentStatus::Running => "Running",
        AgentStatus::NeedsInput => "Needs input",
        AgentStatus::Ready => "Ready",
        AgentStatus::Failed => "Failed",
        AgentStatus::Limited => "Usage limit",
        AgentStatus::Archived => "Archived",
    }
}

/// `taskStatusLabel`, model.ts:259: network wait and interruption win over
/// the raw status.
pub fn task_status_label(task: &AgentTask) -> &'static str {
    if is_waiting_for_network(task) {
        "Waiting for network"
    } else if is_interrupted(task) {
        "Interrupted"
    } else {
        status_label(task.status)
    }
}

/// The TaskStatusMark state (TaskStatusMark.tsx:16-27): a spinner while
/// busy (not needsInput), else a tone dot only while something waits for
/// you; `None` renders nothing (the `!busy && !tone` early return).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusMark {
    /// The spinner (`busy`, TaskStatusMark.tsx:19).
    Busy,
    /// `tone === "danger"`: failed or limited.
    Danger,
    /// `tone === "warning"`: needsInput, network wait, interrupted.
    Warning,
    /// `tone === "success"`: a finished, unread reply.
    Success,
}

/// The status mark of a tab's task, TaskStatusMark.tsx:16-28. `unread` is
/// the store's flag (TaskStatusMark.tsx:13).
pub fn status_mark(task: &AgentTask, unread: bool) -> Option<StatusMark> {
    let waiting_network = is_waiting_for_network(task);
    let interrupted = is_interrupted(task);
    let busy = super::model::is_busy(task.status) && task.status != AgentStatus::NeedsInput && !waiting_network;
    let tone = match task.status {
        AgentStatus::Failed | AgentStatus::Limited => Some(StatusMark::Danger),
        AgentStatus::NeedsInput if waiting_network || interrupted => Some(StatusMark::Warning),
        AgentStatus::NeedsInput => Some(StatusMark::Warning),
        AgentStatus::Ready if unread => Some(StatusMark::Success),
        _ if waiting_network || interrupted => Some(StatusMark::Warning),
        _ => None,
    };
    if busy {
        // The spinner covers the tone while a turn is in flight.
        return Some(StatusMark::Busy);
    }
    tone
}

/// `canNavigate`, index.ts:206-213: a session tab stays navigable while the
/// store has not loaded (`!s.loaded`), and after only while the task exists.
/// `loaded` is the store's loaded bit (store.ts:124).
pub fn can_navigate(loaded: bool, task_exists: bool) -> bool {
    !loaded || task_exists
}

/// The task-lifecycle tab outcome, store.ts:879-902 (`closeTaskTabs`) plus
/// index.ts:206's canNavigate: which of a task's tabs stay after a fold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabOutcome {
    /// The tab stays (task exists, or the store is not loaded yet).
    Keep,
    /// The task vanished (`Removed`) or was archived: every tab of the
    /// task closes (store.ts:893 closeTaskTabs, :861 archived arm).
    Close,
}

/// What a lifecycle event does to a task's tabs. `task_seen` is whether
/// the store still holds the task after the event's fold.
pub fn tab_outcome(loaded: bool, task_seen: bool) -> TabOutcome {
    if !loaded || task_seen { TabOutcome::Keep } else { TabOutcome::Close }
}

/// The turn-control state of one task: which ops the stream pane can run
/// now. Every gate mirrors its TS site; the pane consults this instead of
/// re-deriving per button.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ControlState {
    /// A turn is in flight (model.ts:99 `isBusy`).
    pub busy: bool,
    /// Ready with an interrupted notice (model.ts:101 `isInterrupted`).
    pub interrupted: bool,
    /// Busy inside the network-retry window (model.ts:104).
    pub waiting_network: bool,
    /// Queued message ids, store.ts:2263-2264's inputs.
    pub queued: Vec<String>,
    /// Background task ids, store.ts:2443's input.
    pub background: Vec<String>,
}

/// Whether `agents.resumeTasks` can run on a task (taskActions.ts:457-463:
/// interrupted or waiting for network).
pub fn can_resume(task: &AgentTask) -> bool {
    is_interrupted(task) || is_waiting_for_network(task)
}

/// `agents.dismissInterrupted`'s gate (taskActions.ts:482-493).
pub fn can_dismiss(task: &AgentTask) -> bool {
    is_interrupted(task)
}

/// `cancelTask`, store.ts:2442: `agent_cancel`, main-thread sink. `subagent`
/// narrows it to that subagent's work (SessionEditor.tsx:227,
/// toolEntries.tsx:332).
pub async fn cancel(host: Arc<Host>, task: String, subagent: Option<String>) {
    let _ = ide_host::ops::agent::agent_cancel(&host, WindowRegistry::MAIN, task, subagent);
}

/// `stopTask`, store.ts:1922-1925: the task's `!` command requests end
/// first (the caller tracks them), then `cancelTask` while the turn runs.
pub async fn stop_task(host: Arc<Host>, task: String, busy: bool, requests: Vec<ide_core::RequestId>) {
    for request in requests {
        host.cancel_request(request);
    }
    if busy {
        cancel(host, task, None).await;
    }
}

/// `stopBackgroundTask`, store.ts:2443-2444: `agent_stop_background`.
pub async fn stop_background(host: Arc<Host>, task: String, background: String) {
    let _ = ide_host::ops::agent::agent_stop_background(&host, WindowRegistry::MAIN, task, background).await;
}

/// `removeQueued`, store.ts:2263: `agent_unqueue`, fire-and-forget.
pub async fn unqueue(host: Arc<Host>, task: String, queued: String) {
    let _ = ide_host::ops::agent::agent_unqueue(&host, WindowRegistry::MAIN, task, queued);
}

/// `sendQueuedNow`, store.ts:2264: `agent_send_queued_now` interrupts the turn.
pub async fn send_queued_now(host: Arc<Host>, task: String, queued: String) {
    let _ = ide_host::ops::agent::agent_send_queued_now(&host, WindowRegistry::MAIN, task, queued).await;
}

/// `resumeTask`, store.ts:1930-1933: the unread flag clears locally, then
/// `agent_resume_task` (which also wakes a network-waiting task).
pub async fn resume_task(host: Arc<Host>, task: String) {
    let _ = ide_host::ops::agent::agent_resume_task(&host, WindowRegistry::MAIN, task).await;
}

/// `resumeAllInterrupted`, store.ts:1935-1937: every interrupted task in the
/// project; a failed call reports none (the notice's count stays honest).
pub async fn resume_all_interrupted(host: Arc<Host>) -> Vec<String> {
    ide_host::ops::agent::agent_resume_all_interrupted(&host, WindowRegistry::MAIN).await.unwrap_or_default()
}

/// `dismissInterruptedTask`, store.ts:1940-1943.
pub async fn dismiss_interrupted(host: Arc<Host>, task: String) {
    let _ = ide_host::ops::agent::agent_dismiss_interrupted(&host, WindowRegistry::MAIN, task).await;
}

/// `reconcileInterruptedOnConnect`'s hop, store.ts:1972: a failed call is a
/// `None` report (the `.catch(() => null)`).
pub async fn reconcile_interrupted(host: Arc<Host>) -> Option<ide_agent::AgentRecoveryReport> {
    ide_host::ops::agent::agent_reconcile_interrupted(&host, WindowRegistry::MAIN).await.ok()
}

/// The window-ownership recovery ops, store.ts:1946-1957. TS semantics ride
/// the calling window's label (store.ts:864 `windowLabel()`); the shell's
/// single main window is `WindowRegistry::MAIN`. `AutoResumeOnce` with an
/// empty task list never calls the op (store.ts:1953's `!tasks.length`).
pub async fn recovery(host: Arc<Host>, op: RecoveryOp) {
    match op {
        RecoveryOp::AutoResumeOnce { tasks, enabled } => {
            if tasks.is_empty() {
                return;
            }
            let _ = ide_host::ops::agent::agent_set_auto_resume_once(&host, WindowRegistry::MAIN, tasks, enabled).await;
        }
        RecoveryOp::RecoveryWindow { task, minutes } => {
            let _ = ide_host::ops::agent::agent_set_recovery_window(&host, WindowRegistry::MAIN, task, minutes).await;
        }
    }
}

/// One window-level recovery choice: the ids a close arms for auto-resume
/// (closeGuard.ts:255) or the per-session recovery window override
/// (store.ts:1946).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecoveryOp {
    /// `setAutoResumeOnce`, store.ts:1951.
    AutoResumeOnce { tasks: Vec<String>, enabled: bool },
    /// `setTaskRecoveryWindow`, store.ts:1946 (`None` = default, `Some(0)`
    /// = Off, `Some(minutes)` = override).
    RecoveryWindow { task: String, minutes: Option<u32> },
}

#[cfg(test)]
mod tests {
    use super::super::model::test_task;
    use super::*;

    #[test]
    fn session_key_prefixes_the_task_id() {
        assert_eq!(session_key("t1"), "agent:t1");
        assert_eq!(SessionInput::new("t1").key(), "agent:t1");
    }

    #[test]
    fn title_prefers_live_task_then_snapshot() {
        let mut task = test_task("t1", AgentStatus::Ready);
        task.title = "Fix the lexer".to_owned();
        assert_eq!(SessionInput::new("t1").title(Some(&task)), "Fix the lexer");
        let mut restored = SessionInput::new("t1");
        restored.title = Some("Old title".to_owned());
        assert_eq!(restored.title(None), "Old title");
        assert_eq!(SessionInput::new("t1").title(None), "Agent Task");
    }

    #[test]
    fn status_label_matches_model_ts() {
        assert_eq!(status_label(AgentStatus::Starting), "Starting");
        assert_eq!(status_label(AgentStatus::Running), "Running");
        assert_eq!(status_label(AgentStatus::NeedsInput), "Needs input");
        assert_eq!(status_label(AgentStatus::Ready), "Ready");
        assert_eq!(status_label(AgentStatus::Failed), "Failed");
        assert_eq!(status_label(AgentStatus::Limited), "Usage limit");
        assert_eq!(status_label(AgentStatus::Archived), "Archived");
    }

    #[test]
    fn status_mark_is_spinner_while_busy() {
        // Busy without needsInput: spinner (TaskStatusMark.tsx:19).
        assert_eq!(status_mark(&test_task("t", AgentStatus::Running), false), Some(StatusMark::Busy));
        assert_eq!(status_mark(&test_task("t", AgentStatus::Starting), true), Some(StatusMark::Busy));
        // needsInput is a dot, not a spinner.
        assert_eq!(status_mark(&test_task("t", AgentStatus::NeedsInput), false), Some(StatusMark::Warning));
        // Ready and read renders nothing.
        assert_eq!(status_mark(&test_task("t", AgentStatus::Ready), false), None);
        // Ready and unread is the success dot.
        assert_eq!(status_mark(&test_task("t", AgentStatus::Ready), true), Some(StatusMark::Success));
        // Failed and limited are danger dots.
        assert_eq!(status_mark(&test_task("t", AgentStatus::Failed), false), Some(StatusMark::Danger));
        assert_eq!(status_mark(&test_task("t", AgentStatus::Limited), false), Some(StatusMark::Danger));
        // Archived renders nothing.
        assert_eq!(status_mark(&test_task("t", AgentStatus::Archived), true), None);
    }

    #[test]
    fn interrupted_ready_task_marks_warning() {
        let mut task = test_task("t", AgentStatus::Ready);
        task.interrupted = Some(Box::new(ide_agent::AgentInterrupted {
            reason: ide_agent::InterruptionReason::Restart,
            at_ms: 1.0,
            was_waiting_for_input: false,
            approval_mode: None,
            auto_resume_once: false,
        }));
        assert_eq!(task_status_label(&task), "Interrupted");
        assert_eq!(status_mark(&task, false), Some(StatusMark::Warning));
    }

    #[test]
    fn can_navigate_before_load_and_while_alive() {
        assert!(can_navigate(false, false));
        assert!(can_navigate(true, true));
        assert!(!can_navigate(true, false));
    }

    #[test]
    fn removed_task_closes_its_tabs_once_loaded() {
        assert_eq!(tab_outcome(true, false), TabOutcome::Close);
        assert_eq!(tab_outcome(true, true), TabOutcome::Keep);
        assert_eq!(tab_outcome(false, false), TabOutcome::Keep);
    }
}
