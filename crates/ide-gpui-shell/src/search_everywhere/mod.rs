//! Search Everywhere overlay: the first-version port of the React
//! `SearchEverywhere.tsx` ("navigate.searchEverywhere", Shift Shift). One
//! query input, project text search streamed through the same host op Find
//! uses, match rows the arrow keys walk and Enter opens. No tabs, filters
//! or preview in v1.

use crate::find::{ROW_HEIGHT, SearchOutcome, SearchResults, build_query, spawn_search};
use crate::host::HostHandle;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{IdeError, RequestId};
use ide_host::ops::search::SearchEvent;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Panel size, the React SE_MIN_WIDTH/SE_MIN_HEIGHT ballpark for v1.
const PANEL_WIDTH: f32 = 560.0;
const PANEL_HEIGHT: f32 = 360.0;
const INPUT_HEIGHT: f32 = 26.0;
/// How long a second Shift stays remembered, IDEA's double-tap window. Only
/// the timeout's expiry is checked per key event, no wall clock in tests.
const DOUBLE_SHIFT_WINDOW: Duration = Duration::from_millis(700);

/// What the overlay tells the shell about; both close it, Accepted also
/// routes the open like FindToolWindowEvent::OpenFile does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchEverywhereEvent {
    /// Enter on a selected match, 0-based position for goto_position.
    Accepted { path: PathBuf, line: u32, col: u32 },
    /// Escape or the scrim.
    Closed,
}

impl EventEmitter<SearchEverywhereEvent> for SearchEverywhereOverlay {}

/// Two consecutive Shift presses open the overlay, SearchEverywhere.tsx's
/// "Shift Shift" binding. A bare modifier press arrives as a ModifiersChanged
/// event (no key-down), so the detector watches the shift flag's transitions:
/// false -> true is one press. Any key-down in between resets; a 700ms window
/// tightens the gesture. Plain data, unit-testable.
#[derive(Default)]
pub struct DoubleShift {
    shift_down: bool,
    last_press: Option<std::time::Instant>,
}

impl DoubleShift {
    /// One key-down; bare Shift has no key-down, so only the reset matters.
    pub fn key_down(&mut self, key: &str, _now: std::time::Instant) -> bool {
        if key != "shift" {
            self.last_press = None;
        }
        false
    }

    /// Feed one ModifiersChanged transition; true when the second press lands
    /// inside the window.
    pub fn modifiers_changed(&mut self, shift: bool, now: std::time::Instant) -> bool {
        if !shift {
            self.shift_down = false;
            return false;
        }
        let in_window =
            !self.shift_down && self.last_press.is_some_and(|t| now.duration_since(t) <= DOUBLE_SHIFT_WINDOW);
        self.shift_down = true;
        if in_window {
            self.last_press = None;
        } else {
            self.last_press = Some(now);
        }
        in_window
    }
}

/// What the shell tells the overlay to run; the search op runs on the host
/// runtime, the UI folds events in its own executor, find/mod.rs pattern.
pub fn search_query(pattern: &str) -> ide_search::SearchQuery {
    build_query(pattern, false, false, false)
}

pub struct SearchEverywhereOverlay {
    host: Arc<HostHandle>,
    theme: IslandsTheme,
    query_input: Entity<InputState>,
    running: Option<RequestId>,
    results: SearchResults,
    /// Flat row list rendered below the input: file, line, matched text.
    rows: Vec<SearchRow>,
    selected: usize,
    /// The in-flight drain task, kept so it is not dropped.
    _drain: Option<Task<()>>,
    focus_handle: FocusHandle,
}

/// One result row: the file it came from plus the match itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchRow {
    pub path: PathBuf,
    pub rel_path: String,
    /// 0-based line and UTF-16 column of the match.
    pub line: u32,
    pub col: u32,
    pub text: String,
}

