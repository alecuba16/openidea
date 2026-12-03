//! Search Everywhere overlay: the port of the React
//! `SearchEverywhere.tsx` ("navigate.searchEverywhere", Shift Shift). One
//! query input, the host nav ops `find_files` / `find_symbols` and the
//! project text search streamed through the same host op Find uses, grouped
//! Files / Symbols / In files like the reference's sections. Match rows the
//! arrow keys walk and Enter opens. No tabs, filters or preview in v1.

use crate::find::{ROW_HEIGHT, SearchOutcome, SearchResults, build_query, spawn_search};
use crate::host::HostHandle;
use crate::host::MAIN_WINDOW;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{IdeError, RequestId, SymbolKind};
use ide_host::ops::nav::{find_files, find_symbols, recent_files};
use ide_host::ops::search::SearchEvent;
use ide_index::{SymbolFilter, SymbolMatch};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Panel size, the React SE_MIN_WIDTH/SE_MIN_HEIGHT ballpark for v1.
/// How many nav rows each group asks the host for, the reference's section
/// caps: files first, symbols fewer, SearchEverywhere.tsx limits.
const FILE_LIMIT: u32 = 50;
const SYMBOL_LIMIT: u32 = 20;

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

/// Spawns `nav::find_files` on the host runtime, find/mod.rs spawn pattern:
/// the nav ops take no RequestId, so the caller drops stale results by
/// comparing the query string at fold time.
pub fn spawn_find_files(
    host: &HostHandle,
    query: String,
) -> tokio::task::JoinHandle<ide_core::IdeResult<Vec<ide_index::FileMatch>>> {
    let runtime = host.runtime().clone();
    let host = host.host().clone();
    runtime.spawn(async move { find_files(&host, MAIN_WINDOW, query, FILE_LIMIT).await })
}

/// Spawns `nav::find_symbols` the same way. SymbolFilter::All: the overlay
/// has no kind tabs in v1, SearchEverywhere.tsx's plain symbol section.
pub fn spawn_find_symbols(
    host: &HostHandle,
    query: String,
) -> tokio::task::JoinHandle<ide_core::IdeResult<Vec<SymbolMatch>>> {
    let runtime = host.runtime().clone();
    let host = host.host().clone();
    runtime.spawn(async move { find_symbols(&host, MAIN_WINDOW, query, SymbolFilter::All, SYMBOL_LIMIT).await })
}

/// Spawns `nav::recent_files` for the emptied query, the reference's `recent`
/// section: the index already bounds the list, no limit asked.
pub fn spawn_recent_files(host: &HostHandle) -> tokio::task::JoinHandle<ide_core::IdeResult<Vec<ide_core::IpcPath>>> {
    let runtime = host.runtime().clone();
    let host = host.host().clone();
    runtime.spawn(async move { recent_files(&host, MAIN_WINDOW) })
}

pub struct SearchEverywhereOverlay {
    host: Arc<HostHandle>,
    theme: IslandsTheme,
    query_input: Entity<InputState>,
    /// The query the three running lookups belong to; nav ops carry no
    /// RequestId, so stale folds are dropped by comparing this.
    live_query: String,
    running: Option<RequestId>,
    nav_running: u8,
    file_rows: Result<Vec<FileRow>, String>,
    symbol_rows: Result<Vec<SymbolRow>, String>,
    results: SearchResults,
    /// Flat row list rendered below the input: file, line, matched text.
    rows: Vec<FlatRow>,
    /// Honest states of the groups that stayed out of the list.
    notes: Vec<String>,
    selected: usize,
    /// The in-flight recents lookup behind an emptied query.
    recents_running: bool,
    /// The field is empty, SearchEverywhere.tsx's empty-query state: only the
    /// Files group renders, fed by nav::recent_files.
    recents_mode: bool,
    /// The in-flight drain tasks, kept so they are not dropped.
    _drains: Vec<Task<()>>,
    focus_handle: FocusHandle,
}

/// One content-result row: the file it came from plus the match itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchRow {
    pub path: PathBuf,
    pub rel_path: String,
    /// 0-based line and UTF-16 column of the match.
    pub line: u32,
    pub col: u32,
    pub text: String,
}

/// One nav file row, nav::find_files: opens at 0/0, no position in the match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub path: PathBuf,
    pub rel_path: String,
}

