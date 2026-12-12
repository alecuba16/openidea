//! Catalog objects: `db_databases`, `db_create_database`, `db_drop_database`
//! and `db_object_ddl` (store.ts:1972/:1988/:2464, ops/db.rs:273/:286/:299/
//! :407), plus the SQL fragments the create/drop dialogs preview
//! (objects.ts:204/:240), the identifier quoting they use (objects.ts:17-33)
//! and the node helpers that pick what Go to DDL reads (nodes.ts:102/:118).
//! Host ops hop through the host runtime; every write path gates on the
//! project's trust like the rest of the shell (`trust = trusted`,
//! ops/db.rs:272/:285).

use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{
    AnyElement, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_kit::{App, AppContext, ClickEvent, StatefulInteractiveElement};
use ide_core::{IpcBytes, IpcPath};
use ide_db::{DbDriver, DbObjectKind};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use ide_host::ops::db as db_ops;
use ide_host::ops::fs::fs_create_file_bytes;
use std::path::PathBuf;
use std::sync::Arc;

/// PostgreSQL 13 added `drop database … with (force)`
/// (ObjectDialogs.tsx:388 `PG_FORCE_DROP`).
const PG_FORCE_DROP: u32 = 130_000;

/// RESERVED of objects.ts:26-37: names `ident` quotes even when they look plain.
const RESERVED: &[&str] = &[
    "ALL",
    "AND",
    "AS",
    "ASC",
    "BETWEEN",
    "BY",
    "CASE",
    "CHECK",
    "COLUMN",
    "CONSTRAINT",
    "CREATE",
    "CROSS",
    "DEFAULT",
    "DELETE",
    "DESC",
    "DISTINCT",
    "DROP",
    "ELSE",
    "END",
    "EXISTS",
    "FOREIGN",
    "FROM",
    "FULL",
    "GROUP",
    "HAVING",
    "IN",
    "INDEX",
    "INNER",
    "INSERT",
    "INTO",
    "IS",
    "JOIN",
    "KEY",
    "LEFT",
    "LIKE",
    "LIMIT",
    "NOT",
    "NULL",
    "OFFSET",
    "ON",
    "OR",
    "ORDER",
    "OUTER",
    "PRIMARY",
    "REFERENCES",
    "RIGHT",
    "SELECT",
    "SET",
    "TABLE",
    "THEN",
    "TO",
    "UNION",
    "UNIQUE",
    "UPDATE",
    "USER",
    "USING",
    "VALUES",
    "VIEW",
    "WHEN",
    "WHERE",
    "WITH",
];

/// quoteIdent of objects.ts:6-13: driver delimiters, escaped by doubling
/// (backslash on ClickHouse, backtick on MySQL, `]` on SQL Server).
fn quote_ident(driver: DbDriver, name: &str) -> String {
    match driver {
        DbDriver::Clickhouse => {
            let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{escaped}\"")
        }
        DbDriver::Mysql => {
            let escaped = name.replace('`', "``");
            format!("`{escaped}`")
        }
        DbDriver::SqlServer => {
            let escaped = name.replace(']', "]]");
            format!("[{escaped}]")
        }
        _ => {
            let escaped = name.replace('"', "\"\"");
            format!("\"{escaped}\"")
        }
    }
}

/// ident of objects.ts:17-24: quotes only when needed (lower-case plain
/// words on PostgreSQL, UPPER-case on Oracle/Snowflake, `RESERVED` always).
fn ident(driver: DbDriver, name: &str) -> String {
    let plain = match driver {
        DbDriver::Postgres => {
            let mut chars = name.chars();
            matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c == '_')
                && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '$')
        }
        DbDriver::Oracle | DbDriver::Snowflake => {
            let mut chars = name.chars();
            matches!(chars.next(), Some(c) if c.is_ascii_uppercase() || c == '_')
                && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_' || c == '$')
        }
        DbDriver::Clickhouse => {
            let mut chars = name.chars();
            matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        _ => {
            let mut chars = name.chars();
            matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        }
    };
    let upper = name.to_ascii_uppercase();
    if plain && !RESERVED.contains(&upper.as_str()) { name.to_owned() } else { quote_ident(driver, name) }
}

/// A literal (objects.ts:190), for PostgreSQL `encoding`.
fn literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Options of New › Database (objects.ts:198 CreateOptions); empty ones are
/// left to the server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreateOptions {
    pub owner: String,
    pub template: String,
    pub encoding: String,
    pub tablespace: String,
    pub collation: String,
}

