//! Git Branches popup (A5-1/A5-2): the branch list, its filter and sort,
//! the checkout review loop, and the Create/Rename forms — the pure core
//! of BranchWidget.tsx's popup over `vcs_branches`, plus the overlay entity
//! the shell anchors above the work (BranchesPopupHost). The rows are
//! pluggable: a row resolves to an action (checkout, new-branch-from,
//! rename, copy-name) so A5-3 (delete+undo) can add rows to the same popup
//! instead of a new widget family.

use super::ROW_HEIGHT;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{App, ClipboardItem, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

/// Popup geometry, the NavPickerOverlay panel's (the shell's overlay
/// precedent; the reference anchors to the branch widget, the port has
/// no anchor coordinates on the status bar yet so it centres like the
/// nav pickers).
pub const PANEL_WIDTH: f32 = 420.0;
pub const PANEL_MAX_HEIGHT: f32 = 440.0;
/// The popup's minimum visible height with data: one row plus padding.
const PANEL_MIN_ROWS: f32 = 8.0;

/// One pluggable popup row: a branch name plus what selecting it does
/// (branches.ts BranchRow's action rows over branch rows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowAction {
    /// Check this branch out (vcs_checkout through the review loop).
    Checkout,
    /// Open the Create form from HEAD, no source row (the popup's New
    /// Branch… action row, BranchWidget.tsx:209).
    NewBranch,
    /// Open the Create form with this row as the source (vcs.newBranch's
    /// `{ from }` arg, branchOps.ts newBranch).
    NewFrom,
    /// Delete this branch (branchMenu.ts:238 Delete); only the row
    /// context menu and `branch_row_action delete` set it.
    Delete,
    /// The pending undo offer's row (the TS notification's Restore/Undo
    /// action): Restore after a delete, Undo after a create.
    Undo,
    /// Open the Rename form for this branch (branchMenu.ts:231 Rename…).
    Rename,
    /// Copy the branch name to the clipboard (copyBranchName.ts).
    CopyName,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchPopupRow {
    pub name: String,
    /// Secondary text right of the name: the upstream ref, else empty —
    /// no invented data.
    pub detail: String,
    /// The branch tip commit, for the overwrite guard's merge-base
    /// check (BranchPopup keeps no other tip source).
    pub tip: Option<String>,
    pub remote: bool,
    pub current: bool,
    pub action: RowAction,
}

/// The popup's row list for a branch set: the New Branch… action row
/// first (POPUP_ACTIONS, BranchWidget.tsx:203-211), then the branches —
/// current first, then favorites, then by name (branches.ts byRank;
/// `favorites` = the repo's stored list, None = the main/master
/// defaults), locals before remotes (sortLocal + sortRemote stacked).
pub fn popup_rows(branches: &[ide_vcs::Branch], favorites: Option<&[String]>) -> Vec<BranchPopupRow> {
    let mut local: Vec<&ide_vcs::Branch> = branches.iter().filter(|b| !b.remote).collect();
    let mut remote: Vec<&ide_vcs::Branch> =
        branches.iter().filter(|b| b.remote && !b.name.ends_with("/HEAD")).collect();
    local.sort_by(|a, b| rank(a, favorites).cmp(&rank(b, favorites)).then_with(|| a.name.cmp(&b.name)));
    remote.sort_by(|a, b| rank(a, favorites).cmp(&rank(b, favorites)).then_with(|| a.name.cmp(&b.name)));
    let mut rows: Vec<BranchPopupRow> = std::iter::once(BranchPopupRow {
        name: "New Branch…".to_string(),
        detail: String::new(),
        tip: None,
        remote: false,
        current: false,
        action: RowAction::NewBranch,
    })
    .collect();
    rows.extend(local.into_iter().chain(remote).map(|b| BranchPopupRow {
        name: b.name.clone(),
        detail: upstream_detail(b),
        tip: (!b.commit.is_empty()).then(|| b.commit.clone()),
        remote: b.remote,
        current: b.current,
        action: RowAction::Checkout,
    }));
    rows
}

/// The Create form's initial state for a chosen source row: the name
/// suggestion (branchOps.ts:397-406 `${source}-copy` from the selected
/// branch, else the current branch). The checkout flag defaults on
/// (create flow's checkbox, branchOps.ts:409).
pub fn create_form(source: Option<&BranchPopupRow>, current: Option<&BranchPopupRow>) -> (String, bool) {
    let current_name = current.map(|r| r.name.clone()).unwrap_or_default();
    let name = match source {
        Some(row) => format!("{}-copy", row.name),
        None => current_name.clone(),
    };
    (name, true)
}

/// The Rename form's initial state for a branch row: the old name
/// pre-filled (promptBranchRename, branchOps.ts:822 initial = old name).
pub fn rename_form(row: &BranchPopupRow) -> String {
    row.name.clone()
}

fn rank(b: &ide_vcs::Branch, favorites: Option<&[String]>) -> u8 {
    if b.current {
        0
    } else if ide_vcs::favorites::is_favorite(&b.name, b.remote, favorites) {
        1
    } else {
        2
    }
}

/// The update summary's detail lines (branchUpdateSummary,
/// branchOps.ts:1515-1536): one line per status group, failed branches
/// one line each. Pure data, unit-testable.
pub fn update_summary_lines(
    updates: &[ide_vcs::BranchUpdate],
    t: &ide_gpui::platform::i18n::TextCatalogs,
) -> Vec<String> {
    use ide_vcs::BranchUpdateStatus;
    let names = |status: BranchUpdateStatus| {
        updates.iter().filter(|u| u.status == status).map(|u| u.branch.as_str()).collect::<Vec<&str>>().join(", ")
    };
    let mut lines = Vec::new();
    let updated = updates.iter().filter(|u| u.status == BranchUpdateStatus::Updated).count();
    if updated > 0 {
        lines.push(t.tx("Updated: {names}", &[("names", names(BranchUpdateStatus::Updated).as_str())]));
    }
    let up_to_date = updates.iter().filter(|u| u.status == BranchUpdateStatus::UpToDate).count();
    if up_to_date > 0 {
        lines.push(t.tx("Already up-to-date: {names}", &[("names", names(BranchUpdateStatus::UpToDate).as_str())]));
    }
    if updates.iter().any(|u| u.status == BranchUpdateStatus::NotFastForward) {
        lines.push(t.tx(
            "Not updated, cannot be fast-forwarded: {names}",
            &[("names", names(BranchUpdateStatus::NotFastForward).as_str())],
        ));
    }
    if updates.iter().any(|u| u.status == BranchUpdateStatus::NoUpstream) {
        lines.push(t.tx(
            "Not updated, no tracked branch: {names}",
            &[("names", names(BranchUpdateStatus::NoUpstream).as_str())],
        ));
    }
    for u in updates.iter().filter(|u| u.status == BranchUpdateStatus::Failed) {
        lines.push(t.tx(
            "Failed to update {branch}: {message}",
            &[("branch", u.branch.as_str()), ("message", u.message.as_deref().unwrap_or(""))],
        ));
    }
    lines
}

/// The update summary's title (branchUpdateSummary's `title`): the
/// updated count, else the problem / up-to-date note. Pure data.
pub fn update_summary_title(updates: &[ide_vcs::BranchUpdate], t: &ide_gpui::platform::i18n::TextCatalogs) -> String {
    use ide_vcs::BranchUpdateStatus;
    let updated = updates.iter().filter(|u| u.status == BranchUpdateStatus::Updated).count();
    if updated > 0 {
        if updated == 1 {
            t.tx("Updated {n} branch", &[("n", "1")])
        } else {
            t.tx("Updated {n} branches", &[("n", &updated.to_string())])
        }
    } else if updates.iter().any(|u| {
        matches!(
            u.status,
            BranchUpdateStatus::NotFastForward | BranchUpdateStatus::NoUpstream | BranchUpdateStatus::Failed
        )
    }) {
        t.tx("No branches were updated", &[])
    } else {
        t.tx("Selected branches are up-to-date", &[])
    }
}

/// A name validation error: the catalog key plus the params its text
/// needs (the TS builds these strings inline; the port keeps key+params
/// so the catalog owns the wording).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameError {
    pub key: &'static str,
    pub name: String,
    /// The colliding branch for the conflicts-with error, else empty.
    pub collision: String,
}

impl NameError {
    fn simple(key: &'static str, name: &str) -> Self {
        Self { key, name: name.to_string(), collision: String::new() }
    }

    /// The params the catalog text takes (the {n}/{collision} shapes).
    pub fn params(&self) -> Vec<(&'static str, String)> {
        let mut params = vec![("n", self.name.clone())];
        if !self.collision.is_empty() {
            params.push(("collision", self.collision.clone()));
        }
        params
    }
}

/// Valid-enough git ref name check, the port of validateBranchName
/// (branchOps.ts:97-116, `git check-ref-format` basics). Returns the
/// error, or None when the name is valid. `overwrite` relaxes the
/// local-conflict rule (promptText's overwriteBranch path).
pub fn validate_branch_name(name: &str, overwrite: bool, branches: &[ide_vcs::Branch]) -> Option<NameError> {
    let n = name.trim();
    if n.is_empty() {
        return Some(NameError::simple("Branch name must not be empty", n));
    }
    if n.eq_ignore_ascii_case("head") {
        return Some(NameError::simple("HEAD is a reserved keyword", n));
    }
    if n.chars()
        .any(|c| c.is_whitespace() || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\') || (c as u32) < 0x20)
    {
        return Some(NameError::simple("Branch name contains invalid characters", n));
    }
    if n.starts_with('-')
        || n.starts_with('/')
        || n.ends_with('/')
        || n.ends_with('.')
        || n.ends_with(".lock")
        || n.contains("..")
        || n.contains("//")
        || n.contains("@{")
        || n == "@"
        || n.split('/').any(|part| part.starts_with('.') || part.ends_with(".lock"))
    {
        return Some(NameError::simple("Invalid branch name", n));
    }
    let n_owned = n.to_string();
    let existing = |remote: bool| branches.iter().any(|b| b.remote == remote && b.name == n_owned);
    if existing(true) {
        return Some(NameError::simple("Branch name '{n}' conflicts with a remote branch", n));
    }
    if !overwrite && existing(false) {
        return Some(NameError::simple("Branch '{n}' already exists", n));
    }
    let colliding = branches.iter().find(|b| {
        !b.remote && (b.name.starts_with(&format!("{n_owned}/")) || n_owned.starts_with(&format!("{}/", b.name)))
    });
    if let Some(collision) = colliding {
        return Some(NameError {
            key: "Branch name '{n}' conflicts with '{collision}'",
            name: n_owned,
            collision: collision.name.clone(),
        });
    }
    None
}

/// The Rename form's validation (promptBranchRename, branchOps.ts:815-846):
/// an unchanged name is not a rename, then the same ref rules and a conflict
/// check against every other branch (remote or local, the renamed one
/// excluded).
pub fn validate_rename(from: &str, to: &str, branches: &[ide_vcs::Branch]) -> Option<NameError> {
    if to.trim() == from {
        return Some(NameError::simple("Enter a new name", to.trim()));
    }
    let others: Vec<ide_vcs::Branch> = branches.iter().filter(|b| b.remote || b.name != from).cloned().collect();
    validate_branch_name(to, false, &others)
}

/// The row's right-hand detail: the upstream ref when one is configured
/// (BranchWidget's secondary text), else empty — no invented data.
fn upstream_detail(b: &ide_vcs::Branch) -> String {
    b.upstream.clone().unwrap_or_default()
}

/// The filter over the popup rows: case-insensitive substring on the name
/// (the add-popup filter's plain contains; branches.ts matches the same
/// way on the typed query).
pub fn filter_rows(rows: &[BranchPopupRow], query: &str) -> Vec<BranchPopupRow> {
    let query = query.trim();
    if query.is_empty() {
        return rows.to_vec();
    }
    let needle = query.to_lowercase();
    rows.iter().filter(|r| r.name.to_lowercase().contains(&needle)).cloned().collect()
}

/// What a checkout attempt means to the popup, the honest minimum of
/// reviewCheckout's outcome loop: the first attempt runs Normal; a
/// LocalChanges/UntrackedFiles answer asks the guard question (Smart or
/// cancel), a retry with Smart can still Conflicts (Smart Checkout left
/// conflicts to resolve — switched, with a warning).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckoutAttempt {
    /// `vcs_checkout` with these options.
    Run { mode: ide_vcs::CheckoutMode },
    /// The user cancelled at the guard question; nothing ran.
    Cancelled,
}

