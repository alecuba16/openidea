//! Find in Files tool window: the FindToolWindow.tsx port. Query input with
//! case/word/regex toggles, streamed per-file results, summary, cancel, and
//! `OpenFile` events routed to the shell like the project tree's. Replace mode
//! with Replace Selected / Replace All + confirm, per FindInFiles.tsx /
//! replaceFlow.ts.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::ScrollHandle;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, WeakEntity, Window, div, px,
};
use ide_core::{IdeError, RequestId};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::search::SearchEvent;
use ide_host::ops::search::commands::{replace_in_files, replace_preview};
use ide_host::ops::search::search_start;
use ide_search::{FileMatches, ReplaceEvent, ReplaceSummary, ReplaceTarget, SearchQuery, SearchScope, SearchSummary};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Result row height, the reference --h-row (tokens.css:354).
pub const ROW_HEIGHT: f32 = 24.0;
/// Summary strip min-height, FindToolWindow.module.css .summary (26px).
const SUMMARY_HEIGHT: f32 = 26.0;

/// The header's search option toggles, IDEA's Aa / ab / .* labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchToggle {
    Case,
    Word,
    Regex,
    NewTab,
}

impl SearchToggle {
    /// The label IDEA shows on the toggle.
    pub fn label(self) -> &'static str {
        match self {
            Self::Case => "Aa",
            Self::Word => "ab",
            Self::Regex => ".*",
            Self::NewTab => "",
        }
    }

    pub const ALL: [Self; 4] = [Self::Case, Self::Word, Self::Regex, Self::NewTab];

    /// The accessible name, FindInFiles.tsx toggle titles ("Match Case",
    /// "Words", "Regex", the footer's "Open results in new tab"); the
    /// render site applies the active catalogs (labels "Aa"/"ab"/".*"
    /// stay glyphs).
    pub fn aria_key(self) -> &'static str {
        match self {
            Self::Case => "Match Case",
            Self::Word => "Words",
            Self::Regex => "Regex",
            Self::NewTab => "Open results in new tab",
        }
    }
}

/// Builds the options into a SearchQuery. Plain data logic, unit-testable
/// without a window. Matches FindInFiles.tsx buildQuery; `scope` carries
/// the caller's selection (Project or a directory via find.inPath).
pub fn build_query(pattern: &str, case_sensitive: bool, whole_word: bool, is_regex: bool) -> SearchQuery {
    build_query_scoped(pattern, case_sensitive, whole_word, is_regex, SearchScope::Project)
}

/// The same builder with an explicit scope (find.inPath passes
/// SearchScope::Directory over the selected folder).
pub fn build_query_scoped(
    pattern: &str,
    case_sensitive: bool,
    whole_word: bool,
    is_regex: bool,
    scope: SearchScope,
) -> SearchQuery {
    SearchQuery {
        pattern: pattern.to_owned(),
        is_regex,
        case_sensitive,
        whole_word,
        include: Vec::new(),
        exclude: Vec::new(),
        scope,
        max_matches: 0,
        context: Default::default(),
        include_excluded: false,
        skip_large_files: false,
    }
}

/// find.inPath's selected-folder scope: a directory row under the tree's
/// selection, the file's parent for a file row. None outside a project.
pub fn directory_scope(root: &std::path::Path, selected: Option<&std::path::Path>) -> Option<SearchScope> {
    let target = selected?;
    let dir = if target.is_dir() { target.to_path_buf() } else { target.parent()?.to_path_buf() };
    if !dir.starts_with(root) {
        return None;
    }
    Some(SearchScope::Directory { path: dir.into() })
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
#[derive(Clone, Default)]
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

/// One usage of the search, replaceFlow.ts Usage: path + 0-based line/col.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage {
    pub path: std::path::PathBuf,
    pub line: u32,
    pub col: u32,
}

impl Usage {
    /// replaceFlow.ts usageKey: `${path}:${line}:${col}`.
    pub fn key(&self) -> String {
        format!("{}:{}:{}", self.path.display(), self.line, self.col)
    }
}

/// Excluded (⌫) and already-replaced usages, replaceFlow.ts ReplaceMarks.
/// This port has no multi-row selection yet, so `excluded` only feeds the
/// skip-list and the excluded count in the confirm.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReplaceMarks {
    pub excluded: std::collections::HashSet<String>,
    pub done: std::collections::HashSet<String>,
}

/// Every usage folded out of the streamed groups.
fn usages_of(groups: &[FileGroup]) -> Vec<Usage> {
    groups
        .iter()
        .flat_map(|g| g.matches.iter().map(|m| Usage { path: g.path.clone(), line: m.line, col: m.range.0 }))
        .collect()
}

/// Usages still to replace: not excluded, not done (replaceFlow.ts pendingUsages).
pub fn pending_usages(groups: &[FileGroup], marks: &ReplaceMarks) -> Vec<Usage> {
    usages_of(groups)
        .into_iter()
        .filter(|u| !marks.excluded.contains(&u.key()) && !marks.done.contains(&u.key()))
        .collect()
}

/// replaceFlow.ts replaceTargets: one target per file, first-seen order, only=positions.
pub fn replace_targets(usages: &[Usage]) -> Vec<ReplaceTarget> {
    let mut order: Vec<std::path::PathBuf> = Vec::new();
    let mut by_file: std::collections::HashMap<std::path::PathBuf, Vec<ide_core::Pos>> =
        std::collections::HashMap::new();
    for u in usages {
        let list = by_file.entry(u.path.clone()).or_insert_with(|| {
            order.push(u.path.clone());
            Vec::new()
        });
        list.push(ide_core::Pos { line: u.line, col: u.col });
    }
    order
        .into_iter()
        .map(|path| {
            let only = by_file.remove(&path).unwrap_or_default();
            ReplaceTarget { path: path.into(), only: Some(only), skip: None }
        })
        .collect()
}

/// replaceFlow.ts skipTargets: skip=positions of excluded/done usages, for all_in_scope.
pub fn skip_targets(groups: &[FileGroup], marks: &ReplaceMarks) -> Vec<ReplaceTarget> {
    let kept: Vec<Usage> = usages_of(groups)
        .into_iter()
        .filter(|u| marks.excluded.contains(&u.key()) || marks.done.contains(&u.key()))
        .collect();
    let mut order: Vec<std::path::PathBuf> = Vec::new();
    let mut by_file: std::collections::HashMap<std::path::PathBuf, Vec<ide_core::Pos>> =
        std::collections::HashMap::new();
    for u in kept {
        let list = by_file.entry(u.path.clone()).or_insert_with(|| {
            order.push(u.path.clone());
            Vec::new()
        });
        list.push(ide_core::Pos { line: u.line, col: u.col });
    }
    order
        .into_iter()
        .map(|path| {
            let skip = by_file.remove(&path).unwrap_or_default();
            ReplaceTarget { path: path.into(), only: None, skip: Some(skip) }
        })
        .collect()
}

/// replaceFlow.ts countUsages, for the confirm dialog line.
pub fn count_usages(usages: &[Usage]) -> (u32, u32) {
    let files = usages.iter().map(|u| u.path.clone()).collect::<std::collections::HashSet<_>>().len();
    (usages.len() as u32, files as u32)
}

/// replaceFlow.ts confirmText: "Replace N occurrences in M files?". Key and
/// params only, so tests can render them through any catalog
/// (`TextCatalog::load`, i18n.rs's own test pattern); the render sites
/// apply the active catalogs through tx().
pub fn confirm_parts(usages: u32, files: u32) -> (&'static str, Vec<(&'static str, String)>) {
    if usages == 1 {
        ("Replace 1 occurrence in 1 file?", Vec::new())
    } else if files == 1 {
        ("Replace {usages} occurrences in 1 file?", vec![("usages", usages.to_string())])
    } else {
        (
            "Replace {usages} occurrences in {files} files?",
            vec![("usages", usages.to_string()), ("files", files.to_string())],
        )
    }
}

/// The confirm line through the active catalogs.
fn confirm_text(cx: &App, usages: u32, files: u32) -> String {
    let (key, params) = confirm_parts(usages, files);
    tx(cx, key, &params)
}

/// The (n, files) plural shape of a summary line.
enum SummaryShape {
    OneInOne,
    NInOne,
    NInFiles,
}

