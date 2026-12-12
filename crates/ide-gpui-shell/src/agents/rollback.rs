//! Rollback + branch checkout (wave 6 S4): the reply-turn resolution
//! (`turnNumbers`/`replyTurns`, model.ts:309-361) the stream's forkReply
//! and rollBackToMessage need, and the host-op hops `agent_rollback`,
//! `agent_rollback_changes` and `agent_checkout_branch` behind the TS
//! store functions `rollBackTo` (store.ts:2183-2191), `rollbackChanges`
//! (store.ts:1361-1370) and AgentBranchPicker's checkout
//! (AgentBranchPicker.tsx:138).
//!
//! GPUI-free model, unit-testable: turn counting over `AgentEntry`, the
//! gates of replyActions.ts (:85-102, :144-146), and the checkout
//! outcome's notification title (AgentBranchPicker.tsx:76-130).

use ide_agent::AgentEntry;
use ide_agent::AgentTask;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::sync::Arc;

use super::model::{can_fork_task, is_busy};

/// `turnNumbers`, model.ts:309: the index of each turn-starting user message
/// mapped to its turn's number (steered messages do not start one).
pub fn turn_numbers(entries: &[AgentEntry]) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if let AgentEntry::User { steered: false, .. } = e {
            out.push((i, out.len() as u32));
        }
    }
    out
}

/// `ReplyTurn`, model.ts:316: the prompt entry behind one reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyTurn {
    pub turn: u32,
    /// The index of the turn's prompt entry.
    pub prompt_index: usize,
    pub steered: bool,
}

/// `replyTurns`, model.ts:344-361: only the last reply of a turn offers
/// actions that change the conversation (model.ts:353 `out.delete(previous)`
/// drops the superseded one).
pub fn reply_turns(entries: &[AgentEntry]) -> Vec<ReplyTurn> {
    let mut out: Vec<ReplyTurn> = Vec::new();
    let mut current: Option<ReplyTurn> = None;
    let mut previous: Option<usize> = None; // `out` slot of the last stored reply
    let mut turn: u32 = 0;
    for (i, entry) in entries.iter().enumerate() {
        match entry {
            AgentEntry::User { steered: false, .. } => {
                current = Some(ReplyTurn { turn, prompt_index: i, steered: false });
                previous = None;
                turn += 1;
            }
            AgentEntry::User { steered: true, .. } => {
                if let Some(c) = current.as_mut() {
                    c.steered = true;
                }
            }
            AgentEntry::Agent { text } if !text.trim().is_empty() && current.is_some() => {
                if let Some(p) = previous {
                    out.remove(p);
                }
                let c = current.clone().unwrap();
                out.push(c);
                previous = Some(out.len() - 1);
            }
            _ => {}
        }
    }
    out
}

/// `canForkAt`, model.ts:373: whether the task can be copied up to and
/// including `turn` of its `turn_count` turns.
pub fn can_fork_at(task: &AgentTask, turn: u32, turn_count: u32) -> bool {
    if !can_fork_task(task) {
        return false;
    }
    let latest = turn == turn_count.saturating_sub(1);
    if is_busy(task.status) { !latest } else { task.capabilities.rollback || latest }
}

/// The reply a reply-action targets (resolveReply, replyActions.ts:34-46):
/// its turn's entry behind the given turn number, on a task whose
/// conversation is loaded.
pub fn resolve_reply(entries: &[AgentEntry], turn: u32) -> Option<ReplyTurn> {
    reply_turns(entries).into_iter().find(|r| r.turn == turn)
}

/// `rollBackToMessage`'s gate, replyActions.ts:85-89: the task is not
/// archived, rollback is a capability, and the turn's prompt is a user
/// message.
pub fn can_roll_back_to(task: &AgentTask, entries: &[AgentEntry], turn: u32) -> bool {
    if task.status == ide_agent::AgentStatus::Archived || !task.capabilities.rollback {
        return false;
    }
    let Some((index, _)) = turn_numbers(entries).into_iter().find(|&(_, t)| t == turn) else {
        return false;
    };
    matches!(entries.get(index), Some(AgentEntry::User { .. }))
}

