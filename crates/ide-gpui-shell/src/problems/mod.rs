//! Problems tool window, the ProblemsView.tsx slice: grouped by file, severity
//! label, click/Enter jumps to file:line in the editor. Diagnostics come from
//! the host's IdeEvent broadcast (the same stream the React app's
//! diagnostics.ts consumes), full per-(file, producer) replacements.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{Diagnostic, IdeEvent, Severity};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// ProblemsView.tsx ViewState["tab"]: which scope the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProblemsScope {
    #[default]
    File,
    Project,
}

impl ProblemsScope {
    /// ProblemsView.tsx setTab / the tab ids of ProblemsTabs.
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "file" => Some(Self::File),
            "project" => Some(Self::Project),
            _ => None,
        }
    }
}

/// The scope the File tab's rows come from: None when no file is open, the
/// count then falls back to zero (ProblemsTabs' `current ? … : 0`).
#[derive(Clone, Debug, Default)]
struct FileScope {
    path: Option<PathBuf>,
    counts: SeverityCounts,
}

/// Row height: --h-row (tokens.css:354) / 22px compact (:1593). The value
/// comes from the theme's density tokens at render time; this const is only
/// for tests and callers without a theme.
pub const ROW_HEIGHT: f32 = 24.0;

/// The row height this window renders with, density-aware: --h-row normal
/// 24px / compact 22px (tokens.css:354, 1593).
pub fn row_height(theme: &IslandsTheme) -> f32 {
    theme.density_tokens().h_row
}

/// Toolbar strip height, --h-button (tokens.css), the history toolbar rhythm.
const TOOLBAR_HEIGHT: f32 = 28.0;

/// Preview pane height, the SE preview pane's strip size.
const PREVIEW_HEIGHT: f32 = 120.0;

/// Context rows around the problem line in the preview (SE PREVIEW_CONTEXT).
const PREVIEW_PAD: usize = 3;

/// Char cap per preview line (SE PREVIEW_LINE_CAP).
const PREVIEW_LINE_CAP: usize = 120;

/// Severity group for filtering, ProblemsView.tsx:136 `group()`: hint folds
/// into info.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeverityGroup {
    Error,
    Warning,
    Info,
}

impl SeverityGroup {
    /// The ProblemsToolbar toggle labels (ProblemsView.tsx:253-266).
    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }

    /// Whether the group's show toggle is on.
    pub fn is_on(self, show: ShowFilter) -> bool {
        match self {
            Self::Error => show.error,
            Self::Warning => show.warning,
            Self::Info => show.info,
        }
    }

    /// The ProblemsToolbar toggle titles (ProblemsView.tsx:249-266): the
    /// catalog key with a {count} slot, the row renders through tx().
    pub fn title_key(self) -> &'static str {
        match self {
            Self::Error => "Show Errors ({count})",
            Self::Warning => "Show Warnings ({count})",
            Self::Info => "Show Infos and Hints ({count})",
        }
    }
}

/// The severity's filter group, ProblemsView.tsx:136: hint counts as info.
fn severity_group(severity: Severity) -> SeverityGroup {
    match severity {
        Severity::Error => SeverityGroup::Error,
        Severity::Warning => SeverityGroup::Warning,
        Severity::Info | Severity::Hint => SeverityGroup::Info,
    }
}

/// The toolbar's show toggles, ViewState["show"]: error/warning/info booleans
/// that filter every group before rendering (ProblemsView.tsx:192).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowFilter {
    pub error: bool,
    pub warning: bool,
    pub info: bool,
}

impl Default for ShowFilter {
    fn default() -> Self {
        Self { error: true, warning: true, info: true }
    }
}

impl ShowFilter {
    /// Whether `severity` passes the filter.
    pub fn shows(&self, severity: Severity) -> bool {
        match severity_group(severity) {
            SeverityGroup::Error => self.error,
            SeverityGroup::Warning => self.warning,
            SeverityGroup::Info => self.info,
        }
    }

    /// One toggle button press (ViewState.toggle, ProblemsView.tsx:256+).
    pub fn toggle(&mut self, group: SeverityGroup) {
        match group {
            SeverityGroup::Error => self.error = !self.error,
            SeverityGroup::Warning => self.warning = !self.warning,
            SeverityGroup::Info => self.info = !self.info,
        }
    }
}

/// Per-group counts for the toolbar toggles, countSeverities over the whole
/// map with hint folded into info (ProblemsView.tsx:292).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeverityCounts {
    pub error: usize,
    pub warning: usize,
    pub info: usize,
}
/// (IPC convention), `display` is the 1-based "line:col" IDEA shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemRow {
    pub path: PathBuf,
    pub line: u32,
    pub col: u32,
    pub message: String,
    pub severity: Severity,
}

impl ProblemRow {
    /// The 1-based line:col the row shows.
    pub fn position(&self) -> String {
        format!("{}:{}", self.line + 1, self.col + 1)
    }

    /// The severity label (error/warning/info/hint), lowercase like IDEA's filter tabs.
    pub fn severity_label(&self) -> &'static str {
        match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
            Severity::Hint => "hint",
        }
    }

    /// The severity label the row shows: hint renders as info, the
    /// reference's icon set maps hint to the info icon (SEVERITY_ICON,
    /// ProblemsView.tsx:151).
    pub fn display_label(&self) -> &'static str {
        match self.severity {
            Severity::Hint => "info",
            _ => self.severity_label(),
        }
    }

    pub fn from_diagnostic(path: &Path, item: &Diagnostic) -> Self {
        Self {
            path: path.to_path_buf(),
            line: item.range.start.line,
            col: item.range.start.col,
            message: item.message.clone(),
            severity: item.severity,
        }
    }
}

/// The per-path, per-producer store diagnostics.ts keeps: each `Diagnostics`
/// event is a full replacement for one (path, source) pair; an empty list
/// removes the pair, and a path with no sources left disappears.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProblemsStore {
    by_path: BTreeMap<PathBuf, BTreeMap<String, Vec<ProblemRow>>>,
}