/// Rebuilds the flat row list from folded results, keeping `results` as the
/// only source of truth (SearchEverywhere.tsx buildRows v1 equivalent).
pub fn collect_rows(results: &SearchResults) -> Vec<SearchRow> {
    results
        .groups
        .iter()
        .flat_map(|group| {
            group.matches.iter().map(|m| SearchRow {
                path: group.path.clone(),
                rel_path: group.rel_path.clone(),
                line: m.line,
                col: m.range.0,
                text: m.text.clone(),
            })
        })
        .collect()
}

/// Fold a drained SearchEvent stream into results, find/mod.rs accumulator.
pub fn fold_events(results: &mut SearchResults, events: Vec<SearchEvent>) {
    for event in events {
        match event {
            SearchEvent::File { file } => results.push_file(&file),
            SearchEvent::Done { summary } => results.complete(summary),
        }
    }
}

impl SearchEverywhereOverlay {
    pub fn new(host: Arc<HostHandle>, theme: IslandsTheme, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query_input = cx.new(|cx| InputState::new(window, cx).placeholder("Type to search across the project"));
        cx.subscribe(&query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.on_query_change(cx);
            }
        })
        .detach();
        Self {
            host,
            theme,
            query_input,
            running: None,
            results: SearchResults::default(),
            rows: Vec::new(),
            selected: 0,
            _drain: None,
            focus_handle: cx.focus_handle(),
        }
    }

    fn pattern(&self, cx: &Context<Self>) -> String {
        self.query_input.read(cx).value().to_string()
    }

    /// Non-empty queries start a search, SearchEverywhere.tsx's live query
    /// run; an emptied field clears everything honestly.
    fn on_query_change(&mut self, cx: &mut Context<Self>) {
        let pattern = self.pattern(cx);
        if pattern.trim().is_empty() {
            self.cancel_running();
            self.results = SearchResults::default();
            self.rows = Vec::new();
            self.selected = 0;
            cx.notify();
            return;
        }
        self.run_search(&pattern, cx);
    }

    fn run_search(&mut self, pattern: &str, cx: &mut Context<Self>) {
        self.cancel_running();
        self.results = SearchResults::default();
        self.rows = Vec::new();
        self.selected = 0;
        let request = RequestId::next();
        self.running = Some(request);
        cx.notify();

        let query = search_query(pattern);
        let queue: Arc<Mutex<Vec<SearchEvent>>> = Arc::default();
        let search = spawn_search(&self.host, request, query, queue.clone());
        let drain = cx.spawn(async move |this, cx| {
            let result = search.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            // The stream is already fully queued here; take it into the update.
            let events: Vec<SearchEvent> = std::mem::take(&mut *queue.lock().unwrap());
            let _ = this.update(cx, move |this: &mut Self, cx| {
                this.fold_drained(request, result, events, cx);
            });
        });
        self._drain = Some(drain);
    }

    fn fold_drained(
        &mut self,
        request: RequestId,
        result: ide_core::IdeResult<()>,
        events: Vec<SearchEvent>,
        cx: &mut Context<Self>,
    ) {
        if self.running != Some(request) {
            return;
        }
        self.running = None;
        fold_events(&mut self.results, events);
        if self.results.outcome.is_none() {
            let failed = match result {
                Ok(()) => "search ended without a result".to_string(),
                Err(e) => e.to_string(),
            };
            self.results.outcome = Some(SearchOutcome::Failed(failed));
        }
        self.rows = collect_rows(&self.results);
        if self.selected >= self.rows.len() {
            self.selected = self.rows.len().saturating_sub(1);
        }
        cx.notify();
    }

    fn cancel_running(&mut self) {
        if let Some(request) = self.running.take() {
            self.host.host().cancel_request(request);
        }
    }

    fn move_selection(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let next = if forward { (self.selected + 1).min(self.rows.len() - 1) } else { self.selected.saturating_sub(1) };
        self.selected = next;
        cx.notify();
    }

    fn accept(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(self.selected) {
            cx.emit(SearchEverywhereEvent::Accepted { path: row.path.clone(), line: row.line, col: row.col });
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_ref() {
            "escape" => cx.emit(SearchEverywhereEvent::Closed),
            "up" | "down" => {
                self.move_selection(event.keystroke.key == "down", cx);
                cx.stop_propagation();
            }
            "enter" => {
                self.accept(window, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    /// Focuses the input on open, SearchEverywhere.tsx's autofocus.
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query_input.update(cx, |state, cx| state.focus(window, cx));
    }

    pub fn set_theme(&mut self, theme: IslandsTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    fn note(&self) -> Option<&str> {
        if self.running.is_some() {
            return Some("Searching…");
        }
        match &self.results.outcome {
            Some(SearchOutcome::Failed(message)) => Some(message.as_str()),
            Some(_) if self.rows.is_empty() => Some("No matches"),
            // Never searched: the query field is empty, SearchEverywhere.tsx's
            // prompt.
            None => Some("Type to search across the project"),
            _ => None,
        }
    }

    fn row(&self, idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let row = &self.rows[idx];
        let mut el = div()
            .id(SharedString::from(format!("se-row-{idx}")))
            .h(px(ROW_HEIGHT))
            .pl(px(spacing.two))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .overflow_hidden()
            .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = idx;
                cx.emit(SearchEverywhereEvent::Accepted {
                    path: this.rows[idx].path.clone(),
                    line: this.rows[idx].line,
                    col: this.rows[idx].col,
                });
            }));
        if idx == self.selected {
            el = el.bg(theme.selection_wash().hsla());
        }
        el.child(
            // File, 1-based line, matched text: the reference row's three parts.
            div()
                .id(SharedString::from(format!("se-row-text-{idx}")))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(spacing.one_half))
                .overflow_hidden()
                .child(
                    Label::new(row.rel_path.clone())
                        .id(SharedString::from(format!("se-row-path-{idx}")))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary().hsla()),
                )
                .child(
                    Label::new((row.line + 1).to_string())
                        .id(SharedString::from(format!("se-row-line-{idx}")))
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint().hsla()),
                )
                .child(
                    Label::new(row.text.trim())
                        .id(SharedString::from(format!("se-row-match-{idx}")))
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink().hsla()),
                ),
        )
    }

    fn panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let error = matches!(&self.results.outcome, Some(SearchOutcome::Failed(_)));
        let mut body = if self.rows.is_empty() {
            let note = self.note().expect("note is Some when no rows render").to_owned();
            let color = if error { theme.danger().hsla() } else { theme.ink_muted().hsla() };
            div()
                .id("se-placeholder")
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(note).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(color),
                )
                .into_any_element()
        } else {
            div()
                .id("se-results")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children((0..self.rows.len()).map(|idx| self.row(idx, cx)))
                .into_any_element()
        };
        // Running indicator while events stream into a filled list; the
        // empty-list placeholder already carries the note.
        if self.running.is_some() && !self.rows.is_empty() {
            body = div()
                .id("se-body")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("se-searching")
                        .h(px(spacing.four))
                        .flex()
                        .items_center()
                        .px(px(spacing.two))
                        .border_b_1()
                        .border_color(theme.hairline().hsla())
                        .child(
                            Label::new("Searching…")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted().hsla()),
                        ),
                )
                .child(body)
                .into_any_element();
        }
        div()
            .id("se-panel")
            .w(px(PANEL_WIDTH))
            .h(px(PANEL_HEIGHT))
            .flex()
            .flex_col()
            .bg(theme.island().hsla())
            .border_1()
            .border_color(theme.hairline().hsla())
            .rounded(px(IslandsTheme::RADIUS.island))
            .overflow_hidden()
            .shadow_lg()
            .child(
                div().id("se-input-row").p(px(spacing.two)).border_b_1().border_color(theme.hairline().hsla()).child(
                    Input::new(&self.query_input)
                        .h(px(INPUT_HEIGHT))
                        .bordered(true)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui)),
                ),
            )
            .child(body)
    }
}

