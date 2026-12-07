//! Fetch / Pull / Push (A5-5): the remote-operation slice of the React
//! UI (remoteUi.tsx, ops.ts runRemote, PushDialog, FetchButton's
//! vcs.fetch, BranchSync's incoming marker). One streaming op view (the
//! run console's Channel seam, run/session.rs) mounts over the work,
//! the push dialog resolves its destination through
//! `vcs_push_target_choices`, and the incoming badge surfaces
//! `vcs_check_incoming` observations next to the branch counts.
//!
//! Non-goals: multi-root routing (multiRoot.ts), the rejected-push
//! recovery rounds (pushTargets' retry loop), SVN update flows,
//! submodules, LFS, shelf batches, the push-commit diff browser
//! (PushChanges.tsx), the periodic incoming poll (incoming.ts) — the
//! badge check runs on open and after each op — and the full pull flag
//! matrix (PullDialog's branch picker): this slice pulls the upstream
//! with or without rebase.

use crate::theme::IslandsTheme;
use gpui_kit::component::Sizable;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{App, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Window, div, px,
};
use ide_core::RequestId;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;
use std::time::Duration;

use super::ROW_HEIGHT;

/// The overlay's geometry, the Stashes overlay's (A5-4): centred card on
/// the scrim, no tool-window anchor in the shell yet.
pub const PANEL_WIDTH: f32 = 460.0;
/// The output view's line cap (the run console's buffer discipline).
const MAX_OUTPUT_LINES: usize = 200;
/// How often a running op's output queue is drained (the run pane's
/// cadence, pane.rs:50).
const DRAIN_INTERVAL: Duration = Duration::from_millis(16);

/// REMOTE_TITLE (ops.ts:185-210): the progress text and the done title
/// per op. Only the ops this slice runs are listed; the rest of the
/// reference map stays out until a slice needs it.
pub fn remote_title(kind: RemoteKind) -> (&'static str, &'static str) {
    match kind {
        RemoteKind::Fetch => ("Fetching", "Fetch"),
        RemoteKind::Pull => ("Updating project", "Update"),
        RemoteKind::Push => ("Pushing", "Push"),
        // Slice 13's one-shot extras (ops.ts:189-196).
        RemoteKind::Extra(op) => crate::vcs::git_extras::extra_title(&op),
        // push-rejected recovery (remoteUi.tsx:1510): the fetch that
        // precedes reopening the push dialog.
        RemoteKind::FetchAndReview => ("Fetching", "Fetch"),
    }
}

/// The slice's RemoteOp kinds (what vcs.fetch / vcs.pull / vcs.push run;
/// the host enum carries more, commands.rs:228).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteKind {
    Fetch,
    Pull,
    Push,
    /// The git-extras' one-shot ops (git_extras.rs).
    Extra(crate::vcs::git_extras::ExtraOp),
    /// vcs.push.fetchAndReview's fetch leg (the review reopen follows).
    FetchAndReview,
}

/// `FetchAndReview` carries a `PushSelection` (no `PartialEq` in
/// ide-vcs), so the action is `Clone + Debug` only.
#[derive(Clone, Debug)]
pub enum RemoteAction {
    Fetch,
    OpenPush,
    OpenPull,
    SubmitPush,
    SubmitPull,
    Cancel,
    Back,
    /// vcs.initSubmodules / syncSubmodules / lfsPull / unshallow: run
    /// straight, no dialog (actions.tsx:701-744).
    Extra(crate::vcs::git_extras::ExtraOp),
    /// vcs.push.fetchAndReview's rejected-push recovery leg.
    FetchAndReview {
        selection: ide_vcs::PushSelection,
    },
    /// vcs.pullRemoteBranch (branchOps.ts:1066): the split tracked ref.
    PullFrom {
        remote: String,
        branch: String,
        rebase: bool,
    },
    /// vcs.showConsole (actions.tsx:1249): the output view, no op.
    ShowConsole,
}

/// The host op for a UI request (ops.ts runRemote's op construction).
#[derive(Clone, Debug)]
pub enum RemoteRequest {
    /// vcs.fetch (actions.tsx:685): every remote, report on.
    Fetch,
    /// vcs.pull's dialog submit: the upstream with or without rebase
    /// (PullDialog's rebase checkbox, gitMenuDialogs.tsx).
    Pull { rebase: bool },
    /// The push dialog's submit (PushDialog's push, remoteUi.tsx):
    /// the resolved selection and the force-with-lease / set-upstream
    /// options (pushInspection.tsx:122 selectedPushOperation).
    Push { selection: ide_vcs::PushSelection, force_with_lease: bool, set_upstream: bool },
    /// The one-shot extras (actions.tsx:701-744): no report, progress
    /// and done titles only.
    Extra(crate::vcs::git_extras::ExtraOp),
    /// fetchAndReviewPush (remoteUi.tsx:1510): fetch the rejected
    /// push's target, then reopen the push view for the review.
    FetchAndReview { selection: ide_vcs::PushSelection },
    /// pullRemoteBranch (branchOps.ts:1066): the split tracking ref.
    PullFrom { remote: String, branch: String, rebase: bool },
}

impl RemoteRequest {
    pub fn kind(&self) -> RemoteKind {
        match self {
            RemoteRequest::Fetch => RemoteKind::Fetch,
            RemoteRequest::Pull { .. } => RemoteKind::Pull,
            RemoteRequest::Push { .. } => RemoteKind::Push,
            RemoteRequest::Extra(op) => RemoteKind::Extra(*op),
            RemoteRequest::FetchAndReview { .. } => RemoteKind::FetchAndReview,
            RemoteRequest::PullFrom { .. } => RemoteKind::Pull,
        }
    }

    /// The `vcs_remote` op argument (runRemoteRound's remoteOp).
    pub fn op(&self) -> ide_host::ops::vcs::RemoteOp {
        use ide_host::ops::vcs::RemoteOp;
        match self {
            RemoteRequest::Fetch => RemoteOp::Fetch { background: false, report: true, skip_remotes: Vec::new() },
            RemoteRequest::Pull { rebase } => RemoteOp::Pull { rebase: *rebase, expected_branch: None },
            RemoteRequest::Push { selection, force_with_lease, set_upstream } => RemoteOp::PushSelected {
                selection: selection.clone(),
                force_with_lease: *force_with_lease,
                set_upstream: *set_upstream,
                tags: None,
                no_verify: false,
                inspected: None,
            },
            RemoteRequest::Extra(op) => op.remote_op(),
            RemoteRequest::FetchAndReview { selection } => RemoteOp::FetchPushTarget { selection: selection.clone() },
            RemoteRequest::PullFrom { remote, branch, rebase } => RemoteOp::PullFrom {
                remote: remote.clone(),
                branches: vec![branch.clone()],
                rebase: Some(*rebase),
                options: Default::default(),
            },
        }
    }
}

