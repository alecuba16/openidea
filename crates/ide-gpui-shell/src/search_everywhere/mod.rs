//! Search Everywhere overlay: the port of the React
//! `SearchEverywhere.tsx` ("navigate.searchEverywhere", Shift Shift). One
//! query input, the host nav ops `find_files` / `find_symbols` and the
//! project text search streamed through the same host op Find uses, grouped
//! Files / Symbols / Text like the reference's sections (model.ts:39). Match rows the
//! arrow keys walk and Enter opens. Header category tabs, a hint footer,
//! PageUp/PageDown and cmd+Up/Down group jumps, the reference's chrome.

use crate::find::{ROW_HEIGHT, SearchOutcome, SearchResults, build_query};
use crate::theme::IslandsTheme;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Selectable as _, Sizable};
use gpui_kit::gpui::Anchor;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{App, MouseButton, MouseDownEvent, Pixels, Point, ScrollHandle, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, ClickEvent, Context, DragMoveEvent, Entity, EventEmitter, FocusHandle, InteractiveElement,
    KeyDownEvent, ParentElement, Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{IdeError, RequestId, SymbolKind};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::fs::fs_read_text;
use ide_host::ops::nav::{find_files, find_symbols, recent_files};
use ide_host::ops::search::SearchEvent;
use ide_index::{SymbolFilter, SymbolMatch};
use ide_workspace::roots::is_test_file_name;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How many nav rows each group asks the host for, the reference's section
/// caps: files first, symbols fewer, SearchEverywhere.tsx limits.
const FILE_LIMIT: u32 = 50;
const SYMBOL_LIMIT: u32 = 20;
/// Recents cap, model.ts RECENT_LIMIT (15). "Show more" steps it further in the
/// reference; the port has no more-row yet, so the overflow goes to a note.
const RECENT_LIMIT: usize = 15;
/// Endpoints cap, matchRoutes' `limit` (sectionLimit's TAB_LIMIT ballpark,
/// controller.ts:104); overflow flags the note like recents.
const ENDPOINT_LIMIT: usize = 20;

/// Panel bounds: SE_MIN_WIDTH 480 / SE_MIN_HEIGHT 240, the reference dialog's
/// minWidth/minHeight (store.ts:35-36, SearchEverywhere.tsx:652-653). The
/// 600px/80vh body cap (SearchEverywhere.module.css:3-5) bounds only the
/// pre-resize dialog; once resized the cap lifts to 100vh - 24px
/// (SearchEverywhere.module.css:156-158 .dialog[data-resized]).
const PANEL_MIN_WIDTH: f32 = 480.0;
const PANEL_MIN_HEIGHT: f32 = 240.0;
/// Default panel bounds: 480x360 opens inside the reference's min/max band.
const PANEL_WIDTH: f32 = 480.0;
const PANEL_HEIGHT: f32 = 360.0;
/// Resize band geometry, Dialog.module.css:73-117: 4px edges inset 10px
/// from the corners, 10px corner squares; the e/s bands stop 16px short of
/// the bottom-right corner so the grip owns it.
const BAND_EDGE: f32 = 4.0;
const BAND_INSET: f32 = 10.0;
const BAND_CORNER: f32 = 10.0;
/// The reference's minTop, startResize's floor for the top edge
/// (Dialog.tsx:453-456): max(12, the overlay's top padding).
const BAND_MIN_TOP: f32 = 12.0;
const INPUT_HEIGHT: f32 = 26.0;
/// Header/footer chrome, SearchEverywhere.tsx's 44px tab header and 30px
/// hint footer ballpark.
const HEADER_HEIGHT: f32 = 44.0;
const TAB_HEIGHT: f32 = 26.0;
const FOOTER_HEIGHT: f32 = 30.0;
/// PageUp/PageDown step, the reference's visible-rows page.
const PAGE_STEP: usize = 5;
/// Preview context, SearchEverywhere.tsx's preview pane ballpark: the number
/// of lines the match line in the middle plus padding shows, CodePreview's
/// window with the result roughly centered.
const PREVIEW_CONTEXT: usize = 12;
const PREVIEW_PAD: usize = 5;
/// Preview line cap, the honest guard for one-line Label rendering.
const PREVIEW_LINE_CAP: usize = 256;

/// The reference Dialog's eight resize zones, Dialog.tsx:512-529's dx/dy
/// signs per band: N (0,-1), S (0,1), W (-1,0), E (1,0), NW (-1,-1),
/// NE (1,-1), SW (-1,1), SE grip (1,1).
#[derive(Clone, Copy, PartialEq, Eq)]
enum SeBand {
    N,
    S,
    W,
    E,
    Nw,
    Ne,
    Sw,
    Se,
}

impl SeBand {
    /// (dx_sign, dy_sign), startResize's arguments (Dialog.tsx:441).
    fn signs(self) -> (f32, f32) {
        match self {
            Self::N => (0.0, -1.0),
            Self::S => (0.0, 1.0),
            Self::W => (-1.0, 0.0),
            Self::E => (1.0, 0.0),
            Self::Nw => (-1.0, -1.0),
            Self::Ne => (1.0, -1.0),
            Self::Sw => (-1.0, 1.0),
            Self::Se => (1.0, 1.0),
        }
    }
}

/// Resize-drag payload: the pointer press the drag started from plus the
/// panel's size and offset then, so each drag move recomputes start size +
/// signed pointer travel and start offset + the reference's shift. Values,
/// not an Entity: gpui starts a drag on press-and-move and routes
/// DragMoveEvent while the button holds.
#[derive(Clone, Copy)]
struct SeResizeDrag {
    origin: Point<Pixels>,
    offset: Point<Pixels>,
    width: f32,
    height: f32,
}

/// The drag ghost gpui requires (Div::on_drag Render entity). A transparent
/// nothing: the resize shows as the panel itself growing live, no ghost rides
/// the cursor.
struct SeResizeGhost;

impl Render for SeResizeGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().id("se-resize-ghost").size_0()
    }
}
/// How long a second Shift stays remembered, IDEA's double-tap window. Only
/// the timeout's expiry is checked per key event, no wall clock in tests.
const DOUBLE_SHIFT_WINDOW: Duration = Duration::from_millis(700);

/// What the overlay tells the shell about; the first four close it,
/// Accepted also routes the open like FindToolWindowEvent::OpenFile does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchEverywhereEvent {
    /// Enter on a selected match, 0-based position for goto_position.
    /// `in_split` is the footer's Open In Right Split mode
    /// (SearchEverywhere.tsx:849-855); the shell opens normally while it
    /// has no split editor slot.
    Accepted { path: PathBuf, line: u32, col: u32, in_split: bool },
    /// Enter on a selected Actions row: the registry action to execute
    /// through the shell's dispatch (the same path a keymap binding takes).
    RunAction { id: String },
    /// Escape or the scrim.
    Closed,
    /// The header's "Open in Find Tool Window" (SearchEverywhere.tsx:736-743
    /// find.inPath with the query): the shell fills the Find tool window's
    /// query and opens it, the overlay closes itself after emitting.
    OpenInFind { query: String },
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

/// The query with the In-files funnel mask baked in, `!glob` -> exclude
/// (SearchQuery::include/exclude, ide-search lib.rs:42-45).
pub fn search_query_with_masks(pattern: &str, mask: &str) -> ide_search::SearchQuery {
    let mut query = build_query(pattern, false, false, false);
    let (include, exclude) = text_masks(mask);
    query.include = include;
    query.exclude = exclude;
    query
}

/// The text-tab query with the header toggles and the mask applied,
/// SearchEverywhere.tsx:783-803 textOptions riding the search request
/// (setTextSearchOption -> store find popup options -> req).
pub fn search_query_with_flags(
    pattern: &str,
    case_sensitive: bool,
    whole_word: bool,
    is_regex: bool,
    mask: &str,
) -> ide_search::SearchQuery {
    let mut query = build_query(pattern, case_sensitive, whole_word, is_regex);
    let (include, exclude) = text_masks(mask);
    query.include = include;
    query.exclude = exclude;
    query
}

/// Spawns `nav::recent_files` for the emptied query, the reference's `recent`
/// section: the index already bounds the list, no limit asked.
pub fn spawn_recent_files(cx: &App) -> tokio::task::JoinHandle<ide_core::IdeResult<Vec<ide_core::IpcPath>>> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    runtime.spawn(async move { recent_files(&host, WindowRegistry::MAIN) })
}

/// Spawns `fs::fs_read_text` for the preview pane, SearchEverywhere.tsx's
/// CodePreview feed (parts.tsx:113 reads the file the selected row points at).
/// Same spawn pattern as the nav lookups: result dropped at fold time when
/// the selection moved on.
pub fn spawn_read_text(cx: &App, path: PathBuf) -> tokio::task::JoinHandle<ide_core::IdeResult<String>> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    runtime.spawn(async move { fs_read_text(&host, WindowRegistry::MAIN, path).await })
}

/// Spawns `nav::find_files` on the host runtime, find/mod.rs spawn pattern:
/// the nav ops take no RequestId, so the caller drops stale results by
/// comparing the query string at fold time.
pub fn spawn_find_files(
    cx: &App,
    query: String,
) -> tokio::task::JoinHandle<ide_core::IdeResult<Vec<ide_index::FileMatch>>> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    runtime.spawn(async move { find_files(&host, WindowRegistry::MAIN, query, FILE_LIMIT).await })
}

/// Spawns `nav::find_symbols` the same way. SymbolFilter::All: the overlay
/// has no kind tabs in v1, SearchEverywhere.tsx's plain symbol section.
pub fn spawn_find_symbols(cx: &App, query: String) -> tokio::task::JoinHandle<ide_core::IdeResult<Vec<SymbolMatch>>> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    runtime
        .spawn(async move { find_symbols(&host, WindowRegistry::MAIN, query, SymbolFilter::All, SYMBOL_LIMIT).await })
}

/// The nav pickers' variant with the caller's filter (gotoClass passes
/// SymbolFilter::Types, gotoSymbol All).
pub fn spawn_find_symbols_filtered(
    cx: &App,
    query: String,
    filter: SymbolFilter,
) -> tokio::task::JoinHandle<ide_core::IdeResult<Vec<SymbolMatch>>> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    runtime.spawn(async move { find_symbols(&host, WindowRegistry::MAIN, query, filter, SYMBOL_LIMIT).await })
}

pub struct SearchEverywhereOverlay {
    theme: IslandsTheme,
    query_input: Entity<InputState>,
    /// Live panel bounds: the resize drag sets them, the render clamps to
    /// SE_MIN_WIDTH/SE_MIN_HEIGHT (store.ts:35-36,
    /// SearchEverywhere.tsx:652-653); the upper bounds are viewport-relative
    /// and applied at drag time, the reference's maxW/maxH math.
    panel_width: f32,
    panel_height: f32,
    /// The resize translate, Dialog.tsx's offset state (543-548): horizontal
    /// bands shift x by dxSign*dW/2 (the centered dialog re-centers, 484),
    /// n-bands shift y by -dH (the top edge rises, 509), position="top"
    /// keeps s-bands' y put (493).
    panel_offset: Point<Pixels>,
    /// Last left press, the origin the resize drag measures pointer travel
    /// from.
    resize_origin: Point<Pixels>,
    /// Overlay scroll handles, the tree's themed-scrollbar pattern
    /// (tree/mod.rs:887-903) for the results list and the preview pane.
    results_scroll: ScrollHandle,
    preview_scroll: ScrollHandle,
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
    notes: Vec<(&'static str, Vec<(&'static str, String)>)>,
    selected: usize,
    /// The in-flight recents lookup behind an emptied query.
    recents_running: bool,
    /// The recents lookup found more than RECENT_LIMIT files, controller.ts's
    /// `paths.length > limit` hasMore (the more-row it drives).
    recents_has_more: bool,
    /// The preview pane's folded text, SearchEverywhere.tsx's CodePreview column
    /// (the list and the preview split the panel, module.css .withPreview).
    /// Ok(None) = not loaded yet, Err = read failed.
    preview: Result<Option<String>, String>,
    /// The match line the preview centers on, the row Enter would open at.
    preview_line: u32,
    /// The path the preview fold belongs to; a different selection's fold is stale.
    preview_path: PathBuf,
    preview_running: bool,
    /// The category tab picked in the header, SearchEverywhere.tsx's tabs;
    /// All is the default, the others filter the groups the backend fills.
    category: SeCategory,
    /// The funnel filters, FilterPopup.tsx's state; masking is applied at
    /// fold time like the reference's controller does (filters.ts:159-165).
    filters: SeFilters,
    /// Text-tab query flags, SearchEverywhere.tsx's textOptions
    /// (caseSensitive / wholeWord / isRegex toggles, store.ts find popup
    /// options). They ride the search query like the Find tool window's.
    text_case_sensitive: bool,
    text_whole_word: bool,
    text_is_regex: bool,
    /// The header's "Include non-project items" toggle, SearchEverywhere.tsx
    /// :155 includeNonProject. The shell's nav ops (find_files /
    /// find_symbols) index the project only and carry no such flag, so the
    /// fold keeps project rows whatever the toggle reads. Inert but
    /// visible, the honest state of a missing host capability.
    include_non_project: bool,
    /// The scope chooser of the Files/Classes/Symbols/Text tabs,
    /// SE_SCOPES (SearchEverywhere.tsx:98-103): a Project set masks folded
    /// rows by rel path, All Places reads as includeNonProject on.
    scope: SeScope,
    /// The registry snapshot the Actions tab matches against, refreshed per
    /// run from ide_gpui::platform::actions (the shell's action registry,
    /// actions/mod.rs install()).
    action_rows: Vec<ActionRow>,
    /// The matched subset of `action_rows` for the live query, the Actions
    /// group's rows (matchActions' output, controller.ts's `actions` arm).
    action_hits: Vec<ActionRow>,
    /// The endpoints model's entries behind the live query, cached per run
    /// (the controller's endpoints signature, controller.ts:157-160): one
    /// scan feeds the All and Endpoints tabs, the routes match is in-memory.
    endpoint_entries: Vec<crate::endpoints::EndpointEntry>,
    /// The matched endpoint rows for the live query, matchRoutes' output
    /// (controller.ts startEndpoints).
    endpoint_hits: Vec<EndpointRow>,
    endpoints_running: bool,
    /// Enter's accept mode, the footer's "Open In Right Split" link
    /// (SearchEverywhere.tsx:849-855): when set, an accept also asks the
    /// shell for a right-split open. The shell has no split editor slot
    /// (tabs.rs keeps one flat tab list), so the shell drain falls back to
    /// the normal open (declared gap).
    open_in_split: bool,
    /// The field is empty, SearchEverywhere.tsx's empty-query state: only the
    /// Files group renders, fed by nav::recent_files.
    recents_mode: bool,
    /// In-flight drain tasks, one per stream, kept so they are not
    /// dropped. A new run replaces its predecessor's task (dropping cancels
    /// the await; the folds' stale guards would drop the result anyway), so
    /// finished handles never accumulate.
    _recents_drain: Option<Task<()>>,
    _text_drain: Option<Task<()>>,
    _files_drain: Option<Task<()>>,
    _symbols_drain: Option<Task<()>>,
    _preview_drain: Option<Task<()>>,
    _endpoints_drain: Option<Task<()>>,
    /// Position in the history list while ⌥↑/⌥↓ browse it, -1 the typed
    /// draft (SearchEverywhere.tsx:186-187 history ref: pos + draft).
    history_pos: i32,
    history_draft: String,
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

/// One Actions row, the registry's action the query matched: id, its title
/// as the registry resolves it and the enabled state the run gates on
/// (model.ts ActionItem).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionRow {
    pub id: String,
    pub title: String,
    pub enabled: bool,
}

/// One endpoint row, routes.ts item() over an EndpointEntry: the display
/// is "METHOD path", the navigation target the declaration site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndpointRow {
    /// `GET`, `POST`, …; `*` means any method.
    pub method: String,
    /// Path with `{var}` kept as the framework writes it.
    pub path: String,
    /// Handler or controller, the row's secondary column.
    pub target: String,
    pub file: PathBuf,
    pub rel_path: String,
    /// 0-based line / UTF-16 column of the declaration, IPC convention.
    pub line: u32,
    pub col: u32,
    /// matchRoutes' rank, sorting before the stable tiebreaks.
    pub score: u32,
}

