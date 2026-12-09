//! Find Usages tool window (code-insight/usages.ts): ⌥F7 searches the caret
//! symbol's references through `lsp_references` and lists them grouped by
//! file, like the Find tool window's results; a row click opens the file.

use crate::find::ROW_HEIGHT;
use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::ScrollHandle;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Div, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{DocId, IdeError, Location, Pos, RequestId};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::lsp::lsp_references;
use ide_lsp::types::{References, ReferencesIncomplete};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The catalog lookup shared with find/mod.rs: (key, params) through the
/// active catalogs.
fn tx(cx: &App, key: &str, params: &[(&str, String)]) -> String {
    let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
    i18n::text_catalogs(cx).tx(key, &borrowed)
}

/// One usage row: 0-based position, the preview line, the match's UTF-16
/// column range within `text`. Plain data, unit-testable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageRow {
    pub line: u32,
    pub col: u32,
    pub end_col: u32,
    pub text: String,
}

impl UsageRow {
    /// 1-based line number, how IDEA shows usages.
    pub fn display_line(&self) -> u32 {
        self.line + 1
    }
}

/// One file's usages, usages.ts UsageGroup: path plus its sorted rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageGroup {
    pub path: PathBuf,
    pub rel_path: String,
    pub usages: Vec<UsageRow>,
}

/// usages.ts groupUsages: dedupes by path+range, groups by file (sorted by
/// path, rows by position) and attaches line previews from `files`
/// (path → lines, None when unreadable).
pub fn group_usages(
    locations: &[Location],
    files: &dyn Fn(&Path) -> Option<Arc<Vec<String>>>,
    classified_text: &dyn Fn(&Location) -> Option<String>,
) -> Vec<UsageGroup> {
    let mut by_path: std::collections::BTreeMap<PathBuf, Vec<UsageRow>> = Default::default();
    let mut seen: HashSet<String> = HashSet::new();
    for loc in locations {
        let key = format!("{}:{}:{}", loc.path.display(), loc.range.start.line, loc.range.start.col);
        if !seen.insert(key) {
            continue;
        }
        let text = files(&loc.path)
            .and_then(|lines| lines.get(loc.range.start.line as usize).cloned())
            .or_else(|| classified_text(loc))
            .unwrap_or_default();
        let end_col = if loc.range.end.line == loc.range.start.line {
            loc.range.end.col
        } else {
            text.chars().map(|c| c.len_utf16() as u32).sum::<u32>().max(loc.range.start.col)
        };
        by_path.entry(loc.path.as_ref().to_path_buf()).or_default().push(UsageRow {
            line: loc.range.start.line,
            col: loc.range.start.col,
            end_col,
            text,
        });
    }
    by_path
        .into_iter()
        .map(|(path, mut usages)| {
            usages.sort_by_key(|u| (u.line, u.col));
            let rel_path = path.display().to_string();
            UsageGroup { path, rel_path, usages }
        })
        .collect()
}

/// usages.ts usageCount.
pub fn usage_count(groups: &[UsageGroup]) -> u32 {
    groups.iter().map(|g| g.usages.len() as u32).sum()
}

/// The ReferencesIncomplete note the header shows, incompleteNote.ts.
/// Key and params only, pure for tests.
pub fn incomplete_note(incomplete: &ReferencesIncomplete, symbol: &str) -> (&'static str, Vec<(&'static str, String)>) {
    let s = symbol.to_string();
    match incomplete {
        ReferencesIncomplete::TooManyFiles => {
            ("Too many files mention “{symbol}”; the list may be incomplete", vec![("symbol", s)])
        }
        ReferencesIncomplete::FilesSkipped => {
            ("Some files mentioning “{symbol}” were too large to read; the list may be incomplete", vec![("symbol", s)])
        }
        ReferencesIncomplete::ServerFailed => ("The language server failed; results may be incomplete", Vec::new()),
        ReferencesIncomplete::Indexing => ("Still indexing; results may be incomplete", Vec::new()),
    }
}

/// What one search's outcome was.
#[derive(Clone, Debug)]
pub enum UsagesOutcome {
    /// Done: the final References of the op.
    Complete(References),
    /// The request was cancelled; the partial rows stay.
    Cancelled,
    /// The op failed: the error message.
    Failed(String),
}

/// The tool window's whole result state, one search run.
#[derive(Clone, Default)]
pub struct UsagesResults {
    pub symbol: Option<String>,
    pub groups: Vec<UsageGroup>,
    pub outcome: Option<UsagesOutcome>,
}

impl UsagesResults {
    pub fn total(&self) -> u32 {
        usage_count(&self.groups)
    }
}

