//! Incoming / outgoing commits popup (vcs.syncCommits, BranchWidget.tsx:207
//! "Incoming and Outgoing Commits…" opening SyncCommitsPopup.tsx). The TS
//! popup anchors to the branch widget; the shell centers it. Sections and
//! rows follow syncCommits.ts: incoming = `branch..upstream` behind count,
//! outgoing = `base..branch` against the Push destination's tracking ref.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{
    Context, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseDownEvent, SharedString,
    Task, Window,
};
use gpui_kit::prelude::*;
use gpui_kit::{MouseButton, ParentElement, Render, Styled, div, px};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_vcs::{BranchInfo, Commit, LogQuery};
use std::sync::Arc;

/// SyncCommitsPopup.tsx LIMIT.
const LIMIT: u32 = 2000;
/// syncCommits.ts SUBJECT_LIMIT.
const SUBJECT_LIMIT: usize = 72;

/// syncCommits.ts SyncDirection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncDirection {
    Incoming,
    Outgoing,
}

impl SyncDirection {
    /// The section header, IncomingCommits.tsx / OutgoingCommits.tsx titles.
    pub fn title_key(&self) -> &'static str {
        match self {
            SyncDirection::Incoming => "Incoming commits",
            SyncDirection::Outgoing => "Outgoing commits",
        }
    }
}

/// syncCommits.ts syncRange: commits reachable from `to` but not `from`.
pub fn sync_range(direction: SyncDirection, branch: &str, upstream: &str) -> String {
    match direction {
        SyncDirection::Incoming => format!("{branch}..{upstream}"),
        SyncDirection::Outgoing => format!("{upstream}..{branch}"),
    }
}

/// syncCommits.ts outgoingCount: older hosts report only `ahead`, null
/// `outgoing` from a current host means none.
fn outgoing_count(info: &BranchInfo) -> u32 {
    match &info.outgoing {
        None => info.ahead,
        Some(out) => out.count,
    }
}

/// syncCommits.ts syncSections: the sides with commits to list, newest first.
pub fn sync_sections(info: &BranchInfo) -> Vec<(SyncDirection, String, u32)> {
    let Some(name) = info.head.as_deref() else { return Vec::new() };
    let mut out = Vec::new();
    if info.behind > 0
        && let Some(upstream) = info.upstream.as_deref()
    {
        out.push((SyncDirection::Incoming, sync_range(SyncDirection::Incoming, name, upstream), info.behind));
    }
    let count = outgoing_count(info);
    if count > 0 {
        // The outgoing base is the Push destination's tracking ref, or the
        // upstream when the host reports no outgoing block. With an outgoing
        // block the host lists commits as refs/heads/<branch>..<reference>;
        // the fallback keeps git's upstream..branch direction.
        let base = info.outgoing.as_ref().map(|o| o.reference.clone()).or_else(|| info.upstream.clone());
        if let Some(base) = base {
            let range = if info.outgoing.is_some() {
                format!("refs/heads/{name}..{base}")
            } else {
                sync_range(SyncDirection::Outgoing, name, &base)
            };
            out.push((SyncDirection::Outgoing, range, count));
        }
    }
    out
}

/// syncCommits.ts truncateSubject: whitespace collapsed, cut with an
/// ellipsis at the limit (the `…` counts as one character).
pub fn truncate_subject(subject: &str, limit: usize) -> String {
    let collapsed: String = subject.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= limit {
        return collapsed;
    }
    let cut: String = collapsed.chars().take(limit.saturating_sub(1)).collect();
    let mut text = cut.trim_end().to_string();
    text.push('…');
    text
}

/// One popup row: a section header or a commit (short hash, subject, author).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncRow {
    Section { direction: SyncDirection },
    Commit { hash: String, subject: String, author: String },
}

impl SyncRow {
    pub fn is_section(&self) -> bool {
        matches!(self, SyncRow::Section { .. })
    }
}

