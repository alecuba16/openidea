//! The commit half of the Commit tool window (CommitView.tsx + changeOps.tsx):
//! inclusion checkboxes with the reference's default rules, the commit plan
//! (planCommit, changes.ts) folded into CommitOptions.stage/exclude, and the
//! `vcs_commit` host call. Amend, author, sign-off and partial commits are
//! non-goals this round.

use super::{ChangeKind, FileRow};
use crate::host::{HostHandle, MAIN_WINDOW};
use ide_core::ipc_path::IpcPath;
use std::collections::HashMap;
use std::path::PathBuf;

/// A file's inclusion state (CheckState, changes.ts): `All` commits both its
/// sides, `None` keeps it out. The reference's `staged`/`hunks` are staging-area
/// and partial-commit states; without those features every row is all-or-none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    All,
    None,
}

impl Check {
    pub fn is_on(self) -> bool {
        matches!(self, Check::All)
    }
}

/// Whether a row is staged on one side and modified on the other, the reference's
/// isPartiallyStaged (changes.ts): the kinds that count are anything but an
/// untracked or conflicged unstaged side. The reference feeds this into
/// commitsStagedPart to pick the "staged" checkbox; without the staging area
/// every checked row commits whole, so nothing calls it yet. Kept with its test
/// for the next slice (staged/unstaged split rows).
#[allow(dead_code)]
pub fn is_partially_staged(row: &FileRow) -> bool {
    let (staged, unstaged) = (row.staged, row.unstaged);
    staged.is_some()
        && unstaged.is_some()
        && unstaged != Some(ChangeKind::Untracked)
        && unstaged != Some(ChangeKind::Conflicted)
        && staged != Some(ChangeKind::Conflicted)
}

/// A partially staged file whose commit takes only the staged part by default
/// (commitsStagedPart, changes.ts). A file added to the index and then edited
/// commits whole: its staged side is a snapshot, not a selection. Nothing calls
/// it without the staging area yet; kept for the next slice.
#[allow(dead_code)]
pub fn commits_staged_part(row: &FileRow) -> bool {
    is_partially_staged(row) && row.staged != Some(ChangeKind::Added)
}

/// The checkbox a row starts with (initialCheck, changes.ts): rows in Changes
/// are checked, unversioned files and unresolved conflicts are opt-in like
/// IDEA. Rows outside any group are not listed at all.
pub fn initial_check(row: &FileRow) -> Check {
    match row.group() {
        Some(super::Group::Changes) => Check::All,
        _ => Check::None,
    }
}

/// Aggregate checkbox state of a group's rows (aggregateCheck, changes.ts):
/// checked when every row is on, indeterminate when some are.
pub fn aggregate_check(rows: &[Check]) -> (bool, bool) {
    let on = rows.iter().filter(|c| c.is_on()).count();
    let checked = !rows.is_empty() && on == rows.len();
    let indeterminate = on > 0 && on < rows.len();
    (checked, indeterminate)
}

/// What a commit of the checked rows takes beyond the index and what staged
/// changes it leaves out (planCommit, changes.ts). Both lists are UI path
/// strings (stripSlash): repo-root-relative is what the backend expects.
///
/// The reference only fills `stage` when the staging area is on (its default
/// checkboxes commit the index plus working-tree content through `stage`).
/// This port keeps the reference's checkbox model: a checked row with an
/// unstaged side goes to `stage` so its working-tree content commits; an
/// unchecked staged row goes to `exclude` so its staged part stays staged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitPlan {
    /// Files committed with their working-tree content, staged or not.
    pub stage: Vec<String>,
    /// Staged files left out; they stay staged afterwards.
    pub exclude: Vec<String>,
    /// The rows the commit includes, for the success note.
    pub included: usize,
}

/// `path` as the UI and the backend compare them (stripSlash, model.ts): the
/// IpcPath string without a trailing slash.
fn strip_slash(path: &std::path::Path) -> String {
    let s = path.to_string_lossy().into_owned();
    if s.len() > 1 && s.ends_with('/') { s[..s.len() - 1].to_owned() } else { s }
}

/// The staged rename's old path (renamedFromPath, changes.ts): the row's full
/// path is the new file, `rel_path` its repo-relative tail, so the root prefix
/// plus `renamed_from` names the old one. `None` when the tail does not match
/// (a path outside the repository).
pub fn renamed_from_path(row: &FileRow) -> Option<String> {
    let old = row.renamed_from.as_deref()?;
    let path = strip_slash(&row.path);
    let rel = row.rel_path.as_str();
    let root = path.strip_suffix(rel)?;
    Some(format!("{root}{old}"))
}

