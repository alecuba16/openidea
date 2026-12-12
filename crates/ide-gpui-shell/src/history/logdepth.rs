//! Log-window depth (slice 12): the log's option toggles, commit
//! bookmarks, the inline Branches pane rows and the `vcs.log.*` depth
//! action ids (logPaneActions.ts / historyActions.tsx:298-700 /
//! logBookmarks.ts). Pure model pieces live here for unit tests; the
//! flows in `logdepth_actions.rs` own their Task slots.

use gpui_kit::gpui::App;
use ide_gpui::platform::i18n;

use super::{CommitRow, HistoryState, HistoryToolWindow};

/// The log pane's view options (logOptions.ts): the toggles the
/// `vcs.log.*` palette ids flip.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogOptions {
    /// vcs.log.showBranches (Show Branches, logPaneActions.ts:147).
    pub show_branches: bool,
    /// Collapse Linear Branches (logPaneActions.ts:158): one field
    /// controls both ids — collapseLinear sets true, expandLinear false.
    pub collapse_linear: bool,
    /// Group by Directory (logPaneActions.ts:369).
    pub group_by_directory: bool,
    /// Show Only Affected Changes (logPaneActions.ts:377).
    pub show_only_affected: bool,
    /// Show Diff Preview (logPaneActions.ts:386).
    pub diff_preview: bool,
    /// Not Cherry-Picked Commits highlight (logPaneActions.ts:117,
    /// logStore.cherryHighlight).
    pub cherry_highlight: bool,
}

/// One commit bookmark, useBookmarkPopups' chooser entry
/// (historyActions.tsx:662): the virtual git-log path plus the commit's
/// summary as the bookmark text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitBookmark {
    /// The virtual path, `git-log:{repo}#{id}` (commitBookmarkPath).
    pub path: String,
    /// The commit's summary, the bookmark's text.
    pub text: String,
}

/// commitBookmarkPath (logBookmarks.ts:4): stable virtual bookmark
/// target. The shell is single-root so the repo half stays empty.
pub fn commit_bookmark_path(commit_id: &str) -> String {
    format!("git-log:#{commit_id}")
}

/// parseCommitBookmark (logBookmarks.ts:9): the `{repo, id}` pair or
/// None when the path is not a commit bookmark. Pure, unit-testable.
pub fn parse_commit_bookmark(path: &str) -> Option<(String, String)> {
    let rest = path.strip_prefix("git-log:")?;
    let (repo, id) = rest.split_once('#')?;
    if id.is_empty() {
        return None;
    }
    Some((repo.to_string(), id.to_string()))
}

/// toggleCommitBookmark (logStore.ts:827): the commit's entry flips in
/// the pane's bookmark list. Pure, unit-testable.
pub fn toggle_commit_bookmark(list: &[CommitBookmark], commit_id: &str, summary: &str) -> Vec<CommitBookmark> {
    let path = commit_bookmark_path(commit_id);
    if list.iter().any(|b| b.path == path) {
        let mut kept = list.to_vec();
        kept.retain(|b| b.path != path);
        kept
    } else {
        let mut next = list.to_vec();
        next.push(CommitBookmark { path, text: summary.to_string() });
        next.sort_by(|a, b| a.path.cmp(&b.path));
        next
    }
}

/// The Group by Directory fold's group name (logChanges.ts:226
/// flatFileNodes): the leading directory; a repo-root file groups under
/// its own name. Pure, unit-testable.
pub fn directory_group(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((dir, _)) => dir.to_string(),
        None => path.to_string(),
    }
}

/// One Branches pane row (BranchesPanel.tsx's rows over `vcs_branches`):
/// the branch plus what the pane's toolbar/context actions act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchPaneRow {
    pub name: String,
    /// The upstream ref when the branch has one — Update Selected is
    /// enabled only with one (canUpdateBranch, logPaneActions.ts:103).
    pub upstream: Option<String>,
    pub remote: bool,
    pub current: bool,
    /// Tip commit id (Branch.commit).
    pub tip: String,
}

/// Branch → pane row. Pure, testable.
pub fn branch_pane_row(branch: &ide_vcs::Branch) -> BranchPaneRow {
    BranchPaneRow {
        name: branch.name.clone(),
        upstream: branch.upstream.clone(),
        remote: branch.remote,
        current: branch.current,
        tip: branch.commit.clone(),
    }
}

/// canDeleteBranch (branchOps.ts:1143): not the current branch. Pure,
/// unit-testable.
pub fn can_delete_branch(row: &BranchPaneRow) -> bool {
    !row.current
}

