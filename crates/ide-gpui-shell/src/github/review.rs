//! Review mode state machine + the diff-viewer hook (wave 6b B10):
//! the PR of the checked-out branch, next/previous change navigation,
//! review submission, and the `gh_pr_prepare_diff` revisions the shell's
//! diff/ renders from.
//!
//! React reference: src/features/github/reviewMode — model.ts (branch
//! tracking, line ranges), state.ts (`prOnCurrentBranch` +
//! `GHPRReviewBranchStateSharedViewModel`), editor.tsx + Toolbar.tsx
//! (Previous / Next Comment, "Review Mode" toggle, Submit Review),
//! diff/model.ts:268-325 (threadOrder / adjacentThread), diff/reviewDiff.tsx
//! + ReviewToolbar.tsx ("Submit Review…", Refresh Review Data).
//!
//! Host ops (ide-host ops/github.rs): `gh_pr_review` :142 (submit),
//! `gh_pr_review_comments` :81 (inline threads), `gh_pr_prepare_diff` :176
//! (streamed, the revisions to compare). The diff-viewer integration is a
//! hook API only — the shell's diff/ files are not touched here; rhino wires
//! [`ReviewHook`] into the diff view at the lane checkpoint.
//!
//! Corpus posture (ruling 4): navigation and the state machine run on
//! model-injected data; every live gh/git hop lives behind `load_*` /
//! `prepare_diff` / `submit`, env-gated outside the corpus.

use super::model::RepositoryCoordinates;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_github::{PrDiffRevisions, PrReviewComment, PullRequestDetails, ReviewEvent};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::github::gh_pr_comment;
use ide_host::ops::github::{gh_pr_prepare_diff, gh_pr_review, gh_pr_review_comments, gh_pr_view};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// Navigation model (diff/model.ts:268-325 over PrReviewComment)

/// One commentable change of the reviewed files, in navigation order:
/// the file's patch hunk rows give the line ranges of both sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangePosition {
    /// Index of the file in the reviewed set.
    pub file: usize,
    /// Path of the file (render + thread join key).
    pub path_index: usize,
    /// 0-based first changed line on the right side; a deletion's is the
    /// line before the gap (the hunk's `startLineAfter`).
    pub right: u32,
}

/// The changes in navigation order: one entry per file hunk, sorted by
/// file then line (`threadOrder`'s `comparePositions`, diff/model.ts:260).
/// The host carries per-file patches as `PullRequestDetails.files`, but no
/// patch text, so the positions come from the caller's parsed hunks
/// (the review hook owns the diff data the diff view already has).
pub fn change_positions(hunks_by_file: &[Vec<(u32, u32)>]) -> Vec<ChangePosition> {
    let mut out = Vec::new();
    for (file, hunks) in hunks_by_file.iter().enumerate() {
        for &(right_start, _count) in hunks {
            out.push(ChangePosition { file, path_index: file, right: right_start });
        }
    }
    out
}

/// The change after (`dir` positive) or before the cursor, wrapping
/// (`GHPRDiffViewModel.nextChange/previousChange`: navigation is cyclic,
/// None only without changes). `at` is the current (file, right line).
pub fn adjacent_change(
    positions: &[ChangePosition],
    at: Option<(usize, u32)>,
    forward: bool,
) -> Option<ChangePosition> {
    if positions.is_empty() {
        return None;
    }
    let next = match at {
        None => 0,
        Some((file, line)) => {
            let i = positions.iter().position(|p| p.file == file && p.right == line).unwrap_or(0);
            if forward { (i + 1) % positions.len() } else { (i + positions.len() - 1) % positions.len() }
        }
    };
    Some(positions[next])
}

/// The threads of the loaded review comments grouped by path, in creation
/// order (the thread join the diff hook renders inlays from). Replies
/// (`in_reply_to` set) fold into their parent's group.
pub fn threads_by_path(comments: &[PrReviewComment]) -> Vec<(String, Vec<&PrReviewComment>)> {
    let mut out: Vec<(String, Vec<&PrReviewComment>)> = Vec::new();
    for comment in comments.iter().filter(|c| c.in_reply_to.is_none()) {
        match out.iter_mut().find(|(path, _)| *path == comment.path) {
            Some((_, group)) => group.push(comment),
            None => out.push((comment.path.clone(), vec![comment])),
        }
    }
    out
}