/// createDatabaseSql of objects.ts:204: PostgreSQL adds owner/template/
/// encoding/tablespace, SQL Server a collation.
pub fn create_database_sql(driver: DbDriver, name: &str, opts: &CreateOptions) -> String {
    let mut clauses: Vec<String> = Vec::new();
    let add = |clauses: &mut Vec<String>, keyword: &str, value: &str, quoted: bool| {
        let value = value.trim();
        if value.is_empty() {
            return;
        }
        let rendered = if quoted { literal(value) } else { ident(driver, value) };
        clauses.push(format!("{keyword} {rendered}"));
    };
    match driver {
        DbDriver::Postgres => {
            add(&mut clauses, "owner", &opts.owner, false);
            add(&mut clauses, "template", &opts.template, false);
            add(&mut clauses, "encoding", &opts.encoding, true);
            add(&mut clauses, "tablespace", &opts.tablespace, false);
        }
        DbDriver::SqlServer => add(&mut clauses, "collate", &opts.collation, false),
        _ => {}
    }
    let suffix = clauses.iter().map(|c| format!(" {c}")).collect::<String>();
    format!("create database {}{};", ident(driver, name), suffix)
}

/// templateOf of objects.ts:223: the database the server copies — the chosen
/// template on PostgreSQL, `model` on SQL Server.
pub fn template_of(driver: DbDriver, opts: &CreateOptions) -> String {
    if driver == DbDriver::SqlServer {
        "model".into()
    } else {
        let t = opts.template.trim();
        if t.is_empty() { "template1".to_string() } else { t.to_owned() }
    }
}

/// dropDatabaseSql of objects.ts:240: `force` ends the sessions of other
/// clients first (`with (force)` on PostgreSQL 13+, single-user mode batch on
/// SQL Server).
pub fn drop_database_sql(driver: DbDriver, name: &str, force: bool) -> String {
    let db = ident(driver, name);
    if driver == DbDriver::SqlServer && force {
        return format!("alter database {db} set single_user with rollback immediate;\ndrop database {db};");
    }
    let suffix = if force && driver == DbDriver::Postgres { " with (force)" } else { "" };
    format!("drop database {db}{suffix};")
}

/// The confirmed databases `databases[completed..]`, each with its
/// statement (ObjectDialogs.tsx:417 `plan` after #8857): exactly the
/// confirmed set, the unconfirmed ones left alone, in confirmation order.
pub fn drop_plan(driver: DbDriver, databases: &[String], completed: usize, force: bool) -> Vec<(String, String)> {
    databases[completed..]
        .iter()
        .map(|database| (database.clone(), drop_database_sql(driver, database, force)))
        .collect()
}

/// The Rust-side data-source (driver + read-only) view the tree nodes give
/// the dialogs, `driverOf`/`readOnly` of the store.
#[derive(Clone, Debug)]
pub struct SourceView {
    pub driver: DbDriver,
    pub read_only: bool,
}

/// store.ts:1065 `createsDatabases`: PostgreSQL, SQL Server and Snowflake
/// data sources create server databases (Snowflake only shows them).
pub fn creates_databases(source: &SourceView) -> bool {
    matches!(source.driver, DbDriver::Postgres | DbDriver::SqlServer | DbDriver::Snowflake)
}

/// The ops of this slice, `fetch`-shaped over the host runtime. Trust gating
/// is the ops' own (`#[command(trust = trusted)]` on every one); an untrusted
/// project gets the Restricted Mode error, exactly the TS call path.
pub mod ops {
    use super::*;

    /// `db_databases` (loadDatabases, store.ts:1092).
    pub async fn databases(host: &Arc<Host>, id: String) -> ide_core::IdeResult<ide_db::Databases> {
        db_ops::db_databases(host, WindowRegistry::MAIN, id).await
    }

    /// `db_create_database` (createDatabase, store.ts:1972).
    pub async fn create_database(
        host: &Arc<Host>,
        id: String,
        template: String,
        statement: String,
    ) -> ide_core::IdeResult<()> {
        db_ops::db_create_database(host, WindowRegistry::MAIN, id, template, statement).await
    }

    /// `db_drop_database` (dropDatabase, store.ts:1988).
    pub async fn drop_database(
        host: &Arc<Host>,
        id: String,
        database: String,
        statement: String,
    ) -> ide_core::IdeResult<()> {
        db_ops::db_drop_database(host, WindowRegistry::MAIN, id, database, statement).await
    }

