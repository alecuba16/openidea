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
use ide_github::{PullRequestDetails, ReviewEvent};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::github::{gh_pr_comment, gh_pr_review, gh_pr_view};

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
    /// The error of the last load (TimelineEditor.tsx:76 Placeholder).
    pub error: Option<String>,
    /// A load or submit is in flight.
    pub busy: bool,
}

impl TimelineModel {
    /// The items in render order (TimelineEditor.tsx:53): the commits item
    /// (the PR's own commits) then the merged posts.
    pub fn items(&self) -> Vec<TimelineItem> {
        let Some(details) = &self.details else { return Vec::new() };
        let mut out = vec![commits_item(&details.commits)];
        out.extend(merge_timeline(details));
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
    focus_handle: FocusHandle,
    submit_handle: FocusHandle,
    scroll_handle: gpui_kit::gpui::ScrollHandle,
    _task: Option<Task<()>>,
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

    /// Loads the PR's details on the host runtime (the B9 lesson: gh ops
    /// awaited on GPUI's executor panic, list.rs:126 refresh's shape).
    /// `gh_pr_view` (ops/github.rs:70) is the single live hop.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let Some(pr) = self.model.pr.clone() else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model.busy = true;
        self.model.error = None;
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { gh_pr_view(&host, WindowRegistry::MAIN, None, pr.number).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |editor, _window, cx| {
                editor.model.busy = false;
                match result {
                    Ok(details) => editor.model.details = Some(details),
                    Err(e) => editor.model.error = Some(e.to_string()),
                }
                cx.notify();
            });
        });
        self._task = Some(task);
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
    fn render_item(&self, item: &TimelineItem, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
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

impl Render for TimelineEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let comment_label = "Comment".to_string();
        let loading = tx.tx("Loading…", &[]);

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
}
