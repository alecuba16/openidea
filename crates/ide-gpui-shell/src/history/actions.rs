//! The `vcs.log.*` row-action family (historyActions.tsx:384-700) and the
//! log guards/rewrites that back it (rebase.tsx): the ids, their TS
//! titles, and the flows. Pure pieces live here for unit tests; the ops
//! call `history::ops` wrappers.

use crate::theme::IslandsTheme;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::gpui::{ClipboardItem, Window};

use super::ops;
use super::{CommitRow, HistoryState, HistoryToolWindow};

/// One row action, commitMenu.ts's entries minus the later-round
/// capabilities (patch, browser, new-branch/new-tag, interactive rebase
/// dialog, checkout-revision, compare).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogRowAction {
    CherryPick,
    Revert,
    ResetToHere,
    UndoCommit,
    EditMessage,
    DropCommit,
    SquashCommits,
    Fixup,
    SquashInto,
    PushUpToHere,
    RebaseOntoCommit,
    GoToChild,
    GoToParent,
    CopyRevision,
    CopyCommitSubject,
    /// View in Browser (historyActions.tsx:194/:622): the commit's page on
    /// the current branch's remote web UI.
    OpenInBrowser,
}

/// The id each row action registers under, the TS literal
/// (historyActions.tsx:384-700 / logPaneActions.ts).
pub fn action_id(action: LogRowAction) -> &'static str {
    match action {
        LogRowAction::CherryPick => "vcs.log.cherryPick",
        LogRowAction::Revert => "vcs.log.revert",
        LogRowAction::ResetToHere => "vcs.log.resetToHere",
        LogRowAction::UndoCommit => "vcs.log.undoCommit",
        LogRowAction::EditMessage => "vcs.log.editMessage",
        LogRowAction::DropCommit => "vcs.log.dropCommit",
        LogRowAction::SquashCommits => "vcs.log.squashCommits",
        LogRowAction::Fixup => "vcs.log.fixup",
        LogRowAction::SquashInto => "vcs.log.squashInto",
        LogRowAction::PushUpToHere => "vcs.log.pushUpToHere",
        LogRowAction::RebaseOntoCommit => "vcs.log.rebaseOntoCommit",
        LogRowAction::GoToChild => "vcs.log.goToChild",
        LogRowAction::GoToParent => "vcs.log.goToParent",
        LogRowAction::CopyRevision => "vcs.log.copyRevision",
        LogRowAction::CopyCommitSubject => "vcs.log.copyCommitSubject",
        LogRowAction::OpenInBrowser => "vcs.log.openInBrowser",
    }
}

/// The TS title of one row action, the palette/menu literal.
pub fn action_title(cx: &gpui_kit::gpui::App, action: LogRowAction) -> String {
    let t = i18n::text_catalogs(cx);
    match action {
        LogRowAction::CherryPick => t.tx("Cherry-Pick", &[]),
        LogRowAction::Revert => t.tx("Revert Commit", &[]),
        LogRowAction::ResetToHere => t.tx("Reset Current Branch to Here…", &[]),
        LogRowAction::UndoCommit => t.tx("Undo Commit…", &[]),
        LogRowAction::EditMessage => t.tx("Edit Commit Message…", &[]),
        LogRowAction::DropCommit => t.tx("Drop Commit", &[]),
        LogRowAction::SquashCommits => t.tx("Squash Commits…", &[]),
        LogRowAction::Fixup => t.tx("Fixup…", &[]),
        LogRowAction::SquashInto => t.tx("Squash Into…", &[]),
        LogRowAction::PushUpToHere => t.tx("Push All up to Here…", &[]),
        LogRowAction::RebaseOntoCommit => t.tx("Rebase Current Branch onto Selected Commit", &[]),
        LogRowAction::GoToChild => t.tx("Go to Child Commit", &[]),
        LogRowAction::GoToParent => t.tx("Go to Parent Commit", &[]),
        LogRowAction::CopyRevision => t.tx("Copy Revision Number", &[]),
        LogRowAction::CopyCommitSubject => t.tx("Copy Commit Subject", &[]),
        LogRowAction::OpenInBrowser => t.tx("View in Browser", &[]),
    }
    .clone()
}

/// The menu entry a row action renders as; `danger` marks the destructive
/// entries (drop, reset) that confirm with a danger-styled primary.
pub fn menu_item(cx: &gpui_kit::gpui::App, action: LogRowAction) -> PopupMenuItem {
    let item = PopupMenuItem::new(action_title(cx, action));
    if matches!(action, LogRowAction::DropCommit | LogRowAction::ResetToHere) { item.danger() } else { item }
}