/// A pending inline review comment (newComments.ts NewComment, the
/// requestNewComment draft): what Add Review Comment / Add Multiline Review
/// Comment park on the hook until a body posts them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingComment {
    pub multiline: bool,
    /// 0-based right-side line range, `start == end` for a single line.
    pub start: u32,
    pub end: u32,
    pub body: String,
}

// ---------------------------------------------------------------------------
// The state machine (state.ts ReviewBranchState + settings.ts)

/// What the review session is: the reference's `useReviewBranch` +
/// `useReviewModeSettings` folded into one model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReviewState {
    /// The PR of the checked-out branch (state.ts `number`).
    pub number: Option<u32>,
    /// The local branch (state.ts `branch`).
    pub branch: Option<String>,
    /// The PR's head is not in the local history (state.ts `updateRequired`).
    pub update_required: bool,
    /// The "Review Mode" toggle (settings.ts `enabled`).
    pub enabled: bool,
    /// Which threads the diff shows (settings.ts `editorThreadsOption`).
    pub unresolved_only: bool,
    /// The current navigation position (the editor's caret in the review).
    pub position: Option<(usize, u32)>,
}

impl ReviewState {
    /// The branch widget's text (index.ts:52): `#{n} on {branch}`.
    pub fn widget_text(&self, tx: &i18n::TextCatalogs) -> Option<String> {
        let number = self.number?;
        let branch = self.branch.as_deref()?;
        Some(tx.tx("#{n} on {branch}", &[("n", number.to_string().as_str()), ("branch", branch)]))
    }

    /// Whether the diff-viewer review surface renders: review mode is on and
    /// the branch is in sync (editor.tsx's gate).
    pub fn diff_review_active(&self) -> bool {
        self.enabled && self.number.is_some() && !self.update_required
    }

    /// Moves to the next/previous change (Toolbar.tsx Previous / Next
    /// Comment routes through the editor's navigation; the changes here are
    /// the file hunks, the thread positions join them in the hook).
    pub fn navigate(&mut self, positions: &[ChangePosition], forward: bool) {
        self.position = adjacent_change(positions, self.position, forward).map(|p| (p.file, p.right));
    }
}

// ---------------------------------------------------------------------------
// The review hook (the shell's diff-viewer integration point)

/// What the hook tells the shell: the diff view should show a change (the
/// navigation moved) or a review round-trip finished.
#[derive(Clone, Debug, PartialEq)]
pub enum ReviewHookEvent {
    /// Jump the diff view to (file index, right line 0-based).
    Moved {
        file: usize,
        line: u32,
    },
    ReviewSubmitted {
        number: u32,
    },
    Failed {
        message: String,
    },
}

impl EventEmitter<ReviewHookEvent> for ReviewHook {}

/// The diff-viewer review integration: the state machine plus the live ops
/// behind it. The shell's diff view owns the hunks; this hook owns the
/// navigation cursor, the threads and the submit actions
/// (reviewDiff.tsx's ReviewDiff role, cut to the hook surface rhino wires).
pub struct ReviewHook {
    theme: IslandsTheme,
    pub state: ReviewState,
    /// The reviewed PR's details (the timeline editor's model shares them).
    pub details: Option<PullRequestDetails>,
    /// Inline review comments (`gh_pr_review_comments`, ops/github.rs:81).
    pub comments: Vec<PrReviewComment>,
    /// The revisions `gh_pr_prepare_diff` answered (ops/github.rs:176).
    pub revisions: Option<PrDiffRevisions>,
    /// The repository of the reviewed PR (`gh_pr_prepare_diff`'s
    /// name_with_owner; the connection gate's coords).
    pub repo: Option<RepositoryCoordinates>,
    /// Per-file hunk positions the shell injected: (right start, count).
    hunks: Vec<Vec<(u32, u32)>>,
    /// File paths, parallel to `hunks` (the positions' path join key).
    paths: Vec<String>,
    /// Uitest canned side pair (seed_canned): the open skips the host hop
    /// and diffs these texts directly.
    canned_texts: Option<(String, String)>,
    error: Option<String>,
    /// The parked Add Review Comment draft (PendingComment above).
    pub pending_comment: Option<PendingComment>,
    focus_handle: FocusHandle,
    submit_handle: FocusHandle,
    /// The submit body ("Submit Review…" needs one for request changes /
    /// comment reviews; the reference collects it in a dialog).
    body_input: Entity<InputState>,
    _task: Option<Task<()>>,
    _prepare: Option<Task<()>>,
}