impl ProblemsStore {
    /// Applies one `Diagnostics` event, storeDiagnostics rules: empty items
    /// delete the source, a path left with no sources is dropped entirely.
    pub fn replace(&mut self, path: PathBuf, source: String, items: &[Diagnostic]) {
        if items.is_empty() {
            if let Some(sources) = self.by_path.get_mut(&path)
                && sources.remove(&source).is_some()
                && sources.is_empty()
            {
                self.by_path.remove(&path);
            }
            return;
        }
        let rows: Vec<ProblemRow> = items.iter().map(|item| ProblemRow::from_diagnostic(&path, item)).collect();
        self.by_path.entry(path).or_default().insert(source, rows);
    }

    /// The rows of one file, concatenated across producers, errors first
    /// then warnings, stable otherwise (sortProblems bySeverity).
    pub fn file_rows(&self, path: &Path) -> Vec<ProblemRow> {
        self.by_path
            .get(path)
            .map(|sources| {
                let mut rows: Vec<ProblemRow> = sources.values().flatten().cloned().collect();
                rows.sort_by_key(|row| severity_rank(row.severity));
                rows
            })
            .unwrap_or_default()
    }

    /// The grouped view the body renders: files in path order (BTreeMap),
    /// each with its concatenated, severity-sorted rows.
    pub fn groups(&self) -> Vec<(PathBuf, Vec<ProblemRow>)> {
        self.by_path
            .keys()
            .map(|path| (path.clone(), self.file_rows(path)))
            .filter(|(_, rows)| !rows.is_empty())
            .collect()
    }

    /// The filtered view the body renders: same grouping, rows cut to the
    /// toggles (fileNode's filter, ProblemsView.tsx:192).
    pub fn groups_filtered(&self, show: ShowFilter) -> Vec<(PathBuf, Vec<ProblemRow>)> {
        self.by_path
            .keys()
            .map(|path| (path.clone(), self.file_rows_filtered(path, show)))
            .filter(|(_, rows)| !rows.is_empty())
            .collect()
    }

    /// One file's rows under the filter.
    pub fn file_rows_filtered(&self, path: &Path, show: ShowFilter) -> Vec<ProblemRow> {
        self.file_rows(path).into_iter().filter(|row| show.shows(row.severity)).collect()
    }

    /// Counts per severity group, hint included in info.
    pub fn counts(&self) -> SeverityCounts {
        let mut counts = SeverityCounts::default();
        for row in self.by_path.values().flatten().flat_map(|rows| rows.1.iter()) {
            match severity_group(row.severity) {
                SeverityGroup::Error => counts.error += 1,
                SeverityGroup::Warning => counts.warning += 1,
                SeverityGroup::Info => counts.info += 1,
            }
        }
        counts
    }

    pub fn total(&self) -> usize {
        self.groups().iter().map(|(_, rows)| rows.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }
}

/// Error > warning > info > hint, sortProblems' severity order.
fn severity_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
        Severity::Hint => 3,
    }
}

/// Spawns `fs::fs_read_text` for the preview pane, the SE pane's feed
/// (SearchEverywhere spawn_read_text; previewText, ipc.ts:112).
pub fn spawn_read_text(cx: &App, path: PathBuf) -> tokio::task::JoinHandle<ide_core::IdeResult<String>> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    runtime.spawn(async move { ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, path).await })
}

/// The preview's visible lines around `line` (0-based input, 1-based out),
/// the SE preview_lines shape: a window of context, each line char-capped.
/// Pure, unit-testable.
pub fn preview_lines(text: &str, line: u32) -> Vec<(u32, String)> {
    let center = line as usize;
    // SourcePreview.tsx:128-129 clamps its window into the file (start at 0,
    // end at lines.length); a past-EOF center clamps onto the last line so a
    // short file still shows whole (defensive: a real problem line is always
    // in range).
    let total = text.lines().count();
    let center = center.min(total.saturating_sub(1));
    let start = center.saturating_sub(PREVIEW_PAD);
    let end = center + PREVIEW_PAD;
    let mut out = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        if idx < start {
            continue;
        }
        if idx > end {
            break;
        }
        let shown: String = raw.chars().take(PREVIEW_LINE_CAP).collect();
        out.push((idx as u32 + 1, shown));
    }
    out
}

/// What the body shows. Loading until the first event arrives (honest: no
/// source answered yet), Live afterwards even when empty ("No problems found").
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ProblemsState {
    /// No Diagnostics event has arrived yet; the backend said nothing so far.
    #[default]
    Loading,
    /// At least one producer published, possibly an empty set.
    Live(ProblemsStore),
}

impl ProblemsState {
    /// Key and params of the pane's blank-state note; None = rows show.
    pub fn empty_note_parts(&self) -> Option<(&'static str, Vec<(&'static str, String)>)> {
        match self {
            Self::Loading => Some(("Waiting for diagnostics…", Vec::new())),
            Self::Live(store) if store.is_empty() => Some(("No problems found", Vec::new())),
            Self::Live(_) => None,
        }
    }

    /// The pane's blank-state note through the active catalogs; None = rows show.
    pub fn empty_note(&self, cx: &App) -> Option<String> {
        let (key, params) = self.empty_note_parts()?;
        let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
        Some(i18n::text_catalogs(cx).tx(key, &borrowed))
    }
}

/// What the tool window tells the shell; the same deep link a find match uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProblemsToolWindowEvent {
    OpenFile { path: PathBuf, line: u32, col: u32 },
}

impl EventEmitter<ProblemsToolWindowEvent> for ProblemsToolWindow {}

/// The diagnostics queue the bus handler fills and the drain task empties
/// (clippy type_complexity at both sites).
type PendingDiagnostics = Arc<Mutex<Vec<(PathBuf, String, Vec<Diagnostic>)>>>;

