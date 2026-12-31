/**
 * The Unit Tests tool window: every test run configuration `run_configs`
 * detects, grouped by kind, each startable through `run_start` with its
 * streamed console (the same loop as the Run window). The reference
 * (`src/features/run/unitTests.ts`) is .NET-only and builds its tree from
 * `run_dotnet_discover_tests`; a run configuration with `isTest` is the
 * family's shared core, and `cargo test` in the rust fixture is one, so this
 * port lists test configurations across kinds instead of .NET only, and a
 * .NET project also gets the reference's discovery tree (namespace › class ›
 * test › case) under its own node, with the last run's status on a test the
 * reports named. Double-pressing a discovered node starts the project's own
 * configuration: the server takes no per-test filter, so one node runs the
 * whole project, as the reference's adapter-less runs do.
 *
 * Not ported yet, deliberately rather than faked: Jump to Source (VSTest
 * reports no file or line) and per-test running, since nsh's server takes
 * no testMethods consumer and a discovered node runs its whole project. A
 * configuration's context menu runs, debugs (`debug_start`, the Debug
 * window's launch) and covers it (`coverage_prepare` + `run_start`, the
 * Coverage window's flow), as the reference's tree menu does; the results
 * area splits tree and output at the reference's default 45/55, without its
 * resizable handle, and the output pane shows the selected test's message,
 * stack trace and printed output from `run_test_reports`.
 */
import { effect, signal, computed, List, Text, View } from "nsh";
import { Button, Tree, type TreeEntry } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent } from "../platform/ipc";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import { startConfigDebug } from "./debug";
import { runConfigWithCoverage } from "./coverage";
import { classStatus, groupByClass, testResultItems, type TestCaseReport } from "./runTree";
import {
  discoveryProjects,
  discoveryTree,
  rowItem,
  rowStatuses,
  type DiscoveryProject,
  type DotnetTestDiscovery,
  type StatusOf,
} from "./dotnetDiscovery";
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
  /** The configuration type's own fields, as detection writes them (flat on the wire). */
  params?: Record<string, unknown>;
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
/** Each .NET project's discovery answer, kept while others are discovered again. */
const discoveries = signal<ReadonlyMap<string, DotnetTestDiscovery>>(new Map());

/** The projects to discover, the reference's filter over the loaded configurations. */
const projects = computed(() => discoveryProjects(configs()));

/**
 * The last status a report gave a test: `Class.Method` for the test, its case
 * name for a case. The discovery tree asks for each row it draws.
 */
const statusOf: StatusOf = (className, method, testCase) => {
  for (const r of reports()) {
    if (r.className !== className) continue;
    if (r.name === method && testCase == null) return r.status;
    if (r.name === testCase || (!testCase && r.name !== method && r.name.startsWith(`${method}(`))) return r.status;
  }
  return null;
};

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
    void discover();
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Discovery requests in flight, so a reload cancels what it replaces. */
let discoveryRequests: number[] = [];
/** Bumped by each discovery start: a stale answer cannot overwrite a newer one. */
let discoveryGeneration = 0;

async function cancelDiscovery() {
  discoveryGeneration++;
  for (const request of discoveryRequests) void call(invoke<null>("cancel_request", { id: request })).catch(() => {});
  discoveryRequests = [];
}

/**
 * Lists every .NET test project's tests, one `run_dotnet_discover_tests` per
 * project, as the reference's discovery loop does; a project's answer is kept
 * while the next one is asked. Projects build one at a time in the reference
 * (they share referenced projects' outputs), so the calls go one by one.
 */
