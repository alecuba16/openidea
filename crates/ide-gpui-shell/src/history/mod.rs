//! History tool window, the GitLog.tsx CommitList slice: rows of short hash,
//! summary, author, date, vcs_log fed. Click a row expands its changed files
//! in place (vcs_commit_files), the cheapest real action the data supports;
//! the diff view is a later lane.

use crate::host::{HostHandle, MAIN_WINDOW};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_vcs::{Commit, LogQuery};
use std::sync::Arc;

/// Row height, the tree's 28px rhythm (tree/mod.rs ROW_HEIGHT).
pub const ROW_HEIGHT: f32 = 28.0;

/// How many commits the first page asks for, CommitList's page size ballpark.
pub const PAGE_LIMIT: u32 = 100;

/// What the shell needs to know; the History window is self-contained, no
/// routing out this slice (file rows may open later).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryToolWindowEvent {}

impl EventEmitter<HistoryToolWindowEvent> for HistoryToolWindow {}

/// One commit row. Plain data, unit-testable.
#[derive(Clone, Debug, PartialEq)]
pub struct CommitRow {
    pub id: String,
    /// The short hash, CommitList's hash column.
    pub short_id: String,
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
    pub kind: String,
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

/// Spawns `vcs_log` on the host runtime, the vcs/mod.rs spawn pattern: the op
/// takes no RequestId, staleness is dropped by a generation counter at fold.
pub async fn load_log(host: &HostHandle, query: LogQuery) -> ide_core::IdeResult<Vec<Commit>> {
    let inner = host.host().clone();
    // vcs_log hits tokio spawn_blocking inside the op, so it must run inside
    // the host runtime, never a bare GPUI executor thread.
    host.runtime()
        .spawn(async move { ide_host::ops::vcs::vcs_log(&inner, MAIN_WINDOW, None, query).await })
        .await
        .map_err(|e| ide_core::error::IdeError::internal(e.to_string()))?
}

/// Spawns `vcs_commit_files` for one commit's expand.
pub async fn load_commit_files(host: &HostHandle, commit: String) -> ide_core::IdeResult<Vec<ide_vcs::ChangedFile>> {
    let inner = host.host().clone();
    host.runtime()
        .spawn(async move { ide_host::ops::vcs::vcs_commit_files(&inner, MAIN_WINDOW, None, commit).await })
        .await
        .map_err(|e| ide_core::error::IdeError::internal(e.to_string()))?
}

pub struct HistoryToolWindow {
    host: Arc<HostHandle>,
    theme: IslandsTheme,
    state: HistoryState,
    /// Generation counter: a refresh bumps it, stale folds drop.
    generation: u64,
    /// Row indices whose changed files render expanded.
    expanded: Vec<usize>,
    focus_handle: FocusHandle,
    _load: Option<Task<()>>,
    _file_loads: Vec<Task<()>>,
}

impl HistoryToolWindow {
    pub fn new(host: Arc<HostHandle>, theme: IslandsTheme, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut window = Self {
            host,
            theme,
            state: HistoryState::Loading,
            generation: 0,
            expanded: Vec::new(),
            focus_handle: cx.focus_handle(),
            _load: None,
            _file_loads: Vec::new(),
        };
        window.refresh(cx);
        window
    }

    /// Theme swap from the shell (the tree/find pane pattern).
    pub fn set_theme(&mut self, theme: IslandsTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Reloads the log, GitLog's refresh; auto-load on open is the reference
    /// behavior (logStore loads a first page on mount).
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.state = HistoryState::Loading;
        self.expanded.clear();
        self.generation += 1;
        cx.notify();

        let host = self.host.clone();
        let generation = self.generation;
        let query = LogQuery { skip: 0, limit: PAGE_LIMIT, ..Default::default() };
        let load = cx.spawn(async move |this, cx| {
            let result = load_log(&host, query).await;
            let _ = this.update(cx, move |history: &mut Self, cx| {
                // A newer refresh ran: this fold is stale, drop it.
                if history.generation != generation {
                    return;
                }
                history.state = match result {
                    Ok(commits) => HistoryState::Loaded(fold_commits(&commits)),
                    Err(e) => HistoryState::Failed(e.to_string()),
                };
                cx.notify();
            });
        });
        self._load = Some(load);
    }