/// replaceFlow.ts summaryText: key and params of the outcome line, a
/// whole-sentence matrix (one key per plural variant; the no-splice rule
/// forbids the TS plain path's inline `(${failed} failed)` suffix, so the
/// failed-only variants mirror the unsaved half's sentence style). Param
/// names match the catalog keys ({n}, {files}, {failed}, {unsaved}). Pure so
/// tests render it through `TextCatalog::load` like i18n.rs's own tests.
pub fn summary_parts(s: &ReplaceSummary) -> (&'static str, Vec<(&'static str, String)>) {
    let n = ("n", s.replacements.to_string());
    let files = ("files", s.files.to_string());
    let failed = ("failed", s.failed.to_string());
    let unsaved = ("unsaved", s.unsaved.to_string());
    let shape = match (s.replacements, s.files) {
        (1, 1) => SummaryShape::OneInOne,
        (_, 1) => SummaryShape::NInOne,
        (_, _) => SummaryShape::NInFiles,
    };
    let (key, params) = if s.unsaved > 0 {
        match (s.cancelled, s.failed > 0, shape) {
            (false, false, SummaryShape::OneInOne) => {
                ("Replaced 1 occurrence in 1 file ({unsaved} not saved: changed on disk)", vec![unsaved.clone()])
            }
            (false, false, SummaryShape::NInOne) => (
                "Replaced {n} occurrences in 1 file ({unsaved} not saved: changed on disk)",
                vec![n.clone(), unsaved.clone()],
            ),
            (false, false, SummaryShape::NInFiles) => (
                "Replaced {n} occurrences in {files} files ({unsaved} not saved: changed on disk)",
                vec![n.clone(), files.clone(), unsaved.clone()],
            ),
            (false, true, SummaryShape::OneInOne) => (
                "Replaced 1 occurrence in 1 file ({failed} failed, {unsaved} not saved: changed on disk)",
                vec![failed.clone(), unsaved.clone()],
            ),
            (false, true, SummaryShape::NInOne) => (
                "Replaced {n} occurrences in 1 file ({failed} failed, {unsaved} not saved: changed on disk)",
                vec![n.clone(), failed.clone(), unsaved.clone()],
            ),
            (false, true, SummaryShape::NInFiles) => (
                "Replaced {n} occurrences in {files} files ({failed} failed, {unsaved} not saved: changed on disk)",
                vec![n.clone(), files.clone(), failed.clone(), unsaved.clone()],
            ),
            (true, false, SummaryShape::OneInOne) => (
                "Stopped after replacing 1 occurrence in 1 file ({unsaved} not saved: changed on disk)",
                vec![unsaved.clone()],
            ),
            (true, false, SummaryShape::NInOne) => (
                "Stopped after replacing {n} occurrences in 1 file ({unsaved} not saved: changed on disk)",
                vec![n.clone(), unsaved.clone()],
            ),
            (true, false, SummaryShape::NInFiles) => (
                "Stopped after replacing {n} occurrences in {files} files ({unsaved} not saved: changed on disk)",
                vec![n.clone(), files.clone(), unsaved.clone()],
            ),
            (true, true, SummaryShape::OneInOne) => (
                "Stopped after replacing 1 occurrence in 1 file ({failed} failed, {unsaved} not saved: changed on disk)",
                vec![failed.clone(), unsaved.clone()],
            ),
            (true, true, SummaryShape::NInOne) => (
                "Stopped after replacing {n} occurrences in 1 file ({failed} failed, {unsaved} not saved: changed on disk)",
                vec![n.clone(), failed.clone(), unsaved.clone()],
            ),
            (true, true, SummaryShape::NInFiles) => (
                "Stopped after replacing {n} occurrences in {files} files ({failed} failed, {unsaved} not saved: changed on disk)",
                vec![n.clone(), files.clone(), failed.clone(), unsaved.clone()],
            ),
        }
    } else if s.failed > 0 {
        match (s.cancelled, shape) {
            (false, SummaryShape::OneInOne) => {
                ("Replaced 1 occurrence in 1 file ({failed} failed)", vec![failed.clone()])
            }
            (false, SummaryShape::NInOne) => {
                ("Replaced {n} occurrences in 1 file ({failed} failed)", vec![n.clone(), failed.clone()])
            }
            (false, SummaryShape::NInFiles) => (
                "Replaced {n} occurrences in {files} files ({failed} failed)",
                vec![n.clone(), files.clone(), failed.clone()],
            ),
            (true, SummaryShape::OneInOne) => {
                ("Stopped after replacing 1 occurrence in 1 file ({failed} failed)", vec![failed.clone()])
            }
            (true, SummaryShape::NInOne) => {
                ("Stopped after replacing {n} occurrences in 1 file ({failed} failed)", vec![n.clone(), failed.clone()])
            }
            (true, SummaryShape::NInFiles) => (
                "Stopped after replacing {n} occurrences in {files} files ({failed} failed)",
                vec![n.clone(), files.clone(), failed.clone()],
            ),
        }
    } else {
        match (s.cancelled, shape) {
            (false, SummaryShape::OneInOne) => ("Replaced 1 occurrence in 1 file", Vec::new()),
            (false, SummaryShape::NInOne) => ("Replaced {n} occurrences in 1 file", vec![n.clone()]),
            (false, SummaryShape::NInFiles) => {
                ("Replaced {n} occurrences in {files} files", vec![n.clone(), files.clone()])
            }
            (true, SummaryShape::OneInOne) => ("Stopped after replacing 1 occurrence in 1 file", Vec::new()),
            (true, SummaryShape::NInOne) => ("Stopped after replacing {n} occurrences in 1 file", vec![n.clone()]),
            (true, SummaryShape::NInFiles) => {
                ("Stopped after replacing {n} occurrences in {files} files", vec![n.clone(), files.clone()])
            }
        }
    };
    (key, params)
}

/// The summary line through the active catalogs.
fn summary_text(cx: &App, s: &ReplaceSummary) -> String {
    let (key, params) = summary_parts(s);
    tx(cx, key, &params)
}

/// The catalog lookup the find surfaces share: (key, params) through the
/// active catalogs. The first argument stays a literal in this file, so the
/// TS-side stale scan keeps counting the key as used.
fn tx(cx: &App, key: &str, params: &[(&str, String)]) -> String {
    let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
    i18n::text_catalogs(cx).tx(key, &borrowed)
}

/// Whether replacing may move lines (replaceFlow.ts mayMatchLineBreak), so
/// the positions shown are stale and a re-search is needed after the run.
pub fn may_match_line_break(pattern: &str, regex: bool) -> bool {
    if !regex {
        return pattern.contains('\n');
    }
    // \\[nrsSWD] class and negated classes both match line breaks.
    pattern.contains('\n') || {
        let bytes = pattern.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' if i + 1 < bytes.len() => {
                    if matches!(bytes[i + 1], b'n' | b'r' | b's' | b'S' | b'W' | b'D') {
                        return true;
                    }
                    i += 2;
                }
                b'[' if bytes[i..].starts_with(b"[^") => return true,
                _ => i += 1,
            }
        }
        false
    }
}

/// Result of a replace run once its Done event lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplaceOutcome {
    /// summaryText(summary) + the re-search flag the caller needs.
    Done { text: String, rerun: bool },
    /// The op failed before Done.
    Failed(String),
}

/// What the tool window tells the shell about; the shell opens the file at
/// the match, like the tree's OpenFile plus the position `openLocation`
/// sends in the reference (0-based line/col).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindToolWindowEvent {
    OpenFile {
        path: PathBuf,
        line: u32,
        col: u32,
    },
    /// Replace › Preview, FindToolWindow.tsx previewReplace: the lead row's
    /// file with the replacement applied. The shell routes it to its
    /// compare-texts diff (the reference's diff.compareTexts); the payload is
    /// the replace_preview op's result.
    ReplacePreview {
        path: PathBuf,
        before: String,
        after: String,
        line: u32,
    },
}

impl EventEmitter<FindToolWindowEvent> for FindToolWindow {}

/// How the running search delivers events into the UI entity: a std mpsc
/// shared with the Channel bridge, drained by a spawn on the UI side.
type EventQueue = Arc<Mutex<Vec<SearchEvent>>>;

/// Spawns `search_start` on the host runtime; its stream values land in
/// `queue` through the registered main-thread handler (`Stream`), the TS
/// `new Channel<SearchEvent>(cb)` of textSearch.ts. `request` comes from
/// [`ipc::next_request_id`]: cancelling it stops both producer and delivery.
pub fn spawn_search(
    cx: &App,
    request: RequestId,
    query: SearchQuery,
    queue: EventQueue,
) -> tokio::task::JoinHandle<ide_core::IdeResult<()>> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    let stream = ipc::Stream::new(cx, request);
    let events = queue.clone();
    let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
        let Ok(event) = serde_json::from_value::<SearchEvent>(value.clone()) else { return };
        events.lock().unwrap().push(event);
    }));
    let channel = stream.ops_channel::<SearchEvent>();
    runtime.spawn(async move {
        // The subscription lives as long as the op: dropping it unsubscribes.
        let _subscription = subscription;
        search_start(&host, WindowRegistry::MAIN, request, query, channel).await
    })
}

/// Events a running replace folds into the UI entity, drained like the
/// search queue.
#[derive(Default)]
pub struct ReplaceEvents {
    /// ReplaceEvent::File/Failed, for the "Replacing… done/total" line.
    pub done: u32,
    pub total: u32,
    pub replacements: u32,
    pub failed: u32,
    pub summary: Option<ReplaceSummary>,
}

impl ReplaceEvents {
    pub fn fold(&mut self, event: &ReplaceEvent) {
        match event {
            ReplaceEvent::File { replacements, done, total, .. } => {
                self.done = *done;
                self.total = *total;
                self.replacements += replacements;
            }
            ReplaceEvent::Failed { done, total, .. } => {
                self.done = *done;
                self.total = *total;
                self.failed += 1;
            }
            ReplaceEvent::Done { summary } => self.summary = Some(summary.clone()),
        }
    }
}

/// Replace event queue, the Channel bridge of spawn_search.
type ReplaceEventQueue = Arc<Mutex<Vec<ReplaceEvent>>>;

/// Spawns `replace_in_files` on the host runtime, replaceFlow.ts startReplace:
/// events stream into `queue` through its own [`ipc::Stream`], the summary
/// arrives as the Done event.
#[allow(clippy::too_many_arguments)]
pub fn spawn_replace(
    cx: &App,
    request: RequestId,
    query: SearchQuery,
    replacement: String,
    preserve_case: bool,
    targets: Vec<ReplaceTarget>,
    all_in_scope: bool,
    queue: ReplaceEventQueue,
) -> tokio::task::JoinHandle<ide_core::IdeResult<()>> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    let stream = ipc::Stream::new(cx, request);
    let events = queue.clone();
    let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
        let Ok(event) = serde_json::from_value::<ReplaceEvent>(value.clone()) else { return };
        events.lock().unwrap().push(event);
    }));
    let channel = stream.ops_channel::<ReplaceEvent>();
    runtime.spawn(async move {
        // The subscription lives as long as the op: dropping it unsubscribes.
        let _subscription = subscription;
        replace_in_files(
            &host,
            WindowRegistry::MAIN,
            request,
            query,
            replacement,
            preserve_case,
            targets,
            all_in_scope,
            channel,
        )
        .await
    })
}

/// Before/after text of one file, replaceFlow.ts loadReplacePreview.
pub fn spawn_replace_preview(
    cx: &App,
    query: SearchQuery,
    replacement: String,
    preserve_case: bool,
    path: PathBuf,
    only: Option<Vec<ide_core::Pos>>,
) -> tokio::task::JoinHandle<ide_core::IdeResult<ide_search::ReplacePreview>> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    runtime.spawn(async move {
        replace_preview(&host, WindowRegistry::MAIN, query, replacement, preserve_case, path, only).await
    })
}

/// Reads pane state from inside a menu-builder context through a weak
/// handle (the rows' disabled/pin labels read the live tab strip).
fn cx_weak_update<T: 'static, V>(
    cx: &gpui_kit::App,
    weak: &WeakEntity<T>,
    read: impl FnOnce(&T, &gpui_kit::App) -> V,
) -> Option<V> {
    weak.read_with(cx, read).ok()
}

/// windowStore.ts FindTab: one search's live state, what a rerun replays
/// and what closing/pinning keeps.
#[derive(Clone, Default)]
struct FindTab {
    title: String,
    pattern: String,
    case_sensitive: bool,
    whole_word: bool,
    is_regex: bool,
    scope: Option<SearchScope>,
    results: SearchResults,
    running: Option<RequestId>,
    /// Kept when a new search runs (windowStore.ts pinned).
    pinned: bool,
    marks: ReplaceMarks,
    selected: Option<(usize, usize)>,
    replace_outcome: Option<ReplaceOutcome>,
}

/// windowStore.ts MAX_TABS.
const MAX_FIND_TABS: usize = 8;

