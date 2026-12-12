//! Log-depth flows (slice 12): what each `LogDepthAction` does. The
//! pane owns every spawned task in its `_depth_*` slots; the flows that
//! need shell-owned surfaces (branch popup, tags overlay, editor opens)
//! go through `HistoryToolWindowEvent` and main.rs routes them.

use gpui_kit::gpui::{App, Window};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

use super::actions::HistoryDialog;
use super::logdepth::{
    LogDepthAction, branch_pane_row, can_delete_branch, parse_commit_bookmark, toggle_commit_bookmark,
};
use super::ops;
use super::{ChangedFileRow, CommitRow, HistoryToolWindow, HistoryToolWindowEvent};

impl HistoryToolWindow {
    /// Runs one log-depth action. Option toggles flip `log_options`
    /// inline; commit-scope ids follow the standing registration ruling
    /// (selected row, honest notice when none).
    pub fn run_log_depth_action(
        &mut self,
        action: LogDepthAction,
        window: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        use LogDepthAction::*;
        let host = ipc::host(cx);
        match action {
            // Option toggles (logPaneActions.ts): flip + notify. showBranches
            // also loads the pane rows and opens the Git tool window (TS's
            // toolWindowService().show("git", true)).
            ShowBranches => {
                self.log_options.show_branches = !self.log_options.show_branches;
                if self.log_options.show_branches {
                    self.load_branch_pane(&host, cx);
                }
                cx.emit(HistoryToolWindowEvent::ShowGitToolWindow);
                cx.notify();
            }
            CollapseLinear => {
                self.log_options.collapse_linear = true;
                cx.notify();
            }
            ExpandLinear => {
                self.log_options.collapse_linear = false;
                cx.notify();
            }
            HighlightNotCherryPicked => {
                self.log_options.cherry_highlight = !self.log_options.cherry_highlight;
                cx.notify();
            }
            GroupByDirectory => {
                self.log_options.group_by_directory = !self.log_options.group_by_directory;
                cx.notify();
            }
            ShowOnlyAffected => {
                self.log_options.show_only_affected = !self.log_options.show_only_affected;
                cx.notify();
            }
            DiffPreview => {
                self.log_options.diff_preview = !self.log_options.diff_preview;
                cx.notify();
            }
            // focusLogTextFilter (historyActions.tsx:97): the filter's
            // text field takes focus.
            FocusTextFilter => {
                self.focus_log_text_filter(window, cx);
            }
            // goToRef (historyActions.tsx:390): the revision chooser;
            // the shell mounts it (event below).
            GoToRef => {
                cx.emit(HistoryToolWindowEvent::OpenGoToRef);
            }
            // openExternal (historyActions.tsx:384): openExternalLog on
            // the project root — `vcs_open_external_log`, shell side.
            OpenExternal => {
                cx.emit(HistoryToolWindowEvent::OpenExternalLog);
            }
            // revealBookmark (historyActions.tsx:298): the bookmark arg's
            // commit, else the honest no-arg notice; without an arg
            // surface the pane picks its first commit bookmark.
            RevealBookmark => {
                let Some(bookmark) = self.commit_bookmarks.first().cloned() else {
                    self.note_info("No commit bookmarks yet", cx);
                    return;
                };
                let Some((_, id)) = parse_commit_bookmark(&bookmark.path) else { return };
                self.go_to_revision_public(id, cx);
            }
            // maximizeCommitMessage (historyActions.tsx:439): the commit
            // message dialog — shell side mounts it over the row.
            MaximizeCommitMessage => {
                let Some(row) = self.selected_row() else {
                    self.note_info("Select a commit in the log first", cx);
                    return;
                };
                cx.emit(HistoryToolWindowEvent::MaximizeCommitMessage {
                    message: self.details.as_ref().map(|d| d.message.clone()).unwrap_or_else(|| row.summary.clone()),
                    summary: row.summary.clone(),
                });
            }
            // refresh (historyActions.tsx:169): reload the log's first
            // page (GitLog.tsx's toolbar refresh).
            Refresh => {
                self.refresh(cx);
            }
            // showBookmarkedCommits (historyActions.tsx:309): TS scopes the
            // log filter to bookmarked revisions; without that filter in
            // the pane, the first commit bookmark reveals - declared
            // deviation, reported.
            BookmarkedCommits => {
                let Some(bookmark) = self.commit_bookmarks.first().cloned() else {
                    self.note_info("No commit bookmarks yet", cx);
                    return;
                };
                let Some((_, id)) = parse_commit_bookmark(&bookmark.path) else { return };
                self.go_to_revision_public(id, cx);
                self.note_info("Bookmark filter is not available in this build yet", cx);
            }
            // recentFilters (historyActions.tsx:127): TS reuses the last
            // path/repo filters. The pane tracks no recent list - inert,
            // honest notice, reported.
            RecentFilters => {
                self.note_info("Recent filters are not available in this build yet", cx);
            }
            // graphOptions (historyActions.tsx:152): the popup groups the
            // log's option toggles; the shell has no popup surface here
            // yet - the toggles run, declared in the report.
            GraphOptions => {
                self.note_info("Graph options run from the Log menu in this build", cx);
            }
            // viewOptions (CommitDetails.tsx:472): the details view's
            // option menu; the toggles run, declared in the report.
            ViewOptions => {
                self.note_info("View options run from the Log menu in this build", cx);
            }
            // checkoutRevision (historyActions.tsx:473): checkoutDetached -
            // `vcs_checkout` with no branch/create, confirm dialog first.
            CheckoutRevision => {
                let Some(row) = self.selected_row() else {
                    self.note_info("Select a commit in the log first", cx);
                    return;
                };
                self.open_dialog(
                    HistoryDialog::CheckoutRevision { revision: row.id.clone(), short: row.short_id.clone() },
                    window,
                    cx,
                );
            }
            // checkoutBranch (historyActions.tsx:480, hidden): a branch
            // arg only in TS; the pane's port picks the Branches pane's
            // selection (the standing ruling's pane-scope twin).
            CheckoutBranch => {
                let Some(row) = self.branch_pane_selected() else {
                    self.note_info("Select a branch in the Branches pane first", cx);
                    return;
                };
                if row.remote {
                    return;
                }
                cx.emit(HistoryToolWindowEvent::CheckoutBranch { branch: row.name.clone() });
            }
            // compareWithLocal (historyActions.tsx:493): the commit's tree
            // against the working tree — shell side diffs revisions.
            CompareWithLocal => {
                let Some(row) = self.selected_row() else {
                    self.note_info("Select a commit in the log first", cx);
                    return;
                };
                cx.emit(HistoryToolWindowEvent::CompareWithLocal {
                    commit_id: row.id.clone(),
                    short_id: row.short_id.clone(),
                });
            }
            // compareVersions (historyActions.tsx:516): the log takes two
            // commits (selection pair); the port's single selection uses
            // the commit's first parent as the older side.
            CompareVersions => {
                let Some(row) = self.selected_row() else {
                    self.note_info("Select a commit in the log first", cx);
                    return;
                };
                let Some(parent) = row.parents.first().cloned() else {
                    self.note_info("The commit has no parent to compare with", cx);
                    return;
                };
                cx.emit(HistoryToolWindowEvent::CompareVersions {
                    older: parent,
                    newer: row.id.clone(),
                    short: row.short_id.clone(),
                });
            }
            // showFileAtRevision (historyActions.tsx:501, hidden): the
            // active file history target — the shell has no file-history
            // pane yet; the pane's selected changed file stands in
            // (declared deviation, report).
            ShowFileAtRevision => {
                let Some((row, file)) = self.selected_changed_file() else {
                    self.note_info("Select a changed file first", cx);
                    return;
                };
                cx.emit(HistoryToolWindowEvent::OpenRepositoryVersion {
                    commit_id: row.id.clone(),
                    path: file.path.clone(),
                });
            }
            // createPatch (historyActions.tsx:457): showCreatePatchForCommits —
            // `vcs_create_patch` Commits source, clipboard copy in TS via
            // the patch dialog; the port copies straight to the clipboard
            // (the shell has no patch save dialog yet).
            CreatePatch => {
                let Some(row) = self.selected_row() else {
                    self.note_info("Select a commit in the log first", cx);
                    return;
                };
                self.create_commit_patch(row, cx);
            }
            // newBranch (historyActions.tsx:638): the branch popup on the
            // commit — shell side.
            NewBranch => {
                let Some(row) = self.selected_row() else {
                    self.note_info("Select a commit in the log first", cx);
                    return;
                };
                cx.emit(HistoryToolWindowEvent::NewBranchFrom { start: row.id.clone() });
            }
            // newTag (historyActions.tsx:667): newTagOn — the tags overlay
            // with the commit preset.
            NewTag => {
                let Some(row) = self.selected_row() else {
                    self.note_info("Select a commit in the log first", cx);
                    return;
                };
                cx.emit(HistoryToolWindowEvent::NewTagOn { commit: row.id.clone() });
            }
            // toggleBookmark (historyActions.tsx:647, hidden): the commit
            // bookmark flips in the pane's list.
            ToggleBookmark => {
                let Some(row) = self.selected_row() else {
                    self.note_info("Select a commit in the log first", cx);
                    return;
                };
                self.commit_bookmarks = toggle_commit_bookmark(&self.commit_bookmarks, &row.id, &row.summary);
                cx.notify();
            }
            // toggleBookmarkWithMnemonic (historyActions.tsx:657): the
            // bookmark chooser popup with a mnemonic; the shell's
            // bookmark model has no mnemonic field yet — the plain
            // toggle runs, declared in the report.
            ToggleBookmarkWithMnemonic => {
                let Some(row) = self.selected_row() else {
                    self.note_info("Select a commit in the log first", cx);
                    return;
                };
                self.commit_bookmarks = toggle_commit_bookmark(&self.commit_bookmarks, &row.id, &row.summary);
                self.note_info("Mnemonics are not available in this build yet", cx);
            }
            // branches.new (logPaneActions.ts:176): the branch popup's
            // create form seeded from the pane's selection (its tip).
            BranchesNew => {
                let start = self.branch_pane_selected().map(|row| row.tip).unwrap_or_default();
                cx.emit(HistoryToolWindowEvent::NewBranchFrom { start });
            }
            // branches.delete (logPaneActions.ts:207): the delete confirm
            // (canDeleteBranch: not current), then `vcs_delete_branch`.
            BranchesDelete => {
                let Some(row) = self.branch_pane_selected() else {
                    self.note_info("Select a branch in the Branches pane first", cx);
                    return;
                };
                if !can_delete_branch(&row) {
                    return;
                }
                self.open_dialog(
                    HistoryDialog::DeleteBranchConfirm { branch: row.name.clone(), remote: row.remote },
                    window,
                    cx,
                );
            }
            // branches.navigate (logPaneActions.ts:225): the pane selection's
            // branch ref seeks the log, warning when not found.
            BranchesNavigate => {
                let Some(row) = self.branch_pane_selected() else {
                    self.note_info("Select a branch in the Branches pane first", cx);
                    return;
                };
                self.navigate_to_branch(row.name.clone(), cx);
            }
            // branches.updateSelected (logPaneActions.ts:196): pull for the
            // pane selection - vcs_update on the branch, a confirm when
            // the working tree is behind. The pane has no update flow yet
            // (the branches popup's update owns it); honest notice,
            // reported.
            BranchesUpdateSelected => {
                let Some(row) = self.branch_pane_selected() else {
                    self.note_info("Select a branch in the Branches pane first", cx);
                    return;
                };
                let _ = row;
                self.note_info("Branch update runs from the branch popup in this build", cx);
            }
            // branches.refresh (logPaneActions.ts:219): reload the pane
            // rows from `vcs_branches`.
            BranchesRefresh => {
                self.load_branch_pane(&host, cx);
            }
            // branches.expandAll/collapseAll (logPaneActions.ts:213/207):
            // the favorites-only filter flips (the pane's collapse model).
            BranchesExpandAll => {
                self.branch_pane_favorites_only = false;
                cx.notify();
            }
            BranchesCollapseAll => {
                self.branch_pane_favorites_only = true;
                cx.notify();
            }
            // branches.groupByRepository (logPaneActions.ts:231): one row
            // group per repository; the single-repository pane has no
            // grouping - inert, honest notice, reported.
            BranchesGroupByRepository => {
                self.note_info("Repository grouping is not available in this build yet", cx);
            }
            // changes.maximizeCommitMessage (logPaneActions.ts:245): the
            // same dialog as the log's toolbar entry.
            ChangesMaximizeMessage => {
                let Some(row) = self.selected_row() else {
                    self.note_info("Select a commit in the log first", cx);
                    return;
                };
                cx.emit(HistoryToolWindowEvent::MaximizeCommitMessage {
                    message: self.details.as_ref().map(|d| d.message.clone()).unwrap_or_else(|| row.summary.clone()),
                    summary: row.summary.clone(),
                });
            }
            // changes.expandAll/collapseAll (logPaneActions.ts:251/255):
            // the directory groups of the changed-file list. The flat list
            // has no groups yet - inert, honest notice, reported.
            ChangesExpandAll | ChangesCollapseAll => {
                self.note_info("File groups are not available in this build yet", cx);
            }
            // changes.showDiff (logPaneActions.ts:240): the selected
            // changed file's diff — the pane's existing
            // OpenCommitFileDiff pipe.
            ChangesShowDiff => {
                let Some((row, file)) = self.selected_changed_file() else {
                    self.note_info("Select a changed file first", cx);
                    return;
                };
                if let Some(event) = super::file_diff_event(&row, &file) {
                    cx.emit(event);
                }
            }
            // changes.compareWithLocal / compareBeforeWithLocal
            // (logPaneActions.ts:261/269): the file at the revision
            // against the working copy — shell side diffs.
            ChangesCompareWithLocal | ChangesCompareBeforeWithLocal => {
                let Some((row, file)) = self.selected_changed_file() else {
                    self.note_info("Select a changed file first", cx);
                    return;
                };
                let rev = match action {
                    ChangesCompareWithLocal => row.id.clone(),
                    // "before": the commit's first parent (LogChange.before).
                    _ => row.parents.first().cloned().unwrap_or_default(),
                };
                if rev.is_empty() {
                    return;
                }
                cx.emit(HistoryToolWindowEvent::CompareFileWithLocal { rev, path: file.path.clone() });
            }
            // changes.jumpToSource (logPaneActions.ts:277): the working
            // file opens in the editor.
            ChangesJumpToSource => {
                let Some((_, file)) = self.selected_changed_file() else {
                    self.note_info("Select a changed file first", cx);
                    return;
                };
                cx.emit(HistoryToolWindowEvent::JumpToSource { path: file.path.clone() });
            }
            // changes.openRepositoryVersion (logPaneActions.ts:288): the
            // file as it exists after the change — shell side.
            ChangesOpenRepositoryVersion => {
                let Some((row, file)) = self.selected_changed_file() else {
                    self.note_info("Select a changed file first", cx);
                    return;
                };
                if file.kind == ide_vcs::ChangeKind::Deleted {
                    return;
                }
                cx.emit(HistoryToolWindowEvent::OpenRepositoryVersion {
                    commit_id: row.id.clone(),
                    path: file.path.clone(),
                });
            }
            // changes.createPatch / copyPatch (logPaneActions.ts:305/316):
            // logPatchRanges' Revisions patch of the file's change;
            // copyPatch writes it to the clipboard, createPatch opens the
            // shell's patch flow (clipboard here too — no save dialog yet,
            // declared in the report).
            ChangesCreatePatch | ChangesCopyPatch => {
                let Some((row, file)) = self.selected_changed_file() else {
                    self.note_info("Select a changed file first", cx);
                    return;
                };
                self.create_revision_patch(row, file, cx);
            }
            // changes.getFromRevision (logPaneActions.ts:327): the
            // working file takes its content after the change — confirm
            // dialog, then the file write flow.
            ChangesGetFromRevision => {
                let Some((row, file)) = self.selected_changed_file() else {
                    self.note_info("Select a changed file first", cx);
                    return;
                };
                self.open_dialog(
                    HistoryDialog::GetFromRevisionConfirm {
                        commit_id: row.id.clone(),
                        path: file.path.clone(),
                        deleted: file.kind == ide_vcs::ChangeKind::Deleted,
                    },
                    window,
                    cx,
                );
            }
            // changes.apply (logPaneActions.ts:335): the file's change as
            // a Revisions patch applied to the working tree.
            ChangesApply => {
                let Some((row, file)) = self.selected_changed_file() else {
                    self.note_info("Select a changed file first", cx);
                    return;
                };
                self.apply_selected_change(row, file, cx);
            }
            // changes.extract (logPaneActions.ts:344): confirm + message
            // dialog, then `vcs_extract_commit_changes`.
            ChangesExtract => {
                let Some((row, file)) = self.selected_changed_file() else {
                    self.note_info("Select a changed file first", cx);
                    return;
                };
                self.open_dialog(
                    HistoryDialog::ExtractChangesConfirm {
                        commit_id: row.id.clone(),
                        path: file.path.clone(),
                        old_path: file.old_path.clone(),
                        parent: row.parents.first().cloned(),
                    },
                    window,
                    cx,
                );
            }
            // changes.drop (logPaneActions.ts:352): confirm, then the
            // DropCommitChanges rewrite op over the file's paths.
            ChangesDrop => {
                let Some((row, file)) = self.selected_changed_file() else {
                    self.note_info("Select a changed file first", cx);
                    return;
                };
                self.open_dialog(
                    HistoryDialog::DropChangesConfirm {
                        commit_id: row.id.clone(),
                        path: file.path.clone(),
                        old_path: file.old_path.clone(),
                        parent: row.parents.first().cloned(),
                    },
                    window,
                    cx,
                );
            }
            // changes.revert (logPaneActions.ts:360): the reverse of the
            // commit's change filtered to the file, applied to the
            // working tree.
            ChangesRevert => {
                let Some((row, file)) = self.selected_changed_file() else {
                    self.note_info("Select a changed file first", cx);
                    return;
                };
                self.revert_selected_change(row, file, cx);
            }
        }
    }

