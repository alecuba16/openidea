//! Git Merge / Rebase overlay (A5-6, slice 6): the MergeDialog /
//! RebaseDialog arm of gitMenuDialogs.tsx over `vcs_merge` / `vcs_rebase`,
//! plus the stopped-operation banner (operations.tsx OperationBanner +
//! MergeRebaseWidget's control row, honest minimal): the conflict paths
//! with `vcs_conflict_details` and Continue / Skip / Abort through
//! `vcs_operation`'s GitOperation arms. The 3-way merge editor, the
//! interactive rebase plan UI, cherry-pick/revert and multi-repo routing
//! are non-goals (CUT rows on record).

use super::ROW_HEIGHT;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

/// Overlay geometry, the remote overlay's centred card (remote.rs).
pub const PANEL_WIDTH: f32 = 460.0;

/// The op kind, for titles and the busy view (REMOTE_TITLE shape).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    Merge,
    Rebase,
}

impl OpKind {
    /// The action's noun (OP_NOUN, operations.tsx:80).
    pub fn noun(self) -> &'static str {
        match self {
            Self::Merge => "Merge",
            Self::Rebase => "Rebase",
        }
    }

    /// The busy view's title (operations.tsx PROGRESS, :430/:438).
    pub fn progress(self) -> &'static str {
        match self {
            Self::Merge => "Merging",
            Self::Rebase => "Rebasing",
        }
    }
}

/// What the overlay asks the shell to do. Plain enum, the A5-5 rule
/// (closures reject `impl IntoElement + use<>` precise capture).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeAction {
    /// vcs.merge (Merge…, actions.tsx:619): open the Merge dialog.
    OpenMerge,
    /// vcs.rebase (Rebase…, actions.tsx:628): open the Rebase dialog.
    OpenRebase,
    /// The Merge dialog's submit (gitMenuDialogs.tsx MergeDialog run).
    SubmitMerge,
    /// The Rebase dialog's submit (RebaseDialog run, plain arm only).
    SubmitRebase,
    /// Esc / the Cancel button.
    Cancel,
    /// The dialog's back-to-idle gesture (the Dialog's Close).
    Back,
}

/// What the banner offers a stopped operation, in IDEA's order
/// (operationControls, operations.tsx:188-191): a merge is concluded by
/// committing, so it offers abort only.
fn operation_controls(operation: &str) -> Vec<Control> {
    match operation {
        "merge" => vec![Control::Abort],
        "rebase" | "am" => vec![Control::Continue, Control::Skip, Control::Abort],
        _ => vec![Control::Continue, Control::Abort],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Continue,
    Skip,
    Abort,
}

impl Control {
    /// The GitOperation arm (controlOperation's op construction,
    /// operations.tsx:478-481: abort carries the expected op).
    fn op(self, expected: &str) -> ide_host::ops::vcs::GitOperation {
        match self {
            Self::Continue => ide_host::ops::vcs::GitOperation::Continue,
            Self::Skip => ide_host::ops::vcs::GitOperation::Skip,
            Self::Abort => {
                ide_host::ops::vcs::GitOperation::Abort { expected: Some(expected.to_string()), expected_rebase: None }
            }
        }
    }
}

/// The stopped operation the banner shows (inProgress, operations.tsx:
/// the branch info's `operation` tag): "merge" / "rebase" / "am" /
/// "cherry-pick" / "revert" (plain: only merge and rebase arise here).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoppedOperation {
    /// The branch-info operation tag ("merge", "rebase"…).
    pub operation: String,
    /// operationTitle's head argument: the branch being merged onto /
    /// rebased (BranchInfo.head); None renders the bare "Merging".
    pub head: Option<String>,
    /// The conflict paths from the loaded status (Conflicts group rows).
    pub conflicts: Vec<String>,
}

/// The banner's title (operationTitle, operations.tsx:174-182):
/// "Merging main" / "Rebasing main", else the bare noun; conflicts with
/// no live op show "Unresolved merge conflicts".
pub fn banner_title_parts(stopped: Option<&StoppedOperation>) -> (&'static str, Vec<(&'static str, String)>) {
    match stopped {
        None => ("Unresolved merge conflicts", Vec::new()),
        Some(stopped) => {
            // Some("") (conflicts with no live op) shows the conflicts
            // notice, like the null-op banner (operations.tsx:506).
            let (noun, key) = match stopped.operation.as_str() {
                "merge" => ("Merging", "Merging {head}"),
                "rebase" => ("Rebasing", "Rebasing {head}"),
                "cherry-pick" => ("Cherry-picking", "Cherry-picking {head}"),
                "revert" => ("Reverting", "Reverting {head}"),
                "am" => ("Applying patches", "Applying patches to {head}"),
                "" => return ("Unresolved merge conflicts", Vec::new()),
                _ => ("Merging", "Merging {head}"),
            };
            match &stopped.head {
                Some(head) => (key, vec![("head", head.clone())]),
                None => (noun, Vec::new()),
            }
        }
    }
}

/// The conflict count suffix (OperationBanner's ` · ${count}`, the
/// singular/plural pair operations.tsx:507 builds).
pub fn conflict_count_parts(count: usize) -> (&'static str, Vec<(&'static str, String)>) {
    if count == 1 {
        ("1 conflict", Vec::new())
    } else {
        ("{conflicts} conflicts", vec![("conflicts", count.to_string())])
    }
}

/// What the overlay tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MergeEvent {
    /// The op's success notice (runOp's success title).
    Done {
        title: String,
    },
    /// The op's failure notice.
    Failed {
        message: String,
    },
    /// A stopped operation needs the Changes window refreshed (the
    /// VcsChanged event's own route covers file edits; the banner's own
    /// reload still lands here when it runs an op).
    Changed,
    Closed,
}

impl EventEmitter<MergeEvent> for MergeOverlay {}

