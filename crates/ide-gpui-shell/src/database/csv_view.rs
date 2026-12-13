//! The CSV file editor surface, the port of `src/features/database`
//! CsvEditor.tsx + csvModes.ts for `.csv` / `.tsv` tabs: each tab a Text /
//! Data view ([`CsvModes`], csvModes.ts's zustand store keyed by tabId,
//! the last-chosen mode the fallback a new tab starts in), Data renders
//! the parsed table in the B1 grid with the rowMenu/colMenu context
//! actions (Add Row, Delete Rows, Add Column, Delete Columns and the
//! header-drag column move) that apply the csv.rs transforms through the
//! editor buffer (applyCsvChange's `Change` list, back to front, each an
//! Atomic replace like the color picker's commit).
//!
//! Honest gaps, stated like svg.rs: the TS table parses large files
//! in csv.worker.ts; the port parses inline (the honest fallback the
//! TS keeps for worker failure). Its own search - the Find bar over
//! the table (aad1588d5), kept per file by 1db5da346's csvSearches /
//! useCsvLastSearch - is ported here over the shared console bar
//! (console_find.rs), whose Filter rows checkbox and Alt+C/W/X, F3
//! arms stay that bar's own stated gaps; the Data tab claims
//! find.inFile in the shell (the markdown preview's claim shape). Cell
//! editing (DataView's onEdit) rides the same csv_field_range seam:
//! the grid's in-place editor commits through edit_cell, one undoable
//! change per field like the menus.

use super::csv::{
    Change, csv_add_column, csv_add_row, csv_delete_columns, csv_delete_rows, csv_field, csv_field_range,
    csv_move_columns, parse_csv,
};
use super::grid::GridModel;
use super::model::{Column, GridData};
use crate::console_find::{
    self as consolefind, ConsoleFind, FindBarHandlers, FindBarSnapshot, FindOptions, FindToggle,
};
use crate::theme::IslandsTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::table::TableEvent;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, ParentElement, Render, Styled, Window, div,
    px,
};
use ide_gpui::platform::i18n;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The table search's accessible name (DataView.tsx's GridSearchBar
/// aria-label, the TS's exact wording).
const CSV_FIND_LABEL: &str = "Search in results";

/// csv_cell_matcher + findCells (resultView.ts:400-446) over the table
/// the grid shows: one matcher per option set, the cells it hits in
/// row-major display order. The header record never shows (parseCsv
/// moves it into `columns`), so the search covers `table.rows` only,
/// the same `value` the TS passes its DataView.
struct CsvCellMatches {
    /// (row, col) of each hit, row-major (display order).
    cells: Vec<(usize, usize)>,
    /// The query is an invalid regular expression.
    invalid: bool,
}

/// cellMatcher's cell test (resultView.ts:400-429): the plain query
/// is substring-folded, the regex one compiled, `None` on a bad
/// pattern; whole words add the WORD_CHAR bounds around the hit.
#[allow(clippy::type_complexity)]
fn cell_matcher(query: &str, options: FindOptions) -> Option<Box<dyn Fn(&str) -> bool + '_>> {
    if query.is_empty() {
        return None;
    }
    if !options.regex {
        let sensitive = options.case_sensitive;
        let needle: Vec<char> = if sensitive {
            query.chars().collect()
        } else {
            query.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect()
        };
        let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
        return Some(Box::new(move |text: &str| {
            let hay: Vec<char> = if sensitive { text.chars().collect() } else { text.chars().map(fold).collect() };
            if needle.is_empty() || hay.len() < needle.len() {
                return false;
            }
            (0..=hay.len() - needle.len()).any(|i| (0..needle.len()).all(|k| hay[i + k] == needle[k]))
        }));
    }
    let mut builder = regex::RegexBuilder::new(query);
    builder.case_insensitive(!options.case_sensitive).unicode(true);
    let re = builder.build().ok()?;
    // Words (resultView.ts:427): no word character on either side of
    // the first hit, the TS's WORD_CHAR test.
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    Some(Box::new(move |text: &str| {
        let Some(found) = re.find(text) else { return false };
        if !options.whole_word {
            return true;
        }
        let before = text[..found.start()].chars().next_back().is_some_and(is_word);
        let after = text[found.end()..].chars().next().is_some_and(is_word);
        !before && !after
    }))
}

/// findCells (resultView.ts:431-446): the cells matching `query`,
/// row-major over the table the grid shows; an empty query matches
/// nothing without the `invalid` flag, a bad regex sets it and matches
/// nothing (cellMatcher's null / "invalid" arms).
fn cell_matches(table: &super::csv::CsvTable, query: &str, options: FindOptions) -> CsvCellMatches {
    if query.is_empty() {
        return CsvCellMatches { cells: Vec::new(), invalid: false };
    }
    if options.regex {
        let mut builder = regex::RegexBuilder::new(query);
        builder.case_insensitive(!options.case_sensitive).unicode(true);
        if builder.build().is_err() {
            return CsvCellMatches { cells: Vec::new(), invalid: true };
        }
    }
    let Some(test) = cell_matcher(query, options) else {
        return CsvCellMatches { cells: Vec::new(), invalid: false };
    };
    let mut cells = Vec::new();
    for (row, record) in table.rows.iter().enumerate() {
        for (col, value) in record.iter().enumerate() {
            if test(value) {
                cells.push((row, col));
            }
        }
    }
    CsvCellMatches { cells, invalid: false }
}

