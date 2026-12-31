/**
 * The Database Output tool window: the Output log of the project's SQL
 * consoles, ported from the desktop app's `database` feature
 * (`DatabaseOutput.tsx` + the `Output` view of `ResultsView.tsx`).
 *
 * The reference's log lives in its own store, written by everything that runs
 * a statement. This port runs statements itself, so the log it shows is the
 * log of the consoles it runs: each console of every data source, listed in
 * `db_consoles`, with the run streamed statement by statement through
 * `db_execute_stream`'s `onProgress` (`ExecutionEvent`s; verified against
 * `ide-host/src/ops/db.rs`). Line texts mirror the reference's
 * `outcomeUpdates`: "Connected" when the target was not connected before the
 * run, the statement with its prompt, then either the error or IDEA's summary.
 *
 * The window follows the active SQL editor, as the reference's does: the
 * focused document's language names a console when `db_consoles` lists its
 * path, a pick from the Select overrides the follow until the focus moves to
 * a listed console again, and any other focus keeps what is shown.
 *
 * Ported beside the log, as the reference's Services view shows them: result
 * tabs (a run's grids replace the console's unpinned tabs where the first
 * was, Pin Tab keeps one, `MAX_TABS` caps the list; `dbResultTabs.ts` owns the
 * rules), each tab a grid over its outcome's rows and columns (nsh's
 * `DataTable`, the first use this shell makes of it), the toolbar's
 * Transaction mode Select (Tx: Auto / Tx: Manual) with Commit and Roll Back
 * for a manual console (`db_set_console_manual_commit` and
 * `db_finish_console_transaction`, verified in `ide-host/src/ops/db.rs`), the
 * pending-transaction state the log's rollback lines follow, and query
 * parameters (`:id`, `?`, `@name`, `$1`): a Parameters dialog collects the
 * values and `dbSqlParams.ts` binds them before the run, the last values
 * prefilled, as the reference's `withParams` and `ParamsDialog` do.
 *
 * Not ported, deliberately rather than faked: Copy / Save of the log.
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { AlertDialog, Button, Dialog, Input, Select, Tree, type TreeItem, DataTable } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent } from "../platform/ipc";
import { focusedDocument, openDocuments, type DocumentInfo } from "../editor/tabs";
import { metrics } from "../ui/metrics";
import { TabStrip, type HeaderTab } from "./panelTabs";
import { inEditorResults, inlineDecorations, setInEditorResults, showInlineResults } from "./dbInlineResults";
import { bindParams, findParams, type DbDriver } from "./dbSqlParams";
import {
  OUTPUT_TAB,
  closeResult,
  nextAfterClose,
  pinResult,
  replaceResults,
  resultTitles,
  type ResultTab,
} from "./dbResultTabs";
import type { Panel } from "./types";

type DataSource = { id: string; name: string; driver: string };

type SqlStatement = { from: number; to: number; text: string };

type StatementOutcome = import("./dbResultTabs").StatementOutcome;

/** What `db_execute_stream` sends on `onProgress`, as `ops/db.rs` serialises it. */
type ExecutionEvent =
  | { type: "prepared"; total: number }
  | { type: "started"; index: number }
  | { type: "completed"; index: number; outcome: StatementOutcome }
  | { type: "done"; error: { kind: string; message: string } | null };

type OutputLine = {
  key: number;
  time: number;
  kind: "info" | "statement" | "result" | "error";
  text: string;
  prompt?: string;
};

type ConsoleEntry = { path: string; id: string; label: string };

type PlanProperty = { name: string; value: string };

type PlanNode = {
  /** Index of the parent operation, `null` at the top. */
  parent: number | null;
  /** `Full Scan`, `Index Scan`, `Hash Join`… */
  operation: string;
  /** The object it works on and its key details (`table: o;`). */
  params: string;
  properties: PlanProperty[];
};

type Plan = {
  /** The statement's own key, as the reference roots the plan in it. */
  statement: string;
  nodes: PlanNode[];
};

const MAX_OUTPUT = 2000;
const MAX_ROWS = 500;

/** A console key, the reference's `consoleKey`: the data source id and the console path. */
const consoleKey = (id: string, path: string) => `${id}\u0000${path}`;

/** The result tabs, as the reference's `results`; `dbResultTabs.ts` holds the rules. */
const results = signal<readonly ResultTab[]>([]);
/** The shown tab: `OUTPUT_TAB` or a result tab's id, as the reference's `activeResult`. */
const activeResult = signal<number>(OUTPUT_TAB);
let nextTabId = 1;
let nextRunNumber = 1;

