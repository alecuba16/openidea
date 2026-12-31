/**
 * The Build tool window: Build Project, its streamed console and the outcome,
 * with the header tabs the reference's Build window draws: Build Output and,
 * once a Gradle sync ran, Sync showing that run's builds, steps and failures.
 * The Gradle tool window's Reload runs its own syncs; the wire streams a sync
 * only to the caller, so a sync the Build window shows is one this module
 * starts, as the reference's Build header offers its Sync tab after any
 * sync its Gradle reload ran filled the store. Panels never import each
 * other, so the sync run lives here, fed by `build_sync` the same way.
 *
 * Ported from `src/features/build`, reduced to the core loop. `build_run`
 * streams `BuildEvent`s (started / step / output / message / progress) through
 * its `onEvent` channel argument, so it runs over the shared socket
 * (`invokeStream`) and answers with the `BuildResult` once the build ends;
 * `cancel_request(request)` stops it mid-run.
 *
 * Not ported, deliberately rather than faked: the CMake and .NET variants,
 * and the Sync body's split preview of a step's file (this shell has no editor
 * preview primitive the reference's `SourcePreview` is). The reference's
 * title-bar hammer lives in this shell's `BuildWidget` (`runWidget.tsx`),
 * outside this panel. Build Module is ported (`src/actions/tasks.ts`'s
 * `build.buildModule` runs this console over the open document's file, as the
 * reference's Build › Build Module builds the module of the active file). The
 * message tree is ported: `build_run` streams full `BuildMessage`s (path and
 * range included) and the finished `BuildResult` carries them, so the panel
 * draws the reference's root > file > message tree beside the console, and the
 * reference's Build › Show Warnings filters it (warnings and files with only
 * warnings left out), kept across restarts under the reference's own storage
 * key. A message row's double press opens its source at the message's line
 * and column, as the reference's `navigateToMessage` does (store.ts:702-708),
 * and the rerun button repeats the last build as its `rerunBuild` does
 * (store.ts:735). The build's finish reaches the notifications the reference's
 * `store.ts` sends: the `finishSummary` text as a balloon with a Show Build
 * action.
 */