    /// The confirmed plan in order, stopping at the first failure
    /// (`dropDatabases`, store.ts:2009 after #8857): how many dropped plus
    /// the first failure with its database. The host op disconnects each
    /// target first, exactly like the TS loop.
    pub async fn drop_databases(
        host: &Arc<Host>,
        id: String,
        plan: Vec<(String, String)>,
    ) -> (usize, Option<(String, ide_core::IdeError)>) {
        let mut dropped = 0;
        for (database, statement) in plan {
            if let Err(e) = drop_database(host, id.clone(), database.clone(), statement).await {
                return (dropped, Some((database, e)));
            }
            dropped += 1;
        }
        (dropped, None)
    }

    /// `db_ddl` (openDdl, store.ts:2059 over `commands.dbDdl`): a table or
    /// view's DDL. `db_object_ddl` covers the schema objects below.
    pub async fn table_ddl(host: &Arc<Host>, id: String, schema: String, table: String) -> ide_core::IdeResult<String> {
        db_ops::db_ddl(host, WindowRegistry::MAIN, id, schema, table).await
    }

    /// `db_object_ddl` (openObjectDdl, store.ts:2464): a routine, trigger or
    /// sequence's definition.
    pub async fn object_ddl(
        host: &Arc<Host>,
        id: String,
        schema: String,
        kind: DbObjectKind,
        name: String,
    ) -> ide_core::IdeResult<String> {
        db_ops::db_object_ddl(host, WindowRegistry::MAIN, id, schema, kind, name).await
    }

    /// `dbServerVersion`, the drop dialog's force check (ObjectDialogs.tsx:400);
    /// the internal `server_version` (ops/db.rs:868) is not in the `db` domain.
    pub async fn server_version(host: &Arc<Host>, id: String) -> ide_core::IdeResult<u32> {
        db_ops::server_version(host, WindowRegistry::MAIN, &id).await
    }

    /// The generated DDL file write (store.ts:2027 `writeDdl` over
    /// `dbExportFile`; the shell writes through `fs_create_file_bytes`, the
    /// host's plain file write, so no desktop-only op is needed).
    pub async fn write_ddl(host: &Arc<Host>, path: PathBuf, text: String) -> ide_core::IdeResult<()> {
        fs_create_file_bytes(host, WindowRegistry::MAIN, path, IpcBytes(text.into_bytes())).await
    }
}

/// DDL laid out like IDEA's (readableDdl, store.ts:2039): SQLite runs the
/// text through `formatted` (sql/format.ts) first — that formatter has no
/// Rust port yet, so the text passes through until it lands.
pub fn readable_ddl(text: &str, driver: DbDriver) -> String {
    let _ = driver;
    text.to_owned()
}

/// openDdl's file name (store.ts:2071): `<schema>.<name>.sql` next to the
/// console, characters outside `[\w.-]` replaced with `_` (lossy on purpose,
/// `ddlFiles` keeps the real triple — store.ts:245).
pub fn ddl_file_name(schema: &str, name: &str) -> String {
    let safe = |s: &str| {
        s.chars()
            .map(|c| if c.is_alphanumeric() || c == '_' || c == '.' || c == '-' { c } else { '_' })
            .collect::<String>()
    };
    format!("{}.{}.sql", safe(schema), safe(name))
}

/// `openDdl`'s path: the console's directory with the DDL file name
/// (store.ts:2072: `console.replace(/[^\\/]*$/, …)`).
pub fn ddl_path(console: &IpcPath, schema: &str, name: &str) -> PathBuf {
    let file = console.clone().into_path_buf();
    file.with_file_name(ddl_file_name(schema, name))
}

/// What a DDL/definition outcome tells the pane; both close the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectDialogEvent {
    /// The statement ran (Create/OK): the pane refreshes the tree.
    Confirmed,
    /// Cancel / Escape / a failed run.
    Closed,
}

impl EventEmitter<ObjectDialogEvent> for ObjectDialog {}