/** The last values each parameter name was given, prefilled as the reference's `paramValues`. */
const paramValues = signal<Record<string, string>>({});
/** The Parameters dialog this run waits on: the names to ask for, and how it resolves. */
const paramsDialog = signal<{ names: string[]; values: Record<string, string> } | null>(null);
let resolveParams: ((values: Record<string, string> | null) => void) | null = null;

/** A console's transaction mode, as the reference's `consoleModes`: manual or auto. */
const consoleModes = signal<ReadonlySet<string>>(new Set());
/** Consoles with an open transaction, as the reference's `consolePendingTx`: Commit and Roll Back need one. */
const consolePendingTx = signal<ReadonlySet<string>>(new Set());

const sources = signal<DataSource[]>([]);
const consoles = signal<ConsoleEntry[]>([]);
const selectedPath = signal<string | null>(null);
/** The console picked from the Select, which the follow clears on its next move. */
const manualPath = signal<string | null>(null);
const query = signal("");
const running = signal(false);
const failure = signal("");
const output = signal<readonly OutputLine[]>([]);
/** The explained statement's plan, as the reference's plan result tab shows it. */
const plan = signal<Plan | null>(null);
const explaining = signal(false);

let nextKey = 1;
let runRequest: number | null = null;
/** Console path → data source id, refreshed as sources and consoles change. */
let consoleIds: Record<string, string> = {};

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

function addLine(kind: OutputLine["kind"], text: string, prompt?: string) {
  output.update((all) => {
    const next = [...all, { key: nextKey++, time: Date.now(), kind, text, prompt }];
    return next.length > MAX_OUTPUT ? next.slice(next.length - MAX_OUTPUT) : next;
  });
}

function clearLog() {
  output.set([]);
}

function elapsed(ms: number): string {
  return ms < 1000 ? `${Math.round(ms)} ms` : `${(ms / 1000).toFixed(1)} s`;
}

/** IDEA's summary line of an executed statement (the reference's `outcomeSummary`). */
function outcomeSummary(o: StatementOutcome): string {
  const r = o.result;
  if (!r) return o.error ?? "";
  const n = r.columns.length ? r.rows.length : (r.affected ?? 0);
  const rows = `${n} row${n === 1 ? "" : "s"}`;
  if (!r.columns.length) return `${rows} affected in ${elapsed(r.elapsedMs ?? 0)}`;
  const total = r.elapsedMs ?? 0;
  const execution = Math.min(total, r.executionMs ?? total);
  const split = ` (execution: ${elapsed(execution)}, fetching: ${elapsed(total - execution)})`;
  return `${rows} retrieved starting from 1 in ${elapsed(total)}${split}${r.hasMore ? " (limit reached)" : ""}`;
}

/** `main>`: the prompt shown before a statement (the reference's `promptOf`). */
function promptOf(id: string): string {
  return sources().find((s) => s.id === id)?.name || id;
}

/** The driver of a data source id, as the wire names it. */
function driverOf(id: string | undefined): DbDriver {
  const d = sources().find((s) => s.id === id)?.driver;
  return (d as DbDriver | undefined) ?? "sqlite";
}

/** The reference's `supportsTransactions` (console.tsx): ClickHouse and JDBC have no transactions. */
function supportsTransactions(id: string | undefined): boolean {
  const driver = driverOf(id);
  return driver !== "clickhouse" && driver !== "jdbc";
}

/** The console a focused document names, as the reference's `sqlPath` picks it: a SQL document the consoles list, else nothing. */
function sqlConsole(doc: DocumentInfo | null, entries: readonly ConsoleEntry[]): string | null {
  if (!doc || doc.language !== "sql") return null;
  return entries.some((c) => c.path === doc.path) ? doc.path : null;
}

/**
 * What a focus move does to the panel's choice, the reference's subscription
 * body (`prev.editor === path ? prev : { editor: path, manual: null }`): a
 * console the focus names wins and clears a manual pick, and any other focus
 * changes nothing, so a pick stands until another console is focused.
 */
export function followedConsole(
  doc: DocumentInfo | null,
  entries: readonly ConsoleEntry[],
  state: { lastFollowed: string | null; manual: string | null; selected: string | null },
): { lastFollowed: string | null; manual: string | null; selected: string | null } {
  const path = sqlConsole(doc, entries);
  if (!path || path === state.lastFollowed) return state;
  return { lastFollowed: path, manual: null, selected: path };
}

/** The Select's own hand: a pick becomes the shown console and the manual pick. */
export function pickConsole(path: string) {
  manualPath.set(path);
  selectedPath.set(path);
  syncQueryFromDocument(path);
}

