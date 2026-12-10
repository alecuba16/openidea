//! VCS Changes tool window: the CommitView changes-list slice of the React UI.
//! Branch header, grouped change rows with kind badges, rename indicators, and
//! `OpenFile` events for the shell to route, plus the commit half: inclusion
//! checkboxes (CommitView.tsx) over the status rows, a commit message box and
//! the Commit button (`vcs_commit`). Amend, staging actions, diffs and
//! Commit and Push are non-goals.

pub mod amend_target;
pub mod blame;
pub mod branch_compare;
pub mod branch_rebase;
pub mod branches;
pub mod changelists;
pub mod clone;
pub mod commit;
pub mod compare;
pub mod file_revision_chooser;
pub mod git_extras;
pub mod merge;
pub mod operations;
pub mod patch;
pub mod rebase_editor;
pub mod remote;
pub mod remotes_edit;
pub mod reset;
pub mod shelf;
pub mod stashes;
pub mod svn;
pub mod sync;
pub mod tags;
pub mod unavailable;
pub mod web_links;
pub mod worktrees;

use crate::actions;
use crate::diff::DiffSource;
use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{
    Enter, Input, InputEvent, MoveDown, MoveEnd, MoveHome, MovePageDown, MovePageUp, MoveUp, Textarea, TextareaState,
};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, Sizable, checkbox::Checkbox};
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{Entity, Hsla, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{IdeEvent, RequestId};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use commit::{Check, CommitPlan, CommitResult, CommitSettings, TrailerAuthorSuggestion, TrailerQuery};

use crate::workbench::statusbar::{BranchState, collect_branch};

/// Result row height, --h-row (tokens.css:354, common.module.css:194 commitRow).
pub const ROW_HEIGHT: f32 = 24.0;

/// Which side of a row a row action targets (stage acts on the unstaged
/// side, unstage on the staged one).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ChangeSide {
    Staged,
    Unstaged,
}

/// The change kinds the changes list shows, mirroring ide-vcs::ChangeKind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Ignored,
    Conflicted,
}

impl From<ide_vcs::ChangeKind> for ChangeKind {
    fn from(kind: ide_vcs::ChangeKind) -> Self {
        match kind {
            ide_vcs::ChangeKind::Added => Self::Added,
            ide_vcs::ChangeKind::Modified => Self::Modified,
            ide_vcs::ChangeKind::Deleted => Self::Deleted,
            ide_vcs::ChangeKind::Renamed => Self::Renamed,
            ide_vcs::ChangeKind::Untracked => Self::Untracked,
            ide_vcs::ChangeKind::Ignored => Self::Ignored,
            ide_vcs::ChangeKind::Conflicted => Self::Conflicted,
        }
    }
}

/// One change kind's badge: the single-letter IDEA marker and its colour token
/// (KIND_COLOR, model.ts): modified and renamed share --vcs-modified, added
/// --vcs-added, deleted --vcs-deleted, untracked --vcs-untracked, ignored
/// --vcs-ignored, conflicts --vcs-conflict.
impl ChangeKind {
    /// The theme token the React UI paints this kind with, exact tokens.css values.
    pub fn token(self, theme: &IslandsTheme) -> gpui_kit::Hsla {
        match self {
            Self::Modified | Self::Renamed => theme.palette.vcs_modified,
            Self::Added => theme.palette.vcs_added,
            Self::Deleted => theme.palette.vcs_deleted,
            Self::Untracked => theme.palette.vcs_untracked,
            Self::Ignored => theme.palette.vcs_ignored,
            Self::Conflicted => theme.palette.vcs_conflict,
        }
    }

    /// IDEA's badge letter for the change.
    pub fn badge(self) -> &'static str {
        match self {
            Self::Added => "A",
            Self::Modified => "M",
            Self::Deleted => "D",
            Self::Renamed => "R",
            Self::Untracked => "U",
            Self::Ignored => "I",
            Self::Conflicted => "C",
        }
    }

    /// The full name, for tooltips and tests (KIND_LABEL, model.ts).
    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Modified => "Modified",
            Self::Deleted => "Deleted",
            Self::Renamed => "Renamed",
            Self::Untracked => "Unversioned",
            Self::Ignored => "Ignored",
            Self::Conflicted => "Merge conflict",
        }
    }
}

/// One changed file, the row data the UI renders. Plain data, unit-testable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub path: PathBuf,
    pub rel_path: String,
    pub staged: Option<ChangeKind>,
    pub unstaged: Option<ChangeKind>,
    pub renamed_from: Option<String>,
}

impl FileRow {
    /// What the file looks like in the change list, one kind per file
    /// (effectiveKind, model.ts): conflicts win, then untracked/ignored, a
    /// staged addition stays added, deletions, renames, else modified.
    pub fn effective_kind(&self) -> Option<ChangeKind> {
        let (staged, unstaged) = (self.staged, self.unstaged);
        if staged == Some(ChangeKind::Conflicted) || unstaged == Some(ChangeKind::Conflicted) {
            return Some(ChangeKind::Conflicted);
        }
        if unstaged == Some(ChangeKind::Untracked) {
            return Some(staged.unwrap_or(ChangeKind::Untracked));
        }
        if unstaged == Some(ChangeKind::Ignored) {
            return Some(ChangeKind::Ignored);
        }
        if staged == Some(ChangeKind::Added) {
            // Added to the index, then deleted from disk: nothing against HEAD.
            return if unstaged == Some(ChangeKind::Deleted) { None } else { Some(ChangeKind::Added) };
        }
        if unstaged == Some(ChangeKind::Deleted) || staged == Some(ChangeKind::Deleted) {
            return Some(ChangeKind::Deleted);
        }
        if staged == Some(ChangeKind::Renamed) {
            return Some(ChangeKind::Renamed);
        }
        if staged.is_some() || unstaged.is_some() {
            return Some(ChangeKind::Modified);
        }
        None
    }

    /// The change group the row belongs to (groupOf, changes.ts): ignored
    /// files are not listed at all.
    pub fn group(&self) -> Option<Group> {
        match self.effective_kind() {
            None | Some(ChangeKind::Ignored) => None,
            Some(ChangeKind::Conflicted) => Some(Group::Conflicts),
            Some(ChangeKind::Untracked) => Some(Group::Unversioned),
            Some(_) => Some(Group::Changes),
        }
    }

    /// The file name shown as the row label.
    pub fn name(&self) -> &str {
        self.rel_path.rsplit('/').next().unwrap_or(&self.rel_path)
    }

    /// The directory shown as the row detail (empty for root-level files).
    pub fn directory(&self) -> &str {
        match self.rel_path.rsplit_once('/') {
            Some((dir, _)) => dir,
            None => "",
        }
    }

    /// The rename detail: `← old` (amendPreview.ts:36 renders the raw
    /// fragment `{old}`-free: `` `← ${file.oldPath}` ``). Raw, not catalog —
    /// the reference never routes it through t().
    pub fn rename_detail(&self) -> Option<String> {
        self.renamed_from.as_ref().map(|old| format!("← {old}"))
    }
}

/// The change groups, in the React UI's display order (KIND_ORDER, changes.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Conflicts,
    Changes,
    Unversioned,
}

impl Group {
    pub const ALL: [Self; 3] = [Self::Conflicts, Self::Changes, Self::Unversioned];

    /// The group's catalog key, the reference's GROUP_LABEL values
    /// (changes.ts): already the user-visible text, so tx() passes it
    /// through untranslated catalogs and translates it in zh.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Conflicts => "Conflicts",
            Self::Changes => "Changes",
            Self::Unversioned => "Unversioned Files",
        }
    }

    /// The group's label, tx(label_key())'s English shape; tests and ids
    /// keep the key form.
    pub fn label(self) -> &'static str {
        self.label_key()
    }
}

/// Folds rows into the display groups, in group order, files in the backend's
/// path-sorted order. Plain data, unit-testable.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChangeGroups {
    pub groups: Vec<(Group, Vec<FileRow>)>,
}

impl ChangeGroups {
    pub fn from_rows(rows: &[FileRow]) -> Self {
        let mut groups = Vec::new();
        for group in Group::ALL {
            let files: Vec<FileRow> = rows.iter().filter(|row| row.group() == Some(group)).cloned().collect();
            if !files.is_empty() {
                groups.push((group, files));
            }
        }
        Self { groups }
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    pub fn total_files(&self) -> usize {
        self.groups.iter().map(|(_, files)| files.len()).sum()
    }
}

/// What the body shows: the honest state of the last status load.
#[derive(Clone, Debug, PartialEq)]
pub enum VcsState {
    /// A `vcs_status` call is running on the host runtime.
    Loading,
    /// The status answered; `Vec` may still be empty ("No changes").
    Loaded(ChangeGroups),
    /// The project has no repository (the backend's not-a-repository refusal).
    NotRepository,
    /// The status op failed: the error message, no fake rows.
    Failed(String),
}

impl VcsState {
    /// What the status body renders when there are no rows to show: the
    /// note's (key, params) pair, rendered by the caller through the active
    /// catalogs (Pure, unit-testable without a catalog).
    pub fn empty_note_parts(&self) -> Option<(&'static str, Vec<(&'static str, String)>)> {
        match self {
            Self::Loading => Some(("Loading changes…", Vec::new())),
            Self::Loaded(groups) if groups.is_empty() => Some(("No changes", Vec::new())),
            Self::NotRepository => Some(("Not a repository", Vec::new())),
            Self::Failed(message) => Some(("Changes could not be read: {message}", vec![("message", message.clone())])),
            Self::Loaded(_) => None,
        }
    }

    /// The note through the active catalogs.
    pub fn empty_note(&self, cx: &App) -> Option<String> {
        self.empty_note_parts().map(|(key, params)| tx(cx, key, &params))
    }

    /// The groups when the status answered, for the commit plan's row walk.
    pub fn loaded_groups(&self) -> Option<&ChangeGroups> {
        match self {
            Self::Loaded(groups) => Some(groups),
            _ => None,
        }
    }

    /// Every diffable row in display order, for the shell's diff chain
    /// (set_chain takes the whole group's files): the loaded groups' rows
    /// flat-mapped in order through the shared diff_source_of routing
    /// (vcs/mod.rs, activate_row and Meta+D's rule); untracked/ignored rows
    /// carry no diff and drop out. None when the status has not answered
    /// (not Loaded), the honest empty for a shell with nothing to chain yet.
    pub fn diff_sources(&self) -> Option<Vec<DiffSource>> {
        self.loaded_groups().map(|groups| {
            groups
                .groups
                .iter()
                .flat_map(|(_, files)| files.iter())
                .filter_map(|row| diff_source_of(Some(row)))
                .collect()
        })
    }
}

/// A row's diff source, the shared routing of activate_row and Meta+D
/// (openNode, CommitView.tsx:278-287): a staged side = index vs HEAD, an
/// unstaged-only side = working tree vs index, no versioned side = None.
/// Untracked/ignored rows carry no diff: the reference's jumpToChangeSource
/// opens their source instead (CommitView.tsx:302-307).
fn diff_source_of(row: Option<&FileRow>) -> Option<DiffSource> {
    let row = row?;
    let unstaged_versioned =
        matches!(row.unstaged, Some(kind) if !matches!(kind, ChangeKind::Untracked | ChangeKind::Ignored));
    (row.staged.is_some() || unstaged_versioned)
        .then_some(DiffSource { path: row.path.clone(), staged: row.staged.is_some() })
}

/// What the tool window tells the shell about; the shell opens the file in
/// the editor like the tree's and find window's OpenFile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VcsToolWindowEvent {
    /// The refresh cycle folded its rows in: the tree's All Changed Files
    /// pane re-reads them (HeaderActions.tsx changedFiles feed).
    RowsChanged,
    OpenFile(PathBuf),
    /// The row has a staged side (CommitView.tsx:278 openNode → openVcsDiff,
    /// the commit tool window opens the diff on Enter/double-click): the
    /// shell routes this to the DiffView with the row's staging side.
    OpenDiff {
        path: PathBuf,
        staged: bool,
    },
    /// UnavailableReposBanner.tsx's Retry (refreshNow + project.refresh):
    /// the pane reloads; the shell routes the project side.
    BannerRetry,
    /// UnavailableReposBanner.tsx's Directory Mappings… (file.settings,
    /// "vcs.mappings"): the shell opens Settings on the Version Control
    /// page.
    BannerMappings,
}

impl EventEmitter<VcsToolWindowEvent> for VcsToolWindow {}

/// One accept-a-side click of the row menu's conflict entries
/// (CommitView.tsx:563-582 acceptConflictSide): `vcs_accept_conflict_side`
/// on the row's path, then the pane's refresh.
fn accept_side(
    weak: gpui_kit::WeakEntity<VcsToolWindow>,
    path: PathBuf,
    side: ide_vcs::ConflictSide,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) {
    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        let host = ipc::host(cx);
        let _ = window;
        weak.update(cx, |this, cx| {
            if this._row_action.is_some() {
                return;
            }
            let path = path.clone();
            let task = cx.spawn(async move |pane, cx| {
                let result =
                    ide_host::ops::vcs::vcs_accept_conflict_side(&host, WindowRegistry::MAIN, vec![path], side).await;
                let _ = pane.update(cx, |pane: &mut VcsToolWindow, cx| {
                    pane.finish_row_action(result.map_err(|e| e.to_string()), cx);
                });
            });
            this._row_action = Some(task);
            cx.notify();
        })
        .ok();
    }
}

/// One ignore-entry click of the row menu (CommitView.tsx:505-510:
/// vcs.ignoreShared / vcs.ignoreLocal on the row's path).
fn ignore_row(
    weak: gpui_kit::WeakEntity<VcsToolWindow>,
    path: PathBuf,
    destination: ide_vcs::IgnoreDestination,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) {
    move |_: &ClickEvent, _window: &mut Window, cx: &mut App| {
        let host = ipc::host(cx);
        weak.update(cx, |this, cx| {
            if this._row_action.is_some() {
                return;
            }
            let path = path.clone();
            let task = cx.spawn(async move |pane, cx| {
                let result =
                    ide_host::ops::vcs::vcs_add_to_ignore(&host, WindowRegistry::MAIN, vec![path], destination).await;
                let _ = pane.update(cx, |pane: &mut VcsToolWindow, cx| {
                    match result {
                        Ok(files) if files.is_empty() => {
                            crate::notifications::notify(
                                crate::notifications::NotificationLevel::Info,
                                &i18n::text_catalogs(cx).tx("Already ignored", &[]),
                                None,
                            );
                        }
                        Ok(_) => pane.refresh_now(cx),
                        Err(e) => {
                            crate::notifications::notify(
                                crate::notifications::NotificationLevel::Error,
                                &e.to_string(),
                                None,
                            );
                        }
                    }
                    cx.notify();
                });
            });
            this._row_action = Some(task);
            cx.notify();
        })
        .ok();
    }
}

/// Spawns `vcs_status` on the host runtime (never a GPUI executor thread) and
/// converts the ide-vcs rows into this module's `FileRow`s.
pub async fn load_changes(host: &Arc<ide_host::Host>) -> ide_core::IdeResult<VcsState> {
    let inner = host.clone();
    host.runtime
        .spawn(async move {
            // No repository and no working-copy backend: the not-a-repository state.
            let probe = inner.clone();
            let has_repository = inner
                .blocking(move || {
                    let project = probe.project(WindowRegistry::MAIN)?;
                    Ok(!project.repos().is_empty() || !project.backends().is_empty())
                })
                .await
                .unwrap_or(false);
            if !has_repository {
                return Ok(VcsState::NotRepository);
            }
            let statuses = ide_host::ops::vcs::vcs_status(&inner, WindowRegistry::MAIN).await?;
            let rows: Vec<FileRow> = statuses
                .iter()
                .map(|fs| FileRow {
                    path: fs.path.clone().into_path_buf(),
                    rel_path: fs.rel_path.clone(),
                    staged: fs.staged.map(ChangeKind::from),
                    unstaged: fs.unstaged.map(ChangeKind::from),
                    renamed_from: fs.renamed_from.clone(),
                })
                .collect();
            Ok(VcsState::Loaded(ChangeGroups::from_rows(&rows)))
        })
        .await
        .map_err(|e| ide_core::error::IdeError::internal(e.to_string()))?
}

/// VCS Changes tool window: branch header + refresh, grouped change rows with
/// inclusion checkboxes, commit message and Commit button, loading/empty/error
/// states, rows that open their file.
/// The rollback confirm's state (RollbackDialog, changeOps.tsx:565-740):
/// the candidate rows with per-row inclusion, the added-files delete
/// toggle, and the op's scope. Pure data, unit-testable.
#[derive(Clone, Debug, PartialEq)]
struct RollbackDialog {
    /// The files the dialog offers (rollbackCandidates), with the
    /// FileChecklist's per-row check.
    rows: Vec<(FileRow, bool)>,
    /// "Delete local copies of added files" (the reference's checkbox).
    delete_added: bool,
}

impl RollbackDialog {
    fn new(rows: Vec<FileRow>) -> Self {
        Self { rows: rows.into_iter().map(|row| (row, true)).collect(), delete_added: false }
    }

    /// The chosen rows, the dialog's `selected` set (all on by default).
    fn chosen(&self) -> Vec<FileRow> {
        self.rows.iter().filter(|(_, on)| *on).map(|(row, _)| row.clone()).collect()
    }

    /// The summary counts (RollbackDialog's added/modified/deleted spans).
    fn counts(&self) -> (usize, usize, usize) {
        let mut counts = (0, 0, 0);
        for (row, on) in &self.rows {
            if !on {
                continue;
            }
            match row.effective_kind() {
                Some(ChangeKind::Added) => counts.0 += 1,
                Some(ChangeKind::Deleted) => counts.2 += 1,
                _ => counts.1 += 1,
            }
        }
        counts
    }

    /// Whether any chosen row is added (the delete-added checkbox's gate).
    fn has_added(&self) -> bool {
        self.chosen().iter().any(|row| row.effective_kind() == Some(ChangeKind::Added))
    }
}