/// Find in Files tool window: header input + toggles, streamed results,
/// summary/cancel/error/loading states, match rows that open the file, and
/// replace mode (Replace Selected / Replace All + confirm) per FindToolWindow.tsx.
pub struct FindToolWindow {
    theme: IslandsTheme,
    query_input: Entity<InputState>,
    case_sensitive: bool,
    whole_word: bool,
    is_regex: bool,
    /// Drain task while a search runs; holds it so it is not dropped.
    _drain: Option<Task<()>>,
    focus_handle: FocusHandle,
    /// One per SearchToggle, the stripe-button focus pattern.
    toggle_focus_handles: [FocusHandle; 4],
    cancel_focus_handle: FocusHandle,
    /// Replace mode, FindInFiles.tsx s.replace: the Replace field only shows in it.
    replace_mode: bool,
    replace_input: Entity<InputState>,
    /// FindInFiles.tsx s.preserveCase (the replace field's Aa toggle, Alt+E).
    preserve_case: bool,
    replace_running: Option<RequestId>,
    _replace_drain: Option<Task<()>>,
    /// Replacing… done/total while a replace runs, FindToolWindow.tsx progress.
    replace_progress: Option<String>,
    /// The replace run's outcome, shown instead of the search summary.
    replace_outcome: Option<ReplaceOutcome>,
    /// Replace All confirmation, ReplaceAllConfirmation.tsx: set before
    /// replacing, cleared by Replace / Cancel.
    confirm_replace_all: bool,
    replace_focus_handles: [FocusHandle; 4],
    preserve_case_focus_handle: FocusHandle,
    confirm_replace_focus_handle: FocusHandle,
    confirm_cancel_focus_handle: FocusHandle,
    /// Scroll position of the results list; the themed scrollbar overlays it
    /// (the tree pattern, tree/mod.rs:887-903).
    scroll_handle: ScrollHandle,
    /// find.inPath's directory scope (the Find in Files popup's scope
    /// field, a SearchScope::Directory); None = project-wide.
    scope: Option<SearchScope>,
    /// FindInFiles.tsx s.newTab (the footer's "Open results in new tab"):
    /// on, every search opens its own tab instead of reusing the selected
    /// unpinned one (windowStore.ts openInFindWindow's `newTab`).
    open_in_new_tab: bool,
    /// One tab per search (windowStore.ts tabs); index into `tabs`.
    tabs: Vec<FindTab>,
    active: Option<usize>,
    /// One focus handle per rendered tab, so the strip is keyboard-navigable.
    tab_focus_handles: Vec<FocusHandle>,
}

impl FindToolWindow {
    /// The pane's focus root, for the shell's bottom-slot activation key
    /// (the run pane's pattern, run/pane.rs:192).
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The query input's handle, the reference's activate target: toolwindow
    /// focus walks to the first visible [data-autofocus] in the body
    /// (ToolWindows.tsx:845-849), and FindInFiles marks the pattern SearchField
    /// (FindInFiles.tsx:699). Typing after cmd+3 lands in the field, not on
    /// the pane root.
    pub fn autofocus_handle(&self, cx: &App) -> FocusHandle {
        use gpui_kit::gpui::Focusable;
        self.query_input.read(cx).focus_handle(cx)
    }

    /// Whether the pane subtree holds focus: the root, the query/replace
    /// inputs, or any header control (isFocusWithinToolWindow, store.ts:607-612).
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        use gpui_kit::gpui::Focusable;
        self.focus_handle.contains_focused(window, cx)
            || self.query_input.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.replace_input.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.toggle_focus_handles.iter().any(|h| h.contains_focused(window, cx))
            || self.cancel_focus_handle.contains_focused(window, cx)
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search", &[])));
        cx.subscribe(&query_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let replace_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Replace", &[])));
        cx.subscribe(&replace_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            query_input,
            case_sensitive: false,
            whole_word: false,
            is_regex: false,
            _drain: None,
            focus_handle: cx.focus_handle(),
            // Toolbar toggles/buttons are DOM controls, tab stops in the
            // reference (FindInFiles.tsx's toolbar Button/Switch rows); the
            // pane root is not.
            toggle_focus_handles: [tabbable(cx), tabbable(cx), tabbable(cx), tabbable(cx)],
            cancel_focus_handle: tabbable(cx),
            replace_mode: false,
            replace_input,
            preserve_case: false,
            replace_running: None,
            _replace_drain: None,
            replace_progress: None,
            replace_outcome: None,
            confirm_replace_all: false,
            replace_focus_handles: [tabbable(cx), tabbable(cx), tabbable(cx), tabbable(cx)],
            preserve_case_focus_handle: tabbable(cx),
            confirm_replace_focus_handle: tabbable(cx),
            confirm_cancel_focus_handle: tabbable(cx),
            scroll_handle: ScrollHandle::new(),
            scope: None,
            open_in_new_tab: false,
            tabs: Vec::new(),
            active: None,
            tab_focus_handles: Vec::new(),
        };
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this
    }

    /// find.inPath: set the directory scope the next search runs in
    /// (None clears it back to the whole project) and open the tool window.
    pub fn set_scope(&mut self, scope: Option<SearchScope>, cx: &mut Context<Self>) {
        self.scope = scope;
        cx.notify();
    }