/// Problems tool window: file-grouped rows, severity labels, click/Enter opens
/// file at line. Fed by the IdeEvent broadcast, no polling.
pub struct ProblemsToolWindow {
    theme: IslandsTheme,
    state: ProblemsState,
    /// Project root, to shorten group headers to relative paths.
    root: PathBuf,
    /// Toolbar show toggles, ViewState["show"] (ProblemsView.tsx:90).
    show: ShowFilter,
    /// Scope selector tab, ViewState["tab"] (ProblemsView.tsx:284-287).
    scope: ProblemsScope,
    /// The open file the File tab shows (useCurrentPath), with its
    /// error+warning count for the tab badge.
    current_file: FileScope,
    /// File-tab focus handle, one per scope tab (the toolbar button pattern).
    file_focus_handle: FocusHandle,
    project_focus_handle: FocusHandle,
    /// Collapsed file groups (expandedKeys' complement, ProblemsView.tsx:322).
    collapsed: HashSet<PathBuf>,
    /// Consumes the host's Diagnostics events; `onIdeEvent` of ipc.ts.
    _events: Option<ipc::Subscription>,
    /// Applies the events the bus handler queued, on the main thread.
    _drain: Option<Task<()>>,
    /// Events waiting for the drain task, filled on the main thread.
    _pending: PendingDiagnostics,
    /// Wakes the drain when the handler queued events.
    _notify: Arc<tokio::sync::Notify>,
    /// The selected problem the preview shows (SourcePreview's `selected`,
    /// ProblemsView.tsx:518-521); None = no preview.
    selected: Option<ProblemRow>,
    /// Preview text, `Ok(None)` until loaded; path-keyed so stale loads drop.
    preview: Result<Option<String>, String>,
    preview_path: Option<PathBuf>,
    preview_line: u32,
    preview_running: bool,
    /// Tracks the problem list scroll for the themed scrollbar overlay.
    scroll_handle: ScrollHandle,
    /// Tracks the preview pane scroll for its themed scrollbar overlay.
    preview_scroll_handle: ScrollHandle,
    _preview_load: Option<Task<()>>,
    focus_handle: FocusHandle,
    /// Toolbar controls are DOM-button tab stops in the reference
    /// (ProblemsView.tsx:250-266 IconButtons), so each gets a handle.
    expand_focus_handle: FocusHandle,
    collapse_focus_handle: FocusHandle,
    /// Error/Warning/Info toggle handles, in SeverityGroup display order.
    toggle_focus_handles: Vec<FocusHandle>,
    /// One focus handle per rendered row, so each problem is a tab stop.
    row_focus_handles: Vec<FocusHandle>,
}