/// CsvModes.ts:4 `CsvMode`: the view a CSV tab shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CsvMode {
    #[default]
    Text,
    Data,
}

/// The text-catalog lookup the mode labels read (CsvEditor.tsx's Tabs
/// items).
pub type CsvLabel = dyn Fn(&str, &[(&str, &str)]) -> String;

impl CsvMode {
    pub fn label(self, tx: &CsvLabel) -> String {
        match self {
            Self::Text => tx("Text", &[]),
            Self::Data => tx("Data", &[]),
        }
    }
}

/// CsvModes.ts:5 `useCsvModes` (one mode per tabId) plus `initialCsvMode`
/// (:16, localStorage `openidea.csv.lastMode.v1`, "data" only when stored
/// so, else Text) and `selectCsvMode` (:25, the chosen mode becomes the
/// fallback the next CSV editor opens in). The port's settings store
/// rejects keys outside the Settings schema (the same gap viewers/
/// layout.rs states for its defaultMode keys), so the fallback stays
/// session-scoped.
#[derive(Default)]
pub struct CsvModes {
    by_tab: HashMap<String, CsvMode>,
    fallback: CsvMode,
}

impl CsvModes {
    /// initialCsvMode: `Some("data")` opens Data, anything else Text.
    pub fn new(stored: Option<&str>) -> Self {
        Self { by_tab: HashMap::new(), fallback: if stored == Some("data") { CsvMode::Data } else { CsvMode::Text } }
    }

    /// modeOf: the tab's pinned mode, else the fallback.
    pub fn mode_of(&self, tab_id: &str) -> CsvMode {
        self.by_tab.get(tab_id).copied().unwrap_or(self.fallback)
    }

    /// The fallback a new tab takes.
    pub fn fallback(&self) -> CsvMode {
        self.fallback
    }

    /// selectCsvMode: the tab's mode moves and becomes the fallback the
    /// next opened CSV editor starts in.
    pub fn set(&mut self, tab_id: &str, mode: CsvMode) {
        self.by_tab.insert(tab_id.to_string(), mode);
        self.fallback = mode;
    }

    /// CsvEditor.tsx's mount effect: a tab shown for the first time pins
    /// the fallback, so a choice made in another CSV editor later does
    /// not move it.
    pub fn pin(&mut self, tab_id: &str) -> CsvMode {
        *self.by_tab.entry(tab_id.to_string()).or_insert(self.fallback)
    }

    /// useCsvSourceHidden (csvModes.ts:11 `s[tabId] === "data"`, the
    /// pinned map only, no fallback): Data hides the source editor of
    /// the tab (the wrapper's editor pane keeps the document open).
    pub fn source_hidden(&self, tab_id: &str) -> bool {
        self.by_tab.get(tab_id) == Some(&CsvMode::Data)
    }

    /// The fallback's persisted form (localStorage.setItem's value).
    pub fn fallback_stored(&self) -> &'static str {
        match self.fallback {
            CsvMode::Text => "text",
            CsvMode::Data => "data",
        }
    }
}

/// One file's kept search (csvModes.ts's `useCsvSearches` entry: the
/// bar's shown flag, query, options and cursor).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedCsvSearch {
    pub open: bool,
    pub query: String,
    pub options: FindOptions,
    pub current: usize,
}

/// csvModes.ts:39 `useCsvSearches` + :42 `useCsvLastSearch`: each
/// CSV file's search kept while its tab is in the background, and the
/// last search of any file, which a file whose bar opens for the
/// first time starts from (as an editor's Find does).
#[derive(Default)]
pub struct CsvSearches {
    by_path: HashMap<String, SavedCsvSearch>,
    last: Option<SavedCsvSearch>,
}

impl CsvSearches {
    /// A pane's saved search: the file's own, else the last one of any
    /// file (keepSearch's useCsvLastSearch seed on first open).
    pub fn saved(&self, path: &str) -> Option<&SavedCsvSearch> {
        self.by_path.get(path).or(self.last.as_ref())
    }

    /// keepSearch: the file's search moves and a non-empty query
    /// becomes the last one, its cursor reset (useCsvLastSearch's
    /// `current: 0`).
    pub fn keep(&mut self, path: &str, search: SavedCsvSearch) {
        if !search.query.is_empty() {
            self.last = Some(SavedCsvSearch { current: 0, ..search.clone() });
        }
        self.by_path.insert(path.to_string(), search);
    }

    /// A pane's live search (DataViewProps's `search` prop): the
    /// shell folds it into the store on every change.
    pub fn search_of(&self, path: &str, live: &SavedCsvSearch) -> SavedCsvSearch {
        self.by_path.get(path).cloned().unwrap_or_else(|| live.clone())
    }
}

