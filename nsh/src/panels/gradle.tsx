/**
 * The Gradle tool window: the projects tree from `build_model`, and the
 * launch of a Gradle task with its streamed console.
 *
 * The tree is the desktop `build-tools` feature's Gradle view reduced to its
 * wire-verified core: each build's root project with Tasks (grouped as IDEA
 * groups them, `other` last; the root also lists the main build's other
 * projects' bare task names), the run configurations `run_configs` lists for
 * the build, and the subprojects. The toolbar carries the reference's
 * Offline / Skip Tests toggles, persisted under `openidea.buildTools:<root>`
 * and shaping the launched arguments. Double-pressing a task starts it as a
 * `gradle` run configuration through `run_start`, whose `onOutput` channel
 * streams the console over the shared socket; `run_stop` ends it.
 *
 * Not ported yet, deliberately rather than faked: the Dependency Analyzer
 * (`gradle_dependencies` is its per-configuration report, and
 * `resolvableConfigurations` only exists after a sync), the Execute Task
 * popup, linked-build management and the build-file change banner. The other
 * `gradle_*` commands are editor or settings features of the desktop app, not
 * this window.
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { Button, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent } from "../platform/ipc";
import {
  gradleArgs,
  gradleHasTestTask,
  gradleOptions,
  loadBuildToolSettings,
  toggleGradleOffline,
  toggleGradleSkipTests,
  withGradleOptions,
} from "./buildToolSettings";
import { buildTreeItems } from "./buildToolTreeItems";
import { projectRoot } from "./projectRoot";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type GradleTask = { name: string; group: string; description: string | null };

type GradleProject = {
  /** Gradle path: `:` for the root, `:app`, `:libs:core`. */
  path: string;
  name: string;
  dir: string;
  tasks: GradleTask[];
  /** The build's `Test` tasks; null before Gradle reports the project. */
  testTasks?: { name: string }[] | null;
  /** Nested-build identity path (`:lib` for `includeBuild`); null for the opened build. */
  build?: string | null;
};

type GradleModel = {
  /** Project-relative directory of the build (where `settings.gradle` is). */
  dir: string;
  projects: GradleProject[];
  /** `gradlew` of the build, else `gradle`. */
  command: string;
  /** First line of the last sync's failure, when the model is stale. */
  syncError: string | null;
  stale: boolean;
};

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

type RunInfo = { id: number; name: string; running: boolean };
type OutputChunk = { kind: "stdout" | "stderr" | "system"; text: string };
type RunExitedEvent = { type: "runExited"; run: number; code: number | null };

type Node =
  | { kind: "project"; key: string; build: GradleModel; project: GradleProject }
  | { kind: "tasks"; key: string; build: GradleModel; project: GradleProject }
  | { kind: "taskGroup"; key: string; build: GradleModel; project: GradleProject; group: string; tasks: GradleTask[] }
  | { kind: "task"; key: string; build: GradleModel; project: GradleProject; task: GradleTask }
  | { kind: "runs"; key: string; build: GradleModel; configs: RunConfig[] }
  | { kind: "run"; key: string; config: RunConfig };

const builds = signal<readonly GradleModel[]>([]);
const configs = signal<readonly RunConfig[]>([]);
const expanded = signal<Record<string, boolean>>({});
const selected = signal<string | null>(null);
const failure = signal("");
const running = signal<RunInfo | null>(null);
/** The configuration the Rerun button restarts. */
const lastStarted = signal<RunConfig | null>(null);
const lines = signal<readonly { key: number; kind: OutputChunk["kind"]; text: string }[]>([]);

let nextKey = 1;
/** Partial line per stream, kept until its closing newline arrives. */
const pending = new Map<OutputChunk["kind"], string>();
const MAX_LINES = 4000;

const projectKey = (build: GradleModel, project: GradleProject) => JSON.stringify([build.dir, project.path]);

const normalizeDir = (cwd: string | null | undefined) =>
  (cwd ?? "")
    .replace(/\\/g, "/")
    .replace(/^\.\/?/, "")
    .replace(/\/+$/, "");

/** `:app:test` for task `test` of `:app`; plain `test` in the root project. */
function taskPath(project: GradleProject, task: string): string {
  return project.path === ":" ? task : `${project.path}:${task}`;
}