/// The queued output of a running op: the `vcs_remote` Channel pushes
/// here from the host runtime, the overlay drains it on the UI side (the
/// run console's `OutputQueue` pattern, console.rs:271). The Notify
/// wakes the drain task on the first push (no idle tick); `notify_one`'s
/// stored permit means a push racing the drain's take cannot be missed.
#[derive(Default)]
pub struct OutputQueue {
    lines: std::sync::Mutex<Vec<String>>,
    notify: tokio::sync::Notify,
}

impl OutputQueue {
    pub fn push(&self, line: String) {
        self.lines.lock().unwrap().push(line);
        self.notify.notify_one();
    }

    /// Takes everything buffered, oldest first.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.lines.lock().unwrap())
    }

    /// The drain task's wake signal: fires after the first push.
    pub async fn notified(&self) {
        self.notify.notified().await;
    }
}

/// describePush (pushReport.ts:26-69), structure verbatim: results group
/// by reference first (one remote can have several push URLs and Git can
/// report different changes for the same ref); mixed-status groups fall
/// back to "Pushed to {to}"; tag refs collect into the tag summary lines;
/// up-to-date refs vanish; an empty report is "Push successful" and an
/// all-up-to-date one "Everything is up to date".
pub fn push_report_lines(cx: &App, report: &ide_core::error::PushReport) -> Vec<String> {
    let tx = i18n::text_catalogs(cx);
    if report.refs.is_empty() {
        return vec![tx.tx("Push successful", &[])];
    }

    let mut updates: std::collections::BTreeMap<&str, Vec<&ide_core::error::PushRefResult>> =
        std::collections::BTreeMap::new();
    for result in &report.refs {
        if result.status == ide_core::error::PushRefStatus::UpToDate {
            continue;
        }
        updates.entry(result.reference.as_str()).or_default().push(result);
    }

    let mut lines = Vec::new();
    let mut tags: Vec<String> = Vec::new();
    for (r#ref, refs) in &updates {
        let branch = r#ref.strip_prefix("refs/heads/").map(str::to_string).unwrap_or_else(|| r#ref.to_string());
        let to = match &report.remote {
            Some(remote) => format!("{remote}/{branch}"),
            None => branch.clone(),
        };
        let (status, commits) = (refs[0].status, refs[0].commits);
        if r#ref.starts_with("refs/tags/")
            && refs.iter().all(|update| update.status != ide_core::error::PushRefStatus::Deleted)
        {
            tags.push(r#ref.strip_prefix("refs/tags/").unwrap().to_string());
        } else if !refs.iter().all(|update| update.status == status) {
            // One remote can have several push URLs and Git can report
            // different changes for the same ref (pushReport.ts:43-45).
            lines.push(tx.tx("Pushed to {to}", &[("to", &to)]));
        } else if status == ide_core::error::PushRefStatus::Created && r#ref.starts_with("refs/heads/") {
            lines.push(tx.tx("Pushed to new branch {to}", &[("to", &to)]));
        } else if status == ide_core::error::PushRefStatus::Forced {
            lines.push(tx.tx("Force pushed to {to}", &[("to", &to)]));
        } else if status == ide_core::error::PushRefStatus::Deleted {
            lines.push(tx.tx("Deleted remote ref {to}", &[("to", &to)]));
        } else if let Some(commits) = commits {
            let n = commits.to_string();
            if commits == 1 {
                lines.push(tx.tx("Pushed {n} commit to {remote}", &[("n", "1"), ("remote", &to)]));
            } else {
                lines.push(tx.tx("Pushed {n} commits to {remote}", &[("n", &n), ("remote", &to)]));
            }
        } else {
            lines.push(tx.tx("Pushed to {to}", &[("to", &to)]));
        }
    }

    if let Some(remote) = &report.remote {
        if tags.len() == 1 {
            lines.push(tx.tx("Pushed tag {tag} to {remote}", &[("tag", &tags[0]), ("remote", remote)]));
        } else if tags.len() > 1 {
            lines.push(
                tx.tx("Pushed {count} tags to {remote}", &[("count", &tags.len().to_string()), ("remote", remote)]),
            );
        }
    } else if tags.len() == 1 {
        lines.push(tx.tx("Pushed tag {tag}", &[("tag", &tags[0])]));
    } else if tags.len() > 1 {
        lines.push(tx.tx("Pushed {count} tags", &[("count", &tags.len().to_string())]));
    }
    if lines.is_empty() {
        lines.push(tx.tx("Everything is up to date", &[]));
    }
    lines
}

/// The FetchReport summary (runRemoteRound's remotes arm): one line per
/// remote, pruning noted; a remote's own error surfaces through the
/// fetch's failure path, not here.
pub fn fetch_report_lines(report: &ide_vcs::FetchReport) -> Vec<String> {
    report
        .remotes
        .iter()
        .map(|result| {
            let pruned = result.pruned.len();
            let name = result.remote.as_str();
            if pruned > 0 { format!("{name}: {pruned} pruned") } else { name.to_string() }
        })
        .collect()
}

/// BranchSync's summary (branchSyncState.ts): the behind / ahead counts
/// plus the unfetched-observation marker (store.ts:182 unfetchedBranch:
/// the observation applies while the tracked tip still matches it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncBadge {
    pub ahead: u32,
    pub behind: u32,
    /// An incoming observation that has not been fetched yet
    /// (BranchWidget's pending, "Remote changes available to fetch").
    pub unfetched: bool,
}

impl SyncBadge {
    /// BranchSync renders nothing when nothing is pending
    /// (BranchSync.tsx:36).
    pub fn is_empty(&self) -> bool {
        self.ahead == 0 && self.behind == 0 && !self.unfetched
    }

    pub fn of(info: &ide_vcs::BranchInfo, observed: Option<&ide_vcs::TrackedTip>) -> Self {
        Self {
            ahead: info.ahead,
            behind: info.behind,
            unfetched: matches!(
                (observed, info.tracked_tip.as_ref()),
                (Some(observed), Some(tip)) if observed == tip
            ),
        }
    }

    /// The idle card's badge line (BranchSync's tooltip text, " · "
    /// joined).
    pub fn summary_line(&self, cx: &App) -> String {
        let tx = i18n::text_catalogs(cx);
        let mut parts = Vec::new();
        if self.behind > 0 {
            parts.push(tx.tx("Incoming commits: {count}", &[("count", &self.behind.to_string())]));
        }
        if self.ahead > 0 {
            parts.push(tx.tx("Outgoing commits: {count}", &[("count", &self.ahead.to_string())]));
        }
        if self.unfetched {
            parts.push(tx.tx("Remote changes available to fetch", &[]));
        }
        parts.join(" · ")
    }
}

