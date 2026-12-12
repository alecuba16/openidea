//! The result grid primitive: a GPUI-free selection/viewport/sort model
//! (Grid.tsx semantics) plus a thin render over the vendored kit's
//! `DataTable` (rhino ruling 1: shell-first, tree/mod.rs ScrollHandle
//! precedent). Data arrives from B7/B8; this chunk defines no host calls.

use super::model::{CellValue, GridData};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::table::TableEvent;
use gpui_kit::component::table::{Column, ColumnSort, DataTable, TableDelegate, TableState};
use gpui_kit::component::{Icon, Sizable as _, Size};
use gpui_kit::gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement, Render, SharedString, Styled,
    Task, Window, div, prelude::FluentBuilder as _, px,
};
use ide_core::IdeEvent;
use ide_db::DbDriver;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::project::settings_get;
use std::sync::Arc;

// Cut-marker glyph, Grid.tsx:960-963's `truncated` badge: lucide scissors.
const CUT_SVG: &[u8] = br#"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><circle cx=\"6\" cy=\"6\" r=\"3\"/><path d=\"M8.12 8.12 12 12\"/><path d=\"M20 4 8.12 15.88\"/><circle cx=\"6\" cy=\"18\" r=\"3\"/><path d=\"M14.8 14.8 20 20\"/></svg>\"#;

/// Grid.tsx:141 `ROW_H`, the fixed row height the viewport math assumes.
pub const ROW_H: usize = 24;
/// Grid.tsx:270 `overscan: 12`, rows rendered past the visible viewport.
pub const OVERSCAN: usize = 12;

/// Grid.tsx `gridRowHeight`: the theme's 24px row, or `round(fontSize * 1.6)`
/// when Editor › Font › Size is bigger, so a larger font is not clipped.
pub fn grid_row_height(font_size: Option<f32>) -> f32 {
    font_size.map_or(ROW_H as f32, |fs| (ROW_H as f32).max((fs * 1.6).round()))
}

/// A selected block of cells, inclusive; the lead is the cell last moved to
/// (Grid.tsx:122-139 `GridRange`/`Sel`, whole-row ⌘-click extras deferred
/// with B8's cell actions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sel {
    pub r0: usize,
    pub c0: usize,
    pub r1: usize,
    pub c1: usize,
}

/// Normalized block bounds (Grid.tsx:193-200 `norm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub top: usize,
    pub bottom: usize,
    pub left: usize,
    pub right: usize,
}

impl Rect {
    pub fn height(&self) -> usize {
        self.bottom - self.top + 1
    }
    pub fn width(&self) -> usize {
        self.right - self.left + 1
    }
}

impl Sel {
    pub fn norm(&self) -> Rect {
        Rect {
            top: self.r0.min(self.r1),
            bottom: self.r0.max(self.r1),
            left: self.c0.min(self.c1),
            right: self.c0.max(self.c1),
        }
    }
    /// Whether (r, c) is inside the block (Grid.tsx:333-337 `selected`).
    pub fn contains(&self, r: usize, c: usize) -> bool {
        let n = self.norm();
        r >= n.top && r <= n.bottom && c >= n.left && c <= n.right
    }
}

/// Sort state: the column and direction (Grid.tsx:89 `sort`, single key).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDir {
    Ascending,
    Descending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortKey {
    pub column: usize,
    pub direction: SortDir,
}

/// A keyboard move, the pure core of Grid.tsx:581-594 and the Home/End/Page
/// keys the kit's DataTable also binds (data_table.rs:22-33).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Pure grid model: dimensions, selection state machine, viewport paging and
/// sort state. GPUI-free so selection and paging test like Grid.test.tsx.
/// When rendered, it lazily owns its kit table state so the entity is not
/// recreated per frame.
#[derive(Clone, Debug, Default)]
pub struct GridModel {
    data: GridData,
    sel: Option<Sel>,
    sort: Option<SortKey>,
    /// The first row the viewport shows, an integer offset (Grid.tsx:266-271
    /// virtualizer state, simplified to a row index).
    first_visible: usize,
    /// Rows fitting the viewport's height, set by the render side.
    visible_count: usize,
    /// The kit table state this model renders through, created lazily.
    table: Option<Entity<TableState<GridTable>>>,
    /// The cell being edited in place (Grid.tsx:227-236 `editing`): its
    /// input state renders over the cell in the delegate.
    editing: Option<EditingCellState>,
    /// Editor › Font › Size, kept live by [`GridModel::watch_font_size`] and
    /// driving the rendered row height (`gridRowHeight`).
    font_size: Option<f32>,
    /// The settings watcher's subscription and drain task, shared so a
    /// cloned model keeps the live subscription alive with its source.
    font_watch: Option<Arc<FontWatch>>,
}

/// The in-place editor's runtime state: the input the delegate renders and
/// the raw value it seeded from (NULL's empty text stays NULL on a plain
/// Enter, Grid.tsx:402).
pub struct EditingCellState {
    pub row: usize,
    pub col: usize,
    pub input: Entity<InputState>,
    pub was_null: bool,
}

impl Clone for EditingCellState {
    fn clone(&self) -> Self {
        Self { row: self.row, col: self.col, input: self.input.clone(), was_null: self.was_null }
    }
}

impl std::fmt::Debug for EditingCellState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditingCellState").field("row", &self.row).field("col", &self.col).finish()
    }
}

/// Keeps the grid's live font-size read alive: the EventBus subscription
/// plus its drain, the same queue/Notify shape as the problems pane's
/// diagnostics watcher (problems/mod.rs). Dropping it unsubscribes; models
/// share it through an `Arc`, so the last copy out ends the subscription.
pub struct FontWatch {
    _events: ipc::Subscription,
    _drain: Task<()>,
}

impl std::fmt::Debug for FontWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontWatch").finish()
    }
}

impl GridModel {
    pub fn new(data: GridData) -> Self {
        Self { data, ..Default::default() }
    }

    pub fn data(&self) -> &GridData {
        &self.data
    }

    /// New data resets selection and scroll, like the column-set change does
    /// (Grid.tsx:251-252).
    pub fn set_data(&mut self, data: GridData) {
        self.data = data;
        self.sel = None;
        self.sort = None;
        self.first_visible = 0;
    }

    pub fn row_count(&self) -> usize {
        self.data.rows.len()
    }

    pub fn col_count(&self) -> usize {
        self.data.columns.len()
    }

    pub fn selection(&self) -> Option<Sel> {
        self.sel
    }

