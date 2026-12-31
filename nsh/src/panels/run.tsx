/**
 * The Run tool window: pick a configuration, start it, read its console.
 *
 * Ported from `src/features/run`, reduced to the core loop. `run_start`
 * streams `OutputChunk`s through its `onOutput` channel argument over the
 * shared socket (`invokeStream`), and the process's exit arrives both as a
 * final `system` chunk (the exit line) and as the `runExited` event, which
 * resets the buttons.
 *
 * Not ported yet, deliberately rather than faked: PTY configurations
 * rendered as a terminal, and build output routing. Rerun repeats the
 * console's own session launch (the reference's `rerunSession`,
 * store.ts:2488-2491, over its `rerunConfig`: this port keeps each session's
 * own config, so the repeat needs no lookup) and keeps its tab, as the
 * reference's rerun adopts the session's tab. Stdin input is
 * the input row at the console's end: Enter sends the line through
 * `run_stdin`, echoed in green as IDEA does (the reference's `sendStdin`,
 * store.ts:2682-2695), while the run lives (`acceptsInput`, store.ts:2670).
 * Console lines carry the ANSI styles the process printed and their links
 * (`findOutputLinks`), resolved and opened as the reference's `openTarget`
 * does. Configurations themselves are edited in `RunConfigDialog` (the
 * header's Edit button), not here. The console's sessions are the header
 * strip's tabs, one per run, as the reference's Run window keeps them.
 */
import { effect, signal, computed, List, Text, View } from "nsh";
import { Button, Input, Select, Tree, type TreeEntry } from "nsh/base";
import { call, invoke, invokeStream, onEvent, status } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import { AnsiStream, appendSpans, spanStyle, spanText, type Span } from "../ui/ansi";
import { segmentSpans } from "../ui/spanSegments";
import { findOutputLinks, type OutputLink } from "../ui/outputLinks";
import { openOutputLink, runDirectory } from "../ui/runNavigate";
import { projectRoot } from "./projectRoot";
import { TabStrip } from "./panelTabs";
import { createRunTabs, type Line } from "./runTabs";
import { classStatus, groupByClass, testResultItems, type TestCaseReport } from "./runTree";
import { dialog as traceDialogOpen, StackTraceDialog, traceLines, traceTitle } from "./stackTrace";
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
const pending = new Map<number, Map<OutputChunk["kind"], Span[]>>();
/** One ANSI parser per stream per run, keeping each style across chunks. */
const streams = new Map<number, Map<OutputChunk["kind"], AnsiStream>>();
const MAX_LINES = 4000;

const items = computed(() => configs().map((config) => ({ value: config.id, title: config.name })));
const selected = computed(() => configs().find((config) => config.id === selectedId()) ?? null);

/** The run's stream parser, one per kind, as the reference's per-session pair. */
function streamOf(id: number, kind: OutputChunk["kind"]): AnsiStream {
  let byKind = streams.get(id);
  if (!byKind) streams.set(id, (byKind = new Map()));
  let s = byKind.get(kind);
  if (!s) byKind.set(kind, (s = new AnsiStream()));
  return s;
}

/** A line's links, found once per line as it completes. */
function lineLinks(text: string): readonly OutputLink[] {
  // System chunks (the exit line) carry no links, as the reference's line.kind gate does.
  return findOutputLinks(text);
}