/** IDEA's grouping: alphabetical groups with `other` last, tasks alphabetical. */
function taskGroups(project: GradleProject, build: GradleModel) {
  // A bare task name runs across the main build's projects; included builds need a path.
  const all =
    project.path === ":"
      ? [project, ...build.projects.filter((p) => p.path !== ":" && !p.build)].flatMap((p) => p.tasks)
      : project.tasks;
  const seen = new Set<string>();
  const groups = new Map<string, GradleTask[]>();
  for (const task of all) {
    if (seen.has(task.name)) continue;
    seen.add(task.name);
    const group = task.group || "other";
    groups.set(group, [...(groups.get(group) ?? []), task]);
  }
  return [...groups.entries()]
    .sort(([a], [b]) => (a === "other" ? 1 : b === "other" ? -1 : a.localeCompare(b)))
    .map(([group, tasks]) => ({ group, tasks: [...tasks].sort((a, b) => a.name.localeCompare(b.name)) }));
}

/** Direct subprojects of `path`; an `include(":a:b")` without `:a` shows under the root. */
function subprojects(build: GradleModel, path: string): GradleProject[] {
  return build.projects.filter((p) => {
    if (p.path === path || p.path === ":") return false;
    const parent = p.path.slice(0, p.path.lastIndexOf(":")) || ":";
    if (parent === path) return true;
    return path === ":" && !build.projects.some((q) => q.path === parent);
  });
}

/** Run configurations owned by the build: `gradle` configs run in its directory. */
function buildRuns(build: GradleModel, all: readonly RunConfig[]): RunConfig[] {
  const dir = normalizeDir(build.dir);
  const inside = (cwd: string) => {
    const c = normalizeDir(cwd);
    const abs = dir && (c === dir || c.endsWith(`/${dir}`));
    return abs || (dir ? c === dir || c.startsWith(`${dir}/`) : c === "");
  };
  return all.filter((c) => c.kind === "gradle" && inside(c.cwd ?? ""));
}

/** Whether a task is one of the build's `Test` tasks or named like one (the desktop's `isTest`). */
function isTestTask(build: GradleModel, task: string): boolean {
  const at = task.lastIndexOf(":");
  const name = task.slice(at + 1);
  const path = at < 0 ? null : at === 0 ? ":" : task.slice(0, at);
  const synced = build.projects.some(
    (p) => (path === null || p.path === path) && !!p.testTasks?.some((t) => t.name === name),
  );
  return synced || /(^|:)(test|check|build|integrationTest)$/.test(task);
}

/** The run configuration a task starts (the desktop's `gradleTaskConfig`). */
function taskConfig(build: GradleModel, project: GradleProject, tasks: string[]): RunConfig {
  const prefixed = tasks.map((task) => (task.startsWith(":") ? task : taskPath(project, task)));
  const args = gradleArgs(prefixed, build, gradleOptions());
  return {
    id: `gradle:task:${JSON.stringify([build.dir, project.path])}:${tasks.join(" ")}`,
    name: `${project.name} [${tasks.join(",")}]`,
    kind: "gradle",
    command: build.command,
    args,
    cwd: build.dir || null,
    env: {},
    detected: false,
    // As for the reference: a run with Skip Tests on is not a test run.
    isTest: !gradleOptions().skipTests && args.some((task) => isTestTask(build, task)),
    debugAdapter: null,
  };
}