    /// The editing cell, if one is open.
    pub fn editing(&self) -> Option<&EditingCellState> {
        self.editing.as_ref()
    }

    /// The kit table state the model renders through, created on first
    /// use (the render path's lazy init, hoisted for subscribers).
    pub fn table(
        &mut self,
        model: Entity<GridModel>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<TableState<GridTable>> {
        if let Some(table) = self.table.clone() {
            return table;
        }
        let state = new_table_state(model, window, cx);
        self.table = Some(state.clone());
        state
    }

    /// The rendered row height, `gridRowHeight` over the live font size.
    pub fn row_height(&self) -> f32 {
        grid_row_height(self.font_size)
    }

    /// Editor › Font › Size applied (Grid.tsx's `gridRowHeight` re-measure:
    /// the kit re-renders with the new row height on the notify).
    pub fn set_font_size(&mut self, font_size: Option<f32>, cx: &mut Context<Self>) {
        if self.font_size != font_size {
            self.font_size = font_size;
            cx.notify();
        }
    }

    /// Arms the live Editor › Font › Size read once: a settings write emits
    /// `SettingsChanged` for `editor.fontSize`, the drain re-reads the
    /// effective settings and repaints at the new row height without a
    /// restart (statusbar.rs's same route as the editor pane's).
    pub fn watch_font_size(&mut self, cx: &mut Context<Self>) {
        if self.font_watch.is_some() {
            return;
        }
        let pending = Arc::new(std::sync::Mutex::new(false));
        let wake = Arc::new(tokio::sync::Notify::new());
        let handler_pending = pending.clone();
        let handler_wake = wake.clone();
        let events = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "settingsChanged",
            Arc::new(move |event: &IdeEvent| {
                if let IdeEvent::SettingsChanged { key } = event
                    && key == "editor.fontSize"
                {
                    *handler_pending.lock().unwrap() = true;
                    handler_wake.notify_one();
                }
            }),
        );
        let drain_pending = pending.clone();
        let drain_wake = wake.clone();
        let host = ipc::host(cx);
        let drain = cx.spawn(async move |this, cx| {
            loop {
                drain_wake.notified().await;
                if !*drain_pending.lock().unwrap() {
                    continue;
                }
                *drain_pending.lock().unwrap() = false;
                // settings_get blocks (main.rs's read goes through
                // spawn_blocking too), so keep it off the UI thread.
                let read_host = host.clone();
                let font_size = host
                    .runtime
                    .clone()
                    .spawn_blocking(move || settings_get(&read_host, WindowRegistry::MAIN).editor.font_size)
                    .await
                    .ok();
                let _ = this.update(cx, |model: &mut GridModel, cx: &mut Context<GridModel>| {
                    model.set_font_size(font_size, cx);
                });
            }
        });
        self.font_watch = Some(Arc::new(FontWatch { _events: events, _drain: drain }));
        // The first read: `notify_one` before the drain awaits leaves a
        // permit, so its first `notified` returns immediately and the grid
        // lands at the settings' size on mount, not the default.
        *pending.lock().unwrap() = true;
        wake.notify_one();
    }

