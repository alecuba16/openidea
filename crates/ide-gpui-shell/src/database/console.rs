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
//! Deferred with B8's slice: transaction mode pickers (Tx: Auto/Manual,
//! Commit/Roll Back — `db_set_console_manual_commit` /
//! `db_finish_console_transaction`), Explain Plan (`db_explain`, the
//! Query Plan tab), Snowflake session pickers, CSV mode.

use super::results::ExecutionStream;
use gpui_kit::gpui::App;
use ide_db::split::SqlStatement;
use ide_db::{CompletionModel, DbDriver, HistoryEntry};
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::db::{db_completion, db_execute_stream, db_history, db_statements};
use std::sync::Arc;

/// console.tsx:105 `ROW_LIMITS`: what the row-limit select offers.
pub const ROW_LIMITS: [u32; 5] = [100, 500, 1000, 5000, 50000];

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
        }
    }

    /// Rebinds the console (`rebindConsole`, store.ts): another data
    /// source, its dialect; the schema pick and metadata of the old one
    /// go.
    pub fn rebind(&mut self, source: String, driver: SqlDriver) {
        self.source = Some(source);
        self.driver = driver;
        self.schema = None;
        self.history.clear();
        self.completion = None;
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
}