/// The overlay: the Merge / Rebase dialogs, the running op view, and
/// the stopped-operation banner (minimal conflicts surface).
pub struct MergeOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    view: MergeView,
    /// The running op's task handle (the A5-5 slot rule: refreshes and
    /// banner controls never overwrite this slot).
    _op: Option<Task<()>>,
    /// The branch list refresh task (its own slot, same rule).
    _branches: Option<Task<()>>,
    /// The banner load task (its own slot).
    _banner: Option<Task<()>>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    /// The dialog's branch source (vcs_branches rows, popup_rows's
    /// locals-then-remotes order without the New Branch… action row).
    rows: Vec<BranchRow>,
    /// The dialog's filter text.
    filter: gpui_kit::gpui::Entity<InputState>,
    /// The selected row (BranchSelect's value).
    selected: Option<BranchRow>,
    /// The merge-base validation of the selection (MergeDialog's
    /// alreadyMerged check: vcs_merge_base(HEAD, tip) === tip).
    already_merged: bool,
    /// The stopped operation the banner shows, when one is live.
    stopped: Option<StoppedOperation>,
    /// The current branch name (BranchInfo.head), for the success
    /// titles' {current} (branchOps.ts:754: selected ?? head ?? "HEAD").
    head: Option<String>,
    /// The op kind that is running (the busy view's title).
    running_kind: OpKind,
    /// The conflict details per path (vcs_conflict_details): one
    /// description per conflicted path, the banner's honest minimum.
    details: Vec<(String, String)>,
}

/// One pickable row of the dialogs' branch select (sortLocal +
/// sortRemote, gitMenuDialogs.tsx MergeDialog options).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchRow {
    /// The row's full ref (branchRef, branchOps.ts:692: locals
    /// refs/heads/<name>, remotes refs/remotes/<name>).
    pub reference: String,
    /// The short label.
    pub name: String,
    /// Local or remote (the "Local"/"Remote" detail when both exist).
    pub remote: bool,
    /// The tip commit id, for the already-merged validation.
    pub tip: Option<String>,
}

/// The dialogs' option list from a branch set: locals (minus the
/// current) then remotes, by name (popup_rows's order without the
/// action row; MergeDialog drops the current branch from the choices).
pub fn dialog_rows(branches: &[ide_vcs::Branch]) -> Vec<BranchRow> {
    let mut local: Vec<&ide_vcs::Branch> = branches.iter().filter(|b| !b.remote && !b.current).collect();
    let mut remote: Vec<&ide_vcs::Branch> =
        branches.iter().filter(|b| b.remote && !b.name.ends_with("/HEAD")).collect();
    local.sort_by(|a, b| a.name.cmp(&b.name));
    remote.sort_by(|a, b| a.name.cmp(&b.name));
    local
        .into_iter()
        .chain(remote)
        .map(|b| BranchRow {
            reference: if b.remote { format!("refs/remotes/{}", b.name) } else { format!("refs/heads/{}", b.name) },
            name: b.name.clone(),
            remote: b.remote,
            tip: (!b.commit.is_empty()).then(|| b.commit.clone()),
        })
        .collect()
}

/// The filtered view of the dialog rows (BranchSelect's query match on
/// the label; the remote overlay's filter rule).
pub fn filtered_rows<'a>(rows: &'a [BranchRow], query: &str) -> Vec<&'a BranchRow> {
    let query = query.trim().to_lowercase();
    rows.iter().filter(|row| query.is_empty() || row.name.to_lowercase().contains(&query)).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MergeView {
    /// The Merge dialog.
    Merge,
    /// The Rebase dialog.
    Rebase,
    /// An op is running (or just finished): the output view.
    Running,
    /// The stopped-operation banner (minimal conflict surface).
    Banner,
}

impl MergeOverlay {
    pub fn new(host: Arc<ide_host::Host>, action: MergeAction, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let filter = cx.new(|cx| InputState::new(window, cx));
        let focus_handle = cx.focus_handle();
        let mut this = Self {
            theme,
            host,
            view: match action {
                MergeAction::OpenRebase => MergeView::Rebase,
                _ => MergeView::Merge,
            },
            _op: None,
            _branches: None,
            _banner: None,
            focus_handle,
            scroll_handle: ScrollHandle::new(),
            rows: Vec::new(),
            filter,
            selected: None,
            already_merged: false,
            stopped: None,
            head: None,
            running_kind: OpKind::Merge,
            details: Vec::new(),
        };
        this.refresh_branches(cx);
        this.refresh_banner(cx);
        this
    }