impl ProblemsToolWindow {
    pub fn new(root: PathBuf, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The Diagnostics event's `event.type` tag (event_tag, ipc.ts
        // dispatch): the handler queues, a drain task applies on the main
        // thread, the polling-free replacement of the broadcast recv() loop.
        let pending: PendingDiagnostics = Arc::default();
        let notify = Arc::new(tokio::sync::Notify::new());
        let handler_pending = pending.clone();
        let handler_notify = notify.clone();
        let struct_pending = pending.clone();
        let struct_notify = notify.clone();
        let events = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "diagnostics",
            Arc::new(move |event: &IdeEvent| {
                let IdeEvent::Diagnostics { path, source, items } = event else { return };
                // IpcPath::into_path_buf consumes; behind &IdeEvent only a
                // clone can feed it (ide-core ipc_path.rs:38).
                handler_pending.lock().unwrap().push((
                    path.clone().into_path_buf(),
                    source.to_string(),
                    items.to_vec(),
                ));
                handler_notify.notify_one();
            }),
        );
        let drain = cx.spawn(async move |this, cx| {
            loop {
                notify.notified().await;
                let batch: Vec<_> = std::mem::take(&mut *pending.lock().unwrap());
                let _ = this.update(cx, |problems: &mut Self, cx| {
                    for (path, source, items) in batch {
                        problems.apply(path, &source, &items, cx);
                    }
                });
            }
        });
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            state: ProblemsState::default(),
            root,
            show: ShowFilter::default(),
            scope: ProblemsScope::default(),
            current_file: FileScope::default(),
            file_focus_handle: crate::tabbable(cx),
            project_focus_handle: crate::tabbable(cx),
            collapsed: HashSet::new(),
            _events: Some(events),
            _drain: Some(drain),
            _pending: struct_pending,
            _notify: struct_notify,
            selected: None,
            preview: Ok(None),
            preview_path: None,
            preview_line: 0,
            preview_running: false,
            _preview_load: None,
            focus_handle: cx.focus_handle(),
            expand_focus_handle: crate::tabbable(cx),
            collapse_focus_handle: crate::tabbable(cx),
            toggle_focus_handles: vec![crate::tabbable(cx), crate::tabbable(cx), crate::tabbable(cx)],
            scroll_handle: ScrollHandle::new(),
            preview_scroll_handle: ScrollHandle::new(),
            row_focus_handles: Vec::new(),
        }
    }

    /// set_current_path (useCurrentPath feeding ProblemsTabs): the open
    /// file, with its error+warning count for the File tab's badge.
    pub fn set_current_path(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.current_file.path = path;
        self.current_file.counts = self.file_counts();
        cx.notify();
    }

    /// The File tab's badge count (ProblemsTabs' fileCount): errors plus
    /// warnings of the open file, zero without one.
    fn file_counts(&self) -> SeverityCounts {
        match (&self.state, self.current_file.path.as_deref()) {
            (ProblemsState::Live(store), Some(path)) => {
                let rows = store.file_rows_filtered(path, self.show);
                let mut counts = SeverityCounts::default();
                for row in rows {
                    match row.severity {
                        Severity::Error => counts.error += 1,
                        Severity::Warning => counts.warning += 1,
                        _ => {}
                    }
                }
                counts
            }
            _ => SeverityCounts::default(),
        }
    }

    /// The Project tab's badge count (ProblemsTabs' projectErrors).
    pub fn project_error_count(&self) -> u32 {
        match &self.state {
            ProblemsState::Live(store) => store.counts().error as u32,
            ProblemsState::Loading => 0,
        }
    }

    /// The active scope (the tab strip's selected id, for actions).
    pub fn scope(&self) -> ProblemsScope {
        self.scope
    }

    /// setTab (ProblemsView.tsx:284-287): switches the scope; the selection
    /// was a row of the other scope's list.
    pub fn select_scope(&mut self, scope: ProblemsScope, cx: &mut Context<Self>) {
        self.scope = scope;
        self.clamp_selected(cx);
        cx.notify();
    }

    /// The selected problem only makes sense while its row is visible;
    /// scope and filter changes drop it (ProblemsView.tsx:217 re-derives).
    fn clamp_selected(&mut self, _cx: &mut Context<Self>) {
        self.selected = None;
        self.preview = Ok(None);
        self.preview_path = None;
    }

    /// Folds one Diagnostics event in; first event flips Loading to Live.
    fn apply(&mut self, path: PathBuf, source: &str, items: &[Diagnostic], cx: &mut Context<Self>) {
        if matches!(self.state, ProblemsState::Loading) {
            self.state = ProblemsState::Live(ProblemsStore::default());
        }
        if let ProblemsState::Live(store) = &mut self.state {
            store.replace(path, source.to_string(), items);
        }
        self.current_file.counts = self.file_counts();
        let rows = self.visible_rows();
        if self.row_focus_handles.len() != rows {
            self.row_focus_handles = (0..rows).map(|_| cx.focus_handle()).collect();
        }
        cx.notify();
    }

    fn activate_row(&mut self, path: PathBuf, line: u32, col: u32, cx: &mut Context<Self>) {
        cx.emit(ProblemsToolWindowEvent::OpenFile { path, line, col });
    }

    /// Selects a problem for the preview (SourcePreview's target), then loads
    /// its file text. The click keeps its OpenFile meaning (ProblemsView.tsx:
    /// 217 open, :518-521 preview).
    fn select_row(&mut self, row: &ProblemRow, cx: &mut Context<Self>) {
        self.selected = Some(row.clone());
        self.load_preview(cx);
        cx.notify();
    }

    /// Loads the selected problem's file for the preview, the SE
    /// load_preview pattern: path-keyed, stale loads drop at fold.
    fn load_preview(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.selected.clone() else { return };
        if self.preview_running && self.preview_path.as_ref() == Some(&row.path) {
            self.preview_line = row.line;
            return;
        }
        self.preview_path = Some(row.path.clone());
        self.preview = Ok(None);
        self.preview_running = true;
        let line = row.line;
        let spawn = spawn_read_text(cx, row.path.clone());
        let drain = cx.spawn(async move |this, cx| {
            let result = spawn.await.unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |problems: &mut Self, cx| {
                problems.preview_running = false;
                if problems.preview_path.as_ref() != Some(&row.path) {
                    return;
                }
                problems.preview = result.map(Some).map_err(|e| e.to_string());
                problems.preview_line = line;
                cx.notify();
            });
        });
        self._preview_load = Some(drain);
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, _cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            window.prevent_default();
        }
    }

    /// The rows currently rendered: groups under the show toggles, collapsed
    /// groups contributing only their header-less zero.
    fn visible_rows(&self) -> usize {
        match &self.state {
            ProblemsState::Loading => 0,
            ProblemsState::Live(store) => self
                .store_groups(store)
                .iter()
                .map(|(path, rows)| if self.collapsed.contains(path) { 0 } else { rows.len() })
                .sum(),
        }
    }

    /// Whether the active scope has anything to show at all
    /// (ProblemsView.tsx's `tab === "file" ? filePaths… : map` emptiness).
    fn store_is_empty(&self, store: &ProblemsStore) -> bool {
        self.store_groups(store).is_empty()
    }

    /// The active scope's file groups under the show toggles: the open
    /// file's rows on the File tab, every file on Project
    /// (ProblemsView.tsx's groupsFor).
    fn store_groups(&self, store: &ProblemsStore) -> Vec<(PathBuf, Vec<ProblemRow>)> {
        if self.scope == ProblemsScope::File {
            let rows = self
                .current_file
                .path
                .as_deref()
                .map(|path| store.file_rows_filtered(path, self.show))
                .unwrap_or_default();
            if rows.is_empty() { Vec::new() } else { vec![(self.current_file.path.clone().unwrap(), rows)] }
        } else {
            store.groups_filtered(self.show)
        }
    }

    /// One toolbar toggle press (ViewState.toggle).
    fn toggle_show(&mut self, group: SeverityGroup, cx: &mut Context<Self>) {
        self.show.toggle(group);
        self.row_focus_handles.truncate(self.visible_rows());
        let rows = self.visible_rows();
        if self.row_focus_handles.len() != rows {
            self.row_focus_handles = (0..rows).map(|_| cx.focus_handle()).collect();
        }
        cx.notify();
    }

    /// Expand/Collapse All (ProblemsView.tsx:250-251, onCollapseAll).
    fn collapse_all(&mut self, collapse: bool, cx: &mut Context<Self>) {
        self.collapsed.clear();
        if collapse && let ProblemsState::Live(store) = &self.state {
            self.collapsed = store.groups_filtered(self.show).into_iter().map(|(path, _)| path).collect();
        }
        let rows = self.visible_rows();
        if self.row_focus_handles.len() != rows {
            self.row_focus_handles = (0..rows).map(|_| cx.focus_handle()).collect();
        }
        cx.notify();
    }

    /// One group header's expand/collapse click (Tree's onToggle).
    fn toggle_group(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&path) {
            self.collapsed.insert(path);
        }
        let rows = self.visible_rows();
        if self.row_focus_handles.len() != rows {
            self.row_focus_handles = (0..rows).map(|_| cx.focus_handle()).collect();
        }
        cx.notify();
    }

    /// The path shown as the group header, relative to the project root.
    fn rel(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| path.to_string_lossy().into_owned())
    }

    fn severity_color(&self, severity: Severity) -> gpui_kit::gpui::Hsla {
        match severity {
            Severity::Error => self.theme.danger(),
            Severity::Warning => self.theme.warning(),
            Severity::Info | Severity::Hint => self.theme.ink_secondary(),
        }
    }

    fn group_header(&self, path: &Path, count: usize, collapsed: bool, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let row = row_height(&self.theme);
        let rel = self.rel(path);
        let toggle_path = path.to_path_buf();
        div()
            .id(format!("problems-group-{rel}"))
            .h(px(row))
            .pl(px(spacing.two))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one_half))
            .overflow_hidden()
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |problems, _: &ClickEvent, _, cx| {
                problems.toggle_group(toggle_path.clone(), cx);
            }))
            .child(
                Label::new(if collapsed { "\u{25B8}" } else { "\u{25BE}" })
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            .child(
                Label::new(rel)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(
                Label::new(count.to_string())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint()),
            )
    }

    /// One problem row: severity label, line:col, message. Click and
    /// Enter/space open the file at the problem; each row is a tab stop.
    fn problem_row(&self, row: &ProblemRow, index: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = self.row_focus_handles.get(index).cloned();
        let row_h = row_height(&self.theme);
        let (path, key_path) = (row.path.clone(), row.path.clone());
        let click_row = row.clone();
        let (line, col) = (row.line, row.col);
        let color = self.severity_color(row.severity);
        let mut element = div()
            .id(format!("problems-row-{index}"))
            .h(px(row_h))
            .pl(px(spacing.two))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one_half))
            .overflow_hidden()
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |problems, _: &ClickEvent, _, cx| {
                problems.select_row(&click_row, cx);
                problems.activate_row(path.clone(), line, col, cx);
            }))
            .on_key_down(cx.listener(move |problems, event: &KeyDownEvent, _, cx| {
                if key_activates(event) {
                    problems.activate_row(key_path.clone(), line, col, cx);
                }
            }))
            .child(
                Label::new(row.display_label())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(color),
            )
            .child(
                Label::new(row.position())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint()),
            )
            .child(
                div().flex_1().min_w_0().overflow_hidden().child(
                    Label::new(row.message.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                ),
            );
        if let Some(focus) = focus {
            element = element
                .track_focus(&focus)
                .tab_index(0)
                .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()));
        }
        element
    }

    /// The toolbar: Expand/Collapse All + the three show toggles with counts,
    /// ProblemsView.tsx:250-266.
    fn toolbar(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let counts = match &self.state {
            ProblemsState::Live(store) => store.counts(),
            ProblemsState::Loading => Default::default(),
        };
        let toggles = [
            (SeverityGroup::Error, counts.error),
            (SeverityGroup::Warning, counts.warning),
            (SeverityGroup::Info, counts.info),
        ];
        let mut bar = div()
            .id("problems-toolbar")
            .flex_none()
            .h(px(TOOLBAR_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .border_b_1()
            .border_color(theme.hairline())
            .child(self.tool_button(
                &i18n::text_catalogs(cx).tx("Expand All", &[]),
                &self.expand_focus_handle,
                cx.listener(|problems, _: &ClickEvent, _, cx| {
                    problems.collapse_all(false, cx);
                }),
            ))
            .child(self.tool_button(
                &i18n::text_catalogs(cx).tx("Collapse All", &[]),
                &self.collapse_focus_handle,
                cx.listener(|problems, _: &ClickEvent, _, cx| {
                    problems.collapse_all(true, cx);
                }),
            ));
        for (index, (group, count)) in toggles.into_iter().enumerate() {
            let pressed = group.is_on(self.show);
            let count = count.to_string();
            let label = i18n::text_catalogs(cx).tx(group.title_key(), &[("count", count.as_str())]);
            bar = bar.child(
                div()
                    .id(format!("problems-toggle-{}", group.label()))
                    .h(px(TOOLBAR_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(spacing.half))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .when(pressed, |el| el.bg(theme.palette.bg_toolbar_selected))
                    .when(pressed, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_selected_hover)))
                    .when(!pressed, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .role(Role::Button)
                    // DOM button => tab stop, and the pressed toggles must
                    // keep the focus ring visible (ProblemsView.tsx:255-262).
                    .track_focus(self.toggle_focus_handles.get(index).expect("three severity toggles"))
                    .tab_index(0)
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |problems, _: &ClickEvent, _, cx| {
                        problems.toggle_show(group, cx);
                    }))
                    .on_key_down(cx.listener(move |problems, event: &KeyDownEvent, _, cx| {
                        // The reference's IconButton fires on click and on
                        // keyboard activation (ProblemsView.tsx:250-266).
                        if key_activates(event) {
                            problems.toggle_show(group, cx);
                        }
                    }))
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(if pressed { theme.ink() } else { theme.ink_secondary() }),
                    ),
            );
        }
        bar
    }

    /// One toolbar button (IconButton size="small", --h-button height).
    /// A DOM button in the reference, so a real tab stop with keyboard
    /// activation (ProblemsView.tsx:250-266, expand/collapse at :251-254).
    fn tool_button(
        &self,
        label: &str,
        focus: &FocusHandle,
        handler: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> impl IntoElement {
        // Both the click and key arms share one handler, so it lives behind
        // an Rc clone pair.
        let focus = focus.clone();
        let handler = std::rc::Rc::new(handler);
        let key_handler = handler.clone();
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        div()
            .id(format!("problems-tool-{label}").replace(' ', "-"))
            .h(px(TOOLBAR_HEIGHT))
            .flex()
            .items_center()
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.control))
            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
            .role(Role::Button)
            .track_focus(&focus)
            .tab_index(0)
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(move |event: &ClickEvent, window, cx| handler(event, window, cx))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                // Click and keyboard activation both fire
                // (ProblemsView.tsx:250-266 IconButtons).
                if key_activates(event) {
                    key_handler(&ClickEvent::default(), window, cx);
                }
            })
            .child(
                Label::new(label.to_string())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
    }

    /// ProblemsTabs (ProblemsView.tsx:279-308): the scope selector strip,
    /// "File: name  N" / "Project Errors  N". Compact tabs: the active one
    /// takes the tab-selected wash, the counts are the tabs' trailing
    /// badges, zero renders none.
    fn scope_tabs(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.small;
        let tx = i18n::text_catalogs(cx);
        let file_badge = (self.current_file.counts.error + self.current_file.counts.warning) as u32;
        let project_badge = self.project_error_count();
        let mut row = div()
            .id("problems-scope-tabs")
            .role(Role::TabList)
            .aria_label(tx.tx("Problems scope", &[]))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(28.))
            .overflow_x_scroll()
            .border_b_1()
            .border_color(theme.hairline());
        let scopes = [
            (ProblemsScope::File, "File", self.file_focus_handle.clone(), file_badge),
            (ProblemsScope::Project, "Project Errors", self.project_focus_handle.clone(), project_badge),
        ];
        for (scope, label_key, focus, badge) in scopes {
            let active = self.scope == scope;
            let file_name = if scope == ProblemsScope::File {
                self.current_file.path.as_deref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned())
            } else {
                None
            };
            let title = match &file_name {
                Some(name) => format!("{} {}", tx.tx(label_key, &[]), name),
                None => tx.tx(label_key, &[]),
            };
            let mut tab = div()
                .id(SharedString::from(format!("problems-scope-{}", label_key.to_lowercase())))
                .role(Role::Tab)
                .aria_label(title.clone())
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
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_scope(scope, cx)))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    if key_activates(event) {
                        this.select_scope(scope, cx);
                    }
                }))
                .child(
                    Label::new(title)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .whitespace_nowrap(),
                );
            if badge > 0 {
                tab = tab.child(
                    Label::new(badge.to_string())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                );
            }
            row = row.child(tab);
        }
        row
    }

    fn body(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        match &self.state {
            ProblemsState::Live(store) if !self.store_is_empty(store) => {
                let groups = self.store_groups(store);
                let mut list = div()
                    .id("problems-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col();
                if groups.is_empty() {
                    let note = if self.scope == ProblemsScope::File {
                        "No problems in the current file"
                    } else {
                        "No problems match the filters"
                    };
                    return div()
                        .flex_1()
                        .p(px(spacing.two))
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx(note, &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_muted()),
                        )
                        .into_any_element();
                }
                let mut index = 0;
                for (path, rows) in groups {
                    let collapsed = self.collapsed.contains(&path);
                    list = list.child(self.group_header(&path, rows.len(), collapsed, cx));
                    if collapsed {
                        continue;
                    }
                    for row in rows {
                        let element = self.problem_row(&row, index, cx);
                        index += 1;
                        list = list.child(element);
                    }
                }
                // Relative wrapper so the overlay scrollbar hangs off the
                // list box, not the panel: the overlay's layout bounds must
                // equal the scroll viewport (gpui-base scrollbar.rs
                // viewport_from_layout), and it must stay a sibling of the
                // scroll container so the scroll offset never translates it
                // (gpui-fast div.rs begin_children).
                let wrapper = div()
                    .id("problems-list-wrap")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(list)
                    // Themed scrollbar over the problem list. Metrics per the
                    // reference: the problems surface declares no own
                    // ::-webkit-scrollbar (ProblemsView.module.css only sets
                    // overflow-y: auto, :32), it inherits the global one
                    // (styles/global.css:280-298): 10px track, thumb
                    // var(--scrollbar-thumb) with 2px transparent border
                    // + background-clip content-box, radius 6, hover
                    // var(--scrollbar-thumb-hover).
                    .child(
                        div().id("problems-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            Scrollbar::vertical(&self.scroll_handle)
                                .id("problems-scrollbar-thumb")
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
                    );
                wrapper.into_any_element()
            }
            state => {
                let note = state.empty_note(cx).unwrap_or_else(|| i18n::text_catalogs(cx).tx("No problems found", &[]));
                div()
                    .flex_1()
                    .p(px(spacing.two))
                    .child(
                        Label::new(note)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    )
                    .into_any_element()
            }
        }
    }
}