/// What the pane asks the shell to do with the editor buffer: the change
/// list of one menu action (applyCsvChange's input), applied back to
/// front so earlier offsets stay valid.
#[derive(Clone, Debug, PartialEq)]
pub enum CsvPaneEvent {
    /// applyCsvChange into the editor buffer (CsvData's `change`
    /// dispatches `view.dispatch({ changes })`).
    ApplyChanges(Vec<Change>),
    /// keepSearch into the shell's store (csvModes.ts:33): the pane's
    /// search moved, so the file keeps it across tab switches.
    SearchChanged(SavedCsvSearch),
}

/// CsvData's surface: the toolbar (Add Row, the header checkbox, the
/// delimiter and row count) over the B1 grid, one entity per active CSV
/// tab, remounted when the tab's path changes (the shape the shell's
/// markdown/rst/svg panes take). The grid has no onMoveColumn seam yet
/// (the kit's GridModel does not expose a column-move hook), so
/// move_column stays dormant until that slice lands; csv_move_columns
/// itself is ported and tested in csv.rs.
pub struct CsvPane {
    theme: IslandsTheme,
    path: PathBuf,
    focus_handle: FocusHandle,
    grid: Option<gpui_kit::Entity<GridModel>>,
    /// The header override the toolbar's checkbox holds (CsvData's
    /// `header` state, `None` while the guess stands).
    header_override: Option<bool>,
    /// The editability the TS reads off the editor
    /// (`!editor.view.state.readOnly`), fixed at mount.
    editable: bool,
    /// The pane's current text: the shell feeds the live editor text
    /// (csvLive's bump), and the grid re-parses when it moves.
    text: String,
    /// The table's own find (CsvData's searchOpen/search state over the
    /// shared bar): separate from the text editor's find, as the TS's
    /// is.
    find: ConsoleFind,
    /// The bar's query field (the findInput ref).
    find_input: Option<Entity<InputState>>,
    /// One tab stop shared by the bar's icon buttons.
    find_button_focus: FocusHandle,
}

impl EventEmitter<CsvPaneEvent> for CsvPane {}