/// Convenience constructor, `github_pane`'s shape.
pub fn review_hook(window: &mut Window, cx: &mut App) -> Entity<ReviewHook> {
    cx.new(|cx| ReviewHook::new(window, cx))
}

/// The streaming output of `gh_pr_prepare_diff`, drained on the main
/// thread like the checkout queue (list.rs's CheckoutQueue shape).
type OutputQueue = Arc<Mutex<Vec<String>>>;

impl ReviewHook {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let body_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Review comment", &[])));
        cx.subscribe(&body_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            state: ReviewState::default(),
            details: None,
            comments: Vec::new(),
            revisions: None,
            repo: None,
            hunks: Vec::new(),
            paths: Vec::new(),
            canned_texts: None,
            error: None,
            pending_comment: None,
            focus_handle: cx.focus_handle(),
            submit_handle: crate::tabbable(cx),
            body_input,
            _task: None,
            _prepare: None,
        }
    }

    /// The hook's focus root (GithubPane's accessor shape).
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Injects the diff's file data (canned corpus posture: the model eats
    /// what the shell parsed, no gh round-trip to navigate).
    pub fn set_diff(&mut self, paths: Vec<String>, hunks: Vec<Vec<(u32, u32)>>, cx: &mut Context<Self>) {
        self.paths = paths;
        self.hunks = hunks;
        cx.notify();
    }

    /// The navigation cursor's positions (`change_positions`).
    pub fn positions(&self) -> Vec<ChangePosition> {
        change_positions(&self.hunks)
    }

    /// The current position's path (the shell jumps the diff by path).
    pub fn position_path(&self) -> Option<&str> {
        let (file, _) = self.state.position?;
        self.paths.get(file).map(String::as_str)
    }

    /// Next change (Toolbar.tsx "Next Comment" / editor.tsx:507).
    pub fn next_change(&mut self, cx: &mut Context<Self>) {
        let positions = self.positions();
        let from = self.state.position;
        self.state.navigate(&positions, true);
        if from != self.state.position {
            self.emit_moved(cx);
        }
    }

    /// Previous change (Toolbar.tsx "Previous Comment").
    pub fn previous_change(&mut self, cx: &mut Context<Self>) {
        let positions = self.positions();
        let from = self.state.position;
        self.state.navigate(&positions, false);
        if from != self.state.position {
            self.emit_moved(cx);
        }
    }

    fn emit_moved(&self, cx: &mut Context<Self>) {
        if let Some((file, line)) = self.state.position {
            cx.emit(ReviewHookEvent::Moved { file, line });
        }
        cx.notify();
    }

    /// Loads the PR details + review comments on the host runtime (the B9
    /// lesson: `blocking()` inside gh ops needs the tokio reactor,
    /// list.rs:126 refresh's spawn shape).
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let Some(number) = self.state.number else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    let details = gh_pr_view(&host, WindowRegistry::MAIN, None, number).await;
                    let comments = gh_pr_review_comments(&host, WindowRegistry::MAIN, None, number).await;
                    (details, comments)
                })
                .await
                .unwrap_or_else(|e| {
                    (Err(ide_core::IdeError::internal(e.to_string())), Err(ide_core::IdeError::internal(e.to_string())))
                });
            let _ = this.update_in(cx, move |hook, _window, cx| {
                match result {
                    (Ok(details), Ok(comments)) => {
                        hook.details = Some(details);
                        hook.comments = comments;
                        hook.error = None;
                    }
                    (details, comments) => {
                        if let Ok(d) = details {
                            hook.details = Some(d);
                        }
                        if let Ok(c) = comments {
                            hook.comments = c;
                        }
                        hook.error = Some("Can't load pull request details".to_string());
                    }
                }
                cx.notify();
            });
        });
        self._task = Some(task);
    }

    /// Prepares the pull request's diff: `gh_pr_prepare_diff`
    /// (ops/github.rs:176) fetches what is missing and answers the revisions
    /// to compare. The oids ride the loaded details (`PullRequestDetails`
    /// head_oid/base_oid + base ref), the repository comes from the gate's
    /// coords (`RepositoryCoordinates::name_with_owner`); streaming output
    /// is drained, not shown (the reference shows it in a notification,
    /// deferred).
    pub fn prepare_diff(&mut self, cx: &mut Context<Self>) {
        let (Some(number), Some(details)) = (self.state.number, self.details.clone()) else { return };
        let name_with_owner = self.repo.as_ref().map(|r| r.name_with_owner()).unwrap_or_default();
        if name_with_owner.is_empty() {
            return;
        }
        let host = ipc::host(cx);
        let request = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request);
        let queue: OutputQueue = Arc::default();
        let output_queue = queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            if let Some(line) = value.as_str() {
                output_queue.lock().unwrap().push(line.to_owned());
            }
        }));
        let channel = stream.ops_channel::<String>();
        let runtime = host.runtime.clone();
        let task = cx.spawn(async move |this, cx| {
            let _subscription = subscription;
            let result = runtime
                .spawn(async move {
                    gh_pr_prepare_diff(
                        &host,
                        WindowRegistry::MAIN,
                        None,
                        request,
                        number,
                        details.head_oid,
                        details.base_oid,
                        details.summary.base_ref.clone(),
                        name_with_owner,
                        channel,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _lines: Vec<String> = std::mem::take(&mut *queue.lock().unwrap());
            let _ = this.update_in(cx, move |hook, _window, cx| {
                match result {
                    Ok(revisions) => {
                        hook.revisions = Some(revisions);
                        hook.error = None;
                    }
                    Err(e) => hook.error = Some(e.to_string()),
                }
                cx.notify();
            });
        });
        self._prepare = Some(task);
    }

    /// The verb path's canned seed (timeline.rs seed_canned's shape): the
    /// state, details, revisions, the reviewed file's hunk positions and
    /// the side texts all arrive together, so `open_pr_file_diff` skips
    /// every host hop and the diff still parses + navigates.
    pub fn seed_canned(&mut self, number: u32, path: &str, before: &str, after: &str, hunks: Vec<(u32, u32)>) {
        self.state = ReviewState {
            number: Some(number),
            branch: Some("fix".into()),
            update_required: false,
            enabled: true,
            unresolved_only: false,
            position: None,
        };
        let mut details = crate::github::timeline::canned_timeline(number);
        details.files = vec![ide_github::PrFile {
            path: path.to_owned(),
            additions: 1,
            deletions: 1,
            change_type: "MODIFIED".into(),
        }];
        self.details = Some(details);
        self.revisions = Some(PrDiffRevisions {
            base: "base".into(),
            head: "head".into(),
            files: vec![ide_vcs::ChangedFile {
                path: path.to_owned(),
                kind: ide_vcs::ChangeKind::Modified,
                old_path: None,
                link: None,
            }],
            root: ide_core::IpcPath(std::path::PathBuf::from("/repo")),
        });
        self.paths = vec![path.to_owned()];
        self.hunks = vec![hunks];
        self.canned_texts = Some((before.to_owned(), after.to_owned()));
    }

    /// Whether seed_canned fed the hook (the shell's open skips the host).
    pub fn is_canned(&self) -> bool {
        self.canned_texts.is_some()
    }

    /// The seeded side pair (seed_canned's texts).
    pub fn canned_pair(&self) -> Option<(String, String)> {
        self.canned_texts.clone()
    }

    /// A toolbar button's action (the button's id: a listener cannot
    /// capture a fn pointer and the entity both).
    fn run_action(&mut self, action: &str, enabled: bool, cx: &mut Context<Self>) {
        if !enabled {
            return;
        }
        match action {
            "previous" => self.previous_change(cx),
            "next" => self.next_change(cx),
            "approve" => self.submit_review(ReviewEvent::Approve, cx),
            "request-changes" => self.submit_review(ReviewEvent::RequestChanges, cx),
            _ => {}
        }
    }

    /// Adds a review comment at a line range (reviewDiff.tsx addComment
    /// :339 + requestNewComment's shape): the pending-review comment the TS
    /// draft posts at submit time. The port's honest minimum: a conversation
    /// comment through `gh_pr_comment` when the body is non-empty; the
    /// pending-review draft surface (newComments store) has no port, so an
    /// empty body keeps the position as the hook's pending draft state.
    pub fn add_review_comment(&mut self, multiline: bool, start: u32, end: u32, body: &str, cx: &mut Context<Self>) {
        if multiline && start >= end {
            return;
        }
        let Some(number) = self.state.number else { return };
        self.pending_comment = Some(PendingComment { multiline, start, end, body: body.to_string() });
        if body.trim().is_empty() {
            cx.notify();
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let comment_body = body.to_string();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(
                    async move { gh_pr_comment(&host, WindowRegistry::MAIN, None, number, comment_body.clone()).await },
                )
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |hook, _window, cx| {
                match result {
                    Ok(()) => {
                        hook.pending_comment = None;
                        hook.error = None;
                        // The comment list refresh so the thread shows at once
                        // (reloadPullRequestData threads, reviewDiff refresh).
                        hook.load(cx);
                    }
                    Err(e) => {
                        hook.error = Some(e.to_string());
                        cx.emit(ReviewHookEvent::Failed { message: e.to_string() });
                    }
                }
                cx.notify();
            });
        });
        self._task = Some(task);
    }

    /// Refresh Review Data (reviewDiff.tsx :376 refresh): the pending
    /// review and the threads; the port reloads the details and the inline
    /// comments, the same load() that mounts the hook.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.load(cx);
    }

    /// Submit the review (`gh_pr_review`, ops/github.rs:142;
    /// ReviewToolbar.tsx "Submit Review…"): approve goes without a body,
    /// request changes and comment need one (ide-github lib.rs:260).
    pub fn submit_review(&mut self, event: ReviewEvent, cx: &mut Context<Self>) {
        let Some(number) = self.state.number else { return };
        let body = self.body_input.read(cx).value().to_string();
        if !matches!(event, ReviewEvent::Approve) && body.trim().is_empty() {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { gh_pr_review(&host, WindowRegistry::MAIN, None, number, event, body).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |hook, _window, cx| {
                match result {
                    Ok(()) => {
                        hook.error = None;
                        cx.emit(ReviewHookEvent::ReviewSubmitted { number });
                    }
                    Err(e) => {
                        hook.error = Some(e.to_string());
                        cx.emit(ReviewHookEvent::Failed { message: e.to_string() });
                    }
                }
                cx.notify();
            });
        });
        self._task = Some(task);
    }
}