/// `rollBackTo`, store.ts:2183-2191: stops a running turn, then
/// `agent_rollback(task, turn, files=true)`; the returned prompt is the
/// message the composer takes back.
pub async fn roll_back_to(
    host: Arc<Host>,
    task: String,
    turn: u32,
    files: bool,
) -> ide_core::IdeResult<Option<ide_agent::AgentPrompt>> {
    ide_host::ops::agent::agent_rollback(&host, WindowRegistry::MAIN, task, turn, files).await
}

/// `rollbackChanges`, store.ts:1361-1370: `agent_rollback_changes` over the
/// picked rel paths (`None` = all) in the since-start view.
pub async fn rollback_changes(
    host: Arc<Host>,
    task: String,
    rel_paths: Option<Vec<String>>,
) -> ide_core::IdeResult<()> {
    ide_host::ops::agent::agent_rollback_changes(&host, WindowRegistry::MAIN, task, rel_paths, None).await
}

/// `agent_checkout_branch` (AgentBranchPicker.tsx:138): check out (or create
/// and check out) `branch` in the idle task's working directory.
pub async fn checkout_branch(
    host: Arc<Host>,
    task: String,
    branch: String,
    create: bool,
) -> ide_core::IdeResult<ide_vcs::CheckoutOutcome> {
    ide_host::ops::agent::agent_checkout_branch(&host, WindowRegistry::MAIN, task, branch, create).await
}

/// The checkout outcome's notification title, `reportOutcome`
/// (AgentBranchPicker.tsx:76-130): `None` is the silent `done` arm.
pub fn checkout_title(outcome: &ide_vcs::CheckoutOutcome) -> Option<&'static str> {
    match outcome {
        ide_vcs::CheckoutOutcome::Done => None,
        ide_vcs::CheckoutOutcome::Conflicts { .. } => Some("Switched branch with conflicts"),
        ide_vcs::CheckoutOutcome::RestoreFailed { .. } => {
            Some("Switched branch, but local changes could not be restored")
        }
        ide_vcs::CheckoutOutcome::CheckedOutInWorktree { .. } => {
            Some("Branch is already checked out in another worktree")
        }
        ide_vcs::CheckoutOutcome::LocalChanges { .. } => Some("Local changes prevented switching branches"),
        ide_vcs::CheckoutOutcome::UntrackedFiles { .. } => Some("Local changes prevented switching branches"),
        ide_vcs::CheckoutOutcome::LocalBranchAhead { .. } => Some("Local branch has commits not on the remote branch"),
    }
}