    /// The selected commit's selected changed file: the selected row's
    /// cached files, first file unless a file row is selected.
    fn selected_changed_file(&self) -> Option<(CommitRow, ChangedFileRow)> {
        let row = self.selected_row()?;
        let files = row.files.as_ref()?;
        let file = files.get(self.selected_file.unwrap_or(0))?.clone();
        Some((row, file))
    }

    /// An info notice through the catalogs.
    fn note_info(&mut self, key: &str, cx: &mut gpui_kit::Context<Self>) {
        crate::notifications::notify(
            crate::notifications::NotificationLevel::Info,
            &i18n::text_catalogs(cx).tx(key, &[]),
            None,
        );
        cx.notify();
    }

    /// The pane's text filter takes focus (focusLogTextFilter).
    fn focus_log_text_filter(&mut self, window: &mut Window, cx: &mut gpui_kit::Context<Self>) {
        self.filter_input.update(cx, |state, cx| state.focus(window, cx));
    }

    /// `vcs_branches` into the pane rows (BranchesPanel's list load).
    pub(crate) fn load_branch_pane(&mut self, host: &Arc<ide_host::Host>, cx: &mut gpui_kit::Context<Self>) {
        let host = host.clone();
        self._depth_pane_load = Some(cx.spawn(async move |this, cx| {
            let result = ops::branches(&host).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.branch_pane_rows = result.unwrap_or_default().iter().map(branch_pane_row).collect();
                this.set_log_tab_branch_from_pane();
                cx.notify();
            });
        }));
    }

    /// vcs.log.branches.navigate (logPaneActions.ts:225): the branch's
    /// tip seeks the log; a branch not in `vcs_branches` warns like TS's
    /// goToRef notice.
    fn navigate_to_branch(&mut self, branch: String, cx: &mut gpui_kit::Context<Self>) {
        // The pane rows already carry each branch's tip (vcs_branches);
        // no extra op needed.
        let Some(row) = self.branch_pane_rows.iter().find(|r| r.name == branch) else {
            let title = i18n::text_catalogs(cx).tx("'{ref}' was not found in the log", &[("ref", branch.as_str())]);
            crate::notifications::notify(crate::notifications::NotificationLevel::Warning, &title, None);
            cx.notify();
            return;
        };
        let tip = row.tip.clone();
        self._depth_nav = Some(cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.go_to_revision(tip, cx);
                cx.notify();
            });
        }));
    }

    /// vcs.log.branches.delete's confirm run: `vcs_delete_branch`
    /// (deleteBranches' local arm), notice + pane reload on success.
    pub fn run_delete_pane_branch(&mut self, branch: String, cx: &mut gpui_kit::Context<Self>) {
        if self._depth_op.is_some() {
            return;
        }
        let host = ipc::host(cx);
        self._depth_op = Some(cx.spawn(async move |this, cx| {
            let result = ops::delete_branch(&host, branch).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._depth_op = None;
                match result {
                    Ok(_) => {
                        crate::notifications::notify(
                            crate::notifications::NotificationLevel::Info,
                            &i18n::text_catalogs(cx).tx("Branch deleted", &[]),
                            None,
                        );
                        if this.log_options.show_branches {
                            let host = ipc::host(cx);
                            this.load_branch_pane(&host, cx);
                        }
                        this.refresh(cx);
                    }
                    Err(e) => this.note_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// vcs.log.checkoutRevision's confirm run: checkoutDetached
    /// (branchOps.ts:301) — `vcs_checkout` with no create; the outcome's
    /// local-changes refusal surfaces as the honest warning.
    pub fn run_checkout_revision(&mut self, revision: String, cx: &mut gpui_kit::Context<Self>) {
        if self._depth_op.is_some() {
            return;
        }
        let host = ipc::host(cx);
        self._depth_op = Some(cx.spawn(async move |this, cx| {
            let result = ops::checkout_revision(&host, revision).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._depth_op = None;
                match result {
                    Ok(outcome) => {
                        this.note_checkout_outcome(&outcome, cx);
                        this.refresh(cx);
                    }
                    Err(e) => this.note_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// checkoutDetached's outcome notice: Done checks out, LocalChanges
    /// refuses with the file list (CheckoutOutcome's arms).
    fn note_checkout_outcome(&mut self, outcome: &ide_vcs::CheckoutOutcome, cx: &mut gpui_kit::Context<Self>) {
        use ide_vcs::CheckoutOutcome;
        let (level, title) = match outcome {
            CheckoutOutcome::Done => {
                (crate::notifications::NotificationLevel::Info, i18n::text_catalogs(cx).tx("Checked out revision", &[]))
            }
            CheckoutOutcome::LocalChanges { files } => (
                crate::notifications::NotificationLevel::Warning,
                i18n::text_catalogs(cx)
                    .tx("Your local changes to the following files would be overwritten by checkout", &[])
                    .replace("{}", &files.join(", ")),
            ),
            _ => return,
        };
        crate::notifications::notify(level, &title, None);
        cx.notify();
    }

    /// vcs.log.changes.getFromRevision's confirm run
    /// (getFilesFromRevision, logChanges.ts:396): the working file takes
    /// the revision content (created when missing); a deleted-in-commit
    /// file is removed from the working tree.
    pub fn run_get_from_revision(
        &mut self,
        commit_id: String,
        path: String,
        deleted: bool,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        if self._depth_op.is_some() {
            return;
        }
        let host = ipc::host(cx);
        self._depth_op = Some(cx.spawn(async move |this, cx| {
            let result = ops::get_file_from_revision(&host, commit_id, path.into(), deleted).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._depth_op = None;
                match result {
                    Ok(()) => {
                        crate::notifications::notify(
                            crate::notifications::NotificationLevel::Info,
                            &i18n::text_catalogs(cx).tx("Got 1 file from revision", &[]),
                            None,
                        );
                        this.refresh(cx);
                    }
                    Err(e) => this.note_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// vcs.log.changes.apply (applySelectedChanges, logChanges.ts:481):
    /// the file's change as a Revisions patch (before = parent, after =
    /// commit) applied to the working tree.
    fn apply_selected_change(&mut self, row: CommitRow, file: ChangedFileRow, cx: &mut gpui_kit::Context<Self>) {
        let (before, after) = revision_patch_range(&row, &file);
        self.run_file_patch(before, after, file.path.clone(), "Changes applied", "Nothing to apply", cx);
    }

    /// vcs.log.changes.revert (revertSelectedChanges, logChanges.ts:434):
    /// the reverse of the commit's change filtered to the file's paths,
    /// applied to the working tree.
    fn revert_selected_change(&mut self, row: CommitRow, file: ChangedFileRow, cx: &mut gpui_kit::Context<Self>) {
        let paths = rewrite_paths(&file);
        if self._depth_op.is_some() {
            return;
        }
        let host = ipc::host(cx);
        self._depth_op = Some(cx.spawn(async move |this, cx| {
            let result = ops::revert_file_change(&host, row.id.clone(), paths).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._depth_op = None;
                match result {
                    Ok(()) => {
                        crate::notifications::notify(
                            crate::notifications::NotificationLevel::Info,
                            &i18n::text_catalogs(cx).tx("Changes reverted", &[]),
                            None,
                        );
                        this.refresh(cx);
                    }
                    Err(e) => this.note_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// The shared patch-apply flow for changes.apply: create the
    /// Revisions patch, apply it, notice.
    fn run_file_patch(
        &mut self,
        before: String,
        after: String,
        path: String,
        success_key: &str,
        empty_key: &str,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        if self._depth_op.is_some() {
            return;
        }
        let host = ipc::host(cx);
        let success_key = success_key.to_string();
        let empty_key = empty_key.to_string();
        self._depth_op = Some(cx.spawn(async move |this, cx| {
            let result = ops::apply_revision_patch(&host, before, after, path).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._depth_op = None;
                match result {
                    Ok(applied) if applied => {
                        crate::notifications::notify(
                            crate::notifications::NotificationLevel::Info,
                            &i18n::text_catalogs(cx).tx(&success_key, &[]),
                            None,
                        );
                        this.refresh(cx);
                    }
                    Ok(_) => this.note_failure(&i18n::text_catalogs(cx).tx(&empty_key, &[]), cx),
                    Err(e) => this.note_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// vcs.log.createPatch (showCreatePatchForCommits, patches.tsx): the
    /// commit's patch copied to the clipboard — the shell has no patch
    /// save dialog yet, so both patch ids copy (declared in the report).
    fn create_commit_patch(&mut self, row: CommitRow, cx: &mut gpui_kit::Context<Self>) {
        if self._depth_op.is_some() {
            return;
        }
        let host = ipc::host(cx);
        self._depth_op = Some(cx.spawn(async move |this, cx| {
            let result = ops::commit_patch(&host, vec![row.id]).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._depth_op = None;
                match result {
                    Ok(patch) if !patch.trim().is_empty() => {
                        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(patch));
                        crate::notifications::notify(
                            crate::notifications::NotificationLevel::Info,
                            &i18n::text_catalogs(cx).tx("Patch copied to the clipboard", &[]),
                            None,
                        );
                    }
                    Ok(_) => this.note_failure(&i18n::text_catalogs(cx).tx("Nothing to create a patch from", &[]), cx),
                    Err(e) => this.note_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// vcs.log.changes.createPatch / copyPatch (logPatchRanges →
    /// Create Patch): the file's change as a Revisions patch on the
    /// clipboard.
    fn create_revision_patch(&mut self, row: CommitRow, file: ChangedFileRow, cx: &mut gpui_kit::Context<Self>) {
        let (before, after) = revision_patch_range(&row, &file);
        if self._depth_op.is_some() {
            return;
        }
        let host = ipc::host(cx);
        self._depth_op = Some(cx.spawn(async move |this, cx| {
            let result = ops::revision_patch(&host, before, after, file.path).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._depth_op = None;
                match result {
                    Ok(patch) if !patch.trim().is_empty() => {
                        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(patch));
                        crate::notifications::notify(
                            crate::notifications::NotificationLevel::Info,
                            &i18n::text_catalogs(cx).tx("Patch copied to the clipboard", &[]),
                            None,
                        );
                    }
                    Ok(_) => this.note_failure(&i18n::text_catalogs(cx).tx("Nothing to create a patch from", &[]), cx),
                    Err(e) => this.note_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// vcs.log.changes.extract / drop's confirm run
    /// (extractSelectedChanges / dropSelectedChanges, rebase.tsx): the
    /// rewrite op over the file's paths; extract takes the new commit's
    /// message from the dialog's field, drop carries none.
    pub fn run_rewrite_file_changes(&mut self, dialog: HistoryDialog, cx: &mut gpui_kit::Context<Self>) {
        let (commit, parent, paths, extract) = match dialog {
            HistoryDialog::ExtractChangesConfirm { commit_id, parent, path, old_path, .. } => {
                let file = ChangedFileRow { path, old_path, kind: ide_vcs::ChangeKind::Modified };
                (commit_id, parent, rewrite_paths(&file), true)
            }
            HistoryDialog::DropChangesConfirm { commit_id, parent, path, old_path } => {
                let file = ChangedFileRow { path, old_path, kind: ide_vcs::ChangeKind::Modified };
                (commit_id, parent, rewrite_paths(&file), false)
            }
            _ => return,
        };
        if self._depth_op.is_some() {
            return;
        }
        // The message: extract keeps the commit's summary as the new
        // commit's starting message (TS prompts to edit it; the port has
        // no message prompt in the dialog yet, the summary stands in —
        // declared in the report).
        let message = self.selected_row().map(|row| row.summary.clone()).unwrap_or_default();
        let host = ipc::host(cx);
        self._depth_op = Some(cx.spawn(async move |this, cx| {
            let result = ops::rewrite_file_changes(&host, commit, parent, paths, message, extract).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._depth_op = None;
                match result {
                    Ok(()) => {
                        let key = if extract {
                            "Selected changes extracted to a new commit"
                        } else {
                            "Selected changes dropped"
                        };
                        crate::notifications::notify(
                            crate::notifications::NotificationLevel::Info,
                            &i18n::text_catalogs(cx).tx(key, &[]),
                            None,
                        );
                        this.refresh(cx);
                    }
                    Err(e) => this.note_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }
}

/// The Revisions patch range for one file's change (logPatchRanges,
/// logChanges.ts:202): before = the commit's parent (EMPTY_TREE for an
/// added file), after = the commit.
fn revision_patch_range(row: &CommitRow, file: &ChangedFileRow) -> (String, String) {
    let before = if file.kind == ide_vcs::ChangeKind::Added {
        // EMPTY_TREE, the git empty-tree hash.
        "4b825dc642cb6eb9a060e54bf8d69288fbee4904".to_string()
    } else {
        row.parents.first().cloned().unwrap_or_default()
    };
    (before, row.id.clone())
}

/// selectedCommitPaths' path pair (rebase.tsx:367-376): a rename carries
/// both paths.
fn rewrite_paths(file: &ChangedFileRow) -> Vec<std::path::PathBuf> {
    let mut paths = vec![std::path::PathBuf::from(&file.path)];
    if let Some(old) = &file.old_path {
        paths.push(std::path::PathBuf::from(old));
    }
    paths
}

/// The catalog keys the depth flows use, exposed for the locale check.
pub fn depth_notice_keys() -> &'static [&'static str] {
    &[
        "No commit bookmarks yet",
        "Mnemonics are not available in this build yet",
        "Select a commit in the log first",
        "Select a changed file first",
        "Select a branch in the Branches pane first",
        "The commit has no parent to compare with",
        "'{ref}' was not found in the log",
        "Branch deleted",
        "Checked out revision",
        "Your local changes to the following files would be overwritten by checkout",
        "Got 1 file from revision",
        "Changes applied",
        "Changes reverted",
        "Nothing to apply",
        "Nothing to revert",
        "Nothing to create a patch from",
        "Patch copied to the clipboard",
        "Selected changes extracted to a new commit",
        "Selected changes dropped",
    ]
}

/// Marker to keep WindowRegistry referenced in this module's doc
/// anchors; ops.rs owns the actual calls.
#[allow(dead_code)]
fn _window_marker(cx: &App) -> Option<&'static str> {
    let _ = cx;
    Some(WindowRegistry::MAIN)
}