/// Folds a status snapshot and the checkbox overrides into a plan. Rows with
/// their group's default unless overridden, the plan built like the reference:
/// checked + unstaged -> stage, unchecked + staged (and its rename's old path)
/// -> exclude.
pub fn plan_commit(rows: &[FileRow], checks: &HashMap<PathBuf, Check>) -> CommitPlan {
    let mut plan = CommitPlan::default();
    for row in rows {
        let check = checks.get(&row.path).copied().unwrap_or_else(|| initial_check(row));
        let path = strip_slash(&row.path);
        let listed = row.group().is_some();
        let staged = row.staged.is_some() && row.staged != Some(ChangeKind::Conflicted);
        // Not listed (added then deleted, ignored): a staged part still stays out.
        if !listed {
            if staged && row.unstaged != Some(ChangeKind::Ignored) {
                plan.exclude.push(path);
            }
            continue;
        }
        if !check.is_on() {
            if staged {
                plan.exclude.push(path);
                // A staged rename is a deletion + addition: leaving the deletion
                // in would commit it (planCommit's renamedFromPath push).
                if let Some(old) = renamed_from_path(row) {
                    plan.exclude.push(old);
                }
            }
            continue;
        }
        if row.unstaged.is_some() {
            plan.stage.push(path);
        }
        plan.included += 1;
    }
    plan
}

/// Whether the Commit button can run (canCommit, CommitView.tsx): a message,
/// something included, not already committing.
pub fn can_commit(message: &str, plan: &CommitPlan, busy: bool) -> bool {
    !busy && !message.trim().is_empty() && plan.included > 0
}

/// One commit's honest result for the panel to show (runOp, ops.ts: the error
/// notification body, the success note with the file count).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommitResult {
    /// The new HEAD id and how many files went in.
    Committed { head: String, files: usize },
    /// The backend's message, shown as-is; nothing was committed.
    Failed(String),
}