/// New › Database (ObjectDialogs.tsx:307 `CreateDialog` with
/// `what === "database"`): name, the driver's option fields, a live SQL
/// preview; OK runs `create_database` and closes only on success
/// (`createDatabase`, store.ts:1972 — disconnect the template, run, refresh).
pub struct ObjectDialog {
    theme: IslandsTheme,
    /// What the dialog is: New Database, Drop Database, or a DDL/definition
    /// viewer (Go to DDL's landing).
    kind: DialogKind,
    /// The data source id the statement runs on (`driverOf`, ObjectDialogs.tsx:120).
    id: String,
    /// The confirmed databases (drop) — `splitTarget` already applied, the
    /// set the tree confirmed (#8857), never a row the selection may have
    /// moved off since.
    databases: Vec<String>,
    /// `databases[completed..]`: the ones still to drop after a partial
    /// run (the dialog offers them again, `completed` counting from the
    /// plan's start).
    completed: usize,
    /// The first failure of the last run with its database, shown in the
    /// dialog until the next attempt (the TS error notification's stand-in
    /// for the shell, which has no notification surface).
    failure: Option<(String, ide_core::IdeError)>,
    source: SourceView,
    name: String,
    opts: CreateOptions,
    /// The drop dialog's force checkbox (PostgreSQL 13+ / SQL Server).
    force: bool,
    server_version: Option<u32>,
    busy: bool,
    name_input: Entity<InputState>,
    template_select: Entity<SelectState<Vec<String>>>,
    focus_handle: FocusHandle,
}

/// The dialog kinds this slice owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogKind {
    /// "New Database" (treeMenu.ts:343 `db.newDatabase`).
    CreateDatabase,
    /// "Confirm Drop" (treeActions.ts:510 `db.drop` on a database node).
    DropDatabase,
}

impl ObjectDialog {
    /// The New Database dialog (`CreateDialog`, ObjectDialogs.tsx:307).
    pub fn new_database(id: &str, source: SourceView, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new(DialogKind::CreateDatabase, id, Vec::new(), source, window, cx)
    }

    /// The Drop Database dialog (ObjectDialogs.tsx:392 `DropDatabaseDialog`):
    /// `databases` is the confirmed set (#8857).
    pub fn drop_database(
        id: &str,
        databases: Vec<String>,
        source: SourceView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(DialogKind::DropDatabase, id, databases, source, window, cx)
    }

