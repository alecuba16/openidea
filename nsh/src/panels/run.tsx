/**
 * The Run tool window: pick a configuration, start it, read its console.
 *
 * Ported from `src/features/run`, reduced to the core loop. `run_start`
 * streams `OutputChunk`s through its `onOutput` channel argument over the
 * shared socket (`invokeStream`), and the process's exit arrives both as a
 * final `system` chunk (the exit line) and as the `runExited` event, which
 * resets the buttons.
 *
 * Not ported yet, deliberately rather than faked: stdin input, PTY
 * configurations rendered as a terminal, rerun, and build output routing.
 * `run_stdin` exists on the backend but this console has no input line, so a
 * program that waits on stdin shows its prompt and nothing more until stopped.
 * Configurations themselves are edited in `RunConfigDialog` (the header's Edit
 * button), not here. The console's sessions are the header strip's tabs, one
 * per run, as the reference's Run window keeps them.
 */
import { effect, signal, computed, List, Text, View } from "nsh";
import { Button, Select, Tree, type TreeEntry } from "nsh/base";
import { call, invoke, invokeStream, onEvent, status } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import { TabStrip } from "./panelTabs";
import { createRunTabs, type Line } from "./runTabs";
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

export type { Line } from "./runTabs";

/** Why `start` did or did not launch: a new session opens its own tab, so only a missing configuration fails. */
export type StartOutcome = "started" | "failed";

export const configs = signal<readonly RunConfig[]>([]);
const selectedId = signal<string | null>(null);
const failure = signal("");

/** The window's sessions, one tab each: the strip reads this, the console the active one. */
const tabs = createRunTabs();

let nextKey = 1;

/** Partial line per stream per run, kept until its closing newline arrives. */
const pending = new Map<number, Map<OutputChunk["kind"], string>>();
const MAX_LINES = 4000;

const items = computed(() => configs().map((config) => ({ value: config.id, title: config.name })));
const selected = computed(() => configs().find((config) => config.id === selectedId()) ?? null);

/** Splits a chunk into complete lines, buffering the unterminated tail of run `id`. */
function append(id: number, kind: OutputChunk["kind"], text: string) {
  let rest = (pending.get(id)?.get(kind) ?? "") + text;
  const done: Line[] = [];
  let at = rest.indexOf("\n");
  while (at !== -1) {
    done.push({ key: nextKey++, kind, text: rest.slice(0, at) });
    rest = rest.slice(at + 1);
    at = rest.indexOf("\n");
  }
  let byKind = pending.get(id);
  if (!byKind) pending.set(id, (byKind = new Map()));
  byKind.set(kind, rest);
  if (!done.length) return;
  const tab = tabs.state().tabs.find((t) => t.id === id);
  if (!tab) return;
  const next = [...tab.lines, ...done];
  tabs.patchTab(id, { lines: next.length > MAX_LINES ? next.slice(next.length - MAX_LINES) : next });
}

export async function reloadConfigs() {
  await loadConfigs();
}

