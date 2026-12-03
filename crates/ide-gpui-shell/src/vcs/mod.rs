//! VCS Changes tool window: the CommitView changes-list slice of the React UI.
//! Branch header, grouped change rows with kind badges, rename indicators, and
//! `OpenFile` events for the shell to route, plus the commit half: inclusion
//! checkboxes (CommitView.tsx) over the status rows, a commit message box and
//! the Commit button (`vcs_commit`). Amend, staging actions, diffs and
//! Commit and Push are non-goals.

pub mod commit;

use crate::diff::DiffSource;
use crate::host::{HostHandle, MAIN_WINDOW};
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::IdeEvent;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use commit::{Check, CommitPlan, CommitResult};

use crate::workbench::statusbar::{BranchState, collect_branch};

/// Result row height, the tree's 28px row rhythm (tree/mod.rs ROW_HEIGHT).
pub const ROW_HEIGHT: f32 = 28.0;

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
    pub fn token(self, theme: &IslandsTheme) -> crate::theme::Color {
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

    /// The rename detail: `old -> new` (CommitView's moved-file line).
    pub fn rename_detail(&self) -> Option<String> {
        self.renamed_from.as_ref().map(|old| format!("{old} -> {}", self.rel_path))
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

    /// The group header label (GROUP_LABEL, changes.ts).
    pub fn label(self) -> &'static str {
        match self {
            Self::Conflicts => "Conflicts",
            Self::Changes => "Changes",
            Self::Unversioned => "Unversioned Files",
        }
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
    /// What the status body renders when there are no rows to show.
    pub fn empty_note(&self) -> Option<String> {
        match self {
            Self::Loading => Some("Loading changes…".into()),
            Self::Loaded(groups) if groups.is_empty() => Some("No changes".into()),
            Self::NotRepository => Some("Not a repository".into()),
            Self::Failed(message) => Some(format!("Changes could not be read: {message}")),
            Self::Loaded(_) => None,
        }
    }

    /// The groups when the status answered, for the commit plan's row walk.
    pub fn loaded_groups(&self) -> Option<&ChangeGroups> {
        match self {
            Self::Loaded(groups) => Some(groups),
            _ => None,
        }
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
        .then(|| DiffSource { path: row.path.clone(), staged: row.staged.is_some() })
}

/// What the tool window tells the shell about; the shell opens the file in
/// the editor like the tree's and find window's OpenFile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VcsToolWindowEvent {
    OpenFile(PathBuf),
    /// The row has a staged side (CommitView.tsx:278 openNode → openVcsDiff,
    /// the commit tool window opens the diff on Enter/double-click): the
    /// shell routes this to the DiffView with the row's staging side.
    OpenDiff {
        path: PathBuf,
        staged: bool,
    },
}

impl EventEmitter<VcsToolWindowEvent> for VcsToolWindow {}

/// Spawns `vcs_status` on the host runtime (never a GPUI executor thread) and
/// converts the ide-vcs rows into this module's `FileRow`s.
pub async fn load_changes(host: &HostHandle) -> ide_core::IdeResult<VcsState> {
    let inner = host.host().clone();
    let handle = host.runtime().clone();
    handle
        .spawn(async move {
            // No repository and no working-copy backend: the not-a-repository state.
            let probe = inner.clone();
            let has_repository = inner
                .blocking(move || {
                    let project = probe.project(MAIN_WINDOW)?;
                    Ok(!project.repos().is_empty() || !project.backends().is_empty())
                })
                .await
                .unwrap_or(false);
            if !has_repository {
                return Ok(VcsState::NotRepository);
            }
            let statuses = ide_host::ops::vcs::vcs_status(&inner, MAIN_WINDOW).await?;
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
pub struct VcsToolWindow {
    host: Arc<HostHandle>,
    theme: IslandsTheme,
    state: VcsState,
    branch: Option<BranchState>,
    /// Drain task while a status load runs; holds it so it is not dropped.
    _load: Option<Task<()>>,
    /// Consumes the host's IdeEvent broadcast; VcsChanged triggers a refresh.
    _events: Option<Task<()>>,
    focus_handle: FocusHandle,
    refresh_focus_handle: FocusHandle,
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
    /// Whether the note is an error (danger ink) or a success summary.
    commit_failed: bool,
}

/// The reference's post-commit note (changeOps: "N files committed").
fn commit_success_note(files: usize) -> String {
    format!("{files} files committed")
}

impl VcsToolWindow {
    pub fn new(host: Arc<HostHandle>, theme: IslandsTheme, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Plain Enter inserts lines; the Commit button and the row activation
        // keys stay the explicit submit gestures this round.
        let message = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_placeholder("Commit Message", window, cx);
            state
        });
        cx.subscribe(&message, |_this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let mut this = Self {
            host,
            theme,
            state: VcsState::Loading,
            branch: None,
            _load: None,
            _events: None,
            focus_handle: cx.focus_handle(),
            refresh_focus_handle: cx.focus_handle(),
            row_focus_handles: Vec::new(),
            selected_row: None,
            message,
            checks: HashMap::new(),
            _commit: None,
            commit_note: None,
            commit_failed: false,
        };
        let mut events = this.host.subscribe();
        let event_task = cx.spawn_in(window, async move |this, cx| {
            loop {
                match events.recv().await {
                    Ok(IdeEvent::VcsChanged { .. }) => {
                        let _ = this.update_in(cx, |vcs, _window, cx| {
                            vcs.refresh(cx);
                        });
                    }
                    // The host went away: stop listening instead of spinning.
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Ok(_) => continue,
                }
            }
        });
        this._events = Some(event_task);
        this.refresh(cx);
        this
    }

    /// Theme swap from the shell: the window holds its own copy, so a new
    /// one is pushed in (the tree/find pane pattern).
    pub fn set_theme(&mut self, theme: IslandsTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    /// Reloads the branch label and the status. Runs the host ops on the host
    /// runtime (ADR-001 D1 caveat); the results fold in on the UI side.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.state = VcsState::Loading;
        self.row_focus_handles.clear();
        cx.notify();

        let host = self.host.clone();
        let load = cx.spawn(async move |this, cx| {
            let (state, branch) = tokio::join!(load_changes(&host), collect_branch(&host));
            let state = state.unwrap_or_else(|e| VcsState::Failed(e.to_string()));
            let _ = this.update(cx, |vcs: &mut VcsToolWindow, cx| {
                vcs.state = state;
                vcs.branch = branch;
                let rows = match &vcs.state {
                    VcsState::Loaded(groups) => groups.total_files(),
                    _ => 0,
                };
                vcs.row_focus_handles = (0..rows).map(|_| cx.focus_handle()).collect();
                cx.notify();
            });
        });
        self._load = Some(load);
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

    /// The pane's focus root, for the shell's key routing.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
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
    fn rows(&self) -> Vec<FileRow> {
        match &self.state {
            VcsState::Loaded(groups) => groups.groups.iter().flat_map(|(_, files)| files.iter().cloned()).collect(),
            _ => Vec::new(),
        }
    }

    /// The plan the Commit button would run right now (planCommit, changes.ts).
    pub fn commit_plan(&self) -> CommitPlan {
        commit::plan_commit(&self.rows(), &self.checks)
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

    /// Runs the commit: the plan folded into `vcs_commit`, then a refresh and
    /// the honest result note (runOp: error body or "N files committed").
    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let plan = self.commit_plan();
        let message = self.message.read(cx).value().to_string();
        if !commit::can_commit(&message, &plan, self._commit.is_some()) {
            return;
        }
        self.commit_note = None;
        cx.notify();
        let host = self.host.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = commit::run_commit(&host, message, &plan).await;
            let _ = this.update_in(cx, |vcs, _window, cx| {
                match result {
                    Ok(CommitResult::Committed { files, .. }) => {
                        // finishCommitDraft: the message clears, the committed
                        // rows' overrides reset with the refresh.
                        vcs.message.update(cx, |state, cx| {
                            state.set_value("", _window, cx);
                        });
                        vcs.commit_note = Some(commit_success_note(files));
                        vcs.commit_failed = false;
                        vcs.refresh(cx);
                    }
                    Ok(CommitResult::Failed(message)) => {
                        vcs.commit_note = Some(message);
                        vcs.commit_failed = true;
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

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, _cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            window.prevent_default();
        }
    }

    /// The badge a row shows for a change kind: the letter in its kind colour.
    fn badge(&self, kind: ChangeKind, _cx: &Context<Self>) -> impl IntoElement {
        let typography = IslandsTheme::TYPOGRAPHY;
        let color = kind.token(&self.theme).hsla();
        Label::new(kind.badge()).font_family(typography.font_ui).text_size(px(typography.fs_small)).text_color(color)
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        let branch = match &self.branch {
            Some(BranchState::On(name)) => name.clone(),
            // Detached HEAD or no repository: no branch label, never faked
            // (statusbar's branch_label rules).
            _ => "Changes".to_string(),
        };
        let refresh_focus = self.refresh_focus_handle.clone();
        div()
            .id("vcs-header")
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .border_b_1()
            .border_color(theme.hairline().hsla())
            .child(
                Label::new(branch)
                    .id("vcs-branch")
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_secondary().hsla()),
            )
            .child(div().id("vcs-header-spacer").flex_1())
            .child(
                div()
                    .id("vcs-refresh")
                    .role(Role::Button)
                    .aria_label("Refresh changes")
                    .track_focus(&refresh_focus)
                    .tab_index(0)
                    .h(px(SUMMARY_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary().hsla())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()))
                    .on_click(cx.listener(|vcs, _: &ClickEvent, _, cx| vcs.refresh(cx)))
                    .on_key_down(cx.listener(|vcs, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            vcs.refresh(cx);
                        }
                    }))
                    .focus_visible(|s| {
                        s.bg(theme.palette.bg_stripe_hover.hsla()).border_1().border_color(theme.focus_ring().hsla())
                    })
                    .child(Label::new("Refresh").font_family(typography.font_ui).text_size(px(typography.fs_small))),
            )
    }

    fn group_header(&self, group: Group, files: &[FileRow], cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let id: gpui_kit::gpui::SharedString = format!("vcs-group-{}", group.label()).into();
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
                Checkbox::new(SharedString::from(format!("vcs-group-check-{}", group.label())))
                    .checked(checked)
                    .indeterminate(indeterminate)
                    .accessibility_label(group.label())
                    .on_click(cx.listener(move |vcs, _: &bool, _, cx| vcs.toggle_group(move_group, cx))),
            )
            .child(
                Label::new(group.label())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary().hsla()),
            )
            .child(
                Label::new(files.len().to_string())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint().hsla()),
            )
    }

    /// One file row: kind badge, name, directory or rename detail. Click and
    /// Enter/space open the file; each row is a tab stop with visible focus.
    fn file_row(&self, row: &FileRow, index: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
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
            Some(ChangeKind::Deleted) => theme.ink_muted().hsla(),
            _ => theme.ink().hsla(),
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
            .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()))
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
                .on_click(cx.listener(move |vcs, _: &bool, _, cx| vcs.toggle_row(check_path.clone(), cx))),
        );
        if let Some(focus) = focus {
            element = element.track_focus(&focus).tab_index(0).focus_visible(|s| {
                s.bg(theme.palette.bg_stripe_hover.hsla()).border_1().border_color(theme.focus_ring().hsla())
            });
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
                        .text_color(theme.ink_faint().hsla()),
                ),
        );
        element
    }

    fn body(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        match &self.state {
            VcsState::Loaded(groups) if !groups.is_empty() => {
                let mut list = div().id("vcs-changes").flex_1().min_h_0().overflow_y_scroll().flex().flex_col();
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
                list.into_any_element()
            }
            state => {
                let note = state.empty_note().unwrap_or_else(|| "No changes".to_string());
                let color = match state {
                    VcsState::Failed(_) => theme.danger().hsla(),
                    _ => theme.ink_muted().hsla(),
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

    /// The commit footer (CommitPanel, CommitView.tsx): the message box, the
    /// honest result note, and the Commit button the reference disables when
    /// there is nothing to commit or the message is blank.
    fn footer(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        let message = self.message.read(cx).value().to_string();
        let busy = self._commit.is_some();
        let enabled = commit::can_commit(&message, &self.commit_plan(), busy);
        let note_color = if self.commit_failed { theme.danger().hsla() } else { theme.ink_muted().hsla() };
        div()
            .id("vcs-commit")
            .border_t_1()
            .border_color(theme.hairline().hsla())
            .p(px(spacing.two))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .child(Textarea::new(&self.message).h(px(72.0)))
            .when_some(self.commit_note.clone(), |this, note| {
                this.child(
                    Label::new(note)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(note_color),
                )
            })
            .child(
                div()
                    .id("vcs-commit-button")
                    .role(Role::Button)
                    .aria_label("Commit")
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
                        s.bg(theme.accent().hsla())
                            .text_color(theme.palette.fg_on_accent.hsla())
                            .hover(|h| h.opacity(0.9))
                    })
                    .when(!enabled, |s| {
                        s.text_color(theme.ink_faint().hsla()).border_1().border_color(theme.hairline().hsla())
                    })
                    .on_click(cx.listener(|vcs, _: &ClickEvent, window, cx| vcs.commit(window, cx)))
                    .on_key_down(cx.listener(|vcs, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            vcs.commit(window, cx);
                        }
                    }))
                    .child(
                        Label::new(if busy { "Committing…" } else { "Commit" })
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
    }
}

/// Summary strip min-height, the find window's summary rhythm.
const SUMMARY_HEIGHT: f32 = 32.0;

/// Enter or space activates a control, the stripe-button key rule.
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

impl Render for VcsToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .id("vcs-tool-window")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island().hsla())
            .child(self.header(cx))
            .child(self.body(cx))
            .child(self.footer(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{ChangeGroups, ChangeKind, FileRow, HostHandle, VcsState, diff_source_of, load_changes};
    use crate::theme::{Color, IslandsTheme};
    use std::path::PathBuf;

    fn row(rel: &str, staged: Option<ChangeKind>, unstaged: Option<ChangeKind>) -> FileRow {
        FileRow { path: PathBuf::from("/p").join(rel), rel_path: rel.to_string(), staged, unstaged, renamed_from: None }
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
            assert_eq!(kind.token(&light), Color::opaque(light_hex));
            assert_eq!(kind.token(&dark), Color::opaque(dark_hex));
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
        assert_eq!(moved.rename_detail().as_deref(), Some("src/old.rs -> src/new.rs"));
        assert_eq!(moved.directory(), "src");

        let root = row("README.md", None, Some(ChangeKind::Untracked));
        assert_eq!(root.name(), "README.md");
        assert_eq!(root.directory(), "");
    }

    #[test]
    fn state_notes_are_honest_per_state() {
        assert_eq!(VcsState::Loading.empty_note().as_deref(), Some("Loading changes…"));
        assert_eq!(VcsState::Loaded(ChangeGroups::default()).empty_note().as_deref(), Some("No changes"));
        assert_eq!(VcsState::NotRepository.empty_note().as_deref(), Some("Not a repository"));
        assert_eq!(VcsState::Failed("boom".into()).empty_note().as_deref(), Some("Changes could not be read: boom"));
        let populated = VcsState::Loaded(ChangeGroups::from_rows(&[row("a", Some(ChangeKind::Modified), None)]));
        assert_eq!(populated.empty_note(), None, "a populated list shows rows, not a note");
    }

    pub(super) fn temp_repo() -> (tempfile::TempDir, std::path::PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        let ok = |args: &[&str]| {
            std::process::Command::new("git").args(args).current_dir(&root).output().unwrap().status.success()
        };
        assert!(ok(&["init", "-q"]), "git init failed");
        assert!(ok(&["config", "user.email", "test@example.test"]));
        assert!(ok(&["config", "user.name", "Test"]));
        std::fs::write(root.join("committed.txt"), "one\n").unwrap();
        assert!(ok(&["add", "."]));
        assert!(ok(&["commit", "-q", "-m", "init"]));
        (base, root)
    }

    pub(super) fn open_host(root: &std::path::Path) -> HostHandle {
        let base = tempfile::tempdir().unwrap();
        let host = HostHandle::new(base.path()).unwrap();
        std::mem::forget(base);
        host.runtime().block_on(host.open_project(root.to_path_buf())).unwrap();
        host
    }

    #[test]
    fn status_of_a_real_repository_reports_the_changes() {
        let (base, root) = temp_repo();
        let host = open_host(&root);
        // Two changes: one modified tracked file, one untracked file.
        std::fs::write(root.join("committed.txt"), "one\ntwo\n").unwrap();
        std::fs::write(root.join("fresh.txt"), "new\n").unwrap();

        let state = host.runtime().block_on(load_changes(&host));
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

        host.shutdown();
        drop(base);
    }

    #[test]
    fn a_project_without_a_repository_is_not_reported_as_loaded() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("plain");
        std::fs::create_dir_all(&root).unwrap();
        let host = open_host(&root);
        let state = host.runtime().block_on(load_changes(&host));
        assert!(matches!(state, Ok(VcsState::NotRepository)), "got {state:?}");
        host.shutdown();
        drop(base);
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
}
