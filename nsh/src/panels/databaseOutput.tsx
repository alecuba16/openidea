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
 * Not ported, deliberately rather than faked: result tabs and grids (the
 * `database` panel owns the query box and its grid; this window is the log),
 * query parameters, manual-commit control and rollback lines, in-editor
 * results, pinning, and Copy / Save of the log.
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { Button, Input, Select, Tree, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent } from "../platform/ipc";
import { focusedDocument, type DocumentInfo } from "../editor/tabs";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type DataSource = { id: string; name: string; driver: string };

type SqlStatement = { from: number; to: number; text: string };

type QueryResult = {
  statement: string;
  columns: { name: string; typeName: string }[];
  rows: (string | null)[][];
  affected: number | null;
  hasMore: boolean;
  elapsedMs: number | null;
  executionMs: number | null;
};

type StatementOutcome = { statement: SqlStatement; result: QueryResult | null; error: string | null };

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

/** The language id of SQL files and consoles, the reference's `SQL_LANGUAGE`. */
const SQL_LANGUAGE = "sql";

/** The console a focused document names, as the reference's `sqlPath` picks it: a SQL document the consoles list, else nothing. */
function sqlConsole(doc: DocumentInfo | null, entries: readonly ConsoleEntry[]): string | null {
  if (!doc || doc.language !== SQL_LANGUAGE) return null;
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
}

/** The console the window shows, for the harness's readout of the follow. */
export function selectedConsole(): string | null {
  return selectedPath();
}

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

/** Runs the console's text, logging every statement to the Output log. */
async function runConsole() {
  const path = selectedPath();
  const id = path ? consoleIds[path] : undefined;
  const text = query().trim();
  if (!id || !text || running()) return;
  failure.set("");
  const request = nextRequestId();
  if (runRequest !== null) void call(invoke("cancel_request", { id: runRequest })).catch(() => {});
  runRequest = request;
  running.set(true);
  try {
    const statements = await call(
      invoke<SqlStatement[]>("db_statements", { id, text: query(), from: 0, to: query().length, request }),
    );
    if (runRequest !== request) return;
    if (!statements.length) {
      addLine("info", "Nothing to run", promptOf(id));
      return;
    }
    // "Connected" only when the target was not connected before the run.
    const live = await call(invoke<string[]>("db_connected"));
    let logConnected = !live.includes(id);
    const result = await invokeStream(
      "db_execute_stream",
      { request, id, statements, maxRows: MAX_ROWS, schema: null, cellLimit: null, console: null, consoleManual: null },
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
          addLine("statement", outcome.statement.text, `${promptOf(id)}>`);
          addLine(
            outcome.error ? "error" : "result",
            outcome.error ? `[${promptOf(id)}] ${outcome.error}` : outcomeSummary(outcome),
          );
        }
      },
    );
    if (runRequest !== request) return;
    if (result.status === "error") {
      if (result.error.kind !== "cancelled") addLine("error", `[${promptOf(id)}] ${result.error.message}`);
      else addLine("info", "Cancelled");
    }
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

/** The Output log, as the window shows it when no plan is on. */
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

function DatabaseOutputPanel() {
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
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <If when={!!plan()} else={<LogView />}>
        <PlanView />
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "databaseOutput",
  render: () => <DatabaseOutputPanel />,
};