async function loadConfigs() {
  failure.set("");
  try {
    const list = await call(invoke<RunConfig[]>("run_configs"));
    configs.set(list);
    if (list.length && !list.some((config) => config.id === selectedId())) selectedId.set(list[0].id);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** The tab's finished test run's JUnit reports, as `run_test_reports` parsed them. */
const reports = computed(() => (tabs.activeTab()?.reports as readonly TestCaseReport[] | undefined) ?? []);

async function start(config: RunConfig | null): Promise<StartOutcome> {
  if (!config) return "failed";
  failure.set("");
  /*
   * The reference asks, then stops a configuration's running instances before
   * starting it again (a `confirmRerun` dialog, `store.ts:1436`); this shell
   * has no confirm dialog, so a same-config live session stops without the
   * question, and the new one opens beside it as its own tab, as a
   * `allowParallel` configuration's does.
   */
  if (!config.allowParallel)
    for (const live of tabs.state().tabs) if (live.running && live.name === config.name) void stopSession(live.id);
  /*
   * The stream answers chunks before the command's own result does, so the
   * early ones buffer under a provisional id and move into the tab once the
   * run id is known, as the reference's session adopts its early output.
   */
  const PROVISIONAL = -1;
  const early: Line[] = [];
  const earlyTail = new Map<OutputChunk["kind"], string>();
  let runId: number | null = null;
  const result = await invokeStream<RunInfo>("run_start", { config, request: null }, "onOutput", (chunk) => {
    const c = chunk as OutputChunk;
    if (typeof c?.text !== "string" || !c.text) return;
    const id = runId ?? PROVISIONAL;
    if (id !== PROVISIONAL) {
      append(id, c.kind ?? "stdout", c.text);
      return;
    }
    let rest = (earlyTail.get(c.kind ?? "stdout") ?? "") + c.text;
    let at = rest.indexOf("\n");
    while (at !== -1) {
      early.push({ key: nextKey++, kind: c.kind ?? "stdout", text: rest.slice(0, at) });
      rest = rest.slice(at + 1);
      at = rest.indexOf("\n");
    }
    earlyTail.set(c.kind ?? "stdout", rest);
  });
  if (result.status === "error") {
    failure.set(result.error.message);
    return "failed";
  }
  runId = result.data.id;
  tabs.openTab({
    id: runId,
    name: result.data.name || config.name,
    running: true,
    lines: early,
    reports: [],
    isTest: !!config.isTest,
  });
  for (const [kind, tail] of earlyTail) if (tail) pending.get(runId)?.set(kind, tail);
  return "started";
}

/** Stops one session, as the reference's `stopSession`: the backend's `run_stop`. */
async function stopSession(id: number) {
  try {
    await call(invoke("run_stop", { id }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** The panel's own Stop, on the console's session. */
async function stop() {
  const tab = tabs.activeTab();
  if (!tab || !tab.running) return;
  await stopSession(tab.id);
}

/** Reads the JUnit reports a finished test run left behind, into its tab, if it wrote any. */
async function collectReports(run: number) {
  try {
    const list = await call(invoke<TestCaseReport[]>("run_test_reports", { run, sinceMs: 0, module: null }));
    if (tabs.state().tabs.some((t) => t.id === run)) tabs.patchTab(run, { reports: list });
  } catch {
    // A run with no report files simply keeps its console, as before.
    if (tabs.state().tabs.some((t) => t.id === run)) tabs.patchTab(run, { reports: [] });
  }
}

/** Opens the configurations editor on the panel's selection, as Edit does. */
async function editConfigs() {
  const { openRunConfigEditor } = await import("../ui/runConfigDialog");
  await openRunConfigEditor(selectedId() ?? undefined);
}

/** The menu's Run entry point: the selected configuration, as the panel's Run button. */
export async function startSelected(): Promise<void> {
  await loadConfigs();
  await start(selected());
}

/** Starts a given configuration directly, the context action's entry. */
export async function startConfig(config: RunConfig): Promise<StartOutcome> {
  return start(config);
}

/** The menu's Stop, when this panel's own run is the one to stop. */
export async function stopRun(): Promise<boolean> {
  const tab = tabs.activeTab();
  if (!tab || !tab.running) return false;
  await stopSession(tab.id);
  return true;
}

/** The selection the menu's Run starts, or null when none is picked. */
export function selectedConfig(): RunConfig | null {
  return selected();
}

/**
 * Picks a configuration by name for the Choose Configuration action, as the
 * reference's picker does, and makes it the panel's selection. Returns the pick,
 * or null when the list is empty or the user dismissed it.
 */
export async function chooseConfig(): Promise<RunConfig | null> {
  await loadConfigs();
  const list = configs();
  if (!list.length) return null;
  const { pickOne } = await import("../ui/pickOne");
  const picked = await pickOne<RunConfig>({
    title: "Run Configuration",
    items: list.map((config) => ({
      key: config.id,
      label: config.name,
      detail: [config.kind, config.command, ...config.args].filter(Boolean).join(" "),
      value: config,
    })),
  });
  if (!picked) return null;
  selectedId.set(picked.id);
  return picked;
}

/** The results tree: run > class > test from the active tab's reports. */
const resultItems = computed(() => testResultItems(tabs.activeTab()?.name ?? selected()?.name ?? "Tests", reports()));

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

function EmptyConsole() {
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">
        {configs().length ? "Run a configuration to see its output" : "No run configurations found"}
      </Text>
    </View>
  );
}

/** The panel may read `run_configs` only with a socket: before `connect` there is none. */
export const canLoadConfigs = (connection: string): boolean => connection === "connected";

/** The header's session strip, as the reference's `runTabs`: one closable tab per run. */
function RunTabs() {
  // The gate and the items are read inside JSX: a component body runs once, so
  // an early return while no run exists would keep the strip out for good.
  return (
    <If when={tabs.state().tabs.length > 0} else={null}>
      <TabStrip
        testID="run-tabs"
        accessibilityLabel="Run sessions"
        items={tabs.state().tabs.map((t) => ({
          id: String(t.id),
          label: t.name,
          pinned: t.pinned,
          tooltip: t.running ? "Running" : "Finished",
        }))}
        activeId={tabs.state().active === null ? null : String(tabs.state().active)}
        onSelect={(id) => tabs.selectTab(Number(id))}
        onClose={(id) => void closeRunTab(Number(id))}
        onTogglePin={(id) => {
          const t = tabs.state().tabs.find((x) => x.id === Number(id));
          if (t) tabs.pinTab(t.id, !t.pinned);
        }}
      />
    </If>
  );
}

/**
 * Closes a session's tab, as the reference's `closeSessionTab`: a live one
 * stops first. The reference asks the user before stopping; this shell has no
 * confirm dialog backend, so the stop is unconditional and the question is
 * not faked here.
 */
async function closeRunTab(id: number) {
  if (tabs.liveOf(id)) await stopSession(id);
  tabs.closeTab(id);
}

function RunPanel() {
  effect(() => {
    // The window draws its islands before `connect` resolves, so this panel can
    // mount with no socket and its first read would answer `unavailable` forever
    // (the status bar said connected while the window offered no configuration).
    // Reading `status()` makes the effect re-run when the connection comes up.
    if (!canLoadConfigs(status())) return;
    void loadConfigs();
    const off = onEvent("runExited", (event) => {
      const e = event as RunExitedEvent;
      const tab = tabs.state().tabs.find((t) => t.id === e.run);
      if (!tab) return;
      tabs.patchTab(e.run, { running: false });
      pending.delete(e.run);
      if (tab.isTest) void collectReports(e.run);
    });
    return off;
  });
  const active = tabs.activeTab;
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Select
          items={items()}
          value={selectedId()}
          placeholder="Run configuration"
          onChange={(e) => selectedId.set(e.value)}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1"
        />
        <Button
          accessibilityLabel="Edit configurations"
          onPress={() => void editConfigs()}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg">Edit</Text>
        </Button>
        {/* A run opens its own tab, so Run stays available; Stop acts on the
            console's own session only, as the reference's toolbar does. */}
        <Button
          accessibilityLabel="Run"
          disabled={!selected()}
          onPress={() => void start(selected())}
          class="px-2 py-1 rounded-md bg-accent"
        >
          <Text class="text-[11px] text-fg-on-accent">Run</Text>
        </Button>
        <Button
          accessibilityLabel="Stop"
          disabled={!active()?.running}
          onPress={() => void stop()}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-danger">Stop</Text>
        </Button>
      </View>
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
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
        each={active()?.lines ?? []}
        keyExtractor={(line) => String(line.key)}
        estimatedItemSize={metrics.row}
        initialScrollAtEnd
        class="flex-1 bg-bg-editor"
        contentClass="p-1"
        accessibilityLabel="Run console"
        empty={<EmptyConsole />}
      >
        {(line) => <LineView line={line()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "run",
  render: () => <RunPanel />,
  header: () => <RunTabs />,
};
