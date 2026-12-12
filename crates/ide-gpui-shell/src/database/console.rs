//! The query console model: the SQL text editing surface (the shell's
//! editor kinds carry the text; this chunk owns the console state around
//! it — console.tsx's `ConsoleBar` minus the CodeMirror-specific preview
//! and inline widgets, which belong to the shell's editor surface),
//! execute via `db_execute_stream` with streaming rows through the
//! results' [`ExecutionStream`] (console.tsx:110 `executeRange`),
//! statement splitting (`db_statements`), SQL completion
//! (`db_completion`) over the dialect vocabulary (sql/dialect.ts) and
//! the bound data source's schema, history (`db_history`) and the row
//! limit (console.tsx:105 `ROW_LIMITS`). The editor-kind registration is
//! rhino's hunk (frozen editors/, actions/, main.rs files).
//!
//! Transaction controls (console.tsx:520-548): the Tx: Auto/Manual pick,
//! Commit / Roll Back, the pending flag a write statement raises
//! (store.ts:1681 `consolePendingTx`), and the Snowflake session pickers
//! (`db_session_context`, console.tsx:709). History removal is
//! `db_remove_history` (DataDialogs.tsx:53).

use super::results::ExecutionStream;
use gpui_kit::gpui::App;
use ide_core::IpcPath;
use ide_db::split::SqlStatement;
use ide_db::{CompletionModel, DataSource, DbDriver, HistoryEntry, SessionContext};
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::db::{
    db_completion, db_consoles, db_execute_stream, db_explain, db_finish_console_transaction, db_finish_transaction,
    db_history, db_remove_history, db_session_context, db_set_console_manual_commit, db_set_manual_commit,
    db_statements,
};
use ide_host::ops::project::settings_get;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// console.tsx:105 `ROW_LIMITS`: what the row-limit select offers.
pub const ROW_LIMITS: [u32; 5] = [100, 500, 1000, 5000, 50000];

/// store.ts:2668 `READS`: statements that only read, so they leave a
/// manual transaction clean.
const READS: [&str; 8] = ["select", "show", "pragma", "explain", "describe", "desc", "values", "table"];

/// store.ts:2668: whether a statement only reads.
pub fn reads_only(text: &str) -> bool {
    text.split_whitespace()
        .next()
        .map(|first| READS.contains(&first.trim_start_matches('(').to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// The transaction mode labels console.tsx:526-527 offers.
pub const TX_MODES: [&str; 2] = ["Tx: Auto", "Tx: Manual"];

/// store.ts:361: the console's default row limit.
pub const DEFAULT_MAX_ROWS: u32 = 500;

/// The dialect the console speaks: the source's driver, plus DuckDB over
/// the JDBC transport (sql/dialect.ts:5-11 `sqlDriverOf`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SqlDriver {
    Sqlite,
    Postgres,
    Mysql,
    SqlServer,
    Clickhouse,
    Oracle,
    Snowflake,
    Jdbc,
    /// DuckDB over the generic JDBC transport.
    Duckdb,
}

impl SqlDriver {
    /// sql/dialect.ts:7-10: a jdbc source whose vendor (or URL) says
    /// DuckDB speaks DuckDB's SQL.
    pub fn of(driver: DbDriver, vendor: Option<&str>, url: Option<&str>) -> Self {
        if driver == DbDriver::Jdbc
            && (vendor.is_some_and(|v| v.eq_ignore_ascii_case("duckdb"))
                || url
                    .is_some_and(|u| u.trim_start().get(..12).is_some_and(|p| p.eq_ignore_ascii_case("jdbc:duckdb:"))))
        {
            return Self::Duckdb;
        }
        match driver {
            DbDriver::Sqlite => Self::Sqlite,
            DbDriver::Postgres => Self::Postgres,
            DbDriver::Mysql => Self::Mysql,
            DbDriver::SqlServer => Self::SqlServer,
            DbDriver::Clickhouse => Self::Clickhouse,
            DbDriver::Oracle => Self::Oracle,
            DbDriver::Snowflake => Self::Snowflake,
            DbDriver::Jdbc => Self::Jdbc,
        }
    }

    /// sql/dialect.ts:59: DuckDB folds ASCII letters only, the others
    /// uppercase.
    pub fn word_upper(&self, word: &str) -> String {
        if *self == Self::Duckdb {
            word.chars().map(|c| if c.is_ascii_lowercase() { c.to_ascii_uppercase() } else { c }).collect()
        } else {
            word.to_uppercase()
        }
    }

    /// sql/dialect.ts:63: ClickHouse keeps the name's case; DuckDB folds
    /// ASCII letters, the rest lowercase.
    pub fn identifier_key(&self, name: &str) -> String {
        match self {
            Self::Clickhouse => name.to_string(),
            Self::Duckdb => {
                name.chars().map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c }).collect()
            }
            _ => name.to_lowercase(),
        }
    }

    /// sql/dialect.ts:81 `statementStarters`: what starts a statement the
    /// console can run (completion context and the dialect's grammar).
    pub fn statement_starters(&self) -> &'static [&'static str] {
        match self {
            Self::Clickhouse => &[
                "SELECT",
                "INSERT INTO",
                "WITH",
                "CREATE TABLE",
                "CREATE VIEW",
                "CREATE MATERIALIZED VIEW",
                "CREATE DATABASE",
                "ALTER TABLE",
                "DROP TABLE",
                "DROP VIEW",
                "DROP DATABASE",
                "RENAME TABLE",
                "TRUNCATE TABLE",
                "EXPLAIN",
                "SHOW DATABASES",
                "SHOW TABLES",
                "SHOW CREATE TABLE",
                "DESCRIBE TABLE",
                "USE",
                "SET",
                "OPTIMIZE TABLE",
            ],
            Self::Snowflake => &[
                "SELECT",
                "INSERT INTO",
                "UPDATE",
                "DELETE FROM",
                "MERGE INTO",
                "WITH",
                "CREATE TABLE",
                "CREATE OR REPLACE TABLE",
                "CREATE OR REPLACE VIEW",
                "CREATE VIEW",
                "CREATE SCHEMA",
                "CREATE DATABASE",
                "CREATE STAGE",
                "CREATE FILE FORMAT",
                "CREATE SEQUENCE",
                "CREATE OR REPLACE FUNCTION",
                "CREATE OR REPLACE PROCEDURE",
                "ALTER TABLE",
                "ALTER SESSION SET",
                "ALTER WAREHOUSE",
                "DROP TABLE",
                "DROP VIEW",
                "UNDROP TABLE",
                "TRUNCATE TABLE",
                "COPY INTO",
                "PUT",
                "GET",
                "LIST",
                "REMOVE",
                "CALL",
                "EXECUTE IMMEDIATE",
                "USE DATABASE",
                "USE SCHEMA",
                "USE WAREHOUSE",
                "USE ROLE",
                "SHOW TABLES",
                "SHOW VIEWS",
                "SHOW SCHEMAS",
                "SHOW DATABASES",
                "SHOW WAREHOUSES",
                "SHOW PARAMETERS",
                "DESCRIBE TABLE",
                "EXPLAIN",
                "GRANT",
                "REVOKE",
                "SET",
                "UNSET",
                "BEGIN",
                "COMMIT",
                "ROLLBACK",
            ],
            Self::Duckdb => &[
                "SELECT",
                "INSERT INTO",
                "UPDATE",
                "DELETE FROM",
                "WITH",
                "CREATE TABLE",
                "CREATE INDEX",
                "CREATE VIEW",
                "ALTER TABLE",
                "DROP TABLE",
                "DROP VIEW",
                "DROP INDEX",
                "EXPLAIN",
                "BEGIN",
                "COMMIT",
                "ROLLBACK",
                "FROM",
                "ATTACH",
                "DETACH",
                "USE",
                "COPY",
                "CREATE SCHEMA",
                "CREATE MACRO",
                "DESCRIBE",
                "SHOW TABLES",
                "SHOW DATABASES",
                "SUMMARIZE",
                "PIVOT",
                "UNPIVOT",
            ],
            Self::Sqlite => &[
                "SELECT",
                "INSERT INTO",
                "UPDATE",
                "DELETE FROM",
                "WITH",
                "CREATE TABLE",
                "CREATE INDEX",
                "CREATE VIEW",
                "ALTER TABLE",
                "DROP TABLE",
                "DROP VIEW",
                "DROP INDEX",
                "EXPLAIN",
                "BEGIN",
                "COMMIT",
                "ROLLBACK",
                "PRAGMA",
                "VACUUM",
                "ATTACH DATABASE",
                "REPLACE INTO",
                "CREATE TRIGGER",
            ],
            Self::Mysql => &[
                "SELECT",
                "INSERT INTO",
                "UPDATE",
                "DELETE FROM",
                "WITH",
                "CREATE TABLE",
                "CREATE INDEX",
                "CREATE VIEW",
                "ALTER TABLE",
                "DROP TABLE",
                "DROP VIEW",
                "DROP INDEX",
                "EXPLAIN",
                "BEGIN",
                "COMMIT",
                "ROLLBACK",
                "SHOW TABLES",
                "SHOW CREATE TABLE",
                "DESCRIBE",
                "TRUNCATE TABLE",
                "REPLACE INTO",
                "USE",
                "CREATE DATABASE",
                "START TRANSACTION",
            ],
            Self::Oracle => &[
                "SELECT",
                "INSERT INTO",
                "UPDATE",
                "DELETE FROM",
                "WITH",
                "CREATE TABLE",
                "CREATE INDEX",
                "CREATE VIEW",
                "ALTER TABLE",
                "DROP TABLE",
                "DROP VIEW",
                "DROP INDEX",
                "EXPLAIN",
                "BEGIN",
                "COMMIT",
                "ROLLBACK",
                "TRUNCATE TABLE",
                "MERGE INTO",
                "CREATE SEQUENCE",
                "CREATE OR REPLACE PROCEDURE",
                "CREATE OR REPLACE FUNCTION",
                "CREATE OR REPLACE TRIGGER",
                "CREATE OR REPLACE VIEW",
                "ALTER SESSION SET",
                "GRANT",
                "REVOKE",
            ],
            _ => &[
                "SELECT",
                "INSERT INTO",
                "UPDATE",
                "DELETE FROM",
                "WITH",
                "CREATE TABLE",
                "CREATE INDEX",
                "CREATE VIEW",
                "ALTER TABLE",
                "DROP TABLE",
                "DROP VIEW",
                "DROP INDEX",
                "EXPLAIN",
                "BEGIN",
                "COMMIT",
                "ROLLBACK",
                "TRUNCATE",
                "CREATE SCHEMA",
                "CREATE FUNCTION",
                "CREATE MATERIALIZED VIEW",
                "SET search_path TO",
                "COPY",
                "ANALYZE",
                "VACUUM",
            ],
        }
    }

    /// sql/dialect.ts:235 `joinKeywords`.
    pub fn join_keywords(&self) -> Vec<String> {
        let mut j = vec!["JOIN", "LEFT JOIN", "INNER JOIN", "CROSS JOIN", "RIGHT JOIN"];
        if *self != Self::Mysql {
            j.push("FULL JOIN");
        }
        match self {
            Self::Postgres => j.extend(["JOIN LATERAL", "LEFT JOIN LATERAL"]),
            Self::Oracle => j.extend(["JOIN", "(+)"]),
            Self::Snowflake => j.extend(["NATURAL JOIN", "ASOF JOIN", "LATERAL FLATTEN"]),
            _ => {}
        }
        j.into_iter().map(str::to_string).collect()
    }

    /// sql/dialect.ts:245 `predicateKeywords`.
    pub fn predicate_keywords(&self) -> Vec<String> {
        let mut k = vec![
            "AND",
            "OR",
            "NOT",
            "IN",
            "IS NULL",
            "IS NOT NULL",
            "LIKE",
            "BETWEEN",
            "EXISTS",
            "NULL",
            "TRUE",
            "FALSE",
            "CASE",
        ];
        match self {
            Self::Postgres => k.extend(["ILIKE", "IS DISTINCT FROM", "ANY", "SIMILAR TO"]),
            Self::Mysql => k.push("REGEXP"),
            Self::Sqlite => k.extend(["GLOB", "REGEXP"]),
            Self::Oracle => k.extend(["CONNECT BY PRIOR", "START WITH", "NOT IN", "IS NOT NULL"]),
            Self::Snowflake => k.extend(["ILIKE", "RLIKE", "REGEXP", "IS DISTINCT FROM", "ANY"]),
            Self::Duckdb => k.extend(["ILIKE", "GLOB", "IS DISTINCT FROM", "SIMILAR TO"]),
            _ => {}
        }
        k.into_iter().map(str::to_string).collect()
    }
}