/**
 * Loads the console document's text into the SQL field, the reference's own
 * model (its console *is* the document): a follow or a pick that lands on an
 * open console shows its text, so the statements the field runs are the
 * statements the editor holds and In-Editor Results anchors to.
 */
function syncQueryFromDocument(path: string) {
  const doc = openDocuments().find((d) => d.path === path);
  if (doc) query.set(doc.text);
}

/** The console the window shows, for the harness's readout of the follow. */
export function selectedConsole(): string | null {
  return selectedPath();
}

/** Test-only reach into the run flow: the driven tests move the query, the
 * result tabs and the Tx controls the way a user's keys and the backend's
 * events would (a headless run cannot type into the Select's popup). */
export const testHooks = {
  setQuery: (text: string) => query.set(text),
  results: () => results(),
  activeResult: () => activeResult(),
  paramValues: () => paramValues(),
  consoleModes: () => consoleModes(),
  consolePendingTx: () => consolePendingTx(),
  outputLines: () => output(),
  inlineDecorations: () => inlineDecorations(),
  runConsole: () => runConsole(),
  setConsoleMode: (manual: boolean) => setConsoleMode(manual),
  finishTransaction: (commit: boolean) => finishTransaction(commit),
};

function stamp(t: number): string {
  const d = new Date(t);
  const p = (n: number, w = 2) => String(n).padStart(w, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}

/** The consoles of every data source, labelled `console.sql · source` as the reference does. */
async function loadConsoles() {
  failure.set("");
  try {
    const list = await call(invoke<DataSource[]>("db_sources"));
    sources.set(list);
    const entries: ConsoleEntry[] = [];
    consoleIds = {};
    for (const source of list) {
      const paths = await call(invoke<string[]>("db_consoles", { id: source.id, create: false }));
      for (const path of paths) {
        consoleIds[path] = source.id;
        entries.push({ path, id: source.id, label: `${path.split("/").pop() ?? path} · ${source.name}` });
      }
    }
    consoles.set(entries);
    if (!selectedPath() && entries.length) selectedPath.set(entries[0].path);
  } catch (e) {
    failure.set(msg(e));
    consoles.set([]);
  }
}

function stopRun() {
  if (runRequest === null) return;
  void call(invoke("cancel_request", { id: runRequest })).catch(() => {});
}

let explainRequest: number | null = null;

/**
 * Explain Plan of the console's first statement, as the reference's
 * `explainConsole` does (its own request, log lines for the explain and its
 * node count). `db_explain` is cancellable and stays on the shared socket.
 */
async function explainConsole() {
  const path = selectedPath();
  const id = path ? consoleIds[path] : undefined;
  const text = query().trim();
  if (!id || !text || explaining()) return;
  failure.set("");
  const request = nextRequestId();
  if (explainRequest !== null) void call(invoke("cancel_request", { id: explainRequest })).catch(() => {});
  explainRequest = request;
  explaining.set(true);
  try {
    const statements = await call(
      invoke<SqlStatement[]>("db_statements", { id, text: query(), from: 0, to: query().length, request }),
    );
    if (explainRequest !== request) return;
    const statement = statements[0];
    if (!statement) {
      addLine("info", "Nothing to explain", promptOf(id));
      return;
    }
    const nodes = await call(
      invoke<PlanNode[]>("db_explain", {
        request,
        id,
        statement: statement.text,
        schema: null,
        console: null,
        consoleManual: null,
      }),
    );
    if (explainRequest !== request) return;
    addLine("statement", `explain ${statement.text}`, `${promptOf(id)}>`);
    addLine("result", `${nodes.length} plan node${nodes.length === 1 ? "" : "s"}`);
    plan.set({ statement: statement.text, nodes });
  } catch (e) {
    if (explainRequest === request) {
      addLine("error", `[${promptOf(id)}] ${msg(e)}`);
      failure.set(msg(e));
    }
  } finally {
    if (explainRequest === request) {
      explainRequest = null;
      explaining.set(false);
    }
  }
}

function stopExplain() {
  if (explainRequest === null) return;
  void call(invoke("cancel_request", { id: explainRequest })).catch(() => {});
}

/** The plan's TreeItems: the statement as the root, operations nested by `parent`. */
const planItems = computed((): TreeItem[] => {
  const p = plan();
  if (!p) return [];
  const itemOf = (node: PlanNode, index: number): TreeItem => {
    const kids = p.nodes
      .map((child, i) => [child, i] as const)
      .filter(([child]) => child.parent === index)
      .map(([child, i]) => itemOf(child, i));
    return { id: `plan:${index}`, label: node.operation, ...(kids.length ? { children: kids } : {}) };
  };
  const roots = p.nodes
    .map((node, i) => [node, i] as const)
    .filter(([node]) => node.parent === null)
    .map(([node, i]) => itemOf(node, i));
  // IDEA roots the operations in the statement itself; the reference derives the
  // label from the statement's first word (`select` → `Select`).
  const kind = /^\s*(\w+)/.exec(p.statement)?.[1]?.toLowerCase() ?? "statement";
  const operation = kind[0]!.toUpperCase() + kind.slice(1);
  return [{ id: "plan:statement", label: operation, children: roots.length ? roots : undefined, expandable: true }];
});

/** Every plan node id: a fresh plan starts fully expanded, as the reference's does. */
const planExpanded = computed(() => {
  const p = plan();
  return p ? ["plan:statement", ...p.nodes.map((_, i) => `plan:${i}`)] : [];
});

/** The plan node a row's id names, for the properties table. */
const selectedPlanNode = signal<number | null>(null);
const planProperties = computed(() => {
  const p = plan();
  const at = selectedPlanNode();
  if (!p || at === null || !p.nodes[at]) return [];
  return p.nodes[at].properties;
});

function PlanView() {
  const row = (node: PlanNode) => (
    <View class="flex-row items-center gap-2 px-1" style={{ minHeight: metrics.row }}>
      <Text class="text-[12px] text-fg flex-1 truncate">{node.operation}</Text>
      <Text class="text-[11px] text-fg-secondary truncate flex-1">{node.params}</Text>
    </View>
  );
  const nodeAt = (id: string) => {
    const index = id === "plan:statement" ? -1 : Number(id.slice("plan:".length));
    const p = plan();
    if (!p) return null;
    if (index === -1) return { operation: p.statement, params: "", properties: [] as PlanProperty[] } as PlanNode;
    return p.nodes[index] ?? null;
  };
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] text-fg-secondary flex-1 truncate">Query Plan</Text>
        <Button
          accessibilityLabel="Explain Again"
          disabled={explaining()}
          onPress={() => void explainConsole()}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg-secondary">{explaining() ? "Explaining…" : "Explain Again"}</Text>
        </Button>
      </View>
      <Tree
        class="flex-1"
        items={planItems()}
        expanded={planExpanded()}
        selected={selectedPlanNode() === null ? "plan:statement" : `plan:${selectedPlanNode()}`}
        onSelectedChange={(e) =>
          selectedPlanNode.set(e.selected === "plan:statement" ? null : Number(e.selected.slice("plan:".length)))
        }
        accessibilityLabel="Query plan"
        renderItem={(entry) => {
          const node = nodeAt(entry.id);
          if (!node) return null;
          return row(node);
        }}
      />
      <View class="border-t border-border px-2" style={{ maxHeight: 120 }}>
        <Each of={planProperties()} key={(prop) => prop.name}>
          {(prop) => (
            <View class="flex-row items-center gap-2" style={{ minHeight: metrics.row }}>
              <Text class="text-[11px] text-fg-secondary" style={{ width: 120 }}>
                {prop().name}
              </Text>
              <Text class="text-[11px] text-fg flex-1 truncate">{prop().value}</Text>
            </View>
          )}
        </Each>
      </View>
    </View>
  );
}

