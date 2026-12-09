//! History tool window, the GitLog.tsx CommitList slice taken to log
//! depth: rows of short hash, summary, author, date over `vcs_log` with a
//! filter bar (author/text, logStore/logSearch), selection with details
//! pane (`vcs_log_details` / `vcs_log_refs`), parent/child navigation
//! (`vcs_revision_children`), and the `vcs.log.*` row-action family
//! (history/actions.rs). The leading graph column renders from the
//! host's graph_parents/graph_dashed (graph.rs / graph_paint.rs), the
//! Log tab family (Local/Branch/All Heads, logStore.ts:115-117) rides
//! the same rows machinery, and the Users pane filters by author
//! (vcs_log_users). Bookmarks are a later-round capability. Click a
//! row's file list expands its changed
//! files in place (vcs_commit_files) and a file click opens its diff.

pub mod actions;
pub mod graph;
pub mod graph_paint;
pub mod local;
pub mod logdepth;
pub mod logdepth_actions;
pub mod ops;

use crate::theme::IslandsTheme;
use actions::HistoryDialog;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_vcs::{Commit, LogQuery};
use std::path::PathBuf;
use std::sync::Arc;

/// Row height: --h-row (tokens.css:354) / 22px compact (:1593). The value
/// comes from the theme's density tokens at render time; this const is only
/// for tests and callers without a theme.
pub const ROW_HEIGHT: f32 = 24.0;

/// The row height this window renders with, density-aware: --h-row normal
/// 24px / compact 22px (tokens.css:354, 1593).
pub fn row_height(theme: &IslandsTheme) -> f32 {
    theme.density_tokens().h_row
}

/// Commit row height, GitLog.module.css:70 (32px commit row).
pub(crate) const COMMIT_ROW_HEIGHT: f32 = 32.0;

/// Toolbar button height, --h-button (tokens.css).
const BUTTON_HEIGHT: f32 = 28.0;

/// How many commits the first page asks for, CommitList's page size ballpark.
pub const PAGE_LIMIT: u32 = 100;

/// The log tab family the window shows, logStore.ts:115-117's kinds the
/// port keeps: Local (the checked-out branch, the current default),
/// Branch (one named branch's log) and All Heads (every branch head).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogTabKind {
    /// HEAD's first-parent chain (`first_parent`). The default window.
    #[default]
    Local,
    /// One branch's log (`branch`); the target names the branch.
    Branch,
    /// Every branch head (`--all`); LogQuery with no branch fields.
    AllHeads,
}

impl LogTabKind {
    /// The tab's label key (GitLog's tab captions).
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Local => "Local",
            Self::Branch => "Branch",
            Self::AllHeads => "All Heads",
        }
    }
}

/// The tab family's page query: the kind picks the scope, the filters stay
/// the same fields. Branch tabs take the branch from the pane's rows (a
/// missing branch falls back to Local's scope rather than an empty log).
/// Pure, unit-testable.
pub fn tab_query(kind: LogTabKind, branch: Option<&str>, filters: &LogFilters, skip: u32) -> LogQuery {
    let mut query = page_query(filters, skip);
    match kind {
        LogTabKind::Local => {
            query.first_parent = true;
        }
        LogTabKind::Branch => {
            query.branch = branch.map(ToString::to_string);
        }
        LogTabKind::AllHeads => {}
    }
    query
}

/// FilterBar's text-field debounce, ms (FilterBar.tsx:178-182's 300).
const FILTER_DEBOUNCE_MS: u64 = 300;

/// What the shell needs to know. A changed-file click asks the shell to open
/// the commit's diff for that file (first parent ↔ commit, the reference's
/// commitFileDiffData, diffInput.ts:337-358); main.rs routes it, diff/
/// renders it. PrepareCommitMessage asks the Commit tool window to preset
/// its message field (Fixup… / Squash Into…, prepareFixup).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryToolWindowEvent {
    /// Open the diff of one file changed by one commit. `path`/`old_path` are
    /// repository-relative (the shape vcs_commit_files returns); the shell
    /// joins the repo root. `parent` `None` = root commit or added file, the
    /// left side is absent.
    OpenCommitFileDiff {
        commit_id: String,
        short_id: String,
        /// First parent; None renders "(does not exist)" on the left.
        parent: Option<String>,
        path: PathBuf,
        old_path: Option<String>,
        kind: ide_vcs::ChangeKind,
    },
    /// Preset the commit interface's message and activate it
    /// (prepareFixup's useCommit.setState + openCommit).
    PrepareCommitMessage { message: String },
    /// Start the interactive rebase from the prechecked row (the shell
    /// mounts the rebase editor overlay; upstream = the range's base).
    StartInteractiveRebase { upstream: Option<String> },
    /// vcs.log.openInBrowser (View in Browser, historyActions.tsx:194): the
    /// commit's page on the web UI of the current branch's remote — the
    /// shell builds the URL and opens it.
    OpenCommitInBrowser { commit_id: String },
    /// UnavailableReposBanner.tsx's Retry: the pane reloads its first page;
    /// the shell routes the project side.
    BannerRetry,
    /// UnavailableReposBanner.tsx's Directory Mappings…: the shell opens
    /// Settings on the Version Control page.
    BannerMappings,
    /// vcs.log.goToRef (Go to Hash/Branch/Tag, historyActions.tsx:390):
    /// open the revision chooser (chooseRevision) — the shell mounts it.
    OpenGoToRef,
    /// vcs.log.openExternal (Open External Git Log…, historyActions.tsx:384):
    /// `vcs_open_external_log` on the project root (openExternalLog).
    OpenExternalLog,
    /// vcs.log.showBranches (Show Branches, logPaneActions.ts:147):
    /// the toggles' Git tool-window nudge (toolWindowService().show).
    ShowGitToolWindow,
    /// vcs.log.maximizeCommitMessage (historyActions.tsx:439): the commit
    /// message dialog (openCommitMessages) over the selected row.
    MaximizeCommitMessage { message: String, summary: String },
    /// vcs.log.checkoutBranch (historyActions.tsx:480): checkoutBranch —
    /// the shell runs `vcs_checkout` (no create) for the branch.
    CheckoutBranch { branch: String },
    /// vcs.log.compareWithLocal (historyActions.tsx:493):
    /// showCompareWithLocal — the commit's tree vs the working tree.
    CompareWithLocal { commit_id: String, short_id: String },
    /// vcs.log.compareVersions (historyActions.tsx:516):
    /// showCompareVersions — two revisions' diff.
    CompareVersions { older: String, newer: String, short: String },
    /// vcs.log.newBranch (historyActions.tsx:638): newBranch — the
    /// branches popup's create form seeded with the commit.
    NewBranchFrom { start: String },
    /// vcs.log.newTag (historyActions.tsx:667): newTagOn — the tags
    /// overlay's create form preset with the commit.
    NewTagOn { commit: String },
    /// vcs.log.changes.compareWithLocal / compareBeforeWithLocal
    /// (logPaneActions.ts:261/269): compareChangesWithLocal — the file at
    /// `rev` vs its working copy.
    CompareFileWithLocal { rev: String, path: String },
    /// vcs.log.changes.jumpToSource (logPaneActions.ts:277):
    /// openChangeSource — the working file opens in the editor.
    JumpToSource { path: String },
    /// vcs.log.changes.openRepositoryVersion (logPaneActions.ts:288) and
    /// vcs.log.showFileAtRevision (historyActions.tsx:501):
    /// openRevisionFile — the file as it exists at the commit.
    OpenRepositoryVersion { commit_id: String, path: String },
}

impl HistoryToolWindowEvent {
    /// The event's vcs.log id, for the uitest verb's routing table.
    pub fn log_id(&self) -> Option<&'static str> {
        match self {
            Self::OpenGoToRef => Some("vcs.log.goToRef"),
            Self::OpenExternalLog => Some("vcs.log.openExternal"),
            Self::ShowGitToolWindow => Some("vcs.log.showBranches"),
            Self::MaximizeCommitMessage { .. } => Some("vcs.log.maximizeCommitMessage"),
            Self::CheckoutBranch { .. } => Some("vcs.log.checkoutBranch"),
            Self::CompareWithLocal { .. } => Some("vcs.log.compareWithLocal"),
            Self::CompareVersions { .. } => Some("vcs.log.compareVersions"),
            Self::NewBranchFrom { .. } => Some("vcs.log.newBranch"),
            Self::NewTagOn { .. } => Some("vcs.log.newTag"),
            Self::CompareFileWithLocal { .. } => Some("vcs.log.changes.compareWithLocal"),
            Self::JumpToSource { .. } => Some("vcs.log.changes.jumpToSource"),
            Self::OpenRepositoryVersion { .. } => Some("vcs.log.changes.openRepositoryVersion"),
            _ => None,
        }
    }
}

impl EventEmitter<HistoryToolWindowEvent> for HistoryToolWindow {}

/// One commit row. Plain data, unit-testable.
#[derive(Clone, Debug, PartialEq)]
pub struct CommitRow {
    pub id: String,
    /// The short hash, CommitList's hash column.
    pub short_id: String,
    /// First-parent list from vcs_log; index 0 is the diff base
    /// (Commit.parents, diffInput.ts:343).
    pub parents: Vec<String>,
    /// First line, the subject column; the summary field already carries it.
    pub summary: String,
    pub author: String,
    /// Author time, epoch ms, CommitList's date column.
    pub time_ms: f64,
    /// Changed files, filled on expand (vcs_commit_files); None = not loaded.
    pub files: Option<Vec<ChangedFileRow>>,
}

/// One changed file under an expanded commit, ChangedFile's path + kind word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFileRow {
    pub path: String,
    /// Rename source, ChangedFile.old_path; the diff's left-side path.
    pub old_path: Option<String>,
    /// ChangeKind as the row's kind word, kept structured for the diff event.
    pub kind: ide_vcs::ChangeKind,
}

/// ChangedFile → row, vcs_commit_files' shape to the view's. Pure, testable.
pub fn file_row(f: &ide_vcs::ChangedFile) -> ChangedFileRow {
    ChangedFileRow { path: f.path.clone(), old_path: f.old_path.clone(), kind: f.kind }
}