/// The guard question for a blocked first attempt. Either dirty files are
/// in the way (`vcs_checkout_affected_files` or the outcome's own list —
/// same shape, repository-relative paths, `removed` for the untracked
/// wording), or the local branch is ahead of its remote and the retry
/// needs the diverged choice (the LocalBranchAhead dialog, branchOps.ts:259).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuardQuestion {
    /// Local changes or untracked files block the switch; Smart stashes
    /// and retries, Don't Checkout cancels.
    DirtyFiles {
        files: Vec<String>,
        /// `true` when the blocking files would be removed by the checkout
        /// (CheckoutOutcome::UntrackedFiles with removed), the dialog's
        /// wording difference.
        removed: bool,
    },
    /// The local branch is ahead of its remote (CheckoutOutcome::
    /// LocalBranchAhead): Rebase onto Remote or Drop Local Commits
    /// (DivergedLocal::Rebase / ::Reset on the retry).
    LocalBranchAhead { local: String, remote: String },
    /// Creating over an existing local branch whose commits would be
    /// dropped (branchOps.ts:466-494: merge-base of the existing tip and
    /// the start point differs from the tip): Drop Local Commits or
    /// back to the form. The merge-base-untouched case skips this
    /// question and overwrites directly.
    OverwriteBranch { name: String },
    /// Deleting a branch Git reported as not fully merged
    /// (DeletedBranch.unmerged): the delete already ran with force
    /// (`branch -D`, write.rs:1553), this is the after-the-fact danger
    /// disclosure — Delete Unmerged Branch moves on, Keep Branch offers
    /// Restore on the follow-up row (the TS notification's Restore
    /// action, notifyBranchDeletion branchOps.ts:921).
    UnmergedDeleted { name: String },
    /// checkoutAndRebase's divergence question (branchOps.ts:1380-1393):
    /// the local branch of a remote row has commits the remote lacks.
    /// Use Local Branch rebases the local commits, Drop Local Commits
    /// resets to the remote tip.
    CheckoutRebaseDrop { branch_name: String },
}

/// The overwrite plan's decision from the merge-base answer
/// (branchOps.ts:476-494): the existing tip is the merge-base of itself
/// and the start point when nothing drops — create with overwrite
/// directly; anything else (or no merge-base at all) drops local commits
/// and needs the danger confirm.
pub fn overwrite_needs_confirm(base: Option<&str>, tip: &str) -> bool {
    !matches!(base, Some(b) if b == tip)
}

/// The after-the-fact question for a delete that came back `unmerged`
/// (DeletedBranch.unmerged, write.rs:1553: Git refused `-d` and the retry
/// force-deleted): disclose it, Restore stays available on the undo row
/// either way.
pub fn delete_question(name: &str, unmerged: bool) -> Option<GuardQuestion> {
    unmerged.then(|| GuardQuestion::UnmergedDeleted { name: name.to_string() })
}

/// The undo receipt for a finished create (branchOps.ts:548-559): the
/// creation's tip receipt plus the branch checked out before it — only
/// when the create checked out — as the previous head to go back to.
pub fn create_undo_offer(
    created: Option<&ide_vcs::BranchCreation>,
    checkout: bool,
    previous_head: Option<ide_vcs::HistoryTip>,
) -> Option<(ide_vcs::BranchCreation, Option<ide_vcs::HistoryTip>)> {
    created.map(|created| (created.clone(), if checkout { previous_head } else { None }))
}

/// Maps a checkout outcome to the next step of the review loop
/// (branchOps.ts reviewCheckout's switch): Done/Conflicts/RestoreFailed
/// end it (Conflicts with a warning note), the blockers re-ask as the
/// guard question, CheckedOutInWorktree ends with the worktree note,
/// LocalBranchAhead asks the diverged question (the A5-2 fold chick
/// approved).
pub fn next_step(outcome: &ide_vcs::CheckoutOutcome) -> NextStep {
    use ide_vcs::CheckoutOutcome;
    match outcome {
        CheckoutOutcome::Done => NextStep::Done,
        CheckoutOutcome::Conflicts { files } => NextStep::DoneWithWarning { files: files.clone() },
        CheckoutOutcome::RestoreFailed { message } => NextStep::DoneWithWarning { files: vec![message.clone()] },
        CheckoutOutcome::LocalChanges { files } => {
            NextStep::Ask(GuardQuestion::DirtyFiles { files: files.clone(), removed: false })
        }
        CheckoutOutcome::UntrackedFiles { files, removed } => {
            NextStep::Ask(GuardQuestion::DirtyFiles { files: files.clone(), removed: *removed })
        }
        CheckoutOutcome::LocalBranchAhead { local, remote } => {
            NextStep::Ask(GuardQuestion::LocalBranchAhead { local: local.clone(), remote: remote.clone() })
        }
        CheckoutOutcome::CheckedOutInWorktree { branch, path } => {
            NextStep::DoneWithWarning { files: vec![format!("{branch}: {}", path.display())] }
        }
    }
}

/// The review loop's verdict for one outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextStep {
    /// Switched; the popup closes and the shell refreshes.
    Done,
    /// Switched, but the listed files need attention (conflicts, restore
    /// failure, worktree note): close plus a notification, the reference's
    /// warning-class outcome.
    DoneWithWarning { files: Vec<String> },
    /// The checkout was blocked; the guard question decides the retry.
    Ask(GuardQuestion),
}

/// What the popup tells the shell: a checkout happened (refresh the
/// Changes window and the branch label), a branch was created or renamed
/// (refresh; the message tells the status bar what happened), or the close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchPopupEvent {
    /// A checkout completed (Done or DoneWithWarning); `warning` carries
    /// the note's file list when it did not land clean.
    CheckedOut {
        branch: String,
        warning: Option<Vec<String>>,
    },
    /// `vcs_create_branch` finished; `checked_out` when the form's
    /// checkbox ran the checkout too (Created and checked out / Created
    /// branch, branchOps.ts:518-524).
    Created {
        branch: String,
        checked_out: bool,
        warning: Option<Vec<String>>,
    },
    /// `vcs_rename_branch` finished (Renamed branch, branchOps.ts:836).
    Renamed {
        from: String,
        to: String,
    },
    /// `vcs_delete_branch` finished (branchOps.ts:1047-1052 →
    /// notifyBranchDeletion): the notification is the shell's to show
    /// ("Deleted branch {name}", "Unmerged commits were discarded" body
    /// when Git force-deleted); the popup stays open with a Restore row
    /// because the notification surface carries no actions.
    Deleted {
        name: String,
        unmerged: bool,
        deleted: ide_vcs::DeletedBranch,
    },
    /// `vcs_restore_branch` finished ("Restored branch {name}").
    Restored {
        name: String,
    },
    /// `vcs_undo_branch_creation` finished (branchOps.ts:548-559's
    /// single-repo subset); the branch is gone (and the previous one
    /// checked out again when it was checked out at create time).
    CreationUndone {
        branch: String,
    },
    /// A delete/restore/undo failed on the host: the message lands as
    /// the warning list (the reference's error notification), the
    /// popup stays as it was.
    OperationFailed {
        message: String,
    },
    /// The rebase-onto finished (the reference's success notification
    /// title); the popup closes.
    Rebased {
        title: String,
    },
    /// The row's Compare with '{current}' menu entry ran
    /// (showCompareBranches); the shell opens the comparison tab.
    CompareRequested {
        comparison: super::branch_compare::BranchComparison,
    },
    Closed,
}

impl EventEmitter<BranchPopupEvent> for BranchPopupOverlay {}

/// The Branches popup overlay: filter field, pluggable rows, keyboard
/// navigation (up/down/enter/escape), the same shape as NavPickerOverlay
/// with branch rows instead of location rows and a checkout action
/// instead of an open.
pub struct BranchPopupOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    branches: Vec<BranchPopupRow>,
    /// The source branch set (popup_rows' input), kept for the favorites
    /// re-rank after a toggle.
    branch_source: Vec<ide_vcs::Branch>,
    /// The project's favorite branches (vcs_favorite_branches_load), the
    /// rank source and the toggle's state.
    favorites: ide_vcs::FavoriteBranches,
    /// The save task while vcs_favorite_branches_save runs, so it is not
    /// dropped (a toggle must persist even if the popup closes first).
    _favorites_save: Option<gpui_kit::Task<()>>,
    /// The update task while `vcs_update_branches` runs, so it is not
    /// dropped.
    _update: Option<gpui_kit::Task<()>>,
    /// The rebase task while the plan build + `vcs_operation` run, so it
    /// is not dropped (the op must finish even if the popup closes).
    _rebase: Option<gpui_kit::Task<()>>,
    /// The prepared checkout-rebase while its divergence question is
    /// pending (checkoutAndRebase's `candidates` + drop decision).
    pending_checkout_rebase: Option<super::branch_rebase::CheckoutRebaseInput>,
    /// The filtered rows for the current query.
    rows: Vec<BranchPopupRow>,
    query_input: gpui_kit::gpui::Entity<InputState>,
    selected: usize,
    /// The checkout task while `vcs_checkout` runs, so it is not dropped.
    _checkout: Option<gpui_kit::Task<()>>,
    /// The guard question while the retry decision is pending; the rows
    /// list is replaced by the question + choice rows.
    guard: Option<GuardQuestion>,
    /// The branch the guard question is about.
    guard_branch: String,
    /// The undo row while a restore/undo-creation is offered (the TS
    /// notification's action, which the shell notification surface
    /// cannot carry): the leading action row after a delete/create.
    undo: Option<UndoOffer>,
    /// The branch the undo offer is about.
    undo_branch: String,
    /// The Create or Rename form while one is open (branchOps.ts's
    /// promptBranchName / promptBranchRename dialogs); the name input is
    /// the form's field.
    form: Option<BranchForm>,
    /// A failed create/rename's host message, shown inline in the form
    /// (the dialog's error line) until the next edit or submit.
    form_error_message: Option<String>,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

/// The Create or Rename form state (the two prompt dialogs' shared shape:
/// one name field plus the mode's extras).
struct BranchForm {
    mode: FormMode,
    /// The branch being renamed (Rename only; Create carries its source
    /// in `source` instead).
    from: String,
    /// The Create form's source start point (None = HEAD), plus the
    /// checkout checkbox (default on, branchOps.ts:409).
    source: Option<String>,
    checkout: bool,
    name_input: gpui_kit::gpui::Entity<InputState>,
    /// The Rename form's unset-upstream checkbox, shown only when the
    /// branch has an upstream (promptBranchRename, branchOps.ts:828).
    unset_upstream: bool,
    has_upstream: bool,
    /// The existing local branch's tip when the form would create over
    /// it — the merge-base input and the overwrite retry's expected tip
    /// (branchOps.ts:476-481).
    overwriting: Option<String>,
}

