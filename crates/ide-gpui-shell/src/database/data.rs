//! Table data editing, the DataView.tsx / TableEditor.tsx subset S4 owns:
//! one page of a table's rows over `db_table_page` / `db_catalog_table_page`,
//! the pending-edits model (TableEditor.tsx:107 `edits`), apply/discard, and
//! the Grants matrix (ObjectDialogs.tsx's grants table model).

use super::grid::CellEditor;
use gpui_kit::App;
use ide_db::{CellValue, DataSource, DbDriver, SortKey, TableGrant, TablePage};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::collections::{BTreeMap, BTreeSet};

/// A catalog lookup of one text key (i18n's `tx`).
pub type TxFn<'a> = &'a dyn Fn(&str, &[(&str, &str)]) -> String;
use std::sync::Arc;

/// TableEditor.tsx:45 `PAGE_SIZES`, the page size selector's options.
pub const PAGE_SIZES: [u32; 4] = [100, 500, 1000, 5000];

/// TableEditor.tsx:77, the default page size.
pub const DEFAULT_LIMIT: u32 = 500;

/// TableEditor.tsx:59 `MAX_VIEW_STATES`, kept per table tab key.
const MAX_VIEW_STATES: usize = 100;

/// objects.ts:128 `canModifyTable`: ClickHouse and JDBC never edit in the table view.
pub fn can_modify_table(driver: DbDriver) -> bool {
    !matches!(driver, DbDriver::Clickhouse | DbDriver::Jdbc)
}

/// objects.ts:836 `grantsSupported`: only PostgreSQL and MySQL introspect grants.
pub fn grants_supported(driver: DbDriver) -> bool {
    matches!(driver, DbDriver::Postgres | DbDriver::Mysql)
}

/// objects.ts:840 `PRIVILEGE_ORDER`, the Grants table's column order: the SQL
/// standard's table privileges, then the engine's own.
const PRIVILEGE_ORDER: [&str; 15] = [
    "SELECT",
    "INSERT",
    "UPDATE",
    "DELETE",
    "TRUNCATE",
    "REFERENCES",
    "TRIGGER",
    "MAINTAIN",
    "INDEX",
    "ALTER",
    "CREATE",
    "DROP",
    "CREATE VIEW",
    "SHOW VIEW",
    "DELETE HISTORY",
];

fn privilege_rank(p: &str) -> usize {
    PRIVILEGE_ORDER.iter().position(|o| *o == p).unwrap_or(PRIVILEGE_ORDER.len())
}

/// One row of the Grants table: a grantee and grantor pair with the
/// privileges they hold (objects.ts:859 `GrantRow`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GrantRow {
    pub grantee: String,
    pub grantor: Option<String>,
    /// privilege → granted with GRANT OPTION.
    pub privileges: BTreeMap<String, bool>,
}

/// objects.ts:866 `grantMatrix`: one row per grantee and grantor, privileges
/// as columns ordered by `PRIVILEGE_ORDER`.
pub fn grant_matrix(grants: &[TableGrant]) -> (Vec<String>, Vec<GrantRow>) {
    let mut rows: BTreeMap<(String, Option<String>), GrantRow> = BTreeMap::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for g in grants {
        let key = (g.grantee.clone(), g.grantor.clone());
        seen.insert(g.privilege.clone());
        let row = rows.entry(key).or_insert_with(|| GrantRow {
            grantee: g.grantee.clone(),
            grantor: g.grantor.clone(),
            privileges: BTreeMap::new(),
        });
        let granted_with_option = *row.privileges.get(&g.privilege).unwrap_or(&false) || g.grantable;
        row.privileges.insert(g.privilege.clone(), granted_with_option);
    }
    let mut privileges: Vec<String> = seen.into_iter().collect();
    privileges.sort_by(|a, b| privilege_rank(a).cmp(&privilege_rank(b)).then_with(|| a.cmp(b)));
    (privileges, rows.into_values().collect())
}

/// model.ts:201 `formatOrderBy`: the ORDER BY field for a sort, `name DESC, id`.
pub fn format_order_by(sort: &[SortKey]) -> String {
    sort.iter()
        .map(|k| if k.descending { format!("{} DESC", k.column) } else { k.column.clone() })
        .collect::<Vec<_>>()
        .join(", ")
}

/// csv.ts `toCsv`: one CSV field, RFC 4180 - a field quoting when it holds
/// a comma, quote, CR or LF, inner quotes doubled.
pub fn csv_field(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    if !value.contains([',', '"', '\r', '\n']) {
        return value.to_string();
    }
    format!("\"{}\"", value.replace('"', "\"\""))
}

/// The loaded page as CSV (Grid's Copy Rows as CSV over `dbTablePage`'s
/// page): a header row of column names, then the rows, SQL NULL as an empty
/// field.
pub fn page_as_csv(names: &[String], rows: &[Vec<Option<String>>]) -> String {
    let mut out = String::new();
    for name in names {
        out.push_str(&csv_field(name));
        out.push(',');
    }
    out.push('\n');
    for row in rows {
        for cell in row {
            // csv.ts: a NULL copies as empty, not the `<null>` marker.
            out.push_str(&csv_field(cell.as_deref().unwrap_or("")));
            out.push(',');
        }
        out.push('\n');
    }
    out
}

