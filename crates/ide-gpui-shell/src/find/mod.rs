//! Find in Files tool window: the FindToolWindow.tsx port. Query input with
//! case/word/regex toggles, streamed per-file results, summary, cancel, and
//! `OpenFile` events routed to the shell like the project tree's.

use crate::host::{HostHandle, MAIN_WINDOW};
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{IdeError, RequestId};
use ide_host::ops::Channel;
use ide_host::ops::search::{SearchEvent, search_start};
use ide_search::{FileMatches, SearchQuery, SearchScope, SearchSummary};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Result row height, the tree's 28px row rhythm (tree/mod.rs ROW_HEIGHT).
pub const ROW_HEIGHT: f32 = 28.0;
/// Summary strip min-height, FindToolWindow.module.css .summary (26px).
const SUMMARY_HEIGHT: f32 = 26.0;

/// The header's search option toggles, IDEA's Aa / ab / .* labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchToggle {
    Case,
    Word,
    Regex,
}

impl SearchToggle {
    /// The label IDEA shows on the toggle.
    pub fn label(self) -> &'static str {
        match self {
            Self::Case => "Aa",
            Self::Word => "ab",
            Self::Regex => ".*",
        }
    }

    pub const ALL: [Self; 3] = [Self::Case, Self::Word, Self::Regex];

    /// The accessible name, IDEA's toggle tooltips.
    pub fn aria_label(self) -> &'static str {
        match self {
            Self::Case => "Match case",
            Self::Word => "Whole words only",
            Self::Regex => "Regular expression",
        }
    }
}

/// Builds the options into a SearchQuery (project scope). Plain data logic,
/// unit-testable without a window. Matches FindInFiles.tsx buildQuery.
pub fn build_query(pattern: &str, case_sensitive: bool, whole_word: bool, is_regex: bool) -> SearchQuery {
    SearchQuery {
        pattern: pattern.to_owned(),
        is_regex,
        case_sensitive,
        whole_word,
        include: Vec::new(),
        exclude: Vec::new(),
        scope: SearchScope::Project,
        max_matches: 0,
        context: Default::default(),
        include_excluded: false,
        skip_large_files: false,
    }
}

/// One File event folded into the results, with the row data the UI renders:
/// rel_path for the group header, match count, and per-match (line, line text,
/// UTF-16 range) rows. Plain data, unit-testable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileGroup {
    pub path: PathBuf,
    pub rel_path: String,
    pub matches: Vec<MatchRow>,
}

impl FileGroup {
    pub fn from_file_matches(file: &FileMatches) -> Self {
        let matches = file
            .matches
            .iter()
            .flat_map(|line| {
                line.ranges.iter().map(|&(from, to)| MatchRow {
                    line: line.line,
                    text: line.text.clone(),
                    range: (from, to),
                })
            })
            .collect();
        Self { path: file.path.clone().into_path_buf(), rel_path: file.rel_path.clone(), matches }
    }
}

/// One match of one file, rendered as a row: 0-based line, line text, UTF-16
/// column range within `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchRow {
    pub line: u32,
    pub text: String,
    pub range: (u32, u32),
}

impl MatchRow {
    /// 1-based line number, how IDEA shows matches.
    pub fn display_line(&self) -> u32 {
        self.line + 1
    }
}

/// What a running search's outcome was, once the Done event or an error lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchOutcome {
    /// Done: `X matches in Y files`; Y counts the groups shown.
    Complete { matches: u32, files: u32 },
    /// Cancelled before Done: the rows already streamed stay, honestly labelled.
    Cancelled,
    /// The search op failed: the error message, no fake results.
    Failed(String),
}

/// Accumulator for the search event stream. Fold File events in, then Done.
/// Plain data, unit-testable against a real stream.
#[derive(Default)]
pub struct SearchResults {
    pub groups: Vec<FileGroup>,
    pub outcome: Option<SearchOutcome>,
    /// Live match count while streaming, for the header counter.
    pub running_total: u32,
}

impl SearchResults {
    pub fn push_file(&mut self, file: &FileMatches) {
        self.running_total += file.matches.iter().map(|l| l.ranges.len() as u32).sum::<u32>();
        self.groups.push(FileGroup::from_file_matches(file));
    }