/// The rewritten range for one commit (rebaseRange's result shape): the
/// commits oldest-first from `base` (exclusive) to HEAD, and `base` itself
/// (`None` = from the root, InteractiveRebase's `base: None` semantics).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewriteRange {
    pub base: Option<String>,
    /// Oldest-first, last = HEAD.
    pub commits: Vec<String>,
    pub branch: Option<String>,
}

/// Folds a `base..HEAD` log answer into the rewrite range (rebaseRange
/// consumes newest-first log rows and flips them oldest-first). Pure,
/// unit-testable. The TS refuses an empty answer ("The commit is not in
/// the current branch").
pub fn fold_rewrite_range(base: Option<String>, newest_first: Vec<String>) -> Option<RewriteRange> {
    if newest_first.is_empty() {
        return None;
    }
    let mut oldest_first: Vec<String> = newest_first;
    oldest_first.reverse();
    Some(RewriteRange { base, commits: oldest_first, branch: None })
}

/// Drop Commit's rebase plan (rebase.tsx:448-513): the selected commit
/// drops, the rest pick. Pure, unit-testable.
pub fn drop_plan(range: &RewriteRange, drop_id: &str) -> Vec<ide_vcs::RebaseEntry> {
    range
        .commits
        .iter()
        .map(|id| ide_vcs::RebaseEntry {
            commit: id.clone(),
            action: if id == drop_id { ide_vcs::RebaseAction::Drop } else { ide_vcs::RebaseAction::Pick },
            message: None,
        })
        .collect()
}

/// Reset dialog's modes, RESET_MODES (operations.tsx:696-702). Pure.
pub const RESET_MODES: [(&str, ide_vcs::ResetMode); 4] = [
    ("Soft", ide_vcs::ResetMode::Soft),
    ("Mixed", ide_vcs::ResetMode::Mixed),
    ("Hard", ide_vcs::ResetMode::Hard),
    ("Keep", ide_vcs::ResetMode::Keep),
];

impl HistoryToolWindow {
    /// The selected commit row, the palette's commitsArg fallback.
    pub fn selected_commit(&self) -> Option<CommitRow> {
        match &self.state {
            HistoryState::Loaded(rows) => self.selected.and_then(|at| rows.get(at).cloned()),
            _ => None,
        }
    }

    /// Runs one `vcs.log.*` row action on the selected commit. Actions
    /// with dialogs (reset, reword, squash, push) open the pane's dialog
    /// instead; the shell owns nothing here.
    pub fn run_row_action(&mut self, action: LogRowAction, window: &mut Window, cx: &mut gpui_kit::Context<Self>) {
        let Some(row) = self.selected_commit() else { return };
        match action {
            LogRowAction::CopyRevision => copy_text(cx, &row.id),
            LogRowAction::CopyCommitSubject => copy_text(cx, &row.summary),
            LogRowAction::OpenInBrowser => {
                cx.emit(super::HistoryToolWindowEvent::OpenCommitInBrowser { commit_id: row.id.clone() });
            }
            LogRowAction::GoToParent => {
                if let Some(parent) = row.parents.first().cloned() {
                    self.go_to_revision(parent, cx);
                }
            }
            LogRowAction::GoToChild => {
                let id = row.id.clone();
                let host = ipc::host(cx);
                // vcs_revision_children scopes the walk to the project
                // directory (commands.rs:1174); the shell's root is "".
                let directory = String::new();
                self._nav_load = Some(cx.spawn(async move |this, cx| {
                    let children = ops::revision_children(&host, id, directory).await.unwrap_or_default();
                    let _ = this.update(cx, |this: &mut Self, cx| {
                        if let Some(child) = children.first() {
                            this.go_to_revision(child.clone(), cx);
                        }
                        cx.notify();
                    });
                }));
            }
            LogRowAction::CherryPick => self.run_operation(
                ide_host::ops::vcs::GitOperation::CherryPick {
                    commits: vec![row.id.clone()],
                    record_origin: false,
                    record_origin_for: Vec::new(),
                },
                "Git cherry-pick",
                cx,
            ),
            LogRowAction::Revert => self.run_operation(
                ide_host::ops::vcs::GitOperation::Revert { commits: vec![row.id.clone()] },
                "Git revert",
                cx,
            ),
            LogRowAction::ResetToHere => {
                self.open_dialog(
                    HistoryDialog::Reset {
                        commit: row.id.clone(),
                        short: row.short_id.clone(),
                        mode: ide_vcs::ResetMode::Mixed,
                    },
                    window,
                    cx,
                );
            }
            LogRowAction::UndoCommit => self.run_undo_commit(row.clone(), cx),
            LogRowAction::EditMessage => self.open_dialog(
                HistoryDialog::Reword {
                    commit: row.id.clone(),
                    short: row.short_id.clone(),
                    message: row.summary.clone(),
                },
                window,
                cx,
            ),
            LogRowAction::DropCommit => self.open_dialog(
                HistoryDialog::DropConfirm {
                    commit: row.id.clone(),
                    short: row.short_id.clone(),
                    summary: row.summary.clone(),
                    parent: row.parents.first().cloned(),
                },
                window,
                cx,
            ),
            LogRowAction::SquashCommits => {
                // rebase.tsx:519: TS returns silently when commits.length < 2;
                // the port has single-row selection only, so the action is a
                // no-op. The real TS squashPlan (rebasePlan.ts:120-136, first
                // selected stays Pick, later ones Squash) needs multi-row
                // log selection — a declared later-round gap.
            }
            LogRowAction::Fixup => self.prepare_fixup(&row, "fixup", cx),
            LogRowAction::SquashInto => self.prepare_fixup(&row, "squash", cx),
            LogRowAction::PushUpToHere => self.open_dialog(
                HistoryDialog::PushUpTo { commit: row.id.clone(), short: row.short_id.clone() },
                window,
                cx,
            ),
            LogRowAction::RebaseOntoCommit => {
                if self._op.is_some() {
                    return;
                }
                let host = ipc::host(cx);
                let onto = row.id.clone();
                self._op = Some(cx.spawn(async move |this, cx| {
                    let result = ops::rebase_onto(&host, onto).await;
                    let _ = this.update(cx, |this: &mut Self, cx| {
                        this._op = None;
                        this.report_op(result.map(|_| ()), "Rebase failed", cx);
                        this.refresh(cx);
                    });
                }));
            }
        }
    }