/// One nav symbol row, nav::find_symbols: range.start is the position Enter
/// opens at, exactly what the match carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolRow {
    pub path: PathBuf,
    pub rel_path: String,
    pub name: String,
    pub kind: SymbolKind,
    pub line: u32,
    pub col: u32,
}

/// The flat list below the input: group headers and rows in between, the
/// reference's sections rendered one after another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlatRow {
    Header(&'static str),
    File(FileRow),
    Symbol(SymbolRow),
    Content(SearchRow),
}

impl FlatRow {
    pub fn is_header(&self) -> bool {
        matches!(self, FlatRow::Header(_))
    }
}

/// One drained nav lookup: the op result tagged with the group it feeds.
#[derive(Debug)]
enum NavOutcome {
    Files(ide_core::IdeResult<Vec<ide_index::FileMatch>>),
    Symbols(ide_core::IdeResult<Vec<SymbolMatch>>),
}

/// Builds the flat list: a header whenever a group has rows, then its rows.
/// Empty and error groups stay out of the list; `notes` gets their honest
/// state. Plain data, unit-testable.
pub fn build_flat_rows(
    files: &Result<Vec<FileRow>, String>,
    symbols: &Result<Vec<SymbolRow>, String>,
    content: &[SearchRow],
    notes: &mut Vec<String>,
) -> Vec<FlatRow> {
    let mut out = Vec::new();
    match files {
        Ok(rows) if !rows.is_empty() => {
            out.push(FlatRow::Header("Files"));
            out.extend(rows.iter().cloned().map(FlatRow::File));
        }
        Ok(_) => notes.push("Files: no files".to_owned()),
        Err(e) => notes.push(format!("Files: {e}")),
    }
    match symbols {
        Ok(rows) if !rows.is_empty() => {
            out.push(FlatRow::Header("Symbols"));
            out.extend(rows.iter().cloned().map(FlatRow::Symbol));
        }
        Ok(_) => notes.push("Symbols: no symbols".to_owned()),
        Err(e) => notes.push(format!("Symbols: {e}")),
    }
    if !content.is_empty() {
        out.push(FlatRow::Header("In files"));
        out.extend(content.iter().cloned().map(FlatRow::Content));
    }
    out
}

/// The kind text a symbol row carries before its name: the reference renders
/// a SymbolBadge icon (ui/symbolKind badgeKind), icons the port does not
/// have, so the kind's short name goes in, badgeKind's mapping kept where it
/// changes the word (typeAlias -> type and friends). Plain data, unit-testable.
pub fn kind_label(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::File => "file",
        SymbolKind::Module => "module",
        SymbolKind::Namespace => "namespace",
        SymbolKind::Package => "package",
        SymbolKind::Class => "class",
        SymbolKind::Interface => "interface",
        SymbolKind::Struct => "struct",
        SymbolKind::Enum => "enum",
        SymbolKind::EnumMember => "constant",
        SymbolKind::Trait => "trait",
        SymbolKind::Function | SymbolKind::Macro | SymbolKind::Operator => "func",
        SymbolKind::Method => "method",
        SymbolKind::Constructor => "constructor",
        SymbolKind::Field => "field",
        SymbolKind::Property | SymbolKind::Event | SymbolKind::Key => "property",
        SymbolKind::Variable => "variable",
        SymbolKind::Constant => "constant",
        // badgeKind's type bucket: typeAlias and typeParameter both read "type".
        SymbolKind::TypeParameter | SymbolKind::TypeAlias => "type",
        SymbolKind::Widget => "widget",
        SymbolKind::Unknown => "text",
    }
}

/// Folds nav::find_files results into rows; None means the fold is stale
/// (a newer query ran since) and the caller keeps the current list.
pub fn fold_file_matches(query: &str, live: &str, matches: Vec<ide_index::FileMatch>) -> Option<Vec<FileRow>> {
    (query == live)
        .then(|| matches.into_iter().map(|m| FileRow { path: m.path.into_path_buf(), rel_path: m.rel_path }).collect())
}

/// Folds nav::find_symbols results into rows; same stale drop by query.
pub fn fold_symbol_matches(query: &str, live: &str, matches: Vec<SymbolMatch>) -> Option<Vec<SymbolRow>> {
    (query == live).then(|| {
        matches
            .into_iter()
            .map(|m| SymbolRow {
                path: m.path.into_path_buf(),
                rel_path: m.rel_path,
                line: m.range.start.line,
                col: m.range.start.col,
                name: m.name,
                kind: m.kind,
            })
            .collect()
    })
}