/// The summary line's key and params. One key per plural variant, the port's
/// i18n has no ICU plurals. Pure for tests.
pub fn summary_parts(results: &UsagesResults) -> Option<(&'static str, Vec<(&'static str, String)>)>
where
{
    match &results.outcome {
        Some(UsagesOutcome::Complete(_)) => {
            let n = results.total();
            let symbol = results.symbol.clone().unwrap_or_default();
            let (key, params) = match (n, results.groups.len() as u32) {
                (0, _) => ("No usages of '{name}' found", vec![("name", symbol)]),
                (1, 1) => ("1 usage in 1 file", Vec::new()),
                (1, _) => ("1 usage in {files} files", vec![("files", results.groups.len().to_string())]),
                (_, 1) => ("{usages} usages in 1 file", vec![("usages", n.to_string())]),
                (_, _) => (
                    "{usages} usages in {files} files",
                    vec![("usages", n.to_string()), ("files", results.groups.len().to_string())],
                ),
            };
            Some((key, params))
        }
        Some(UsagesOutcome::Cancelled) => Some(("Cancelled", Vec::new())),
        Some(UsagesOutcome::Failed(message)) => {
            Some(("Usages search failed: {message}", vec![("message", message.clone())]))
        }
        None => None,
    }
}

/// What the tool window tells the shell about; the shell opens the file at
/// the usage (0-based line/col), the find tool window's OpenFile shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UsagesToolWindowEvent {
    OpenFile { path: PathBuf, line: u32, col: u32 },
}

impl EventEmitter<UsagesToolWindowEvent> for UsagesToolWindow {}

/// Partial References streamed by the op before the final reply, folded
/// into a queue by the Channel bridge (the find window's EventQueue).
type RefsQueue = Arc<Mutex<Vec<References>>>;

/// usages.ts searchAt: `lsp_references` with include_declaration=false,
/// project_wide=true. The first partial opens the window early; the last
/// partial is the final answer when the op reply carries nothing new.
/// The partial fold keeps the stream's honest shape (each partial is the
/// full set so far, not a delta).
pub fn spawn_usages_search(
    cx: &App,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    queue: RefsQueue,
) -> tokio::task::JoinHandle<ide_core::IdeResult<References>> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    let stream = ipc::Stream::new(cx, request);
    let events = queue.clone();
    let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
        let Ok(refs) = serde_json::from_value::<References>(value.clone()) else { return };
        events.lock().unwrap().push(refs);
    }));
    let channel = stream.ops_channel::<References>();
    runtime.spawn(async move {
        let _subscription = subscription;
        lsp_references(&host, WindowRegistry::MAIN, request, doc, pos, false, true, false, channel).await
    })
}

/// The Find Usages tool window, UsagesView.tsx: header with the symbol and
/// rerun, results grouped by file, summary line, click-to-open rows.
/// usages.ts UsageSearch: one tab's search results and the pin that keeps
/// it when a new search runs.
#[derive(Clone, Default)]
struct UsagesTab {
    results: UsagesResults,
    running: Option<RequestId>,
    pinned: bool,
}

/// usages.ts MAX_TABS.
const MAX_USAGES_TABS: usize = 8;

pub struct UsagesToolWindow {
    theme: IslandsTheme,
    results: UsagesResults,
    running: Option<RequestId>,
    /// Drain task while a search runs.
    _drain: Option<Task<()>>,
    focus_handle: FocusHandle,
    rerun_focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    /// The last query (doc + caret + symbol), so Rerun re-runs it.
    last_query: Option<UsagesQuery>,
    /// One tab per search (usages.ts tabs), the symbol as its title.
    tabs: Vec<(String, UsagesTab)>,
    active: Option<usize>,
    tab_focus_handles: Vec<FocusHandle>,
}

/// One search's inputs, what Rerun replays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsagesQuery {
    pub doc: DocId,
    pub pos: Pos,
    pub symbol: String,
    /// The searched document's path, the pytest usage provider's `.py`
    /// gate (pytest/index.ts:183). Empty when the caller has no file
    /// (a virtual document).
    pub path: Option<String>,
}