    /// Prepares fixup!/squash! (rebase.tsx:536 prepareFixup): preset the
    /// commit interface's message and focus it.
    fn prepare_fixup(&mut self, row: &CommitRow, kind: &str, cx: &mut gpui_kit::Context<Self>) {
        cx.emit(super::HistoryToolWindowEvent::PrepareCommitMessage { message: format!("{kind}! {}", row.summary) });
    }

    /// vcs.log.interactiveRebase's precheck + start (rebase.tsx:550
    /// interactivelyRebaseFrom): the branch-info guard, the parent..HEAD
    /// log (rebaseRange), then the shell mounts the rebase editor
    /// overlay. The overlay carries the upstream (the range's base);
    /// merge commits refuse (rebaseRange's error), the git-plan
    /// autosquash check rides the host's todo parsing.
    pub fn begin_interactive_rebase(
        &mut self,
        host: std::sync::Arc<ide_host::Host>,
        row: CommitRow,
        parent: Option<String>,
        window: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        if self._op.is_some() || self._precheck.is_some() {
            return;
        }
        self._precheck = Some(cx.spawn_in(window, async move |this, cx| {
            let _ = this.update_in(cx, |this: &mut Self, _window, _cx| this._precheck = None);
            // rangeFrom (rebase.tsx:176-218): the in-progress guard.
            let branch = match ops::branch_info(&host).await {
                Ok(branch) => branch,
                Err(e) => {
                    let _ =
                        this.update_in(cx, |this: &mut Self, _window, cx| this.note_failure(&e.message.clone(), cx));
                    return;
                }
            };
            if let Some(op) = branch.operation.clone() {
                let _ = this.update_in(cx, |_this: &mut Self, _window, cx| {
                    let body = i18n::text_catalogs(cx).tx("Cannot rebase", &[]).clone();
                    crate::notifications::notify(
                        crate::notifications::NotificationLevel::Error,
                        &format!("{body}\nA {op} is in progress"),
                        None,
                    );
                    cx.notify();
                });
                return;
            }
            // rewriteHistory (rebase.tsx:165): parent..HEAD, no page limit.
            let tip = branch.head_commit.clone().unwrap_or_else(|| "HEAD".to_string());
            let range = match &parent {
                Some(base) => format!("{base}..{tip}"),
                None => tip.clone(),
            };
            let history = match ops::log_range(&host, range).await {
                Ok(rows) => rows,
                Err(e) => {
                    let _ =
                        this.update_in(cx, |this: &mut Self, _window, cx| this.note_failure(&e.message.clone(), cx));
                    return;
                }
            };
            // rebaseRange (rebasePlan.ts:46): the target must be in the
            // branch, merges refuse.
            let merges = history.iter().any(|commit| commit.parents.len() > 1);
            let in_branch = history.iter().any(|commit| commit.id == row.id);
            let problem = if !in_branch {
                Some("The commit is not in the current branch")
            } else if merges {
                Some("Interactive rebase is not supported for a range that contains merge commits")
            } else {
                None
            };
            if let Some(problem) = problem {
                let _ = this.update_in(cx, |_this: &mut Self, _window, cx| {
                    let title = i18n::text_catalogs(cx).tx("Cannot rebase", &[]).clone();
                    crate::notifications::notify(
                        crate::notifications::NotificationLevel::Error,
                        &format!("{title}\n{problem}"),
                        None,
                    );
                    cx.notify();
                });
                return;
            }
            let _ = this.update_in(cx, |_this: &mut Self, _window, cx| {
                cx.emit(super::HistoryToolWindowEvent::StartInteractiveRebase { upstream: parent });
                cx.notify();
            });
        }));
    }

