//! The file revision chooser popup (FileRevisionChooser.tsx): the file's
//! commit history (`vcs_log` with `path` + `follow` + `summaryOnly`, the
//! TS dialog's load), a search filter over `id time author summary` (the
//! TS filter line), keyboard list navigation, and a details section that
//! reads the full message through `vcs_log_details` when the summary was
//! truncated. The pick reports the commit id and the rename-following
//! `history_path` (openVcsDiff / revisionDiffData read both), the shell
//! decides which flow runs (compare vs annotate).

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{App, Context, Entity, EventEmitter, FocusHandle, KeyDownEvent, ScrollHandle, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{MouseButton, MouseDownEvent, ParentElement, Render, Styled, Window, div, px};
use ide_gpui::platform::i18n;
use ide_vcs::Commit;

/// The dialog's geometry: FileRevisionChooser's initialSize 600x412.
const PANEL_WIDTH: f32 = 600.0;
const PANEL_HEIGHT: f32 = 412.0;

/// Which flow asked for the revision: compareWithFileRevision's default
/// "Compare with Revision…" or annotateFileRevision's "Annotate at
/// Revision…" title (the same list, a different pick target).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileRevisionMode {
    Compare,
    Annotate,
}

impl FileRevisionMode {
    /// The Dialog title, the TS `title ?? "Compare with Revision…"`.
    pub fn title_key(self) -> &'static str {
        match self {
            FileRevisionMode::Compare => "Compare with Revision…",
            FileRevisionMode::Annotate => "Annotate at Revision…",
        }
    }
}

/// What the shell learns: a picked revision (commit id plus the
/// rename-following path, both fields openVcsDiff consumes) or the close.
#[derive(Clone, Debug)]
pub enum FileRevisionChooserEvent {
    Chosen {
        commit: String,
        history_path: Option<String>,
    },
    /// The selected row moved: the shell reads the commit's full message
    /// through `vcs_log_details` and hands it back via `set_details`.
    SelectionChanged {
        commit: String,
    },
    Closed,
}

impl EventEmitter<FileRevisionChooserEvent> for FileRevisionChooser {}

/// The load state of the list: `commits === null` is the loading row,
/// `Err` the alert row, the rows otherwise (FileRevisionChooser's three
/// `revisions` arms).
pub enum RevisionLoad {
    Loading,
    Failed(String),
    Loaded(Vec<Commit>),
}

/// The TS filter line's haystack: `id time author summary`, lowercased so
/// the query matches case-insensitively (`toLocaleLowerCase` in the TS).
fn haystack(commit: &Commit) -> String {
    format!("{} {} {} {}", commit.id, crate::history::format_date(commit.time_ms), commit.author, commit.summary)
        .to_lowercase()
}

/// The filtered positions over `haystacks`: the lowercase trimmed query
/// contained in the row's haystack, every row when the query is empty
/// (FileRevisionChooser's items filter).
fn filter_positions(haystacks: &[String], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    haystacks.iter().enumerate().filter(|(_, hay)| query.is_empty() || hay.contains(&query)).map(|(i, _)| i).collect()
}

/// One list row's text pieces, precomputed for the render (the TS's
/// `${shortId} ${formatTime} ${author} ${summary}` filter line is the
/// haystack; the row shows hash, date, author, the tooltip the summary).
#[derive(Clone, Debug)]
struct RevisionRow {
    commit: String,
    history_path: Option<String>,
    hash: String,
    date: String,
    author: String,
    summary: String,
    haystack: String,
    truncated: bool,
}