/** The statements with their parameters bound, as the reference's `withParams`: the dialog asks for the names once, the last values prefilled, and no statements run when it is cancelled. */
async function withParams(statements: SqlStatement[], driver: DbDriver): Promise<SqlStatement[] | null> {
  let numbered = 0;
  const found = statements.map((st) => {
    const params = findParams(st.text, driver, numbered);
    numbered += params.filter((p) => p.positional).length;
    return params;
  });
  const names = [...new Set(found.flat().map((p) => p.name))];
  if (!names.length) return statements;
  const values = await new Promise<Record<string, string> | null>((resolve) => {
    resolveParams = resolve;
    paramsDialog.set({
      names,
      values: Object.fromEntries(names.map((n) => [n, paramValues()[n] ?? ""])),
    });
  });
  if (!values) return null;
  paramValues.set({ ...paramValues(), ...values });
  return statements.map((st, i) => ({ ...st, text: bindParams(st.text, found[i]!, values) }));
}

/** Runs the console's text, logging every statement to the Output log and opening result tabs for the grids it answers. */
async function runConsole() {
  const path = selectedPath();
  const id = path ? consoleIds[path] : undefined;
  const text = query().trim();
  if (!id || !text || running() || !path) return;
  failure.set("");
  const request = nextRequestId();
  if (runRequest !== null) void call(invoke("cancel_request", { id: runRequest })).catch(() => {});
  runRequest = request;
  running.set(true);
  try {
    let statements = await call(
      invoke<SqlStatement[]>("db_statements", { id, text: query(), from: 0, to: query().length, request }),
    );
    if (runRequest !== request) return;
    if (!statements.length) {
      addLine("info", "Nothing to run", promptOf(id));
      return;
    }
    const bound = await withParams(statements, driverOf(id));
    if (runRequest !== request) return;
    if (!bound) return;
    // The pre-binding texts are what the document still carries, so those are
    // what In-Editor Results anchors to.
    const documentStatements = statements;
    statements = bound;
    const inlineOutcomes: { statement: string; text: string }[] = [];
    // "Connected" only when the target was not connected before the run.
    const live = await call(invoke<string[]>("db_connected"));
    let logConnected = !live.includes(id);
    const manual = consoleModes().has(consoleKey(id, path));
    const resultIds = new Set<number>();
    const runNumber = nextRunNumber++;
    let gridCount = 0;
    const outcomes: StatementOutcome[] = [];
    const result = await invokeStream(
      "db_execute_stream",
      {
        request,
        id,
        statements,
        maxRows: MAX_ROWS,
        schema: null,
        cellLimit: null,
        console: path,
        consoleManual: manual || null,
      },
      "onProgress",
      (raw) => {
        const event = raw as ExecutionEvent;
        if (runRequest !== request) return;
        if (event.type === "prepared") {
          if (logConnected) {
            addLine("info", "Connected");
            logConnected = false;
          }
        } else if (event.type === "completed") {
          if (logConnected) {
            addLine("info", "Connected");
            logConnected = false;
          }
          const outcome = event.outcome;
          outcomes.push(outcome);
          addLine("statement", outcome.statement.text, `${promptOf(id)}>`);
          addLine(
            outcome.error ? "error" : "result",
            outcome.error ? `[${promptOf(id)}] ${outcome.error}` : outcomeSummary(outcome),
          );
          if (inEditorResults())
            inlineOutcomes.push({
              statement: documentStatements[event.index]?.text ?? outcome.statement.text,
              text: outcome.error ? outcome.error : outcomeSummary(outcome),
            });
          if (!outcome.result?.columns.length) return;
          gridCount++;
          const titles = resultTitles(runNumber, gridCount);
          const tab: ResultTab = {
            id: nextTabId++,
            title: titles[titles.length - 1]!,
            path: path!,
            sourceId: id,
            outcome,
          };
          resultIds.add(tab.id);
          results.update((all) => replaceResults(all, path!, [tab], resultIds));
          activeResult.set(tab.id);
        }
      },
    );
    if (runRequest !== request) return;
    // A manual console's run opens a transaction when a statement wrote, or a
    // PostgreSQL error aborted it (store.ts:3874-3882), and only when it had none.
    if (manual && !consolePendingTx().has(consoleKey(id, path))) {
      const writes = outcomes.some((o) =>
        o.error ? abortsTransaction(driverOf(id), o.error) : !READS.test(o.statement.text),
      );
      if (writes) consolePendingTx.update((s) => new Set([...s, consoleKey(id, path)]));
    }
    if (result.status === "error") {
      if (result.error.kind !== "cancelled") addLine("error", `[${promptOf(id)}] ${result.error.message}`);
      else addLine("info", "Cancelled");
    }
    // In-Editor Results records the run's outcomes however it ended, as the
    // reference's `publish` places every completed statement's outcome.
    if (inEditorResults()) showInlineResults(path, id, inlineOutcomes);
  } catch (e) {
    if (runRequest === request) addLine("error", `[${promptOf(id ?? "")}] ${msg(e)}`);
  } finally {
    if (runRequest === request) {
      runRequest = null;
      running.set(false);
    }
  }
}

