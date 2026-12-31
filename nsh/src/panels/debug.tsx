/**
 * The Debug tool window, reduced to the useful core of `src/features/debugger`.
 *
 * Sessions come from `debug_sessions` (this window's live sessions, adopted
 * also while `debug_start` is in flight, whose events arrive before its id):
 * toolbar start/stop plus Rerun (the reference's `debug.rerun`, which repeats
 * the launch of the root session's configuration), Threads & Frames, Variables
 * of the selected frame (`debug_scopes` then `debug_variables` of the first
 * non-expensive scope), and the Console fed by the `debug` IdeEvent, its
 * output styled through the shared `AnsiStream` (one parser per session and
 * category, as the reference's `ansiStreams`, state.ts:273) with the
 * reference's category inks (`cat-stderr` danger, `console`/`system`
 * fg-subtle, `result` fg-emphasis). A start goes through the same launch
 * builder the desktop uses for a run configuration's adapter
 * (`src/features/debugger/launch.ts`'s cargo/js/node/generic line, minus
 * the settings the nsh shell does not hold). Breakpoints and watches are
 * persisted per project root through the shell's `Storage`, as the
 * reference's `localStorage` maps are (`breakpoints/store.ts`'s
 * `openidea.debugger.breakpoints:<root>`, state.ts's
 * `openidea.debugger.watches:<root>`), and pushed to the backend on load.
 *
 * Not ported yet, deliberately rather than faked: the execution point's
 * inline values after identifiers (the reference's syntax-tree walk; the
 * line background itself is ported through `EditorDecoration.lineClass`),
 * memory/disassembly/streams/exception filter panes, child-session
 * re-parenting beyond display, a browser launch's own session hiding behind
 * its page's tab, and the expression input for non-attached adapters.
 */
import { effect, signal, computed, Clipboard, List, Storage, Text, View } from "nsh";
import { Button, Input, Select, Tree } from "nsh/base";
import { call, invoke, onEvent } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { caretPosition, openDocument, openFile, revealLine } from "../editor/EditorArea";
import { promptText } from "../editor/promptText";
import { projectRoot } from "./project";
import { executionPoint } from "../editor/executionPoint";
import { metrics } from "../ui/metrics";
import { AnsiStream, appendSpans, spanStyle, type Span } from "../ui/ansi";
import { pathOf, variableItems, type DebugVariable } from "./debugTree";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import {
  breakpointStates,
  breakpoints,
  breakpointsOf,
  consumeTemporary,
  setBreakpointFields,
  toggleAt,
  toggleTemporaryAt,
  writeBreakpoints,
  type BreakpointMap,
} from "./breakpoints";
import type { Panel } from "./types";
import { TabStrip } from "./panelTabs";
import { createDebugTabs } from "./debugTabs";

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
} & Record<string, unknown>;

export type { RunConfig };

type LaunchConfig = {
  name: string;
  adapter: string;
  request: string;
  program: string | null;
  args: string[];
  cwd: string | null;
  env: { [key: string]: string };
  extraJson: string | null;
};

type SessionInfo = { id: number; name: string; adapter: string; parent: number | null };
type ThreadInfo = { id: number; name: string };
type Frame = {
  id: number;
  name: string;
  path: string | null;
  line: number;
  column: number;
  presentationHint: string | null;
};
type Scope = { name: string; variablesReference: number; expensive: boolean };
type Variable = { name: string; value: string; typeName: string | null; variablesReference: number; lazy?: boolean };
type AttachableProcess = {
  pid: number;
  name: string;
  commandLine: string;
  kind: string;
  adapter: string;
  host: string | null;
  port: number | null;
};
type SessionStatus = "starting" | "running" | "paused" | "stopping" | "terminated";

type Session = {
  id: number;
  name: string;
  adapter: string;
  parent: number | null;
  status: SessionStatus;
  stoppedThread: number | null;
  threads: ThreadInfo[];
  selectedThread: number | null;
  frames: Frame[];
  selectedFrame: number | null;
};

type DebugEventPayload =
  | { kind: "started"; name: string; adapter: string; parent: number | null }
  | { kind: "initialized" }
  | { kind: "stopped"; threadId: number; reason: string; description: string | null; allThreadsStopped: boolean }
  | { kind: "continued"; threadId: number; allThreadsContinued: boolean }
  | { kind: "output"; category: string; output: string }
  | { kind: "thread"; threadId: number; started: boolean }
  | { kind: "programInput" }
  | { kind: "breakpointsChanged"; path: string }
  | { kind: "terminated" }
  | { kind: "exited"; code: number; signal: number | null };

type DebugIdeEvent = { type: "debug"; session: number; event: DebugEventPayload };

type ConsoleLine = { key: number; text: string; category: string; spans: readonly Span[] };

const sessions = signal<readonly Session[]>([]);
const active = signal<number | null>(null);
/** The header's tab groups, fed from the session list each time it moves. */
const tabs = createDebugTabs();
const failure = signal("");
const attachable = signal<readonly AttachableProcess[]>([]);
const selectedFrameVars = signal<readonly Variable[]>([]);
/** Children of an expanded variable, by its path; fetched lazily on expand. */
const loadedChildren = signal<ReadonlyMap<string, readonly DebugVariable[]>>(new Map());
/** The variable rows the user expanded, by path. */
const expandedPaths = signal<ReadonlySet<string>>(new Set());
/** The selected row of the Variables tree, owned here and set as the keyboard moves. */
const selectedVarRow = signal<string | null>(null);
const starting = signal(false);
const debugConfigs = signal<readonly RunConfig[]>([]);
const selectedConfigId = signal<string | null>(null);

/** The open document's own breakpoints, with the state the server last reported. */
const openBreakpoints = computed(() => {
  const doc = openDocument();
  if (!doc) return [];
  const states = breakpointStates()[doc.path] ?? [];
  return breakpointsOf(breakpoints(), doc.path).map((b) => ({
    ...b,
    state: states.find((st) => st.line === b.line) ?? null,
  }));
});

let nextKey = 1;
const MAX_CONSOLE_LINES = 2000;
/** `debug_start` calls in flight: events of their not-yet-known session adopt it. */
let pendingStarts = 0;

/** The window's watches, as the reference's `useDebug` `watches` list (`src/features/debugger/state.ts:159`): expressions in order, re-evaluated on every stop. */
const watches = signal<readonly string[]>([]);
/** The latest answer of each watch, by expression, for the selected frame's stop. */
const watchResults = signal<ReadonlyMap<string, { value: string; error: string | null }>>(new Map());
/** The expression input's text, the reference's Evaluate field. */
const expressionInput = signal("");
/** The last Evaluate answer, shown as a row above the watches, as the reference's `lastEval`. */
const lastEval = signal<{ expression: string; value: string; error: string | null } | null>(null);

