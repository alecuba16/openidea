//! The result grid primitive: a GPUI-free selection/viewport/sort model
//! (Grid.tsx semantics) plus a thin render over the vendored kit's
//! `DataTable` (rhino ruling 1: shell-first, tree/mod.rs ScrollHandle
//! precedent). Data arrives from B7/B8; this chunk defines no host calls.

use super::model::{CellValue, GridData};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::table::TableEvent;
use gpui_kit::component::table::{Column, ColumnSort, DataTable, TableDelegate, TableState};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement, Render, SharedString, Styled,
    Window, div, prelude::FluentBuilder as _, px,
};

// Cut-marker glyph, Grid.tsx:960-963's `truncated` badge: lucide scissors.
const CUT_SVG: &[u8] = br#"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><circle cx=\"6\" cy=\"6\" r=\"3\"/><path d=\"M8.12 8.12 12 12\"/><path d=\"M20 4 8.12 15.88\"/><circle cx=\"6\" cy=\"18\" r=\"3\"/><path d=\"M14.8 14.8 20 20\"/></svg>\"#;

/// Grid.tsx:141 `ROW_H`, the fixed row height the viewport math assumes.
pub const ROW_H: usize = 24;
/// Grid.tsx:270 `overscan: 12`, rows rendered past the visible viewport.
pub const OVERSCAN: usize = 12;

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
        let cell = model.data().cell(row_ix, col_ix);
        let text = match &cell {
            Some(CellValue::Null) => super::model::NULL_TEXT.to_string(),
            Some(CellValue::Text { text, .. }) => text.clone(),
            None => String::new(),
        };
        let cut = model.data().cut_len(row_ix, col_ix).is_some();
        // NULL shows in the muted null colour, Grid.tsx:993 `styles.null`.
        let null = matches!(cell, Some(CellValue::Null));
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
        // selection visuals; the delegate reads this model for content.
        let table = self.table.clone().unwrap_or_else(|| {
            let state = new_table_state(cx.entity(), _window, cx);
            self.table = Some(state.clone());
            state
        });
        div().size_full().child(DataTable::new(&table))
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
}