/// Enter or space activates a control, the stripe-button key rule.
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

impl ProblemsToolWindow {
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Whether the pane subtree holds focus: the pane root, the reference's
    /// isFocusWithinToolWindow (store.ts:607-612).
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }
}

impl Render for ProblemsToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        div()
            .id("problems-tool-window")
            .role(Role::Group)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(theme.island())
            .child(self.scope_tabs(cx))
            .child(self.toolbar(cx))
            .child(self.body(cx))
            .children(self.preview_pane().map(|pane| {
                div()
                    .id("problems-preview-scroll")
                    .flex_none()
                    .h(px(PREVIEW_HEIGHT))
                    .relative()
                    .child(pane)
                    // Themed scrollbar over the preview pane, same overlay
                    // pattern as the list. The reference's global
                    // ::-webkit-scrollbar (styles/global.css:280-298) themes
                    // every scrollable, SourcePreview included: 10px track,
                    // thumb var(--scrollbar-thumb) with 2px transparent
                    // border + background-clip content-box, radius 6, hover
                    // var(--scrollbar-thumb-hover).
                    .child(
                        div()
                            .id("problems-preview-scrollbar")
                            .absolute()
                            .top(px(0.))
                            .right(px(0.))
                            .bottom(px(0.))
                            .child(
                                Scrollbar::vertical(&self.preview_scroll_handle)
                                    .id("problems-preview-scrollbar-thumb")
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
            }))
    }
}