/** Splits a chunk into complete lines, buffering the unterminated tail. */
function append(kind: OutputChunk["kind"], text: string) {
  let rest = (pending.get(kind) ?? "") + text;
  const done: { key: number; kind: OutputChunk["kind"]; text: string }[] = [];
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

async function start(config: RunConfig) {
  if (running()) return;
  failure.set("");
  lines.set([]);
  pending.clear();
  // The toggles apply to a saved configuration too (the reference's `withGradleOptions`).
  const launched = withGradleOptions(config, gradleOptions(), gradleHasTestTask(builds()));
  lastStarted.set(launched);
  const result = await invokeStream<RunInfo>("run_start", { config: launched, request: null }, "onOutput", (chunk) => {
    const c = chunk as OutputChunk;
    if (typeof c?.text === "string") append(c.kind ?? "stdout", c.text);
  });
  if (result.status === "error") {
    failure.set(result.error.message);
    return;
  }
  running.set(result.data);
}

async function stop() {
  const info = running();
  if (!info) return;
  try {
    await call(invoke<null>("run_stop", { id: info.id }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

function load() {
  failure.set("");
  void call(invoke<{ gradle?: GradleModel[] }>("build_model"))
    .then((m) => builds.set(m.gradle ?? []))
    .catch((e) => failure.set(e instanceof Error ? e.message : String(e)));
  void call(invoke<RunConfig[]>("run_configs"))
    .then((list) => configs.set(list))
    .catch(() => {});
}

const syncing = signal(false);
let syncRequest: number | null = null;

/** The reference's `gradle.reload`: `build_sync`, its progress ignored (it streams a summary this port needs no live view of). */
async function reload() {
  if (syncing()) return;
  const id = nextRequestId();
  syncRequest = id;
  syncing.set(true);
  failure.set("");
  try {
    const result = await invokeStream<GradleModel[] | null>(
      "build_sync",
      { tool: "gradle", request: id, offline: false, profiles: [], buildDir: null },
      "onProgress",
      () => {},
    );
    if (result.status === "error") failure.set(result.error.message);
    else load();
  } finally {
    if (syncRequest === id) {
      syncRequest = null;
      syncing.set(false);
    }
  }
}

/** Expands or collapses every expandable node, as the reference's tree actions do. */
function setAllExpanded(value: boolean) {
  const next: Record<string, boolean> = {};
  if (value) walkAll(roots(), (node) => (next[node.key] = true));
  expanded.set(next);
}

function walkAll(nodes: Node[] | null, visit: (node: Node) => void) {
  for (const node of nodes ?? []) {
    visit(node);
    const kids = children(node);
    if (kids) walkAll(kids, visit);
  }
}

function roots(): Node[] {
  return builds().flatMap((build) => {
    const root = build.projects.find((p) => p.path === ":") ?? build.projects[0];
    return root ? [{ kind: "project", key: projectKey(build, root), build, project: root }] : [];
  });
}

function children(node: Node): Node[] | null {
  switch (node.kind) {
    case "project": {
      const out: Node[] = [{ kind: "tasks", key: `${node.key}:tasks`, build: node.build, project: node.project }];
      if (node.project.path === ":") {
        const runs = buildRuns(node.build, configs());
        if (runs.length) out.push({ kind: "runs", key: `${node.key}:runs`, build: node.build, configs: runs });
      }
      for (const sub of subprojects(node.build, node.project.path))
        out.push({ kind: "project", key: projectKey(node.build, sub), build: node.build, project: sub });
      return out;
    }
    case "tasks":
      return taskGroups(node.project, node.build).map(({ group, tasks }) => ({
        kind: "taskGroup",
        key: `${node.key}:${group}`,
        build: node.build,
        project: node.project,
        group,
        tasks,
      }));
    case "taskGroup":
      return node.tasks.map((task) => ({
        kind: "task",
        key: `${node.key}:${task.name}`,
        build: node.build,
        project: node.project,
        task,
      }));
    case "runs":
      return node.configs.map((config) => ({ kind: "run", key: `${node.key}:${config.id}`, config }));
    default:
      return null;
  }
}

function label(node: Node): string {
  switch (node.kind) {
    case "project":
      return node.project.name;
    case "tasks":
      return "Tasks";
    case "taskGroup":
      return node.group;
    case "task":
      return node.task.name;
    case "runs":
      return "Run Configurations";
    case "run":
      return node.config.name;
  }
}

/** The tree's items: the roots, each expanded node's children nested under it. */
const items = computed((): TreeItem[] => buildTreeItems(roots(), children, (n) => n.key, label));

/** The expanded keys the Tree is shown, from the same record the toolbar keeps. */
const expandedIds = computed(() => Object.keys(expanded()).filter((key) => expanded()[key]));

function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

/** The node a row's key names, for the row renderer and the activation. */
function nodeOf(key: string): Node | null {
  const found: Node[] = [];
  const walk = (nodes: Node[]) => {
    for (const node of nodes) {
      if (node.key === key) found.push(node);
      else walk(children(node) ?? []);
    }
  };
  walk(roots());
  return found[0] ?? null;
}

function RowView(props: { row: TreeEntry }) {
  const node = nodeOf(props.row.id);
  if (!node) return null;
  const kids = node.kind === "task" || node.kind === "run" ? false : !!children(node)?.length;
  const open = !!expanded()[node.key];
  return (
    <View class="flex-row items-center gap-1" style={{ height: metrics.row, paddingLeft: 8 + props.row.depth * 12 }}>
      {kids ? <Chevron open={open} /> : <View class="w-[10px]" />}
      <Text class="text-[12px] truncate text-fg">{props.row.label}</Text>
      {node.kind === "task" ? (
        <If when={node.task.description}>
          <Text class="text-[11px] text-fg-muted truncate flex-1">{node.task.description}</Text>
        </If>
      ) : null}
    </View>
  );
}

function LineView(props: { line: { kind: OutputChunk["kind"]; text: string } }) {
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

function GradlePanel() {
  effect(() => {
    // The settings key carries the root, so a project switch reads the new one's.
    void projectRoot();
    load();
    void loadBuildToolSettings();
    const off = onEvent("runExited", (event) => {
      const e = event as RunExitedEvent;
      if (running()?.id !== e.run) return;
      running.set(null);
    });
    return off;
  });
  const syncError = () =>
    builds()
      .find((b) => b.syncError)
      ?.syncError?.split("\n")[0] ?? "";
  return (
    <View class="flex-1">
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <If when={!!syncError()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">{syncError()}</Text>
        </View>
      </If>
      <View class="flex-1">
        <If when={!!builds().length} else={<Text class="p-2 text-[12px] text-fg-secondary">No Gradle project</Text>}>
          <Tree
            class="flex-1"
            items={items()}
            expanded={expandedIds()}
            selected={selected()}
            onSelectedChange={(e) => selected.set(e.selected)}
            onExpandedChange={(e) => expanded.set(Object.fromEntries(e.expanded.map((key) => [key, true])))}
            // The reference's `activate`: a task or a run configuration runs on
            // activation; every other node only opened its level.
            onAction={(e) => {
              const node = nodeOf(e.id);
              if (!node) return;
              if (node.kind === "task") void start(taskConfig(node.build, node.project, [node.task.name]));
              else if (node.kind === "run") void start(node.config);
            }}
            accessibilityLabel="Gradle"
            itemClass="rounded-sm hover:bg-bg-tree-hover selected:bg-bg-tree-selected"
            renderItem={(row) => <RowView row={row} />}
            empty={<Text class="p-2 text-[12px] text-fg-secondary">Loading…</Text>}
          />
        </If>
      </View>
      <View
        style={{ height: metrics.toolwindowHeader }}
        class="flex-row items-center gap-2 px-2 border-t border-border"
      >
        <Text class="text-[11px] text-fg-secondary truncate flex-1">
          {running() ? running()?.name : "Double-press a task or run configuration to run it"}
        </Text>
        {/*
         * The reference's build toolbar: Reload (`build_sync`), the Offline /
         * Skip Tests toggles and expand/collapse all. Analyze Dependencies is
         * its own view.
         */}
        <Button
          accessibilityLabel="Toggle Offline Mode"
          accessibilityState={{ pressed: gradleOptions().offline }}
          onPress={() => toggleGradleOffline()}
          class="px-2 py-1 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Offline</Text>
        </Button>
        <Button
          accessibilityLabel="Toggle 'Skip Tests' Mode"
          accessibilityState={{ pressed: gradleOptions().skipTests }}
          onPress={() => toggleGradleSkipTests()}
          class="px-2 py-1 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Skip Tests</Text>
        </Button>
        <Button
          accessibilityLabel="Reload Gradle projects"
          disabled={syncing() || !builds().length}
          onPress={() => void reload()}
          class="px-2 py-1 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">{syncing() ? "Syncing…" : "Reload"}</Text>
        </Button>
        <Button
          accessibilityLabel="Expand All"
          disabled={!builds().length}
          onPress={() => setAllExpanded(true)}
          class="px-2 py-1 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Expand</Text>
        </Button>
        <Button
          accessibilityLabel="Collapse All"
          disabled={!builds().length}
          onPress={() => setAllExpanded(false)}
          class="px-2 py-1 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Collapse</Text>
        </Button>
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
      <List
        each={lines()}
        keyExtractor={(line) => String(line.key)}
        estimatedItemSize={metrics.row}
        initialScrollAtEnd
        style={{ height: 180 }}
        class="bg-bg-editor"
        contentClass="p-1"
        accessibilityLabel="Gradle console"
        empty={
          <View class="flex-1 items-center justify-center">
            <Text class="text-[12px] text-fg-secondary">Gradle output appears here</Text>
          </View>
        }
      >
        {(line) => <LineView line={line()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "gradle",
  render: () => <GradlePanel />,
};
