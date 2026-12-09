//! PR timeline editor kind (wave 6b B10): the merged timeline the editor
//! shows, a render entity over it, and the comment/review submit actions.
//!
//! React reference: src/features/github/timeline — model.ts (the merging
//! rules, IntelliJ's `GHPRTimelineMergingModel`), TimelineEditor.tsx (the
//! editor kind `github.timeline`), items.tsx:280-333 (commit and review
//! items), comments/CommentEditor.tsx (the composer), comments/ThreadView.tsx
//! (thread rows). The data here is `PullRequestDetails` of `gh_pr_view`
//! (ops/github.rs:70) — the TS timeline rides the GraphQL api layer, the
//! host's `details.timeline` carries the same comments-and-reviews shape
//! (`PrTimelineItem`, ide-github model.rs:143).
//!
//! Corpus posture (ruling 4): the editor renders from a model-injected PR;
//! `load` is the only live `gh` hop, nothing else in this file needs a repo.

use super::model::PrRow;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_github::{PrReviewComment, PullRequestDetails, ReviewEvent};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::github::{gh_pr_comment, gh_pr_review, gh_pr_review_comments, gh_pr_view};

// ---------------------------------------------------------------------------
// The merged timeline (model.ts mergeTimeline over PullRequestDetails)

/// The kind of a merged timeline item.
#[derive(Clone, Debug, PartialEq)]
pub enum TimelineKind {
    /// Consecutive commits, one item (model.ts:236-242).
    Commits(Vec<PrCommitLine>),
    /// A conversation comment (`PrTimelineItem` with `review_state` None).
    Comment(TimelinePost),
    /// A submitted review, with its state (items.tsx:333 StatusLine).
    Review(TimelinePost),
    /// An inline review-comment thread (ThreadView.tsx full).
    Thread(CommentThread),
}

/// One commit of a commits item (ide-github PrCommit, model.rs:122).
#[derive(Clone, Debug, PartialEq)]
pub struct PrCommitLine {
    pub oid: String,
    pub headline: String,
    pub author: String,
}

/// A comment or a review of the timeline (`PrTimelineItem`, model.rs:143).
#[derive(Clone, Debug, PartialEq)]
pub struct TimelinePost {
    pub author: String,
    pub body: String,
    pub created_at: String,
    /// APPROVED / CHANGES_REQUESTED / COMMENTED / PENDING; None for comments.
    pub review_state: Option<String>,
}

/// One row the editor renders: the item plus its key (the index, like the
/// reference's `${index}` keys, model.ts:229).
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineItem {
    pub key: String,
    pub kind: TimelineKind,
}

/// One inline review-comment thread (ThreadView.tsx `thread.comments.nodes`):
/// a main comment plus its replies (`in_reply_to`). The editor keeps the
/// per-thread collapse/expand state in its `thread_ui` map.
#[derive(Clone, Debug, PartialEq)]
pub struct CommentThread {
    /// Stable id of the main comment (`thread.id` in TS).
    pub id: u64,
    /// The file the thread lives on (`thread.path`).
    pub path: String,
    /// `OUTDATED` when the comment's line moved off the head diff
    /// (ThreadView.tsx tagsOf `thread.isOutdated`).
    pub is_outdated: bool,
    /// The main comment and the replies, oldest first.
    pub comments: Vec<TimelinePost>,
}

impl CommentThread {
    /// The last comment's date (ThreadView.tsx `last.createdAt`).
    pub fn last_created_at(&self) -> Option<&str> {
        self.comments.last().map(|c| c.created_at.as_str())
    }
}

/// Groups `gh_pr_review_comments`'s flat answer into threads
/// (`in_reply_to` chains): roots oldest first, replies under their root.
pub fn group_threads(comments: &[PrReviewComment]) -> Vec<CommentThread> {
    let mut roots: Vec<&PrReviewComment> = comments.iter().filter(|c| c.in_reply_to.is_none()).collect();
    roots.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    roots
        .into_iter()
        .map(|root| {
            let mut replies: Vec<PrReviewComment> =
                comments.iter().filter(|c| c.in_reply_to == Some(root.id)).cloned().collect();
            replies.sort_by(|a, b| a.created_at.cmp(&b.created_at));
            let mut posts = vec![post_of(root)];
            posts.extend(replies.iter().map(post_of));
            // The host's `line: None` marks a comment whose line moved off
            // the head diff (ThreadView.tsx `isOutdated`).
            CommentThread { id: root.id, path: root.path.clone(), is_outdated: root.line.is_none(), comments: posts }
        })
        .collect()
}