pub struct VcsToolWindow {
    theme: IslandsTheme,
    state: VcsState,
    branch: Option<BranchState>,
    /// BranchInfo.operation and ahead/behind of the primary repository
    /// (the widget row beside the branch name, BranchWidget.tsx).
    operation: Option<String>,
    ahead: u32,
    behind: u32,
    /// Drain task while a status load runs; holds it so it is not dropped.
    _load: Option<Task<()>>,
    /// The VcsChanged subscription; `onIdeEvent` of ipc.ts.
    _events: Option<ipc::Subscription>,
    /// Applies the refreshes the bus handler queued, on the main thread.
    _drain: Option<Task<()>>,
    /// Refreshes waiting for the drain task, filled on the main thread.
    _pending: Arc<std::sync::Mutex<u32>>,
    /// Wakes the drain when the handler queued a refresh.
    _notify: Arc<tokio::sync::Notify>,
    focus_handle: FocusHandle,
    /// Tracks the changes list scroll for the themed scrollbar overlay.
    scroll_handle: ScrollHandle,
    refresh_focus_handle: FocusHandle,
    /// Update Project toolbar button (CommitView.tsx's vcs.update), a tab
    /// stop like the refresh button beside it.
    update_focus_handle: FocusHandle,
    /// New Changelist… toolbar button (vcs.changelist.new).
    changelist_focus_handle: FocusHandle,
    /// Stashes… toolbar button (vcs.stashes).
    stashes_focus_handle: FocusHandle,
    /// The primary Commit button is a DOM Button, a tab stop in the
    /// reference (CommitView.tsx:1789-1791).
    commit_focus_handle: FocusHandle,
    /// One focus handle per rendered row, so each file is a tab stop.
    row_focus_handles: Vec<FocusHandle>,
    /// The commit message box (CommitView's textarea, Commit Message placeholder).
    message: gpui_kit::gpui::Entity<TextareaState>,
    /// Checkbox overrides on top of each row's initial check (CommitView's
    /// checks map); keyed by the row's full path.
    checks: HashMap<PathBuf, Check>,
    /// The last-activated row (the reference's selection set, CommitView.tsx:872
    /// `selected`, reduced to the honest minimum: no keyboard nav exists in
    /// this panel yet, so activation is the only selection source). Meta+D
    /// (vcs.showDiff, actions.tsx:881-917) diffs this row.
    selected_row: Option<FileRow>,
    /// The commit task while `vcs_commit` runs, so it is not dropped.
    _commit: Option<Task<()>>,
    /// The last commit's note: the file count, or the backend's error text.
    commit_note: Option<String>,
    /// The mapped repositories that are unreachable (store.ts:376-384):
    /// the banner's data, refreshed in the same cycle as the status.
    unavailable_roots: Vec<std::path::PathBuf>,
    /// Whether the note is an error (danger ink) or a success summary.
    commit_failed: bool,
    /// The panel's options (CommitOptions.tsx / commitStore.ts:44-47):
    /// Amend, Sign-off and the author fields.
    settings: CommitSettings,
    /// The Commit Checks section's toggles (CommitOptions.tsx check() over
    /// `vcs.commit.*`, read through settings_get and flipped through
    /// settings_set the reference's Global scope, setCheck CommitOptions.tsx
    /// :34-40). None while the first read is in flight.
    commit_checks: Option<ide_core::workflow_settings::CommitSettings>,
    /// The commit-checks settings read/load task, kept so it is not dropped.
    _commit_checks_load: Option<Task<()>>,
    /// The message typed before Amend replaced it (amendData.before,
    /// commitStore.ts:409-411), restored on uncheck.
    draft_message: String,
    /// HEAD's message while Amend is on (amendData.amend).
    amend_head_message: String,
    /// The amend preview: HEAD's id/summary while Amend is on (setAmend's
    /// vcsLog read, commitStore.ts:470+); the loading state is the empty box.
    amend_preview: Option<commit::AmendPreview>,
    /// The chosen amend target (amendTarget, commitStore.ts:46): the
    /// earlier commit Amend rewrites, with the head snapshot taken when it
    /// was chosen (EarlierAmend). None = plain HEAD amend.
    amend_target: Option<amend_target::EarlierAmend>,
    /// The last amend-target list load (loadAmendTargets' answer), kept for
    /// the choice resolution while the picker is open.
    amend_targets_cache: Option<amend_target::LoadedTargets>,
    /// The amend-target picker while it is open (AmendTargetMenu's Popup).
    amend_picker: Option<Entity<amend_target::AmendPickerOverlay>>,
    /// The target-list load while the picker is open, so it is not dropped.
    _amend_targets: Option<Task<()>>,
    /// The amend-conflict recovery offer while it stands (offerAmendRecovery,
    /// changeOps.tsx:84-104): the prepared commit id; the shell's
    /// notification surface carries no action buttons, so the offer is a
    /// row in the amend strip instead of a notification action.
    amend_recovery: Option<String>,
    /// The author-input tasks' home; inputs are read at commit time.
    author_input: gpui_kit::gpui::Entity<gpui_kit::component::input::InputState>,
    author_date_input: gpui_kit::gpui::Entity<gpui_kit::component::input::InputState>,
    /// Whether the before-commit checks' problems are shown and hold the
    /// commit (checkResult, CommitCheckSummary): the next Commit press with
    /// errors acts as the reference's Commit Anyway (changeOps.tsx:318-320
    /// `onlyChecks || !previous?.blocked`).
    checks_result: Option<Vec<commit::CommitProblem>>,
    /// True after the user pressed Commit through errors once (Commit Anyway).
    committed_anyway: bool,
    _amend_load: Option<Task<()>>,
    /// The trailer completion over the message box (CommitTrailerCompletion
    /// .tsx): the active query (trailerAuthorQuery's context plus the
    /// message it was computed on), or None when closed. The matched
    /// message guards against a stale query after the text moved on.
    trailer_query: Option<(TrailerQuery, String)>,
    /// The authors the completion suggests (fetchLogUsers over
    /// vcs_log_users): the history's `Name <email>` list.
    trailer_authors: Vec<String>,
    /// The completion list's highlighted row (the List's activeIndex).
    trailer_selected: usize,
    /// The authors fetch while the popup is open, kept so it is not dropped.
    _trailer_load: Option<Task<()>>,
    /// The history rows of committed messages (messageHistory, commitStore.ts
    /// :272-280, localStorage in the reference): most recent first, capped at
    /// the reference's 20. In-memory this round like the reference's session
    /// list; remember_message feeds it after every commit.
    message_history: Vec<String>,
    /// The recent-messages picker over the message box (CommitMessageField's
    /// history Popup, CommitView.tsx:1662-1710): index of the open row, or
    /// the picker's closed flag per render.
    history_open: bool,
    history_selected: usize,
    /// The vcs_watch_commit_messages watch while the picker is open: the
    /// request id to cancel on close (commitStore.ts:679 stopMessages), the
    /// spawned call kept alive until it ends.
    history_watch: Option<RequestId>,
    _history_load: Option<Task<()>>,
    /// The row-action task while stage/unstage/discard runs, so it is not
    /// dropped (runOp's one-at-a-time busy gate).
    _row_action: Option<Task<()>>,
    /// The last row action's result note: the op name on success, the error
    /// text on failure (runOp's notification folded into the panel).
    row_note: Option<String>,
    row_failed: bool,
    /// The rollback confirm's rows (showRollbackDialog's file checklist,
    /// RollbackDialog, changeOps.tsx:565+): staged rows of files to roll back.
    rollback: Option<RollbackDialog>,
}

/// The group header's count (fileCount, model.ts:274-276): "1 file" or
/// "{n} files", key and params so the wording follows the locale.
pub fn file_count_parts(n: usize) -> (&'static str, Vec<(&'static str, String)>) {
    if n == 1 { ("1 file", Vec::new()) } else { ("{n} files", vec![("n", n.to_string())]) }
}

/// The reference's post-commit note (changeOps.tsx:462-469): one key per
/// plural variant, key and params so tests render through any catalog.
pub fn commit_success_parts(files: usize) -> (&'static str, Vec<(&'static str, String)>) {
    if files == 1 { ("1 file committed", Vec::new()) } else { ("{n} files committed", vec![("n", files.to_string())]) }
}

/// The catalog lookup the vcs surfaces share: (key, params) through the
/// active catalogs. The first argument stays a literal at the call sites,
/// so the TS-side stale scan keeps counting the key as used.
pub(super) fn tx(cx: &App, key: &str, params: &[(&str, String)]) -> String {
    let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
    i18n::text_catalogs(cx).tx(key, &borrowed)
}