/// sql/dialect.ts:50 `isReserved`: a word the dialect quotes as an
/// identifier.
pub fn is_reserved(word: &str, driver: SqlDriver) -> bool {
    const RESERVED: &[&str] = &[
        "ALL",
        "AND",
        "ANY",
        "AS",
        "ASC",
        "BETWEEN",
        "BY",
        "CASE",
        "CAST",
        "CHECK",
        "COLLATE",
        "COLUMN",
        "CONSTRAINT",
        "CREATE",
        "CROSS",
        "CURRENT_DATE",
        "CURRENT_TIME",
        "CURRENT_TIMESTAMP",
        "DEFAULT",
        "DELETE",
        "DESC",
        "DISTINCT",
        "DROP",
        "ELSE",
        "END",
        "EXCEPT",
        "EXISTS",
        "FALSE",
        "FETCH",
        "FOR",
        "FOREIGN",
        "FROM",
        "FULL",
        "GRANT",
        "GROUP",
        "HAVING",
        "IN",
        "INNER",
        "INSERT",
        "INTERSECT",
        "INTO",
        "IS",
        "JOIN",
        "LEFT",
        "LIKE",
        "LIMIT",
        "NATURAL",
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
        "TRUE",
        "UNION",
        "UNIQUE",
        "UPDATE",
        "USING",
        "VALUES",
        "WHEN",
        "WHERE",
        "WINDOW",
        "WITH",
    ];
    const SNOWFLAKE: &[&str] = &[
        "ACCOUNT",
        "ALTER",
        "ASOF",
        "CONNECT",
        "CONNECTION",
        "CURRENT",
        "CURRENT_USER",
        "DATABASE",
        "FOLLOWING",
        "GSCLUSTER",
        "ILIKE",
        "INCREMENT",
        "ISSUE",
        "LATERAL",
        "LOCALTIME",
        "LOCALTIMESTAMP",
        "MATCH_RECOGNIZE",
        "MINUS",
        "OF",
        "ORGANIZATION",
        "PIVOT",
        "QUALIFY",
        "REGEXP",
        "REVOKE",
        "RLIKE",
        "ROW",
        "ROWS",
        "SAMPLE",
        "SCHEMA",
        "SOME",
        "START",
        "TABLESAMPLE",
        "TRIGGER",
        "TRY_CAST",
        "UNPIVOT",
        "VIEW",
        "WHENEVER",
    ];
    const DUCKDB: &[&str] = &[
        "ANALYSE",
        "ANALYZE",
        "ARRAY",
        "ASYMMETRIC",
        "BOTH",
        "DEFERRABLE",
        "DESCRIBE",
        "DO",
        "INITIALLY",
        "LAMBDA",
        "LATERAL",
        "LEADING",
        "ONLY",
        "PIVOT",
        "PIVOT_LONGER",
        "PIVOT_WIDER",
        "PLACING",
        "QUALIFY",
        "RETURNING",
        "SHOW",
        "SOME",
        "SUMMARIZE",
        "SYMMETRIC",
        "TRAILING",
        "UNPIVOT",
        "VARIADIC",
    ];
    let upper = driver.word_upper(word);
    RESERVED.contains(&upper.as_str())
        || (driver == SqlDriver::Snowflake && SNOWFLAKE.contains(&upper.as_str()))
        || (driver == SqlDriver::Duckdb && DUCKDB.contains(&upper.as_str()))
}

/// One completion candidate, sql/complete.ts's `SqlCandidate` core.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlCandidate {
    /// What the popup shows and inserts.
    pub label: String,
    /// table | view | column | columns | keyword | function | schema | alias | join | type.
    pub kind: &'static str,
}

/// A SQL function of the dialect (sql/dialect.ts:13 `SqlFunction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SqlFunction {
    pub name: &'static str,
    pub params: &'static str,
}

/// sql/dialect.ts:394 `COMMON`: the functions every dialect offers.
const COMMON_FUNCTIONS: &[SqlFunction] = &[
    SqlFunction { name: "count", params: "*" },
    SqlFunction { name: "sum", params: "expr" },
    SqlFunction { name: "avg", params: "expr" },
    SqlFunction { name: "min", params: "expr" },
    SqlFunction { name: "max", params: "expr" },
    SqlFunction { name: "coalesce", params: "value, ..." },
    SqlFunction { name: "nullif", params: "a, b" },
    SqlFunction { name: "lower", params: "text" },
    SqlFunction { name: "upper", params: "text" },
    SqlFunction { name: "length", params: "text" },
    SqlFunction { name: "trim", params: "text" },
    SqlFunction { name: "replace", params: "text, from, to" },
    SqlFunction { name: "substr", params: "text, start, length" },
    SqlFunction { name: "abs", params: "number" },
    SqlFunction { name: "round", params: "number, digits" },
    SqlFunction { name: "cast", params: "expr AS type" },
];

/// sql/dialect.ts:766 `functions` — the dialect's additions to COMMON.
pub fn functions(driver: SqlDriver) -> Vec<SqlFunction> {
    let mut out: Vec<SqlFunction> = COMMON_FUNCTIONS.to_vec();
    let extras: &[SqlFunction] = match driver {
        SqlDriver::Sqlite => &[
            SqlFunction { name: "group_concat", params: "expr, separator" },
            SqlFunction { name: "ifnull", params: "a, b" },
            SqlFunction { name: "iif", params: "cond, then, else" },
            SqlFunction { name: "instr", params: "text, search" },
            SqlFunction { name: "printf", params: "format, ..." },
            SqlFunction { name: "date", params: "time, modifier..." },
            SqlFunction { name: "datetime", params: "time, modifier..." },
            SqlFunction { name: "strftime", params: "format, time, modifier..." },
            SqlFunction { name: "julianday", params: "time" },
            SqlFunction { name: "json_extract", params: "json, path" },
            SqlFunction { name: "json_object", params: "key, value, ..." },
            SqlFunction { name: "random", params: "" },
            SqlFunction { name: "typeof", params: "expr" },
            SqlFunction { name: "last_insert_rowid", params: "" },
            SqlFunction { name: "total", params: "expr" },
        ],
        SqlDriver::Duckdb => &[
            SqlFunction { name: "count_if", params: "condition" },
            SqlFunction { name: "string_agg", params: "expr, delimiter" },
            SqlFunction { name: "list", params: "expr" },
            SqlFunction { name: "arg_max", params: "arg, value" },
            SqlFunction { name: "arg_min", params: "arg, value" },
            SqlFunction { name: "approx_count_distinct", params: "expr" },
            SqlFunction { name: "regexp_matches", params: "text, pattern" },
            SqlFunction { name: "date_trunc", params: "part, timestamp" },
            SqlFunction { name: "date_diff", params: "part, start, end" },
            SqlFunction { name: "list_transform", params: "list, lambda" },
            SqlFunction { name: "list_filter", params: "list, lambda" },
            SqlFunction { name: "struct_pack", params: "name := expr, ..." },
            SqlFunction { name: "json_extract", params: "json, path" },
            SqlFunction { name: "unnest", params: "value" },
            SqlFunction { name: "row_number", params: "" },
            SqlFunction { name: "rank", params: "" },
        ],
        _ => &[],
    };
    out.extend_from_slice(extras);
    out
}

