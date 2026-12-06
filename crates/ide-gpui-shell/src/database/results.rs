//! Result views over the B1 grid: result tabs (store.ts:99 `ResultTab`),
//! the Output log, statement status lines (store.ts:1635 `outcomeSummary`,
//! raw interpolation — no catalog), row paging (`db_execute` skip /
//! `db_result_row`, ResultsView.tsx:122 `pagerOf` + resultView.ts:484
//! `pageWindow`) and the `db_release_result` lifecycle
//! (store.ts:381-404). The surface rides the shell's editor plumbing;
//! the editor-kind registration hunk is rhino's (frozen editors/ files).
//!
//! Deferred per the plan's B8 ruling: the table data editor
//! (TableEditor/DataView: `db_table_page`, `db_apply_edits`), in-place
//! result editing, charts, the Query Plan tab, CSV viewer mode
//! (isCsvPath/csvModes — flagged to rhino), ER diagram.

use super::grid::GridModel;
use super::model::GridData;
use gpui_kit::gpui::App;
use ide_db::DbDriver;
use ide_db::split::SqlStatement;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::Channel;
use ide_host::ops::db::{ExecutionEvent, StatementOutcome, db_execute, db_explain, db_release_result, db_result_row};
use std::sync::Arc;

/// store.ts:96 `MAX_TABS`: unpinned tabs beyond it drop, oldest first.
pub const MAX_TABS: usize = 12;

/// store.ts:147 `MAX_OUTPUT`: the log keeps its last lines.
pub const MAX_OUTPUT: usize = 2000;

/// The catalog translator the result surfaces take (TS `t`).
pub type Tx<'a> = &'a dyn Fn(&str, &[(&str, &str)]) -> String;

/// ResultsView.tsx:122 `PAGE_SIZES`: what the page-size select offers.
pub const PAGE_SIZES: [u32; 4] = [10, 100, 500, 1000];

/// The Output pseudo-tab id (store.ts `OUTPUT_TAB`): never closes, shows
/// the log.
pub const OUTPUT_TAB: u64 = 0;

/// store.ts:135 `OutputLine`, one line of the Database output.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputLine {
    pub id: u64,
    /// Milliseconds since the epoch (store.ts:1618 `Date.now()`).
    pub time: f64,
    /// info | statement | result | error.
    pub kind: &'static str,
    pub text: String,
    /// The `main>` prompt of a statement line, bracketed by the caller.
    pub prompt: Option<String>,
}

/// One result set of a console run: store.ts:99 `ResultTab`, GPUI-free.
/// [`StatementOutcome`] is not `Debug`, so the tab carries the fields the
/// pane and tests read off it; equality is by `id` (the stable key).
#[derive(Clone)]
pub struct ResultTab {
    pub id: u64,
    /// `Result N` / `Result N-k` (store.ts:2216-2217, tx keys).
    pub title: String,
    pub path: String,
    pub source_id: String,
    pub schema: Option<String>,
    /// The statement and what it returned; `result: None` + `error:` for a
    /// failed one.
    pub outcome: StatementOutcome,
    /// The run that produced the tab: a run's own tabs never replace each
    /// other (store.ts:1386 `streamingResultTabs`).
    pub run: u64,
    /// Zero-based page of `outcome` (paging re-runs the query).
    pub page: u32,
    pub page_size: u32,
    /// Rows of the whole query, once counted.
    pub total: Option<u64>,
    /// Kept when the console runs again (Pin Tab).
    pub pinned: bool,
    /// A page read in flight.
    pub busy: bool,
    /// The Query Plan tab's plan (store.ts:109); `None`: a result tab.
    pub plan: Option<Vec<ide_db::PlanNode>>,
}

/// The pure store of the result views: result tabs, the active tab, the
/// output log and the id counters. GPUI-free so the tab lifecycle tests
/// like result-tabs.test.tsx.
#[derive(Default)]
pub struct ResultsModel {
    tabs: Vec<ResultTab>,
    active: u64,
    output: Vec<OutputLine>,
    next_tab: u64,
    next_line: u64,
    next_run: u64,
    /// Source ids whose results held a console (store.ts:398: postgres);
    /// their close releases with the console path.
    postgres_sources: Vec<String>,
}

impl ResultsModel {
    /// A store for the Explain flow only (console.tsx:509): no run, no
    /// channel — the shell keeps one per console path and fills the plan
    /// tab via `show_plan`.
    pub fn plan_only() -> Self {
        Self::default()
    }

    pub fn tabs(&self) -> &[ResultTab] {
        &self.tabs
    }

    pub fn active(&self) -> u64 {
        self.active
    }

    pub fn tab(&self, id: u64) -> Option<&ResultTab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn output(&self) -> &[OutputLine] {
        &self.output
    }

    pub fn active_tab(&self) -> Option<&ResultTab> {
        self.tab(self.active)
    }

    /// The driver-aware release scoping: the pane seeds which sources are
    /// postgres (store.ts:398 `sourceById(...)?.driver === "postgres"`).
    pub fn note_postgres(&mut self, id: &str) {
        if !self.postgres_sources.iter().any(|s| s == id) {
            self.postgres_sources.push(id.to_string());
        }
    }

    /// The grid of the active tab (the B1 `GridModel` over its page).
    /// `None` on the Output tab or a result without columns.
    pub fn active_grid(&self) -> Option<GridModel> {
        let result = self.active_tab()?.outcome.result.as_ref()?;
        Some(GridModel::new(GridData::from_query_result(result)))
    }

    /// Numbers a run for the titles (store.ts:2215 `runNumber ??=
    /// nextRun++`).
    pub fn begin_run(&mut self) -> u64 {
        self.next_run += 1;
        self.next_run
    }