/// model.ts:206 `parseOrderBy`: `col [ASC|DESC], …`, names matched
/// case-insensitively; `None` when a part is not a column.
pub fn parse_order_by(text: &str, columns: &[String]) -> Option<Vec<SortKey>> {
    let mut out = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (name, dir) = match part.split_whitespace().collect::<Vec<_>>()[..] {
            [n] => (n, None),
            [n, d] => (n, Some(d)),
            _ => return None,
        };
        let name = name.trim_matches('"');
        let column = columns.iter().find(|c| c.eq_ignore_ascii_case(name.trim()))?;
        let descending = match dir.map(str::to_ascii_lowercase) {
            None => false,
            Some(d) if d == "asc" => false,
            Some(d) if d == "desc" => true,
            _ => return None,
        };
        out.push(SortKey { column: column.clone(), descending });
    }
    Some(out)
}

/// One page of a table's rows plus its key/introspection metadata
/// (TableEditor.tsx:164-189 `columns`/`names`/`pk`).
#[derive(Clone, Debug)]
pub struct TablePageModel {
    /// The page column names, `page.result.columns` (TableEditor.tsx:164).
    pub names: Vec<String>,
    /// Primary key column names, `page.details.columns` filtered
    /// (TableEditor.tsx:166 `pk`).
    pub primary_key: Vec<String>,
    /// rows loaded on the page, TableEditor.tsx:171 `loaded`.
    pub loaded: usize,
    /// `page.result.hasMore`.
    pub has_more: bool,
    /// The underlying page, for edit keys and reload state.
    pub page: TablePage,
}

impl TablePageModel {
    /// Column name → result column index, for `build_row_edits` keys
    /// (model.ts:153 `columns.indexOf(c)`).
    pub fn index_of(&self, column: &str) -> Option<usize> {
        self.names.iter().position(|n| n == column)
    }
}

/// The pending changes of the table editor, model.ts:115 `PendingEdits`:
/// row indices refer to the loaded page. BTree maps keep a deterministic
/// edit order for `build_row_edits`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingEdits {
    /// row → column → new value.
    pub updates: BTreeMap<usize, BTreeMap<String, Option<String>>>,
    pub deletes: BTreeSet<usize>,
    /// New rows: column → value (absent columns use their default).
    pub inserts: Vec<BTreeMap<String, Option<String>>>,
}

/// model.ts:124 `emptyEdits`.
pub fn empty_edits() -> PendingEdits {
    PendingEdits::default()
}

/// model.ts:126 `hasEdits`.
pub fn has_edits(e: &PendingEdits) -> bool {
    !e.updates.is_empty() || !e.deletes.is_empty() || !e.inserts.is_empty()
}

/// model.ts:131 `rowsHaveEdits`: whether any of `rows` has a pending change;
/// rows from `loaded` on are the inserted ones.
pub fn rows_have_edits(e: &PendingEdits, rows: &[usize], loaded: usize) -> bool {
    rows.iter().any(|r| match *r {
        r if r >= loaded => r - loaded < e.inserts.len(),
        r => e.deletes.contains(&r) || e.updates.get(&r).is_some_and(|u| !u.is_empty()),
    })
}

/// model.ts:136 `revertRows`: `e` without the pending changes of `rows`
/// (Revert Selected), their edits and deletes and the inserted rows among them.
pub fn revert_rows(e: &PendingEdits, rows: &[usize], loaded: usize) -> PendingEdits {
    let picked: BTreeSet<usize> = rows.iter().copied().collect();
    let inserts_gone: BTreeSet<usize> = rows.iter().filter(|r| **r >= loaded).map(|r| r - loaded).collect();
    PendingEdits {
        updates: e.updates.iter().filter(|(r, _)| !picked.contains(r)).map(|(r, u)| (*r, u.clone())).collect(),
        deletes: e.deletes.iter().filter(|r| !picked.contains(r)).copied().collect(),
        inserts: e
            .inserts
            .iter()
            .enumerate()
            .filter(|(i, _)| !inserts_gone.contains(i))
            .map(|(_, ins)| ins.clone())
            .collect(),
    }
}

/// TableEditor.tsx:207-224 `onEdit`: one cell's pending change. An update that
/// equals the loaded value drops out (row `col` of `rows`), an inserted row's
/// cell just sets its map.
pub fn apply_cell_edit(
    e: &mut PendingEdits,
    names: &[String],
    rows: &[Vec<Option<String>>],
    loaded: usize,
    row: usize,
    col: usize,
    value: Option<String>,
) {
    let Some(name) = names.get(col) else { return };
    if row >= loaded {
        if let Some(ins) = e.inserts.get_mut(row - loaded) {
            ins.insert(name.clone(), value);
        }
        return;
    }
    let mut upd = e.updates.get(&row).cloned().unwrap_or_default();
    if rows.get(row).and_then(|r| r.get(col).cloned().flatten()).eq(&value) {
        upd.remove(name);
    } else {
        upd.insert(name.clone(), value);
    }
    if upd.is_empty() {
        e.updates.remove(&row);
    } else {
        e.updates.insert(row, upd);
    }
}

/// TableEditor.tsx:226-234 `onResetCell`: an added row's cell drops its value,
/// so the INSERT omits it and the DB default applies.
pub fn reset_cell(e: &mut PendingEdits, names: &[String], loaded: usize, row: usize, col: usize) {
    let Some(name) = names.get(col) else { return };
    if let Some(ins) = e.inserts.get_mut(row.saturating_sub(loaded)).filter(|_| row >= loaded) {
        ins.remove(name);
    }
}