async function discover(refresh = false) {
  await cancelDiscovery();
  const current = ++discoveryGeneration;
  for (const project of projects()) {
    const request = nextRequestId();
    discoveryRequests.push(request);
    let found: DotnetTestDiscovery;
    try {
      // oxlint-disable-next-line no-await-in-loop -- projects build one at a time: they share referenced projects' outputs
      found = await call(
        invoke<DotnetTestDiscovery>("run_dotnet_discover_tests", {
          project: project.project,
          framework: project.framework,
          refresh,
          request,
        }),
      );
    } catch (e) {
      if (current !== discoveryGeneration) return;
      found = { targetPath: "", error: e instanceof Error ? e.message : String(e), tests: [] };
    } finally {
      discoveryRequests = discoveryRequests.filter((r) => r !== request);
    }
    if (current !== discoveryGeneration) return;
    discoveries.update((all) => new Map(all).set(project.project, found));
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
 * A configuration row's menu, as the reference's unit-test tree has: run, debug
 * and coverage launch over the wires the Debug and Coverage windows own
 * (`debug_start` behind `startConfigDebug`, `coverage_prepare` behind
 * `runConfigWithCoverage`), and Stop for the run in flight.
 */
function showConfigMenu(config: RunConfig, at: { x: number; y: number }) {
  const busy = !!running();
  const items: Array<ContextMenuItem<"run" | "debug" | "coverage" | "stop">> = [
    { value: "run", label: `Run '${config.name}'`, disabled: busy },
    { value: "debug", label: `Debug '${config.name}'`, disabled: busy || !config.debugAdapter },
    { value: "coverage", label: `Run '${config.name}' with Coverage`, disabled: busy },
    { kind: "separator" },
    { value: "stop", label: "Stop", disabled: !busy },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "run") void start(config);
    else if (picked === "debug") void startConfigDebug(config);
    else if (picked === "coverage") void runConfigWithCoverage(config);
    else if (picked === "stop") void stop();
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

/**
 * The selected row's report, the one whose output the pane beside the tree
 * shows: a case's own, or the first case of the class or run a class row's
 * group holds, as the reference's `nodeOutput` walks a node's children.
 */
const selectedReport = computed(() => {
  const id = selectedRow();
  if (!id) return null;
  return byId().cases.get(id) ?? byId().classes.get(id)?.cases[0] ?? null;
});

/**
 * The lines the output pane draws: the selected report's failure or error
 * message, the stack trace `output` holds, and what the test printed in
 * `stdout`, in that order, as the reference's output pane reads the selected
 * node's `nodeOutput`. A component body runs once, so the pane reads this
 * computed in its JSX, where the signal is tracked.
 */
const outputLines = computed(() => {
  const report = selectedReport();
  return report ? reportText(report) : [];
});

/**
 * A report's message, stack trace and printed output, in the order the output
 * pane shows them.
 */
function reportText(report: TestCaseReport): string[] {
  const out: string[] = [];
  if (report.message) out.push(report.message);
  if (report.output) out.push(report.output);
  if (report.stdout) out.push(report.stdout);
  return out.flatMap((text) => text.split("\n"));
}

/**
 * The output half of the results split, the reference's `output` SplitPanel:
 * the selected test's message, stack trace and printed output, or the same
 * prompts the reference shows with nothing selected or no output.
 */
function OutputPane() {
  return (
    <View class="flex-1 border-l border-border bg-bg-editor" style={{ flexGrow: 55, minWidth: 120 }}>
      <If
        when={outputLines().length}
        else={
          <View class="flex-1 items-center justify-center">
            <Text class="text-[12px] text-fg-secondary">
              {selectedReport() ? "No output" : "Select a test to see its output"}
            </Text>
          </View>
        }
      >
        <List each={outputLines()} keyExtractor={(_, i) => String(i)} style={{ flex: 1 }} contentClass="p-1">
          {(line) => (
            <View class="px-1" style={{ minHeight: metrics.row }}>
              <Text class="text-[12px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
                {line() || " "}
              </Text>
            </View>
          )}
        </List>
      </If>
    </View>
  );
}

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

/** A configuration's `project` param, `""` when it has none. */
function projectParam(config: RunConfig): string {
  const project = config.params?.project;
  return typeof project === "string" ? project : "";
}

/** The discovery tree of every project whose answer landed, each under the panel. */
const discoveryRows = computed(() =>
  projects()
    .filter((p) => discoveries().has(p.project))
    .map((p) => discoveryTree(p, discoveries().get(p.project)!, statusOf)),
);
const discoveryItems = computed(() => discoveryRows().map(rowItem));

/** Every discovered row's status by id, so a row draws its dot. */
const discoveryStatuses = computed(() => {
  const map = new Map<string, string | null>();
  for (const row of discoveryRows()) for (const [id, status] of rowStatuses(row)) map.set(id, status);
  return map;
});

/** The ids open by default: a project, its namespaces and its classes; a test's cases fold. */
const discoveryDefaults = computed(() => {
  const open: string[] = [];
  for (const row of discoveryRows()) {
    open.push(row.item.id);
    for (const child of row.children) {
      open.push(child.item.id);
      for (const grandchild of child.children) open.push(grandchild.item.id);
    }
  }
  return open;
});
/** Defaults the user collapsed, and non-defaults the user opened. */
const discoveryCollapsed = signal<ReadonlySet<string>>(new Set());
const discoveryOpened = signal<ReadonlySet<string>>(new Set());
const discoveryExpanded = computed(() => [
  ...discoveryDefaults().filter((id) => !discoveryCollapsed().has(id)),
  ...[...discoveryOpened()].filter((id) => !discoveryDefaults().includes(id)),
]);

/** Follows the tree's own expansion change, keeping the two sets in step. */
function discoveryExpandedChange(expanded: readonly string[]) {
  const prev = discoveryExpanded();
  const collapsed = new Set(discoveryCollapsed());
  const opened = new Set(discoveryOpened());
  for (const id of prev)
    if (!expanded.includes(id)) {
      collapsed.add(id);
      opened.delete(id);
    }
  for (const id of expanded)
    if (!prev.includes(id)) {
      opened.add(id);
      collapsed.delete(id);
    }
  discoveryCollapsed.set(collapsed);
  discoveryOpened.set(opened);
}

/** The discovery row a double-press starts its project's configuration for, if any. */
function projectOfRow(id: string): DiscoveryProject | null {
  for (const p of projects()) if (id.startsWith(`d:${p.project}:`)) return p;
  return null;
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
            <View>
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
              {/* A .NET project's discovered tests, under its own configuration row. */}
              <If when={config().kind === "dotnet-test" && discoveries().has(projectParam(config()))}>
                <Tree
                  style={{ maxHeight: 240 }}
                  items={discoveryItems().filter(
                    (t) => t.id === `d:${projectParam(config())}:root` || t.id === `d:${projectParam(config())}:error`,
                  )}
                  expanded={discoveryExpanded()}
                  onExpandedChange={(e) => discoveryExpandedChange(e.expanded)}
                  accessibilityLabel="Discovered tests"
                  itemClass="rounded-md hover:bg-bg-hover"
                  onAction={(e) => {
                    // The server takes no per-test filter, so any node runs its project's configuration.
                    const project = projectOfRow(e.id);
                    if (project) void start(project.config as RunConfig);
                  }}
                  renderItem={(row) => <DiscoveryRowView row={row} />}
                />
              </If>
            </View>
          )}
        </Each>
      ) : null}
    </View>
  );
}