impl UsagesToolWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            results: UsagesResults::default(),
            running: None,
            _drain: None,
            focus_handle: cx.focus_handle(),
            rerun_focus_handle: tabbable(cx),
            scroll_handle: ScrollHandle::new(),
            last_query: None,
            tabs: Vec::new(),
            active: None,
            tab_focus_handles: Vec::new(),
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        let _ = window;
        this
    }

    /// The pane's focus root, the stripe activation target.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Whether the pane subtree holds focus (isFocusWithinToolWindow).
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx) || self.rerun_focus_handle.contains_focused(window, cx)
    }

    pub fn results(&self) -> &UsagesResults {
        &self.results
    }

    /// find.showUsageResults (usages.ts:481): locations found elsewhere
    /// (Safe Delete, structural search) shown as one search's tab, no
    /// rerun. Structural matches carry their match text, so rows read
    /// without a file load (group_usages' `files` stays None like
    /// fold_refs does).
    pub fn show_usage_results(&mut self, symbol: &str, locations: &[ide_core::Location], cx: &mut Context<Self>) {
        self.cancel_running(cx);
        self.push_or_reuse_tab(symbol);
        self.last_query = None;
        let groups = group_usages(locations, &|_| None::<Arc<Vec<String>>>, &|_| None);
        self.results = UsagesResults {
            symbol: Some(symbol.to_string()),
            groups,
            outcome: Some(UsagesOutcome::Complete(References::default())),
        };
        if let Some((_, tab)) = self.active.and_then(|active| self.tabs.get_mut(active)) {
            tab.results = self.results.clone();
        }
        self.sync_tab_focus_handles(cx);
        cx.notify();
    }

    /// Keeps one focus handle per tab (the toolbar button pattern).
    fn sync_tab_focus_handles(&mut self, cx: &mut Context<Self>) {
        if self.tab_focus_handles.len() != self.tabs.len() {
            self.tab_focus_handles = (0..self.tabs.len()).map(|_| tabbable(cx)).collect();
        }
    }

    /// selectTab (UsagesTabs' onSelect): shows `index`'s search results.
    pub fn select_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((_, tab)) = self.tabs.get(index) else { return };
        let results = tab.results.clone();
        self.active = Some(index);
        self.results = results;
        self.running = None;
        cx.notify();
    }

    /// pinUsageTab (usages.ts:192): kept when a new search runs.
    pub fn toggle_pin_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some((_, tab)) = self.tabs.get_mut(index) {
            tab.pinned = !tab.pinned;
            cx.notify();
        }
    }

    /// The tab's pin state, for the menu row's label.
    pub fn tab_pinned(&self, index: usize) -> bool {
        self.tabs.get(index).is_some_and(|(_, tab)| tab.pinned)
    }

    /// Whether the strip holds more than the one tab (Close Other Tabs' gate).
    pub fn tabs_many(&self, index: usize) -> bool {
        self.tabs.len() > 1 && index < self.tabs.len()
    }

    /// Close every tab but `index` (the tab menu's Close Other Tabs,
    /// UsagesView.tsx:121).
    pub fn close_other_tabs_than(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let keep = self.tabs.remove(index);
        self.tabs = vec![keep];
        self.select_tab(0, cx);
        self.sync_tab_focus_handles(cx);
        cx.notify();
    }

    /// Close every tab (the tab menu's Close All Tabs, UsagesView.tsx:120).
    pub fn close_all_tabs(&mut self, cx: &mut Context<Self>) {
        self.tabs.clear();
        self.active = None;
        self.results = UsagesResults::default();
        self.sync_tab_focus_handles(cx);
        cx.notify();
    }

    /// closeUsageTab (usages.ts:196): drop the tab, pick the neighbour the
    /// reference picks, fall back to the last.
    pub fn close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        self.tabs.remove(index);
        if self.active == Some(index) {
            self.active = self.tabs.get(index).map(|_| index).or(self.tabs.len().checked_sub(1));
        } else if let Some(active) = self.active.filter(|&a| a > index) {
            self.active = Some(active - 1);
        }
        if let Some(active) = self.active {
            self.select_tab(active, cx);
        } else {
            self.results = UsagesResults::default();
        }
        self.sync_tab_focus_handles(cx);
        cx.notify();
    }

    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    pub fn active_tab_index(&self) -> Option<usize> {
        self.active
    }

    /// openUsageTab (usages.ts:170-178): a new search reuses the selected
    /// unpinned tab in place or appends, then MAX_TABS drops the front.
    fn push_or_reuse_tab(&mut self, symbol: &str) {
        let reused = match self.active.and_then(|i| self.tabs.get(i)) {
            Some((_, tab)) if !tab.pinned => self.active,
            _ => None,
        };
        match reused {
            Some(index) => {
                self.tabs[index].0 = symbol.to_string();
                self.tabs[index].1 = UsagesTab::default();
                self.active = Some(index);
            }
            None => {
                self.tabs.push((symbol.to_string(), UsagesTab::default()));
                self.active = Some(self.tabs.len() - 1);
                while self.tabs.len() > MAX_USAGES_TABS {
                    self.tabs.remove(0);
                    self.active = self.active.map(|a| a.saturating_sub(1));
                }
            }
        }
    }

    /// find.usages: searches the symbol at `query`, cancelling any in-flight
    /// run first (usages.ts searchUsages' cancel-and-replace).
    pub fn search(&mut self, query: UsagesQuery, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_running(cx);
        self.push_or_reuse_tab(&query.symbol);
        let active = self.active;
        self.results = UsagesResults { symbol: Some(query.symbol.clone()), ..Default::default() };
        self.last_query = Some(query.clone());
        if let Some((_, tab)) = active.and_then(|active| self.tabs.get_mut(active)) {
            tab.results = self.results.clone();
        }
        self.sync_tab_focus_handles(cx);
        let request = ipc::next_request_id();
        self.running = Some(request);
        cx.notify();

        let queue: RefsQueue = Arc::default();
        // pytest/index.ts:182 registerUsageProvider: a fixture's usages
        // come from `nav_pytest_fixture_usages` (every place that gets
        // it, beyond what the language server sees); None lets the
        // plain `lsp_references` search stay in charge.
        let is_py = query.path.as_deref().is_some_and(|p| p.ends_with(".py"));
        let fixtures = if is_py {
            let host = ipc::host(cx);
            let runtime = host.runtime.clone();
            let doc = query.doc;
            let pos = query.pos;
            let request2 = request;
            Some((runtime.spawn(async move {
                crate::language_features::pytest_fixture_usages(&host, request2, doc, pos).await
            }),))
        } else {
            None
        };
        let search = spawn_usages_search(cx, request, query.doc, query.pos, queue.clone());
        let drain = cx.spawn_in(window, async move |this, cx| {
            // The fixture usages, when the op answers, replace the
            // server's search wholesale (the reference's provider answer
            // wins over the LSP path).
            if let Some((fixtures,)) = fixtures {
                let found = fixtures.await;
                if let Some(usages) = found.ok().flatten() {
                    let _ = this.update_in(cx, move |usages_win, _window, cx| {
                        if usages_win.running != Some(request) {
                            return;
                        }
                        usages_win.running = None;
                        let refs = References { locations: usages.clone(), ..Default::default() };
                        usages_win.fold_refs(&refs, cx);
                    });
                    return;
                }
            }
            let result = search.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let partials: Vec<References> = std::mem::take(&mut *queue.lock().unwrap());
            let _ = this.update_in(cx, move |usages, _window, cx| {
                if usages.running != Some(request) {
                    return;
                }
                usages.running = None;
                if let Some((_, tab)) = usages.active.and_then(|active| usages.tabs.get_mut(active)) {
                    tab.running = None;
                }
                // The final reply wins; a cancelled op keeps the last partial.
                match result {
                    Ok(final_refs) => usages.fold_refs(&final_refs, cx),
                    Err(e) if e.kind == ide_core::error::ErrorKind::Cancelled => {
                        if let Some(last) = partials.last() {
                            usages.fold_refs(last, cx);
                        }
                        usages.results.outcome = Some(UsagesOutcome::Cancelled);
                        cx.notify();
                    }
                    Err(e) => {
                        usages.results.outcome = Some(UsagesOutcome::Failed(e.to_string()));
                        cx.notify();
                    }
                }
            });
        });
        self._drain = Some(drain);
    }

    /// Rerun (⌘R in the tool window, usages.rerun): replays the last query.
    pub fn rerun(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(query) = self.last_query.clone() {
            self.search(query, window, cx);
        }
    }

    fn fold_refs(&mut self, refs: &References, cx: &mut Context<Self>) {
        let classified = refs.classified.clone();
        let locations = refs.locations.clone();
        let host = ipc::host(cx);
        let files = |_path: &Path| None::<Arc<Vec<String>>>;
        let files_fn = files;
        let groups = group_usages(&locations, &files_fn, &|loc: &Location| {
            classified.iter().find(|c| &c.location == loc).and_then(|c| c.text.clone())
        });
        self.results.groups = groups;
        let note = refs.incomplete.as_ref().map(|i| incomplete_note(i, self.results.symbol.as_deref().unwrap_or("")));
        self.results.outcome = Some(UsagesOutcome::Complete(refs.clone()));
        if let Some((_, tab)) = self.active.and_then(|active| self.tabs.get_mut(active)) {
            tab.results = self.results.clone();
        }
        let _ = note;
        let _ = host;
        cx.notify();
    }

    fn cancel_running(&mut self, cx: &App) {
        if let Some(request) = self.running.take() {
            ipc::host(cx).cancel_request(request);
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            if let Some(request) = self.running.take() {
                ipc::host(cx).cancel_request(request);
                self.results.outcome = Some(UsagesOutcome::Cancelled);
                cx.notify();
            }
            return;
        }
        if event.keystroke.key == "r" && event.keystroke.modifiers.platform {
            self.rerun(window, cx);
        }
    }

    /// The header row: the searched symbol, the count, and Rerun.
    fn header(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        // The summary strip's --h-row-ish 26px metric (UsagesView.module.css
        // .summary min-height 26), the rerun button's height.
        let button_h = 26.0;
        let mut row = div()
            .id("usages-header")
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .border_b_1()
            .border_color(theme.hairline());
        if let Some(symbol) = &self.results.symbol {
            row = row.child(
                Label::new(i18n::text_catalogs(cx).tx("Usages of '{symbol}'", &[("symbol", symbol.as_str())]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink())
                    .truncate(),
            );
        } else {
            // usageTabLabel's symbol-less tab (UsagesView.tsx:78-80).
            row = row.child(
                Label::new(i18n::text_catalogs(cx).tx("Usages", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink())
                    .truncate(),
            );
        }
        row = row.child(
            div()
                .id("usages-rerun")
                .role(Role::Button)
                .aria_label(i18n::text_catalogs(cx).tx("Rerun Find Usages", &[]))
                .track_focus(&self.rerun_focus_handle)
                .tab_index(0)
                .h(px(button_h))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .rounded(px(radius))
                .text_color(theme.ink_secondary())
                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                .on_click(cx.listener(|usages, _: &ClickEvent, window, cx| usages.rerun(window, cx)))
                .on_key_down(cx.listener(|usages, event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                        usages.rerun(window, cx);
                    }
                }))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Rerun", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small)),
                ),
        );
        row.into_any_element()
    }

    /// The summary line under the header.
    fn summary_line(&self, cx: &App) -> Option<String> {
        let key_params = summary_parts(&self.results);
        key_params.map(|(key, params)| tx(cx, key, &params))
    }

    fn summary_row(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut row: Div = div()
            .flex()
            .items_center()
            .min_h(px(26.0))
            .px(px(spacing.two))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui));
        if self.running.is_some() && self.results.groups.is_empty() {
            row = row.text_color(theme.ink_muted()).child(Label::new(i18n::text_catalogs(cx).tx("Searching…", &[])));
        } else if let Some(text) = self.summary_line(cx) {
            let color = match &self.results.outcome {
                Some(UsagesOutcome::Failed(_)) => theme.danger(),
                Some(UsagesOutcome::Complete(_)) if self.results.total() == 0 => theme.ink_faint(),
                _ => theme.ink_muted(),
            };
            row = row.text_color(color).child(Label::new(text));
        }
        row
    }

    /// One usage row: mono line number, mono line text, accent highlight on
    /// the UTF-16 match range (the find window's match_row pattern).
    fn usage_row(&self, group_idx: usize, row_idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let group = &self.results.groups[group_idx];
        let row = &group.usages[row_idx];
        let path = group.path.clone();
        let line = row.line;
        let col = row.col;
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
        let start_char = to_char(col, &mut chars);
        let end_char = to_char(row.end_col.saturating_sub(col), &mut chars).saturating_add(start_char);
        let text = row.text.as_str();
        let (before, rest) = text.split_at(start_char.min(text.len()));
        let (matched, after) = rest.split_at((end_char - start_char).min(rest.len()));
        div()
            .id(SharedString::from(format!("usages-match-{group_idx}-{row_idx}")))
            .h(px(ROW_HEIGHT))
            .pl(px(spacing.two))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one_half))
            .overflow_hidden()
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |usages, _: &ClickEvent, _window, cx| {
                cx.emit(UsagesToolWindowEvent::OpenFile { path: path.clone(), line, col });
                let _ = usages;
            }))
            .child(
                Label::new(row.display_line().to_string())
                    .id(SharedString::from(format!("usages-line-no-{group_idx}-{row_idx}")))
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("usages-line-text-{group_idx}-{row_idx}")))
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
                            .text_color(theme.accent()),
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
        let group = &self.results.groups[group_idx];
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(("usages-group-header", group_idx))
                    .h(px(ROW_HEIGHT))
                    .pl(px(spacing.two))
                    .pr(px(spacing.two))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one_half))
                    .overflow_hidden()
                    .child(
                        Label::new(group.rel_path.clone())
                            .id(("usages-group-path", group_idx))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Label::new(group.usages.len().to_string())
                            .id(("usages-group-count", group_idx))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_faint()),
                    ),
            )
            .children((0..group.usages.len()).map(|row_idx| self.usage_row(group_idx, row_idx, cx)))
    }
}