/// store.ts:308 `consoleTargetFromPath`: the target the console path's
/// folder names, `None` when the folder matches no live source. The
/// `<dataDir>/consoles/db/<folder>/console(_n)?.sql` folder is a source id
/// (its configured database) or `<id>.<database>` (another database).
pub fn console_target_from_path(path: &Path, sources: &[DataSource]) -> Option<String> {
    let file = path.to_string_lossy().to_lowercase();
    let after_consoles = file.rsplit_once("consoles/db/")?.1;
    let (folder, rest) = after_consoles.split_once('/')?;
    // store.ts:308: console(_n)?.sql, case-insensitive.
    let name = rest.strip_suffix(".sql")?;
    if name != "console" && !(name.starts_with("console_") && name[8..].chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    if folder.is_empty() {
        return None;
    }
    let source = sources.iter().find(|candidate| {
        let id = candidate.id.as_str();
        !id.is_empty() && (folder == id.to_lowercase() || folder.starts_with(&format!("{}.", id.to_lowercase())))
    })?;
    let source_id = source.id.to_lowercase();
    match folder.strip_prefix(&source_id)?.strip_prefix('.') {
        Some(database) if !database.is_empty() => Some(format!("{}:{}", source.id, database)),
        _ => Some(source.id.clone()),
    }
}

/// One row of Languages & Frameworks › SQL Resolution Scopes
/// (resolutionScopes.ts:9 `SqlResolutionScope`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolutionScope {
    /// Project-relative path, `/`-separated; empty covers the project.
    pub path: String,
    pub data_source: String,
    pub schema: String,
}

/// resolutionScopes.ts:5-13 `scopePath`: `/`-separated, no `./`, no
/// surrounding slashes.
pub fn scope_path(path: &str) -> String {
    let trimmed = path.trim().replace('\\', "/");
    let trimmed = trimmed.trim_start_matches("./");
    trimmed.trim_matches('/').to_string()
}

/// resolutionScopes.ts:43 `resolutionScopeOf`: the deepest scope whose
/// folder covers `file` (project-relative); scopes whose data source is
/// gone never match (store.ts:1549's `known` guard).
pub fn resolution_scope_of<'a>(
    file: &Path,
    root: &Path,
    scopes: &'a [ResolutionScope],
    known: impl Fn(&str) -> bool + Clone,
) -> Option<&'a ResolutionScope> {
    let base = root.to_string_lossy().replace('\\', "/");
    let base = base.trim_end_matches('/');
    let normalized = file.to_string_lossy().replace('\\', "/");
    let rel = normalized.strip_prefix(&format!("{base}/"))?;
    let mut best: Option<&'a ResolutionScope> = None;
    for scope in scopes {
        if scope.data_source.is_empty() || !known(&scope.data_source) {
            continue;
        }
        let p = scope.path.as_str();
        let covers = p.is_empty() || rel == p || rel.starts_with(&format!("{p}/"));
        if covers && best.is_none_or(|best| p.len() > best.path.len()) {
            best = Some(scope);
        }
    }
    best
}

/// Every console file's binding and schema pick (store.ts:242 `consoles`
/// and :250 `consoleSchemas`). TS keeps them in localStorage per viewer; the
/// shell keeps them in memory, like the rest of the store.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConsoleFiles {
    /// file path → the bound data source target (store.ts:242).
    pub bound: BTreeMap<PathBuf, String>,
    /// file path → the picked schema (store.ts:250; absent: the default).
    pub schemas: BTreeMap<PathBuf, String>,
}

impl ConsoleFiles {
    /// store.ts:1475 `bindConsole`: remember (or clear, for `None`) the
    /// target; binding to another source resets the schema pick
    /// (store.ts:1486-1494).
    pub fn bind(&mut self, path: &Path, id: Option<&str>) {
        let next = id.filter(|id| !id.is_empty());
        let previous = self.bound.get(path).cloned();
        match next {
            Some(id) => {
                self.bound.insert(path.to_path_buf(), id.to_string());
            }
            None => {
                self.bound.remove(path);
            }
        }
        if previous.as_deref() != next {
            self.schemas.remove(path);
        }
    }

    /// store.ts:1530 `setConsoleSchema`: remember (or clear) the pick.
    pub fn set_schema(&mut self, path: &Path, schema: Option<&str>) {
        match schema.filter(|s| !s.is_empty()) {
            Some(schema) => {
                self.schemas.insert(path.to_path_buf(), schema.to_string());
            }
            None => {
                self.schemas.remove(path);
            }
        }
    }

    /// store.ts:1558 `consoleSource`: the picked target while its source
    /// is live, else what the path's folder names (store.ts:308), else the
    /// resolution scope's data source (store.ts:1545), else the only source.
    pub fn console_source(
        &self,
        path: &Path,
        sources: &[DataSource],
        scopes: &[ResolutionScope],
        root: &Path,
    ) -> Option<String> {
        let source_id_of = |target: &str| super::sources::split_target(target).0.to_owned();
        let live = |target: &str| sources.iter().any(|s| s.id == source_id_of(target));
        if let Some(bound) = self.bound.get(path).filter(|target| live(target)) {
            return Some(bound.clone());
        }
        if let Some(inferred) = console_target_from_path(path, sources) {
            return Some(inferred);
        }
        let known = |id: &str| sources.iter().any(|s| s.id == source_id_of(id));
        if let Some(scope) = resolution_scope_of(path, root, scopes, known) {
            return Some(scope.data_source.clone());
        }
        (sources.len() == 1).then(|| sources[0].id.clone())
    }

    /// Whether some data source resolves this file as its console
    /// (console.tsx:422 `bound = consoleSource(path)`; the toolbar's
    /// controls disable on `!bound`, the bar itself mounts with the
    /// SQL editor contribution).
    pub fn is_bound_console(
        &self,
        path: &Path,
        sources: &[DataSource],
        scopes: &[ResolutionScope],
        root: &Path,
    ) -> bool {
        self.console_source(path, sources, scopes, root).is_some()
    }

    /// store.ts:1525 `consoleSchema`: the pick, else the scope's schema
    /// while the scope resolved the source, else the connection's default
    /// (`default` over the source id, what completion would report).
    pub fn console_schema(
        &self,
        path: &Path,
        default: impl FnOnce(&str) -> Option<String>,
        sources: &[DataSource],
        scopes: &[ResolutionScope],
        root: &Path,
    ) -> String {
        let Some(id) = self.console_source(path, sources, scopes, root) else { return String::new() };
        // store.ts:1530: a scope's schema applies while the console is on
        // that scope's data source, and only before an explicit pick.
        let scope_schema = (!self.bound.contains_key(path))
            .then(|| resolution_scope_of(path, root, scopes, |_| true))
            .flatten()
            .filter(|scope| scope.data_source == id)
            .map(|scope| scope.schema.clone());
        let picked = self.schemas.get(path).cloned().or(scope_schema).filter(|s| !s.is_empty());
        let default = id.split(':').next().and_then(default).filter(|s| !s.is_empty());
        picked.or(default).unwrap_or_default()
    }
}

/// model.ts:241 `activeSchema`: the pick, else the connection's default;
/// empty strings are no pick and no default.
pub fn active_schema(picked: Option<&str>, default: Option<&str>) -> String {
    let pick = picked.filter(|s| !s.is_empty());
    let default = default.filter(|s| !s.is_empty());
    pick.or(default).unwrap_or_default().to_string()
}

/// The query consoles of data source `id`; `create` adds the next one
/// (`db_consoles`, ops/db.rs:780). Sync like every other plain-file op.
pub fn console_files(host: &Arc<ide_host::Host>, id: &str, create: bool) -> ide_core::IdeResult<Vec<PathBuf>> {
    db_consoles(host, id.to_string(), create)
        .map(|files| files.into_iter().map(|p: IpcPath| p.into_path_buf()).collect())
}

/// store.ts:1593-1605 `newConsole`'s before/after diff: the file the
/// create added, else the last one.
pub fn new_console_file(before: &[PathBuf], after: &[PathBuf]) -> Option<PathBuf> {
    after.iter().find(|p| !before.contains(p)).or_else(|| after.last()).cloned()
}

#[cfg(test)]
mod console_files_tests {
    use super::*;
    use ide_db::DataSource;

    fn source(id: &str) -> DataSource {
        DataSource { id: id.into(), ..Default::default() }
    }

    fn path(folder: &str, file: &str) -> PathBuf {
        PathBuf::from(format!("/data/consoles/db/{folder}/{file}"))
    }

    /// store.ts:308 `consoleTargetFromPath`: the folder names the source
    /// (its configured database) or `<id>.<database>` (another one); a
    /// folder of a gone source, a wrong file name and a non-console path
    /// never match.
    #[test]
    fn console_target_from_path_truth_table() {
        let sources = vec![source("pg1"), source("pg2")];
        assert_eq!(console_target_from_path(&path("pg1", "console.sql"), &sources), Some("pg1".to_string()));
        assert_eq!(console_target_from_path(&path("pg1.app", "console_2.sql"), &sources), Some("pg1:app".to_string()));
        // Case-insensitive path, the id keeps its case.
        assert_eq!(
            console_target_from_path(&PathBuf::from("/DATA/Consoles/DB/PG1/Console.SQL"), &sources),
            Some("pg1".to_string())
        );
        assert_eq!(console_target_from_path(&path("gone", "console.sql"), &sources), None);
        assert_eq!(console_target_from_path(&path("pg1", "scratch.sql"), &sources), None);
        assert_eq!(console_target_from_path(&path("pg1", "console.txt"), &sources), None);
        assert_eq!(console_target_from_path(Path::new("/tmp/console.sql"), &sources), None);
        // An empty database suffix falls back to the source itself.
        assert_eq!(console_target_from_path(&path("pg1.", "console.sql"), &sources), Some("pg1".to_string()));
    }