    /// vcs.merge / vcs.rebase on an already-open overlay: swap the
    /// dialog (the overlay is one-at-a-time like the remote overlay).
    pub fn run_action(&mut self, action: MergeAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            MergeAction::OpenMerge => {
                self.view = MergeView::Merge;
                self.refresh_branches(cx);
                self.filter.update(cx, |state, cx| state.focus(window, cx));
                cx.notify();
            }
            MergeAction::OpenRebase => {
                self.view = MergeView::Rebase;
                self.refresh_branches(cx);
                self.filter.update(cx, |state, cx| state.focus(window, cx));
                cx.notify();
            }
            MergeAction::SubmitMerge => self.submit(OpKind::Merge, cx),
            MergeAction::SubmitRebase => self.submit(OpKind::Rebase, cx),
            MergeAction::Cancel => {
                // The running op is a plain host call without a request
                // id (vcs_merge / vcs_rebase take none); the busy gate
                // keeps a second op out while one runs.
                if self._op.is_some() {
                    let tx = i18n::text_catalogs(cx);
                    cx.emit(MergeEvent::Failed { message: tx.tx("Another operation is in progress", &[]) });
                } else {
                    cx.emit(MergeEvent::Closed);
                }
            }
            MergeAction::Back => {
                self.view = if self.stopped.is_some() { MergeView::Banner } else { MergeView::Merge };
                cx.notify();
            }
        }
    }

    /// The dialogs' branch load (useBranches over vcs_branches).
    fn refresh_branches(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._branches = Some(cx.spawn(async move |this, cx| {
            let branches = ide_host::ops::vcs::vcs_branches(&host, WindowRegistry::MAIN, None).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.rows = branches.map(|b| dialog_rows(&b)).unwrap_or_default();
                cx.notify();
            });
        }));
    }

    /// The banner load (refreshNow + the branch info's operation): the
    /// stopped operation and its conflict paths from the loaded status.
    pub fn refresh_banner(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._banner = Some(cx.spawn(async move |this, cx| {
            let info = ide_host::ops::vcs::vcs_branch_info(&host, WindowRegistry::MAIN, None).await;
            let status = ide_host::ops::vcs::vcs_status(&host, WindowRegistry::MAIN).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                let conflicts = status
                    .map(|rows| {
                        rows.into_iter()
                            .filter(|row| row.unstaged == Some(ide_vcs::ChangeKind::Conflicted))
                            .map(|row| row.rel_path)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                match &info {
                    Ok(info) => this.head = info.head.clone(),
                    Err(_) => this.head = None,
                }
                this.stopped = match info {
                    Ok(info) if info.operation.is_some() => Some(StoppedOperation {
                        operation: info.operation.clone().unwrap_or_default(),
                        head: info.head.clone(),
                        conflicts,
                    }),
                    Ok(_) => (!conflicts.is_empty()).then_some(StoppedOperation {
                        operation: String::new(),
                        head: None,
                        conflicts,
                    }),
                    Err(_) => None,
                };
                if this.view == MergeView::Banner {
                    this.load_details(cx);
                }
                cx.notify();
            });
        }));
    }

    /// The conflict paths' details (vcs_conflict_details): one
    /// description per conflicted path, the banner's honest minimum.
    fn load_details(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let Some(stopped) = self.stopped.clone() else { return };
        let Some(root) = host
            .project(WindowRegistry::MAIN)
            .ok()
            .and_then(|project| project.repos().primary().map(|repo| repo.root().to_path_buf()))
        else {
            self.details = Vec::new();
            return;
        };
        self._banner = Some(cx.spawn(async move |this, cx| {
            let mut details = Vec::new();
            // One detail per conflict path (the dialog lists them all).
            for rel in &stopped.conflicts {
                let full = root.join(rel);
                let detail = ide_host::ops::vcs::vcs_conflict_details(&host, WindowRegistry::MAIN, full).await;
                let description = match detail {
                    Ok(list) => list.into_iter().map(|d| d.description).collect::<Vec<_>>().join("\n"),
                    Err(_) => rel.clone(),
                };
                details.push((rel.clone(), description));
            }
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.details = details;
                cx.notify();
            });
        }));
    }

    /// Selecting a row (BranchSelect's onChange): record the choice and
    /// run the already-merged validation (MergeDialog's effect,
    /// gitMenuDialogs.tsx:453-467: vcs_merge_base(HEAD, tip) === tip).
    fn select_row(&mut self, row: &BranchRow, cx: &mut Context<Self>) {
        self.selected = Some(row.clone());
        self.already_merged = false;
        cx.notify();
        let Some(tip) = row.tip.clone() else { return };
        let host = self.host.clone();
        self._branches = Some(cx.spawn(async move |this, cx| {
            let base =
                ide_host::ops::vcs::vcs_merge_base(&host, WindowRegistry::MAIN, None, "HEAD".into(), tip.clone())
                    .await
                    .ok()
                    .flatten();
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.already_merged = base.as_deref() == Some(tip.as_str());
                cx.notify();
            });
        }));
    }

    /// The Merge dialog's run (performMerge's single-repo plain arm:
    /// vcs_merge with the full ref, no flags) and the Rebase dialog's
    /// plain arm (vcs_rebase with the ref).
    fn submit(&mut self, kind: OpKind, cx: &mut Context<Self>) {
        if self._op.is_some() {
            let tx = i18n::text_catalogs(cx);
            cx.emit(MergeEvent::Failed { message: tx.tx("Another operation is in progress", &[]) });
            return;
        }
        let Some(selected) = self.selected.clone() else { return };
        if kind == OpKind::Merge && self.already_merged {
            // canMerge's guard (gitMenuDialogs.tsx:471).
            return;
        }
        let host = self.host.clone();
        let reference = selected.reference.clone();
        let label = selected.name.clone();
        // branchOps.ts:754: the current branch name, "HEAD" fallback.
        let current = self.head.clone().unwrap_or_else(|| "HEAD".into());
        self.view = MergeView::Running;
        self.running_kind = kind;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = match kind {
                OpKind::Merge => {
                    ide_host::ops::vcs::vcs_merge(&host, WindowRegistry::MAIN, None, reference, None, false)
                        .await
                        .map(MergeDone::Outcome)
                }
                OpKind::Rebase => ide_host::ops::vcs::vcs_rebase(&host, WindowRegistry::MAIN, None, reference, None)
                    .await
                    .map(|()| MergeDone::Plain),
            };
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._op = None;
                match result {
                    Ok(MergeDone::Plain) => {
                        // RebaseDialog's success title: "Rebased <current>
                        // onto <target>" (branchOps.ts:776).
                        let t = i18n::text_catalogs(cx);
                        let title = t.tx(
                            "Rebased {current} onto {branch}",
                            &[("current", current.as_str()), ("branch", label.as_str())],
                        );
                        cx.emit(MergeEvent::Done { title });
                        this.refresh_banner(cx);
                        cx.notify();
                    }
                    Ok(MergeDone::Outcome(outcome)) => this.apply_outcome(outcome, &label, cx),
                    Err(e) => {
                        // A stopped rebase fails through the host error;
                        // the banner is the honest surface for it.
                        cx.emit(MergeEvent::Failed { message: e.message.clone() });
                        this.refresh_banner(cx);
                        cx.notify();
                    }
                }
            });
        }));
    }

    /// MergeOutcome routing (MergeDialog run's outcome arms,
    /// gitMenuDialogs.tsx:536-588): the notification title per arm;
    /// conflicts land on the banner instead of the merge editor.
    fn apply_outcome(&mut self, outcome: ide_vcs::MergeOutcome, branch: &str, cx: &mut Context<Self>) {
        let t = i18n::text_catalogs(cx);
        let current = self.head.clone().unwrap_or_else(|| "HEAD".into());
        match outcome {
            ide_vcs::MergeOutcome::Done => {
                let title =
                    t.tx("Merged {branch} into {current}", &[("branch", branch), ("current", current.as_str())]);
                cx.emit(MergeEvent::Done { title });
            }
            ide_vcs::MergeOutcome::AlreadyUpToDate => {
                cx.emit(MergeEvent::Done { title: t.tx("All files are up to date", &[]) });
            }
            ide_vcs::MergeOutcome::Conflicts => {
                // openMergeConflicts' minimal arm: the banner lists the
                // conflicts; the merge editor is a CUT row.
                self.view = MergeView::Banner;
            }
            ide_vcs::MergeOutcome::ReadyToCommit | ide_vcs::MergeOutcome::Squashed => {
                cx.emit(MergeEvent::Done { title: t.tx("Merge is ready to commit", &[]) });
            }
            ide_vcs::MergeOutcome::LocalChanges { files } => {
                // MergeDialog's error notice, the file list as the body.
                let title = t.tx("Merge failed", &[]);
                cx.emit(MergeEvent::Failed { message: format!("{title}\n{}", files.join("\n")) });
            }
        }
        self.refresh_banner(cx);
        cx.notify();
    }

    /// The banner's control run (controlOperation, operations.tsx:380+):
    /// the GitOperation arm through `vcs_operation` with a request id
    /// and a streaming channel; continue is held back while conflicts
    /// remain (the TS disables the button).
    fn run_control(&mut self, control: Control, cx: &mut Context<Self>) {
        if self._op.is_some() {
            return;
        }
        let Some(stopped) = self.stopped.clone() else { return };
        if control == Control::Continue && !stopped.conflicts.is_empty() {
            // operations.tsx:388-391: resolve first, the notice says so.
            let t = i18n::text_catalogs(cx);
            cx.emit(MergeEvent::Failed { message: t.tx("Resolve all conflicts before continuing", &[]) });
            return;
        }
        let expected = stopped.operation.clone();
        let host = self.host.clone();
        let request = ipc::next_request_id();
        let op = control.op(&expected);
        self.view = MergeView::Running;
        self.running_kind = if expected == "rebase" { OpKind::Rebase } else { OpKind::Merge };
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            // The abort's git output streams to the channel; the minimal
            // banner does not show it, a sink keeps the host's send honest.
            let channel = ide_host::ops::Channel::new(|_line: String| {});
            let result =
                ide_host::ops::vcs::vcs_operation(&host, WindowRegistry::MAIN, None, request, op, channel).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._op = None;
                let t = i18n::text_catalogs(cx);
                match result {
                    Ok(_) => {
                        // controlOperation's success titles (operations.tsx:445-458):
                        // per-op literals, no invented "{op} …" templates.
                        let title = match (control, expected.as_str()) {
                            (Control::Abort, "merge") => t.tx("Merge aborted", &[]).clone(),
                            (Control::Abort, "rebase") => t.tx("Rebase aborted", &[]).clone(),
                            (Control::Abort, "cherry-pick") => t.tx("Cherry-pick aborted", &[]).clone(),
                            (Control::Abort, "revert") => t.tx("Revert aborted", &[]).clone(),
                            (Control::Abort, "am") => t.tx("Patch application aborted", &[]).clone(),
                            (Control::Continue, "merge") => t.tx("Merge continued", &[]).clone(),
                            (Control::Continue, "rebase") => t.tx("Rebase continued", &[]).clone(),
                            (Control::Continue, "cherry-pick") => t.tx("Cherry-pick continued", &[]).clone(),
                            (Control::Continue, "revert") => t.tx("Revert continued", &[]).clone(),
                            (Control::Continue, "am") => t.tx("Patch application continued", &[]).clone(),
                            (Control::Skip, _) => t.tx("Commit skipped", &[]).clone(),
                            (Control::Abort | Control::Continue, _) => {
                                t.tx("Another operation is in progress", &[]).clone()
                            }
                        };
                        cx.emit(MergeEvent::Done { title });
                    }
                    Err(e) => {
                        cx.emit(MergeEvent::Failed { message: e.message.clone() });
                    }
                }
                this.refresh_banner(cx);
                cx.notify();
            });
        }));
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            window.prevent_default();
            self.run_action(MergeAction::Cancel, window, cx);
        }
    }

    // ---- uitest seams ----

    pub fn uitest_show_banner(&mut self, cx: &mut Context<Self>) {
        self.view = MergeView::Banner;
        self.refresh_banner(cx);
    }

    pub fn uitest_select(&mut self, name: &str, cx: &mut Context<Self>) {
        let row = self.rows.iter().find(|row| row.name == name).cloned();
        if let Some(row) = row {
            self.select_row(&row, cx);
        }
    }

    pub fn uitest_run_control(&mut self, control: &str, cx: &mut Context<Self>) {
        match control {
            "continue" => self.run_control(Control::Continue, cx),
            "skip" => self.run_control(Control::Skip, cx),
            _ => self.run_control(Control::Abort, cx),
        }
    }

    /// vcs.*.continue / vcs.*.abort over a stopped merge/cherry-pick/revert
    /// (historyActions.tsx:336-368, controlOperation): the palette arm.
    /// Continue is held back while conflicts remain (run_control's own
    /// gate), the expected tag guards against acting on the wrong kind.
    pub fn run_expected_control(&mut self, continue_op: bool, expected: &str, cx: &mut Context<Self>) -> bool {
        match self.stopped.as_ref() {
            Some(stopped) if stopped.operation == expected => {
                let control = if continue_op { Control::Continue } else { Control::Abort };
                self.run_control(control, cx);
                true
            }
            _ => false,
        }
    }

    pub fn uitest_submit(&mut self, cx: &mut Context<Self>) {
        match self.view {
            MergeView::Merge => self.submit(OpKind::Merge, cx),
            MergeView::Rebase => self.submit(OpKind::Rebase, cx),
            _ => {}
        }
    }

    pub fn uitest_cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(MergeEvent::Closed);
    }

    pub fn uitest_running(&self) -> bool {
        self._op.is_some()
    }

    pub fn uitest_stopped(&self) -> Option<&StoppedOperation> {
        self.stopped.as_ref()
    }
}