impl ProblemsToolWindow {
    /// The preview pane (SourcePreview, ProblemsView.tsx:518-526): the
    /// selected problem's file around its line, center line emphasized.
    /// None while nothing is selected or loaded: the list is the pane.
    fn preview_pane(&self) -> Option<impl IntoElement> {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let text = match &self.preview {
            Ok(None) => return None,
            Ok(Some(text)) => text,
            Err(e) => {
                return Some(
                    div()
                        .id("problems-preview")
                        .flex_none()
                        .h(px(PREVIEW_HEIGHT))
                        .border_t_1()
                        .border_color(theme.hairline())
                        .p(px(spacing.two))
                        .child(
                            Label::new(e.clone())
                                .id("problems-preview-error")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.danger()),
                        ),
                );
            }
        };
        let rows = preview_lines(text, self.preview_line);
        if rows.is_empty() {
            return None;
        }
        let pane = div()
            .id("problems-preview")
            .h(px(PREVIEW_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.preview_scroll_handle)
            .border_t_1()
            .border_color(theme.hairline())
            .px(px(spacing.two))
            .py(px(spacing.one))
            .flex()
            .flex_col()
            .children(rows.into_iter().map(|(no, line)| {
                let center = no == self.preview_line + 1;
                div()
                    .id(gpui_kit::gpui::SharedString::from(format!("problems-preview-line-{no}")))
                    .flex()
                    .gap(px(spacing.one_half))
                    .overflow_hidden()
                    .child(
                        Label::new(no.to_string())
                            .id(gpui_kit::gpui::SharedString::from(format!("problems-preview-no-{no}")))
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        Label::new(line)
                            .id(gpui_kit::gpui::SharedString::from(format!("problems-preview-text-{no}")))
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_small))
                            .text_color(if center { theme.ink() } else { theme.ink_secondary() }),
                    )
            }));
        Some(pane)
    }
}