/// The outcome's body line (the joined paths / branch names the TS notice
/// carries). `None` when the arm has no body.
pub fn checkout_body(outcome: &ide_vcs::CheckoutOutcome) -> Option<String> {
    match outcome {
        ide_vcs::CheckoutOutcome::Conflicts { files } | ide_vcs::CheckoutOutcome::LocalChanges { files } => {
            Some(files.join(", "))
        }
        ide_vcs::CheckoutOutcome::RestoreFailed { message } => Some(message.clone()),
        ide_vcs::CheckoutOutcome::CheckedOutInWorktree { path, .. } => Some(path.to_string_lossy().to_string()),
        ide_vcs::CheckoutOutcome::UntrackedFiles { files, .. } => Some(files.join(", ")),
        ide_vcs::CheckoutOutcome::LocalBranchAhead { local, remote } => Some(format!("{local} → {remote}")),
        ide_vcs::CheckoutOutcome::Done => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str, steered: bool) -> AgentEntry {
        AgentEntry::User {
            text: text.to_owned(),
            attachments: Vec::new(),
            images: Vec::new(),
            sent_ms: None,
            done_ms: None,
            steered,
            recovery: None,
            retry_attempt: None,
            turn_summary: None,
        }
    }

    fn agent(text: &str) -> AgentEntry {
        AgentEntry::Agent { text: text.to_owned() }
    }

    // turnNumbers, model.ts:309: steered messages do not start a turn.
    #[test]
    fn turn_numbers_skip_steered() {
        let entries = vec![user("one", false), agent("a"), user("steer", true), user("two", false)];
        assert_eq!(turn_numbers(&entries), vec![(0, 0), (3, 1)]);
    }

    // replyTurns, model.ts:344: the last reply of a turn wins.
    #[test]
    fn reply_turns_keep_last_reply_of_turn() {
        let entries = vec![user("one", false), agent("part 1"), agent("part 2"), user("two", false), agent("b")];
        let turns = reply_turns(&entries);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].turn, 0);
        assert_eq!(turns[0].prompt_index, 0);
        assert_eq!(turns[1].turn, 1);
        assert_eq!(turns[1].prompt_index, 3);
    }

    #[test]
    fn steered_reply_marks_the_turn() {
        let entries = vec![user("one", false), user("steer", true), agent("a")];
        let turns = reply_turns(&entries);
        assert_eq!(turns.len(), 1);
        assert!(turns[0].steered);
    }

    // replyActions.ts:43: resolveReply finds the reply of target.turn.
    #[test]
    fn resolve_reply_finds_the_turn() {
        let entries = vec![user("one", false), agent("a"), user("two", false), agent("b")];
        assert_eq!(resolve_reply(&entries, 0).map(|r| r.prompt_index), Some(0));
        assert_eq!(resolve_reply(&entries, 1).map(|r| r.prompt_index), Some(2));
        assert_eq!(resolve_reply(&entries, 5), None);
    }

    // canForkAt, model.ts:373: while busy the copy drops the running turn,
    // which itself needs rollback (canForkTask, model.ts:376); idle needs
    // rollback or the latest turn.
    #[test]
    fn can_fork_at_matches_model_ts() {
        let mut task = super::super::model::test_task("t", ide_agent::AgentStatus::Ready);
        task.capabilities.fork = true;
        task.capabilities.rollback = false;
        assert!(can_fork_at(&task, 1, 2));
        assert!(!can_fork_at(&task, 0, 2));
        task.capabilities.rollback = true;
        task.status = ide_agent::AgentStatus::Running;
        assert!(!can_fork_at(&task, 1, 2));
        assert!(can_fork_at(&task, 0, 2));
        task.status = ide_agent::AgentStatus::Ready;
        task.capabilities.rollback = false;
        assert!(!can_fork_at(&task, 0, 2));
    }

    // replyActions.ts:85-89: rollback needs the capability and the turn's
    // user prompt.
    #[test]
    fn can_roll_back_to_needs_capability_and_prompt() {
        let entries = vec![user("one", false), agent("a")];
        let mut task = super::super::model::test_task("t", ide_agent::AgentStatus::Ready);
        task.capabilities.rollback = false;
        assert!(!can_roll_back_to(&task, &entries, 0));
        task.capabilities.rollback = true;
        assert!(can_roll_back_to(&task, &entries, 0));
        assert!(!can_roll_back_to(&task, &entries, 1));
        task.status = ide_agent::AgentStatus::Archived;
        assert!(!can_roll_back_to(&task, &entries, 0));
    }

    // AgentBranchPicker.tsx:76: done is silent; conflicts warn.
    #[test]
    fn checkout_titles_follow_report_outcome() {
        use ide_vcs::CheckoutOutcome;
        assert_eq!(checkout_title(&CheckoutOutcome::Done), None);
        assert_eq!(
            checkout_title(&CheckoutOutcome::Conflicts { files: vec!["a.rs".to_owned()] }),
            Some("Switched branch with conflicts")
        );
        assert_eq!(
            checkout_body(&CheckoutOutcome::Conflicts { files: vec!["a.rs".to_owned(), "b.rs".to_owned()] }),
            Some("a.rs, b.rs".to_owned())
        );
        assert_eq!(
            checkout_title(&CheckoutOutcome::LocalBranchAhead { local: "x".to_owned(), remote: "origin/x".to_owned() }),
            Some("Local branch has commits not on the remote branch")
        );
    }
}