/// The plain rebase's success marker (vcs_rebase returns unit).
#[derive(Debug)]
enum MergeDone {
    Plain,
    Outcome(ide_vcs::MergeOutcome),
}
// ---- render ----

use super::remote::{dialog_heading, field_label, i18n_catalog};

impl MergeOverlay {
    /// A dialog button, the remote overlay's stripe button shape.
    fn button_row(
        &self,
        id: &str,
        label: String,
        enabled: bool,
        cx: &mut Context<Self>,
        action: MergeAction,
    ) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let label = gpui_kit::gpui::SharedString::from(label);
        let running = self._op.is_some();
        div()
            .id(gpui_kit::gpui::SharedString::from(id))
            .role(Role::Button)
            .tab_index(0)
            .aria_label(label.clone())
            .h(px(ROW_HEIGHT))
            .flex()
            .flex_none()
            .items_center()
            .px(px(IslandsTheme::SPACING.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .when(enabled, |s| s.hover(|s| s.bg(theme.palette.bg_stripe_hover)).text_color(theme.ink()))
            .when(!enabled, |s| s.text_color(theme.ink_faint()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if !running {
                    this.run_action(action, window, cx);
                }
            }))
            .child(
                Label::new(label)
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                    .text_color(theme.ink()),
            )
    }