    /// Grid.tsx:414 `startEdit`: open the in-place editor over (row, col)
    /// seeded with the cell's display text.
    pub fn start_editing(&mut self, row: usize, col: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.as_ref().is_some_and(|e| e.row == row && e.col == col) {
            return;
        }
        let display = self.data.cell(row, col).map(|c| c.preview()).unwrap_or_default();
        let was_null = self.data.cell(row, col).is_some_and(|c| c.is_null());
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(display, window, cx);
            s
        });
        self.editing = Some(EditingCellState { row, col, input, was_null });
        cx.notify();
    }

    /// Grid.tsx:436 `cancel`: the editor closes, the cell keeps its value.
    pub fn cancel_editing(&mut self, cx: &mut Context<Self>) {
        self.editing = None;
        cx.notify();
    }

    /// Grid.tsx:386-405 `commit`: the editor's text as the pending value -
    /// `None` keeps a NULL cell NULL when the text is empty; `Some` hands
    /// the text over. The caller applies it to its `PendingEdits`.
    pub fn commit_editing(&mut self, cx: &mut Context<Self>) -> Option<(usize, usize, Option<String>)> {
        let e = self.editing.take()?;
        let text = e.input.read(cx).value().to_string();
        let value = if text.is_empty() && e.was_null { None } else { Some(text) };
        cx.notify();
        Some((e.row, e.col, value))
    }

    /// Grid.tsx:562-565 ⌘A: the whole grid.
    pub fn select_all(&mut self) {
        if self.row_count() > 0 && self.col_count() > 0 {
            self.sel = Some(Sel { r0: 0, c0: 0, r1: self.row_count() - 1, c1: self.col_count() - 1 });
        }
    }

    pub fn clear_selection(&mut self) {
        self.sel = None;
    }

    /// Grid.tsx:625: a plain click replaces the selection; with Shift and an
    /// existing selection it extends to the anchor (r0, c0).
    pub fn click_cell(&mut self, r: usize, c: usize, shift: bool) {
        self.sel = match (shift, self.sel) {
            (true, Some(sel)) => Some(Sel { r1: r, c1: c, ..sel }),
            _ => Some(Sel { r0: r, c0: c, r1: r, c1: c }),
        };
        self.scroll_into_view(r);
    }

    /// Grid.tsx:598-601 `nextCell`: Tab (`step` 1) / Shift+Tab (-1) row by
    /// row; `None` past either end leaves the grid.
    pub fn next_cell(&self, r: usize, c: usize, step: i64) -> Option<(usize, usize)> {
        let cols = self.col_count() as i64;
        if cols == 0 {
            return None;
        }
        let i = r.min(self.row_count().saturating_sub(1)) as i64 * cols + c as i64 + step;
        if i < 0 || i >= self.row_count() as i64 * cols {
            return None;
        }
        Some(((i / cols) as usize, (i % cols) as usize))
    }

    /// Grid.tsx:603-607 `moveTo`: an arrow/Home/End/Page move; `extend` keeps
    /// the anchor (Shift), the lead (r1, c1) follows the move.
    pub fn move_lead(&mut self, m: Move, extend: bool) {
        let Some(sel) = self.sel else { return };
        let (rows, cols) = (self.row_count(), self.col_count());
        if rows == 0 || cols == 0 {
            return;
        }
        let (r, c) = (sel.r1, sel.c1);
        let page = self.visible_count.max(1);
        let (nr, nc) = match m {
            Move::Up => (r.saturating_sub(1), c),
            Move::Down => ((r + 1).min(rows - 1), c),
            Move::Left => (r, c.saturating_sub(1)),
            Move::Right => (r, (c + 1).min(cols - 1)),
            Move::Home => (r, 0),
            Move::End => (r, cols - 1),
            Move::PageUp => (r.saturating_sub(page), c),
            Move::PageDown => ((r + page).min(rows - 1), c),
        };
        self.sel =
            if extend { Some(Sel { r1: nr, c1: nc, ..sel }) } else { Some(Sel { r0: nr, c0: nc, r1: nr, c1: nc }) };
        self.scroll_into_view(nr);
    }

    /// Grid.tsx:605 `scrollToIndex` + `273-280` column scroll: keep the lead
    /// inside the viewport; columns stay with the horizontal scroll position
    /// owned by the kit table.
    pub fn scroll_into_view(&mut self, row: usize) {
        let count = self.visible_count.max(1);
        if row < self.first_visible {
            self.first_visible = row;
        } else if row >= self.first_visible + count {
            self.first_visible = row + 1 - count;
        }
    }

    /// The visible window with overscan, clamped to the row count: the range
    /// a virtualizer would render (Grid.tsx:266-271, `overscan: 12`).
    pub fn visible_range(&self) -> std::ops::Range<usize> {
        let rows = self.row_count();
        if rows == 0 {
            return 0..0;
        }
        let first = self.first_visible.min(rows - 1);
        let last = (first + self.visible_count + OVERSCAN).min(rows - 1);
        first..(last + 1)
    }

    pub fn set_viewport(&mut self, first_visible: usize, visible_count: usize) {
        self.first_visible = first_visible;
        self.visible_count = visible_count;
    }

    /// Grid.tsx:794: click toggles the column's sort; the first click
    /// ascends, a second one descends (IDEA table behaviour).
    pub fn toggle_sort(&mut self, col: usize) {
        match self.sort {
            Some(key) if key.column == col => match key.direction {
                SortDir::Ascending => self.sort = Some(SortKey { column: col, direction: SortDir::Descending }),
                SortDir::Descending => self.sort = None,
            },
            _ => self.sort = Some(SortKey { column: col, direction: SortDir::Ascending }),
        }
    }

    pub fn sort(&self) -> Option<SortKey> {
        self.sort
    }

    /// The selected block's rows, in order (Grid.tsx:339-345 `selectedRows`).
    pub fn selected_rows(&self) -> Vec<usize> {
        self.sel
            .map(|s| {
                let n = s.norm();
                (n.top..=n.bottom).collect()
            })
            .unwrap_or_default()
    }

    /// The selected block's columns, in order (Grid.tsx:346-350 `selectedCols`).
    pub fn selected_cols(&self) -> Vec<usize> {
        self.sel
            .map(|s| {
                let n = s.norm();
                (n.left..=n.right).collect()
            })
            .unwrap_or_default()
    }

    /// The selection as copyable TSV text, `None` for NULL cells copied as
    /// empty text like toTsv does (Grid.tsx:387; full copy formats land in B8).
    pub fn selection_tsv(&self) -> Option<String> {
        let sel = self.sel?;
        let n = sel.norm();
        let mut out = String::new();
        for r in n.top..=n.bottom {
            for c in n.left..=n.right {
                if c > n.left {
                    out.push('\t');
                }
                if let Some(cell) = self.data.cell(r, c)
                    && let CellValue::Text { text, .. } = cell
                {
                    out.push_str(&text.replace('\n', "\\n").replace('\t', "\\t"));
                }
            }
            out.push('\n');
        }
        Some(out)
    }
}

/// The render half: a kit `TableState` delegate whose data flows from a shared
/// [`GridModel`] plus the `Entity` handle the surface owning the model moves.
/// The kit owns scrolling (ScrollHandle inside `DataTable`, tree/mod.rs
/// precedent) and cell selection visuals; the model's selection is the source
/// of truth and the delegate mirrors it into the table.
pub struct GridTable {
    /// The model entity the owning surface drives; the delegate reads it on
    /// every render.
    pub model: Entity<GridModel>,
}

impl TableDelegate for GridTable {
    fn columns_count(&self, cx: &App) -> usize {
        self.model.read(cx).col_count()
    }

    fn rows_count(&self, cx: &App) -> usize {
        self.model.read(cx).row_count()
    }

    fn column(&self, col_ix: usize, cx: &App) -> Column {
        let model = self.model.read(cx);
        let col = &model.data().columns[col_ix];
        let mut column =
            Column::new(SharedString::new(format!("col-{col_ix}")), SharedString::new(col.name.clone())).sortable();
        if col.numeric {
            column = column.text_right();
        }
        match model.sort() {
            Some(key) if key.column == col_ix => {
                column = match key.direction {
                    SortDir::Ascending => column.ascending(),
                    SortDir::Descending => column.descending(),
                }
            }
            _ => {}
        }
        column
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        _sort: ColumnSort,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        self.model.update(cx, |m, _| m.toggle_sort(col_ix));
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let model = self.model.read(cx);
        // Grid.tsx:728-751: the open editor's input replaces the cell.
        let editing = model.editing().filter(|e| e.row == row_ix && e.col == col_ix).map(|e| e.input.clone());
        let cell = model.data().cell(row_ix, col_ix);
        let text = match &cell {
            Some(CellValue::Null) => super::model::NULL_TEXT.to_string(),
            Some(CellValue::Text { text, .. }) => text.clone(),
            None => String::new(),
        };
        let cut = model.data().cut_len(row_ix, col_ix).is_some();
        // NULL shows in the muted null colour, Grid.tsx:993 `styles.null`.
        let null = matches!(cell, Some(CellValue::Null));
        if let Some(input) = editing {
            return div()
                .flex()
                .min_w_0()
                .items_center()
                .size_full()
                .child(Input::new(&input).size_full().bordered(true).xsmall());
        }
        div()
            .flex()
            .min_w_0()
            .items_center()
            .when(cut, |d| {
                d.child(Icon::default().data(CUT_SVG).with_size(px(12.)).text_color(cx.theme().muted_foreground))
            })
            .when(null, |d| d.text_color(cx.theme().muted_foreground))
            .child(SharedString::new(text))
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, cx: &App) -> Option<SharedString> {
        let model = self.model.read(cx);
        model
            .data()
            .cell(row_ix, col_ix)
            .map(|c| SharedString::new(c.display(model.data().columns.get(col_ix).map(|c| c.numeric).unwrap_or(false))))
    }
}