/// Runs the commit on the host runtime like the other VCS ops: `vcs_commit`
/// with the plan folded into the options (selectionOf, commitSelection.ts),
/// the primary repository's root as the repo (the port opens one project).
///
/// Amend, author, sign-off, hooks-off and partial hunks are reference features
/// this slice leaves out; the options carry the defaults.
pub async fn run_commit(host: &HostHandle, message: String, plan: &CommitPlan) -> ide_core::IdeResult<CommitResult> {
    let message = message.trim().to_owned();
    if message.is_empty() {
        return Err(ide_core::IdeError::invalid("commit message is empty"));
    }
    let inner = host.host().clone();
    // The repo root the commit goes to, read off the host thread like
    // load_changes does: the primary repository of the open project.
    let repo: Option<PathBuf> = inner
        .clone()
        .blocking(move || {
            let project = inner.project(MAIN_WINDOW)?;
            Ok(project.repos().primary().map(|r| r.root().to_path_buf()))
        })
        .await
        .unwrap_or(None);
    let options = ide_vcs::CommitOptions {
        stage: plan.stage.iter().map(|p| IpcPath::from(p.as_str())).collect(),
        exclude: plan.exclude.iter().map(|p| IpcPath::from(p.as_str())).collect(),
        ..Default::default()
    };
    let files = plan.included;
    let host = host.host().clone();
    match ide_host::ops::vcs::vcs_commit(&host, MAIN_WINDOW, repo, message, options).await {
        Ok(head) => Ok(CommitResult::Committed { head, files }),
        Err(e) => Ok(CommitResult::Failed(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn row(rel: &str, staged: Option<ChangeKind>, unstaged: Option<ChangeKind>) -> FileRow {
        FileRow { path: PathBuf::from("/p").join(rel), rel_path: rel.to_string(), staged, unstaged, renamed_from: None }
    }

    fn checks(pairs: &[(&str, Check)]) -> HashMap<PathBuf, Check> {
        pairs.iter().map(|(rel, c)| (PathBuf::from("/p").join(rel), *c)).collect()
    }

    #[test]
    fn changes_rows_start_checked_others_opt_in() {
        assert_eq!(initial_check(&row("a", Some(ChangeKind::Modified), None)), Check::All);
        assert_eq!(initial_check(&row("a", None, Some(ChangeKind::Deleted))), Check::All);
        assert_eq!(initial_check(&row("a", None, Some(ChangeKind::Untracked))), Check::None, "unversioned is opt-in");
        assert_eq!(initial_check(&row("a", None, Some(ChangeKind::Conflicted))), Check::None, "conflicts are opt-in");
    }

    #[test]
    fn aggregate_check_matches_the_reference_rules() {
        assert_eq!(aggregate_check(&[]), (false, false), "an empty group is neither");
        assert_eq!(aggregate_check(&[Check::All, Check::All]), (true, false));
        assert_eq!(aggregate_check(&[Check::All, Check::None]), (false, true));
        assert_eq!(aggregate_check(&[Check::None, Check::None]), (false, false));
    }

    #[test]
    fn plan_matches_plancommit_of_the_reference() {
        let rows = vec![
            row("mod.rs", Some(ChangeKind::Modified), None), // checked, staged only
            row("edit.rs", Some(ChangeKind::Modified), Some(ChangeKind::Modified)), // checked, both sides -> stage
            row("fresh.txt", None, Some(ChangeKind::Untracked)), // opt-in, unchecked
            row("clash.rs", None, Some(ChangeKind::Conflicted)), // opt-in, unchecked
        ];
        let plan = plan_commit(&rows, &HashMap::new());
        assert_eq!(plan.stage, ["/p/edit.rs".to_string()]);
        assert!(plan.exclude.is_empty(), "nothing staged was left out: {:?}", plan.exclude);
        assert_eq!(plan.included, 2);

        // Unchecking a staged row moves it to exclude (and keeps the message count honest).
        let off = checks(&[("mod.rs", Check::None)]);
        let plan = plan_commit(&rows, &off);
        assert_eq!(plan.exclude, ["/p/mod.rs".to_string()]);
        assert_eq!(plan.included, 1);
    }

    #[test]
    fn unchecked_staged_rename_excludes_the_old_path_too() {
        let mut moved = row("new.rs", Some(ChangeKind::Renamed), None);
        moved.path = PathBuf::from("/repo/src/new.rs");
        moved.rel_path = "src/new.rs".into();
        moved.renamed_from = Some("src/old.rs".into());
        assert_eq!(renamed_from_path(&moved).as_deref(), Some("/repo/src/old.rs"));
        let plan = plan_commit(&[moved.clone()], &[(moved.path.clone(), Check::None)].into_iter().collect());
        assert_eq!(plan.exclude, ["/repo/src/new.rs".to_string(), "/repo/src/old.rs".to_string()]);
        assert_eq!(plan.included, 0);
    }

    #[test]
    fn added_then_deleted_row_only_excludes_its_staged_part() {
        // Added to the index, deleted from disk: not listed, no include, but
        // the staged addition must not sneak into the commit.
        let rows = vec![row("a", Some(ChangeKind::Added), Some(ChangeKind::Deleted))];
        let plan = plan_commit(&rows, &HashMap::new());
        assert_eq!(plan.exclude, ["/p/a".to_string()]);
        assert_eq!(plan.included, 0);
    }

    #[test]
    fn can_commit_needs_message_and_inclusion() {
        let plan = CommitPlan { included: 2, ..Default::default() };
        assert!(can_commit("fix: thing", &plan, false));
        assert!(!can_commit("fix: thing", &plan, true), "busy disables");
        assert!(!can_commit("   ", &plan, false), "blank message disables");
        assert!(!can_commit("fix", &CommitPlan::default(), false), "nothing included disables");
    }

    #[test]
    fn a_real_commit_of_a_checked_change_lands_in_git() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        // One modified tracked file, checked by default.
        std::fs::write(root.join("committed.txt"), "one\ntwo\n").unwrap();
        let state = host.runtime().block_on(super::super::load_changes(&host)).unwrap();
        let rows = match state {
            super::super::VcsState::Loaded(groups) => {
                groups.groups.iter().flat_map(|(_, files)| files.iter().cloned()).collect::<Vec<_>>()
            }
            other => panic!("expected a loaded status, got {other:?}"),
        };
        assert_eq!(rows.len(), 1, "the modified file is the only change");
        let plan = plan_commit(&rows, &HashMap::new());
        assert_eq!(plan.included, 1);
        assert_eq!(plan.stage, [root.join("committed.txt").to_string_lossy().to_string()]);

        let result = host.runtime().block_on(run_commit(&host, "second commit".into(), &plan)).unwrap();
        let CommitResult::Committed { files, .. } = result else { panic!("expected a commit, got {result:?}") };
        assert_eq!(files, 1);
        // The commit is real: the log's subject is the message.
        let out =
            std::process::Command::new("git").args(["log", "-1", "--pretty=%s"]).current_dir(&root).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "second commit");
        // The status after it has nothing left.
        let state = host.runtime().block_on(super::super::load_changes(&host)).unwrap();
        assert!(matches!(state, super::super::VcsState::Loaded(ref g) if g.is_empty()));

        host.shutdown();
        drop(base);
    }

    #[test]
    fn an_empty_message_is_rejected_before_the_backend_sees_it() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        std::fs::write(root.join("committed.txt"), "one\ntwo\n").unwrap();
        let plan = CommitPlan { included: 1, ..Default::default() };
        assert!(host.runtime().block_on(run_commit(&host, "   ".into(), &plan)).is_err());
        host.shutdown();
        drop(base);
    }
}