/// TableEditor.tsx:236-242 `deleteRows`: mark loaded rows deleted, drop the
/// inserted ones among them.
pub fn delete_rows(e: &mut PendingEdits, rows: &[usize], loaded: usize) {
    let inserts_gone: BTreeSet<usize> = rows.iter().filter(|r| **r >= loaded).map(|r| r - loaded).collect();
    for r in rows.iter().filter(|r| **r < loaded) {
        e.deletes.insert(*r);
    }
    e.inserts =
        e.inserts.iter().enumerate().filter(|(i, _)| !inserts_gone.contains(i)).map(|(_, ins)| ins.clone()).collect();
}

/// TableEditor.tsx:308 `addRow`: a new empty row appended to the inserts.
pub fn add_row(e: &mut PendingEdits) {
    e.inserts.push(BTreeMap::new());
}

/// TableEditor.tsx:317-318 `restoreRows`: un-delete these rows.
pub fn restore_rows(e: &mut PendingEdits, rows: &[usize]) {
    for r in rows {
        e.deletes.remove(r);
    }
}

/// TableEditor.tsx:513 `rowState`: null, or `inserted` / `deleted` for the
/// grid's row styling.
pub fn row_state(e: &PendingEdits, row: usize, loaded: usize) -> Option<&'static str> {
    if row >= loaded {
        Some("inserted")
    } else if e.deletes.contains(&row) {
        Some("deleted")
    } else {
        None
    }
}

/// model.ts:147 `buildRowEdits`: the DML requests for `edits` of a page with
/// `columns` / `rows`, keyed by `primary_key`. Updates of rows also deleted
/// are skipped; deletes sort by row (model.ts:160).
pub fn build_row_edits(
    columns: &[String],
    rows: &[Vec<Option<String>>],
    primary_key: &[String],
    edits: &PendingEdits,
) -> Vec<ide_db::DbRowEdit> {
    let key_of = |row: usize| -> Vec<CellValue> {
        primary_key
            .iter()
            .map(|c| {
                let col = columns.iter().position(|n| n == c);
                CellValue { column: c.clone(), value: col.and_then(|i| rows.get(row)?.get(i).cloned().flatten()) }
            })
            .collect()
    };
    let mut out = Vec::new();
    for (row, changes) in &edits.updates {
        if edits.deletes.contains(row) || changes.is_empty() {
            continue;
        }
        out.push(ide_db::DbRowEdit::Update {
            key: key_of(*row),
            values: changes
                .iter()
                .map(|(column, value)| CellValue { column: column.clone(), value: value.clone() })
                .collect(),
        });
    }
    for row in &edits.deletes {
        out.push(ide_db::DbRowEdit::Delete { key: key_of(*row) });
    }
    for ins in &edits.inserts {
        out.push(ide_db::DbRowEdit::Insert {
            values: ins
                .iter()
                .map(|(column, value)| CellValue { column: column.clone(), value: value.clone() })
                .collect(),
        });
    }
    out
}

/// The pager's numbers, resultView.ts:484 `pageWindow` ("1-500 of 501+"):
/// first/last are one-based, `total` `None` while more rows may follow.
pub fn page_window(page: usize, page_size: u32, rows: usize, has_more: bool, total: Option<usize>) -> PageWindow {
    let offset = page * page_size as usize;
    let known = total.or(if has_more { None } else { Some(offset + rows) });
    PageWindow { first: if rows > 0 { offset + 1 } else { 0 }, last: offset + rows, total: known }
}

/// resultView.ts:484 `PageWindow`, the pager's display numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageWindow {
    /// One-based numbers of the first and last row shown (0 and 0 on an empty page).
    pub first: usize,
    pub last: usize,
    /// Rows of the whole query: known once counted or on reaching the end.
    pub total: Option<usize>,
}

/// TableEditor.tsx:45-57 view state, kept per table tab key while a tab that
/// is no longer kept alive mounts again (:59 `MAX_VIEW_STATES` LRU).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TableViewState {
    pub offset: u32,
    pub limit: u32,
    pub sort: Vec<SortKey>,
    /// The WHERE field while it is being edited (TableEditor.tsx:79 `filterText`).
    pub filter_text: String,
    /// The applied WHERE (TableEditor.tsx:80 `filter`).
    pub filter: String,
}

/// TableEditor.tsx:60-66: LRU-capped per-key view states.
#[derive(Default)]
pub struct TableViewStates {
    entries: Vec<(String, TableViewState)>,
}

impl TableViewStates {
    fn find(&self, key: &str) -> Option<usize> {
        self.entries.iter().position(|(k, _)| k == key)
    }

    /// The remembered state of `key`, moved to the back of the LRU.
    pub fn get(&mut self, key: &str) -> Option<&TableViewState> {
        let i = self.find(key)?;
        let entry = self.entries.remove(i);
        self.entries.push(entry);
        self.entries.last().map(|(_, s)| s)
    }

    /// TableEditor.tsx:62-66 `rememberViewState`: re-insert at the back,
    /// evicting the oldest past `MAX_VIEW_STATES`.
    pub fn remember(&mut self, key: &str, state: TableViewState) {
        if let Some(i) = self.find(key) {
            self.entries.remove(i);
        }
        self.entries.push((key.to_owned(), state));
        while self.entries.len() > MAX_VIEW_STATES {
            self.entries.remove(0);
        }
    }