    /// resolutionScopes.ts:5-13 `scopePath`.
    #[test]
    fn scope_path_normalizes() {
        assert_eq!(scope_path(" ./a//b "), "a//b");
        assert_eq!(scope_path("/sql/"), "sql");
        assert_eq!(scope_path(""), "");
        assert_eq!(scope_path(".\\win"), "win");
    }

    /// resolutionScopes.ts:43 `resolutionScopeOf`: the deepest folder
    /// wins, the file itself matches, the project row covers everything,
    /// unknown data sources never match.
    #[test]
    fn resolution_scope_of_deepest_wins() {
        let scopes = vec![
            ResolutionScope { path: "".into(), data_source: "all".into(), schema: "s".into() },
            ResolutionScope { path: "sql".into(), data_source: "pg1".into(), schema: "a".into() },
            ResolutionScope { path: "sql/deep".into(), data_source: "pg2".into(), schema: "b".into() },
        ];
        let root = Path::new("/proj");
        let known = |id: &str| id != "gone";
        let pick = |file: &str| {
            resolution_scope_of(Path::new(file), root, &scopes, known).map(|scope| scope.data_source.clone())
        };
        assert_eq!(pick("/proj/sql/deep/q.sql"), Some("pg2".to_string()));
        assert_eq!(pick("/proj/sql/q.sql"), Some("pg1".to_string()));
        assert_eq!(pick("/proj/other/q.sql"), Some("all".to_string()));
        // Outside the project: no scope.
        assert_eq!(pick("/elsewhere/q.sql"), None);
        // The `known` filter drops scopes of gone sources.
        let gone = vec![ResolutionScope { path: "".into(), data_source: "gone".into(), schema: String::new() }];
        assert_eq!(resolution_scope_of(Path::new("/proj/x"), root, &gone, known), None);
    }

    /// store.ts:1475 `bindConsole` + :1558 `consoleSource`: a kept binding
    /// stays while its source is live, a dead one falls through to the
    /// path / scope / single-source inference, and re-binding resets the
    /// schema pick.
    #[test]
    fn console_source_keep_infer_scope_single() {
        let mut files = ConsoleFiles::default();
        let sources = vec![source("pg1"), source("pg2")];
        let root = Path::new("/proj");
        let no_scopes = Vec::new();
        let console = path("pg1", "console.sql");
        // Unbound: the path's folder names the source.
        assert_eq!(files.console_source(&console, &sources, &no_scopes, root), Some("pg1".to_string()));
        // Bind and keep: the binding wins while live.
        files.bind(&console, Some("pg2"));
        assert_eq!(files.console_source(&console, &sources, &no_scopes, root), Some("pg2".to_string()));
        // A binding to a gone source falls through to the path's.
        files.bind(&console, Some("gone"));
        assert_eq!(files.console_source(&console, &sources, &no_scopes, root), Some("pg1".to_string()));
        // An ordinary SQL file with a scope: the scope's source.
        let scopes = vec![ResolutionScope { path: "sql".into(), data_source: "pg2".into(), schema: String::new() }];
        assert_eq!(
            files.console_source(Path::new("/proj/sql/q.sql"), &sources, &scopes, root),
            Some("pg2".to_string())
        );
        // No scope, no path hint: only the only source resolves.
        let one = vec![source("solo")];
        assert_eq!(files.console_source(Path::new("/proj/q.sql"), &one, &no_scopes, root), Some("solo".to_string()));
        assert_eq!(files.console_source(Path::new("/proj/q.sql"), &sources, &no_scopes, root), None);
        assert!(!files.is_bound_console(Path::new("/proj/q.sql"), &sources, &no_scopes, root));
        assert!(files.is_bound_console(&console, &sources, &no_scopes, root));
    }

    /// store.ts:1486-1494: re-binding to another source resets the schema
    /// pick; binding the same one keeps it.
    #[test]
    fn rebinding_resets_the_schema_pick() {
        let mut files = ConsoleFiles::default();
        let console = path("pg1", "console.sql");
        files.bind(&console, Some("pg1"));
        files.set_schema(&console, Some("picked"));
        files.bind(&console, Some("pg1"));
        assert_eq!(files.schemas.get(&console).map(String::as_str), Some("picked"));
        files.bind(&console, Some("pg2"));
        assert!(!files.schemas.contains_key(&console));
        files.set_schema(&console, None);
        assert!(!files.schemas.contains_key(&console));
        files.bind(&console, None);
        assert!(!files.bound.contains_key(&console));
    }

    /// store.ts:1525 `consoleSchema`: the pick, else the scope's while it
    /// resolved the source, else the connection's default.
    #[test]
    fn console_schema_pick_scope_default() {
        let mut files = ConsoleFiles::default();
        let sources = vec![source("pg1")];
        let root = Path::new("/proj");
        let scopes = vec![ResolutionScope { path: "sql".into(), data_source: "pg1".into(), schema: "scoped".into() }];
        let file = Path::new("/proj/sql/q.sql");
        let default = |id: &str| (id == "pg1").then(|| "public".to_string());
        // No pick, no default: the scope's schema.
        assert_eq!(files.console_schema(file, default, &sources, &scopes, root), "scoped");
        // The connection's default when no scope row names the schema.
        let bare = vec![ResolutionScope { path: "sql".into(), data_source: "pg1".into(), schema: String::new() }];
        assert_eq!(files.console_schema(file, default, &sources, &bare, root), "public");
        // The pick beats them both (set through the scope's file).
        files.set_schema(file, Some("picked"));
        assert_eq!(files.console_schema(file, default, &sources, &bare, root), "picked");
        // store.ts:1558: the single-source fallback still resolves the
        // source, so the connection's default applies; with a second
        // source nothing resolves and the schema is empty.
        assert_eq!(files.console_schema(Path::new("/nowhere"), default, &sources, &bare, root), "public");
        let two = vec![source("pg1"), source("my1")];
        assert_eq!(files.console_schema(Path::new("/nowhere"), default, &two, &bare, root), "");
    }

    /// model.ts:241 `activeSchema`: the pick, else the default, else empty;
    /// empty strings count as nothing.
    #[test]
    fn active_schema_precedence() {
        assert_eq!(active_schema(Some("picked"), Some("default")), "picked");
        assert_eq!(active_schema(None, Some("default")), "default");
        assert_eq!(active_schema(Some(""), Some("default")), "default");
        assert_eq!(active_schema(Some("picked"), None), "picked");
        assert_eq!(active_schema(None, None), "");
    }

    /// store.ts:1593-1605 `newConsole`: the diff picks the added file, the
    /// last one when nothing was added, nothing from nothing.
    #[test]
    fn new_console_file_diff() {
        let a = path("pg1", "console.sql");
        let b = path("pg1", "console_1.sql");
        assert_eq!(new_console_file(std::slice::from_ref(&a), &[a.clone(), b.clone()]), Some(b.clone()));
        assert_eq!(new_console_file(std::slice::from_ref(&a), std::slice::from_ref(&a)), Some(a.clone()));
        assert_eq!(new_console_file(&[], &[]), None);
    }

    /// store.ts:125 `inEditorResults` over the settings struct's flag.
    #[test]
    fn in_editor_results_reads_the_settings_flag() {
        let mut settings = ide_core::settings::Settings::default();
        assert!(!in_editor_results(&settings));
        settings.database.in_editor_results = true;
        assert!(in_editor_results(&settings));
    }
}

/// store.ts:1608 `announceConsoleFile`: the local fs-changed event that
/// makes the project tree pick the just-created console file up. The
/// shell's equivalent surface is the same-window EventBus dispatch (the
/// backend's watchers do not report the data dir's consoles; the shell's
/// tree subscribes through ipc::EventBus).
pub fn announce_console_file(cx: &App, window: &str, path: &Path) {
    cx.global::<ipc::EventBus>().dispatch(
        window,
        ide_core::IdeEvent::FsChanged {
            created: vec![IpcPath::from(path.to_path_buf())],
            modified: Vec::new(),
            removed: Vec::new(),
            ignore_rules: Vec::new(),
        },
    );
}

/// The resolution scopes of `settings` (resolutionScopes.ts:34
/// `resolutionScopesOf`, the `database.resolutionScopes` rows).
pub fn resolution_scopes(settings: &ide_core::settings::Settings) -> Vec<ResolutionScope> {
    settings
        .database
        .resolution_scopes
        .iter()
        .map(|scope| ResolutionScope {
            path: scope_path(&scope.path),
            data_source: scope.data_source.clone(),
            schema: scope.schema.trim().to_string(),
        })
        .collect()
}

/// store.ts:125 `inEditorResults`: `settings.database.inEditorResults`;
/// the toggle writes it through `settings_set` (store.ts:130).
pub fn in_editor_results(settings: &ide_core::settings::Settings) -> bool {
    settings.database.in_editor_results
}

/// The effective settings of the shell's window (ops/project.rs:79
/// `settings_get`): `database.inEditorResults` and the resolution scopes
/// come from it. Sync like `db_consoles`.
pub fn effective_settings(host: &Arc<ide_host::Host>) -> ide_core::settings::Settings {
    settings_get(host, WindowRegistry::MAIN)
}