/// The popup's flat rows; section headers only when both sides are listed.
pub fn build_rows(sections: &[(SyncDirection, String, u32)], lists: &[Vec<Commit>]) -> Vec<SyncRow> {
    let mut rows = Vec::new();
    let with_sections = sections.len() > 1;
    for ((direction, _range, _count), commits) in sections.iter().zip(lists) {
        if with_sections {
            rows.push(SyncRow::Section { direction: *direction });
        }
        for commit in commits {
            rows.push(SyncRow::Commit {
                hash: commit.short_id.clone(),
                subject: truncate_subject(&commit.summary, SUBJECT_LIMIT),
                author: commit.author.clone(),
            });
        }
    }
    rows
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncEvent {
    Closed,
}

impl EventEmitter<SyncEvent> for SyncOverlay {}

pub struct SyncOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    sections: Vec<(SyncDirection, String, u32)>,
    lists: Vec<Vec<Commit>>,
    error: Option<String>,
    focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

impl SyncOverlay {
    pub fn new(host: Arc<ide_host::Host>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        Self {
            theme,
            host,
            sections: Vec::new(),
            lists: Vec::new(),
            error: None,
            focus_handle: cx.focus_handle(),
            _task: None,
        }
    }

    /// Load the branch info then each section's log range (the TS popup
    /// does the same through `vcsLog` with the section's range).
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let info = ide_host::ops::vcs::vcs_branch_info(&host, WindowRegistry::MAIN, None).await;
            let _ = this.update(cx, |this: &mut Self, cx| match info {
                Ok(info) => {
                    this.sections = sync_sections(&info);
                    cx.notify();
                }
                Err(e) => {
                    this.error = Some(e.to_string());
                    cx.notify();
                }
            });
            let sections = this.update(cx, |this: &mut Self, _| this.sections.clone()).unwrap_or_default();
            let mut lists = Vec::new();
            for (_direction, range, _count) in &sections {
                let query = LogQuery { range: Some(range.clone()), skip: 0, limit: LIMIT, ..LogQuery::default() };
                match ide_host::ops::vcs::vcs_log(&host, WindowRegistry::MAIN, None, query).await {
                    Ok(commits) => lists.push(commits),
                    Err(e) => {
                        let _ = this.update(cx, |this: &mut Self, cx| {
                            this.error = Some(e.to_string());
                            cx.notify();
                        });
                        return;
                    }
                }
            }
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.lists = lists;
                cx.notify();
            });
        }));
    }
}