    /// Undo Commit (rebase.tsx:95-140): undoCommitProblem's four guards
    /// (rebasePlan.ts:56-66), then the warnings confirm (rebase.tsx:104-116)
    /// — empty warnings run the undo directly, no dialog. The precheck runs
    /// in `_precheck` (cancel-on-drop stays deterministic).
    fn run_undo_commit(&mut self, row: CommitRow, cx: &mut gpui_kit::Context<Self>) {
        if self._precheck.is_some() {
            return;
        }
        let host = ipc::host(cx);
        self._precheck = Some(cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this: &mut Self, _cx| this._precheck = None);
            let branch = match ops::branch_info(&host).await {
                Ok(b) => b,
                Err(e) => {
                    let _ = this.update(cx, |this: &mut Self, cx| this.report_failure(&e.message.clone(), cx));
                    return;
                }
            };
            // undoCommitProblem (rebasePlan.ts:56-66), in order.
            let (problem, op) = if let Some(op) = branch.operation.clone() {
                (Some("Cannot undo a commit while a {operation} is in progress"), Some(op))
            } else if branch.head_commit.as_deref() != Some(row.id.as_str()) {
                (Some("Undo Commit is available only for the latest commit of the current branch"), None)
            } else if row.parents.len() > 1 {
                (Some("A merge commit cannot be undone; use Reset Current Branch to Here instead"), None)
            } else if row.parents.is_empty() && branch.head.is_none() {
                (Some("The initial commit cannot be undone on a detached HEAD"), None)
            } else {
                (None, None)
            };
            if let Some(key) = problem {
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.note_failure(
                        &i18n::text_catalogs(cx)
                            .tx("Cannot undo commit", &[])
                            .clone(),
                        cx,
                    );
                    let body =
                        i18n::text_catalogs(cx).tx(key, &[("operation", op.as_deref().unwrap_or(""))]).clone();
                    crate::notifications::notify(crate::notifications::NotificationLevel::Error, &body, None);
                });
                return;
            }
            // Warnings (rebase.tsx:104-116): headPushed (rebasePlan.ts:69)
            // and the initial-commit note, joined "\n\n". Empty runs at
            // once. tx runs inside the update (text_catalogs needs &App).
            let head_pushed = branch.upstream.is_some() && branch.ahead == 0;
            let upstream = branch.upstream.clone().unwrap_or_else(|| "the remote".to_string());
            let root_commit = row.parents.is_empty();
            let _ = this.update(cx, |this: &mut Self, cx| {
                let mut warnings: Vec<String> = Vec::new();
                if head_pushed {
                    warnings.push(
                        i18n::text_catalogs(cx)
                            .tx(
                                "The commit is already pushed to {upstream}. {what} rewrites published history; pushing afterwards needs a force push.",
                                &[("upstream", upstream.as_str()), ("what", "Undoing it")],
                            )
                            .clone(),
                    );
                }
                if root_commit {
                    warnings.push(
                        i18n::text_catalogs(cx)
                            .tx("The initial commit will be undone and its changes will stay staged.", &[])
                            .clone(),
                    );
                }
                if warnings.is_empty() {
                    this.run_undo(row.id.clone(), row.short_id.clone(), row.summary.clone(), cx);
                } else {
                    this.open_dialog_inner(
                        HistoryDialog::UndoConfirm {
                            commit: row.id.clone(),
                            short: row.short_id.clone(),
                            summary: row.summary.clone(),
                            warnings: warnings.join("\n\n"),
                        },
                        cx,
                    );
                }
            });
        }));
    }

    /// Runs a one-shot `GitOperation` arm with the runOp notice shape.
    fn run_operation(
        &mut self,
        op: ide_host::ops::vcs::GitOperation,
        recorded: &str,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        if self._op.is_some() {
            return;
        }
        let host = ipc::host(cx);
        let recorded = recorded.to_string();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ops::operation(&host, op).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._op = None;
                match result {
                    Ok(_) => {
                        let t = i18n::text_catalogs(cx);
                        let title = if recorded == "Git cherry-pick" {
                            t.tx("Cherry-pick completed", &[]).clone()
                        } else if recorded == "Git revert" {
                            t.tx("Revert completed", &[]).clone()
                        } else {
                            recorded.clone()
                        };
                        crate::notifications::notify(crate::notifications::NotificationLevel::Info, &title, None);
                        this.refresh(cx);
                    }
                    Err(e) => this.note_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }

    pub(in crate::history) fn note_failure(&mut self, message: &str, cx: &mut gpui_kit::Context<Self>) {
        crate::notifications::notify(crate::notifications::NotificationLevel::Error, message, None);
        cx.notify();
    }

    /// Generic op reporter for fire-and-forget ops.
    fn report_op(&mut self, result: ide_core::IdeResult<()>, failure_title: &str, cx: &mut gpui_kit::Context<Self>) {
        match result {
            Ok(()) => {
                crate::notifications::notify(
                    crate::notifications::NotificationLevel::Info,
                    &i18n::text_catalogs(cx).tx("Completed", &[]).clone(),
                    None,
                );
            }
            Err(e) => self.note_failure(&format!("{failure_title}: {}", e.message), cx),
        }
    }
}