/// The diff event a changed-file click emits (commitFileDiffData,
/// diffInput.ts:337-358): first parent ↔ commit, left absent for root
/// commits or added files. Pure, unit-testable.
pub fn file_diff_event(row: &CommitRow, file: &ChangedFileRow) -> Option<HistoryToolWindowEvent> {
    // The row must be a commit the log actually reported (its id is real).
    if row.id.is_empty() {
        return None;
    }
    let parent = if file.kind == ide_vcs::ChangeKind::Added { None } else { row.parents.first().cloned() };
    Some(HistoryToolWindowEvent::OpenCommitFileDiff {
        commit_id: row.id.clone(),
        short_id: row.short_id.clone(),
        parent,
        path: PathBuf::from(&file.path),
        old_path: file.old_path.clone(),
        kind: file.kind,
    })
}

/// The window's honest states, VcsState's shape: Loading on open/refresh,
/// Loaded with rows (empty = no commits, a fresh or non-git project is not an
/// error), Failed carries the op error.
#[derive(Clone, Debug, PartialEq)]
pub enum HistoryState {
    Loading,
    Loaded(Vec<CommitRow>),
    Failed(String),
}

/// Folds a vcs_log result into rows; the pure part of the load path.
/// Plain data, unit-testable.
pub fn fold_commits(commits: &[Commit]) -> Vec<CommitRow> {
    commits
        .iter()
        .map(|c| CommitRow {
            id: c.id.clone(),
            short_id: c.short_id.clone(),
            parents: c.parents.clone(),
            summary: first_line(&c.summary).to_owned(),
            author: strip_email(&c.author).to_owned(),
            time_ms: c.time_ms,
            files: None,
        })
        .collect()
}

/// The subject is one line; a multi-line summary never leaks its body into
/// the row. Plain data, unit-testable.
pub fn first_line(summary: &str) -> &str {
    summary.split('\n').next().unwrap_or("").trim()
}

/// CommitList renders `c.author` raw, but git often hands back
/// "Name <email>"; the row shows the name only, the mail has no column.
/// Plain data, unit-testable.
pub fn strip_email(author: &str) -> &str {
    match author.find('<') {
        Some(at) => author[..at].trim(),
        None => author.trim(),
    }
}

/// The date column, CommitList formatTime's absolute shape: the reference's
/// "11/05/2026 02:30 PM" style condensed to an unambiguous ISO-ish date.
/// Local time, epoch ms input. Plain data, unit-testable.
pub fn format_date(time_ms: f64) -> String {
    // No chrono dependency: days-from-epoch civil math (Howard Hinnant's
    // algorithm), enough for a date column.
    let days = (time_ms / 86_400_000.0).floor() as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

/// The kind word the row shows, ChangedFile's ChangeKind as text. TS
/// phrasing wins: model.ts KIND_LABEL's capitalized words, CommitDetails.tsx
/// aliases untracked to "Added". Plain data, unit-testable; the render site
/// applies the active catalogs through tx().
pub fn kind_key(kind: ide_vcs::ChangeKind) -> &'static str {
    use ide_vcs::ChangeKind;
    match kind {
        ChangeKind::Added | ChangeKind::Untracked => "Added",
        ChangeKind::Modified => "Modified",
        ChangeKind::Deleted => "Deleted",
        ChangeKind::Renamed => "Renamed",
        ChangeKind::Ignored => "Ignored",
        ChangeKind::Conflicted => "Merge conflict",
    }
}

/// The next page's `skip`, logStore's continuation
/// (logStore.ts:1190). Plain data, unit-testable.
pub fn next_skip(rows: &[CommitRow]) -> u32 {
    rows.len() as u32
}

/// A page shorter than the limit means the log is exhausted (logStore's
/// `done`). Plain data, unit-testable.
pub fn page_finished(page_len: usize) -> bool {
    (page_len as u32) < PAGE_LIMIT
}

/// Expanding a row is a state flip on the row's index; collapsing is the same
/// flip back. Files stay cached once loaded, re-expansion is instant.
/// Plain data, unit-testable.
pub fn toggle_expanded(rows: &mut [CommitRow], expanded: &mut Vec<usize>, at: usize) -> bool {
    if at >= rows.len() {
        return false;
    }
    match expanded.binary_search(&at) {
        Ok(pos) => {
            expanded.remove(pos);
            false
        }
        Err(pos) => {
            expanded.insert(pos, at);
            true
        }
    }
}

/// The filter bar's state, FilterBar's text + author fields mapped to the
/// LogQuery fields (logStore setLogFilters → LogQuery author/text).
/// Change-driven only: the pane reloads when a value commits, never
/// per-frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogFilters {
    pub text: String,
    pub author: String,
}

/// Builds the LogQuery for a page from the filters, logStore's
/// filter→query mapping (author/text needles). Pure, unit-testable.
pub fn page_query(filters: &LogFilters, skip: u32) -> LogQuery {
    let author = (!filters.author.trim().is_empty()).then(|| filters.author.trim().to_string());
    let text = (!filters.text.trim().is_empty()).then(|| filters.text.trim().to_string());
    LogQuery { skip, limit: PAGE_LIMIT, author, text, ..Default::default() }
}

/// The details pane's data for the selected commit: the full message
/// (LogDetails.message), the containing branches and the refs column
/// (logRefs' map). Plain data, unit-testable.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommitDetails {
    /// The full message, subject plus body.
    pub message: String,
    /// Branch names containing the commit (LogDetails.containingBranches).
    pub branches: Vec<String>,
    /// The refs annotation of the commit (vcs_log_refs' value).
    pub refs: String,
}

/// Folds the details/refs answers for one commit, ts's LogDetails +
/// logRefs join. Pure, unit-testable.
pub fn fold_details(details: &ide_vcs::LogDetails, refs: Option<&String>) -> CommitDetails {
    CommitDetails {
        message: details.message.clone(),
        branches: details.containing_branches.clone(),
        refs: refs.cloned().unwrap_or_default(),
    }
}

pub struct HistoryToolWindow {
    theme: IslandsTheme,
    state: HistoryState,
    /// Generation counter: a refresh bumps it, stale folds drop.
    generation: u64,
    /// True once a page came back short: no more commits to load (done).
    finished: bool,
    /// True while a load-more request is in flight (loading).
    loading_more: bool,
    /// Row indices whose changed files render expanded.
    expanded: Vec<usize>,
    /// The lead-selection row index (CommitList's selection).
    selected: Option<usize>,
    /// The details pane's data for the selected commit.
    details: Option<CommitDetails>,
    /// The filter bar's committed values (logStore's filters).
    filters: LogFilters,
    focus_handle: FocusHandle,
    /// Tracks the commit list scroll for the themed scrollbar overlay.
    scroll_handle: ScrollHandle,
    /// The filter text field (FilterBar's SearchField).
    filter_input: gpui_kit::gpui::Entity<InputState>,
    /// The filter author field (the User filter as text).
    author_input: gpui_kit::gpui::Entity<InputState>,
    /// The pending dialog (reset/reword/squash/drop/push), stashes.rs's
    /// typed confirm family.
    dialog: Option<HistoryDialog>,
    /// The reword dialog's message field.
    message_input: gpui_kit::gpui::Entity<TextareaState>,
    /// The reset dialog's chosen mode (RESET_MODES, default Mixed).
    reset_mode: ide_vcs::ResetMode,
    _load: Option<Task<()>>,
    _page_load: Option<Task<()>>,
    _file_loads: Vec<Task<()>>,
    /// The details/refs load for the selection.
    _details_load: Option<Task<()>>,
    /// The go-to-child load.
    _nav_load: Option<Task<()>>,
    /// The pending filter debounce (FilterBar.tsx:178-182).
    _filter_debounce: Option<Task<()>>,
    /// One running history op (cherry-pick/revert/rebase-onto), never
    /// overwritten while live.
    _op: Option<Task<()>>,
    /// The undo precheck's branch-info load (run_undo_commit), the
    /// `_nav_load` pattern.
    _precheck: Option<Task<()>>,
    /// The mapped repositories that are unreachable (store.ts:376-384):
    /// the banner's data, loaded in the same refresh cycle as the log.
    unavailable_roots: Vec<PathBuf>,
    /// The pane's view options (logOptions.ts), the vcs.log toggles.
    log_options: logdepth::LogOptions,
    /// The pane's commit bookmarks (logStore.bookmarks' git-log entries,
    /// logBookmarks.ts).
    commit_bookmarks: Vec<logdepth::CommitBookmark>,
    /// The Branches pane's rows (BranchesPanel.tsx over vcs_branches).
    branch_pane_rows: Vec<logdepth::BranchPaneRow>,
    /// The Branches pane's selected row (useBranchesPane.selected[0]).
    branch_pane_selected: Option<usize>,
    /// The pane collapsed to favorites-only (useBranchesPane's filter).
    branch_pane_favorites_only: bool,
    /// The selected row's selected changed file (the changes.* actions'
    /// target); None = the first file.
    selected_file: Option<usize>,
    /// The Branches pane's load (showBranches on).
    _depth_pane_load: Option<Task<()>>,
    /// One running log-depth op (checkout/delete/patch/rewrite), never
    /// overwritten while live.
    _depth_op: Option<Task<()>>,
    /// The branches.navigate seek.
    _depth_nav: Option<Task<()>>,
    /// The active log tab kind (logStore's LogTab kinds, the same rows
    /// machinery under each).
    log_tab: LogTabKind,
    /// The Branch tab's target branch name (openLogTab's target).
    log_tab_branch: Option<String>,
    /// The graph layout state carried across pages (computeGraph's
    /// continuation) plus the laid-out rows of the loaded page.
    graph_state: graph::GraphState,
    graph_rows: Vec<graph::GraphRow>,
    /// The HEAD row index (GraphCell's head treatment).
    graph_head_row: Option<usize>,
    /// The Users pane's rows (logUsers.ts's fetched list), loaded in the
    /// refresh cycle; empty until it lands.
    user_pane_rows: Vec<String>,
    /// The Users pane's selected author (the filter-by-author click).
    user_pane_selected: Option<usize>,
    /// The Users pane's load (fetchLogUsers).
    _users_load: Option<Task<()>>,
}