/// The undo offer after a delete or a create (the TS notification's
/// Restore / Undo action): a leading action row in the popup while the
/// offer stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum UndoOffer {
    /// "Deleted branch {name}" → Restore recreates it at its tip
    /// (notifyBranchDeletion's Restore, vcs_restore_branch).
    Restore(ide_vcs::DeletedBranch),
    /// "Created branch {name}" / "Created and checked out {name}" → Undo
    /// removes it again (eachRepo's undo, vcs_undo_branch_creation);
    /// `created` carries the create's receipt, `previous_head` the
    /// checked-out branch to go back to when the create checked out.
    UndoCreate { created: ide_vcs::BranchCreation, previous_head: Option<ide_vcs::HistoryTip> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormMode {
    /// The New Branch dialog (branchMenu.ts:231 New Branch… / the row's
    /// New Branch from '{name}'…).
    Create,
    /// The Rename dialog (branchMenu.ts Rename…).
    Rename,
}

impl BranchPopupOverlay {
    pub fn new(
        host: Arc<ide_host::Host>,
        branches: Vec<ide_vcs::Branch>,
        favorites: ide_vcs::FavoriteBranches,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query_input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.selected = 0;
                this.sync_rows(cx);
                cx.notify();
            }
        })
        .detach();
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            host,
            branches: Vec::new(),
            branch_source: branches.clone(),
            favorites,
            _favorites_save: None,
            _update: None,
            _rebase: None,
            pending_checkout_rebase: None,
            rows: Vec::new(),
            query_input,
            selected: 0,
            _checkout: None,
            guard: None,
            guard_branch: String::new(),
            undo: None,
            undo_branch: String::new(),
            form: None,
            form_error_message: None,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
        };
        this.branches = popup_rows(&branches, this.favorites.of(""));
        this.rows = this.branches.clone();
        this
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.query_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn query(&self, cx: &App) -> String {
        self.query_input.read(cx).value().to_string()
    }

    /// The visible rows the uitest asserts and the keyboard nav walks.
    pub fn visible_rows(&self) -> &[BranchPopupRow] {
        &self.rows
    }

    /// The guard question pending, if any (the uitest guard assert).
    pub fn guard_pending(&self) -> Option<&GuardQuestion> {
        self.guard.as_ref()
    }

    /// The project's favorites as the row menu's toggle sees them (the
    /// uitest favorites assert).
    pub fn favorites(&self) -> &ide_vcs::FavoriteBranches {
        &self.favorites
    }

    /// The selected row's index (toggleFavorite's target).
    pub fn selected_row(&self) -> usize {
        self.selected
    }

    /// The visible row under the selection, for the row-targeting actions
    /// (rebaseOntoBranch's onto target).
    pub fn selected_branch_row(&self) -> Option<BranchPopupRow> {
        self.rows.get(self.selected).cloned()
    }

    /// The comparison input for the selected row (showCompareBranches,
    /// CompareBranches.tsx:47): the current branch is the repo's head,
    /// the branch rev the row's refspec (branchRef).
    pub fn selected_comparison(&self) -> Option<super::branch_compare::BranchComparison> {
        let row = self.rows.get(self.selected).cloned()?;
        let current = self.branch_source.iter().find(|b| b.current)?;
        let head = current.name.clone();
        Some(super::branch_compare::BranchComparison {
            branch_name: row.name.clone(),
            branch_rev: super::branch_rebase::branch_ref(&row.name, row.remote),
            current_name: head,
            current_rev: super::branch_rebase::branch_ref(&current.name, false),
        })
    }

    /// Update Selected (logPaneActions.ts:198 → updateBranches,
    /// branchOps.ts:1458): fast-forwards the non-current local branches
    /// that have an upstream (`vcs_update_branches`), then reports the
    /// per-branch summary (branchUpdateSummary, branchOps.ts:1515). The
    /// current branch's pull path (RemoteOp pull with the workflow's
    /// rebase flag) is a declared deviation: the shell has no
    /// workflow-settings surface, so the action reports it unchanged.
    pub fn update_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let targets: Vec<String> = self
            .branch_source
            .iter()
            .filter(|b| !b.remote && !b.current && b.upstream.is_some())
            .map(|b| b.name.clone())
            .collect();
        if targets.is_empty() {
            let t = i18n::text_catalogs(cx);
            crate::notifications::notify(
                crate::notifications::NotificationLevel::Info,
                t.tx("Selected branches are up-to-date", &[]).as_str(),
                None,
            );
            return;
        }
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        let _update_task = cx.spawn_in(window, async move |this, cx| {
            let request = ide_gpui::platform::ipc::next_request_id();
            let channel = ide_host::ops::Channel::new(|_line: String| {});
            let result = runtime
                .spawn(async move {
                    ide_host::ops::vcs::vcs_update_branches(
                        &host,
                        ide_gpui::platform::window::WindowRegistry::MAIN,
                        None,
                        request,
                        targets,
                        channel,
                        None,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, |_this: &mut Self, _window, cx| {
                match result {
                    Ok(updates) => {
                        let t = i18n::text_catalogs(cx);
                        let lines = update_summary_lines(&updates, t);
                        let title = update_summary_title(&updates, t);
                        let level = if updates.iter().any(|u| {
                            matches!(
                                u.status,
                                ide_vcs::BranchUpdateStatus::NotFastForward
                                    | ide_vcs::BranchUpdateStatus::NoUpstream
                                    | ide_vcs::BranchUpdateStatus::Failed
                            )
                        }) {
                            crate::notifications::NotificationLevel::Warning
                        } else {
                            crate::notifications::NotificationLevel::Info
                        };
                        let body = lines.join("\n");
                        let message = if body.is_empty() { title } else { format!("{title}\n{body}") };
                        crate::notifications::notify(level, message.as_str(), None);
                    }
                    Err(e) => crate::notifications::notify(
                        crate::notifications::NotificationLevel::Error,
                        &e.to_string(),
                        None,
                    ),
                }
                cx.notify();
            });
        });
        self._update = Some(_update_task);
        cx.notify();
    }

    /// vcs.rebaseOntoBranch (rebaseOntoBranch, branchRebase.ts:63): build
    /// the plan over `vcs_branch_info` + the row's tip, run it through
    /// `vcs_operation` RebaseBranch, and offer the Rollback question when a
    /// completed rebase is followed by a failure. Conflicts surface on the
    /// stopped-operation banner (the merge overlay), not a rollback.
    pub fn start_rebase_onto(&mut self, row: &BranchPopupRow, window: &mut Window, cx: &mut Context<Self>) {
        if self._rebase.is_some() {
            return;
        }
        let host = self.host.clone();
        let branch = row.name.clone();
        let remote = row.remote;
        let tip = row.tip.clone();
        let label = branch.clone();
        self._rebase = Some(cx.spawn_in(window, async move |this, cx| {
            let info = ide_host::ops::vcs::vcs_branch_info(&host, WindowRegistry::MAIN, None).await;
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                let t = i18n::text_catalogs(cx);
                match info {
                    Ok(info) => match super::branch_rebase::plan_rebase_onto(&branch, remote, &info, tip.as_deref()) {
                        Ok(planned) => this.run_planned_rebase(planned, &label, window, cx),
                        Err((key, params)) => {
                            let message = super::branch_rebase::problem_text(key, &params, t);
                            cx.emit(BranchPopupEvent::OperationFailed { message });
                            cx.notify();
                        }
                    },
                    Err(e) => {
                        cx.emit(BranchPopupEvent::OperationFailed { message: e.message.clone() });
                        cx.notify();
                    }
                }
            });
        }));
        cx.notify();
    }

    /// vcs.checkoutAndRebase (checkoutAndRebase, branchOps.ts:1320): the
    /// row's short name, the guards over `vcs_branch_info`, the local
    /// branch's tip from `vcs_branches`, then the divergence check
    /// (`vcs_merge_base` of the local tip and the source tip) before the
    /// `checkoutRebase` operation. The name-conflict rename prompt (an
    /// existing local branch with a different upstream) is the shell's
    /// declared deviation: the local name is kept.
    pub fn start_checkout_rebase(&mut self, row: &BranchPopupRow, window: &mut Window, cx: &mut Context<Self>) {
        if self._rebase.is_some() {
            return;
        }
        let Some(tip) = row.tip.clone() else { return };
        let host = self.host.clone();
        let branch = row.name.clone();
        let remote = row.remote;
        let branch_name = if remote { super::branch_rebase::short_remote_name(&branch) } else { branch.clone() };
        self._rebase = Some(cx.spawn_in(window, async move |this, cx| {
            let info = ide_host::ops::vcs::vcs_branch_info(&host, WindowRegistry::MAIN, None).await;
            let branches = ide_host::ops::vcs::vcs_branches(&host, WindowRegistry::MAIN, None).await;
            // The divergence question's merge-base answer (branchOps.ts:1374-1375),
            // fetched only for a remote row with a differing local tip.
            let merge_base = match (&info, &branches) {
                (Ok(_), Ok(list)) => list
                    .iter()
                    .find(|b| !b.remote && b.name == branch_name)
                    .and_then(|b| (!b.commit.is_empty()).then(|| b.commit.clone()))
                    .filter(|local_tip: &String| remote && local_tip != &tip)
                    .map(|local_tip| {
                        let host = host.clone();
                        let tip_for_base = tip.clone();
                        async move {
                            ide_host::ops::vcs::vcs_merge_base(
                                &host,
                                WindowRegistry::MAIN,
                                None,
                                local_tip.clone(),
                                tip_for_base,
                            )
                            .await
                            .ok()
                            .flatten()
                        }
                    }),
                _ => None,
            };
            let merge_base = match merge_base {
                Some(task) => Some(task.await),
                None => None,
            };
            let _ = this.update_in(cx, |this: &mut Self, _window, cx| {
                let t = i18n::text_catalogs(cx);
                let (Ok(info), Ok(branches)) = (&info, &branches) else {
                    let message = info
                        .as_ref()
                        .err()
                        .map(|e| e.message.clone())
                        .or_else(|| branches.as_ref().err().map(|e| e.message.clone()));
                    cx.emit(BranchPopupEvent::OperationFailed { message: message.unwrap_or_default() });
                    cx.notify();
                    return;
                };
                let input = super::branch_rebase::CheckoutRebaseInput {
                    branch: branch.clone(),
                    remote,
                    source_tip: tip.clone(),
                    branch_tip: branches
                        .iter()
                        .find(|b| !b.remote && b.name == branch_name)
                        .and_then(|b| (!b.commit.is_empty()).then(|| b.commit.clone())),
                };
                if let Some((key, params)) = super::branch_rebase::checkout_rebase_problem(info, &input, &branch_name) {
                    let message = super::branch_rebase::problem_text(key, &params, t);
                    cx.emit(BranchPopupEvent::OperationFailed { message });
                    cx.notify();
                    return;
                }
                let merge_base = merge_base.flatten();
                let divergent = super::branch_rebase::diverged_local(
                    input.branch_tip.as_deref(),
                    input.source_tip.as_str(),
                    merge_base.as_deref(),
                );
                if divergent {
                    // branchOps.ts:1380-1393: the drop-local-commits
                    // question before the run.
                    this.pending_checkout_rebase = Some(input);
                    this.guard = Some(GuardQuestion::CheckoutRebaseDrop { branch_name: branch_name.clone() });
                    cx.notify();
                    return;
                }
                this.run_planned_checkout_rebase(&input, &branch_name, divergent, false, cx);
            });
        }));
        cx.notify();
    }

    /// The CheckoutRebaseDrop answers (branchOps.ts:1391-1392): Use Local
    /// Branch keeps the local commits (drop false), Drop Local Commits
    /// resets to the remote tip.
    fn finish_checkout_rebase(&mut self, drop_local_commits: bool, cx: &mut Context<Self>) {
        let Some(input) = self.pending_checkout_rebase.take() else { return };
        self.guard = None;
        let branch_name =
            if input.remote { super::branch_rebase::short_remote_name(&input.branch) } else { input.branch.clone() };
        self.run_planned_checkout_rebase(&input, &branch_name, true, drop_local_commits, cx);
    }

    /// runBranchRebases' single-plan checkout-rebase run (branchOps.ts:1417,
    /// operation `checkoutRebase`): the plan over the current HEAD, the
    /// `vcs_operation` call, the "Checked out and rebased '{branchName}'"
    /// success notification. Conflicts fall through to the
    /// stopped-operation banner, like the rebase-onto path.
    fn run_planned_checkout_rebase(
        &mut self,
        input: &super::branch_rebase::CheckoutRebaseInput,
        branch_name: &str,
        divergent: bool,
        drop_local_commits: bool,
        cx: &mut Context<Self>,
    ) {
        let host = self.host.clone();
        let branch_name = branch_name.to_string();
        let input = input.clone();
        self._rebase = Some(cx.spawn(async move |this, cx| {
            let info = ide_host::ops::vcs::vcs_branch_info(&host, WindowRegistry::MAIN, None).await;
            let info = match info {
                Ok(info) => info,
                Err(e) => {
                    let message = e.message.clone();
                    let _ = this.update(cx, |_this: &mut Self, cx| {
                        cx.emit(BranchPopupEvent::OperationFailed { message });
                        cx.notify();
                    });
                    return;
                }
            };
            let planned =
                super::branch_rebase::plan_checkout_rebase(&info, &input, &branch_name, divergent, drop_local_commits);
            let op = ide_host::ops::vcs::GitOperation::CheckoutRebase { plan: planned.plan, shelf_batch: None };
            let request = ide_gpui::platform::ipc::next_request_id();
            let channel = ide_host::ops::Channel::new(|_line: String| {});
            let result =
                ide_host::ops::vcs::vcs_operation(&host, WindowRegistry::MAIN, None, request, op, channel).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                let t = i18n::text_catalogs(cx);
                let _ = this;
                match result {
                    Ok(Some(ide_host::ops::vcs::GitOperationResult::Rebased { .. })) => {
                        let title =
                            t.tx("Checked out and rebased '{branchName}'", &[("branchName", branch_name.as_str())]);
                        cx.emit(BranchPopupEvent::Rebased { title });
                    }
                    Ok(_) => {
                        cx.emit(BranchPopupEvent::OperationFailed { message: t.tx("Checkout and Rebase failed", &[]) });
                    }
                    Err(e) => {
                        cx.emit(BranchPopupEvent::OperationFailed { message: e.message.clone() });
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// runBranchRebases' single-plan run (branchRebase.ts:166-242): the
    /// `vcs_operation` call with a request id and a sink channel, the
    /// success notification, the rollback question on a mid-batch failure.
    /// The stopped-rebase conflict path is left to Git itself: the failure
    /// message surfaces and the merge overlay's banner offers the
    /// controls (conflictsInstead's port).
    fn run_planned_rebase(
        &mut self,
        planned: super::branch_rebase::PlannedRebase,
        label: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = self.host.clone();
        let label = label.to_string();
        let op = ide_host::ops::vcs::GitOperation::RebaseBranch { plan: planned.plan, shelf_batch: None };
        self._rebase = Some(cx.spawn(async move |this, cx| {
            let request = ide_gpui::platform::ipc::next_request_id();
            let channel = ide_host::ops::Channel::new(|_line: String| {});
            let result =
                ide_host::ops::vcs::vcs_operation(&host, WindowRegistry::MAIN, None, request, op, channel).await;
            let _ = this.update(cx, |_this: &mut Self, cx| {
                let t = i18n::text_catalogs(cx);
                match result {
                    Ok(Some(ide_host::ops::vcs::GitOperationResult::Rebased { rebased: _ })) => {
                        let title = t.tx("Rebased onto {label}", &[("label", label.as_str())]);
                        cx.emit(BranchPopupEvent::Rebased { title });
                    }
                    Ok(Some(_)) => {
                        cx.emit(BranchPopupEvent::OperationFailed {
                            message: t.tx("The rebase result is unavailable", &[]),
                        });
                    }
                    Ok(None) => {
                        cx.emit(BranchPopupEvent::OperationFailed {
                            message: t.tx("The rebase result is unavailable", &[]),
                        });
                    }
                    Err(e) => {
                        // A stopped rebase fails through the host error; the
                        // merge overlay's banner is the honest surface for
                        // it. Nothing completed before the failure (the
                        // popup is single-repo; runBranchRebases' Rollback
                        // ask fires only when a completed root precedes a
                        // later failure, which needs the multi-root batch).
                        cx.emit(BranchPopupEvent::OperationFailed { message: e.message.clone() });
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Toggles `row`'s favorite star (favoriteMenuItem, branchMenu.ts:68:
    /// Add to Favorites / Remove from Favorites) and saves the list.
    /// The first edit starts from the defaults the rows currently show
    /// (setFavoriteBranch, branchOps.ts:1911-1927).
    pub fn toggle_favorite(&mut self, row: &BranchPopupRow, cx: &mut Context<Self>) {
        // The popup's rows all belong to the one repo the branches load
        // came from (vcs_branches without a repo), so the whole project
        // shares this list — the per-repo map's project root entry.
        let stored = self.favorites.of("").map(|names| names.to_vec()).unwrap_or_else(|| {
            self.branches
                .iter()
                .filter(|r| ide_vcs::favorites::is_favorite(&r.name, r.remote, None))
                .map(|r| r.name.clone())
                .collect()
        });
        let favorite = ide_vcs::favorites::is_favorite(&row.name, row.remote, Some(&stored));
        let names: Vec<String> =
            stored.into_iter().filter(|n| n != &row.name).chain((!favorite).then(|| row.name.clone())).collect();
        self.favorites.set("", Some(names));
        // Rank follows the star (byRank), the rows rebuild.
        let branches: Vec<ide_vcs::Branch> = self.branch_source.clone();
        self.branches = popup_rows(&branches, self.favorites.of(""));
        let host = self.host.clone();
        let favorites = self.favorites.clone();
        self._favorites_save = Some(cx.spawn(async move |_, cx| {
            // The op is synchronous by design (the changelists-save rule:
            // main-thread saves land in order).
            let result = ide_host::ops::vcs::vcs_favorite_branches_save(
                &host,
                ide_gpui::platform::window::WindowRegistry::MAIN,
                favorites,
            );
            if let Err(e) = result {
                cx.update(|_cx| {
                    crate::notifications::notify(crate::notifications::NotificationLevel::Error, &e.to_string(), None);
                });
            }
        }));
        cx.notify();
    }

    /// The undo offer pending, if any: 1 = Restore, 2 = Undo (the
    /// uitest undo assert).
    pub fn undo_pending(&self) -> Option<u8> {
        self.undo.as_ref().map(|offer| match offer {
            UndoOffer::Restore(_) => 1,
            UndoOffer::UndoCreate { .. } => 2,
        })
    }

    /// The open form's mode, if any (the uitest form asserts): 1 = Create,
    /// 2 = Rename.
    pub fn form_mode(&self) -> Option<u8> {
        self.form.as_ref().map(|f| match f.mode {
            FormMode::Create => 1,
            FormMode::Rename => 2,
        })
    }

    /// The Create form (branchMenu.ts:231 New Branch…, or the row's New
    /// Branch from '{name}'… with `source` set): name suggestion seeded
    /// from the source row (create_form), checkout default on.
    /// `suggested` overrides the seeded name (github.issue.createBranch's
    /// issueBranchName slug, issues/input.ts:118).
    pub fn open_create_form(&mut self, source: Option<&BranchPopupRow>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_create_form_with(source, None, window, cx)
    }

    /// The Create form with an explicit name suggestion
    /// (`open_create_form`'s issue-branch shape).
    pub fn open_create_form_with(
        &mut self,
        source: Option<&BranchPopupRow>,
        suggested: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.branches.iter().find(|r| r.current && !r.remote);
        let (name, checkout) = create_form(source, current);
        let name = suggested.unwrap_or(name);
        let source = source.map(|r| r.name.clone());
        let name_input = cx.new(|cx| {
            let mut state =
                InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("New branch name:", &[]));
            state.set_value(name, window, cx);
            state
        });
        self.form = Some(BranchForm {
            mode: FormMode::Create,
            from: String::new(),
            source,
            checkout,
            name_input,
            unset_upstream: false,
            has_upstream: false,
            overwriting: None,
        });
        self.focus_form(window, cx);
        cx.notify();
    }

    /// The Rename form for a branch row (branchMenu.ts Rename…): the old
    /// name pre-filled, the unset-upstream checkbox when an upstream
    /// exists.
    pub fn open_rename_form(&mut self, row: &BranchPopupRow, window: &mut Window, cx: &mut Context<Self>) {
        let name = rename_form(row);
        let has_upstream = !row.detail.is_empty();
        let name_input = cx.new(|cx| {
            let mut state =
                InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("New branch name:", &[]));
            state.set_value(name, window, cx);
            state
        });
        self.form = Some(BranchForm {
            mode: FormMode::Rename,
            from: row.name.clone(),
            source: None,
            checkout: false,
            name_input,
            unset_upstream: false,
            has_upstream,
            overwriting: None,
        });
        self.focus_form(window, cx);
        cx.notify();
    }

    fn focus_form(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(form) = &self.form {
            form.name_input.update(cx, |state, cx| state.focus(window, cx));
        }
    }

    /// Copy Branch Name (copyBranchName.ts) — no host round-trip, the
    /// name is already in the row.
    pub fn copy_name(&self, row: &BranchPopupRow, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(row.name.clone()));
        cx.emit(BranchPopupEvent::Closed);
    }

    /// The form's validation error for the current name, if any.
    pub fn form_error(&self, cx: &App) -> Option<NameError> {
        let form = self.form.as_ref()?;
        let name = form.name_input.read(cx).value().to_string();
        let branches = self
            .branches
            .iter()
            .filter(|r| !r.remote)
            .map(|r| ide_vcs::Branch {
                name: r.name.clone(),
                remote: false,
                current: r.current,
                upstream: (!r.detail.is_empty()).then(|| r.detail.clone()),
                tracked_tip: None,
                ahead: 0,
                behind: 0,
                outgoing: None,
                last_commit_ms: 0.0,
                commit: r.tip.clone().unwrap_or_default(),
            })
            .collect::<Vec<_>>();
        match form.mode {
            FormMode::Create => validate_branch_name(&name, false, &branches),
            FormMode::Rename => validate_rename(&form.from, &name, &branches),
        }
    }

    /// The form's submit (Create/Rename button, Enter in the field).
    /// Creating over an existing local branch goes through the overwrite
    /// plan (branchOps.ts:466-494): merge-base of the existing tip and
    /// the start point decides — equal to the tip means the tip is
    /// untouched, the create proceeds with overwrite directly; a
    /// different merge-base means local commits drop and the danger
    /// question asks first.
    fn submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_ref() else { return };
        if form.mode == FormMode::Create && self.form_error(cx).is_some_and(|e| e.key == "Branch '{n}' already exists")
        {
            self.plan_overwrite(window, cx);
            return;
        }
        if self.form_error(cx).is_some() {
            cx.notify();
            return;
        }
        let name = form.name_input.read(cx).value().trim().to_string();
        match form.mode {
            FormMode::Create => {
                let overwrite = form.overwriting.is_some();
                self.start_create(name, form.source.clone(), form.checkout, overwrite, window, cx)
            }
            FormMode::Rename => {
                let from = form.from.clone();
                let unset = form.unset_upstream;
                self.start_rename(from, name, unset, window, cx);
            }
        }
    }

    /// The overwrite plan for creating over an existing local branch
    /// (branchOps.ts:466-494, single repo): `vcs_merge_base(existing tip,
    /// start || HEAD)` — equal to the tip overwrites directly (nothing
    /// drops), anything else asks the danger question first.
    fn plan_overwrite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_ref() else { return };
        let name = form.name_input.read(cx).value().trim().to_string();
        let start = form.source.clone().unwrap_or_else(|| "HEAD".to_string());
        let Some(tip) = self.branches.iter().find(|r| !r.remote && r.name == name).and_then(|r| r.tip.clone()) else {
            return;
        };
        if let Some(form) = self.form.as_mut() {
            form.overwriting = Some(tip.clone());
        }
        let host = self.host.clone();
        self._checkout = Some(cx.spawn_in(window, async move |this, cx| {
            let base = ide_host::ops::vcs::vcs_merge_base(&host, WindowRegistry::MAIN, None, tip.clone(), start)
                .await
                .ok()
                .flatten();
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                if overwrite_needs_confirm(base.as_deref(), &tip) {
                    // Local commits would drop — the danger question.
                    this.guard = Some(GuardQuestion::OverwriteBranch { name: name.clone() });
                    cx.notify();
                } else {
                    // The existing tip is the start point's ancestor,
                    // creating over it drops nothing — create with
                    // overwrite directly.
                    this.start_overwrite_create(window, cx);
                }
            });
        }));
    }

    /// The OverwriteBranch question's Drop Local Commits answer: re-submit
    /// the pending create with overwrite on.
    fn start_overwrite_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.guard = None;
        let Some(form) = self.form.as_ref() else { return };
        let name = form.name_input.read(cx).value().trim().to_string();
        self.start_create(name, form.source.clone(), form.checkout, true, window, cx);
    }

    /// Delete (branchMenu.ts:238 Delete, branchOps.ts:1047 deleteBranch):
    /// the plain `vcs_delete_branch` call, no confirm — Git's own `-d`
    /// refusal rides the payload as `unmerged` (write.rs:1553 retries
    /// `-D` internally), and the undo row is the safety net.
    pub fn start_delete(&mut self, row: &BranchPopupRow, window: &mut Window, cx: &mut Context<Self>) {
        if row.current {
            // Deleting the checked-out branch is Git's own refusal; keep
            // the honest error surface instead of pre-empting it.
            return;
        }
        let host = self.host.clone();
        let name = row.name.clone();
        self._checkout = Some(cx.spawn_in(window, async move |this, cx| {
            let deleted = ide_host::ops::vcs::vcs_delete_branch(&host, WindowRegistry::MAIN, None, name.clone()).await;
            let _ = this.update_in(cx, |this: &mut Self, _window, cx| match deleted {
                Ok(deleted) => {
                    this.undo = Some(UndoOffer::Restore(deleted.clone()));
                    this.undo_branch = name.clone();
                    this.selected = 0;
                    if let Some(question) = delete_question(&name, deleted.unmerged) {
                        this.guard = Some(question);
                    }
                    cx.notify();
                    cx.emit(BranchPopupEvent::Deleted { name, unmerged: deleted.unmerged, deleted });
                }
                Err(e) => {
                    // The row stays; the message lands as the warning
                    // list (the reference's error notification).
                    cx.emit(BranchPopupEvent::OperationFailed { message: e.message });
                }
            });
        }));
    }

    /// The undo row's Restore answer (notifyBranchDeletion's Restore,
    /// vcs_restore_branch): recreates the deleted branch at its tip.
    fn start_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(UndoOffer::Restore(deleted)) = self.undo.clone() else { return };
        let name = deleted.name.clone();
        self.undo = None;
        let host = self.host.clone();
        self._checkout = Some(cx.spawn_in(window, async move |this, cx| {
            let restored = ide_host::ops::vcs::vcs_restore_branch(&host, WindowRegistry::MAIN, None, deleted).await;
            let _ = this.update_in(cx, |this: &mut Self, _window, cx| match restored {
                Ok(()) => {
                    this.undo_branch = String::new();
                    this.selected = 0;
                    cx.notify();
                    cx.emit(BranchPopupEvent::Restored { name });
                }
                Err(e) => {
                    // The offer stands; the failure is the warning list.
                    cx.emit(BranchPopupEvent::OperationFailed { message: e.message });
                }
            });
        }));
    }

    /// The undo row's Undo answer after a create (eachRepo's undo,
    /// branchOps.ts:548-559 single-repo subset, vcs_undo_branch_creation).
    fn start_undo_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(UndoOffer::UndoCreate { created, previous_head }) = self.undo.clone() else { return };
        let name = self.undo_branch.clone();
        self.undo = None;
        self.undo_branch = String::new();
        let host = self.host.clone();
        self._checkout = Some(cx.spawn_in(window, async move |this, cx| {
            let undone = ide_host::ops::vcs::vcs_undo_branch_creation(
                &host,
                WindowRegistry::MAIN,
                None,
                name.clone(),
                created,
                previous_head,
            )
            .await;
            let _ = this.update_in(cx, |this: &mut Self, _window, cx| match undone {
                Ok(()) => {
                    this.selected = 0;
                    cx.notify();
                    cx.emit(BranchPopupEvent::CreationUndone { branch: name });
                }
                Err(e) => {
                    cx.emit(BranchPopupEvent::OperationFailed { message: e.message });
                }
            });
        }));
    }

    /// Runs `vcs_create_branch` on the host runtime, then folds the
    /// checkout part of `BranchCreationOutcome` through the same review
    /// loop as a plain checkout (branchOps.ts:483-494 create →
    /// reviewCheckout). The undo row replaces the TS notification's
    /// Undo action (branchOps.ts:548-559): `created` plus the branch
    /// checked out before the create, when the create checked out.
    fn start_create(
        &mut self,
        name: String,
        start: Option<String>,
        checkout: bool,
        overwrite: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let expected_tip = self.form.as_ref().and_then(|f| f.overwriting.clone());
        let previous_head = self.branches.iter().find(|r| r.current && !r.remote).and_then(|r| {
            let commit = r.tip.clone()?;
            (!commit.is_empty()).then(|| ide_vcs::HistoryTip { branch: Some(r.name.clone()), commit })
        });
        self.form = None;
        let host = self.host.clone();
        self._checkout = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = ide_host::ops::vcs::vcs_create_branch(
                &host,
                WindowRegistry::MAIN,
                None,
                name.clone(),
                start,
                checkout,
                Some(overwrite),
                expected_tip,
                None,
                None,
            )
            .await;
            let _ = this.update_in(cx, |this: &mut Self, _window, cx| match outcome {
                Ok(outcome) => {
                    this.form = None;
                    // The undo receipt for the offer row (branchOps.ts:548-559).
                    if let Some((created, previous_head)) =
                        create_undo_offer(outcome.created.as_ref(), checkout, previous_head.clone())
                    {
                        this.undo = Some(UndoOffer::UndoCreate { created, previous_head });
                        this.undo_branch = name.clone();
                        this.selected = 0;
                    }
                    if !checkout {
                        cx.emit(BranchPopupEvent::Created { branch: name, checked_out: false, warning: None });
                        return;
                    }
                    match next_step(&outcome.checkout) {
                        NextStep::Done => {
                            cx.emit(BranchPopupEvent::Created { branch: name, checked_out: true, warning: None });
                        }
                        NextStep::DoneWithWarning { files } => {
                            cx.emit(BranchPopupEvent::Created {
                                branch: name,
                                checked_out: true,
                                warning: Some(files),
                            });
                        }
                        NextStep::Ask(question) => {
                            // A blocked create-and-checkout re-asks like a
                            // checkout; the branch itself already exists.
                            this.guard = Some(question);
                            this.guard_branch = name;
                            cx.notify();
                        }
                    }
                }
                Err(e) => {
                    // Keep the form open with the message (the dialog's
                    // inline error), so a retry can fix the name.
                    this.form_error_message = Some(e.message);
                    cx.notify();
                }
            });
        }));
    }

    /// Runs `vcs_rename_branch` on the host runtime (branchOps.ts:786).
    fn start_rename(
        &mut self,
        from: String,
        to: String,
        unset_upstream: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.form = None;
        let host = self.host.clone();
        self._checkout = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = ide_host::ops::vcs::vcs_rename_branch(
                &host,
                WindowRegistry::MAIN,
                None,
                from.clone(),
                to.clone(),
                unset_upstream,
            )
            .await;
            let _ = this.update_in(cx, |this: &mut Self, _window, cx| match outcome {
                Ok(()) => {
                    this.form = None;
                    cx.emit(BranchPopupEvent::Renamed { from, to });
                }
                Err(e) => {
                    this.form_error_message = Some(e.message);
                    cx.notify();
                }
            });
        }));
    }

    /// The uitest form seam: set the open form's name field
    /// (`branch_form_set`).
    pub fn uitest_set_form_name(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &self.form {
            let input = form.name_input.clone();
            input.update(cx, |state, cx| state.set_value(value.to_owned(), window, cx));
        }
        cx.notify();
    }

    /// The uitest form seam: the Create form's checkout checkbox
    /// (`branch_form_checkout`).
    pub fn uitest_toggle_form_checkout(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.form {
            form.checkout = !form.checkout;
        }
        cx.notify();
    }

    /// The uitest form seam: submit (`branch_form_submit`).
    pub fn uitest_submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit_form(window, cx);
    }

    /// Recomputes the visible rows: the filter over the branches with
    /// the pending undo offer's action row prepended (the same leading
    /// slot as the New Branch… row).
    fn sync_rows(&mut self, cx: &App) {
        self.rows = filter_rows(&self.branches, &self.query(cx));
        if self.undo.is_some() {
            self.rows.insert(
                0,
                BranchPopupRow {
                    name: self
                        .undo
                        .as_ref()
                        .map(|offer| match offer {
                            UndoOffer::Restore(_) => "Restore",
                            UndoOffer::UndoCreate { .. } => "Undo",
                        })
                        .unwrap_or_default()
                        .to_string(),
                    detail: String::new(),
                    tip: None,
                    remote: false,
                    current: false,
                    action: RowAction::Undo,
                },
            );
        }
    }

    fn accept_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.undo.clone() {
            Some(UndoOffer::Restore(_)) => self.start_restore(window, cx),
            Some(UndoOffer::UndoCreate { .. }) => self.start_undo_create(window, cx),
            None => {}
        }
    }

    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.form.is_some() {
            // Enter in the form submits it (the dialog's primary button).
            self.submit_form(window, cx);
            return;
        }
        if self.guard.is_some() {
            // Enter on the guard question = the primary choice (Smart
            // Checkout / Rebase onto Remote); Escape cancels.
            self.accept_guard_primary(window, cx);
            return;
        }
        let Some(row) = self.rows.get(self.selected).cloned() else {
            return;
        };
        match row.action {
            RowAction::Checkout => {
                if row.current {
                    // Checking out the branch that is already checked out
                    // is a no-op the reference skips (checkoutBranch's
                    // current guard).
                    cx.emit(BranchPopupEvent::Closed);
                    return;
                }
                self.start_checkout(row.name.clone(), ide_vcs::CheckoutMode::Normal, None, window, cx);
            }
            RowAction::NewBranch => self.open_create_form(None, window, cx),
            RowAction::NewFrom => self.open_create_form(Some(&row), window, cx),
            RowAction::Rename => self.open_rename_form(&row, window, cx),
            RowAction::CopyName => self.copy_name(&row, cx),
            RowAction::Delete => self.start_delete(&row, window, cx),
            RowAction::Undo => self.accept_undo(window, cx),
        }
    }

    /// Runs `vcs_checkout` on the host runtime and folds the outcome
    /// through the review loop: blockers become the guard question,
    /// switched outcomes emit CheckedOut and close. `diverged` carries
    /// the LocalBranchAhead answer (Rebase onto Remote / Drop Local
    /// Commits, CheckoutOptions.diverged).
    fn start_checkout(
        &mut self,
        branch: String,
        mode: ide_vcs::CheckoutMode,
        diverged: Option<ide_vcs::DivergedLocal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = self.host.clone();
        self._checkout = Some(cx.spawn_in(window, async move |this, cx| {
            let inner = host.clone();
            let name = branch.clone();
            let outcome = ide_host::ops::vcs::vcs_checkout(
                &inner,
                WindowRegistry::MAIN,
                None,
                name.clone(),
                false,
                Some(ide_vcs::CheckoutOptions { mode, diverged, ..Default::default() }),
                None,
            )
            .await;
            let _ = this.update_in(cx, |this: &mut Self, _window, cx| match outcome {
                Ok(outcome) => match next_step(&outcome) {
                    NextStep::Done => {
                        cx.emit(BranchPopupEvent::CheckedOut { branch: name, warning: None });
                    }
                    NextStep::DoneWithWarning { files } => {
                        cx.emit(BranchPopupEvent::CheckedOut { branch: name, warning: Some(files) });
                    }
                    NextStep::Ask(question) => {
                        this.guard = Some(question);
                        this.guard_branch = name;
                        cx.notify();
                    }
                },
                Err(e) => {
                    // The honest error surface: close with the message as
                    // the warning list, the reference's error notification.
                    cx.emit(BranchPopupEvent::CheckedOut { branch: name, warning: Some(vec![e.message]) });
                }
            });
        }));
    }

    /// The guard question's primary choice: Smart for dirty files
    /// (vcs_checkout mode smart), Rebase for the diverged question
    /// (the dialog's Rebase onto Remote), Drop Local Commits for the
    /// overwrite question.
    fn accept_guard_primary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.guard.clone() {
            Some(GuardQuestion::DirtyFiles { .. }) => {
                self.retry_guarded(ide_vcs::CheckoutMode::Smart, None, window, cx)
            }
            Some(GuardQuestion::LocalBranchAhead { .. }) => {
                self.retry_guarded(ide_vcs::CheckoutMode::Smart, Some(ide_vcs::DivergedLocal::Rebase), window, cx)
            }
            Some(GuardQuestion::OverwriteBranch { .. }) => self.start_overwrite_create(window, cx),
            // The checkout-rebase question's primary is Use Local Branch
            // (the dialog's primary button).
            Some(GuardQuestion::CheckoutRebaseDrop { .. }) => self.finish_checkout_rebase(false, cx),
            // The delete already ran; the question is the after-the-fact
            // disclosure. Primary moves on and keeps the Restore offer.
            Some(GuardQuestion::UnmergedDeleted { .. }) => {
                self.guard = None;
                cx.notify();
            }
            None => {}
        }
    }

    /// The guard question's decision: the retry options for the pending
    /// question, Cancelled closes the question back to the row list.
    fn retry_guarded(
        &mut self,
        mode: ide_vcs::CheckoutMode,
        diverged: Option<ide_vcs::DivergedLocal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let branch = self.guard_branch.clone();
        self.guard = None;
        if mode == ide_vcs::CheckoutMode::Normal {
            // Cancel: back to the rows, nothing ran.
            cx.notify();
            return;
        }
        self.start_checkout(branch, mode, diverged, window, cx);
    }

    fn cancel_guard(&mut self, cx: &mut Context<Self>) {
        self.guard = None;
        cx.notify();
    }

    /// The row's Compare with '{current}' (showCompareBranches): the
    /// comparison input over the row and the current branch, the shell
    /// opens the tab.
    fn compare_row(&mut self, row: &BranchPopupRow, cx: &mut Context<Self>) {
        let current = self.branch_source.iter().find(|b| b.current).cloned();
        let Some(current) = current else { return };
        cx.emit(BranchPopupEvent::CompareRequested {
            comparison: super::branch_compare::BranchComparison {
                branch_name: row.name.clone(),
                branch_rev: super::branch_rebase::branch_ref(&row.name, row.remote),
                current_name: current.name.clone(),
                current_rev: super::branch_rebase::branch_ref(&current.name, false),
            },
        });
    }

    /// The uitest row selection: index into the visible rows.
    pub fn uitest_select(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.guard.is_some() {
            // 0 = the primary choice, 1 = the question's secondary, 2 =
            // Cancel. The two-answer questions treat 1 as Cancel.
            match (&self.guard, idx) {
                (Some(GuardQuestion::CheckoutRebaseDrop { .. }), 1) => {
                    self.finish_checkout_rebase(true, cx);
                }
                (_, 0) => self.accept_guard_primary(window, cx),
                (_, 1) | (_, 2) => self.cancel_guard(cx),
                _ => {}
            }
            return;
        }
        if idx < self.rows.len() {
            self.selected = idx;
            self.accept(window, cx);
        }
    }

    /// The uitest row action: run a row's context-menu action without
    /// changing the selection (`branch_row_action row action`), the
    /// branchMenu.ts entries (rename / newFrom / copy).
    pub fn uitest_row_action(&mut self, idx: usize, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(idx).cloned() else { return };
        match action {
            "new" => self.open_create_form(None, window, cx),
            "rename" => self.open_rename_form(&row, window, cx),
            "newFrom" => self.open_create_form(Some(&row), window, cx),
            "copy" => self.copy_name(&row, cx),
            "delete" => self.start_delete(&row, window, cx),
            "rebase" => self.start_rebase_onto(&row, window, cx),
            "checkoutRebase" => self.start_checkout_rebase(&row, window, cx),
            "compare" => self.compare_row(&row, cx),
            "favorite" => self.toggle_favorite(&row, cx),
            "update" => self.update_selected(window, cx),
            _ => {}
        }
    }

    /// The uitest undo seam: run the pending offer's action
    /// (`branch_undo`), or drop it (`branch_undo_dismiss`).
    pub fn uitest_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.accept_undo(window, cx);
    }

    pub fn uitest_undo_dismiss(&mut self, cx: &mut Context<Self>) {
        self.undo = None;
        self.undo_branch = String::new();
        self.selected = 0;
        self.sync_rows(cx);
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            if self.guard.is_some() {
                // Escape on a guard question cancels it (back to the form
                // when one is open, else the rows).
                self.cancel_guard(cx);
            } else if self.form.is_some() {
                // Escape in the form cancels it back to the rows.
                self.form = None;
                self.form_error_message = None;
                cx.notify();
            } else if self.undo.is_some() {
                // Escape on the undo offer dismisses it; a second Escape
                // closes the popup.
                self.uitest_undo_dismiss(cx);
            } else {
                cx.emit(BranchPopupEvent::Closed);
            }
            return;
        }
        let len = if self.guard.is_some() { 2 } else { self.rows.len() };
        match event.keystroke.key.as_ref() {
            "enter" => {
                cx.stop_propagation();
                if self.form.is_none() {
                    self.accept(window, cx);
                }
            }
            "up" => {
                cx.stop_propagation();
                if len > 0 {
                    self.selected = (self.selected + len - 1) % len;
                    cx.notify();
                }
            }
            "down" => {
                cx.stop_propagation();
                if len > 0 {
                    self.selected = (self.selected + 1) % len;
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// The row's context menu (branchMenu.ts): New Branch from '{name}'…,
    /// Rename…, Copy Branch Name, Delete (danger). Delete lands with A5-3.
    fn build_row_menu(
        weak: gpui_kit::WeakEntity<Self>,
        menu: PopupMenu,
        row: &BranchPopupRow,
        _window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let tx = i18n::text_catalogs(cx);
        let from_label = tx.tx("New Branch from '{name}'…", &[("name", row.name.as_str())]);
        let delete_label = tx.tx("Delete", &[]);
        // The menu's favorites toggle (favoriteMenuItem, branchMenu.ts:68):
        // the label follows the current star, the click toggles it.
        let favorite = weak
            .upgrade()
            .map(|popup| {
                popup
                    .read(cx)
                    .favorites()
                    .of("")
                    .is_some_and(|list| ide_vcs::favorites::is_favorite(&row.name, row.remote, Some(list)))
            })
            .unwrap_or(false);
        let favorite_label = tx.tx(if favorite { "Remove from Favorites" } else { "Add to Favorites" }, &[]);
        // The current branch's name for the rebase-onto label
        // (`Rebase '{cur}' onto '{b.name}'`, branchMenu.ts:217).
        let current_name = weak
            .upgrade()
            .and_then(|popup| popup.read(cx).branch_source.iter().find(|b| b.current).map(|b| b.name.clone()))
            .unwrap_or_default();
        menu.item(PopupMenuItem::new(from_label).on_click({
            let weak = weak.clone();
            let row = row.clone();
            move |_, window, cx| {
                weak.update(cx, |popup, cx| popup.open_create_form(Some(&row), window, cx)).ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Rename…", &[])).on_click({
            let weak = weak.clone();
            let row = row.clone();
            move |_, window, cx| {
                weak.update(cx, |popup, cx| popup.open_rename_form(&row, window, cx)).ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Copy Branch Name", &[])).on_click({
            let weak = weak.clone();
            let row = row.clone();
            move |_, _, cx| {
                weak.update(cx, |popup, cx| popup.copy_name(&row, cx)).ok();
            }
        }))
        .item(PopupMenuItem::new(favorite_label).on_click({
            let weak = weak.clone();
            let row = row.clone();
            move |_, _, cx| {
                weak.update(cx, |popup, cx| popup.toggle_favorite(&row, cx)).ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Compare with '{current}'", &[("current", current_name.as_str())])).on_click({
            let weak = weak.clone();
            let row = row.clone();
            move |_, _, cx| {
                weak.update(cx, |popup, cx| popup.compare_row(&row, cx)).ok();
            }
        }))
        .item(
            PopupMenuItem::new(tx.tx("Checkout and Rebase onto '{current}'", &[("current", current_name.as_str())]))
                .on_click({
                    let weak = weak.clone();
                    let row = row.clone();
                    move |_, window, cx| {
                        weak.update(cx, |popup, cx| popup.start_checkout_rebase(&row, window, cx)).ok();
                    }
                }),
        )
        .item(
            PopupMenuItem::new(tx.tx(
                "Rebase '{current}' onto '{name}'",
                &[("current", current_name.as_str()), ("name", row.name.as_str())],
            ))
            .on_click({
                let weak = weak.clone();
                let row = row.clone();
                move |_, window, cx| {
                    weak.update(cx, |popup, cx| popup.start_rebase_onto(&row, window, cx)).ok();
                }
            }),
        )
        .map(|menu| {
            // Update Selected rides local rows with an upstream (the menu's
            // update item, canUpdateBranch, logPaneActions.ts:110).
            if row.remote || row.detail.is_empty() {
                menu
            } else {
                menu.item(PopupMenuItem::new(tx.tx("Update Selected", &[])).on_click({
                    let weak = weak.clone();
                    move |_, window, cx| {
                        weak.update(cx, |popup, cx| popup.update_selected(window, cx)).ok();
                    }
                }))
            }
        })
        .item(PopupMenuItem::new(delete_label).danger().on_click({
            let weak = weak.clone();
            let row = row.clone();
            move |_, window, cx| {
                weak.update(cx, |popup, cx| popup.start_delete(&row, window, cx)).ok();
            }
        }))
    }

    fn branch_row(&self, idx: usize, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let active = idx == self.selected;
        let row = self.rows[idx].clone();
        div()
            .id(SharedString::from(format!("branch-popup-row-{idx}")))
            .role(Role::ListItem)
            .aria_label(format!("{} {}", row.name, row.detail))
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .when(active, |s| s.bg(theme.palette.bg_tab_selected))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.selected = idx;
                this.accept(window, cx);
            }))
            .context_menu({
                let weak = cx.entity().downgrade();
                let menu_row = row.clone();
                move |menu, window, cx| BranchPopupOverlay::build_row_menu(weak.clone(), menu, &menu_row, window, cx)
            })
            .child(
                Label::new(row.name.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() }),
            )
            .child(
                div().flex_1().min_w_0().overflow_hidden().child(
                    Label::new(row.detail.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            )
            .into_any_element()
    }

    /// The guard question's body: the LocalChangesReviewDialog for dirty
    /// files, the LocalBranchAhead dialog for a diverged checkout
    /// (branchOps.ts:259-271), each with its two choice rows.
    fn guard_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let question = self.guard.clone();
        let (title, body, choices): (String, Vec<String>, Vec<(&'static str, &'static str)>) = match question {
            Some(GuardQuestion::DirtyFiles { files, removed }) => (
                if removed {
                    tx.tx("The checkout would remove the untracked files:", &[])
                } else {
                    tx.tx("Checkout would overwrite the local changes in these files.", &[])
                },
                files,
                [("Smart Checkout", "Smart Checkout"), ("Don't Checkout", "Don't Checkout")].into_iter().collect(),
            ),
            Some(GuardQuestion::LocalBranchAhead { local, remote }) => {
                let title = tx.tx("Checkout {name}", &[("name", remote.as_str())]);
                let line = tx.tx(
                    "Local branch '{local}' has commits that do not exist in '{remote}'. Rebase '{local}' onto '{remote}', or drop local commits?",
                    &[("local", local.as_str()), ("remote", remote.as_str())],
                );
                (
                    title,
                    vec![line],
                    [("Rebase onto Remote", "Rebase onto Remote"), ("Don't Checkout", "Don't Checkout")]
                        .into_iter()
                        .collect(),
                )
            }
            Some(GuardQuestion::OverwriteBranch { name }) => {
                let title = tx.tx("Overwrite Branch {name}", &[("name", name.as_str())]);
                let line = tx.tx("Overwriting '{name}' will drop local commits.", &[("name", name.as_str())]);
                (
                    title,
                    vec![line],
                    // The TS danger confirm's okLabel plus the dialog's
                    // default cancel button.
                    [("Drop Local Commits", "Drop Local Commits"), ("Cancel", "Cancel")].into_iter().collect(),
                )
            }
            Some(GuardQuestion::UnmergedDeleted { name }) => {
                let title = tx.tx("Deleted branch {name}", &[("name", name.as_str())]);
                let line = tx.tx("Unmerged commits were discarded", &[]);
                (
                    title,
                    vec![line],
                    // Move on; Restore stays on the undo row either way
                    // (the TS notification's actions).
                    [("Delete Unmerged Branch", "Delete Unmerged Branch"), ("Restore", "Restore")]
                        .into_iter()
                        .collect(),
                )
            }
            Some(GuardQuestion::CheckoutRebaseDrop { branch_name }) => {
                let title = tx.tx("Checkout '{name}'", &[("name", branch_name.as_str())]);
                let line = tx.tx(
                    "Local branch '{branchName}' has commits that do not exist in '{name}'. Which commits should be rebased onto the current branch?",
                    &[("branchName", branch_name.as_str()), ("name", branch_name.as_str())],
                );
                (
                    title,
                    vec![line],
                    // branchOps.ts:1385-1389: Use Local Branch (primary),
                    // Drop Local Commits, Cancel.
                    [
                        ("Use Local Branch", "Use Local Branch"),
                        ("Drop Local Commits", "Drop Local Commits"),
                        ("Cancel", "Cancel"),
                    ]
                    .into_iter()
                    .collect(),
                )
            }
            None => (String::new(), Vec::new(), Vec::new()),
        };
        let mut files = div().id("branch-popup-guard-files").flex().flex_col().gap(px(spacing.half));
        for file in &body {
            files = files.child(
                Label::new(file.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            );
        }
        let mut rows = div().id("branch-popup-guard-rows").flex().flex_col().gap(px(spacing.half)).pt(px(spacing.one));
        for (idx, (label, key)) in choices.into_iter().enumerate() {
            let theme_row = theme.clone();
            let active = idx == self.selected;
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("branch-popup-guard-row-{idx}")))
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(label)
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(active, |s| s.bg(theme_row.palette.bg_tab_selected))
                    .hover(|s| s.bg(theme_row.palette.bg_stripe_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.uitest_select(idx, window, cx);
                    }))
                    .child(
                        Label::new(tx.tx(key, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme_row.ink()),
                    ),
            );
        }
        div()
            .id("branch-popup-guard")
            .flex()
            .flex_col()
            .p(px(spacing.one))
            .child(
                Label::new(title)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(files)
            .child(rows)
    }

    /// The Create/Rename form body (promptBranchName/promptBranchRename's
    /// dialog): the name input, its inline validation error or the host
    /// error, the mode's checkbox, and the Cancel/Create (or Rename)
    /// buttons.
    fn form_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let Some(form) = self.form.as_ref() else {
            return div().id("branch-popup-form-empty").into_any_element();
        };
        let title = match form.mode {
            FormMode::Create => match &form.source {
                Some(source) => tx.tx("New Branch from '{name}'…", &[("name", source.as_str())]),
                None => tx.tx("New Branch…", &[]),
            },
            FormMode::Rename => tx.tx("Rename Branch {name}", &[("name", form.from.as_str())]),
        };
        let error = self
            .form_error(cx)
            .map(|e| tx.tx(e.key, &e.params().iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>()))
            .or_else(|| self.form_error_message.clone());
        let input = form.name_input.clone();
        let checkout = form.checkout;
        let unset_upstream = form.unset_upstream;
        let has_upstream = form.has_upstream;
        let mode = form.mode;
        let mut col = div()
            .id("branch-popup-form")
            .flex()
            .flex_col()
            .p(px(spacing.one_half))
            .gap(px(spacing.one))
            .child(
                Label::new(title)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .child(Input::new(&input).h(px(28.)).w_full().aria_label("New branch name:"))
            .children(error.map(|e| {
                Label::new(e)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.palette.danger)
            }));
        if mode == FormMode::Create {
            col = col.child(
                div()
                    .id("branch-popup-form-checkout")
                    .role(Role::CheckBox)
                    .tab_index(0)
                    .aria_label(tx.tx("Checkout branch", &[]))
                    .flex()
                    .items_center()
                    .gap(px(spacing.half))
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.uitest_toggle_form_checkout(cx);
                    }))
                    .child(
                        Label::new(tx.tx("Checkout branch", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_secondary()),
                    )
                    .when(checkout, |s| {
                        s.child(
                            Label::new("✓")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.accent()),
                        )
                    }),
            );
        } else if has_upstream {
            col = col.child(
                div()
                    .id("branch-popup-form-unset-upstream")
                    .role(Role::CheckBox)
                    .tab_index(0)
                    .aria_label(tx.tx("Unset upstream branch", &[]))
                    .flex()
                    .items_center()
                    .gap(px(spacing.half))
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        if let Some(form) = this.form.as_mut() {
                            form.unset_upstream = !form.unset_upstream;
                        }
                        cx.notify();
                    }))
                    .child(
                        Label::new(tx.tx("Unset upstream branch", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_secondary()),
                    )
                    .when(unset_upstream, |s| {
                        s.child(
                            Label::new("✓")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.accent()),
                        )
                    }),
            );
        }
        let primary_label = match mode {
            FormMode::Create => tx.tx("Create", &[]),
            FormMode::Rename => tx.tx("Rename", &[]),
        };
        col.child(
            div()
                .id("branch-popup-form-actions")
                .flex()
                .justify_end()
                .gap(px(spacing.one))
                .child(
                    div()
                        .id("branch-popup-form-cancel")
                        .role(Role::Button)
                        .tab_index(0)
                        .aria_label(tx.tx("Cancel", &[]))
                        .px(px(spacing.one_half))
                        .h(px(28.))
                        .flex()
                        .items_center()
                        .rounded(px(IslandsTheme::RADIUS.small))
                        .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            this.form = None;
                            this.form_error_message = None;
                            cx.notify();
                        }))
                        .child(
                            Label::new(tx.tx("Cancel", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_secondary()),
                        ),
                )
                .child(
                    div()
                        .id("branch-popup-form-primary")
                        .role(Role::Button)
                        .tab_index(0)
                        .aria_label(primary_label.clone())
                        .px(px(spacing.one_half))
                        .h(px(28.))
                        .flex()
                        .items_center()
                        .rounded(px(IslandsTheme::RADIUS.small))
                        .bg(theme.accent())
                        .hover(|s| s.opacity(0.9))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.submit_form(window, cx);
                        }))
                        .child(
                            Label::new(primary_label)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.palette.bg_popup),
                        ),
                ),
        )
        .into_any_element()
    }
}