    /// File events may arrive out of order across roots (search_start walks the
    /// root and each content root); group order follows arrival, like the
    /// React tree that appends streamed groups.
    pub fn complete(&mut self, summary: SearchSummary) {
        self.outcome = Some(SearchOutcome::Complete { matches: summary.matches, files: self.groups.len() as u32 });
    }

    pub fn total_matches(&self) -> u32 {
        match &self.outcome {
            Some(SearchOutcome::Complete { matches, .. }) => *matches,
            _ => self.running_total,
        }
    }
}

/// What the tool window tells the shell about; the shell opens the file at
/// the match, like the tree's OpenFile plus the position `openLocation`
/// sends in the reference (0-based line/col).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindToolWindowEvent {
    OpenFile { path: PathBuf, line: u32, col: u32 },
}

impl EventEmitter<FindToolWindowEvent> for FindToolWindow {}

/// How the running search delivers events into the UI entity: a std mpsc
/// shared with the Channel bridge, drained by a spawn on the UI side.
type EventQueue = Arc<Mutex<Vec<SearchEvent>>>;

/// Spawns `search_start` on the host runtime and forwards its Channel events
/// into `queue` (Arc<Mutex<Vec>>): the op's `Channel` is just a callback
/// (`ops::Channel::new`), and the UI side drains the queue in its executor
/// context, so events never hop through GPUI's spawn from a blocking thread.
pub fn spawn_search(
    host: &HostHandle,
    request: RequestId,
    query: SearchQuery,
    queue: EventQueue,
) -> tokio::task::JoinHandle<ide_core::IdeResult<()>> {
    let runtime = host.runtime().clone();
    let host = host.host().clone();
    runtime.spawn(async move {
        let events = queue.clone();
        let channel = Channel::new(move |event: SearchEvent| {
            events.lock().unwrap().push(event);
        });
        search_start(&host, MAIN_WINDOW, request, query, channel).await
    })
}

/// Find in Files tool window: header input + toggles, streamed results,
/// summary/cancel/error/loading states, match rows that open the file.
pub struct FindToolWindow {
    host: Arc<HostHandle>,
    theme: IslandsTheme,
    query_input: Entity<InputState>,
    case_sensitive: bool,
    whole_word: bool,
    is_regex: bool,
    running: Option<RequestId>,
    results: SearchResults,
    /// Drain task while a search runs; holds it so it is not dropped.
    _drain: Option<Task<()>>,
    focus_handle: FocusHandle,
    /// One per SearchToggle, the stripe-button focus pattern.
    toggle_focus_handles: [FocusHandle; 3],
    cancel_focus_handle: FocusHandle,
}