    /// One completed statement of a run (store.ts:2205 `publish`): a
    /// result set becomes a selected tab — titled `Result N` /
    /// `Result N-k` through `t` — an error or plain DML only logs
    /// (store.ts:1676-1681). `index` is the statement's 1-based position
    /// in the run. Returns the tab id when one opened.
    #[allow(clippy::too_many_arguments)]
    pub fn outcome(
        &mut self,
        run_number: u64,
        index: usize,
        path: &str,
        source_id: &str,
        schema: Option<&str>,
        page_size: u32,
        outcome: StatementOutcome,
        t: Tx,
    ) -> Option<u64> {
        let text = outcome.statement.text.clone();
        let summary = outcome_summary(&outcome);
        let error = outcome.error.clone();
        // The statement and its answer log like the Output shows them
        // (store.ts:1676-1681), statement lines carry the schema prompt.
        let prompt = schema.map(|s| format!("{s}>"));
        self.log("statement", &text, prompt.as_deref());
        match error {
            Some(err) => {
                self.log("error", &format!("[{source_id}] {err}"), None);
                None
            }
            None => {
                self.log("result", &summary, None);
                let has_grid = outcome.result.as_ref().is_some_and(|r| !r.columns.is_empty());
                if !has_grid {
                    return None;
                }
                self.next_tab += 1;
                let title = if index == 1 {
                    t("Result {n}", &[("n", &run_number.to_string())])
                } else {
                    t("Result {n}-{index}", &[("n", &run_number.to_string()), ("index", &index.to_string())])
                };
                let id = self.next_tab;
                let tab = ResultTab {
                    id,
                    title,
                    path: path.to_string(),
                    source_id: source_id.to_string(),
                    schema: schema.map(str::to_owned),
                    outcome,
                    run: run_number,
                    page: 0,
                    page_size,
                    total: None,
                    pinned: false,
                    busy: false,
                    plan: None,
                };
                // The console's new result takes the place of its previous
                // runs' unpinned tabs, where the first of them was
                // (store.ts:2330 `replaceResults`); pinned ones and this
                // run's own tabs stay (its ids stream, :2216).
                let at = self
                    .tabs
                    .iter()
                    .position(|t| t.path == path && !t.pinned && t.plan.is_none() && t.run != run_number)
                    .unwrap_or(self.tabs.len());
                self.tabs.retain(|t| !(t.path == path && !t.pinned && t.plan.is_none() && t.run != run_number));
                self.tabs.insert(at.min(self.tabs.len()), tab);
                self.cap_tabs();
                self.active = id;
                Some(id)
            }
        }
    }

    /// Drops unpinned tabs beyond MAX_TABS, oldest first (store.ts:2340
    /// `capResults`; the streaming set drops with the run that owns it).
    fn cap_tabs(&mut self) {
        if self.tabs.len() <= MAX_TABS {
            return;
        }
        let mut extra = self.tabs.len() - MAX_TABS;
        self.tabs.retain(|t| {
            if t.pinned || extra == 0 {
                true
            } else {
                extra -= 1;
                false
            }
        });
    }

    /// One Output line (store.ts:1617 `outputLine`), newest last, capped.
    pub fn log(&mut self, kind: &'static str, text: &str, prompt: Option<&str>) {
        self.next_line += 1;
        let line = OutputLine {
            id: self.next_line,
            time: now_ms(),
            kind,
            text: text.to_string(),
            prompt: prompt.map(str::to_owned),
        };
        self.output.push(line);
        if self.output.len() > MAX_OUTPUT {
            let drop = self.output.len() - MAX_OUTPUT;
            self.output.drain(..drop);
        }
    }

    /// Publishes the plan, selecting its tab only if Explain still owns
    /// the selection (store.ts:2362 `showPlan`): it replaces the console's
    /// existing unpinned plan tab where it was, keeps its id and title.
    /// Returns the tab id.
    #[allow(clippy::too_many_arguments)]
    pub fn show_plan(
        &mut self,
        path: &str,
        source_id: &str,
        statement: SqlStatement,
        schema: Option<&str>,
        plan: Vec<ide_db::PlanNode>,
        select: bool,
        t: Tx,
    ) -> u64 {
        let title = t("Query Plan", &[]);
        let old = self.tabs.iter_mut().find(|r| r.path == path && r.plan.is_some() && !r.pinned);
        let id = match old {
            Some(old) => {
                old.outcome.statement = statement;
                old.schema = schema.map(str::to_owned);
                old.plan = Some(plan);
                old.id
            }
            None => {
                self.next_tab += 1;
                let id = self.next_tab;
                self.tabs.push(ResultTab {
                    id,
                    title,
                    path: path.to_string(),
                    source_id: source_id.to_string(),
                    schema: schema.map(str::to_owned),
                    outcome: StatementOutcome { statement, result: None, error: None },
                    run: self.next_run,
                    page: 0,
                    page_size: 0,
                    total: None,
                    pinned: false,
                    busy: false,
                    plan: Some(plan),
                });
                self.cap_tabs();
                id
            }
        };
        if select {
            self.active = id;
        }
        id
    }

    /// Selects tab `id` (`selectResult`, store.ts:2770).
    pub fn select(&mut self, id: u64) {
        self.active = id;
    }

    /// Pin Tab (store.ts:2822 `pinResult`).
    pub fn pin(&mut self, id: u64, pinned: bool) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.pinned = pinned;
        }
    }

    /// Closes tab `id`; the selection moves to its left neighbour, else
    /// right, else Output (closeResult, store.ts:2777). Returns what the
    /// caller must `db_release_result`: the statement, its schema and —
    /// for a postgres source — the console path it ran on
    /// (store.ts:393-404).
    pub fn close(&mut self, id: u64) -> Option<Release> {
        let index = self.tabs.iter().position(|t| t.id == id)?;
        let tab = self.tabs.remove(index);
        let neighbour = self.tabs.get(index.wrapping_sub(1)).or(self.tabs.get(index));
        if self.active == id {
            self.active = neighbour.map(|t| t.id).unwrap_or(OUTPUT_TAB);
        }
        let postgres = self.postgres_sources.iter().any(|s| s == &tab.source_id);
        Some(Release {
            source_id: tab.source_id,
            statement: tab.outcome.statement.text.clone(),
            schema: tab.schema,
            console: postgres.then_some(tab.path),
        })
    }

    /// Sets page state after a page read (patchResult, store.ts:2545).
    pub fn page_loaded(&mut self, id: u64, page: u32, page_size: u32, outcome: StatementOutcome) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.page = page;
            tab.page_size = page_size;
            tab.outcome = outcome;
        }
    }

    /// The counted total lands (countResult's patch).
    pub fn total_loaded(&mut self, id: u64, total: u64) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.total = Some(total);
        }
    }

    /// Marks the tab busy around a page read (`loadResultPage`,
    /// store.ts:2560).
    pub fn set_busy(&mut self, id: u64, busy: bool) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.busy = busy;
        }
    }

    /// Re-explains the plan tab (store.ts:2480 `rerunResult`'s plan branch).
    /// `driver` gates the postgres console scope (store.ts:1829); run on the
    /// host runtime.
    pub async fn reexplain_plan(
        host: Arc<ide_host::Host>,
        tab: &ResultTab,
        driver: DbDriver,
        manual: Option<bool>,
        schema: Option<String>,
    ) -> ide_core::IdeResult<Vec<ide_db::PlanNode>> {
        let console = (driver == DbDriver::Postgres).then(|| tab.path.clone());
        let manual = if console.is_some() { manual } else { None };
        db_explain(
            &host,
            WindowRegistry::MAIN,
            ipc::next_request_id(),
            tab.source_id.clone(),
            tab.outcome.statement.text.clone(),
            schema,
            console,
            manual,
        )
        .await
    }

    /// `db_release_result` for a closed tab, on the host runtime so the
    /// render thread never blocks (tree.rs `fetch` shape; errors are the
    /// reference's swallowed `.catch(() => {})`).
    pub fn release(host: Arc<ide_host::Host>, release: Release) {
        let runtime = host.runtime.clone();
        runtime.spawn(async move {
            let _ = db_release_result(
                &host,
                WindowRegistry::MAIN,
                release.source_id,
                release.statement,
                release.schema,
                release.console,
            );
        });
    }
}