impl Render for SearchEverywhereOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        // Frame scrim, centered panel, the goto dialog's overlay pattern.
        // Escape/arrows/enter are claimed here so the workbench never sees
        // them while the dialog is up, SearchEverywhere.tsx's key claiming.
        div()
            .id("se-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key(event, window, cx);
            }))
            .size_full()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(IslandsTheme::SPACING.four))
            .bg(theme.frame().hsla().opacity(0.5))
            .child(self.panel(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{DoubleShift, SearchRow, collect_rows, fold_events, search_query};
    use crate::find::SearchOutcome;
    use crate::find::SearchResults;
    use ide_host::ops::search::SearchEvent;
    use ide_search::{FileMatches, LineMatch, SearchScope, SearchSummary};
    use std::path::PathBuf;
    use std::time::Instant;

    fn file_event(rel: &str, line: u32, text: &str) -> SearchEvent {
        SearchEvent::File {
            file: FileMatches {
                path: PathBuf::from("/p").join(rel).into(),
                rel_path: rel.into(),
                matches: vec![LineMatch { line, text: text.into(), ranges: vec![(3, 8)], text_offset: 0 }],
            },
        }
    }

    #[test]
    fn double_shift_opens_after_two_presses_and_resets_on_any_key_down() {
        let mut d = DoubleShift::default();
        let now = Instant::now();
        assert!(!d.modifiers_changed(true, now), "one press is not the gesture yet");
        assert!(!d.modifiers_changed(false, now), "release is nothing");
        assert!(d.modifiers_changed(true, now), "two presses in a row open");
        assert!(!d.modifiers_changed(false, now));

        // Press, release, then a key-down in between resets, so the next
        // press starts over.
        assert!(!d.modifiers_changed(true, now));
        assert!(!d.modifiers_changed(false, now), "release");
        assert!(!d.key_down("a", now), "any key-down resets");
        assert!(!d.modifiers_changed(true, now), "press after a reset is a first press");
        assert!(!d.modifiers_changed(false, now), "release");
        assert!(d.modifiers_changed(true, now));
    }

    #[test]
    fn double_shift_window_expires() {
        let mut d = DoubleShift::default();
        let now = Instant::now();
        assert!(!d.modifiers_changed(true, now));
        assert!(!d.modifiers_changed(false, now));
        let later = now + super::DOUBLE_SHIFT_WINDOW + std::time::Duration::from_millis(1);
        assert!(!d.modifiers_changed(true, later), "too late is a fresh first press");
        assert!(!d.modifiers_changed(false, later));
        assert!(d.modifiers_changed(true, later));
    }

    #[test]
    fn holding_shift_through_repeats_is_not_a_double_press() {
        let mut d = DoubleShift::default();
        let now = Instant::now();
        assert!(!d.modifiers_changed(true, now));
        // Still held: no false -> true transition, so no second press.
        assert!(!d.modifiers_changed(true, now));
        assert!(!d.modifiers_changed(true, now));
    }

    #[test]
    fn folding_a_stream_builds_rows_with_positions_and_the_summary() {
        let mut results = SearchResults::default();
        let events = vec![
            file_event("src/a.rs", 0, "fn alpha() {}"),
            file_event("b.txt", 4, "alpha beta"),
            SearchEvent::Done { summary: SearchSummary { files: 2, matches: 2, ..Default::default() } },
        ];
        fold_events(&mut results, events);
        assert_eq!(results.outcome, Some(SearchOutcome::Complete { matches: 2, files: 2 }));

        let rows: Vec<SearchRow> = collect_rows(&results);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].rel_path, "src/a.rs");
        assert_eq!(rows[0].line, 0);
        assert_eq!(rows[0].col, 3);
        assert_eq!(rows[1].rel_path, "b.txt");
        assert_eq!(rows[1].line, 4);
    }

    #[test]
    fn query_is_plain_text_project_scoped() {
        let query = search_query("alpha");
        assert_eq!(query.pattern, "alpha");
        assert!(!query.is_regex && !query.case_sensitive && !query.whole_word);
        assert!(matches!(query.scope, SearchScope::Project));
    }
}