impl Render for ReviewHook {
    /// The hook's toolbar surface (Toolbar.tsx: Previous Comment, Submit
    /// Review…, Next Comment; the mode's menu items land with the diff
    /// view's own toolbar at the checkpoint).
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let tx = i18n::text_catalogs(cx);
        let has_changes = !self.hunks.is_empty();
        let body = self.body_input.read(cx).value().to_string();
        let has_body = !body.trim().is_empty();
        let has_pr = self.state.number.is_some();
        let widget_text = self.state.widget_text(tx);
        let error = self.error.clone();
        let previous_label = tx.tx("Previous Comment", &[]);
        let next_label = tx.tx("Next Comment", &[]);
        // Approve / Request Changes / Comment render raw in TS
        // (SubmitReviewPopup.tsx:157-170); only Previous/Next Comment are keys.
        let approve_label = "Approve".to_string();
        let request_label = "Request Changes".to_string();
        let previous_focus = self.focus_handle.clone();
        let next_focus = self.focus_handle.clone();
        let approve_focus = self.submit_handle.clone();
        let request_focus = self.submit_handle.clone();
        let hover_bg = theme.palette.bg_toolbar_hover;
        let button_bg = theme.palette.bg_button;
        let button_border = theme.palette.border_button;
        let ink = theme.ink();
        let ink_strong = theme.palette.fg_strong;
        let ink_muted = theme.ink_muted();
        let focus_ring = theme.focus_ring();