impl VcsToolWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Plain Enter inserts lines; the Commit button and the row activation
        // keys stay the explicit submit gestures this round.
        let message = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_placeholder(i18n::text_catalogs(cx).tx("Commit Message", &[]), window, cx);
            state
        });
        cx.subscribe(&message, |_this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        // The trailer completion's onChange/onSelectionChange pair
        // (CommitTrailerCompletion.tsx:125-139): every edit re-derives the
        // query at the caret. The kit has no selection-only event, so the
        // shared Change subscription covers both. Blur closes the popup
        // like the TS onBlur (:211).
        cx.subscribe(&message, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Blur) {
                this.trailer_query = None;
                this.trailer_selected = 0;
                cx.notify();
                return;
            }
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let text = this.message.read(cx).value().to_string();
            let caret = this.message.read(cx).cursor();
            this.trailer_query = commit::trailer_author_query(&text, caret).map(|q| (q, text));
            this.trailer_selected = 0;
            if this.trailer_query.is_some() {
                this.load_trailer_authors(cx);
            }
        })
        .detach();
        // CommitAuthorFields' two inputs (CommitAuthorFields.tsx:36-80): the
        // author "Name <email>" and an ISO-8601 date; both read at commit time,
        // blank keeps Git's configured user. The name placeholder is a
        // catalog key like any other copy.
        let author_input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(i18n::text_catalogs(cx).tx("Name <mail@example.com>", &[]))
        });
        let author_date_input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(i18n::text_catalogs(cx).tx("Author date", &[]))
        });
        let pending: Arc<std::sync::Mutex<u32>> = Arc::new(std::sync::Mutex::new(0));
        let notify = Arc::new(tokio::sync::Notify::new());
        let handler_pending = pending.clone();
        let handler_notify = notify.clone();
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            state: VcsState::Loading,
            branch: None,
            operation: None,
            ahead: 0,
            behind: 0,
            _load: None,
            _events: None,
            _drain: None,
            _pending: pending.clone(),
            _notify: notify.clone(),
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            // Toolbar refresh is a DOM IconButton, a tab stop in the
            // reference (CommitView.tsx:1055); rows rove inside the Tree's
            // tabIndex-0 container instead (ui/Tree.tsx:860), so they stay
            // plain handles here.
            refresh_focus_handle: tabbable(cx),
            update_focus_handle: tabbable(cx),
            changelist_focus_handle: tabbable(cx),
            stashes_focus_handle: tabbable(cx),
            commit_focus_handle: tabbable(cx),
            row_focus_handles: Vec::new(),
            selected_row: None,
            message,
            checks: HashMap::new(),
            _commit: None,
            commit_note: None,
            unavailable_roots: Vec::new(),
            commit_failed: false,
            settings: CommitSettings::default(),
            commit_checks: None,
            _commit_checks_load: None,
            draft_message: String::new(),
            amend_head_message: String::new(),
            amend_preview: None,
            amend_target: None,
            amend_targets_cache: None,
            amend_picker: None,
            _amend_targets: None,
            amend_recovery: None,
            author_input,
            author_date_input,
            checks_result: None,
            committed_anyway: false,
            _amend_load: None,
            trailer_query: None,
            trailer_authors: Vec::new(),
            trailer_selected: 0,
            _trailer_load: None,
            message_history: Vec::new(),
            history_open: false,
            history_watch: None,
            history_selected: 0,
            _history_load: None,
            _row_action: None,
            row_note: None,
            row_failed: false,
            rollback: None,
        };
        // The VcsChanged event's `event.type` tag (event_tag, ipc.ts
        // dispatch): the handler queues a refresh, the drain task runs it on
        // the main thread, the polling-free replacement of the broadcast
        // recv() loop. A burst collapses into one refresh per wake.
        let events = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "vcsChanged",
            Arc::new(move |_event: &IdeEvent| {
                *handler_pending.lock().unwrap() += 1;
                handler_notify.notify_one();
            }),
        );
        let drain = cx.spawn(async move |this, cx| {
            loop {
                notify.notified().await;
                let batch = std::mem::replace(&mut *pending.lock().unwrap(), 0);
                for _ in 0..batch {
                    let _ = this.update(cx, |vcs: &mut Self, cx| {
                        vcs.refresh(cx);
                    });
                }
            }
        });
        this._events = Some(events);
        this._drain = Some(drain);
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this.refresh(cx);
        this
    }

    /// The shell's checkout-completion nudge (A5-1): the popup that
    /// switched the branch calls this so the Changes list and the branch
    /// header reload without waiting for the next file event.
    pub fn refresh_now(&mut self, cx: &mut Context<Self>) {
        self.refresh(cx);
    }

    /// Reloads the branch label and the status. Runs the host ops on the host
    /// runtime (ADR-001 D1 caveat); the results fold in on the UI side.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.state = VcsState::Loading;
        self.row_focus_handles.clear();
        cx.notify();

        let host = ipc::host(cx);
        let load = cx.spawn(async move |this, cx| {
            // The banner's data rides the same refresh cycle
            // (store.ts:376-384 refresh loop), never a per-frame call.
            // The full BranchInfo (operation, ahead/behind) feeds the
            // titlebar widgets beside the branch name the header shows.
            let info = {
                let host_for_info = host.clone();
                let runtime = host_for_info.runtime.clone();
                runtime
                    .spawn(async move {
                        ide_host::ops::vcs::vcs_branch_info(&host_for_info, WindowRegistry::MAIN, None).await
                    })
                    .await
                    .ok()
                    .and_then(|r| r.ok())
            };
            let (state, branch, unavailable) =
                tokio::join!(load_changes(&host), collect_branch(&host), unavailable::load_unavailable_roots(&host));
            let state = state.unwrap_or_else(|e| VcsState::Failed(e.to_string()));
            let _ = this.update(cx, |vcs: &mut VcsToolWindow, cx| {
                vcs.state = state;
                vcs.branch = branch;
                vcs.operation = info.as_ref().and_then(|i| i.operation.clone());
                vcs.ahead = info.as_ref().map(|i| i.ahead).unwrap_or(0);
                vcs.behind = info.as_ref().map(|i| i.behind).unwrap_or(0);
                vcs.unavailable_roots = unavailable;
                let rows = match &vcs.state {
                    VcsState::Loaded(groups) => groups.total_files(),
                    _ => 0,
                };
                vcs.row_focus_handles = (0..rows).map(|_| cx.focus_handle()).collect();
                cx.emit(VcsToolWindowEvent::RowsChanged);
                cx.notify();
            });
        });
        self._load = Some(load);
        // The Commit Checks section's `vcs.commit.*` toggles load on the
        // same cycle (the footer renders with &self, so the read is kicked
        // off here, CommitOptions.tsx:163's settings read).
        self.load_commit_checks(cx);
    }

    /// Loads the Commit Checks section's `vcs.commit.*` toggles
    /// (workflowSettings().vcs.commit, CommitOptions.tsx:163 c = the
    /// effective settings): one settings_get on the host runtime, folded
    /// into `commit_checks`. Called lazily by the footer's first render.
    pub fn load_commit_checks(&mut self, cx: &mut Context<Self>) {
        if self.commit_checks.is_some() || self._commit_checks_load.is_some() {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let read = runtime
            .spawn_blocking(move || ide_host::ops::project::settings_get(&host, WindowRegistry::MAIN).vcs.commit);
        self._commit_checks_load = Some(cx.spawn(async move |this, cx| {
            if let Ok(commit_checks) = read.await {
                let _ = this.update(cx, |vcs: &mut VcsToolWindow, cx| {
                    vcs.commit_checks = Some(commit_checks);
                    vcs._commit_checks_load = None;
                    cx.notify();
                });
            }
        }));
    }

    /// One Commit Checks / Advanced Commit Checks toggle flip (setCheck,
    /// CommitOptions.tsx:34-40): settings_set on the reference's Global
    /// scope with the same `vcs.commit.<key>` id, then the re-read the TS
    /// loadSettings() does. `key` is one of the CommitCheck union's fields
    /// (reformat, optimizeImports, cleanup, fixOnCommit, analyzeCode,
    /// checkTodo, postponeSlowChecks).
    pub fn set_commit_check(&mut self, key: &str, on: bool, cx: &mut Context<Self>) {
        let Some(mut checks) = self.commit_checks.clone() else { return };
        // The same field mapping the settings model display uses; keep the
        // ids stable (TS-verbatim key names).
        match key {
            "vcs.commit.reformat" => checks.reformat = on,
            "vcs.commit.optimizeImports" => checks.optimize_imports = on,
            "vcs.commit.cleanup" => checks.cleanup = on,
            "vcs.commit.fixOnCommit" => checks.fix_on_commit = on,
            "vcs.commit.analyzeCode" => checks.analyze_code = on,
            "vcs.commit.checkTodo" => checks.check_todo = on,
            "vcs.commit.postponeSlowChecks" => checks.postpone_slow_checks = on,
            _ => return,
        }
        self.commit_checks = Some(checks);
        cx.notify();
        let host = ipc::host(cx);
        let key = key.to_string();
        let raw = on.to_string();
        let runtime = host.runtime.clone();
        runtime.spawn_blocking(move || {
            let _ = ide_host::ops::project::settings_set(
                &host,
                WindowRegistry::MAIN,
                ide_workspace::settings::SettingsScope::Global,
                key,
                raw,
            );
        });
    }

    /// The Run Git hooks toggle (CommitOptions.tsx:201, commitStore's
    /// runHooks): panel-local state the commit options carry, not a
    /// workflow setting.
    pub fn set_run_hooks(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.run_hooks = on;
        cx.notify();
    }

    /// Activating a row (click or Enter/space): the reference's openNode
    /// (CommitView.tsx:278-287): a versioned change opens its diff on the
    /// row's staging side (staged side present = index vs HEAD, else
    /// working tree vs index); untracked/ignored rows have no diff, they
    /// jump to the source file like jumpToChangeSource does.
    /// The last-activated row; what vcs.showDiff acts on (selectedNodes,
    /// CommitView.tsx:1045, honest single-row minimum).
    pub fn selected_row(&self) -> Option<&FileRow> {
        self.selected_row.as_ref()
    }

    /// The change kind a path's tab shows (EditorArea.tsx:302 colors[i]):
    /// the first loaded row matching `path`, its effective kind (staged
    /// side wins, effective_kind). None when the path is not in the loaded
    /// rows (not a change, or the list has not loaded).
    pub fn row_kind(&self, path: &Path) -> Option<ChangeKind> {
        self.rows().into_iter().find(|row| row.path == path).and_then(|row| row.effective_kind())
    }

    /// The pane's focus root, for the shell's key routing.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Sets the commit message box (the history slice's Fixup flow:
    /// prepareForFixup activates the commit view with the prepared
    /// message, logPaneActions.ts / operations.tsx's shape).
    pub fn set_commit_message(&mut self, message: String, window: &mut Window, cx: &mut Context<Self>) {
        self.message.update(cx, |state, cx| state.set_value(message, window, cx));
        cx.notify();
    }

    /// vcs.reformatCommitMessage (reformatActiveCommitMessage,
    /// commitMessageReformat.ts:113-133): re-wraps the message body to
    /// `vcs.commit.bodyLimit` when `limitBody` is on, swapping the box's
    /// text in one go. Returns whether anything changed.
    pub fn reformat_commit_message(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // workflowSettings().vcs.commit, read through the panel's cached
        // settings (load_commit_checks); unset means the defaults, whose
        // limit_body is off.
        let (limit_body, body_limit) = match self.commit_checks.as_ref() {
            Some(c) => (c.limit_body, c.body_limit),
            None => (false, 72),
        };
        if !limit_body {
            return false;
        }
        let current = self.message.read(cx).value().to_string();
        let next = commit::reformat_commit_message(&current, body_limit);
        if next == current {
            return false;
        }
        self.message.update(cx, |state, cx| state.set_value(next, window, cx));
        if self.settings.amend && self.amend_head_message == current {
            // Edited amend message stays the amend baseline (setAmend's
            // state.message === data.amend guard, commitStore.ts:425-456).
            self.amend_head_message = self.message.read(cx).value().to_string();
        }
        cx.notify();
        true
    }

    /// Whether the pane or one of its rows holds focus: Meta+D only acts
    /// when the commit view owns focus, the reference's `focusedSelection`
    /// (actions.tsx:339-341) plus its keyWhen guard on editor focus
    /// (actions.tsx:886).
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
            || self.row_focus_handles.iter().any(|h| h.contains_focused(window, cx))
    }

    /// Meta+D's target (vcs.showDiff, actions.tsx:881-917): the selected row
    /// as a DiffSource, same routing as activate_row. None when the row has
    /// no versioned side (untracked/ignored: the reference's notifyNoLocalChanges
    /// path) or no row is selected yet (actions.tsx:905-907 notifies; the
    /// caller decides what to show, the honest return is None).
    pub fn selected_diff_source(&self) -> Option<DiffSource> {
        diff_source_of(self.selected_row.as_ref())
    }

    /// Whether the project has a repository: the probe that gates the status
    /// call (load_changes) answered yes. The shell publishes it as the
    /// vcsAvailable context key (TS's project.isGit, store.ts:724). All
    /// mapped repositories unavailable is not "present" (BranchWidget.tsx:196
    /// all-unavailable case): the banner explains the empty list instead of
    /// a fake loaded state.
    pub fn repository_present(&self) -> bool {
        matches!(self.state, VcsState::Loaded(_) | VcsState::Failed(_)) && self.unavailable_roots.is_empty()
    }

    /// The current branch of the primary repository (collect_branch's
    /// answer); the titlebar BranchWidget and the header read it.
    pub fn branch(&self) -> Option<&BranchState> {
        self.branch.as_ref()
    }

    /// The stopped operation in progress (BranchInfo.operation through
    /// operations.tsx inProgress): rebase, merge, cherry-pick, revert or am.
    pub fn in_progress_operation(&self) -> Option<&str> {
        self.operation.as_deref().and_then(|op| match op {
            "rebase" | "merge" | "cherry-pick" | "revert" | "am" => Some(op),
            _ => None,
        })
    }

    /// The conflicted rows count (MergeRebaseWidget's conflicts gate).
    pub fn conflicted_count(&self) -> usize {
        self.rows().iter().filter(|row| row.effective_kind() == Some(ChangeKind::Conflicted)).count()
    }

    /// The primary repository's ahead/behind against its upstream
    /// (BranchWidget.tsx summarizeBranchSync's counts).
    pub fn ahead_behind(&self) -> (u32, u32) {
        (self.ahead, self.behind)
    }

    /// The unreachable mapped repositories (the uitest assert's data).
    pub fn unavailable_roots(&self) -> &[std::path::PathBuf] {
        &self.unavailable_roots
    }

    /// The unavailable-repositories banner (UnavailableReposBanner.tsx,
    /// CommitView.tsx:1184 non-dialog mount): above the rows whenever any
    /// mapped repository is unreachable. Retry rides refresh_now on the
    /// pane itself; the event carries the shell's halves (project refresh,
    /// settings page).
    fn unavailable_banner(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.unavailable_roots.is_empty() {
            return div().id("unavailable-repos-banner-absent").into_any_element();
        }
        let loading = matches!(self.state, VcsState::Loading);
        let roots = self.unavailable_roots.clone();
        unavailable::banner_view(
            &roots,
            loading,
            cx,
            cx.listener(|this, _: &ClickEvent, _, cx| {
                // refreshNow: the pane's own half of Retry.
                this.refresh_now(cx);
                cx.emit(VcsToolWindowEvent::BannerRetry);
            }),
            cx.listener(|_, _: &ClickEvent, _, cx| {
                cx.emit(VcsToolWindowEvent::BannerMappings);
            }),
        )
    }

    /// Every diffable row in display order, for the shell's diff chain
    /// (set_chain takes the whole group's files): delegates to the state's
    /// diff_sources, the loaded groups' rows in display order through the
    /// same routing as activate_row and Meta+D. None when not loaded.
    pub fn diff_sources(&self) -> Option<Vec<DiffSource>> {
        self.state.diff_sources()
    }

    fn activate_row(&mut self, row: &FileRow, cx: &mut Context<Self>) {
        self.selected_row = Some(row.clone());
        match diff_source_of(Some(row)) {
            Some(source) => {
                cx.emit(VcsToolWindowEvent::OpenDiff { path: source.path, staged: source.staged });
            }
            None => cx.emit(VcsToolWindowEvent::OpenFile(row.path.clone())),
        }
    }

    /// The loaded rows, empty unless the status answered (the plan reads them).
    pub fn rows(&self) -> Vec<FileRow> {
        match &self.state {
            VcsState::Loaded(groups) => groups.groups.iter().flat_map(|(_, files)| files.iter().cloned()).collect(),
            _ => Vec::new(),
        }
    }

    /// The plan the Commit button would run right now (planCommit, changes.ts).
    pub fn commit_plan(&self) -> CommitPlan {
        commit::plan_commit(&self.rows(), &self.checks)
    }

    /// The included-changes legend (commitLegend.ts:18-31): one chunk per
    /// kind with a nonzero checked count, coloured by the kind's vcs token.
    fn legend_chunks(&self, cx: &Context<Self>) -> Vec<gpui_kit::gpui::AnyElement> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut counts: Vec<(ChangeKind, usize)> = vec![];
        for row in self.rows() {
            if !self.check_of(&row).is_on() {
                continue;
            }
            let kind = row.effective_kind().unwrap_or(ChangeKind::Modified);
            let slot = counts.iter_mut().find(|(k, _)| *k == kind);
            match slot {
                Some((_, n)) => *n += 1,
                None => counts.push((kind, 1)),
            }
        }
        counts
            .into_iter()
            .map(|(kind, n)| {
                let (key, param) = match kind {
                    ChangeKind::Added => ("{added} added", "added"),
                    ChangeKind::Deleted => ("{deleted} deleted", "deleted"),
                    _ => ("{modified} modified", "modified"),
                };
                let n = n.to_string();
                Label::new(tx(cx, key, &[(param, n)]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(kind.token(&theme))
                    .into_any_element()
            })
            .collect()
    }

    /// The commit panel's checked change paths (changePaths, the palette
    /// ids' selection source): rows whose effective check is on.
    pub fn checked_paths(&self) -> Vec<PathBuf> {
        self.rows().into_iter().filter(|row| self.check_of(row).is_on()).map(|row| row.path).collect()
    }

    /// vcs.stageAll's paths (changeOps.tsx:802 bulkStagePaths with
    /// includeUntracked): every row with an unstaged side.
    pub fn unstaged_paths(&self) -> Vec<PathBuf> {
        self.rows().into_iter().filter(|row| row.unstaged.is_some()).map(|row| row.path).collect()
    }

    /// The commit panel's checked change paths' repo-relative forms
    /// (vcs.changelist.move's source set).
    pub fn checked_rels(&self) -> Vec<String> {
        self.rows().into_iter().filter(|row| self.check_of(row).is_on()).map(|row| row.rel_path).collect()
    }

    /// Commit Changelist (commitFiles, changelistsUi.tsx:294-301): set the
    /// checks so exactly the list's changed paths are included - every
    /// changes-group row gets an explicit check, all-on for the list's
    /// files, none for the rest. The changelist state arrives from the
    /// host (the panel does not own it).
    pub fn commit_changelist(&mut self, list_id: &str, state: &ide_vcs::ChangelistState, cx: &mut Context<Self>) {
        let rows = self.rows();
        for row in &rows {
            if row.group() == Some(Group::Changes) {
                let own = changelists::list_of(state, &row.rel_path) == list_id;
                self.checks.insert(row.path.clone(), if own { Check::All } else { Check::None });
            }
        }
        cx.notify();
    }

    /// The check a row shows: its override or the group default (checkOf).
    fn check_of(&self, row: &FileRow) -> Check {
        self.checks.get(&row.path).copied().unwrap_or_else(|| commit::initial_check(row))
    }

    /// Flips one row's checkbox (CommitView's toggle for one file: toggledCheck).
    fn toggle_row(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(row) = self.rows().into_iter().find(|row| row.path == path) else { return };
        let next = if self.check_of(&row).is_on() { Check::None } else { Check::All };
        self.checks.insert(path, next);
        cx.notify();
    }

    /// Sets a whole group's rows to one state (CommitView's toggle target rule:
    /// all-on flips to none, anything else to all).
    fn toggle_group(&mut self, group: Group, cx: &mut Context<Self>) {
        let Some((_, files)) =
            self.state.loaded_groups().and_then(|groups| groups.groups.iter().find(|(g, _)| *g == group))
        else {
            return;
        };
        let checks: Vec<Check> = files.iter().map(|row| self.check_of(row)).collect();
        let (all_on, _) = commit::aggregate_check(&checks);
        let target = if all_on { Check::None } else { Check::All };
        for row in files {
            self.checks.insert(row.path.clone(), target);
        }
        cx.notify();
    }

    /// Runs the commit: the plan folded into `vcs_commit` with the panel's
    /// options, then a refresh and the honest result note (runOp: error body or
    /// "N files committed"). First press runs the before-commit checks
    /// (runCommitChecks, commitChecks.tsx) and errors hold the commit back
    /// (checkResult); the next press commits anyway like the reference
    /// (changeOps.tsx:318 `!previous?.blocked`). `push` set adds the push of
    /// the branch's upstream after the commit (vcs.commitAndPush, actions.tsx
    /// :496 -> pushAfterCommit, commitUi.ts:97).
    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_with(false, window, cx);
    }

    /// Commit and Push (CommitView.tsx:1593-1600 `runner.run(true)`): the
    /// same pipeline, the push follows a successful commit.
    pub fn commit_and_push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_with(true, window, cx);
    }

    fn commit_with(&mut self, push: bool, window: &mut Window, cx: &mut Context<Self>) {
        let plan = self.commit_plan();
        let message = self.message.read(cx).value().to_string();
        let busy = self._commit.is_some();
        if !commit::can_commit(&message, &plan, busy, self.settings.amend) {
            return;
        }
        // The before-commit checks on the included rows (runCommitChecks over
        // plan.included, changeOps.tsx:338-345). Detached/rebase state comes
        // from the loaded branch label; CRLF and large files come from the
        // host's own checks (vcsCommitCrlfPaths / vcsCommitLargeFiles,
        // commitChecks.tsx:561-604), disk reads stand in only for rows the
        // backend did not answer.
        if !self.committed_anyway {
            let check_repo = commit::CheckRepo {
                head_branch: match self.branch {
                    Some(BranchState::On(ref name)) => Some(name.clone()),
                    Some(BranchState::Detached) => None,
                    None => None,
                },
                operation: None,
            };
            let root_label = self.project_root_label();
            // The inputs the client-side rules consume; disk reads are the
            // fallback layer, the backend answers fold in on top.
            let mut files: Vec<commit::CheckFile> = self
                .rows()
                .into_iter()
                .filter(|row| self.check_of(row).is_on() && row.group().is_some())
                .map(|row| {
                    let size = std::fs::metadata(&row.path).map(|m| m.len()).unwrap_or(0);
                    let crlf =
                        std::fs::read(&row.path).map(|bytes| bytes.windows(2).any(|w| w == b"\r\n")).unwrap_or(false);
                    commit::CheckFile {
                        rel_path: row.rel_path.clone(),
                        size,
                        kind: row.effective_kind().unwrap_or(ChangeKind::Modified),
                        crlf,
                    }
                })
                .collect();
            let host = ipc::host(cx);
            let options = commit::commit_options(&plan, &self.settings, None);
            let paths: Vec<std::path::PathBuf> =
                plan.stage.iter().map(|p| std::path::PathBuf::from(p.as_str())).collect();
            let limit = commit::DEFAULTS.large_file_limit();
            let check_task = cx.spawn_in(window, async move |this, cx| {
                let repo = commit::primary_repo(&host).await;
                let (crlf, large) = commit::run_backend_commit_checks(&host, repo, paths, &options, limit).await;
                let _ = this.update_in(cx, |vcs: &mut VcsToolWindow, _window, cx| {
                    commit::fold_backend_check_answers(&mut files, &crlf, &large);
                    let problems = commit::run_commit_checks(&files, &root_label, &check_repo, commit::DEFAULTS);
                    if commit::checks_block(&problems) {
                        vcs.checks_result = Some(problems);
                        // The next press is the reference's Commit Anyway
                        // (changeOps.tsx:318-320).
                        vcs.committed_anyway = true;
                        vcs._commit = None;
                    } else {
                        vcs.checks_result = if problems.is_empty() { None } else { Some(problems) };
                        // The checks half is done: clear the busy slot and
                        // run the commit half directly (the checks do not
                        // run twice - re-entering commit_with would loop).
                        vcs._commit = None;
                        vcs.commit_after_checks(push, _window, cx);
                    }
                    cx.notify();
                });
            });
            self._commit = Some(check_task);
            return;
        } else {
            self.committed_anyway = false;
            self.checks_result = None;
        }
        self.commit_after_checks(push, window, cx);
    }

    /// The commit half after the checks gate passed (or Commit Anyway):
    /// the plan folded into `vcs_commit` with the panel's options, then a
    /// refresh and the honest result note. `push` set adds the push of the
    /// branch's upstream after the commit.
    fn commit_after_checks(&mut self, push: bool, window: &mut Window, cx: &mut Context<Self>) {
        let plan = self.commit_plan();
        let message = self.message.read(cx).value().to_string();
        self.commit_note = None;
        // The amend-target guard (changeOps.tsx:274-278) runs where the
        // current head is readable: inside the commit task below. A target
        // only rides the commit when the repo root still matches and the
        // head has not moved; a mismatch shows the notice instead.
        let target = self.amend_target.clone();
        cx.notify();
        let settings = self.settings.clone();
        let author = self.author_input.read(cx).value().to_string();
        let author_date = self.author_date_input.read(cx).value().to_string();
        let settings = CommitSettings {
            author: commit::CommitAuthor {
                author,
                author_date: if author_date.trim().is_empty() { None } else { Some(author_date) },
            },
            ..settings
        };
        // commitSelection.ts:274-298: the target folded into CommitOptions,
        // with the guard and the protected-remote read inside the task
        // (the head must be read at commit time, the branches alongside).
        let host = ipc::host(cx);
        let remembered = message.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let (amend_target, guard_error) = match target {
                Some(t) => {
                    let host = host.clone();
                    let inner = host.clone();
                    let info =
                        host.runtime
                            .clone()
                            .spawn(async move {
                                ide_host::ops::vcs::vcs_branch_info(&inner, WindowRegistry::MAIN, None).await
                            })
                            .await
                            .ok()
                            .and_then(|r| r.ok());
                    let root = commit::primary_repo(&host).await;
                    match root.map(|root| (info, root)) {
                        Some((info, root)) => {
                            let guard = amend_target::amend_target_guard(
                                &[root],
                                &t.root,
                                info.as_ref().and_then(|i| i.head_commit.as_deref()),
                                &t.head.commit,
                            );
                            match guard {
                                Ok(()) => {
                                    let host2 = host.clone();
                                    let host3 = host2.clone();
                                    let patterns = host2
                                        .blocking(move || {
                                            let project = host3.project(WindowRegistry::MAIN)?;
                                            Ok(project.settings.effective().vcs.git.protected_branches.clone())
                                        })
                                        .await
                                        .unwrap_or_else(|_| "master; main".into());
                                    let branches = ide_host::ops::vcs::vcs_branches(&host, WindowRegistry::MAIN, None)
                                        .await
                                        .unwrap_or_default();
                                    let protected = branches
                                        .iter()
                                        .filter(|b| amend_target::is_protected_remote_branch(b, &patterns))
                                        .map(|b| b.name.clone())
                                        .collect();
                                    (
                                        Some(ide_vcs::AmendTarget {
                                            commit: t.commit.id.clone(),
                                            head: t.head.clone(),
                                            protected_branches: protected,
                                        }),
                                        None,
                                    )
                                }
                                Err(error) => (None, Some(error)),
                            }
                        }
                        None => (None, Some(amend_target::AmendGuardError::RepositoryChanged)),
                    }
                }
                None => (None, None),
            };
            let result = commit::run_commit(&host, message, &plan, &settings, amend_target.as_ref()).await;
            let _ = this.update_in(cx, |vcs, _window, cx| {
                if let Some(error) = guard_error {
                    // changeOps.tsx:283-289: the guard's notice, the commit
                    // did not run; the target is gone with the mismatch.
                    vcs.commit_note = Some(tx(cx, error.key(), &[]));
                    vcs.commit_failed = true;
                    vcs.amend_target = None;
                    cx.notify();
                    return;
                }
                match result {
                    Ok(CommitResult::Committed { files, head }) => {
                        // finishCommitDraft: the message clears, the committed
                        // rows' overrides reset with the refresh.
                        vcs.message.update(cx, |state, cx| {
                            state.set_value("", _window, cx);
                        });
                        // rememberMessage (commitStore.ts:282-289): the
                        // committed message goes to the history picker's list.
                        vcs.remember_message(&remembered);
                        let (key, params) = commit_success_parts(files);
                        vcs.commit_note = Some(tx(cx, key, &params));
                        vcs.commit_failed = false;
                        vcs.checks_result = None;
                        vcs.committed_anyway = false;
                        vcs.amend_target = None;
                        vcs.amend_recovery = None;
                        vcs.refresh(cx);
                        // pushAfterCommit (commitUi.ts:97): the push of the
                        // just-made commit follows a Commit and Push.
                        if push {
                            vcs.push_after_commit(head.clone(), _window, cx);
                        }
                    }
                    Ok(CommitResult::Failed(message)) => {
                        vcs.commit_note = Some(message);
                        vcs.commit_failed = true;
                    }
                    Ok(CommitResult::AmendConflict { commit }) => {
                        // offerAmendRecovery (changeOps.tsx:84-104): the
                        // strip's recovery row; setAmend(false) after keep.
                        vcs.commit_note = None;
                        vcs.commit_failed = false;
                        vcs.amend_recovery = Some(commit);
                    }
                    Err(e) => {
                        vcs.commit_note = Some(e.to_string());
                        vcs.commit_failed = true;
                    }
                }
                cx.notify();
            });
        });
        self._commit = Some(task);
    }

    /// The repo root as the checks' path prefix (badFileName relTo(root, p)):
    /// rows carry absolute paths under it.
    fn project_root_label(&self) -> String {
        self.rows()
            .first()
            .and_then(|row| {
                let rel = row.rel_path.rsplit('/').next()?;
                let path = row.path.to_string_lossy().into_owned();
                path.strip_suffix(rel)?.strip_suffix('/').map(str::to_string)
            })
            .unwrap_or_default()
    }

    /// The Amend checkbox (setAmend, commitStore.ts:415): checking loads
    /// HEAD's message through vcs_log (the reference's single-root read) and
    /// swaps it into the box, keeping the draft; unchecking restores the draft
    /// unless the amend message was edited (amendData, :409-411).
    pub fn toggle_amend(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.amend = on;
        if !on {
            let (message, _) = commit::amend_message_swap(
                false,
                &self.draft_message,
                &self.amend_head_message,
                self.message.read(cx).value().as_ref(),
            );
            self.amend_preview = None;
            self.amend_head_message.clear();
            self.amend_target = None;
            self.amend_recovery = None;
            self.message.update(cx, |state, cx| state.set_value(message, window, cx));
            cx.notify();
            return;
        }
        self.draft_message = self.message.read(cx).value().to_string();
        cx.notify();
        let host = ipc::host(cx);
        let load = cx.spawn_in(window, async move |this, cx| {
            let inner = host.clone();
            let runtime = host.runtime.clone();
            let head = runtime
                .spawn(async move {
                    let query = ide_vcs::LogQuery { branch: Some("HEAD".into()), limit: 1, ..Default::default() };
                    ide_host::ops::vcs::vcs_log(&inner, WindowRegistry::MAIN, None, query).await
                })
                .await
                .ok()
                .and_then(|r| r.ok())
                .and_then(|commits| commits.into_iter().next());
            let _ = this.update_in(cx, |vcs, window, cx| {
                if !vcs.settings.amend {
                    return; // unchecked while loading; the swap below would lie
                }
                if let Some(commit) = &head {
                    vcs.amend_head_message = commit.message.clone();
                    vcs.amend_preview = Some(commit::AmendPreview {
                        head: commit.id.clone(),
                        message: commit.message.clone(),
                        summary: commit.summary.lines().next().unwrap_or("").to_string(),
                    });
                    vcs.message.update(cx, |state, cx| {
                        state.set_value(commit.message.clone(), window, cx);
                    });
                } else {
                    // No HEAD (empty repo): nothing to preview, the box keeps
                    // the draft; the commit will fail honestly in the backend.
                    vcs.amend_preview = None;
                }
                cx.notify();
            });
        });
        self._amend_load = Some(load);
    }

    /// Opens the amend-target picker (AmendTargetMenu's chevron,
    /// vcs.selectAmendTarget's entry): the load runs on the host runtime
    /// (loadAmendTargets, amendTargets.ts:23-52) and lands in the overlay.
    pub fn open_amend_picker(&mut self, _initial_query: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self._commit.is_some() || self.amend_picker.is_some() {
            return; // the reference disables the button while committing
        }
        let picker = cx.new(|cx| amend_target::AmendPickerOverlay::loading(false, window, cx));
        cx.subscribe_in(&picker, window, |vcs, _, event: &amend_target::AmendPickerEvent, window, cx| {
            match event {
                amend_target::AmendPickerEvent::Choose(value) => {
                    vcs.amend_picker = None;
                    vcs.apply_amend_choice(value.clone(), window, cx);
                }
                amend_target::AmendPickerEvent::Closed => vcs.amend_picker = None,
            }
            cx.notify();
        })
        .detach();
        picker.update(cx, |p, cx| p.focus_input(window, cx));
        self.amend_picker = Some(picker);
        cx.notify();
        // loadAmendTargets (amendTargets.ts:23-52): branch info guard,
        // first-parent log of 20, protected remotes' merge bases; the pure
        // fold lives in amend_target.
        let host = ipc::host(cx);
        let load = cx.spawn_in(window, async move |this, cx| {
            let inner = host.clone();
            let runtime = host.runtime.clone();
            let result = runtime.spawn(async move { amend_target::load(&inner, WindowRegistry::MAIN).await }).await;
            let _ = this.update_in(cx, |vcs: &mut VcsToolWindow, _window, cx| {
                if let Ok(Some(loaded)) = result {
                    vcs.amend_targets_cache = Some(loaded.clone());
                    if let Some(picker) = vcs.amend_picker.clone() {
                        picker.update(cx, |p, cx| p.set_targets(Some(loaded.targets), cx));
                    }
                } else if let Some(picker) = vcs.amend_picker.clone() {
                    picker.update(cx, |p, cx| p.set_targets(None, cx));
                }
                cx.notify();
            });
        });
        self._amend_targets = Some(load);
    }

    /// Applies the picker's choice (SELECT_AMEND_TARGET's run, setAmend with
    /// target, commitStore.ts:424-456): the last commit clears any target,
    /// an earlier commit becomes it and its message seeds the box (the
    /// draft is kept like the plain amend swap).
    fn apply_amend_choice(&mut self, value: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(loaded) = self.amend_targets_cache.clone() else {
            // No list loaded yet: nothing to choose from.
            return;
        };
        let targets = loaded.targets;
        match value.and_then(|id| targets.earlier.iter().find(|c| c.id == id).cloned()) {
            Some(commit) => {
                let Some(latest) = targets.latest.clone() else { return };
                let head = ide_vcs::HistoryTip {
                    branch: match self.branch {
                        Some(BranchState::On(ref name)) => Some(name.clone()),
                        _ => None,
                    },
                    commit: latest.id.clone(),
                };
                self.amend_target =
                    Some(amend_target::EarlierAmend { root: loaded.root, head, commit: commit.clone() });
                self.draft_message = self.message.read(cx).value().to_string();
                self.amend_head_message = commit.message.clone();
                self.amend_preview = Some(commit::AmendPreview {
                    head: commit.id.clone(),
                    message: commit.message.clone(),
                    summary: commit.summary.lines().next().unwrap_or("").to_string(),
                });
                self.message.update(cx, |state, cx| state.set_value(commit.message.clone(), window, cx));
            }
            None => {
                // "Amend Last Commit": the plain HEAD amend.
                self.amend_target = None;
                if !self.settings.amend {
                    self.toggle_amend(true, window, cx);
                }
            }
        }
        cx.notify();
    }

    /// The target button's label (AmendTargetMenu.tsx:42-48): the chosen
    /// target's summary, or the action title when no target stands.
    fn amend_label(&self, cx: &Context<Self>) -> String {
        self.amend_target
            .as_ref()
            .map(|t| t.commit.summary.lines().next().unwrap_or("").to_string())
            .unwrap_or_else(|| tx(cx, "Choose Commit to Amend", &[]))
    }

    /// The Amend checkbox's state (vcs.toggleAmend's toggled read).
    pub fn amend_enabled(&self) -> bool {
        self.settings.amend
    }

    /// Accepts the standing recovery offer, if any (vcs.keepAmendCommit's
    /// run; the strip row and this action share keep_amend_commit).
    pub fn accept_amend_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(commit) = self.amend_recovery.clone() {
            self.keep_amend_commit(commit, window, cx);
        }
    }

    /// uitest amend_target_select: pick the picker's visible row <n>
    /// (0 = "Amend Last Commit"); needs the loaded list and the open picker.
    pub fn uitest_amend_select(&mut self, n: u8, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(picker) = self.amend_picker.clone() else {
            return Err("amend_target_select: the picker is not open".into());
        };
        let value = picker.update(cx, |p, _cx| {
            p.visible_rows()
                .get(n as usize)
                .map(|row| row.value.clone())
                .ok_or_else(|| format!("amend_target_select: no row {}", n))
        })?;
        self.amend_picker = None;
        self.apply_amend_choice(value, window, cx);
        Ok(())
    }

    /// uitest expect_amend_target: the strip's target label.
    pub fn uitest_amend_label(&mut self, cx: &mut Context<Self>) -> String {
        self.amend_label(cx)
    }

    /// The recovery accept (keepPreparedAmend, changeOps.tsx:112-135):
    /// keep the prepared amend commit via `vcs_keep_amend_commit`, then
    /// setAmend(false) (the conflict branch, :432-436).
    fn keep_amend_commit(&mut self, commit: String, window: &mut Window, cx: &mut Context<Self>) {
        if self._commit.is_some() {
            return; // the reference's busy gate
        }
        self.amend_recovery = None;
        cx.notify();
        let host = ipc::host(cx);
        let task = cx.spawn_in(window, async move |this, cx| {
            let inner = host.clone();
            let repo = commit::primary_repo(&host).await;
            let result = host
                .runtime
                .clone()
                .spawn(async move {
                    ide_host::ops::vcs::vcs_keep_amend_commit(
                        &inner,
                        WindowRegistry::MAIN,
                        repo.unwrap_or_default(),
                        commit,
                    )
                    .await
                })
                .await;
            let _ = this.update_in(cx, |vcs: &mut VcsToolWindow, _window, cx| {
                match result {
                    Ok(Ok(_)) => {
                        vcs.commit_note = Some(tx(cx, "Amend commit created", &[]));
                        vcs.commit_failed = false;
                        if vcs.settings.amend {
                            vcs.toggle_amend(false, _window, cx);
                        }
                        vcs.refresh(cx);
                    }
                    Ok(Err(e)) => {
                        vcs.commit_note =
                            Some(format!("{} {}", tx(cx, "Could not keep the prepared amend commit", &[]), e));
                        vcs.commit_failed = true;
                    }
                    Err(_) => {
                        vcs.commit_note = Some(tx(cx, "Could not keep the prepared amend commit", &[]));
                        vcs.commit_failed = true;
                    }
                }
                cx.notify();
            });
        });
        self._commit = Some(task);
    }

    /// rememberMessage (commitStore.ts:282-289): the committed message goes
    /// to the front of the history list, deduplicated, capped at 20 like the
    /// reference.
    fn remember_message(&mut self, head: &str) {
        if let Some(first_line) = head.lines().next() {
            let m = first_line.trim();
            if !m.is_empty() {
                self.message_history.retain(|h| h != m);
                self.message_history.insert(0, m.to_string());
                self.message_history.truncate(20);
            }
        }
    }

    /// pushAfterCommit (commitUi.ts:97): after a Commit and Push the push
    /// goes to the remote overlay. The reference opens the Push dialog
    /// unless the quiet push path verifies (fetch/inspect/ready); the port's
    /// first Commit and Push round routes through the dialog, matching
    /// showPushDialog's default.
    fn push_after_commit(&mut self, _head: String, _window: &mut Window, _cx: &mut Context<Self>) {
        actions::push(crate::actions::ShellAction::OpenRemotePush);
    }

    /// The message history picker's toggle (CommitView.tsx:1611-1615, the
    /// history button): opens on the session list right away
    /// (commitStore.ts:662-679 fires the watch and lets the channel
    /// callback deliver - awaiting the op would block, it loops until
    /// cancelled); closing cancels the request (`cancelRequest`).
    pub fn toggle_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_open {
            self.close_history(cx);
            self._history_load = None;
            cx.notify();
            return;
        }
        if self.history_watch.is_some() {
            return;
        }
        // TS opens on click; the prepared/template message folds in when
        // the watch's first delivery arrives.
        self.history_open = true;
        self.history_selected = 0;
        let request = ipc::next_request_id();
        self.history_watch = Some(request);
        let host = ipc::host(cx);
        // The watch runs on the host runtime (agents/list.rs subscribe:
        // the channel queues, the spawn drains) - awaiting it here would
        // wedge the toggle, it loops until cancelled.
        let queue = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let push = queue.clone();
        let channel = ide_host::ops::Channel::new(move |messages: ide_vcs::CommitMessages| {
            push.lock().unwrap().push(messages);
        });
        let watch_host = host.clone();
        host.runtime.spawn(async move {
            let repo = commit::primary_repo(&watch_host).await;
            let _ = ide_host::ops::vcs::vcs_watch_commit_messages(
                &watch_host,
                WindowRegistry::MAIN,
                repo,
                request,
                channel,
            )
            .await;
        });
        // The drain loop (agents/list.rs `_drain`): fold every delivery
        // into the picker's list until the watch is cancelled/closed.
        let load = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                let Ok(open) = this.update(cx, |vcs: &mut VcsToolWindow, _cx| {
                    let still = vcs.history_watch == Some(request);
                    if still {
                        let messages = queue.lock().unwrap().drain(..).collect::<Vec<_>>();
                        for message in messages {
                            vcs.fold_history_messages(message);
                        }
                    }
                    still
                }) else {
                    break;
                };
                if !open {
                    break;
                }
            }
            let _ = this.update_in(cx, |vcs: &mut VcsToolWindow, _window, cx| {
                if vcs.history_watch == Some(request) {
                    vcs.history_watch = None;
                }
                vcs._history_load = None;
                cx.notify();
            });
        });
        self._history_load = Some(load);
        cx.notify();
    }

    /// vcsWatchCommitMessages' answer folded into the picker's list
    /// (CommitMessages {template, prepared}): prepared wins over template,
    /// the session list stays in front (commitUi.ts history merge).
    fn fold_history_messages(&mut self, messages: ide_vcs::CommitMessages) {
        if let Some(prepared) = messages.prepared.filter(|m| !m.trim().is_empty()) {
            let m = prepared.trim().to_string();
            self.message_history.retain(|h| *h != m);
            self.message_history.insert(0, m);
            self.message_history.truncate(20);
        }
        self.history_open = true;
        self.history_selected = 0;
    }

    /// Choosing a history row (CommitView.tsx:1643-1652): the message goes
    /// into the editor, the picker closes.
    fn pick_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.message_history.get(self.history_selected).cloned() {
            self.message.update(cx, |state, cx| {
                state.set_value(m, window, cx);
            });
        }
        self.close_history(cx);
    }

    /// Closes the picker and stops the watch (stopMessages, commitStore.ts
    /// :679): the request is cancelled, the spawn's end clears the rest.
    fn close_history(&mut self, cx: &mut Context<Self>) {
        self.history_open = false;
        if let Some(request) = self.history_watch.take() {
            ipc::host(cx).cancel_request(request);
        }
        cx.notify();
    }

    /// One popup row's author split into matched/unmatched runs, like
    /// HighlightedText over s.match (CommitTrailerCompletion.tsx:243-248).
    /// `matched` are char indices; unmatched text keeps the secondary ink.
    fn trailer_row_labels(author: &str, matched: &[usize], matched_color: Hsla, base_color: Hsla) -> Vec<Label> {
        let mut runs: Vec<(String, bool)> = Vec::new();
        let push = |text: String, is_matched: bool, runs: &mut Vec<(String, bool)>| {
            if let Some(last) = runs.last_mut() {
                if last.1 == is_matched {
                    last.0.push_str(&text);
                    return;
                }
            }
            runs.push((text, is_matched));
        };
        for (i, c) in author.chars().enumerate() {
            push(c.to_string(), matched.contains(&i), &mut runs);
        }
        let typography = IslandsTheme::TYPOGRAPHY;
        runs.into_iter()
            .map(move |(text, is_matched)| {
                Label::new(text)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(if is_matched { matched_color } else { base_color })
            })
            .collect()
    }

    /// The trailer completion's suggestions for the open query
    /// (matchTrailerAuthors over the loaded authors, CommitTrailerCompletion
    /// .tsx:113-123): filtered and ranked, hidden when the typed text is one
    /// author written out in full (the reference's `complete` guard).
    fn trailer_suggestions(&self, cx: &App) -> Vec<TrailerAuthorSuggestion> {
        let Some((query, message)) = &self.trailer_query else { return Vec::new() };
        if self.message.read(cx).value().as_ref() != message.as_str() {
            return Vec::new();
        }
        let suggestions = commit::match_trailer_authors(&self.trailer_authors, &query.query);
        let typed = query.query.trim();
        let complete = suggestions.len() == 1 && suggestions[0].author == typed;
        if complete { Vec::new() } else { suggestions }
    }

    /// loadAuthors (CommitTrailerCompletion.tsx:95-104): the cached list
    /// first, then one vcs_log_users fetch per open (fetchLogUsers).
    fn load_trailer_authors(&mut self, cx: &mut Context<Self>) {
        if self._trailer_load.is_some() {
            return;
        }
        let host = ipc::host(cx);
        self._trailer_load = Some(cx.spawn(async move |this, cx| {
            let users = crate::history::ops::log_users(&host).await.unwrap_or_default();
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.trailer_authors = users;
                this._trailer_load = None;
                cx.notify();
            });
        }));
    }

    /// accept (CommitTrailerCompletion.tsx:141-154): `" Name <email>"`
    /// replaces the rest of the trailer line, the caret lands after it.
    fn accept_trailer(&mut self, author: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((query, message)) = self.trailer_query.clone() else { return };
        let (next, caret) = commit::apply_trailer_author(&message, &query, author);
        let line = next[..caret].matches('\n').count() as u32;
        let column = next[..caret].rfind('\n').map(|at| next[at + 1..caret].chars().count()).unwrap_or(caret) as u32;
        self.message.update(cx, |state, cx| {
            state.replace_all(next, window, cx);
            state.set_cursor_position(gpui_kit::component::input::Position::new(line, column), window, cx);
        });
        self.trailer_query = None;
        cx.notify();
    }

    /// The trailer list's navigation (listNavigate with wrap and the
    /// reference's 8-row page, CommitTrailerCompletion.tsx:173-193): moves
    /// the highlighted row while the popup is open, else the key
    /// propagates to the box unchanged.
    fn trailer_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let len = self.trailer_suggestions(cx).len();
        if len == 0 {
            cx.propagate();
            return;
        }
        let active = self.trailer_selected.min(len - 1);
        const MAX_ROWS: usize = 8;
        let next = match key {
            "down" => {
                if active + 1 >= len {
                    0
                } else {
                    active + 1
                }
            }
            "up" => {
                if active == 0 {
                    len - 1
                } else {
                    active - 1
                }
            }
            "pagedown" => (active + MAX_ROWS).min(len - 1),
            "pageup" => active.saturating_sub(MAX_ROWS),
            "home" => 0,
            "end" => len - 1,
            _ => {
                cx.propagate();
                return;
            }
        };
        self.trailer_selected = next;
        cx.notify();
    }

    /// Enter/Tab on the open popup (CommitTrailerCompletion.tsx:195-200):
    /// the highlighted author goes into the trailer; a closed popup lets
    /// the box keep the key (Enter starts the next line).
    fn trailer_accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.trailer_query.is_none() {
            cx.propagate();
            return;
        }
        if let Some(s) = self.trailer_suggestions(cx).get(self.trailer_selected).cloned() {
            self.accept_trailer(&s.author, window, cx);
        } else {
            cx.propagate();
        }
    }

    /// The paths a row action applies to: the reference's selected rows
    /// reduced to the honest minimum - the panel's single activated row -
    /// filtered by side (staged rows for Unstage, unstaged ones for Stage).
    fn selected_paths(&self, side: ChangeSide) -> Vec<PathBuf> {
        self.selected_row
            .as_ref()
            .filter(|row| match side {
                ChangeSide::Staged => row.staged.is_some(),
                ChangeSide::Unstaged => row.unstaged.is_some(),
            })
            .map(|row| vec![row.path.clone()])
            .unwrap_or_default()
    }

    /// Stage (vcs.stage, actions.tsx:459 on the selected changes rows): the
    /// selected unstaged paths staged in one op, then a refresh.
    fn stage_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.selected_paths(ChangeSide::Unstaged);
        if paths.is_empty() || self._row_action.is_some() {
            return;
        }
        let host = ipc::host(cx);
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = ide_host::ops::vcs::vcs_stage(&host, WindowRegistry::MAIN, paths).await;
            let _ = this.update_in(cx, |vcs: &mut VcsToolWindow, _window, cx| {
                vcs.finish_row_action(result.map_err(|e| e.to_string()), cx);
            });
        });
        self._row_action = Some(task);
        cx.notify();
    }

    /// Unstage (vcs.unstage, actions.tsx:466): the selected staged paths
    /// unstaged in one op, then a refresh.
    fn unstage_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.selected_paths(ChangeSide::Staged);
        if paths.is_empty() || self._row_action.is_some() {
            return;
        }
        let host = ipc::host(cx);
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = ide_host::ops::vcs::vcs_unstage(&host, WindowRegistry::MAIN, paths).await;
            let _ = this.update_in(cx, |vcs: &mut VcsToolWindow, _window, cx| {
                vcs.finish_row_action(result.map_err(|e| e.to_string()), cx);
            });
        });
        self._row_action = Some(task);
        cx.notify();
    }

    /// Rollback… from outside the tool window (the review dialog's
    /// Rollback…): offer the confirm on the given paths, resolved to
    /// the current status rows.
    pub fn open_rollback_for(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.rollback.is_some() {
            return;
        }
        let wanted: Vec<std::path::PathBuf> = paths;
        let rows: Vec<FileRow> = self.rows().into_iter().filter(|row| wanted.contains(&row.path)).collect();
        if rows.is_empty() {
            return;
        }
        self.rollback = Some(RollbackDialog::new(rows));
        cx.notify();
    }

    /// Rollback… (vcs.rollback, actions.tsx:557): open the confirm dialog on
    /// the selected rows (RollbackChangesDialog.tsx). Selection here is the
    /// panel's single activated row.
    fn open_rollback(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.rollback.is_some() {
            return;
        }
        let rows: Vec<FileRow> = self.selected_row.iter().cloned().collect();
        if rows.is_empty() {
            return;
        }
        self.rollback = Some(RollbackDialog::new(rows));
        cx.notify();
    }

    /// The palette arm of vcs.rollback (actions.tsx:852, the residue
    /// tail): the TS dialog acts on the arbitrary selection; under the
    /// row-scope ruling the palette's selection source is the checked
    /// rows (checked_paths, the same set vcs.changelist.* reads). True
    /// when the dialog opened.
    pub fn open_rollback_checked(&mut self, cx: &mut Context<Self>) -> bool {
        if self.rollback.is_some() {
            return false;
        }
        let checked = self.checked_paths();
        let rows: Vec<FileRow> = self.rows().into_iter().filter(|row| checked.contains(&row.path)).collect();
        if rows.is_empty() {
            return false;
        }
        self.rollback = Some(RollbackDialog::new(rows));
        cx.notify();
        true
    }

    /// The commit view's row context menu (CommitView.tsx:448-650
    /// nodeMenu): the entries the shell has real flows for, in the TS
    /// order - Show Diff, Show Diff in New Window (the aux window is a
    /// declared gap, honest notice), Jump to Source, Copy Path, Copy
    /// File Name, Rollback…, Resolve Conflicts/Accept Theirs/Accept
    /// Yours on conflicted rows, Stage/Unstage per side, ignore. The
    /// menu acts on its row (the pane's selected_row takes it before
    /// every op, the standing row-scope ruling).
    fn build_row_menu(
        weak: gpui_kit::WeakEntity<Self>,
        menu: PopupMenu,
        row: &FileRow,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let t = i18n::text_catalogs(cx);
        let conflicted = row.effective_kind() == Some(ChangeKind::Conflicted);
        let select_row = {
            let weak = weak.clone();
            let row = row.clone();
            move |cx: &mut gpui_kit::gpui::App| {
                weak.update(cx, |this, cx| {
                    this.selected_row = Some(row.clone());
                    cx.notify();
                })
                .ok();
            }
        };
        let mut menu = menu
            .item(PopupMenuItem::new(t.tx("Show Diff", &[])).on_click({
                let weak = weak.clone();
                let row = row.clone();
                move |_, _window, cx| {
                    weak.update(cx, |this, cx| this.activate_row(&row, cx)).ok();
                }
            }))
            .item(PopupMenuItem::new(t.tx("Show Diff in New Window", &[])).on_click(|_, _, cx| {
                crate::notifications::notify(
                    crate::notifications::NotificationLevel::Info,
                    &i18n::text_catalogs(cx).tx("Diffs in a separate window are not available in this build yet", &[]),
                    None,
                );
            }))
            .item(PopupMenuItem::new(t.tx("Jump to Source", &[])).on_click({
                let weak = weak.clone();
                let path = row.path.clone();
                move |_, _window, cx| {
                    weak.update(cx, |_this, cx| cx.emit(VcsToolWindowEvent::OpenFile(path.clone()))).ok();
                }
            }))
            .item(PopupMenuItem::new(t.tx("Copy Path", &[])).on_click({
                let path = row.path.clone();
                move |_, _window, cx| {
                    cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(
                        path.to_string_lossy().to_string(),
                    ));
                }
            }))
            .item(PopupMenuItem::new(t.tx("Copy File Name", &[])).on_click({
                let name = row.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                move |_, _window, cx| {
                    cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(name.clone()));
                }
            }))
            .separator()
            .item(PopupMenuItem::new(t.tx("Rollback…", &[])).on_click({
                let weak = weak.clone();
                let row = row.clone();
                move |_, _window, cx| {
                    weak.update(cx, |this, cx| {
                        this.selected_row = Some(row.clone());
                        this.open_rollback_for(vec![row.path.clone()], cx);
                    })
                    .ok();
                }
            }));
        if conflicted {
            let weak_conflicts = weak.clone();
            let path = row.path.clone();
            menu = menu
                .item(PopupMenuItem::new(t.tx("Resolve Conflicts…", &[])).on_click(move |_, _, _cx| {
                    crate::actions::push(crate::actions::ShellAction::ResolveConflicts);
                    let _ = (&path, &weak_conflicts);
                }))
                .item(
                    PopupMenuItem::new(t.tx("Accept Theirs", &[]))
                        .on_click({ accept_side(weak.clone(), row.path.clone(), ide_vcs::ConflictSide::Theirs) }),
                )
                .item(
                    PopupMenuItem::new(t.tx("Accept Yours", &[]))
                        .on_click({ accept_side(weak.clone(), row.path.clone(), ide_vcs::ConflictSide::Ours) }),
                )
                .separator();
        }
        // Stage / Unstage per the row's sides (stageOperation,
        // CommitView.tsx:639): a staged side offers Unstage, an unstaged
        // side Stage.
        if row.staged.is_some() {
            menu = menu.item(PopupMenuItem::new(t.tx("Unstage", &[])).on_click({
                let weak = weak.clone();
                let row = row.clone();
                move |_, window, cx| {
                    weak.update(cx, |this, cx| {
                        this.selected_row = Some(row.clone());
                        this.unstage_selected(window, cx);
                    })
                    .ok();
                }
            }));
        }
        if row.unstaged.is_some() {
            menu = menu.item(PopupMenuItem::new(t.tx("Stage", &[])).on_click({
                let weak = weak.clone();
                let row = row.clone();
                move |_, window, cx| {
                    weak.update(cx, |this, cx| {
                        this.selected_row = Some(row.clone());
                        this.stage_selected(window, cx);
                    })
                    .ok();
                }
            }));
        }
        // Add to .gitignore (CommitView.tsx:505-510's submenu): the
        // shared .gitignore or the local exclude, the row's path.
        if row.unstaged == Some(ChangeKind::Untracked) {
            menu =
                menu.separator()
                    .item(PopupMenuItem::new(t.tx("Add to .gitignore", &[])).on_click({
                        ignore_row(weak.clone(), row.path.clone(), ide_vcs::IgnoreDestination::Gitignore)
                    }))
                    .item(PopupMenuItem::new(t.tx("Add to .git/info/exclude", &[])).on_click({
                        ignore_row(weak.clone(), row.path.clone(), ide_vcs::IgnoreDestination::LocalExclude)
                    }));
        }
        select_row(cx);
        menu
    }

    /// vcs.rollbackUnstaged (actions.tsx:840, unstagedRollbackFiles →
    /// showRollbackDialog("unstaged")): the same confirm dialog, scoped to
    /// the unstaged-only rows of the checked selection (the TS filter keeps
    /// rows whose staged side is empty). True when the dialog opened.
    pub fn open_rollback_unstaged(&mut self, cx: &mut Context<Self>) -> bool {
        if self.rollback.is_some() {
            return false;
        }
        let checked = self.checked_paths();
        let rows: Vec<FileRow> = self
            .rows()
            .into_iter()
            .filter(|row| checked.contains(&row.path) && row.staged.is_none() && row.unstaged.is_some())
            .collect();
        if rows.is_empty() {
            return false;
        }
        self.rollback = Some(RollbackDialog::new(rows));
        cx.notify();
        true
    }

    /// vcs.runCommitChecks (actions.tsx:1524, runCommitChecks): the
    /// before-commit checks on the included rows without the commit —
    /// the commit pipeline's check half, landed in `checks_result` so the
    /// panel renders the same problems surface.
    pub fn run_commit_checks_standalone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let check_repo = commit::CheckRepo {
            head_branch: match self.branch {
                Some(BranchState::On(ref name)) => Some(name.clone()),
                Some(BranchState::Detached) => None,
                None => None,
            },
            operation: None,
        };
        let root_label = self.project_root_label();
        let mut files: Vec<commit::CheckFile> = self
            .rows()
            .into_iter()
            .filter(|row| self.check_of(row).is_on() && row.group().is_some())
            .map(|row| {
                let size = std::fs::metadata(&row.path).map(|m| m.len()).unwrap_or(0);
                let crlf =
                    std::fs::read(&row.path).map(|bytes| bytes.windows(2).any(|w| w == b"\r\n")).unwrap_or(false);
                commit::CheckFile {
                    rel_path: row.rel_path.clone(),
                    size,
                    kind: row.effective_kind().unwrap_or(ChangeKind::Modified),
                    crlf,
                }
            })
            .collect();
        let host = ipc::host(cx);
        let plan = self.commit_plan();
        let options = commit::commit_options(&plan, &self.settings, None);
        let paths: Vec<std::path::PathBuf> = plan.stage.iter().map(|p| std::path::PathBuf::from(p.as_str())).collect();
        let limit = commit::DEFAULTS.large_file_limit();
        let task = cx.spawn_in(window, async move |this, cx| {
            let repo = commit::primary_repo(&host).await;
            let (crlf, large) = commit::run_backend_commit_checks(&host, repo, paths, &options, limit).await;
            let _ = this.update_in(cx, |vcs: &mut VcsToolWindow, _window, cx| {
                commit::fold_backend_check_answers(&mut files, &crlf, &large);
                let problems = commit::run_commit_checks(&files, &root_label, &check_repo, commit::DEFAULTS);
                vcs.checks_result = if problems.is_empty() { None } else { Some(problems) };
                vcs.committed_anyway = false;
                cx.notify();
            });
        });
        self._commit = Some(task);
    }

    /// The rollback dialog's confirm (RollbackChangesDialog.tsx:127-136):
    /// the plan from rollback_plan runs as one unstage plus one discard op.
    fn confirm_rollback(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.rollback.take() else {
            return;
        };
        if self._row_action.is_some() {
            self.rollback = Some(dialog);
            return;
        }
        let delete_added = dialog.delete_added;
        let (unstage, discard) = commit::rollback_plan(&dialog.chosen(), delete_added);
        if unstage.is_empty() && discard.is_empty() {
            cx.notify();
            return;
        }
        let host = ipc::host(cx);
        let task = cx.spawn_in(window, async move |this, cx| {
            let mut result: Result<(), String> = Ok(());
            if !unstage.is_empty() {
                result = ide_host::ops::vcs::vcs_unstage(&host, WindowRegistry::MAIN, unstage)
                    .await
                    .map_err(|e| e.to_string());
            }
            if result.is_ok() && !discard.is_empty() {
                result = ide_host::ops::vcs::vcs_restore_unstaged(&host, WindowRegistry::MAIN, discard)
                    .await
                    .map_err(|e| e.to_string());
            }
            let _ = this.update_in(cx, |vcs: &mut VcsToolWindow, _window, cx| {
                vcs.finish_row_action(result, cx);
            });
        });
        self._row_action = Some(task);
        cx.notify();
    }

    /// The shared row-action landing: the honest note, the refresh, the slot
    /// freed.
    fn finish_row_action(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        self._row_action = None;
        self.row_note = result.err();
        self.row_failed = self.row_note.is_some();
        self.refresh(cx);
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_open {
            match event.keystroke.key.as_ref() {
                "escape" => {
                    self.close_history(cx);
                    self._history_load = None;
                    cx.stop_propagation();
                }
                "enter" => {
                    // The selected row into the box (CommitView.tsx
                    // :1643-1652), then the watch stops like escape.
                    self.pick_history(window, cx);
                    self._history_load = None;
                    cx.stop_propagation();
                }
                "up" => {
                    self.history_selected = self.history_selected.saturating_sub(1);
                    cx.stop_propagation();
                }
                "down" => {
                    self.history_selected =
                        (self.history_selected + 1).min(self.message_history.len().saturating_sub(1));
                    cx.stop_propagation();
                }
                _ => {}
            }
            cx.notify();
            return;
        }
        // The trailer completion's ctrl+space opener and Escape
        // (CommitTrailerCompletion.tsx:156-169, 201-206): ctrl+space re-opens
        // the list at the caret; Escape only reaches here when the list is
        // open, like the TS's `!open` early-return, so a hidden-list Escape
        // falls through to the box.
        if self.trailer_query.is_some() && !self.trailer_suggestions(cx).is_empty() && event.keystroke.key == "escape" {
            self.trailer_query = None;
            self.trailer_selected = 0;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if event.keystroke.modifiers.control
            && !event.keystroke.modifiers.platform
            && !event.keystroke.modifiers.alt
            && event.keystroke.key == "space"
        {
            let text = self.message.read(cx).value().to_string();
            let caret = self.message.read(cx).cursor();
            if let Some(q) = commit::trailer_author_query(&text, caret) {
                self.trailer_query = Some((q, text));
                self.trailer_selected = 0;
                self.load_trailer_authors(cx);
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }
        if event.keystroke.key == "escape" {
            window.prevent_default();
        }
    }

    /// The kind letter in a radius-3 pill (the reference's kind badge, radius
    /// 3 next to the 14px checkbox, CommitView.module.css:61-67): the letter
    /// in its --vcs-* kind colour, fs-tiny.
    fn badge(&self, kind: ChangeKind, _cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let color = kind.token(&theme);
        // 16% alpha, the reference's color-mix 16% (CommitView.module.css).
        let tint = color.opacity(0.16);
        let letter = color;
        div()
            .id(format!("vcs-badge-{}", kind.badge()))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(14.0))
            .min_w(px(14.0))
            .px(px(2.0))
            .rounded(px(3.0))
            // The band tint: 16% of the kind colour over transparent, the
            // reference's .partial treatment (CommitView.module.css:112-117).
            .bg(tint)
            .child(
                Label::new(kind.badge())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(letter),
            )
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        let branch = match &self.branch {
            Some(BranchState::On(name)) => name.clone(),
            // Detached HEAD or no repository: no branch label, never faked
            // (statusbar's branch_label rules).
            _ => tx(cx, "Changes", &[]),
        };
        let refresh_focus = self.refresh_focus_handle.clone();
        let update_focus = self.update_focus_handle.clone();
        let changelist_focus = self.changelist_focus_handle.clone();
        let stashes_focus = self.stashes_focus_handle.clone();
        div()
            .id("vcs-header")
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                Label::new(branch)
                    .id("vcs-branch")
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_secondary()),
            )
            .child(div().id("vcs-header-spacer").flex_1())
            // Update Project… (CommitView.tsx:1055's toolbar group, the
            // reference's vcs.update): the shell's drain owns the flow
            // (main.rs's UpdateProject arm), the button only queues intent.
            .child(
                div()
                    .id("vcs-update")
                    .role(Role::Button)
                    .aria_label(tx(cx, "Update Project…", &[]))
                    .track_focus(&update_focus)
                    .tab_index(0)
                    .h(px(SUMMARY_HEIGHT))
                    .px(px(spacing.one))
                    .flex()
                    .items_center()
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        crate::actions::push(crate::actions::ShellAction::UpdateProject);
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            crate::actions::push(crate::actions::ShellAction::UpdateProject);
                            cx.notify();
                        }
                    }))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                    .child(
                        Label::new(tx(cx, "Update Project…", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .child(
                div()
                    .id("vcs-refresh")
                    .role(Role::Button)
                    .aria_label(tx(cx, "Refresh changes", &[]))
                    .track_focus(&refresh_focus)
                    .tab_index(0)
                    .h(px(SUMMARY_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(|vcs, _: &ClickEvent, _, cx| vcs.refresh(cx)))
                    .on_key_down(cx.listener(|vcs, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            vcs.refresh(cx);
                        }
                    }))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                    .child(
                        Label::new(tx(cx, "Refresh", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            // New Changelist… (vcs.changelist.new): same shell-drain
            // routing as Update Project, the dialog itself opens in the
            // drain arm.
            .child(
                div()
                    .id("vcs-changelist-new")
                    .role(Role::Button)
                    .aria_label(tx(cx, "New Changelist…", &[]))
                    .track_focus(&changelist_focus)
                    .tab_index(0)
                    .h(px(SUMMARY_HEIGHT))
                    .px(px(spacing.one))
                    .flex()
                    .items_center()
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        crate::actions::push(crate::actions::ShellAction::OpenChangelistNew);
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            crate::actions::push(crate::actions::ShellAction::OpenChangelistNew);
                            cx.notify();
                        }
                    }))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                    .child(
                        Label::new(tx(cx, "New Changelist…", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            // Stashes… (vcs.stashes): opens the stash list the drain's
            // OpenStashList arm owns.
            .child(
                div()
                    .id("vcs-stashes")
                    .role(Role::Button)
                    .aria_label(tx(cx, "Stashes…", &[]))
                    .track_focus(&stashes_focus)
                    .tab_index(0)
                    .h(px(SUMMARY_HEIGHT))
                    .px(px(spacing.one))
                    .flex()
                    .items_center()
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        crate::actions::push(crate::actions::ShellAction::OpenStashList);
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            crate::actions::push(crate::actions::ShellAction::OpenStashList);
                            cx.notify();
                        }
                    }))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                    .child(
                        Label::new(tx(cx, "Stashes…", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
    }

    fn group_header(&self, group: Group, files: &[FileRow], cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let id: gpui_kit::gpui::SharedString = format!("vcs-group-{}", group.label_key()).into();
        let checks: Vec<Check> = files.iter().map(|row| self.check_of(row)).collect();
        let (checked, indeterminate) = commit::aggregate_check(&checks);
        let move_group = group;
        div()
            .id(id)
            .h(px(ROW_HEIGHT))
            .pl(px(spacing.two))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one_half))
            .overflow_hidden()
            .child(
                Checkbox::new(SharedString::from(format!("vcs-group-check-{}", group.label_key())))
                    .checked(checked)
                    .indeterminate(indeterminate)
                    .accessibility_label(tx(cx, group.label_key(), &[]))
                    // The reference's 14px check (CommitView.module.css:61-73).
                    .with_size(px(14.))
                    .on_click(cx.listener(move |vcs, _: &bool, _, cx| vcs.toggle_group(move_group, cx))),
            )
            .child(
                Label::new(tx(cx, group.label_key(), &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(
                // fileCount (model.ts:274-276): the census's "12 files" label,
                // worded for the locale, not a bare number.
                {
                    let (key, params) = file_count_parts(files.len());
                    let borrowed: Vec<(&str, &str)> =
                        params.iter().map(|(name, value)| (*name, value.as_str())).collect();
                    Label::new(i18n::text_catalogs(cx).tx(key, &borrowed))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint())
                },
            )
    }

    /// One file row: kind badge, name, directory or rename detail. Click and
    /// Enter/space open the file; each row is a tab stop with visible focus.
    fn file_row(&self, row: &FileRow, index: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let kind = row.effective_kind();
        let click_row = row.clone();
        let key_row = row.clone();
        let detail = row.rename_detail().unwrap_or_else(|| row.directory().to_string());
        let focus = self.row_focus_handles.get(index).cloned();
        // Deleted files keep the React UI's muted file-name treatment; every
        // other kind keeps the normal ink, the badge carries the colour.
        let name_color = match kind {
            Some(ChangeKind::Deleted) => theme.ink_muted(),
            _ => theme.ink(),
        };
        let mut element = div()
            .id(format!("vcs-row-{index}"))
            .h(px(ROW_HEIGHT))
            .pl(px(spacing.two))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one_half))
            .overflow_hidden()
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |vcs, _: &ClickEvent, _, cx| {
                vcs.activate_row(&click_row, cx);
            }))
            .on_key_down(cx.listener(move |vcs, event: &KeyDownEvent, _, cx| {
                if key_activates(event) {
                    vcs.activate_row(&key_row, cx);
                }
            }));
        // The row's inclusion checkbox (CommitView's Check), before the badge:
        // its click only toggles, it never opens the file.
        let check_path = row.path.clone();
        element = element.child(
            Checkbox::new(SharedString::from(format!("vcs-row-check-{index}")))
                .checked(self.check_of(row).is_on())
                .accessibility_label(row.rel_path.clone())
                // The reference's 14px check (CommitView.module.css:61-73).
                .with_size(px(14.))
                .on_click(cx.listener(move |vcs, _: &bool, _, cx| vcs.toggle_row(check_path.clone(), cx))),
        );
        if let Some(focus) = focus {
            element = element
                .track_focus(&focus)
                .tab_index(0)
                .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()));
        }
        if let Some(kind) = kind {
            element = element.child(self.badge(kind, cx));
        }
        element = element.child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .overflow_hidden()
                .child(
                    Label::new(row.name().to_string())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(name_color),
                )
                .child(div().id("vcs-row-spacer").flex_1())
                .child(
                    Label::new(detail)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint()),
                ),
        );
        element
            .context_menu({
                let weak = cx.entity().downgrade();
                let menu_row = row.clone();
                move |menu, _window, cx| Self::build_row_menu(weak.clone(), menu, &menu_row, cx)
            })
            .into_any_element()
    }

    fn body(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        match &self.state {
            VcsState::Loaded(groups) if !groups.is_empty() => {
                let mut list = div()
                    .id("vcs-changes")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col();
                let mut index = 0;
                for (group, files) in &groups.groups {
                    list = list.child(self.group_header(*group, files, cx)).children(
                        files
                            .iter()
                            .map(|row| {
                                let element = self.file_row(row, index, cx);
                                index += 1;
                                element
                            })
                            .collect::<Vec<_>>(),
                    );
                }
                // Relative wrapper so the overlay scrollbar hangs off the
                // list's box, not the panel: the overlay's layout bounds
                // must equal the scroll viewport (gpui-base scrollbar.rs
                // viewport_from_layout), and it must stay a sibling of the
                // scroll container so the scroll offset never translates it
                // (gpui-fast div.rs begin_children).
                div()
                    .id("vcs-changes-wrap")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(list)
                    // Themed scrollbar over the changes list. Metrics per the
                    // reference: the vcs changes surface declares no own
                    // ::-webkit-scrollbar, it inherits the global one
                    // (styles/global.css:280-298): 10px track, thumb
                    // var(--scrollbar-thumb) with 2px transparent border +
                    // background-clip content-box, radius 6, hover
                    // var(--scrollbar-thumb-hover).
                    .child(
                        div().id("vcs-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            Scrollbar::vertical(&self.scroll_handle)
                                .id("vcs-scrollbar-thumb")
                                .styles(|styles| {
                                    styles
                                        .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                        .thumb(|thumb| {
                                            thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb)
                                        })
                                        .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                        .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                })
                                .viewport_from_layout(),
                        ),
                    )
                    .into_any_element()
            }
            state => {
                let note = state.empty_note(cx).unwrap_or_else(|| tx(cx, "No changes", &[]));
                let color = match state {
                    VcsState::Failed(_) => theme.danger(),
                    _ => theme.ink_muted(),
                };
                div()
                    .flex_1()
                    .p(px(spacing.two))
                    .child(
                        Label::new(note)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(color),
                    )
                    .into_any_element()
            }
        }
    }

    /// One checks-section toggle row (CommitOptions.tsx check(), the same
    /// checkbox shape the options row uses). `key` is the TS-verbatim
    /// `vcs.commit.<field>` id; None `checked` renders the row disabled while
    /// the first settings read is in flight.
    fn check_toggle(
        &self,
        cx: &Context<Self>,
        id: &'static str,
        key: &'static str,
        label: &str,
        checked: Option<bool>,
        disabled: bool,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one_half))
            .when(disabled, |s| s.opacity(0.5))
            .child(
                Checkbox::new(SharedString::from(id))
                    .checked(checked.unwrap_or(false))
                    .accessibility_label(tx(cx, label, &[]))
                    .with_size(px(14.))
                    .on_click(cx.listener(move |vcs, on: &bool, _, cx| {
                        if !disabled {
                            vcs.set_commit_check(key, *on, cx);
                        }
                    })),
            )
            .child(
                Label::new(tx(cx, label, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
    }

    /// The Commit Checks section (CommitOptions.tsx:195-203): the section
    /// title plus reformat / optimize imports / cleanup / Ruff fixes and
    /// the panel-local Run Git hooks row.
    fn commit_checks_section(&self, cx: &Context<Self>, busy: bool) -> impl IntoElement {
        let checks = self.commit_checks.as_ref();
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let run_hooks = self.settings.run_hooks;
        let spacing = IslandsTheme::SPACING;
        div()
            .id("vcs-commit-checks-section")
            .flex()
            .flex_col()
            .gap(px(spacing.one_half))
            .child(
                Label::new(tx(cx, "Commit Checks", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint()),
            )
            .child(
                div()
                    .id("vcs-commit-checks-rows")
                    .flex()
                    .flex_wrap()
                    .gap(px(spacing.two))
                    .child(self.check_toggle(
                        cx,
                        "vcs-check-reformat",
                        "vcs.commit.reformat",
                        "Reformat code",
                        checks.map(|c| c.reformat),
                        busy,
                    ))
                    .child(self.check_toggle(
                        cx,
                        "vcs-check-optimize-imports",
                        "vcs.commit.optimizeImports",
                        "Optimize imports",
                        checks.map(|c| c.optimize_imports),
                        busy,
                    ))
                    .child(self.check_toggle(
                        cx,
                        "vcs-check-cleanup",
                        "vcs.commit.cleanup",
                        "Cleanup",
                        checks.map(|c| c.cleanup),
                        busy,
                    ))
                    .child(self.check_toggle(
                        cx,
                        "vcs-check-fix-on-commit",
                        "vcs.commit.fixOnCommit",
                        "Fix Ruff safe lint issues",
                        checks.map(|c| c.fix_on_commit),
                        busy,
                    ))
                    // Run Git hooks (CommitOptions.tsx:201): commitStore's
                    // runHooks, panel-local state, not a workflow setting.
                    .child(
                        div()
                            .id("vcs-check-run-hooks")
                            .flex()
                            .items_center()
                            .gap(px(spacing.one_half))
                            .when(busy, |s| s.opacity(0.5))
                            .child(
                                Checkbox::new(SharedString::from("vcs-check-run-hooks"))
                                    .checked(run_hooks)
                                    .accessibility_label(tx(cx, "Run Git hooks", &[]))
                                    .with_size(px(14.))
                                    .on_click(cx.listener(|vcs, on: &bool, _, cx| {
                                        vcs.set_run_hooks(*on, cx);
                                    })),
                            )
                            .child(
                                Label::new(tx(cx, "Run Git hooks", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
    }

    /// The Advanced Commit Checks section (CommitOptions.tsx:204-218):
    /// analyze code, Check TODO and the postponed slow checks (the
    /// non-modal-only postpone row disabled while non-modal is off, TS :205
    /// c.nonModal gate; Run Tests and the TODO filter picker need run and
    /// todo services the panel has no reach into, honest non-goals).
    fn advanced_checks_section(&self, cx: &Context<Self>, busy: bool) -> impl IntoElement {
        let checks = self.commit_checks.as_ref();
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let non_modal = checks.as_ref().map(|c| c.non_modal).unwrap_or(false);
        let postpone_disabled = busy || !non_modal;
        div()
            .id("vcs-advanced-checks-section")
            .flex()
            .flex_col()
            .gap(px(spacing.one_half))
            .child(
                Label::new(tx(cx, "Advanced Commit Checks", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint()),
            )
            .child(
                div()
                    .id("vcs-advanced-checks-rows")
                    .flex()
                    .flex_wrap()
                    .gap(px(spacing.two))
                    .child(self.check_toggle(
                        cx,
                        "vcs-check-postpone-slow",
                        "vcs.commit.postponeSlowChecks",
                        "Run advanced checks after commit",
                        checks.map(|c| c.postpone_slow_checks),
                        postpone_disabled,
                    ))
                    .child(self.check_toggle(
                        cx,
                        "vcs-check-analyze-code",
                        "vcs.commit.analyzeCode",
                        "Analyze code",
                        checks.map(|c| c.analyze_code),
                        busy,
                    ))
                    .child(self.check_toggle(
                        cx,
                        "vcs-check-check-todo",
                        "vcs.commit.checkTodo",
                        "Check TODO",
                        checks.map(|c| c.check_todo),
                        busy,
                    )),
            )
    }

    /// The commit footer (CommitPanel, CommitView.tsx): the message box, the
    /// Amend/sign-off/author options row (CommitOptions.tsx + CommitAuthorFields),
    /// the checks summary strip (CommitCheckSummary), the honest result note,
    /// and the Commit button the reference disables when there is nothing to
    /// commit or the message is blank (canCommit).
    fn footer(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        let message = self.message.read(cx).value().to_string();
        let busy = self._commit.is_some();
        let enabled = commit::can_commit(&message, &self.commit_plan(), busy, self.settings.amend);
        let note_color = if self.commit_failed { theme.danger() } else { theme.ink_muted() };
        div()
            .id("vcs-commit")
            .border_t_1()
            .border_color(theme.hairline())
            .p(px(spacing.two))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            // The amend preview strip (amendPreviewNode, amendPreview.ts:38-51):
            // HEAD's summary while Amend is on.
            .when_some(self.amend_preview.clone(), |this, preview| {
                this.child(
                    div()
                        .id("vcs-amend-preview")
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(
                            Label::new(format!("{}: {}", tx(cx, "Amend", &[]), preview.summary))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                        .child(
                            Label::new(preview.head.chars().take(8).collect::<String>())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        ),
                )
            })
            .child(Textarea::new(&self.message).h(px(72.0)))
            // The trailer author popup (CommitTrailerCompletion.tsx:215-257,
            // CommitView.module.css .trailerPopup): min-width 240, at most 8
            // rows of the 24px row height, the highlighted row accent-tinted
            // with the matched characters stronger. Rendered in the footer's
            // flow below the box like the history picker this round; the
            // caret-anchored overlay rides the kit's positioner later.
            .when(self.trailer_query.is_some(), |this| {
                let suggestions = self.trailer_suggestions(cx);
                if suggestions.is_empty() {
                    return this;
                }
                let theme = self.theme.clone();
                let spacing = IslandsTheme::SPACING;
                let typography = IslandsTheme::TYPOGRAPHY;
                let rows = suggestions.len().min(8);
                this.child(
                    div()
                        .id("vcs-trailer-popup")
                        .role(Role::ListBox)
                        .aria_label(tx(cx, "Commit authors", &[]))
                        .flex()
                        .flex_col()
                        .min_w(px(240.0))
                        .max_h(px(rows as f32 * ROW_HEIGHT + 8.0))
                        .overflow_y_scroll()
                        .border_1()
                        .border_color(theme.palette.border_popup)
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .py(px(spacing.one))
                        .bg(theme.palette.bg_popup)
                        .shadow(vec![gpui_kit::gpui::BoxShadow::new(
                            px(0.),
                            px(6.),
                            theme.shadow_popup(),
                        ).blur_radius(px(20.))])
                        .children(suggestions.iter().enumerate().map(|(i, s)| {
                            let selected = i == self.trailer_selected.min(suggestions.len() - 1);
                            let author = s.author.clone();
                            div()
                                .id(SharedString::from(format!("vcs-trailer-row-{i}")))
                                .role(Role::Button)
                                .aria_label(author.clone())
                                .flex()
                                .items_center()
                                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                                .px(px(spacing.one))
                                .h(px(ROW_HEIGHT))
                                .when(selected, |s| s.bg(theme.accent().opacity(0.15)))
                                .on_click({
                                    let author = author.clone();
                                    cx.listener(move |vcs, _: &ClickEvent, window, cx| {
                                        vcs.trailer_selected = i;
                                        vcs.accept_trailer(&author, window, cx);
                                    })
                                })
                                .children(Self::trailer_row_labels(
                                    &author,
                                    &s.matched,
                                    if selected { theme.accent() } else { theme.ink() },
                                    theme.ink_secondary(),
                                ))
                        })),
                )
            })
            // The included-changes legend (CommitView.tsx:1734-1748,
            // commitLegend.ts): one coloured chunk per kind, fs-small, the
            // reference's status row above the options.
            .child(
                div()
                    .id("vcs-commit-legend")
                    .role(Role::Status)
                    .aria_label(tx(cx, "Included changes", &[]))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing.one))
                    .children(self.legend_chunks(cx)),
            )
            // The options row: Amend + Sign-off checkboxes and the author
            // inputs (CommitOptions.tsx:158-184, CommitAuthorFields.tsx).
            .child(
                div()
                    .id("vcs-commit-options")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing.one_half))
                    .child(
                        Checkbox::new(SharedString::from("vcs-amend-check"))
                            .checked(self.settings.amend)
                            .accessibility_label(tx(cx, "Amend", &[]))
                            // The reference's 14px check (CommitView.module.css:61-73).
                            .with_size(px(14.))
                            .on_click(cx.listener(|vcs, on: &bool, window, cx| vcs.toggle_amend(*on, window, cx))),
                    )
                    .child(
                        Label::new(tx(cx, "Amend", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    // AmendTargetMenu's chevron ghost button (AmendTargetMenu.tsx
                    // :30-56): opens the target picker; the strip's label
                    // shows the chosen target (button label = target summary).
                    .child(
                        div()
                            .id("vcs-amend-target-button")
                            .role(Role::Button)
                            .aria_label(tx(cx, "Choose Commit to Amend", &[]))
                            .h(px(SUMMARY_HEIGHT))
                            .px(px(spacing.one))
                            .flex()
                            .items_center()
                            .gap(px(spacing.half))
                            .rounded(px(radius))
                            .text_color(theme.ink_secondary())
                            .when(busy, |s| s.opacity(0.5))
                            .on_click(cx.listener(|vcs, _: &ClickEvent, window, cx| vcs.open_amend_picker("", window, cx)))
                            .child(
                                Label::new(self.amend_label(cx))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(
                                Icon::default()
                                    .data(CHEVRON_DOWN_SVG)
                                    .with_size(px(12.))
                                    .text_color(theme.ink_faint()),
                            ),
                    )
                    .child(
                        Checkbox::new(SharedString::from("vcs-signoff-check"))
                            .checked(self.settings.sign_off)
                            .accessibility_label(tx(cx, "Sign-off commit", &[]))
                            .with_size(px(14.))
                            .on_click(cx.listener(|vcs, on: &bool, _, cx| {
                                vcs.settings.sign_off = *on;
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(tx(cx, "Sign-off", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Input::new(&self.author_input)
                            .aria_label(tx(cx, "Author", &[]))
                            .h(px(SUMMARY_HEIGHT))
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        Input::new(&self.author_date_input)
                            .aria_label(tx(cx, "Author date", &[]))
                            .h(px(SUMMARY_HEIGHT))
                            .w(px(150.)),
                    ),
            )
            // The Commit Checks section (CommitOptions.tsx:195-203):
            // reformat / optimize imports / cleanup / Ruff fixes, plus the
            // panel-local Run Git hooks row (commitStore runHooks). The
            // toggles ride the `vcs.commit.*` settings keys the reference's
            // setCheck writes (Global scope); the first render loads them.
            .child(self.commit_checks_section(cx, busy))
            // The Advanced Commit Checks section (CommitOptions.tsx:204-218):
            // analyze / TODO / postponed slow checks (Run Tests and the
            // contributed plugin rows need run-configuration and plugin
            // registries the panel has no reach into, honest non-goals).
            .child(self.advanced_checks_section(cx, busy))
            // The Run Commit Checks link (CommitOptions.tsx:219-231): the
            // checks without the commit, the panel's own action.
            .child(
                div()
                    .id("vcs-run-commit-checks")
                    .role(Role::Button)
                    .aria_label(tx(cx, "Run Commit Checks", &[]))
                    .tab_index(0)
                    .h(px(SUMMARY_HEIGHT))
                    .px(px(spacing.one))
                    .flex()
                    .items_center()
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary())
                    .when(busy, |s| s.opacity(0.5))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|vcs, _: &ClickEvent, window, cx| {
                        vcs.run_commit_checks_standalone(window, cx);
                    }))
                    .on_key_down(cx.listener(|vcs, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            vcs.run_commit_checks_standalone(window, cx);
                        }
                    }))
                    .child(
                        Label::new(tx(cx, "Run Commit Checks", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            // The checks summary strip (CommitCheckSummary.tsx:11-18): the
            // passed note or the problems list, danger ink when blocked.
            .when_some(self.checks_result.clone(), |this, problems| {
                let blocked = commit::checks_block(&problems);
                let color = if blocked { theme.danger() } else { theme.warning() };
                let lines = if problems.is_empty() {
                    vec![tx(cx, "Commit checks passed", &[])]
                } else {
                    problems
                        .iter()
                        .map(|p| {
                            let params: Vec<(&str, &str)> = p.text.1.iter().map(|(n, v)| (*n, v.as_str())).collect();
                            format!(
                                "{} · {}",
                                i18n::text_catalogs(cx).tx(commit::title_key(p.title), &[]),
                                i18n::text_catalogs(cx).tx(p.text.0, &params)
                            )
                        })
                        .collect()
                };
                this.child(
                    div().id("vcs-check-summary").role(Role::Status).flex().flex_col().gap(px(spacing.half)).children(
                        lines
                            .into_iter()
                            .map(|line| {
                                Label::new(line)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(color)
                            })
                            .collect::<Vec<_>>(),
                    ),
                )
            })
            .when_some(self.commit_note.clone(), |this, note| {
                this.child(
                    Label::new(note)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(note_color),
                )
            })
            // The row-action result note (runOp's inline result, the same
            // strip the commit note uses).
            .when_some(self.row_note.clone(), |this, note| {
                this.child(
                    Label::new(note)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(if self.row_failed { theme.danger() } else { theme.ink_muted() }),
                )
            })
            // The row-action bar over the activated row (CommitView.tsx:1005-1012
            // toolbar: Stage / Unstage / Rollback, vcs.stage / vcs.unstage /
            // vcs.rollback).
            .when(self.selected_row.is_some(), |this| {
                let can_stage = self.selected_row.as_ref().is_some_and(|row| row.unstaged.is_some());
                let can_unstage = self.selected_row.as_ref().is_some_and(|row| row.staged.is_some());
                this.child(
                    div()
                        .id("vcs-row-actions")
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(spacing.one))
                        .when(can_stage, |s| {
                            s.child(
                                div()
                                    .id("vcs-stage-button")
                                    .role(Role::Button)
                                    .aria_label(tx(cx, "Stage", &[]))
                                    .h(px(SUMMARY_HEIGHT))
                                    .px(px(spacing.two))
                                    .flex()
                                    .items_center()
                                    .rounded(px(radius))
                                    .border_1()
                                    .border_color(theme.hairline())
                                    .text_color(theme.ink_secondary())
                                    .when(self._row_action.is_some(), |s| s.opacity(0.5))
                                    .on_click(
                                        cx.listener(|vcs, _: &ClickEvent, window, cx| vcs.stage_selected(window, cx)),
                                    )
                                    .child(
                                        Label::new(tx(cx, "Stage", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small)),
                                    ),
                            )
                        })
                        .when(can_unstage, |s| {
                            s.child(
                                div()
                                    .id("vcs-unstage-button")
                                    .role(Role::Button)
                                    .aria_label(tx(cx, "Unstage", &[]))
                                    .h(px(SUMMARY_HEIGHT))
                                    .px(px(spacing.two))
                                    .flex()
                                    .items_center()
                                    .rounded(px(radius))
                                    .border_1()
                                    .border_color(theme.hairline())
                                    .text_color(theme.ink_secondary())
                                    .when(self._row_action.is_some(), |s| s.opacity(0.5))
                                    .on_click(
                                        cx.listener(|vcs, _: &ClickEvent, window, cx| vcs.unstage_selected(window, cx)),
                                    )
                                    .child(
                                        Label::new(tx(cx, "Unstage", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small)),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .id("vcs-rollback-button")
                                .role(Role::Button)
                                .aria_label(tx(cx, "Rollback…", &[]))
                                .h(px(SUMMARY_HEIGHT))
                                .px(px(spacing.two))
                                .flex()
                                .items_center()
                                .rounded(px(radius))
                                .border_1()
                                .border_color(theme.hairline())
                                .text_color(theme.ink_secondary())
                                .on_click(cx.listener(|vcs, _: &ClickEvent, window, cx| vcs.open_rollback(window, cx)))
                                .child(
                                    Label::new(tx(cx, "Rollback…", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small)),
                                ),
                        ),
                )
            })
            .child(
                div()
                    .id("vcs-commit-button")
                    .role(Role::Button)
                    .aria_label(tx(cx, "Commit", &[]))
                    // DOM Button => tab stop (CommitView.tsx:1789-1791).
                    .track_focus(&self.commit_focus_handle)
                    .tab_index(0)
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .h(px(SUMMARY_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .w_auto()
                    .items_center()
                    .rounded(px(radius))
                    // Primary button tokens: --bg-button-primary is --accent,
                    // the label --fg-button-primary; disabled goes ghost like
                    // the reference's Button.module.css.
                    .when(enabled, |s| {
                        s.bg(theme.accent()).text_color(theme.palette.fg_on_accent).hover(|h| h.opacity(0.9))
                    })
                    .when(!enabled, |s| s.text_color(theme.ink_faint()).border_1().border_color(theme.hairline()))
                    .on_click(cx.listener(|vcs, _: &ClickEvent, window, cx| vcs.commit(window, cx)))
                    .on_key_down(cx.listener(|vcs, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            vcs.commit(window, cx);
                        }
                    }))
                    .child(
                        Label::new(if busy {
                            tx(cx, "Committing…", &[])
                        } else if self.committed_anyway {
                            tx(cx, "Commit Anyway", &[])
                        } else {
                            tx(cx, "Commit", &[])
                        })
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small)),
                    ),
            )
            // The button row's second half (CommitView.tsx:1789-1800): Commit
            // and Push… and the history button.
            .child(
                div()
                    .id("vcs-commit-aux-actions")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(
                        div()
                            .id("vcs-commit-push-button")
                            .role(Role::Button)
                            .aria_label(tx(cx, "Commit and Push…", &[]))
                            .h(px(SUMMARY_HEIGHT))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(radius))
                            .border_1()
                            .border_color(theme.hairline())
                            .text_color(if enabled { theme.ink_secondary() } else { theme.ink_faint() })
                            .when(!enabled, |s| s.opacity(0.5))
                            .on_click(cx.listener(|vcs, _: &ClickEvent, window, cx| vcs.commit_and_push(window, cx)))
                            .child(
                                Label::new(tx(cx, "Commit and Push…", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    )
                    .child(
                        div()
                            .id("vcs-history-button")
                            .role(Role::Button)
                            .aria_label(tx(cx, "Show Commit Message History", &[]))
                            .h(px(SUMMARY_HEIGHT))
                            .px(px(spacing.one))
                            .flex()
                            .items_center()
                            .rounded(px(radius))
                            .border_1()
                            .border_color(theme.hairline())
                            .text_color(theme.ink_secondary())
                            .on_click(cx.listener(|vcs, _: &ClickEvent, window, cx| vcs.toggle_history(window, cx)))
                            .child(
                                Label::new(tx(cx, "History", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            )
            // The recent-messages picker (CommitMessageField's history Popup,
            // CommitView.tsx:1662-1710): one row per remembered message, the
            // selected row accent-tinted; Enter picks, Escape closes
            // (handle_key).
            .when(self.history_open, |this| {
                this.child(
                    div()
                        .id("vcs-history-picker")
                        // The reference's Popup chrome (Menu.module.css .menu +
                        // CommitView.module.css .messageHistory): bg-popup,
                        // border-popup, --shadow-popup.
                        .flex()
                        .flex_col()
                        .gap(px(spacing.one))
                        .max_h(px(160.0))
                        .overflow_y_scroll()
                        .border_1()
                        .border_color(theme.palette.border_popup)
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .p(px(spacing.one))
                        .bg(theme.palette.bg_popup)
                        .shadow(vec![gpui_kit::gpui::BoxShadow::new(px(0.), px(6.), theme.shadow_popup()).blur_radius(px(20.))])
                        .children(self.message_history.iter().enumerate().map(|(i, m)| {
                            let selected = i == self.history_selected;
                            div()
                                .id(SharedString::from(format!("vcs-history-row-{i}")))
                                .role(Role::Button)
                                .aria_label(m.clone())
                                .flex()
                                .items_center()
                                .rounded(px(radius))
                                .px(px(spacing.one))
                                .h(px(ROW_HEIGHT))
                                .when(selected, |s| s.bg(theme.accent().opacity(0.15)))
                                .on_click(cx.listener(move |vcs, _: &ClickEvent, window, cx| {
                                    vcs.history_selected = i;
                                    vcs.pick_history(window, cx);
                                }))
                                .child(
                                    Label::new(m.clone())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_tiny))
                                        .text_color(theme.ink_secondary()),
                                )
                        })),
                )
            })
            // The rollback confirm dialog (RollbackChangesDialog.tsx): the
            // rows checklist, the delete-added toggle and Rollback/Cancel.
            .when_some(self.rollback.clone(), |this, dialog| {
                let (added, modified, deleted) = dialog.counts();
                this.child(
                    div()
                        .id("vcs-rollback-dialog")
                        .role(Role::Dialog)
                        .aria_label(tx(cx, "Rollback Changes", &[]))
                        .flex()
                        .flex_col()
                        .gap(px(spacing.one))
                        .border_1()
                        .border_color(theme.hairline())
                        .rounded(px(IslandsTheme::RADIUS.dialog))
                        .p(px(spacing.two))
                        .bg(theme.palette.bg_island)
                        .child(
                            Label::new(tx(cx, "Rollback Changes", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink()),
                        )
                        // FileChecklist's label (changeOps.tsx:700).
                        .child(
                            Label::new(tx(cx, "Files to roll back", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_secondary()),
                        )
                        // The summary spans (changeOps.tsx:701-705): one
                        // per kind, No files selected when the checks clear.
                        .child(
                            div()
                                .id("vcs-rollback-summary")
                                .role(Role::Status)
                                .flex()
                                .items_center()
                                .gap(px(spacing.one))
                                .when(added + modified + deleted == 0, |s| {
                                    s.child(
                                        Label::new(tx(cx, "No files selected", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_tiny))
                                            .text_color(theme.ink_secondary()),
                                    )
                                })
                                .when(added > 0, |s| {
                                    s.child(
                                        Label::new(tx(cx, "{added} added", &[("added", added.to_string())]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_tiny))
                                            .text_color(theme.ink_secondary()),
                                    )
                                })
                                .when(modified > 0, |s| {
                                    s.child(
                                        Label::new(tx(
                                            cx,
                                            "{modified} modified",
                                            &[("modified", modified.to_string())],
                                        ))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_tiny))
                                        .text_color(theme.ink_secondary()),
                                    )
                                })
                                .when(deleted > 0, |s| {
                                    s.child(
                                        Label::new(tx(cx, "{deleted} deleted", &[("deleted", deleted.to_string())]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_tiny))
                                            .text_color(theme.ink_secondary()),
                                    )
                                }),
                        )
                        // The warning line (changeOps.tsx:723-727).
                        .child(
                            Label::new(tx(cx, "Rollback discards uncommitted changes in the selected files.", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_secondary()),
                        )
                        .children(dialog.rows.iter().enumerate().map(|(i, (row, on))| {
                            let path = row.rel_path.clone();
                            div()
                                .id(SharedString::from(format!("vcs-rollback-row-{i}")))
                                .flex()
                                .items_center()
                                .gap(px(spacing.one))
                                .on_click(cx.listener(move |vcs, _: &ClickEvent, _window, cx| {
                                    if let Some(dialog) = vcs.rollback.as_mut()
                                        && let Some((_, check)) = dialog.rows.get_mut(i)
                                    {
                                        *check = !*check;
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    Checkbox::new(SharedString::from(format!("vcs-rollback-check-{i}")))
                                        .checked(*on)
                                        .accessibility_label(path.clone())
                                        .with_size(px(14.))
                                        .on_click(cx.listener(move |vcs, _: &bool, _window, cx| {
                                            if let Some(dialog) = vcs.rollback.as_mut()
                                                && let Some((_, check)) = dialog.rows.get_mut(i)
                                            {
                                                *check = !*check;
                                            }
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Label::new(path)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_tiny))
                                        .text_color(theme.ink_secondary()),
                                )
                        }))
                        .when(dialog.has_added(), |s| {
                            s.child(
                                div()
                                    .id("vcs-rollback-delete-added")
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing.one))
                                    .on_click(cx.listener(|vcs, _: &ClickEvent, _window, cx| {
                                        if let Some(dialog) = vcs.rollback.as_mut() {
                                            dialog.delete_added = !dialog.delete_added;
                                        }
                                        cx.notify();
                                    }))
                                    .child(
                                        Checkbox::new(SharedString::from("vcs-rollback-delete-added-check"))
                                            .checked(dialog.delete_added)
                                            .accessibility_label(tx(cx, "Delete local copies of added files", &[]))
                                            .with_size(px(14.))
                                            .on_click(cx.listener(|vcs, on: &bool, _window, cx| {
                                                if let Some(dialog) = vcs.rollback.as_mut() {
                                                    dialog.delete_added = *on;
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Label::new(tx(cx, "Delete local copies of added files", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_tiny))
                                            .text_color(theme.ink_secondary()),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .id("vcs-rollback-dialog-actions")
                                .flex()
                                .items_center()
                                .gap(px(spacing.one))
                                .child(
                                    div()
                                        .id("vcs-rollback-confirm")
                                        .role(Role::Button)
                                        .aria_label(tx(cx, "Rollback", &[]))
                                        .h(px(SUMMARY_HEIGHT))
                                        .px(px(spacing.two))
                                        .flex()
                                        .items_center()
                                        .rounded(px(radius))
                                        .bg(theme.danger())
                                        .text_color(theme.palette.fg_on_accent)
                                        .on_click(cx.listener(|vcs, _: &ClickEvent, window, cx| {
                                            vcs.confirm_rollback(window, cx)
                                        }))
                                        .child(
                                            Label::new(tx(cx, "Rollback", &[]))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small)),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("vcs-rollback-cancel")
                                        .role(Role::Button)
                                        .aria_label(tx(cx, "Cancel", &[]))
                                        .h(px(SUMMARY_HEIGHT))
                                        .px(px(spacing.two))
                                        .flex()
                                        .items_center()
                                        .rounded(px(radius))
                                        .border_1()
                                        .border_color(theme.hairline())
                                        .text_color(theme.ink_secondary())
                                        .on_click(cx.listener(|vcs, _: &ClickEvent, _window, cx| {
                                            vcs.rollback = None;
                                            cx.notify();
                                        }))
                                        .child(
                                            Label::new(tx(cx, "Cancel", &[]))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small)),
                                        ),
                                ),
                        ),
                )
            })
            // The amend-conflict recovery offer (offerAmendRecovery,
            // changeOps.tsx:84-104): the notification surface carries no
            // action buttons, so the offer is a strip row with the keep
            // action (Create Amend Commit Anyway, vcs.keepAmendCommit).
            .when_some(self.amend_recovery.clone(), |this, commit| {
                this.child(
                    div()
                        .id("vcs-amend-recovery")
                        .role(Role::Status)
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(
                            Label::new(tx(
                                cx,
                                "Amending this commit would cause a conflict. You can keep the prepared changes as a separate amend commit.",
                                &[],
                            ))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.warning()),
                        )
                        .child(
                            div()
                                .id("vcs-amend-keep-button")
                                .role(Role::Button)
                                .aria_label(tx(cx, "Create Amend Commit Anyway", &[]))
                                .h(px(SUMMARY_HEIGHT))
                                .px(px(spacing.two))
                                .flex()
                                .items_center()
                                .rounded(px(radius))
                                .border_1()
                                .border_color(theme.hairline())
                                .text_color(theme.ink_secondary())
                                .on_click({
                                    let commit = commit.clone();
                                    cx.listener(move |vcs, _: &ClickEvent, window, cx| {
                                        vcs.keep_amend_commit(commit.clone(), window, cx)
                                    })
                                })
                                .child(
                                    Label::new(tx(cx, "Create Amend Commit Anyway", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small)),
                                ),
                        ),
                )
            })
            // The amend-target picker overlay (AmendTargetMenu's Popup).
            .when_some(self.amend_picker.clone(), |this, picker| {
                this.child(picker)
            })
    }
}

/// Summary strip min-height, the find window's summary rhythm.
const SUMMARY_HEIGHT: f32 = 32.0;

/// AmendTargetMenu's chevron-down (lucide), the tree chevron's SVG source.
const CHEVRON_DOWN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;

/// Enter or space activates a control, the stripe-button key rule.
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

impl Render for VcsToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        div()
            .id("vcs-tool-window")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            // The trailer completion's onKeyDownFirst
            // (CommitTrailerCompletion.tsx:156-210): while the popup is
            // open, arrows, page keys, Home/End, Enter and Tab navigate or
            // accept, Escape closes. Capture phase, so they win over the
            // message box's own bindings before its bubble handlers run.
            .capture_action::<MoveDown>(cx.listener(|this, _: &MoveDown, _, cx| this.trailer_key("down", cx)))
            .capture_action::<MoveUp>(cx.listener(|this, _: &MoveUp, _, cx| this.trailer_key("up", cx)))
            .capture_action::<MovePageDown>(
                cx.listener(|this, _: &MovePageDown, _, cx| this.trailer_key("pagedown", cx)),
            )
            .capture_action::<MovePageUp>(cx.listener(|this, _: &MovePageUp, _, cx| this.trailer_key("pageup", cx)))
            .capture_action::<MoveHome>(cx.listener(|this, _: &MoveHome, _, cx| this.trailer_key("home", cx)))
            .capture_action::<MoveEnd>(cx.listener(|this, _: &MoveEnd, _, cx| this.trailer_key("end", cx)))
            .capture_action::<Enter>(cx.listener(|this, action: &Enter, window, cx| {
                if action.secondary {
                    cx.propagate();
                } else {
                    this.trailer_accept(window, cx);
                }
            }))
            // Tab inserts an inline indent in the box (IndentInline); while
            // the popup is open it accepts instead, like the TS's Tab branch.
            .capture_action::<gpui_kit::component::input::IndentInline>(cx.listener(
                |this, _: &gpui_kit::component::input::IndentInline, window, cx| this.trailer_accept(window, cx),
            ))
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(theme.island())
            .child(self.header(cx))
            .child(self.unavailable_banner(cx))
            .child(self.body(cx))
            .child(self.footer(cx))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{ChangeGroups, ChangeKind, FileRow, VcsState, diff_source_of, load_changes};
    use crate::test_host::TestHost;
    use crate::theme::IslandsTheme;
    use std::path::PathBuf;

    fn row(rel: &str, staged: Option<ChangeKind>, unstaged: Option<ChangeKind>) -> FileRow {
        FileRow { path: PathBuf::from("/p").join(rel), rel_path: rel.to_string(), staged, unstaged, renamed_from: None }
    }

    fn rgba(hex: u32) -> gpui_kit::Hsla {
        gpui_kit::rgba(hex).into()
    }

    #[test]
    fn badge_letters_and_labels_match_idea() {
        let cases = [
            (ChangeKind::Added, "A", "Added"),
            (ChangeKind::Modified, "M", "Modified"),
            (ChangeKind::Deleted, "D", "Deleted"),
            (ChangeKind::Renamed, "R", "Renamed"),
            (ChangeKind::Untracked, "U", "Unversioned"),
            (ChangeKind::Ignored, "I", "Ignored"),
            (ChangeKind::Conflicted, "C", "Merge conflict"),
        ];
        for (kind, badge, label) in cases {
            assert_eq!(kind.badge(), badge);
            assert_eq!(kind.label(), label);
        }
    }

    #[test]
    fn kind_tokens_match_the_react_palette_in_both_modes() {
        let cases = [
            (ChangeKind::Modified, 0x0033b3, 0x70aeff),
            (ChangeKind::Renamed, 0x0033b3, 0x70aeff),
            (ChangeKind::Added, 0x067d17, 0x73bd79),
            (ChangeKind::Deleted, 0x6c707e, 0x6f737a),
            (ChangeKind::Untracked, 0xb23247, 0xe88f89),
            (ChangeKind::Ignored, 0x8c4f00, 0xd69a6b),
            (ChangeKind::Conflicted, 0xde1b2e, 0xde6a66),
        ];
        let light = IslandsTheme::light();
        let dark = IslandsTheme::dark();
        for (kind, light_hex, dark_hex) in cases {
            assert_eq!(kind.token(&light), rgba(light_hex << 8 | 0xff));
            assert_eq!(kind.token(&dark), rgba(dark_hex << 8 | 0xff));
        }
        // Renamed shares the modified token (KIND_COLOR, model.ts).
        assert_eq!(ChangeKind::Renamed.token(&light), ChangeKind::Modified.token(&light));
    }

    #[test]
    fn ide_vcs_kinds_map_onto_the_ui_enum_variant_by_variant() {
        use ide_vcs::ChangeKind as HostKind;
        assert_eq!(ChangeKind::from(HostKind::Added), ChangeKind::Added);
        assert_eq!(ChangeKind::from(HostKind::Modified), ChangeKind::Modified);
        assert_eq!(ChangeKind::from(HostKind::Deleted), ChangeKind::Deleted);
        assert_eq!(ChangeKind::from(HostKind::Renamed), ChangeKind::Renamed);
        assert_eq!(ChangeKind::from(HostKind::Untracked), ChangeKind::Untracked);
        assert_eq!(ChangeKind::from(HostKind::Ignored), ChangeKind::Ignored);
        assert_eq!(ChangeKind::from(HostKind::Conflicted), ChangeKind::Conflicted);
    }

    #[test]
    fn effective_kind_matches_model_ts_rules() {
        // Conflicts win over everything.
        assert_eq!(
            row("a", Some(ChangeKind::Modified), Some(ChangeKind::Conflicted)).effective_kind(),
            Some(ChangeKind::Conflicted)
        );
        // Untracked with a staged kind shows the staged kind (model.ts kindOf).
        assert_eq!(
            row("a", Some(ChangeKind::Added), Some(ChangeKind::Untracked)).effective_kind(),
            Some(ChangeKind::Added)
        );
        assert_eq!(row("a", None, Some(ChangeKind::Untracked)).effective_kind(), Some(ChangeKind::Untracked));
        // A staged addition stays added while further edits are unstaged.
        assert_eq!(
            row("a", Some(ChangeKind::Added), Some(ChangeKind::Modified)).effective_kind(),
            Some(ChangeKind::Added)
        );
        // Added to the index, then deleted from disk: nothing against HEAD.
        assert_eq!(row("a", Some(ChangeKind::Added), Some(ChangeKind::Deleted)).effective_kind(), None);
        assert_eq!(row("a", None, Some(ChangeKind::Deleted)).effective_kind(), Some(ChangeKind::Deleted));
        assert_eq!(row("a", Some(ChangeKind::Renamed), None).effective_kind(), Some(ChangeKind::Renamed));
        assert_eq!(
            row("a", Some(ChangeKind::Modified), Some(ChangeKind::Modified)).effective_kind(),
            Some(ChangeKind::Modified)
        );
        assert_eq!(row("a", None, None).effective_kind(), None);
    }

    #[test]
    fn group_count_label_follows_filecount_wording() {
        assert_eq!(super::file_count_parts(1).0, "1 file");
        assert_eq!(super::file_count_parts(12).0, "{n} files");
        assert_eq!(super::file_count_parts(12).1, vec![("n", "12".to_string())]);
    }

    #[test]
    fn groups_follow_the_react_order_and_skip_ignored() {
        let rows = vec![
            row("tracked.rs", Some(ChangeKind::Modified), None),
            row("fresh.txt", None, Some(ChangeKind::Untracked)),
            row("gone.rs", None, Some(ChangeKind::Deleted)),
            row("clash.rs", None, Some(ChangeKind::Conflicted)),
            row("skip.log", None, Some(ChangeKind::Ignored)),
        ];
        let groups = ChangeGroups::from_rows(&rows);
        let labels: Vec<&str> = groups.groups.iter().map(|(g, _)| g.label()).collect();
        assert_eq!(labels, ["Conflicts", "Changes", "Unversioned Files"]);
        assert_eq!(groups.total_files(), 4, "the ignored row is not listed");
        let unversioned = &groups.groups[2].1;
        assert_eq!(unversioned[0].rel_path, "fresh.txt");
        assert_eq!(row("skip.log", None, Some(ChangeKind::Ignored)).group(), None);
    }

    #[test]
    fn rel_path_and_rename_formatting() {
        let file = row("src/vcs/mod.rs", Some(ChangeKind::Renamed), None);
        assert_eq!(file.name(), "mod.rs");
        assert_eq!(file.directory(), "src/vcs");
        assert_eq!(file.rename_detail(), None);

        let mut moved = row("src/new.rs", Some(ChangeKind::Renamed), None);
        moved.renamed_from = Some("src/old.rs".into());
        assert_eq!(moved.rename_detail(), Some("← src/old.rs".into()));
        assert_eq!(moved.directory(), "src");

        let root = row("README.md", None, Some(ChangeKind::Untracked));
        assert_eq!(root.name(), "README.md");
        assert_eq!(root.directory(), "");
    }

    #[test]
    fn state_notes_are_honest_per_state() {
        assert_eq!(VcsState::Loading.empty_note_parts(), Some(("Loading changes…", Vec::new())));
        assert_eq!(VcsState::Loaded(ChangeGroups::default()).empty_note_parts(), Some(("No changes", Vec::new())));
        assert_eq!(VcsState::NotRepository.empty_note_parts(), Some(("Not a repository", Vec::new())));
        assert_eq!(
            VcsState::Failed("boom".into()).empty_note_parts(),
            Some(("Changes could not be read: {message}", vec![("message", "boom".into())]))
        );
        let populated = VcsState::Loaded(ChangeGroups::from_rows(&[row("a", Some(ChangeKind::Modified), None)]));
        assert_eq!(populated.empty_note_parts(), None, "a populated list shows rows, not a note");
    }

    pub(super) fn temp_repo() -> (tempfile::TempDir, std::path::PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        let ok = |args: &[&str]| {
            std::process::Command::new("git").args(args).current_dir(&root).output().unwrap().status.success()
        };
        // The initial branch must not depend on the machine's global
        // init.defaultBranch: name it explicitly for every consumer.
        assert!(ok(&["init", "-q", "--initial-branch", "main"]), "git init failed");
        assert!(ok(&["config", "user.email", "test@example.test"]));
        assert!(ok(&["config", "user.name", "Test"]));
        std::fs::write(root.join("committed.txt"), "one\n").unwrap();
        assert!(ok(&["add", "."]));
        assert!(ok(&["commit", "-q", "-m", "init"]));
        (base, root)
    }

    pub(super) fn open_host(root: &std::path::Path) -> TestHost {
        // A separate host base keeps config/data out of the repo dir git
        // status asserts over.
        let host_base = tempfile::tempdir().unwrap();
        TestHost::adopting_base(host_base, root)
    }

    #[test]
    fn status_of_a_real_repository_reports_the_changes() {
        let (_base, root) = temp_repo();
        let host = open_host(&root);
        // Two changes: one modified tracked file, one untracked file.
        std::fs::write(root.join("committed.txt"), "one\ntwo\n").unwrap();
        std::fs::write(root.join("fresh.txt"), "new\n").unwrap();

        let state = host.runtime().block_on(load_changes(host.host()));
        let groups = match state {
            Ok(VcsState::Loaded(groups)) => groups,
            other => panic!("expected a loaded status, got {other:?}"),
        };
        let labels: Vec<&str> = groups.groups.iter().map(|(g, _)| g.label()).collect();
        assert_eq!(labels, ["Changes", "Unversioned Files"], "got {labels:?}");
        let changes = &groups.groups[0].1;
        assert_eq!(changes[0].rel_path, "committed.txt");
        assert_eq!(changes[0].effective_kind(), Some(ChangeKind::Modified));
        let unversioned = &groups.groups[1].1;
        assert_eq!(unversioned[0].rel_path, "fresh.txt");
        assert_eq!(unversioned[0].effective_kind(), Some(ChangeKind::Untracked));
    }

    #[test]
    fn a_project_without_a_repository_is_not_reported_as_loaded() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("plain");
        std::fs::create_dir_all(&root).unwrap();
        let host = open_host(&root);
        let state = host.runtime().block_on(load_changes(host.host()));
        assert!(matches!(state, Ok(VcsState::NotRepository)), "got {state:?}");
    }

    #[test]
    fn diff_source_routes_staged_vs_unstaged_vs_untracked() {
        // No selection: Meta+D has nothing to act on (actions.tsx:905-907).
        assert!(diff_source_of(None).is_none());
        // Untracked/ignored rows have no versioned side, no diff.
        let untracked = row("fresh.txt", None, Some(ChangeKind::Untracked));
        assert!(diff_source_of(Some(&untracked)).is_none());
        // Unstaged-only: working tree vs index (staged false).
        let unstaged = row("edit.rs", None, Some(ChangeKind::Modified));
        let source = diff_source_of(Some(&unstaged)).unwrap();
        assert!(!source.staged);
        assert_eq!(source.path, PathBuf::from("/p/edit.rs"));
        // Staged side present: index vs HEAD (staged true), even when the
        // row also has unstaged changes.
        let both = row("both.rs", Some(ChangeKind::Added), Some(ChangeKind::Modified));
        let source = diff_source_of(Some(&both)).unwrap();
        assert!(source.staged);
        assert_eq!(source.path, PathBuf::from("/p/both.rs"));
    }

    #[test]
    fn diff_sources_list_the_loaded_rows_in_display_order_and_filter_undiffable() {
        // A loaded status: Changes rows in backend order, untracked and ignored
        // rows present in the groups but carrying no diff.
        let rows = vec![
            row("a.rs", Some(ChangeKind::Modified), None),
            row("edit.rs", None, Some(ChangeKind::Modified)),
            row("fresh.txt", None, Some(ChangeKind::Untracked)),
        ];
        let groups = ChangeGroups::from_rows(&rows);
        let state = VcsState::Loaded(groups);
        let sources = state.diff_sources().unwrap();
        let paths: Vec<String> = sources.iter().map(|s| s.path.to_string_lossy().to_string()).collect();
        // Display order: the modified staged row, then the unstaged one;
        // the unversioned row never reaches the chain.
        assert_eq!(paths, ["/p/a.rs".to_string(), "/p/edit.rs".to_string()]);
        assert!(sources.iter().all(|s| s.staged == (s.path.ends_with("a.rs"))));
        // Not loaded: nothing to chain, the honest None.
        assert!(VcsState::Loading.diff_sources().is_none());
        assert!(VcsState::Failed("x".into()).diff_sources().is_none());
    }
}