impl FindToolWindow {
    /// Stores a new theme and repaints; the shell calls this when settings
    /// swap the theme, so the find island follows like every other surface.
    pub fn set_theme(&mut self, theme: IslandsTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub fn new(host: Arc<HostHandle>, theme: IslandsTheme, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query_input = cx.new(|cx| InputState::new(window, cx).placeholder("Find in Files…"));
        cx.subscribe(&query_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self {
            host,
            theme,
            query_input,
            case_sensitive: false,
            whole_word: false,
            is_regex: false,
            running: None,
            results: SearchResults::default(),
            _drain: None,
            focus_handle: cx.focus_handle(),
            toggle_focus_handles: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
            cancel_focus_handle: cx.focus_handle(),
        }
    }

    fn pattern(&self, cx: &Context<Self>) -> String {
        self.query_input.read(cx).value().to_string()
    }

    /// Enter in the input (or re-run): starts a search with the current
    /// toggles, cancelling any in-flight one first, like the React run.
    fn run_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pattern = self.pattern(cx);
        if pattern.trim().is_empty() {
            // An empty pattern matches nothing the UI can show honestly; do
            // not start an op that reports every line's zero ranges.
            self.cancel_running();
            self.results = SearchResults::default();
            cx.notify();
            return;
        }
        self.cancel_running();
        self.results = SearchResults::default();
        let request = RequestId::next();
        self.running = Some(request);
        cx.notify();

        let query = build_query(&pattern, self.case_sensitive, self.whole_word, self.is_regex);
        let queue: EventQueue = Arc::default();
        let search = spawn_search(&self.host, request, query, queue.clone());
        let drain = cx.spawn_in(window, async move |this, cx| {
            let result = search.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            // Fold the drained events in on the UI side.
            let events: Vec<SearchEvent> = std::mem::take(&mut *queue.lock().unwrap());
            let _ = this.update_in(cx, move |find, _window, cx| {
                for event in events {
                    match event {
                        SearchEvent::File { file } => find.results.push_file(&file),
                        SearchEvent::Done { summary } => find.results.complete(summary),
                    }
                }
                if find.running == Some(request) {
                    find.running = None;
                    if find.results.outcome.is_none() {
                        let failed = match result {
                            Ok(()) => "search ended without a result".to_string(),
                            Err(e) => e.to_string(),
                        };
                        find.results.outcome = Some(SearchOutcome::Failed(failed));
                    }
                }
                cx.notify();
            });
        });
        self._drain = Some(drain);
    }

    /// Cancels the in-flight request through the host, honestly: the Done
    /// event then reports cancelled, the streamed rows stay.
    fn cancel_search(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.running.take() {
            self.host.host().cancel_request(request);
            self.results.outcome = Some(SearchOutcome::Cancelled);
            cx.notify();
        }
    }

    fn cancel_running(&mut self) {
        if let Some(request) = self.running.take() {
            self.host.host().cancel_request(request);
        }
    }

    fn toggle(&mut self, toggle: SearchToggle, cx: &mut Context<Self>) {
        match toggle {
            SearchToggle::Case => self.case_sensitive = !self.case_sensitive,
            SearchToggle::Word => self.whole_word = !self.whole_word,
            SearchToggle::Regex => self.is_regex = !self.is_regex,
        }
        cx.notify();
    }

    fn activate_match(&mut self, path: &std::path::Path, line: u32, col: u32, cx: &mut Context<Self>) {
        cx.emit(FindToolWindowEvent::OpenFile { path: path.to_path_buf(), line, col });
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.running.is_some() {
            self.cancel_search(cx);
        }
    }

    /// The toggle buttons row: Aa (case), ab (word), .* (regex), and Cancel
    /// while a search runs. Active toggles take the accent; rest, muted ink.
    /// Each is a tab stop with its own focus handle (the stripe button
    /// pattern), Enter/space activates, focus visible is the accent wash.
    fn toggles(&self, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        let mut row = div().flex().items_center().gap(px(spacing.one));
        for toggle in SearchToggle::ALL {
            let on = match toggle {
                SearchToggle::Case => self.case_sensitive,
                SearchToggle::Word => self.whole_word,
                SearchToggle::Regex => self.is_regex,
            };
            let focus = self.toggle_focus_handles[toggle as usize].clone();
            let mut button = div()
                .id(toggle.label())
                .role(Role::Switch)
                .aria_label(toggle.aria_label())
                .track_focus(&focus)
                .tab_index(0)
                .w(px(SUMMARY_HEIGHT))
                .h(px(SUMMARY_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius))
                .on_click(cx.listener(move |find, _: &ClickEvent, _, cx| find.toggle(toggle, cx)))
                .on_key_down(cx.listener(move |find, event: &KeyDownEvent, _, cx| {
                    if key_activates(event) {
                        find.toggle(toggle, cx);
                    }
                }))
                .child(Label::new(toggle.label()).font_family(typography.font_ui).text_size(px(typography.fs_small)));
            button = if on {
                button
                    .bg(theme.accent().hsla())
                    .text_color(theme.island().hsla())
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring().hsla()))
            } else {
                button
                    .text_color(theme.ink_muted().hsla())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()).text_color(theme.ink_secondary().hsla()))
                    .focus_visible(|s| {
                        s.bg(theme.palette.bg_stripe_hover.hsla())
                            .text_color(theme.ink().hsla())
                            .border_1()
                            .border_color(theme.focus_ring().hsla())
                    })
            };
            row = row.child(button);
        }
        if self.running.is_some() {
            let cancel_focus = self.cancel_focus_handle.clone();
            row = row.child(
                div()
                    .id("cancel-search")
                    .role(Role::Button)
                    .aria_label("Cancel search")
                    .track_focus(&cancel_focus)
                    .tab_index(0)
                    .h(px(SUMMARY_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary().hsla())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()))
                    .on_click(cx.listener(|find, _: &ClickEvent, _, cx| find.cancel_search(cx)))
                    .on_key_down(cx.listener(|find, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            find.cancel_search(cx);
                        }
                    }))
                    .focus_visible(|s| {
                        s.bg(theme.palette.bg_stripe_hover.hsla()).border_1().border_color(theme.focus_ring().hsla())
                    })
                    .child(Label::new("Cancel").font_family(typography.font_ui).text_size(px(typography.fs_small))),
            );
        }
        row
    }

    fn summary_line(&self) -> Option<String> {
        match &self.results.outcome {
            Some(SearchOutcome::Complete { matches, files }) => {
                Some(format!("{matches} match{} in {files} file{}", plural(*matches), plural(*files)))
            }
            Some(SearchOutcome::Cancelled) => Some("Cancelled".into()),
            Some(SearchOutcome::Failed(message)) => Some(format!("Search failed: {message}")),
            None if self.running.is_some() => Some("Searching…".into()),
            None => None,
        }
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id("find-header")
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .border_b_1()
            .border_color(theme.hairline().hsla())
            .child(
                div()
                    .id("find-query")
                    .flex_1()
                    .min_w_0()
                    .on_key_down(cx.listener(|find, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" {
                            find.run_search(window, cx);
                        }
                    }))
                    .child(
                        Input::new(&self.query_input)
                            .h(px(SUMMARY_HEIGHT + spacing.two))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            )
            .child(self.toggles(cx))
    }

    fn summary_row(&self) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut row = div()
            .id("find-summary")
            .flex()
            .items_center()
            .min_h(px(SUMMARY_HEIGHT))
            .px(px(spacing.two))
            .gap(px(spacing.two))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui));
        let text_color = match &self.results.outcome {
            Some(SearchOutcome::Failed(_)) => theme.danger().hsla(),
            Some(SearchOutcome::Complete { matches, files }) if *matches == 0 && *files == 0 => {
                theme.ink_faint().hsla()
            }
            _ => theme.ink_muted().hsla(),
        };
        if let Some(text) = self.summary_line() {
            row = row.text_color(text_color).child(Label::new(text));
        }
        row
    }

    /// One match row: mono line number, mono line text, accent highlight on
    /// the UTF-16 match range. Click/Enter opens the file.
    fn match_row(&self, group_idx: usize, row_idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let group = &self.results.groups[group_idx];
        let row = &group.matches[row_idx];
        let path = group.path.clone();
        let (from, to) = row.range;
        let line = row.line;
        let col = from;
        // The range is UTF-16 columns into the (possibly truncated) line
        // text; convert to char indices for slicing without inventing a
        // rendering layer that mangles multi-byte text.
        let to_char = |u16_at: u32, chars: &mut std::str::Chars<'_>| -> usize {
            let mut u16_count = 0u32;
            let mut char_at = 0usize;
            for c in chars.by_ref() {
                if u16_count >= u16_at {
                    return char_at;
                }
                u16_count += c.len_utf16() as u32;
                char_at += 1;
            }
            char_at
        };
        let mut chars = row.text.chars();
        let start_char = to_char(from, &mut chars);
        let end_char = to_char(to.saturating_sub(from), &mut chars).saturating_add(start_char);
        let text = row.text.as_str();
        let (before, rest) = text.split_at(start_char.min(text.len()));
        let (matched, after) = rest.split_at((end_char - start_char).min(rest.len()));
        div()
            .id(SharedString::from(format!("find-match-{group_idx}-{row_idx}")))
            .h(px(ROW_HEIGHT))
            .pl(px(spacing.four))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one_half))
            .overflow_hidden()
            .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()))
            .on_click(cx.listener(move |find, _: &ClickEvent, _, cx| {
                find.activate_match(&path, line, col, cx);
            }))
            .child(
                Label::new(row.display_line().to_string())
                    .id(SharedString::from(format!("find-line-no-{group_idx}-{row_idx}")))
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint().hsla()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("find-line-text-{group_idx}-{row_idx}")))
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(
                        Label::new(before.to_owned())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.ink().hsla()),
                    )
                    .child(
                        Label::new(matched.to_owned())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.accent().hsla()),
                    )
                    .child(
                        Label::new(after.to_owned())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.ink().hsla()),
                    ),
            )
    }

    fn group_rows(&self, group_idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let group = &self.results.groups[group_idx];
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(("find-group-header", group_idx))
                    .h(px(ROW_HEIGHT))
                    .pl(px(spacing.two))
                    .pr(px(spacing.two))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one_half))
                    .overflow_hidden()
                    .child(
                        Label::new(group.rel_path.clone())
                            .id(("find-group-path", group_idx))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary().hsla()),
                    )
                    .child(
                        Label::new(group.matches.len().to_string())
                            .id(("find-group-count", group_idx))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_faint().hsla()),
                    ),
            )
            .children((0..group.matches.len()).map(|row_idx| self.match_row(group_idx, row_idx, cx)))
    }
}