impl Focusable for CsvPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl CsvPane {
    /// CsvData's mount: the first parse of the file's text, the grid the
    /// result grid's own reader fills (DataView over parseCsv's table).
    /// `saved` seeds the search: the file's kept one, else the last of
    /// any file (useCsvSearches / useCsvLastSearch).
    pub fn new(
        path: PathBuf,
        text: String,
        editable: bool,
        saved: Option<SavedCsvSearch>,
        cx: &mut Context<Self>,
    ) -> Self {
        let saved = saved.unwrap_or_default();
        let find =
            ConsoleFind { open: false, query: saved.query.clone(), options: saved.options, active: saved.current };
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            path,
            focus_handle: cx.focus_handle(),
            grid: None,
            header_override: None,
            editable,
            text,
            find,
            find_input: None,
            find_button_focus: cx.focus_handle(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether this pane shows `path` (the shell keeps one and remounts
    /// on a non-csv tab).
    pub fn shows(&self, path: &Path) -> bool {
        self.path == path
    }

    pub fn editable(&self) -> bool {
        self.editable
    }

    /// The table's current scan (the `matches` memo over findCells): the
    /// cells the query hits, plus the invalid flag for the counter.
    fn cell_matches(&self) -> CsvCellMatches {
        if !self.find.open {
            return CsvCellMatches { cells: Vec::new(), invalid: false };
        }
        cell_matches(&self.table(), &self.find.query, self.find.options)
    }

    /// searchOpen (useCsvSearches's `open`): whether the bar shows.
    pub fn find_open(&self) -> bool {
        self.find.open
    }

    /// The pane's search as the shell keeps it (keepSearch's `next`).
    pub fn saved_search(&self) -> SavedCsvSearch {
        SavedCsvSearch {
            open: self.find.open,
            query: self.find.query.clone(),
            options: self.find.options,
            current: self.find.active,
        }
    }

    /// keepSearch: the shell folds the pane's search into its store on
    /// every change (csvModes.ts:33-38).
    fn keep_search(&mut self, cx: &mut Context<Self>) {
        cx.emit(CsvPaneEvent::SearchChanged(self.saved_search()));
    }

    /// openSearch (DataView.tsx:311): the bar opens over the current
    /// matches and the query field takes the focus (searchInput's
    /// focus + select).
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open();
        self.mount_find_input(window, cx);
        self.reveal_current(cx);
        self.keep_search(cx);
        let focus = self.find_input.as_ref().unwrap().read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// The query field mounts with the bar (InputState needs a
    /// `&mut Window`, which the pane mount lacks) and keeps whatever
    /// the saved search seeded, so a reopened bar shows the old query
    /// (useCsvSearches's seeded value).
    fn mount_find_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_input.is_some() {
            return;
        }
        let query = self.find.query.clone();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx(CSV_FIND_LABEL, &[]));
            state.set_value(query, window, cx);
            state
        });
        // GridSearchBar's onChange: the query re-scans from the top
        // (changeQuery's current: 0).
        cx.subscribe(&input, |pane, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let Some(input) = pane.find_input.clone() else { return };
                let query = input.read(cx).value().to_string();
                pane.set_find_query(query, cx);
            }
        })
        .detach();
        self.find_input = Some(input);
    }

    /// onClose (GridSearchBar's Close): the bar goes, the pane root
    /// takes the focus back.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.close();
        self.keep_search(cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// The shared bar's close without a Window (on_close's Rc closure
    /// only gets an App): the run pane's reclose_find shape.
    fn reclose_find(&mut self, cx: &mut Context<Self>) {
        self.find.close();
        self.keep_search(cx);
        cx.notify();
    }

    /// GridSearchBar's onChange({ query }): a new query restarts from the
    /// top (changeQuery's current: 0) and the first match selects.
    fn set_find_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.find.set_query(query);
        self.reveal_current(cx);
        self.keep_search(cx);
        cx.notify();
    }

    /// A bar toggle (GridSearchBar's onChange({ options })): the flipped
    /// option restarts the walk the same way.
    fn toggle_find(&mut self, which: FindToggle, cx: &mut Context<Self>) {
        self.find.toggle(which);
        self.reveal_current(cx);
        self.keep_search(cx);
        cx.notify();
    }

    /// step (DataView.tsx:298): the cursor wraps through the match
    /// count and the current match's cell selects and scrolls into
    /// view (Grid.tsx:284-293's currentMatch effect).
    pub fn step_find(&mut self, delta: i32, cx: &mut Context<Self>) {
        let count = self.cell_matches().cells.len();
        self.find.step(delta, count);
        self.reveal_current(cx);
        self.keep_search(cx);
        cx.notify();
    }

    /// The current match's reveal: the grid selects the cell and scrolls
    /// to it, as the TS grid's currentMatch effect does.
    fn reveal_current(&mut self, cx: &mut Context<Self>) {
        let Some(grid) = self.grid.clone() else { return };
        let found = self.cell_matches();
        let Some(active) = self.find.active_index(found.cells.len()) else { return };
        let (row, col) = found.cells[active];
        grid.update(cx, |m, _| m.click_cell(row, col, false));
    }

    /// The file's table (the worker's parseCsv, inline here).
    fn table(&self) -> super::csv::CsvTable {
        parse_csv(&self.text, &self.path.to_string_lossy(), self.header_override)
    }

    /// The grid data of the table: DataView's columns/rows over the B1
    /// GridData (CsvEditor.tsx:186 `columns`, `value`).
    fn grid_data(&self) -> GridData {
        let table = self.table();
        let columns = table
            .columns
            .iter()
            .map(|name| Column { name: name.clone(), type_name: String::new(), numeric: false })
            .collect();
        let rows = table.rows.iter().map(|r| r.iter().map(|c| Some(c.clone())).collect()).collect();
        GridData { columns, rows, truncated: HashMap::new() }
    }

    /// The header-drag column move's order (moveColumn, CsvEditor.tsx:139):
    /// the old indexes with `from` removed and reinserted at `to`. The
    /// grid has no onMoveColumn seam yet, so this stays until that
    /// slice lands (see the CsvPane doc).
    #[allow(dead_code)]
    fn move_order(width: usize, from: usize, to: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..width).collect();
        if from < order.len() {
            let c = order.remove(from);
            if to <= order.len() {
                order.insert(to.min(order.len()), c);
            } else {
                order.push(c);
            }
        }
        order
    }

    /// newColumnName (CsvEditor.tsx:148): `C{n}` for the first free n.
    fn new_column_name(table: &super::csv::CsvTable) -> String {
        let mut n = table.columns.len() + 1;
        while table.columns.contains(&format!("C{n}")) {
            n += 1;
        }
        format!("C{n}")
    }

    /// The toolbar's toggle to the other mode; the shell owns the modes
    /// store, so the pane only reports the wish through its event when
    /// the surface needs it (kept here for the shell's use).
    pub fn reparse(&mut self, text: String, cx: &mut Context<Self>) {
        if self.text != text {
            self.text = text;
            self.grid = None;
            cx.notify();
        }
    }

    /// CsvEditor.tsx's `change`: the transform's change list applies to
    /// the editor buffer. The pane emits; the shell owns the EditorPane
    /// (menus are context menus, not actions, and the TS dispatches on
    /// the view the wrapper holds).
    fn emit_changes(&mut self, changes: Vec<Change>, cx: &mut Context<Self>) {
        if changes.is_empty() {
            return;
        }
        cx.emit(CsvPaneEvent::ApplyChanges(changes));
        cx.notify();
    }

    /// The Add Row toolbar button and menu item (addRow, after the max
    /// selected row or at the end).
    fn add_row(&mut self, after: Option<usize>, cx: &mut Context<Self>) {
        let table = self.table();
        let first = usize::from(table.header);
        let after = after.map(|r| (r + first) as isize);
        let change = csv_add_row(&self.text, table.delimiter, table.columns.len(), after);
        self.emit_changes(vec![change], cx);
    }

    /// Delete Rows (csvDeleteRows over the selected rows, record indexes
    /// count the header record).
    fn delete_rows(&mut self, rows: &[usize], cx: &mut Context<Self>) {
        let table = self.table();
        let first = usize::from(table.header);
        let indexes: Vec<usize> = rows.iter().map(|r| r + first).collect();
        let changes = csv_delete_rows(&self.text, table.delimiter, &indexes);
        self.emit_changes(changes, cx);
    }

    /// Add Column (csvAddColumn after the max selected column, named in
    /// the header record).
    fn add_column(&mut self, cols: &[usize], cx: &mut Context<Self>) {
        let table = self.table();
        let after = cols.iter().copied().max().unwrap_or(0);
        let name = if table.header { Some(Self::new_column_name(&table)) } else { None };
        let changes = csv_add_column(&self.text, table.delimiter, after, name.as_deref());
        self.emit_changes(changes, cx);
    }

    /// Delete Columns (csvDeleteColumns), disabled when every column is
    /// selected (rowMenu's `disabled: cols.length >= columns.length`).
    fn delete_columns(&mut self, cols: &[usize], cx: &mut Context<Self>) {
        let table = self.table();
        let changes = csv_delete_columns(&self.text, table.delimiter, cols);
        self.emit_changes(changes, cx);
    }

    /// The header drag's move (csvMoveColumns over the moved order);
    /// dormant for the same reason as move_order.
    #[allow(dead_code)]
    fn move_column(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let table = self.table();
        let order = Self::move_order(table.columns.len(), from, to);
        let changes = csv_move_columns(&self.text, table.delimiter, &order);
        self.emit_changes(changes, cx);
    }

    /// CsvData's `onEdit` (the grid's commit): the edited cell rewrites
    /// its field as one undoable change; out-of-range and unchanged edits
    /// leave the text alone.
    fn edit_cell(&mut self, row: usize, col: usize, value: Option<String>, cx: &mut Context<Self>) {
        if !self.editable {
            return;
        }
        let table = self.table();
        let Some(change) = csv_edit_change(&self.text, table.header, table.delimiter, row, col, value.as_deref())
        else {
            return;
        };
        self.emit_changes(vec![change], cx);
    }
}