const DISCOVERY_ERROR_COLOR = "text-danger";

/** A discovered row: its status dot, its label, an error row in danger red. */
function DiscoveryRowView(props: { row: TreeEntry }) {
  const status = discoveryStatuses().get(props.row.id) ?? null;
  const pad = { paddingLeft: 4 + 12 * props.row.depth };
  return (
    <View class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover" style={{ height: metrics.row, ...pad }}>
      <If when={!!status}>
        <View class={`w-2 h-2 rounded-full ${STATUS_COLOR[status!]}`} />
      </If>
      <Text class={`text-[12px] truncate ${props.row.id.endsWith(":error") ? DISCOVERY_ERROR_COLOR : "text-fg"}`}>
        {props.row.label}
      </Text>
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
        {/* The results split, the reference's tree|output SplitGroup at its
            default 45/55, without the reference's resizable handle: nsh has no
            split-handle primitive, so the proportions are fixed. */}
        <View class="flex-row" style={{ height: 180 }}>
          <Tree
            style={{ flexGrow: 45, minWidth: 120 }}
            items={resultItems()}
            expanded={expandedIds()}
            selected={selectedRow()}
            onSelectedChange={(e) => selectedRow.set(e.selected)}
            onExpandedChange={(e) =>
              collapsed.set(new Set([...expandedIds()].filter((id) => !e.expanded.includes(id))))
            }
            accessibilityLabel="Test results"
            itemClass="rounded-md hover:bg-bg-hover selected:bg-bg-selected"
            renderItem={(row) => <ResultRowView row={row} />}
          />
          <OutputPane />
        </View>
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