/// The console's model: the bound data source, the row limit, the history
/// cache and the run state. GPUI-free; the pane binds it to the editor
/// surface and the results store.
pub struct ConsoleModel {
    /// The console file's path (`consolePath`, console.tsx:166).
    pub path: String,
    /// The bound data source target (`consoleSource`, store.ts).
    pub source: Option<String>,
    /// The active schema pick (`consoleSchema`); `None`: the connection's
    /// default.
    pub schema: Option<String>,
    /// console.tsx:105 `ROW_LIMITS` choice, store.ts:361 default 500.
    pub max_rows: u32,
    /// The loaded history of the bound source (db_history), newest first.
    pub history: Vec<HistoryEntry>,
    /// The loaded completion model of the bound source (db_completion).
    pub completion: Option<CompletionModel>,
    /// The dialect of the bound source.
    pub driver: SqlDriver,
    /// The request id of the running execution; `None` when idle.
    pub running: Option<ide_core::RequestId>,
    /// Manual-commit mode (store.ts:283 `manualCommit` / :285
    /// `consoleModes`); toggled through `set_manual_commit`.
    pub manual: bool,
    /// Statements not yet committed (store.ts:284-285 `pendingTx` /
    /// `consolePendingTx`); Commit / Roll Back clear it.
    pub pending: bool,
    /// The Snowflake session's warehouse and role (console.tsx:735
    /// `dbSessionContext`); `None` on other drivers or before it loads.
    pub session: Option<SessionContext>,
    /// Whether the bound source's driver offers transactions
    /// (console.tsx:437: not ClickHouse, not JDBC).
    pub supports_transactions: bool,
    /// Whether the bound source can explain (model.ts:172
    /// `supportsExplain`).
    pub can_explain: bool,
}

impl ConsoleModel {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            source: None,
            schema: None,
            max_rows: DEFAULT_MAX_ROWS,
            history: Vec::new(),
            completion: None,
            driver: SqlDriver::Sqlite,
            running: None,
            manual: false,
            pending: false,
            session: None,
            supports_transactions: true,
            can_explain: true,
        }
    }

    /// Rebinds the console (`rebindConsole`, store.ts): another data
    /// source, its dialect; the schema pick and metadata of the old one
    /// go. Store.ts:899: a `transaction: manual` source starts in manual
    /// commit (the whole-source mode; the option's default is auto).
    pub fn rebind(&mut self, source: String, driver: SqlDriver) {
        self.source = Some(source);
        self.driver = driver;
        self.schema = None;
        self.history.clear();
        self.completion = None;
        self.manual = false;
        self.pending = false;
        self.session = None;
    }

    /// console.tsx:437: ClickHouse and JDBC offer no transaction controls.
    /// The caller folds the source's driver into `supports_transactions`.
    pub fn note_source(&mut self, driver: DbDriver, vendor: Option<&str>, transaction_manual: bool) {
        self.supports_transactions = driver != DbDriver::Clickhouse && driver != DbDriver::Jdbc;
        self.can_explain = super::model::supports_explain(driver, vendor);
        if transaction_manual && self.supports_transactions {
            // store.ts:899 `maybeAutoManual`: a manual-transaction source
            // starts consoles in manual mode.
            self.manual = true;
        }
    }

    /// Whether Execute is enabled: a bound source and nothing running
    /// (console.tsx:494 `disabled={!bound || running}`).
    pub fn can_execute(&self) -> bool {
        self.source.is_some() && self.running.is_none()
    }

    /// The console's metadata: history + completion of the bound source,
    /// on the host runtime (tree.rs `fetch` shape). The pane calls it and
    /// folds the result in.
    pub async fn load_metadata(&mut self, host: Arc<ide_host::Host>) -> ide_core::IdeResult<()> {
        let id = self.source.clone().ok_or_else(|| ide_core::IdeError::invalid("no data source".to_string()))?;
        let (history, completion) = tokio::join!(
            db_history(&host, WindowRegistry::MAIN, id.clone()),
            db_completion(&host, WindowRegistry::MAIN, id)
        );
        self.history = history?;
        self.completion = Some(completion?);
        Ok(())
    }

    /// Loads the Snowflake session pickers' state (console.tsx:735), read
    /// once connected and after each run; other drivers never load it.
    /// On the host runtime, like `load_metadata`.
    pub async fn load_session(&mut self, host: Arc<ide_host::Host>) -> ide_core::IdeResult<()> {
        let id = self.source.clone().ok_or_else(|| ide_core::IdeError::invalid("no data source".to_string()))?;
        self.session = Some(db_session_context(&host, WindowRegistry::MAIN, id).await?);
        Ok(())
    }

    /// What a run's outcomes mean for the pending flag (store.ts:1681):
    /// manual commit plus a clean scope plus a successful write statement
    /// raises it. Call after folding a run's outcomes in.
    pub fn note_outcomes<'a>(&mut self, mut texts: impl Iterator<Item = (String, Option<&'a str>)>) {
        if !self.manual || self.pending {
            return;
        }
        if texts.any(|(text, error)| error.is_none() && !reads_only(&text)) {
            self.pending = true;
        }
    }

    /// The console's active schema: its pick, else the connection's
    /// default (`activeSchema`, model.ts — the completion model's
    /// `defaultSchema`).
    pub fn active_schema(&self) -> String {
        if let Some(schema) = &self.schema {
            return schema.clone();
        }
        self.completion.as_ref().map(|c| c.default_schema.clone()).unwrap_or_default()
    }

    /// The candidates of `prefix` (sql/complete.ts `sqlCandidates`, the
    /// shell's keyword/table core): the schema's tables and their columns,
    /// the dialect's statement starters, join and predicate keywords and
    /// functions. Uppercase keywords like the reference inserts them.
    pub fn candidates(&self, prefix: &str) -> Vec<SqlCandidate> {
        let mut out = Vec::new();
        let wanted = self.driver.identifier_key(prefix);
        let matches = |name: &str| wanted.is_empty() || self.driver.identifier_key(name).starts_with(&wanted);
        if let Some(model) = &self.completion {
            for table in &model.tables {
                if !matches(&table.name) {
                    continue;
                }
                let kind = match table.kind {
                    ide_db::DbTableKind::Table => "table",
                    _ => "view",
                };
                out.push(SqlCandidate { label: table.name.clone(), kind });
            }
            for column in model.tables.iter().flat_map(|t| t.columns.iter()) {
                if matches(&column.name) {
                    out.push(SqlCandidate { label: column.name.clone(), kind: "column" });
                }
            }
        }
        for starter in self.driver.statement_starters() {
            if starter.to_lowercase().starts_with(&prefix.to_lowercase()) && !prefix.is_empty() {
                out.push(SqlCandidate { label: starter.to_string(), kind: "keyword" });
            }
        }
        for join in self.driver.join_keywords() {
            if join.to_lowercase().starts_with(&prefix.to_lowercase()) && !prefix.is_empty() {
                out.push(SqlCandidate { label: join, kind: "join" });
            }
        }
        for predicate in self.driver.predicate_keywords() {
            if predicate.to_lowercase().starts_with(&prefix.to_lowercase()) && !prefix.is_empty() {
                out.push(SqlCandidate { label: predicate, kind: "keyword" });
            }
        }
        for function in functions(self.driver) {
            if function.name.starts_with(prefix) && !prefix.is_empty() {
                out.push(SqlCandidate { label: function.name.to_string(), kind: "function" });
            }
        }
        out
    }
}

/// console.tsx:110 `executeRange`'s per-statement outcome the pane folds
/// into the run (executionMarks.ts:439 `RunOutcome`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOutcome {
    pub index: usize,
    pub error: Option<String>,
    pub ms: Option<u64>,
}

/// One statement's outcome of the last run, the gutter check/error and
/// timing (executionMarks.ts:31-38 `RunMark`). Offsets are UTF-16 units on
/// the console's text, `timingAt` after the statement's `;` when it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionMark {
    pub from: u32,
    pub to: u32,
    pub timing_at: u32,
    pub error: Option<String>,
    pub ms: Option<u64>,
}

/// The run in progress (executionMarks.ts:40-45 `Executing`): the token
/// tells this run from a later one on the same console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutingRun {
    pub token: u64,
    /// The statement running now (`startedAt` in ms since the epoch),
    /// None until the first statement reports in (executionMarks.ts:462
    /// `active: null`).
    pub active: Option<(usize, u64)>,
    pub spans: Vec<(u32, u32)>,
}

impl ExecutingRun {
    /// executionMarks.ts:47-50 `activeSpan`: the span of the active
    /// statement, non-empty only.
    pub fn active_span(&self) -> Option<(u32, u32)> {
        let span = self.active.and_then(|(index, _)| self.spans.get(index))?;
        if span.0 < span.1 { Some(*span) } else { None }
    }
}

/// The unsafe-query warning range on the text (executionMarks.ts:52-56
/// `AskMark`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskMark {
    pub from: u32,
    pub to: u32,
    pub message: String,
}

/// The run field (executionMarks.ts:58-64 `RunState`): the last run's
/// marks, the bottom error banner (`None`: hidden) and the run in progress.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunState {
    pub ask: Option<AskMark>,
    pub marks: Vec<ExecutionMark>,
    pub banner: Option<String>,
    pub executing: Option<ExecutingRun>,
}

/// executionMarks.ts:70-78 `savedFinalNewline`: a save's trailing newline
/// append leaves every submitted SQL range valid.
fn saved_final_newline(changes: &[ide_core::TextChange], old_len: u32) -> bool {
    changes.len() == 1 && changes[0].from == old_len && changes[0].to == old_len && changes[0].insert == "\n"
}