/// What the overlay tells the shell.
/// `PushSelection` (ide-vcs) carries no `PartialEq`, so the event is
/// `Clone + Debug` only.
#[derive(Clone, Debug)]
pub enum RemoteEvent {
    /// The op finished: the notification title plus the report lines
    /// (runRemote's done notice).
    Done {
        kind: RemoteKind,
        title: String,
        lines: Vec<String>,
    },
    /// The op failed (not cancelled): the error notification.
    Failed {
        message: String,
    },
    /// The push was rejected (ops.ts isPushRejected): the shell
    /// surfaces the recovery round (fetchAndReviewPush, remoteUi.tsx:1510).
    PushRejected {
        message: String,
        /// The rejected push's selection, the fetch-and-review input.
        selection: ide_vcs::PushSelection,
    },
    Closed,
}

impl EventEmitter<RemoteEvent> for RemoteOverlay {}

/// The remote-op overlay: the three actions when idle, the streaming
/// output view while an op runs, the push / pull dialogs on demand.
pub struct RemoteOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    view: RemoteView,
    /// The running op's request id (Esc / Cancel cancel it, the run
    /// session's seam).
    request: Option<RequestId>,
    /// The last kind that started (the running view's title).
    last_kind: Option<RemoteKind>,
    /// The streamed output lines, capped like the console buffer.
    output: Vec<String>,
    /// Lines delivered by the running op's stream (the run console's
    /// OutputQueue seam: the handler is context-free, the drain task
    /// wakes on the first push).
    queue: Arc<OutputQueue>,
    dropped: usize,
    /// The streaming op's task handle ONLY (a dropped Task cancels
    /// immediately, so refreshes never touch this slot).
    _op: Option<gpui_kit::Task<()>>,
    /// The notify-driven drain task, one per running op (pane.rs:370).
    _drain: Option<gpui_kit::Task<()>>,
    /// The badge refresh task (idempotent re-runs overwrite this slot).
    _badge: Option<gpui_kit::Task<()>>,
    /// The push-choices refresh task (same rule).
    _choices: Option<gpui_kit::Task<()>>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    /// The push dialog's destination fields.
    push_remotes: Vec<String>,
    push_remote_input: gpui_kit::gpui::Entity<InputState>,
    push_target_input: gpui_kit::gpui::Entity<InputState>,
    push_force: bool,
    push_setup_upstream: bool,
    /// The pull dialog's rebase flag (PullDialog's checkbox).
    pull_rebase: bool,
    /// The resolved push destination (vcs_push_target_choices).
    choices: Option<ide_vcs::PushTargetChoices>,
    /// The last observed badge (BranchInfo + check-incoming).
    badge: SyncBadge,
    /// The pending review round (fetchAndReviewPush): the fetch's
    /// Done folds this back into the push view.
    review_selection: Option<ide_vcs::PushSelection>,
    /// The last submitted push selection, the rejected round's
    /// recovery input (pushReviewTarget).
    last_push_selection: Option<ide_vcs::PushSelection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RemoteView {
    /// The idle card: the three actions.
    Idle,
    /// An op is running (or just finished): the output view.
    Running,
    /// The push dialog.
    Push,
    /// The pull dialog.
    Pull,
}