pub struct FileRevisionChooser {
    mode: FileRevisionMode,
    rows: Vec<RevisionRow>,
    /// The filter's view over `rows`, by position.
    visible: Vec<usize>,
    load: RevisionLoad,
    selected: i64,
    filter_input: Entity<InputState>,
    /// The details section's message: the full message once
    /// `vcs_log_details` answered for the selected commit, the summary
    /// until then (the TS CommitMessage's details ?? message || summary).
    details: Option<(String, String)>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

impl FileRevisionChooser {
    pub fn new(mode: FileRevisionMode, load: RevisionLoad, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder(i18n::text_catalogs(cx).tx("Search file revisions", &[]).to_string(), window, cx);
            state
        });
        // The filter narrows the list and resets the active row to 0 (the
        // TS onChange's setActive(0)).
        cx.subscribe(&filter_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.selected = 0;
                this.apply_filter(cx);
                if let Some(row) = this.selected_row()
                    && row.truncated
                {
                    cx.emit(FileRevisionChooserEvent::SelectionChanged { commit: row.commit.clone() });
                }
                cx.notify();
            }
        })
        .detach();
        let close_handle = crate::tabbable(cx);
        let mut chooser = Self {
            mode,
            rows: Vec::new(),
            visible: Vec::new(),
            load,
            selected: 0,
            filter_input,
            details: None,
            focus_handle: cx.focus_handle(),
            close_focus_handle: close_handle,
            list_scroll: ScrollHandle::new(),
        };
        chooser.rebuild_rows(cx);
        chooser
    }

    /// Focuses the search on open, the TS SearchField's data-autofocus.
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.filter_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn typed(&self, cx: &App) -> String {
        self.filter_input.read(cx).value().to_string()
    }

    /// The list rows over the loaded commits (the constructor runs this too
    /// so a late load can fill the rows through `set_load`).
    fn rebuild_rows(&mut self, cx: &App) {
        self.rows = match &self.load {
            RevisionLoad::Loaded(commits) => commits
                .iter()
                .map(|c| {
                    let date = crate::history::format_date(c.time_ms);
                    RevisionRow {
                        commit: c.id.clone(),
                        history_path: c.history_path.clone(),
                        hash: c.short_id.clone(),
                        date,
                        author: c.author.clone(),
                        summary: c.summary.clone(),
                        haystack: haystack(c),
                        truncated: c.message_truncated,
                    }
                })
                .collect(),
            _ => Vec::new(),
        };
        self.apply_filter(cx);
    }

    /// The TS filter: the lowercase query contained in the row's
    /// `id time author summary` line. Empty query keeps every row.
    fn apply_filter(&mut self, cx: &App) {
        self.visible =
            filter_positions(&self.rows.iter().map(|row| row.haystack.clone()).collect::<Vec<_>>(), &self.typed(cx));
        // `idx = Math.min(active, items.length - 1)`: an out-of-range
        // selection clamps to the last row, -1 only when the list is empty.
        self.selected = if self.visible.is_empty() { -1 } else { self.selected.min(self.visible.len() as i64 - 1) };
        self.details = None;
    }

    /// The shell's `vcs_log` answer or the load task's failure, once it
    /// lands (the overlay mounts with `Loading` so the loading row shows).
    pub fn set_load(&mut self, load: RevisionLoad, cx: &mut Context<Self>) {
        self.load = load;
        self.rebuild_rows(cx);
        if let Some(row) = self.selected_row()
            && row.truncated
        {
            cx.emit(FileRevisionChooserEvent::SelectionChanged { commit: row.commit.clone() });
        }
        cx.notify();
    }

    fn selected_row(&self) -> Option<&RevisionRow> {
        self.visible.get(self.selected.max(0) as usize).filter(|_| self.selected >= 0).map(|&i| &self.rows[i])
    }

    fn choose(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.selected_row() {
            cx.emit(FileRevisionChooserEvent::Chosen {
                commit: row.commit.clone(),
                history_path: row.history_path.clone(),
            });
        }
    }

    /// The keyboard/mouse selection change the shell reacts to by reading
    /// the full message through `vcs_log_details` (the TS CommitMessage's
    /// useCommitDetails over the selected commit when truncated); a row
    /// whose summary is the whole message keeps it, no fetch.
    fn select(&mut self, index: i64, cx: &mut Context<Self>) {
        if index != self.selected || self.details.is_none() {
            self.selected = index;
            self.details = None;
            if let Some(row) = self.selected_row()
                && row.truncated
            {
                cx.emit(FileRevisionChooserEvent::SelectionChanged { commit: row.commit.clone() });
            }
            cx.notify();
        }
    }

    /// The details section's message for `commit`: the full message once
    /// `vcs_log_details` answered (CommitMessage's details?.message), the
    /// loaded row's summary until then (message || summary; summaryOnly
    /// loads carry no message). Called by the shell with the op's answer.
    pub fn set_details(&mut self, commit: String, message: String, cx: &mut Context<Self>) {
        if self.selected_row().is_some_and(|row| row.commit == commit) {
            self.details = Some((commit, message));
            cx.notify();
        }
    }

    /// The message the details section shows right now: the fetched full
    /// message for the selected commit, else the row's summary.
    fn details_text(&self) -> Option<(String, String)> {
        let row = self.selected_row()?;
        match &self.details {
            Some((commit, message)) if commit == &row.commit => Some((row.commit.clone(), message.clone())),
            _ => Some((row.commit.clone(), row.summary.clone())),
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let len = self.visible.len() as i64;
        match event.keystroke.key.as_ref() {
            "escape" => {
                cx.stop_propagation();
                cx.emit(FileRevisionChooserEvent::Closed);
            }
            "enter" => {
                cx.stop_propagation();
                self.choose(window, cx);
            }
            "up" => {
                cx.stop_propagation();
                if len == 0 {
                    return;
                }
                let current = if self.selected < 0 { 0 } else { self.selected };
                let next = (current - 1 + len) % len;
                self.select(next, cx);
            }
            "down" => {
                cx.stop_propagation();
                if len == 0 {
                    return;
                }
                let current = if self.selected < 0 { -1 } else { self.selected };
                let next = (current + 1) % len;
                self.select(next, cx);
            }
            _ => {}
        }
    }

    fn panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let selected = self.selected;
        let mode = self.mode;
        let close_focus = self.close_focus_handle.clone();
        let list_state = match &self.load {
            RevisionLoad::Failed(error) => Err(error.clone()),
            RevisionLoad::Loading => Ok(None),
            RevisionLoad::Loaded(_) => Ok(Some(())),
        };
        let details = self.details_text();
        let visible = self.visible.clone();
        let rows = self.rows.clone();
        div()
            .id("file-revision-panel")
            .w(px(PANEL_WIDTH))
            .h(px(PANEL_HEIGHT))
            .flex()
            .flex_col()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .shadow_lg()
            .overflow_hidden()
            .child(
                div()
                    .id("file-revision-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(tx.tx(mode.title_key(), &[]))
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id("file-revision-close")
                            .role(Role::Button)
                            .aria_label(tx.tx("Close", &[]))
                            .track_focus(&close_focus)
                            .tab_index(0)
                            .h(px(spacing.four))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(|_, _: &gpui_kit::ClickEvent, _, cx| {
                                cx.emit(FileRevisionChooserEvent::Closed)
                            }))
                            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                    cx.emit(FileRevisionChooserEvent::Closed);
                                }
                            }))
                            .focus_visible(|s| {
                                s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring())
                            })
                            .child(
                                Label::new(tx.tx("Close", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            )
            .child(
                div().id("file-revision-search").p(px(spacing.two)).border_b_1().border_color(theme.hairline()).child(
                    div()
                        .on_key_down(
                            cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)),
                        )
                        .child(
                            Input::new(&self.filter_input)
                                .h(px(spacing.four + spacing.two))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .aria_label(tx.tx("Search file revisions", &[])),
                        ),
                ),
            )
            .child(
                div()
                    .id("file-revision-list")
                    .aria_label(tx.tx("File revisions", &[]))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.list_scroll)
                    .child(match &list_state {
                        Err(error) => div()
                            .id("file-revision-error")
                            .role(Role::Alert)
                            .p(px(spacing.two))
                            .child(
                                Label::new(error.clone()).text_size(px(typography.fs_small)).text_color(theme.danger()),
                            )
                            .into_any_element(),
                        Ok(None) => div()
                            .id("file-revision-loading")
                            .p(px(spacing.two))
                            .child(
                                Label::new(tx.tx("Loading…", &[]))
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                            .into_any_element(),
                        Ok(Some(())) => {
                            if visible.is_empty() {
                                div()
                                    .id("file-revision-empty")
                                    .p(px(spacing.two))
                                    .child(
                                        Label::new(tx.tx("No commits", &[]))
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_faint()),
                                    )
                                    .into_any_element()
                            } else {
                                let row_theme = theme.clone();
                                let weak = cx.entity().downgrade();
                                div()
                                    .id("file-revision-rows")
                                    .children(visible.iter().enumerate().map(move |(view, &i)| {
                                        let row = &rows[i];
                                        let theme = row_theme.clone();
                                        let tooltip =
                                            format!("{} {} {} {}", row.hash, row.date, row.author, row.summary);
                                        div()
                                            .id(("file-revision-row", i))
                                            .p(px(spacing.two))
                                            .flex()
                                            .items_center()
                                            .gap(px(spacing.two))
                                            .when(view as i64 == selected, |r| r.bg(theme.palette.bg_selected))
                                            .child(
                                                Label::new(row.hash.clone())
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink_faint())
                                                    .font_family(typography.font_mono),
                                            )
                                            .child(
                                                Label::new(row.date.clone())
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink_faint()),
                                            )
                                            .child(
                                                Label::new(row.author.clone())
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink_secondary()),
                                            )
                                            .child(Label::new(SharedString::new(tooltip)))
                                            .on_mouse_down(MouseButton::Left, {
                                                let weak = weak.clone();
                                                move |_: &MouseDownEvent, window, cx: &mut gpui_kit::App| {
                                                    weak.update(cx, |this, cx| {
                                                        this.select(view as i64, cx);
                                                        this.choose(window, cx);
                                                    })
                                                    .ok();
                                                }
                                            })
                                            .into_any_element()
                                    }))
                                    .into_any_element()
                            }
                        }
                    }),
            )
            .child(
                div()
                    .id("file-revision-details")
                    .aria_label(tx.tx("Commit message", &[]))
                    .border_t_1()
                    .border_color(theme.hairline())
                    .p(px(spacing.two))
                    .max_h(px(spacing.three * 4.0))
                    .overflow_y_scroll()
                    .child(
                        Label::new(tx.tx("Commit message", &[]))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                    .children(details.map(|(_, message)| {
                        div()
                            .id("file-revision-message")
                            .pt(px(spacing.one))
                            .child(Label::new(message).text_size(px(typography.fs_small)).text_color(theme.ink()))
                    })),
            )
    }
}