/// What closing a result tab must release server-side (store.ts:381-404).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub source_id: String,
    pub statement: String,
    pub schema: Option<String>,
    /// The console path a postgres result ran on; `None` otherwise.
    pub console: Option<String>,
}

/// resultView.ts:501 `formatElapsed`: `840 ms`, `3.2 s`.
pub fn format_elapsed(ms: f64) -> String {
    if ms < 1000.0 { format!("{} ms", ms.round()) } else { format!("{:.1} s", ms / 1000.0) }
}

/// store.ts:1635 `outcomeSummary`: IDEA's summary line, raw interpolation
/// like the reference (no catalog).
pub fn outcome_summary(outcome: &StatementOutcome) -> String {
    let Some(r) = outcome.result.as_ref() else {
        return outcome.error.clone().unwrap_or_default();
    };
    let n = if r.columns.is_empty() { r.affected.unwrap_or(0.0) as usize } else { r.rows.len() };
    let unit = if n == 1 { "row" } else { "rows" };
    if r.columns.is_empty() {
        return format!("{n} {unit} affected in {}", format_elapsed(r.elapsed_ms));
    }
    let total = r.elapsed_ms;
    let execution = r.execution_ms.min(total);
    let limit = if r.has_more { " (limit reached)" } else { "" };
    format!(
        "{n} {unit} retrieved starting from 1 in {} (execution: {}, fetching: {}){limit}",
        format_elapsed(total),
        format_elapsed(execution),
        format_elapsed(total - execution),
    )
}

/// The pager's position (resultView.ts:473 `PageWindow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageWindow {
    pub first: u64,
    pub last: u64,
    pub total: Option<u64>,
    pub last_page: Option<u64>,
}

/// resultView.ts:484 `pageWindow`.
pub fn page_window(page: u32, page_size: u32, rows: usize, has_more: bool, total: Option<u64>) -> PageWindow {
    let offset = page as u64 * page_size as u64;
    let known = total.or(if has_more { None } else { Some(offset + rows as u64) });
    PageWindow {
        first: if rows > 0 { offset + 1 } else { 0 },
        last: offset + rows as u64,
        total: known,
        last_page: known.map(|k| k.saturating_sub(1) / page_size as u64),
    }
}

/// resultView.ts:496 `pageFetch`: a page is read by running the query
/// again; the backend reads past `skip`.
pub fn page_fetch(page: u32, page_size: u32) -> (u32, u32) {
    (page_size, page * page_size)
}

/// Whether running `text` again only reads (sql/readOnly.ts:15, the
/// shell's word-level port: a read verb starts it, a write word anywhere
/// stops it — strings and comments left to the host's SQL split).
pub fn is_read_only_query(text: &str) -> bool {
    let reads = ["select", "with", "values", "table", "show", "describe", "desc", "explain", "pragma"];
    let writes = ["insert", "update", "delete", "merge", "into", "nextval", "setval", "call", "exec", "execute"];
    let Some(first) = text.split_whitespace().next() else { return false };
    let first = first.trim_start_matches('(');
    if !reads.contains(&first.to_ascii_lowercase().as_str()) {
        return false;
    }
    !text
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|w| writes.contains(&w.to_ascii_lowercase().as_str()))
}

/// `select count(*) from (…)` over a query that can be a subquery
/// (store.ts:2592 `countQuery`); `None` otherwise.
pub fn count_query(text: &str) -> Option<String> {
    let trimmed = text.trim_start();
    let starts = |prefix: &str| trimmed.get(..prefix.len()).is_some_and(|s| s.eq_ignore_ascii_case(prefix));
    if !(trimmed.starts_with('(') || starts("select") || starts("with") || starts("values") || starts("table")) {
        return None;
    }
    Some(format!("select count(*) from (\n{}\n) q", text.trim()))
}

/// Whether the tab can show other pages (`pageable`, store.ts:2501).
pub fn pageable(tab: &ResultTab) -> bool {
    is_read_only_query(&tab.outcome.statement.text)
}

/// Whether its rows can be counted (`countable`, store.ts:2599).
pub fn countable(tab: &ResultTab) -> bool {
    pageable(tab) && count_query(&tab.outcome.statement.text).is_some()
}

/// What the pager shows between the arrows (ResultsView.tsx:174-221):
/// `1-500 of 501+`, tx key `{first}-{last} of {total}`.
pub fn pager_text(w: &PageWindow, t: Tx) -> String {
    let total = w.total.map(|n| n.to_string()).unwrap_or_else(|| format!("{}+", w.last + 1));
    t("{first}-{last} of {total}", &[("first", &w.first.to_string()), ("last", &w.last.to_string()), ("total", &total)])
}

/// The pager's moves: (previous, next, last) (ResultsView.tsx:165-168).
pub fn pager_moves(tab: &ResultTab, w: &PageWindow) -> (bool, bool, bool) {
    if !pageable(tab) || tab.busy {
        return (false, false, false);
    }
    let can_previous = tab.page > 0;
    let has_more = tab.outcome.result.as_ref().is_some_and(|r| r.has_more);
    let can_next = has_more;
    let can_last = !((!has_more && w.total.is_some()) || (w.total.is_none() && !countable(tab)));
    (can_previous, can_next, can_last)
}

/// Row `row` (from 0, over all pages) of tab `tab`, its cells whole:
/// `db_result_row` (store.ts:2506 `readResultRow`). Run on the host
/// runtime.
pub async fn read_row(
    host: Arc<ide_host::Host>,
    tab: &ResultTab,
    row: u32,
) -> ide_core::IdeResult<ide_db::QueryResult> {
    db_result_row(
        &host,
        WindowRegistry::MAIN,
        ipc::next_request_id(),
        tab.source_id.clone(),
        tab.outcome.statement.clone(),
        row,
        tab.schema.clone(),
        None,
        None,
    )
    .await
}