    /// TableEditor.tsx:69 `_resetTableViewStates`, the test hook.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// TableEditor.tsx:169 `editable`: no catalog ref, a primary key, a writable
/// source, and a driver that can modify tables.
pub fn table_editable(catalog: Option<&str>, source: Option<&DataSource>) -> bool {
    catalog.is_none() && source.is_some_and(|s| !s.read_only && can_modify_table(s.driver))
}

/// TableEditor.tsx:478-487: why a loaded page is read-only. `Some(key)` is the
/// catalog case's None (catalog pages are never editable, TableEditor.tsx:131).
pub fn read_only_notice(
    catalog: Option<&str>,
    source: Option<&DataSource>,
    primary_key: usize,
) -> Option<&'static str> {
    if catalog.is_some() {
        return None;
    }
    match source.map(|s| s.driver) {
        Some(DbDriver::Jdbc) => Some("Use the query console to change JDBC data."),
        Some(DbDriver::Clickhouse) => Some("Use the query console to change ClickHouse data."),
        _ if primary_key == 0 => Some("Read-only: the table has no primary key to identify rows."),
        _ if source.is_some_and(|s| s.read_only) => Some("Read-only data source."),
        _ => None,
    }
}

/// Host calls, the store.ts `withConnection` subset the shell needs: connect
/// then run, on the host runtime; the caller owns the UI state.
pub mod host {
    use super::*;

    /// One page of a table's rows (TableEditor.tsx:130 `dbTablePage`); catalog
    /// pages read the explicit DuckDB catalog instead (:133 `dbCatalogTablePage`).
    #[allow(clippy::too_many_arguments)] // mirrors db_table_page's host command params
    pub async fn table_page(
        host: &Arc<Host>,
        catalog: Option<String>,
        id: String,
        schema: String,
        table: String,
        filter: Option<String>,
        sort: Vec<SortKey>,
        offset: u32,
        limit: u32,
    ) -> ide_core::IdeResult<TablePage> {
        let request = ipc::next_request_id();
        match catalog {
            None => {
                ide_host::ops::db::db_table_page(
                    host,
                    WindowRegistry::MAIN,
                    request,
                    id,
                    schema,
                    table,
                    filter,
                    sort,
                    offset,
                    limit,
                )
                .await
            }
            Some(catalog) => {
                ide_host::ops::db::db_catalog_table_page(
                    host,
                    WindowRegistry::MAIN,
                    request,
                    id,
                    catalog,
                    schema,
                    table,
                    filter,
                    sort,
                    offset,
                    limit,
                )
                .await
            }
        }
    }

    /// TableEditor.tsx:247 `dbApplyEdits`: submits the pending changes in one
    /// transaction; returns the rows changed.
    pub async fn apply_edits(
        host: &Arc<Host>,
        id: String,
        schema: String,
        table: String,
        edits: Vec<ide_db::DbRowEdit>,
    ) -> ide_core::IdeResult<f64> {
        ide_host::ops::db::db_apply_edits(host, WindowRegistry::MAIN, id, schema, table, edits).await
    }

    /// store.ts:1244 `loadGrants`: who may read or change the table
    /// (PostgreSQL and MySQL; empty elsewhere).
    pub async fn table_grants(
        host: &Arc<Host>,
        id: String,
        schema: String,
        table: String,
    ) -> ide_core::IdeResult<Vec<TableGrant>> {
        ide_host::ops::db::db_table_grants(host, WindowRegistry::MAIN, id, schema, table).await
    }

    /// The page's column metadata (TableEditor.tsx:166 `pk` / grid columns'
    /// `nullable`/`default`), already inside `TablePage`; a catalog page's
    /// details come through `db_catalog_table_details`.
    pub async fn catalog_table_details(
        host: &Arc<Host>,
        id: String,
        catalog: String,
        schema: String,
        table: String,
    ) -> ide_core::IdeResult<ide_db::TableDetails> {
        ide_host::ops::db::db_catalog_table_details(host, WindowRegistry::MAIN, id, catalog, schema, table).await
    }

    /// The Grants table's matrix over `db_table_grants` (ObjectDialogs.tsx:1248).
    pub async fn grant_matrix(
        host: &Arc<Host>,
        id: String,
        schema: String,
        table: String,
    ) -> ide_core::IdeResult<(Vec<String>, Vec<GrantRow>)> {
        let grants = table_grants(host, id, schema, table).await?;
        Ok(super::grant_matrix(&grants))
    }
}

/// The table data editor surface: the page's grid with its editing hook, the
/// pager and the pending edits, driven by the owner that renders it.
/// TableEditor.tsx:73 `TableEditor`, model-only here (thin render over
/// grid.rs's `CellEditor` lives with the surface's registration hunk).
#[derive(Clone, Debug)]
pub struct TableDataEditor {
    /// The source the editor runs against, TableEditor.tsx:74 `ref`.
    pub source: String,
    pub schema: String,
    pub table: String,
    pub catalog: Option<String>,
    /// TableEditor.tsx:75-81 view state.
    pub state: TableViewState,
    /// A successful page load clears the edits (TableEditor.tsx:147).
    pub page: Option<TablePageModel>,
    pub error: Option<String>,
    /// TableEditor.tsx:107 `edits`.
    pub edits: PendingEdits,
    /// A cancelled in-flight page load still holds its request id.
    loading: Option<ide_core::RequestId>,
}