    /// The SE header's "Open in Find Tool Window" (SearchEverywhere.tsx:736-743
    /// find.inPath with the query): fill the pattern field and run, the shell
    /// shows the window right after.
    pub fn open_with_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.query_input.update(cx, |state, cx| state.set_value(query.to_string(), window, cx));
        self.run_search(window, cx);
    }

    /// The active scope, for the header's scope line.
    pub fn scope(&self) -> Option<&SearchScope> {
        self.scope.as_ref()
    }

    /// The active tab, activeUsageSearch's shape: the selected one, else
    /// the last (windowStore.ts active fallback).
    fn active_tab(&self) -> Option<&FindTab> {
        self.active.and_then(|i| self.tabs.get(i)).or_else(|| self.tabs.last())
    }

    fn active_tab_mut(&mut self) -> Option<&mut FindTab> {
        let index = self.active.filter(|&i| i < self.tabs.len()).unwrap_or(self.tabs.len().saturating_sub(1));
        self.tabs.get_mut(index)
    }

    /// selectTab (FindTabs' onSelect): shows `index`'s search, restoring its
    /// query into the header input and toggles so the reference's toolbar
    /// edits the shown tab.
    pub fn select_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        self.active = Some(index);
        self.sync_header_from_tab(index, window, cx);
        self.sync_tab_focus_handles(cx);
        cx.notify();
    }

    /// pinFindTab (windowStore.ts:114): kept when a new search runs.
    pub fn toggle_pin_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.pinned = !tab.pinned;
            cx.notify();
        }
    }

    /// The tab's pin state, for the menu row's label.
    pub fn tab_pinned(&self, index: usize) -> bool {
        self.tabs.get(index).is_some_and(|tab| tab.pinned)
    }

    /// Whether the strip holds more than the one tab (Close Other Tabs' gate).
    pub fn tabs_many(&self, index: usize) -> bool {
        self.tabs.len() > 1 && index < self.tabs.len()
    }

    /// rerunFindTab (windowStore.ts:125): replays the tab's stored query.
    pub fn rerun_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        self.active = Some(index);
        self.sync_header_from_tab(index, window, cx);
        self.run_search(window, cx);
    }

    /// rerunActiveFindTab (windowStore.ts:118): the selected tab's search.
    pub fn rerun_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.active.or_else(|| self.tabs.len().checked_sub(1)) {
            self.rerun_tab(index, window, cx);
        }
    }

    /// closeFindTab (windowStore.ts:134): cancel the tab's in-flight search,
    /// drop it, select the neighbour the reference picks, hide with the last.
    pub fn close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        if let Some(request) = self.tabs[index].running.take() {
            ipc::host(cx).cancel_request(request);
        }
        self.tabs.remove(index);
        if self.active == Some(index) {
            self.active = self.tabs.get(index).map(|_| index).or(self.tabs.len().checked_sub(1));
        } else if let Some(active) = self.active.filter(|&a| a > index) {
            self.active = Some(active - 1);
        }
        self.sync_tab_focus_handles(cx);
        cx.notify();
    }

    /// Close every tab but `index` (the tab menu's Close Other Tabs,
    /// FindToolWindow.tsx:103). Cancels every other tab's in-flight search.
    pub fn close_other_tabs_than(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let host = ipc::host(cx);
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if i != index
                && let Some(request) = tab.running.take()
            {
                host.cancel_request(request);
            }
        }
        let keep = self.tabs[index].clone();
        self.tabs = vec![keep];
        self.active = Some(0);
        self.sync_tab_focus_handles(cx);
        cx.notify();
    }

    /// Close every tab (the tab menu's Close All Tabs, FindToolWindow.tsx:102).
    pub fn close_all_tabs(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        for tab in self.tabs.iter_mut() {
            if let Some(request) = tab.running.take() {
                host.cancel_request(request);
            }
        }
        self.tabs.clear();
        self.active = None;
        self.sync_tab_focus_handles(cx);
        cx.notify();
    }

    /// Close every tab but the selected one (the tab menu's Close Others,
    /// FindToolWindow.tsx:105).
    pub fn close_other_tabs(&mut self, cx: &mut Context<Self>) {
        let Some(keep) = self.active else { return };
        let host = ipc::host(cx);
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if index != keep
                && let Some(request) = tab.running.take()
            {
                host.cancel_request(request);
            }
        }
        let keep_tab = self.tabs.get(keep).cloned();
        self.tabs = keep_tab.into_iter().collect();
        self.active = if self.tabs.is_empty() { None } else { Some(0) };
        self.sync_tab_focus_handles(cx);
        cx.notify();
    }

    /// The tabs list, (index, title, pinned), for tests and the strip.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// Keeps one focus handle per tab (the toolbar button pattern).
    fn sync_tab_focus_handles(&mut self, cx: &mut Context<Self>) {
        if self.tab_focus_handles.len() != self.tabs.len() {
            self.tab_focus_handles = (0..self.tabs.len()).map(|_| tabbable(cx)).collect();
        }
    }

    pub fn active_tab_index(&self) -> Option<usize> {
        self.active
    }

    /// Restores the header's input, toggles and scope from `index`'s tab
    /// (the reference keeps one header per tab; the shell has one, so it
    /// re-syncs on switch, FindTabView's keyed remount).
    fn sync_header_from_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let pattern = tab.pattern.clone();
        self.case_sensitive = tab.case_sensitive;
        self.whole_word = tab.whole_word;
        self.is_regex = tab.is_regex;
        self.scope = tab.scope.clone();
        self.query_input.update(cx, |input, cx| input.set_value(pattern, window, cx));
    }

    /// openInFindWindow's tab accounting (windowStore.ts:68-103): a new
    /// search reuses the selected unpinned tab in place or appends, then the
    /// overflow drops the earliest unpinned one past MAX_TABS.
    fn push_or_reuse_tab(&mut self, cx: &mut Context<Self>) {
        let title = self.pattern(cx);
        let reused = match self.active.and_then(|i| self.tabs.get(i)) {
            Some(tab) if !tab.pinned && !self.open_in_new_tab => self.active,
            _ => None,
        };
        match reused {
            Some(index) => {
                if let Some(request) = self.tabs[index].running.take() {
                    ipc::host(cx).cancel_request(request);
                }
                let pinned = self.tabs[index].pinned;
                self.tabs[index] = FindTab { title, pinned, ..Default::default() };
                self.active = Some(index);
            }
            None => {
                self.tabs.push(FindTab { title, ..Default::default() });
                self.active = Some(self.tabs.len() - 1);
                while self.tabs.len() > MAX_FIND_TABS {
                    // The earliest unpinned spare, not the selected one
                    // unless it is the last option (windowStore.ts:85-94).
                    let selected = self.active;
                    let spare = self
                        .tabs
                        .iter()
                        .enumerate()
                        .filter(|(index, tab)| !tab.pinned && Some(*index) != selected)
                        .map(|(index, _)| index)
                        .next()
                        .or_else(|| self.tabs.iter().position(|tab| !tab.pinned))
                        .unwrap_or(0);
                    if let Some(request) = self.tabs[spare].running.take() {
                        ipc::host(cx).cancel_request(request);
                    }
                    self.tabs.remove(spare);
                    if let Some(active) = self.active {
                        self.active = if active == spare {
                            None
                        } else {
                            Some(active.saturating_sub(if active > spare { 1 } else { 0 }))
                        };
                    }
                    if self.active.is_none() {
                        self.active = self.tabs.len().checked_sub(1);
                    }
                }
                self.sync_tab_focus_handles(cx);
            }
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
            self.cancel_running(cx);
            if let Some(tab) = self.active_tab_mut() {
                tab.results = SearchResults::default();
                tab.running = None;
            }
            cx.notify();
            return;
        }
        let query = match self.scope.clone() {
            Some(scope) => build_query_scoped(&pattern, self.case_sensitive, self.whole_word, self.is_regex, scope),
            None => build_query(&pattern, self.case_sensitive, self.whole_word, self.is_regex),
        };
        self.push_or_reuse_tab(cx);
        let Some(active) = self.active else { return };
        // Snapshot the query into the tab so Rerun and header re-syncs replay it.
        {
            let tab = &mut self.tabs[active];
            tab.pattern = pattern.clone();
            tab.case_sensitive = self.case_sensitive;
            tab.whole_word = self.whole_word;
            tab.is_regex = self.is_regex;
            tab.scope = self.scope.clone();
            tab.title = pattern.clone();
            if let Some(request) = tab.running.take() {
                ipc::host(cx).cancel_request(request);
            }
            tab.results = SearchResults::default();
            tab.selected = None;
            tab.marks = ReplaceMarks::default();
            tab.replace_outcome = None;
        }
        let request = ipc::next_request_id();
        self.tabs[active].running = Some(request);
        cx.notify();

        let queue: EventQueue = Arc::default();
        let search = spawn_search(cx, request, query, queue.clone());
        let drain = cx.spawn_in(window, async move |this, cx| {
            let result = search.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            // Fold the drained events in on the UI side.
            let events: Vec<SearchEvent> = std::mem::take(&mut *queue.lock().unwrap());
            let _ = this.update_in(cx, move |find, _window, cx| {
                let Some(tab) = find.tabs.get_mut(active) else { return };
                for event in events {
                    match event {
                        SearchEvent::File { file } => tab.results.push_file(&file),
                        SearchEvent::Done { summary } => tab.results.complete(summary),
                    }
                }
                if tab.running == Some(request) {
                    tab.running = None;
                    if tab.results.outcome.is_none() {
                        let failed = match result {
                            Ok(()) => "search ended without a result".to_string(),
                            Err(e) => e.to_string(),
                        };
                        tab.results.outcome = Some(SearchOutcome::Failed(failed));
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
        let Some(tab) = self.active_tab_mut() else { return };
        if let Some(request) = tab.running.take() {
            ipc::host(cx).cancel_request(request);
            tab.results.outcome = Some(SearchOutcome::Cancelled);
            cx.notify();
        }
    }

    fn cancel_running(&mut self, cx: &App) {
        for tab in &mut self.tabs {
            if let Some(request) = tab.running.take() {
                ipc::host(cx).cancel_request(request);
            }
        }
    }

    fn toggle(&mut self, toggle: SearchToggle, cx: &mut Context<Self>) {
        match toggle {
            SearchToggle::Case => self.case_sensitive = !self.case_sensitive,
            SearchToggle::Word => self.whole_word = !self.whole_word,
            SearchToggle::Regex => self.is_regex = !self.is_regex,
            SearchToggle::NewTab => self.open_in_new_tab = !self.open_in_new_tab,
        }
        cx.notify();
    }

    fn replacement(&self, cx: &Context<Self>) -> String {
        self.replace_input.read(cx).value().to_string()
    }

    /// Whether every listed usage still shows: false once the search hit its
    /// limit (st.markCount capped), the reference's `allInScope` gate.
    fn all_in_scope(&self) -> bool {
        match self.active_tab() {
            Some(tab) => {
                matches!(&tab.results.outcome, Some(SearchOutcome::Complete { matches, files })
                    if *matches > 0 && *files > 0)
                    && tab.results.running_total < tab.results.total_matches()
            }
            None => false,
        }
    }

    /// The replace request's query half, rebuilt from the current toggles so
    /// the run uses what the results show.
    fn current_query(&self, cx: &Context<Self>) -> SearchQuery {
        build_query(&self.pattern(cx), self.case_sensitive, self.whole_word, self.is_regex)
    }

    /// Replace Selected / Replace All's shared runner, FindInFiles.tsx
    /// replaceUsages: runs the op, folds progress, marks usages done and
    /// re-searches when positions may have moved.
    fn replace_usages(&mut self, usages: &[Usage], all_in_scope: bool, window: &mut Window, cx: &mut Context<Self>) {
        if usages.is_empty() || self.replace_running.is_some() {
            return;
        }
        self.cancel_running(cx);
        self.replace_outcome = None;
        let request = ipc::next_request_id();
        self.replace_running = Some(request);
        self.replace_progress =
            Some(i18n::text_catalogs(cx).tx("Replacing… {done}/{total} files", &[("done", "0"), ("total", "0")]));
        cx.notify();

        let query = self.current_query(cx);
        let replacement = self.replacement(cx);
        let preserve_case = self.preserve_case;
        let pattern = query.pattern.clone();
        let is_regex = query.is_regex;
        let empty_groups: Vec<FileGroup> = Vec::new();
        let empty_marks = ReplaceMarks::default();
        let groups_now = self.active_tab().map(|t| &t.results.groups).unwrap_or(&empty_groups);
        let marks_now = self.active_tab().map(|t| &t.marks).unwrap_or(&empty_marks);
        let targets = if all_in_scope { skip_targets(groups_now, marks_now) } else { replace_targets(usages) };
        let requested = usages.len() as u32;
        // Owned copy for the 'static drain closure; the borrow can't escape.
        let usages: Vec<Usage> = usages.to_vec();
        let queue: ReplaceEventQueue = Arc::default();
        let run =
            spawn_replace(cx, request, query, replacement.clone(), preserve_case, targets, all_in_scope, queue.clone());
        let drain = cx.spawn_in(window, async move |this, cx| {
            let result = run.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let events: Vec<ReplaceEvent> = std::mem::take(&mut *queue.lock().unwrap());
            let _ = this.update_in(cx, move |find, window, cx| {
                if find.replace_running != Some(request) {
                    return;
                }
                find.replace_running = None;
                find.replace_progress = None;
                let mut folded = ReplaceEvents::default();
                for event in &events {
                    folded.fold(event);
                }
                match folded.summary {
                    Some(summary) => {
                        // FindInFiles.tsx: lines may have moved (multi-line
                        // replacement or match, run stopped, a target no longer
                        // matched): search again instead of trusting stale rows.
                        let rerun = summary.cancelled
                            || replacement.contains('\n')
                            || replacement.contains("\\n")
                            || may_match_line_break(&pattern, is_regex)
                            || summary.replacements < requested;
                        find.replace_outcome = Some(ReplaceOutcome::Done { text: summary_text(cx, &summary), rerun });
                        if !rerun && let Some(tab) = find.active_tab_mut() {
                            for u in usages {
                                tab.marks.done.insert(u.key());
                            }
                        }
                    }
                    None => {
                        let failed = match result {
                            Ok(()) => "replace ended without a result".to_string(),
                            Err(e) => e.to_string(),
                        };
                        find.replace_outcome = Some(ReplaceOutcome::Failed(failed));
                    }
                }
                // Post-replace state: replaced usages disappear from the view
                // (FindToolWindow.tsx rerunFindTab after the run).
                find.run_search(window, cx);
                cx.notify();
            });
        });
        self._replace_drain = Some(drain);
    }

    /// Replace Selected, FindToolWindow.tsx: the lead row's pending usages.
    fn replace_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((group_idx, row_idx)) = self.active_tab().and_then(|tab| tab.selected) else { return };
        let Some(tab) = self.active_tab() else { return };
        let Some(group) = tab.results.groups.get(group_idx) else { return };
        let Some(row) = group.matches.get(row_idx) else { return };
        let usage = Usage { path: group.path.clone(), line: row.line, col: row.range.0 };
        if tab.marks.excluded.contains(&usage.key()) || tab.marks.done.contains(&usage.key()) {
            return;
        }
        self.replace_usages(std::slice::from_ref(&usage), false, window, cx);
    }

    /// Replace All, FindToolWindow.tsx confirmReplaceAll: every pending usage,
    /// or every match in the scope past the search's limit. IDEA asks first
    /// when the results span more than one file (FindInFiles.tsx:323).
    fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active_tab) = self.active_tab() else { return };
        let pending = pending_usages(&active_tab.results.groups, &active_tab.marks);
        let all_in_scope = self.all_in_scope();
        if pending.is_empty() || self.replace_running.is_some() {
            return;
        }
        let (_, files) = count_usages(&pending);
        if all_in_scope || files > 1 {
            self.confirm_replace_all = true;
            cx.notify();
        } else {
            self.replace_usages(&pending, false, window, cx);
        }
    }

    /// The confirm's Replace button, ReplaceAllConfirmation.tsx ok: "Replace".
    fn confirm_replace_all_ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_replace_all = false;
        let pending = self.active_tab().map(|tab| pending_usages(&tab.results.groups, &tab.marks)).unwrap_or_default();
        self.replace_usages(&pending, self.all_in_scope(), window, cx);
    }

    fn toggle_replace_mode(&mut self, cx: &mut Context<Self>) {
        self.replace_mode = !self.replace_mode;
        cx.notify();
    }

    fn toggle_preserve_case(&mut self, cx: &mut Context<Self>) {
        self.preserve_case = !self.preserve_case;
        cx.notify();
    }

    /// ⌫ on the lead row, FindToolWindow.tsx exclude (⌫): toggle its exclusion.
    fn exclude_selected(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab_mut() else { return };
        let Some((group_idx, row_idx)) = tab.selected else { return };
        let Some(group) = tab.results.groups.get(group_idx) else { return };
        let Some(row) = group.matches.get(row_idx) else { return };
        let key = Usage { path: group.path.clone(), line: row.line, col: row.range.0 }.key();
        if !tab.marks.excluded.remove(&key) {
            tab.marks.excluded.insert(key);
        }
        cx.notify();
    }

    /// Replace › Preview, FindToolWindow.tsx previewReplace: loads the lead
    /// row's before/after through the replace_preview op and emits it for the
    /// shell's diff surface (not in this file).
    fn preview_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab() else { return };
        let Some((group_idx, row_idx)) = tab.selected else { return };
        let Some(group) = tab.results.groups.get(group_idx) else { return };
        let Some(row) = group.matches.get(row_idx) else { return };
        let path = group.path.clone();
        let line = row.line;
        // The preview shows the lead row's file with its pending usages
        // replaced (replaceFlow.ts loadReplacePreview's `only`).
        let usages = pending_usages(std::slice::from_ref(group), &tab.marks);
        let only = if usages.is_empty() {
            None
        } else {
            Some(replace_targets(&usages).first().and_then(|t| t.only.clone()).unwrap_or_default())
        };
        let query = self.current_query(cx);
        let replacement = self.replacement(cx);
        let preserve_case = self.preserve_case;
        let preview = spawn_replace_preview(cx, query, replacement, preserve_case, path.clone(), only);
        cx.spawn_in(window, async move |this, cx| {
            let result = preview.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |find, _window, cx| match result {
                Ok(p) => cx.emit(FindToolWindowEvent::ReplacePreview { path, before: p.before, after: p.after, line }),
                Err(e) => {
                    // The reference notifies "Preview failed"; the summary
                    // line is this port's notification surface.
                    find.replace_outcome = Some(ReplaceOutcome::Failed(tx(
                        cx,
                        "Preview failed: {message}",
                        &[("message", e.to_string())],
                    )));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn activate_match(&mut self, path: &std::path::Path, line: u32, col: u32, cx: &mut Context<Self>) {
        cx.emit(FindToolWindowEvent::OpenFile { path: path.to_path_buf(), line, col });
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            if self.confirm_replace_all {
                // The confirm's Cancel, ReplaceAllConfirmation.tsx cancel.
                self.confirm_replace_all = false;
                cx.notify();
            } else if let Some(request) = self.replace_running.take() {
                // Replace is cancellable between files, replaceFlow.ts cancel.
                ipc::host(cx).cancel_request(request);
                cx.notify();
            } else if self.active_tab().is_some_and(|tab| tab.running.is_some()) {
                self.cancel_search(cx);
            }
            return;
        }
        if event.keystroke.key == "backspace" && self.replace_mode {
            self.exclude_selected(cx);
        }
    }

    /// The toggle buttons row: Aa (case), ab (word), .* (regex), and Cancel
    /// while a search runs. Active toggles take the accent; rest, muted ink.
    /// Each is a tab stop with its own focus handle (the stripe button
    /// pattern), Enter/space activates, focus visible is the accent wash.
    fn toggles(&self, cx: &Context<Self>) -> Div {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        let mut row = div().flex().items_center().gap(px(spacing.one));
        for toggle in SearchToggle::ALL {
            let on = match toggle {
                SearchToggle::Case => self.case_sensitive,
                SearchToggle::Word => self.whole_word,
                SearchToggle::Regex => self.is_regex,
                SearchToggle::NewTab => self.open_in_new_tab,
            };
            let focus = self.toggle_focus_handles[toggle as usize].clone();
            // The footer checkbox port (FindInFiles.tsx:920) is a labelled
            // switch in the toggle row, not a glyph button.
            let text = match toggle {
                SearchToggle::NewTab => Some(i18n::text_catalogs(cx).tx("Open results in new tab", &[])),
                _ => None,
            };
            let mut button = div()
                .id(toggle.aria_key())
                .role(Role::Switch)
                .aria_label(i18n::text_catalogs(cx).tx(toggle.aria_key(), &[]))
                .track_focus(&focus)
                .tab_index(0)
                .when(text.is_none(), |el| el.w(px(SUMMARY_HEIGHT)))
                .when_some(text.clone(), |el, text| {
                    el.h(px(SUMMARY_HEIGHT))
                        .px(px(spacing.two))
                        .child(Label::new(text).font_family(typography.font_ui).text_size(px(typography.fs_small)))
                })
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
                }));
            if text.is_none() {
                button = button
                    .child(Label::new(toggle.label()).font_family(typography.font_ui).text_size(px(typography.fs_ui)));
            }
            button = if on {
                button
                    .bg(theme.accent())
                    .text_color(theme.island())
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            } else {
                button
                    .text_color(theme.ink_muted())
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover).text_color(theme.ink_secondary()))
                    .focus_visible(|s| {
                        s.bg(theme.palette.bg_stripe_hover)
                            .text_color(theme.ink())
                            .border_1()
                            .border_color(theme.focus_ring())
                    })
            };
            row = row.child(button);
        }
        if self.active_tab().is_some_and(|tab| tab.running.is_some()) {
            let cancel_focus = self.cancel_focus_handle.clone();
            row = row.child(
                div()
                    .id("cancel-search")
                    .role(Role::Button)
                    .aria_label(i18n::text_catalogs(cx).tx("Cancel search", &[]))
                    .track_focus(&cancel_focus)
                    .tab_index(0)
                    .h(px(SUMMARY_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .on_click(cx.listener(|find, _: &ClickEvent, _, cx| find.cancel_search(cx)))
                    .on_key_down(cx.listener(|find, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            find.cancel_search(cx);
                        }
                    }))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Cancel", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            );
        }
        // Rerun (FindToolWindow.tsx:509-518's per-tab Rerun arm, this
        // pane's single search): re-runs the current pattern and toggles
        // once a search finished; hidden while one runs (Cancel owns it).
        let tab_state = self.active_tab().map(|tab| (tab.running.is_none(), tab.results.outcome.is_some()));
        if tab_state.is_some_and(|(idle, done)| idle && done) && !self.pattern(cx).trim().is_empty() {
            row = row.child(
                div()
                    .id("rerun-search")
                    .role(Role::Button)
                    .aria_label(i18n::text_catalogs(cx).tx("Rerun", &[]))
                    .h(px(SUMMARY_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|find, _: &ClickEvent, window, cx| find.run_search(window, cx)))
                    .on_key_down(cx.listener(|find, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            find.run_search(window, cx);
                        }
                    }))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Rerun", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            );
        }
        row
    }

    /// The results line, FindToolWindow.tsx's summary; the count shape is the
    /// per-variant key set (the ICU-plural named key the TS side reads needs
    /// plural formatting the port's i18n does not do, so one key per
    /// matches×files plural variant).
    fn summary_line(&self, cx: &App) -> Option<String> {
        let tx = i18n::text_catalogs(cx);
        let outcome = self.active_tab().and_then(|tab| tab.results.outcome.clone());
        match &outcome {
            Some(SearchOutcome::Complete { matches, files }) => {
                let (m, f) = (matches.to_string(), files.to_string());
                let (key, params) = match (*matches, *files) {
                    (1, 1) => ("1 match in 1 file", vec![]),
                    (1, _) => ("1 match in {files} files", vec![("files", f)]),
                    (_, 1) => ("{matches} matches in 1 file", vec![("matches", m)]),
                    (_, _) => ("{matches} matches in {files} files", vec![("matches", m), ("files", f)]),
                };
                let borrowed: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
                Some(tx.tx(key, &borrowed))
            }
            Some(SearchOutcome::Cancelled) => Some(tx.tx("Cancelled", &[])),
            Some(SearchOutcome::Failed(message)) => Some(tx.tx("Search failed: {message}", &[("message", message)])),
            None if self.active_tab().is_some_and(|tab| tab.running.is_some()) => Some(tx.tx("Searching…", &[])),
            None => None,
        }
    }

    /// FindTabs (FindToolWindow.tsx:71-110): one compact tab per search,
    /// pin dot, close ✕ per tab. Selection re-syncs the header from the
    /// tab's stored query (FindTabView's keyed remount on the TS side).
    fn search_tabs(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.small;
        let tx = i18n::text_catalogs(cx);
        if self.tab_focus_handles.len() != self.tabs.len() {
            return div().id("find-tabs-placeholder").into_any_element();
        }
        let weak = cx.entity().downgrade();
        let mut row = div()
            .id("find-tabs")
            .role(Role::TabList)
            .aria_label(tx.tx("Searches", &[]))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(28.))
            .overflow_x_scroll()
            .border_b_1()
            .border_color(theme.hairline());
        for (index, tab) in self.tabs.iter().enumerate() {
            let weak = weak.clone();
            let active = self.active_tab_index() == Some(index);
            let focus = self.tab_focus_handles[index].clone();
            let mut el = div()
                .id(SharedString::from(format!("find-tab-{index}")))
                .role(Role::Tab)
                .aria_label(tab.title.clone())
                .aria_selected(active)
                .track_focus(&focus)
                .tab_index(0)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(spacing.one))
                .h(px(20.))
                .px(px(spacing.two))
                .rounded(px(radius))
                .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                .when(active, |el| {
                    el.bg(theme.palette.bg_tab_selected).border_1().border_color(theme.palette.border_tab_selected)
                })
                .when(!active, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                .on_click(cx.listener(move |find, _: &ClickEvent, window, cx| find.select_tab(index, window, cx)))
                .on_key_down(cx.listener(move |find, event: &KeyDownEvent, window, cx| {
                    if key_activates(event) {
                        find.select_tab(index, window, cx);
                    }
                }))
                // The per-tab context menu (FindToolWindow.tsx:94-110),
                // IDEA's content tab rows on the tab that was right-clicked.
                .context_menu(move |menu, _window, cx| {
                    let tx = i18n::text_catalogs(cx);
                    let close = tx.tx("Close Tab", &[]);
                    let close_all = tx.tx("Close All Tabs", &[]);
                    let close_others = tx.tx("Close Other Tabs", &[]);
                    let pinned = cx_weak_update(cx, &weak, |find, _| find.tab_pinned(index)).unwrap_or(false);
                    let pin_label = if pinned { tx.tx("Unpin Tab", &[]) } else { tx.tx("Pin Tab", &[]) };
                    let others = cx_weak_update(cx, &weak, |find, _| find.tabs_many(index)).unwrap_or(false);
                    let weak = weak.clone();
                    menu.item(PopupMenuItem::new(close).on_click({
                        let weak = weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |find, cx| find.close_tab(index, cx)).ok();
                        }
                    }))
                    .item(PopupMenuItem::new(close_all).on_click({
                        let weak = weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |find, cx| find.close_all_tabs(cx)).ok();
                        }
                    }))
                    .item(PopupMenuItem::new(close_others).disabled(!others).on_click({
                        let weak = weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |find, cx| find.close_other_tabs_than(index, cx)).ok();
                        }
                    }))
                    .separator()
                    .item(PopupMenuItem::new(pin_label).on_click({
                        let weak = weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |find, cx| find.toggle_pin_tab(index, cx)).ok();
                        }
                    }))
                })
                .child(
                    Label::new(tab.title.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .whitespace_nowrap(),
                );
            if tab.pinned {
                // The pinned marker, Tabs.tsx's pin glyph: a plain dot here.
                el = el.child(
                    div()
                        .id(SharedString::from(format!("find-tab-pin-{index}")))
                        .w(px(6.))
                        .h(px(6.))
                        .rounded_full()
                        .bg(theme.accent()),
                );
            }
            // The close ✕, Tabs.tsx's tab close button; title from the aria
            // pattern of the editor strip's close.
            el = el.child(
                div()
                    .id(SharedString::from(format!("find-tab-close-{index}")))
                    .role(Role::Button)
                    .aria_label(tx.tx("Close Tab", &[]))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(16.))
                    .h(px(16.))
                    .rounded(px(radius))
                    .text_color(theme.ink_muted())
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover).text_color(theme.ink()))
                    .on_click(cx.listener(move |find, _event: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        find.close_tab(index, cx);
                    }))
                    .on_key_down(cx.listener(move |find, _event: &KeyDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        find.close_tab(index, cx);
                    }))
                    .child(Label::new("\u{d7}").font_family(typography.font_ui).text_size(px(typography.fs_small))),
            );
            row = row.child(el);
        }
        row.into_any_element()
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        div()
            .id("find-header")
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .border_b_1()
            .border_color(theme.hairline())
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
            .child(
                div()
                    .id("find-replace-mode-toggle")
                    .role(Role::Switch)
                    .aria_label(i18n::text_catalogs(cx).tx("Toggle Replace mode", &[]))
                    .track_focus(&self.replace_focus_handles[0])
                    .tab_index(0)
                    .h(px(SUMMARY_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .on_click(cx.listener(|find, _: &ClickEvent, _, cx| find.toggle_replace_mode(cx)))
                    .on_key_down(cx.listener(|find, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            find.toggle_replace_mode(cx);
                        }
                    }))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Replace", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
    }

    /// The Replace field row, FindInFiles.tsx s.replace block: the replace
    /// input plus its preserve-case toggle (the reference's Aa on the second
    /// field, Alt+E).
    fn replace_field(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        let on = self.preserve_case;
        let mut button = div()
            .id("find-preserve-case")
            .role(Role::Switch)
            .aria_label(i18n::text_catalogs(cx).tx("Preserve case (Alt+E)", &[]))
            .track_focus(&self.preserve_case_focus_handle)
            .tab_index(0)
            .w(px(SUMMARY_HEIGHT))
            .h(px(SUMMARY_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius))
            .on_click(cx.listener(|find, _: &ClickEvent, _, cx| find.toggle_preserve_case(cx)))
            .on_key_down(cx.listener(|find, event: &KeyDownEvent, _, cx| {
                if key_activates(event) {
                    find.toggle_preserve_case(cx);
                }
            }))
            .child(Label::new("Aa").font_family(typography.font_ui).text_size(px(typography.fs_ui)));
        button = if on {
            button
                .bg(theme.accent())
                .text_color(theme.island())
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
        } else {
            button
                .text_color(theme.ink_muted())
                .hover(|s| s.bg(theme.palette.bg_toolbar_hover).text_color(theme.ink_secondary()))
                .focus_visible(|s| {
                    s.bg(theme.palette.bg_stripe_hover)
                        .text_color(theme.ink())
                        .border_1()
                        .border_color(theme.focus_ring())
                })
        };
        div()
            .id("find-replace-field")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .id("find-replace-input")
                    .flex_1()
                    .min_w_0()
                    .on_key_down(cx.listener(|find, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" && find.replace_mode {
                            find.replace_selected(window, cx);
                        }
                    }))
                    .child(
                        Input::new(&self.replace_input)
                            .h(px(SUMMARY_HEIGHT + spacing.two))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            )
            .child(button)
    }

    fn summary_row(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut row = div()
            .id("find-summary")
            .flex()
            .items_center()
            .min_h(px(SUMMARY_HEIGHT))
            .px(px(spacing.two))
            .gap(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            // ftw css .summary: fs-ui 13, not the small 12 (FTW.module.css:41).
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui));
        let (text, text_color) = if let Some(progress) = &self.replace_progress {
            (Some(progress.clone()), theme.ink_muted())
        } else if let Some(outcome) = &self.replace_outcome {
            match outcome {
                // A warning when files failed or stayed unsaved, like the
                // reference notification level.
                ReplaceOutcome::Done { text, .. } => (Some(text.clone()), theme.ink_muted()),
                ReplaceOutcome::Failed(message) => {
                    (Some(tx(cx, "Replace failed: {message}", &[("message", message.clone())])), theme.danger())
                }
            }
        } else {
            let text_color = match &self.active_tab().and_then(|tab| tab.results.outcome.clone()) {
                Some(SearchOutcome::Failed(_)) => theme.danger(),
                Some(SearchOutcome::Complete { matches, files }) if *matches == 0 && *files == 0 => theme.ink_faint(),
                _ => theme.ink_muted(),
            };
            (self.summary_line(cx), text_color)
        };
        if let Some(text) = text {
            row = row.text_color(text_color).child(Label::new(text));
        }
        // FindToolWindow.tsx: `· N excluded` while usages are excluded; the
        // separator is punctuation, not copy, so only `{count} excluded`
        // goes through the catalog.
        let excluded_count = self.active_tab().map(|tab| tab.marks.excluded.len()).unwrap_or(0);
        if excluded_count > 0 {
            let count = excluded_count.to_string();
            row = row.child(
                Label::new(format!(
                    "· {}",
                    i18n::text_catalogs(cx).tx("{count} excluded", &[("count", count.as_str())])
                ))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink_faint()),
            );
        }
        row
    }

    /// One match row: mono line number, mono line text, accent highlight on
    /// the UTF-16 match range. Click/Enter opens the file.
    fn match_row(&self, group_idx: usize, row_idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let empty: Vec<FileGroup> = Vec::new();
        let group = &self.active_tab().map(|tab| &tab.results.groups).unwrap_or(&empty)[group_idx];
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
        // The lead row, the reference's `selected`: Replace Selected acts on it
        // and it takes the selection wash (FTW.module.css .tree selection).
        let is_selected = self.active_tab().is_some_and(|tab| tab.selected == Some((group_idx, row_idx)));
        let usage_key = Usage { path: group.path.clone(), line: row.line, col: row.range.0 }.key();
        let excluded = self.active_tab().is_some_and(|tab| tab.marks.excluded.contains(&usage_key));
        let done = self.active_tab().is_some_and(|tab| tab.marks.done.contains(&usage_key));
        div()
            .id(SharedString::from(format!("find-match-{group_idx}-{row_idx}")))
            .h(px(ROW_HEIGHT))
            // ftw css .tree rows sit at the tree's base padding (--space-2),
            // not an indented 16px; the line number leads the row.
            .pl(px(spacing.two))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one_half))
            .overflow_hidden()
            .when(is_selected, |el| el.bg(theme.palette.bg_stripe_selected))
            .when(!is_selected, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
            // Excluded usages show struck through and dimmed, FTW styles.excluded;
            // replaced ones fade out until the re-search lands.
            .when(excluded || done, |el| el.opacity(0.5))
            .on_click(cx.listener(move |find, event: &ClickEvent, _window, cx| {
                if let Some(tab) = find.active_tab_mut() {
                    tab.selected = Some((group_idx, row_idx));
                }
                // Cmd-click only selects (the tree's modifier click); a plain
                // click still opens the file.
                let cmd = matches!(event, ClickEvent::Mouse(m) if m.up.modifiers.platform);
                if !cmd {
                    find.activate_match(&path, line, col, cx);
                }
            }))
            .child(
                Label::new(row.display_line().to_string())
                    .id(SharedString::from(format!("find-line-no-{group_idx}-{row_idx}")))
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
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
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(matched.to_owned())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.accent())
                            .when(excluded, |el| el.line_through()),
                    )
                    .child(
                        Label::new(after.to_owned())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.ink()),
                    ),
            )
    }

    fn group_rows(&self, group_idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let empty: Vec<FileGroup> = Vec::new();
        let group = &self.active_tab().map(|tab| &tab.results.groups).unwrap_or(&empty)[group_idx];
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
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Label::new(group.matches.len().to_string())
                            .id(("find-group-count", group_idx))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_faint()),
                    ),
            )
            .children((0..group.matches.len()).map(|row_idx| self.match_row(group_idx, row_idx, cx)))
    }
}

