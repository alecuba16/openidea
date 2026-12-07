//! The shell side of the log-depth events (slice 12): what
//! `HistoryToolWindowEvent`'s depth arms do in main.rs. Each handler is a
//! method on Shell so the subscribe_in arm stays a one-line dispatch.

use gpui_kit::gpui::{App, AppContext, Context, Window};
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::path::PathBuf;

use crate::{BottomWindow, Shell, ShellState};
use ide_gpui_shell::diff::DiffInput;
use ide_gpui_shell::diff::dialogs::{RevisionChooserEvent, RevisionChooserOverlay};
use ide_gpui_shell::notifications::{NotificationLevel, notify};

impl Shell {
    /// vcs.log.goToRef (historyActions.tsx:390): the revision chooser
    /// over `vcs_branches`; the accepted revision seeks the history pane
    /// (goToRef), the warning notice when the log does not show it. The
    /// shell reuses the diff view's RevisionChooserOverlay (the only
    /// revision-chooser surface); the accept routes to the pane instead
    /// of the chooser's file-diff path.
    pub(crate) fn run_log_go_to_ref(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        let host = ipc::host(cx);
        cx.spawn_in(window, async move |this, cx| {
            let branches = ide_host::ops::vcs::vcs_branches(&host, WindowRegistry::MAIN, None).await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| {
                let branches = branches.unwrap_or_default();
                let overlay = cx.new(|cx| RevisionChooserOverlay::new(branches, window, cx));
                cx.subscribe_in(&overlay, window, |shell, _, event: &RevisionChooserEvent, window, cx| {
                    match event {
                        RevisionChooserEvent::Accepted { revision } => {
                            shell.go_to_ref_overlay = None;
                            shell.seek_history_to(revision.clone(), cx);
                        }
                        RevisionChooserEvent::Closed => {
                            shell.go_to_ref_overlay = None;
                            shell.focus_editor_after_overlay(window, cx);
                        }
                    }
                    cx.notify();
                })
                .detach();
                overlay.update(cx, |overlay, cx| overlay.focus_input(window, cx));
                shell.go_to_ref_overlay = Some(overlay);
                cx.notify();
            });
        })
        .detach();
    }

    /// The chooser's accepted revision seeks the history pane (goToRef:
    /// found in the loaded rows = select, else the seek reload; a miss
    /// warns like TS's `'rev' was not found in the log`).
    fn seek_history_to(&mut self, revision: String, cx: &mut Context<Shell>) {
        if let ShellState::Ready { history, .. } = &self.state {
            let history = history.clone();
            history.update(cx, |history, cx| history.go_to_revision_public(revision, cx));
        }
    }

    /// vcs.log.openExternal (historyActions.tsx:384, RevisionBrowser.tsx:33):
    /// the OS folder picker ("Open Git Log"), then `vcs_open_external_log`
    /// on the picked path. The shell has no external-log tab kind yet; the
    /// op runs (the host registers the log index) and the honest notice
    /// replaces the reference's openLogTab surface, declared in the
    /// report.
    pub(crate) fn run_log_open_external(&mut self, _window: &mut Window, cx: &mut Context<Shell>) {
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let result = ide_host::ops::vcs::vcs_open_external_log(&host, WindowRegistry::MAIN, path).await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                let (level, key) = match &result {
                    Ok(_) => (NotificationLevel::Info, "Git log opened for the selected folder"),
                    Err(_) => (NotificationLevel::Error, "Could not open Git log"),
                };
                notify(level, &ide_gpui::platform::i18n::text_catalogs(cx).tx(key, &[]), None);
                shell.refresh_notifications(cx);
            });
        })
        .detach();
    }

    /// vcs.log.showBranches' Git tool-window nudge
    /// (toolWindowService().show("git", true), logPaneActions.ts:151).
    pub(crate) fn run_show_git_tool_window(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        self.activate_bottom_window(BottomWindow::Git, window, cx);
    }

    /// vcs.log.maximizeCommitMessage (historyActions.tsx:439,
    /// CommitMessage.tsx:162): the commit message dialog over the selected
    /// row. The shell has no read-only text dialog yet; the message opens
    /// in the diff view as a titled text view (the honest read-only
    /// surface, declared in the report).
    pub(crate) fn run_maximize_commit_message(
        &mut self,
        message: String,
        summary: String,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let input = DiffInput::compare_texts_titled(
            String::new(),
            message,
            None,
            ide_gpui::platform::i18n::text_catalogs(cx)
                .tx("Commit Message: {summary}", &[("summary", summary.as_str())]),
        );
        self.open_diff_input(input, window, cx);
    }

    /// vcs.log.checkoutBranch (historyActions.tsx:480): checkoutBranch —
    /// `vcs_checkout` (no create) for the branch (branchOps.ts:180's
    /// outcome handling condensed to notices).
    pub(crate) fn run_log_checkout_branch(&mut self, branch: String, _window: &mut Window, cx: &mut Context<Shell>) {
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let result =
                ide_host::ops::vcs::vcs_checkout(&host, WindowRegistry::MAIN, None, branch, false, None, None).await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                use ide_vcs::CheckoutOutcome;
                let (level, key) = match &result {
                    Ok(CheckoutOutcome::Done) => (NotificationLevel::Info, "Checked out revision"),
                    Ok(CheckoutOutcome::LocalChanges { .. }) => (
                        NotificationLevel::Warning,
                        "Your local changes to the following files would be overwritten by checkout",
                    ),
                    _ => (NotificationLevel::Error, "Checkout failed"),
                };
                notify(level, &ide_gpui::platform::i18n::text_catalogs(cx).tx(key, &[]), None);
                if let ShellState::Ready { history, .. } = &shell.state {
                    let history = history.clone();
                    history.update(cx, |history, cx| history.refresh_public(cx));
                }
                shell.refresh_notifications(cx);
            });
        })
        .detach();
    }

    /// vcs.log.compareWithLocal (historyActions.tsx:493,
    /// showCompareWithLocal): the commit's tree vs the working tree —
    /// `vcs_diff_revisions` lists the changed files, the shell opens the
    /// first pair as the titled diff (the honest single-diff surface of
    /// the reference's multi-file diff window, declared in the report).
    pub(crate) fn run_compare_with_local(
        &mut self,
        commit_id: String,
        short_id: String,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let host = ipc::host(cx);
        cx.spawn_in(window, async move |this, cx| {
            let files = ide_host::ops::vcs::vcs_diff_revisions(
                &host,
                WindowRegistry::MAIN,
                None,
                commit_id.clone(),
                "HEAD".to_string(),
            )
            .await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match files {
                Ok(files) if !files.is_empty() => {
                    let first = &files[0];
                    let path = PathBuf::from(&first.path);
                    shell.open_rev_worktree_diff_pair(path, commit_id.clone(), short_id.clone(), window, cx);
                }
                Ok(_) => {
                    notify(
                        NotificationLevel::Info,
                        &ide_gpui::platform::i18n::text_catalogs(cx).tx("No differences to the working tree", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
                Err(e) => {
                    notify(NotificationLevel::Error, &e.to_string(), None);
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
    }

    /// vcs.log.compareVersions (historyActions.tsx:516): two revisions'
    /// diff — the file list over `vcs_diff_revisions`, the first pair
    /// opened as the titled diff (the same declared single-diff surface).
    pub(crate) fn run_compare_versions(
        &mut self,
        older: String,
        newer: String,
        short: String,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let host = ipc::host(cx);
        cx.spawn_in(window, async move |this, cx| {
            let files =
                ide_host::ops::vcs::vcs_diff_revisions(&host, WindowRegistry::MAIN, None, older.clone(), newer.clone())
                    .await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match files {
                Ok(files) if !files.is_empty() => {
                    let first = &files[0];
                    let path = PathBuf::from(&first.path);
                    shell.open_rev_pair_diff(path, older.clone(), newer.clone(), short.clone(), window, cx);
                }
                Ok(_) => {
                    notify(
                        NotificationLevel::Info,
                        &ide_gpui::platform::i18n::text_catalogs(cx).tx("No differences between the versions", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
                Err(e) => {
                    notify(NotificationLevel::Error, &e.to_string(), None);
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
    }

    /// The rev-vs-worktree pair titled with the commit short id
    /// (open_rev_worktree_diff's shape, the log-depth title).
    fn open_rev_worktree_diff_pair(
        &mut self,
        path: PathBuf,
        revision: String,
        short_id: String,
        _window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let host = ipc::host(cx);
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let title = ide_gpui::platform::i18n::text_catalogs(cx)
            .tx("{file} ({left} <-> Local)", &[("file", file_name.as_str()), ("left", short_id.as_str())]);
        cx.spawn(async move |this, cx| {
            let rev = ide_host::ops::vcs::vcs_file_at(&host, WindowRegistry::MAIN, path.clone(), Some(revision)).await;
            let worktree = ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, path.clone()).await;
            let _ = this.update_in(cx, move |shell: &mut Shell, window, cx| match (rev, worktree) {
                (Ok(Some(before)), Ok(after)) => {
                    let input = DiffInput::compare_texts_titled(before, after, None, title);
                    shell.open_diff_input(input, window, cx);
                }
                _ => {
                    notify(
                        NotificationLevel::Error,
                        &ide_gpui::platform::i18n::text_catalogs(cx).tx("Cannot read the file for the diff", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
    }

    /// The file at two revisions (compareVersions' pair).
    fn open_rev_pair_diff(
        &mut self,
        path: PathBuf,
        older: String,
        newer: String,
        short: String,
        _window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let host = ipc::host(cx);
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let title = ide_gpui::platform::i18n::text_catalogs(cx).tx(
            "{file} ({older} <-> {newer})",
            &[("file", file_name.as_str()), ("older", older.as_str()), ("newer", short.as_str())],
        );
        cx.spawn(async move |this, cx| {
            let left = ide_host::ops::vcs::vcs_file_at(&host, WindowRegistry::MAIN, path.clone(), Some(older)).await;
            let right = ide_host::ops::vcs::vcs_file_at(&host, WindowRegistry::MAIN, path.clone(), Some(newer)).await;
            let _ = this.update_in(cx, move |shell: &mut Shell, window, cx| match (left, right) {
                (Ok(before), Ok(after)) => {
                    let input = DiffInput::compare_texts_titled(
                        before.unwrap_or_default(),
                        after.unwrap_or_default(),
                        None,
                        title,
                    );
                    shell.open_diff_input(input, window, cx);
                }
                _ => {
                    notify(
                        NotificationLevel::Error,
                        &ide_gpui::platform::i18n::text_catalogs(cx).tx("Cannot read the file for the diff", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
    }

    /// vcs.log.changes.compareWithLocal / compareBeforeWithLocal
    /// (logPaneActions.ts:261/269, compareChangesWithLocal): the file at
    /// the revision vs its working copy.
    pub(crate) fn run_compare_file_with_local(
        &mut self,
        rev: String,
        path: String,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let full = self.history_file_path(&path, cx);
        let short: String = rev.chars().take(8).collect();
        self.open_rev_worktree_diff_pair(full, rev, short, window, cx);
    }

    /// vcs.log.changes.jumpToSource (logPaneActions.ts:277,
    /// openChangeSource): the working file opens in the editor.
    pub(crate) fn run_jump_to_source(&mut self, path: String, window: &mut Window, cx: &mut Context<Shell>) {
        let full = self.history_file_path(&path, cx);
        self.open_editor(full, window, cx);
    }

    /// vcs.log.changes.openRepositoryVersion (logPaneActions.ts:288) and
    /// vcs.log.showFileAtRevision (historyActions.tsx:501),
    /// openRevisionFile: the file as it exists at the commit opens in the
    /// diff view as a titled read-only text view (the shell has no
    /// git-revision tab kind yet, declared in the report).
    pub(crate) fn run_open_repository_version(
        &mut self,
        commit_id: String,
        path: String,
        _window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let full = self.history_file_path(&path, cx);
        let host = ipc::host(cx);
        let file_name = full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let short: String = commit_id.chars().take(8).collect();
        let title = ide_gpui::platform::i18n::text_catalogs(cx)
            .tx("{file} at {rev}", &[("file", file_name.as_str()), ("rev", short.as_str())]);
        cx.spawn(async move |this, cx| {
            let rev = ide_host::ops::vcs::vcs_file_at(&host, WindowRegistry::MAIN, full, Some(commit_id)).await;
            let _ = this.update_in(cx, move |shell: &mut Shell, window, cx| match rev {
                Ok(Some(text)) => {
                    let input = DiffInput::compare_texts_titled(String::new(), text, None, title);
                    shell.open_diff_input(input, window, cx);
                }
                Ok(None) => {
                    notify(
                        NotificationLevel::Info,
                        &ide_gpui::platform::i18n::text_catalogs(cx)
                            .tx("The file does not exist at that revision", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
                Err(e) => {
                    notify(NotificationLevel::Error, &e.to_string(), None);
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
    }

    /// The history pane's repo-relative path joined to the project root
    /// (the OpenCommitFileDiff arm's join, main.rs:762).
    fn history_file_path(&self, path: &str, cx: &App) -> PathBuf {
        let joined =
            ipc::host(cx).project(WindowRegistry::MAIN).map(|project| project.root.join(path)).unwrap_or_default();
        if joined.as_os_str().is_empty() { PathBuf::from(path) } else { joined }
    }

    /// vcs.log.newBranch (historyActions.tsx:638, newBranch) and
    /// vcs.log.branches.new (logPaneActions.ts:176): the branches popup's
    /// create form. The form seeds from a branch row; a commit start
    /// needs the form's `from` field which does not exist yet — the
    /// plain create form opens (declared in the report).
    pub(crate) fn run_new_branch_from(&mut self, _start: String, window: &mut Window, cx: &mut Context<Shell>) {
        self.open_branches_popup_inner(true, window, cx);
    }

    /// vcs.log.newTag (historyActions.tsx:667, newTagOn): the tags
    /// overlay's create form preset with the commit — the overlay's own
    /// open_create plus the commit field's value (uitest_set_commit is
    /// the only public setter, its body is the preset).
    pub(crate) fn run_new_tag_on(&mut self, commit: String, window: &mut Window, cx: &mut Context<Shell>) {
        self.open_tags(true, window, cx);
        if let Some(overlay) = self.tags_overlay.clone() {
            overlay.update(cx, |overlay, cx| overlay.uitest_set_commit(&commit, window, cx));
        }
    }
}