impl Render for SyncOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let rows = build_rows(&self.sections, &self.lists);
        let empty = rows.is_empty() && self.error.is_none();
        div()
            .id("sync-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(SyncEvent::Closed)))
            .on_key_down(cx.listener(|_this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(SyncEvent::Closed);
                }
            }))
            .child(
                div()
                    .id("sync-card")
                    .w(px(560.0))
                    .max_h(px(480.0))
                    .p(px(IslandsTheme::SPACING.two))
                    .rounded_lg()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .flex()
                    .flex_col()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Incoming and outgoing commits", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .when_some(self.error.clone(), |card, error| {
                        card.child(
                            Label::new(error)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.danger()),
                        )
                    })
                    .when(empty, |card| {
                        card.child(
                            Label::new(i18n::text_catalogs(cx).tx("No incoming or outgoing commits", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                    })
                    .children(rows.into_iter().map(|row| {
                        match row {
                            SyncRow::Section { direction } => {
                                div().id(SharedString::from(format!("sync-section-{}", direction.title_key()))).child(
                                    Label::new(i18n::text_catalogs(cx).tx(direction.title_key(), &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_tiny))
                                        .text_color(theme.ink_faint()),
                                )
                            }
                            SyncRow::Commit { hash, subject, author } => div()
                                .id(SharedString::from(format!("sync-commit-{hash}")))
                                .role(Role::ListItem)
                                .aria_label(subject.clone())
                                .flex()
                                .gap(px(IslandsTheme::SPACING.one))
                                .child(
                                    Label::new(hash)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint()),
                                )
                                .child(
                                    Label::new(subject)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink()),
                                )
                                .child(
                                    Label::new(author)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_tiny))
                                        .text_color(theme.ink_faint()),
                                ),
                        }
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit_default() -> Commit {
        Commit {
            id: String::new(),
            short_id: String::new(),
            parents: Vec::new(),
            graph_parents: None,
            graph_dashed: Vec::new(),
            history_path: None,
            log_position: None,
            log_total: None,
            log_merge_time_ms: None,
            graph_boundary_parents: Vec::new(),
            on_current_branch: None,
            author: String::new(),
            email: String::new(),
            committer: String::new(),
            committer_email: String::new(),
            time_ms: 0.0,
            summary: String::new(),
            message: String::new(),
            message_truncated: false,
            refs: Vec::new(),
            commit_time_ms: 0.0,
            dashed: Vec::new(),
        }
    }

    fn info(head: Option<&str>, upstream: Option<&str>, ahead: u32, behind: u32) -> BranchInfo {
        BranchInfo {
            head: head.map(String::from),
            upstream: upstream.map(String::from),
            ahead,
            behind,
            ..Default::default()
        }
    }

    fn out(remote: &str, branch: &str, reference: &str, count: u32) -> ide_vcs::OutgoingCommits {
        ide_vcs::OutgoingCommits { remote: remote.into(), branch: branch.into(), reference: reference.into(), count }
    }

    #[test]
    fn range_matches_git_direction() {
        assert_eq!(sync_range(SyncDirection::Incoming, "main", "origin/main"), "main..origin/main");
        assert_eq!(sync_range(SyncDirection::Outgoing, "main", "origin/main"), "origin/main..main");
    }

    #[test]
    fn sections_skip_detached_and_empty_sides() {
        assert!(sync_sections(&info(None, None, 1, 1)).is_empty());
        assert!(sync_sections(&info(Some("main"), Some("origin/main"), 0, 0)).is_empty());
        let incoming = sync_sections(&info(Some("main"), Some("origin/main"), 0, 2));
        assert_eq!(incoming.len(), 1);
        assert_eq!(incoming[0].0, SyncDirection::Incoming);
        assert_eq!(incoming[0].1, "main..origin/main");
        assert_eq!(incoming[0].2, 2);
    }

    #[test]
    fn outgoing_uses_tracking_ref_and_refs_heads_from() {
        let mut i = info(Some("main"), Some("origin/main"), 3, 0);
        i.outgoing = Some(out("origin", "main", "refs/remotes/origin/main", 2));
        let sections = sync_sections(&i);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].0, SyncDirection::Outgoing);
        assert_eq!(sections[0].1, "refs/heads/main..refs/remotes/origin/main");
        assert_eq!(sections[0].2, 2);
    }

    #[test]
    fn outgoing_without_block_falls_back_to_upstream() {
        let sections = sync_sections(&info(Some("main"), Some("origin/main"), 3, 0));
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].1, "origin/main..main");
        assert_eq!(sections[0].2, 3);
    }

    #[test]
    fn subject_collapses_and_ellipsizes() {
        assert_eq!(truncate_subject(" a  b\tc ", 10), "a b c");
        assert_eq!(truncate_subject("abcdefgh", 5), "abcd…");
        assert_eq!(truncate_subject("short", 5), "short");
    }

    #[test]
    fn rows_only_get_headers_for_both_sides() {
        let sections = vec![(SyncDirection::Incoming, "a..b".into(), 1), (SyncDirection::Outgoing, "b..a".into(), 1)];
        let commit = |id: &str| Commit {
            id: id.into(),
            short_id: id.into(),
            summary: "subject".into(),
            author: "au".into(),
            ..commit_default()
        };
        let lists = vec![vec![commit("i1")], vec![commit("o1")]];
        let rows = build_rows(&sections, &lists);
        assert_eq!(rows.len(), 4);
        assert!(rows[0].is_section());
        let one = vec![(SyncDirection::Incoming, "a..b".into(), 1)];
        let rows = build_rows(&one, &lists[..1]);
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].is_section());
    }
}