/// Clipboard write, writeClipboardText (tree/mod.rs:636's pattern).
pub fn copy_text(cx: &gpui_kit::App, text: &str) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
}

/// The dialogs the pane mounts: reset modes, reword message field,
/// drop confirm, squash message, push-up-to destination. Destructive
/// entries (drop, reset, undo) confirm with a danger-styled primary, the
/// stash family's typed confirm shape.
#[derive(Clone, Debug, PartialEq)]
pub enum HistoryDialog {
    Reset {
        commit: String,
        short: String,
        mode: ide_vcs::ResetMode,
    },
    UndoConfirm {
        commit: String,
        short: String,
        summary: String,
        /// The warnings text (rebase.tsx:104-116): headPushed warning and
        /// the initial-commit note joined "\n\n"; empty never reaches the
        /// dialog (the precheck runs the undo directly).
        warnings: String,
    },
    Reword {
        commit: String,
        short: String,
        message: String,
    },
    /// Drop Commit's confirm: `parents[0]` is the rewrite range's base
    /// (rewriteHistory, rebase.tsx:165).
    DropConfirm {
        commit: String,
        short: String,
        summary: String,
        parent: Option<String>,
    },
    PushUpTo {
        commit: String,
        short: String,
    },
    /// vcs.log.checkoutRevision's confirm (checkoutDetached's dialog,
    /// branchOps.ts:301).
    CheckoutRevision {
        revision: String,
        short: String,
    },
    /// vcs.log.branches.delete's confirm (deleteBranches' dialog,
    /// logPaneActions.ts:207).
    DeleteBranchConfirm {
        branch: String,
        remote: bool,
    },
    /// vcs.log.changes.getFromRevision's confirm (getFilesFromRevision,
    /// logChanges.ts:402).
    GetFromRevisionConfirm {
        commit_id: String,
        path: String,
        /// The change deleted the file: the working file is removed.
        deleted: bool,
    },
    /// vcs.log.changes.extract's confirm (extractSelectedChanges,
    /// rebase.tsx:378).
    ExtractChangesConfirm {
        commit_id: String,
        path: String,
        old_path: Option<String>,
        parent: Option<String>,
    },
    /// vcs.log.changes.drop's confirm (dropSelectedChanges,
    /// rebase.tsx:415).
    DropChangesConfirm {
        commit_id: String,
        path: String,
        old_path: Option<String>,
        parent: Option<String>,
    },
}

/// Marker to keep WindowRegistry referenced in this module's doc
/// anchors; ops.rs owns the actual calls.
#[allow(dead_code)]
fn _window_marker() -> Option<&'static str> {
    Some(WindowRegistry::MAIN)
}

/// Ditto IslandsTheme for future dialog styling anchors.
#[allow(dead_code)]
fn _theme_marker(_: &IslandsTheme) {}

/// Ditto Arc<Host>.
#[allow(dead_code)]
fn _host_marker(_: &Arc<ide_host::Host>) {}

/// Ditto PopupMenuItem for the menu builder.
#[allow(dead_code)]
fn _menu_marker(_: PopupMenuItem) {}
