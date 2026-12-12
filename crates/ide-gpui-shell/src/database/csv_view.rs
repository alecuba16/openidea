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
//! Honest gaps, stated like svg.rs: the TS table searches itself
//! (csvSearches / useCsvLastSearch, a Find bar over the table) and parses
//! large files in csv.worker.ts; the port parses inline (the honest
//! fallback the TS keeps for worker failure) and Find stays the text
//! editor's. Cell editing (DataView's onEdit) rides the same
//! csv_field_range seam: the grid's in-place editor commits through
//! edit_cell, one undoable change per field like the menus.

use super::csv::{
    Change, csv_add_column, csv_add_row, csv_delete_columns, csv_delete_rows, csv_field, csv_field_range,
    csv_move_columns, parse_csv,
};
use super::grid::GridModel;
use super::model::{Column, GridData};
use crate::theme::IslandsTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::table::TableEvent;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, EventEmitter, FocusHandle, Focusable, ParentElement, Render, Styled, Window, div, px};
use ide_gpui::platform::i18n;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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

/// What the pane asks the shell to do with the editor buffer: the change
/// list of one menu action (applyCsvChange's input), applied back to
/// front so earlier offsets stay valid.
#[derive(Clone, Debug, PartialEq)]
pub enum CsvPaneEvent {
    /// applyCsvChange into the editor buffer (CsvData's `change`
    /// dispatches `view.dispatch({ changes })`).
    ApplyChanges(Vec<Change>),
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
    pub fn new(path: PathBuf, text: String, editable: bool, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            path,
            focus_handle: cx.focus_handle(),
            grid: None,
            header_override: None,
            editable,
            text,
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
    let field = csv_field(value, delimiter);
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
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