fn plural(n: u32) -> &'static str {
    if n == 1 { "" } else { "es" }
}

/// Enter or space activates a toggle, the stripe-button key rule.
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

impl Render for FindToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let body = if self.running.is_some() && self.results.groups.is_empty() {
            div()
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new("Searching…")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted().hsla()),
                )
                .into_any_element()
        } else if self.results.groups.is_empty() {
            let note = match &self.results.outcome {
                Some(SearchOutcome::Failed(message)) => message.clone(),
                Some(SearchOutcome::Complete { .. }) => "No matches".to_string(),
                Some(SearchOutcome::Cancelled) => "Cancelled".to_string(),
                None => "Type a query and press Enter to search the project".to_string(),
            };
            let color = match &self.results.outcome {
                Some(SearchOutcome::Failed(_)) => theme.danger().hsla(),
                _ => theme.ink_muted().hsla(),
            };
            div()
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(note).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(color),
                )
                .into_any_element()
        } else {
            div()
                .id("find-results")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children((0..self.results.groups.len()).map(|idx| self.group_rows(idx, cx)))
                .into_any_element()
        };
        div()
            .id("find-tool-window")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island().hsla())
            .child(self.header(cx))
            .child(self.summary_row())
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FileGroup, HostHandle, MatchRow, SearchOutcome, SearchResults, SearchToggle, build_query, spawn_search,
    };
    use ide_core::RequestId;
    use ide_host::ops::search::SearchEvent;
    use ide_search::{FileMatches, LineMatch, SearchScope, SearchSummary};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    fn temp_project() -> (tempfile::TempDir, std::path::PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src").join("a.rs"), "fn alpha() {}\nfn beta() {}\nfn alpha() {}\n").unwrap();
        std::fs::write(root.join("b.txt"), "alpha beta\n").unwrap();
        (base, root)
    }

    fn open_host(root: &std::path::Path) -> HostHandle {
        let base = tempfile::tempdir().unwrap();
        let host = HostHandle::new(base.path()).unwrap();
        // Keep the tempdir alive with the host's base directory: a TempDir
        // dropping here would delete the host's config/data dirs.
        std::mem::forget(base);
        host.runtime().block_on(host.open_project(root.to_path_buf())).unwrap();
        host
    }

    #[test]
    fn build_query_maps_the_toggle_state_and_defaults_to_project_scope() {
        let query = build_query("alpha", true, false, true);
        assert_eq!(query.pattern, "alpha");
        assert!(query.case_sensitive);
        assert!(!query.whole_word);
        assert!(query.is_regex);
        assert!(matches!(query.scope, SearchScope::Project));
        assert_eq!(query.max_matches, 0, "0 means the backend's 10 000 default");

        let plain = build_query("beta", false, false, false);
        assert!(!plain.case_sensitive && !plain.whole_word && !plain.is_regex);
    }

    #[test]
    fn toggle_labels_match_idea() {
        assert_eq!(SearchToggle::Case.label(), "Aa");
        assert_eq!(SearchToggle::Word.label(), "ab");
        assert_eq!(SearchToggle::Regex.label(), ".*");
    }

    #[test]
    fn match_rows_carry_1_based_display_lines() {
        let row = MatchRow { line: 0, text: "fn alpha() {}".into(), range: (3, 8) };
        assert_eq!(row.display_line(), 1);
    }

    #[test]
    fn file_group_folds_line_matches_into_one_row_per_utf16_range() {
        let file = FileMatches {
            path: PathBuf::from("/p/src/a.rs").into(),
            rel_path: "src/a.rs".into(),
            matches: vec![
                LineMatch { line: 0, text: "fn alpha() {}".into(), ranges: vec![(3, 8)], text_offset: 0 },
                LineMatch { line: 2, text: "fn alpha() {}".into(), ranges: vec![(3, 8)], text_offset: 0 },
            ],
        };
        let group = FileGroup::from_file_matches(&file);
        assert_eq!(group.rel_path, "src/a.rs");
        assert_eq!(group.matches.len(), 2);
        assert_eq!(group.matches[1].line, 2);
    }

    #[test]
    fn search_results_accumulate_files_and_the_summary_completes_them() {
        let mut results = SearchResults::default();
        let file = FileMatches {
            path: PathBuf::from("/p/src/a.rs").into(),
            rel_path: "src/a.rs".into(),
            matches: vec![LineMatch {
                line: 0,
                text: "fn alpha() {}".into(),
                ranges: vec![(3, 8), (3, 8)],
                text_offset: 0,
            }],
        };
        results.push_file(&file);
        assert_eq!(results.running_total, 2, "two ranges on one line are two matches");
        assert_eq!(results.total_matches(), 2, "while streaming the live count shows");

        results.complete(SearchSummary { files: 1, matches: 2, ..Default::default() });
        assert_eq!(
            results.outcome,
            Some(SearchOutcome::Complete { matches: 2, files: 1 }),
            "files is the group count, the summary's file count is per-walk"
        );
        assert_eq!(results.total_matches(), 2);
    }

    #[test]
    fn streaming_search_against_a_real_project_reports_matches_and_the_summary() {
        let (base, root) = temp_project();
        let host = open_host(&root);
        let query = build_query("alpha", false, false, false);
        let queue: Arc<Mutex<Vec<SearchEvent>>> = Arc::default();
        let request = RequestId::next();
        let search = spawn_search(&host, request, query, queue.clone());
        host.runtime()
            .block_on(async { tokio::time::timeout(Duration::from_secs(30), search).await })
            .expect("search timed out")
            .expect("search task panicked")
            .expect("search op failed");

        let events: Vec<SearchEvent> = std::mem::take(&mut *queue.lock().unwrap());
        let done = events.iter().any(|e| matches!(e, SearchEvent::Done { .. }));
        assert!(done, "the stream ends with Done");

        let mut results = SearchResults::default();
        for event in events {
            match event {
                SearchEvent::File { file } => results.push_file(&file),
                SearchEvent::Done { summary } => {
                    assert!(summary.matches >= 3, "alpha appears 3 times, got {}", summary.matches);
                    results.complete(summary);
                }
            }
        }
        let paths: Vec<&str> = results.groups.iter().map(|g| g.rel_path.as_str()).collect();
        assert!(paths.contains(&"src/a.rs"), "got {paths:?}");
        assert!(paths.contains(&"b.txt"), "got {paths:?}");
        assert!(results.total_matches() >= 3);

        host.shutdown();
        drop(base);
    }

    #[test]
    fn cancel_stops_a_running_search_and_the_stream_reports_cancelled() {
        let (base, root) = temp_project();
        let host = open_host(&root);
        let query = build_query("alpha", false, false, false);
        let queue: Arc<Mutex<Vec<SearchEvent>>> = Arc::default();
        let request = RequestId::next();
        let search = spawn_search(&host, request, query, queue.clone());
        // Cancel while the search is in flight: the host's cancel_request
        // flips the token; the op then ends its walk early.
        host.host().cancel_request(request);
        host.runtime()
            .block_on(async { tokio::time::timeout(Duration::from_secs(30), search).await })
            .expect("search timed out")
            .expect("search task panicked")
            .expect("search op failed");

        let events: Vec<SearchEvent> = std::mem::take(&mut *queue.lock().unwrap());
        let done = events
            .iter()
            .find_map(|e| match e {
                SearchEvent::Done { summary } => Some(summary),
                _ => None,
            })
            .expect("Done still arrives after a cancel");
        assert!(done.cancelled, "summary reports the cancellation honestly, got {done:?}");

        host.shutdown();
        drop(base);
    }

    #[test]
    fn an_empty_pattern_search_reports_no_matches_honestly() {
        let (base, root) = temp_project();
        let host = open_host(&root);
        let query = build_query("", false, false, false);
        let queue: Arc<Mutex<Vec<SearchEvent>>> = Arc::default();
        let request = RequestId::next();
        let search = spawn_search(&host, request, query, queue.clone());
        host.runtime()
            .block_on(async { tokio::time::timeout(Duration::from_secs(30), search).await })
            .expect("search timed out")
            .expect("search task panicked")
            .expect("search op failed");
        let events: Vec<SearchEvent> = std::mem::take(&mut *queue.lock().unwrap());
        let done = events
            .iter()
            .find_map(|e| match e {
                SearchEvent::Done { summary } => Some(summary),
                _ => None,
            })
            .expect("Done");
        assert_eq!(done.matches, 0, "an empty pattern matches nothing");

        host.shutdown();
        drop(base);
    }
}