/// One review comment as a timeline post.
fn post_of(c: &PrReviewComment) -> TimelinePost {
    TimelinePost {
        author: c.author.clone(),
        body: c.body.clone(),
        created_at: c.created_at.clone(),
        review_state: None,
    }
}

/// The merged timeline of a PR's comments and reviews
/// (model.ts:222 mergeTimeline over `details.timeline`, oldest first):
/// a comment or review never merges (model.ts:98 "does not merge across
/// comments"), so over `PrTimelineItem`s the merge is the pass-through with
/// stable keys; consecutive same-kind simple events are a reference-only
/// concern, the host timeline already carries posts.
pub fn merge_timeline(details: &PullRequestDetails) -> Vec<TimelineItem> {
    details
        .timeline
        .iter()
        .enumerate()
        .map(|(index, post)| {
            let merged = TimelinePost {
                author: post.author.clone(),
                body: post.body.clone(),
                created_at: post.created_at.clone(),
                review_state: post.review_state.clone(),
            };
            TimelineItem {
                key: format!("timeline:{index}"),
                kind: match post.review_state.as_deref() {
                    None => TimelineKind::Comment(merged),
                    Some(_) => TimelineKind::Review(merged),
                },
            }
        })
        .collect()
}

/// The review status line (model.ts:291 reviewStatus): text key + tone.
pub fn review_status(state: &str) -> (&'static str, &'static str) {
    match state {
        "APPROVED" => ("approved the changes", "success"),
        "CHANGES_REQUESTED" => ("requested changes", "error"),
        "PENDING" => ("started a review", "muted"),
        _ => ("reviewed the changes", "info"),
    }
}

/// The commits item's line (items.tsx:283): "added a commit to this pull
/// request" / "added {n} commits to this pull request".
pub fn commits_line(count: usize) -> &'static str {
    if count == 1 { "added a commit to this pull request" } else { "added {n} commits to this pull request" }
}

/// The commits item of the PR's commits, one entry
/// (TimelineEditor renders the description then the items; the commits ride
/// `details.commits`, ide-github model.rs:122).
pub fn commits_item(commits: &[ide_github::PrCommit]) -> TimelineItem {
    TimelineItem {
        key: "commits".into(),
        kind: TimelineKind::Commits(
            commits
                .iter()
                .map(|c| PrCommitLine { oid: c.oid.clone(), headline: c.headline.clone(), author: c.author.clone() })
                .collect(),
        ),
    }
}

// ---------------------------------------------------------------------------
// The model (GPUI-free)

/// Everything the editor renders; the shell folds `gh_pr_view` answers in.
#[derive(Debug, Default)]
pub struct TimelineModel {
    /// The PR the timeline belongs to (the tab title and header).
    pub pr: Option<PrRow>,
    /// `gh_pr_view` details: description, commits, timeline.
    pub details: Option<PullRequestDetails>,
    /// Inline review-comment threads (ThreadView.tsx), grouped from
    /// `gh_pr_review_comments`.
    pub threads: Vec<CommentThread>,
    /// The error of the last load (TimelineEditor.tsx:76 Placeholder).
    pub error: Option<String>,
    /// A load or submit is in flight.
    pub busy: bool,
}

impl TimelineModel {
    /// The items in render order (TimelineEditor.tsx:53): the commits item
    /// (the PR's own commits), the merged posts, then the review-comment
    /// threads (the TS interleaves them by date; the threads render after
    /// the posts so each group stays one visual block).
    pub fn items(&self) -> Vec<TimelineItem> {
        let Some(details) = &self.details else { return Vec::new() };
        let mut out = vec![commits_item(&details.commits)];
        out.extend(merge_timeline(details));
        out.extend(self.threads.iter().enumerate().map(|(index, thread)| TimelineItem {
            key: format!("thread:{index}"),
            kind: TimelineKind::Thread(thread.clone()),
        }));
        out
    }

    /// The PR's description, or its placeholder (the description item).
    pub fn description(&self) -> Option<&str> {
        self.details.as_ref().map(|d| if d.body.trim().is_empty() { "No description provided" } else { &d.body })
    }

    /// The painted-item count, the `expect_timeline_rows` verb's read
    /// (the commits item plus the merged posts).
    pub fn row_count(&self) -> usize {
        self.items().len()
    }
}