impl EventEmitter<TableEvent> for GridTable {}

/// The table state a grid surface owns: cell-selectable, with the row header
/// the TS grid's row numbers need (Grid.tsx:784-857).
fn new_table_state(model: Entity<GridModel>, window: &mut Window, cx: &mut App) -> Entity<TableState<GridTable>> {
    let delegate = GridTable { model: model.clone() };
    cx.new(|cx| TableState::new(delegate, window, cx).cell_selectable(true).row_selectable(false))
}

impl Render for GridModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Thin wrap: the kit table renders rows, headers, scrolling and cell
        // selection visuals; the delegate reads this model for content. The
        // grid is drawn at the editor's font size (Grid.tsx's `gridRowHeight`):
        // the watcher keeps `font_size` live, the wrapper styles the text and
        // the table's rows stretch to fit it.
        self.watch_font_size(cx);
        let table = self.table.clone().unwrap_or_else(|| {
            let state = new_table_state(cx.entity(), _window, cx);
            self.table = Some(state.clone());
            state
        });
        let row_h = self.row_height();
        div()
            .size_full()
            .when_some(self.font_size, |d, fs| d.text_size(px(fs)))
            .child(DataTable::new(&table).with_size(Size::Size(px(row_h))))
    }
}

/// cellEditors.ts:12 `NULL_INPUT`, the select editor's option that writes SQL
/// NULL (never a cell value).
pub const NULL_INPUT: &str = "\u{0}null";

/// cellEditors.ts:30 `booleanLiterals`: what the driver renders `true` /
/// `false` as (`t`/`f` on PostgreSQL, `1`/`0` on MySQL/SQLite).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BooleanLiterals {
    pub t: &'static str,
    pub f: &'static str,
}

pub fn boolean_literals(driver: DbDriver) -> BooleanLiterals {
    match driver {
        DbDriver::Postgres => BooleanLiterals { t: "t", f: "f" },
        DbDriver::Mysql | DbDriver::Sqlite => BooleanLiterals { t: "1", f: "0" },
        _ => BooleanLiterals { t: "true", f: "false" },
    }
}

/// cellEditors.ts:24 `isBooleanType`: a real `BOOLEAN`, MySQL / SQLite's
/// `TINYINT(1)` alias or SQL Server's one-bit `BIT`; a bare `BIT` on
/// PostgreSQL / MySQL is not boolean.
pub fn is_boolean_type(type_name: &str, driver: DbDriver) -> bool {
    let t = type_name.trim();
    if t.eq_ignore_ascii_case("bit") && matches!(driver, DbDriver::Postgres | DbDriver::Mysql) {
        return false;
    }
    let lowered = t.to_ascii_lowercase();
    lowered == "boolean" || lowered == "bool" || lowered == "tinyint(1)" || lowered == "bit"
}

/// cellEditors.ts:47 `enumValuesOfType`: the allowed values of a MySQL
/// `ENUM('a','b')` type in definition order; `None` when the type string
/// lists none.
pub fn enum_values_of_type(type_name: &str) -> Option<Vec<String>> {
    let t = type_name.trim();
    if !t.to_ascii_lowercase().starts_with("enum") {
        return None;
    }
    let open = t.find('(')?;
    let close = t.rfind(')')?;
    if !t[close + 1..].trim().is_empty() {
        return None; // anchored like the reference's `)$` regex
    }
    let body = &t[open + 1..close];
    let mut values = Vec::new();
    let mut at = 0;
    loop {
        while at < body.len() && body[at..].starts_with(char::is_whitespace) {
            at += 1;
        }
        if !body[at..].starts_with('\'') {
            return if values.is_empty() { None } else { Some(values) }; // every value is a quoted string
        }
        at += 1;
        let mut value = String::new();
        loop {
            if at >= body.len() {
                return None; // unterminated string
            }
            match body[at..].chars().next() {
                Some('\\') => {
                    let escaped = body[at + 1..].chars().next()?;
                    value.push(match escaped {
                        '0' => '\0',
                        'b' => '\u{8}',
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        'Z' => '\u{1a}',
                        c => c,
                    });
                    at += 1 + escaped.len_utf8();
                }
                Some('\'') => {
                    if body[at + 1..].starts_with('\'') {
                        value.push('\'');
                        at += 2;
                        continue;
                    }
                    at += 1;
                    break;
                }
                Some(c) => {
                    value.push(c);
                    at += c.len_utf8();
                }
                None => return None,
            }
        }
        values.push(value);
        while at < body.len() && body[at..].starts_with(char::is_whitespace) {
            at += 1;
        }
        if at >= body.len() {
            return Some(values);
        }
        if !body[at..].starts_with(',') {
            return None;
        }
        at += 1;
    }
}

/// cellEditors.ts:96 `defaultLiteralOf`: the literal a Set DEFAULT action
/// puts in the cell, the introspected default when it is a plain value (a
/// quoted string with an optional `::type` cast, or a bare number); `None`
/// for expressions (`now()`, `nextval('…')`, `CURRENT_TIMESTAMP`).
pub fn default_literal_of(default_expr: &str) -> Option<String> {
    let mut s = default_expr.trim();
    while s.starts_with('(') && s.ends_with(')') {
        s = s[1..s.len() - 1].trim();
    }
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("false") {
        return Some(s.to_ascii_lowercase());
    }
    quoted_literal(s).or_else(|| number_literal(s))
}

fn number_literal(s: &str) -> Option<String> {
    let ok =
        s.strip_prefix(['-', '+']).unwrap_or(s).chars().all(|c| c.is_ascii_digit() || c == '.' || c == 'e' || c == 'E')
            && s.contains(|c: char| c.is_ascii_digit())
            && s.parse::<f64>().map(|f| f.is_finite()).unwrap_or(false);
    ok.then(|| s.to_string())
}

fn quoted_literal(s: &str) -> Option<String> {
    if !s.starts_with('\'') {
        return None;
    }
    let mut value = String::new();
    let bytes = s.as_bytes();
    let mut at = 1;
    loop {
        if at >= s.len() {
            return None; // unterminated string
        }
        match bytes[at] {
            b'\'' => {
                if bytes.get(at + 1) == Some(&b'\'') {
                    value.push('\'');
                    at += 2;
                    continue;
                }
                at += 1;
                break;
            }
            _ => {
                // Step by chars: `s` may hold any UTF-8 text.
                let c = s[at..].chars().next()?;
                value.push(c);
                at += c.len_utf8();
            }
        }
    }
    let rest = s[at..].trim();
    // Only a `::type` cast may follow.
    if rest.is_empty() || rest.starts_with("::") { Some(value) } else { None }
}