/** Splits a chunk into complete styled lines, buffering the unterminated tail of run `id`. */
function append(id: number, kind: OutputChunk["kind"], text: string) {
  let rest = appendSpans(pending.get(id)?.get(kind) ?? [], streamOf(id, kind).parse(text));
  const done: Line[] = [];
  for (;;) {
    const at = rest.findIndex((s) => s.text.includes("\n"));
    if (at < 0) break;
    let before = rest.slice(0, at);
    const split = rest[at]!;
    const nl = split.text.indexOf("\n");
    if (nl > 0) before = appendSpans(before, [{ ...split, text: split.text.slice(0, nl) }]);
    const after = nl + 1 < split.text.length ? [{ ...split, text: split.text.slice(nl + 1) }] : [];
    const spans = before;
    const lineText = spanText(spans);
    done.push({
      key: nextKey++,
      kind,
      text: lineText,
      spans,
      // System chunks (the exit line) carry no links, as the reference's line.kind gate does.
      ...(kind !== "system" ? { links: lineLinks(lineText) } : {}),
    });
    rest = [...after, ...rest.slice(at + 1)];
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
  const earlyTail = new Map<OutputChunk["kind"], Span[]>();
  let runId: number | null = null;
  const result = await invokeStream<RunInfo>("run_start", { config, request: null }, "onOutput", (chunk) => {
    const c = chunk as OutputChunk;
    if (typeof c?.text !== "string" || !c.text) return;
    const kind = c.kind ?? "stdout";
    const id = runId ?? PROVISIONAL;
    if (id !== PROVISIONAL) {
      append(id, kind, c.text);
      return;
    }
    let rest = appendSpans(earlyTail.get(kind) ?? [], streamOf(PROVISIONAL, kind).parse(c.text));
    for (;;) {
      const at = rest.findIndex((s) => s.text.includes("\n"));
      if (at < 0) break;
      let before = rest.slice(0, at);
      const split = rest[at]!;
      const nl = split.text.indexOf("\n");
      if (nl > 0) before = appendSpans(before, [{ ...split, text: split.text.slice(0, nl) }]);
      const after = nl + 1 < split.text.length ? [{ ...split, text: split.text.slice(nl + 1) }] : [];
      const lineText = spanText(before);
      early.push({
        key: nextKey++,
        kind,
        text: lineText,
        spans: before,
        ...(kind !== "system" ? { links: lineLinks(lineText) } : {}),
      });
      rest = [...after, ...rest.slice(at + 1)];
    }
    earlyTail.set(kind, rest);
  });
  if (result.status === "error") {
    failure.set(result.error.message);
    return "failed";
  }
  runId = result.data.id;
  launches.set(runId, config);
  tabs.openTab({
    id: runId,
    name: result.data.name || config.name,
    running: true,
    lines: early,
    cwd: (config.cwd as string | null) ?? null,
    reports: [],
    isTest: !!config.isTest,
  });
  for (const [kind, tail] of earlyTail) if (tail.length) pending.get(runId)?.set(kind, tail);
  /* The provisional stream's carried style and any tail move with the output. */
  const provisional = streams.get(PROVISIONAL);
  if (provisional) {
    const real = streams.get(runId) ?? new Map();
    streams.set(runId, real);
    for (const [kind, s] of provisional) real.set(kind, s);
    streams.delete(PROVISIONAL);
  }
  const tailKinds = pending.get(PROVISIONAL);
  if (tailKinds) {
    const real = pending.get(runId) ?? new Map();
    pending.set(runId, real);
    for (const [kind, tail] of tailKinds) if (tail.length && !real.has(kind)) real.set(kind, tail);
    pending.delete(PROVISIONAL);
  }
  return "started";
}

/** Typed input of the console's session, as the reference's `ConsoleInput` (ConsoleView.tsx:581-590). */
const consoleInput = signal("");

/** Sends `line` to the running session's stdin, echoed in green as IDEA does (`sendStdin`, store.ts:2682-2695). */
async function sendStdin(run: number, line: string) {
  append(run, "stdout", `\x1b[32m${line}\x1b[39m\n`);
  try {
    await call(invoke("run_stdin", { id: run, data: `${line}\n` }));
  } catch (e) {
    append(run, "system", `Cannot write to stdin: ${e instanceof Error ? e.message : String(e)}\n`);
  }
}

/** Stops one session, as the reference's `stopSession`: the backend's `run_stop`. */
async function stopSession(id: number) {
  try {
    await call(invoke("run_stop", { id }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Each session's own launch config, kept for its rerun as the reference's session holds its config. */
const launches = new Map<number, RunConfig>();

/**
 * The reference's `rerunSession` (store.ts:2488-2491): repeats the console's
 * own session. Its `startRun` stops the configuration's live instances
 * itself, so this repeat needs no stop of its own: `start` sends the one
 * stop, and the new run takes its own tab, as every `start` does.
 */
async function rerun(): Promise<void> {
  const tab = tabs.activeTab();
  if (!tab || tab.trace) return;
  const config = launches.get(tab.id);
  if (!config) return;
  await start(config);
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

/** The next id a trace tab takes; run sessions take the wire's own ids, so
 * traces count down from a negative range the server never hands out. */
let nextTraceId = -1;

/** The project's root, which a trace's relative frames resolve against (the reference's `cwd`). */
function traceCwd(): string | null {
  return projectRoot();
}

/**
 * A pasted trace as a tab of this window, as the reference's `addTrace`: a
 * fresh id, the exception line for its title, its lines already parsed for
 * links, the project root as the directory its frames resolve against.
 */
export function addStackTraceTab(raw: string): number {
  const id = nextTraceId--;
  tabs.openTab({
    id,
    name: traceTitle(raw),
    running: false,
    lines: traceLines(raw),
    cwd: traceCwd(),
    reports: [],
    isTest: false,
    trace: raw,
  });
  return id;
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

function LineView(props: { line: Line; cwd: string }) {
  const line = props.line;
  const color = line.kind === "stderr" ? "text-danger" : line.kind === "system" ? "text-fg-secondary" : "text-fg";
  const segments = segmentSpans(line.spans, line.links ?? []);
  return (
    <View class="px-1" style={{ minHeight: metrics.row }}>
      <Text class={`text-[12px] ${color}`} style={{ fontFamily: "var(--font-mono)" }}>
        {segments.length ? (
          <Each of={segments} key="index">
            {(seg) =>
              seg().link ? (
                <Text
                  class="text-[12px] text-link underline"
                  style={{ fontFamily: "var(--font-mono)", ...spanStyle(seg().style) }}
                  accessibilityLabel={`Console link: ${seg().text}`}
                  onPress={() => void openOutputLink(seg().link!, props.cwd)}
                >
                  {seg().text}
                </Text>
              ) : (
                <Text class="text-[12px]" style={{ fontFamily: "var(--font-mono)", ...spanStyle(seg().style) }}>
                  {seg().text}
                </Text>
              )
            }
          </Each>
        ) : (
          " "
        )}
      </Text>
    </View>
  );
}

function EmptyConsole() {
  // IDEA's empty Run tool window: the three ways to run something (RunView.tsx:762-783).
  return (
    <View class="flex-1 items-center justify-center px-6 py-6">
      <View class="items-start gap-1" style={{ maxWidth: 320 }}>
        <Text class="text-[13px] text-fg-subtle">To run your code, do one of the following:</Text>
        <Text class="text-[13px] text-fg-subtle">— Click the Run icon in the editor gutter</Text>
        <Text class="text-[13px] text-fg-subtle">{'— Select "Run…" in the editor context menu'}</Text>
        <View class="flex-row">
          <Text class="text-[13px] text-fg-subtle">— Launch a </Text>
          <Text class="text-[13px] text-link" onPress={() => void editConfigs()}>
            run configuration
          </Text>
          <Text class="text-[13px] text-fg-subtle"> (⌃⌥R)</Text>
        </View>
      </View>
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
  const closed = tabs.closeTab(id);
  if (closed.running) await stopSession(id);
  launches.delete(id);
  pending.delete(id);
  streams.delete(id);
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
      streams.delete(e.run);
      if (tab.isTest) void collectReports(e.run);
    });
    return off;
  });
  const active = tabs.activeTab;
  // A trace tab owns the body the way a session's console does: the reference's
  // `StackTracePanel` draws the trace console alone, no configuration picker.
  const isTrace = computed(() => !!active()?.trace);
  // The directory the run started in, which its console's printed relative paths resolve against.
  const cwd = runDirectory(active()?.cwd ?? null);
  return (
    <View class="flex-1">
      {/* The reference's RunView draws no toolbar in its empty state
          (RunView.tsx:758-783): only the three hints. */}
      <If when={!isTrace() && !!active()}>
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
          {/* The reference's toolbar Rerun (RunView.tsx:387-390): repeats the
              console's own session, live or finished. */}
          <Button
            accessibilityLabel="Rerun"
            disabled={!active() || !!active()?.trace || !launches.has(active()?.id ?? -1)}
            onPress={() => void rerun()}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">Rerun</Text>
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
      </If>
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <If when={!!resultItems().length && !isTrace()}>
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
        accessibilityLabel={isTrace() ? "Stack trace" : "Run console"}
        empty={<EmptyConsole />}
      >
        {(line) => <LineView line={line()} cwd={cwd} />}
      </List>
      {/* The pending input row, as the reference's `pendingInput`: only while
          the run lives, so a stopped console offers nothing to type into. */}
      <If when={!!active()?.running}>
        <View class="border-t border-border px-2 py-1">
          <Input
            value={consoleInput()}
            accessibilityLabel="Console input"
            placeholder=""
            autoFocus
            submitBehavior="submit"
            onChange={(e) => consoleInput.set(e.value)}
            onSubmit={(e) => {
              const line = e.text;
              consoleInput.set("");
              if (line) void sendStdin(active()?.id ?? -1, line);
            }}
            class="bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
          />
        </View>
      </If>
      {/* A stack trace opened from Analyze Stack Trace, as the reference's
          dialog: its Analyze opens this window's trace tab and shows it. The
          gate re-runs the dialog's body, which reads the clipboard only open. */}
      <If when={traceDialogOpen() !== null}>
        <StackTraceDialog onAnalyze={(text) => addStackTraceTab(text)} />
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "run",
  render: () => <RunPanel />,
  header: () => <RunTabs />,
};