/** The reference's own keys (state.ts:1741): per project, with the shared pre-project one. */
const SHARED_WATCH_KEY = "openidea.debugger.watches";
const watchKey = (root: string) => `${SHARED_WATCH_KEY}:${root}`;
/** The project whose watches are loaded; without one they aren't stored. */
let watchRoot: string | null = null;

function persistWatches() {
  const root = watchRoot ?? projectRoot();
  if (root == null) return;
  void Storage.setItem(watchKey(root), JSON.stringify(watches())).catch(() => {
    // Storage full or unavailable: the watches last for the session only.
  });
}

async function storedWatches(key: string): Promise<string[] | null> {
  try {
    const stored = await Storage.getItem(key);
    const raw = stored == null ? null : (JSON.parse(stored) as unknown);
    return Array.isArray(raw) ? raw.filter((w): w is string => typeof w === "string") : null;
  } catch {
    return null;
  }
}

/** The watches of the project at `root`, as the reference's `loadWatches` (state.ts:1768). */
async function loadWatches(root: string | null) {
  watchRoot = root;
  const own = root == null ? [] : await storedWatches(watchKey(root));
  watches.set(own ?? (await storedWatches(SHARED_WATCH_KEY)) ?? []);
  if (own == null) persistWatches();
}

/** Adds `expression` to the watches, as the reference's `addWatch` does (no duplicate). */
function addWatch(expression: string) {
  const e = expression.trim();
  if (!e) return;
  watches.update((all) => (all.includes(e) ? all : [...all, e]));
  persistWatches();
}

/** Removes the watch `expression`, as the reference's `removeWatch`. */
function removeWatch(expression: string) {
  watches.update((all) => all.filter((w) => w !== expression));
  watchResults.update((all) => {
    const map = new Map(all);
    map.delete(expression);
    return map;
  });
  persistWatches();
}

/** IDEA's Move Watch Up (-1) / Down (1), as the reference's `moveWatch` swaps with its neighbour. */
function moveWatch(expression: string, delta: -1 | 1) {
  const all = [...watches()];
  const from = all.indexOf(expression);
  const to = from + delta;
  if (from < 0 || to < 0 || to >= all.length) return;
  all.splice(to, 0, ...all.splice(from, 1));
  watches.set(all);
  persistWatches();
}

/**
 * Evaluates every watch in the selected frame, as the reference's pane does on
 * every stop and frame change. Rows are keyed by expression, so a move keeps
 * its answer; a failed one keeps its message.
 */
async function refreshWatches() {
  const s = activeSession();
  if (!s || s.status !== "paused" || s.selectedFrame == null) return;
  const list = watches();
  if (!list.length) return;
  const rows = new Map<string, { value: string; error: string | null }>();
  for (const w of list) {
    // oxlint-disable-next-line no-await-in-loop -- the reference evaluates each watch; one failure must not stop the rest
    const result = await evaluate(w, "watch")
      .then((v): { value: string; error: string | null } => ({ value: v.value, error: null }))
      .catch((e): { value: string; error: string | null } => ({
        value: "",
        error: e instanceof Error ? e.message : String(e),
      }));
    rows.set(w, result);
  }
  watchResults.set(rows);
}

/** Runs the expression input: Evaluate, the reference's field on Enter. */
async function runEvaluate() {
  const s = activeSession();
  const e = expressionInput().trim();
  if (!s || s.status !== "paused" || !e) return;
  try {
    const result = await evaluate(e, s.adapter === "gdb" ? "watch" : "repl");
    lastEval.set({ expression: e, value: result.value, error: null });
  } catch (err) {
    lastEval.set({ expression: e, value: "", error: err instanceof Error ? err.message : String(err) });
  }
}

const running = computed(() => sessions().some((s) => s.status !== "terminated"));
const activeSession = computed(() => sessions().find((s) => s.id === active()) ?? null);
const liveSessions = computed(() => sessions().filter((s) => s.status !== "terminated"));
const paused = computed(() => activeSession()?.status === "paused");
/** The reference's `debugCanRerun`: the active session's root has a launch to repeat. */
const canRerun = computed(() => {
  const s = activeSession();
  if (!s) return false;
  const root = rootOf(s.id);
  return !!root && launches().has(root.id);
});
const selectedConfig = computed(() => debugConfigs().find((c) => c.id === selectedConfigId()) ?? null);

function appendConsole(text: string, category = "system") {
  appendSessionConsole(active(), text, category);
}

/** The lines the console of one session holds, the reference's `console` map. */
const sessionConsoles = signal<ReadonlyMap<number, readonly ConsoleLine[]>>(new Map());
const pendingBySession = new Map<number, Span[]>();
/** One ANSI parser per session and category, as the reference's `ansiStreams` (state.ts:273). */
const ansiStreams = new Map<number, Map<string, AnsiStream>>();

function ansiStreamOf(sessionId: number, category: string): AnsiStream {
  let byCategory = ansiStreams.get(sessionId);
  if (!byCategory) ansiStreams.set(sessionId, (byCategory = new Map()));
  let stream = byCategory.get(category);
  if (!stream) byCategory.set(category, (stream = new AnsiStream()));
  return stream;
}

/** The category's text colour, the reference's `cat-*` rules (DebugToolWindow.module.css:386-402). */
const categoryClass = (category: string) =>
  category === "stderr"
    ? "text-danger"
    : category === "important"
      ? "text-accent"
      : category === "result"
        ? "text-fg"
        : "text-fg-secondary";

function appendSessionConsole(sessionId: number | null, text: string, category = "console") {
  if (sessionId == null || !text) return;
  const spans = appendSpans(pendingBySession.get(sessionId) ?? [], ansiStreamOf(sessionId, category).parse(text));
  const pieces: Span[][] = [[]];
  for (const span of spans) {
    const split = span.text.split("\n");
    for (let i = 0; i < split.length; i++) {
      if (i > 0) pieces.push([]);
      if (split[i]) pieces[pieces.length - 1]!.push({ ...span, text: split[i]! });
    }
  }
  // The final piece is the pending tail, kept for the chunk that completes its line.
  pendingBySession.set(sessionId, pieces.pop() ?? []);
  const done: ConsoleLine[] = pieces.map((line) => ({
    key: nextKey++,
    text: line.map((s) => s.text).join(""),
    category,
    spans: line,
  }));
  if (!done.length) return;
  sessionConsoles.update((all) => {
    const held = all.get(sessionId) ?? [];
    const next = [...held, ...done];
    const kept = next.length > MAX_CONSOLE_LINES ? next.slice(next.length - MAX_CONSOLE_LINES) : next;
    const map = new Map(all);
    map.set(sessionId, kept);
    return map;
  });
}

function setSession(id: number, patch: Partial<Session>) {
  sessions.update((all) => all.map((s) => (s.id === id ? { ...s, ...patch } : s)));
  tabs.setSessions(sessions());
  syncExecutionPoint();
}