/// The pane's filter (BranchesPanel's text filter), case-insensitive
/// substring like the popup's filter_rows. Pure, unit-testable.
pub fn filter_pane_rows<'a>(rows: &'a [BranchPaneRow], query: &str) -> Vec<&'a BranchPaneRow> {
    let needle = query.trim().to_lowercase();
    rows.iter().filter(|r| r.name.to_lowercase().contains(&needle)).collect()
}

/// One `vcs.log.*` depth action, each id registered once. Commit-scope
/// ids follow the standing registration ruling: they run on the pane's
/// selected commit (selected_commit), an honest notice when none.
/// vcs.log.branches.update is squid's branch-extras lane's id
/// (coordinator fold 2026-12-07), not an arm here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogDepthAction {
    // Option toggles (logPaneActions.ts).
    ShowBranches,
    CollapseLinear,
    ExpandLinear,
    HighlightNotCherryPicked,
    GroupByDirectory,
    ShowOnlyAffected,
    DiffPreview,
    // Toolbar (historyActions.tsx).
    FocusTextFilter,
    GoToRef,
    OpenExternal,
    RevealBookmark,
    MaximizeCommitMessage,
    Refresh,
    BookmarkedCommits,
    RecentFilters,
    GraphOptions,
    ViewOptions,
    // Commit-scoped singletons (historyActions.tsx:473-683).
    CheckoutRevision,
    CheckoutBranch,
    CompareWithLocal,
    CompareVersions,
    ShowFileAtRevision,
    CreatePatch,
    NewBranch,
    NewTag,
    ToggleBookmark,
    ToggleBookmarkWithMnemonic,
    // Branches pane (logPaneActions.ts:176-231).
    BranchesNew,
    BranchesDelete,
    BranchesNavigate,
    BranchesUpdateSelected,
    BranchesRefresh,
    BranchesExpandAll,
    BranchesCollapseAll,
    BranchesGroupByRepository,
    // Commit details toolbar (logPaneActions.ts:240-405 +
    // CommitDetails.tsx:472-547).
    ChangesMaximizeMessage,
    ChangesExpandAll,
    ChangesCollapseAll,
    // Changed files (logPaneActions.ts:240-395).
    ChangesShowDiff,
    ChangesCompareWithLocal,
    ChangesCompareBeforeWithLocal,
    ChangesJumpToSource,
    ChangesOpenRepositoryVersion,
    ChangesCreatePatch,
    ChangesCopyPatch,
    ChangesGetFromRevision,
    ChangesApply,
    ChangesExtract,
    ChangesDrop,
    ChangesRevert,
}