    fn new(
        kind: DialogKind,
        id: &str,
        databases: Vec<String>,
        source: SourceView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tx = i18n::text_catalogs(cx);
        let name_placeholder = tx.tx("Name", &[]);
        let templates: Vec<String> =
            [tx.tx("Server default", &[]), "template0".to_string(), "template1".to_string()].into();
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder(name_placeholder));
        let server_default = templates[0].clone();
        // TEMPLATES (ObjectDialogs.tsx:290): the server default, template0, template1.
        let template_select = cx.new(|cx| {
            let mut state = SelectState::new(templates, Some(gpui_kit::base::IndexPath::default().row(0)), window, cx);
            state.set_selected_value(&server_default, window, cx);
            state
        });
        cx.subscribe(&template_select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                // The empty template is the server default (templateOf's `""`).
                this.opts.template = match value.as_str() {
                    "template0" => "template0".to_string(),
                    "template1" => "template1".to_string(),
                    _ => String::new(),
                };
                cx.notify();
            }
        })
        .detach();
        let dialog = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            kind,
            id: id.to_owned(),
            databases,
            completed: 0,
            failure: None,
            source: source.clone(),
            name: String::new(),
            opts: CreateOptions::default(),
            force: false,
            server_version: None,
            busy: false,
            name_input,
            template_select,
            focus_handle: cx.focus_handle(),
        };
        // The drop dialog reads the PostgreSQL version for the force checkbox
        // (ObjectDialogs.tsx:397-407); failures leave it hidden, like TS.
        if dialog.kind == DialogKind::DropDatabase && source.driver == DbDriver::Postgres {
            let host = ipc::host(cx);
            let runtime = host.runtime.clone();
            let target = dialog.id.clone();
            cx.spawn(async move |this, cx| {
                let version = runtime
                    .spawn(async move { ops::server_version(&host, target).await })
                    .await
                    .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
                this.update(cx, |dialog, cx| {
                    if let Ok(version) = version {
                        dialog.server_version = Some(version);
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        dialog
    }

    /// The SQL preview (SqlPreview, ObjectDialogs.tsx:82): the pending
    /// plan's statements joined by newlines (#8857).
    fn sql(&self) -> String {
        match self.kind {
            DialogKind::CreateDatabase => {
                let name = self.name.trim();
                create_database_sql(self.source.driver, if name.is_empty() { "<name>" } else { name }, &self.opts)
            }
            DialogKind::DropDatabase => {
                self.pending().iter().map(|(_, sql)| sql.as_str()).collect::<Vec<_>>().join("\n")
            }
        }
    }

    /// Each pending database with its statement (ObjectDialogs.tsx:417
    /// `plan` after #8857).
    fn pending(&self) -> Vec<(String, String)> {
        drop_plan(self.source.driver, &self.databases, self.completed, self.force && self.can_force())
    }

    /// The confirmed databases still pending, comma-joined for the dialog
    /// lead (`pending.join(", ")`, ObjectDialogs.tsx:430).
    fn pending_names(&self) -> String {
        self.databases[self.completed..].join(", ")
    }

    /// canForce (ObjectDialogs.tsx:409): SQL Server always, PostgreSQL from 13.
    fn can_force(&self) -> bool {
        self.source.driver == DbDriver::SqlServer || self.server_version.unwrap_or(0) >= PG_FORCE_DROP
    }

    /// OK: create runs `create_database` (store.ts:1972 — the template is
    /// disconnected first by the host op), drop runs the confirmed plan in
    /// order, stopping at the first failure (`dropDatabases`, store.ts:2009
    /// after #8857: every earlier database is dropped, the failed and the
    /// untried stay pending); both close only on a full success.
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let statement = self.sql();
        let (template, plan) = match self.kind {
            DialogKind::CreateDatabase => (template_of(self.source.driver, &self.opts), Vec::new()),
            DialogKind::DropDatabase => (String::new(), self.pending()),
        };
        self.busy = true;
        cx.notify();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let id = self.id.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    match template.is_empty() {
                        false => ops::create_database(&host, id, template, statement).await.map(|_| (0, None)),
                        true => Ok(ops::drop_databases(&host, id, plan).await),
                    }
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |dialog, cx| {
                dialog.busy = false;
                match result {
                    Ok((dropped, None)) if dropped == dialog.databases.len() - dialog.completed => {
                        cx.emit(ObjectDialogEvent::Confirmed);
                    }
                    Ok((dropped, failure)) => {
                        // A partial drop offers the rest again; the failed
                        // database names the error (the TS notification's
                        // title, which the shell has no surface for).
                        dialog.completed += dropped;
                        dialog.failure = failure;
                    }
                    Err(_) => {
                        // A failed create keeps the dialog open
                        // (createDatabase's false).
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The dialog's Cancel/OK row, Dialog's `buttons` (ObjectDialogs.tsx:331/
    /// :421): Cancel role=cancel, OK role=default disabled while busy or
    /// (create) without a name.
    fn button(
        &self,
        id: &'static str,
        label: String,
        primary: bool,
        disabled: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            // Disabled: out of the tab ring, click skipped (tab_index −1).
            .tab_index(if disabled { -1 } else { 0 })
            .h(px(26.0))
            .px(px(IslandsTheme::SPACING.two))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .text_color(if primary { theme.island() } else { theme.ink_secondary() })
            .when(disabled, |b| b.opacity(0.5))
            .when(primary, |b| b.bg(theme.accent()).focus_visible(|s| s.border_1().border_color(theme.focus_ring())))
            .when(!primary && !disabled, |b| {
                b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            })
            .on_click(move |event: &ClickEvent, window, cx| on_click(event, window, cx))
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .into_any_element()
    }

    /// One form row: label left, field right (ObjectDialogs.tsx's `form`
    /// grid — `formLabel` + field pairs).
    fn field_row(label: String, field: AnyElement) -> impl IntoElement {
        div()
            .id("db-object-field")
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .child(div().id("db-object-field-label").w(px(110.0)).flex_none().child(Label::new(label)))
            .child(field)
    }
}

impl Render for ObjectDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let title = tx.tx(
            match self.kind {
                DialogKind::CreateDatabase => "New Database",
                DialogKind::DropDatabase => "Confirm Drop",
            },
            &[],
        );
        let ok_disabled = self.busy || matches!(self.kind, DialogKind::CreateDatabase if self.name.trim().is_empty());

        let mut body = div().id("db-object-body").flex().flex_col().gap(px(IslandsTheme::SPACING.one));

        match self.kind {
            DialogKind::CreateDatabase => {
                let mut rows = vec![Self::field_row(
                    tx.tx("Name:", &[]),
                    Input::new(&self.name_input).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
                )];
                if self.source.driver == DbDriver::Postgres {
                    rows.push(Self::field_row(
                        tx.tx("Owner:", &[]),
                        Label::new(tx.tx("Server default", &[])).into_any_element(),
                    ));
                    rows.push(Self::field_row(
                        tx.tx("Template:", &[]),
                        Select::new(&self.template_select).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
                    ));
                }
                body = body.children(rows);
                // The create dialog's SQL preview (SqlPreview, ObjectDialogs.tsx:82).
                body = body.child(
                    div()
                        .id("db-object-sql-preview")
                        .role(Role::Code)
                        .aria_label(tx.tx("New Database", &[]))
                        .p(px(IslandsTheme::SPACING.two))
                        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                        .bg(theme.palette.bg_tree_hover)
                        .child(
                            Label::new(self.sql())
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_code))
                                .text_color(theme.ink_secondary()),
                        ),
                );
            }
            DialogKind::DropDatabase => {
                let count = self.databases.len() - self.completed;
                let names = self.pending_names();
                let lead = if count == 1 {
                    tx.tx("Drop database", &[])
                } else {
                    tx.tx("Drop {count} databases:", &[("count", &count.to_string())])
                };
                let hint = if count == 1 {
                    tx.tx("The IDE closes its own connections to the database first.", &[])
                } else {
                    tx.tx("The IDE closes its own connections to each database first.", &[])
                };
                let failure = self.failure.clone();
                body = body
                    .child(
                        div()
                            .id("db-object-drop-lead")
                            .flex()
                            .flex_wrap()
                            .gap(px(IslandsTheme::SPACING.half))
                            .child(Label::new(lead))
                            .child(Label::new(names).font_weight(gpui_kit::FontWeight::BOLD))
                            .child(Label::new(tx.tx("? This cannot be undone.", &[]))),
                    )
                    .child(Label::new(hint));
                if let Some((database, error)) = failure {
                    body = body.child(
                        div()
                            .id("db-object-drop-failure")
                            .p(px(IslandsTheme::SPACING.two))
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .bg(theme.palette.bg_tree_hover)
                            .child(
                                Label::new(format!(
                                    "{}: {}",
                                    tx.tx("Cannot drop database {database}", &[("database", database.as_str())]),
                                    error
                                ))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.danger()),
                            ),
                    );
                }
                body = body
                    .child(
                        div()
                            .id("db-object-drop-force-row")
                            .flex()
                            .items_center()
                            .gap(px(IslandsTheme::SPACING.one))
                            .child(
                                Checkbox::new("db-object-drop-force")
                                    .checked(self.force && self.can_force())
                                    .tab_index(if self.can_force() && !self.busy { 0 } else { -1 })
                                    .accessibility_label(tx.tx("Close the sessions of other clients", &[]))
                                    .on_click(cx.listener(|dialog, checked: &bool, _window, cx| {
                                        if dialog.can_force() && !dialog.busy {
                                            dialog.force = *checked;
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Label::new(tx.tx("Close the sessions of other clients", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink_secondary()),
                            ),
                    )
                    .child(
                        div()
                            .id("db-object-sql-preview")
                            .role(Role::Code)
                            .p(px(IslandsTheme::SPACING.two))
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .bg(theme.palette.bg_tree_hover)
                            .child(
                                Label::new(self.sql())
                                    .font_family(typography.font_mono)
                                    .text_size(px(typography.fs_code))
                                    .text_color(theme.ink_secondary()),
                            ),
                    );
            }
        }

        let _ = window;
        div()
            .id("db-object-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|dialog, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" && !dialog.busy {
                    cx.stop_propagation();
                    cx.emit(ObjectDialogEvent::Closed);
                }
            }))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("db-object-panel")
                    .w(px(520.0))
                    .flex()
                    .flex_col()
                    .bg(theme.palette.bg_popup)
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(IslandsTheme::RADIUS.popup))
                    .overflow_hidden()
                    .shadow_lg()
                    .child(
                        div()
                            .id("db-object-title")
                            .p(px(IslandsTheme::SPACING.two))
                            .border_b_1()
                            .border_color(theme.palette.border)
                            .child(
                                Label::new(title)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.palette.fg_strong),
                            ),
                    )
                    .child(
                        div()
                            .id("db-object-form")
                            .p(px(IslandsTheme::SPACING.two))
                            .flex()
                            .flex_col()
                            .gap(px(IslandsTheme::SPACING.one))
                            .child(body),
                    )
                    .child(
                        div()
                            .id("db-object-buttons")
                            .flex()
                            .justify_end()
                            .gap(px(IslandsTheme::SPACING.one))
                            .p(px(IslandsTheme::SPACING.two))
                            .border_t_1()
                            .border_color(theme.palette.border)
                            .child(self.button(
                                "db-object-cancel",
                                tx.tx("Cancel", &[]),
                                false,
                                self.busy,
                                cx.listener(|dialog, _: &ClickEvent, _, cx| {
                                    // Cancel while a run is in flight waits for
                                    // it to settle (the TS `running` ref).
                                    if !dialog.busy {
                                        cx.emit(ObjectDialogEvent::Closed);
                                    }
                                }),
                            ))
                            .child(self.button(
                                "db-object-ok",
                                tx.tx("OK", &[]),
                                true,
                                ok_disabled,
                                cx.listener(|dialog, _: &ClickEvent, _, cx| dialog.submit(cx)),
                            )),
                    ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    // The tree model the three-database drop test renders with.
    use super::super::tree::{NodeKind, SchemaTreeModel};
    use ide_db::DataSource;

    fn source(driver: DbDriver, read_only: bool) -> SourceView {
        SourceView { driver, read_only }
    }

    fn opts(template: &str) -> CreateOptions {
        CreateOptions {
            owner: "alice".into(),
            template: template.into(),
            encoding: "UTF8".into(),
            tablespace: String::new(),
            collation: String::new(),
        }
    }

    #[test]
    fn create_database_sql_postgres() {
        let sql = create_database_sql(DbDriver::Postgres, "main", &opts("template0"));
        assert_eq!(sql, "create database main owner alice template template0 encoding 'UTF8';");
    }

    #[test]
    fn create_database_sql_postgres_empty_options() {
        let sql = create_database_sql(
            DbDriver::Postgres,
            "main",
            &CreateOptions {
                owner: String::new(),
                template: String::new(),
                encoding: String::new(),
                tablespace: String::new(),
                collation: String::new(),
            },
        );
        assert_eq!(sql, "create database main;");
    }

    #[test]
    fn create_database_sql_quotes_when_needed() {
        let mut o = opts("");
        o.owner = "Alicia Á. Owner".into();
        o.encoding = "LATIN1".into();
        let sql = create_database_sql(DbDriver::Postgres, "Main DB", &o);
        assert_eq!(sql, "create database \"Main DB\" owner \"Alicia Á. Owner\" encoding 'LATIN1';");
    }

    #[test]
    fn create_database_sql_sqlserver() {
        let mut o = opts("");
        o.collation = "Latin1_General_CI_AS".into();
        assert_eq!(
            create_database_sql(DbDriver::SqlServer, "main db", &o),
            "create database [main db] collate Latin1_General_CI_AS;"
        );
    }

    #[test]
    fn create_database_sql_mysql() {
        assert_eq!(create_database_sql(DbDriver::Mysql, "db`x", &opts("")), "create database `db``x`;");
    }

    #[test]
    fn template_of_defaults() {
        assert_eq!(template_of(DbDriver::SqlServer, &opts("")), "model");
        assert_eq!(template_of(DbDriver::Postgres, &opts("")), "template1");
        assert_eq!(template_of(DbDriver::Postgres, &opts("template0")), "template0");
    }

    #[test]
    fn drop_database_sql_variants() {
        assert_eq!(drop_database_sql(DbDriver::Postgres, "main", false), "drop database main;");
        assert_eq!(drop_database_sql(DbDriver::Postgres, "main", true), "drop database main with (force);");
        assert_eq!(drop_database_sql(DbDriver::Sqlite, "main", true), "drop database main;");
        assert_eq!(drop_database_sql(DbDriver::Mysql, "db`x", false), "drop database `db``x`;");
        assert_eq!(drop_database_sql(DbDriver::Postgres, "select", false), "drop database \"select\";");
        assert_eq!(
            drop_database_sql(DbDriver::SqlServer, "main db", true),
            "alter database [main db] set single_user with rollback immediate;\ndrop database [main db];"
        );
    }

    #[test]
    fn drop_plan_lists_exactly_the_confirmed_databases() {
        let databases = vec!["sample_a".into(), "Sample \"B\"".into(), "untouched".into()];
        let plan = drop_plan(DbDriver::Postgres, &databases, 0, false);
        let names: Vec<&str> = plan.iter().map(|(d, _)| d.as_str()).collect();
        assert_eq!(names, vec!["sample_a", "Sample \"B\"", "untouched"], "confirmation order");
        assert_eq!(
            plan.iter().map(|(_, s)| s.as_str()).collect::<Vec<_>>().join("\n"),
            "drop database sample_a;\ndrop database \"Sample \"\"B\"\"\";\ndrop database untouched;"
        );
        // A partial run re-offers only the remainder (#8857's `completed`).
        let rest = drop_plan(DbDriver::Postgres, &databases, 2, false);
        let names: Vec<&str> = rest.iter().map(|(d, _)| d.as_str()).collect();
        assert_eq!(names, vec!["untouched"]);
    }

    #[test]
    fn drop_plan_dropping_two_of_three_leaves_the_third() {
        // A source with three databases, `third` expanded with a schema and
        // a table under it (the tree's cached children).
        let mut model = SchemaTreeModel::new();
        model.seed_sources(
            vec![DataSource {
                id: "pg".into(),
                name: "Fixture server".into(),
                driver: DbDriver::Postgres,
                ..Default::default()
            }],
            vec![],
        );
        let databases = ["first", "second", "third"];
        let children: Vec<NodeKind> = databases
            .iter()
            .map(|&name| NodeKind::Database { target: format!("pg:{name}"), name: name.into(), current: false })
            .collect();
        model.set_children("pg", children);
        model.expand("pg");
        let third = NodeKind::Database { target: "pg:third".into(), name: "third".into(), current: false };
        model.set_children(&third.key(), vec![NodeKind::Schema { target: "pg:third".into(), name: "public".into() }]);
        let schema = NodeKind::Schema { target: "pg:third".into(), name: "public".into() };
        model.set_children(
            &schema.key(),
            vec![NodeKind::Table {
                target: "pg:third".into(),
                schema: "public".into(),
                name: "users".into(),
                view: false,
            }],
        );
        // Two of the three confirmed: the plan drops exactly those two,
        // `third` and its children never appear in a statement.
        let confirmed = vec!["first".to_string(), "second".to_string()];
        let statements: Vec<String> =
            drop_plan(DbDriver::Postgres, &confirmed, 0, false).into_iter().map(|(_, s)| s).collect();
        assert_eq!(statements, vec!["drop database first;".to_string(), "drop database second;".to_string()]);
        assert!(statements.iter().all(|s| !s.contains("third") && !s.contains("users")));
        // After the two drops, `third` and its subtree still render intact.
        let rows = model.visible_rows();
        let labels: Vec<String> = rows.into_iter().map(|(n, _)| n.label()).collect();
        assert!(labels.contains(&"third".to_string()));
        model.expand(&third.key());
        model.expand(&schema.key());
        let labels: Vec<String> = model.visible_rows().into_iter().map(|(n, _)| n.label()).collect();
        assert!(labels.contains(&"public".to_string()));
        assert!(labels.contains(&"users".to_string()));
    }

    #[test]
    fn creates_databases_drivers() {
        assert!(creates_databases(&source(DbDriver::Postgres, false)));
        assert!(creates_databases(&source(DbDriver::SqlServer, false)));
        assert!(creates_databases(&source(DbDriver::Snowflake, false)));
        assert!(!creates_databases(&source(DbDriver::Sqlite, false)));
        assert!(!creates_databases(&source(DbDriver::Mysql, false)));
        // read-only still creates (the menu disables the item separately).
        assert!(creates_databases(&source(DbDriver::Postgres, true)));
    }

    #[test]
    fn readable_ddl_passes_through() {
        assert_eq!(readable_ddl("create table t;", DbDriver::Sqlite), "create table t;");
    }

    #[test]
    fn ddl_file_name_sanitizes() {
        assert_eq!(ddl_file_name("pub", "users"), "pub.users.sql");
        assert_eq!(ddl_file_name("a/b", "c d"), "a_b.c_d.sql");
    }

    #[test]
    fn ddl_path_sits_next_to_console() {
        let console = IpcPath::from(std::path::PathBuf::from("/data/consoles/db/pg1/console.sql"));
        assert_eq!(ddl_path(&console, "pub", "users").to_str(), Some("/data/consoles/db/pg1/pub.users.sql"));
    }
}