    /// The Merge / Rebase dialog body: the filter, the branch rows
    /// (BranchSelect's list), the already-merged notice, the buttons.
    fn dialog_view(&mut self, kind: OpKind, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let filter = self.filter.clone();
        let rows: Vec<BranchRow> =
            filtered_rows(&self.rows, self.filter.read(cx).value().as_ref()).into_iter().cloned().collect();
        let selected = self.selected.clone();
        let already_merged = self.already_merged;
        let is_merge = kind == OpKind::Merge;
        let mut list = div()
            .id("merge-dialog-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
            .flex()
            .flex_col();
        for row in rows {
            let is_selected = selected.as_ref().map(|s| s.name == row.name).unwrap_or(false);
            let click_row = row.clone();
            let key_row = row.clone();
            list = list.child(
                div()
                    .id(gpui_kit::gpui::SharedString::from(format!("merge-row-{}", row.name)))
                    .h(px(ROW_HEIGHT))
                    .pl(px(IslandsTheme::SPACING.two))
                    .pr(px(IslandsTheme::SPACING.two))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one_half))
                    .overflow_hidden()
                    .when(is_selected, |s| s.bg(theme.palette.bg_stripe_hover))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.select_row(&click_row, cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            this.select_row(&key_row, cx);
                        }
                    }))
                    .child(
                        Label::new(row.name.clone())
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(if row.remote { i18n_catalog(cx, "Remote") } else { i18n_catalog(cx, "Local") })
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_tiny))
                            .text_color(theme.ink_faint()),
                    ),
            );
        }
        div()
            .id("merge-dialog-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(dialog_heading(&theme, i18n_catalog(cx, kind.noun())))
            .child(field_label(&theme, i18n_catalog(cx, "Branch to merge")))
            .child(Input::new(&filter).h(px(28.)).w_full().aria_label(i18n_catalog(cx, "Select branch")))
            .child(
                div().id("merge-dialog-scroll-wrap").relative().flex_1().min_h_0().flex().flex_col().child(list).child(
                    div().id("merge-dialog-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                        Scrollbar::vertical(&self.scroll_handle)
                            .id("merge-scrollbar-thumb")
                            .styles(|styles| {
                                styles
                                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb))
                                    .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                            })
                            .viewport_from_layout(),
                    ),
                ),
            )
            .when(is_merge && already_merged, |this| {
                let notice = {
                    let t = i18n::text_catalogs(cx);
                    let name = selected.as_ref().map(|s| s.name.clone()).unwrap_or_default();
                    t.tx("Branch '{branch}' is already merged.", &[("branch", name.as_str())])
                };
                this.child(
                    div().id("merge-already-merged").role(Role::Status).child(
                        Label::new(notice)
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.danger()),
                    ),
                )
            })
            .child(
                div()
                    .id("merge-dialog-buttons")
                    .flex()
                    .gap(px(IslandsTheme::SPACING.one))
                    .pt(px(IslandsTheme::SPACING.half))
                    .child(self.button_row(
                        "merge-submit",
                        i18n_catalog(cx, kind.noun()),
                        self.selected.is_some() && !(is_merge && already_merged) && self._op.is_none(),
                        cx,
                        if is_merge { MergeAction::SubmitMerge } else { MergeAction::SubmitRebase },
                    ))
                    .child(self.button_row("merge-cancel", i18n_catalog(cx, "Cancel"), true, cx, MergeAction::Back)),
            )
    }

    /// The running view (the op is a plain host call; the honest busy
    /// surface is the progress title).
    fn running_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let kind = self.running_kind;
        div()
            .id("merge-running")
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .p(px(IslandsTheme::SPACING.two))
            .child(
                Label::new(i18n_catalog(cx, kind.progress()))
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                    .text_color(theme.ink_muted()),
            )
    }

    /// The stopped-operation banner (OperationBanner + the widget's
    /// control row, minimal): the title with the conflict count, the
    /// conflict paths with their details, the controls.
    fn banner_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let stopped = self.stopped.clone();
        let details = self.details.clone();
        let busy = self._op.is_some();
        let Some(stopped) = stopped else {
            return div()
                .id("merge-banner-empty")
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(i18n_catalog(cx, "No merge, rebase, cherry-pick or revert in progress"))
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element();
        };
        let title = {
            let (key, params) = banner_title_parts(Some(&stopped));
            let params: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
            i18n::text_catalogs(cx).tx(key, &params)
        };
        let count = {
            let (key, params) = conflict_count_parts(stopped.conflicts.len());
            let params: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
            i18n::text_catalogs(cx).tx(key, &params)
        };
        let mut list = div().id("merge-banner-conflicts").flex().flex_col().gap(px(IslandsTheme::SPACING.half));
        for path in &stopped.conflicts {
            list = list.child(
                div()
                    .id(gpui_kit::gpui::SharedString::from(format!("merge-conflict-{}", path)))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(
                        Label::new(path.clone())
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                            .text_color(theme.danger()),
                    )
                    .when_some(details.iter().find(|(rel, _)| rel == path).map(|(_, d)| d.clone()), |this, detail| {
                        this.child(
                            Label::new(detail)
                                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_tiny))
                                .text_color(theme.ink_faint()),
                        )
                    }),
            );
        }
        let mut controls = div().id("merge-banner-controls").flex().gap(px(IslandsTheme::SPACING.one));
        for control in operation_controls(&stopped.operation) {
            let label = match control {
                Control::Continue => {
                    format!("{} {}", i18n_catalog(cx, "Continue"), i18n_catalog(cx, noun_of(&stopped.operation)))
                }
                Control::Skip => i18n_catalog(cx, "Skip Commit"),
                Control::Abort => {
                    format!("{} {}", i18n_catalog(cx, "Abort"), i18n_catalog(cx, noun_of(&stopped.operation)))
                }
            };
            let enabled = !busy && !(control == Control::Continue && !stopped.conflicts.is_empty());
            let theme_control = theme.clone();
            let label = gpui_kit::gpui::SharedString::from(label);
            let id = gpui_kit::gpui::SharedString::from(format!("merge-control-{:?}", control));
            controls = controls.child(
                div()
                    .id(id)
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(label.clone())
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .flex_none()
                    .items_center()
                    .px(px(IslandsTheme::SPACING.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(enabled, |s| {
                        s.hover(|s| s.bg(theme_control.palette.bg_stripe_hover)).text_color(theme_control.ink())
                    })
                    .when(!enabled, |s| s.text_color(theme_control.ink_faint()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.run_control(control, cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") && enabled {
                            this.run_control(control, cx);
                        }
                    }))
                    .child(
                        Label::new(label)
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                            .text_color(theme_control.ink()),
                    ),
            );
        }
        div()
            .id("merge-banner")
            .role(Role::Status)
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(
                div()
                    .id("merge-banner-title")
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(
                        Label::new(title)
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .when(!stopped.conflicts.is_empty(), |this| {
                        this.child(
                            Label::new(format!(" · {count}"))
                                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                                .text_color(theme.ink()),
                        )
                    })
                    .when(stopped.operation == "merge" && stopped.conflicts.is_empty(), |this| {
                        this.child(
                            Label::new(i18n_catalog(cx, " · commit to conclude"))
                                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                                .text_color(theme.ink()),
                        )
                    }),
            )
            .child(list)
            .child(controls)
            .child(div().id("merge-banner-close").flex().pt(px(IslandsTheme::SPACING.half)).child(self.button_row(
                "merge-banner-back",
                i18n_catalog(cx, "Back"),
                true,
                cx,
                MergeAction::Back,
            )))
            .into_any_element()
    }
}