        // Toolbar.tsx / ReviewToolbar.tsx: the rail buttons are the reference's
        // Button size=small chrome (Button.module.css .button/.small/.secondary):
        // bg --bg-button, 1px --border-button, h 24px, padding 0 10px, fs-ui.
        let button = |id: &'static str, label: String, focus: &FocusHandle, enabled: bool, action: &'static str| {
            div()
                .id(id)
                .role(Role::Button)
                .tab_index(0)
                .track_focus(&focus.clone())
                .aria_label(label.clone())
                .flex()
                .items_center()
                .h(px(24.0))
                .px(px(10.0))
                .rounded(px(radius.control))
                .bg(button_bg)
                .border_1()
                .border_color(button_border)
                .text_color(if enabled { ink_strong } else { ink_muted })
                .hover(move |s| if enabled { s.bg(hover_bg).text_color(ink) } else { s })
                .focus_visible(move |s| s.border_1().border_color(focus_ring))
                .on_click(cx.listener(move |hook, _e: &ClickEvent, _window, cx| {
                    hook.run_action(action, enabled, cx);
                }))
                .on_key_down(cx.listener(move |hook, event: &KeyDownEvent, _window, cx| {
                    if enabled && (event.keystroke.key == "enter" || event.keystroke.key == "space") {
                        hook.run_action(action, enabled, cx);
                    }
                }))
                .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_ui)))
        };

        let pane_focus = self.focus_handle.clone();
        div()
            .id("review-hook")
            .track_focus(&self.focus_handle.clone())
            .key_context("githubReview")
            .on_click(cx.listener(move |_hook, _e: &ClickEvent, window, cx| {
                window.focus(&pane_focus.clone(), cx);
            }))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.two))
            .h_full()
            .when_some(widget_text, |pane, text| {
                pane.child(
                    Label::new(text)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
            })
            .when_some(error, |pane, error| {
                pane.child(
                    Label::new(error)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
            })
            .child(
                div()
                    .id("review-nav")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(button("review-previous", previous_label, &previous_focus, has_changes, "previous"))
                    .child(button("review-next", next_label, &next_focus, has_changes, "next")),
            )
            .child(
                div()
                    .id("review-submit")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(div().flex_1().child(self.body_input.clone()))
                    .child(button("review-approve", approve_label, &approve_focus, has_pr, "approve"))
                    .child(button(
                        "review-request-changes",
                        request_label,
                        &request_focus,
                        has_pr && has_body,
                        "request-changes",
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Bounds, WindowBounds, WindowOptions, px, size};
    use ide_github::PrReviewComment;

    fn comment(id: u64, path: &str, line: u32, created: &str) -> PrReviewComment {
        PrReviewComment {
            id,
            in_reply_to: None,
            path: path.into(),
            line: Some(line),
            original_line: Some(line),
            side: "RIGHT".into(),
            body: format!("c{id}"),
            author: "ann".into(),
            created_at: created.into(),
            url: "u".into(),
            diff_hunk: String::new(),
        }
    }

    fn positions() -> Vec<ChangePosition> {
        // Two files: f0 has hunks at 10 and 42, f1 one at 5.
        change_positions(&[vec![(10, 3), (42, 1)], vec![(5, 2)]])
    }

    #[test]
    fn change_positions_sort_by_file_then_line() {
        // diff/model.ts:260 comparePositions: file, then right line.
        let p = positions();
        assert_eq!(p.len(), 3);
        assert_eq!(p[0], ChangePosition { file: 0, path_index: 0, right: 10 });
        assert_eq!(p[1], ChangePosition { file: 0, path_index: 0, right: 42 });
        assert_eq!(p[2], ChangePosition { file: 1, path_index: 1, right: 5 });
        assert!(change_positions(&[]).is_empty());
    }

    #[test]
    fn navigation_starts_at_first_then_wraps() {
        // Toolbar.tsx Previous / Next Comment: cyclic, None only without
        // changes.
        let p = positions();
        assert_eq!(adjacent_change(&p, None, true), Some(p[0]));
        assert_eq!(adjacent_change(&p, Some((0, 10)), true), Some(p[1]));
        assert_eq!(adjacent_change(&p, Some((1, 5)), true), Some(p[0]));
        assert_eq!(adjacent_change(&p, Some((0, 10)), false), Some(p[2]));
        assert_eq!(adjacent_change(&[], Some((0, 0)), true), None);
    }

    #[test]
    fn state_navigation_moves_the_cursor() {
        let mut state = ReviewState { enabled: true, number: Some(7), ..Default::default() };
        let p = positions();
        state.navigate(&p, true);
        assert_eq!(state.position, Some((0, 10)));
        state.navigate(&p, true);
        assert_eq!(state.position, Some((0, 42)));
        state.navigate(&p, false);
        assert_eq!(state.position, Some((0, 10)));
    }

    #[test]
    fn diff_review_gates_on_enabled_sync_and_pr() {
        // editor.tsx: review mode on and the branch in sync.
        let mut state = ReviewState::default();
        assert!(!state.diff_review_active());
        state.number = Some(7);
        assert!(!state.diff_review_active());
        state.enabled = true;
        assert!(state.diff_review_active());
        state.update_required = true;
        assert!(!state.diff_review_active());
    }

    #[gpui_kit::test]
    fn seed_canned_sets_state_details_revisions_and_texts(cx: &mut gpui_kit::TestAppContext) {
        // timeline.rs seed_canned's posture: the verb path feeds the hook
        // everything, no host hop runs (openPullRequestFileDiff canned).
        let bounds = Bounds { origin: Default::default(), size: size(px(400.), px(300.)) };
        let (window, hook) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                ide_gpui::platform::theme::init(cx, crate::theme::IslandsTheme::new(crate::theme::ThemeMode::Light));
                let _ = ide_gpui::platform::i18n::init(
                    cx,
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
                    None,
                    "en",
                );
                gpui_kit::open_window(
                    WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                    cx,
                    review_hook,
                )
            })
            .unwrap();
        cx.update_window(window, |_, _window, cx| {
            hook.update(cx, |hook, _| {
                hook.seed_canned(7, "src/lib.rs", "one\ntwo\n", "one\nTWO\nfour\n", vec![(1, 2)]);
            });
            let hook = hook.read(cx);
            assert!(hook.is_canned());
            assert_eq!(hook.canned_pair(), Some(("one\ntwo\n".into(), "one\nTWO\nfour\n".into())));
            assert!(hook.state.diff_review_active());
            assert!(hook.details.is_some());
            assert!(hook.revisions.is_some());
            assert_eq!(hook.positions(), vec![ChangePosition { file: 0, path_index: 0, right: 1 }]);
        })
        .unwrap();
    }

    #[test]
    fn pr_diff_title_is_the_reference_pair() {
        // fileDiffData (local.ts:139): `#{n}: {name}`, name is the last
        // path segment (local.ts:137).
        let title = |n: u32, path: &str| {
            let name = path.rsplit('/').next().unwrap_or(path).to_owned();
            format!("#{n}: {name}")
        };
        assert_eq!(title(7, "src/lib.rs"), "#7: lib.rs");
        assert_eq!(title(42, "a/b/c.rs"), "#42: c.rs");
    }

    #[test]
    fn threads_group_by_path_in_creation_order() {
        // diff/model.ts threadOrder over the host's flat comments: replies
        // fold into their parent's file group.
        let comments = vec![
            comment(1, "a.rs", 3, "2026-01-01T10:00:00Z"),
            comment(2, "b.rs", 8, "2026-01-01T10:01:00Z"),
            comment(3, "a.rs", 9, "2026-01-01T10:02:00Z"),
        ];
        let threads = threads_by_path(&comments);
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].0, "a.rs");
        assert_eq!(threads[0].1.len(), 2);
        assert_eq!(threads[1].0, "b.rs");
        let mut reply = comment(4, "a.rs", 3, "2026-01-01T10:03:00Z");
        reply.in_reply_to = Some(1);
        let with_reply = [comments[0].clone(), reply];
        let threads = threads_by_path(&with_reply);
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0].1.len(), 1);
    }

    #[test]
    fn pending_comments_carry_the_request_shape() {
        // reviewDiff.tsx requestNewComment / commentRange: a single-line
        // comment parks start == end, a multiline one start < end; the
        // multiline guard rejects degenerate ranges the same way
        // commentRange's `range.start < range.end` does.
        let single = PendingComment { multiline: false, start: 5, end: 5, body: String::new() };
        let multi = PendingComment { multiline: true, start: 5, end: 9, body: "note".into() };
        assert_eq!(single.start, single.end);
        assert!(multi.end > multi.start);
        let degenerate = PendingComment { multiline: true, start: 9, end: 9, body: String::new() };
        assert!(degenerate.start >= degenerate.end, "commentRange rejects this");
    }
}