impl RemoteOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let push_remote_input = cx.new(|cx| InputState::new(window, cx));
        let push_target_input = cx.new(|cx| InputState::new(window, cx));
        let focus_handle = cx.focus_handle();
        let mut this = Self {
            theme,
            host,
            view: RemoteView::Idle,
            request: None,
            last_kind: None,
            output: Vec::new(),
            queue: Arc::default(),
            dropped: 0,
            _op: None,
            _drain: None,
            _badge: None,
            _choices: None,
            focus_handle,
            scroll_handle: ScrollHandle::new(),
            push_remotes: Vec::new(),
            push_remote_input,
            push_target_input,
            push_force: false,
            push_setup_upstream: false,
            pull_rebase: false,
            choices: None,
            badge: SyncBadge::default(),
            review_selection: None,
            last_push_selection: None,
        };
        this.refresh_push_choices(window, cx);
        this.refresh_badge(cx);
        this
    }

    /// vcs.checkIncoming, one round: the badge of the primary repository
    /// (incoming.ts checkIncoming's single-root shape; the periodic
    /// scheduler stays out).
    pub fn refresh_badge(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let request = ipc::next_request_id();
        self._badge = Some(cx.spawn(async move |this, cx| {
            let info = ide_host::ops::vcs::vcs_branch_info(&host, WindowRegistry::MAIN, None).await;
            let root = host
                .project(WindowRegistry::MAIN)
                .ok()
                .and_then(|project| project.repos().primary().map(|repo| repo.root().to_path_buf()));
            let Some(root) = root else { return };
            let incoming = ide_host::ops::vcs::vcs_check_incoming(&host, WindowRegistry::MAIN, root, request).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                let observed =
                    incoming.ok().and_then(|report| report.branches.first().map(|branch| branch.tracked_tip.clone()));
                this.badge = match info {
                    Ok(info) => SyncBadge::of(&info, observed.as_ref()),
                    Err(_) => SyncBadge::default(),
                };
                cx.notify();
            });
        }));
    }

    /// The push dialog's destination load (PushDialog's resolve effect,
    /// remoteUi.tsx): remotes plus the resolved target choices.
    fn refresh_push_choices(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let request = ipc::next_request_id();
        self._choices = Some(cx.spawn(async move |this, cx| {
            let remotes = ide_host::ops::vcs::vcs_remotes(&host, WindowRegistry::MAIN, None).await;
            let choices =
                ide_host::ops::vcs::vcs_push_target_choices(&host, WindowRegistry::MAIN, None, request, None, None)
                    .await;
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                this.push_remotes =
                    remotes.map(|remotes| remotes.into_iter().map(|r| r.name).collect()).unwrap_or_default();
                if let Ok(choices) = choices {
                    let remote = choices
                        .destination
                        .as_ref()
                        .map(|d| d.selection.remote.clone())
                        .or_else(|| this.push_remotes.first().cloned())
                        .unwrap_or_default();
                    let target = choices.destination.as_ref().map(|d| d.selection.target.clone()).unwrap_or_default();
                    this.push_remote_input.update(cx, |state, cx| state.set_value(remote, window, cx));
                    this.push_target_input.update(cx, |state, cx| state.set_value(target, window, cx));
                    this.choices = Some(choices);
                }
                cx.notify();
            });
        }));
    }

    /// The badge the status bar paints (BranchSync's icons-only mode).
    pub fn badge(&self) -> &SyncBadge {
        &self.badge
    }

    pub fn open_fetch(&mut self, cx: &mut Context<Self>) {
        self.start(RemoteRequest::Fetch, cx);
    }

    pub fn open_push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = RemoteView::Push;
        self.refresh_push_choices(window, cx);
        self.push_remote_input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub fn open_pull(&mut self, cx: &mut Context<Self>) {
        self.view = RemoteView::Pull;
        cx.notify();
    }

    /// runRemote (ops.ts:239) for one repo: `vcs_remote` with a Channel
    /// whose lines land in the output view, the request id cancellable
    /// (the run session's seam, run/session.rs). The op runs on the host
    /// runtime so the render thread never blocks.
    fn start(&mut self, request: RemoteRequest, cx: &mut Context<Self>) {
        if self.request.is_some() {
            // runRemoteRound's busy gate (ops.ts:331): one op at a time.
            let message = i18n::text_catalogs(cx).tx("Another remote operation is in progress", &[]);
            cx.emit(RemoteEvent::Failed { message });
            return;
        }
        let kind = request.kind();
        let op = request.op();
        self.last_kind = Some(kind);
        let (progress, done) = remote_title(kind);
        let request_id = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request_id);
        let queue = self.queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            // The handler has no context (run/session.rs pushes the same
            // way); the drain task folds the queue in on the UI side.
            let Ok(line) = serde_json::from_value::<String>(value.clone()) else { return };
            queue.push(line);
        }));
        let channel = stream.ops_channel::<String>();
        self.request = Some(request_id);
        self.output.clear();
        self.dropped = 0;
        self.output.push(progress.to_string());
        self.view = RemoteView::Running;
        // The notify-driven drain (pane.rs:370-398): a wake parks until
        // the first push, then a DRAIN_INTERVAL coalesce window batches a
        // burst into one fold + notify. Stops when the op is no longer
        // live (request cleared on completion or cancel).
        let drain_queue = self.queue.clone();
        self._drain = Some(cx.spawn(async move |this, cx| {
            loop {
                drain_queue.notified().await;
                cx.background_executor().timer(DRAIN_INTERVAL).await;
                let lines = drain_queue.take();
                // Folds even on the stop pass: lines already taken must
                // never die with the task (the completion path only folds
                // what is still queued).
                let stopped = this.update(cx, |this: &mut Self, cx| {
                    let live = this.request.is_some();
                    if !lines.is_empty() {
                        this.fold_output(&lines);
                        if live {
                            cx.notify();
                        }
                    }
                    !live
                });
                if stopped.unwrap_or(true) {
                    break;
                }
            }
        }));
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result =
                ide_host::ops::vcs::vcs_remote(&host, WindowRegistry::MAIN, None, request_id, op, channel, None).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.request = None;
                let tail = this.queue.take();
                this._drain = None;
                drop(subscription);
                if !tail.is_empty() {
                    this.fold_output(&tail);
                }
                match result {
                    Ok(report) => {
                        let mut lines = Vec::new();
                        match (&report, kind) {
                            (Some(ide_host::ops::vcs::RemoteOpReport::Push(report)), RemoteKind::Push) => {
                                lines = push_report_lines(cx, report);
                            }
                            (Some(ide_host::ops::vcs::RemoteOpReport::Fetch(report)), RemoteKind::Fetch) => {
                                lines = fetch_report_lines(report);
                            }
                            _ => {}
                        }
                        if lines.is_empty() {
                            lines.push(done.to_string());
                        }
                        this.output.extend(lines.iter().cloned());
                        // The review round's second leg (fetchAndReviewPush):
                        // the fetch finished, reopen the push view on the
                        // same selection so the review happens there.
                        if kind == RemoteKind::FetchAndReview {
                            if let Some(selection) = this.review_selection.take() {
                                this.last_push_selection = Some(selection);
                            }
                            this.view = RemoteView::Push;
                        }
                        cx.emit(RemoteEvent::Done { kind, title: done.to_string(), lines });
                    }
                    Err(e) => {
                        let message = e.message.clone();
                        let rejected = kind == RemoteKind::Push && is_push_rejected(&message);
                        if rejected {
                            this.output.push(message.clone());
                            let selection =
                                this.last_push_selection.clone().unwrap_or_else(|| ide_vcs::PushSelection {
                                    branch: None,
                                    revision: None,
                                    remote: String::new(),
                                    target: String::new(),
                                    special_ref: false,
                                });
                            cx.emit(RemoteEvent::PushRejected { message, selection });
                        } else if e.kind == ide_core::error::ErrorKind::Cancelled {
                            let tx = i18n::text_catalogs(cx);
                            this.output.push(tx.tx("Cancelled", &[]));
                        } else {
                            this.output.push(message.clone());
                            cx.emit(RemoteEvent::Failed { message });
                        }
                    }
                }
                this.refresh_badge(cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Esc / the Cancel button: the usages surface's cancel seam, the
    /// request id is the one `vcs_remote` holds.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.request.take() {
            ipc::host(cx).cancel_request(request);
            // The same no-loss rule as completion: fold what the stream
            // delivered before the cancel, then stop the drain.
            let tail = self.queue.take();
            self._drain = None;
            if !tail.is_empty() {
                self.fold_output(&tail);
            }
            let tx = i18n::text_catalogs(cx);
            self.output.push(tx.tx("Cancelled", &[]));
            cx.notify();
        }
    }

    /// The push dialog's submit: the edited remote + target become the
    /// selection (PushDialog's push, remoteUi.tsx).
    fn submit_push(&mut self, cx: &mut Context<Self>) {
        let remote = self.push_remote_input.read(cx).value().trim().to_string();
        let target = self.push_target_input.read(cx).value().trim().to_string();
        if remote.is_empty() || target.is_empty() {
            return;
        }
        let branch = self.choices.as_ref().and_then(|choices| choices.branch.clone());
        let selection = ide_vcs::PushSelection { branch, revision: None, remote, target, special_ref: false };
        let request = RemoteRequest::Push {
            selection: selection.clone(),
            force_with_lease: self.push_force,
            set_upstream: self.push_setup_upstream,
        };
        self.last_push_selection = Some(selection);
        self.start(request, cx);
    }

    fn submit_pull(&mut self, cx: &mut Context<Self>) {
        let rebase = self.pull_rebase;
        self.start(RemoteRequest::Pull { rebase }, cx);
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            if self.request.is_some() {
                self.cancel(cx);
            } else if self.view != RemoteView::Idle {
                self.view = RemoteView::Idle;
                cx.notify();
            } else {
                cx.emit(RemoteEvent::Closed);
            }
        }
    }

    /// Folds drained lines into the capped output (the run pane's fold,
    /// testable without a window: the cap drops from the front and
    /// counts drops).
    fn fold_output(&mut self, lines: &[String]) {
        fold_lines(&mut self.output, &mut self.dropped, lines);
    }

    pub fn running(&self) -> bool {
        self.request.is_some()
    }

    pub fn view_kind(&self) -> u8 {
        match self.view {
            RemoteView::Idle => 1,
            RemoteView::Running => 2,
            RemoteView::Push => 3,
            RemoteView::Pull => 4,
        }
    }

    pub fn output_lines(&self) -> &[String] {
        &self.output
    }

    pub fn dropped_lines(&self) -> usize {
        self.dropped
    }

    pub fn push_flags(&self) -> (bool, bool) {
        (self.push_force, self.push_setup_upstream)
    }

    pub fn pull_rebase_flag(&self) -> bool {
        self.pull_rebase
    }

    // ---- uitest surface ----

    pub fn uitest_open_fetch(&mut self, cx: &mut Context<Self>) {
        self.open_fetch(cx);
    }

    pub fn uitest_open_push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_push(window, cx);
    }

    pub fn uitest_open_pull(&mut self, cx: &mut Context<Self>) {
        self.open_pull(cx);
    }

    pub fn uitest_set_remote(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.push_remote_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        cx.notify();
    }

    pub fn uitest_set_target(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.push_target_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        cx.notify();
    }

    pub fn uitest_toggle_force(&mut self, cx: &mut Context<Self>) {
        self.push_force = !self.push_force;
        cx.notify();
    }

    pub fn uitest_toggle_setup_upstream(&mut self, cx: &mut Context<Self>) {
        self.push_setup_upstream = !self.push_setup_upstream;
        cx.notify();
    }

    pub fn uitest_toggle_rebase(&mut self, cx: &mut Context<Self>) {
        self.pull_rebase = !self.pull_rebase;
        cx.notify();
    }

    pub fn uitest_submit_push(&mut self, cx: &mut Context<Self>) {
        self.submit_push(cx);
    }

    pub fn uitest_submit_pull(&mut self, cx: &mut Context<Self>) {
        self.submit_pull(cx);
    }

    pub fn uitest_cancel(&mut self, cx: &mut Context<Self>) {
        self.cancel(cx);
    }

    /// Runs a button action (the listener's closure stays context-free).
    pub fn run_action(&mut self, action: RemoteAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            RemoteAction::Fetch => self.open_fetch(cx),
            RemoteAction::OpenPush => self.open_push(window, cx),
            RemoteAction::OpenPull => self.open_pull(cx),
            RemoteAction::SubmitPush => self.submit_push(cx),
            RemoteAction::SubmitPull => self.submit_pull(cx),
            RemoteAction::Cancel => self.cancel(cx),
            RemoteAction::Extra(op) => self.start(RemoteRequest::Extra(op), cx),
            RemoteAction::FetchAndReview { selection } => {
                // fetchAndReviewPush (remoteUi.tsx:1510): fetch the
                // rejected target; Done reopens the push view below.
                self.review_selection = Some(selection.clone());
                self.start(RemoteRequest::FetchAndReview { selection }, cx);
            }
            RemoteAction::PullFrom { remote, branch, rebase } => {
                self.start(RemoteRequest::PullFrom { remote, branch, rebase }, cx);
            }
            RemoteAction::ShowConsole => {
                // vcs.showConsole (actions.tsx:1249): the output view
                // without starting anything.
                self.view = RemoteView::Running;
                cx.notify();
            }
            RemoteAction::Back => {
                self.view = RemoteView::Idle;
                cx.notify();
            }
        }
    }

    /// A plain text button row (the Stashes overlay's submit buttons,
    /// stashes.rs:852). The action runs only while no op is live.
    fn button_row(
        &self,
        id: &str,
        label: String,
        enabled: bool,
        cx: &mut Context<Self>,
        action: RemoteAction,
    ) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let label = SharedString::from(label);
        div()
            .id(SharedString::from(id))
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
            .on_click(cx.listener({
                let action = action.clone();
                move |this, _: &ClickEvent, window, cx| {
                    if this.request.is_none() {
                        this.run_action(action.clone(), window, cx);
                    }
                }
            }))
            .child(
                Label::new(label)
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                    .text_color(theme.ink()),
            )
    }

    /// The idle card: Fetch / Push… / Pull… plus the badge line.
    fn idle_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let badge_line = self.badge.summary_line(cx);
        div()
            .id("remote-idle")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(
                Label::new(i18n_catalog(cx, "Git Remote Operations"))
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .when(!badge_line.is_empty(), |s| {
                s.child(
                    Label::new(badge_line)
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                        .text_color(theme.ink_secondary()),
                )
            })
            .child(
                div()
                    .id("remote-idle-actions")
                    .flex()
                    .flex_wrap()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(self.button_row(
                        "remote-action-fetch",
                        i18n_catalog(cx, "Fetch"),
                        true,
                        cx,
                        RemoteAction::Fetch,
                    ))
                    .child(self.button_row(
                        "remote-action-push",
                        i18n_catalog(cx, "Push…"),
                        true,
                        cx,
                        RemoteAction::OpenPush,
                    ))
                    .child(self.button_row(
                        "remote-action-pull",
                        i18n_catalog(cx, "Pull…"),
                        true,
                        cx,
                        RemoteAction::OpenPull,
                    )),
            )
    }

    /// The streaming output view (the run console's shape: capped lines,
    /// the dropped count honest, Cancel while the request is live).
    fn running_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let title = if self.request.is_some() {
            remote_title(self.last_kind.unwrap_or(RemoteKind::Fetch)).0.to_string()
        } else {
            i18n_catalog(cx, "Done")
        };
        let dropped = self.dropped;
        let running = self.request.is_some();
        div()
            .id("remote-output")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(
                Label::new(title)
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .child(
                div()
                    .id("remote-output-lines")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .child(div().flex().flex_col().children(self.output.iter().map(|line| {
                        div().id(SharedString::from(format!("remote-line-{}", line.len()))).child(
                            Label::new(line.clone())
                                .font_family(IslandsTheme::TYPOGRAPHY.font_mono)
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                    }))),
            )
            .when(dropped > 0, |s| {
                s.child(
                    Label::new(format!("{dropped} dropped"))
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                        .text_color(theme.ink_faint()),
                )
            })
            .child(
                div()
                    .id("remote-output-buttons")
                    .flex()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(self.button_row(
                        "remote-cancel",
                        i18n_catalog(cx, "Cancel"),
                        running,
                        cx,
                        RemoteAction::Cancel,
                    ))
                    .child(self.button_row("remote-back", i18n_catalog(cx, "Back"), !running, cx, RemoteAction::Back)),
            )
    }

    /// The push dialog (PushDialog's single-repo core): remote + target
    /// fields, force-with-lease / set-upstream, Push.
    fn push_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let remote_input = self.push_remote_input.clone();
        let target_input = self.push_target_input.clone();
        let (force, setup) = self.push_flags();
        div()
            .id("remote-push-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(dialog_heading(&theme, i18n_catalog(cx, "Push")))
            .child(field_label(&theme, i18n_catalog(cx, "Remote:")))
            .child(Input::new(&remote_input).h(px(28.)).w_full().aria_label(i18n_catalog(cx, "Remote")))
            .child(field_label(&theme, i18n_catalog(cx, "Target branch:")))
            .child(Input::new(&target_input).h(px(28.)).w_full().aria_label(i18n_catalog(cx, "Target branch")))
            .child(
                div()
                    .id("remote-push-options")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one_half))
                    .child(
                        Checkbox::new(SharedString::from("remote-push-force"))
                            .checked(force)
                            .accessibility_label(i18n_catalog(cx, "Force push"))
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.push_force = *on;
                                cx.notify();
                            })),
                    )
                    .child(check_label(&theme, i18n_catalog(cx, "Force push")))
                    .child(
                        Checkbox::new(SharedString::from("remote-push-upstream"))
                            .checked(setup)
                            .accessibility_label(i18n_catalog(cx, "Set upstream"))
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.push_setup_upstream = *on;
                                cx.notify();
                            })),
                    )
                    .child(check_label(&theme, i18n_catalog(cx, "Set upstream"))),
            )
            .child(
                div()
                    .id("remote-push-buttons")
                    .flex()
                    .gap(px(IslandsTheme::SPACING.one))
                    .pt(px(IslandsTheme::SPACING.half))
                    .child(self.button_row(
                        "remote-push-submit",
                        i18n_catalog(cx, "Push"),
                        self.request.is_none(),
                        cx,
                        RemoteAction::SubmitPush,
                    ))
                    .child(self.button_row(
                        "remote-push-back",
                        i18n_catalog(cx, "Cancel"),
                        true,
                        cx,
                        RemoteAction::Back,
                    )),
            )
    }

    /// The pull dialog (PullDialog's rebase core; the branch picker and
    /// the flag matrix stay out until the full dialog is ported).
    fn pull_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let rebase = self.pull_rebase;
        div()
            .id("remote-pull-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(dialog_heading(&theme, i18n_catalog(cx, "Pull")))
            .child(
                div()
                    .id("remote-pull-options")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one_half))
                    .child(
                        Checkbox::new(SharedString::from("remote-pull-rebase"))
                            .checked(rebase)
                            .accessibility_label(i18n_catalog(cx, "Rebase"))
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.pull_rebase = *on;
                                cx.notify();
                            })),
                    )
                    .child(check_label(&theme, i18n_catalog(cx, "Rebase"))),
            )
            .child(
                div()
                    .id("remote-pull-buttons")
                    .flex()
                    .gap(px(IslandsTheme::SPACING.one))
                    .pt(px(IslandsTheme::SPACING.half))
                    .child(self.button_row(
                        "remote-pull-submit",
                        i18n_catalog(cx, "Pull"),
                        self.request.is_none(),
                        cx,
                        RemoteAction::SubmitPull,
                    ))
                    .child(self.button_row(
                        "remote-pull-back",
                        i18n_catalog(cx, "Cancel"),
                        true,
                        cx,
                        RemoteAction::Back,
                    )),
            )
    }
}