impl HistoryToolWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Text or hash", &[])));
        let author_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("User", &[])));
        let message_input = cx.new(|cx| TextareaState::new(window, cx));
        // FilterBar.tsx:178-182: commit on the 300ms debounce.
        cx.subscribe(&filter_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.debounce_filters(cx);
            }
        })
        .detach();
        cx.subscribe(&author_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.debounce_filters(cx);
            }
        })
        .detach();
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            state: HistoryState::Loading,
            generation: 0,
            finished: false,
            loading_more: false,
            expanded: Vec::new(),
            selected: None,
            details: None,
            filters: LogFilters::default(),
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            filter_input,
            author_input,
            dialog: None,
            message_input,
            reset_mode: ide_vcs::ResetMode::Mixed,
            _load: None,
            _page_load: None,
            _file_loads: Vec::new(),
            _details_load: None,
            _nav_load: None,
            _filter_debounce: None,
            _op: None,
            _precheck: None,
            unavailable_roots: Vec::new(),
            log_options: logdepth::LogOptions::default(),
            commit_bookmarks: Vec::new(),
            branch_pane_rows: Vec::new(),
            branch_pane_selected: None,
            branch_pane_favorites_only: false,
            selected_file: None,
            _depth_pane_load: None,
            _depth_op: None,
            _depth_nav: None,
            log_tab: LogTabKind::default(),
            log_tab_branch: None,
            graph_state: graph::GraphState::default(),
            graph_rows: Vec::new(),
            graph_head_row: None,
            user_pane_rows: Vec::new(),
            user_pane_selected: None,
            _users_load: None,
        };
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|window, cx| {
            window.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this.refresh(cx);
        this
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Whether the pane subtree holds focus: the pane root, the reference's
    /// isFocusWithinToolWindow (store.ts:607-612).
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// The uitest / action runner's selected row (log_select verb).
    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    /// go_to_revision's public wrapper for the pane's other modules
    /// (logdepth_actions' reveal/navigate flows, the shell's goToRef
    /// seek).
    pub fn go_to_revision_public(&mut self, revision: String, cx: &mut Context<Self>) {
        self.go_to_revision(revision, cx);
    }

    /// refresh's public wrapper for the shell's post-checkout reload
    /// (slice 12).
    pub fn refresh_public(&mut self, cx: &mut Context<Self>) {
        self.refresh(cx);
    }

    /// The uitest select (log_select verb): selects a row without the
    /// expand toggle the click path rides.
    pub fn uitest_select(&mut self, at: usize, cx: &mut Context<Self>) {
        self.select_row(at, cx);
    }

    /// The uitest row's commit id (vcs_log_open_in_browser verb),
    /// without the selection change log_select makes.
    pub fn uitest_row_commit(&self, at: u32) -> Option<String> {
        let HistoryState::Loaded(rows) = &self.state else { return None };
        rows.get(at as usize).map(|row| row.id.clone())
    }

    /// The unreachable mapped repositories (the uitest assert's data).
    pub fn unavailable_roots(&self) -> &[PathBuf] {
        &self.unavailable_roots
    }

    /// The unavailable-repositories banner (UnavailableReposBanner.tsx,
    /// GitLog.tsx:353 mount): above the toolbar whenever any mapped
    /// repository is unreachable. Retry reloads the page; the events carry
    /// the shell's halves (project refresh, settings page).
    fn unavailable_banner(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.unavailable_roots.is_empty() {
            return div().id("unavailable-repos-banner-absent").into_any_element();
        }
        let loading = matches!(self.state, HistoryState::Loading);
        let roots = self.unavailable_roots.clone();
        crate::vcs::unavailable::banner_view(
            &roots,
            loading,
            cx,
            cx.listener(|this, _: &gpui_kit::gpui::ClickEvent, _, cx| {
                // The pane's own half of Retry: reload the first page.
                this.refresh(cx);
                cx.emit(HistoryToolWindowEvent::BannerRetry);
            }),
            cx.listener(|_, _: &gpui_kit::gpui::ClickEvent, _, cx| {
                cx.emit(HistoryToolWindowEvent::BannerMappings);
            }),
        )
    }

    /// The pending dialog kind for asserts: 0 none, 1 reset, 2 reword,
    /// 3 drop, 4 push-up-to, 5 undo-confirm, 6 checkout-revision,
    /// 7 delete-branch, 8 get-from-revision, 9 extract-changes,
    /// 10 drop-changes.
    pub fn dialog_kind(&self) -> u8 {
        match &self.dialog {
            None => 0,
            Some(HistoryDialog::Reset { .. }) => 1,
            Some(HistoryDialog::Reword { .. }) => 2,
            Some(HistoryDialog::DropConfirm { .. }) => 3,
            Some(HistoryDialog::PushUpTo { .. }) => 4,
            Some(HistoryDialog::UndoConfirm { .. }) => 5,
            Some(HistoryDialog::CheckoutRevision { .. }) => 6,
            Some(HistoryDialog::DeleteBranchConfirm { .. }) => 7,
            Some(HistoryDialog::GetFromRevisionConfirm { .. }) => 8,
            Some(HistoryDialog::ExtractChangesConfirm { .. }) => 9,
            Some(HistoryDialog::DropChangesConfirm { .. }) => 10,
        }
    }

    /// The uitest filter setter: commits the fields without the debounce
    /// (real typing rides the debounce).
    pub fn uitest_set_filters(&mut self, text: String, author: String, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_input.update(cx, |state, cx| state.set_value(text, window, cx));
        self.author_input.update(cx, |state, cx| state.set_value(author, window, cx));
        self.commit_filters(cx);
    }

    /// Commits the filter fields to `filters` and reloads (setLogFilters →
    /// the store's reload effect). Only a change reloads.
    fn commit_filters(&mut self, cx: &mut Context<Self>) {
        let text = self.filter_input.read(cx).value().trim().to_string();
        let author = self.author_input.read(cx).value().trim().to_string();
        if self.filters.text == text && self.filters.author == author {
            return;
        }
        self.filters = LogFilters { text, author };
        self.refresh(cx);
    }

    /// Schedules the debounced filter commit (FilterBar.tsx:178-182).
    fn debounce_filters(&mut self, cx: &mut Context<Self>) {
        self._filter_debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(FILTER_DEBOUNCE_MS)).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.commit_filters(cx);
            });
        }));
    }

    /// Reloads the log, GitLog's refresh; auto-load on open is the reference
    /// behavior (logStore loads a first page on mount).
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.state = HistoryState::Loading;
        self.expanded.clear();
        self.generation += 1;
        self.finished = false;
        self.loading_more = false;
        self.selected = None;
        self.details = None;
        cx.notify();

        let host = ipc::host(cx);
        let generation = self.generation;
        let query = tab_query(self.log_tab, self.log_tab_branch.as_deref(), &self.filters, 0);
        let load = cx.spawn(async move |this, cx| {
            let (result, unavailable) =
                tokio::join!(load_log(&host, query), crate::vcs::unavailable::load_unavailable_roots(&host));
            let _ = this.update(cx, move |history: &mut Self, cx| {
                // A newer refresh ran: this fold is stale, drop it.
                if history.generation != generation {
                    return;
                }
                history.unavailable_roots = unavailable;
                history.set_loaded_page(result);
                cx.notify();
            });
        });
        self._load = Some(load);
        self.load_user_pane(cx);
    }

    /// Folds a landed page into the state and lays the graph out over it
    /// (computeGraph over the raw commits' graph_parents/graph_dashed;
    /// the layout state resets with the page, the seek and filter reloads
    /// both restart it).
    fn set_loaded_page(&mut self, result: ide_core::IdeResult<Vec<Commit>>) {
        self.graph_state = graph::GraphState::default();
        self.graph_rows = Vec::new();
        self.graph_head_row = None;
        self.state = match result {
            Ok(commits) => {
                self.layout_graph_from_commits(&commits);
                HistoryState::Loaded(fold_commits(&commits))
            }
            Err(e) => HistoryState::Failed(e.to_string()),
        };
    }

    /// Lays the page's commits out as graph rows (graph.ts's computeGraph
    /// over graph_parents/graph_dashed; the feed stops stubbing them).
    /// The HEAD row is the first commit the ref decorations mark HEAD
    /// (GraphCell's head flag).
    fn layout_graph_from_commits(&mut self, commits: &[Commit]) {
        let graph_commits: Vec<graph::GraphCommit> = commits.iter().map(graph::graph_commit).collect();
        self.graph_rows = graph::compute_graph(&graph_commits, &mut self.graph_state);
        self.graph_head_row = commits.iter().position(|c| c.refs.iter().any(|r| r.contains("HEAD")));
    }

    /// Load-more, logStore.loadMore: next page after the loaded rows; a
    /// short page flips `finished`, no-op once done (logStore.ts:1076-1090).
    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.finished || self.loading_more {
            return;
        }
        let HistoryState::Loaded(rows) = &self.state else { return };
        let skip = next_skip(rows);
        self.loading_more = true;
        cx.notify();
        let host = ipc::host(cx);
        let generation = self.generation;
        let query = tab_query(self.log_tab, self.log_tab_branch.as_deref(), &self.filters, skip);
        let load = cx.spawn(async move |this, cx| {
            let result = load_log(&host, query).await;
            let _ = this.update(cx, move |history: &mut Self, cx| {
                history.loading_more = false;
                // A refresh ran meanwhile: this page is stale, drop it.
                if history.generation != generation {
                    return;
                }
                if let Ok(commits) = result {
                    if page_finished(commits.len()) {
                        history.finished = true;
                    }
                    if let HistoryState::Loaded(rows) = &mut history.state {
                        // Append with the carried layout state so lanes join
                        // across the page boundary (computeGraph's
                        // continuation).
                        let graph_commits: Vec<graph::GraphCommit> = commits.iter().map(graph::graph_commit).collect();
                        history.graph_rows.extend(graph::compute_graph(&graph_commits, &mut history.graph_state));
                        rows.extend(fold_commits(&commits));
                    }
                }
                cx.notify();
            });
        });
        self._page_load = Some(load);
    }

    /// Selects a row (CommitList's lead selection) and loads its details
    /// pane data: `vcs_log_details` for the message/branches plus
    /// `vcs_log_refs` for the refs column.
    fn select_row(&mut self, at: usize, cx: &mut Context<Self>) {
        let HistoryState::Loaded(rows) = &self.state else { return };
        if at >= rows.len() {
            return;
        }
        self.selected = Some(at);
        self.details = None;
        cx.notify();
        let Some(row) = self.selected_commit() else { return };
        let host = ipc::host(cx);
        let generation = self.generation;
        let revision = row.id.clone();
        self._details_load = Some(cx.spawn(async move |this, cx| {
            let details = ops::log_details(&host, revision.clone()).await;
            let refs = ops::log_refs(&host).await.ok();
            let _ = this.update(cx, move |history: &mut Self, cx| {
                if history.generation != generation {
                    return;
                }
                let refs_value = refs.as_ref().and_then(|map| map.get(&revision));
                history.details = details.ok().map(|d| fold_details(&d, refs_value));
                cx.notify();
            });
        }));
    }

    /// Go-to-parent / go-to-child target: seeks the row whose id matches
    /// (`seek` would jump the server-side window; the loaded rows cover the
    /// honest case, a missing target reloads with `seek`).
    pub(in crate::history) fn go_to_revision(&mut self, revision: String, cx: &mut Context<Self>) {
        let found = match &self.state {
            HistoryState::Loaded(rows) => rows.iter().position(|r| r.id == revision),
            _ => None,
        };
        if let Some(at) = found {
            self.select_row(at, cx);
            return;
        }
        // Not in the loaded rows: seek the server-side log window to it
        // (LogQuery.seek, 50 rows of context around it).
        self.state = HistoryState::Loading;
        self.generation += 1;
        self.finished = true;
        cx.notify();
        let host = ipc::host(cx);
        let generation = self.generation;
        let query = LogQuery { seek: Some(revision.clone()), skip: 0, limit: PAGE_LIMIT, ..Default::default() };
        let load = cx.spawn(async move |this, cx| {
            let result = load_log(&host, query).await;
            let _ = this.update(cx, move |history: &mut Self, cx| {
                if history.generation != generation {
                    return;
                }
                history.set_loaded_page(result);
                // Select the sought commit when the page shows it.
                if let HistoryState::Loaded(rows) = &history.state
                    && let Some(at) = rows.iter().position(|r| r.id == revision)
                {
                    history.selected = Some(at);
                }
                cx.notify();
            });
        });
        self._load = Some(load);
    }

    /// Switches the log tab (selectGitTab over the same rows machinery):
    /// a tab change reloads; the Branch tab's target lands from the pane
    /// rows when that load settles (set_log_tab_branch_from_pane).
    pub fn select_log_tab(&mut self, kind: LogTabKind, cx: &mut Context<Self>) {
        if self.log_tab == kind {
            return;
        }
        self.log_tab = kind;
        if kind == LogTabKind::Branch && self.log_tab_branch.is_none() {
            let host = ipc::host(cx);
            self.load_branch_pane(&host, cx);
        }
        self.refresh(cx);
    }

    /// The Branch tab's target choice after the pane rows load
    /// (openLogTab's target): the current branch wins.
    fn set_log_tab_branch_from_pane(&mut self) {
        if self.log_tab == LogTabKind::Branch && self.log_tab_branch.is_none() {
            self.log_tab_branch = self.branch_pane_rows.iter().find(|r| r.current).map(|r| r.name.clone());
        }
    }

    /// The Users pane's rows load (logUsers.ts fetchLogUsers over
    /// `vcs_log_users`), one fetch per refresh.
    fn load_user_pane(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        self._users_load = Some(cx.spawn(async move |this, cx| {
            let users = ops::log_users(&host).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                if let Ok(users) = users {
                    this.user_pane_rows = users;
                    cx.notify();
                }
            });
        }));
    }

    /// A Users pane row click (the User filter's list pick): the author
    /// commits into the filter field and the pane's selection moves
    /// (FilterBar's User select). Clicking the selected row clears it.
    fn select_user_pane_row(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(author) = self.user_pane_rows.get(at).cloned() else { return };
        let clearing = self.user_pane_selected == Some(at);
        self.user_pane_selected = clearing.then_some(None).flatten();
        let value = if clearing { String::new() } else { author };
        self.author_input.update(cx, |state, cx| state.set_value(value, window, cx));
        self.commit_filters(cx);
    }

    /// Click/Enter on a row: select it and expand its changed files in
    /// place. A second click collapses. Files cache on the row after the
    /// first load.
    fn toggle_row(&mut self, at: usize, cx: &mut Context<Self>) {
        self.select_row(at, cx);
        let HistoryState::Loaded(rows) = &self.state else { return };
        if at >= rows.len() {
            return;
        }
        let expanding = match &mut self.state {
            HistoryState::Loaded(rows) => toggle_expanded(rows.as_mut_slice(), &mut self.expanded, at),
            _ => return,
        };
        cx.notify();
        if !expanding {
            return;
        }
        // Already cached: the flip above is the whole action.
        if let HistoryState::Loaded(rows) = &self.state
            && rows[at].files.is_some()
        {
            return;
        }
        let host = ipc::host(cx);
        let commit = match &self.state {
            HistoryState::Loaded(rows) => rows[at].id.clone(),
            _ => return,
        };
        let load = cx.spawn(async move |this, cx| {
            let result = load_commit_files(&host, commit).await;
            let _ = this.update(cx, move |history: &mut Self, cx| {
                let HistoryState::Loaded(rows) = &mut history.state else { return };
                if let Some(row) = rows.get_mut(at) {
                    row.files = Some(result.unwrap_or_default().into_iter().map(|f| file_row(&f)).collect());
                }
                cx.notify();
            });
        });
        self._file_loads.push(load);
    }

    /// Opens one of the pane's dialogs (stashes.rs's typed dialog family).
    /// The message-editing dialogs preset the field first (needs the window).
    fn open_dialog(&mut self, dialog: HistoryDialog, window: &mut Window, cx: &mut Context<Self>) {
        if let HistoryDialog::Reword { message, .. } = &dialog {
            self.message_input.update(cx, |state, cx| state.set_value(message.clone(), window, cx));
        }
        self.open_dialog_inner(dialog, cx);
    }

    /// The window-free half: the async guards call this after their check;
    /// message fields preset at the call site that owns the window.
    pub(super) fn open_dialog_inner(&mut self, dialog: HistoryDialog, cx: &mut Context<Self>) {
        if let HistoryDialog::Reset { mode, .. } = &dialog {
            self.reset_mode = *mode;
        }
        self.dialog = Some(dialog);
        cx.notify();
    }

    /// Closes the pending dialog (Cancel / Escape).
    fn cancel_dialog(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        cx.notify();
    }

    /// The dialog's primary answer (Reset/Undo Commit/Save/Drop/Push).
    fn submit_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else { return };
        cx.notify();
        match dialog {
            HistoryDialog::Reset { commit, short, .. } => self.run_reset(commit, short, self.reset_mode, cx),
            HistoryDialog::UndoConfirm { commit, short, summary, .. } => {
                self.run_undo(commit, short, summary, cx);
            }
            HistoryDialog::Reword { commit, short, .. } => {
                let message = self.message_input.read(cx).value().trim().to_string();
                if message.is_empty() {
                    return;
                }
                if self._op.is_some() {
                    return;
                }
                let host = ipc::host(cx);
                self._op = Some(cx.spawn(async move |this, cx| {
                    let result = ops::reword(&host, commit, message).await;
                    let _ = this.update(cx, |this: &mut Self, cx| {
                        this._op = None;
                        match result {
                            Ok(_) => {
                                let t = i18n::text_catalogs(cx);
                                let title = t.tx("Commit message of {id} changed", &[("id", short.as_str())]).clone();
                                crate::notifications::notify(
                                    crate::notifications::NotificationLevel::Info,
                                    &title,
                                    None,
                                );
                                this.refresh(cx);
                            }
                            Err(e) => this.report_failure(&e.message.clone(), cx),
                        }
                        cx.notify();
                    });
                }));
            }
            HistoryDialog::DropConfirm { commit, short, parent, .. } => self.run_rewrite(commit, short, parent, cx),
            HistoryDialog::CheckoutRevision { revision, .. } => self.run_checkout_revision(revision, cx),
            HistoryDialog::DeleteBranchConfirm { branch, .. } => self.run_delete_pane_branch(branch, cx),
            HistoryDialog::GetFromRevisionConfirm { commit_id, path, deleted, .. } => {
                self.run_get_from_revision(commit_id, path, deleted, cx)
            }
            HistoryDialog::ExtractChangesConfirm { .. } | HistoryDialog::DropChangesConfirm { .. } => {
                self.run_rewrite_file_changes(dialog, cx)
            }
            HistoryDialog::PushUpTo { commit, .. } => {
                if self._op.is_some() {
                    return;
                }
                let host = ipc::host(cx);
                self._op = Some(cx.spawn(async move |this, cx| {
                    // Push-up-to-here pushes to the first remote (the TS
                    // runs vcs.push with the revision; PushDialog resolves
                    // the destination, the row action has none).
                    let remotes = ops::remotes(&host).await.unwrap_or_default();
                    let Some(remote) = remotes.first().map(|r| r.name.clone()) else {
                        let _ = this.update(cx, |this: &mut Self, cx| {
                            this._op = None;
                            this.report_failure(&i18n::text_catalogs(cx).tx("No remotes configured", &[]).clone(), cx);
                        });
                        return;
                    };
                    let result = ops::push_revision(&host, commit, remote).await;
                    let _ = this.update(cx, |this: &mut Self, cx| {
                        this._op = None;
                        match result {
                            Ok(_) => {
                                crate::notifications::notify(
                                    crate::notifications::NotificationLevel::Info,
                                    &i18n::text_catalogs(cx).tx("Pushed", &[]).clone(),
                                    None,
                                );
                            }
                            Err(e) => this.report_failure(&e.message.clone(), cx),
                        }
                        this.refresh(cx);
                    });
                }));
            }
        }
    }

    /// Undo's op (rebase.tsx:118-140): `vcs_undo_commit`, the success
    /// notice, and the returned message preset into the Commit window
    /// (`useCommit.setState({ message })` — the PrepareCommitMessage pipe).
    fn run_undo(&mut self, commit: String, short: String, summary: String, cx: &mut Context<Self>) {
        if self._op.is_some() {
            return;
        }
        let host = ipc::host(cx);
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ops::undo_commit(&host, commit).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._op = None;
                match result {
                    Ok(message) => {
                        let t = i18n::text_catalogs(cx);
                        let title = t
                            .tx(
                                "Undid commit {id} “{summary}”",
                                &[("id", short.as_str()), ("summary", summary.as_str())],
                            )
                            .clone();
                        crate::notifications::notify(crate::notifications::NotificationLevel::Info, &title, None);
                        // rebase.tsx:132-140: the undone message lands in
                        // the commit box (useCommit.setState({ message })).
                        cx.emit(HistoryToolWindowEvent::PrepareCommitMessage { message });
                        this.refresh(cx);
                    }
                    Err(e) => this.report_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// Reset Current Branch to Here's op (ResetDialog's run): `vcs_operation`
    /// with Reset + the chosen mode, the TS success notice shape
    /// ("Reset <branch> to <short> (<mode>)").
    fn run_reset(&mut self, commit: String, short: String, mode: ide_vcs::ResetMode, cx: &mut Context<Self>) {
        if self._op.is_some() {
            return;
        }
        let host = ipc::host(cx);
        let op = ide_host::ops::vcs::GitOperation::Reset { commit, mode };
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ops::operation(&host, op).await;
            // operations.tsx:752: the success title names the branch —
            // head, "Detached HEAD" when headCommit is set and head is
            // not, else "HEAD".
            let branch = ops::branch_info(&host).await.ok();
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._op = None;
                match result {
                    Ok(_) => {
                        let t = i18n::text_catalogs(cx);
                        let mode_word = match mode {
                            ide_vcs::ResetMode::Soft => "soft",
                            ide_vcs::ResetMode::Mixed => "mixed",
                            ide_vcs::ResetMode::Hard => "hard",
                            ide_vcs::ResetMode::Keep => "keep",
                        };
                        let head_word = match &branch {
                            Some(info) => info.head.clone().unwrap_or_else(|| {
                                if info.head_commit.is_some() {
                                    t.tx("Detached HEAD", &[]).clone()
                                } else {
                                    "HEAD".to_string()
                                }
                            }),
                            None => "HEAD".to_string(),
                        };
                        let title = t
                            .tx(
                                "Reset {head} to {rev} ({mode})",
                                &[("head", head_word.as_str()), ("rev", short.as_str()), ("mode", mode_word)],
                            )
                            .clone();
                        crate::notifications::notify(crate::notifications::NotificationLevel::Info, &title, None);
                        this.refresh(cx);
                    }
                    Err(e) => this.report_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// Drop Commit's op (dropCommit over runRebase): the rewrite range
    /// `base..HEAD` (rewriteHistory, rebase.tsx:165) folded into a plan,
    /// run through `vcs_operation`'s InteractiveRebase arm. `parent` = the
    /// commit's first parent (the range base), passed from the taken
    /// dialog — run_rewrite never reads `self.dialog` (the dialog is gone
    /// by the time it runs).
    fn run_rewrite(&mut self, commit: String, short: String, parent: Option<String>, cx: &mut Context<Self>) {
        if self._op.is_some() {
            return;
        }
        let base = parent;
        self.dialog = None;
        let host = ipc::host(cx);
        let range_str = base.clone().map(|b| format!("{b}..HEAD"));
        self._op = Some(cx.spawn(async move |this, cx| {
            let Some(range_str) = range_str else {
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.report_failure(&i18n::text_catalogs(cx).tx("Cannot drop commit", &[]).clone(), cx);
                });
                return;
            };
            let branch = match ops::branch_info(&host).await {
                Ok(b) => b,
                Err(e) => {
                    let _ = this.update(cx, |this: &mut Self, cx| this.report_failure(&e.message.clone(), cx));
                    return;
                }
            };
            if branch.operation.is_some() {
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.report_failure(&i18n::text_catalogs(cx).tx("Cannot drop commit", &[]).clone(), cx);
                });
                return;
            }
            let log = match ops::log_range(&host, range_str).await {
                Ok(log) => log,
                Err(e) => {
                    let _ = this.update(cx, |this: &mut Self, cx| this.report_failure(&e.message.clone(), cx));
                    return;
                }
            };
            let ids = log.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
            let Some(range) = actions::fold_rewrite_range(base, ids) else {
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.report_failure(
                        &i18n::text_catalogs(cx).tx("The commit is not in the current branch", &[]).clone(),
                        cx,
                    );
                });
                return;
            };
            let entries = actions::drop_plan(&range, &commit);
            let op = ide_host::ops::vcs::GitOperation::InteractiveRebase { base: range.base, entries };
            let result = ops::operation(&host, op).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._op = None;
                match result {
                    Ok(_) => {
                        crate::notifications::notify(
                            crate::notifications::NotificationLevel::Info,
                            &i18n::text_catalogs(cx).tx("Dropped commit {id}", &[("id", short.as_str())]).clone(),
                            None,
                        );
                        this.refresh(cx);
                    }
                    Err(e) => this.report_failure(&e.message.clone(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// The row context menu (commitMenu.ts over the family), branches.rs's
    /// build_row_menu shape.
    fn build_row_menu(weak: gpui_kit::WeakEntity<Self>, menu: PopupMenu, cx: &mut Context<PopupMenu>) -> PopupMenu {
        use actions::LogRowAction::*;
        let items = [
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
            OpenInBrowser,
        ];
        let mut menu = menu;
        for action in items {
            let weak = weak.clone();
            let title = actions::action_title(cx, action);
            let danger = matches!(action, DropCommit | ResetToHere);
            let mut item = PopupMenuItem::new(title).on_click(move |_, window, cx| {
                weak.update(cx, |this, cx| this.run_row_action(action, window, cx)).ok();
            });
            if danger {
                item = item.danger();
            }
            menu = menu.item(item);
        }
        menu
    }

    /// Reports an op failure as an error notification.
    fn report_failure(&mut self, message: &str, cx: &mut Context<Self>) {
        crate::notifications::notify(crate::notifications::NotificationLevel::Error, message, None);
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let HistoryState::Loaded(rows) = &self.state else { return };
        if rows.is_empty() {
            return;
        }
        match event.keystroke.key.as_str() {
            "down" => {
                let at = self.selected.map_or(0, |at| (at + 1).min(rows.len() - 1));
                self.select_row(at, cx);
                cx.stop_propagation();
            }
            "up" => {
                let at = self.selected.map_or(0, |at| at.saturating_sub(1));
                self.select_row(at, cx);
                cx.stop_propagation();
            }
            "enter" => {
                if let Some(at) = self.selected {
                    self.toggle_row(at, cx);
                }
                cx.stop_propagation();
            }
            "escape" if self.dialog.is_some() => {
                self.cancel_dialog(cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn body(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        match &self.state {
            HistoryState::Loading => div().id("history-loading").flex_1().p(px(spacing.two)).child(
                Label::new(i18n::text_catalogs(cx).tx("Loading history…", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted()),
            ),
            HistoryState::Failed(e) => div().id("history-error").flex_1().p(px(spacing.two)).child(
                Label::new(e.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.danger()),
            ),
            HistoryState::Loaded(rows) if rows.is_empty() => {
                // No commits: a fresh repo or no git at all, not an error.
                div().id("history-empty").flex_1().p(px(spacing.two)).child(
                    Label::new(i18n::text_catalogs(cx).tx("No commits", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
            }
            HistoryState::Loaded(rows) => {
                // The graph column (the TS log's leading cell): the laid-out
                // rows of the page, one canvas beside the row column so
                // rails join across rows. The Load More row rides below.
                let graph = graph_paint::graph_cell(
                    self.graph_rows.clone(),
                    COMMIT_ROW_HEIGHT,
                    self.graph_head_row,
                    &self.theme,
                );
                // The page's rows: each commit row plus its expanded files
                // column (children of one page element, graph beside).
                let page_rows: Vec<_> = rows
                    .iter()
                    .enumerate()
                    .map(|(idx, row)| {
                        // Selection highlight: bg-tree-selected (the tree's
                        // selected row token).
                        let selected = self.selected == Some(idx);
                        let commit_row = div()
                            .id(("history-row", idx))
                            .h(px(COMMIT_ROW_HEIGHT))
                            .pl(px(spacing.two))
                            .pr(px(spacing.two))
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .overflow_hidden()
                            .when(selected, |s| s.bg(theme.palette.bg_tree_selected))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(move |history, _: &ClickEvent, _, cx| {
                                history.toggle_row(idx, cx);
                            }))
                            .context_menu({
                                let weak = cx.entity().downgrade();
                                move |menu, _window, cx| Self::build_row_menu(weak.clone(), menu, cx)
                            })
                            .child(
                                Label::new(row.short_id.clone())
                                    .id(("history-hash", idx))
                                    .font_family(typography.font_mono)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                            .child(
                                Label::new(row.summary.clone())
                                    .id(("history-summary", idx))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
                            )
                            .child(div().id(("history-tail", idx)).flex_1())
                            .child(
                                Label::new(row.author.clone())
                                    .id(("history-author", idx))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(
                                Label::new(format_date(row.time_ms))
                                    .id(("history-date", idx))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            );
                        let mut col = div().id(("history-row-col", idx)).flex().flex_col().child(commit_row);
                        // Expanded: the commit's changed files under the row.
                        if self.expanded.contains(&idx) {
                            let files = row
                                .files
                                .as_ref()
                                .map(|files| {
                                    files
                                        .iter()
                                        .map(|f| {
                                            let file_row_click = f.clone();
                                            let commit_for_click = row.clone();
                                            div()
                                                .id(("history-file", idx))
                                                .h(px(row_height(&self.theme)))
                                                .pl(px(spacing.four))
                                                .pr(px(spacing.two))
                                                .flex()
                                                .items_center()
                                                .gap(px(spacing.one))
                                                .overflow_hidden()
                                                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                                .on_click(cx.listener(move |history, _: &ClickEvent, _, cx| {
                                                    let _ = history;
                                                    if let Some(event) =
                                                        file_diff_event(&commit_for_click, &file_row_click)
                                                    {
                                                        cx.emit(event);
                                                    }
                                                }))
                                                .child(
                                                    Label::new(i18n::text_catalogs(cx).tx(kind_key(f.kind), &[]))
                                                        .id(("history-file-kind", idx))
                                                        .font_family(typography.font_ui)
                                                        .text_size(px(typography.fs_small))
                                                        .text_color(theme.ink_faint()),
                                                )
                                                .child(
                                                    Label::new(f.path.clone())
                                                        .id(("history-file-path", idx))
                                                        .font_family(typography.font_mono)
                                                        .text_size(px(typography.fs_small))
                                                        .text_color(theme.ink()),
                                                )
                                        })
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default();
                            if files.is_empty() {
                                // Files loading: an honest placeholder, no fake rows.
                                col = col.child(
                                    div()
                                        .id(("history-files-loading", idx))
                                        .h(px(row_height(&self.theme)))
                                        .pl(px(spacing.four))
                                        .flex()
                                        .items_center()
                                        .child(
                                            Label::new(i18n::text_catalogs(cx).tx("Loading files…", &[]))
                                                .id(("history-files-loading-label", idx))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small))
                                                .text_color(theme.ink_muted()),
                                        ),
                                );
                            } else {
                                col = col.child(
                                    div()
                                        .id(("history-files", idx))
                                        .flex()
                                        .flex_col()
                                        // svnIncoming.tsx:465's List aria: the
                                        // expanded commit's file list.
                                        .aria_label(i18n::text_catalogs(cx).tx("Changed files", &[]))
                                        .children(files),
                                )
                            }
                        }
                        col
                    })
                    .collect();
                let mut list = div()
                    .id("history-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col()
                    .child(div().id("history-rows-scroll").flex().flex_col().child(
                        div().id("history-rows-page").flex().child(graph).child(
                            div().id("history-rows-column").flex_1().min_w_0().flex().flex_col().children(page_rows),
                        ),
                    ));
                // Load More, CommitList's trailing virtual row (CommitList.tsx:
                // 271-284) as an explicit affordance; hidden once done or
                // while a page loads.
                if !self.finished {
                    list = list.child(
                        div()
                            .id("history-load-more")
                            .h(px(COMMIT_ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(|history, _: &ClickEvent, _, cx| {
                                history.load_more(cx);
                            }))
                            .child(
                                Label::new(if self.loading_more {
                                    i18n::text_catalogs(cx).tx("Loading…", &[])
                                } else {
                                    i18n::text_catalogs(cx).tx("Load more", &[])
                                })
                                .id("history-load-more-label")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                            ),
                    );
                }
                // Relative wrapper so the overlay scrollbar hangs off the
                // commit list's box, not the panel: the overlay's layout
                // bounds must equal the scroll viewport (gpui-base
                // scrollbar.rs viewport_from_layout), and it must stay a
                // sibling of the scroll container so the scroll offset
                // never translates it (gpui-fast div.rs begin_children).
                div()
                    .id("history-rows-wrap")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(list)
                    // Themed scrollbar over the commit list. Metrics per the
                    // reference: the history surface declares no own
                    // ::-webkit-scrollbar, it inherits the global one
                    // (styles/global.css:280-298): 10px track, thumb
                    // var(--scrollbar-thumb) with 2px transparent border +
                    // background-clip content-box, radius 6, hover
                    // var(--scrollbar-thumb-hover).
                    .child(
                        div().id("history-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            Scrollbar::vertical(&self.scroll_handle)
                                .id("history-scrollbar-thumb")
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
            }
        }
    }

    /// The filter bar (FilterBar.tsx): text ("Text or hash") and author
    /// ("User") fields; the Change subscriptions in `new` debounce and
    /// commit them (no per-frame work).
    fn filter_bar(&self, _cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        div()
            .id("history-filter-bar")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(BUTTON_HEIGHT))
            .border_b_1()
            .border_color(theme.hairline())
            .child(Input::new(&self.filter_input).id("history-filter-text"))
            .child(Input::new(&self.author_input).id("history-filter-author"))
    }

    /// The details pane of the selected commit (CommitDetails.tsx's
    /// message/branches/refs slice): under the list.
    fn details_pane(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let Some(details) = &self.details else {
            return div().id("history-details-empty").flex_none();
        };
        let t = i18n::text_catalogs(cx);
        let branches = if details.branches.is_empty() { String::new() } else { details.branches.join(", ") };
        div()
            .id("history-details")
            .flex_none()
            .max_h(px(160.0))
            .overflow_hidden()
            .border_t_1()
            .border_color(theme.hairline())
            .p(px(spacing.two))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .child(
                div()
                    .id("history-details-toolbar")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap(px(spacing.one))
                    .child(self.details_toolbar_buttons(cx)),
            )
            .child(
                Label::new(details.message.clone())
                    .id("history-details-message")
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink()),
            )
            .when(!branches.is_empty(), |el| {
                el.child(
                    Label::new(t.tx("Containing branches: {branches}", &[("branches", branches.as_str())]).clone())
                        .id("history-details-branches")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
            })
            .when(!details.refs.is_empty(), |el| {
                el.child(
                    Label::new(details.refs.clone())
                        .id("history-details-refs")
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
            })
    }

    /// The pending dialog, stashes.rs's centered overlay shape.
    fn dialog_overlay(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let Some(dialog) = &self.dialog else { return div().id("history-dialog-empty").flex_none() };
        let t = i18n::text_catalogs(cx);
        let (title, body, ok_label, danger): (String, Option<String>, String, bool) = match dialog {
            HistoryDialog::Reset { short, .. } => (
                t.tx("Reset Current Branch to Here", &[]).clone(),
                Some(t.tx("Reset {ref} to {commit}?", &[("ref", "HEAD"), ("commit", short.as_str())]).clone()),
                t.tx("Reset", &[]).clone(),
                true,
            ),
            HistoryDialog::UndoConfirm { warnings, .. } => {
                (t.tx("Undo Commit", &[]).clone(), Some(warnings.clone()), t.tx("Undo Commit", &[]).clone(), true)
            }
            HistoryDialog::Reword { short, .. } => (
                t.tx("Edit Commit Message", &[]).clone(),
                Some(t.tx("Edit message for commit {hash}", &[("hash", short.as_str())]).clone()),
                t.tx("Save", &[]).clone(),
                false,
            ),
            HistoryDialog::DropConfirm { short, summary, .. } => (
                t.tx("Drop Commit", &[]).clone(),
                Some(
                    t.tx(
                        "Drop commit {id} “{summary}” from the current branch? Its changes are removed.",
                        &[("id", short.as_str()), ("summary", summary.as_str())],
                    )
                    .clone(),
                ),
                t.tx("Drop", &[]).clone(),
                true,
            ),
            HistoryDialog::PushUpTo { short, .. } => (
                t.tx("Push All up to Here", &[]).clone(),
                Some(t.tx("Push all commits up to {commit}?", &[("commit", short.as_str())]).clone()),
                t.tx("Push", &[]).clone(),
                false,
            ),
            HistoryDialog::CheckoutRevision { short, .. } => (
                t.tx("Checkout Revision", &[]).clone(),
                Some(
                    t.tx(
                        "Check out revision {commit}? This detaches HEAD at the commit.",
                        &[("commit", short.as_str())],
                    )
                    .clone(),
                ),
                t.tx("Checkout", &[]).clone(),
                false,
            ),
            HistoryDialog::DeleteBranchConfirm { branch, remote: _ } => (
                t.tx("Delete Branch", &[]).clone(),
                Some(t.tx("Delete branch {branch}?", &[("branch", branch.as_str())]).clone()),
                t.tx("Delete", &[]).clone(),
                true,
            ),
            HistoryDialog::GetFromRevisionConfirm { path, deleted, .. } => {
                let file = path.rsplit('/').next().unwrap_or(path.as_str());
                let body = if *deleted {
                    t.tx("'{file}' is deleted in the revision. Delete the local copy?", &[("file", file)]).clone()
                } else {
                    t.tx(
                        "Replace '{file}' with its content from the revision? Local changes to it are lost.",
                        &[("file", file)],
                    )
                    .clone()
                };
                (t.tx("Get from Revision", &[]).clone(), Some(body), t.tx("Get", &[]).clone(), true)
            }
            HistoryDialog::ExtractChangesConfirm { commit_id, path, .. } => {
                let short: String = commit_id.chars().take(8).collect();
                let file = path.rsplit('/').next().unwrap_or(path.as_str());
                (
                    t.tx("Extract Selected Changes", &[]).clone(),
                    Some(
                        t.tx(
                            "Extract the changes to '{file}' in commit {id} into a new commit?",
                            &[("file", file), ("id", short.as_str())],
                        )
                        .clone(),
                    ),
                    t.tx("Extract", &[]).clone(),
                    true,
                )
            }
            HistoryDialog::DropChangesConfirm { commit_id, path, .. } => {
                let short: String = commit_id.chars().take(8).collect();
                let file = path.rsplit('/').next().unwrap_or(path.as_str());
                (
                    t.tx("Drop Selected Changes", &[]).clone(),
                    Some(
                        t.tx(
                            "Drop the changes to '{file}' in commit {id}? This rewrites the commit.",
                            &[("file", file), ("id", short.as_str())],
                        )
                        .clone(),
                    ),
                    t.tx("Drop", &[]).clone(),
                    true,
                )
            }
        };
        let mut overlay = div()
            .id("history-dialog")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(spacing.island_gap))
            .child(
                div()
                    .id("history-dialog-card")
                    .w(px(420.0))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .bg(theme.palette.bg_popup)
                    .border_1()
                    .border_color(theme.hairline())
                    .p(px(spacing.three))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.two))
                    .child(
                        Label::new(title)
                            .id("history-dialog-title")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
            );
        if let Some(body) = body {
            overlay = overlay.child(
                div().id("history-dialog-body").child(
                    Label::new(body)
                        .id("history-dialog-body-label")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                ),
            );
        }
        // The message field for the message-editing dialogs.
        if matches!(dialog, HistoryDialog::Reword { .. }) {
            overlay = overlay.child(Textarea::new(&self.message_input).h(px(72.0)));
        }
        // The reset mode chooser, RESET_MODES as row buttons.
        if matches!(dialog, HistoryDialog::Reset { .. }) {
            let mut modes = div().id("history-dialog-modes").flex().flex_col().gap(px(spacing.one));
            for (label, mode) in actions::RESET_MODES {
                let active = self.reset_mode == mode;
                modes = modes.child(
                    div()
                        .id(SharedString::from(format!("history-dialog-mode-{label}")))
                        .h(px(BUTTON_HEIGHT))
                        .px(px(spacing.two))
                        .flex()
                        .items_center()
                        .rounded(px(IslandsTheme::RADIUS.small))
                        .when(active, |s| s.bg(theme.palette.bg_tab_selected))
                        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                        .role(Role::Button)
                        .on_click(cx.listener(move |history, _: &ClickEvent, _, cx| {
                            history.reset_mode = mode;
                            cx.notify();
                        }))
                        .child(
                            Label::new(t.tx(label, &[]).clone())
                                .id(SharedString::from(format!("history-dialog-mode-label-{label}")))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink()),
                        ),
                );
            }
            overlay = overlay.child(modes);
        }
        overlay = overlay.child(
            div()
                .id("history-dialog-buttons")
                .flex()
                .justify_end()
                .gap(px(spacing.one))
                .child(
                    div()
                        .id("history-dialog-cancel")
                        .h(px(BUTTON_HEIGHT))
                        .px(px(spacing.two))
                        .flex()
                        .items_center()
                        .rounded(px(IslandsTheme::RADIUS.control))
                        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                        .role(Role::Button)
                        .on_click(cx.listener(|history, _: &ClickEvent, _, cx| {
                            history.cancel_dialog(cx);
                        }))
                        .child(
                            Label::new(t.tx("Cancel", &[]).clone())
                                .id("history-dialog-cancel-label")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                )
                .child(
                    div()
                        .id("history-dialog-ok")
                        .h(px(BUTTON_HEIGHT))
                        .px(px(spacing.two))
                        .flex()
                        .items_center()
                        .rounded(px(IslandsTheme::RADIUS.control))
                        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                        .role(Role::Button)
                        .on_click(cx.listener(move |history, _: &ClickEvent, _, cx| {
                            history.submit_dialog(cx);
                        }))
                        .child(
                            Label::new(ok_label)
                                .id("history-dialog-ok-label")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(if danger { theme.danger() } else { theme.ink() }),
                        ),
                ),
        );
        overlay
    }
}

impl Render for HistoryToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        // The Log tab family (logStore.ts:115-117's kinds) over the same
        // rows machinery; Local/Browse/All captions per the TS log.
        let tab_strip = self.log_tab_strip(cx);
        div()
            .id("history")
            .track_focus(&self.focus_handle)
            .key_context("History")
            .on_key_down(cx.listener(|history, event: &KeyDownEvent, window, cx| {
                history.handle_key(event, window, cx);
            }))
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .when(matches!(self.state, HistoryState::Loading), |el| el)
            .child(self.unavailable_banner(cx))
            .child(tab_strip)
            .child(
                div()
                    .id("history-main-row")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("history-main-column")
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("history-toolbar")
                                    .flex_none()
                                    .h(px(BUTTON_HEIGHT))
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .px(px(spacing.two))
                                    .border_b_1()
                                    .border_color(theme.hairline())
                                    .child(self.toolbar_buttons(cx)),
                            )
                            .child(self.filter_bar(cx))
                            .child(self.body(cx))
                            .child(self.details_pane(cx))
                            .child(self.dialog_overlay(cx)),
                    )
                    // The Users pane (FilterBar's User list as a side pane,
                    // the TS log's users pane).
                    .when(!self.user_pane_rows.is_empty() || self.log_options.show_branches, |row| {
                        row.child(self.users_pane(cx))
                    }),
            )
    }
}

impl HistoryToolWindow {
    /// The Log tab strip (logStore's LogTab kinds over the same rows):
    /// Local, Branch, All Heads; a switch reloads through select_log_tab.
    fn log_tab_strip(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let active = self.log_tab;
        let mut strip = div()
            .id("history-log-tabs")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(BUTTON_HEIGHT))
            .border_b_1()
            .border_color(theme.hairline());
        for kind in [LogTabKind::Local, LogTabKind::Branch, LogTabKind::AllHeads] {
            let selected = kind == active;
            let label = match kind {
                LogTabKind::Branch => match &self.log_tab_branch {
                    // The Branch tab captions its target (openLogTab's
                    // target, the editor tab's label).
                    Some(branch) => t.tx("{branch}", &[("branch", branch.as_str())]),
                    None => t.tx(kind.label_key(), &[]),
                },
                _ => t.tx(kind.label_key(), &[]),
            };
            strip = strip.child(
                div()
                    .id(SharedString::from(format!("history-log-tab-{}", kind.label_key())))
                    .h(px(BUTTON_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .when(selected, |s| s.bg(theme.palette.bg_tab_selected))
                    .when(!selected, |s| s.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .on_click(cx.listener(move |history, _: &ClickEvent, _, cx| {
                        history.select_log_tab(kind, cx);
                    }))
                    .child(
                        Label::new(label)
                            .id(SharedString::from(format!("history-log-tab-{}-label", kind.label_key())))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
                    ),
            );
        }
        strip.into_any_element()
    }

    /// The Users pane (logUsers.ts + FilterBar's User list): the history's
    /// authors, one click filtering the log by author, the selected row
    /// highlighted; a second click clears the filter.
    fn users_pane(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let mut list = div().id("history-users-rows").flex_1().min_h_0().overflow_y_scroll().flex().flex_col();
        if self.user_pane_rows.is_empty() {
            list = list.child(
                div().id("history-users-empty").p(px(spacing.two)).child(
                    Label::new(t.tx("Loading…", &[]))
                        .id("history-users-empty-label")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                ),
            );
        }
        for (idx, author) in self.user_pane_rows.iter().enumerate() {
            let selected = self.user_pane_selected == Some(idx);
            list = list.child(
                div()
                    .id(("history-user-row", idx))
                    .h(px(row_height(&self.theme)))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .when(selected, |s| s.bg(theme.palette.bg_tree_selected))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |history, _: &ClickEvent, window, cx| {
                        history.select_user_pane_row(idx, window, cx);
                    }))
                    .child(
                        Label::new(author.clone())
                            .id(("history-user-row-label", idx))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
                    ),
            );
        }
        div()
            .id("history-users-pane")
            .flex_none()
            .w(px(160.0))
            .border_l_1()
            .border_color(theme.hairline())
            .flex()
            .flex_col()
            .child(
                div()
                    .id("history-users-header")
                    .flex_none()
                    .h(px(BUTTON_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(t.tx("User", &[]))
                            .id("history-users-header-label")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
            )
            .child(list)
    }

    /// GitLog's toolbar (historyActions.tsx): Refresh + the ported log
    /// actions. Each button is one LogDepthAction through
    /// run_log_depth_action; missing host surfaces get the action's honest
    /// notice.
    fn toolbar_buttons(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let mut row = div().id("history-toolbar-buttons").flex().items_center().gap(px(spacing.one));
        let entries: [(&str, &str, logdepth::LogDepthAction); 6] = [
            ("refresh", "Refresh", logdepth::LogDepthAction::Refresh),
            ("goto-ref", "Go to Ref…", logdepth::LogDepthAction::GoToRef),
            ("open-external", "Open External Git Log…", logdepth::LogDepthAction::OpenExternal),
            ("bookmarked", "Bookmarked Commits", logdepth::LogDepthAction::BookmarkedCommits),
            ("recent-filters", "Recent Filters", logdepth::LogDepthAction::RecentFilters),
            ("graph-options", "Graph Options", logdepth::LogDepthAction::GraphOptions),
        ];
        for (id, label_key, action) in entries {
            row = row.child(
                div()
                    .id(SharedString::from(format!("history-toolbar-{id}")))
                    .h(px(BUTTON_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .role(Role::Button)
                    .on_click(cx.listener(move |history, _: &ClickEvent, window, cx| {
                        history.run_log_depth_action(action, window, cx);
                    }))
                    .child(
                        Label::new(t.tx(label_key, &[]).clone())
                            .id(SharedString::from(format!("history-toolbar-{id}-label")))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            );
        }
        row
    }

    /// CommitDetails' toolbar (CommitDetails.tsx:472-547): Show Diff,
    /// Create Patch, Copy as Patch, Revert, Show Only Affected, View
    /// Options, Maximize Commit Message, Expand/Collapse All - each a
    /// `vcs.log.changes.*` id through run_log_depth_action.
    fn details_toolbar_buttons(&self, cx: &Context<Self>) -> impl IntoElement {
        use logdepth::LogDepthAction as D;
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let entries: [(&str, &str, D); 8] = [
            ("show-diff", "Show Diff", D::ChangesShowDiff),
            ("create-patch", "Create Patch…", D::ChangesCreatePatch),
            ("copy-patch", "Copy as Patch", D::ChangesCopyPatch),
            ("revert", "Revert Selected Changes", D::ChangesRevert),
            ("show-only-affected", "Show Only Affected", D::ShowOnlyAffected),
            ("view-options", "View Options", D::ViewOptions),
            ("maximize-message", "Maximize Commit Message", D::ChangesMaximizeMessage),
            ("expand-all", "Expand All", D::ChangesExpandAll),
        ];
        let mut row = div().id("history-details-toolbar-buttons").flex().items_center().gap(px(spacing.one));
        for (id, label_key, action) in entries {
            row = row.child(
                div()
                    .id(SharedString::from(format!("history-details-{id}")))
                    .h(px(BUTTON_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .role(Role::Button)
                    .on_click(cx.listener(move |history, _: &ClickEvent, window, cx| {
                        history.run_log_depth_action(action, window, cx);
                    }))
                    .child(
                        Label::new(t.tx(label_key, &[]).clone())
                            .id(SharedString::from(format!("history-details-{id}-label")))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            );
        }
        row
    }
}

/// Spawns `vcs_log` on the host runtime, the vcs/mod.rs spawn pattern: the op
/// takes no RequestId, staleness is dropped by a generation counter at fold.
pub async fn load_log(host: &Arc<ide_host::Host>, query: LogQuery) -> ide_core::IdeResult<Vec<Commit>> {
    // vcs_log hits tokio spawn_blocking inside the op, so it must run inside
    // the host runtime, never a bare GPUI executor thread.
    let inner = host.clone();
    host.runtime
        .spawn(async move { ide_host::ops::vcs::vcs_log(&inner, WindowRegistry::MAIN, None, query).await })
        .await
        .map_err(|e| ide_core::error::IdeError::internal(e.to_string()))?
}

/// Spawns `vcs_commit_files` for one commit's expand.
pub async fn load_commit_files(
    host: &Arc<ide_host::Host>,
    commit: String,
) -> ide_core::IdeResult<Vec<ide_vcs::ChangedFile>> {
    let inner = host.clone();
    host.runtime
        .spawn(async move { ide_host::ops::vcs::vcs_commit_files(&inner, WindowRegistry::MAIN, None, commit).await })
        .await
        .map_err(|e| ide_core::error::IdeError::internal(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_height_follows_density_tokens() {
        use crate::theme::{Density, IslandsTheme, ThemeMode};
        let normal = IslandsTheme::new(ThemeMode::Light).with_density(Density::Normal);
        let compact = IslandsTheme::new(ThemeMode::Light).with_density(Density::Compact);
        assert_eq!(row_height(&normal), 24.0, "--h-row normal (tokens.css:354)");
        assert_eq!(row_height(&compact), 22.0, "--h-row compact (tokens.css:1593)");
    }

    fn commit(id: &str, summary: &str, author: &str, time_ms: f64) -> Commit {
        commit_with_parents(id, summary, author, time_ms, Vec::new())
    }

    fn commit_with_parents(id: &str, summary: &str, author: &str, time_ms: f64, parents: Vec<String>) -> Commit {
        Commit {
            id: id.to_owned(),
            short_id: id[..7.min(id.len())].to_owned(),
            parents,
            graph_parents: None,
            graph_dashed: Vec::new(),
            history_path: None,
            log_position: None,
            log_total: None,
            log_merge_time_ms: None,
            graph_boundary_parents: Vec::new(),
            on_current_branch: None,
            author: author.to_owned(),
            email: "a@b.c".to_owned(),
            committer: author.to_owned(),
            committer_email: "a@b.c".to_owned(),
            time_ms,
            summary: summary.to_owned(),
            message: summary.to_owned(),
            message_truncated: false,
            refs: Vec::new(),
            commit_time_ms: time_ms,
            dashed: Vec::new(),
        }
    }

    #[test]
    fn folding_keeps_short_hash_summary_author_and_time() {
        let rows = fold_commits(&[
            commit("abcdef1234567890", "fix the thing", "Ada <ada@x>", 1_700_000_000_000.0),
            commit("1234567890abcdef", "add feature", "Grace", 1_700_000_864_000.0),
        ]);
        assert_eq!(rows[0].short_id, "abcdef1");
        assert_eq!(rows[0].summary, "fix the thing");
        assert_eq!(rows[0].author, "Ada", "email stripped");
        assert_eq!(rows[0].time_ms, 1_700_000_000_000.0);
        assert!(rows[0].files.is_none(), "files load on expand only");
        assert_eq!(rows[1].author, "Grace", "no email, kept whole");
    }

    #[test]
    fn first_line_never_leaks_a_multiline_body() {
        assert_eq!(first_line("subject\n\nbody line"), "subject");
        assert_eq!(first_line("  padded  "), "padded");
        assert_eq!(first_line(""), "");
    }

    #[test]
    fn strip_email_handles_both_author_shapes() {
        assert_eq!(strip_email("Ada <ada@x>"), "Ada");
        assert_eq!(strip_email("Ada Lovelace <ada@x>"), "Ada Lovelace");
        assert_eq!(strip_email("Grace"), "Grace");
        assert_eq!(strip_email("  spaced  "), "spaced");
    }

    #[test]
    fn format_date_matches_known_epoch_days() {
        // 2023-11-14 was epoch day 19660; verified against the civil calendar.
        assert_eq!(format_date(1_700_000_000_000.0), "2023-11-14");
        // Epoch itself.
        assert_eq!(format_date(0.0), "1970-01-01");
        // Leap year boundary.
        assert_eq!(format_date(1_709_164_800_000.0), "2024-02-29");
    }

    #[test]
    fn expand_toggle_flips_and_caches_indices() {
        let mut rows = fold_commits(&[commit("aaa", "a", "x", 0.0), commit("bbb", "b", "y", 0.0)]);
        let mut expanded = Vec::new();
        assert!(toggle_expanded(&mut rows, &mut expanded, 1), "first click expands");
        assert_eq!(expanded, vec![1]);
        assert!(!toggle_expanded(&mut rows, &mut expanded, 1), "second click collapses");
        assert!(expanded.is_empty());
        assert!(!toggle_expanded(&mut rows, &mut expanded, 9), "out of range is a no-op");
        assert!(toggle_expanded(&mut rows, &mut expanded, 0));
        assert!(toggle_expanded(&mut rows, &mut expanded, 1));
        assert_eq!(expanded, vec![0, 1], "kept sorted for binary_search");
    }

    #[test]
    fn file_diff_event_uses_first_parent_and_handles_added_files() {
        // commitFileDiffData (diffInput.ts:337-358): parent[0] is the left
        // side; an added file has an absent left side even when a parent exists.
        let rows =
            fold_commits(&[commit_with_parents("deadbeef123", "touch a", "Ada", 1.0, vec!["cafebabecafe".to_owned()])]);
        let row = &rows[0];
        let modified = ChangedFileRow { path: "src/a.rs".into(), old_path: None, kind: ide_vcs::ChangeKind::Modified };
        match file_diff_event(row, &modified).unwrap() {
            HistoryToolWindowEvent::OpenCommitFileDiff { commit_id, parent, path, kind, .. } => {
                assert_eq!(commit_id, "deadbeef123");
                assert_eq!(parent.as_deref(), Some("cafebabecafe"));
                assert_eq!(path, PathBuf::from("src/a.rs"));
                assert_eq!(kind, ide_vcs::ChangeKind::Modified);
            }
            _ => panic!("expected a file diff event"),
        }
        let added = ChangedFileRow { path: "src/new.rs".into(), old_path: None, kind: ide_vcs::ChangeKind::Added };
        match file_diff_event(row, &added).unwrap() {
            HistoryToolWindowEvent::OpenCommitFileDiff { parent, .. } => {
                assert_eq!(parent, None, "added file: left side is absent");
            }
            _ => panic!("expected a file diff event"),
        }
        // Root commit (no parents) with a modified file: also an absent left side.
        let root_rows = fold_commits(&[commit("0000000000", "root", "Ada", 1.0)]);
        match file_diff_event(&root_rows[0], &modified).unwrap() {
            HistoryToolWindowEvent::OpenCommitFileDiff { parent, .. } => assert_eq!(parent, None),
            _ => panic!("expected a file diff event"),
        }
    }

    #[test]
    fn pagination_helpers_follow_the_log_store_rules() {
        // next_skip continues after the loaded rows; a short page means done.
        let rows = fold_commits(&[commit("abc", "s", "A", 1.0), commit("def", "s", "A", 2.0)]);
        assert_eq!(next_skip(&rows), 2);
        assert!(!page_finished(PAGE_LIMIT as usize), "full page: more may exist");
        assert!(page_finished((PAGE_LIMIT - 1) as usize), "short page: done");
        assert_eq!(next_skip(&[]), 0);
    }

    #[test]
    fn kind_keys_match_the_ts_kind_labels() {
        use ide_vcs::ChangeKind;
        assert_eq!(kind_key(ChangeKind::Added), "Added");
        assert_eq!(kind_key(ChangeKind::Untracked), "Added", "CommitDetails.tsx aliases untracked to added");
        assert_eq!(kind_key(ChangeKind::Conflicted), "Merge conflict");
    }

    #[test]
    fn page_query_maps_filters_to_log_query_fields() {
        // Empty filters: the plain page query, no needles.
        let q = page_query(&LogFilters::default(), 0);
        assert_eq!(q.skip, 0);
        assert_eq!(q.limit, PAGE_LIMIT);
        assert!(q.author.is_none() && q.text.is_none());
        // Both set: trimmed needles.
        let q = page_query(&LogFilters { text: " fix ".into(), author: " Ada ".into() }, 40);
        assert_eq!(q.skip, 40);
        assert_eq!(q.author.as_deref(), Some("Ada"));
        assert_eq!(q.text.as_deref(), Some("fix"));
    }

    #[test]
    fn fold_details_joins_message_branches_and_refs() {
        let details = ide_vcs::LogDetails {
            message: "subject\n\nbody".into(),
            containing_branches: vec!["main".into(), "feature".into()],
            signature: "N".into(),
            signer: String::new(),
            key: String::new(),
            fingerprint: String::new(),
        };
        let folded = fold_details(&details, Some(&"HEAD -> main".to_string()));
        assert_eq!(folded.message, "subject\n\nbody");
        assert_eq!(folded.branches, vec!["main", "feature"]);
        assert_eq!(folded.refs, "HEAD -> main");
        // No refs row: empty, not invented.
        let bare = fold_details(&details, None);
        assert_eq!(bare.refs, "");
    }

    #[test]
    fn action_ids_and_titles_match_the_ts_literals() {
        use actions::LogRowAction::*;
        assert_eq!(actions::action_id(CherryPick), "vcs.log.cherryPick");
        assert_eq!(actions::action_id(Revert), "vcs.log.revert");
        assert_eq!(actions::action_id(ResetToHere), "vcs.log.resetToHere");
        assert_eq!(actions::action_id(UndoCommit), "vcs.log.undoCommit");
        assert_eq!(actions::action_id(EditMessage), "vcs.log.editMessage");
        assert_eq!(actions::action_id(DropCommit), "vcs.log.dropCommit");
        assert_eq!(actions::action_id(SquashCommits), "vcs.log.squashCommits");
        assert_eq!(actions::action_id(Fixup), "vcs.log.fixup");
        assert_eq!(actions::action_id(SquashInto), "vcs.log.squashInto");
        assert_eq!(actions::action_id(PushUpToHere), "vcs.log.pushUpToHere");
        assert_eq!(actions::action_id(RebaseOntoCommit), "vcs.log.rebaseOntoCommit");
        assert_eq!(actions::action_id(GoToChild), "vcs.log.goToChild");
        assert_eq!(actions::action_id(GoToParent), "vcs.log.goToParent");
        assert_eq!(actions::action_id(CopyRevision), "vcs.log.copyRevision");
        assert_eq!(actions::action_id(CopyCommitSubject), "vcs.log.copyCommitSubject");
        assert_eq!(actions::action_id(OpenInBrowser), "vcs.log.openInBrowser");
    }

    #[test]
    fn fold_rewrite_range_flips_to_oldest_first_and_refuses_empty() {
        // log returns newest-first; the range is oldest-first, HEAD last.
        let range = actions::fold_rewrite_range(Some("base".into()), vec!["head".into(), "mid".into()]);
        assert_eq!(range.unwrap().commits, vec!["mid", "head"]);
        assert!(actions::fold_rewrite_range(None, Vec::new()).is_none(), "empty range refuses");
    }

    #[test]
    fn drop_plan_marks_only_the_dropped_commit() {
        let range = actions::fold_rewrite_range(None, vec!["c3".into(), "c2".into(), "c1".into()]).unwrap();
        let plan = actions::drop_plan(&range, "c2");
        let actions_of: Vec<_> = plan.iter().map(|e| e.action).collect();
        assert_eq!(
            actions_of,
            vec![ide_vcs::RebaseAction::Pick, ide_vcs::RebaseAction::Drop, ide_vcs::RebaseAction::Pick]
        );
    }
}