/// Reads the tab's page by running its query again with the skip the
/// backend reads past (`readResultPage`, store.ts:2516). Cells stay whole
/// (no cell limit).
pub async fn read_page(host: Arc<ide_host::Host>, tab: &ResultTab) -> ide_core::IdeResult<StatementOutcome> {
    let (max_rows, skip) = page_fetch(tab.page, tab.page_size.max(1));
    let mut outcomes = db_execute(
        &host,
        WindowRegistry::MAIN,
        ipc::next_request_id(),
        tab.source_id.clone(),
        vec![tab.outcome.statement.clone()],
        skip,
        max_rows,
        tab.schema.clone(),
        None,
        None,
        None,
    )
    .await?;
    outcomes.pop().ok_or_else(|| ide_core::IdeError::invalid("The statement returned no result".to_string()))
}

/// Counts the tab's rows (`countResult`, store.ts:2604): runs the count
/// query, one row, one column.
pub async fn count_rows(host: Arc<ide_host::Host>, tab: &ResultTab) -> ide_core::IdeResult<u64> {
    let query = count_query(&tab.outcome.statement.text).ok_or_else(|| ide_core::IdeError::invalid("not countable"))?;
    let statement = SqlStatement { from: 0, to: query.len() as u32, text: query };
    let mut outcomes = db_execute(
        &host,
        WindowRegistry::MAIN,
        ipc::next_request_id(),
        tab.source_id.clone(),
        vec![statement],
        0,
        1,
        tab.schema.clone(),
        None,
        None,
        None,
    )
    .await?;
    let outcome = outcomes.pop().ok_or_else(|| ide_core::IdeError::invalid("no result".to_string()))?;
    let result = outcome.result.ok_or_else(|| ide_core::IdeError::invalid("no result".to_string()))?;
    let value = result
        .rows
        .first()
        .and_then(|row| row.first())
        .and_then(|c| c.as_deref())
        .ok_or_else(|| ide_core::IdeError::invalid("no count".to_string()))?;
    value.parse::<u64>().map_err(|_| ide_core::IdeError::invalid("bad count".to_string()))
}

/// Shows page `page` of `pageSize` rows of tab `id`: runs its query again
/// and patches the tab (`loadResultPage`, store.ts:2560); a busy or
/// unpageable tab stays. The pane calls this on the host runtime and
/// notifies after it returns.
pub async fn load_page(host: Arc<ide_host::Host>, model: &mut ResultsModel, id: u64, page: u32, page_size: u32) {
    let Some(mut tab) = model.tab(id).cloned() else { return };
    if tab.busy || (page > 0 && !pageable(&tab)) {
        return;
    }
    tab.page = page;
    tab.page_size = page_size;
    model.set_busy(id, true);
    let result = read_page(host, &tab).await;
    model.set_busy(id, false);
    match result {
        Ok(outcome) if outcome.result.is_some() => model.page_loaded(id, page, page_size, outcome),
        Ok(outcome) => {
            let error = outcome.error.unwrap_or_else(|| "The statement returned no result".into());
            model.log("error", &error, None);
        }
        Err(e) => model.log("error", &e.to_string(), None),
    }
}

/// The bridge a console run streams through: owns the ops `Channel` and
/// queues each `ExecutionEvent` for the pane's drain task to fold into
/// the model (run/session.rs `OutputQueue` shape). RAII: dropping it
/// stops delivery; the request id it was built from is the cancel path.
pub struct ExecutionStream {
    queue: Arc<EventQueue>,
    _subscription: ipc::StreamSubscription,
}

/// The queued events of a run.
#[derive(Default)]
pub struct EventQueue {
    inner: std::sync::Mutex<Vec<ExecutionEvent>>,
}

impl EventQueue {
    fn push(&self, event: ExecutionEvent) {
        self.inner.lock().unwrap().push(event);
    }

    /// Takes everything queued so far.
    pub fn take(&self) -> Vec<ExecutionEvent> {
        std::mem::take(&mut *self.inner.lock().unwrap())
    }
}

impl ExecutionStream {
    /// Wires the channel the caller passes into `db_execute_stream`; hold
    /// the returned handle for as long as the run delivers (find/mod.rs
    /// `spawn_search` shape).
    pub fn new(cx: &App, request: ide_core::RequestId) -> (Self, Channel<ExecutionEvent>) {
        let stream = ipc::Stream::new(cx, request);
        let queue = Arc::new(EventQueue::default());
        let channel_queue = queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            let Ok(event) = serde_json::from_value::<ExecutionEvent>(value.clone()) else { return };
            channel_queue.push(event);
        }));
        (Self { queue, _subscription: subscription }, stream.ops_channel::<ExecutionEvent>())
    }

    pub fn queue(&self) -> Arc<EventQueue> {
        self.queue.clone()
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

/// The plan tab's operation tree for rendering (ResultsView.tsx:724
/// `PlanResult`): IDEA roots the operations in the statement itself, whose
/// operation is the statement's first word capitalized; every node lists
/// its children by `parent` index. All nodes start expanded; `selected`
/// picks whose properties the side table shows (-1: the statement root).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanRow {
    /// -1: the statement root.
    pub index: i32,
    pub operation: String,
    /// The object it works on and its key details (`table: o;`).
    pub params: String,
    pub properties: Vec<ide_db::PlanProperty>,
    /// ResultsView.tsx:716 `planIcon`: `db-key` for index lookups,
    /// `db-table` for scans, `arrow-left` for the statement itself;
    /// `None`: no icon.
    pub icon: Option<&'static str>,
    pub children: Vec<u32>,
}