pub(super) fn i18n_catalog(cx: &App, key: &str) -> String {
    i18n::text_catalogs(cx).tx(key, &[])
}

pub(super) fn dialog_heading(theme: &IslandsTheme, title: String) -> Label {
    Label::new(title)
        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
        .text_color(theme.ink())
}

pub(super) fn field_label(theme: &IslandsTheme, text: String) -> Label {
    Label::new(text)
        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
        .text_color(theme.ink_secondary())
}

fn check_label(theme: &IslandsTheme, text: String) -> Label {
    field_label(theme, text)
}

/// The capped-output fold shared by the stream drain (the run pane's
/// EventQueue drain, pane.rs:370-398).
fn fold_lines(output: &mut Vec<String>, dropped: &mut usize, lines: &[String]) {
    for line in lines {
        if output.len() >= MAX_OUTPUT_LINES {
            output.remove(0);
            *dropped += 1;
        }
        output.push(line.clone());
    }
}

/// isPushRejected (remoteUi.tsx:1472-1473): the TS regex, verbatim —
/// "(non-fast-forward)" or "(fetch first)", "tip of your current branch
/// is behind", "remote contains work that you do". The recovery rounds
/// stay out; the shell only names the failure.
fn is_push_rejected(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("(non-fast-forward)")
        || lower.contains("(fetch first)")
        || lower.contains("tip of your current branch is behind")
        || lower.contains("remote contains work that you do")
}

