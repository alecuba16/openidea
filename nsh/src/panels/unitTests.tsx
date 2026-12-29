/**
 * The Unit Tests tool window: every test run configuration `run_configs`
 * detects, grouped by kind, each startable through `run_start` with its
 * streamed console (the same loop as the Run window). The reference
 * (`src/features/run/unitTests.ts`) is .NET-only and builds its tree from
 * `run_dotnet_discover_tests`; a run configuration with `isTest` is the
 * family's shared core, and `cargo test` in the rust fixture is one, so this
 * port lists test configurations across kinds instead of .NET only.
 *
 * Not ported yet, deliberately rather than faked: the .NET discovery tree
 * (project › namespace › class › test › case, per-run statuses, the output
 * pane split), debug and coverage launch, Jump to Source, and result
 * attachments from `run_test_reports`. A .NET project gets its discovery error
 * shown rather than a tree, because `run_dotnet_discover_tests` is registered
 * on the server (domain `run_commands`) but its test report never reaches this
 * console: no `runExited` payload carries per-test results.
 */
import { effect, signal, computed, List, Text, View } from "nsh";
import { Button, Tree, type TreeEntry } from "nsh/base";
import { call, invoke, invokeStream, onEvent } from "../platform/ipc";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import { classStatus, groupByClass, testResultItems, type TestCaseReport } from "./runTree";
import type { Panel } from "./types";

type RunConfig = {
  id: string;
  name: string;
  kind: string;
  command: string;
  args: string[];
  cwd: string | null;
  env: { [key: string]: string };
  detected: boolean;
  isTest: boolean;
  debugAdapter: string | null;
  allowParallel?: boolean;
} & Record<string, unknown>;

type RunInfo = { id: number; configId: string; name: string; pid: number | null; running: boolean; pty: boolean };

type OutputChunk = { kind: "stdout" | "stderr" | "system"; text: string };

type RunExitedEvent = { type: "runExited"; run: number; code: number | null };

type Line = { key: number; kind: OutputChunk["kind"]; text: string };

const configs = signal<readonly RunConfig[]>([]);
const failure = signal("");
const running = signal<RunInfo | null>(null);
const lines = signal<readonly Line[]>([]);
/** The configuration the Rerun button restarts. */
const lastStarted = signal<RunConfig | null>(null);
/** The finished run's JUnit reports, as `run_test_reports` parsed them. */
const reports = signal<readonly TestCaseReport[]>([]);
const reportsRun = signal<number | null>(null);

let nextKey = 1;
/** Partial line per stream, kept until its closing newline arrives. */
const pending = new Map<OutputChunk["kind"], string>();
const MAX_LINES = 4000;

/** Test configurations (`isTest`), grouped by kind, sorted by name inside each group. */
const groups = computed(() => {
  const byKind = new Map<string, RunConfig[]>();
  for (const config of configs()) {
    if (!config.isTest) continue;
    const list = byKind.get(config.kind) ?? [];
    list.push(config);
    byKind.set(config.kind, list);
  }
  return [...byKind.entries()]
    .sort((a, b) => a[0].localeCompare(b[0]))
    .map(([kind, list]) => ({ kind, configs: list.sort((a, b) => a.name.localeCompare(b.name)) }));
});

/** Splits a chunk into complete lines, buffering the unterminated tail. */
function append(kind: OutputChunk["kind"], text: string) {
  let rest = (pending.get(kind) ?? "") + text;
  const done: Line[] = [];
  let at = rest.indexOf("\n");
  while (at !== -1) {
    done.push({ key: nextKey++, kind, text: rest.slice(0, at) });
    rest = rest.slice(at + 1);
    at = rest.indexOf("\n");
  }
  pending.set(kind, rest);
  if (!done.length) return;
  lines.update((all) => {
    const next = [...all, ...done];
    return next.length > MAX_LINES ? next.slice(next.length - MAX_LINES) : next;
  });
}