function adopt(id: number, p: Partial<Session> = {}) {
  if (sessions().some((s) => s.id === id)) return;
  const s: Session = {
    id,
    name: "Debug",
    adapter: "",
    parent: null,
    status: "running",
    stoppedThread: null,
    threads: [],
    selectedThread: null,
    frames: [],
    selectedFrame: null,
    ...p,
  };
  sessions.update((all) => [...all, s]);
  tabs.setSessions(sessions());
  if (active() == null || liveSessions().every((x) => x.id !== active())) active.set(id);
  syncExecutionPoint();
}

async function loadConfigs(): Promise<readonly RunConfig[]> {
  try {
    return await call(invoke<RunConfig[]>("run_configs"));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    return [];
  }
}

/** Select items: debug configurations first, then attachable processes. */
const items = computed(() => [
  ...debugConfigs()
    .filter((c) => !!c.debugAdapter)
    .map((c) => ({ value: c.id, title: c.name })),
  ...attachable().map((p) => ({ value: `pid:${p.pid}`, title: `${p.name} (${p.pid})` })),
]);

/** The selected value when it is one of `items`, else nothing to hand the Select. */
const configValue = computed(() => {
  const value = selectedConfigId();
  return value && items().some((i) => i.value === value) ? value : null;
});

/** cwd against the project root, as the desktop's `launch.ts` does. */
function joinRoot(root: string, p: string | null): string {
  if (!p) return root;
  if (p.startsWith("/")) return p;
  const rel = p.replace(/^\.\//, "");
  return `${root.replace(/\/$/, "")}/${rel}`;
}

function baseLaunch(rc: RunConfig, adapter: string, cwd: string): LaunchConfig {
  return {
    name: rc.name,
    adapter,
    request: "launch",
    program: null,
    args: [],
    cwd,
    env: { ...rc.env },
    extraJson: null,
  };
}

function commandName(cmd: string) {
  return (cmd.split("/").pop() ?? cmd).replace(/\.(exe|cmd)$/, "");
}

/** The adapter's launch configuration, for the adapters the fixtures use (cargo, js-debug, generic). */
function launchConfigFor(rc: RunConfig, root: string): LaunchConfig | null {
  const adapter = rc.debugAdapter;
  if (!adapter) return null;
  const cwd = joinRoot(root, rc.cwd);
  if (adapter === "codelldb" || adapter === "lldb-dap" || adapter === "gdb") {
    const [cargoArgs, programArgs] = (() => {
      const i = rc.args.indexOf("--");
      return i < 0 ? [[...rc.args], []] : [rc.args.slice(0, i), rc.args.slice(i + 1)];
    })();
    const [sub, ...rest] = cargoArgs;
    const args =
      sub === "test" || sub === "nextest"
        ? ["test", "--no-run", ...rest.filter((a) => a !== "--no-run")]
        : ["build", ...rest];
    const bin = rest.indexOf("--bin");
    const example = rest.indexOf("--example");
    const filter =
      bin >= 0 && rest[bin + 1]
        ? { name: rest[bin + 1], kind: "bin" }
        : example >= 0 && rest[example + 1]
          ? { name: rest[example + 1], kind: "example" }
          : { kind: "bin" };
    return {
      ...baseLaunch(rc, adapter, cwd),
      args: programArgs,
      extraJson: JSON.stringify({
        cargo: { args, filter },
        ...(adapter === "codelldb" ? { sourceLanguages: ["rust"] } : {}),
      }),
    };
  }
  if (adapter === "js-debug") {
    const out = baseLaunch(rc, "js-debug", cwd);
    const extra: Record<string, unknown> = {
      type: "pwa-node",
      console: "integratedTerminal",
      skipFiles: [],
      autoAttachChildProcesses: true,
    };
    const name = commandName(rc.command);
    if (name === "node" && rc.args[0] && !rc.args[0].startsWith("-")) {
      out.program = joinRoot(cwd, rc.args[0]);
      out.args = rc.args.slice(1);
      if (rc.command !== name) extra.runtimeExecutable = rc.command;
    } else {
      extra.runtimeExecutable = rc.command;
      extra.runtimeArgs = [...rc.args];
    }
    out.extraJson = JSON.stringify(extra);
    return out;
  }
  // An adapter without a template: generic program + arguments.
  return { ...baseLaunch(rc, adapter, cwd), program: rc.command, args: [...rc.args] };
}

/** The attach request for a process the picker offers, as `attach.ts` builds it. */
function attachConfigFor(p: AttachableProcess, root: string): LaunchConfig {
  const base: LaunchConfig = {
    name: `${p.name} (${p.pid})`,
    adapter: p.adapter,
    request: "attach",
    program: null,
    args: [],
    cwd: root,
    env: {},
    extraJson: null,
  };
  switch (p.kind) {
    case "java":
      return { ...base, extraJson: JSON.stringify({ hostName: p.host ?? "localhost", port: p.port, timeout: 30000 }) };
    case "node":
      return {
        ...base,
        extraJson: JSON.stringify({
          type: "pwa-node",
          ...(p.port != null ? { address: p.host ?? "localhost", port: p.port } : { processId: String(p.pid) }),
          skipFiles: [],
          continueOnAttach: true,
        }),
      };
    case "python":
      return {
        ...base,
        extraJson: JSON.stringify(
          p.port != null ? { debugServer: p.port, justMyCode: false } : { processId: p.pid, justMyCode: false },
        ),
      };
    case "dotnet":
      return { ...base, extraJson: JSON.stringify({ processId: p.pid, justMyCode: false }) };
    case "go":
      return { ...base, extraJson: JSON.stringify({ mode: "local", processId: p.pid }) };
    default:
      return { ...base, extraJson: JSON.stringify({ pid: p.pid }) };
  }
}

/** The menu's Debug entry point: the panel's selection, as its Start button. */
export async function startSelected(): Promise<void> {
  failure.set("");
  const configs = await loadConfigs();
  debugConfigs.set(configs);
  const withAdapter = configs.filter((c) => !!c.debugAdapter);
  if (withAdapter.length && !withAdapter.some((c) => c.id === selectedConfigId()))
    selectedConfigId.set(withAdapter[0]!.id);
  await start();
}

/**
 * Picks a debug configuration, as Choose Debug Configuration does in the
 * reference. Only configurations that name a debug adapter are offered, which
 * is the set the panel's own Select lists.
 */
export async function chooseDebugConfig(): Promise<RunConfig | null> {
  failure.set("");
  const all = await loadConfigs();
  debugConfigs.set(all);
  const configs = all.filter((c) => !!c.debugAdapter);
  if (!configs.length) return null;
  const { pickOne } = await import("../ui/pickOne");
  const picked = await pickOne<RunConfig>({
    title: "Debug Configuration",
    items: configs.map((config) => ({
      key: config.id,
      label: config.name,
      detail: [config.kind, config.debugAdapter].filter(Boolean).join(" "),
      value: config,
    })),
  });
  if (!picked) return null;
  selectedConfigId.set(picked.id);
  return picked;
}

/** Starts a given configuration's debugger, the context action's entry. */
export async function startConfigDebug(rc: RunConfig): Promise<void> {
  if (starting()) return;
  const root = projectRoot();
  failure.set("");
  const launch = launchConfigFor(rc, root ?? ".");
  if (!launch) {
    failure.set("Choose a configuration with a debugger");
    return;
  }
  await launchAndAdopt(launch);
}

async function start() {
  if (starting()) return;
  const root = projectRoot();
  const value = selectedConfigId();
  if (!value) return;
  failure.set("");
  const pidMatch = /^pid:(\d+)$/.exec(value);
  let launch: LaunchConfig | null = null;
  if (pidMatch) {
    const p = attachable().find((x) => String(x.pid) === pidMatch[1]);
    if (p) {
      launch = attachConfigFor(p, root ?? ".");
    }
  } else {
    const rc = selectedConfig();
    launch = rc ? launchConfigFor(rc, root ?? ".") : null;
  }
  if (!launch) {
    failure.set("Choose a configuration with a debugger");
    return;
  }
  await launchAndAdopt(launch);
}

/** `debug_start` plus the session adoption its early events need, shared by both entry points. */
async function launchAndAdopt(launch: LaunchConfig): Promise<void> {
  if (starting()) return;
  starting.set(true);
  pendingStarts++;
  try {
    const id = await call(invoke<number>("debug_start", { config: launch }));
    adopt(id, { name: launch.name, adapter: launch.adapter });
    launches.set(new Map(launches()).set(id, launch));
    active.set(id);
    appendConsole(`Starting debugger for ${launch.name}…\n`);
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    failure.set(message);
    appendConsole(`${message}\n`, "stderr");
  } finally {
    pendingStarts = Math.max(0, pendingStarts - 1);
    starting.set(false);
  }
}

/** Each session's own launch, as the reference's `Session.launch` holds it for a rerun. */
const launches = signal<ReadonlyMap<number, LaunchConfig>>(new Map());

/** The root session of `id`, as the reference's `rootOf` walks the parents. */
function rootOf(id: number): Session | null {
  let cur = sessions().find((s) => s.id === id) ?? null;
  while (cur?.parent != null) {
    const parent = sessions().find((s) => s.id === cur!.parent);
    if (!parent) break;
    cur = parent;
  }
  return cur;
}

/**
 * The reference's `debug.rerun` (actions.ts:1084): repeats the root session's
 * launch, stopping it first if it is live, and adopts the new session.
 */
export async function rerun(): Promise<void> {
  const s = activeSession();
  if (!s) return;
  const root = rootOf(s.id);
  const launch = root ? launches().get(root.id) : null;
  if (!root || !launch) return;
  if (root.status !== "terminated" && root.status !== "stopping") {
    setSession(root.id, { status: "stopping" });
    try {
      await call(invoke("debug_stop", { session: root.id }));
    } catch {
      // The session may have ended on its own; the rerun still starts.
    }
  }
  starting.set(false);
  await launchAndAdopt(launch);
}

async function stop() {
  const s = activeSession();
  if (!s) return;
  setSession(s.id, { status: "stopping" });
  try {
    await call(invoke("debug_stop", { session: s.id }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    setSession(s.id, { status: "terminated" });
  }
}

async function refreshSessions() {
  try {
    const list = await call(invoke<SessionInfo[]>("debug_sessions"));
    for (const info of list) adopt(info.id, { name: info.name, adapter: info.adapter, parent: info.parent });
  } catch {
    // The backend may be unreachable; the panel keeps what it knows.
  }
}

async function loadThreads(id: number) {
  try {
    const threads = await call(invoke<ThreadInfo[]>("debug_threads", { session: id }));
    setSession(id, { threads });
  } catch {
    // The session may have ended meanwhile.
  }
}

async function loadFrames(id: number, threadId: number, stopReason?: string) {
  let frames: Frame[] = [];
  try {
    frames = await call(invoke<Frame[]>("debug_stack_trace", { session: id, threadId }));
  } catch {
    // Keep whatever frames were there.
  }
  setSession(id, { frames });
  const top = frames.find((f) => f.path && f.presentationHint !== "label") ?? frames[0] ?? null;
  // A breakpoint stop spends a temporary breakpoint on the frame it hit; a
  // step or pause landing there does not, as the reference's consumeTemporary.
  if (top && (!stopReason || stopReason === "breakpoint" || stopReason === "function breakpoint"))
    void consumeTemporaryAtStop(top);
  if (top) selectFrame(id, top.id);
}

async function selectFrame(id: number, frameId: number) {
  setSession(id, { selectedFrame: frameId });
  const s = sessions().find((x) => x.id === id);
  const frame = s?.frames.find((f) => f.id === frameId);
  if (!s || !frame) return;
  selectedFrameVars.set([]);
  loadedChildren.set(new Map());
  expandedPaths.set(new Set());
  try {
    const scopes = await call(invoke<Scope[]>("debug_scopes", { session: id, frameId }));
    const scope = scopes.find((sc) => !sc.expensive);
    const vars = scope
      ? await call(invoke<Variable[]>("debug_variables", { session: id, reference: scope.variablesReference }))
      : [];
    if (sessions().find((x) => x.id === id)?.selectedFrame === frameId) selectedFrameVars.set(vars);
    // A frame change re-reads the watches in it, as the reference's generation does.
    void refreshWatches();
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/**
 * The execution point, as the reference's `useExecutionPoint` store holds it
 * (`src/features/debugger/state.ts`): the selected frame of the window's
 * live session, when its source is an open file. The editor's marks read it,
 * so the signal lives in `src/editor/executionPoint.ts` alone, keeping the
 * import graph free of the cycle this panel closing with the editor would.
 */

/** Reads the active session's selected frame into the execution point. */
function syncExecutionPoint() {
  const s = activeSession();
  if (!s || s.status !== "paused" || s.selectedFrame == null) {
    executionPoint.set(null);
    return;
  }
  const frame = s.frames.find((f) => f.id === s.selectedFrame);
  executionPoint.set(frame?.path ? { path: frame.path, line: frame.line } : null);
}

/** The session the Debug window is showing, for the Debug menu's actions. */
export function currentSession() {
  return activeSession();
}

/** Resume / step the paused session, as the Debug window's own buttons do. */
export async function step(kind: "resume" | "over" | "into" | "out") {
  await resumeAction(kind);
}

/** Toggle a breakpoint on the caret's line, as the gutter click does. */
export async function toggleBreakpointAtCaret() {
  await toggleBreakpoint();
}

/** Pause the running session, if it has a thread to pause. */
export async function pause() {
  const s = activeSession();
  if (!s || s.status !== "running") return;
  const thread = s.selectedThread ?? s.threads[0]?.id;
  if (thread == null) return;
  await call(invoke("debug_pause", { session: s.id, threadId: thread }));
}

/**
 * Show Execution Point (Alt+F10): back to the suspended thread's top frame,
 * revealed in the editor. The reference selects the frame and scrolls its
 * source; this port's frame selection never opened a file, so the reveal is
 * the part this adds.
 */
export async function showExecutionPoint(): Promise<boolean> {
  const s = activeSession();
  if (!s || s.status !== "paused") return false;
  const top = s.frames.find((f) => f.path && f.presentationHint !== "label") ?? s.frames[0];
  if (!top || !top.path) return false;
  await selectFrame(s.id, top.id);
  await openFile(top.path);
  revealLine(top.line);
  return true;
}

/**
 * Evaluates `expression` in the selected frame, as the Debug window's Evaluate
 * field does. `context` is the DAP evaluation context: "watch" allows a call
 * the selected frame cannot make under "repl" / "hover".
 */
export async function evaluate(expression: string, context?: string) {
  const s = activeSession();
  if (!s) throw new Error("No debug session");
  const args = { session: s.id, frameId: s.selectedFrame, expression };
  if (!context) return call(invoke<Variable>("debug_evaluate", args));
  return call(invoke<Variable>("debug_evaluate_in", { ...args, context }));
}

/** Resumes (or another step kind) on the session's stopped thread. */
async function resumeAction(kind: "resume" | "over" | "into" | "out") {
  const s = activeSession();
  if (!s || s.status !== "paused") return;
  const thread = s.selectedThread ?? s.stoppedThread;
  if (thread == null) return;
  setSession(s.id, { status: "running", frames: [], selectedFrame: null, stoppedThread: null });
  selectedFrameVars.set([]);
  try {
    if (kind === "resume") await call(invoke("debug_resume", { session: s.id, threadId: thread }));
    else await call(invoke("debug_step", { session: s.id, threadId: thread, kind }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    setSession(s.id, { status: "paused" });
  }
}

/** Toggle a plain breakpoint on the caret's line of the open document. */
async function toggleBreakpoint() {
  await setBreakpointAtCaret((map, path, line) => toggleAt(map, path, line));
}

/** Toggle a temporary breakpoint on the caret's line, as Toggle Temporary Breakpoint does. */
export async function toggleTemporaryBreakpointAtCaret() {
  await setBreakpointAtCaret((map, path, line) => toggleTemporaryAt(map, path, line));
}

/** The shared body of both toggles: the open document's caret line, then the store. */
async function setBreakpointAtCaret(toggle: (map: BreakpointMap, path: string, line: number) => BreakpointMap) {
  const doc = openDocument();
  if (!doc) {
    failure.set("No file is open, so there is no line to break on");
    return;
  }
  const line = (await caretPosition()).line;
  await writeAndReport(toggle(breakpoints(), doc.path, line), doc.path);
}

/** Reports a store sync failure in the panel, as the other breakpoint paths do. */
async function writeAndReport(next: BreakpointMap, path: string) {
  try {
    await writeBreakpoints(next, path);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** A suspend hit the top frame: a temporary breakpoint there is spent, as IDEA's is. */
async function consumeTemporaryAtStop(top: Frame | null) {
  if (!top?.path) return;
  const { map, consumed } = consumeTemporary(breakpoints(), top.path, top.line);
  if (!consumed) return;
  await writeAndReport(map, top.path);
}

/** The reference's row marks: "if" a condition, "log" a logpoint, as its `isConditional` row shows. */
function breakpointMark(b: { condition?: string; hitCondition?: string; logMessage?: string }): string | null {
  if (b.logMessage?.trim()) return "log";
  if (b.condition?.trim() || b.hitCondition?.trim()) return "if";
  return null;
}

/** The reference's breakpoint text: its condition or log text, else the hit count. */
function breakpointText(b: { condition?: string; hitCondition?: string; logMessage?: string }): string {
  return b.condition?.trim() || b.logMessage?.trim() || b.hitCondition?.trim() || "";
}

/** The field labels, the reference's BreakpointFields rows in order. */
const FIELD_TITLES: { key: BreakpointField; label: string; placeholder: string }[] = [
  { key: "condition", label: "Condition", placeholder: "e.g. order.total > 100" },
  { key: "hitCondition", label: "Hit count", placeholder: "e.g. 5 or >= 3" },
  { key: "logMessage", label: "Evaluate and log", placeholder: "Expression" },
];

type BreakpointField = "condition" | "hitCondition" | "logMessage";

/** The field ask's seam, so harnesses can script what a headless run cannot type. */
let askField: (line: number, key: BreakpointField) => Promise<string | null> = askFieldDialog;

export function setAskBreakpointFieldForTests(fn: typeof askField): void {
  askField = fn;
}

/** The watch list operations and the watch rows they build, for the tests that drive them without a backend. */
export const watchesForTests = { addWatch, removeWatch, moveWatch, watches, watchResults, lastEval, expressionInput };

/** One field of the breakpoint on `line`, null on cancel, as the ask dialog answers. */
async function askFieldDialog(line: number, key: BreakpointField): Promise<string | null> {
  const doc = openDocument();
  if (!doc) return null;
  const current = breakpointsOf(breakpoints(), doc.path).find((b) => b.line === line);
  const field = FIELD_TITLES.find((f) => f.key === key)!;
  const result = await promptText({
    title: `${field.label} for ${fileName(doc.path)}:${line + 1}`,
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: { defaultValue: current?.[key] ?? "", placeholder: field.placeholder, selectTextOnFocus: true },
  });
  if (result.action !== "ok") return null;
  return result.value?.trim() ?? "";
}

/**
 * Asks for one field of the breakpoint on `line` of the open file, as the
 * reference's BreakpointFields row does; an empty answer clears it, so the
 * wire sends null again.
 */
async function editBreakpointField(line: number, key: BreakpointField) {
  const doc = openDocument();
  if (!doc) return;
  const text = await askField(line, key);
  if (text === null) return;
  await writeAndReport(setBreakpointFields(breakpoints(), doc.path, line, { [key]: text || undefined }), doc.path);
}

/**
 * The row's own menu, the reference's three fields one ask away each. A
 * plain click keeps the quickest edit, the condition, as the reference's
 * gutter popover opens on the condition first.
 */
async function breakpointMenu(line: number, position: { x: number; y: number }) {
  const doc = openDocument();
  if (!doc) return;
  const bp = breakpointsOf(breakpoints(), doc.path).find((b) => b.line === line);
  const items: ContextMenuItem<"condition" | "hitCondition" | "logMessage">[] = FIELD_TITLES.map((f) => ({
    label: bp?.[f.key]?.trim() ? `${f.label} (${bp[f.key]})` : f.label,
    value: f.key,
  }));
  const picked = await showContextMenu({ x: position.x, y: position.y, items });
  if (picked) await editBreakpointField(line, picked);
}

const fileName = (path: string) => path.split("/").pop() ?? path;

function sessionLabel(s: Pick<Session, "name" | "status">) {
  if (s.status === "paused") return `${s.name} (paused)`;
  if (s.status === "terminated") return `${s.name} (finished)`;
  return s.name;
}

/** The console header's session note, empty without a live one. */
const sessionText = computed(() => {
  const s = activeSession();
  return s && s.status !== "terminated" ? sessionLabel(s) : "";
});

/**
 * Closes a tab, the reference's `closeSessionTab`: every live session of its
 * group is stopped, the group is forgotten, and the selection passes to the
 * neighbour the reference's `removeSession` picks. The reference asks before
 * stopping a live one; this shell has no confirm dialog, so it stops
 * unconditionally and the reference's question is not faked here.
 */
async function closeDebugTab(owner: number) {
  const group = tabs.closingGroup(owner);
  if (!group.length) return;
  const live = group.filter((s) => s.status !== "terminated");
  for (const s of live) {
    try {
      await call(invoke("debug_stop", { session: s.id }));
    } catch {
      // The session may have ended on its own; the tab still drops.
    }
  }
  const gone = new Set(group.map((s) => s.id));
  const remaining = sessions().filter((s) => !gone.has(s.id));
  sessions.set(remaining);
  tabs.setSessions(remaining);
  sessionConsoles.update((all) => {
    const map = new Map(all);
    for (const id of gone) map.delete(id);
    return map;
  });
  active.set(tabs.neighbourAfterClose(owner, remaining));
  syncExecutionPoint();
}

/** Tool window header: one tab per root debug session, as the reference's `DebugTabs`. */
function DebugTabs() {
  // The gate, the items and the shown owner are read inside JSX: a component
  // body runs once, so an early return while no session exists would keep the
  // strip out for good.
  const shown = () => tabs.ownerOf(active() ?? -1);
  return (
    <If when={tabs.state().length > 0} else={null}>
      <TabStrip
        testID="debug-tabs"
        accessibilityLabel="Debug sessions"
        items={tabs.state().map((g) => ({
          id: String(g.owner),
          label: g.session.name,
          pinned: g.pinned,
          tooltip: sessionLabel(g.session),
        }))}
        activeId={shown() == null ? null : String(shown())}
        onSelect={(id) => {
          active.set(Number(id));
          syncExecutionPoint();
        }}
        onClose={(id) => void closeDebugTab(Number(id))}
        onTogglePin={(id) => tabs.pinTab(Number(id), !tabs.state().find((g) => g.owner === Number(id))?.pinned)}
      />
    </If>
  );
}

function Toolbar() {
  return (
    <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
      <Select
        items={items()}
        value={configValue()}
        placeholder="Debug configuration"
        disabled={running()}
        onChange={(e) => selectedConfigId.set(e.value)}
        class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1"
      />
      <If
        when={!running()}
        else={
          <View class="flex-row items-center gap-1">
            <Button accessibilityLabel="Stop" onPress={() => void stop()} class="px-2 py-1 rounded-md bg-bg-control">
              <Text class="text-[11px] text-danger">Stop</Text>
            </Button>
            <Button
              accessibilityLabel="Rerun"
              disabled={!canRerun()}
              onPress={() => void rerun()}
              class="px-2 py-1 rounded-md bg-bg-control"
            >
              <Text class="text-[11px] text-fg">Rerun</Text>
            </Button>
          </View>
        }
      >
        <Button
          accessibilityLabel="Start"
          disabled={!configValue || starting()}
          onPress={() => void start()}
          class="px-2 py-1 rounded-md bg-accent"
        >
          <Text class="text-[11px] text-fg-on-accent">{starting() ? "Starting…" : "Debug"}</Text>
        </Button>
        <If when={canRerun()}>
          <Button accessibilityLabel="Rerun" onPress={() => void rerun()} class="px-2 py-1 rounded-md bg-bg-control">
            <Text class="text-[11px] text-fg">Rerun</Text>
          </Button>
        </If>
      </If>
      <If when={paused()}>
        <View class="flex-row items-center gap-1">
          <Button
            accessibilityLabel="Step over"
            onPress={() => void resumeAction("over")}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">Over</Text>
          </Button>
          <Button
            accessibilityLabel="Step into"
            onPress={() => void resumeAction("into")}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">Into</Text>
          </Button>
          <Button
            accessibilityLabel="Step out"
            onPress={() => void resumeAction("out")}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">Out</Text>
          </Button>
          <Button
            accessibilityLabel="Resume"
            onPress={() => void resumeAction("resume")}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">Resume</Text>
          </Button>
        </View>
      </If>
      <Button
        accessibilityLabel="Toggle breakpoint"
        disabled={!openDocument()}
        onPress={() => void toggleBreakpoint()}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[11px] text-fg">Break</Text>
      </Button>
    </View>
  );
}

async function loadAttachable() {
  try {
    const list = await call(invoke<AttachableProcess[]>("debug_attachable_processes"));
    attachable.set(list);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

function ThreadsAndFrames() {
  return (
    <View class="flex-1">
      <View class="px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] font-medium text-fg">Threads</Text>
      </View>
      <List
        each={activeSession()?.threads ?? []}
        keyExtractor={(t) => `t:${t.id}`}
        estimatedItemSize={metrics.row}
        style={{ height: 5 * metrics.row }}
        class="rounded-sm"
        accessibilityLabel="Threads"
        empty={<Text class="px-2 text-[11px] text-fg-secondary">No threads reported</Text>}
      >
        {(t) => (
          <View
            class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
            style={{ height: metrics.row }}
          >
            <Text class="text-[11px] text-fg-secondary" style={{ width: 40 }}>
              {String(t().id)}
            </Text>
            <Text class="flex-1 text-[12px] text-fg truncate">{t().name}</Text>
            <If when={activeSession()?.selectedThread === t().id}>
              <Text class="text-[11px] text-accent">selected</Text>
            </If>
          </View>
        )}
      </List>
      <View class="px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] font-medium text-fg">Frames</Text>
      </View>
      <List
        each={activeSession()?.frames ?? []}
        keyExtractor={(f) => `f:${f.id}`}
        estimatedItemSize={metrics.row}
        class="flex-1"
        accessibilityLabel="Frames"
        empty={
          <Text class="px-2 text-[11px] text-fg-secondary">
            {paused() ? "No frames" : "Run or pause the session to see frames"}
          </Text>
        }
      >
        {(f) => {
          const frame = f();
          return (
            <View
              class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
              style={{ height: metrics.row }}
              onPress={() => {
                const s = activeSession();
                if (s) void selectFrame(s.id, frame.id);
              }}
            >
              <Text class="flex-1 text-[12px] text-fg truncate">{frame.name}</Text>
              <If when={!!frame.path}>
                <Text class="text-[11px] text-fg-secondary truncate" style={{ maxWidth: 200 }}>
                  {`${fileName(frame.path!)}:${frame.line + 1}`}
                </Text>
              </If>
            </View>
          );
        }}
      </List>
    </View>
  );
}

/** Fetches an expandable variable's children once, as the reference's pane does on expand. */
async function loadChildren(rowId: string) {
  const path = pathOf(rowId);
  if (!path || loadedChildren().has(path)) return;
  const ref = variableReferenceOf(path);
  if (ref === null) return;
  loadedChildren.update((map) => new Map(map).set(path, []));
  try {
    const s = activeSession();
    if (!s) return;
    const vars = await call(invoke<Variable[]>("debug_variables", { session: s.id, reference: ref }));
    loadedChildren.update((map) => new Map(map).set(path, vars));
  } catch {
    // An unreadable variable keeps its expandable mark without rows, as before.
  }
}

/** The variable a row's path names, or undefined when it is gone. */
function variableAtPath(path: string): DebugVariable | undefined {
  let vars = selectedFrameVars();
  let v: DebugVariable | undefined;
  let walked = "";
  for (const step of path.split("/")) {
    walked = walked ? `${walked}/${step}` : step;
    v = vars[Number(step)];
    if (!v) return undefined;
    vars = loadedChildren().get(walked) ?? [];
  }
  return v;
}

/** The `variablesReference` of the variable a row's path names, or null when unknown. */
function variableReferenceOf(path: string): number | null {
  return variableAtPath(path)?.variablesReference ?? null;
}

/**
 * One watch row's menu: the reference's Copy Value and Copy Name
 * (`VariablesView.tsx:622-624`, its row menu carries no Copy Expression), then
 * this port's remove and move rows.
 */
async function watchMenu(expression: string, position: { x: number; y: number }) {
  const all = watches();
  const index = all.indexOf(expression);
  const answer = watchResults().get(expression);
  const picked = await showContextMenu({
    x: position.x,
    y: position.y,
    items: [
      { label: "Copy Value", value: "copyValue", disabled: answer === undefined },
      { label: "Copy Name", value: "copyName" },
      { kind: "separator" },
      { label: "Remove Watch", value: "remove" },
      { label: "Remove All Watches", value: "removeAll" },
      { label: "Move Watch Up", value: "up", disabled: index <= 0 },
      { label: "Move Watch Down", value: "down", disabled: index < 0 || index >= all.length - 1 },
    ],
  });
  if (!picked) return;
  if (picked === "copyValue") void copyWatchText(answer?.value ?? "");
  else if (picked === "copyName") void copyWatchText(expression);
  else if (picked === "remove") removeWatch(expression);
  else if (picked === "removeAll")
    watches.update(() => {
      watchResults.set(new Map());
      return [];
    });
  else if (picked === "up") moveWatch(expression, -1);
  else if (picked === "down") moveWatch(expression, 1);
}

/** Puts a watch row's value or name on the clipboard, the reference's `copyValue` / `writeClipboardText`. */
async function copyWatchText(text: string) {
  try {
    await Clipboard.writeText(text);
  } catch {
    notify({ kind: "warn", text: "Cannot copy: no clipboard" });
  }
}

/**
 * The Watches pane, the reference's own rows inside its Variables pane: the
 * Evaluate field, the last answer, then a row per watch with its value for
 * the selected frame. The field is disabled while the session runs, as the
 * reference's is without a frame.
 */
function Watches() {
  const canEvaluate = () => {
    const s = activeSession();
    return !!s && s.status === "paused";
  };
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-1 px-2 py-1">
        <Input
          class="flex-1 min-w-0 bg-bg-field border border-border rounded-md px-2 py-1"
          value={expressionInput()}
          onChange={(e) => expressionInput.set(e.value)}
          placeholder="Evaluate expression"
          submitBehavior="submit"
          returnKeyType="search"
          onSubmit={() => void runEvaluate()}
          disabled={!canEvaluate()}
          accessibilityLabel="Evaluate expression"
        />
        <Button
          accessibilityLabel="Add to Watches"
          disabled={!expressionInput().trim()}
          onPress={() => {
            addWatch(expressionInput());
            expressionInput.set("");
            void refreshWatches();
          }}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg">+</Text>
        </Button>
      </View>
      <If when={!!lastEval()}>
        <View class="flex-row items-baseline gap-2 px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[12px] text-fg truncate" style={{ maxWidth: 140 }}>
            {lastEval()!.expression}
          </Text>
          <Text
            class={`flex-1 text-[12px] truncate ${lastEval()!.error ? "text-destructive" : "text-fg-secondary"}`}
            style={{ fontFamily: "var(--font-mono)" }}
          >
            {lastEval()!.error ?? lastEval()!.value}
          </Text>
        </View>
      </If>
      <List
        each={watches()}
        keyExtractor={(w) => `w:${w}`}
        estimatedItemSize={metrics.row}
        class="flex-1"
        accessibilityLabel="Watches"
        empty={
          <Text class="px-2 text-[11px] text-fg-secondary">
            {canEvaluate() || watches().length ? "No watches" : "Variables are available while suspended."}
          </Text>
        }
      >
        {(w) => {
          const answer = () => watchResults().get(w());
          return (
            <View
              class="flex-row items-baseline gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
              style={{ height: metrics.row }}
              testID={`watch-${w()}`}
              accessibilityLabel={`Watch ${w()}`}
              onContextMenu={(e) => void watchMenu(w(), e.pagePosition)}
            >
              <Text class="text-[12px] text-fg truncate" style={{ maxWidth: 140 }}>
                {w()}
              </Text>
              <Text
                class={`flex-1 text-[12px] truncate ${answer()?.error ? "text-destructive" : "text-fg-secondary"}`}
                style={{ fontFamily: "var(--font-mono)" }}
              >
                {answer() ? (answer()?.error ?? answer()?.value) : ""}
              </Text>
            </View>
          );
        }}
      </List>
    </View>
  );
}

function Variables() {
  const items = computed(() => variableItems(selectedFrameVars(), (p) => loadedChildren().get(p)));
  return (
    <View class="flex-1">
      <View class="px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] font-medium text-fg">Variables</Text>
      </View>
      <Tree
        items={items()}
        expanded={[...expandedPaths()]}
        selected={selectedVarRow()}
        onSelectedChange={(e) => selectedVarRow.set(e.selected)}
        onExpand={(e) => {
          const path = pathOf(e.id);
          expandedPaths.update((all) => new Set(all).add(path));
          void loadChildren(e.id);
        }}
        onCollapse={(e) =>
          expandedPaths.update((all) => {
            const next = new Set(all);
            next.delete(pathOf(e.id));
            return next;
          })
        }
        class="flex-1"
        accessibilityLabel="Variables"
        itemClass="rounded-md hover:bg-bg-hover selected:bg-bg-selected"
        renderItem={(row) => {
          const v = variableAtPath(pathOf(row.id));
          const pad = { paddingLeft: 4 + 12 * row.depth };
          return (
            <View
              class="flex-row items-baseline gap-2 rounded-sm hover:bg-bg-tree-hover"
              style={{ minHeight: metrics.row, ...pad }}
            >
              <Text class="text-[12px] text-fg" style={{ width: 120 }}>
                {v?.name ?? row.label}
              </Text>
              <Text class="flex-1 text-[12px] text-fg-secondary truncate" style={{ fontFamily: "var(--font-mono)" }}>
                {v?.value ?? ""}
              </Text>
            </View>
          );
        }}
        empty={
          <Text class="px-2 text-[11px] text-fg-secondary">
            {paused() ? "No variables in the selected frame" : "Pause the session to see variables"}
          </Text>
        }
      />
    </View>
  );
}

function BreakpointList() {
  return (
    <View style={{ maxHeight: 132 }}>
      <View class="px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] font-medium text-fg">Breakpoints</Text>
      </View>
      <List
        each={openBreakpoints()}
        keyExtractor={(b) => `b:${b.line}`}
        estimatedItemSize={metrics.row}
        style={{ height: 4 * metrics.row }}
        class="rounded-sm"
        accessibilityLabel="Breakpoints"
        empty={<Text class="px-2 text-[11px] text-fg-secondary">No breakpoints in the open file</Text>}
      >
        {(b) => {
          const mark = () => breakpointMark(b());
          const text = () => breakpointText(b());
          return (
            <View
              class="flex-row items-center gap-2 px-2"
              style={{ height: metrics.row }}
              accessibilityLabel={`Edit breakpoint at ${":"}${b().line + 1}`}
              onPress={() => void editBreakpointField(b().line, "condition")}
              onContextMenu={(e) => void breakpointMenu(b().line, e.pagePosition)}
            >
              <Text class="text-[11px] text-fg-secondary" style={{ width: 44 }}>
                {`:${b().line + 1}`}
              </Text>
              <If when={mark()}>
                <Text class="text-[11px] text-accent">{mark()}</Text>
              </If>
              <If when={!!text()}>
                <Text class="flex-1 text-[11px] text-fg-secondary truncate">{text()}</Text>
              </If>
              <If when={b().temporary}>
                <Text class="text-[11px] text-fg-secondary">temporary</Text>
              </If>
              <If when={!!b().state} else={<Text class="text-[11px] text-fg-secondary">not verified yet</Text>}>
                <Text class={`text-[11px] ${b().state!.verified ? "text-fg-secondary" : "text-destructive"}`}>
                  {b().state!.message ?? (b().state!.verified ? "verified" : "unverified")}
                </Text>
              </If>
            </View>
          );
        }}
      </List>
    </View>
  );
}

function Console() {
  const lines = () => {
    const id = active();
    return id == null ? [] : (sessionConsoles().get(id) ?? []);
  };
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] font-medium text-fg">Console</Text>
        <Text class="text-[11px] text-fg-secondary">{sessionText()}</Text>
      </View>
      <List
        each={lines()}
        keyExtractor={(l) => String(l.key)}
        estimatedItemSize={metrics.row}
        initialScrollAtEnd
        class="flex-1 bg-bg-editor"
        contentClass="p-1"
        accessibilityLabel="Debug console"
        empty={<Text class="p-2 text-[11px] text-fg-secondary">Start a session to see its output</Text>}
      >
        {(l) => (
          <View class="px-1" style={{ minHeight: metrics.row }}>
            {l().spans.length ? (
              <Text class={`text-[12px] ${categoryClass(l().category)}`} style={{ fontFamily: "var(--font-mono)" }}>
                <Each of={l().spans} key="index">
                  {(span) => (
                    <Text class="text-[12px]" style={{ fontFamily: "var(--font-mono)", ...spanStyle(span()) }}>
                      {span().text}
                    </Text>
                  )}
                </Each>
              </Text>
            ) : (
              <Text class={`text-[12px] ${categoryClass(l().category)}`} style={{ fontFamily: "var(--font-mono)" }}>
                {l().text || " "}
              </Text>
            )}
          </View>
        )}
      </List>
    </View>
  );
}

function EmptyDebug() {
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">No debug sessions</Text>
    </View>
  );
}

function DebugPanel() {
  effect(() => {
    void (async () => {
      failure.set("");
      const configs = await loadConfigs();
      debugConfigs.set(configs);
      const withAdapter = configs.filter((c) => !!c.debugAdapter);
      if (withAdapter.length && !withAdapter.some((c) => c.id === selectedConfigId()))
        selectedConfigId.set(withAdapter[0]!.id);
      await loadAttachable();
      await refreshSessions();
    })();
    const off = onEvent("debug", (raw) => {
      const e = raw as DebugIdeEvent;
      if (!e || typeof e.session !== "number") return;
      const known = sessions().some((s) => s.id === e.session);
      if (!known && pendingStarts > 0 && e.event.kind === "started")
        adopt(e.session, { name: e.event.name, adapter: e.event.adapter, parent: e.event.parent });
      const payload = e.event;
      switch (payload.kind) {
        case "started":
          setSession(e.session, { name: payload.name, adapter: payload.adapter, parent: payload.parent });
          // The backend reports the debuggee's real name in `started`; the tab
          // keeps it, but a session the user just started stays the selected one
          // until that name is known, as the reference keeps its launch selected.
          if (active() === null) {
            active.set(e.session);
            syncExecutionPoint();
          }
          break;
        case "initialized":
          setSession(e.session, { status: "running" });
          break;
        case "stopped":
          setSession(e.session, {
            status: "paused",
            stoppedThread: payload.threadId,
            selectedThread: payload.threadId,
            frames: [],
            selectedFrame: null,
          });
          active.set(e.session);
          syncExecutionPoint();
          void loadThreads(e.session);
          void loadFrames(e.session, payload.threadId, payload.reason);
          break;
        case "continued":
          setSession(e.session, { status: "running", frames: [], selectedFrame: null, stoppedThread: null });
          break;
        case "output":
          appendSessionConsole(e.session, payload.output, payload.category);
          break;
        case "thread":
          if (sessions().find((s) => s.id === e.session)?.status === "paused") void loadThreads(e.session);
          break;
        case "exited":
          appendSessionConsole(e.session, `\nProcess finished with exit code ${payload.code}\n`);
          break;
        case "terminated":
          setSession(e.session, { status: "terminated", frames: [], selectedFrame: null, stoppedThread: null });
          break;
      }
    });
    return off;
  });
  effect(() => {
    const root = projectRoot();
    void loadWatches(root);
  });
  return (
    <View class="flex-1">
      <Toolbar />
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <View class="flex-row flex-1">
        <If when={!!sessions().length} else={<EmptyDebug />}>
          <View class="flex-row flex-1">
            <View class="flex-1 min-w-0 flex-col">
              <ThreadsAndFrames />
            </View>
            <View style={{ width: 1 }} class="bg-border" />
            <View class="flex-1 min-w-0 flex-col">
              <Watches />
              <Variables />
            </View>
          </View>
        </If>
      </View>
      <BreakpointList />
      <Console />
    </View>
  );
}

export const panel: Panel = {
  id: "debug",
  render: () => <DebugPanel />,
  header: () => <DebugTabs />,
};