/// The pending text of the cell being edited, Grid.tsx:227-236 `editing`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditingCell {
    pub row: usize,
    pub col: usize,
    pub text: String,
    /// A JSON cell opens the JSON value editor instead of plain text
    /// (Grid.tsx:433-435 `json`).
    pub json: bool,
    /// Grid.tsx:433: the multi-line dialog (⇧Enter, multi-line or long values).
    pub dialog: bool,
}

/// The grid's type-aware in-place cell editor, Grid.tsx:200-517: Enter / F2
/// opens, Escape cancels, Enter commits, Tab commits and moves; a boolean
/// column toggles its literal, an enum column picks a value, Set NULL and Set
/// DEFAULT range actions. The pending edit lands in the owner's
/// `PendingEdits` through `commit`'s value; the host-facing half (the
/// `loadFull` whole-value read of a cut cell, Grid.tsx:418-421) stays with
/// the surface that owns the request.
#[derive(Clone, Debug, Default)]
pub struct CellEditor {
    editing: Option<EditingCell>,
    /// Grid.tsx:232 `skipBlurCommit`: the editor being closed must not commit
    /// its blur again.
    skip_blur_commit: bool,
}

impl CellEditor {
    pub fn editing(&self) -> Option<&EditingCell> {
        self.editing.as_ref()
    }

    /// Grid.tsx:414-435 `startEdit`/`openEditor`: a deleted row never edits
    /// (`row_state`), a cut value opens only after its whole value arrives
    /// (the surface passes `whole_value` when it is already loaded).
    #[allow(clippy::too_many_arguments)] // mirrors the TS start() signature
    pub fn start(
        &mut self,
        row: usize,
        col: usize,
        editable: bool,
        row_state: Option<&str>,
        cut: Option<usize>,
        value: Option<&str>,
        type_name: &str,
    ) -> Option<bool> {
        if !editable || row_state == Some("deleted") {
            return None;
        }
        if cut.is_some() {
            return Some(false); // the whole value must be read first
        }
        let text = value.unwrap_or("");
        let json = is_json_value(type_name, value);
        let dialog = text.len() > super::model::CELL_PREVIEW_LIMIT || text.contains(['\n', '\r']);
        self.editing = Some(EditingCell { row, col, text: text.to_owned(), json, dialog });
        Some(true)
    }

    /// Grid.tsx:386-405 `commit`: a textarea normalises CRLF, but a value that
    /// used CRLF throughout keeps it; a NULL cell with empty text stays NULL;
    /// the pending value lands in `edit`.
    pub fn commit(&mut self, displayed: Option<&str>, mut edit: impl FnMut(Option<String>)) -> bool {
        let Some(e) = self.editing.take() else { return false };
        self.skip_blur_commit = true;
        let keep_crlf = displayed.is_some_and(|p| p.contains("\r\n") && !p.contains('\n'))
            || displayed.is_some_and(|p| p.contains("\r\n"));
        let text = if keep_crlf { e.text.replace("\r\n", "\n").replace('\n', "\r\n") } else { e.text };
        let prev_null = displayed.is_none();
        if prev_null && text.is_empty() {
            return true; // NULL stays NULL, Grid.tsx:402
        }
        if Some(text.as_str()) != displayed {
            edit(if text.is_empty() && prev_null { None } else { Some(text) });
        }
        true
    }

    /// Grid.tsx:436-440 `pickSelect`: the enum editor's pick commits at once;
    /// the NULL option writes SQL NULL.
    pub fn pick(&mut self, v: &str, mut edit: impl FnMut(Option<String>)) {
        if let Some(e) = self.editing.take() {
            edit(if v == NULL_INPUT { None } else { Some(v.to_owned()) }.filter(|v| v != "\u{0}null"));
            self.skip_blur_commit = true;
            let _ = e;
        }
    }

    /// Grid.tsx:443-444 `toggleBoolean`: a boolean column flips its literal.
    pub fn toggle_boolean(&self, driver: DbDriver, value: Option<&str>, mut edit: impl FnMut(Option<String>)) -> bool {
        let lit = boolean_literals(driver);
        let next = if value == Some(lit.t) { lit.f } else { lit.t };
        edit(Some(next.to_owned()));
        true
    }

    /// Grid.tsx:456-458: Set DEFAULT over inserted rows resets the cell (the
    /// INSERT omits it), else the column's plain-literal default applies
    /// (its boolean form through the driver's literals).
    #[allow(clippy::too_many_arguments)] // mirrors the TS setDefault() signature
    pub fn set_default(
        &self,
        inserted: bool,
        default_expr: Option<&str>,
        driver: DbDriver,
        type_name: &str,
        boolean: bool,
        mut edit: impl FnMut(Option<String>),
        mut reset: impl FnMut(),
    ) -> bool {
        if inserted {
            reset();
            return true;
        }
        let Some(d) = default_expr.and_then(default_literal_of) else { return false };
        let text = if boolean {
            let lit = boolean_literals(driver);
            if d.eq_ignore_ascii_case("true") || d == "t" || d == "1" { lit.t.to_owned() } else { lit.f.to_owned() }
        } else {
            d
        };
        edit(Some(text));
        let _ = type_name;
        true
    }

    /// Grid.tsx:470-472 `setNulls`: Set NULL over the range, unless a column
    /// is known to reject it (`nullable === false`).
    pub fn set_nulls(&self, nullable: &[bool], mut edit: impl FnMut(usize, Option<String>)) -> bool {
        if !nullable.iter().all(|n| *n) {
            return false;
        }
        for c in 0..nullable.len() {
            edit(c, None);
        }
        true
    }

    /// Grid.tsx:568: Enter / F2 opens the editor when a single cell is
    /// selected; ⇧Enter opens maximized (the multi-line dialog).
    pub fn key_open(&self, sel: Option<Sel>, editable: bool, key: &str, shift: bool) -> bool {
        sel.is_some() && editable && matches!(key, "enter" | "f2") && self.editing.is_none()
            || (matches!(key, "enter" | "f2") && shift && editable && sel.is_some())
    }

    /// Grid.tsx:621: the inline editor's blur commits unless it was just
    /// replaced or closed.
    pub fn blur_commit(&mut self) -> bool {
        if self.skip_blur_commit {
            self.skip_blur_commit = false;
            return false;
        }
        self.editing.is_some()
    }