impl LogDepthAction {
    /// The id each action registers under, the TS literal.
    pub fn id(self) -> &'static str {
        match self {
            Self::ShowBranches => "vcs.log.showBranches",
            Self::CollapseLinear => "vcs.log.collapseLinear",
            Self::ExpandLinear => "vcs.log.expandLinear",
            Self::HighlightNotCherryPicked => "vcs.log.highlightNotCherryPicked",
            Self::GroupByDirectory => "vcs.log.changes.groupByDirectory",
            Self::ShowOnlyAffected => "vcs.log.changes.showOnlyAffected",
            Self::DiffPreview => "vcs.log.changes.diffPreview",
            Self::FocusTextFilter => "vcs.log.focusTextFilter",
            Self::GoToRef => "vcs.log.goToRef",
            Self::OpenExternal => "vcs.log.openExternal",
            Self::RevealBookmark => "vcs.log.revealBookmark",
            Self::MaximizeCommitMessage => "vcs.log.maximizeCommitMessage",
            Self::Refresh => "vcs.log.refresh",
            Self::BookmarkedCommits => "vcs.log.showBookmarkedCommits",
            Self::RecentFilters => "vcs.log.recentFilters",
            Self::GraphOptions => "vcs.log.graphOptions",
            Self::ViewOptions => "vcs.log.viewOptions",
            Self::CheckoutRevision => "vcs.log.checkoutRevision",
            Self::CheckoutBranch => "vcs.log.checkoutBranch",
            Self::CompareWithLocal => "vcs.log.compareWithLocal",
            Self::CompareVersions => "vcs.log.compareVersions",
            Self::ShowFileAtRevision => "vcs.log.showFileAtRevision",
            Self::CreatePatch => "vcs.log.createPatch",
            Self::NewBranch => "vcs.log.newBranch",
            Self::NewTag => "vcs.log.newTag",
            Self::ToggleBookmark => "vcs.log.toggleBookmark",
            Self::ToggleBookmarkWithMnemonic => "vcs.log.toggleBookmarkWithMnemonic",
            Self::BranchesNew => "vcs.log.branches.new",
            Self::BranchesDelete => "vcs.log.branches.delete",
            Self::BranchesNavigate => "vcs.log.branches.navigate",
            Self::BranchesUpdateSelected => "vcs.log.branches.update",
            Self::BranchesRefresh => "vcs.log.branches.refresh",
            Self::BranchesExpandAll => "vcs.log.branches.expandAll",
            Self::BranchesCollapseAll => "vcs.log.branches.collapseAll",
            Self::BranchesGroupByRepository => "vcs.log.branches.groupByRepository",
            Self::ChangesMaximizeMessage => "vcs.log.changes.maximizeCommitMessage",
            Self::ChangesExpandAll => "vcs.log.changes.expandAll",
            Self::ChangesCollapseAll => "vcs.log.changes.collapseAll",
            Self::ChangesShowDiff => "vcs.log.changes.showDiff",
            Self::ChangesCompareWithLocal => "vcs.log.changes.compareWithLocal",
            Self::ChangesCompareBeforeWithLocal => "vcs.log.changes.compareBeforeWithLocal",
            Self::ChangesJumpToSource => "vcs.log.changes.jumpToSource",
            Self::ChangesOpenRepositoryVersion => "vcs.log.changes.openRepositoryVersion",
            Self::ChangesCreatePatch => "vcs.log.changes.createPatch",
            Self::ChangesCopyPatch => "vcs.log.changes.copyPatch",
            Self::ChangesGetFromRevision => "vcs.log.changes.getFromRevision",
            Self::ChangesApply => "vcs.log.changes.apply",
            Self::ChangesExtract => "vcs.log.changes.extract",
            Self::ChangesDrop => "vcs.log.changes.drop",
            Self::ChangesRevert => "vcs.log.changes.revert",
        }
    }

    /// The TS title, the palette/menu literal (historyActions.tsx /
    /// logPaneActions.ts), through the catalog.
    pub fn title(self, cx: &App) -> String {
        let t = i18n::text_catalogs(cx);
        let key = match self {
            Self::ShowBranches => "Show Branches",
            Self::CollapseLinear => "Collapse Linear Branches",
            Self::ExpandLinear => "Expand Linear Branches",
            Self::HighlightNotCherryPicked => "Not Cherry-Picked Commits",
            Self::GroupByDirectory => "Group by Directory",
            Self::ShowOnlyAffected => "Show Only Affected Changes",
            Self::DiffPreview => "Show Diff Preview",
            Self::FocusTextFilter => "Focus Text Filter",
            Self::GoToRef => "Go to Hash/Branch/Tag",
            Self::OpenExternal => "Open External Git Log…",
            Self::RevealBookmark => "Show Commit Bookmark",
            Self::MaximizeCommitMessage => "Maximize Commit Message",
            Self::Refresh => "Refresh",
            Self::BookmarkedCommits => "Bookmarked Commits",
            Self::RecentFilters => "Recent Filters",
            Self::GraphOptions => "Graph Options",
            Self::ViewOptions => "View Options",
            Self::CheckoutRevision => "Checkout Revision",
            Self::CheckoutBranch => "Checkout Branch",
            Self::CompareWithLocal => "Compare with Local",
            Self::CompareVersions => "Compare Versions",
            Self::ShowFileAtRevision => "Show File at Revision",
            Self::CreatePatch => "Create Patch…",
            Self::NewBranch => "New Branch…",
            Self::NewTag => "New Tag…",
            Self::ToggleBookmark => "Toggle Commit Bookmark",
            Self::ToggleBookmarkWithMnemonic => "Toggle Commit Bookmark with Mnemonic",
            Self::BranchesNew => "New Branch…",
            Self::BranchesDelete => "Delete Branch",
            Self::BranchesNavigate => "Navigate Log to Selected Branch",
            Self::BranchesUpdateSelected => "Update Selected",
            Self::BranchesRefresh => "Refresh",
            Self::BranchesExpandAll => "Expand All",
            Self::BranchesCollapseAll => "Collapse All",
            Self::BranchesGroupByRepository => "Group by Repository",
            Self::ChangesMaximizeMessage => "Maximize Commit Message",
            Self::ChangesExpandAll => "Expand All",
            Self::ChangesCollapseAll => "Collapse All",
            Self::ChangesShowDiff => "Show Diff",
            Self::ChangesCompareWithLocal => "Compare with Local",
            Self::ChangesCompareBeforeWithLocal => "Compare Before with Local",
            Self::ChangesJumpToSource => "Jump to Source",
            Self::ChangesOpenRepositoryVersion => "Open Repository Version",
            Self::ChangesCreatePatch => "Create Patch…",
            Self::ChangesCopyPatch => "Copy as Patch to Clipboard",
            Self::ChangesGetFromRevision => "Get from Revision",
            Self::ChangesApply => "Apply Selected Changes",
            Self::ChangesExtract => "Extract Selected Changes",
            Self::ChangesDrop => "Drop Selected Changes",
            Self::ChangesRevert => "Revert Selected Changes",
        };
        t.tx(key, &[])
    }

    /// Whether the action flips a `LogOptions` field (the `toggled:`
    /// state the TS palette shows). Pure.
    pub fn toggles(self, options: &LogOptions) -> Option<bool> {
        match self {
            Self::ShowBranches => Some(options.show_branches),
            Self::CollapseLinear | Self::ExpandLinear => Some(options.collapse_linear),
            Self::HighlightNotCherryPicked => Some(options.cherry_highlight),
            Self::GroupByDirectory => Some(options.group_by_directory),
            Self::ShowOnlyAffected => Some(options.show_only_affected),
            Self::DiffPreview => Some(options.diff_preview),
            _ => None,
        }
    }
}