/// Enter or space activates a toggle, the stripe-button key rule.
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

impl Render for FindToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let groups_len = self.active_tab().map(|tab| tab.results.groups.len()).unwrap_or(0);
        let running = self.active_tab().is_some_and(|tab| tab.running.is_some());
        let body = if running && groups_len == 0 {
            div()
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Searching…", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element()
        } else if groups_len == 0 {
            let tx = i18n::text_catalogs(cx);
            let note = match &self.active_tab().and_then(|tab| tab.results.outcome.clone()) {
                Some(SearchOutcome::Failed(message)) => message.clone(),
                Some(SearchOutcome::Complete { .. }) => tx.tx("No matches", &[]),
                Some(SearchOutcome::Cancelled) => tx.tx("Cancelled", &[]),
                None => tx.tx("Type a query and press Enter to search the project", &[]),
            };
            let color = match &self.active_tab().and_then(|tab| tab.results.outcome.clone()) {
                Some(SearchOutcome::Failed(_)) => theme.danger(),
                _ => theme.ink_muted(),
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
                .track_scroll(&self.scroll_handle)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children((0..groups_len).map(|idx| self.group_rows(idx, cx)))
                .into_any_element()
        };
        // The replace action bar, FindToolWindow.tsx styles.replaceActions:
        // only in replace mode; Replace All stays disabled while the search
        // streams in.
        let actions = self.replace_actions(cx);
        // The Replace All confirmation, ReplaceAllConfirmation.tsx: an island
        // panel over the results, ok=Replace / cancel.
        let confirm = self.confirm_replace_all_element(cx);
        div()
            .id("find-tool-window")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            .when(self.tabs.len() > 1, |el| el.child(self.search_tabs(cx)))
            .child(self.header(cx))
            .when(self.replace_mode, |el| el.child(self.replace_field(cx)))
            .child(self.summary_row(cx))
            .child(
                // Relative wrapper so the overlay scrollbar hangs off the
                // results list's box, not the panel: the overlay's layout
                // bounds must equal the scroll viewport (gpui-base
                // scrollbar.rs viewport_from_layout), and it must stay a
                // sibling of the scroll container so the scroll offset
                // never translates it (gpui-fast div.rs begin_children).
                div()
                    .id("find-results-wrap")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(body)
                    // Themed scrollbar over the results list, global.css:279-299
                    // ::-webkit-scrollbar (the app-wide overlay style every scroll
                    // surface gets in the reference, incl. FindToolWindow's .tree):
                    // 10px track, transparent background, thumb inset by its 2px
                    // transparent border, radius 6, --scrollbar-thumb/hover
                    // (tokens.css:482-483).
                    .child(
                        div().id("find-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            Scrollbar::vertical(&self.scroll_handle)
                                .id("find-scrollbar-thumb")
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
                    ),
            )
            .when(self.replace_mode, |el| el.child(actions))
            .when(self.confirm_replace_all, |el| el.child(confirm))
    }
}