/// Folds nav::recent_files into rows for the emptied query: the index hands
/// absolute paths, so rel_path is the tail after the last root-separator the
/// project knows, virtual URIs kept whole. `root` is the project root, what
/// nav::recent_files' caller gets from `host.project(window).root`.
/// Plain data, unit-testable.
pub fn fold_recent_files(root: &std::path::Path, paths: Vec<ide_core::IpcPath>) -> Vec<FileRow> {
    paths
        .into_iter()
        .map(|p| {
            let path = p.into_path_buf();
            let rel_path = path
                .to_str()
                .filter(|s| ide_core::text::is_virtual_uri(s))
                .map(str::to_owned)
                .or_else(|| path.strip_prefix(root).ok().map(|r| r.to_string_lossy().into_owned()))
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            FileRow { path, rel_path }
        })
        .collect()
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
            live_query: String::new(),
            running: None,
            nav_running: 0,
            file_rows: Ok(Vec::new()),
            symbol_rows: Ok(Vec::new()),
            results: SearchResults::default(),
            rows: Vec::new(),
            notes: Vec::new(),
            selected: 0,
            recents_running: false,
            recents_mode: true,
            _drains: Vec::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    fn pattern(&self, cx: &Context<Self>) -> String {
        self.query_input.read(cx).value().to_string()
    }

    /// Non-empty queries start a search, SearchEverywhere.tsx's live query
    /// run; an emptied field flips to the reference's empty-query state: only
    /// recent files listed under Files, everything else cleared.
    fn on_query_change(&mut self, cx: &mut Context<Self>) {
        let pattern = self.pattern(cx);
        if pattern.trim().is_empty() {
            self.show_recents(cx);
            return;
        }
        self.run_search(&pattern, cx);
    }

    /// The emptied query's state, SearchEverywhere.tsx's `recent` section:
    /// nav::recent_files feeds the Files group, symbols and content stay out.
    fn show_recents(&mut self, cx: &mut Context<Self>) {
        self.cancel_running();
        self.results = SearchResults::default();
        self.symbol_rows = Ok(Vec::new());
        self.live_query = String::new();
        self.recents_mode = true;
        self.recents_running = true;
        self.rebuild_rows();
        cx.notify();

        let root = self.host.host().project(MAIN_WINDOW).map(|p| p.root.clone()).unwrap_or_default();
        let spawn = spawn_recent_files(&self.host);
        let drain = cx.spawn(async move |this, cx| {
            let result = spawn.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |this: &mut Self, cx| {
                this.recents_running = false;
                // A query arrived while the lookup ran: it owns the list now.
                if !this.pattern(cx).trim().is_empty() {
                    return;
                }
                this.file_rows = result.map(|paths| fold_recent_files(&root, paths)).map_err(|e| e.to_string());
                this.rebuild_rows();
                cx.notify();
            });
        });
        self._drains.push(drain);
    }

    fn run_search(&mut self, pattern: &str, cx: &mut Context<Self>) {
        self.cancel_running();
        self.results = SearchResults::default();
        self.recents_running = false;
        self.recents_mode = false;
        self.file_rows = Ok(Vec::new());
        self.symbol_rows = Ok(Vec::new());
        self.live_query = pattern.to_owned();
        self.nav_running = 2;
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
        self._drains.push(drain);

        // Files and Symbols, SearchEverywhere.tsx's nav sections: same query,
        // own spawn, results dropped at fold time when a newer query ran.
        let pattern = self.live_query.clone();
        let spawn = spawn_find_files(&self.host, pattern.clone());
        let drain = cx.spawn(async move |this, cx| {
            let result = spawn.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |this: &mut Self, cx| {
                this.fold_nav(NavOutcome::Files(result), pattern, cx);
            });
        });
        self._drains.push(drain);

        let pattern = self.live_query.clone();
        let spawn = spawn_find_symbols(&self.host, pattern.clone());
        let drain = cx.spawn(async move |this, cx| {
            let result = spawn.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |this: &mut Self, cx| {
                this.fold_nav(NavOutcome::Symbols(result), pattern, cx);
            });
        });
        self._drains.push(drain);
    }

    fn fold_nav(&mut self, outcome: NavOutcome, query: String, cx: &mut Context<Self>) {
        self.nav_running = self.nav_running.saturating_sub(1);
        // Stale fold: a newer query already ran, drop the result instead of
        // overwriting what belongs to the live query.
        let stale = query != self.live_query;
        match outcome {
            NavOutcome::Files(Ok(v)) if !stale => {
                self.file_rows = Ok(fold_file_matches(&query, &self.live_query, v).unwrap_or_default());
            }
            NavOutcome::Symbols(Ok(v)) if !stale => {
                self.symbol_rows = Ok(fold_symbol_matches(&query, &self.live_query, v).unwrap_or_default());
            }
            NavOutcome::Files(Ok(_)) | NavOutcome::Symbols(Ok(_)) => {}
            NavOutcome::Files(Err(e)) => self.file_rows = Err(e.to_string()),
            NavOutcome::Symbols(Err(e)) => self.symbol_rows = Err(e.to_string()),
        }
        self.rebuild_rows();
        cx.notify();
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
        self.rebuild_rows();
        cx.notify();
    }

    /// Rebuilds the flat list from the folded state and clamps the selection.
    fn rebuild_rows(&mut self) {
        let mut notes = Vec::new();
        let content = collect_rows(&self.results);
        self.rows = build_flat_rows(&self.file_rows, &self.symbol_rows, &content, &mut notes);
        self.notes = notes;
        if self.selected >= self.rows.len() {
            self.selected = self.rows.len().saturating_sub(1);
        }
        // The flat list starts with the Files header, so a clamped or reset
        // index can rest on a header; land on the first selectable row below.
        while self.rows.get(self.selected).is_some_and(|row| row.is_header()) {
            self.selected += 1;
        }
    }

    fn cancel_running(&mut self) {
        if let Some(request) = self.running.take() {
            self.host.host().cancel_request(request);
        }
    }

    /// Headers are never selected; walk past them toward the move's direction.
    fn next_selectable(&self, forward: bool) -> Option<usize> {
        let max = self.rows.len().checked_sub(1)?;
        let mut next = if forward { (self.selected + 1).min(max) } else { self.selected.saturating_sub(1) };
        while self.rows[next].is_header() {
            if forward {
                if next == max {
                    return None;
                }
                next += 1;
            } else {
                if next == 0 {
                    return None;
                }
                next -= 1;
            }
        }
        Some(next)
    }

    fn move_selection(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.next_selectable(forward).is_some_and(|next| next != self.selected) {
            self.selected = self.next_selectable(forward).unwrap();
            cx.notify();
        }
    }

    fn accept(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(self.selected) else { return };
        let event = match row {
            FlatRow::Header(_) => return,
            FlatRow::File(row) => SearchEverywhereEvent::Accepted { path: row.path.clone(), line: 0, col: 0 },
            FlatRow::Symbol(row) => {
                SearchEverywhereEvent::Accepted { path: row.path.clone(), line: row.line, col: row.col }
            }
            FlatRow::Content(row) => {
                SearchEverywhereEvent::Accepted { path: row.path.clone(), line: row.line, col: row.col }
            }
        };
        cx.emit(event);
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

    /// Focuses the input on open, SearchEverywhere.tsx's autofocus, and runs
    /// the empty-query state: the reference lists recent files the moment the
    /// dialog opens, no keystroke needed.
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pattern(cx).trim().is_empty() {
            self.show_recents(cx);
        }
        self.query_input.update(cx, |state, cx| state.focus(window, cx));
    }

    pub fn set_theme(&mut self, theme: IslandsTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    fn note(&self) -> Option<String> {
        if self.running.is_some() || self.nav_running > 0 {
            return Some("Searching…".to_owned());
        }
        if self.recents_running {
            return Some("Loading…".to_owned());
        }
        if self.recents_mode {
            // Empty query: no recents yet is the honest state, no fake rows.
            return Some(if self.notes.is_empty() {
                "No recent files".to_owned()
            } else {
                self.notes.join("  \u{b7}  ")
            });
        }
        if !self.notes.is_empty() {
            return Some(self.notes.join("  \u{b7}  "));
        }
        match &self.results.outcome {
            Some(SearchOutcome::Failed(message)) => Some(message.clone()),
            Some(_) if self.rows.is_empty() => Some("No matches".to_owned()),
            // Never searched: the query field is empty, SearchEverywhere.tsx's
            // prompt.
            None => Some("Type to search across the project".to_owned()),
            _ => None,
        }
    }

    fn header(&self, name: &str) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(SharedString::from(format!("se-header-{name}")))
            .h(px(ROW_HEIGHT))
            .px(px(spacing.two))
            .flex()
            .items_end()
            .pb(px(spacing.one_half))
            .child(
                Label::new(name.to_owned())
                    .id(SharedString::from(format!("se-header-label-{name}")))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint().hsla()),
            )
    }

    fn row(&self, idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let row = &self.rows[idx];
        // File rows open at 0/0, symbol rows at the match's range start,
        // content rows at the match: what the folded data carries.
        let (path, line, labels) = match row {
            FlatRow::Header(_) => unreachable!("headers render via header()"),
            FlatRow::File(row) => {
                (row.path.clone(), 0, vec![(row.rel_path.clone(), typography.font_mono, theme.ink().hsla())])
            }
            FlatRow::Symbol(row) => (
                row.path.clone(),
                row.line,
                vec![
                    // kind_label: the reference's SymbolBadge rendered as text.
                    (kind_label(row.kind).to_owned(), typography.font_ui, theme.ink_faint().hsla()),
                    (row.name.clone(), typography.font_mono, theme.ink().hsla()),
                    (row.rel_path.clone(), typography.font_ui, theme.ink_secondary().hsla()),
                ],
            ),
            FlatRow::Content(row) => (
                row.path.clone(),
                row.line,
                vec![
                    (row.rel_path.clone(), typography.font_ui, theme.ink_secondary().hsla()),
                    ((row.line + 1).to_string(), typography.font_mono, theme.ink_faint().hsla()),
                    (row.text.trim().to_owned(), typography.font_mono, theme.ink().hsla()),
                ],
            ),
        };
        let col = match row {
            FlatRow::Symbol(row) => row.col,
            FlatRow::Content(row) => row.col,
            _ => 0,
        };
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
                cx.emit(SearchEverywhereEvent::Accepted { path: path.clone(), line, col });
            }));
        if idx == self.selected {
            el = el.bg(theme.selection_wash().hsla());
        }
        el.child(
            div()
                .id(SharedString::from(format!("se-row-text-{idx}")))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(spacing.one_half))
                .overflow_hidden()
                .children(labels.into_iter().enumerate().map(|(part, (text, family, color))| {
                    Label::new(text)
                        .id(SharedString::from(format!("se-row-{idx}-{part}")))
                        .font_family(family)
                        .text_size(px(typography.fs_small))
                        .text_color(color)
                })),
        )
    }

    fn panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let error = matches!(&self.results.outcome, Some(SearchOutcome::Failed(_)));
        let mut body = if self.rows.is_empty() {
            let note = self.note().unwrap_or_default();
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
                .children(self.rows.iter().enumerate().map(|(idx, row)| match row {
                    FlatRow::Header(name) => self.header(name).into_any_element(),
                    _ => self.row(idx, cx).into_any_element(),
                }))
                .into_any_element()
        };
        // Running indicator while events stream into a filled list; the
        // empty-list placeholder already carries the note.
        if (self.running.is_some() || self.nav_running > 0) && !self.rows.is_empty() {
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
    use super::{
        DoubleShift, FileRow, FlatRow, SearchRow, SymbolRow, build_flat_rows, collect_rows, fold_events,
        fold_file_matches, fold_recent_files, fold_symbol_matches, kind_label, search_query,
    };
    use crate::find::SearchOutcome;
    use crate::find::SearchResults;
    use ide_core::{Pos, Range};
    use ide_host::ops::search::SearchEvent;
    use ide_index::{FileMatch, SymbolMatch};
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

    fn file_match(rel: &str) -> FileMatch {
        FileMatch { path: PathBuf::from("/p").join(rel).into(), rel_path: rel.into(), score: 1, indices: Vec::new() }
    }

    fn symbol_match(name: &str, rel: &str, line: u32, col: u32) -> SymbolMatch {
        SymbolMatch {
            name: name.into(),
            kind: ide_core::SymbolKind::Function,
            container: None,
            path: PathBuf::from("/p").join(rel).into(),
            rel_path: rel.into(),
            range: Range::new(Pos::new(line, col), Pos::new(line, col + 4)),
            score: 1,
            indices: Vec::new(),
        }
    }

    fn content_row(rel: &str, line: u32) -> SearchRow {
        SearchRow { path: PathBuf::from("/p").join(rel), rel_path: rel.into(), line, col: 3, text: "hit".into() }
    }

    #[test]
    fn folding_nav_file_results_keeps_paths_and_drops_stale_queries() {
        let rows = fold_file_matches("cargo", "cargo", vec![file_match("Cargo.toml"), file_match("crates/x.rs")])
            .expect("live query folds");
        assert_eq!(rows[0].rel_path, "Cargo.toml");
        assert_eq!(rows[0].path, PathBuf::from("/p/Cargo.toml"));
        assert_eq!(rows[1].rel_path, "crates/x.rs");

        assert!(fold_file_matches("cargo", "main", vec![file_match("Cargo.toml")]).is_none(), "stale dropped");
    }

    #[test]
    fn folding_nav_symbol_results_keeps_the_match_position_and_drops_stale_queries() {
        let rows = fold_symbol_matches("alpha", "alpha", vec![symbol_match("alpha", "src/a.rs", 12, 4)])
            .expect("live query folds");
        assert_eq!(rows[0].name, "alpha");
        assert_eq!(rows[0].rel_path, "src/a.rs");
        assert_eq!((rows[0].line, rows[0].col), (12, 4), "position comes from range.start, nothing invented");

        assert!(fold_symbol_matches("alpha", "beta", vec![symbol_match("alpha", "src/a.rs", 12, 4)]).is_none());
    }

    #[test]
    fn groups_render_files_symbols_in_files_in_order_with_headers() {
        let files = Ok(vec![FileRow { path: PathBuf::from("/p/Cargo.toml"), rel_path: "Cargo.toml".into() }]);
        let symbols = Ok(vec![SymbolRow {
            path: PathBuf::from("/p/src/a.rs"),
            rel_path: "src/a.rs".into(),
            name: "alpha".into(),
            kind: ide_core::SymbolKind::Function,
            line: 12,
            col: 4,
        }]);
        let content = vec![content_row("src/a.rs", 20)];
        let mut notes = Vec::new();
        let rows = build_flat_rows(&files, &symbols, &content, &mut notes);
        assert!(notes.is_empty());
        assert_eq!(
            rows,
            vec![
                FlatRow::Header("Files"),
                FlatRow::File(files.clone().unwrap().remove(0)),
                FlatRow::Header("Symbols"),
                FlatRow::Symbol(symbols.clone().unwrap().remove(0)),
                FlatRow::Header("In files"),
                FlatRow::Content(content_row("src/a.rs", 20)),
            ]
        );
    }

    #[test]
    fn empty_groups_stay_out_of_the_list_and_report_their_state() {
        let content = vec![content_row("src/a.rs", 20)];
        let mut notes = Vec::new();
        let rows = build_flat_rows(&Ok(Vec::new()), &Ok(Vec::new()), &content, &mut notes);
        assert_eq!(rows, vec![FlatRow::Header("In files"), FlatRow::Content(content_row("src/a.rs", 20))]);
        assert_eq!(notes, vec!["Files: no files".to_owned(), "Symbols: no symbols".to_owned()]);
    }

    #[test]
    fn error_groups_report_the_error_and_render_no_fake_rows() {
        let mut notes = Vec::new();
        let rows = build_flat_rows(&Err("index not ready".to_owned()), &Ok(Vec::new()), &[], &mut notes);
        assert!(rows.is_empty());
        assert_eq!(notes, vec!["Files: index not ready".to_owned(), "Symbols: no symbols".to_owned()]);
    }

    #[test]
    fn headers_are_never_selected_when_walking_the_flat_list() {
        // Selection walks the flat list across groups; headers are skipped in
        // the direction of the move. next_selectable lives on the overlay, so
        // the walk is mirrored here on plain rows.
        let rows = [
            FlatRow::Header("Files"),
            FlatRow::File(FileRow { path: PathBuf::from("/p/a.rs"), rel_path: "a.rs".into() }),
            FlatRow::Header("Symbols"),
            FlatRow::Symbol(SymbolRow {
                path: PathBuf::from("/p/b.rs"),
                rel_path: "b.rs".into(),
                name: "beta".into(),
                kind: ide_core::SymbolKind::Function,
                line: 1,
                col: 0,
            }),
        ];
        let next = |selected: usize, forward: bool| {
            let max = rows.len() - 1;
            let mut next = if forward { (selected + 1).min(max) } else { selected.saturating_sub(1) };
            while rows[next].is_header() {
                if forward {
                    if next == max {
                        return None;
                    }
                    next += 1;
                } else if next == 0 {
                    return None;
                } else {
                    next -= 1;
                }
            }
            Some(next)
        };
        assert_eq!(next(0, true), Some(1), "skip the Files header downward");
        assert_eq!(next(1, true), Some(3), "skip the Symbols header downward");
        assert_eq!(next(3, false), Some(1), "skip the Symbols header upward");
        assert_eq!(next(1, false), None, "nothing selectable above the first file row");
    }

    #[test]
    fn rebuild_lands_selection_on_first_selectable_row() {
        // The flat list starts with the Files header; a reset or clamped
        // selection must not rest on it, or Enter does nothing.
        let clamp_off_headers = |mut selected: usize, len: usize| {
            if selected >= len {
                selected = len.saturating_sub(1);
            }
            while matches!(
                [
                    FlatRow::Header("Files"),
                    FlatRow::File(FileRow { path: PathBuf::from("/p/a.rs"), rel_path: "a.rs".into() }),
                ]
                .get(selected),
                Some(row) if row.is_header()
            ) {
                selected += 1;
            }
            selected
        };
        assert_eq!(clamp_off_headers(0, 2), 1, "index 0 is the Files header, land on the file row");
        assert_eq!(clamp_off_headers(1, 2), 1, "an already-good index stays");
        assert_eq!(clamp_off_headers(9, 2), 1, "clamped index skips the header too");
    }

    #[test]
    fn kind_label_matches_the_reference_badgekind_words() {
        // ui/symbolKind badgeKind: the icon bucket's word, icons the port
        // does not have. Function reads "func", EnumMember is a "constant".
        assert_eq!(kind_label(ide_core::SymbolKind::Function), "func");
        assert_eq!(kind_label(ide_core::SymbolKind::Macro), "func");
        assert_eq!(kind_label(ide_core::SymbolKind::Struct), "struct");
        assert_eq!(kind_label(ide_core::SymbolKind::EnumMember), "constant");
        assert_eq!(kind_label(ide_core::SymbolKind::TypeAlias), "type");
        assert_eq!(kind_label(ide_core::SymbolKind::TypeParameter), "type");
        assert_eq!(kind_label(ide_core::SymbolKind::Event), "property");
        assert_eq!(kind_label(ide_core::SymbolKind::Unknown), "text");
    }

    #[test]
    fn recents_fold_into_file_rows_with_rel_paths() {
        let root = PathBuf::from("/p");
        let rows = fold_recent_files(
            &root,
            vec![
                ide_core::IpcPath::from(PathBuf::from("/p/src/a.rs")),
                ide_core::IpcPath::from(PathBuf::from("/q/outside.rs")),
            ],
        );
        assert_eq!(rows[0].rel_path, "src/a.rs", "inside the root: rel path");
        assert_eq!(rows[1].rel_path, "/q/outside.rs", "outside: absolute kept");
    }

    #[test]
    fn empty_recents_list_stays_out_of_the_flat_list() {
        // Empty query with no recents: no Files header, the placeholder note
        // carries the state, no fake rows.
        let mut notes = Vec::new();
        let rows = build_flat_rows(&Ok(Vec::new()), &Ok(Vec::new()), &[], &mut notes);
        assert!(rows.is_empty());
        assert_eq!(notes, vec!["Files: no files".to_owned(), "Symbols: no symbols".to_owned()]);
    }

    #[test]
    fn recents_render_as_the_files_group_only() {
        // The empty-query list: recents under Files, symbols and content empty
        // keep their groups out.
        let files = Ok(vec![FileRow { path: PathBuf::from("/p/src/a.rs"), rel_path: "src/a.rs".into() }]);
        let mut notes = Vec::new();
        let rows = build_flat_rows(&files, &Ok(Vec::new()), &[], &mut notes);
        assert_eq!(
            rows,
            vec![
                FlatRow::Header("Files"),
                FlatRow::File(FileRow { path: PathBuf::from("/p/src/a.rs"), rel_path: "src/a.rs".into() }),
            ]
        );
    }

    #[test]
    fn query_is_plain_text_project_scoped() {
        let query = search_query("alpha");
        assert_eq!(query.pattern, "alpha");
        assert!(!query.is_regex && !query.case_sensitive && !query.whole_word);
        assert!(matches!(query.scope, SearchScope::Project));
    }
}