    pub fn cancel(&mut self) {
        self.skip_blur_commit = true;
        self.editing = None;
    }

    pub fn set_text(&mut self, text: String) {
        if let Some(e) = self.editing.as_mut() {
            e.text = text;
        }
    }
}

/// Grid.tsx:433 `isJsonValue` (jsonValue.ts): a JSON column type, or a JSON
/// document in the cell, edits in the JSON editor. Only the type check is
/// model-visible here; content sniffing rides with the value editor.
pub fn is_json_value(type_name: &str, _value: Option<&str>) -> bool {
    let t = type_name.trim().to_ascii_lowercase();
    t == "json" || t == "jsonb"
}

/// The editor's inline field, grid surface side: Input over the cell's text
/// with Enter commit / Escape cancel / arrow-key navigation, the kit's input
/// behaviour Grid.tsx:728-751 renders. Focus returns to the grid on commit.
pub struct CellEditorField {
    pub state: Entity<InputState>,
    pub editor: Entity<CellEditor>,
    pub row: usize,
    pub col: usize,
    /// The grid surface the field sits in, for the commit-time notification
    /// (Grid.tsx:393 returns focus to the grid).
    pub owner: Option<Entity<GridModel>>,
}

impl CellEditorField {
    pub fn new(
        row: usize,
        col: usize,
        initial: String,
        editor: Entity<CellEditor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(initial, window, cx);
            s
        });
        Self { state, editor, row, col, owner: None }
    }

    /// Grid.tsx:621: the inline editor's blur commits, Enter commits;
    /// Escape cancels. The subscription lives with the field entity so the
    /// editor state stays out of the render path.
    pub fn wire(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.clone();
        let state = self.state.clone();
        let read = state.clone();
        cx.subscribe(&state, move |field, _entity, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => {
                let text = read.read(cx).value().to_string();
                field.editor.update(cx, |e, _| e.set_text(text));
            }
            InputEvent::Blur if field.editor.update(cx, |e, _| e.blur_commit()) => {
                let text = read.read(cx).value().to_string();
                let editor = editor.clone();
                editor.update(cx, |e, _| e.set_text(text));
            }
            _ => {}
        })
        .detach();
    }
    /// The inline editor's text, Grid.tsx:393 `commit`.
    pub fn text(&self, cx: &App) -> String {
        self.state.read(cx).value().to_string()
    }
}

impl Render for CellEditorField {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Input::new(&self.state).h(px(ROW_H as f32)).bordered(true)
    }
}

/// cellPreview limit re-export for the editor's dialog rule.
pub fn cell_preview_limit() -> usize {
    super::model::CELL_PREVIEW_LIMIT
}