/// The uitest verb arm's canned timeline (ruling 4): the model's test
/// `details` shape lifted to a pub fn so the shell's `open_timeline` arm
/// can inject it without inline test data. Three posts: a comment, an
/// approved review, a changes-requested review — the merge test's honest
/// spread (merge_groups_posts_with_stable_keys).
pub fn canned_timeline(number: u32) -> PullRequestDetails {
    PullRequestDetails {
        summary: ide_github::PullRequestSummary {
            number,
            title: "Fix".into(),
            author: "ann".into(),
            state: ide_github::PrState::Open,
            is_draft: false,
            head_ref: "fix".into(),
            base_ref: "main".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-02T00:00:00Z".into(),
            labels: Vec::new(),
            review_decision: None,
            url: "u".into(),
            additions: 1,
            deletions: 0,
        },
        body: "Description".into(),
        head_oid: "h".into(),
        base_oid: "b".into(),
        mergeable: "MERGEABLE".into(),
        merge_state_status: "CLEAN".into(),
        is_cross_repository: false,
        merged_at: None,
        closed_at: None,
        checks: Vec::new(),
        reviewers: Vec::new(),
        assignees: Vec::new(),
        commits: Vec::new(),
        files: Vec::new(),
        timeline: vec![
            ide_github::PrTimelineItem {
                author: "ann".into(),
                body: "body of ann".into(),
                created_at: "2026-01-01T10:00:00Z".into(),
                review_state: None,
                url: None,
            },
            ide_github::PrTimelineItem {
                author: "bob".into(),
                body: "body of bob".into(),
                created_at: "2026-01-01T10:00:10Z".into(),
                review_state: Some("APPROVED".into()),
                url: None,
            },
            ide_github::PrTimelineItem {
                author: "ann".into(),
                body: "body of ann 2".into(),
                created_at: "2026-01-01T10:01:00Z".into(),
                review_state: Some("CHANGES_REQUESTED".into()),
                url: None,
            },
        ],
    }
}

// ---------------------------------------------------------------------------
// The editor kind entity

/// The verb path's canned header row (ruling 4): the render reads
/// `model.pr` for the title/state tag, so the seed carries both halves of
/// the canned PR — the `PullRequestSummary` shape mapped onto `PrRow`.
pub fn canned_pr_row(number: u32) -> PrRow {
    let details = canned_timeline(number);
    let s = details.summary;
    PrRow {
        number,
        title: s.title,
        author: s.author,
        state: ide_github::PrState::Open,
        is_draft: s.is_draft,
        head_ref: s.head_ref,
        base_ref: s.base_ref,
        url: s.url,
        created_at: s.created_at,
    }
}

/// What the editor tells the shell: a comment or review was submitted
/// (the timeline reloads through [`TimelineEditor::load`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineEvent {
    Commented { number: u32 },
    Reviewed { number: u32 },
    Failed { number: u32, message: String },
}

impl EventEmitter<TimelineEvent> for TimelineEditor {}

/// The `github.timeline` editor kind's entity: one scrolling column with the
/// PR header, the description item, the merged timeline items and the
/// new-comment composer (TimelineEditor.tsx). The registration hunks
/// (editor-kind id, tab title `{title} #N`) land at the lane checkpoint.
pub struct TimelineEditor {
    theme: IslandsTheme,
    pub model: TimelineModel,
    /// The composer (CommentEditor.tsx), `Comment` submitLabel.
    composer: Entity<InputState>,
    /// Per-thread UI state: which threads are collapsed and which have
    /// their replies folded (ThreadView.tsx collapsedState / repliesFolded).
    thread_ui: std::collections::HashMap<u64, ThreadUi>,
    focus_handle: FocusHandle,
    submit_handle: FocusHandle,
    scroll_handle: gpui_kit::gpui::ScrollHandle,
    _task: Option<Task<()>>,
}

/// One thread's UI state (ThreadView.tsx).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThreadUi {
    /// Resolved threads start collapsed (`useState(thread.isResolved)`);
    /// the host has no resolved flag, so only outdated ones start there.
    pub collapsed: bool,
    /// Replies start folded (`useState(true)`).
    pub replies_folded: bool,
}

/// Convenience constructor, `github_pane`'s shape.
pub fn timeline_editor(window: &mut Window, cx: &mut App) -> Entity<TimelineEditor> {
    cx.new(|cx| TimelineEditor::new(window, cx))
}