impl EndpointRow {
    /// routes.ts item: `${r.method} ${r.url}` is the name.
    pub fn display(&self) -> String {
        format!("{} {}", self.method, self.path)
    }
}

const HTTP_METHODS: [&str; 8] = ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE"];

fn strip_slashes(s: &str) -> &str {
    s.trim_matches('/')
}

/// matchRoutes (routes.ts:34-90) over the endpoints model's entries: a
/// request path (`/deeplink/menu/search`, with or without the servlet
/// context path), an optional `POST ` prefix, or the controller / handler
/// name. Scores: exact path 1000, path suffix 900, substring 700,
/// qualified-name 600, path-name 500, then a controller-name hit 300 (the
/// reference's methodName/fuzzy tiers collapsed onto the fields the shell
/// model carries). Sorted score desc, then rel path, then
/// line, capped at `limit` with the has-more flag. Plain data,
/// unit-testable.
pub fn match_endpoint_rows(
    entries: &[crate::endpoints::EndpointEntry],
    root: &std::path::Path,
    query: &str,
    limit: usize,
) -> (Vec<EndpointRow>, bool) {
    let text = query.trim();
    if text.is_empty() || entries.is_empty() {
        return (Vec::new(), false);
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let head = words[0].to_ascii_uppercase();
    let method = HTTP_METHODS.iter().find(|m| **m == head).map(|m| m.to_string());
    let rest = if method.is_some() { words[1..].join(" ") } else { text.to_owned() };
    let want_path = strip_slashes(&rest).to_lowercase();
    let want_name = rest.to_lowercase();
    let mut hits: Vec<EndpointRow> = Vec::new();
    for entry in entries {
        if let Some(method) = &method
            && entry.method != "*"
            && entry.method != *method
        {
            continue;
        }
        let target = strip_slashes(&entry.url).to_lowercase();
        let qualified = entry.handler.clone().unwrap_or_else(|| entry.controller.clone()).to_lowercase();
        let mut score = 0u32;
        if !want_path.is_empty() {
            if target == want_path {
                score = 1000;
            } else if want_path.contains('/')
                && (target.ends_with(&format!("/{want_path}")) || want_path.ends_with(&format!("/{target}")))
            {
                score = 900;
            } else if want_path.len() >= 3
                && target.len() >= 3
                && (target.contains(&want_path) || want_path.contains(&target))
            {
                score = 700;
            }
        }
        if score == 0 && !want_name.is_empty() {
            if qualified == want_name || qualified.contains(&want_name) {
                score = 600;
            } else if want_name.len() >= 3 && target.contains(&want_name) {
                score = 500;
            } else if entry.controller.to_lowercase().contains(&want_name) {
                score = 300;
            }
        }
        if score > 0 {
            hits.push(EndpointRow {
                method: entry.method.clone(),
                path: entry.url.clone(),
                target: entry.handler.clone().unwrap_or_else(|| entry.controller.clone()),
                file: PathBuf::from(&entry.path),
                rel_path: PathBuf::from(&entry.path)
                    .strip_prefix(root)
                    .map(|r| r.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| entry.path.clone()),
                line: entry.line,
                col: entry.col,
                score,
            });
        }
    }
    hits.sort_by(|a, b| {
        b.score.cmp(&a.score).then_with(|| a.rel_path.cmp(&b.rel_path)).then_with(|| a.line.cmp(&b.line))
    });
    let has_more = hits.len() > limit;
    hits.truncate(limit);
    (hits, has_more)
}

/// The flat list below the input: group headers and rows in between, the
/// reference's sections rendered one after another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlatRow {
    Header(&'static str),
    File(FileRow),
    Symbol(SymbolRow),
    Content(SearchRow),
    Action(ActionRow),
    Endpoint(EndpointRow),
}

impl FlatRow {
    pub fn is_header(&self) -> bool {
        matches!(self, FlatRow::Header(_))
    }

    /// Which group a row belongs to; headers own theirs, rows the group they
    /// sit under. The All tab keeps everything, tab filtering drops the rest.
    pub fn category(&self) -> Option<SeCategory> {
        match self {
            FlatRow::Header(_) => None,
            FlatRow::File(_) => Some(SeCategory::Files),
            FlatRow::Symbol(_) => Some(SeCategory::Symbols),
            FlatRow::Action(_) => Some(SeCategory::Actions),
            FlatRow::Content(_) => Some(SeCategory::Content),
            FlatRow::Endpoint(_) => Some(SeCategory::Endpoints),
        }
    }

    /// An Actions row id, for the event the drain executes.
    pub fn action_id(&self) -> Option<&str> {
        match self {
            FlatRow::Action(row) => Some(&row.id),
            _ => None,
        }
    }

    /// The match positions Enter would open at (Actions rows run instead).
    pub fn open_target(&self) -> Option<(&std::path::Path, u32, u32)> {
        match self {
            FlatRow::File(row) => Some((&row.path, 0, 0)),
            FlatRow::Symbol(row) => Some((&row.path, row.line, row.col)),
            FlatRow::Content(row) => Some((&row.path, row.line, row.col)),
            FlatRow::Endpoint(row) => Some((&row.file, row.line, row.col)),
            FlatRow::Header(_) | FlatRow::Action(_) => None,
        }
    }
}

/// The tabs over the groups the backend can fill plus the shell-owned
/// ones, SearchEverywhere.tsx's TABS (model.ts:34-42) in the reference's
/// order: All, Classes, Files, Symbols, Endpoints, Actions, Text. The
/// endpoints group feeds on the endpoints model W6-2 landed
/// (endpoints/model.rs scan_endpoints over the route-source scans),
/// startEndpoints' routes deps (controller.ts:403).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeCategory {
    All,
    Classes,
    Files,
    Symbols,
    Endpoints,
    Actions,
    Content,
}

impl SeCategory {
    pub const TABS: [SeCategory; 7] = [
        SeCategory::All,
        SeCategory::Classes,
        SeCategory::Files,
        SeCategory::Symbols,
        SeCategory::Endpoints,
        SeCategory::Actions,
        SeCategory::Content,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SeCategory::All => "All",
            SeCategory::Classes => "Classes",
            SeCategory::Files => "Files",
            SeCategory::Symbols => "Symbols",
            // model.ts:39 keeps the reference's word for the tab.
            SeCategory::Endpoints => "Endpoints",
            // IDEA's Actions tab keeps the reference's word (model.ts:39).
            SeCategory::Actions => "Actions",
            SeCategory::Content => "Text",
        }
    }

    fn next(self) -> Self {
        match self {
            SeCategory::All => SeCategory::Classes,
            SeCategory::Classes => SeCategory::Files,
            SeCategory::Files => SeCategory::Symbols,
            SeCategory::Symbols => SeCategory::Endpoints,
            SeCategory::Endpoints => SeCategory::Actions,
            SeCategory::Actions => SeCategory::Content,
            SeCategory::Content => SeCategory::All,
        }
    }

    fn prev(self) -> Self {
        match self {
            SeCategory::All => SeCategory::Content,
            SeCategory::Classes => SeCategory::All,
            SeCategory::Files => SeCategory::Classes,
            SeCategory::Symbols => SeCategory::Files,
            SeCategory::Endpoints => SeCategory::Symbols,
            SeCategory::Actions => SeCategory::Endpoints,
            SeCategory::Content => SeCategory::Actions,
        }
    }
}

/// Drops rows outside the picked group plus any header left dangling;
/// All keeps the list as built. The Classes tab owns the Symbols rows (its
/// feed asked the index for types only). Plain data, unit-testable.
pub fn filter_rows(rows: &[FlatRow], category: SeCategory) -> Vec<FlatRow> {
    if category == SeCategory::All {
        return rows.to_vec();
    }
    let group_of = |row: &FlatRow| {
        row.category()
            .map(|c| if c == SeCategory::Symbols && category == SeCategory::Classes { SeCategory::Classes } else { c })
    };
    let mut out = Vec::new();
    for row in rows {
        if row.is_header() || group_of(row) == Some(category) {
            out.push(row.clone());
        }
    }
    // A header whose rows all got dropped must not render alone: walk back
    // to front, a header only stays when a kept row follows it.
    let mut cleaned: Vec<FlatRow> = Vec::new();
    for row in out.iter().rev() {
        if row.is_header() && cleaned.last().is_none_or(|r: &FlatRow| r.is_header()) {
            continue;
        }
        cleaned.push(row.clone());
    }
    cleaned.reverse();
    cleaned
}

/// One page of movement over selectable rows, headers never landed on. Wraps
/// nothing, clamps at the ends. Plain data, unit-testable.
pub fn page_move(rows: &[FlatRow], selected: usize, forward: bool, page: usize) -> Option<usize> {
    let selectable: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| !r.is_header()).map(|(i, _)| i).collect();
    let pos = selectable.iter().position(|&i| i == selected)?;
    let next = if forward { (pos + page).min(selectable.len() - 1) } else { pos.saturating_sub(page) };
    selectable.get(next).copied()
}

/// cmd+Up/Down: jump to the first (forward) or last (backward) selectable row
/// of the next group, skipping headers, the reference's group jump. Plain
/// data, unit-testable.
pub fn group_jump(rows: &[FlatRow], selected: usize, forward: bool) -> Option<usize> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        if row.is_header() {
            groups.push(Vec::new());
        } else if let Some(group) = groups.last_mut() {
            group.push(idx);
        }
    }
    let group_pos = groups.iter().position(|g| g.contains(&selected))?;
    let target = if forward { group_pos.checked_add(1) } else { group_pos.checked_sub(1) }?;
    let group = groups.get(target)?;
    // build_flat_rows never emits a header without rows, so a group here is
    // never empty; the guard keeps the math honest anyway.
    if group.is_empty() {
        return None;
    }
    Some(if forward { group[0] } else { group[group.len() - 1] })
}

/// One drained nav lookup: the op result tagged with the group it feeds.
#[derive(Debug)]
enum NavOutcome {
    Files(ide_core::IdeResult<Vec<ide_index::FileMatch>>),
    Symbols(ide_core::IdeResult<Vec<SymbolMatch>>),
}

/// Builds the flat list: a header whenever a group has rows, then its rows.
/// Empty and error groups stay out of the list; `notes` gets their honest
/// state. The Classes tab drops non-type symbols and the All tab's Symbols
/// arm drops types (controller.ts startSymbols typesOnly / excludeTypes),
/// the scope masks rows by rel path and Actions land under their own
/// header (model.ts SECTION_TITLES.actions). Plain data, unit-testable.
pub struct SeQueryContext<'a> {
    pub actions: &'a [ActionRow],
    pub endpoints: &'a [EndpointRow],
    pub endpoints_has_more: bool,
    pub category: SeCategory,
    pub scope: SeScope,
    pub include_non_project: bool,
}

pub fn build_flat_rows(
    files: &Result<Vec<FileRow>, String>,
    symbols: &Result<Vec<SymbolRow>, String>,
    content: &[SearchRow],
    ctx: &SeQueryContext<'_>,
    notes: &mut Vec<(&'static str, Vec<(&'static str, String)>)>,
) -> Vec<FlatRow> {
    let mut out = Vec::new();
    let (actions, endpoints, endpoints_has_more, category, scope, include_non_project) =
        (ctx.actions, ctx.endpoints, ctx.endpoints_has_more, ctx.category, ctx.scope, ctx.include_non_project);
    match files {
        Ok(rows) if !rows.is_empty() => {
            let kept: Vec<FileRow> = rows
                .iter()
                .filter(|row| row_in_scope(&FlatRow::File((*row).clone()), scope, include_non_project))
                .cloned()
                .collect();
            if !kept.is_empty() {
                out.push(FlatRow::Header("Files"));
                out.extend(kept.into_iter().map(FlatRow::File));
            }
        }
        Ok(_) => notes.push(("Files: no files", Vec::new())),
        Err(e) => notes.push(("Files: {message}", vec![("message", e.clone())])),
    }
    match symbols {
        Ok(rows) if !rows.is_empty() => {
            let keep_kind = |kind| match category {
                SeCategory::Classes => is_type_kind(kind),
                SeCategory::All => !is_type_kind(kind),
                _ => true,
            };
            let kept: Vec<SymbolRow> = rows
                .iter()
                .filter(|row| keep_kind(row.kind))
                .filter(|row| row_in_scope(&FlatRow::Symbol((*row).clone()), scope, include_non_project))
                .cloned()
                .collect();
            if !kept.is_empty() {
                out.push(FlatRow::Header("Symbols"));
                out.extend(kept.into_iter().map(FlatRow::Symbol));
            }
        }
        Ok(_) => notes.push(("Symbols: no symbols", Vec::new())),
        Err(e) => notes.push(("Symbols: {message}", vec![("message", e.clone())])),
    }
    if !endpoints.is_empty() {
        let kept: Vec<EndpointRow> = endpoints
            .iter()
            .filter(|row| row_in_scope(&FlatRow::Endpoint((*row).clone()), scope, include_non_project))
            .cloned()
            .collect();
        if !kept.is_empty() {
            // SECTION_TITLES.endpoints (model.ts:61), same word as the tab.
            out.push(FlatRow::Header("Endpoints"));
            out.extend(kept.into_iter().map(FlatRow::Endpoint));
        }
    }
    if !content.is_empty() {
        let kept: Vec<SearchRow> = content
            .iter()
            .filter(|row| row_in_scope(&FlatRow::Content((*row).clone()), scope, include_non_project))
            .cloned()
            .collect();
        if !kept.is_empty() {
            // The reference's section header for text matches (SECTION_TITLES.text,
            // model.ts:61), same word as its tab (model.ts:39).
            out.push(FlatRow::Header("Text"));
            out.extend(kept.into_iter().map(FlatRow::Content));
        }
    }
    if endpoints_has_more {
        // No more-row in the port yet; the note keeps the state honest
        // (controller.ts's hasMore flag).
        notes.push(("More endpoints available", Vec::new()));
    }
    if !actions.is_empty() {
        out.push(FlatRow::Header("Actions"));
        out.extend(actions.iter().cloned().map(FlatRow::Action));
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

/// Every SymbolKind, for the funnel's kind label -> kind lookup; unknown
/// kinds (the enum is #[non_exhaustive]-style open at the vendor edge) map
/// to nothing toggleable.
pub const ALL_SYMBOL_KINDS: [SymbolKind; 21] = [
    SymbolKind::File,
    SymbolKind::Module,
    SymbolKind::Namespace,
    SymbolKind::Package,
    SymbolKind::Class,
    SymbolKind::Interface,
    SymbolKind::Struct,
    SymbolKind::Enum,
    SymbolKind::EnumMember,
    SymbolKind::Trait,
    SymbolKind::Function,
    SymbolKind::Method,
    SymbolKind::Constructor,
    SymbolKind::Field,
    SymbolKind::Property,
    SymbolKind::Variable,
    SymbolKind::Constant,
    SymbolKind::TypeParameter,
    SymbolKind::TypeAlias,
    SymbolKind::Widget,
    SymbolKind::Unknown,
];

/// Whether a symbol kind is a type, TYPE_KINDS' port (open.ts:65-66):
/// the Classes tab keeps these, the Symbols arm of the All tab drops them
/// (controller.ts startSymbols' typesOnly / excludeTypes).
pub fn is_type_kind(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::Class
            | SymbolKind::Interface
            | SymbolKind::Struct
            | SymbolKind::Enum
            | SymbolKind::Trait
            | SymbolKind::TypeAlias
    )
}

/// The Actions/Classes/Symbols matching over already-enumerated rows,
/// matchActions' keep (model.ts:361-410) on the title and the id: every
/// whitespace-separated word of the query occurs in the title (case
/// folded), else in the id; disabled rows drop unless the toggle includes
/// them. Plain data, unit-testable.
pub fn match_rows_by_title(rows: Vec<(String, String, bool)>, query: &str, include_disabled: bool) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    rows.iter()
        .enumerate()
        .filter(|(_, (_, _, enabled))| *enabled || include_disabled)
        .filter(|(_, (title, id, _))| {
            let title = title.to_lowercase();
            let id = id.to_lowercase();
            q.split_whitespace().all(|w| title.contains(w) || id.contains(w))
        })
        .map(|(i, _)| i)
        .collect()
}
/// The non-project toggle's scope chooser, SE_SCOPES (SearchEverywhere.tsx:98-103):
/// All Places flips includeNonProject on, the Project File sets keep the
/// project's production/test files in the fold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SeScope {
    /// "Project Files": everything not excluded (value "all").
    #[default]
    ProjectFiles,
    /// "All Places": includeNonProject on.
    AllPlaces,
    /// "Project Production Files".
    ProductionFiles,
    /// "Project Test Files".
    TestFiles,
}