const consoleItems = computed(() => consoles().map((c) => ({ value: c.path, title: c.label })));

/** Statements that only read, as the reference's `READS`: they leave a manual transaction alone. */
const READS = /^\s*(select|show|pragma|explain|describe|desc|values|table)\b/i;

/** Whether a statement that failed with `error` left a manual transaction to roll
 * back: PostgreSQL refuses everything else in it (25P02); its own errors start
 * with their SQLSTATE, others never reached the server. */
function abortsTransaction(driver: DbDriver, error: string): boolean {
  return driver === "postgres" && /^\[[0-9A-Z]{5}\] /.test(error);
}

/** Sets the console's transaction mode, as the reference's `setManualCommit`: leaving manual first
 * resolves pending changes (Commit or Roll Back, Commit primary), `db_set_console_manual_commit`
 * switches, and staying as it was does nothing. */
async function setConsoleMode(manual: boolean) {
  const path = selectedPath();
  const id = path ? consoleIds[path] : undefined;
  if (!path || !id || running()) return;
  if (manual === consoleModes().has(consoleKey(id, path))) return;
  const key = consoleKey(id, path);
  try {
    if (!manual && consolePendingTx().has(key)) {
      const answer = await AlertDialog.show({
        title: "Switch to Auto-Commit",
        description: `${consoles().find((c) => c.path === path)?.label ?? path} has uncommitted changes. Commit or roll them back before switching to auto-commit?`,
        actions: [
          { id: "rollback", label: "Roll Back" },
          { id: "commit", label: "Commit" },
          { id: "cancel", label: "Cancel", role: "cancel" },
        ],
      });
      if (answer.action === "cancel") return;
      if (!(await finishTransaction(answer.action === "commit"))) return;
    }
    await call(invoke("db_set_console_manual_commit", { id, console: path, manual }));
    consoleModes.update((s) => {
      const next = new Set(s);
      if (manual) next.add(key);
      else next.delete(key);
      return next;
    });
  } catch (e) {
    addLine("error", `[${promptOf(id)}] ${msg(e)}`);
    failure.set(msg(e));
  }
}