impl UsagesToolWindow {
    /// UsagesTabs (UsagesView.tsx:88-137): one compact tab per search, its
    /// title the searched symbol, pin dot and close ✕ per tab.
    fn search_tabs(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.small;
        let tx = i18n::text_catalogs(cx);
        if self.tab_focus_handles.len() != self.tabs.len() {
            return div().id("usages-tabs-placeholder").into_any_element();
        }
        let weak = cx.entity().downgrade();
        let mut row = div()
            .id("usages-tabs")
            .role(Role::TabList)
            .aria_label(tx.tx("Usage searches", &[]))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(28.))
            .overflow_x_scroll()
            .border_b_1()
            .border_color(theme.hairline());
        for (index, (symbol, tab)) in self.tabs.iter().enumerate() {
            let weak = weak.clone();
            let active = self.active == Some(index);
            let title = tx.tx("Usages of '{symbol}'", &[("symbol", symbol.as_str())]);
            let focus = self.tab_focus_handles[index].clone();
            let mut el = div()
                .id(SharedString::from(format!("usages-tab-{index}")))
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
                .on_click(cx.listener(move |usages, _: &ClickEvent, _, cx| usages.select_tab(index, cx)))
                .on_key_down(cx.listener(move |usages, event: &KeyDownEvent, _, cx| {
                    if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                        usages.select_tab(index, cx);
                    }
                }))
                // The per-tab context menu (UsagesView.tsx:114-130), IDEA's
                // content tab rows on the tab that was right-clicked.
                .context_menu(move |menu, _window, cx| {
                    let tx = i18n::text_catalogs(cx);
                    let close = tx.tx("Close Tab", &[]);
                    let close_all = tx.tx("Close All Tabs", &[]);
                    let close_others = tx.tx("Close Other Tabs", &[]);
                    let pinned = weak
                        .read_with(cx, |usages: &UsagesToolWindow, _| usages.tab_pinned(index))
                        .ok()
                        .unwrap_or(false);
                    let pin_label = if pinned { tx.tx("Unpin Tab", &[]) } else { tx.tx("Pin Tab", &[]) };
                    let others = weak
                        .read_with(cx, |usages: &UsagesToolWindow, _| usages.tabs_many(index))
                        .ok()
                        .unwrap_or(false);
                    menu.item(PopupMenuItem::new(close).on_click({
                        let weak = weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |usages, cx| usages.close_tab(index, cx)).ok();
                        }
                    }))
                    .item(PopupMenuItem::new(close_all).on_click({
                        let weak = weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |usages, cx| usages.close_all_tabs(cx)).ok();
                        }
                    }))
                    .item(PopupMenuItem::new(close_others).disabled(!others).on_click({
                        let weak = weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |usages, cx| usages.close_other_tabs_than(index, cx)).ok();
                        }
                    }))
                    .separator()
                    .item(PopupMenuItem::new(pin_label).on_click({
                        let weak = weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |usages, cx| usages.toggle_pin_tab(index, cx)).ok();
                        }
                    }))
                })
                .child(
                    Label::new(title)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .whitespace_nowrap(),
                );
            if tab.pinned {
                el = el.child(
                    div()
                        .id(SharedString::from(format!("usages-tab-pin-{index}")))
                        .w(px(6.))
                        .h(px(6.))
                        .rounded_full()
                        .bg(theme.accent()),
                );
            }
            el = el.child(
                div()
                    .id(SharedString::from(format!("usages-tab-close-{index}")))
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
                    .on_click(cx.listener(move |usages, _event: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        usages.close_tab(index, cx);
                    }))
                    .on_key_down(cx.listener(move |usages, _event: &KeyDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        usages.close_tab(index, cx);
                    }))
                    .child(Label::new("\u{d7}").font_family(typography.font_ui).text_size(px(typography.fs_small))),
            );
            row = row.child(el);
        }
        row.into_any_element()
    }
}

