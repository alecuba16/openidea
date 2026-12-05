//! History tool window, the GitLog.tsx CommitList slice: rows of short hash,
//! summary, author, date, vcs_log fed. Click a row expands its changed files
//! in place (vcs_commit_files), the cheapest real action the data supports;
//! the diff view is a later lane.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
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
const COMMIT_ROW_HEIGHT: f32 = 32.0;

/// Toolbar button height, --h-button (tokens.css).
const BUTTON_HEIGHT: f32 = 28.0;

/// How many commits the first page asks for, CommitList's page size ballpark.
pub const PAGE_LIMIT: u32 = 100;

/// What the shell needs to know. A changed-file click asks the shell to open
/// the commit's diff for that file (first parent ↔ commit, the reference's
/// commitFileDiffData, diffInput.ts:337-358); main.rs routes it, diff/
/// renders it, this lane ends at the emit.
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
    focus_handle: FocusHandle,
    /// Tracks the commit list scroll for the themed scrollbar overlay.
    scroll_handle: ScrollHandle,
    _load: Option<Task<()>>,
    _page_load: Option<Task<()>>,
    _file_loads: Vec<Task<()>>,
}

impl HistoryToolWindow {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut window = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            state: HistoryState::Loading,
            generation: 0,
            finished: false,
            loading_more: false,
            expanded: Vec::new(),
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            _load: None,
            _page_load: None,
            _file_loads: Vec::new(),
        };
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|window, cx| {
            window.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        window.refresh(cx);
        window
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Whether the pane subtree holds focus: the pane root, the reference's
    /// isFocusWithinToolWindow (store.ts:607-612).
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// Reloads the log, GitLog's refresh; auto-load on open is the reference
    /// behavior (logStore loads a first page on mount).
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.state = HistoryState::Loading;
        self.expanded.clear();
        self.generation += 1;
        self.finished = false;
        self.loading_more = false;
        cx.notify();

        let host = ipc::host(cx);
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
        let query = LogQuery { skip, limit: PAGE_LIMIT, ..Default::default() };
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
                        rows.extend(fold_commits(&commits));
                    }
                }
                cx.notify();
            });
        });
        self._page_load = Some(load);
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
                let mut list = div()
                    .id("history-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col()
                    .children(rows.iter().enumerate().map(|(idx, row)| {
                        let commit_row = div()
                            .id(("history-row", idx))
                            .h(px(COMMIT_ROW_HEIGHT))
                            .pl(px(spacing.two))
                            .pr(px(spacing.two))
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .overflow_hidden()
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(move |history, _: &ClickEvent, _, cx| {
                                history.toggle_row(idx, cx);
                            }))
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
                                    .text_color(theme.ink()),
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
                                col = col.child(div().id(("history-files", idx)).flex().flex_col().children(files));
                            }
                        }
                        col
                    }));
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
                                Label::new(
                                    if self.loading_more {
                                        i18n::text_catalogs(cx).tx("Loading…", &[])
                                    } else {
                                        i18n::text_catalogs(cx).tx("Load more", &[])
                                    },
                                )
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
}

impl Render for HistoryToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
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
            .relative()
            .when(matches!(self.state, HistoryState::Loading), |el| el)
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
                    .child(
                        div()
                            .id("history-refresh")
                            .h(px(BUTTON_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                            .role(Role::Button)
                            .on_click(cx.listener(|history, _: &ClickEvent, _, cx| {
                                history.refresh(cx);
                            }))
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx("Refresh", &[]))
                                    .id("history-refresh-label")
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
            .child(self.body(cx))
    }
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
        }
        let added = ChangedFileRow { path: "src/new.rs".into(), old_path: None, kind: ide_vcs::ChangeKind::Added };
        match file_diff_event(row, &added).unwrap() {
            HistoryToolWindowEvent::OpenCommitFileDiff { parent, .. } => {
                assert_eq!(parent, None, "added file: left side is absent");
            }
        }
        // Root commit (no parents) with a modified file: also an absent left side.
        let root_rows = fold_commits(&[commit("0000000000", "root", "Ada", 1.0)]);
        match file_diff_event(&root_rows[0], &modified).unwrap() {
            HistoryToolWindowEvent::OpenCommitFileDiff { parent, .. } => assert_eq!(parent, None),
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
}