import { cleanup, computed, effect, signal, List, Storage, Text, View } from "nsh";
import { Button, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { showToolWindowById } from "../workbench/Workbench";
import { openFile, revealPlace } from "../editor/EditorArea";
import { metrics } from "../ui/metrics";
import { TabStrip, type HeaderTab } from "./panelTabs";
import { ROOT_ID, buildItems, fileGroups, messageId, type BuildMessage } from "./buildTree";
import type { Panel } from "./types";

type BuildEvent =
  | { kind: "started"; system: string; title: string }
  | { kind: "step"; command: string; cwd: unknown }
  | { kind: "output"; text: string; stderr: boolean }
  | { kind: "message"; message: BuildMessage }
  | { kind: "progress"; message: string; fraction: number | null };

type BuildResult = {
  success: boolean;
  errors: number;
  warnings: number;
  durationMs: number | null;
  messages: BuildMessage[];
};

type Line = { key: number; kind: "out" | "err" | "system"; text: string };

/** One Gradle build of a sync, as `build_sync`'s progress events report it. */
type SyncBuild = {
  /** As the published model names the build; `name` is its root project. */
  dir: string;
  name: string;
  status: "running" | "success" | "failed" | "cancelled";
  durationMs: number | null;
  steps: { title: string; done: boolean }[];
  failures: SyncFailure[];
  lines: string[];
};

type SyncFailure = { cause: string; detail: string; hint: string | null };

/** One Gradle sync, the Sync tab's content, as the reference's `SyncRun`. */
export type SyncRun = {
  id: number;
  title: string;
  status: "running" | "success" | "failed" | "cancelled";
  durationMs: number | null;
  builds: SyncBuild[];
  /** Every line of the sync, all builds together. */
  lines: string[];
  /** Why the sync could not run at all (no build linked any more). */
  error: string | null;
};

const running = signal(false);

/** Whether a build is running, as the reference's BUILD_RUNNING context key. */
export function buildRunning(): boolean {
  return running();
}

const failure = signal("");
const summary = signal<{ text: string; success: boolean } | null>(null);
const lines = signal<readonly Line[]>([]);
/** The tree's root title and the messages it shows, as the build reports them. */
const buildTitle = signal("");
const messages = signal<readonly BuildMessage[]>([]);

/** The last Gradle sync, as the Sync tab shows it; null until one ran. */
const syncRun = signal<SyncRun | null>(null);
/** The tab the window shows: Sync once a sync ran, Build Output until then. */
const buildTab = signal<"build" | "sync">("build");

/** The reference's key for the tree's Show Warnings filter (`BuildView.tsx`'s `FILTERS_KEY`). */
const FILTERS_KEY = "openidea.build.treeFilters";
/** IDEA's Build › Show Warnings: on by default, kept across builds and restarts. */
const showWarnings = signal(true);
let warningsLoaded = false;

effect(() => {
  if (warningsLoaded) return;
  warningsLoaded = true;
  void (async () => {
    try {
      const raw = await Storage.getItem(FILTERS_KEY);
      const v = raw ? (JSON.parse(raw) as { showWarnings?: boolean }) : {};
      showWarnings.set(v.showWarnings !== false);
    } catch {
      // Storage unavailable: the filter stays on, as the reference's fallback.
    }
  })();
});

/** Keeps the filter, as the reference's `useBuildFilters` subscribe writes it back. */
function persistWarnings() {
  void Storage.setItem(FILTERS_KEY, JSON.stringify({ showWarnings: showWarnings() })).catch(() => {
    // Storage unavailable: the filter holds for this session anyway.
  });
}

/** The Build strip's tabs, in the reference's order. */
const BUILD_TABS: readonly HeaderTab[] = [
  { id: "build", label: "Build Output" },
  { id: "sync", label: "Sync" },
];

/** The tab the window shows, as the reference's `useShownTab`: with a sync and no build, Sync. */
function shownTab(): "build" | "sync" {
  const tab = buildTab();
  const hasSync = syncRun() !== null;
  const hasBuild = running() || summary() !== null || messages().length > 0;
  return hasSync && (tab === "sync" || !hasBuild) ? "sync" : "build";
}

let nextSyncId = 1;
let syncRequest: number | null = null;
const MAX_SYNC_LINES = 10_000;

const capped = (lines: readonly string[], more: readonly string[]) => {
  const next = [...lines, ...more];
  return next.length > MAX_SYNC_LINES ? next.slice(next.length - MAX_SYNC_LINES) : next;
};

function updateRun(id: number, change: (run: SyncRun) => SyncRun) {
  const run = syncRun();
  if (run?.id === id) syncRun.set(change(run));
}

function updateBuild(run: SyncRun, dir: string, change: (build: SyncBuild) => SyncBuild): SyncRun {
  return { ...run, builds: run.builds.map((b) => (b.dir === dir ? change(b) : b)) };
}

/** Lines not yet in the run: the whole sync's, then each build's. */
let syncPending: { all: string[]; byBuild: Map<string, string[]> } = { all: [], byBuild: new Map() };

function flushSyncLines(id: number) {
  const { all, byBuild } = syncPending;
  syncPending = { all: [], byBuild: new Map() };
  if (!all.length) return;
  updateRun(id, (run) => ({
    ...run,
    lines: capped(run.lines, all),
    builds: run.builds.map((b) => {
      const more = byBuild.get(b.dir);
      return more ? { ...b, lines: capped(b.lines, more) } : b;
    }),
  }));
}

/** One message of the sync's `onProgress` channel, as the wire sends it. */
function applySyncProgress(id: number, p: SyncProgress) {
  if (syncRun()?.id !== id) return;
  const event = p.event ?? null;
  if (event?.kind === "started" && p.build != null) {
    flushSyncLines(id);
    const build: SyncBuild = {
      dir: p.build,
      name: event.name || p.build,
      status: "running",
      durationMs: null,
      steps: [],
      failures: [],
      lines: [],
    };
    // A build synced again in the same run starts over.
    updateRun(id, (run) => ({ ...run, builds: [...run.builds.filter((b) => b.dir !== build.dir), build] }));
  }
  if (p.line != null) {
    syncPending.all.push(p.line);
    if (p.build != null) {
      const lines = syncPending.byBuild.get(p.build) ?? [];
      lines.push(p.line);
      syncPending.byBuild.set(p.build, lines);
    }
    flushSyncLines(id);
    return;
  }
  if (event?.kind === "step" && p.build != null) {
    updateRun(id, (run) =>
      updateBuild(run, p.build!, (b) => ({
        ...b,
        steps: [...b.steps.map((s) => ({ ...s, done: true })), { title: event.title, done: false }],
      })),
    );
  }
  if (event?.kind === "finished" && p.build != null) {
    flushSyncLines(id);
    updateRun(id, (run) =>
      updateBuild(run, p.build!, (b) => ({
        ...b,
        status: event.outcome.status === "succeeded" ? "success" : event.outcome.status,
        durationMs: event.durationMs,
        steps: b.steps.map((s) => ({ ...s, done: true })),
        failures: event.outcome.status === "failed" ? event.outcome.failures : [],
      })),
    );
  }
}

/** Ends the run: every running build is told why, as the reference's `finishSyncRun`. */
function finishSyncRun(id: number, status: SyncRun["status"], error: string | null = null) {
  flushSyncLines(id);
  updateRun(id, (run) => ({
    ...run,
    status,
    error,
    builds: run.builds.map((b) => (b.status === "running" ? { ...b, status: "cancelled" } : b)),
  }));
}

/** A sync's progress, as `build_sync`'s `onProgress` channel reports it. */
type SyncProgress = {
  message: string;
  fraction: number | null;
  line: string | null;
  build: string | null;
  event:
    | { kind: "started"; name: string; startedAtMs: number }
    | { kind: "step"; title: string }
    | {
        kind: "finished";
        durationMs: number;
        outcome: { status: "succeeded" } | { status: "cancelled" } | { status: "failed"; failures: SyncFailure[] };
      }
    | null;
};

/** Starts a sync the Build window shows, as the reference's `startSyncRun`. */
export function startSyncRun(title: string): number {
  const id = nextSyncId++;
  syncPending = { all: [], byBuild: new Map() };
  syncRun.set({ id, title, status: "running", durationMs: null, builds: [], lines: [], error: null });
  return id;
}

/** For the driven tests: seeds the strip's gate without a backend. */
export function testStartSyncRun(title: string): number {
  return startSyncRun(title);
}

/**
 * For the driven tests: a finished build with one message, as `build`'s result
 * would have left the panel, so the Build Output tab is a real alternative
 * to Sync (the reference shows Sync when no build ran).
 */
export function testSeedBuildResult(): void {
  running.set(false);
  buildTitle.set("Build fixture");
  summary.set({ text: "Build completed successfully in 450 ms", success: true });
  messages.set([
    {
      severity: "warning",
      text: "unused variable: `x`",
      path: "/tmp/rust-app/src/main.rs",
      range: { start: { line: 2, col: 8 }, end: { line: 2, col: 9 } },
      code: null,
    },
  ]);
}

let nextKey = 1;
let request: number | null = null;
/** Partial line per stream, kept until its closing newline arrives. */
const pending = new Map<Line["kind"], string>();
const MAX_LINES = 4000;

/** Splits a chunk into complete lines, buffering the unterminated tail. */
function append(kind: Line["kind"], text: string) {
  let rest = (pending.get(kind) ?? "") + text;
  const done: Line[] = [];
  let at = rest.indexOf("\n");
  while (at !== -1) {
    done.push({ key: nextKey++, kind, text: rest.slice(0, at).replace(/\r$/, "") });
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

function appendEvent(event: BuildEvent) {
  switch (event.kind) {
    case "started":
      append("system", `${event.title}\n`);
      buildTitle.set(event.title);
      break;
    case "step":
      append("system", `$ ${event.command}\n`);
      break;
    case "output":
      append(event.stderr ? "err" : "out", event.text);
      break;
    case "message":
      append(event.message.severity === "error" ? "err" : "system", `${event.message.text}\n`);
      messages.update((all) => [...all, event.message]);
      break;
    case "progress":
      if (event.message) append("system", `${event.message}\n`);
      break;
  }
}

/** `450 ms`, `3 s 120 ms`, `1 m 5 s` (the desktop's `formatDuration`). */
function formatDuration(ms: number): string {
  const total = Math.max(0, Math.round(ms));
  if (total < 1000) return `${total} ms`;
  const m = Math.floor(total / 60_000);
  const s = Math.floor((total % 60_000) / 1000);
  const rest = total % 1000;
  if (m > 0) return s ? `${m} m ${s} s` : `${m} m`;
  return rest ? `${s} s ${rest} ms` : `${s} s`;
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** The summary line of a finished build (the desktop's `finishSummary`). */
function finishSummary(result: BuildResult): string {
  const duration = formatDuration(result.durationMs ?? 0);
  if (result.success) {
    return result.warnings
      ? `Build completed successfully with ${plural(result.warnings, "warning")} in ${duration}`
      : `Build completed successfully in ${duration}`;
  }
  if (!result.errors) return "Build failed";
  return result.warnings
    ? `Build failed: ${plural(result.errors, "error")}, ${plural(result.warnings, "warning")}`
    : `Build failed: ${plural(result.errors, "error")}`;
}

/** The build's end, as the reference's `store.ts` notifies it: the summary as
 * a balloon, Show Build beside it when the output is worth a look, errors red. */
function notifyBuildFinished(result: BuildResult) {
  const offerOutput = !result.success || result.warnings > 0;
  notify({
    kind: result.success ? (result.warnings ? "warn" : "info") : "error",
    text: finishSummary(result),
    actions: offerOutput ? [{ label: "Show Build", run: () => showToolWindowById("build") }] : undefined,
  });
}

function stop() {
  if (request === null) return;
  const id = request;
  request = null;
  running.set(false);
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
}

/** The menu's Build / Rebuild / Artifacts entry points, feeding this console. What the last build ran is kept as the reference's state its `rerunBuild` reads. */
let lastRun: { kind: "build" | "rebuild" | "artifacts"; file: string | null } | null = null;

export function buildProject(kind: "build" | "rebuild" | "artifacts", file: string | null): void {
  lastRun = { kind, file };
  void build(kind, file);
}

/** Runs the last build again (the reference's `rerunBuild`, store.ts:735). */
export function rerunBuild(): void {
  const last = lastRun;
  if (!last) return;
  void build(last.kind, last.file);
}

/**
 * A Gradle sync the Sync tab shows, through the same `build_sync` the Gradle
 * tool window's Reload runs. The run's id drives the progress events below;
 * a cancel or a wire refusal ends the run with its reason, as the reference's
 * reload does.
 */
export async function runGradleSync(): Promise<void> {
  if (syncRequest !== null) return;
  const id = startSyncRun("Gradle sync");
  const request = nextRequestId();
  syncRequest = request;
  try {
    const result = await invokeStream<unknown>(
      "build_sync",
      { tool: "gradle", request, offline: false, profiles: [], buildDir: null },
      "onProgress",
      (value) => {
        if (syncRequest === request) applySyncProgress(id, value as SyncProgress);
      },
    );
    if (syncRequest !== request) return;
    if (result.status === "error") {
      finishSyncRun(id, result.error.kind === "cancelled" ? "cancelled" : "failed", result.error.message);
    } else {
      // A build that never reported (a sync refused before Gradle ran) is done for.
      finishSyncRun(id, syncRun()?.builds.some((b) => b.status === "failed") ? "failed" : "success");
    }
  } catch (e) {
    if (syncRequest === request) finishSyncRun(id, "failed", e instanceof Error ? e.message : String(e));
  } finally {
    if (syncRequest === request) syncRequest = null;
  }
}

/** Stops the sync in flight, as the Sync header's Stop does. */
function stopSync() {
  if (syncRequest === null) return;
  const id = syncRequest;
  syncRequest = null;
  const run = syncRun();
  if (run) finishSyncRun(run.id, "cancelled");
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
}

/** The menu's Recompile entry point: one Java file with javac. */
export function compileFile(file: string): void {
  void build("build", null, file);
}

async function build(
  kind: "build" | "rebuild" | "artifacts" = "build",
  file: string | null = null,
  compileFile: string | null = null,
) {
  if (running()) return;
  stop();
  failure.set("");
  summary.set(null);
  lines.set([]);
  buildTitle.set("");
  messages.set([]);
  pending.clear();
  running.set(true);
  const id = nextRequestId();
  request = id;
  try {
    const result = compileFile
      ? await invokeStream<BuildResult>(
          "build_compile_file",
          { file: compileFile, request: id, clear: [] },
          "onEvent",
          (value) => {
            if (request !== id) return;
            appendEvent(value as BuildEvent);
          },
        )
      : await invokeStream<BuildResult>(
          "build_run",
          { kind, file, cmake: null, request: id, clear: [] },
          "onEvent",
          (value) => {
            if (request !== id) return;
            appendEvent(value as BuildEvent);
          },
        );
    if (request !== id) return;
    if (result.status === "error") {
      failure.set(result.error.kind === "cancelled" ? "" : result.error.message);
    } else {
      summary.set({ text: finishSummary(result.data), success: result.data.success });
      messages.set(result.data.messages);
      notifyBuildFinished(result.data);
    }
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (request === id) request = null;
    running.set(false);
  }
}

/** The tree: root > file > message, with the finished summary as the root's title,
 * over the messages the Show Warnings filter leaves (the reference's `rootChildren`). */
const treeItems = computed(() => {
  const all = messages();
  if (!all.length) return [];
  const shown = showWarnings() ? all : all.filter((m) => m.severity !== "warning");
  return buildItems(summary()?.text ?? buildTitle() ?? "Build", shown);
});

/** Every message by id, as `buildItems` numbered them, so a row can colour itself. */
const messageById = computed(() => {
  const all = messages();
  const shown = showWarnings() ? all : all.filter((m) => m.severity !== "warning");
  const rows = new Map<string, BuildMessage>();
  for (const group of fileGroups(shown)) {
    group.messages.forEach((m, at) => rows.set(messageId(group.path, at), m));
  }
  let generalAt = 0;
  for (const m of shown) {
    if (!m.path) rows.set(messageId(null, generalAt++), m);
  }
  return rows;
});

/** The ids the user collapsed; the root starts open, as the reference's tree. */
const collapsed = signal<ReadonlySet<string>>(new Set());
const expandedIds = computed(() => {
  const base = [ROOT_ID, ...(treeItems()[0]?.children?.map((c) => c.id) ?? [])];
  return base.filter((id) => !collapsed().has(id));
});

/** The selected row of the tree, owned here and set as the keyboard moves. */
const selectedRow = signal<string | null>(null);

/** Opens a build message's source, as the reference's `navigateToMessage` (store.ts:702-708). */
function navigateToMessage(m: BuildMessage) {
  if (!m.path) return;
  const path = m.path;
  const start = m.range?.start;
  void openFile(path).then(() => {
    if (start) revealPlace({ path, line: start.line, col: start.col });
  });
}

function TreeRowView(props: { row: TreeEntry }) {
  const message = messageById().get(props.row.id);
  const pad = { paddingLeft: 4 + 12 * props.row.depth };
  const error = message?.severity === "error";
  return (
    <View class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover" style={{ height: metrics.row, ...pad }}>
      <If when={!!message}>
        <View
          class={`w-2 h-2 rounded-full ${error ? "bg-danger" : message!.severity === "warning" ? "bg-warning" : "bg-fg-muted"}`}
        />
      </If>
      <Text class={`flex-1 text-[12px] truncate ${error ? "text-danger" : "text-fg"}`}>{props.row.label}</Text>
      <If when={!!message?.range}>
        <Text class="text-[11px] text-fg-secondary" style={{ width: 60 }}>
          {`${message!.range!.start.line + 1}:${message!.range!.start.col + 1}`}
        </Text>
      </If>
    </View>
  );
}

function LineView(props: { line: Line }) {
  const line = props.line;
  const color = line.kind === "err" ? "text-danger" : line.kind === "system" ? "text-fg-secondary" : "text-fg";
  return (
    <View class="px-1" style={{ minHeight: metrics.row }}>
      <Text class={`text-[12px] ${color}`} style={{ fontFamily: "var(--font-mono)" }}>
        {line.text || " "}
      </Text>
    </View>
  );
}

function SummaryView() {
  return (
    <If when={summary()}>
      <View class="px-2" style={{ height: metrics.row }}>
        <Text class={summary()?.success ? "text-fg" : "text-danger"}>{summary()?.text}</Text>
      </View>
    </If>
  );
}

function EmptyConsole() {
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">
        {running() ? "Building…" : "Run Build to compile the project with its build system"}
      </Text>
    </View>
  );
}

/**
 * The header's tab strip, as the reference's `BuildTabs`: Build Output and
 * Sync, drawn only once a sync ran (until then the window is only its build
 * output, as IDEA's Build window is before any Gradle sync). The existing
 * Build / Stop buttons stay beside it in the panel's own toolbar row.
 */
export function BuildTabs() {
  const tab = () => shownTab();
  return (
    <TabStrip
      items={BUILD_TABS}
      activeId={tab()}
      onSelect={(id) => buildTab.set(id === "sync" ? "sync" : "build")}
      testID="build-tabs"
      accessibilityLabel="Build views"
    />
  );
}

/** `450 ms`, `3 s 120 ms`: the sync tree reuses the build console's duration format. */
const SYNC_ROOT = "sync";
const syncBuildKey = (dir: string) => `build\u0000${dir}`;
const syncStepKey = (dir: string, index: number) => `step\u0000${dir}\u0000${index}`;
const syncFailureKey = (dir: string | null, index: number) => `failure\u0000${dir ?? ""}\u0000${index}`;

/** The Sync tab's tree: the run, each build under it, its steps and failures under that. */
const syncItems = computed((): TreeItem[] => {
  const run = syncRun();
  if (!run) return [];
  const rootFailure = run.error ? [{ id: syncFailureKey(null, 0), label: run.error.split("\n")[0] ?? run.error }] : [];
  return [
    {
      id: SYNC_ROOT,
      label: `${run.title}: ${syncStatusText(run.status)}`,
      children: [
        ...run.builds.map((b) => ({
          id: syncBuildKey(b.dir),
          label: `${b.name}: ${syncStatusText(b.status)}`,
          children: [
            ...b.steps.map((s, i) => ({ id: syncStepKey(b.dir, i), label: s.title })),
            ...b.failures.map((f, i) => ({ id: syncFailureKey(b.dir, i), label: f.cause })),
          ],
        })),
        ...rootFailure,
      ],
    },
  ];
});

function syncStatusText(status: SyncBuild["status"]): string {
  return status === "running"
    ? "syncing…"
    : status === "success"
      ? "finished"
      : status === "failed"
        ? "failed"
        : "cancelled";
}

/** The selected row of the Sync tree, owned here as the keyboard moves. */
const syncSelected = signal<string | null>(null);

/** One row's detail: a build's or the run's lines, a failure's full text, a step's title. */
const syncDetail = computed((): string | null => {
  const run = syncRun();
  const key = syncSelected();
  if (!run || !key) return null;
  if (key === SYNC_ROOT) return run.lines.join("\n") || null;
  const dir = key.split("\u0000")[1] ?? null;
  const build = dir === null ? undefined : run.builds.find((b) => b.dir === dir);
  if (key.startsWith("failure\u0000")) {
    if (!dir) return run.error;
    const failure = build?.failures.find((f) => f.cause === key.split("\u0000")[2]);
    return failure ? [failure.cause, failure.detail, failure.hint ?? ""].filter(Boolean).join("\n") : null;
  }
  if (build) return build.lines.join("\n") || null;
  return null;
});

/** The Sync body, as the reference's `SyncView` reduced to one pane: the tree on the left, the selected node's output on the right. */
function SyncView() {
  const run = () => syncRun();
  return (
    <View class="flex-1">
      <If when={!!run() && run()!.status === "running"}>
        <View
          class="flex-row items-center gap-2 px-2 border-b border-border"
          style={{ height: metrics.toolwindowHeader }}
        >
          <Text class="text-[11px] text-fg-secondary">Gradle sync</Text>
          <Text class="flex-1 text-[11px] text-fg-muted truncate">
            {run()
              ?.builds.map((b) => b.name)
              .join(", ")}
          </Text>
          <Button accessibilityLabel="Stop" onPress={() => stopSync()} class="px-2 py-1 rounded-md bg-bg-control">
            <Text class="text-[11px] text-danger">Stop</Text>
          </Button>
        </View>
      </If>
      <If
        when={!!run()}
        else={
          <View class="flex-1 items-center justify-center">
            <Text class="text-[12px] text-fg-secondary">No Gradle sync ran</Text>
          </View>
        }
      >
        <Tree
          class="flex-1"
          items={syncItems()}
          expanded={[
            SYNC_ROOT,
            ...run()!
              .builds.filter((b) => b.status !== "success")
              .map((b) => syncBuildKey(b.dir)),
          ]}
          selected={syncSelected()}
          onSelectedChange={(e) => syncSelected.set(e.selected)}
          accessibilityLabel="Gradle sync"
          itemClass="rounded-sm hover:bg-bg-tree-hover"
          empty={
            <View class="flex-1 items-center justify-center">
              <Text class="text-[12px] text-fg-secondary">No Gradle sync ran</Text>
            </View>
          }
        />
      </If>
      <If when={!!syncDetail()}>
        <View class="border-t border-border" style={{ height: 160 }}>
          <List
            each={syncDetail()!.split("\n")}
            keyExtractor={(_, index) => String(index)}
            estimatedItemSize={metrics.row}
            class="flex-1 bg-bg-editor"
            contentClass="p-1"
            accessibilityLabel="Sync output"
            empty={null}
          >
            {(line) => (
              <View class="px-1" style={{ minHeight: metrics.row }}>
                <Text class="text-[12px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
                  {line() || " "}
                </Text>
              </View>
            )}
          </List>
        </View>
      </If>
    </View>
  );
}

function BuildPanel() {
  // A build must not outlive the panel: the backend keeps running until it is told otherwise.
  effect(() => {
    cleanup(stop);
  });
  return (
    <View class="flex-1">
      <If when={shownTab() === "sync"} else={<BuildRunView />}>
        <SyncView />
      </If>
    </View>
  );
}

/** The Build Output tab's body, as the panel drew before the tabs. */
function BuildRunView() {
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <If
          when={running()}
          else={
            <Button accessibilityLabel="Build" onPress={() => void build()} class="px-2 py-1 rounded-md bg-accent">
              <Text class="text-[11px] text-fg-on-accent">Build</Text>
            </Button>
          }
        >
          <Button accessibilityLabel="Stop" onPress={() => stop()} class="px-2 py-1 rounded-md bg-bg-control">
            <Text class="text-[11px] text-danger">Stop</Text>
          </Button>
        </If>
        <Button
          accessibilityLabel="Rebuild Last"
          disabled={running()}
          onPress={() => rerunBuild()}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg-secondary">Rerun</Text>
        </Button>
        <View class="flex-1" />
        <Button
          accessibilityLabel="Show Warnings"
          accessibilityState={{ checked: showWarnings() }}
          onPress={() => {
            showWarnings.set(!showWarnings());
            persistWarnings();
          }}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class={`text-[11px] ${showWarnings() ? "text-fg" : "text-fg-muted"}`}>Show Warnings</Text>
        </Button>
      </View>
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <SummaryView />
      <If when={!!treeItems().length}>
        <Tree
          class="flex-1"
          items={treeItems()}
          expanded={expandedIds()}
          selected={selectedRow()}
          onSelectedChange={(e) => selectedRow.set(e.selected)}
          onExpandedChange={(e) => collapsed.set(new Set([...expandedIds()].filter((id) => !e.expanded.includes(id))))}
          onAction={(e) => {
            /* The reference's `navigate` opens the message's source (a file row
             * opens its first located message, `BuildView.tsx:198-201`). */
            const message = messageById().get(e.id);
            if (message) navigateToMessage(message);
          }}
          accessibilityLabel="Build messages"
          itemClass="rounded-md hover:bg-bg-hover selected:bg-bg-selected"
          renderItem={(row) => <TreeRowView row={row} />}
        />
      </If>
      <List
        each={lines()}
        keyExtractor={(line) => String(line.key)}
        estimatedItemSize={metrics.row}
        initialScrollAtEnd
        class="flex-1 bg-bg-editor"
        contentClass="p-1"
        accessibilityLabel="Build console"
        empty={<EmptyConsole />}
      >
        {(line) => <LineView line={line()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "build",
  render: () => <BuildPanel />,
  header: () => (syncRun() ? <BuildTabs /> : null),
};