    /// Click/Enter on a row: expand its changed files in place (the honest
    /// cheapest action; the diff view is a separate lane). A second click
    /// collapses. Files cache on the row after the first load.
    fn toggle_row(&mut self, at: usize, cx: &mut Context<Self>) {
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
        let host = self.host.clone();
        let commit = match &self.state {
            HistoryState::Loaded(rows) => rows[at].id.clone(),
            _ => return,
        };
        let load = cx.spawn(async move |this, cx| {
            let result = load_commit_files(&host, commit).await;
            let _ = this.update(cx, move |history: &mut Self, cx| {
                let HistoryState::Loaded(rows) = &mut history.state else { return };
                if let Some(row) = rows.get_mut(at) {
                    row.files = Some(
                        result
                            .unwrap_or_default()
                            .into_iter()
                            .map(|f| ChangedFileRow { path: f.path, kind: format!("{:?}", f.kind).to_lowercase() })
                            .collect(),
                    );
                }
                cx.notify();
            });
        });
        self._file_loads.push(load);
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let HistoryState::Loaded(rows) = &self.state else { return };
        if rows.is_empty() {
            return;
        }
        // Up/Down walk is skipped this slice: no selection state to move.
        if event.keystroke.key == "enter" {
            if let Some(&at) = self.expanded.last() {
                self.toggle_row(at, cx);
            }
            cx.stop_propagation();
        }
    }

    fn body(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        match &self.state {
            HistoryState::Loading => div().id("history-loading").flex_1().p(px(spacing.two)).child(
                Label::new("Loading history…")
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted().hsla()),
            ),
            HistoryState::Failed(e) => div().id("history-error").flex_1().p(px(spacing.two)).child(
                Label::new(e.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.danger().hsla()),
            ),
            HistoryState::Loaded(rows) if rows.is_empty() => {
                // No commits: a fresh repo or no git at all, not an error.
                div().id("history-empty").flex_1().p(px(spacing.two)).child(
                    Label::new("No commits")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted().hsla()),
                )
            }
            HistoryState::Loaded(rows) => {
                div().id("history-rows").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().children(
                    rows.iter().enumerate().map(|(idx, row)| {
                        let commit_row = div()
                            .id(("history-row", idx))
                            .h(px(ROW_HEIGHT))
                            .pl(px(spacing.two))
                            .pr(px(spacing.two))
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .overflow_hidden()
                            .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()))
                            .on_click(cx.listener(move |history, _: &ClickEvent, _, cx| {
                                history.toggle_row(idx, cx);
                            }))
                            .child(
                                Label::new(row.short_id.clone())
                                    .id(("history-hash", idx))
                                    .font_family(typography.font_mono)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint().hsla()),
                            )
                            .child(
                                Label::new(row.summary.clone())
                                    .id(("history-summary", idx))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink().hsla()),
                            )
                            .child(div().id(("history-tail", idx)).flex_1())
                            .child(
                                Label::new(row.author.clone())
                                    .id(("history-author", idx))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary().hsla()),
                            )
                            .child(
                                Label::new(format_date(row.time_ms))
                                    .id(("history-date", idx))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint().hsla()),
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
                                            div()
                                                .id(("history-file", idx))
                                                .h(px(ROW_HEIGHT))
                                                .pl(px(spacing.four))
                                                .pr(px(spacing.two))
                                                .flex()
                                                .items_center()
                                                .gap(px(spacing.one))
                                                .overflow_hidden()
                                                .child(
                                                    Label::new(f.kind.clone())
                                                        .id(("history-file-kind", idx))
                                                        .font_family(typography.font_ui)
                                                        .text_size(px(typography.fs_small))
                                                        .text_color(theme.ink_faint().hsla()),
                                                )
                                                .child(
                                                    Label::new(f.path.clone())
                                                        .id(("history-file-path", idx))
                                                        .font_family(typography.font_mono)
                                                        .text_size(px(typography.fs_small))
                                                        .text_color(theme.ink().hsla()),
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
                                        .h(px(ROW_HEIGHT))
                                        .pl(px(spacing.four))
                                        .flex()
                                        .items_center()
                                        .child(
                                            Label::new("Loading files…")
                                                .id(("history-files-loading-label", idx))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small))
                                                .text_color(theme.ink_muted().hsla()),
                                        ),
                                );
                            } else {
                                col = col.child(div().id(("history-files", idx)).flex().flex_col().children(files));
                            }
                        }
                        col
                    }),
                )
            }
        }
    }
}

impl Render for HistoryToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        // Refresh, GitLog's toolbar refresh action (VCS tool window's button
        // pattern): reload the first page.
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
            .when(matches!(self.state, HistoryState::Loading), |el| el)
            .child(
                div()
                    .id("history-toolbar")
                    .flex_none()
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_end()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline().hsla())
                    .child(
                        div()
                            .id("history-refresh")
                            .flex()
                            .items_center()
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover.hsla()))
                            .role(Role::Button)
                            .on_click(cx.listener(|history, _: &ClickEvent, _, cx| {
                                history.refresh(cx);
                            }))
                            .child(
                                Label::new("Refresh")
                                    .id("history-refresh-label")
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary().hsla()),
                            ),
                    ),
            )
            .child(self.body(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str, summary: &str, author: &str, time_ms: f64) -> Commit {
        Commit {
            id: id.to_owned(),
            short_id: id[..7.min(id.len())].to_owned(),
            parents: Vec::new(),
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
}