impl FindToolWindow {
    /// Small ghost button on the action bar, FindToolWindow.tsx Button small.
    fn action_button(
        &self,
        id: &str,
        label: &str,
        focus: gpui_kit::gpui::FocusHandle,
        disabled: bool,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + Clone + 'static,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        // The label is the catalog's (shared with the TS actions).
        let label = i18n::text_catalogs(cx).tx(label, &[]);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        let mut button = div()
            .id(SharedString::from(id.to_string()))
            .role(Role::Button)
            .aria_label(label.as_str())
            .track_focus(&focus)
            .tab_index(0)
            .h(px(SUMMARY_HEIGHT))
            .px(px(spacing.two))
            .flex()
            .items_center()
            .rounded(px(radius))
            .on_key_down(cx.listener({
                let on_click = on_click.clone();
                move |find, event: &KeyDownEvent, window, cx| {
                    if key_activates(event) {
                        (on_click)(find, window, cx);
                    }
                }
            }))
            .on_click(cx.listener(move |find, _: &ClickEvent, window, cx| (on_click)(find, window, cx)))
            .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
            .child(Label::new(label.as_str()).font_family(typography.font_ui).text_size(px(typography.fs_small)));
        if disabled {
            button = button.text_color(theme.ink_faint());
        } else {
            button = button.text_color(theme.ink_secondary()).hover(|s| s.bg(theme.palette.bg_toolbar_hover));
        }
        button
    }