/** Commits or rolls back the console's open transaction, as the reference's
 * `finishTransaction`: `db_finish_console_transaction`, the statement logged, the
 * result line after it; a failure logs the error and says nothing rolled. */
async function finishTransaction(commit: boolean): Promise<boolean> {
  const path = selectedPath();
  const id = path ? consoleIds[path] : undefined;
  if (!path || !id || running()) return false;
  const key = consoleKey(id, path);
  try {
    await call(invoke("db_finish_console_transaction", { id, console: path, commit }));
    addLine("statement", commit ? "commit" : "rollback", `${promptOf(id)}>`);
    addLine("result", commit ? "Transaction committed" : "Transaction rolled back");
    consolePendingTx.update((s) => {
      const next = new Set(s);
      next.delete(key);
      return next;
    });
    return true;
  } catch (e) {
    addLine("error", `[${promptOf(id)}] ${msg(e)}`);
    failure.set(msg(e));
    return false;
  }
}

/** The result tabs of the shown console, plus the Output tab first, as the strip draws them. */
const resultHeaderTabs = computed<HeaderTab[]>(() => {
  const path = selectedPath();
  const output: HeaderTab = { id: String(OUTPUT_TAB), label: "Output" };
  if (!path) return [output];
  return [
    output,
    ...results()
      .filter((r) => r.path === path)
      .map((r) => ({ id: String(r.id), label: r.title, pinned: !!r.pinned })),
  ];
});

/** Closes one result tab and picks what the reference's `selectResult` picks. */
function closeResultTab(id: number) {
  const all = results();
  const next = nextAfterClose(all, id, activeResult());
  results.set(closeResult(all, id));
  activeResult.set(next);
}

/** Pins or unpins a result tab, as the reference's `pinResult`. */
function togglePinTab(id: number) {
  const tab = results().find((r) => r.id === id);
  results.update((all) => pinResult(all, id, !tab?.pinned));
}

/** The result tab the window shows, or null on the Output tab. */
const shownResult = computed(() => {
  const at = activeResult();
  return at === OUTPUT_TAB ? null : (results().find((r) => r.id === at) ?? null);
});

// The follow: the focused SQL document names the console, as the reference's
// registry subscription switches its client; `followedConsole` is the rule,
// and only a move to another console clears a manual pick.
let lastFollowed: string | null = null;
effect(() => {
  const next = followedConsole(focusedDocument(), consoles(), {
    lastFollowed,
    manual: manualPath(),
    selected: selectedPath(),
  });
  if (next.lastFollowed !== lastFollowed) {
    lastFollowed = next.lastFollowed;
    manualPath.set(next.manual);
    selectedPath.set(next.selected);
    if (next.selected) syncQueryFromDocument(next.selected);
  }
});

function LineView(props: { line: OutputLine }) {
  const line = props.line;
  const color = line.kind === "error" ? "text-danger" : line.kind === "statement" ? "text-fg" : "text-fg-secondary";
  return (
    <View class="flex-row items-baseline gap-1 px-1" style={{ minHeight: metrics.row }}>
      <Text class="text-[11px] text-fg-muted" style={{ fontFamily: "var(--font-mono)" }}>
        {`[${stamp(line.time)}]`}
      </Text>
      <Text class={`text-[12px] ${color} flex-1`} style={{ fontFamily: "var(--font-mono)" }}>
        {line.prompt ? `${line.prompt} ${line.text}` : line.text}
      </Text>
    </View>
  );
}