impl TableDataEditor {
    pub fn new(source: &str, schema: &str, table: &str, catalog: Option<&str>, state: TableViewState) -> Self {
        Self {
            source: source.to_owned(),
            schema: schema.to_owned(),
            table: table.to_owned(),
            catalog: catalog.map(str::to_owned),
            state,
            page: None,
            error: None,
            edits: empty_edits(),
            loading: None,
        }
    }

    /// The page request parameters (TableEditor.tsx:117 `key`); `self` when
    /// the loaded page is current.
    pub fn current(&self) -> bool {
        self.loading.is_none()
    }

    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }

    pub fn request(&self) -> Option<ide_core::RequestId> {
        self.loading
    }

    /// Starts the page load on the host runtime; the caller detaches the
    /// returned future and applies the result through `loaded` / `failed`.
    pub fn fetch(&mut self) -> Option<ide_core::RequestId> {
        if self.loading.is_some() {
            return None;
        }
        let request = ipc::next_request_id();
        self.loading = Some(request);
        Some(request)
    }

    /// TableEditor.tsx:146-147: a page load's success state, edits cleared.
    pub fn loaded(&mut self, page: TablePage) {
        let names: Vec<String> = page.result.columns.iter().map(|c| c.name.clone()).collect();
        let primary_key: Vec<String> =
            page.details.columns.iter().filter(|c| c.primary_key).map(|c| c.name.clone()).collect();
        let loaded = page.result.rows.len();
        let has_more = page.result.has_more;
        self.page = Some(TablePageModel { names, primary_key, loaded, has_more, page });
        self.edits = empty_edits();
        self.error = None;
        self.loading = None;
    }

    /// TableEditor.tsx:149-154: a page load's error keeps the previous page.
    pub fn failed(&mut self, error: String) {
        self.error = Some(error);
        self.loading = None;
    }

    /// TableEditor.tsx:275-276: page moves; offset clamps at 0 backward.
    pub fn previous_page(&mut self) -> bool {
        let limit = self.state.limit.max(1);
        if self.state.offset == 0 {
            return false;
        }
        self.state.offset = self.state.offset.saturating_sub(limit);
        true
    }

    /// TableEditor.tsx:276, next page (`dbTablePage` asks limit+1 rows so
    /// `hasMore` decides whether one exists).
    pub fn next_page(&mut self) -> bool {
        if !self.page.as_ref().is_some_and(|p| p.has_more) {
            return false;
        }
        self.state.offset += self.state.limit.max(1);
        true
    }

    pub fn first_page(&mut self) -> bool {
        if self.state.offset == 0 {
            return false;
        }
        self.state.offset = 0;
        true
    }

    /// TableEditor.tsx:554: the page size select; back to the first page.
    pub fn set_limit(&mut self, limit: u32) -> bool {
        if limit == self.state.limit {
            return false;
        }
        self.state.limit = limit;
        self.state.offset = 0;
        true
    }

    /// TableEditor.tsx:450: the WHERE field's Enter, applied filter set,
    /// offset reset.
    pub fn apply_filter(&mut self) -> bool {
        let filter = self.state.filter_text.trim().to_owned();
        if filter == self.state.filter && self.state.offset == 0 {
            return false;
        }
        self.state.filter = filter;
        self.state.offset = 0;
        true
    }

    /// TableEditor.tsx:467-474: the ORDER BY field's Enter, `None` keeps the
    /// current sort (an invalid draft never applies).
    pub fn apply_order_by(&mut self, text: &str, columns: &[String]) -> bool {
        let Some(sort) = parse_order_by(text, columns) else { return false };
        if sort == self.state.sort {
            return false;
        }
        self.state.sort = sort;
        self.state.offset = 0;
        true
    }

    /// TableEditor.tsx:278-284 `onSort`: asc → desc → none on a column click.
    pub fn toggle_sort(&mut self, column: &str) -> bool {
        let cur = self.state.sort.iter().find(|k| k.column == column).cloned();
        let next = match cur {
            None => Some(SortKey { column: column.to_owned(), descending: false }),
            Some(k) if !k.descending => Some(SortKey { column: column.to_owned(), descending: true }),
            Some(_) => None,
        };
        let mut sort: Vec<SortKey> = self.state.sort.iter().filter(|k| k.column != column).cloned().collect();
        if let Some(k) = next {
            sort.insert(0, k);
        }
        if sort == self.state.sort {
            return false;
        }
        self.state.sort = sort;
        self.state.offset = 0;
        true
    }

    /// One cell's pending change (TableEditor.tsx:207 `onEdit`).
    pub fn edit_cell(&mut self, row: usize, col: usize, value: Option<String>) {
        let Some(page) = self.page.clone() else { return };
        let rows: Vec<Vec<Option<String>>> = page.page.result.rows.clone();
        apply_cell_edit(&mut self.edits, &page.names, &rows, page.loaded, row, col, value);
    }

    /// An added row's cell reset (TableEditor.tsx:226 `onResetCell`).
    pub fn reset_cell(&mut self, row: usize, col: usize) {
        let Some(loaded) = self.page.as_ref().map(|p| p.loaded) else { return };
        reset_cell(&mut self.edits, &self.page.as_ref().map(|p| p.names.clone()).unwrap_or_default(), loaded, row, col);
    }

    /// TableEditor.tsx:236 `deleteRows` over the selection's rows.
    pub fn delete_rows(&mut self, rows: &[usize]) {
        let Some(loaded) = self.page.as_ref().map(|p| p.loaded) else { return };
        delete_rows(&mut self.edits, rows, loaded);
    }

    /// TableEditor.tsx:301 `revert`: all pending changes discarded.
    pub fn revert(&mut self) {
        self.edits = empty_edits();
    }

    /// TableEditor.tsx:288 `dirty` / `handle.dirty`.
    pub fn dirty(&self) -> bool {
        has_edits(&self.edits)
    }

    /// Whether the editor may edit, TableEditor.tsx:169 + :287 `rowsEditable`
    /// (never while a page loads).
    pub fn rows_editable(&self, source: Option<&DataSource>) -> bool {
        !self.loading() && table_editable(self.catalog.as_deref(), source) && self.has_primary_key()
    }

    fn has_primary_key(&self) -> bool {
        self.page.as_ref().is_some_and(|p| !p.primary_key.is_empty())
    }

    /// The edits as DML requests for `db_apply_edits` (TableEditor.tsx:248
    /// `buildRowEdits`); empty when nothing is pending or the table is not
    /// editable.
    pub fn row_edits(&self, source: Option<&DataSource>) -> Vec<ide_db::DbRowEdit> {
        if !self.dirty() || !self.rows_editable(source) {
            return Vec::new();
        }
        let Some(page) = &self.page else { return Vec::new() };
        build_row_edits(&page.names, &page.page.result.rows, &page.primary_key, &self.edits)
    }

    /// The submit notification title, TableEditor.tsx:250
    /// `` `${ref.table}: ${n} row(s) changed` ``.
    pub fn changed_title(&self, n: f64, cx: &App) -> String {
        i18n::text_catalogs(cx).tx("{table}: {n} row(s) changed", &[("table", &self.table), ("n", &n.to_string())])
    }

    /// The error notification title, TableEditor.tsx:255.
    pub fn not_submitted_title(&self, cx: &App) -> String {
        i18n::text_catalogs(cx).tx("Changes were not submitted", &[])
    }

    /// The pager's numbers for the current page (TableEditor.tsx:352-358).
    pub fn page_window(&self) -> PageWindow {
        let limit = self.state.limit.max(1) as usize;
        let (rows, has_more) = match &self.page {
            Some(p) => (p.loaded, p.has_more),
            None => (0, false),
        };
        page_window(self.state.offset as usize / limit, self.state.limit.max(1), rows, has_more, None)
    }

    /// TableEditor.tsx:359 `singlePage`: the pager hides its range when one
    /// page holds everything.
    pub fn single_page(&self) -> bool {
        self.state.offset == 0 && !self.page.as_ref().is_some_and(|p| p.has_more)
    }

    /// The pager's range text (TableEditor.tsx:352-358 over `pageWindow`):
    /// "first-last of total" in the catalog's shape.
    pub fn page_window_text(&self, t: TxFn) -> String {
        if self.single_page() {
            return String::new();
        }
        let w = self.page_window();
        let total = w.total.map(|n| n.to_string()).unwrap_or_else(|| format!("{}+", w.last + 1));
        t(
            "{first}-{last} of {total}",
            &[("first", &w.first.to_string()), ("last", &w.last.to_string()), ("total", &total)],
        )
    }

    /// The grid's editing hook for this editor's pending state,
    /// Grid.tsx:393-405 `commit` semantics over grid.rs's `CellEditor`.
    pub fn cell_editor(&self) -> Option<CellEditor> {
        self.page.as_ref().map(|_| CellEditor::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_db::{ColumnInfo, ResultColumn, TableDetails};

    fn grant(grantee: &str, grantor: Option<&str>, privilege: &str, grantable: bool) -> TableGrant {
        TableGrant {
            grantee: grantee.into(),
            grantor: grantor.map(str::to_owned),
            privilege: privilege.into(),
            grantable,
        }
    }

    /// objects.ts:866 grantMatrix.test: one row per grantee+grantor, grantable
    /// OR'd per privilege, columns in PRIVILEGE_ORDER.
    #[test]
    fn grant_matrix_groups_by_grantee_and_grantor() {
        let (privileges, rows) = grant_matrix(&[
            grant("alice", Some("postgres"), "SELECT", false),
            grant("alice", Some("postgres"), "INSERT", true),
            grant("alice", Some("admin"), "SELECT", true),
            grant("bob", None, "DELETE HISTORY", true),
        ]);
        assert_eq!(privileges, vec!["SELECT", "INSERT", "DELETE HISTORY"]);
        assert_eq!(rows.len(), 3);
        let alice = rows.iter().find(|r| r.grantor.as_deref() == Some("postgres")).unwrap();
        assert!(!alice.privileges["SELECT"]);
        assert!(alice.privileges["INSERT"]);
        let bob = rows.iter().find(|r| r.grantee == "bob").unwrap();
        assert!(bob.privileges["DELETE HISTORY"]);
    }

    #[test]
    fn grant_matrix_grantable_or_joins_across_rows() {
        let (_, rows) =
            grant_matrix(&[grant("a", Some("g1"), "SELECT", false), grant("a", Some("g1"), "SELECT", true)]);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].privileges["SELECT"]);
    }

    /// model.ts:201/206 formatOrderBy + parseOrderBy round trips, names
    /// matched case-insensitively, unknown columns rejected.
    #[test]
    fn order_by_round_trips() {
        let cols = vec!["id".to_string(), "Name".to_string()];
        let sort = parse_order_by("name desc, \"id\"", &cols).unwrap();
        assert_eq!(
            sort,
            vec![
                SortKey { column: "Name".into(), descending: true },
                SortKey { column: "id".into(), descending: false }
            ]
        );
        assert_eq!(format_order_by(&sort), "Name DESC, id");
        assert!(parse_order_by("name desc, nope", &cols).is_none());
        assert_eq!(parse_order_by("", &cols), Some(vec![]));
    }

    fn page(names: &[&str], pk: &[&str], rows: Vec<Vec<Option<String>>>, has_more: bool) -> TablePageModel {
        let columns: Vec<ColumnInfo> = names
            .iter()
            .map(|n| ColumnInfo {
                name: (*n).into(),
                data_type: "TEXT".into(),
                nullable: true,
                default: None,
                primary_key: pk.contains(n),
                comment: None,
            })
            .collect();
        TablePageModel {
            names: names.iter().map(|n| n.to_string()).collect(),
            primary_key: pk.iter().map(|n| n.to_string()).collect(),
            loaded: rows.len(),
            has_more,
            page: TablePage {
                result: ide_db::QueryResult {
                    statement: String::new(),
                    columns: names
                        .iter()
                        .map(|n| ResultColumn { name: (*n).into(), type_name: "TEXT".into() })
                        .collect(),
                    rows,
                    affected: None,
                    has_more,
                    elapsed_ms: 0.0,
                    execution_ms: 0.0,
                    truncated: Vec::new(),
                },
                details: TableDetails { columns, ..Default::default() },
                offset: 0.0,
            },
        }
    }

    fn loaded_editor() -> TableDataEditor {
        let mut e = TableDataEditor::new("s1", "main", "users", None, TableViewState::default());
        e.loaded(
            page(
                &["id", "name"],
                &["id"],
                vec![vec![Some("1".into()), Some("alice".into())], vec![Some("2".into()), Some("bob".into())]],
                false,
            )
            .page,
        );
        e
    }

    /// TableEditor.tsx:207-224: a changed cell tracks, the loaded value
    /// drops the change, inserted rows edit their own map.
    #[test]
    fn cell_edits_track_and_revert_to_loaded_value() {
        let mut e = loaded_editor();
        e.edit_cell(0, 1, Some("ALICE".into()));
        assert_eq!(e.edits.updates[&0]["name"], Some("ALICE".to_string()));
        e.edit_cell(0, 1, Some("alice".into()));
        assert!(!e.edits.updates.contains_key(&0));
        e.state.limit = 10;
        e.edit_cell(9, 0, Some("x".into())); // past the loaded rows: ignored
        assert_eq!(e.row_edits(None), vec![]);
    }

    #[test]
    fn reset_cell_drops_an_inserted_cells_value() {
        let mut e = loaded_editor();
        add_row(&mut e.edits);
        let (names, rows, loaded) = {
            let p = e.page.as_ref().unwrap();
            (p.names.clone(), p.page.result.rows.clone(), p.loaded)
        };
        apply_cell_edit(&mut e.edits, &names, &rows, loaded, 2, 1, Some("n".into()));
        reset_cell(&mut e.edits, &names, loaded, 2, 1);
        assert!(e.edits.inserts[0].is_empty());
    }

    /// model.ts:147 buildRowEdits: update, deletes sorted by row, inserts
    /// last; a deleted row's update is skipped.
    #[test]
    fn build_row_edits_orders_dml_and_skips_deleted_updates() {
        let mut e = loaded_editor();
        e.edit_cell(1, 1, Some("BOB".into()));
        e.edit_cell(0, 1, Some("ALICE".into()));
        delete_rows(&mut e.edits, &[0], 2);
        add_row(&mut e.edits);
        let source = DataSource { read_only: false, driver: DbDriver::Sqlite, ..Default::default() };
        let edits = e.row_edits(Some(&source));
        assert_eq!(
            edits,
            vec![
                ide_db::DbRowEdit::Update {
                    key: vec![CellValue { column: "id".into(), value: Some("2".into()) }],
                    values: vec![CellValue { column: "name".into(), value: Some("BOB".into()) }],
                },
                ide_db::DbRowEdit::Delete { key: vec![CellValue { column: "id".into(), value: Some("1".into()) }] },
                ide_db::DbRowEdit::Insert { values: vec![] },
            ]
        );
    }

    /// model.ts:131/136 rowsHaveEdits + revertRows (Revert Selected).
    #[test]
    fn rows_have_edits_and_revert_rows() {
        let mut e = loaded_editor();
        add_row(&mut e.edits);
        e.edit_cell(0, 0, Some("9".into()));
        delete_rows(&mut e.edits, &[1], 2);
        assert!(rows_have_edits(&e.edits, &[0], 2));
        assert!(rows_have_edits(&e.edits, &[1], 2));
        assert!(rows_have_edits(&e.edits, &[2], 2));
        assert!(!rows_have_edits(&e.edits, &[3], 2));
        let reverted = revert_rows(&e.edits, &[0, 2], 2);
        assert!(!reverted.updates.contains_key(&0));
        assert!(reverted.deletes.contains(&1));
        assert!(reverted.inserts.is_empty());
    }

    /// TableEditor.tsx:275-284 paging and sort toggles.
    #[test]
    fn paging_moves_and_clamps() {
        let mut e = loaded_editor();
        e.state.limit = 2;
        e.state.offset = 4;
        assert!(e.previous_page());
        assert_eq!(e.state.offset, 2);
        assert!(e.first_page());
        assert_eq!(e.state.offset, 0);
        assert!(!e.previous_page());
        e.page.as_mut().unwrap().has_more = true;
        assert!(e.next_page());
        assert_eq!(e.state.offset, 2);
    }

    /// TableEditor.tsx:278-284: asc → desc → none, additive keeps the rest.
    #[test]
    fn sort_toggles_then_clears() {
        let mut e = loaded_editor();
        assert!(e.toggle_sort("name"));
        assert_eq!(e.state.sort, vec![SortKey { column: "name".into(), descending: false }]);
        assert!(e.toggle_sort("id"));
        assert_eq!(
            e.state.sort,
            vec![
                SortKey { column: "id".into(), descending: false },
                SortKey { column: "name".into(), descending: false }
            ]
        );
        assert!(e.toggle_sort("id"));
        assert!(e.state.sort[0].descending);
        assert!(e.toggle_sort("id"));
        assert_eq!(e.state.sort, vec![SortKey { column: "name".into(), descending: false }]);
    }

    /// resultView.ts:484 pageWindow: "1-2 of 2" known at the end, `501+`
    /// while more follow, 0/0 on an empty page.
    #[test]
    fn page_window_numbers() {
        assert_eq!(page_window(0, 500, 2, false, None), PageWindow { first: 1, last: 2, total: Some(2) });
        assert_eq!(page_window(1, 500, 500, true, None).total, None);
        assert_eq!(page_window(0, 500, 0, false, None), PageWindow { first: 0, last: 0, total: Some(0) });
        assert_eq!(page_window(1, 500, 10, false, None), PageWindow { first: 501, last: 510, total: Some(510) });
    }

    /// TableEditor.tsx:62-66: the LRU caps at MAX_VIEW_STATES, newest kept.
    #[test]
    fn view_states_lru_evicts_oldest() {
        let mut states = TableViewStates::default();
        for i in 0..MAX_VIEW_STATES + 5 {
            states.remember(&format!("k{i}"), TableViewState { offset: i as u32, ..Default::default() });
        }
        assert!(states.get("k0").is_none());
        assert!(states.get("k4").is_none());
        assert_eq!(states.get("k5").unwrap().offset, 5);
        assert!(states.get("k104").is_some());
        states.clear();
        assert!(states.get("k104").is_none());
    }

    /// TableEditor.tsx:169/478-487: editable gates on driver, read-only and
    /// the primary key; the notice picks the driver-specific text.
    #[test]
    fn editable_gates_and_notice() {
        let sqlite = DataSource { read_only: false, driver: DbDriver::Sqlite, ..Default::default() };
        let jdbc = DataSource { read_only: false, driver: DbDriver::Jdbc, ..Default::default() };
        let ro = DataSource { read_only: true, driver: DbDriver::Sqlite, ..Default::default() };
        assert!(table_editable(None, Some(&sqlite)));
        assert!(!table_editable(Some("cat"), Some(&sqlite)));
        assert!(!table_editable(None, Some(&jdbc)));
        assert!(!table_editable(None, None));
        let mut e = loaded_editor();
        assert!(e.rows_editable(Some(&sqlite)));
        assert!(!e.rows_editable(Some(&jdbc)));
        assert!(!e.rows_editable(Some(&ro)));
        e.page.as_mut().unwrap().primary_key.clear();
        assert!(!e.rows_editable(Some(&sqlite)));
        assert_eq!(read_only_notice(None, Some(&jdbc), 1), Some("Use the query console to change JDBC data."));
        assert_eq!(
            read_only_notice(
                None,
                Some(&DataSource { read_only: false, driver: DbDriver::Clickhouse, ..Default::default() }),
                1
            ),
            Some("Use the query console to change ClickHouse data.")
        );
        assert_eq!(
            read_only_notice(None, Some(&ro), 0),
            Some("Read-only: the table has no primary key to identify rows.")
        );
        assert_eq!(read_only_notice(None, Some(&ro), 1), Some("Read-only data source."));
        assert_eq!(read_only_notice(None, Some(&sqlite), 1), None);
        assert_eq!(read_only_notice(Some("cat"), Some(&sqlite), 0), None);
    }

    /// csv.ts toCsv: RFC 4180 quoting - comma, quote, CR/LF force quotes,
    /// inner quotes double, NULL copies empty.
    #[test]
    fn csv_field_quotes_and_escapes() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field(""), "");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("line\nbreak"), "\"line\nbreak\"");
    }

    /// Copy Rows as CSV over a loaded page: the header row, then the rows,
    /// SQL NULL as an empty field.
    #[test]
    fn page_as_csv_writes_header_and_null_rows() {
        let csv = page_as_csv(
            &["id".into(), "note".into()],
            &[vec![Some("1".into()), None], vec![Some("2".into()), Some("a,b".into())]],
        );
        assert_eq!(csv, "id,note,\n1,,\n2,\"a,b\",\n");
    }

    /// TableEditor.tsx:146/149: a load clears the edits and error, a failure
    /// keeps the previous page.
    #[test]
    fn load_and_error_states() {
        let mut e = loaded_editor();
        e.edit_cell(0, 1, Some("x".into()));
        e.loaded(page(&["id"], &["id"], vec![vec![Some("1".into())]], false).page);
        assert!(e.edits.updates.is_empty());
        assert!(e.error.is_none());
        e.failed("boom".into());
        assert_eq!(e.error.as_deref(), Some("boom"));
        assert!(e.page.is_some());
        e.loaded(page(&["id"], &["id"], vec![], true).page);
        assert!(!e.single_page());
    }
}