#[cfg(test)]
mod tests {
    use super::{ProblemRow, ProblemsState, ProblemsStore, SeverityGroup, ShowFilter, preview_lines, row_height};
    use ide_core::{Diagnostic, Pos, Range, Severity};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    #[test]
    fn row_height_follows_density_tokens() {
        use crate::theme::{Density, IslandsTheme, ThemeMode};
        let normal = IslandsTheme::new(ThemeMode::Light).with_density(Density::Normal);
        let compact = IslandsTheme::new(ThemeMode::Light).with_density(Density::Compact);
        assert_eq!(row_height(&normal), 24.0, "--h-row normal (tokens.css:354)");
        assert_eq!(row_height(&compact), 22.0, "--h-row compact (tokens.css:1593)");
    }

    fn item(message: &str, severity: Severity) -> Diagnostic {
        Diagnostic {
            range: Range::new(Pos::new(3, 7), Pos::new(3, 9)),
            severity,
            message: message.to_string(),
            source: Some("test-server".into()),
            code: None,
            unnecessary: false,
            deprecated: false,
            server: None,
        }
    }

    #[test]
    fn rows_carry_the_zero_based_position_and_one_based_display() {
        let row = ProblemRow::from_diagnostic(PathBuf::from("/p/a.rs").as_path(), &item("boom", Severity::Error));
        assert_eq!((row.line, row.col), (3, 7));
        assert_eq!(row.position(), "4:8");
        assert_eq!(row.severity_label(), "error");
    }

    #[test]
    fn severity_labels_cover_every_variant() {
        let labels = [
            (Severity::Error, "error"),
            (Severity::Warning, "warning"),
            (Severity::Info, "info"),
            (Severity::Hint, "hint"),
        ];
        for (severity, label) in labels {
            let row = ProblemRow { path: PathBuf::from("/p/a"), line: 0, col: 0, message: String::new(), severity };
            assert_eq!(row.severity_label(), label);
        }
    }