impl Render for BranchPopupOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let row_h = (self.rows.len() as f32 * ROW_HEIGHT + spacing.two * 2.0)
            .clamp(PANEL_MIN_ROWS * ROW_HEIGHT, PANEL_MAX_HEIGHT);
        let height = row_h + 64.0;
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - PANEL_WIDTH) / 2.0).max(0.0);
        let input = self.query_input.clone();
        let guard = self.guard.is_some();
        let form = self.form.is_some();
        div()
            .id("branch-popup-overlay")
            .aria_label(tx.tx("Branches…", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(BranchPopupEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("branch-popup-anchor").absolute().left(px(left)).top(px(112.0)).child(
                    div()
                        .id("branch-popup-panel")
                        .w(px(PANEL_WIDTH))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .bg(theme.palette.bg_popup)
                        .border_1()
                        .border_color(theme.hairline())
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .overflow_hidden()
                        .shadow_lg()
                        .child(
                            div()
                                .id("branch-popup-header")
                                .flex()
                                .flex_none()
                                .items_center()
                                .px(px(spacing.one_half))
                                .h(px(28.0))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(
                                    Label::new(tx.tx("Branches…", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme.ink()),
                                ),
                        )
                        .child(
                            div()
                                .id("branch-popup-query")
                                .flex_none()
                                .p(px(spacing.one_half))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(input),
                        )
                        .child(if guard {
                            self.guard_view(cx).into_any_element()
                        } else if form {
                            self.form_view(cx).into_any_element()
                        } else {
                            div()
                                .id("branch-popup-list")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(&self.list_scroll)
                                .py(px(spacing.one))
                                .when(self.rows.is_empty(), |list| {
                                    list.child(
                                        div().id("branch-popup-empty").px(px(spacing.two)).child(
                                            Label::new(tx.tx("No matches", &[]))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_ui))
                                                .text_color(theme.ink_faint()),
                                        ),
                                    )
                                })
                                .children(
                                    self.rows
                                        .iter()
                                        .enumerate()
                                        .map(|(idx, _)| self.branch_row(idx, cx))
                                        .collect::<Vec<_>>(),
                                )
                                .into_any_element()
                        }),
                ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str, remote: bool, current: bool, upstream: Option<&str>) -> ide_vcs::Branch {
        ide_vcs::Branch {
            name: name.into(),
            remote,
            current,
            upstream: upstream.map(Into::into),
            tracked_tip: None,
            ahead: 0,
            behind: 0,
            outgoing: None,
            last_commit_ms: 0.0,
            commit: String::new(),
        }
    }

    #[test]
    fn popup_rows_current_first_then_name_locals_before_remotes() {
        // branches.ts byRank: current first, then by name; sortLocal then
        // sortRemote stack locals before remotes.
        let rows = popup_rows(
            &[
                branch("zeta", false, false, None),
                branch("main", false, true, Some("origin/main")),
                branch("beta", true, false, None),
                branch("alpha", false, false, None),
            ],
            None,
        );
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["New Branch…", "main", "alpha", "zeta", "beta"]);
        assert_eq!(rows[0].action, RowAction::NewBranch, "the New Branch… action row leads (BranchWidget.tsx:209)");
        assert!(rows[1].current);
        assert_eq!(rows[1].detail, "origin/main");
        assert_eq!(rows[2].detail, "", "no upstream renders no detail, not invented data");
    }

    #[test]
    fn popup_rows_drop_remote_head_pointers() {
        // sortRemote filters `*/HEAD` (branches.ts:207).
        let rows =
            popup_rows(&[branch("origin/HEAD", true, false, None), branch("origin/dev", true, false, None)], None);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["New Branch…", "origin/dev"]);
    }

    #[test]
    fn filter_rows_case_insensitive_substring_and_empty_passes_all() {
        let rows = vec![
            BranchPopupRow {
                name: "feature/One".into(),
                detail: String::new(),
                tip: None,
                remote: false,
                current: false,
                action: RowAction::Checkout,
            },
            BranchPopupRow {
                name: "main".into(),
                detail: String::new(),
                tip: None,
                remote: false,
                current: true,
                action: RowAction::Checkout,
            },
        ];
        assert_eq!(filter_rows(&rows, "").len(), 2);
        assert_eq!(filter_rows(&rows, "   ").len(), 2);
        assert_eq!(filter_rows(&rows, "ONE").len(), 1);
        assert_eq!(filter_rows(&rows[0..1], "one")[0].name, "feature/One");
        assert!(filter_rows(&rows, "zeta").is_empty());
    }

    #[test]
    fn next_step_maps_the_review_loop_verdicts() {
        use ide_vcs::CheckoutOutcome;
        assert_eq!(next_step(&CheckoutOutcome::Done), NextStep::Done);
        assert_eq!(
            next_step(&CheckoutOutcome::Conflicts { files: vec!["a.rs".into()] }),
            NextStep::DoneWithWarning { files: vec!["a.rs".into()] }
        );
        assert_eq!(
            next_step(&CheckoutOutcome::LocalChanges { files: vec!["a.rs".into()] }),
            NextStep::Ask(GuardQuestion::DirtyFiles { files: vec!["a.rs".into()], removed: false })
        );
        assert_eq!(
            next_step(&CheckoutOutcome::UntrackedFiles { files: vec!["new.txt".into()], removed: true }),
            NextStep::Ask(GuardQuestion::DirtyFiles { files: vec!["new.txt".into()], removed: true })
        );
        assert_eq!(
            next_step(&CheckoutOutcome::LocalBranchAhead { local: "dev".into(), remote: "origin/dev".into() }),
            NextStep::Ask(GuardQuestion::LocalBranchAhead { local: "dev".into(), remote: "origin/dev".into() })
        );
        assert_eq!(
            next_step(&CheckoutOutcome::CheckedOutInWorktree { branch: "dev".into(), path: "/wt".into() }),
            NextStep::DoneWithWarning { files: vec!["dev: /wt".into()] }
        );
    }

    /// The dirty-tree guard through the real host: checkout with a modified
    /// tracked file in the way asks the guard question, and Smart Checkout
    /// (the retry) completes the switch.
    #[test]
    fn blocked_checkout_maps_to_the_guard_question() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        let ok = |args: &[&str]| {
            std::process::Command::new("git").args(args).current_dir(&root).output().unwrap().status.success()
        };
        // A second branch with a different committed file content, and a
        // local modification in the way.
        assert!(ok(&["checkout", "-q", "-b", "other"]));
        std::fs::write(root.join("committed.txt"), "other\n").unwrap();
        assert!(ok(&["commit", "-q", "-am", "other"]));
        assert!(
            ok(&["checkout", "-q", "-"]) || {
                let _ = ok(&["checkout", "-q", "master"]);
                ok(&["checkout", "-q", "main"])
            }
        );
        std::fs::write(root.join("committed.txt"), "dirty\n").unwrap();

        let branches = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_branches(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        let rows = popup_rows(&branches, None);
        assert!(rows.iter().any(|r| r.name == "other"), "the second branch is listed: {rows:?}");

        // Normal checkout: blocked, the guard question carries the file.
        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_checkout(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "other".into(),
                false,
                Some(ide_vcs::CheckoutOptions::default()),
                None,
            ))
            .unwrap();
        match next_step(&outcome) {
            NextStep::Ask(GuardQuestion::DirtyFiles { files, .. }) => assert_eq!(files, ["committed.txt"]),
            other => panic!("expected the guard question, got {other:?}"),
        }

        // Smart checkout: stashes, switches, restores.
        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_checkout(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "other".into(),
                false,
                Some(ide_vcs::CheckoutOptions { mode: ide_vcs::CheckoutMode::Smart, ..Default::default() }),
                None,
            ))
            .unwrap();
        assert!(matches!(next_step(&outcome), NextStep::Done | NextStep::DoneWithWarning { .. }));
        drop(base);
    }

    #[test]
    fn validate_branch_name_ports_the_ref_rules() {
        // branchOps.ts:97-116: the empty/HEAD/character/range rules, then
        // the local and remote conflict checks.
        let branches = vec![branch("main", false, true, Some("origin/main")), branch("origin/dev", true, false, None)];
        assert_eq!(validate_branch_name("", false, &branches).map(|e| e.key), Some("Branch name must not be empty"));
        assert_eq!(validate_branch_name("  ", false, &branches).map(|e| e.key), Some("Branch name must not be empty"));
        assert_eq!(validate_branch_name("HEAD", false, &branches).map(|e| e.key), Some("HEAD is a reserved keyword"));
        assert_eq!(
            validate_branch_name("bad name", false, &branches).map(|e| e.key),
            Some("Branch name contains invalid characters")
        );
        assert_eq!(
            validate_branch_name("a~b", false, &branches).map(|e| e.key),
            Some("Branch name contains invalid characters")
        );
        for bad in ["-start", "end/", "a..b", "a//b", "@", "a@{b", ".hidden", "x.lock"] {
            assert_eq!(
                validate_branch_name(bad, false, &branches).map(|e| e.key),
                Some("Invalid branch name"),
                "{bad}"
            );
        }
        assert_eq!(validate_branch_name("main", false, &branches).map(|e| e.key), Some("Branch '{n}' already exists"));
        // Overwrite relaxes the local conflict (the create flow's
        // overwrite guard sets it before the retry).
        assert_eq!(validate_branch_name("main", true, &branches), None);
        assert_eq!(
            validate_branch_name("origin/dev", false, &branches).map(|e| e.key),
            Some("Branch name '{n}' conflicts with a remote branch")
        );
        // A name that would collide as a prefix/suffix path of an existing
        // local branch (main vs main/x).
        let with_nested = vec![branch("main", false, true, None), branch("main/x", false, false, None)];
        let error = validate_branch_name("main/y", false, &with_nested).unwrap();
        assert_eq!(error.key, "Branch name '{n}' conflicts with '{collision}'");
        assert_eq!(error.params(), [("n", "main/y".to_string()), ("collision", "main".to_string())]);
        assert_eq!(validate_branch_name("fresh", false, &branches), None);
    }

    #[test]
    fn validate_rename_rejects_the_same_name_and_conflicts() {
        // promptBranchRename (branchOps.ts:815-846): unchanged name asks
        // for a new one, a free name passes, an occupied one collides.
        let branches = vec![branch("main", false, true, None), branch("dev", false, false, None)];
        assert_eq!(validate_rename("main", "main", &branches).map(|e| e.key), Some("Enter a new name"));
        assert_eq!(validate_rename("main", "dev", &branches).map(|e| e.key), Some("Branch '{n}' already exists"));
        assert_eq!(validate_rename("main", "renamed", &branches), None);
    }

    #[test]
    fn create_form_seeds_the_suggestion_and_checkout_default() {
        // branchOps.ts:397-406/409: `${source}-copy` from the selected row,
        // the current branch without one, checkout default on.
        let current = BranchPopupRow {
            name: "main".into(),
            detail: String::new(),
            tip: None,
            remote: false,
            current: true,
            action: RowAction::Checkout,
        };
        let source = BranchPopupRow {
            name: "dev".into(),
            detail: String::new(),
            tip: None,
            remote: false,
            current: false,
            action: RowAction::Checkout,
        };
        assert_eq!(create_form(Some(&source), Some(&current)), ("dev-copy".into(), true));
        assert_eq!(create_form(None, Some(&current)), ("main".into(), true));
        assert_eq!(create_form(None, None), (String::new(), true));
    }

    /// The real-host create/rename flow: `vcs_create_branch` then
    /// `vcs_rename_branch` on a scratch repo, the popup's host seam.
    #[test]
    fn create_then_rename_branch_through_the_host() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        // Create from HEAD without checkout.
        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_create_branch(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "topic".into(),
                None,
                false,
                None,
                None,
                None,
                None,
            ))
            .unwrap();
        assert!(outcome.created.is_some(), "the branch was created");
        let branches = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_branches(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        let rows = popup_rows(&branches, None);
        assert!(rows.iter().any(|r| r.name == "topic" && !r.current), "topic listed, not current");

        // Rename it.
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_rename_branch(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "topic".into(),
                "renamed-topic".into(),
                false,
            ))
            .unwrap();
        let branches = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_branches(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        let rows = popup_rows(&branches, None);
        assert!(rows.iter().any(|r| r.name == "renamed-topic"), "the renamed branch is listed");
        assert!(rows.iter().all(|r| r.name != "topic"), "the old name is gone");
        drop(base);
    }

    #[test]
    fn overwrite_plan_confirms_only_when_commits_would_drop() {
        // branchOps.ts:476-494: merge-base == existing tip means the
        // branch is behind the start point, overwriting drops nothing;
        // any other merge-base (or none) drops local commits and asks.
        assert!(!overwrite_needs_confirm(Some("abc"), "abc"));
        assert!(overwrite_needs_confirm(Some("def"), "abc"));
        assert!(overwrite_needs_confirm(None, "abc"));
    }

    /// The overwrite path through the real host: creating over an
    /// existing branch whose merge-base with HEAD differs from its tip
    /// is the confirm case (the guard question), and the merge-base ==
    /// tip case overwrites directly without a confirm.
    #[test]
    fn overwrite_plan_through_the_host() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git").args(args).current_dir(&root).output().unwrap();
            if !out.status.success() {
                panic!("git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
            }
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        // A branch with its own commit (its tip is NOT the merge-base
        // with HEAD — dropping it would lose that commit).
        git(&["checkout", "-q", "-b", "side"]);
        std::fs::write(root.join("committed.txt"), "side\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "side"]);
        let side_tip = git(&["rev-parse", "HEAD"]);
        git(&["checkout", "-q", "-"]);

        let branches = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_branches(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        let rows = popup_rows(&branches, None);
        let tip = rows
            .iter()
            .find(|r| r.name == "side" && !r.remote)
            .and_then(|r| r.tip.clone())
            .expect("side's tip came back from vcs_branches");
        assert_eq!(tip, side_tip);

        // Confirm case: merge-base(side tip, HEAD) != side tip.
        let base_commit = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_merge_base(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                tip.clone(),
                "HEAD".into(),
            ))
            .unwrap()
            .expect("the branches share history");
        assert!(overwrite_needs_confirm(Some(&base_commit), &tip), "the side commit would drop");

        // No-confirm case: a branch at HEAD's ancestor — merge-base == tip.
        let head = git(&["rev-parse", "HEAD"]);
        assert!(!overwrite_needs_confirm(Some(&head), &head));

        // The confirm's Drop Local Commits answer: create with overwrite
        // moves the branch tip (branchOps.ts:491-494 → vcs_create_branch
        // overwrite).
        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_create_branch(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "side".into(),
                None,
                false,
                Some(true),
                Some(side_tip.clone()),
                None,
                None,
            ))
            .unwrap();
        assert!(outcome.created.is_some(), "overwrite created over the existing branch");
        git(&["checkout", "-q", "side"]);
        assert_eq!(git(&["rev-parse", "HEAD"]), head, "the branch tip moved to the start point");
        drop(base);
    }

    #[test]
    fn delete_question_only_for_unmerged() {
        // write.rs:1553: `unmerged` rides the payload only when Git refused
        // `-d` and the retry force-deleted; a plain delete needs no
        // disclosure.
        assert_eq!(delete_question("side", false), None);
        assert_eq!(delete_question("side", true), Some(GuardQuestion::UnmergedDeleted { name: "side".into() }));
    }

    #[test]
    fn create_undo_offer_carries_previous_head_only_when_checked_out() {
        // branchOps.ts:548-559: the undo goes back to the previous head
        // only when the create checked out; no creation, no offer.
        let created = ide_vcs::BranchCreation { tip: "abc".into(), previous_tip: Some("000".into()) };
        let previous = ide_vcs::HistoryTip { branch: Some("main".into()), commit: "000".into() };
        let offer = create_undo_offer(Some(&created), true, Some(previous.clone())).unwrap();
        assert_eq!(offer, (created.clone(), Some(previous.clone())));
        // Create without checkout: the branch stays where it is, the undo
        // has no head to go back to.
        let offer = create_undo_offer(Some(&created), false, Some(previous.clone())).unwrap();
        assert_eq!(offer, (created, None));
        assert!(create_undo_offer(None, true, None).is_none());
    }

    /// Delete through the real host: a merged branch deletes cleanly
    /// (no question, the payload is restorable), an unmerged branch
    /// comes back `unmerged` with the question, and `vcs_restore_branch`
    /// brings it back at its tip (branchOps.ts:1047-1052 →
    /// notifyBranchDeletion's Restore).
    #[test]
    fn delete_restore_and_undo_create_through_the_host() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git").args(args).current_dir(&root).output().unwrap();
            if !out.status.success() {
                panic!("git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
            }
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        // A merged branch: commit it on side, merge into main, delete.
        git(&["checkout", "-q", "-b", "merged"]);
        std::fs::write(root.join("merged.txt"), "m\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "merged"]);
        let merged_tip = git(&["rev-parse", "HEAD"]);
        git(&["checkout", "-q", "main"]);
        git(&["merge", "-q", "--no-ff", "-m", "merge merged", "merged"]);
        let deleted = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_delete_branch(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "merged".into(),
            ))
            .unwrap();
        assert_eq!(deleted.name, "merged");
        assert_eq!(deleted.tip, merged_tip);
        assert!(!deleted.unmerged, "a merged branch deletes without the force retry");
        assert_eq!(delete_question("merged", deleted.unmerged), None);

        // An unmerged branch: its own commit, never merged — Git refuses
        // `-d`, the host retries `-D` and flags it.
        git(&["checkout", "-q", "-b", "unmerged"]);
        std::fs::write(root.join("unmerged.txt"), "u\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "unmerged"]);
        let unmerged_tip = git(&["rev-parse", "HEAD"]);
        git(&["checkout", "-q", "main"]);
        let deleted = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_delete_branch(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "unmerged".into(),
            ))
            .unwrap();
        assert!(deleted.unmerged, "Git refused -d and the retry force-deleted");
        assert!(deleted.unmerged_base.is_some());
        assert_eq!(
            delete_question("unmerged", deleted.unmerged),
            Some(GuardQuestion::UnmergedDeleted { name: "unmerged".into() })
        );

        // The undo row's Restore: recreate at the recorded tip.
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_restore_branch(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                deleted.clone(),
            ))
            .unwrap();
        assert_eq!(git(&["rev-parse", "--verify", "unmerged"]), unmerged_tip, "the branch is back at its tip");

        // Undo of a create: create+checkout from main, then undo goes
        // back (branchOps.ts:548-559 single-repo subset).
        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_create_branch(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "fresh".into(),
                None,
                true,
                Some(false),
                None,
                None,
                None,
            ))
            .unwrap();
        outcome.created.as_ref().expect("the branch was created");
        // The branch checked out before the create: main at its tip
        // (previous_tip may be absent when the tip did not move, so read
        // main itself — undo_branch_creation accepts the plain branch).
        let previous = ide_vcs::HistoryTip { branch: Some("main".into()), commit: git(&["rev-parse", "main"]) };
        let (receipt, previous_head) =
            create_undo_offer(outcome.created.as_ref(), true, Some(previous.clone())).unwrap();
        assert!(previous_head.is_some(), "a checked-out create offers the way back");
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_undo_branch_creation(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "fresh".into(),
                receipt,
                previous_head,
            ))
            .unwrap();
        assert_eq!(git(&["branch", "--show-current"]), "main", "the undo checked out the previous branch");
        let gone = std::process::Command::new("git")
            .args(["rev-parse", "--verify", "fresh"])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(!gone.status.success(), "the created branch is gone");
        drop(base);
    }

    fn update(name: &str, status: ide_vcs::BranchUpdateStatus, message: Option<&str>) -> ide_vcs::BranchUpdate {
        ide_vcs::BranchUpdate { branch: name.into(), status, message: message.map(Into::into), worktree: None }
    }

    fn catalogs() -> ide_gpui::platform::i18n::TextCatalogs {
        // The same fallback path as init's failure branch: an empty catalog
        // makes tx return the source text with params filled, enough for
        // these pure-data assertions.
        ide_gpui::platform::i18n::TextCatalogs::for_tests()
    }

    #[test]
    fn update_summary_title_counts_updated_and_notes_problems() {
        // branchUpdateSummary's title: the updated count, else the problem
        // note, else the up-to-date note.
        let t = catalogs();
        assert_eq!(
            update_summary_title(&[update("main", ide_vcs::BranchUpdateStatus::Updated, None)], &t),
            "Updated 1 branch"
        );
        assert_eq!(
            update_summary_title(
                &[
                    update("a", ide_vcs::BranchUpdateStatus::Updated, None),
                    update("b", ide_vcs::BranchUpdateStatus::Updated, None),
                    update("c", ide_vcs::BranchUpdateStatus::UpToDate, None),
                ],
                &t
            ),
            "Updated 2 branches"
        );
        assert_eq!(
            update_summary_title(&[update("a", ide_vcs::BranchUpdateStatus::NotFastForward, None)], &t),
            "No branches were updated"
        );
        assert_eq!(
            update_summary_title(&[update("a", ide_vcs::BranchUpdateStatus::UpToDate, None)], &t),
            "Selected branches are up-to-date"
        );
    }

    #[test]
    fn update_summary_lines_group_by_status_and_list_failures() {
        // branchUpdateSummary's lines: one line per status group, failures
        // one line each with their message.
        let t = catalogs();
        let lines = update_summary_lines(
            &[
                update("main", ide_vcs::BranchUpdateStatus::Updated, None),
                update("dev", ide_vcs::BranchUpdateStatus::UpToDate, None),
                update("feat", ide_vcs::BranchUpdateStatus::NotFastForward, None),
                update("hot", ide_vcs::BranchUpdateStatus::NoUpstream, None),
                update("bad", ide_vcs::BranchUpdateStatus::Failed, Some("lock held")),
            ],
            &t,
        );
        assert_eq!(
            lines,
            [
                "Updated: main",
                "Already up-to-date: dev",
                "Not updated, cannot be fast-forwarded: feat",
                "Not updated, no tracked branch: hot",
                "Failed to update bad: lock held",
            ]
        );
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;
    use gpui_kit::{Bounds, TestAppContext, WindowBounds, WindowOptions, size};

    /// The popup's entity surface without a host hop: rows sort through
    /// popup_rows, the filter input narrows visible_rows, and selecting
    /// the current branch closes without a checkout (the reference's
    /// current-branch guard, checkoutBranch's no-op).
    #[gpui_kit::test]
    fn popup_filters_rows_and_skips_the_current_branch(cx: &mut TestAppContext) {
        let events: std::sync::Arc<std::sync::Mutex<Vec<BranchPopupEvent>>> = Default::default();
        let host = {
            // A no-op host shell: the test only exercises the entity's row
            // surface, no checkout runs (selecting the current branch and
            // the filter never call the host).
            let base = tempfile::tempdir().unwrap();
            let root = base.path().join("repo");
            std::fs::create_dir_all(&root).unwrap();
            crate::test_host::TestHost::adopting_base(base, &root)
        };
        let branches = vec![
            ide_vcs::Branch {
                name: "main".into(),
                remote: false,
                current: true,
                upstream: Some("origin/main".into()),
                tracked_tip: None,
                ahead: 0,
                behind: 0,
                outgoing: None,
                last_commit_ms: 0.0,
                commit: String::new(),
            },
            ide_vcs::Branch {
                name: "feature/one".into(),
                remote: false,
                current: false,
                upstream: None,
                tracked_tip: None,
                ahead: 0,
                behind: 0,
                outgoing: None,
                last_commit_ms: 0.0,
                commit: String::new(),
            },
        ];
        let bounds = Bounds { origin: Default::default(), size: size(gpui_kit::px(900.), gpui_kit::px(700.)) };
        let for_subscription = events.clone();
        let (_window, popup) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.background_executor().allow_parking();
                ide_gpui::platform::theme::init(
                    cx,
                    ide_gpui::platform::theme::Theme::new(ide_gpui::platform::theme::ThemeMode::Light),
                );
                let _ = ide_gpui::platform::i18n::init(
                    cx,
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
                    None,
                    "en",
                );
                gpui_kit::open_window(
                    WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                    cx,
                    |window, cx| {
                        let host = host.host().clone();
                        let branches = branches.clone();
                        let popup = cx.new(|cx| {
                            BranchPopupOverlay::new(host, branches, ide_vcs::FavoriteBranches::default(), window, cx)
                        });
                        cx.subscribe(&popup, move |_, event: &BranchPopupEvent, _| {
                            for_subscription.lock().unwrap().push(event.clone());
                        })
                        .detach();
                        popup
                    },
                )
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(_window, |_, window, cx| {
            // Sorted: the New Branch… action row, then current first,
            // then the feature branch.
            let names: Vec<&str> = popup.read(cx).visible_rows().iter().map(|r| r.name.as_str()).collect();
            assert_eq!(names, ["New Branch…", "main", "feature/one"]);
            // Selecting the current branch: closed, no checkout event.
            popup.update(cx, |popup, cx| popup.uitest_select(1, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
        let logged = events.lock().unwrap();
        assert_eq!(*logged, vec![BranchPopupEvent::Closed], "current-branch select closes without checkout");
    }
}