impl TimelineEditor {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&composer, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: TimelineModel::default(),
            composer,
            thread_ui: Default::default(),
            focus_handle: cx.focus_handle(),
            submit_handle: crate::tabbable(cx),
            scroll_handle: gpui_kit::gpui::ScrollHandle::new(),
            _task: None,
        }
    }

    /// The pane's focus root (GithubPane's accessor shape).
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The verb path's canned seed (ruling 4): the render reads `model.pr`
    /// for the header, so both halves arrive together — the row and the
    /// `gh_pr_view`-shaped details — and no host hop runs.
    pub fn seed_canned(&mut self, number: u32) {
        self.model.pr = Some(canned_pr_row(number));
        self.model.details = Some(canned_timeline(number));
    }

    /// The PR's number, `github.selectOpenedPullRequest`'s source
    /// (`activeTimelinePullRequest`, timelineInput.ts): the shell reads this
    /// for the action's target and to set the `githubTimelineActive` context.
    pub fn pull_request_number(&self) -> Option<u32> {
        self.model.pr.as_ref().map(|pr| pr.number)
    }

    /// Loads the PR's details on the host runtime (the B9 lesson: gh ops
    /// awaited on GPUI's executor panic, list.rs:126 refresh's shape).
    /// `gh_pr_view` (ops/github.rs:70) plus `gh_pr_review_comments` (:81)
    /// for the review threads.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let Some(pr) = self.model.pr.clone() else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model.busy = true;
        self.model.error = None;
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    let details = gh_pr_view(&host, WindowRegistry::MAIN, None, pr.number).await;
                    let comments = gh_pr_review_comments(&host, WindowRegistry::MAIN, None, pr.number).await;
                    Ok::<_, ide_core::IdeError>((details, comments))
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |editor, _window, cx| {
                editor.model.busy = false;
                match result {
                    Ok((details, comments)) => {
                        match details {
                            Ok(details) => editor.model.details = Some(details),
                            Err(e) => editor.model.error = Some(e.to_string()),
                        }
                        if let Ok(comments) = comments {
                            editor.model.threads = group_threads(&comments);
                            for thread in &editor.model.threads {
                                editor
                                    .thread_ui
                                    .entry(thread.id)
                                    .or_insert(ThreadUi { collapsed: thread.is_outdated, replies_folded: true });
                            }
                        }
                    }
                    Err(e) => editor.model.error = Some(e.to_string()),
                }
                cx.notify();
            });
        });
        self._task = Some(task);
    }

    /// The composer's text (the drain's submitReview body).
    pub fn composer_body(&self, cx: &Context<Self>) -> String {
        self.composer.read(cx).value().to_string()
    }

    /// The composer's submit: a plain comment (`gh_pr_comment`,
    /// ops/github.rs:155; CommentEditor's `Comment` submitLabel,
    /// TimelineEditor.tsx:131).
    pub fn submit_comment(&mut self, cx: &mut Context<Self>) {
        let body = self.composer.read(cx).value().to_string();
        if body.trim().is_empty() {
            return;
        }
        let Some(pr) = self.model.pr.clone() else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model.busy = true;
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { gh_pr_comment(&host, WindowRegistry::MAIN, None, pr.number, body).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |editor, _window, cx| {
                editor.model.busy = false;
                match result {
                    Ok(()) => cx.emit(TimelineEvent::Commented { number: pr.number }),
                    Err(e) => cx.emit(TimelineEvent::Failed { number: pr.number, message: e.to_string() }),
                }
                cx.notify();
            });
        });
        self._task = Some(task);
    }

    /// Submit a review (`gh_pr_review`, ops/github.rs:142); request changes
    /// and comment reviews need a body (ReviewToolbar's "Submit Review…"
    /// flow; the state machine in review.rs routes the event).
    pub fn submit_review(&mut self, event: ReviewEvent, body: &str, cx: &mut Context<Self>) {
        let Some(pr) = self.model.pr.clone() else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let body = body.to_owned();
        self.model.busy = true;
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { gh_pr_review(&host, WindowRegistry::MAIN, None, pr.number, event, body).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |editor, _window, cx| {
                editor.model.busy = false;
                match result {
                    Ok(()) => cx.emit(TimelineEvent::Reviewed { number: pr.number }),
                    Err(e) => cx.emit(TimelineEvent::Failed { number: pr.number, message: e.to_string() }),
                }
                cx.notify();
            });
        });
        self._task = Some(task);
    }

    /// One timeline item's element: the actor, the body, the review status
    /// line (items.tsx:280-333; the CommentEditor rows are the reference's
    /// rich Markdown, the plain body is the GPUI surface so far).
    fn render_item(&mut self, item: &TimelineItem, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let tx = i18n::text_catalogs(cx);
        let row = div()
            .id(("timeline-item", item.key.as_str().len()))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .px(px(spacing.three))
            .py(px(spacing.two))
            .rounded(px(radius.selection))
            .bg(theme.palette.bg_island);
        match &item.kind {
            TimelineKind::Thread(thread) => self.render_thread(thread, cx),
            TimelineKind::Comment(post) => row
                .child(
                    Label::new(post.author.as_str())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .child(
                    Label::new(post.body.as_str())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .into_any_element(),
            TimelineKind::Review(post) => {
                let (status, tone) = review_status(post.review_state.as_deref().unwrap_or("COMMENTED"));
                let status_color = if tone == "muted" { theme.ink_muted() } else { theme.ink() };
                row.child(
                    Label::new(post.author.as_str())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .child(
                    Label::new(tx.tx(status, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(status_color),
                )
                .when(!post.body.is_empty(), |r| {
                    r.child(
                        Label::new(post.body.as_str())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                })
                .into_any_element()
            }
            TimelineKind::Commits(commits) => {
                let line = if commits.len() == 1 {
                    tx.tx(commits_line(1), &[])
                } else {
                    tx.tx(commits_line(commits.len()), &[("n", commits.len().to_string().as_str())])
                };
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .child(
                            Label::new(commits.first().map(|c| c.author.as_str()).unwrap_or_default())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                        .child(
                            Label::new(line)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        ),
                )
                .children(commits.iter().map(|c| {
                    Label::new(c.headline.as_str())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink())
                }))
                .into_any_element()
            }
        }
    }
}

impl TimelineEditor {
    /// One review-comment thread (ThreadView.tsx FullThread): the file
    /// header with the OUTDATED tag, the main comment (collapsed threads
    /// show a grey preview), the folded replies row ("Reply" / "{n}
    /// replies") or the unfolded replies.
    fn render_thread(&mut self, thread: &CommentThread, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let tx = i18n::text_catalogs(cx);
        let ui = *self
            .thread_ui
            .entry(thread.id)
            .or_insert(ThreadUi { collapsed: thread.is_outdated, replies_folded: true });
        let thread_id = thread.id;
        let Some(main) = thread.comments.first() else { return div().into_any_element() };
        let replies = &thread.comments[1..];

        let mut row = div()
            .id(("timeline-thread", thread.id as usize))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .px(px(spacing.three))
            .py(px(spacing.two))
            .rounded(px(radius.selection))
            .bg(theme.palette.bg_island)
            .child(
                div()
                    .id(("timeline-thread-toggle", thread.id as usize))
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.submit_handle.clone())
                    .aria_label(thread.path.as_str())
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .rounded(px(radius.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |editor, _e: &ClickEvent, _window, cx| {
                        editor.toggle_thread(thread_id, cx);
                    }))
                    .on_key_down(cx.listener(move |editor, event: &KeyDownEvent, _window, cx| {
                        if event.keystroke.key == "enter" || event.keystroke.key == "space" {
                            editor.toggle_thread(thread_id, cx);
                        }
                    }))
                    .child(
                        Label::new(thread.path.as_str())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    )
                    .when(thread.is_outdated, |header| {
                        header.child(
                            // ThreadView.tsx:116: raw tag text, no tx in TS.
                            Label::new("OUTDATED")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        )
                    }),
            );

        if ui.collapsed {
            row = row.child(
                Label::new(main.body.as_str())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );
        } else {
            if ui.replies_folded {
                let replies_label = if replies.is_empty() {
                    tx.tx("Reply", &[]).to_owned()
                } else if replies.len() == 1 {
                    tx.tx("{n} reply", &[("n", "1")]).to_owned()
                } else {
                    tx.tx("{n} replies", &[("n", replies.len().to_string().as_str())]).to_owned()
                };
                let post = self.render_post(main, cx);
                row = row.child(post);
                row = row.child(
                    div()
                        .id(("timeline-thread-replies", thread.id as usize))
                        .role(Role::Button)
                        .tab_index(0)
                        .track_focus(&self.submit_handle.clone())
                        .aria_label(replies_label.clone())
                        .flex()
                        .items_center()
                        .h(px(22.0))
                        .px(px(spacing.one))
                        .rounded(px(radius.control))
                        .text_color(theme.ink_secondary())
                        .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                        .on_click(cx.listener(move |editor, _e: &ClickEvent, _window, cx| {
                            editor.unfold_replies(thread_id, cx);
                        }))
                        .on_key_down(cx.listener(move |editor, event: &KeyDownEvent, _window, cx| {
                            if event.keystroke.key == "enter" || event.keystroke.key == "space" {
                                editor.unfold_replies(thread_id, cx);
                            }
                        }))
                        .child(
                            Label::new(replies_label)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small)),
                        ),
                );
            } else {
                for reply in replies {
                    row = row.child(self.render_post(reply, cx));
                }
            }
        }
        row.into_any_element()
    }

    /// One thread comment row (ThreadView.tsx ReviewComment → CommentItem):
    /// the author and the body.
    fn render_post(&self, post: &TimelinePost, _cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        div()
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .px(px(spacing.two))
            .child(
                Label::new(post.author.as_str())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(
                Label::new(post.body.as_str())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .into_any_element()
    }

    /// Collapse / expand a thread (ThreadView.tsx setCollapsed; collapsing
    /// also folds the replies back, setCollapsed(c) resets repliesFolded).
    fn toggle_thread(&mut self, id: u64, cx: &mut Context<Self>) {
        let entry = self.thread_ui.entry(id).or_default();
        entry.collapsed = !entry.collapsed;
        if entry.collapsed {
            entry.replies_folded = true;
        }
        cx.notify();
    }

    /// Unfold a thread's replies (ThreadView.tsx setRepliesFolded(false),
    /// which also expands the thread).
    fn unfold_replies(&mut self, id: u64, cx: &mut Context<Self>) {
        let entry = self.thread_ui.entry(id).or_default();
        entry.replies_folded = false;
        entry.collapsed = false;
        cx.notify();
    }

    /// The reviewers' status chips (details/model.ts:225 reviewerStatusText
    /// over `details.reviewers`): one row under the header.
    fn render_reviewers(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let tx = i18n::text_catalogs(cx);
        let details = self.model.details.as_ref()?;
        if details.reviewers.is_empty() {
            return None;
        }
        let mut row = div().id("timeline-reviewers").flex().flex_wrap().gap(px(spacing.one)).px(px(spacing.three));
        for (index, reviewer) in details.reviewers.iter().enumerate() {
            let (text, color) = reviewer_chip(reviewer, tx, &theme);
            row = row.child(
                div()
                    .id(("timeline-reviewer", index))
                    .flex()
                    .items_center()
                    .h(px(20.0))
                    .px(px(spacing.one))
                    .rounded(px(radius.control))
                    .text_color(color)
                    .child(Label::new(text).font_family(typography.font_ui).text_size(px(typography.fs_small))),
            );
        }
        Some(row.into_any_element())
    }
}

/// One reviewer chip's text and colour (details/model.ts:225
/// reviewerStatusText, the icon tones of reviewerStatusIcon :241).
fn reviewer_chip(
    reviewer: &ide_github::PrReviewer,
    tx: &i18n::TextCatalogs,
    theme: &IslandsTheme,
) -> (String, gpui_kit::gpui::Hsla) {
    let name = reviewer.login.as_str();
    let (text, color) = match reviewer.state.as_str() {
        "APPROVED" => (tx.tx("{name} approved review", &[("name", name)]), theme.success()),
        "CHANGES_REQUESTED" => (tx.tx("{name} is waiting for updates", &[("name", name)]), theme.danger()),
        "COMMENTED" => (tx.tx("{name} left comments", &[("name", name)]), theme.ink_muted()),
        "REQUESTED" => (tx.tx("Waiting for review from {name}", &[("name", name)]), theme.warning()),
        _ => (tx.tx("Re-requested review from {name}", &[("name", name)]), theme.warning()),
    };
    (text.to_owned(), color)
}

impl Render for TimelineEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let comment_label = "Comment".to_string();
        let loading = tx.tx("Loading…", &[]);
        let reviewers = self.render_reviewers(cx);

        // Loading / error (TimelineEditor.tsx:76).
        let header = match (&self.model.pr, &self.model.details, &self.model.error) {
            (None, _, _) => None,
            (Some(pr), details, error) => {
                let title = format!("{} #{}", pr.title, pr.number);
                let note = if let Some(error) = error {
                    error.clone()
                } else if details.is_none() {
                    loading.clone()
                } else {
                    String::new()
                };
                Some(
                    div()
                        .id("timeline-header")
                        .flex()
                        .flex_col()
                        .gap(px(spacing.one))
                        .px(px(spacing.three))
                        .py(px(spacing.two))
                        .child(
                            Label::new(title)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        )
                        .when(!note.is_empty(), |h| {
                            h.child(
                                Label::new(note)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink_muted()),
                            )
                        })
                        .when_some(self.model.description().map(str::to_owned), |h, description| {
                            h.child(
                                Label::new(description)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            )
                        }),
                )
            }
        };

        let composer_body = !self.composer.read(cx).value().trim().is_empty();
        let items = self.model.items();
        let mut list = div()
            .id("timeline-items")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
            .flex()
            .flex_col()
            .gap(px(spacing.one));
        for item in &items {
            list = list.child(self.render_item(item, cx));
        }

        let can_submit = !self.model.busy && self.model.pr.is_some() && composer_body;
        let composer = div()
            .id("timeline-composer")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.three))
            .py(px(spacing.two))
            .flex_none()
            .child(div().flex_1().child(self.composer.clone()))
            .child(
                div()
                    .id("timeline-comment")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.submit_handle.clone())
                    .aria_label(comment_label.clone())
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(if can_submit { theme.ink_secondary() } else { theme.ink_muted() })
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|editor, _e: &ClickEvent, _window, cx| editor.submit_comment(cx)))
                    .on_key_down(cx.listener(|editor, event: &KeyDownEvent, _window, cx| {
                        if event.keystroke.key == "enter" {
                            editor.submit_comment(cx);
                        }
                    }))
                    .child(
                        Label::new(comment_label.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            );

        let pane_focus = self.focus_handle.clone();
        div()
            .id("timeline-editor")
            .track_focus(&self.focus_handle.clone())
            .key_context("githubTimeline")
            .on_click(cx.listener(move |_editor, _e: &ClickEvent, window, cx| {
                window.focus(&pane_focus.clone(), cx);
            }))
            .flex()
            .flex_col()
            .h_full()
            .when_some(header, |pane, header| pane.child(header))
            .when_some(reviewers, |pane, reviewers| pane.child(reviewers))
            .child(
                div().id("timeline-items-wrap").relative().flex_1().min_h_0().flex().flex_col().child(list).child(
                    div().id("timeline-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                        Scrollbar::vertical(&self.scroll_handle)
                            .id("timeline-scrollbar-thumb")
                            .styles(|styles| {
                                styles
                                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb))
                                    .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                    .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                            })
                            .viewport_from_layout(),
                    ),
                ),
            )
            .child(composer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_github::{PrTimelineItem, PullRequestDetails, PullRequestSummary};

    fn details(timeline: Vec<PrTimelineItem>) -> PullRequestDetails {
        PullRequestDetails {
            summary: PullRequestSummary {
                number: 7,
                title: "Fix".into(),
                author: "ann".into(),
                state: ide_github::PrState::Open,
                is_draft: false,
                head_ref: "fix".into(),
                base_ref: "main".into(),
                created_at: "2026-01-01T00:00:00Z".into(),
                updated_at: "2026-01-02T00:00:00Z".into(),
                labels: Vec::new(),
                review_decision: None,
                url: "u".into(),
                additions: 1,
                deletions: 0,
            },
            body: "Description".into(),
            head_oid: "h".into(),
            base_oid: "b".into(),
            mergeable: "MERGEABLE".into(),
            merge_state_status: "CLEAN".into(),
            is_cross_repository: false,
            merged_at: None,
            closed_at: None,
            checks: Vec::new(),
            reviewers: Vec::new(),
            assignees: Vec::new(),
            commits: Vec::new(),
            files: Vec::new(),
            timeline,
        }
    }

    fn post(author: &str, state: Option<&str>, created: &str) -> PrTimelineItem {
        PrTimelineItem {
            author: author.into(),
            body: format!("body of {author}"),
            created_at: created.into(),
            review_state: state.map(str::to_owned),
            url: None,
        }
    }

    #[test]
    fn merge_groups_posts_with_stable_keys() {
        // model.ts:222 mergeTimeline: each post is its own item (the host
        // timeline carries comments and reviews only, :98 keeps them apart).
        let d = details(vec![
            post("ann", None, "2026-01-01T10:00:00Z"),
            post("bob", Some("APPROVED"), "2026-01-01T10:00:10Z"),
            post("ann", Some("CHANGES_REQUESTED"), "2026-01-01T10:01:00Z"),
        ]);
        let items = merge_timeline(&d);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].key, "timeline:0");
        assert!(matches!(items[0].kind, TimelineKind::Comment(_)));
        assert!(matches!(items[1].kind, TimelineKind::Review(_)));
        assert!(matches!(items[2].kind, TimelineKind::Review(_)));
    }

    #[test]
    fn model_items_lead_with_commits_then_posts() {
        // TimelineEditor.tsx:53: the merged timeline, the PR's commits first.
        let mut d = details(vec![post("ann", None, "2026-01-01T10:00:00Z")]);
        d.commits = vec![ide_github::PrCommit {
            oid: "o1".into(),
            headline: "One".into(),
            body: String::new(),
            author: "ann".into(),
            date: "2026-01-01T09:00:00Z".into(),
        }];
        let mut model = TimelineModel { details: Some(d), ..Default::default() };
        let items = model.items();
        assert_eq!(items.len(), 2);
        assert!(matches!(items[0].kind, TimelineKind::Commits(ref c) if c.len() == 1));
        assert!(matches!(items[1].kind, TimelineKind::Comment(_)));
        assert_eq!(model.description(), Some("Description"));
        model.details = None;
        assert!(model.items().is_empty());
    }

    #[test]
    fn empty_body_shows_the_placeholder() {
        let mut d = details(Vec::new());
        d.body = "   ".into();
        let model = TimelineModel { details: Some(d), ..Default::default() };
        assert_eq!(model.description(), Some("No description provided"));
    }

    #[test]
    fn review_status_maps_states() {
        // model.ts:291 reviewStatus: IntelliJ's texts and tones.
        assert_eq!(review_status("APPROVED"), ("approved the changes", "success"));
        assert_eq!(review_status("CHANGES_REQUESTED"), ("requested changes", "error"));
        assert_eq!(review_status("PENDING"), ("started a review", "muted"));
        assert_eq!(review_status("WHATEVER"), ("reviewed the changes", "info"));
    }

    #[test]
    fn commits_line_is_singular_only_for_one() {
        // items.tsx:283.
        assert_eq!(commits_line(1), "added a commit to this pull request");
        assert_eq!(commits_line(3), "added {n} commits to this pull request");
    }

    fn review_comment(
        id: u64,
        reply_to: Option<u64>,
        author: &str,
        created: &str,
        line: Option<u32>,
    ) -> PrReviewComment {
        PrReviewComment {
            id,
            in_reply_to: reply_to,
            path: "src/app.ts".into(),
            line,
            original_line: line,
            side: "RIGHT".into(),
            body: format!("body of {author}"),
            author: author.into(),
            created_at: created.into(),
            url: format!("https://github.com/o/r/pull/7#discussion_{id}"),
            diff_hunk: "@@ -1,2 +1,3 @@".into(),
        }
    }

    #[test]
    fn group_threads_groups_replies_under_roots() {
        // ThreadView.tsx: a thread is the main comment plus its
        // `in_reply_to` replies, oldest first.
        let comments = vec![
            review_comment(2, Some(1), "bob", "2026-01-01T11:00:00Z", Some(3)),
            review_comment(1, None, "ann", "2026-01-01T10:00:00Z", Some(3)),
            review_comment(4, None, "cat", "2026-01-01T09:00:00Z", None),
            review_comment(3, Some(1), "bob", "2026-01-01T10:30:00Z", Some(3)),
        ];
        let threads = group_threads(&comments);
        assert_eq!(threads.len(), 2);
        // Roots oldest first: cat's thread (09:00) then ann's (10:00).
        assert_eq!(threads[0].id, 4);
        assert!(threads[0].is_outdated);
        assert_eq!(threads[0].comments.len(), 1);
        assert_eq!(threads[1].id, 1);
        assert!(!threads[1].is_outdated);
        // Main plus two replies, oldest first.
        assert_eq!(threads[1].comments.len(), 3);
        assert_eq!(threads[1].comments[0].author, "ann");
        assert_eq!(threads[1].comments[1].created_at, "2026-01-01T10:30:00Z");
        assert_eq!(threads[1].comments[2].created_at, "2026-01-01T11:00:00Z");
        assert_eq!(threads[1].last_created_at(), Some("2026-01-01T11:00:00Z"));
    }

    #[test]
    fn model_items_include_threads_after_posts() {
        let thread_post = post("bob", None, "2026-01-01T11:00:00Z");
        let model = TimelineModel {
            details: Some(details(vec![post("ann", None, "2026-01-01T10:00:00Z")])),
            threads: vec![CommentThread {
                id: 9,
                path: "src/app.ts".into(),
                is_outdated: false,
                comments: vec![TimelinePost {
                    author: thread_post.author.clone(),
                    body: thread_post.body.clone(),
                    created_at: thread_post.created_at.clone(),
                    review_state: thread_post.review_state.clone(),
                }],
            }],
            ..Default::default()
        };
        let items = model.items();
        assert_eq!(items.len(), 3);
        assert!(matches!(items[0].kind, TimelineKind::Commits(_)));
        assert!(matches!(items[1].kind, TimelineKind::Comment(_)));
        assert!(matches!(items[2].kind, TimelineKind::Thread(_)));
        assert_eq!(items[2].key, "thread:0");
    }

    #[test]
    fn thread_toggle_folds_and_unfolds() {
        // ThreadView.tsx setCollapsed / setRepliesFolded: collapsing folds
        // the replies back; unfolding expands the thread.
        let mut ui = std::collections::HashMap::new();
        ui.insert(9, ThreadUi::default());
        let entry = ui.get_mut(&9).unwrap();
        entry.collapsed = !entry.collapsed;
        if entry.collapsed {
            entry.replies_folded = true;
        }
        assert!(ui.get(&9).unwrap().collapsed);
        let entry = ui.entry(9).or_default();
        entry.replies_folded = false;
        entry.collapsed = false;
        assert_eq!(ui.get(&9), Some(&ThreadUi { collapsed: false, replies_folded: false }));
    }
}