/// CsvEditor.tsx's `onEdit`: the change that rewrites field `col` of
/// display row `row` with `value` - `csv_field_range` for the range
/// (record indexes count the header record), the delimiters a short row
/// still misses prepended, `csv_field` for the quoting. `None` when the
/// cell is out of range or the text would not move.
fn csv_edit_change(
    text: &str,
    header: bool,
    delimiter: char,
    row: usize,
    col: usize,
    value: Option<&str>,
) -> Option<Change> {
    let (from, to, missing) = csv_field_range(text, delimiter, row + usize::from(header), col)?;
    let value = value.unwrap_or("");
    // CsvEditor.tsx:124 (208939927): col 0 with no delimiter after the
    // field is the record's only field, so an emptied cell stays a
    // quoted empty record instead of a dropped line.
    let only_field = col == 0 && text[to..].chars().next() != Some(delimiter);
    let field = csv_field(value, delimiter, only_field);
    let insert = format!("{}{}", delimiter.to_string().repeat(missing), field);
    if text[from..to] == insert {
        return None;
    }
    Some(Change { from, to: Some(to), insert: Some(insert) })
}

impl Render for CsvPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let table = self.table();
        let editable = self.editable;
        // The labels read the catalogs before the grid mounts (cx borrows
        // once at a time).
        let delimiter_name = match table.delimiter {
            ',' => i18n::text_catalogs(cx).tx("Comma", &[]),
            ';' => i18n::text_catalogs(cx).tx("Semicolon", &[]),
            '\t' => i18n::text_catalogs(cx).tx("Tab", &[]),
            '|' => i18n::text_catalogs(cx).tx("Pipe", &[]),
            _ => i18n::text_catalogs(cx).tx("Comma", &[]),
        };
        let header_label = i18n::text_catalogs(cx).tx("First row is header", &[]);
        let summary = format!(
            "{} · {}",
            i18n::text_catalogs(cx).tx("Delimiter: {delimiter}", &[("delimiter", &delimiter_name)]),
            i18n::text_catalogs(cx).tx("{count} rows", &[("count", &table.rows.len().to_string())])
        );
        let add_row_label = i18n::text_catalogs(cx).tx("Add Row", &[]);

        // The grid mounts on first render (GridModel::table arms its own
        // table state) and re-parses on every text change (reparse drops
        // it; the TS re-reads on the version bump instead).
        let grid = self.grid.clone().unwrap_or_else(|| {
            let data = self.grid_data();
            let model = cx.new(|_| GridModel::new(data));
            // CsvData's onEdit wiring (the same shape as the table Data
            // dialog): a double-click opens the in-place editor on an
            // editable cell; the input's Enter commits through edit_cell,
            // one undoable change like the menus (Grid.tsx:414-440).
            let editable = self.editable;
            let table = model.update(cx, |m, cx| m.table(model.clone(), window, cx));
            cx.subscribe_in(&table, window, move |pane, _, event: &TableEvent, window, cx| {
                if !editable {
                    return;
                }
                if let TableEvent::DoubleClickedCell(row, col) = event
                    && let Some(grid) = pane.grid.clone()
                {
                    grid.update(cx, |m, cx| m.start_editing(*row, *col, window, cx));
                    let Some(editing) = grid.read(cx).editing().map(|e| e.input.clone()) else { return };
                    cx.subscribe_in(&editing, window, move |pane, _state, event: &InputEvent, _window, cx| {
                        if !matches!(event, InputEvent::PressEnter { .. }) {
                            return;
                        }
                        let Some(grid) = pane.grid.clone() else { return };
                        let committed = grid.update(cx, |m, cx| m.commit_editing(cx));
                        if let Some((row, col, value)) = committed {
                            pane.edit_cell(row, col, value, cx);
                        }
                    })
                    .detach();
                }
            })
            .detach();
            self.grid = Some(model.clone());
            model
        });
        // The toolbar: Add Row (editable only), the header checkbox, then
        // the delimiter and row count (CsvData's csvSummary).
        let header_override = self.header_override;
        let col_count = table.columns.len();

        let toolbar = div()
            .id("csv-toolbar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .h(px(30.0))
            .border_b_1()
            .border_color(theme.hairline())
            .when(editable, |row| {
                row.child(
                    Button::new("csv-add-row")
                        .label(add_row_label)
                        .small()
                        .on_click(cx.listener(|pane, _e, _window, cx| pane.add_row(None, cx))),
                )
            })
            .child(Button::new("csv-header-toggle").label(header_label).small().on_click(cx.listener(
                move |pane, _e, _window, cx| {
                    // The checkbox's onChange(setHeader): the override
                    // flips the table's own guess each click.
                    pane.header_override = Some(!header_override.unwrap_or(pane.table().header));
                    pane.grid = None;
                    cx.notify();
                },
            )))
            .child(
                div().id("csv-summary").ml_auto().child(
                    Label::new(summary)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint()),
                ),
            );
        // The row/col context menu over the grid (rowMenu, CsvEditor.tsx
        // :153-177, the Grid's onContextMenu extras): the pane holds the
        // transform results, the menu reads the grid's selection at open
        // time. The kit's context_menu builder runs on the menu entity's
        // context, so the pane is captured weakly per item.
        let grid_for_menu = grid.clone();
        let pane = cx.entity();
        let body = div().id("csv-grid-wrap").flex_1().min_h_0().context_menu(move |menu, _window, cx| {
            let (rows, cols) = grid_for_menu.update(cx, |model, _| {
                let sel = model.selection();
                let rows = sel.map(|s| s.r0.min(s.r1)..=s.r0.max(s.r1)).into_iter().flatten().collect::<Vec<_>>();
                let cols = sel.map(|s| s.c0.min(s.c1)..=s.c0.max(s.c1)).into_iter().flatten().collect::<Vec<_>>();
                (rows, cols)
            });
            let pane = pane.clone();
            let pane_delete = pane.clone();
            let pane_add_col = pane.clone();
            let pane_del_cols = pane.clone();
            let max_row = rows.iter().copied().max();
            let all_selected = !cols.is_empty() && cols.len() >= col_count;
            let cols_for_add = cols.clone();
            let add_label = i18n::text_catalogs(cx).tx("Add Row", &[]);
            let del_label = i18n::text_catalogs(cx).tx("Delete Rows", &[]);
            let add_col_label = i18n::text_catalogs(cx).tx("Add Column", &[]);
            let del_col_label = i18n::text_catalogs(cx).tx("Delete Columns", &[]);
            menu.item(PopupMenuItem::new(add_label).disabled(!editable).on_click(move |_, _, cx| {
                pane.update(cx, |pane, cx| pane.add_row(max_row, cx));
            }))
            .item(PopupMenuItem::new(del_label).disabled(!editable || rows.is_empty()).on_click(move |_, _, cx| {
                pane_delete.update(cx, |pane, cx| pane.delete_rows(&rows, cx));
            }))
            .separator()
            .item(PopupMenuItem::new(add_col_label).disabled(!editable).on_click(move |_, _, cx| {
                pane_add_col.update(cx, |pane, cx| pane.add_column(&cols_for_add, cx));
            }))
            .item(PopupMenuItem::new(del_col_label).disabled(!editable || all_selected).on_click(
                move |_, _, cx| {
                    pane_del_cols.update(cx, |pane, cx| pane.delete_columns(&cols, cx));
                },
            ))
        });

        div()
            .id("csv-pane")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(toolbar)
            .children(self.find_bar(cx))
            .child(body)
    }
}