    #[test]
    fn replacements_follow_store_diagnostics_rules() {
        let mut store = ProblemsStore::default();
        // First publication: the pair lands, Loading is the caller's concern.
        store.replace(PathBuf::from("/p/a.rs"), "rust-analyzer".into(), &[item("boom", Severity::Error)]);
        assert_eq!(store.total(), 1);
        // A second producer on the same file: rows concatenate, errors first.
        store.replace(PathBuf::from("/p/a.rs"), "eslint".into(), &[item("unused", Severity::Warning)]);
        let rows = store.file_rows(PathBuf::from("/p/a.rs").as_path());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].message, "boom", "errors sort before warnings");
        assert_eq!(rows[0].severity, Severity::Error);
        assert_eq!(rows[1].message, "unused");
        // Same producer republishes a full replacement, not an append.
        store.replace(PathBuf::from("/p/a.rs"), "eslint".into(), &[]);
        assert_eq!(store.file_rows(PathBuf::from("/p/a.rs").as_path()).len(), 1, "empty items delete the source");
        // Last source emptied: the file disappears entirely.
        store.replace(PathBuf::from("/p/a.rs"), "rust-analyzer".into(), &[]);
        assert!(store.is_empty());
    }

    #[test]
    fn groups_are_path_ordered_and_skip_empty_files() {
        let mut store = ProblemsStore::default();
        store.replace(PathBuf::from("/p/b.rs"), "s".into(), &[item("b", Severity::Warning)]);
        store.replace(PathBuf::from("/p/a.rs"), "s".into(), &[item("a", Severity::Error)]);
        // A file whose only items are gone is not a group.
        store.replace(PathBuf::from("/p/c.rs"), "s".into(), &[]);
        let groups = store.groups();
        let paths: Vec<&PathBuf> = groups.iter().map(|(p, _)| p).collect();
        assert_eq!(paths, [&PathBuf::from("/p/a.rs"), &PathBuf::from("/p/b.rs")]);
        assert_eq!(store.total(), 2);
    }

    #[test]
    fn hint_folds_into_the_info_group() {
        // group(ProblemsView.tsx:136): hint reads as info for filters and counts.
        let _row = |severity: Severity| ProblemRow {
            path: PathBuf::from("/p/a"),
            line: 0,
            col: 0,
            message: String::new(),
            severity,
        };
        let mut store = ProblemsStore::default();
        store.replace(PathBuf::from("/p/a.rs"), "s".into(), &[item("h", Severity::Hint), item("i", Severity::Info)]);
        let counts = store.counts();
        assert_eq!((counts.error, counts.warning, counts.info), (0, 0, 2));
        assert!(ShowFilter::default().shows(Severity::Hint));
    }

    #[test]
    fn show_filter_cuts_rows_and_hides_empty_groups() {
        let mut store = ProblemsStore::default();
        store.replace(PathBuf::from("/p/err.rs"), "s".into(), &[item("boom", Severity::Error)]);
        store.replace(PathBuf::from("/p/warn.rs"), "s".into(), &[item("unused", Severity::Warning)]);
        let mut show = ShowFilter::default();
        show.toggle(SeverityGroup::Error);
        assert!(!show.error);
        let groups = store.groups_filtered(show);
        let paths: Vec<&PathBuf> = groups.iter().map(|(p, _)| p).collect();
        assert_eq!(paths, [&PathBuf::from("/p/warn.rs")], "error-off hides the error-only group");
        // Everything off: no groups at all, the honest "match the filters" note.
        let mut none = show;
        none.toggle(SeverityGroup::Warning);
        assert!(store.groups_filtered(none).is_empty());
    }

    #[test]
    fn counts_match_the_visible_and_hidden_sets() {
        let mut store = ProblemsStore::default();
        store.replace(
            PathBuf::from("/p/a.rs"),
            "s".into(),
            &[item("e", Severity::Error), item("w", Severity::Warning), item("h", Severity::Hint)],
        );
        let counts = store.counts();
        assert_eq!((counts.error, counts.warning, counts.info), (1, 1, 1));
        let mut show = ShowFilter { error: true, warning: false, info: false };
        show.toggle(SeverityGroup::Warning);
        assert!(show.warning, "toggle flips the value");
        let groups = store.groups_filtered(show);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].1.len(), 2, "warning back on: warning+info rows visible");
    }

    #[test]
    fn hint_rows_display_as_info_but_keep_their_label_api() {
        // SEVERITY_ICON (ProblemsView.tsx:151): hint renders as info; the
        // structured severity_label stays for anything needing the raw kind.
        let row = ProblemRow {
            path: PathBuf::from("/p/a"),
            line: 0,
            col: 0,
            message: String::new(),
            severity: Severity::Hint,
        };
        assert_eq!(row.severity_label(), "hint");
        assert_eq!(row.display_label(), "info");
        let info = ProblemRow {
            path: PathBuf::from("/p/a"),
            line: 0,
            col: 0,
            message: String::new(),
            severity: Severity::Info,
        };
        assert_eq!(info.display_label(), "info");
    }

    #[test]
    fn preview_lines_center_the_problem_with_1_based_numbers() {
        let text = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
        let rows = preview_lines(text, 3);
        assert_eq!(rows.first().map(|(no, _)| *no), Some(1), "window starts at the top for an early line");
        let rows = preview_lines(text, 5);
        assert_eq!(rows.first().map(|(no, _)| *no), Some(3), "3 lines of context before");
        assert_eq!(rows.last().map(|(no, _)| *no), Some(7), "3 lines after, clamped at EOF");
        assert_eq!(
            rows.iter().find(|(no, _)| *no == 6).map(|(_, l)| l.as_str()),
            Some("six"),
            "center line is the problem line (1-based)"
        );
        // A center past EOF clamps into the file: the short file shows whole
        // (SourcePreview.tsx:128-129 window clamps, start clamped too).
        let short = "one\ntwo";
        assert_eq!(preview_lines(short, 50), vec![(1, "one".into()), (2, "two".into())]);
        assert_eq!(preview_lines("", 0), Vec::<(u32, String)>::new(), "empty file, nothing to show");
    }

    #[test]
    fn state_notes_are_honest_per_state() {
        // Keys match the pane's blank-state notes; rendered through the
        // English catalog like i18n.rs's own tests (no globals).
        let catalog = ide_gpui::platform::i18n::TextCatalog::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
            "en",
        )
        .expect("English catalog loads");
        let render = |key: &str| catalog.tx(key, &[]);
        assert_eq!(
            ProblemsState::Loading.empty_note_parts().map(|(k, _)| render(k)),
            Some("Waiting for diagnostics…".to_string())
        );
        let mut state = ProblemsState::Live(ProblemsStore::default());
        assert_eq!(state.empty_note_parts().map(|(k, _)| render(k)), Some("No problems found".to_string()));
        let mut store = ProblemsStore::default();
        store.replace(PathBuf::from("/p/a.rs"), "s".into(), &[item("boom", Severity::Error)]);
        state = ProblemsState::Live(store);
        assert_eq!(state.empty_note_parts(), None, "a populated list shows rows, not a note");
    }

    /// Mirrors the store semantics the event loop exercises, without a host:
    /// a HashMap of events applied in arrival order.
    #[test]
    fn event_sequence_end_to_end_folding() {
        let mut store = ProblemsStore::default();
        let mut events: HashMap<PathBuf, Vec<(String, Vec<Diagnostic>)>> = HashMap::new();
        events.insert(
            PathBuf::from("/p/src/main.rs"),
            vec![
                ("rust-analyzer".to_string(), vec![item("cannot find x", Severity::Error)]),
                ("rust-analyzer".to_string(), vec![]),
                ("spell".to_string(), vec![item("typo", Severity::Hint)]),
            ],
        );
        for (path, publications) in &events {
            for (source, items) in publications {
                store.replace(path.clone(), source.clone(), items);
            }
        }
        assert_eq!(store.total(), 1);
        let rows = store.file_rows(PathBuf::from("/p/src/main.rs").as_path());
        assert_eq!(rows[0].message, "typo");
        assert_eq!(rows[0].severity, Severity::Hint);
    }

    #[test]
    fn file_rows_filter_to_the_open_file_under_the_show_toggles() {
        let mut store = ProblemsStore::default();
        store.replace(
            PathBuf::from("/p/a.rs"),
            "src".into(),
            &[item("e1", Severity::Error), item("w1", Severity::Warning)],
        );
        store.replace(PathBuf::from("/p/b.rs"), "src".into(), &[item("e2", Severity::Error)]);
        let show = super::ShowFilter::default();
        let rows = store.file_rows_filtered(Path::new("/p/a.rs"), show);
        assert_eq!(rows.len(), 2, "the open file keeps its rows");
        let badge = rows.iter().filter(|r| matches!(r.severity, Severity::Error | Severity::Warning)).count() as u32;
        assert_eq!(badge, 2, "ProblemsTabs' fileCount is errors plus warnings");
        let mut hidden = show;
        hidden.error = false;
        assert_eq!(
            store.file_rows_filtered(Path::new("/p/a.rs"), hidden).len(),
            1,
            "the toggles cut the badge rows too"
        );
        assert_eq!(store.groups_filtered(show).len(), 2, "project scope keeps every file");
    }
}