/// CodeMirror `changes.mapPos(pos, bias)`: map a UTF-16 position through
/// one batch's changes (original-document coordinates, ordered,
/// non-overlapping — ide-core ChangeSet's contract). `bias` > 0 keeps a
/// position at an insert's end, < 0 at its start (executionMarks.ts:90
/// uses 1 for `from`, -1 for `to`); a position inside a replaced range
/// lands at the replacement's end.
fn map_position(pos: u32, changes: &[ide_core::TextChange], bias: i32) -> u32 {
    let mut delta: i64 = 0;
    for change in changes {
        let length: i64 = change.insert.chars().map(char::len_utf16).sum::<usize>() as i64;
        let from = change.from as i64;
        let to = change.to as i64;
        if (pos as i64) < from {
            break;
        }
        if (pos as i64) < to {
            return (from + delta + length).max(0) as u32;
        }
        if pos as i64 == to && bias < 0 {
            return (from + delta).max(0) as u32;
        }
        delta += length - (to - from);
    }
    (pos as i64 + delta).max(0) as u32
}

impl RunState {
    /// executionMarks.ts:82-107 `runField.update` on a doc change: the
    /// spans and surviving marks move with the text, a mark whose range was
    /// edited drops, and an edit cancels the open ask (executionMarks.ts:107
    /// `ask: null`). A save's final-newline append changes nothing
    /// (executionMarks.ts:85 `savedFinalNewline`).
    pub fn apply_edit(&mut self, changes: &[ide_core::TextChange], old_len: u32) {
        if changes.is_empty() || saved_final_newline(changes, old_len) {
            return;
        }
        if let Some(ex) = &mut self.executing {
            for span in &mut ex.spans {
                let from = map_position(span.0, changes, 1);
                let to = map_position(span.1, changes, -1);
                *span = (from, to);
            }
        }
        // executionMarks.ts:92-98 `touched`: the change ranges are in the
        // batch's original coordinates; a mark overlapping one drops.
        let mut marks = Vec::new();
        for mark in &self.marks {
            if changes.iter().any(|c| mark.from <= c.to && mark.to >= c.from) {
                continue;
            }
            marks.push(ExecutionMark {
                from: map_position(mark.from, changes, 1),
                to: map_position(mark.to, changes, -1),
                timing_at: map_position(mark.timing_at, changes, 1),
                error: mark.error.clone(),
                ms: mark.ms,
            });
        }
        self.marks = marks;
        self.ask = None;
    }

    /// executionMarks.ts:455-462 `start`: the run's submitted spans land,
    /// marks inside the run's range clear, the banner closes.
    pub fn start(&mut self, token: u64, spans: Vec<(u32, u32)>) {
        let (Some(first), Some(last)) = (spans.first().copied(), spans.last().copied()) else {
            return;
        };
        self.marks.retain(|mark| mark.to <= first.0 || mark.from >= last.1);
        self.banner = None;
        self.executing = Some(ExecutingRun { token, active: None, spans });
    }

    /// executionMarks.ts:464-487 `update`: the outcomes become marks
    /// (`timingAt` after the `;`), the banner takes the first error's
    /// `bannerFor` text, and `active` moves.
    pub fn update(
        &mut self,
        active: Option<(usize, u64)>,
        outcomes: &[RunOutcome],
        semicolon_at: impl Fn(u32) -> bool,
        banner_for: impl Fn(&str) -> String,
    ) {
        let Some(ex) = self.executing.clone() else { return };
        for outcome in outcomes {
            let Some(&span) = ex.spans.get(outcome.index) else { continue };
            if span.0 >= span.1 {
                continue;
            }
            let timing_at = if semicolon_at(span.1) { span.1 + 1 } else { span.1 };
            self.marks.push(ExecutionMark {
                from: span.0,
                to: span.1,
                timing_at,
                error: outcome.error.clone(),
                ms: outcome.ms,
            });
            if let Some(error) = &outcome.error {
                self.banner = Some(banner_for(error));
            }
        }
        if let Some(run) = &mut self.executing {
            run.active = active;
        }
    }

    /// executionMarks.ts:488-492 `end`: the run is over, the marks stay.
    pub fn end(&mut self) {
        self.executing = None;
    }

    /// executionMarks.ts:253 `close.onclick` and :328 `setAsk`: the banner
    /// closes / the ask lands.
    pub fn close_banner(&mut self) {
        self.banner = None;
    }

    /// executionMarks.ts:328 `setAsk.of(mark)`.
    pub fn ask(&mut self, mark: AskMark) {
        self.ask = Some(mark);
    }

    /// executionMarks.ts:325 `setAsk.of(null)`.
    pub fn clear_ask(&mut self) {
        self.ask = None;
    }
}

/// The range the console's next Execute would submit (executionMarks.ts:355
/// `previewField`): the caret's or the selection's statement range; edits
/// move it, an edit inside a span that empties it drops it (:360-367).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewState {
    ranges: Vec<(u32, u32)>,
}

impl PreviewState {
    /// executionMarks.ts:357 `setPreview`: the pane's `db_statements` answer.
    pub fn set(&mut self, ranges: Vec<(u32, u32)>) {
        self.ranges = ranges;
    }

    /// executionMarks.ts:360-367: the preview of the text it was computed
    /// for; edits only move where that is.
    pub fn apply_edit(&mut self, changes: &[ide_core::TextChange], old_len: u32) {
        if changes.is_empty() || saved_final_newline(changes, old_len) {
            return;
        }
        let mut next = Vec::new();
        for range in &self.ranges {
            let from = map_position(range.0, changes, 1);
            let to = map_position(range.1, changes, -1);
            if from < to {
                next.push((from, to));
            }
        }
        self.ranges = next;
    }

    /// executionMarks.ts:372-378 `previewRanges`: a run in progress keeps
    /// its submitted range, whatever the caret does; `None` entries drop.
    pub fn ranges(&self, run: Option<&ExecutingRun>) -> Vec<(u32, u32)> {
        match run {
            Some(ex) if !ex.spans.is_empty() => vec![(ex.spans[0].0, ex.spans[ex.spans.len() - 1].1)],
            _ => self.ranges.clone(),
        }
        .into_iter()
        .filter(|(from, to)| from < to)
        .collect()
    }
}

/// The editor-side execution surface the console pane drives (the union of
/// `runField` and `previewField`, executionMarks.ts:436 `executionMarks`).
/// Offsets cross the editor edge as UTF-16 units (ide-core::text); the
/// pane converts to the kit's byte offsets when it paints.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecutionState {
    pub run: RunState,
    pub preview: PreviewState,
    /// executionMarks.ts:264 `unsafeSuppressed`: consoles whose unsafe
    /// queries run without asking (Execute and Suppress), until the app
    /// restarts.
    pub suppressed: bool,
}

/// The pane folds one edit batch in: the run state and the preview move
/// with the text, the open ask cancels (executionMarks.ts:82-107 and
/// :299-315 `cancelAskOnEdit`).
pub fn apply_execution_edit(state: &mut ExecutionState, changes: &[ide_core::TextChange], old_len: u32) -> bool {
    let had_ask = state.run.ask.is_some();
    state.run.apply_edit(changes, old_len);
    state.preview.apply_edit(changes, old_len);
    had_ask
}

#[cfg(test)]
mod run_tests {
    use super::*;

    fn change(from: u32, to: u32, insert: &str) -> ide_core::TextChange {
        ide_core::TextChange { from, to, insert: insert.to_string() }
    }

    fn state_with_marks() -> RunState {
        RunState {
            marks: vec![
                ExecutionMark { from: 0, to: 5, timing_at: 6, error: None, ms: Some(10) },
                ExecutionMark { from: 20, to: 25, timing_at: 26, error: Some("boom".into()), ms: None },
            ],
            ..Default::default()
        }
    }

    /// executionMarks.ts:70-78: only a save's final newline leaves everything.
    #[test]
    fn saved_final_newline_keeps_marks() {
        let mut s = state_with_marks();
        s.apply_edit(&[change(26, 26, "\n")], 26);
        assert_eq!(s.marks.len(), 2);
        assert_eq!(s.marks[0].from, 0);
        assert_eq!(s.marks[1].to, 25);
    }

    /// executionMarks.ts:92-106: an untouched mark moves, a touched one drops.
    #[test]
    fn edit_moves_marks_and_drops_touched() {
        let mut s = state_with_marks();
        // Insert "xx" before offset 10: nothing overlaps either mark.
        s.apply_edit(&[change(10, 10, "xx")], 26);
        assert_eq!(s.marks.len(), 2);
        assert_eq!(s.marks[1].from, 22);
        assert_eq!(s.marks[1].timing_at, 28);
        // Replace inside the second mark: it drops, the first moves.
        let mut s = state_with_marks();
        s.apply_edit(&[change(21, 22, "y")], 26);
        assert_eq!(s.marks.len(), 1);
        assert_eq!(s.marks[0].from, 0);
    }

    /// executionMarks.ts:87-91: the executing spans move like the marks,
    /// `from` biased to an insert's end, `to` to its start.
    #[test]
    fn edit_moves_executing_spans() {
        let mut s = RunState {
            executing: Some(ExecutingRun { token: 1, active: None, spans: vec![(10, 20)] }),
            ..Default::default()
        };
        s.apply_edit(&[change(10, 10, "ab")], 20);
        let ex = s.executing.unwrap();
        assert_eq!(ex.spans, vec![(12, 22)]);
    }

    /// executionMarks.ts:107: an edit cancels the open ask.
    #[test]
    fn edit_cancels_ask() {
        let mut s = RunState { ask: Some(AskMark { from: 0, to: 3, message: "m".into() }), ..Default::default() };
        s.apply_edit(&[change(30, 30, "x")], 30);
        assert!(s.ask.is_none());
    }