impl HistoryToolWindow {
    /// The pane's view options (logOptions), the toggled palette state
    /// reads it.
    pub fn log_options(&self) -> &LogOptions {
        &self.log_options
    }

    /// The pane's commit bookmarks (logStore.bookmarks' git-log
    /// entries), the row badges and revealBookmark read.
    pub fn commit_bookmarks(&self) -> &[CommitBookmark] {
        &self.commit_bookmarks
    }

    /// The Branches pane's rows, loaded over `vcs_branches` when the
    /// pane shows (BranchesPanel's list).
    pub fn branch_pane_rows(&self) -> &[BranchPaneRow] {
        &self.branch_pane_rows
    }

    /// The Branches pane's selected row index (useBranchesPane's
    /// selected[0]); None before the pane's first click.
    pub fn branch_pane_selected(&self) -> Option<BranchPaneRow> {
        self.branch_pane_rows.get(self.branch_pane_selected?).cloned()
    }

    /// The selected commit row (the standing ruling's target); None
    /// leaves the caller to the honest notice.
    pub fn selected_row(&self) -> Option<CommitRow> {
        match &self.state {
            HistoryState::Loaded(rows) => self.selected.and_then(|at| rows.get(at).cloned()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_commit_bookmark_round_trips() {
        let list = Vec::new();
        let added = toggle_commit_bookmark(&list, "abc123", "Subject");
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].path, "git-log:#abc123");
        assert_eq!(added[0].text, "Subject");
        let removed = toggle_commit_bookmark(&added, "abc123", "Subject");
        assert!(removed.is_empty());
    }

    #[test]
    fn parse_commit_bookmark_entry() {
        assert_eq!(parse_commit_bookmark("git-log:#abc"), Some((String::new(), "abc".into())));
        assert_eq!(parse_commit_bookmark("git-log:/repo#abc"), Some(("/repo".into(), "abc".into())));
        assert_eq!(parse_commit_bookmark("git-log:#"), None);
        assert_eq!(parse_commit_bookmark("src/main.rs"), None);
    }

    #[test]
    fn directory_group_leading_dir() {
        assert_eq!(directory_group("src/a.rs"), "src");
        assert_eq!(directory_group("deep/nested/b.rs"), "deep/nested");
        assert_eq!(directory_group("c.txt"), "c.txt");
    }

    #[test]
    fn can_delete_branch_needs_non_current() {
        let current = BranchPaneRow {
            name: "main".into(),
            upstream: Some("origin/main".into()),
            remote: false,
            current: true,
            tip: "abc".into(),
        };
        assert!(!can_delete_branch(&current));
        let other = BranchPaneRow { current: false, ..current };
        assert!(can_delete_branch(&other));
    }

    #[test]
    fn filter_pane_rows_case_insensitive() {
        let row = |name: &str| BranchPaneRow {
            name: name.into(),
            upstream: None,
            remote: false,
            current: false,
            tip: "abc".into(),
        };
        let rows = vec![row("main"), row("feature/x"), row("origin/main")];
        assert_eq!(filter_pane_rows(&rows, "MAIN").len(), 2);
        assert_eq!(filter_pane_rows(&rows, "feature/").len(), 1);
        assert_eq!(filter_pane_rows(&rows, "").len(), 3);
    }

    #[test]
    fn ids_and_toggle_state() {
        let mut options = LogOptions::default();
        assert_eq!(LogDepthAction::ShowBranches.id(), "vcs.log.showBranches");
        assert_eq!(LogDepthAction::ChangesApply.id(), "vcs.log.changes.apply");
        assert_eq!(LogDepthAction::BranchesNavigate.id(), "vcs.log.branches.navigate");
        assert_eq!(LogDepthAction::ShowFileAtRevision.id(), "vcs.log.showFileAtRevision");
        assert!(!LogDepthAction::ShowBranches.toggles(&options).unwrap());
        options.show_branches = true;
        assert!(LogDepthAction::ShowBranches.toggles(&options).unwrap());
        assert!(LogDepthAction::GoToRef.toggles(&options).is_none());
    }
}