/** The Output log, as the window shows it when no plan or result tab is on. */
function LogView() {
  return (
    <List
      each={[...output()]}
      keyExtractor={(line) => String(line.key)}
      estimatedItemSize={metrics.row}
      initialScrollAtEnd
      class="flex-1 bg-bg-editor"
      contentClass="p-1"
      accessibilityLabel="Database output"
      empty={
        <View class="flex-1 items-center justify-center">
          <Text class="text-[12px] text-fg-secondary">Run a console to see its output</Text>
        </View>
      }
    >
      {(line) => <LineView line={line()} />}
    </List>
  );
}

/** One result tab's grid, as the reference's `ResultsView` shows an outcome:
 * the toolbar with the IDEA summary line, the rows and columns below. */
function ResultGrid(props: { tab: ResultTab }) {
  const outcome = () => props.tab.outcome;
  const r = () => outcome().result;
  const columns = () => (r()?.columns ?? []).map((c) => ({ key: c.name, title: c.name, grow: 1 }));
  const data = () => {
    const rows = r()?.rows ?? [];
    return rows.map((row) => Object.fromEntries(row.map((v, i) => [r()!.columns[i]!.name, v])));
  };
  const cellClasses = () => [];
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2 border-b border-border" style={{ height: metrics.row }}>
        <Text class="flex-1 text-[11px] text-fg-secondary truncate" accessibilityLabel="Result summary">
          {outcomeSummary(outcome())}
        </Text>
        <Button
          accessibilityLabel={props.tab.pinned ? "Unpin Tab" : "Pin Tab"}
          onPress={() => togglePinTab(props.tab.id)}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg-secondary">{props.tab.pinned ? "Unpin" : "Pin"}</Text>
        </Button>
      </View>
      <DataTable
        class="flex-1"
        columns={columns()}
        data={data()}
        cellClasses={cellClasses()}
        accessibilityLabel="Result grid"
        empty={
          <View class="flex-1 items-center justify-center">
            <Text class="text-[12px] text-fg-secondary">No rows</Text>
          </View>
        }
      />
    </View>
  );
}

/** The Parameters dialog, as the reference's `ParamsDialog`: one input per
 * name, the last values prefilled, Execute runs with them, Cancel runs
 * nothing; the placeholder says what an empty value becomes. */
function ParamsDialogView() {
  const dialog = () => paramsDialog();
  const open = () => dialog() !== null;
  const values = signal<Record<string, string>>({});
  effect(() => {
    if (dialog()) values.set({ ...dialog()!.values });
  });
  const execute = () => {
    paramsDialog.set(null);
    const resolve = resolveParams;
    resolveParams = null;
    resolve?.(values());
  };
  const cancel = () => {
    paramsDialog.set(null);
    const resolve = resolveParams;
    resolveParams = null;
    resolve?.(null);
  };
  return (
    <Dialog
      open={open()}
      onClose={cancel}
      onCancel={cancel}
      accessibilityLabel="Parameters"
      class="rounded-lg border border-border bg-popover"
      style={{ width: 380, padding: 12, gap: 8 }}
    >
      <Text class="text-[13px] text-fg font-medium">Parameters</Text>
      <Each of={dialog()?.names ?? []} key={(name) => name}>
        {(name) => (
          <View class="flex-row items-center gap-2">
            <Text class="text-[11px] text-fg-secondary text-right" style={{ width: 90 }}>
              {name()}
            </Text>
            <Input
              value={values()[name()] ?? ""}
              placeholder="NULL"
              accessibilityLabel={name()}
              onChange={(e) => values.update((v) => ({ ...v, [name()]: e.value }))}
              onSubmit={execute}
              class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
            />
          </View>
        )}
      </Each>
      <Text class="text-[11px] text-fg-muted">Values are inserted as SQL: quote strings, e.g. 'abc'.</Text>
      <View class="flex-row justify-end gap-2">
        <Button onPress={cancel} accessibilityLabel="Cancel parameters" class="h-7 rounded-md bg-bg-control px-3">
          <Text class="text-[12px] text-fg">Cancel</Text>
        </Button>
        <Button onPress={execute} accessibilityLabel="Execute" class="h-7 rounded-md bg-accent px-3">
          <Text class="text-[12px] text-fg-on-accent">Execute</Text>
        </Button>
      </View>
    </Dialog>
  );
}

/** The shown console's key, for the Tx controls' state. */
const shownConsoleKey = computed(() => {
  const path = selectedPath();
  const id = path ? consoleIds[path] : undefined;
  return path && id ? { path, id, key: consoleKey(id, path) } : null;
});