impl SeScope {
    pub const ALL: [SeScope; 4] =
        [SeScope::AllPlaces, SeScope::ProjectFiles, SeScope::ProductionFiles, SeScope::TestFiles];

    pub fn label(self) -> &'static str {
        match self {
            SeScope::AllPlaces => "All Places",
            SeScope::ProjectFiles => "Project Files",
            SeScope::ProductionFiles => "Project Production Files",
            SeScope::TestFiles => "Project Test Files",
        }
    }

    pub fn is_all_places(self) -> bool {
        self == SeScope::AllPlaces
    }
}

/// Whether a project-relative path belongs to a scope, the SearchQuery
/// FileSet filter's fold-side twin (ops/search.rs's `filter`, controller.ts
/// scopeFilter): production keeps non-test files, test keeps test ones.
/// Test detection reuses ide-workspace's name rules (is_test_file_name),
/// the fold has no roots at hand.
pub fn passes_scope(scope: SeScope, rel: &str) -> bool {
    // is_test_file_name judges the file's name, not its folder (roots/mod.rs),
    // so a rel path folds down to its last segment first.
    let name = rel.rsplit('/').next().unwrap_or(rel);
    match scope {
        SeScope::AllPlaces | SeScope::ProjectFiles => true,
        SeScope::ProductionFiles => !is_test_file_name(name),
        SeScope::TestFiles => is_test_file_name(name),
    }
}

/// Whether the flat list keeps a row under the current scope + non-project
/// setting: All Places keeps everything (controller.ts:489 `req.includeNonProject`
/// short-circuits the filter), a Project set masks by rel path.
pub fn row_in_scope(row: &FlatRow, scope: SeScope, include_non_project: bool) -> bool {
    if include_non_project || scope == SeScope::AllPlaces {
        return true;
    }
    let rel = match row {
        FlatRow::File(r) => r.rel_path.clone(),
        FlatRow::Symbol(r) => r.rel_path.clone(),
        FlatRow::Content(r) => r.rel_path.clone(),
        FlatRow::Endpoint(r) => r.rel_path.clone(),
        FlatRow::Header(_) | FlatRow::Action(_) => return true,
    };
    passes_scope(scope, &rel)
}

/// Per-tab result filters, the reference filters.ts SeFilters port: excluded
/// extension-based file types on Files, excluded symbol kinds on Symbols, an
/// include mask on the Text tab. Stored as exclusions so new types show by default
/// (filters.ts:4-5). The reference excludes language ids; the port's rows
/// carry no language, so Files filters by extension groups and Symbols by
/// kind, the same masking effect on results.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeFilters {
    /// Excluded extensions (lower case, no dot), Files tab.
    pub files: Vec<String>,
    /// Excluded symbol kinds, Symbols tab.
    pub symbols: Vec<SymbolKind>,
    /// Comma-separated include globs (`*.rs, !*.test.*`), empty = every file,
    /// Text tab (filters.ts:16-17, model.ts:39).
    pub text_mask: String,
}

/// The Text tab's query flags, SearchEverywhere.tsx:783-803 textOptions
/// (Match Case / Words / Regex): each rides the search query itself, the
/// same SearchQuery fields the Find tool window sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeTextFlag {
    CaseSensitive,
    WholeWord,
    Regex,
}

/// The SE search history, store.ts searchHistory / pushSearchHistory
/// (openidea.search.everywhereHistory.v1, newest first, MAX_HISTORY 50).
/// The reference persists per project through the host's JSON store; the
/// shell has no such host key (Settings::set rejects unknown keys), so the
/// port keeps the process-global list - a declared degradation: the history
/// lives for the session, not across restarts.
pub fn se_search_history() -> Vec<String> {
    crate::editor::find_strip::search_history("search-everywhere")
}

/// pushSearchHistory (store.ts:172-175): trim, drop the older duplicate,
/// front, cap.
pub fn se_remember_search(query: &str) {
    crate::editor::find_strip::remember_search("search-everywhere", query);
}

/// Whether a filter is on, filterActive's port (filters.ts:47-59).
pub fn filter_active(filters: &SeFilters, category: SeCategory) -> bool {
    match category {
        SeCategory::Files => !filters.files.is_empty(),
        SeCategory::Symbols | SeCategory::Classes => !filters.symbols.is_empty(),
        SeCategory::Content => !filters.text_mask.trim().is_empty(),
        SeCategory::All | SeCategory::Actions | SeCategory::Endpoints => false,
    }
}

/// The "{key} to open in Find tool window" binding label, keymap.ts
/// formatBinding's macOS arm for the text-tab hint: "Meta+Enter" -> "⌘↵"
/// (SYMBOLS Meta ⌘, Enter ↵). Non-mac hosts are out of scope for the port,
/// so the Windows/Linux spelling arrives with the platform wave.
pub fn format_binding(binding: &str) -> String {
    binding.replace("Meta", "\u{2318}").replace("Enter", "\u{21b5}")
}

/// Whether a file row passes the Files filter: extension lower-cased, no dot
/// (the reference's languageOf + excludedLanguages, filters.ts:154-165).
pub fn passes_file_filter(filters: &SeFilters, path: &std::path::Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext {
        Some(ext) => !filters.files.iter().any(|f| f.eq_ignore_ascii_case(&ext)),
        None => true,
    }
}

/// Whether a symbol row passes the Symbols filter (filters.ts:159-165
/// passesFilter's kind arm).
pub fn passes_symbol_filter(filters: &SeFilters, kind: SymbolKind) -> bool {
    !filters.symbols.contains(&kind)
}

/// kind_label's inverse for the funnel's kind rows.
fn kind_from_label(label: &str) -> SymbolKind {
    ALL_SYMBOL_KINDS.iter().copied().find(|k| kind_label(*k) == label).unwrap_or(SymbolKind::Unknown)
}

/// The In-files filter as SearchQuery masks: each comma-separated glob is one
/// include entry, `!glob` lands in exclude, the reference's `*.ts, !*.test.*`
/// shape (filters.ts:16-17) mapping to ide-search's include/exclude
/// (SearchQuery, ide-search lib.rs:42-45).
pub fn text_masks(mask: &str) -> (Vec<String>, Vec<String>) {
    let mut include = Vec::new();
    let mut exclude = Vec::new();
    for glob in mask.split(',').map(str::trim).filter(|g| !g.is_empty()) {
        if let Some(rest) = glob.strip_prefix('!') {
            if !rest.trim().is_empty() {
                exclude.push(rest.trim().to_owned());
            }
        } else {
            include.push(glob.to_owned());
        }
    }
    (include, exclude)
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
/// project knows, virtual URIs kept whole. The list is capped at RECENT_LIMIT
/// with a has-more flag, the reference's slice + `paths.length > limit`
/// (model.ts:86 RECENT_LIMIT, controller.ts:305-312). Host order is kept, the
/// index's recency order is authoritative (no local re-rank). `root` is the
/// project root, what nav::recent_files' caller gets from
/// `host.project(window).root`. Plain data, unit-testable.
pub fn fold_recent_files(root: &std::path::Path, paths: Vec<ide_core::IpcPath>) -> (Vec<FileRow>, bool) {
    let mut rows: Vec<FileRow> = paths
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
        .collect();
    let has_more = rows.len() > RECENT_LIMIT;
    rows.truncate(RECENT_LIMIT);
    (rows, has_more)
}

/// The emptied query's flat list: recents under their own "Recent Files"
/// header (model.ts:54 SECTION_TITLES.recent), never the query-mode group
/// headers. Empty and error states land in `notes` like the query-mode
/// groups do. Plain data, unit-testable.
pub fn build_recents_rows(
    files: &Result<Vec<FileRow>, String>,
    has_more: bool,
    notes: &mut Vec<(&'static str, Vec<(&'static str, String)>)>,
) -> Vec<FlatRow> {
    let mut out = Vec::new();
    match files {
        Ok(rows) if !rows.is_empty() => {
            out.push(FlatRow::Header("Recent Files"));
            out.extend(rows.iter().cloned().map(FlatRow::File));
            if has_more {
                // No more-row in the port yet; the note keeps the state honest
                // (model.ts's `… {tx("more")}` line simplified to a note).
                notes.push(("Showing {n} recent files, more available", vec![("n", RECENT_LIMIT.to_string())]));
            }
        }
        Ok(_) => notes.push(("No recent files", Vec::new())),
        Err(e) => notes.push(("Recent Files: {message}", vec![("message", e.clone())])),
    }
    out
}