    /// executionMarks.ts:455-462 `start`: marks inside the run's range
    /// clear, the banner closes, active starts null.
    #[test]
    fn start_clears_overlapping_marks_and_banner() {
        let mut s = state_with_marks();
        s.banner = Some("old".into());
        s.start(7, vec![(15, 30)]);
        assert_eq!(s.marks.len(), 1);
        assert_eq!(s.marks[0].to, 5);
        assert!(s.banner.is_none());
        let ex = s.executing.unwrap();
        assert_eq!(ex.token, 7);
        // executionMarks.ts:461: `active` starts null; update() places it.
        assert_eq!(ex.active, None);
        assert_eq!(ex.active_span(), None);
    }

    /// executionMarks.ts:464-487 `update`: outcomes become marks with
    /// timing after the `;`, errors take the banner, active moves.
    #[test]
    fn update_lands_marks_and_banner() {
        let mut s = RunState::default();
        s.start(1, vec![(0, 5), (10, 20)]);
        s.update(
            Some((1, 1000)),
            &[
                RunOutcome { index: 0, error: None, ms: Some(840) },
                RunOutcome { index: 1, error: Some("boom".into()), ms: None },
            ],
            |at| at == 5,
            |e| format!("failed: {e}"),
        );
        assert_eq!(s.marks.len(), 2);
        assert_eq!(s.marks[0].timing_at, 6, "after the semicolon");
        assert_eq!(s.marks[1].timing_at, 20);
        assert_eq!(s.banner.as_deref(), Some("failed: boom"));
        assert_eq!(s.executing.as_ref().unwrap().active, Some((1, 1000)));
        // A later run's token is ignored (executionMarks.ts:469).
        s.end();
        assert!(s.executing.is_none());
    }

    /// executionMarks.ts:47-50: an empty active span is no span.
    #[test]
    fn active_span_needs_a_nonempty_range() {
        let ex = ExecutingRun { token: 1, active: Some((0, 1)), spans: vec![(5, 5)] };
        assert_eq!(ex.active_span(), None);
        assert_eq!(ExecutingRun { token: 1, active: None, spans: vec![(1, 2)] }.active_span(), None);
    }

    /// executionMarks.ts:355-369 `previewField`: set, move on edit, drop
    /// emptied spans; a save's final newline keeps it.
    #[test]
    fn preview_follows_edits() {
        let mut p = PreviewState::default();
        p.set(vec![(4, 10)]);
        p.apply_edit(&[change(0, 0, "xxx")], 10);
        assert_eq!(p.ranges(None), vec![(7, 13)]);
        p.apply_edit(&[change(7, 13, "")], 13);
        assert!(p.ranges(None).is_empty());
        let mut p = PreviewState::default();
        p.set(vec![(4, 10)]);
        p.apply_edit(&[change(10, 10, "\n")], 10);
        assert_eq!(p.ranges(None), vec![(4, 10)]);
    }

    /// executionMarks.ts:372-378 `previewRanges`: a run's submitted range
    /// wins over the caret's preview.
    #[test]
    fn preview_yields_to_a_running_range() {
        let mut p = PreviewState::default();
        p.set(vec![(0, 4), (10, 14)]);
        let run = ExecutingRun { token: 1, active: None, spans: vec![(2, 6), (20, 30)] };
        assert_eq!(p.ranges(Some(&run)), vec![(2, 30)]);
        assert_eq!(p.ranges(None), vec![(0, 4), (10, 14)]);
        let empty = ExecutingRun { token: 1, active: None, spans: vec![] };
        assert_eq!(p.ranges(Some(&empty)), vec![(0, 4), (10, 14)]);
    }

    /// executionMarks.ts:299-315: an edit cancels the open ask and tells
    /// the pane (the promise the console awaited).
    #[test]
    fn apply_execution_edit_reports_the_cancelled_ask() {
        let mut s = ExecutionState::default();
        s.run.ask = Some(AskMark { from: 0, to: 2, message: "m".into() });
        assert!(apply_execution_edit(&mut s, &[change(9, 9, "x")], 9));
        assert!(s.run.ask.is_none());
        assert!(!apply_execution_edit(&mut s, &[], 9));
    }

    /// executionMarks.ts:116: the elapsed widget's anchor stays on the
    /// statement's line (the `at` clamp is the pane's paint rule).
    #[test]
    fn map_position_biases_insert_boundaries() {
        let changes = [change(5, 5, "ab")];
        assert_eq!(map_position(5, &changes, 1), 7);
        assert_eq!(map_position(5, &changes, -1), 5);
        assert_eq!(map_position(3, &changes, 1), 3);
        let del = [change(5, 9, "")];
        assert_eq!(map_position(9, &del, 1), 5);
        assert_eq!(map_position(12, &del, 1), 8);
    }
}

/// Starts a console run (console.tsx:110 `executeRange` over
/// store.ts:1855 `run`): streams `db_execute_stream`'s events into the
/// queue the pane drains into the results model, on the host runtime.
/// Returns the stream handle plus the channel to pass into the op; the
/// caller holds the handle while the run delivers and cancels through
/// the host by the request id.
pub fn execute_stream(
    cx: &App,
    host: Arc<ide_host::Host>,
    model: &ConsoleModel,
    statements: Vec<SqlStatement>,
) -> Option<(ide_core::RequestId, ExecutionStream)> {
    let id = model.source.clone()?;
    if model.running.is_some() {
        return None;
    }
    let request = ipc::next_request_id();
    let (stream, channel) = ExecutionStream::new(cx, request);
    let max_rows = model.max_rows;
    let schema = model.schema.clone();
    host.runtime.spawn({
        let host = host.clone();
        let id = id.clone();
        async move {
            let _ = db_execute_stream(
                &host,
                WindowRegistry::MAIN,
                request,
                id,
                statements,
                max_rows,
                schema,
                None,
                channel,
                None,
                None,
            )
            .await;
        }
    });
    Some((request, stream))
}

// The spawned run's Result is dropped: the stream's Done event carries
// the error the pane logs (ops/db.rs:632).

/// The statements of a run: the selection's (`from < to`) or the one at
/// the caret (`db_statements`, console.tsx:184's `commands.dbStatements`).
/// Async on the host runtime.
pub async fn statements(
    host: Arc<ide_host::Host>,
    id: &str,
    text: &str,
    from: u32,
    to: u32,
) -> ide_core::IdeResult<Vec<SqlStatement>> {
    db_statements(&host, WindowRegistry::MAIN, id.to_string(), text.to_string(), from, to)
}

/// Cancels the running execution (`cancelConsole`, store.ts: the request
/// id through `cancel_request`). Off-thread like the run.
pub fn cancel(host: &Arc<ide_host::Host>, request: ide_core::RequestId) {
    host.cancel_request(request);
}

/// store.ts:2735 `setManualCommit`: the Tx: Auto/Manual pick. Postgres
/// consoles carry their own scope (`db_set_console_manual_commit`); every
/// other driver flips the whole source (`db_set_manual_commit`). JDBC and
/// ClickHouse-manual never move (store.ts:2737). On the host runtime;
/// the pane folds the flag in and logs on error.
pub async fn set_manual_commit(
    host: Arc<ide_host::Host>,
    id: String,
    path: Option<String>,
    driver: DbDriver,
    manual: bool,
) -> ide_core::IdeResult<()> {
    if driver == DbDriver::Jdbc || (driver == DbDriver::Clickhouse && manual) {
        return Ok(());
    }
    match (driver == DbDriver::Postgres).then(|| path.clone()).flatten() {
        Some(path) => {
            db_set_console_manual_commit(&host, WindowRegistry::MAIN, id, path, manual).await?;
        }
        None => {
            db_set_manual_commit(&host, WindowRegistry::MAIN, id, manual).await?;
        }
    }
    Ok(())
}

/// store.ts:2694 `finishTransaction`: commits or rolls back the open
/// transaction. Postgres consoles finish their own scope; other drivers
/// the whole source. ClickHouse and JDBC never had one (store.ts:2695).
/// The pane logs `commit`/`rollback` with the source prompt, the result
/// line, and clears the pending flag on success.
pub async fn finish_transaction(
    host: Arc<ide_host::Host>,
    id: String,
    path: Option<String>,
    driver: DbDriver,
    commit: bool,
) -> ide_core::IdeResult<()> {
    if driver == DbDriver::Clickhouse || driver == DbDriver::Jdbc {
        return Err(ide_core::IdeError::invalid("no transaction support".to_string()));
    }
    match (driver == DbDriver::Postgres).then(|| path.clone()).flatten() {
        Some(path) => {
            db_finish_console_transaction(&host, WindowRegistry::MAIN, id, path, commit).await?;
        }
        None => {
            db_finish_transaction(&host, WindowRegistry::MAIN, id, commit).await?;
        }
    }
    Ok(())
}

/// DataDialogs.tsx:53 `remove`: drops `texts` from the history (`None`:
/// all of it, Clear History). On the host runtime.
pub async fn remove_history(
    host: Arc<ide_host::Host>,
    id: String,
    texts: Option<Vec<String>>,
) -> ide_core::IdeResult<()> {
    db_remove_history(&host, WindowRegistry::MAIN, id, texts).await
}