impl Render for UsagesToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let body = if self.running.is_some() && self.results.groups.is_empty() {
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
        } else if self.results.groups.is_empty() {
            let tx = i18n::text_catalogs(cx);
            let note = match &self.results.outcome {
                Some(UsagesOutcome::Failed(message)) => message.clone(),
                Some(UsagesOutcome::Complete(_)) => match &self.results.symbol {
                    Some(symbol) => tx.tx("No usages of '{name}' found", &[("name", symbol.as_str())]),
                    None => tx.tx("No usages found", &[]),
                },
                Some(UsagesOutcome::Cancelled) => tx.tx("Cancelled", &[]),
                None => tx.tx("Put the caret on a symbol and press {shortcut}", &[("shortcut", "⌥F7")]),
            };
            let color = match &self.results.outcome {
                Some(UsagesOutcome::Failed(_)) => theme.danger(),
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
                .id("usages-results")
                .track_scroll(&self.scroll_handle)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children((0..self.results.groups.len()).map(|idx| self.group_rows(idx, cx)))
                .into_any_element()
        };
        div()
            .id("usages-tool-window")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            .when(self.tabs.len() > 1, |el| el.child(self.search_tabs(cx)))
            .child(self.header(cx))
            .child(self.summary_row(cx))
            .child(
                div().id("usages-results-wrap").relative().flex_1().min_h_0().flex().flex_col().child(body).child(
                    div().id("usages-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                        Scrollbar::vertical(&self.scroll_handle)
                            .id("usages-scrollbar-thumb")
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
    }
}

#[cfg(test)]
mod tests {
    use super::{UsageGroup, UsageRow, UsagesOutcome, UsagesResults, group_usages, summary_parts, usage_count};
    use ide_core::{Location, Pos, Range};
    use ide_lsp::types::{ClassifiedReference, ReferenceKind};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    fn loc(path: &str, line: u32, col: u32, end: u32) -> Location {
        Location {
            path: PathBuf::from(path).into(),
            range: Range::new(Pos::new(line, col), Pos::new(line, end)),
            uri: None,
        }
    }

    /// usages.ts groupUsages: path → its lines.
    fn files_map<'a>(
        paths: &'a [(&'a str, &'a [&'a str])],
    ) -> impl Fn(&std::path::Path) -> Option<Arc<Vec<String>>> + 'a {
        move |path: &std::path::Path| {
            paths
                .iter()
                .find(|(p, _)| std::path::Path::new(p) == path)
                .map(|(_, lines)| Arc::new(lines.iter().map(|l| l.to_string()).collect()))
        }
    }

    #[test]
    fn group_usages_groups_by_file_sorts_rows_and_dedupes() {
        let files = files_map(&[
            ("/p/src/a.rs", &["fn alpha() {}", "let x = alpha();", "alpha();"]),
            ("/p/b.rs", &["alpha();"]),
        ]);
        let locations = vec![
            loc("/p/b.rs", 0, 0, 5),
            loc("/p/src/a.rs", 2, 0, 5),
            loc("/p/src/a.rs", 1, 8, 13),
            // Same path+range twice: the second drops.
            loc("/p/src/a.rs", 2, 0, 5),
        ];
        let groups = group_usages(&locations, &files, &|_| None);
        let paths: Vec<&str> = groups.iter().map(|g| g.path.to_str().unwrap()).collect();
        assert_eq!(paths, vec!["/p/b.rs", "/p/src/a.rs"], "groups sort by path");
        let a = groups.iter().find(|g| g.path == Path::new("/p/src/a.rs")).unwrap();
        assert_eq!(a.usages.len(), 2, "duplicate location drops");
        assert_eq!(a.usages[0].line, 1, "rows sort by position");
        assert_eq!(a.usages[0].col, 8);
        assert_eq!(a.usages[0].text, "let x = alpha();");
        assert_eq!(a.usages[0].end_col, 13);
    }

    #[test]
    fn unreadable_files_fall_back_to_the_classified_text() {
        let classified = [ClassifiedReference {
            access: None,
            location: loc("/p/binary-ish.rs", 4, 3, 8),
            kind: ReferenceKind::Field,
            text: Some("  alpha();".to_string()),
        }];
        let groups = group_usages(std::slice::from_ref(&classified[0].location), &|_| None, &|loc: &Location| {
            classified.iter().find(|c| &c.location == loc).and_then(|c| c.text.clone())
        });
        assert_eq!(groups[0].usages[0].text, "  alpha();");
    }

    #[test]
    fn multi_line_ranges_clamp_the_end_column_to_the_line() {
        let files = files_map(&[("/p/a.rs", &["fn alpha(x: u8)", "    -> u8 { x }"])]);
        let location = Location {
            path: PathBuf::from("/p/a.rs").into(),
            range: Range::new(Pos::new(0, 3), Pos::new(1, 7)),
            uri: None,
        };
        let groups = group_usages(std::slice::from_ref(&location), &files, &|_| None);
        let row = &groups[0].usages[0];
        assert_eq!(row.text, "fn alpha(x: u8)");
        let line_len = "fn alpha(x: u8)".chars().map(|c| c.len_utf16() as u32).sum::<u32>();
        assert_eq!(row.end_col, line_len);
    }

    #[test]
    fn usage_count_and_display_lines() {
        let groups = vec![UsageGroup {
            path: PathBuf::from("/p/a.rs"),
            rel_path: "a.rs".into(),
            usages: vec![
                UsageRow { line: 0, col: 3, end_col: 8, text: String::new() },
                UsageRow { line: 2, col: 1, end_col: 6, text: String::new() },
            ],
        }];
        assert_eq!(usage_count(&groups), 2);
        assert_eq!(groups[0].usages[1].display_line(), 3);
    }

    #[test]
    fn summary_parts_cover_the_plural_variants() {
        fn results(n_usages: usize, n_files: usize, outcome: Option<UsagesOutcome>) -> UsagesResults {
            let row = |i: u32| UsageRow { line: i, col: 0, end_col: 1, text: String::new() };
            // One row per file first, the rest on the last file: the count
            // shapes are what the asserts check.
            let groups = (0..n_files)
                .map(|f| {
                    let count = if n_usages == 0 {
                        0
                    } else if f + 1 < n_files {
                        1
                    } else {
                        n_usages.saturating_sub(n_files - 1)
                    };
                    let usages = (0..count as u32).map(row).collect();
                    UsageGroup { path: PathBuf::from(format!("/p/{f}.rs")), rel_path: format!("{f}.rs"), usages }
                })
                .collect();
            UsagesResults { symbol: Some("alpha".into()), groups, outcome }
        }
        let complete = UsagesOutcome::Complete(Default::default());
        assert_eq!(summary_parts(&results(0, 0, Some(complete.clone()))).unwrap().0, "No usages of '{name}' found");
        assert_eq!(summary_parts(&results(1, 1, Some(complete.clone()))).unwrap().0, "1 usage in 1 file");
        let (key, params) = summary_parts(&results(1, 2, Some(complete.clone()))).unwrap();
        assert_eq!(key, "1 usage in {files} files");
        assert_eq!(params, vec![("files", "2".to_string())]);
        let (key, _) = summary_parts(&results(3, 1, Some(complete.clone()))).unwrap();
        assert_eq!(key, "{usages} usages in 1 file");
        let (key, params) = summary_parts(&results(3, 2, Some(complete))).unwrap();
        assert_eq!(key, "{usages} usages in {files} files");
        assert_eq!(params, vec![("usages", "3".to_string()), ("files", "2".to_string())]);
        assert_eq!(summary_parts(&results(0, 0, Some(UsagesOutcome::Cancelled))).unwrap().0, "Cancelled");
        let (key, params) = summary_parts(&results(0, 0, Some(UsagesOutcome::Failed("boom".into())))).unwrap();
        assert_eq!(key, "Usages search failed: {message}");
        assert_eq!(params, vec![("message", "boom".to_string())]);
        assert!(summary_parts(&results(0, 0, None)).is_none());
    }

    #[test]
    fn incomplete_notes_match_the_reference_words() {
        use super::incomplete_note;
        use ide_lsp::types::ReferencesIncomplete;
        assert_eq!(
            incomplete_note(&ReferencesIncomplete::TooManyFiles, "alpha").0,
            "Too many files mention “{symbol}”; the list may be incomplete"
        );
        assert_eq!(
            incomplete_note(&ReferencesIncomplete::FilesSkipped, "alpha").0,
            "Some files mentioning “{symbol}” were too large to read; the list may be incomplete"
        );
        assert_eq!(
            incomplete_note(&ReferencesIncomplete::ServerFailed, "alpha").0,
            "The language server failed; results may be incomplete"
        );
    }

    // The tab menu's close rows (UsagesView.tsx:114-130) over the live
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
            let (_window, usages) = gpui_kit::open_window(
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                cx,
                |window, cx| cx.new(|cx| super::UsagesToolWindow::new(window, cx)),
            )
            .unwrap();
            let _ = cx.update_window(_window, |_, _window, cx| {
                usages.update(cx, |usages, cx| {
                    for symbol in ["alpha", "beta", "gamma"] {
                        usages.tabs.push((symbol.to_string(), super::UsagesTab::default()));
                    }
                    usages.active = Some(2);
                    usages.sync_tab_focus_handles(cx);
                    usages.toggle_pin_tab(2, cx);
                    assert!(usages.tab_pinned(2));
                    assert!(usages.tabs_many(0));
                    usages.close_other_tabs_than(2, cx);
                    assert_eq!(usages.tab_count(), 1);
                    assert_eq!(usages.active_tab_index(), Some(0));
                    assert_eq!(usages.tabs[0].0, "gamma");
                    usages.close_all_tabs(cx);
                    assert_eq!(usages.tab_count(), 0);
                    assert_eq!(usages.active_tab_index(), None);
                });
            });
        });
    }
}