impl CsvPane {
    /// GridSearchBar (DataView.tsx:344-361): the shared find bar over
    /// the table, rendered above the grid while the search is open.
    fn find_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.find.open {
            return None;
        }
        let found = self.cell_matches();
        let snapshot = FindBarSnapshot {
            options: self.find.options,
            count: found.cells.len(),
            active: self.find.active_index(found.cells.len()),
            overflow: false,
            invalid: found.invalid,
        };
        let theme = self.theme.clone();
        let tx = i18n::text_catalogs(cx);
        let input = self.find_input.clone()?;
        let button_focus = self.find_button_focus.clone();
        let weak = cx.weak_entity();
        Some(consolefind::render_find_bar(
            "csv-find-bar",
            CSV_FIND_LABEL,
            &input,
            &button_focus,
            &snapshot,
            FindBarHandlers {
                on_toggle: {
                    let weak = weak.clone();
                    Rc::new(move |which: FindToggle, cx: &mut App| {
                        let _ = weak.update(cx, |pane, cx| pane.toggle_find(which, cx));
                    })
                },
                on_step: {
                    let weak = weak.clone();
                    Rc::new(move |delta: i32, cx: &mut App| {
                        let _ = weak.update(cx, |pane, cx| pane.step_find(delta, cx));
                    })
                },
                on_close: {
                    let weak = weak.clone();
                    Rc::new(move |cx: &mut App| {
                        let _ = weak.update(cx, |pane, cx| pane.reclose_find(cx));
                    })
                },
            },
            &theme,
            tx,
            cx,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console_find::DEFAULT_FIND_OPTIONS;
    use crate::database::csv::is_csv_path;

    // csvModes.ts:16 initialCsvMode: "data" only when stored, else Text.
    #[test]
    fn initial_mode_reads_the_stored_value() {
        assert_eq!(CsvModes::new(None).fallback(), CsvMode::Text);
        assert_eq!(CsvModes::new(Some("text")).fallback(), CsvMode::Text);
        assert_eq!(CsvModes::new(Some("data")).fallback(), CsvMode::Data);
        assert_eq!(CsvModes::new(Some("bogus")).fallback(), CsvMode::Text);
    }

    // selectCsvMode (:25): the tab's mode moves and the fallback follows.
    #[test]
    fn select_mode_moves_tab_and_fallback() {
        let mut modes = CsvModes::new(None);
        assert_eq!(modes.mode_of("t1"), CsvMode::Text);
        modes.set("t1", CsvMode::Data);
        assert_eq!(modes.mode_of("t1"), CsvMode::Data);
        assert_eq!(modes.fallback(), CsvMode::Data);
        assert_eq!(modes.mode_of("t2"), CsvMode::Data);
        assert_eq!(modes.fallback_stored(), "data");
    }

    // CsvEditor.tsx's mount effect: a tab pinned once keeps its mode.
    #[test]
    fn pin_fixes_a_shown_tab() {
        let mut modes = CsvModes::new(None);
        assert_eq!(modes.pin("t1"), CsvMode::Text);
        modes.set("t2", CsvMode::Data);
        assert_eq!(modes.mode_of("t1"), CsvMode::Text);
        assert_eq!(modes.pin("t3"), CsvMode::Data);
    }

    // useCsvSourceHidden (:11): Data hides the source editor.
    #[test]
    fn data_hides_the_source() {
        let mut modes = CsvModes::new(None);
        modes.set("t1", CsvMode::Data);
        assert!(modes.source_hidden("t1"));
        assert!(!modes.source_hidden("t2"));
    }

    // moveColumn's order (CsvEditor.tsx:139-144): splice out, splice in.
    #[test]
    fn move_order_splices_like_the_ts() {
        assert_eq!(CsvPane::move_order(3, 0, 2), vec![1, 2, 0]);
        assert_eq!(CsvPane::move_order(3, 2, 0), vec![2, 0, 1]);
        assert_eq!(CsvPane::move_order(2, 1, 0), vec![1, 0]);
    }

    // newColumnName (CsvEditor.tsx:148): the first free C{n}.
    #[test]
    fn new_column_name_first_free() {
        let table = parse_csv("a,b\n1,2\n", "x.csv", None);
        assert_eq!(CsvPane::new_column_name(&table), "C3");
        let taken = parse_csv("C1,C2,C4\n1,2,3\n", "x.csv", None);
        assert_eq!(CsvPane::new_column_name(&taken), "C5");
    }

    // isCsvPath routes the tab (csv.ts:7).
    #[test]
    fn csv_paths_route_the_surface() {
        assert!(is_csv_path("/a/t.CSV"));
        assert!(is_csv_path("/a/t.tsv"));
        assert!(!is_csv_path("/a/t.json"));
    }

    // The transforms the menu items ride: one add-row change, a delete
    // per row, the column set.
    #[test]
    fn menu_transforms_change_the_text() {
        let text = "a,b\n1,2\n";
        // Width 2 writes one delimiter (csvAddRow's repeat(width - 1)).
        let add = csv_add_row(text, ',', 2, Some(0));
        assert_eq!(super::super::csv::apply_csv_change(text, &[add]), "a,b\n,\n1,2\n");
        let del = csv_delete_rows(text, ',', &[1]);
        assert_eq!(super::super::csv::apply_csv_change(text, &del), "a,b\n");
        let table = parse_csv(text, "x.csv", None);
        let add_col = csv_add_column(text, table.delimiter, 1, Some("C3"));
        assert_eq!(super::super::csv::apply_csv_change(text, &add_col), "a,b,C3\n1,2,\n");
        let del_col = csv_delete_columns(text, ',', &[1]);
        assert_eq!(super::super::csv::apply_csv_change(text, &del_col), "a\n1\n");
    }

    // cellMatcher + findCells (resultView.ts:400-446): plain folding,
    // case sensitivity, whole words, regex, the invalid arm, the empty
    // query; row-major order and the header record staying out.
    #[test]
    fn cell_matches_fold_case_and_bound_words_like_the_ts() {
        let table = parse_csv("name,city\nZhang Wei,Beijing\nLi Na,Shanghai\n", "x.csv", None);
        let found = cell_matches(&table, "shang", DEFAULT_FIND_OPTIONS);
        assert_eq!(found.cells, vec![(1, 1)]);
        assert!(!found.invalid);

        let case = FindOptions { case_sensitive: true, ..DEFAULT_FIND_OPTIONS };
        assert!(cell_matches(&table, "shang", case).cells.is_empty());

        let word = FindOptions { whole_word: true, ..DEFAULT_FIND_OPTIONS };
        // Some(true): the header record moves into `columns`, so rows
        // are the data rows only.
        let nums = parse_csv("v\n2.5\n215\n", "x.csv", Some(true));
        assert_eq!(cell_matches(&nums, "2.5", word).cells, vec![(0, 0)]);

        let re = FindOptions { regex: true, ..DEFAULT_FIND_OPTIONS };
        assert_eq!(cell_matches(&table, "^Li", re).cells, vec![(1, 0)]);
        assert!(cell_matches(&table, "(", re).invalid);
        assert!(cell_matches(&table, "(", re).cells.is_empty());

        // The header record never shows: a query only it would hit finds nothing.
        assert_eq!(cell_matches(&table, "name", DEFAULT_FIND_OPTIONS).cells, Vec::<(usize, usize)>::new());
        assert_eq!(cell_matches(&table, "", DEFAULT_FIND_OPTIONS).cells, Vec::<(usize, usize)>::new());
    }

    // DataView.tsx:297-303: the cursor clamps, wraps both ways and a
    // zero count is a no-op (ConsoleFind's own step contract).
    #[test]
    fn find_state_steps_and_wraps_like_the_ts() {
        let mut find = ConsoleFind::default();
        find.open();
        find.set_query("Shanghai".into());
        find.step(1, 2);
        assert_eq!(find.active, 1);
        find.step(1, 2);
        assert_eq!(find.active, 0, "next wraps");
        find.step(-1, 2);
        assert_eq!(find.active, 1, "previous wraps");
        find.active = 9;
        assert_eq!(find.active_index(2), Some(1), "the cursor clamps");
        find.step(1, 0);
        assert_eq!(find.active, 9, "no matches is a no-op");
    }

    // csvModes.ts:33-42 keepSearch / useCsvLastSearch: each file keeps
    // its search, a new one starts from the last query, the last's
    // cursor resets.
    #[test]
    fn searches_keep_per_file_and_seed_from_the_last() {
        let mut searches = CsvSearches::default();
        assert!(searches.saved("/a.csv").is_none());
        searches.keep("/a.csv", SavedCsvSearch { open: true, query: "Li Na".into(), current: 3, ..Default::default() });
        // useCsvLastSearch: the last query with its cursor reset.
        assert_eq!(searches.saved("/b.csv").map(|s| (s.query.clone(), s.current)), Some(("Li Na".to_string(), 0)));
        // The file's own search wins over the last one.
        searches
            .keep("/b.csv", SavedCsvSearch { open: false, query: "China".into(), current: 0, ..Default::default() });
        assert_eq!(searches.saved("/b.csv").map(|s| s.query.clone()), Some("China".to_string()));
        // Switching back keeps the file's search.
        let a = searches.saved("/a.csv").unwrap();
        assert!(a.open);
        assert_eq!(a.query, "Li Na");
        assert_eq!(a.current, 3);
        // A live pane without its own entry falls back to the pane's
        // own state (DataViewProps's `search ?? EMPTY_SEARCH` shape).
        let live = SavedCsvSearch::default();
        assert_eq!(searches.search_of("/c.csv", &live).query, "");
    }

    // CsvData's onEdit: the edit lands on the right row/column as one
    // change, quotes when it must, pads a short row; out-of-range and
    // unchanged edits leave the text alone.
    #[test]
    fn cell_edits_rewrite_the_field() {
        let text = "id,name\n1,\"a, b\"\n3\n";
        // Display row 0 col 1 (the quoted field), rewritten with the quoting kept.
        let edit = csv_edit_change(text, true, ',', 0, 1, Some("c, d")).unwrap();
        assert_eq!(super::super::csv::apply_csv_change(text, &[edit]), "id,name\n1,\"c, d\"\n3\n");

        // A field past a short row (display row 1): the missing delimiter is added.
        let padded = csv_edit_change(text, true, ',', 1, 1, Some("x")).unwrap();
        assert_eq!(super::super::csv::apply_csv_change(text, &[padded]), "id,name\n1,\"a, b\"\n3,x\n");

        // Out of range and unchanged edits: no change.
        assert!(csv_edit_change(text, true, ',', 9, 0, Some("x")).is_none());
        assert!(csv_edit_change(text, true, ',', 0, 0, Some("1")).is_none());

        // An emptying edit drops the field's quotes; `None` writes the same empty field.
        let empty = csv_edit_change(text, true, ',', 0, 1, Some("")).unwrap();
        assert_eq!(super::super::csv::apply_csv_change(text, std::slice::from_ref(&empty)), "id,name\n1,\n3\n");
        assert_eq!(csv_edit_change(text, true, ',', 0, 1, None), Some(empty));
    }
}