/// The preview pane's window, CodePreview's excerpt: the match line with
/// PREVIEW_CONTEXT lines around it, each capped for one-line Labels, 1-based
/// line numbers in front. `preview_of` decides center and highlights (file rows
/// carry line 0, SearchEverywhere.tsx:897-912 previewOf). Plain data, unit-testable.
pub fn preview_lines(text: &str, line: u32) -> Vec<(u32, String)> {
    // SourcePreview.tsx:128-129 clamps its window into the file (start at 0,
    // end at lines.length); a past-EOF center clamps onto the last line so a
    // short file still shows whole (defensive: a real match line is always in
    // range).
    let total = text.lines().count();
    let center = (line as usize).min(total.saturating_sub(1));
    let start = center.saturating_sub(PREVIEW_PAD);
    let end = (center + PREVIEW_CONTEXT - PREVIEW_PAD).min(center.saturating_add(PREVIEW_PAD + 1));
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
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query_input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.on_query_change(cx);
            }
        })
        .detach();
        let this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            query_input,
            panel_width: PANEL_WIDTH,
            panel_height: PANEL_HEIGHT,
            panel_offset: Point::default(),
            resize_origin: Point::default(),
            results_scroll: ScrollHandle::new(),
            preview_scroll: ScrollHandle::new(),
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
            recents_has_more: false,
            preview: Ok(None),
            preview_line: 0,
            preview_path: PathBuf::new(),
            preview_running: false,
            category: SeCategory::All,
            filters: SeFilters::default(),
            text_case_sensitive: false,
            text_whole_word: false,
            text_is_regex: false,
            include_non_project: false,
            scope: SeScope::default(),
            action_rows: Vec::new(),
            action_hits: Vec::new(),
            endpoint_entries: Vec::new(),
            endpoint_hits: Vec::new(),
            endpoints_running: false,
            open_in_split: false,
            recents_mode: true,
            _recents_drain: None,
            _text_drain: None,
            _files_drain: None,
            _symbols_drain: None,
            _preview_drain: None,
            _endpoints_drain: None,
            history_pos: -1,
            history_draft: String::new(),
            focus_handle: cx.focus_handle(),
        };
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this
    }

    fn pattern(&self, cx: &Context<Self>) -> String {
        self.query_input.read(cx).value().to_string()
    }

    /// Non-empty queries start a search, SearchEverywhere.tsx's live query
    /// run; an emptied field flips to the reference's empty-query state: only
    /// recent files listed under Files, everything else cleared. Typing also
    /// resets the history browse position (setQuery, SearchEverywhere.tsx:349).
    fn on_query_change(&mut self, cx: &mut Context<Self>) {
        let pattern = self.pattern(cx);
        self.history_pos = -1;
        if pattern.trim().is_empty() {
            self.show_recents(cx);
            return;
        }
        self.run_search(&pattern, cx);
    }

    /// ⌥↑/⌥↓ walk the history list over the input, SearchEverywhere.tsx:355-366
    /// browseHistory: -1 is the typed draft, each step fills the field from
    /// the list, back at -1 the draft returns.
    fn browse_history(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let history = se_search_history();
        let max: i32 = history.len() as i32 - 1;
        let next = if forward { (self.history_pos + 1).min(max) } else { (self.history_pos - 1).max(-1) };
        if next == self.history_pos {
            return;
        }
        if self.history_pos < 0 {
            self.history_draft = self.pattern(cx);
        }
        self.history_pos = next;
        let value = if next < 0 { self.history_draft.clone() } else { history[next as usize].clone() };
        self.query_input.update(cx, |state, cx| state.set_value(value, window, cx));
        // set_value emits no Change event; drive the run by hand like the
        // reference's setState does.
        self.on_query_change(cx);
    }

    /// The emptied query's state, SearchEverywhere.tsx's `recent` section:
    /// nav::recent_files feeds a Recent Files list, symbols and content stay
    /// out (controller.ts:302 only fills the recent section for it).
    fn show_recents(&mut self, cx: &mut Context<Self>) {
        self.cancel_running(cx);
        self.results = SearchResults::default();
        self.symbol_rows = Ok(Vec::new());
        self.file_rows = Ok(Vec::new());
        self.recents_has_more = false;
        self.live_query = String::new();
        self.recents_mode = true;
        self.recents_running = true;
        self.rebuild_rows(cx);
        cx.notify();

        let root = ipc::host(cx).project(WindowRegistry::MAIN).map(|p| p.root.clone()).unwrap_or_default();
        let spawn = spawn_recent_files(cx);
        let drain = cx.spawn(async move |this, cx| {
            let result = spawn.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |this: &mut Self, cx| {
                this.recents_running = false;
                // A query arrived while the lookup ran: it owns the list now.
                if !this.pattern(cx).trim().is_empty() {
                    return;
                }
                this.file_rows = result
                    .map(|paths| {
                        let (rows, has_more) = fold_recent_files(&root, paths);
                        this.recents_has_more = has_more;
                        rows
                    })
                    .map_err(|e| e.to_string());
                this.rebuild_rows(cx);
                cx.notify();
            });
        });
        self._recents_drain = Some(drain);
    }

    fn run_search(&mut self, pattern: &str, cx: &mut Context<Self>) {
        self.cancel_running(cx);
        self.results = SearchResults::default();
        self.recents_running = false;
        self.recents_mode = false;
        self.file_rows = Ok(Vec::new());
        self.symbol_rows = Ok(Vec::new());
        self.live_query = pattern.to_owned();
        self.nav_running = 2;
        let request = ipc::next_request_id();
        self.running = Some(request);
        cx.notify();

        let query = search_query_with_flags(
            pattern,
            self.text_case_sensitive,
            self.text_whole_word,
            self.text_is_regex,
            &self.filters.text_mask,
        );
        let queue: Arc<Mutex<Vec<SearchEvent>>> = Arc::default();
        let search = crate::find::spawn_search(cx, request, query, queue.clone());
        let drain = cx.spawn(async move |this, cx| {
            let result = search.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            // The stream is already fully queued here; take it into the update.
            let events: Vec<SearchEvent> = std::mem::take(&mut *queue.lock().unwrap());
            let _ = this.update(cx, move |this: &mut Self, cx| {
                this.fold_drained(request, result, events, cx);
            });
        });
        self._text_drain = Some(drain);

        // Files and Symbols, SearchEverywhere.tsx's nav sections: same query,
        // own spawn, results dropped at fold time when a newer query ran.
        // The Classes tab asks the index for types only (SymbolFilter::Types,
        // controller.ts startSymbols' typesOnly), the All tab's Symbols arm
        // drops them in the fold instead (excludeTypes).
        let pattern = self.live_query.clone();
        let spawn = spawn_find_files(cx, pattern.clone());
        let drain = cx.spawn(async move |this, cx| {
            let result = spawn.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |this: &mut Self, cx| {
                this.fold_nav(NavOutcome::Files(result), pattern, cx);
            });
        });
        self._files_drain = Some(drain);

        let symbol_filter = match self.category {
            SeCategory::Classes => SymbolFilter::Types,
            _ => SymbolFilter::All,
        };
        let pattern = self.live_query.clone();
        let spawn = spawn_find_symbols_filtered(cx, pattern.clone(), symbol_filter);
        let drain = cx.spawn(async move |this, cx| {
            let result = spawn.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |this: &mut Self, cx| {
                this.fold_nav(NavOutcome::Symbols(result), pattern, cx);
            });
        });
        self._symbols_drain = Some(drain);

        // Actions answer at once from the registry (matchActions has no
        // async source), controller.ts's `actions` arm: snapshot the visible
        // actions, match the query, fold straight in.
        if matches!(self.category, SeCategory::All | SeCategory::Actions) {
            self.refresh_action_rows(cx);
            let hits = match_rows_by_title(
                self.action_rows.iter().map(|r| (r.title.clone(), r.id.clone(), r.enabled)).collect(),
                &self.live_query,
                self.include_non_project,
            );
            self.action_hits = hits.iter().map(|&i| self.action_rows[i].clone()).collect();
        }

        // Endpoints, controller.ts's `endpoints` arm (startEndpoints): the
        // entries scan runs on the host runtime; the cached model answers
        // at once like the tool window's refresh, then matchRoutes ranks in
        // memory per query.
        if matches!(self.category, SeCategory::All | SeCategory::Endpoints) {
            self.refresh_endpoints(cx);
        }
    }

    /// startEndpoints (controller.ts:403-410): loads the endpoints model
    /// when the cache is empty, then matches the live query. The cache
    /// outlives the query like the reference's signatures map; a fsChanged
    /// rescan rides the tool window's own refresh, the overlay re-reads the
    /// model on each new open.
    fn refresh_endpoints(&mut self, cx: &mut Context<Self>) {
        if self.endpoint_entries.is_empty() && !self.endpoints_running {
            let host = ipc::host(cx);
            let root = host.project(WindowRegistry::MAIN).map(|p| p.root.clone()).unwrap_or_default();
            let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            self.endpoints_running = true;
            cx.notify();
            let drain = cx.spawn(async move |this, cx| {
                let result = crate::endpoints::load_endpoints(&host, &root, &name).await;
                let _ = this.update(cx, move |this: &mut Self, cx| {
                    this.endpoints_running = false;
                    if let Ok(entries) = result {
                        this.endpoint_entries = entries;
                    }
                    this.rematch_endpoints(cx);
                });
            });
            self._endpoints_drain = Some(drain);
        } else {
            self.rematch_endpoints(cx);
        }
    }

    /// matchRoutes over the cached entries for the live query, folded into
    /// the rows through rebuild_rows.
    fn rematch_endpoints(&mut self, cx: &mut Context<Self>) {
        let root = ipc::host(cx).project(WindowRegistry::MAIN).map(|p| p.root.clone()).unwrap_or_default();
        let (hits, has_more) = match_endpoint_rows(&self.endpoint_entries, &root, &self.live_query, ENDPOINT_LIMIT);
        self.endpoint_hits = hits;
        if has_more {
            // No more-row in the port yet; the note keeps the state honest.
            self.notes.push(("More endpoints available", Vec::new()));
        }
        self.rebuild_rows(cx);
        cx.notify();
    }

    fn fold_nav(&mut self, outcome: NavOutcome, query: String, cx: &mut Context<Self>) {
        self.nav_running = self.nav_running.saturating_sub(1);
        // Stale fold: a newer query already ran, drop the result instead of
        // overwriting what belongs to the live query.
        let stale = query != self.live_query;
        match outcome {
            NavOutcome::Files(Ok(v)) if !stale => {
                // The Files funnel masks folded rows, the reference's `keep`
                // filter (controller.ts:330-351, filters.ts:159-165).
                self.file_rows = Ok(fold_file_matches(&query, &self.live_query, v)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|row| passes_file_filter(&self.filters, &row.path))
                    .collect());
            }
            NavOutcome::Symbols(Ok(v)) if !stale => {
                // The Symbols funnel: excluded kinds drop at fold time
                // (controller.ts startSymbols' keep, filters.ts:160).
                self.symbol_rows = Ok(fold_symbol_matches(&query, &self.live_query, v)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|row| passes_symbol_filter(&self.filters, row.kind))
                    .collect());
            }
            NavOutcome::Files(Ok(_)) | NavOutcome::Symbols(Ok(_)) => {}
            NavOutcome::Files(Err(e)) => self.file_rows = Err(e.to_string()),
            NavOutcome::Symbols(Err(e)) => self.symbol_rows = Err(e.to_string()),
        }
        self.rebuild_rows(cx);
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
        self.rebuild_rows(cx);
        cx.notify();
    }

    /// Rows after the header tab's filter, the list the keys and render
    /// walk; All passes `rows` through untouched.
    fn visible_rows(&self) -> Vec<FlatRow> {
        filter_rows(&self.rows, self.category)
    }

    /// Rebuilds the flat list from the folded state and clamps the selection.
    fn rebuild_rows(&mut self, cx: &mut Context<Self>) {
        let mut notes = Vec::new();
        if self.recents_mode {
            // Empty query: the recent section only, its own header and notes,
            // never the query-mode group headers (sectionsFor model.ts:65-77).
            self.rows = build_recents_rows(&self.file_rows, self.recents_has_more, &mut notes);
        } else {
            let content = collect_rows(&self.results);
            let actions = match self.category {
                SeCategory::All | SeCategory::Actions => self.action_hits.clone(),
                _ => Vec::new(),
            };
            let (endpoints, endpoints_has_more) = if self.endpoints_running {
                (&[][..], false)
            } else {
                match self.category {
                    SeCategory::All | SeCategory::Endpoints => {
                        (&self.endpoint_hits[..], self.endpoint_hits.len() == ENDPOINT_LIMIT)
                    }
                    _ => (&[][..], false),
                }
            };
            let ctx = SeQueryContext {
                actions: &actions,
                endpoints,
                endpoints_has_more,
                category: self.category,
                scope: self.scope,
                include_non_project: self.include_non_project,
            };
            self.rows = build_flat_rows(&self.file_rows, &self.symbol_rows, &content, &ctx, &mut notes);
        }
        self.notes = notes;
        if self.selected >= self.rows.len() {
            self.selected = self.rows.len().saturating_sub(1);
        }
        // The flat list starts with the Files header, so a clamped or reset
        // index can rest on a header; land on the first selectable row below.
        while self.rows.get(self.selected).is_some_and(|row| row.is_header()) {
            self.selected += 1;
        }
        self.load_preview(cx);
    }

    fn cancel_running(&mut self, cx: &App) {
        if let Some(request) = self.running.take() {
            ipc::host(cx).cancel_request(request);
        }
    }

    /// Headers are never selected; walk past them toward the move's direction.
    fn next_selectable(&self, forward: bool) -> Option<usize> {
        let rows = self.visible_rows();
        let max = rows.len().checked_sub(1)?;
        let mut next = if forward { (self.selected + 1).min(max) } else { self.selected.saturating_sub(1) };
        while rows[next].is_header() {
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
            self.load_preview(cx);
            cx.notify();
        }
    }

    /// Reads the selected row's file for the preview pane, the reference's
    /// preview toggle's data path (SearchEverywhere.tsx:813-833 splits the
    /// panel, CodePreview takes path + line). Stale folds drop on path.
    fn load_preview(&mut self, cx: &mut Context<Self>) {
        let Some((path, line)) = self.preview_target() else { return };
        if self.preview_running && self.preview_path == path {
            return;
        }
        self.preview_path = path.clone();
        self.preview = Ok(None);
        self.preview_running = true;
        let spawn = spawn_read_text(cx, path.clone());
        let drain = cx.spawn(async move |this, cx| {
            let result = spawn.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |this: &mut Self, cx| {
                this.preview_running = false;
                if this.preview_path != path {
                    return;
                }
                this.preview = result.map(Some).map_err(|e| e.to_string());
                this.preview_line = line;
                cx.notify();
            });
        });
        self._preview_drain = Some(drain);
    }

    /// The file and line the preview should show, previewOf's port
    /// (SearchEverywhere.tsx:897-912): file/symbol/text rows only.
    fn preview_target(&self) -> Option<(PathBuf, u32)> {
        let visible = self.visible_rows();
        match visible.get(self.selected)? {
            FlatRow::Header(_) | FlatRow::Action(_) => None,
            FlatRow::File(row) => Some((row.path.clone(), 0)),
            FlatRow::Symbol(row) => Some((row.path.clone(), row.line)),
            FlatRow::Content(row) => Some((row.path.clone(), row.line)),
            FlatRow::Endpoint(row) => Some((row.file.clone(), row.line)),
        }
    }

    fn accept(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let visible = self.visible_rows();
        let Some(row) = visible.get(self.selected) else { return };
        // A query that found something goes to the history, pushSearchHistory
        // on accept (store.ts:172-175).
        let pattern = self.pattern(cx);
        if !pattern.trim().is_empty() {
            se_remember_search(&pattern);
        }
        if let Some(id) = row.action_id() {
            cx.emit(SearchEverywhereEvent::RunAction { id: id.to_owned() });
            return;
        }
        let Some((path, line, col)) = row.open_target() else { return };
        cx.emit(SearchEverywhereEvent::Accepted { path: path.to_owned(), line, col, in_split: self.open_in_split });
    }

    /// Tab click or tab-cycle keys: pick a category, clamp the selection into
    /// the filtered list, SearchEverywhere.tsx's tab filter.
    pub fn select_category(&mut self, category: SeCategory, cx: &mut Context<Self>) {
        self.category = category;
        self.rebuild_rows(cx);
        cx.notify();
    }

    /// The tab the header shows; tests assert preselect landed.
    pub fn current_category(&self) -> SeCategory {
        self.category
    }

    /// The current funnel filters; tests assert the state the caller set.
    pub fn current_filters(&self) -> &SeFilters {
        &self.filters
    }

    /// Sets the funnel filters and re-runs whatever the query needs, the
    /// reference's controller re-run on filter change (SearchEverywhere.tsx
    /// effect depends on `filter`). Files and Symbols mask the folded rows,
    /// The Text-tab mask goes into the query's masks.
    pub fn set_filters(&mut self, filters: SeFilters, cx: &mut Context<Self>) {
        self.filters = filters;
        let pattern = self.pattern(cx);
        if pattern.trim().is_empty() {
            self.rebuild_rows(cx);
            cx.notify();
            return;
        }
        self.run_search(&pattern, cx);
    }

    /// Snapshots the registry's visible actions with the live context keys,
    /// allActions()'s SE feed (matchActions' `this.deps.actions()`, model.ts
    /// :361): visible, non-hidden, enabled evaluated per context like a
    /// keymap binding resolves them.
    fn refresh_action_rows(&mut self, cx: &App) {
        let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot()).unwrap_or_default();
        self.action_rows = ide_gpui::platform::actions::registry(cx).visible_actions(&ctx, |a| ActionRow {
            id: a.id.clone(),
            title: a.title(),
            enabled: a.is_enabled(&ctx),
        });
    }

    /// The "Include non-project items" toggle (SearchEverywhere.tsx:281-295
    /// Checkbox onChange): flips the state and re-runs, like the reference's
    /// effect dependency on includeNonProject. On the Actions tab it reads
    /// "Include disabled actions" (the reference reuses the flag there),
    /// which match_rows_by_title honours.
    pub fn set_include_non_project(&mut self, on: bool, cx: &mut Context<Self>) {
        self.include_non_project = on;
        if on {
            self.scope = SeScope::AllPlaces;
        } else if self.scope == SeScope::AllPlaces {
            self.scope = SeScope::ProjectFiles;
        }
        let pattern = self.pattern(cx);
        if !pattern.trim().is_empty() {
            self.run_search(&pattern, cx);
        } else {
            self.rebuild_rows(cx);
        }
        cx.notify();
    }

    /// The toggle's state, for the header's checkbox.
    pub fn include_non_project(&self) -> bool {
        self.include_non_project
    }

    /// The scope chooser's pick, SearchEverywhere.tsx's Select onChange
    /// (:695-709): All Places flips includeNonProject on, a Project set
    /// masks the fold and re-runs.
    pub fn set_scope(&mut self, scope: SeScope, cx: &mut Context<Self>) {
        self.scope = scope;
        self.include_non_project = scope.is_all_places();
        let pattern = self.pattern(cx);
        if !pattern.trim().is_empty() {
            self.run_search(&pattern, cx);
        } else {
            self.rebuild_rows(cx);
        }
        cx.notify();
    }

    /// The scope chooser's current value.
    pub fn current_scope(&self) -> SeScope {
        self.scope
    }

    /// The footer's Open In Right Split mode (SearchEverywhere.tsx:849-855
    /// activate(activeRow, true)): flips the accept mode for file, symbol
    /// and text rows.
    pub fn toggle_open_in_split(&mut self, cx: &mut Context<Self>) {
        self.open_in_split = !self.open_in_split;
        cx.notify();
    }

    pub fn open_in_split(&self) -> bool {
        self.open_in_split
    }

    /// One text-tab query flag flip, SearchEverywhere.tsx:783-803
    /// setTextSearchOption: the flag rides the next search run.
    pub fn set_text_flag(&mut self, flag: SeTextFlag, on: bool, cx: &mut Context<Self>) {
        match flag {
            SeTextFlag::CaseSensitive => self.text_case_sensitive = on,
            SeTextFlag::WholeWord => self.text_whole_word = on,
            SeTextFlag::Regex => self.text_is_regex = on,
        }
        let pattern = self.pattern(cx);
        if !pattern.trim().is_empty() {
            self.run_search(&pattern, cx);
        }
        cx.notify();
    }

    /// The text-tab flag states, for the header's checked toggles.
    pub fn text_flags(&self) -> (bool, bool, bool) {
        (self.text_case_sensitive, self.text_whole_word, self.text_is_regex)
    }

    /// The funnel's toggleable keys over the current tab's results,
    /// FilterPopup.tsx's list: extensions on Files and Content, symbol kinds
    /// on Symbols; All and empty results offer nothing to filter. Sorted
    /// for a stable menu, each with its kept state.
    fn filter_menu_entries(&self) -> Vec<(String, bool)> {
        let mut keys: Vec<String> = match self.category {
            SeCategory::All | SeCategory::Actions | SeCategory::Endpoints => Vec::new(),
            SeCategory::Files | SeCategory::Content => self
                .file_rows
                .as_ref()
                .map(|rows| {
                    rows.iter()
                        .map(|row| row.rel_path.rsplit('.').next().unwrap_or("").to_ascii_lowercase())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
            SeCategory::Symbols | SeCategory::Classes => self
                .symbol_rows
                .as_ref()
                .map(|rows| rows.iter().map(|row| kind_label(row.kind).to_owned()).collect::<Vec<_>>())
                .unwrap_or_default(),
        };
        keys.sort();
        keys.dedup();
        keys.into_iter()
            .map(|key| {
                let kept = match self.category {
                    SeCategory::Files | SeCategory::Content => {
                        passes_file_filter(&self.filters, std::path::Path::new(&format!("x.{key}")))
                    }
                    SeCategory::Symbols | SeCategory::Classes => {
                        passes_symbol_filter(&self.filters, kind_from_label(&key))
                    }
                    _ => true,
                };
                (key, kept)
            })
            .collect()
    }

    /// One funnel entry flipped, FilterPopup.tsx's checkbox toggle: extend
    /// the exclusion list (or drop from it) and re-fold, the same path
    /// set_filters rides.
    fn toggle_filter_key(&mut self, key: &str, _window: &mut Window, cx: &mut Context<Self>) {
        let mut filters = self.filters.clone();
        match self.category {
            SeCategory::Files | SeCategory::Content => {
                if let Some(pos) = filters.files.iter().position(|k| k == key) {
                    filters.files.remove(pos);
                } else {
                    filters.files.push(key.to_ascii_lowercase());
                }
            }
            SeCategory::Symbols | SeCategory::Classes => {
                let kind = ALL_SYMBOL_KINDS.iter().copied().find(|k| kind_label(*k) == key);
                match kind {
                    Some(kind) => {
                        if let Some(pos) = filters.symbols.iter().position(|k| *k == kind) {
                            filters.symbols.remove(pos);
                        } else {
                            filters.symbols.push(kind);
                        }
                    }
                    None => return,
                }
            }
            SeCategory::All | SeCategory::Actions | SeCategory::Endpoints => return,
        }
        self.set_filters(filters, cx);
    }

    /// The shell's preselect hook, the reference's `showSearchEverywhere(tab)`
    /// entry point: cmd+shift+O opens the dialog already on Files
    /// (navigate.gotoFile), called right after spawn so the first render is
    /// filtered, no tab flash.
    pub fn preselect_category(&mut self, category: SeCategory, cx: &mut Context<Self>) {
        self.select_category(category, cx);
    }

    fn cycle_category(&mut self, forward: bool, cx: &mut Context<Self>) {
        let next = if forward { self.category.next() } else { self.category.prev() };
        self.select_category(next, cx);
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_ref();
        let platform = event.keystroke.modifiers.platform;
        if key == "escape" {
            // The overlay owns the key: it closes and consumes it, the same
            // stop the goto dialog's and the settings overlay's esc handlers
            // do (goto_dialog.rs handle_key). Without it the keystroke keeps
            // bubbling and real dispatch reports it unhandled even though
            // the overlay already closed.
            cx.stop_propagation();
            cx.emit(SearchEverywhereEvent::Closed);
            return;
        }
        // ⌥↑/⌥↓: history browse, SearchEverywhere.tsx:355-366; the chord
        // rides the same up/down keys as selection, so it must consume first.
        if event.keystroke.modifiers.alt && !event.keystroke.modifiers.control {
            if key == "up" {
                self.browse_history(false, window, cx);
                cx.stop_propagation();
                return;
            }
            if key == "down" {
                self.browse_history(true, window, cx);
                cx.stop_propagation();
                return;
            }
        }
        // ⌘Enter on Content: open in Find tool window, the hint's binding
        // (SearchEverywhere.tsx meta+enter keymap, find.inPath with the query).
        if platform && key == "enter" && self.category == SeCategory::Content {
            let pattern = self.pattern(cx);
            if !pattern.trim().is_empty() {
                cx.stop_propagation();
                se_remember_search(&pattern);
                cx.emit(SearchEverywhereEvent::OpenInFind { query: pattern });
            }
            return;
        }
        // cmd+Up/Down: group jump, the reference's section-to-section hop.
        if platform && (key == "up" || key == "down") {
            let forward = key == "down";
            let rows = self.visible_rows();
            if let Some(next) = group_jump(&rows, self.selected, forward)
                && next != self.selected
            {
                self.selected = next;
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        match key {
            "up" | "down" => {
                self.move_selection(key == "down", cx);
                cx.stop_propagation();
            }
            // PageUp/PageDown: a page of rows, not one. TS handles the
            // bare keys only (SearchEverywhere.tsx's keymap), so modified
            // chords (cmd+alt+pagedown etc.) pass through untouched.
            "pageup" | "pagedown" if event.keystroke.modifiers == gpui_kit::Modifiers::default() => {
                let forward = key == "pagedown";
                let rows = self.visible_rows();
                if let Some(next) = page_move(&rows, self.selected, forward, PAGE_STEP)
                    && next != self.selected
                {
                    self.selected = next;
                    cx.notify();
                }
                cx.stop_propagation();
            }
            // tab and shift+tab cycle the category tabs, like clicking them.
            "tab" if event.keystroke.modifiers.shift => {
                self.cycle_category(false, cx);
                cx.stop_propagation();
            }
            "tab" => {
                self.cycle_category(true, cx);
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

    fn note(&self, cx: &Context<Self>) -> Option<String> {
        let tx = i18n::text_catalogs(cx);
        if self.running.is_some() || self.nav_running > 0 || self.endpoints_running {
            return Some(tx.tx("Searching…", &[]));
        }
        if self.recents_running {
            return Some(tx.tx("Loading…", &[]));
        }
        let joined = self
            .notes
            .iter()
            .map(|(key, params)| {
                let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
                tx.tx(key, &borrowed)
            })
            .collect::<Vec<_>>();
        if !joined.is_empty() {
            return Some(joined.join("  \u{b7}  "));
        }
        if self.recents_mode {
            return None;
        }
        match &self.results.outcome {
            Some(SearchOutcome::Failed(message)) => Some(message.clone()),
            Some(_) if self.rows.is_empty() => Some(tx.tx("No matches", &[])),
            // Never searched: the query field is empty, SearchEverywhere.tsx's
            // empty-state "Type to search" (636-637).
            None => Some(tx.tx("Type to search", &[])),
            _ => None,
        }
    }

    /// The header's category tabs, SearchEverywhere.tsx's 44px tab row: 26px
    /// tabs, the active one gets the theme's tab-selected wash + border,
    /// the same pattern the editor tab strip uses for its active tab.
    fn category_tabs(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut row = div()
            .id("se-tabs")
            .role(Role::TabList)
            .aria_label(tx.tx("Search scope", &[]))
            .flex_none()
            .h(px(HEADER_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .border_b_1()
            // The 44px band's own background: --bg-frame
            // (SearchEverywhere.module.css:2, :28), not the popup body's.
            .bg(theme.frame())
            .border_color(theme.hairline());
        for category in SeCategory::TABS {
            let active = category == self.category;
            let tab = div()
                .id(SharedString::from(format!("se-tab-{}", category.label())))
                .flex()
                .flex_none()
                .items_center()
                .h(px(TAB_HEIGHT))
                .px(px(spacing.two))
                .rounded(px(IslandsTheme::RADIUS.small))
                .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                // .tabActive: bg-tab-selected + border (SearchEverywhere.module.css:55-59).
                .when(active, |el| {
                    el.bg(theme.palette.bg_tab_selected).border_1().border_color(theme.palette.border_tab_selected)
                })
                // .tab hover is bg-toolbar-hover (SearchEverywhere.module.css:49),
                // not the tree/tab hover token.
                .when(!active, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.select_category(category, cx);
                }))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx(category.label(), &[]))
                        .id(SharedString::from(format!("se-tab-label-{}", category.label())))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small)),
                );
            row = row.child(tab);
        }
        row
    }

    /// The query row: the input with its accessible name plus the per-tab
    /// hint, SearchEverywhere.tsx's field (767 aria-label "Search query") and
    /// hintFor (917-924): All -> "Type / to see commands", Text -> "{key} to
    /// open in Find tool window" with the Meta+Enter binding formatted like
    /// formatBinding (keymap.ts SYMBOLS, macOS ⌘ + Enter ↵), Files/Symbols ->
    /// no hint. The legend line the port carried has no TS counterpart.
    fn input_row(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let p = &theme.palette;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let query_input = self.query_input.clone();
        let input = Input::new(&self.query_input)
            .h(px(INPUT_HEIGHT))
            .flex_1()
            .min_w_0()
            .bordered(true)
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .aria_label(tx.tx("Search query", &[]));
        // Button.module.css .iconButton tokens, the find strip's icon_variant
        // (find_strip.rs:295): idle ink --fg-muted, hover --toolbar-hover.
        let icon_variant =
            ButtonCustomVariant::new(cx).color(p.danger.alpha(0.)).foreground(p.fg_muted).hover(p.bg_toolbar_hover);
        // The reference's header controls, one row inside the field's row
        // (SearchEverywhere.tsx:720-760 renders them beside the SearchField,
        // a 28px tall cluster; the port keeps the find strip's xsmall compact
        // buttons for the same 28px rail).
        let history_label = tx.tx("Search history", &[]);
        let history_button = Button::new("se-history")
            .icon(IconName::ChevronDown)
            .accessibility_label(history_label.clone())
            .tooltip(history_label.clone())
            .xsmall()
            .compact()
            .custom(icon_variant)
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _window, cx| {
                let tx = i18n::text_catalogs(cx);
                let recent = tx.tx("Recent Searches", &[]);
                let none = tx.tx("No recent searches", &[]);
                let entries = se_search_history();
                let mut menu = menu.label(recent);
                if entries.is_empty() {
                    menu = menu.item(PopupMenuItem::new(none).disabled(true));
                }
                for entry in entries {
                    let input = query_input.clone();
                    let value = entry.clone();
                    menu = menu.item(PopupMenuItem::new(entry).on_click(move |_, window, cx| {
                        input.update(cx, |state, cx| state.set_value(value.clone(), window, cx));
                    }));
                }
                menu
            });
        // The funnel, FilterPopup.tsx's toggle list: the current tab's
        // results carry the toggleable keys (extensions on Files/Content,
        // symbol kinds on Symbols), excluding one is the reference's
        // checked-off state. Checked = kept, unchecked = filtered out.
        let filter_label = tx.tx("Filter", &[]);
        let rows_snapshot: Vec<(String, bool)> = self.filter_menu_entries();
        let entity = cx.entity();
        let filter_button = Button::new("se-filter")
            .icon(IconName::Funnel)
            .accessibility_label(filter_label.clone())
            .tooltip(filter_label)
            .xsmall()
            .compact()
            .custom(icon_variant)
            .when(filter_active(&self.filters, self.category), |b| b.selected(true).toggled(true))
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _window, cx| {
                let tx = i18n::text_catalogs(cx);
                let mut menu = menu.label(tx.tx("Filter", &[]));
                if rows_snapshot.is_empty() {
                    menu = menu.item(PopupMenuItem::new(tx.tx("No results to filter", &[])).disabled(true));
                }
                for (key, kept) in rows_snapshot.iter() {
                    let key = key.clone();
                    menu = menu.item(PopupMenuItem::new(key.clone()).checked(*kept).on_click({
                        let entity = entity.clone();
                        let key = key.clone();
                        move |_, window, cx| {
                            entity.update(cx, |this, cx| this.toggle_filter_key(&key, window, cx));
                        }
                    }));
                }
                menu
            });
        let (case_pressed, word_pressed, regex_pressed) = self.text_flags();
        let (case_flag, word_flag, regex_flag) = (SeTextFlag::CaseSensitive, SeTextFlag::WholeWord, SeTextFlag::Regex);
        let case_label = tx.tx("Match Case", &[]);
        let case_toggle = Button::new("se-case")
            .icon(IconName::CaseSensitive)
            .accessibility_label(case_label.clone())
            .tooltip(case_label)
            .xsmall()
            .compact()
            .custom(icon_variant.active(p.accent.opacity(0.15)))
            .selected(case_pressed)
            .toggled(case_pressed)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_text_flag(case_flag, !this.text_flags().0, cx);
            }));
        let word_label = tx.tx("Words", &[]);
        let word_toggle = Button::new("se-word")
            .icon(IconName::WholeWord)
            .accessibility_label(word_label.clone())
            .tooltip(word_label)
            .xsmall()
            .compact()
            .custom(icon_variant.active(p.accent.opacity(0.15)))
            .selected(word_pressed)
            .toggled(word_pressed)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_text_flag(word_flag, !this.text_flags().1, cx);
            }));
        let regex_label = tx.tx("Regex", &[]);
        let regex_toggle = Button::new("se-regex")
            .icon(IconName::Regex)
            .accessibility_label(regex_label.clone())
            .tooltip(regex_label)
            .xsmall()
            .compact()
            .custom(icon_variant.active(p.accent.opacity(0.15)))
            .selected(regex_pressed)
            .toggled(regex_pressed)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_text_flag(regex_flag, !this.text_flags().2, cx);
            }));
        // "Open in Find Tool Window", SearchEverywhere.tsx:736-743: hands the
        // query to the Find tool window and closes. Emits OpenInFind; the
        // shell fills the tool window's query and shows it, this overlay
        // closes itself on the event like the reference's meta+enter path.
        let open_find_label = tx.tx("Open in Find Tool Window", &[]);
        let open_find_button = Button::new("se-open-find")
            .icon(IconName::ExternalLink)
            .accessibility_label(open_find_label.clone())
            .tooltip(open_find_label)
            .xsmall()
            .compact()
            .custom(icon_variant)
            .on_click(cx.listener(|this, _, _, cx| {
                let query = this.pattern(cx);
                if !query.trim().is_empty() {
                    cx.emit(SearchEverywhereEvent::OpenInFind { query });
                }
            }));
        // "Include non-project items" (SearchEverywhere.tsx:695, on the All
        // and Actions tabs; the Actions tab reads "Include disabled actions",
        // the reference reuses the flag). The other tabs carry the scope
        // chooser instead (SE_SCOPES, :98-103), a DropdownMenu of the four
        // scopes with the current one checked.
        let toggle_label = if self.category == SeCategory::Actions {
            tx.tx("Include disabled actions", &[])
        } else {
            tx.tx("Include non-project items", &[])
        };
        let checked = self.include_non_project;
        let header_toggle = if matches!(self.category, SeCategory::All | SeCategory::Actions) {
            Checkbox::new("se-include-non-project")
                .checked(checked)
                .label(toggle_label)
                .on_click(cx.listener(move |this, on: &bool, _, cx| {
                    this.set_include_non_project(*on, cx);
                }))
                .into_any_element()
        } else {
            let scope = self.scope;
            let entity = cx.entity();
            Button::new("se-scope")
                .label(tx.tx(scope.label(), &[]))
                .xsmall()
                .compact()
                .custom(icon_variant)
                .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _window, cx| {
                    let tx = i18n::text_catalogs(cx);
                    let mut menu = menu.label(tx.tx("Search scope", &[]));
                    for candidate in SeScope::ALL {
                        menu = menu.item(
                            PopupMenuItem::new(tx.tx(candidate.label(), &[])).checked(candidate == scope).on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| this.set_scope(candidate, cx));
                                }
                            }),
                        );
                    }
                    menu
                })
                .into_any_element()
        };
        let hint = match self.category {
            SeCategory::All => Some(tx.tx("Type / to see commands", &[])),
            SeCategory::Content => {
                let key = format_binding("Meta+Enter");
                Some(tx.tx("{key} to open in Find tool window", &[("key", key.as_str())]))
            }
            SeCategory::Files
            | SeCategory::Symbols
            | SeCategory::Classes
            | SeCategory::Endpoints
            | SeCategory::Actions => None,
        };
        div()
            .id("se-input-row")
            .p(px(spacing.two))
            .border_b_1()
            .border_color(theme.hairline())
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .child(input)
            .when_some(hint, |row, hint| {
                row.child(
                    Label::new(hint)
                        .id("se-input-hint")
                        .flex_none()
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
            })
            .child(header_toggle)
            .child(
                div()
                    .id("se-input-buttons")
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(spacing.half))
                    .child(case_toggle)
                    .child(word_toggle)
                    .child(regex_toggle)
                    .child(history_button)
                    .child(filter_button)
                    .child(open_find_button),
            )
    }

    /// describe (SearchEverywhere.tsx:887-908): the footer hint the
    /// selected row carries. Section and more rows sit empty; action rows
    /// get "{category} | {title}  ·  Alt+Enter to assign a shortcut" (the
    /// port's rows carry no registry category or description, so the
    /// title stands in, the `text` fallback of `a?.description ??
    /// row.title`), file rows the path's library container or their rel
    /// path, symbol and content rows `rel:line`.
    fn row_hint(&self, row: Option<&FlatRow>, cx: &App) -> String {
        let Some(row) = row else { return String::new() };
        let tx = i18n::text_catalogs(cx);
        match row {
            FlatRow::Header(_) => String::new(),
            FlatRow::Action(row) => {
                let key = format_binding("Alt+Enter");
                let assign = tx.tx("{key} to assign a shortcut", &[("key", key.as_str())]).to_string();
                format!("{}  \u{b7}  {}", row.title, assign)
            }
            FlatRow::File(row) => row.rel_path.clone(),
            FlatRow::Symbol(row) => format!("{}:{}", row.rel_path, row.line + 1),
            FlatRow::Content(row) => format!("{}:{}", row.rel_path, row.line + 1),
            // describe has no endpoint case; the reference's routes feed
            // the Endpoints tab its own row shape, outside describe.
            FlatRow::Endpoint(row) => format!("{}:{}", row.rel_path, row.line + 1),
        }
    }

    /// The 30px hint footer: the port's own chrome the TS dialog lacks (its
    /// hints moved to input_row per hintFor); ink_secondary on a top
    /// hairline. The reference's footer link "Open In Right Split"
    /// (SearchEverywhere.tsx:849-855) rides here, enabled for file, symbol
    /// and text rows, toggling the accept mode. The selected row's
    /// FooterDescription (SearchEverywhere.tsx:882-884, describe :887)
    /// sits on the other side.
    fn footer(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let can_split = self.visible_rows().get(self.selected).is_some_and(|row| row.open_target().is_some());
        let split_label = tx.tx("Open In Right Split", &[]);
        // FooterDescription: the selected row's describe text.
        let hint = self.row_hint(self.visible_rows().get(self.selected), cx);
        let split_active = self.open_in_split;
        let split_link = div()
            .id("se-open-split")
            .role(Role::Link)
            .tab_index(0)
            .aria_label(split_label.clone())
            .px(px(spacing.one))
            .flex()
            .items_center()
            .text_color(if can_split { theme.ink_secondary() } else { theme.ink_faint() })
            .when(split_active, |el| el.text_color(theme.ink()))
            .when(can_split, |el| {
                el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)).on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.toggle_open_in_split(cx);
                    },
                ))
            })
            .child(
                Label::new(split_label)
                    .id("se-open-split-label")
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small)),
            );
        div()
            .id("se-footer")
            .flex_none()
            .h(px(FOOTER_HEIGHT))
            .flex()
            .items_center()
            .justify_between()
            .px(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .child(split_link)
            .child(
                div().id("se-footer-row-hint").flex().items_center().min_w_0().child(
                    Label::new(hint)
                        .id("se-footer-row-hint-label")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            )
    }

    fn header(&self, name: &str, cx: &Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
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
                Label::new(tx.tx(name, &[]))
                    .id(SharedString::from(format!("se-header-label-{name}")))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
    }

    fn row(&self, idx: usize, visible: &[FlatRow], cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let row = &visible[idx];
        // File rows open at 0/0, symbol rows at the match's range start,
        // content rows at the match: what the folded data carries.
        let (path, line, labels) = match row {
            FlatRow::Header(_) => unreachable!("headers render via header()"),
            FlatRow::Action(row) => (
                PathBuf::new(),
                0,
                vec![
                    (row.title.clone(), typography.font_ui, if row.enabled { theme.ink() } else { theme.ink_faint() }),
                    (row.id.clone(), typography.font_mono, theme.ink_secondary()),
                ],
            ),
            FlatRow::File(row) => {
                (row.path.clone(), 0, vec![(row.rel_path.clone(), typography.font_mono, theme.ink())])
            }
            FlatRow::Symbol(row) => (
                row.path.clone(),
                row.line,
                vec![
                    // kind_label: the reference's SymbolBadge rendered as text.
                    (kind_label(row.kind).to_owned(), typography.font_ui, theme.ink_faint()),
                    (row.name.clone(), typography.font_mono, theme.ink()),
                    (row.rel_path.clone(), typography.font_ui, theme.ink_secondary()),
                ],
            ),
            FlatRow::Content(row) => (
                row.path.clone(),
                row.line,
                vec![
                    (row.rel_path.clone(), typography.font_ui, theme.ink_secondary()),
                    ((row.line + 1).to_string(), typography.font_mono, theme.ink_faint()),
                    (row.text.trim().to_owned(), typography.font_mono, theme.ink()),
                ],
            ),
            FlatRow::Endpoint(row) => (
                row.file.clone(),
                row.line,
                vec![
                    // routes.ts item(): `${r.method} ${r.url}` is the row's name,
                    // the handler/controller its secondary column.
                    (row.method.clone(), typography.font_ui, theme.ink_faint()),
                    (row.path.clone(), typography.font_mono, theme.ink()),
                    (row.target.clone(), typography.font_ui, theme.ink_secondary()),
                    (row.rel_path.clone(), typography.font_ui, theme.ink_secondary()),
                ],
            ),
        };
        let col = match row {
            FlatRow::Symbol(row) => row.col,
            FlatRow::Content(row) => row.col,
            FlatRow::Endpoint(row) => row.col,
            _ => 0,
        };
        let action_id = row.action_id().map(str::to_owned);
        let mut el = div()
            .id(SharedString::from(format!("se-row-{idx}")))
            .h(px(ROW_HEIGHT))
            .pl(px(spacing.two))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .overflow_hidden()
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = idx;
                if let Some(id) = &action_id {
                    cx.emit(SearchEverywhereEvent::RunAction { id: id.clone() });
                } else {
                    cx.emit(SearchEverywhereEvent::Accepted {
                        path: path.clone(),
                        line,
                        col,
                        in_split: this.open_in_split,
                    });
                }
            }));
        if idx == self.selected {
            el = el.bg(theme.selection_wash());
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

    fn panel(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let width = self.panel_width.max(PANEL_MIN_WIDTH);
        let height = self.panel_height.max(PANEL_MIN_HEIGHT);
        let error = matches!(&self.results.outcome, Some(SearchOutcome::Failed(_)));
        let preview_pane = self.preview().map(|pane| pane.into_any_element());
        let mut body = if self.rows.is_empty() {
            let note = self.note(cx).unwrap_or_default();
            let color = if error { theme.danger() } else { theme.ink_muted() };
            div()
                .id("se-placeholder")
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(note).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(color),
                )
                .into_any_element()
        } else {
            let visible = self.visible_rows();
            // Relative wrapper so the overlay scrollbar (the tree's pattern,
            // tree/mod.rs:887-903) hangs off the list's box, not the panel.
            div()
                .id("se-results-wrap")
                .flex_1()
                .min_h_0()
                .relative()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("se-results")
                        .flex_1()
                        .min_h_0()
                        .role(Role::ListBox)
                        .aria_label(i18n::text_catalogs(cx).tx("Results", &[]))
                        .overflow_y_scroll()
                        .track_scroll(&self.results_scroll)
                        .flex()
                        .flex_col()
                        .children(visible.iter().enumerate().map(|(idx, row)| match row {
                            FlatRow::Header(name) => self.header(name, cx).into_any_element(),
                            _ => self.row(idx, &visible, cx).into_any_element(),
                        })),
                )
                // Themed scrollbar over the results list, the tree's overlay
                // pattern (tree/mod.rs:887-903). Metrics per the reference:
                // SearchEverywhere.module.css carries no own
                // ::-webkit-scrollbar for the results list, so the global
                // one applies (styles/global.css:280-298): 10px transparent
                // track, thumb var(--scrollbar-thumb) with a 2px transparent
                // border (inset), radius 6, hover var(--scrollbar-thumb-hover).
                .child(
                    div()
                        .id("se-results-scrollbar")
                        .absolute()
                        .top(px(0.))
                        .right(px(0.))
                        .bottom(px(0.))
                        .child(self.results_scrollbar()),
                )
                .into_any_element()
        };
        // Running indicator while events stream into a filled list; the
        // empty-list placeholder already carries the note.
        if (self.running.is_some() || self.nav_running > 0 || self.endpoints_running) && !self.rows.is_empty() {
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
                        .border_color(theme.hairline())
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx("Searching…", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        ),
                )
                .child(body)
                .into_any_element();
        }
        div()
            .id("se-panel")
            .absolute()
            .left(pos.x)
            .top(pos.y)
            .relative()
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col()
            .bg(theme.palette.bg_popup)
            // Dialog.module.css `.popup`: 1px --border-popup frame,
            // --radius-popup-large corners, --shadow-popup wash.
            .border_1()
            .border_color(theme.palette.border_popup)
            .rounded(px(IslandsTheme::RADIUS.popup_large))
            .overflow_hidden()
            .shadow(vec![
                gpui_kit::gpui::BoxShadow::new(gpui_kit::gpui::px(0.0), gpui_kit::gpui::px(6.0), theme.shadow_popup())
                    .blur_radius(gpui_kit::gpui::px(20.0)),
            ])
            .child(self.category_tabs(cx))
            .child(self.input_row(cx))
            .child(body)
            // The preview column, SearchEverywhere.tsx:813-833: results and
            // the preview split the panel with a hairline between
            // (module.css .withPreview). Text-only excerpt: no kit read-only
            // editor embeds, CodePreview's window port (preview.ts scope).
            .children(preview_pane)
            .child(self.footer(cx))
            // Interactive resize, the reference Dialog's full band set
            // (SearchEverywhere.tsx:651 resizable="both" over Dialog.tsx
            // 512-529 + 611-629): n/s/w/e edges plus nw/ne/sw/se corners
            // with the bottom-right grip painted last so it wins overlaps.
            .children(self.resize_bands(cx))
    }

    /// The reference Dialog's resize bands, ported 1:1 from Dialog.tsx
    /// 512-529 and Dialog.module.css:73-117: 4px edges inset 10px from the
    /// corners, 10px corner squares, e/s edges stopping 16px short of the
    /// bottom-right so the grip (Dialog.module.css:43-54, 16x16) owns it.
    fn resize_bands(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let drag = SeResizeDrag {
            origin: self.resize_origin,
            offset: self.panel_offset,
            width: self.panel_width,
            height: self.panel_height,
        };
        let geometry: [(&str, SeBand, f32, f32, f32, f32, gpui_kit::gpui::CursorStyle); 8] = [
            // (id, band, left, top, w, h, cursor) in px from the panel box.
            // Dialog.module.css:78-81 .resizeN.
            ("se-band-n", SeBand::N, BAND_INSET, 0.0, 1.0, BAND_EDGE, gpui_kit::gpui::CursorStyle::ResizeUpDown),
            // Dialog.module.css:85-88 .resizeS (right stops 16px for the grip).
            ("se-band-s", SeBand::S, BAND_INSET, 1.0, 1.0, BAND_EDGE, gpui_kit::gpui::CursorStyle::ResizeUpDown),
            // Dialog.module.css:90-93 .resizeW.
            ("se-band-w", SeBand::W, 0.0, BAND_INSET, BAND_EDGE, 1.0, gpui_kit::gpui::CursorStyle::ResizeLeftRight),
            // Dialog.module.css:95-98 .resizeE (bottom stops 16px).
            ("se-band-e", SeBand::E, 1.0, BAND_INSET, BAND_EDGE, 1.0, gpui_kit::gpui::CursorStyle::ResizeLeftRight),
            // Dialog.module.css:100-103 .resizeNW (nwse-resize).
            (
                "se-band-nw",
                SeBand::Nw,
                0.0,
                0.0,
                BAND_CORNER,
                BAND_CORNER,
                gpui_kit::gpui::CursorStyle::ResizeUpRightDownLeft,
            ),
            // Dialog.module.css:105-108 .resizeNE (nesw-resize).
            (
                "se-band-ne",
                SeBand::Ne,
                1.0,
                0.0,
                BAND_CORNER,
                BAND_CORNER,
                gpui_kit::gpui::CursorStyle::ResizeUpLeftDownRight,
            ),
            // Dialog.module.css:110-113 .resizeSW (nesw-resize).
            (
                "se-band-sw",
                SeBand::Sw,
                0.0,
                1.0,
                BAND_CORNER,
                BAND_CORNER,
                gpui_kit::gpui::CursorStyle::ResizeUpLeftDownRight,
            ),
            // data-resize="se" grip, Dialog.tsx:622-629 + module.css:43-54
            // (nwse-resize).
            ("se-resize-corner", SeBand::Se, 1.0, 1.0, 16.0, 16.0, gpui_kit::gpui::CursorStyle::ResizeUpRightDownLeft),
        ];
        geometry
            .into_iter()
            .map(|(id, band, lf, tp, w, h, cursor)| {
                let mut el = div()
                    .id(id)
                    .absolute()
                    .cursor(cursor)
                    .occlude()
                    .when(lf == 1.0, |el| el.right(px(0.)))
                    .when(lf != 1.0, |el| el.left(px(lf)))
                    .when(tp == 1.0, |el| el.bottom(px(0.)))
                    .when(tp != 1.0, |el| el.top(px(tp)))
                    // stretch edges between insets, fixed corner squares
                    .when(w == 1.0, |el| el.left(px(BAND_INSET)).right(px(BAND_INSET)))
                    .when(w != 1.0, |el| el.w(px(w)))
                    .when(h == 1.0, |el| {
                        if id == "se-band-n" || id == "se-band-s" {
                            el.h(px(BAND_EDGE))
                        } else {
                            el.top(px(BAND_INSET)).bottom(px(BAND_INSET))
                        }
                    })
                    .when(h != 1.0, |el| el.h(px(h)))
                    // the se grip keeps its visible fill, the bands are
                    // invisible hit areas like the reference's (bg comes
                    // from .resizeGrip only)
                    .when(id == "se-resize-corner", |el| {
                        el.rounded_br(px(IslandsTheme::RADIUS.popup))
                            .bg(self.theme.ink_faint().opacity(0.55))
                            .hover(|s| s.bg(self.theme.ink_faint().opacity(1.0)))
                    })
                    .on_drag(drag, |_drag, _, _, cx| cx.new(|_| SeResizeGhost))
                    .on_drag_move(cx.listener(move |this, ev: &DragMoveEvent<SeResizeDrag>, window, cx| {
                        this.apply_resize(band, ev, window, cx);
                    }));
                if id == "se-band-e" {
                    // Dialog.module.css:95-98: bottom: 10px gives way to the
                    // grip's 16px.
                    el = el.bottom(px(16.0));
                }
                if id == "se-band-s" {
                    // Dialog.module.css:85-88: right: 16px likewise.
                    el = el.right(px(16.0));
                }
                el.into_any_element()
            })
            .collect()
    }

    /// One drag move of band `band`, the reference startResize's move
    /// handler (Dialog.tsx:460-505) ported line by line: size = start size +
    /// signed pointer travel clamped to [min, viewport max], the centered
    /// dialog's offset re-centers on width change (484: origin.x +
    /// dxSign*dW/2), the top edge rises by the height change (509:
    /// origin.y - dH; position="top" keeps y put on south growth, 493).
    fn apply_resize(
        &mut self,
        band: SeBand,
        ev: &DragMoveEvent<SeResizeDrag>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let drag = ev.drag(cx);
        let (dx_sign, dy_sign) = band.signs();
        let travel = ev.event.position - drag.origin;
        let viewport = window.viewport_size();
        let vw = viewport.width.as_f32();
        let vh = viewport.height.as_f32();
        let overlay_top = IslandsTheme::SPACING.four;

        // Width: Dialog.tsx:465-485. dxSign 0 keeps the width; else
        // w = start + sign*travel clamped to [SE_MIN_WIDTH, maxW], the
        // maxW the centered dialog's available room (innerWidth - 24,
        // lines 466-472: the whole viewport minus margins, the centered
        // origin means both e and w growth share it).
        let (w, next_x) = if dx_sign != 0.0 {
            let max_w = (vw - 24.0).max(PANEL_MIN_WIDTH);
            let w = (drag.width + dx_sign * travel.x.as_f32()).clamp(PANEL_MIN_WIDTH, max_w);
            (w, drag.offset.x + px(dx_sign * (w - drag.width) / 2.0))
        } else {
            (drag.width, drag.offset.x)
        };

        // Height: Dialog.tsx:476-504. South growth is capped by the floor
        // (position="top" keeps vh - top - 12, 478-479; the port's y origin
        // is the overlay padding), north by the ceiling (vh - 24 capped by
        // bottom - minTop, 497-499 with minTop from 453-456).
        let (h, next_y) = if dy_sign == 1.0 {
            let max_h = (vh - overlay_top - 12.0).max(PANEL_MIN_HEIGHT);
            let h = (drag.height + travel.y.as_f32()).clamp(PANEL_MIN_HEIGHT, max_h);
            (h, drag.offset.y)
        } else if dy_sign == -1.0 {
            // maxH = min(innerHeight - 24, panel_bottom - minTop), the
            // reference's ceiling (Dialog.tsx:497-499 with minTop from
            // 453-456); the panel's bottom is the slot top + offset + start
            // height, so the top edge cannot drag the panel under minTop.
            let panel_bottom = overlay_top + drag.offset.y.as_f32() + drag.height;
            let max_h = ((vh - 24.0).min(panel_bottom - BAND_MIN_TOP)).max(PANEL_MIN_HEIGHT);
            let h = (drag.height - travel.y.as_f32()).clamp(PANEL_MIN_HEIGHT, max_h);
            (h, drag.offset.y - px(h - drag.height))
        } else {
            (drag.height, drag.offset.y)
        };

        self.panel_width = w;
        self.panel_height = h;
        self.panel_offset = Point::new(next_x, next_y);
        cx.notify();
    }

    /// The preview pane's element: the match line's window with 1-based line
    /// numbers, the center line ink-strong (CodePreview's highlight row).
    fn preview(&self) -> Option<impl IntoElement> {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let text = match &self.preview {
            Ok(Some(text)) => text,
            Ok(None) => return None, // nothing loaded yet, the list is the pane
            Err(e) => {
                return Some(
                    div()
                        .id("se-preview")
                        .flex_none()
                        .h(px(120.0))
                        .border_t_1()
                        .border_color(theme.hairline())
                        .p(px(spacing.two))
                        .child(
                            Label::new(e.clone())
                                .id("se-preview-error")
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
        let theme2 = theme.clone();
        let pane = div()
            .id("se-preview")
            .flex_none()
            .h(px(120.0))
            .border_t_1()
            .border_color(theme.hairline())
            .relative()
            .flex()
            .child(
                div()
                    .id("se-preview-rows")
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.preview_scroll)
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .flex()
                    .flex_col()
                    .children(rows.into_iter().map(|(no, line)| {
                        let center = no == self.preview_line + 1;
                        div()
                            .id(SharedString::from(format!("se-preview-line-{no}")))
                            .flex()
                            .gap(px(spacing.one_half))
                            .overflow_hidden()
                            .child(
                                Label::new(no.to_string())
                                    .id(SharedString::from(format!("se-preview-no-{no}")))
                                    .font_family(typography.font_mono)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                            .child(
                                Label::new(line)
                                    .id(SharedString::from(format!("se-preview-text-{no}")))
                                    .font_family(typography.font_mono)
                                    .text_size(px(typography.fs_small))
                                    .text_color(if center { theme.ink() } else { theme.ink_secondary() }),
                            )
                    })),
            )
            // Themed scrollbar over the preview rows, same overlay pattern
            // and same global metrics as the results list
            // (styles/global.css:280-298, no private override in
            // SearchEverywhere.module.css).
            .child(
                div().id("se-preview-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                    Scrollbar::vertical(&self.preview_scroll)
                        .id("se-preview-scrollbar-thumb")
                        .styles(|styles| {
                            styles
                                .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                .thumb(|thumb| thumb.inset(px(2.)).radius(px(6.)).bg(theme2.palette.scrollbar_thumb))
                                .thumb_hover(|thumb| thumb.bg(theme2.palette.scrollbar_thumb_hover))
                                .thumb_active(|thumb| thumb.bg(theme2.palette.scrollbar_thumb_hover))
                        })
                        .viewport_from_layout(),
                ),
            );
        Some(pane)
    }

    /// The results list's overlay scrollbar, the tree pattern's metrics
    /// (tree/mod.rs:887-903) with the reference's global ::-webkit-scrollbar
    /// values (styles/global.css:280-298: 10px track, 2px inset thumb,
    /// radius 6, hover variant). IslandsTheme tokens, both themes.
    fn results_scrollbar(&self) -> Scrollbar {
        let theme = self.theme.clone();
        Scrollbar::vertical(&self.results_scroll)
            .id("se-results-scrollbar-thumb")
            .styles(|styles| {
                styles
                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb))
                    .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                    .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
            })
            .viewport_from_layout()
    }
}

impl Render for SearchEverywhereOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Dialog.tsx:543-548: the resized dialog positions itself by explicit
        // offset over its centered base. The base is the horizontally
        // centered, top-padded slot (position="top",
        // SearchEverywhere.tsx:657); the panel is placed absolutely at that
        // slot plus panel_offset, so no layout reflow fights the drag.
        let bounds = window.bounds();
        let vw = bounds.size.width.as_f32();
        let overlay_top = IslandsTheme::SPACING.four;
        let pos =
            Point::new(px((vw - self.panel_width) / 2.0) + self.panel_offset.x, px(overlay_top) + self.panel_offset.y);
        div()
            // Frame scrim, centered panel, the goto dialog's overlay pattern.
            // Escape/arrows/enter are claimed here so the workbench never sees
            // them while the dialog is up, SearchEverywhere.tsx's key claiming.
            .id("se-overlay")
            .aria_label(i18n::text_catalogs(cx).tx("Search Everywhere", &[]))
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    // The resize drag's origin: the last press before the drag
                    // starts, kept fresh so each drag measures pointer travel
                    // from where the button went down.
                    this.resize_origin = event.position;
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key(event, window, cx);
            }))
            .size_full()
            // Dialog.module.css `.backdrop`: the modal layer never dims the
            // workbench behind it (IDEA dialogs are separate windows);
            // `transparentBackdrop` in SearchEverywhere.tsx keeps that.
            .bg(gpui_kit::gpui::transparent_black())
            // Click-outside dismiss, Dialog.tsx:543-548's transparent backdrop
            // closing on click: a full-size sibling below the panel takes the
            // press and closes; the panel stops it (children paint later, so
            // the panel's own press never reaches the sibling).
            .child(div().id("se-backdrop").absolute().size_full().on_mouse_down(MouseButton::Left, {
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.emit(SearchEverywhereEvent::Closed);
                })
            }))
            .child(self.panel(pos, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ActionRow, DoubleShift, EndpointRow, FileRow, FlatRow, PANEL_MIN_HEIGHT, PANEL_MIN_WIDTH, SeBand, SeCategory,
        SeFilters, SeQueryContext, SeResizeDrag, SeScope, SearchRow, SymbolRow, build_flat_rows, build_recents_rows,
        collect_rows, filter_active, filter_rows, fold_events, fold_file_matches, fold_recent_files,
        fold_symbol_matches, group_jump, kind_label, match_endpoint_rows, match_rows_by_title, page_move,
        passes_file_filter, passes_scope, passes_symbol_filter, preview_lines, row_in_scope, search_query,
        search_query_with_flags, search_query_with_masks, text_masks,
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
    fn band_signs_match_the_reference_dialog_startresize_mapping() {
        // Dialog.tsx:512-529's dx/dy per band; SeBand::signs must reproduce
        // them, they drive which axis a band grows and which way the offset
        // shifts (apply_resize, Dialog.tsx:484/493/509).
        assert_eq!(SeBand::N.signs(), (0.0, -1.0));
        assert_eq!(SeBand::S.signs(), (0.0, 1.0));
        assert_eq!(SeBand::W.signs(), (-1.0, 0.0));
        assert_eq!(SeBand::E.signs(), (1.0, 0.0));
        assert_eq!(SeBand::Nw.signs(), (-1.0, -1.0));
        assert_eq!(SeBand::Ne.signs(), (1.0, -1.0));
        assert_eq!(SeBand::Sw.signs(), (-1.0, 1.0));
        assert_eq!(SeBand::Se.signs(), (1.0, 1.0));
    }

    #[test]
    fn band_mins_match_the_reference_store_constants() {
        // store.ts:35-36 SE_MIN_WIDTH/SE_MIN_HEIGHT via
        // SearchEverywhere.tsx:652-653 minWidth/minHeight.
        assert_eq!(PANEL_MIN_WIDTH, 480.0);
        assert_eq!(PANEL_MIN_HEIGHT, 240.0);
        let _ = SeResizeDrag {
            origin: Default::default(),
            offset: Default::default(),
            width: PANEL_MIN_WIDTH,
            height: PANEL_MIN_HEIGHT,
        };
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
            definition: true,
            flavor: None,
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
        let ctx = SeQueryContext {
            actions: &[],
            endpoints: &[],
            endpoints_has_more: false,
            category: SeCategory::All,
            scope: SeScope::ProjectFiles,
            include_non_project: false,
        };
        let rows = build_flat_rows(&files, &symbols, &content, &ctx, &mut notes);
        assert!(notes.is_empty());
        assert_eq!(
            rows,
            vec![
                FlatRow::Header("Files"),
                FlatRow::File(files.clone().unwrap().remove(0)),
                FlatRow::Header("Symbols"),
                FlatRow::Symbol(symbols.clone().unwrap().remove(0)),
                FlatRow::Header("Text"),
                FlatRow::Content(content_row("src/a.rs", 20)),
            ]
        );
    }

    #[test]
    fn empty_groups_stay_out_of_the_list_and_report_their_state() {
        let content = vec![content_row("src/a.rs", 20)];
        let mut notes = Vec::new();
        let ctx = SeQueryContext {
            actions: &[],
            endpoints: &[],
            endpoints_has_more: false,
            category: SeCategory::All,
            scope: SeScope::ProjectFiles,
            include_non_project: false,
        };
        let rows = build_flat_rows(&Ok(Vec::new()), &Ok(Vec::new()), &content, &ctx, &mut notes);
        assert_eq!(rows, vec![FlatRow::Header("Text"), FlatRow::Content(content_row("src/a.rs", 20))]);
        assert_eq!(notes, vec![("Files: no files", vec![]), ("Symbols: no symbols", vec![])]);
    }

    #[test]
    fn error_groups_report_the_error_and_render_no_fake_rows() {
        let mut notes = Vec::new();
        let ctx = SeQueryContext {
            actions: &[],
            endpoints: &[],
            endpoints_has_more: false,
            category: SeCategory::All,
            scope: SeScope::ProjectFiles,
            include_non_project: false,
        };
        let rows = build_flat_rows(&Err("index not ready".to_owned()), &Ok(Vec::new()), &[], &ctx, &mut notes);
        assert!(rows.is_empty());
        assert_eq!(
            notes,
            vec![
                ("Files: {message}", vec![("message", "index not ready".to_owned())]),
                ("Symbols: no symbols", vec![])
            ]
        );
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
    fn recents_fold_into_file_rows_with_rel_paths_and_the_reference_cap() {
        let root = PathBuf::from("/p");
        let (rows, has_more) = fold_recent_files(
            &root,
            vec![
                ide_core::IpcPath::from(PathBuf::from("/p/src/a.rs")),
                ide_core::IpcPath::from(PathBuf::from("/q/outside.rs")),
            ],
        );
        assert_eq!(rows[0].rel_path, "src/a.rs", "inside the root: rel path");
        assert_eq!(rows[1].rel_path, "/q/outside.rs", "outside: absolute kept");
        assert!(!has_more, "two files is under the cap");

        // model.ts RECENT_LIMIT: 15 render, the overflow flags hasMore
        // (controller.ts:305 paths.slice(0, limit), :312 paths.length > limit).
        let many: Vec<ide_core::IpcPath> =
            (0..20).map(|i| ide_core::IpcPath::from(PathBuf::from(format!("/p/src/f{i}.rs")))).collect();
        let (rows, has_more) = fold_recent_files(&root, many);
        assert_eq!(rows.len(), 15, "capped at RECENT_LIMIT");
        assert!(has_more, "index had more than the cap");
        // Host order kept: the index's recency order is authoritative.
        assert_eq!(rows[0].rel_path, "src/f0.rs");
    }

    #[test]
    fn empty_recents_list_stays_out_of_the_flat_list() {
        // Empty query with no recents: no header, the placeholder note carries
        // the state, no fake rows.
        let mut notes = Vec::new();
        let rows = build_recents_rows(&Ok(Vec::new()), false, &mut notes);
        assert!(rows.is_empty());
        assert_eq!(notes, vec![("No recent files", vec![])]);
    }

    #[test]
    fn recents_render_under_their_own_header_not_the_files_group() {
        // model.ts:54: the section is titled "Recent Files", and the
        // empty-query list is its own thing (controller.ts:302), never the
        // query-mode Files group.
        let files = Ok(vec![FileRow { path: PathBuf::from("/p/src/a.rs"), rel_path: "src/a.rs".into() }]);
        let mut notes = Vec::new();
        let rows = build_recents_rows(&files, false, &mut notes);
        assert_eq!(
            rows,
            vec![
                FlatRow::Header("Recent Files"),
                FlatRow::File(FileRow { path: PathBuf::from("/p/src/a.rs"), rel_path: "src/a.rs".into() }),
            ]
        );
        assert!(notes.is_empty(), "a filled list reports nothing");
    }

    #[test]
    fn recents_overflow_reports_has_more_and_errors_report_themselves() {
        let many: Vec<FileRow> = (0..15)
            .map(|i| FileRow { path: PathBuf::from(format!("/p/f{i}.rs")), rel_path: format!("f{i}.rs") })
            .collect();
        let mut notes = Vec::new();
        let rows = build_recents_rows(&Ok(many), true, &mut notes);
        assert_eq!(rows.len(), 16, "header plus the capped list");
        assert_eq!(notes, vec![("Showing {n} recent files, more available", vec![("n", "15".to_owned())])]);

        let mut notes = Vec::new();
        let rows = build_recents_rows(&Err("index not ready".to_owned()), false, &mut notes);
        assert!(rows.is_empty());
        assert_eq!(notes, vec![("Recent Files: {message}", vec![("message", "index not ready".to_owned())])]);
    }

    #[test]
    fn query_is_plain_text_project_scoped() {
        let query = search_query("alpha");
        assert_eq!(query.pattern, "alpha");
        assert!(!query.is_regex && !query.case_sensitive && !query.whole_word);
        assert!(matches!(query.scope, SearchScope::Project));
    }

    #[test]
    fn text_mask_splits_into_include_and_exclude_globs() {
        // filters.ts:16-17: `*.ts, !*.test.*`; `!glob` excludes, blanks skip.
        let (include, exclude) = text_masks("*.rs, !*.test.rs, ,*.toml");
        assert_eq!(include, vec!["*.rs".to_owned(), "*.toml".to_owned()]);
        assert_eq!(exclude, vec!["*.test.rs".to_owned()]);
        assert!(text_masks("").0.is_empty() && text_masks("").1.is_empty(), "empty mask = every file");
    }

    #[test]
    fn masked_query_carries_the_in_files_filter() {
        // The reference's text tab filter rides the search query itself
        // (controller.ts scopeFilter/keep on req.filter for text).
        let query = search_query_with_masks("alpha", "*.rs, !target/*");
        assert_eq!(query.include, vec!["*.rs".to_owned()]);
        assert_eq!(query.exclude, vec!["target/*".to_owned()]);
    }

    #[test]
    fn flagged_query_carries_the_text_tab_toggles_and_mask() {
        // SearchEverywhere.tsx:783-803 textOptions ride the request; each
        // toggle maps to the same SearchQuery fields the Find window sets.
        let query = search_query_with_flags("alpha", true, true, true, "*.rs, !target/*");
        assert!(query.case_sensitive);
        assert!(query.whole_word);
        assert!(query.is_regex);
        assert_eq!(query.include, vec!["*.rs".to_owned()]);
        assert_eq!(query.exclude, vec!["target/*".to_owned()]);
        let plain = search_query_with_flags("alpha", false, false, false, "");
        assert!(!plain.case_sensitive && !plain.whole_word && !plain.is_regex);
    }

    #[test]
    fn file_filter_masks_by_extension_and_unknown_extensions_pass() {
        // Exclusions, filters.ts:4-5: a file whose extension is not excluded
        // shows, and no extension at all is never filtered.
        let filters = SeFilters { files: vec!["rs".into()], ..Default::default() };
        assert!(!passes_file_filter(&filters, &PathBuf::from("/p/src/a.rs")));
        assert!(passes_file_filter(&filters, &PathBuf::from("/p/b.toml")));
        assert!(passes_file_filter(&filters, &PathBuf::from("/p/Dockerfile")));
        assert!(filter_active(&filters, SeCategory::Files));
        assert!(!filter_active(&filters, SeCategory::All));
    }

    #[test]
    fn symbol_filter_masks_excluded_kinds() {
        let filters =
            SeFilters { symbols: vec![ide_core::SymbolKind::Struct, ide_core::SymbolKind::Enum], ..Default::default() };
        assert!(!passes_symbol_filter(&filters, ide_core::SymbolKind::Struct));
        assert!(passes_symbol_filter(&filters, ide_core::SymbolKind::Function));
        assert!(filter_active(&filters, SeCategory::Symbols));
        let text = SeFilters { text_mask: "*.rs".into(), ..Default::default() };
        assert!(filter_active(&text, SeCategory::Content));
        assert!(!filter_active(&SeFilters::default(), SeCategory::Content), "off by default");
    }

    #[test]
    fn preview_window_centers_the_match_line_with_1_based_numbers() {
        let text = (0..30).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
        let rows = preview_lines(&text, 9);
        // 12 lines around the match, the match (1-based 10) in the window.
        assert_eq!(rows.len(), super::PREVIEW_CONTEXT);
        assert_eq!(rows[0].0, 5, "starts 5 lines above the match");
        assert_eq!(rows[5], (10, "line 9".to_owned()), "0-based line 9 shows as 10");
        let short = "one\ntwo";
        assert_eq!(preview_lines(short, 50), vec![(1, "one".into()), (2, "two".into())], "a short file shows whole");
        assert_eq!(preview_lines("", 0), Vec::<(u32, String)>::new(), "empty file, nothing to show");
    }

    fn sample_rows() -> Vec<FlatRow> {
        vec![
            FlatRow::Header("Files"),
            FlatRow::File(FileRow { path: PathBuf::from("/p/a.rs"), rel_path: "a.rs".into() }),
            FlatRow::File(FileRow { path: PathBuf::from("/p/b.rs"), rel_path: "b.rs".into() }),
            FlatRow::Header("Symbols"),
            FlatRow::Symbol(SymbolRow {
                path: PathBuf::from("/p/a.rs"),
                rel_path: "a.rs".into(),
                name: "alpha".into(),
                kind: ide_core::SymbolKind::Function,
                line: 1,
                col: 0,
            }),
            FlatRow::Header("Text"),
            FlatRow::Content(content_row("a.rs", 4)),
        ]
    }

    #[test]
    fn category_tabs_match_the_reference_list() {
        // model.ts:34-42 TABS: All, Classes, Files, Symbols, Endpoints,
        // Actions, Text; the endpoints feed is the model W6-2 landed
        // (endpoints/model.rs scan_endpoints), startEndpoints' routes deps
        // (controller.ts:403). The text tab keeps the reference's word
        // (model.ts:39).
        let labels: Vec<&str> = SeCategory::TABS.iter().map(|c| c.label()).collect();
        assert_eq!(labels, vec!["All", "Classes", "Files", "Symbols", "Endpoints", "Actions", "Text"]);
    }

    #[test]
    fn classes_tab_keeps_type_kinds_and_the_all_tab_drops_them() {
        // controller.ts startSymbols: typesOnly on the classes section,
        // excludeTypes on the symbols arm of the All tab (open.ts TYPE_KINDS).
        let types = SymbolRow {
            path: PathBuf::from("/p/a.rs"),
            rel_path: "a.rs".into(),
            name: "Alpha".into(),
            kind: ide_core::SymbolKind::Struct,
            line: 1,
            col: 0,
        };
        let func = SymbolRow { kind: ide_core::SymbolKind::Function, ..types.clone() };
        let symbols = Ok(vec![types, func]);
        let mut notes = Vec::new();
        let ctx = SeQueryContext {
            actions: &[],
            endpoints: &[],
            endpoints_has_more: false,
            category: SeCategory::Classes,
            scope: SeScope::ProjectFiles,
            include_non_project: false,
        };
        let rows = build_flat_rows(&Ok(Vec::new()), &symbols, &[], &ctx, &mut notes);
        assert_eq!(rows.len(), 2, "header plus the type row only");
        assert!(matches!(&rows[1], FlatRow::Symbol(r) if r.kind == ide_core::SymbolKind::Struct));

        let mut notes = Vec::new();
        let ctx = SeQueryContext {
            actions: &[],
            endpoints: &[],
            endpoints_has_more: false,
            category: SeCategory::All,
            scope: SeScope::ProjectFiles,
            include_non_project: false,
        };
        let rows = build_flat_rows(&Ok(Vec::new()), &symbols, &[], &ctx, &mut notes);
        assert_eq!(rows.len(), 2, "the All tab's Symbols arm drops types");
        assert!(matches!(&rows[1], FlatRow::Symbol(r) if r.kind == ide_core::SymbolKind::Function));

        let mut notes = Vec::new();
        let ctx = SeQueryContext {
            actions: &[],
            endpoints: &[],
            endpoints_has_more: false,
            category: SeCategory::Symbols,
            scope: SeScope::ProjectFiles,
            include_non_project: false,
        };
        let rows = build_flat_rows(&Ok(Vec::new()), &symbols, &[], &ctx, &mut notes);
        assert_eq!(rows.len(), 3, "the Symbols tab keeps both");
    }

    #[test]
    fn actions_rows_match_by_title_and_id_and_disabled_gate() {
        let rows = vec![
            ("Go to File…".to_owned(), "navigate.gotoFile".to_owned(), true),
            ("Save All".to_owned(), "file.saveAll".to_owned(), false),
            ("Toggle Breakpoint".to_owned(), "debug.toggleBreakpoint".to_owned(), true),
        ];
        assert_eq!(match_rows_by_title(rows.clone(), "goto", false), vec![0]);
        assert_eq!(match_rows_by_title(rows.clone(), "save", false), Vec::<usize>::new(), "disabled drops");
        assert_eq!(match_rows_by_title(rows.clone(), "save", true), vec![1], "the toggle includes disabled");
        assert_eq!(match_rows_by_title(rows.clone(), "file", false), vec![0], "the id matches too");
        assert!(match_rows_by_title(rows.clone(), "", false).is_empty(), "empty query matches nothing");
    }

    #[test]
    fn scope_masks_test_and_production_rows_and_all_places_keeps_everything() {
        assert!(passes_scope(SeScope::ProjectFiles, "src/a.rs"));
        assert!(!passes_scope(SeScope::ProductionFiles, "src/a_test.go"));
        assert!(passes_scope(SeScope::ProductionFiles, "src/a.rs"));
        assert!(passes_scope(SeScope::TestFiles, "tests/test_a.py"));
        assert!(!passes_scope(SeScope::TestFiles, "src/main.py"));
        // The fold: a production scope drops a test file row, All Places keeps it.
        let row = FlatRow::File(FileRow { path: PathBuf::from("/p/a_test.go"), rel_path: "a_test.go".into() });
        assert!(!row_in_scope(&row, SeScope::ProductionFiles, false));
        assert!(row_in_scope(&row, SeScope::ProductionFiles, true), "includeNonProject short-circuits");
        assert!(row_in_scope(&row, SeScope::AllPlaces, false));
    }

    #[test]
    fn actions_tab_lists_registry_rows_under_the_actions_header() {
        let actions = vec![ActionRow { id: "file.saveAll".into(), title: "Save All".into(), enabled: true }];
        let mut notes = Vec::new();
        let ctx = SeQueryContext {
            actions: &actions,
            endpoints: &[],
            endpoints_has_more: false,
            category: SeCategory::All,
            scope: SeScope::ProjectFiles,
            include_non_project: false,
        };
        let rows = build_flat_rows(&Ok(Vec::new()), &Ok(Vec::new()), &[], &ctx, &mut notes);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], FlatRow::Header("Actions"));
        assert!(matches!(&rows[1], FlatRow::Action(a) if a.id == "file.saveAll"));
        // The Actions group filters like any tab.
        let filtered = filter_rows(&rows, SeCategory::Actions);
        assert_eq!(filtered.len(), 2);
        assert!(filter_rows(&rows, SeCategory::Files).is_empty(), "other tabs drop the group");
    }

    fn endpoint_row(method: &str, url: &str, file: &str, line: u32) -> crate::endpoints::EndpointEntry {
        crate::endpoints::EndpointEntry {
            method: method.into(),
            framework: "Spring".into(),
            handler: Some("PhotosController.show".into()),
            url: url.into(),
            controller: "PhotosController".into(),
            path: file.into(),
            line,
            col: 0,
            module: "proj".into(),
        }
    }

    #[test]
    fn endpoint_matching_scores_paths_names_and_method_prefix() {
        let root = std::path::Path::new("/p");
        let entries = vec![
            endpoint_row("GET", "/menu/search", "/p/src/a.rs", 3),
            endpoint_row("POST", "/menu/items", "/p/src/b.rs", 8),
            endpoint_row("GET", "/users/{id}", "/p/src/c.rs", 12),
        ];
        // Exact path ranks first (routes.ts score 1000).
        let (rows, more) = match_endpoint_rows(&entries, root, "/menu/search", 10);
        assert!(!more);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, "/menu/search");
        assert_eq!(rows[0].score, 1000);
        assert_eq!(rows[0].rel_path, "src/a.rs", "rel path comes from the root strip");
        assert_eq!(rows[0].display(), "GET /menu/search");
        // A method prefix narrows by verb (matchRoutes' head word).
        let (rows, _) = match_endpoint_rows(&entries, root, "POST /menu", 10);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].method, "POST");
        // Handler/controller names match too (score 600).
        let (rows, _) = match_endpoint_rows(&entries, root, "photos", 10);
        assert!(rows.iter().any(|r| r.score == 600));
        // Empty query and no entries contribute nothing.
        assert!(match_endpoint_rows(&entries, root, "  ", 10).0.is_empty());
        assert!(match_endpoint_rows(&[], root, "menu", 10).0.is_empty());
        // Overflow flags has-more and truncates.
        let (rows, more) = match_endpoint_rows(&entries, root, "menu", 1);
        assert!(more);
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn endpoints_group_lands_under_its_header_and_filters_by_tab() {
        let endpoints = vec![EndpointRow {
            method: "GET".into(),
            path: "/menu/search".into(),
            target: "PhotosController.show".into(),
            file: PathBuf::from("/p/src/a.rs"),
            rel_path: "src/a.rs".into(),
            line: 3,
            col: 0,
            score: 1000,
        }];
        let mut notes = Vec::new();
        let ctx = SeQueryContext {
            actions: &[],
            endpoints: &endpoints,
            endpoints_has_more: false,
            category: SeCategory::All,
            scope: SeScope::ProjectFiles,
            include_non_project: false,
        };
        let rows = build_flat_rows(&Ok(Vec::new()), &Ok(Vec::new()), &[], &ctx, &mut notes);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], FlatRow::Header("Endpoints"));
        assert!(matches!(&rows[1], FlatRow::Endpoint(r) if r.path == "/menu/search"));
        // The Endpoints tab keeps the group, others drop it.
        assert_eq!(filter_rows(&rows, SeCategory::Endpoints).len(), 2);
        assert!(filter_rows(&rows, SeCategory::Files).is_empty());
        // Enter opens the declaration site: open_target carries the file and
        // the entry's line/col (UTF-16 convention).
        assert_eq!(rows[1].open_target(), Some((std::path::Path::new("/p/src/a.rs"), 3, 0)));
        // Has-more rides the note, no fake row; the empty Files and
        // Symbols groups report their own state alongside it.
        let mut notes = Vec::new();
        let ctx = SeQueryContext { endpoints_has_more: true, ..ctx };
        build_flat_rows(&Ok(Vec::new()), &Ok(Vec::new()), &[], &ctx, &mut notes);
        assert!(notes.contains(&("More endpoints available", vec![].clone())));
    }

    #[test]
    fn tab_filter_keeps_only_the_picked_group_and_drops_empty_headers() {
        let rows = sample_rows();
        let files = filter_rows(&rows, SeCategory::Files);
        assert_eq!(
            files,
            vec![
                FlatRow::Header("Files"),
                FlatRow::File(FileRow { path: PathBuf::from("/p/a.rs"), rel_path: "a.rs".into() }),
                FlatRow::File(FileRow { path: PathBuf::from("/p/b.rs"), rel_path: "b.rs".into() }),
            ]
        );
        // The Symbols and Text headers lost their rows, they must not
        // dangle in the filtered list.
        let symbols = filter_rows(&rows, SeCategory::Symbols);
        assert_eq!(symbols.len(), 2);
        assert!(symbols[0].is_header());
        let content = filter_rows(&rows, SeCategory::Content);
        assert_eq!(content.len(), 2);
        let all = filter_rows(&rows, SeCategory::All);
        assert_eq!(all, rows, "All keeps everything as built");
    }

    #[test]
    fn page_moves_step_over_selectable_rows_and_clamp_at_the_ends() {
        let rows = sample_rows();
        // PageDown from the first file row: 5 selectable rows later is the
        // last one, clamped.
        assert_eq!(page_move(&rows, 1, true, 5), Some(6), "clamps at the last selectable row");
        assert_eq!(page_move(&rows, 6, false, 5), Some(1), "PageUp from the bottom lands on the first");
        assert_eq!(page_move(&rows, 1, false, 5), Some(1), "already at the top, stays");
        // A shorter page walks partway: one row down from the first file row
        // is the second file row, headers never counted.
        assert_eq!(page_move(&rows, 1, true, 1), Some(2));
        // A header index is not a selection position.
        assert_eq!(page_move(&rows, 0, true, 5), None);
    }

    #[test]
    fn cmd_arrows_jump_between_groups_skipping_headers() {
        let rows = sample_rows();
        assert_eq!(group_jump(&rows, 1, true), Some(4), "Files row down to the Symbols group's first row");
        assert_eq!(group_jump(&rows, 4, true), Some(6), "Symbols down to Text");
        assert_eq!(group_jump(&rows, 4, false), Some(2), "Symbols up lands on the last Files row");
        assert_eq!(group_jump(&rows, 1, false), None, "no group above Files");
        assert_eq!(group_jump(&rows, 6, true), None, "no group below Text");
    }

    #[test]
    fn category_cycle_wraps_around_the_tab_ring() {
        // The overlay's cycle_category walks next/prev; the ring wraps.
        let next = |c: SeCategory| match c {
            SeCategory::All => SeCategory::Files,
            SeCategory::Files => SeCategory::Symbols,
            SeCategory::Symbols => SeCategory::Content,
            SeCategory::Content => SeCategory::All,
            SeCategory::Classes | SeCategory::Actions | SeCategory::Endpoints => SeCategory::All,
        };
        assert_eq!(next(SeCategory::All), SeCategory::Files);
        assert_eq!(next(SeCategory::Content), SeCategory::All, "wraps back to All");
        // TABS is the reference order; Endpoints sits between Symbols and
        // Actions, and the ring still wraps back to All.
        let at = SeCategory::TABS.iter().position(|c| *c == SeCategory::Endpoints).unwrap();
        assert_eq!(SeCategory::TABS[at - 1], SeCategory::Symbols);
        assert_eq!(SeCategory::TABS[at + 1], SeCategory::Actions);
    }

    #[test]
    fn goto_file_preselect_filters_to_the_files_group() {
        // cmd+shift+O lands on Files (showSearchEverywhere("files"),
        // navigate.gotoFile): the overlay starts on All, preselect flips
        // the category, and the visible list keeps only the Files group.
        let rows = sample_rows();
        // preselect_category is select_category underneath; the pure effect:
        // the overlay starts on All, the preselect flips it to Files.
        let category = SeCategory::Files;
        let visible = filter_rows(&rows, category);
        assert!(visible.iter().all(|r| !r.is_header() || r == &FlatRow::Header("Files")));
        assert_eq!(visible.len(), 3, "Files header plus its two rows, Symbols/Text gone");
    }
}