impl Render for RemoteOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - PANEL_WIDTH) / 2.0).max(0.0);
        let height = match self.view {
            RemoteView::Idle => 200.0,
            RemoteView::Running => 340.0,
            RemoteView::Push => 360.0,
            RemoteView::Pull => 220.0,
        };
        let body = match self.view {
            RemoteView::Idle => self.idle_view(cx).into_any_element(),
            RemoteView::Running => self.running_view(cx).into_any_element(),
            RemoteView::Push => self.push_view(cx).into_any_element(),
            RemoteView::Pull => self.pull_view(cx).into_any_element(),
        };
        let title = match self.view {
            RemoteView::Idle => i18n_catalog(cx, "Fetch"),
            RemoteView::Running => String::new(),
            RemoteView::Push => i18n_catalog(cx, "Push…"),
            RemoteView::Pull => i18n_catalog(cx, "Pull…"),
        };
        div()
            .id("remote-overlay")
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
                div().id("remote-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("remote-panel")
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
                                .id("remote-header")
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(IslandsTheme::SPACING.one_half))
                                .h(px(ROW_HEIGHT))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(
                                    Label::new(title)
                                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                                        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme.ink()),
                                )
                                .child(
                                    div()
                                        .id("remote-close")
                                        .role(Role::Button)
                                        .tab_index(0)
                                        .aria_label(i18n_catalog(cx, "Cancel"))
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            if this.request.is_some() {
                                                this.cancel(cx);
                                            } else {
                                                cx.emit(RemoteEvent::Closed);
                                            }
                                        }))
                                        .child(
                                            Label::new("×")
                                                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                                                .text_color(theme.ink_secondary()),
                                        ),
                                ),
                        )
                        .child(body),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch_info(ahead: u32, behind: u32, tip: &str) -> ide_vcs::BranchInfo {
        let tracking = ide_vcs::UpstreamTracking { remote: "origin".into(), branch: "main".into() };
        ide_vcs::BranchInfo {
            head: Some("main".into()),
            head_commit: None,
            upstream: Some("origin/main".into()),
            upstream_tracking: Some(tracking.clone()),
            tracked_tip: Some(ide_vcs::TrackedTip { tracking, commit: tip.into() }),
            ahead,
            behind,
            outgoing: None,
            operation: None,
            rebase: None,
        }
    }

    fn tracked_tip(commit: &str) -> ide_vcs::TrackedTip {
        ide_vcs::TrackedTip {
            tracking: ide_vcs::UpstreamTracking { remote: "origin".into(), branch: "main".into() },
            commit: commit.into(),
        }
    }

    fn push_result(
        reference: &str,
        status: ide_core::error::PushRefStatus,
        commits: Option<u32>,
    ) -> ide_core::error::PushRefResult {
        ide_core::error::PushRefResult { reference: reference.into(), status, commits }
    }

    #[test]
    fn streamed_output_folds_in_while_the_op_is_running() {
        // The pure half of the pane.rs:370-398 drain: pushes notify, take
        // empties oldest-first, and the fold keeps the cap honest so
        // mid-op output lands on screen before the op completes.
        let queue = OutputQueue::default();
        queue.push("Enumerating objects".into());
        queue.push("3/3 done".into());
        assert_eq!(queue.take(), ["Enumerating objects", "3/3 done"]);
        assert!(queue.take().is_empty());

        let mut output = vec!["Fetching".to_string()];
        let mut dropped = 0;
        fold_lines(&mut output, &mut dropped, &["Enumerating objects".into(), "3/3 done".into()]);
        assert_eq!(output.last().map(String::as_str), Some("3/3 done"));
        assert_eq!(dropped, 0);

        // The cap: a burst past MAX_OUTPUT_LINES drops from the front.
        let burst: Vec<String> = (0..(MAX_OUTPUT_LINES + 10)).map(|i| format!("line {i}")).collect();
        fold_lines(&mut output, &mut dropped, &burst);
        assert_eq!(output.len(), MAX_OUTPUT_LINES);
        assert_eq!(dropped, 13, "the 3 live lines + 10 overflow");
        assert_eq!(output.last().map(String::as_str), Some("line 209"));
    }

    #[test]
    fn remote_titles_match_the_reference_map() {
        // ops.ts REMOTE_TITLE for the three ops this slice runs.
        assert_eq!(remote_title(RemoteKind::Fetch), ("Fetching", "Fetch"));
        assert_eq!(remote_title(RemoteKind::Pull), ("Updating project", "Update"));
        assert_eq!(remote_title(RemoteKind::Push), ("Pushing", "Push"));
    }

    #[test]
    fn requests_map_to_the_exact_host_ops() {
        use ide_host::ops::vcs::RemoteOp;
        assert!(matches!(RemoteRequest::Fetch.op(), RemoteOp::Fetch { background: false, report: true, .. }));
        assert!(matches!(
            RemoteRequest::Pull { rebase: true }.op(),
            RemoteOp::Pull { rebase: true, expected_branch: None }
        ));
        let op = RemoteRequest::Push {
            selection: ide_vcs::PushSelection {
                branch: Some("main".into()),
                revision: None,
                remote: "origin".into(),
                target: "main".into(),
                special_ref: false,
            },
            force_with_lease: true,
            set_upstream: false,
        }
        .op();
        assert!(matches!(
            &op,
            RemoteOp::PushSelected { selection, force_with_lease: true, tags: None, inspected: None, .. }
                if selection.target == "main"
        ));
    }

    fn init_catalogs(cx: &mut gpui_kit::App) {
        let _ = ide_gpui::platform::i18n::init(
            cx,
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
            None,
            "en",
        );
    }

    #[gpui_kit::test]
    fn push_reports_summarize_one_line_per_changed_ref(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            init_catalogs(cx);
            // describePush (pushReport.ts:26-69): up-to-date refs vanish,
            // fast-forwards carry the commit count, created branches are
            // named, " · " never appears here.
            let report = ide_core::error::PushReport {
                remote: Some("origin".into()),
                refs: vec![
                    push_result("refs/heads/main", ide_core::error::PushRefStatus::FastForward, Some(3)),
                    push_result("refs/heads/dev", ide_core::error::PushRefStatus::Created, None),
                    push_result("refs/heads/gone", ide_core::error::PushRefStatus::UpToDate, None),
                ],
            };
            let lines = push_report_lines(cx, &report);
            assert_eq!(lines.len(), 2, "{lines:?}");
            // The BTreeMap groups in ref-name order (dev before main).
            assert!(lines[0].contains("origin/dev"), "{lines:?}");
            assert!(lines[1].contains("3"), "{lines:?}");
            assert!(lines[1].contains("origin/main"), "{lines:?}");

            // Tags fold into one summary line (pushReport.ts:26-69): one
            // tag is named, several collapse to the count form.
            let tags = push_report_lines(
                cx,
                &ide_core::error::PushReport {
                    remote: Some("origin".into()),
                    refs: vec![push_result("refs/tags/v1", ide_core::error::PushRefStatus::FastForward, None)],
                },
            );
            assert_eq!(tags.len(), 1, "{tags:?}");
            assert!(tags[0].contains("v1"), "{tags:?}");
            assert!(tags[0].contains("origin"), "{tags:?}");

            let tags = push_report_lines(
                cx,
                &ide_core::error::PushReport {
                    remote: Some("origin".into()),
                    refs: vec![
                        push_result("refs/tags/v1", ide_core::error::PushRefStatus::FastForward, None),
                        push_result("refs/tags/v2", ide_core::error::PushRefStatus::FastForward, None),
                    ],
                },
            );
            assert_eq!(tags.len(), 1, "{tags:?}");
            assert!(tags[0].contains("2"), "{tags:?}");

            // A tag deleted on the remote is a ref line, not a tag summary.
            let deleted = push_report_lines(
                cx,
                &ide_core::error::PushReport {
                    remote: Some("origin".into()),
                    refs: vec![push_result("refs/tags/v1", ide_core::error::PushRefStatus::Deleted, None)],
                },
            );
            assert_eq!(deleted.len(), 1, "{deleted:?}");
            assert!(deleted[0].contains("v1"), "{deleted:?}");
            assert!(deleted[0].contains("Deleted"), "{deleted:?}");

            // Multi-URL remotes can disagree for the same ref: the mixed
            // status falls back to the plain pushed line (pushReport.ts:43-45).
            let mixed = push_report_lines(
                cx,
                &ide_core::error::PushReport {
                    remote: Some("origin".into()),
                    refs: vec![
                        push_result("refs/heads/main", ide_core::error::PushRefStatus::FastForward, Some(2)),
                        push_result("refs/heads/main", ide_core::error::PushRefStatus::UpToDate, None),
                        push_result("refs/heads/main", ide_core::error::PushRefStatus::Created, None),
                    ],
                },
            );
            assert_eq!(mixed.len(), 1, "{mixed:?}");
            assert!(mixed[0].contains("origin/main"), "{mixed:?}");
            assert!(!mixed[0].contains("2"), "{mixed:?}");
        });
    }

    #[gpui_kit::test]
    fn an_empty_push_report_is_successful_and_a_noop_is_up_to_date(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            init_catalogs(cx);
            let empty = push_report_lines(cx, &ide_core::error::PushReport { remote: None, refs: vec![] });
            assert_eq!(empty, ["Push successful"]);
            let noop = push_report_lines(
                cx,
                &ide_core::error::PushReport {
                    remote: None,
                    refs: vec![push_result("refs/heads/main", ide_core::error::PushRefStatus::UpToDate, None)],
                },
            );
            assert_eq!(noop, ["Everything is up to date"]);
        });
    }

    #[gpui_kit::test]
    fn the_badge_matches_observations_only_while_the_tip_agrees(_cx: &mut gpui_kit::TestAppContext) {
        let info = branch_info(2, 5, "abc");
        // unfetchedBranch (store.ts:182): the observation applies while
        // the tracked tip is unchanged.
        assert_eq!(SyncBadge::of(&info, Some(&tracked_tip("abc"))), SyncBadge { ahead: 2, behind: 5, unfetched: true });
        // The tip moved on (store.ts:181): the observation stopped applying.
        assert_eq!(
            SyncBadge::of(&info, Some(&tracked_tip("def"))),
            SyncBadge { ahead: 2, behind: 5, unfetched: false }
        );
        // No observation, no marker.
        assert!(!SyncBadge::of(&info, None).unfetched);
        assert!(SyncBadge::default().is_empty());
        assert!(!SyncBadge { ahead: 0, behind: 1, unfetched: false }.is_empty());
    }

    #[gpui_kit::test]
    fn the_badge_line_joins_the_pending_parts(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            init_catalogs(cx);
            let badge = SyncBadge { ahead: 2, behind: 5, unfetched: true };
            let line = badge.summary_line(cx);
            assert!(line.contains("5"), "{line}");
            assert!(line.contains("2"), "{line}");
            assert!(line.contains("fetch"), "{line}");
            assert!(SyncBadge::default().summary_line(cx).is_empty());
        });
    }

    #[test]
    fn rejected_pushes_are_named() {
        // isPushRejected (remoteUi.tsx:1472-1473), the TS regex verbatim.
        assert!(is_push_rejected(" ! [rejected]  main -> main (non-fast-forward)"));
        assert!(is_push_rejected("hint: Updates were rejected because the tip of your current branch is behind"));
        assert!(is_push_rejected("error: failed to push some refs (fetch first)"));
        assert!(is_push_rejected(
            "hint: Updates were rejected because the remote contains work that you do not have locally"
        ));
        // The old drift: neither the bare rejected marker nor the lease
        // phrasing counts.
        assert!(!is_push_rejected(" ! [rejected]  main -> main (stale info)"));
        assert!(!is_push_rejected("fatal: unable to access 'https://example.test/': network"));
    }

    #[test]
    fn fetch_reports_list_remotes_and_prunes() {
        // FetchRemoteResult stays module-private in ide-vcs; the summary
        // reads the shape through its serialize form instead of a struct
        // literal.
        let json = r#"{"remotes":[{"remote":"origin","pruned":[],"error":null},{"remote":"upstream","pruned":["refs/heads/old"],"error":null}]}"#;
        let report: ide_vcs::FetchReport = serde_json::from_str(json).unwrap();
        assert_eq!(fetch_report_lines(&report), ["origin", "upstream: 1 pruned"]);
    }

    /// The fetch → push → check-incoming → pull cycle through the real
    /// host against a file:// bare-clone remote, the ops the overlay
    /// drives (vcs_remote fetch / push / pull, vcs_check_incoming).
    #[test]
    fn fetch_push_incoming_and_pull_through_the_host() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        let bare = base.path().join("remote.git");
        let ok = |args: &[&str], dir: &std::path::Path| {
            std::process::Command::new("git").args(args).current_dir(dir).output().unwrap().status.success()
        };
        assert!(ok(&["clone", "-q", "--bare", root.to_str().unwrap(), bare.to_str().unwrap()], base.path()));
        assert!(ok(&["remote", "add", "origin", bare.to_str().unwrap()], &root));
        // The tracking ref must exist locally before the upstream can be
        // set on it.
        assert!(ok(&["fetch", "-q", "origin"], &root));
        assert!(ok(&["branch", "--set-upstream-to=origin/main", "main"], &root));

        let host_ref = host.host();
        let runtime = host.runtime().clone();
        let main = ide_gpui::platform::window::WindowRegistry::MAIN;
        runtime.block_on(async {
            // A new commit so the push carries one ref.
            std::fs::write(root.join("committed.txt"), "one\npushed\n").unwrap();
            assert!(ok(&["add", "."], &root));
            assert!(ok(&["commit", "-q", "-m", "second"], &root));

            let fetch = ide_host::ops::vcs::vcs_remote(
                host_ref,
                main,
                Some(root.clone()),
                ide_core::RequestId::next(),
                ide_host::ops::vcs::RemoteOp::Fetch { background: false, report: true, skip_remotes: Vec::new() },
                ide_host::ops::Channel::new(|_| {}),
                None,
            )
            .await;
            assert!(fetch.is_ok(), "{:?}", fetch.err());
            let report = fetch.unwrap().unwrap();
            assert!(matches!(report, ide_host::ops::vcs::RemoteOpReport::Fetch(_)), "expected a fetch report");

            // Push the new commit: the report names the ref as a fast-forward.
            let push = ide_host::ops::vcs::vcs_remote(
                host_ref,
                main,
                Some(root.clone()),
                ide_core::RequestId::next(),
                ide_host::ops::vcs::RemoteOp::PushSelected {
                    selection: ide_vcs::PushSelection {
                        branch: Some("main".into()),
                        revision: None,
                        remote: "origin".into(),
                        target: "main".into(),
                        special_ref: false,
                    },
                    force_with_lease: false,
                    set_upstream: false,
                    tags: None,
                    no_verify: false,
                    inspected: None,
                },
                ide_host::ops::Channel::new(|_| {}),
                None,
            )
            .await
            .unwrap()
            .unwrap();
            let push_report = match push {
                ide_host::ops::vcs::RemoteOpReport::Push(r) => r,
                _other => panic!("expected a push report"),
            };
            assert_eq!(push_report.refs.len(), 1, "{:?}", push_report.refs);
            assert!(push_report.refs[0].reference.ends_with("main"));
            assert!(matches!(
                push_report.refs[0].status,
                ide_core::error::PushRefStatus::FastForward | ide_core::error::PushRefStatus::Created
            ));

            // A commit on the remote side only (a worktree copy pushes
            // it to the bare; the bare itself has no work tree):
            // check_incoming sees it.
            let sibling = base.path().join("sibling");
            assert!(ok(&["clone", "-q", bare.to_str().unwrap(), sibling.to_str().unwrap()], base.path()));
            assert!(ok(&["config", "user.email", "test@example.test"], &sibling));
            assert!(ok(&["config", "user.name", "Test"], &sibling));
            assert!(ok(&["commit", "-q", "--allow-empty", "-m", "remote"], &sibling));
            assert!(ok(&["push", "-q", "origin", "main"], &sibling));
            let incoming =
                ide_host::ops::vcs::vcs_check_incoming(host_ref, main, root.clone(), ide_core::RequestId::next())
                    .await
                    .unwrap();
            assert_eq!(incoming.branches.len(), 1, "{incoming:?}");
            assert_eq!(incoming.branches[0].branch, "main");

            // Pull brings it home.
            let pull = ide_host::ops::vcs::vcs_remote(
                host_ref,
                main,
                Some(root.clone()),
                ide_core::RequestId::next(),
                ide_host::ops::vcs::RemoteOp::Pull { rebase: false, expected_branch: None },
                ide_host::ops::Channel::new(|_| {}),
                None,
            )
            .await;
            assert!(pull.is_ok(), "{:?}", pull.err());
            let after =
                ide_host::ops::vcs::vcs_check_incoming(host_ref, main, root.clone(), ide_core::RequestId::next())
                    .await
                    .unwrap();
            assert!(after.branches.is_empty(), "{after:?}");
        });
    }
}