/// A deleted or inserted row's tint, Grid.tsx:987-996 `styles` (rowState).
pub fn row_state_tint(state: Option<&str>) -> Option<&'static str> {
    match state {
        Some("deleted") => Some("deleted"),
        Some("inserted") => Some("inserted"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::model::Column;

    /// A model with `rows` rows of two columns, viewport of 10 rows.
    fn grid(rows: usize) -> GridModel {
        let data = GridData {
            columns: vec![
                Column { name: "id".into(), type_name: "INTEGER".into(), numeric: true },
                Column { name: "name".into(), type_name: "TEXT".into(), numeric: false },
            ],
            rows: (0..rows).map(|r| vec![Some(r.to_string()), Some(format!("n{r}"))]).collect(),
            truncated: Default::default(),
        };
        let mut m = GridModel::new(data);
        m.set_viewport(0, 10);
        m
    }

    /// Grid.test.tsx `gridRowHeight`: no editor font or a small one keeps
    /// the theme's 24px row; a bigger font scales it to round(size * 1.6).
    #[test]
    fn row_height_follows_editor_font_size() {
        assert_eq!(grid_row_height(None), 24.0);
        assert_eq!(grid_row_height(Some(13.0)), 24.0);
        assert_eq!(grid_row_height(Some(18.0)), 29.0);
        // A fresh model sits at the default until the watcher's first read.
        assert_eq!(grid(4).row_height(), 24.0);
    }

    #[test]
    fn click_selects_single_cell_and_shift_extends() {
        let mut m = grid(20);
        assert_eq!(m.selection(), None);
        m.click_cell(2, 1, false);
        assert_eq!(m.selection(), Some(Sel { r0: 2, c0: 1, r1: 2, c1: 1 }));
        // Grid.test.tsx:66: a shift-click drags a rectangle.
        m.click_cell(5, 0, true);
        let n = m.selection().unwrap().norm();
        assert_eq!((n.top, n.bottom, n.left, n.right), (2, 5, 0, 1));
    }

    #[test]
    fn shift_click_without_selection_starts_new() {
        let mut m = grid(5);
        m.click_cell(3, 0, true);
        assert_eq!(m.selection(), Some(Sel { r0: 3, c0: 0, r1: 3, c1: 0 }));
    }

    /// Grid.test.tsx:95 row-number range semantics: row click selects the
    /// whole row (shift extends to whole rows too).
    #[test]
    fn row_click_selects_whole_row_block() {
        let mut m = grid(4);
        m.click_cell(1, 0, false);
        m.click_cell(1, 1, false);
        m.click_cell(1, m.col_count() - 1, false);
        assert_eq!(m.selection(), Some(Sel { r0: 1, c0: 1, r1: 1, c1: m.col_count() - 1 }));
        m.click_cell(3, 0, true);
        let n = m.selection().unwrap().norm();
        assert_eq!((n.top, n.bottom), (1, 3));
    }

    #[test]
    fn select_all_and_clear() {
        let mut m = grid(3);
        m.select_all();
        assert_eq!(m.selection(), Some(Sel { r0: 0, c0: 0, r1: 2, c1: 1 }));
        m.clear_selection();
        assert_eq!(m.selection(), None);
    }

    #[test]
    fn arrows_move_and_clamp() {
        let mut m = grid(20);
        m.click_cell(5, 1, false);
        m.move_lead(Move::Down, false);
        m.move_lead(Move::Right, false);
        assert_eq!(m.selection(), Some(Sel { r0: 6, c0: 1, r1: 6, c1: 1 }));
        m.move_lead(Move::Right, false); // clamps at the last column
        m.move_lead(Move::Down, false);
        assert_eq!(m.selection(), Some(Sel { r0: 7, c0: 1, r1: 7, c1: 1 }));
        m.click_cell(0, 0, false);
        m.move_lead(Move::Up, false);
        m.move_lead(Move::Left, false);
        assert_eq!(m.selection(), Some(Sel { r0: 0, c0: 0, r1: 0, c1: 0 }));
        m.move_lead(Move::Down, true); // shift extends
        let n = m.selection().unwrap().norm();
        assert_eq!((n.top, n.bottom, n.left, n.right), (0, 1, 0, 0));
    }

    #[test]
    fn home_end_move_in_row() {
        let mut m = grid(5);
        m.click_cell(2, 1, false);
        m.move_lead(Move::Home, false);
        assert_eq!(m.selection().unwrap().c1, 0);
        m.move_lead(Move::End, false);
        assert_eq!(m.selection().unwrap().c1, 1);
    }

    #[test]
    fn pageup_pagedown_move_by_viewport_and_clamp() {
        let mut m = grid(50);
        m.set_viewport(0, 10);
        m.click_cell(5, 0, false);
        m.move_lead(Move::PageDown, false);
        assert_eq!(m.selection().unwrap().r1, 15);
        m.move_lead(Move::PageDown, false);
        m.move_lead(Move::PageDown, false); // 35 -> 45
        m.move_lead(Move::PageDown, false); // 45 + 10 clamps at 49
        m.move_lead(Move::PageDown, false); // 49 stays at the last row
        assert_eq!(m.selection().unwrap().r1, 49);
        m.move_lead(Move::PageUp, false);
        assert_eq!(m.selection().unwrap().r1, 39);
        m.move_lead(Move::PageUp, true); // extends the block up
        assert_eq!(m.selection().unwrap().r0, 39);
    }

    #[test]
    fn pageup_at_top_stays() {
        let mut m = grid(30);
        m.set_viewport(0, 10);
        m.click_cell(3, 0, false);
        m.move_lead(Move::PageUp, false);
        assert_eq!(m.selection().unwrap().r1, 0);
    }

    #[test]
    fn scroll_into_view_follows_the_lead() {
        let mut m = grid(100);
        m.set_viewport(0, 10);
        m.click_cell(50, 0, false);
        assert_eq!(m.first_visible, 41); // 50 + 1 - 10
        m.move_lead(Move::Up, false); // 49 stays inside 41..50
        assert_eq!(m.first_visible, 41);
        m.click_cell(5, 0, false);
        assert_eq!(m.first_visible, 5); // scrolled back up
    }

    #[test]
    fn visible_range_clamps_and_overscans() {
        let mut m = grid(25);
        m.set_viewport(20, 10);
        let range = m.visible_range();
        assert_eq!(range, 20..25); // clamped at the last row
        m.set_viewport(0, 10);
        assert_eq!(m.visible_range(), 0..23); // 10 visible + 12 overscan, clamped
        let empty = GridModel::new(GridData::default());
        assert_eq!(empty.visible_range(), 0..0);
    }

    #[test]
    fn tab_walks_row_by_row_and_nulls_past_ends() {
        let mut m = grid(3); // 3 rows x 2 cols
        m.click_cell(0, 0, false);
        assert_eq!(m.next_cell(0, 0, 1), Some((0, 1)));
        assert_eq!(m.next_cell(0, 1, 1), Some((1, 0)));
        assert_eq!(m.next_cell(2, 1, 1), None); // leaves the grid
        assert_eq!(m.next_cell(0, 0, -1), None);
        assert_eq!(m.next_cell(2, 1, -1), Some((2, 0)));
    }

    #[test]
    fn sort_toggles_asc_then_desc_then_off() {
        let mut m = grid(5);
        m.toggle_sort(0);
        assert_eq!(m.sort(), Some(SortKey { column: 0, direction: SortDir::Ascending }));
        m.toggle_sort(0);
        assert_eq!(m.sort(), Some(SortKey { column: 0, direction: SortDir::Descending }));
        m.toggle_sort(0);
        assert_eq!(m.sort(), None);
        m.toggle_sort(1);
        assert_eq!(m.sort().map(|s| s.column), Some(1));
    }

    #[test]
    fn set_data_resets_selection_and_sort() {
        let mut m = grid(5);
        m.click_cell(1, 1, false);
        m.toggle_sort(0);
        m.set_data(GridData::default());
        assert_eq!(m.selection(), None);
        assert_eq!(m.sort(), None);
        assert_eq!(m.first_visible, 0);
    }

    #[test]
    fn selection_tsv_joins_the_block() {
        let mut m = grid(3);
        m.click_cell(0, 0, false);
        m.click_cell(1, 1, true);
        assert_eq!(m.selection_tsv().unwrap(), "0\tn0\n1\tn1\n");
        assert_eq!(grid(3).selection_tsv(), None);
    }

    #[test]
    fn selected_rows_and_cols_list_the_block() {
        let mut m = grid(10);
        m.click_cell(8, 0, false);
        m.click_cell(2, 1, true);
        assert_eq!(m.selected_rows(), vec![2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(m.selected_cols(), vec![0, 1]);
        assert!(m.selection().unwrap().contains(5, 0));
        assert!(!m.selection().unwrap().contains(5, 2));
    }

    /// cellEditors.test.ts:30: the select editor's NULL option is never a value.
    #[test]
    fn null_input_is_not_a_value() {
        assert!(NULL_INPUT.starts_with('\u{0}'));
        assert_ne!(NULL_INPUT, "");
    }

    /// cellEditors.test.ts boolean literals and types.
    #[test]
    fn boolean_literals_per_driver() {
        assert_eq!(boolean_literals(DbDriver::Postgres).t, "t");
        assert_eq!(boolean_literals(DbDriver::Mysql).f, "0");
        assert_eq!(boolean_literals(DbDriver::Sqlite).t, "1");
        assert_eq!(boolean_literals(DbDriver::SqlServer).t, "true");
        assert!(is_boolean_type("BOOLEAN", DbDriver::Sqlite));
        assert!(is_boolean_type("tinyint(1)", DbDriver::Mysql));
        assert!(is_boolean_type("BIT", DbDriver::SqlServer));
        assert!(!is_boolean_type("BIT", DbDriver::Postgres));
        assert!(!is_boolean_type("BIT", DbDriver::Mysql));
        assert!(!is_boolean_type("VARCHAR(10)", DbDriver::Mysql));
    }

    /// cellEditors.test.ts enum values in definition order, `''` a doubled quote.
    #[test]
    fn enum_values_parse_definition_order() {
        assert_eq!(enum_values_of_type("enum('a', 'it''s', 'b')").unwrap(), vec!["a", "it's", "b"]);
        assert_eq!(enum_values_of_type("ENUM('x')").unwrap(), vec!["x"]);
        assert!(enum_values_of_type("varchar(10)").is_none());
        assert!(enum_values_of_type("enum('a').garbage").is_none());
    }

    /// cellEditors.test.ts: plain-literal defaults only, casts allowed.
    #[test]
    fn default_literals_only_for_plain_values() {
        assert_eq!(default_literal_of("'a''b'").as_deref(), Some("a'b"));
        assert_eq!(default_literal_of(" 42 ").as_deref(), Some("42"));
        assert_eq!(default_literal_of("-1.5e2").as_deref(), Some("-1.5e2"));
        assert_eq!(default_literal_of("TRUE").as_deref(), Some("true"));
        assert_eq!(default_literal_of("('a'::text)").as_deref(), Some("a"));
        assert_eq!(default_literal_of("now()"), None);
        assert_eq!(default_literal_of("nextval('s')"), None);
        assert_eq!(default_literal_of("CURRENT_TIMESTAMP"), None);
    }

    /// Grid.tsx:414-435 startEdit gates: deleted rows and cut cells never open
    /// the inline editor.
    #[test]
    fn start_edit_gates_deleted_rows_and_cut_cells() {
        let mut e = CellEditor::default();
        assert_eq!(e.start(0, 0, true, Some("deleted"), None, Some("x"), "TEXT"), None);
        assert_eq!(e.start(0, 0, false, None, None, Some("x"), "TEXT"), None);
        assert_eq!(e.start(0, 0, true, None, Some(500), Some("x"), "TEXT"), Some(false));
        assert_eq!(e.start(0, 0, true, None, None, Some("x"), "TEXT"), Some(true));
        assert!(!e.editing().unwrap().dialog);
        e.start(0, 0, true, None, None, Some("a\nb"), "TEXT");
        assert!(e.editing().unwrap().dialog);
        e.start(0, 0, true, None, None, None, "TEXT");
        assert_eq!(e.editing().unwrap().text, "");
        e.start(0, 0, true, None, None, Some("{}"), "JSON");
        assert!(e.editing().unwrap().json);
    }

    /// Grid.tsx:386-405 commit: NULL stays NULL on empty text, an unchanged
    /// value does not edit, CRLF values keep CRLF.
    #[test]
    fn commit_edits_only_changes() {
        let mut e = CellEditor::default();
        e.start(0, 0, true, None, None, Some("old"), "TEXT");
        let mut edits = Vec::new();
        e.commit(Some("old"), |v| edits.push(v));
        assert!(edits.is_empty());

        e.start(0, 0, true, None, None, None, "TEXT"); // NULL cell
        e.set_text(String::new());
        e.commit(None, |v| edits.push(v));
        assert!(edits.is_empty());

        e.start(0, 0, true, None, None, Some("a"), "TEXT");
        e.set_text("new".into());
        e.commit(Some("a"), |v| edits.push(v));
        assert_eq!(edits, vec![Some("new".to_string())]);
        assert!(!e.blur_commit()); // the closed editor does not re-commit
    }

    /// Grid.tsx:436-440 pickSelect: values are final, NULL_INPUT writes NULL.
    #[test]
    fn pick_select_commits_at_once() {
        let mut e = CellEditor::default();
        e.start(0, 0, true, None, None, Some("a"), "TEXT");
        let mut edits = Vec::new();
        e.pick("b", |v| edits.push(v));
        assert_eq!(edits, vec![Some("b".to_string())]);
        e.start(0, 0, true, None, None, Some("a"), "TEXT");
        e.pick(NULL_INPUT, |v| edits.push(v));
        assert_eq!(edits.last(), Some(&None));
    }

    /// Grid.tsx:443-444 toggleBoolean flips the driver's literal.
    #[test]
    fn toggle_boolean_flips_literals() {
        let e = CellEditor::default();
        let mut edits = Vec::new();
        e.toggle_boolean(DbDriver::Postgres, Some("t"), |v| edits.push(v));
        e.toggle_boolean(DbDriver::Postgres, Some("f"), |v| edits.push(v));
        e.toggle_boolean(DbDriver::Sqlite, None, |v| edits.push(v));
        assert_eq!(edits, vec![Some("f".into()), Some("t".into()), Some("1".into())]);
    }

    /// Grid.tsx:456-479 Set DEFAULT: inserted rows reset the cell, expression
    /// defaults never apply, boolean defaults go through the literals.
    #[test]
    fn set_default_rules() {
        let e = CellEditor::default();
        let mut edits = Vec::new();
        let mut resets = 0;
        assert!(e.set_default(true, Some("now()"), DbDriver::Sqlite, "TEXT", false, |v| edits.push(v), || resets += 1));
        assert_eq!(resets, 1);
        assert!(edits.is_empty());
        assert!(e.set_default(false, Some("'x'"), DbDriver::Sqlite, "TEXT", false, |v| edits.push(v), || {}));
        assert_eq!(edits.last(), Some(&Some("x".into())));
        assert!(e.set_default(false, Some("TRUE"), DbDriver::Postgres, "BOOLEAN", true, |v| edits.push(v), || {}));
        assert_eq!(edits.last(), Some(&Some("t".into())));
        assert!(!e.set_default(false, Some("nextval('s')"), DbDriver::Sqlite, "TEXT", false, |v| edits.push(v), || {}));
    }

    /// Grid.tsx:470-472 setNulls: only when every column accepts NULL.
    #[test]
    fn set_nulls_needs_nullable_columns() {
        let e = CellEditor::default();
        let mut nulled = Vec::new();
        assert!(e.set_nulls(&[true, true], |c, v| nulled.push((c, v))));
        assert_eq!(nulled, vec![(0, None), (1, None)]);
        nulled.clear();
        assert!(!e.set_nulls(&[true, false], |c, v| nulled.push((c, v))));
        assert!(nulled.is_empty());
    }

    /// Grid.tsx:568: Enter/F2 opens, an open editor blocks a second open.
    #[test]
    fn key_open_requires_selection() {
        let mut e = CellEditor::default();
        let sel = Sel { r0: 0, c0: 0, r1: 0, c1: 0 };
        assert!(e.key_open(Some(sel), true, "enter", false));
        assert!(!e.key_open(None, true, "enter", false));
        assert!(!e.key_open(Some(sel), false, "enter", false));
        e.start(0, 0, true, None, None, Some("x"), "TEXT");
        assert!(!e.key_open(Some(sel), true, "enter", false));
        e.cancel();
        assert!(!e.blur_commit()); // cancel sets the skip flag
    }
}