function DatabaseOutputPanel() {
  const shownKey = () => shownConsoleKey();
  const manual = () => (shownKey() ? consoleModes().has(shownKey()!.key) : false);
  const pending = () => (shownKey() ? consolePendingTx().has(shownKey()!.key) : false);
  const txItems = () => [
    { value: "auto", title: "Tx: Auto" },
    { value: "manual", title: "Tx: Manual" },
  ];
  effect(() => {
    void loadConsoles();
    const off = onEvent("dbSourcesChanged", () => void loadConsoles());
    // A console run is a backend job: leaving the panel cancels it rather than
    // letting it execute against the database with nowhere to show the output.
    return () => {
      off();
      stopRun();
      stopExplain();
    };
  });
  return (
    <View class="flex-1">
      <ParamsDialogView />
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Select
          items={consoleItems()}
          value={selectedPath()}
          placeholder="No SQL client"
          accessibilityLabel="SQL client"
          disabled={!consoleItems().length}
          onChange={(e) => {
            if (e.value) pickConsole(e.value);
          }}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1"
        />
        <If
          when={running()}
          else={
            <Button
              disabled={!selectedPath() || !query().trim()}
              onPress={() => void runConsole()}
              class="h-6 rounded-md bg-accent px-2"
            >
              <Text class="text-[11px] text-fg-on-accent">Run</Text>
            </Button>
          }
        >
          <Button accessibilityLabel="Stop" onPress={stopRun} class="h-6 rounded-md bg-bg-control px-2">
            <Text class="text-[11px] text-danger">Stop</Text>
          </Button>
        </If>
        <If
          when={explaining()}
          else={
            <Button
              accessibilityLabel="Explain Plan"
              disabled={!selectedPath() || !query().trim()}
              onPress={() => void explainConsole()}
              class="h-6 rounded-md bg-bg-control px-2"
            >
              <Text class="text-[11px] text-fg-secondary">Explain</Text>
            </Button>
          }
        >
          <Button accessibilityLabel="Stop Explain" onPress={stopExplain} class="h-6 rounded-md bg-bg-control px-2">
            <Text class="text-[11px] text-danger">Stop</Text>
          </Button>
        </If>
        <If when={supportsTransactions(shownKey()?.id)}>
          <Select
            items={txItems()}
            value={manual() ? "manual" : "auto"}
            accessibilityLabel="Transaction mode"
            disabled={!shownKey() || running()}
            onChange={(e) => void setConsoleMode(e.value === "manual")}
            class="h-6 rounded-md bg-bg-control px-2"
          />
          <If when={manual()}>
            <Button
              accessibilityLabel="Commit"
              disabled={!pending() || running()}
              onPress={() => void finishTransaction(true)}
              class="h-6 rounded-md bg-bg-control px-2"
            >
              <Text class="text-[11px] text-success">Commit</Text>
            </Button>
            <Button
              accessibilityLabel="Roll Back"
              disabled={!pending() || running()}
              onPress={() => void finishTransaction(false)}
              class="h-6 rounded-md bg-bg-control px-2"
            >
              <Text class="text-[11px] text-danger">Roll Back</Text>
            </Button>
          </If>
        </If>
        <Button
          accessibilityLabel="In-Editor Results"
          selected={inEditorResults()}
          onPress={() => setInEditorResults(!inEditorResults())}
          class={`h-6 rounded-md px-2 ${inEditorResults() ? "bg-bg-selected" : "bg-bg-control"}`}
        >
          <Text class="text-[11px] text-fg-secondary">In-Editor Results</Text>
        </Button>
        <Button
          accessibilityLabel="Clear All"
          disabled={!output().length}
          onPress={clearLog}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg-secondary">Clear</Text>
        </Button>
      </View>
      <If when={!!selectedPath()}>
        <View class="px-2 pb-1">
          <Input
            value={query()}
            multiline
            placeholder="SQL statement"
            onChange={(e) => query.set(e.value)}
            class="bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
            style={{ height: 52 }}
          />
        </View>
      </If>
      <If when={resultHeaderTabs().length > 1}>
        <View class="px-2">
          <TabStrip
            items={resultHeaderTabs()}
            activeId={String(activeResult())}
            onSelect={(id) => activeResult.set(Number(id))}
            onClose={(id) => {
              const n = Number(id);
              if (n !== OUTPUT_TAB) closeResultTab(n);
            }}
            onTogglePin={(id) => togglePinTab(Number(id))}
            testID="database-result-tabs"
            accessibilityLabel="Results"
          />
        </View>
      </If>
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <If
        when={shownResult() !== null}
        else={
          <If when={!!plan()} else={<LogView />}>
            <PlanView />
          </If>
        }
      >
        <ResultGrid tab={shownResult()!} />
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "databaseOutput",
  render: () => <DatabaseOutputPanel />,
  header: () => null,
};