async function loadConfigs() {
  failure.set("");
  try {
    const list = await call(invoke<RunConfig[]>("run_configs"));
    configs.set(list);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

async function start(config: RunConfig): Promise<RunInfo | null> {
  if (running()) return null;
  failure.set("");
  lines.set([]);
  reports.set([]);
  reportsRun.set(null);
  pending.clear();
  lastStarted.set(config);
  const result = await invokeStream<RunInfo>("run_start", { config, request: null }, "onOutput", (chunk) => {
    const c = chunk as OutputChunk;
    if (typeof c?.text === "string") append(c.kind ?? "stdout", c.text);
  });
  if (result.status === "error") {
    failure.set(result.error.message);
    return null;
  }
  running.set(result.data);
  return result.data;
}

/** Resolvers of the run a Run All sequence is waiting on, by run id. */
const exitWaiters = new Map<number, (exited: boolean) => void>();

/** Set by Stop so a Run All sequence does not start the next run. */
let runAllStopped = false;

/** Runs whose exit arrived before their Run All waiter was registered. */
const exitedEarly = new Set<number>();

function waitForExit(id: number): Promise<boolean> {
  if (exitedEarly.delete(id)) return Promise.resolve(true);
  return new Promise((resolve) => exitWaiters.set(id, resolve));
}

/** Runs every test configuration in turn; each ends before the next starts. */
async function runAll() {
  if (running()) return;
  const all = groups().flatMap((group) => group.configs);
  if (!all.length) {
    failure.set("No test configurations found");
    return;
  }
  runAllStopped = false;
  for (const config of all) {
    // A run the user stopped must not queue up the next one.
    // oxlint-disable-next-line no-await-in-loop -- runs are sequential by design; each must end before the next starts.
    const info = await start(config);
    if (!info) break;
    // oxlint-disable-next-line no-await-in-loop -- same sequential contract.
    const exited = await waitForExit(info.id);
    if (!exited || runAllStopped) break;
  }
}

async function stop() {
  const info = running();
  if (!info) return;
  runAllStopped = true;
  const waiter = exitWaiters.get(info.id);
  if (waiter) {
    exitWaiters.delete(info.id);
    waiter(false);
  }
  try {
    await call(invoke<null>("run_stop", { id: info.id }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Reads the JUnit reports a finished test run left behind, if it wrote any. */
async function collectReports(run: number) {
  reportsRun.set(run);
  try {
    const list = await call(invoke<TestCaseReport[]>("run_test_reports", { run, sinceMs: 0, module: null }));
    if (reportsRun() !== run) return;
    reports.set(list);
  } catch {
    // A run with no report files simply keeps its console, as before.
    if (reportsRun() === run) reports.set([]);
  }
}

function LineView(props: { line: Line }) {
  const line = props.line;
  const color = line.kind === "stderr" ? "text-danger" : line.kind === "system" ? "text-fg-secondary" : "text-fg";
  return (
    <View class="px-1" style={{ minHeight: metrics.row }}>
      <Text class={`text-[12px] ${color}`} style={{ fontFamily: "var(--font-mono)" }}>
        {line.text || " "}
      </Text>
    </View>
  );
}

/*
 * A configuration row's menu, as the reference's unit-test tree has, reduced
 * to this panel's own start (no discovery tree or coverage launch here).
 */
function showConfigMenu(config: RunConfig, at: { x: number; y: number }) {
  const busy = !!running();
  const items: Array<ContextMenuItem<"run" | "stop">> = [
    { value: "run", label: `Run '${config.name}'`, disabled: busy },
    { value: "stop", label: "Stop", disabled: !busy },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "run") void start(config);
    else void stop();
  });
}

/** The results tree: run > class > test from the finished run's reports. */
const resultItems = computed(() => testResultItems(lastStarted()?.name ?? "Tests", reports()));

/** Every class group and case by id, so a row can draw its status. */
const byId = computed(() => {
  const classes = new Map<string, { status: ReturnType<typeof classStatus>; cases: TestCaseReport[] }>();
  const cases = new Map<string, TestCaseReport>();
  for (const group of groupByClass(reports())) {
    classes.set(`t:class:${group.className}`, { status: classStatus(group.cases), cases: group.cases });
    for (const c of group.cases) cases.set(`t:${group.className}:${c.name}`, c);
  }
  return { classes, cases };
});

/** The ids the user collapsed; the run and its classes start open. */
const collapsed = signal<ReadonlySet<string>>(new Set());
const expandedIds = computed(() => {
  const base = ["t:root", ...(resultItems()[0]?.children?.map((c) => c.id) ?? [])];
  return base.filter((id) => !collapsed().has(id));
});

/** The selected row of the results tree, owned here and set as the keyboard moves. */
const selectedRow = signal<string | null>(null);

const STATUS_COLOR: Record<string, string> = {
  passed: "bg-success",
  failed: "bg-danger",
  skipped: "bg-fg-muted",
};

function ResultRowView(props: { row: TreeEntry }) {
  const pad = { paddingLeft: 4 + 12 * props.row.depth };
  const group = byId().classes.get(props.row.id);
  const c = byId().cases.get(props.row.id);
  const status = group?.status ?? c?.status;
  return (
    <View class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover" style={{ height: metrics.row, ...pad }}>
      <If when={!!status}>
        <View class={`w-2 h-2 rounded-full ${STATUS_COLOR[status!]}`} />
      </If>
      <Text class="flex-1 text-[12px] text-fg truncate">{props.row.label}</Text>
      <If when={!!c?.durationMs}>
        <Text class="text-[11px] text-fg-secondary" style={{ width: 60 }}>
          {`${Math.round(c!.durationMs!)} ms`}
        </Text>
      </If>
    </View>
  );
}

function GroupView(props: { kind: string; configs: readonly RunConfig[] }) {
  return (
    <View>
      <View class="px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] text-fg-secondary uppercase">{props.kind}</Text>
      </View>
      {props.configs.length ? (
        <Each of={props.configs} key={(config) => config.id}>
          {(config) => (
            <View
              class="flex-row items-center gap-2 rounded-sm px-2 hover:bg-bg-tree-hover"
              style={{ height: metrics.row, paddingLeft: 20 }}
              onPress={(e) => {
                if (e.clickCount === 2) void start(config());
              }}
              onContextMenu={(e) => showConfigMenu(config(), e.pagePosition)}
            >
              <Text class="text-[12px] text-fg truncate flex-1">{config().name}</Text>
              <Button
                accessibilityLabel={`Run ${config().name}`}
                disabled={!!running()}
                onPress={() => void start(config())}
                class="px-2 py-0.5 rounded-md bg-accent"
              >
                <Text class="text-[11px] text-fg-on-accent">Run</Text>
              </Button>
            </View>
          )}
        </Each>
      ) : null}
    </View>
  );
}

function EmptyView() {
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">
        {configs().length ? "No test configurations found" : "No run configurations found"}
      </Text>
    </View>
  );
}

function UnitTestsPanel() {
  effect(() => {
    void loadConfigs();
    const off = onEvent("runExited", (event) => {
      const e = event as RunExitedEvent;
      const waiter = exitWaiters.get(e.run);
      if (waiter) {
        exitWaiters.delete(e.run);
        waiter(true);
      } else {
        exitedEarly.add(e.run);
      }
      if (running()?.id !== e.run) {
        return;
      }
      const wasTest = !!lastStarted()?.isTest;
      running.set(null);
      if (wasTest) void collectReports(e.run);
    });
    return off;
  });
  return (
    <View class="flex-1">
      <View
        class="flex-row items-center gap-2 px-2 border-b border-border"
        style={{ height: metrics.toolwindowHeader }}
      >
        <Text class="text-[11px] text-fg-secondary flex-1 truncate">
          {running() ? running()?.name : "Double-press a test configuration to run it"}
        </Text>
        <If
          when={!!running()}
          else={
            <Button
              accessibilityLabel="Rerun"
              disabled={!lastStarted()}
              onPress={() => void start(lastStarted()!)}
              class="px-2 py-1 rounded-md bg-accent"
            >
              <Text class="text-[11px] text-fg-on-accent">Rerun</Text>
            </Button>
          }
        >
          <Button accessibilityLabel="Stop" onPress={() => void stop()} class="px-2 py-1 rounded-md bg-bg-control">
            <Text class="text-[11px] text-danger">Stop</Text>
          </Button>
        </If>
      </View>
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <View style={{ flex: 1, minHeight: 120 }}>
        <If when={groups().length} else={<EmptyView />}>
          <List each={groups()} keyExtractor={(group) => group.kind} style={{ flex: 1 }}>
            {(group) => <GroupView kind={group().kind} configs={group().configs} />}
          </List>
        </If>
      </View>
      <If when={!!resultItems().length}>
        <Tree
          style={{ height: 180 }}
          items={resultItems()}
          expanded={expandedIds()}
          selected={selectedRow()}
          onSelectedChange={(e) => selectedRow.set(e.selected)}
          onExpandedChange={(e) => collapsed.set(new Set([...expandedIds()].filter((id) => !e.expanded.includes(id))))}
          accessibilityLabel="Test results"
          itemClass="rounded-md hover:bg-bg-hover selected:bg-bg-selected"
          renderItem={(row) => <ResultRowView row={row} />}
        />
      </If>
      <List
        each={lines()}
        keyExtractor={(line) => String(line.key)}
        estimatedItemSize={metrics.row}
        initialScrollAtEnd
        style={{ height: 180 }}
        class="bg-bg-editor border-t border-border"
        contentClass="p-1"
        accessibilityLabel="Unit Tests console"
        empty={
          <View class="flex-1 items-center justify-center">
            <Text class="text-[12px] text-fg-secondary">Run a test to see its output</Text>
          </View>
        }
      >
        {(line) => <LineView line={line()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "unitTests",
  render: () => <UnitTestsPanel />,
  header: () => (
    <Button
      accessibilityLabel="Run all tests"
      disabled={!!running() || !groups().length}
      onPress={() => void runAll()}
      class="h-6 rounded-md px-2 hover:bg-bg-hover"
    >
      <Text class="text-[11px] text-fg-secondary">Run All</Text>
    </Button>
  ),
};