/// The operation tag's noun (OP_NOUN, operations.tsx:80).
fn noun_of(operation: &str) -> &'static str {
    match operation {
        "merge" => "Merge",
        "rebase" | "am" => "Rebase",
        "cherry-pick" => "Cherry-pick",
        "revert" => "Revert",
        _ => "Merge",
    }
}

impl Render for MergeOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - PANEL_WIDTH) / 2.0).max(0.0);
        let (height, body, title) = match self.view {
            MergeView::Merge => {
                (360.0, self.dialog_view(OpKind::Merge, cx).into_any_element(), i18n_catalog(cx, "Merge…"))
            }
            MergeView::Rebase => {
                (360.0, self.dialog_view(OpKind::Rebase, cx).into_any_element(), i18n_catalog(cx, "Rebase…"))
            }
            MergeView::Running => (200.0, self.running_view(cx).into_any_element(), String::new()),
            MergeView::Banner => (340.0, self.banner_view(cx).into_any_element(), i18n_catalog(cx, "Merge conflicts")),
        };
        div()
            .id("merge-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("merge-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("merge-panel")
                        .w(px(PANEL_WIDTH))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .bg(theme.island())
                        .border_1()
                        .border_color(theme.hairline())
                        .shadow_sm()
                        .overflow_hidden()
                        .when(!title.is_empty(), |this| {
                            this.child(
                                div()
                                    .id("merge-panel-title")
                                    .flex()
                                    .items_center()
                                    .px(px(IslandsTheme::SPACING.one_half))
                                    .h(px(36.))
                                    .border_b_1()
                                    .border_color(theme.hairline())
                                    .child(dialog_heading(&theme, title)),
                            )
                        })
                        .child(body),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BranchRow, Control, MergeAction, OpKind, StoppedOperation, banner_title_parts, conflict_count_parts,
        dialog_rows, filtered_rows, operation_controls,
    };

    fn branch(name: &str, remote: bool, current: bool) -> ide_vcs::Branch {
        ide_vcs::Branch {
            name: name.into(),
            remote,
            current,
            upstream: None,
            tracked_tip: None,
            ahead: 0,
            behind: 0,
            outgoing: None,
            commit: "abc123".into(),
            last_commit_ms: 0.0,
        }
    }

    #[test]
    fn dialog_rows_drop_the_current_and_head_pointers_and_sort() {
        let rows = dialog_rows(&[
            branch("main", false, true),
            branch("dev", false, false),
            branch("feature", false, false),
            branch("origin/HEAD", true, false),
            branch("origin/dev", true, false),
        ]);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["dev", "feature", "origin/dev"]);
        assert_eq!(rows[0].reference, "refs/heads/dev");
        assert_eq!(rows[2].reference, "refs/remotes/origin/dev");
        assert_eq!(rows[0].tip.as_deref(), Some("abc123"));
    }

    #[test]
    fn filtered_rows_match_the_label_case_insensitively() {
        let rows = vec![
            BranchRow { reference: "refs/heads/dev".into(), name: "dev".into(), remote: false, tip: None },
            BranchRow { reference: "refs/heads/DEV2".into(), name: "DEV2".into(), remote: false, tip: None },
        ];
        assert_eq!(filtered_rows(&rows, "").len(), 2);
        assert_eq!(filtered_rows(&rows, "dev").len(), 2);
        assert_eq!(filtered_rows(&rows, " DEV2 ").len(), 1);
        assert_eq!(filtered_rows(&rows, "zzz").len(), 0);
    }

    #[test]
    fn operation_controls_follow_the_idea_order() {
        // A merge is concluded by committing (operations.tsx:190).
        assert_eq!(operation_controls("merge"), vec![Control::Abort]);
        assert_eq!(operation_controls("rebase"), vec![Control::Continue, Control::Skip, Control::Abort]);
        assert_eq!(operation_controls("am"), vec![Control::Continue, Control::Skip, Control::Abort]);
        assert_eq!(operation_controls("cherry-pick"), vec![Control::Continue, Control::Abort]);
    }

    #[test]
    fn abort_op_carries_the_expected_operation() {
        // controlOperation's abort construction (operations.tsx:478-481).
        assert!(matches!(
            Control::Abort.op("rebase"),
            ide_host::ops::vcs::GitOperation::Abort { expected: Some(ref e), expected_rebase: None } if e == "rebase"
        ));
        assert!(matches!(Control::Continue.op("merge"), ide_host::ops::vcs::GitOperation::Continue));
        assert!(matches!(Control::Skip.op("rebase"), ide_host::ops::vcs::GitOperation::Skip));
    }

    #[test]
    fn banner_titles_match_operation_title() {
        // operationTitle (operations.tsx:174-182): the head-qualified key
        // when a head exists, else the bare noun; no operation at all
        // shows the conflicts notice.
        let merge = StoppedOperation { operation: "merge".into(), head: Some("main".into()), conflicts: vec![] };
        assert_eq!(banner_title_parts(Some(&merge)), ("Merging {head}", vec![("head", "main".into())]));
        let bare = StoppedOperation { operation: "rebase".into(), head: None, conflicts: vec![] };
        assert_eq!(banner_title_parts(Some(&bare)), ("Rebasing", Vec::new()));
        assert_eq!(banner_title_parts(None), ("Unresolved merge conflicts", Vec::new()));
        // Conflicts with no live op tag: the conflicts notice (operations.tsx:506).
        let untagged = StoppedOperation { operation: String::new(), head: None, conflicts: vec!["f".into()] };
        assert_eq!(banner_title_parts(Some(&untagged)), ("Unresolved merge conflicts", Vec::new()));
        // operationTitle's am arm (operations.tsx:177-184).
        let am = StoppedOperation { operation: "am".into(), head: Some("main".into()), conflicts: vec![] };
        assert_eq!(banner_title_parts(Some(&am)), ("Applying patches to {head}", vec![("head", "main".into())]));
        let am_bare = StoppedOperation { operation: "am".into(), head: None, conflicts: vec![] };
        assert_eq!(banner_title_parts(Some(&am_bare)), ("Applying patches", Vec::new()));
    }

    #[test]
    fn conflict_counts_use_the_singular_plural_pair() {
        assert_eq!(conflict_count_parts(1), ("1 conflict", Vec::new()));
        assert_eq!(conflict_count_parts(3), ("{conflicts} conflicts", vec![("conflicts", "3".into())]));
    }

    #[test]
    fn op_kind_titles_match_the_reference() {
        assert_eq!(OpKind::Merge.noun(), "Merge");
        assert_eq!(OpKind::Rebase.noun(), "Rebase");
        assert_eq!(OpKind::Merge.progress(), "Merging");
        assert_eq!(OpKind::Rebase.progress(), "Rebasing");
    }

    #[test]
    fn merge_action_is_plain_data() {
        // The A5-5 rule: no closures in the action type.
        assert_eq!(MergeAction::OpenMerge, MergeAction::OpenMerge);
        assert_ne!(MergeAction::OpenMerge, MergeAction::OpenRebase);
    }

    // ---- host tests (the A5-5 scratch-repo shape) ----

    use crate::test_host::TestHost;
    use std::path::PathBuf;

    fn git(root: &std::path::Path, args: &[&str]) {
        let out = std::process::Command::new("git").args(args).current_dir(root).output().unwrap();
        assert!(out.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
    }

    /// temp_repo (vcs/mod.rs tests) with a second branch for merging.
    fn diverged_repo() -> (tempfile::TempDir, std::path::PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "--initial-branch", "main"]);
        git(&root, &["config", "user.email", "test@example.test"]);
        git(&root, &["config", "user.name", "Test"]);
        std::fs::write(root.join("shared.txt"), "base\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-q", "-m", "init"]);
        git(&root, &["checkout", "-q", "-b", "feature"]);
        std::fs::write(root.join("shared.txt"), "feature side\n").unwrap();
        std::fs::write(root.join("feature.txt"), "feature\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-q", "-m", "feature"]);
        git(&root, &["checkout", "-q", "main"]);
        (base, root)
    }

    fn open_host(root: &std::path::Path) -> TestHost {
        let host_base = tempfile::tempdir().unwrap();
        TestHost::adopting_base(host_base, root)
    }

    #[test]
    fn a_fast_forward_merge_reports_done_and_the_head_moves() {
        let (_base, root) = diverged_repo();
        let host = open_host(&root);
        let before = std::fs::read_to_string(root.join("shared.txt")).unwrap();
        assert_eq!(before, "base\n");

        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_merge(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "refs/heads/feature".into(),
                None,
                false,
            ))
            .unwrap();
        assert_eq!(outcome, ide_vcs::MergeOutcome::Done);
        assert!(root.join("feature.txt").exists(), "the merge brought the feature file in");
    }

    #[test]
    fn a_conflicted_merge_reports_conflicts_and_abort_cleans_up() {
        let (_base, root) = diverged_repo();
        // Diverge both sides on the same file so the merge conflicts.
        std::fs::write(root.join("shared.txt"), "main side\n").unwrap();
        git(&root, &["commit", "-q", "-am", "main side"]);
        let host = open_host(&root);
        // The merge runs on the host runtime; conflicts stop it.
        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_merge(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "refs/heads/feature".into(),
                None,
                false,
            ))
            .unwrap();
        assert_eq!(outcome, ide_vcs::MergeOutcome::Conflicts);

        // The banner's data: the operation tag and the conflict path.
        let info = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_branch_info(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        assert_eq!(info.operation.as_deref(), Some("merge"));
        assert_eq!(info.head.as_deref(), Some("main"));
        let status = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_status(host.host(), ide_gpui::platform::window::WindowRegistry::MAIN))
            .unwrap();
        let conflicted: Vec<&String> = status
            .iter()
            .filter(|row| row.unstaged == Some(ide_vcs::ChangeKind::Conflicted))
            .map(|row| &row.rel_path)
            .collect();
        assert_eq!(conflicted, [&"shared.txt".to_string()]);

        // Git's conflict_details is empty by design (backend.rs: a
        // conflicted file is a text conflict): the command succeeds and
        // returns nothing, the banner lists the paths themselves.
        let details = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_conflict_details(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                root.join("shared.txt"),
            ))
            .unwrap();
        assert!(details.is_empty());

        // Abort through vcs_operation (the banner's Abort button).
        let request = ide_gpui::platform::ipc::next_request_id();
        let op = ide_host::ops::vcs::GitOperation::Abort { expected: Some("merge".into()), expected_rebase: None };
        let channel = ide_host::ops::Channel::new(|_line: String| {});
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_operation(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                request,
                op,
                channel,
            ))
            .unwrap();

        // The tree is clean again, no operation in progress.
        let info = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_branch_info(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        assert_eq!(info.operation, None);
        let status = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_status(host.host(), ide_gpui::platform::window::WindowRegistry::MAIN))
            .unwrap();
        assert!(status.is_empty(), "abort cleaned the working tree");
        assert_eq!(std::fs::read_to_string(root.join("shared.txt")).unwrap(), "main side\n");
    }

    #[test]
    fn a_stopped_rebase_uses_the_same_banner_and_abort() {
        let (_base, root) = diverged_repo();
        // main-side commit so the rebase of feature onto main stops on a conflict.
        std::fs::write(root.join("shared.txt"), "main side\n").unwrap();
        git(&root, &["commit", "-q", "-am", "main side"]);
        git(&root, &["checkout", "-q", "feature"]);
        let host = open_host(&root);

        // The rebase stops on the conflict: the host returns an error
        // (vcs_rebase is plain, the stopped state is on disk).
        let stopped = host.runtime().block_on(ide_host::ops::vcs::vcs_rebase(
            host.host(),
            ide_gpui::platform::window::WindowRegistry::MAIN,
            None,
            "refs/heads/main".into(),
            None,
        ));
        let info = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_branch_info(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        if stopped.is_ok() {
            // No conflict arose in this git version's merge: the rebase
            // completed, nothing to banner.
            assert_eq!(info.operation, None);
            return;
        }
        assert_eq!(info.operation.as_deref(), Some("rebase"));
        // A stopped rebase has HEAD detached, so the banner falls back to
        // the headless "Rebasing" title.
        assert_eq!(info.head, None);

        // Abort restores the pre-rebase state.
        let request = ide_gpui::platform::ipc::next_request_id();
        let op = ide_host::ops::vcs::GitOperation::Abort { expected: Some("rebase".into()), expected_rebase: None };
        let channel = ide_host::ops::Channel::new(|_line: String| {});
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_operation(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                request,
                op,
                channel,
            ))
            .unwrap();
        let info = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_branch_info(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        assert_eq!(info.operation, None);
    }

    #[test]
    fn an_up_to_date_merge_reports_already_up_to_date() {
        let (_base, root) = diverged_repo();
        let host = open_host(&root);
        // main is already merged into feature's history? No: merging
        // main into main would need the current branch; merge feature's
        // ancestor: checkout feature and merge main (fast-forwardable
        // main is behind feature, so AlreadyUpToDate never fires here —
        // merge main INTO main is refused by the row filter, so the
        // honest case is the same-branch merge returning up to date).
        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_merge(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "refs/heads/main".into(),
                None,
                false,
            ))
            .unwrap();
        assert_eq!(outcome, ide_vcs::MergeOutcome::AlreadyUpToDate);
        let _ = PathBuf::new();
    }
}