    /// Replace-mode action bar, FindToolWindow.tsx replaceActions: Stop while
    /// a run is on, then Replace Selected (the lead row) and Replace All
    /// (after the confirm).
    fn replace_actions(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let mut bar = div()
            .id("find-replace-actions")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.one))
            .border_t_1()
            .border_color(theme.hairline());
        let busy = self.replace_running.is_some();
        if busy {
            // Stop cancels between files, replaceFlow.ts run.cancel.
            let focus = self.replace_focus_handles[1].clone();
            bar = bar.child(self.action_button(
                "find-replace-stop",
                "Stop",
                focus,
                false,
                move |find, _window, cx| {
                    if let Some(request) = find.replace_running.take() {
                        ipc::host(cx).cancel_request(request);
                        cx.notify();
                    }
                },
                cx,
            ));
        }
        let selected_pending = self.active_tab().and_then(|tab| {
            let (g, r) = tab.selected?;
            let group = tab.results.groups.get(g)?;
            let row = group.matches.get(r)?;
            Some(Usage { path: group.path.clone(), line: row.line, col: row.range.0 })
        });
        let selected_disabled = busy
            || selected_pending.as_ref().is_none_or(|u| {
                self.active_tab()
                    .is_none_or(|tab| tab.marks.excluded.contains(&u.key()) || tab.marks.done.contains(&u.key()))
            });
        // Preview opens the diff, FindToolWindow.tsx previewReplace
        // ("Preview Replacement", ghost, before Replace Selected); the
        // event's consumer lives in the shell.
        bar = bar.child(self.action_button(
            "find-replace-preview",
            "Preview Replacement",
            self.confirm_replace_focus_handle.clone(),
            busy || self.active_tab().is_none_or(|tab| tab.selected.is_none()),
            move |find, window, cx| find.preview_replace(window, cx),
            cx,
        ));
        bar = bar.child(self.action_button(
            "find-replace-selected",
            "Replace Selected",
            self.replace_focus_handles[2].clone(),
            selected_disabled,
            move |find, window, cx| find.replace_selected(window, cx),
            cx,
        ));
        // Replace All waits for the search to finish (FindToolWindow.tsx:
        // st.status === "searching" disables it).
        let all_pending =
            self.active_tab().map(|tab| pending_usages(&tab.results.groups, &tab.marks)).unwrap_or_default();
        let all_disabled = busy || all_pending.is_empty() || self.active_tab().is_some_and(|tab| tab.running.is_some());
        bar = bar.child(self.action_button(
            "find-replace-all",
            "Replace All",
            self.replace_focus_handles[3].clone(),
            all_disabled,
            move |find, window, cx| find.replace_all(window, cx),
            cx,
        ));
        bar
    }

    /// The Replace All confirm, ReplaceAllConfirmation.tsx: the counts line,
    /// the pattern/replacement values, and the notes; ok=Replace.
    fn confirm_replace_all_element(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.dialog;
        let pending = self.active_tab().map(|tab| pending_usages(&tab.results.groups, &tab.marks)).unwrap_or_default();
        let (usages, files) = count_usages(&pending);
        let all_in_scope = self.all_in_scope();
        let question = if all_in_scope {
            // Past the limit the backend replaces every match in the scope,
            // listed or not (ReplaceAllConfirmation.tsx note).
            tx(cx, "Replace every occurrence in the scope?", &[])
        } else {
            confirm_text(cx, usages, files)
        };
        let pattern = self.pattern(cx);
        let replacement = self.replacement(cx);
        let label = |text: String, mono: bool| {
            Label::new(if text.is_empty() { "(empty)".to_string() } else { text })
                .font_family(if mono { typography.font_mono } else { typography.font_ui })
                .text_size(px(if mono { typography.fs_code } else { typography.fs_ui }))
        };
        div()
            .id("find-replace-confirm")
            .role(Role::Dialog)
            .aria_label(i18n::text_catalogs(cx).tx("Replace All", &[]))
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.palette.bg_scrim)
            .child(
                div()
                    .id("find-replace-confirm-panel")
                    .w(px(360.0))
                    .p(px(spacing.four))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.two))
                    .rounded(px(radius))
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .shadow_md()
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Replace All", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(label(question, false).text_color(theme.ink()))
                    .child(
                        div()
                            .id("find-replace-confirm-values")
                            .flex()
                            .flex_col()
                            .gap(px(spacing.one))
                            .py(px(spacing.two))
                            .px(px(spacing.three))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .bg(theme.palette.bg_stripe_hover)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        Label::new(i18n::text_catalogs(cx).tx("Text to find", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_tiny))
                                            .text_color(theme.ink_faint()),
                                    )
                                    .child(label(pattern.clone(), true).text_color(theme.ink())),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        Label::new(i18n::text_catalogs(cx).tx("Replace with", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_tiny))
                                            .text_color(theme.ink_faint()),
                                    )
                                    .child(label(replacement.clone(), true).text_color(theme.ink())),
                            ),
                    )
                    .when(all_in_scope, |el| {
                        el.child(
                            Label::new(
                                i18n::text_catalogs(cx).tx(
                                    "The search hit its limit, so it runs again to find any additional matches.",
                                    &[],
                                ),
                            )
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                        )
                    })
                    .when(self.active_tab().is_some_and(|tab| !tab.marks.excluded.is_empty()), |el| {
                        el.child(
                            Label::new(i18n::text_catalogs(cx).tx("Excluded usages are skipped.", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(spacing.one))
                            .child(self.action_button(
                                "find-replace-confirm-cancel",
                                "Cancel",
                                self.confirm_cancel_focus_handle.clone(),
                                false,
                                move |find, _window, cx| {
                                    find.confirm_replace_all = false;
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(self.action_button(
                                "find-replace-confirm-ok",
                                "Replace",
                                self.confirm_replace_focus_handle.clone(),
                                false,
                                move |find, window, cx| find.confirm_replace_all_ok(window, cx),
                                cx,
                            )),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FileGroup, MatchRow, SearchOutcome, SearchResults, SearchToggle, Usage, build_query, build_query_scoped,
        confirm_parts, count_usages, directory_scope, may_match_line_break, pending_usages, replace_targets,
        skip_targets, summary_parts,
    };
    use ide_core::RequestId;
    use ide_gpui::platform::i18n;
    use ide_host::ops::search::SearchEvent;
    use ide_search::{FileMatches, LineMatch, ReplaceSummary, SearchQuery, SearchScope, SearchSummary};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    fn group(path: &str, starts: &[(u32, u32)]) -> FileGroup {
        FileGroup {
            path: PathBuf::from(path),
            rel_path: path.to_string(),
            matches: starts
                .iter()
                .map(|&(line, col)| MatchRow { line, text: String::new(), range: (col, col + 5) })
                .collect(),
        }
    }

    #[test]
    fn pending_usages_skip_excluded_and_done_marks() {
        // replaceFlow.ts pendingUsages.
        let groups = [group("/p/a.rs", &[(0, 3), (2, 3)]), group("/p/b.rs", &[(1, 0)])];
        let marks = super::ReplaceMarks::default();
        assert_eq!(pending_usages(&groups, &marks).len(), 3);
        let first = Usage { path: PathBuf::from("/p/a.rs"), line: 0, col: 3 };
        let mut marks = super::ReplaceMarks::default();
        marks.excluded.insert(first.key());
        let pending = pending_usages(&groups, &marks);
        assert_eq!(pending.len(), 2, "excluded usages drop out");
        assert!(!pending.contains(&first));
        marks.done.insert(Usage { path: PathBuf::from("/p/b.rs"), line: 1, col: 0 }.key());
        assert_eq!(pending_usages(&groups, &marks).len(), 1);
    }

    #[test]
    fn replace_targets_group_by_file_in_first_seen_order_with_only_positions() {
        // replaceFlow.ts replaceTargets.
        let usages = [
            Usage { path: PathBuf::from("/p/a.rs"), line: 0, col: 3 },
            Usage { path: PathBuf::from("/p/b.rs"), line: 1, col: 0 },
            Usage { path: PathBuf::from("/p/a.rs"), line: 2, col: 3 },
        ];
        let targets = replace_targets(&usages);
        assert_eq!(targets.len(), 2, "one target per file");
        assert_eq!(targets[0].path, ide_core::IpcPath::from(PathBuf::from("/p/a.rs")));
        assert_eq!(targets[0].only.as_deref(), Some(&[ide_core::Pos::new(0, 3), ide_core::Pos::new(2, 3)][..]));
        assert_eq!(targets[1].only.as_deref(), Some(&[ide_core::Pos::new(1, 0)][..]));
        assert!(targets[0].skip.is_none());
    }

    #[test]
    fn skip_targets_carry_excluded_and_done_positions() {
        // replaceFlow.ts skipTargets, the all_in_scope skip list.
        let groups = [group("/p/a.rs", &[(0, 3), (2, 3)])];
        let mut marks = super::ReplaceMarks::default();
        marks.excluded.insert(Usage { path: PathBuf::from("/p/a.rs"), line: 0, col: 3 }.key());
        marks.done.insert(Usage { path: PathBuf::from("/p/a.rs"), line: 2, col: 3 }.key());
        let targets = skip_targets(&groups, &marks);
        assert_eq!(targets.len(), 1);
        assert!(targets[0].only.is_none());
        assert_eq!(targets[0].skip.as_deref(), Some(&[ide_core::Pos::new(0, 3), ide_core::Pos::new(2, 3)][..]));
    }

    #[test]
    fn confirm_and_summary_texts_match_the_reference_words() {
        // replaceFlow.ts confirmText / summaryText, rendered through the
        // English catalog like i18n.rs's own tests do.
        let catalog = i18n::TextCatalog::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
            "en",
        )
        .expect("English catalog loads");
        let render = |key, params: Vec<(&str, String)>| {
            let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
            catalog.tx(key, &borrowed)
        };
        assert_eq!(render(confirm_parts(1, 1).0, confirm_parts(1, 1).1), "Replace 1 occurrence in 1 file?");
        assert_eq!(render(confirm_parts(3, 1).0, confirm_parts(3, 1).1), "Replace 3 occurrences in 1 file?");
        assert_eq!(render(confirm_parts(3, 2).0, confirm_parts(3, 2).1), "Replace 3 occurrences in 2 files?");
        let groups = [group("/p/a.rs", &[(0, 3), (2, 3)]), group("/p/b.rs", &[(1, 0)])];
        assert_eq!(count_usages(&pending_usages(&groups, &super::ReplaceMarks::default())), (3, 2));
        let summary =
            ReplaceSummary { files: 2, replacements: 3, failed: 1, unsaved: 1, cancelled: false, elapsed_ms: 5 };
        let (key, params) = summary_parts(&summary);
        assert_eq!(render(key, params), "Replaced 3 occurrences in 2 files (1 failed, 1 not saved: changed on disk)");
        let cancelled = ReplaceSummary { cancelled: true, files: 1, replacements: 1, ..Default::default() };
        let (key, params) = summary_parts(&cancelled);
        assert_eq!(render(key, params), "Stopped after replacing 1 occurrence in 1 file");
    }

    #[test]
    fn line_break_detection_covers_plain_regex_and_negated_classes() {
        // replaceFlow.ts mayMatchLineBreak.
        assert!(may_match_line_break("a\nb", false));
        assert!(!may_match_line_break("ab", false));
        assert!(may_match_line_break("a\\sb", true));
        assert!(may_match_line_break("[^x]", true));
        assert!(!may_match_line_break("a.b", true));
        assert!(!may_match_line_break("\\d+", true));
    }

    fn temp_project() -> (tempfile::TempDir, std::path::PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src").join("a.rs"), "fn alpha() {}\nfn beta() {}\nfn alpha() {}\n").unwrap();
        std::fs::write(root.join("b.txt"), "alpha beta\n").unwrap();
        let path = root.clone();
        (base, path)
    }

    /// Spawns `search_start` on the host's runtime, events collected through
    /// the same `ops::Channel` the op's direct call sites pass (spawn_search
    /// without a GPUI app): the stream plumbing is the running app's concern.
    fn spawn_search(
        host: &Arc<ide_host::Host>,
        request: RequestId,
        query: SearchQuery,
        queue: Arc<Mutex<Vec<SearchEvent>>>,
    ) -> tokio::task::JoinHandle<ide_core::IdeResult<()>> {
        let runtime = host.runtime.clone();
        let host = host.clone();
        runtime.spawn(async move {
            let events = queue.clone();
            let channel = ide_host::ops::Channel::new(move |event: SearchEvent| {
                events.lock().unwrap().push(event);
            });
            ide_host::ops::search::search_start(&host, super::WindowRegistry::MAIN, request, query, channel).await
        })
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
    fn scoped_query_carries_the_directory_scope() {
        let scope = SearchScope::Directory { path: ide_core::IpcPath::from(std::path::PathBuf::from("/proj/src")) };
        let query = build_query_scoped("alpha", false, false, false, scope);
        assert!(matches!(query.scope, SearchScope::Directory { .. }));
        assert_eq!(query.pattern, "alpha");
        // The plain builder still defaults to project scope.
        assert!(matches!(build_query("a", false, false, false).scope, SearchScope::Project));
    }

    #[test]
    fn directory_scope_resolves_dir_file_and_outside() {
        let root = std::path::Path::new("/proj");
        let dir = directory_scope(root, Some(std::path::Path::new("/proj/src/gen")));
        assert!(matches!(dir, Some(SearchScope::Directory { .. })));
        let parent = directory_scope(root, Some(std::path::Path::new("/proj/src/main.rs")));
        assert!(
            matches!(parent, Some(SearchScope::Directory { ref path }) if path.as_ref() == std::path::Path::new("/proj/src"))
        );
        assert!(directory_scope(root, None).is_none());
        assert!(directory_scope(root, Some(std::path::Path::new("/elsewhere/x"))).is_none(), "outside the project");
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
        let host = crate::test_host::TestHost::adopting_base(base, &root);
        let query = build_query("alpha", false, false, false);
        let queue: Arc<Mutex<Vec<SearchEvent>>> = Arc::default();
        let request = RequestId::next();
        let search = spawn_search(host.host(), request, query, queue.clone());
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
    }

    #[test]
    fn cancel_stops_a_running_search_and_the_stream_reports_cancelled() {
        let (base, root) = temp_project();
        let host = crate::test_host::TestHost::adopting_base(base, &root);
        let query = build_query("alpha", false, false, false);
        let queue: Arc<Mutex<Vec<SearchEvent>>> = Arc::default();
        let request = RequestId::next();
        let search = spawn_search(host.host(), request, query, queue.clone());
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
    }

    #[test]
    fn an_empty_pattern_search_reports_no_matches_honestly() {
        let (base, root) = temp_project();
        let host = crate::test_host::TestHost::adopting_base(base, &root);
        let query = build_query("", false, false, false);
        let queue: Arc<Mutex<Vec<SearchEvent>>> = Arc::default();
        let request = RequestId::next();
        let search = spawn_search(host.host(), request, query, queue.clone());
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
    }

    // The tab menu's close rows (FindToolWindow.tsx:98-110) over the live
    // pane entity: seeded tabs, no in-flight search (host installed only
    // because the close paths cancel through it).
    #[gpui_kit::test]
    fn tab_menu_close_rows_shape_the_strip(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{AppContext as _, Bounds, WindowBounds, WindowOptions, px, size};
        let host = crate::test_host::TestHost::with_temp_base().0;
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.background_executor().allow_parking();
            ide_gpui::platform::theme::init(
                cx,
                ide_gpui::platform::theme::Theme::new(ide_gpui::platform::theme::ThemeMode::Light),
            );
            let _ = ide_gpui::platform::i18n::init(
                cx,
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
                None,
                "en",
            );
            ide_gpui::platform::ipc::set_host(cx, host.host().clone());
            let bounds = Bounds { origin: Default::default(), size: size(px(900.), px(700.)) };
            let (_window, find) = gpui_kit::open_window(
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                cx,
                |window, cx| cx.new(|cx| super::FindToolWindow::new(window, cx)),
            )
            .unwrap();
            let _ = cx.update_window(_window, |_, _window, cx| {
                find.update(cx, |find, cx| {
                    for title in ["a", "b", "c"] {
                        find.tabs.push(super::FindTab { title: title.to_string(), ..Default::default() });
                    }
                    find.active = Some(1);
                    find.sync_tab_focus_handles(cx);
                    // Pin the middle tab: the menu label reads it, close
                    // others keep it.
                    find.toggle_pin_tab(1, cx);
                    assert!(find.tab_pinned(1));
                    assert!(find.tabs_many(0));
                    find.close_other_tabs_than(1, cx);
                    assert_eq!(find.tab_count(), 1, "close others keeps the target");
                    assert_eq!(find.active_tab_index(), Some(0));
                    find.close_all_tabs(cx);
                    assert_eq!(find.tab_count(), 0);
                    assert_eq!(find.active_tab_index(), None);
                });
            });
        });
    }

    // The NewTab toggle (FindInFiles.tsx s.newTab): on, a search appends
    // instead of reusing the selected unpinned tab (push_or_reuse_tab).
    #[gpui_kit::test]
    fn new_tab_toggle_appends_instead_of_reusing(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{AppContext as _, Bounds, WindowBounds, WindowOptions, px, size};
        let host = crate::test_host::TestHost::with_temp_base().0;
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.background_executor().allow_parking();
            ide_gpui::platform::theme::init(
                cx,
                ide_gpui::platform::theme::Theme::new(ide_gpui::platform::theme::ThemeMode::Light),
            );
            let _ = ide_gpui::platform::i18n::init(
                cx,
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
                None,
                "en",
            );
            ide_gpui::platform::ipc::set_host(cx, host.host().clone());
            let bounds = Bounds { origin: Default::default(), size: size(px(900.), px(700.)) };
            let (_window, find) = gpui_kit::open_window(
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                cx,
                |window, cx| cx.new(|cx| super::FindToolWindow::new(window, cx)),
            )
            .unwrap();
            let _ = cx.update_window(_window, |_, _window, cx| {
                find.update(cx, |find, cx| {
                    find.tabs.push(super::FindTab { title: "old".to_string(), ..Default::default() });
                    find.active = Some(0);
                    find.sync_tab_focus_handles(cx);
                    find.toggle(super::SearchToggle::NewTab, cx);
                    assert!(find.open_in_new_tab);
                    find.push_or_reuse_tab(cx);
                    assert_eq!(find.tab_count(), 2, "new tab on: the search appends");
                    find.toggle(super::SearchToggle::NewTab, cx);
                    find.push_or_reuse_tab(cx);
                    assert_eq!(find.tab_count(), 2, "off: the selected unpinned tab reuses");
                });
            });
        });
    }
}