/// The rows of a plan tab's tree (ResultsView.tsx:725-743): the statement
/// root first, then each plan node; children reference rows by position.
pub fn plan_rows(statement: &str, plan: &[ide_db::PlanNode]) -> Vec<PlanRow> {
    let kind = statement
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .find(|s| !s.is_empty())
        .unwrap_or("statement")
        .to_ascii_lowercase();
    let operation = format!("{}{}", kind[..1].to_ascii_uppercase(), &kind[1..]);
    let roots: Vec<u32> = plan.iter().enumerate().filter(|(_, n)| n.parent.is_none()).map(|(i, _)| i as u32).collect();
    let mut rows = vec![PlanRow {
        index: -1,
        operation,
        params: String::new(),
        properties: vec![ide_db::PlanProperty { name: "Operation".into(), value: kind }],
        icon: Some("arrow-left"),
        children: roots,
    }];
    for (index, node) in plan.iter().enumerate() {
        let children: Vec<u32> =
            plan.iter().enumerate().filter(|(_, n)| n.parent == Some(index as u32)).map(|(i, _)| i as u32).collect();
        let lowered = node.operation.to_ascii_lowercase();
        let icon = if lowered.contains("index") {
            Some("db-key")
        } else if lowered.contains("scan") {
            Some("db-table")
        } else {
            None
        };
        rows.push(PlanRow {
            index: index as i32,
            operation: node.operation.clone(),
            params: node.params.clone(),
            properties: node.properties.clone(),
            icon,
            children,
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_db::{QueryResult, ResultColumn};

    /// tx with the parameters filled in, like the catalog's fallback.
    fn t_en(text: &str, params: &[(&str, &str)]) -> String {
        let mut out = text.to_string();
        for (name, value) in params {
            out = out.replace(&format!("{{{name}}}"), value);
        }
        out
    }

    fn outcome(columns: &[(&str, &str)], rows: Vec<Vec<Option<String>>>, has_more: bool) -> StatementOutcome {
        StatementOutcome {
            statement: SqlStatement { from: 0, to: 8, text: "select 1".into() },
            result: Some(QueryResult {
                statement: "select 1".into(),
                columns: columns
                    .iter()
                    .map(|(n, ty)| ResultColumn { name: (*n).into(), type_name: (*ty).into() })
                    .collect(),
                rows,
                affected: None,
                has_more,
                elapsed_ms: 840.0,
                execution_ms: 100.0,
                truncated: Vec::new(),
            }),
            error: None,
        }
    }

    fn run(model: &mut ResultsModel, index: usize, outcome: StatementOutcome) -> Option<u64> {
        let n = model.begin_run();
        let _ = n;
        let _ = index;
        let n = model.next_run;
        model.outcome(n, index, "a.sql", "fixture-sqlite", Some("main"), 500, outcome, &t_en)
    }

    fn model_with_two_results() -> ResultsModel {
        let mut m = ResultsModel::default();
        let n = m.begin_run();
        m.outcome(
            n,
            1,
            "a.sql",
            "fixture-sqlite",
            Some("main"),
            500,
            outcome(&[("n", "INTEGER")], vec![vec![Some("1".into())]], false),
            &t_en,
        );
        m.outcome(
            n,
            2,
            "a.sql",
            "fixture-sqlite",
            Some("main"),
            500,
            outcome(&[("m", "INTEGER")], vec![vec![Some("2".into())]], false),
            &t_en,
        );
        m
    }

    /// result-tabs.test.tsx / store.ts:2216: one run's result sets number
    /// `Result N`, `Result N-2`; the next run starts `Result N+1`.
    #[test]
    fn titles_number_a_run() {
        let m = model_with_two_results();
        assert_eq!(m.tabs()[0].title, "Result 1");
        assert_eq!(m.tabs()[1].title, "Result 1-2");
        let mut m2 = model_with_two_results();
        let n = m2.begin_run();
        m2.outcome(
            n,
            1,
            "a.sql",
            "fixture-sqlite",
            None,
            500,
            outcome(&[("k", "INTEGER")], vec![vec![Some("3".into())]], false),
            &t_en,
        );
        assert_eq!(m2.tabs().last().unwrap().title, "Result 2");
        let _ = run(&mut m2, 1, outcome(&[("z", "INTEGER")], vec![], false));
        assert_eq!(m2.tabs().last().unwrap().title, "Result 3");
    }

    #[test]
    fn outcome_opens_selects_and_logs() {
        let mut m = ResultsModel::default();
        assert_eq!(m.active(), OUTPUT_TAB);
        let id = run(&mut m, 1, outcome(&[("n", "INTEGER")], vec![vec![Some("1".into())]], false)).unwrap();
        assert_eq!(m.active(), id);
        assert_eq!(m.output().len(), 2); // statement + result
        assert_eq!(m.output()[0].kind, "statement");
        assert_eq!(m.output()[0].prompt.as_deref(), Some("main>"));
        assert_eq!(m.output()[1].kind, "result");
    }

    #[test]
    fn a_run_replaces_the_consoles_unpinned_tabs_in_place() {
        // store.ts:2330 replaceResults: the new tab lands where the old
        // unpinned one was; pinned ones stay.
        let mut m = model_with_two_results();
        m.pin(m.tabs()[0].id, true);
        run(&mut m, 1, outcome(&[("x", "INTEGER")], vec![vec![Some("9".into())]], false));
        let titles: Vec<&str> = m.tabs().iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, vec!["Result 1", "Result 2"]); // pinned Result 1 kept
    }

    #[test]
    fn error_outcome_logs_and_opens_no_tab() {
        let mut m = ResultsModel::default();
        let err = StatementOutcome {
            statement: SqlStatement { from: 0, to: 8, text: "select x".into() },
            result: None,
            error: Some("no such column: x".into()),
        };
        let id = run(&mut m, 1, err);
        assert_eq!(id, None);
        assert_eq!(m.output().len(), 2);
        assert_eq!(m.output()[1].kind, "error");
        assert!(m.output()[1].text.contains("no such column"));
    }

    /// A DML outcome (no columns) never opens a tab; its summary line is
    /// the affected count (store.ts:1640-1642).
    #[test]
    fn dml_without_columns_only_logs() {
        let mut m = ResultsModel::default();
        let dml = StatementOutcome {
            statement: SqlStatement { from: 0, to: 6, text: "update items set quantity = 1".into() },
            result: Some(QueryResult {
                statement: String::new(),
                columns: Vec::new(),
                rows: Vec::new(),
                affected: Some(3.0),
                has_more: false,
                elapsed_ms: 5.0,
                execution_ms: 2.0,
                truncated: Vec::new(),
            }),
            error: None,
        };
        run(&mut m, 1, dml);
        assert!(m.tabs().is_empty());
        assert_eq!(m.output()[1].text, "3 rows affected in 5 ms");
    }

    #[test]
    fn close_moves_selection_and_reports_the_release() {
        let mut m = model_with_two_results();
        let first = m.tabs()[0].id;
        let second = m.tabs()[1].id;
        m.select(first);
        let release = m.close(first).unwrap();
        assert_eq!(release.statement, "select 1");
        assert_eq!(release.schema.as_deref(), Some("main"));
        assert_eq!(release.console, None); // sqlite holds no console
        assert_eq!(m.active(), second);
        // A postgres source's result releases with its console path.
        m.note_postgres("fixture-sqlite");
        let release = m.close(second).unwrap();
        assert_eq!(release.console.as_deref(), Some("a.sql"));
        assert_eq!(m.active(), OUTPUT_TAB);
        assert!(m.close(second).is_none()); // already gone
    }

    #[test]
    fn tabs_cap_at_twelve_oldest_first_keeping_pinned() {
        // A single multi-statement run streams its own tabs without
        // replacing each other (store.ts:1386 `streamingResultTabs`); only
        // such a run can build a history past MAX_TABS to cap.
        let mut m = ResultsModel::default();
        let n = m.begin_run();
        for index in 1..=14 {
            m.outcome(
                n,
                index,
                "a.sql",
                "fixture-sqlite",
                None,
                500,
                outcome(&[("n", "INTEGER")], vec![vec![Some("1".into())]], false),
                &t_en,
            );
        }
        let pinned = m.tabs()[11].id; // newest after the cap already ran
        m.pin(pinned, true);
        m.outcome(
            n,
            15,
            "a.sql",
            "fixture-sqlite",
            None,
            500,
            outcome(&[("n", "INTEGER")], vec![vec![Some("1".into())]], false),
            &t_en,
        );
        assert_eq!(m.tabs().len(), 12);
        assert!(m.tabs().iter().any(|t| t.id == pinned));
    }

    /// resultView.test.ts `pageWindow`: `1-500 of 501+`, known totals,
    /// empty page.
    #[test]
    fn page_window_math() {
        let w = page_window(0, 500, 500, true, None);
        assert_eq!((w.first, w.last), (1, 500));
        assert_eq!(w.total, None);
        let w = page_window(0, 500, 500, false, None);
        assert_eq!(w.total, Some(500));
        assert_eq!(w.last_page, Some(0));
        let w = page_window(2, 100, 40, false, Some(240));
        assert_eq!((w.first, w.last), (201, 240));
        assert_eq!(w.last_page, Some(2)); // ceil(240/100) - 1
        let w = page_window(0, 100, 0, false, None);
        assert_eq!((w.first, w.last), (0, 0));
    }

    #[test]
    fn pager_text_and_moves() {
        // A page that hit the limit (has_more): `1-500 of 501+`, both
        // forward moves on (countable).
        let mut m = ResultsModel::default();
        let n = m.begin_run();
        let o = outcome(&[("n", "INTEGER")], vec![vec![Some("1".into())]; 500], true);
        m.outcome(n, 1, "a.sql", "fixture-sqlite", None, 500, o, &t_en);
        let tab = m.active_tab().unwrap().clone();
        let w = page_window(tab.page, tab.page_size, 500, true, None);
        assert_eq!(pager_text(&w, &t_en), "1-500 of 501+");
        let (prev, next, last) = pager_moves(&tab, &w);
        assert!((prev, next, last) == (false, true, true));
        // Everything fits and the total is known: nothing moves. The tab
        // stopped short of the limit, so its own `has_more` is false.
        m.outcome(
            n,
            2,
            "a.sql",
            "fixture-sqlite",
            None,
            500,
            outcome(&[("n", "INTEGER")], vec![vec![Some("1".into())]], false),
            &t_en,
        );
        let fits = m.active_tab().unwrap().clone();
        let w = page_window(0, 500, 2, false, Some(2));
        let (prev, next, last) = pager_moves(&fits, &w);
        assert!((prev, next, last) == (false, false, false));
    }

    #[test]
    fn page_fetch_skips_before_the_page() {
        assert_eq!(page_fetch(0, 500), (500, 0));
        assert_eq!(page_fetch(3, 100), (100, 300));
    }

    /// sql/readOnly.ts semantics for pageable/countable (store.ts:2501,
    /// :2599).
    #[test]
    fn read_only_and_countable() {
        assert!(is_read_only_query("select * from items"));
        assert!(is_read_only_query("  (select 1)"));
        assert!(is_read_only_query("with t as (select 1) select * from t"));
        assert!(is_read_only_query("PRAGMA table_info(items)"));
        assert!(!is_read_only_query("update items set quantity = 0"));
        assert!(!is_read_only_query("select * into new_table from items"));
        assert!(!is_read_only_query("insert into items values (1)"));
        assert_eq!(count_query("select * from items").unwrap(), "select count(*) from (\nselect * from items\n) q");
        assert!(count_query("update items set x = 1").is_none());
        let m = model_with_two_results();
        let tab = m.tabs()[0].clone();
        assert!(countable(&tab));
        // An unpageable statement's tab never counts.
        let mut dml = ResultsModel::default();
        let n = dml.begin_run();
        dml.outcome(
            n,
            1,
            "a.sql",
            "s",
            None,
            500,
            StatementOutcome {
                statement: SqlStatement { from: 0, to: 3, text: "update t set x = 1".into() },
                result: Some(QueryResult {
                    statement: String::new(),
                    columns: Vec::new(),
                    rows: Vec::new(),
                    affected: Some(1.0),
                    has_more: false,
                    elapsed_ms: 1.0,
                    execution_ms: 1.0,
                    truncated: Vec::new(),
                }),
                error: None,
            },
            &t_en,
        );
        assert!(dml.tabs().is_empty());
    }

    #[test]
    fn busy_gates_paging_and_page_loaded_updates() {
        let mut m = model_with_two_results();
        let id = m.tabs()[0].id;
        m.set_busy(id, true);
        assert!(m.tab(id).unwrap().busy);
        m.set_busy(id, false);
        let fresh = outcome(&[("n", "INTEGER")], vec![vec![Some("7".into())]], false);
        m.page_loaded(id, 1, 100, fresh);
        let tab = m.tab(id).unwrap();
        assert_eq!(tab.page, 1);
        assert_eq!(tab.page_size, 100);
        assert_eq!(tab.outcome.result.as_ref().unwrap().rows.len(), 1);
        m.total_loaded(id, 240);
        assert_eq!(m.tab(id).unwrap().total, Some(240));
    }

    /// store.ts:1635 outcomeSummary: rows, the elapsed split, the limit
    /// marker, the affected count.
    #[test]
    fn outcome_summary_line() {
        let o = outcome(&[("n", "INTEGER")], (0..12).map(|_| vec![Some("1".into())]).collect(), false);
        assert_eq!(
            outcome_summary(&o),
            "12 rows retrieved starting from 1 in 840 ms (execution: 100 ms, fetching: 740 ms)"
        );
        let mut more = o.clone();
        more.result.as_mut().unwrap().has_more = true;
        assert!(outcome_summary(&more).ends_with(" (limit reached)"));
        let mut one = o;
        one.result.as_mut().unwrap().rows.truncate(1);
        assert!(outcome_summary(&one).starts_with("1 row retrieved"));
    }

    #[test]
    fn format_elapsed_boundaries() {
        assert_eq!(format_elapsed(0.4), "0 ms");
        assert_eq!(format_elapsed(840.0), "840 ms");
        assert_eq!(format_elapsed(3200.0), "3.2 s");
    }

    /// The gate shape: the active tab's grid exposes the page's rows
    /// through the B1 model until rhino's grid_rows/grid_cell verbs land.
    #[test]
    fn active_grid_exposes_rows() {
        let mut m = ResultsModel::default();
        let o = outcome(
            &[("id", "INTEGER"), ("name", "TEXT")],
            vec![vec![Some("1".into()), Some("bolt".into())], vec![Some("2".into()), Some("nut".into())]],
            false,
        );
        run(&mut m, 1, o);
        let grid = m.active_grid().unwrap();
        assert_eq!(grid.row_count(), 2);
        assert_eq!(grid.col_count(), 2);
        assert_eq!(grid.data().cell(0, 1).unwrap().display(false), "bolt");
        assert_eq!(grid.data().cell(1, 0).unwrap().display(true), "2");
        m.select(OUTPUT_TAB);
        assert!(m.active_grid().is_none());
    }

    /// Streaming accumulation: events queue in order and drain whole
    /// (run/session.rs queue semantics) so a run's outcomes land together.
    #[test]
    fn event_queue_keeps_order_and_drains() {
        let queue = EventQueue::default();
        queue.push(ExecutionEvent::Started { index: 0 });
        queue.push(ExecutionEvent::Done { error: None });
        let taken = queue.take();
        assert_eq!(taken.len(), 2);
        assert!(matches!(taken[0], ExecutionEvent::Started { index: 0 }));
        assert!(matches!(taken[1], ExecutionEvent::Done { error: None }));
        assert!(queue.take().is_empty());
    }

    /// console.tsx:509: the Explain flow builds its store without a run
    /// or channel and fills it straight with `show_plan`.
    #[test]
    fn plan_only_supports_show_plan() {
        let mut m = ResultsModel::plan_only();
        let plan = vec![ide_db::PlanNode {
            parent: None,
            operation: "SCAN items".into(),
            params: "".into(),
            properties: Vec::new(),
        }];
        let id = m.show_plan(
            "a.sql",
            "fixture-sqlite",
            SqlStatement { from: 0, to: 6, text: "select 1".into() },
            Some("main"),
            plan,
            true,
            &t_en,
        );
        assert_eq!(m.tabs().len(), 1);
        assert_eq!(m.active(), id);
        assert_eq!(m.active_tab().unwrap().title, "Query Plan");
        assert_eq!(m.active_tab().unwrap().path, "a.sql");
        assert!(m.active_tab().unwrap().plan.is_some());
        assert!(m.output().is_empty());
    }

    /// store.ts:2362 `showPlan`: a plan tab opens titled Query Plan, and
    /// a second explain replaces the unpinned one, keeping its id.
    #[test]
    fn plan_tab_replaces_its_unpinned_predecessor() {
        let mut m = ResultsModel::default();
        let plan = vec![ide_db::PlanNode {
            parent: None,
            operation: "SCAN items".into(),
            params: "".into(),
            properties: Vec::new(),
        }];
        let first = m.show_plan(
            "a.sql",
            "fixture-sqlite",
            SqlStatement { from: 0, to: 6, text: "select 1".into() },
            None,
            plan.clone(),
            true,
            &t_en,
        );
        assert_eq!(m.tab(first).unwrap().title, "Query Plan");
        assert_eq!(m.active(), first);
        let second = m.show_plan(
            "a.sql",
            "fixture-sqlite",
            SqlStatement { from: 0, to: 6, text: "select 2".into() },
            None,
            plan,
            true,
            &t_en,
        );
        assert_eq!(first, second, "the old plan tab is reused");
        // Pinned plan tabs stay; a new one opens instead.
        m.pin(first, true);
        let third = m.show_plan(
            "a.sql",
            "fixture-sqlite",
            SqlStatement { from: 0, to: 6, text: "select 3".into() },
            None,
            vec![],
            false,
            &t_en,
        );
        assert_ne!(first, third);
        assert_ne!(m.active(), third, "select=false keeps the selection");
    }

    /// A run's new results never evict a plan tab (store.ts:2328
    /// `replaced`: `!r.plan`), and closing one reports its statement.
    #[test]
    fn result_runs_keep_plan_tabs() {
        let mut m = ResultsModel::default();
        m.show_plan(
            "a.sql",
            "fixture-sqlite",
            SqlStatement { from: 0, to: 6, text: "select 1".into() },
            None,
            vec![],
            false,
            &t_en,
        );
        let n = m.begin_run();
        m.outcome(
            n,
            1,
            "a.sql",
            "fixture-sqlite",
            None,
            500,
            outcome(&[("n", "INTEGER")], vec![vec![Some("1".into())]], false),
            &t_en,
        );
        assert_eq!(m.tabs().len(), 2, "the plan tab survives the run");
        let plan_id = m.tabs()[0].id;
        assert_eq!(m.close(plan_id).unwrap().statement, "select 1");
    }

    /// ResultsView.tsx:724-743: the statement roots the tree, operations
    /// nest by `parent`, icons follow the operation name.
    #[test]
    fn plan_rows_tree() {
        let plan = vec![
            ide_db::PlanNode {
                parent: None,
                operation: "SEARCH items USING COVERING INDEX".into(),
                params: "".into(),
                properties: Vec::new(),
            },
            ide_db::PlanNode {
                parent: Some(0),
                operation: "USE TEMP B-TREE".into(),
                params: "order by".into(),
                properties: Vec::new(),
            },
        ];
        let rows = plan_rows("  select * from items", &plan);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].operation, "Select");
        assert_eq!(rows[0].icon, Some("arrow-left"));
        assert_eq!(rows[0].children, vec![0]);
        assert_eq!(rows[0].properties[0].name, "Operation");
        assert_eq!(rows[0].properties[0].value, "select");
        assert_eq!(rows[1].icon, Some("db-key"));
        assert_eq!(rows[1].children, vec![1]);
        assert_eq!(rows[2].children, Vec::<u32>::new());
        assert_eq!(rows[2].icon, None);
        assert_eq!(rows[2].params, "order by");
        assert!(plan_rows("select 1", &[]).len() == 1, "an empty plan shows just the statement");
        // The statement's first word is its operation (ResultsView.tsx:729).
        assert_eq!(plan_rows("WITH t AS (select 1) select * from t", &[])[0].operation, "With");
    }

    mod gate {
        //! The fixture gate (rhino B8 follow-up): the fixture project's
        //! SQLite source, the committed `fixtures/rust-app/inventory.db`,
        //! driven through ResultsModel end to end — connect, expand,
        //! select, rows, paging, close-release. Mirrors ops/db.rs:929
        //! `host_with_sqlite` but with the fixture's own source, no temp
        //! copy. Model-level + host ops, NOT a uitest script (script 36 is
        //! rhino's, after the tab mount).
        use super::super::{OUTPUT_TAB, ResultsModel, count_rows, load_page, pageable};
        use crate::test_host::TestHost;
        use ide_core::RequestId;
        use ide_db::DbDriver;
        use ide_db::source::DataSource;
        use ide_db::split::SqlStatement;
        use ide_gpui::platform::window::WindowRegistry;
        use ide_host::ops::db::{db_connect, db_execute, db_save_sources, db_schemas, db_tables};

        const SOURCE_ID: &str = "fixture-sqlite";
        const CONSOLE: &str = "console.sql";

        /// A trusted host over a temp-project copy of the fixture tree,
        /// with the fixture's own `data-sources.toml` sources saved
        /// (mirrors the B7 fixture shape without touching the fixture).
        fn host_with_fixture() -> (TestHost, std::path::PathBuf) {
            let base = tempfile::tempdir().expect("gate base");
            let root = base.path().join("project");
            std::fs::create_dir_all(root.join(".openidea")).expect("dirs");
            let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-app");
            std::fs::copy(source.join("inventory.db"), root.join("inventory.db")).expect("db copy");
            let host = TestHost::adopting_base(&root);
            std::mem::forget(base); // adopting_base leaks its own; leak ours too
            host.runtime()
                .block_on(db_save_sources(
                    &host,
                    WindowRegistry::MAIN,
                    vec![DataSource {
                        id: SOURCE_ID.into(),
                        name: "Inventory SQLite".into(),
                        driver: DbDriver::Sqlite,
                        file: Some(root.join("inventory.db").into()),
                        ..Default::default()
                    }],
                ))
                .expect("save sources");
            (host, root)
        }

        fn select_star(table: &str) -> SqlStatement {
            let text = format!("select * from {table}");
            SqlStatement { from: 0, to: text.len() as u32, text }
        }

        fn block_on<F: std::future::Future>(host: &TestHost, fut: F) -> F::Output {
            host.runtime().block_on(fut)
        }

        /// The gate proper: the tree source `fixture-sqlite` expands to the
        /// committed schema (script 35's shape), a console run lands a tab
        /// with the table's rows, paging re-reads a page, the count loads,
        /// and closing releases. Assertions are on ResultsModel state —
        /// what script 36 will assert through `grid_rows` / `grid_cell`.
        #[test]
        fn fixture_sqlite_flows_through_results_model() {
            let (host, _root) = host_with_fixture();
            block_on(&host, db_connect(&host, WindowRegistry::MAIN, SOURCE_ID.to_string())).expect("connect");

            // Expand the source the way the tree does (script 35's
            // expand): schemas, then the tables of the active schema
            // (`db_schema_objects` carries only routines/sequences).
            let schemas =
                block_on(&host, db_schemas(&host, WindowRegistry::MAIN, SOURCE_ID.to_string())).expect("schemas");
            assert_eq!(schemas, vec!["main"], "fixture schema list");
            let tables = block_on(&host, db_tables(&host, WindowRegistry::MAIN, SOURCE_ID.to_string(), "main".into()))
                .expect("tables");
            assert!(tables.iter().any(|t| t.name == "items"), "tree expands to items: {tables:?}");

            // The console run (store.ts:2205 `publish` shape): one
            // statement, outcomes fold into the model.
            let outcomes = block_on(
                &host,
                db_execute(
                    &host,
                    WindowRegistry::MAIN,
                    RequestId(1),
                    SOURCE_ID.to_string(),
                    vec![select_star("items")],
                    0,
                    500,
                    None,
                    None,
                    Some(CONSOLE.to_string()),
                    None,
                ),
            )
            .expect("execute");
            assert_eq!(outcomes.len(), 1);
            assert!(outcomes[0].error.is_none());

            let mut model = ResultsModel::default();
            let run_number = model.begin_run();
            let tab_id = model
                .outcome(
                    run_number,
                    1,
                    CONSOLE,
                    SOURCE_ID,
                    None,
                    500,
                    outcomes.into_iter().next().unwrap(),
                    &|text, params| {
                        let mut out = text.to_string();
                        for (k, v) in params {
                            out = out.replace(&format!("{{{k}}}"), v);
                        }
                        out
                    },
                )
                .expect("select opens a result tab");

            // Rows: the committed fixture ships two rows (bolt 12, nut 3).
            let tab = model.tab(tab_id).expect("tab");
            assert_eq!(tab.title, "Result 1");
            assert!(pageable(tab));
            let grid = model.active_grid().expect("grid");
            assert_eq!(grid.row_count(), 2);
            assert_eq!(grid.col_count(), 3);
            assert_eq!(grid.data().cell(0, 1).unwrap().display(false), "bolt");
            assert_eq!(grid.data().cell(1, 2).unwrap().display(false), "3");

            // The output shows the statement and its row summary.
            let output: Vec<_> = model.output().iter().map(|l| (l.kind, l.text.as_str())).collect();
            assert!(output.contains(&("statement", "select * from items")));
            assert!(output.iter().any(|(kind, text)| *kind == "result" && text.starts_with("2 rows")));

            // Paging re-runs the query (readResultPage) and patches the
            // tab in place; the count query answers 2.
            block_on(&host, load_page(host.host().clone(), &mut model, tab_id, 0, 1));
            let tab = model.tab(tab_id).expect("tab after page");
            assert_eq!(tab.page, 0);
            assert_eq!(tab.page_size, 1);
            let paged = model.active_grid().expect("paged grid");
            assert_eq!(paged.row_count(), 1, "a one-row page re-read of the two-row table");
            let total = block_on(&host, count_rows(host.host().clone(), model.tab(tab_id).unwrap())).expect("count");
            assert_eq!(total, 2);

            // Close reports the release (console-scoped since a console
            // ran) and leaves the Output pseudo-tab active.
            let release = model.close(tab_id).expect("close");
            assert_eq!(release.source_id, SOURCE_ID);
            assert_eq!(release.statement, "select * from items");
            assert_eq!(model.active(), OUTPUT_TAB);
            assert!(!model.tabs().iter().any(|t| t.id == tab_id));
        }
    }
}