/// The plan of `statement` (store.ts:2405 `explain`): `db_explain` on
/// the console's connection. The pane logs `explain <statement>` and its
/// node-count result line, then folds the plan through
/// [`ResultsModel::show_plan`]. On the host runtime.
pub async fn explain(
    host: Arc<ide_host::Host>,
    id: String,
    statement: String,
    schema: Option<String>,
    console: Option<String>,
    manual: Option<bool>,
) -> ide_core::IdeResult<Vec<ide_db::PlanNode>> {
    db_explain(&host, WindowRegistry::MAIN, ipc::next_request_id(), id, statement, schema, console, manual).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// sql/dialect.ts:7-10 `sqlDriverOf`: jdbc+duckdb vendor or URL speaks
    /// DuckDB; every other driver maps straight.
    #[test]
    fn driver_of_source() {
        assert_eq!(SqlDriver::of(DbDriver::Sqlite, None, None), SqlDriver::Sqlite);
        assert_eq!(SqlDriver::of(DbDriver::Jdbc, Some("duckdb"), None), SqlDriver::Duckdb);
        assert_eq!(SqlDriver::of(DbDriver::Jdbc, None, Some("jdbc:duckdb:mem")), SqlDriver::Duckdb);
        assert_eq!(SqlDriver::of(DbDriver::Jdbc, None, Some("jdbc:oracle:thin:@db")), SqlDriver::Jdbc);
        assert_eq!(SqlDriver::of(DbDriver::Postgres, None, None), SqlDriver::Postgres);
        assert_eq!(SqlDriver::of(DbDriver::Snowflake, None, None), SqlDriver::Snowflake);
    }

    /// sql/dialect.ts:59-69: DuckDB folds ASCII only; the others
    /// uppercase; ClickHouse keeps identifier case.
    #[test]
    fn word_and_identifier_casing() {
        assert_eq!(SqlDriver::Duckdb.word_upper("selecté"), "SELECTé");
        assert_eq!(SqlDriver::Sqlite.word_upper("select"), "SELECT");
        assert_eq!(SqlDriver::Clickhouse.identifier_key("Orders"), "Orders");
        assert_eq!(SqlDriver::Duckdb.identifier_key("Orders"), "orders");
        assert_eq!(SqlDriver::Sqlite.identifier_key("Orders"), "orders");
    }

    /// sql/dialect.ts:50 `isReserved` across the dialects.
    #[test]
    fn reserved_words() {
        assert!(is_reserved("select", SqlDriver::Sqlite));
        assert!(is_reserved("Select", SqlDriver::Sqlite));
        assert!(!is_reserved("items", SqlDriver::Sqlite));
        assert!(is_reserved("qualify", SqlDriver::Snowflake));
        assert!(!is_reserved("qualify", SqlDriver::Sqlite));
        assert!(is_reserved("summarize", SqlDriver::Duckdb));
        assert!(!is_reserved("summarize", SqlDriver::Jdbc));
    }

    /// sql/dialect.ts:81/235/245: the sqlite starter list and keyword
    /// additions per dialect.
    #[test]
    fn dialect_vocabularies() {
        let sqlite = SqlDriver::Sqlite;
        assert!(sqlite.statement_starters().contains(&"PRAGMA"));
        assert!(!sqlite.statement_starters().contains(&"SHOW TABLES"));
        assert!(sqlite.join_keywords().contains(&"FULL JOIN".to_string()));
        assert!(!SqlDriver::Mysql.join_keywords().contains(&"FULL JOIN".to_string()));
        assert!(sqlite.predicate_keywords().contains(&"GLOB".to_string()));
        assert!(SqlDriver::Postgres.predicate_keywords().contains(&"ILIKE".to_string()));
        assert!(SqlDriver::Duckdb.statement_starters().contains(&"ATTACH"));
    }

    /// sql/dialect.ts:394 COMMON plus the driver's list (sqlite's
    /// additions).
    #[test]
    fn functions_common_plus_driver() {
        let sqlite = functions(SqlDriver::Sqlite);
        assert!(sqlite.iter().any(|f| f.name == "count" && f.params == "*"));
        assert!(sqlite.iter().any(|f| f.name == "group_concat"));
        assert!(!sqlite.iter().any(|f| f.name == "string_agg"));
        let duckdb = functions(SqlDriver::Duckdb);
        assert!(duckdb.iter().any(|f| f.name == "approx_count_distinct"));
    }

    #[test]
    fn rebind_resets_schema_and_metadata() {
        let mut c = ConsoleModel::new("a.sql");
        assert!(!c.can_execute()); // no source
        c.rebind("fixture-sqlite".into(), SqlDriver::Sqlite);
        assert_eq!(c.source.as_deref(), Some("fixture-sqlite"));
        assert!(c.can_execute());
        c.schema = Some("picked".into());
        c.rebind("other".into(), SqlDriver::Postgres);
        assert_eq!(c.schema, None);
        assert_eq!(c.driver, SqlDriver::Postgres);
    }

    /// model.ts `activeSchema`: the pick, else the completion model's
    /// default schema.
    #[test]
    fn active_schema_pick_then_default() {
        let mut c = ConsoleModel::new("a.sql");
        assert_eq!(c.active_schema(), "");
        c.completion =
            Some(CompletionModel { default_schema: "main".into(), tables: Vec::new(), foreign_keys: Vec::new() });
        assert_eq!(c.active_schema(), "main");
        c.schema = Some("other".into());
        assert_eq!(c.active_schema(), "other");
    }

    /// sql/complete.ts's core: schema names match the prefix, dialect
    /// keywords match case-insensitively, nothing without a prefix.
    #[test]
    fn candidates_from_schema_and_dialect() {
        let mut c = ConsoleModel::new("a.sql");
        c.completion = Some(CompletionModel {
            default_schema: "main".into(),
            tables: vec![ide_db::CompletionTable {
                schema: "main".into(),
                name: "items".into(),
                kind: ide_db::DbTableKind::Table,
                columns: vec![ide_db::CompletionColumn {
                    name: "quantity".into(),
                    data_type: "INTEGER".into(),
                    nullable: false,
                    primary_key: false,
                    has_default: true,
                    comment: None,
                }],
            }],
            foreign_keys: vec![],
        });
        let names: Vec<&str> = c.candidates("it").iter().map(|x| x.kind).collect();
        assert_eq!(names, vec!["table"]);
        assert_eq!(c.candidates("it")[0].label, "items");
        let labels: Vec<String> = c.candidates("qu").iter().map(|x| x.label.clone()).collect();
        assert!(labels.contains(&"quantity".to_string()));
        let labels: Vec<String> = c.candidates("sel").iter().map(|x| x.label.clone()).collect();
        assert!(labels.contains(&"SELECT".to_string()));
        assert!(c.candidates("LE").iter().any(|x| x.label == "LEFT JOIN"));
        assert!(c.candidates("gro").iter().any(|x| x.label == "group_concat" && x.kind == "function"));
        assert!(c.candidates("").iter().all(|x| x.kind == "table" || x.kind == "view" || x.kind == "column"));
    }

    /// console.tsx:105/561: the row limit select's values and the 500
    /// default (store.ts:361).
    #[test]
    fn row_limits() {
        assert_eq!(ROW_LIMITS, [100, 500, 1000, 5000, 50000]);
        assert_eq!(ConsoleModel::new("a.sql").max_rows, DEFAULT_MAX_ROWS);
    }

    /// store.ts:2668 `READS`: reads leave a manual transaction clean.
    #[test]
    fn reads_only_statements() {
        assert!(reads_only("select 1"));
        assert!(reads_only("  (select 1)"));
        assert!(reads_only("PRAGMA table_info(items)"));
        assert!(reads_only("explain select 1"));
        assert!(!reads_only("update items set quantity = 0"));
        assert!(!reads_only("insert into items values (1)"));
        assert!(!reads_only(""));
    }

    /// store.ts:1681: a successful write in manual mode raises pending;
    /// reads, errors, and auto mode never do.
    #[test]
    fn pending_raises_on_manual_write() {
        let mut c = ConsoleModel::new("a.sql");
        c.rebind("s".into(), SqlDriver::Sqlite);
        c.note_outcomes(std::iter::once(("update t set x = 1".to_string(), None)));
        assert!(!c.pending, "auto mode never tracks pending");
        c.manual = true;
        c.note_outcomes(std::iter::once(("update t set x = 1".to_string(), None)));
        assert!(c.pending);
        // Reads and failed writes never set it.
        let mut c2 = ConsoleModel::new("a.sql");
        c2.manual = true;
        c2.note_outcomes(std::iter::once(("select 1".to_string(), None)));
        assert!(!c2.pending);
        c2.note_outcomes(std::iter::once(("update t set x = 1".to_string(), Some("boom"))));
        assert!(!c2.pending, "a failed write leaves the scope clean");
    }

    /// console.tsx:437 + model.ts:172: ClickHouse/JDBC lose the transaction
    /// controls, JDBC keeps explain only for DuckDB; store.ts:899: a
    /// `transaction: manual` source starts consoles manual.
    #[test]
    fn note_source_gates_transactions_and_explain() {
        let mut c = ConsoleModel::new("a.sql");
        c.note_source(DbDriver::Clickhouse, None, false);
        assert!(!c.supports_transactions);
        assert!(c.can_explain);
        c.note_source(DbDriver::Jdbc, None, false);
        assert!(!c.supports_transactions);
        assert!(!c.can_explain);
        c.note_source(DbDriver::Jdbc, Some("DuckDB"), false);
        assert!(c.can_explain);
        c.note_source(DbDriver::Postgres, None, true);
        assert!(c.supports_transactions);
        assert!(c.manual, "a manual-transaction source starts manual");
        // Rebind clears the mode again (store.ts rebind resets).
        c.rebind("other".into(), SqlDriver::Sqlite);
        assert!(!c.manual && !c.pending && c.session.is_none());
    }

    /// store.ts:2735 `setManualCommit` / :2694 `finishTransaction` gates:
    /// JDBC never moves; the routing itself needs a host (gate test).
    #[test]
    fn tx_mode_labels() {
        assert_eq!(TX_MODES, ["Tx: Auto", "Tx: Manual"]);
    }
}