impl Render for FileRevisionChooser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        div()
            .id("file-revision-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(self.panel(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str, author: &str, summary: &str) -> Commit {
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
            email: String::new(),
            committer: String::new(),
            committer_email: String::new(),
            time_ms: 1_700_000_000_000.0,
            summary: summary.to_owned(),
            message: summary.to_owned(),
            message_truncated: false,
            refs: Vec::new(),
            commit_time_ms: 1_700_000_000_000.0,
            dashed: Vec::new(),
        }
    }

    #[test]
    fn haystack_joins_id_date_author_summary_lowercase() {
        let c = commit("abcdef1234", "Ada", "Fix Login Screen");
        let hay = haystack(&c);
        assert!(hay.contains("abcdef1234"));
        assert!(hay.contains("ada"));
        assert!(hay.contains("fix login screen"));
        assert!(!hay.contains("Login Screen"));
    }

    #[test]
    fn filter_matches_author_summary_and_id_case_insensitively() {
        let rows = [
            commit("1111111", "Ada", "Fix login"),
            commit("2222222", "Grace", "Add parser"),
            commit("3333333", "Ada", "Refactor"),
        ];
        let hays: Vec<String> = rows.iter().map(haystack).collect();
        assert_eq!(filter_positions(&hays, ""), vec![0, 1, 2]);
        assert_eq!(filter_positions(&hays, "ada"), vec![0, 2]);
        assert_eq!(filter_positions(&hays, "PARSER"), vec![1]);
        assert_eq!(filter_positions(&hays, " 111 "), vec![0]);
        assert!(filter_positions(&hays, "nothing-matches").is_empty());
    }
}
