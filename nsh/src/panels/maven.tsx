/**
 * The Maven tool window: the projects tree from `build_model`, and the launch
 * of a Maven goal with its streamed console.
 *
 * The tree is the desktop `build-tools` feature's Maven view reduced to its
 * wire-verified core: Profiles, then each top-level project with Lifecycle
 * (the basic phases), Plugins and their goals, Dependencies (transitive ones
 * only after a sync; occurrences Maven omitted are not nodes) and the run
 * configurations `run_configs` lists for the project. The toolbar carries
 * the reference's Offline / Skip Tests toggles, persisted under
 * `openidea.buildTools:<root>` and shaping the launched arguments.
 * Double-pressing a phase or a goal starts it as a `maven` run
 * configuration through `run_start`,
 * whose `onOutput` channel streams the console over the shared socket;
 * `run_stop` ends it.
 *
 * Not ported yet, deliberately rather than faked: profile toggles (they only
 * shape the `-P` argument), the Dependency Analyzer, Edit Starters,
 * dependency completion, goto / managed declarations, the Execute Goal popup
 * and build-file change banners. The other `maven_*` commands are editor
 * features of the desktop app, not this window.
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { Button, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent } from "../platform/ipc";
import {
  loadBuildToolSettings,
  mavenArgs,
  mavenOptions,
  toggleMavenOffline,
  toggleMavenSkipTests,
} from "./buildToolSettings";
import { buildTreeItems } from "./buildToolTreeItems";
import { projectRoot } from "./projectRoot";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type MavenDependency = {
  groupId: string;
  artifactId: string;
  version: string | null;
  classifier: string | null;
  scope: string;
  optional: boolean;
  /** Transitive dependencies, filled in only after a sync. */
  children: MavenDependency[];
  /** Why Maven left this occurrence out of the resolved graph; not a node. */
  omitted?: unknown;
};

type MavenPlugin = {
  groupId: string;
  artifactId: string;
  version: string | null;
  prefix: string;
  goals: string[];
};

type MavenProfile = { projectRoot?: string | null; id: string; activeByDefault: boolean };

type MavenProject = {
  projectRoot?: string | null;
  /** Project-relative, `/`-separated. */
  pom: string;
  /** Project-relative directory; `""` is the project root. */
  dir: string;
  displayName: string;
  /** Listed as a module of another project here. */
  aggregated: boolean;
  /** `pom` paths of this aggregator's modules. */
  modules: string[];
  plugins: MavenPlugin[];
  dependencies: MavenDependency[];
  /** Maven launcher: the nearest `mvnw`, else `mvn`. */
  command: string;
};

type MavenModel = { projects: MavenProject[]; profiles: MavenProfile[] };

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

/** IDEA's basic lifecycle phases (the desktop view's default list). */
const LIFECYCLE = ["clean", "validate", "compile", "test", "package", "verify", "install", "site", "deploy"];

/** Goals that make the run configuration count as a test. */
const TEST_GOALS = /^(test|verify|integration-test|install|deploy|surefire:test|failsafe:integration-test)$/;

type Node =
  | { kind: "profiles"; key: string }
  | { kind: "profile"; key: string; profile: MavenProfile }
  | { kind: "project"; key: string; project: MavenProject }
  | { kind: "lifecycle"; key: string; project: MavenProject }
  | { kind: "phase"; key: string; project: MavenProject; phase: string }
  | { kind: "plugins"; key: string; project: MavenProject }
  | { kind: "plugin"; key: string; project: MavenProject; plugin: MavenPlugin }
  | { kind: "goal"; key: string; project: MavenProject; plugin: MavenPlugin; goal: string }
  | { kind: "deps"; key: string; project: MavenProject }
  | { kind: "dep"; key: string; dependency: MavenDependency }
  | { kind: "runs"; key: string; project: MavenProject; configs: RunConfig[] }
  | { kind: "run"; key: string; config: RunConfig };

const model = signal<MavenModel | null>(null);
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

function projectKey(project: MavenProject): string {
  return project.projectRoot ? JSON.stringify([project.projectRoot, project.pom]) : project.pom;
}

function dependencyLabel(d: MavenDependency): string {
  const parts = [d.groupId, d.artifactId];
  if (d.classifier) parts.push(d.classifier);
  if (d.version) parts.push(d.version);
  return parts.join(":");
}

function pluginCoordinates(p: MavenPlugin): string {
  return `${p.groupId}:${p.artifactId}${p.version ? `:${p.version}` : ""}`;
}

const normalizeDir = (cwd: string | null | undefined) =>
  (cwd ?? "")
    .replace(/\\/g, "/")
    .replace(/^\.\/?/, "")
    .replace(/\/+$/, "");

/** Run configurations of a project: `maven` configs whose directory is the project's. */
function projectRuns(project: MavenProject, all: readonly RunConfig[]): RunConfig[] {
  return all.filter((c) => c.kind === "maven" && normalizeDir(c.cwd) === project.dir);
}

/** `prefix:goal` rewritten to the plugin's coordinates when the project knows that prefix. */
function resolveGoal(token: string, project: MavenProject): string {
  if (token.startsWith("-") || token.includes("/") || token.includes("\\")) return token;
  const colon = token.indexOf(":");
  if (colon <= 0 || colon !== token.lastIndexOf(":")) return token;
  const plugin = project.plugins.find((p) => p.prefix === token.slice(0, colon) && p.groupId && p.artifactId);
  return plugin ? `${pluginCoordinates(plugin)}:${token.slice(colon + 1)}` : token;
}

/** The run configuration a phase or goal starts (the desktop's `mavenGoalConfig`). */
function goalConfig(project: MavenProject, goals: string[]): RunConfig {
  const args = mavenArgs(
    goals.map((goal) => resolveGoal(goal, project)),
    mavenOptions(),
  );
  return {
    id: `maven:goal:${project.pom}:${goals.join(" ")}`,
    name: `${project.displayName} [${goals.join(",")}]`,
    kind: "maven",
    command: /(?:^|[/\\])mvnw(?:\.cmd|\.bat)?$/i.test(project.command) ? project.command : "mvn",
    args,
    cwd: project.dir || null,
    env: {},
    detected: false,
    // As for the reference: a run with Skip Tests on is not a test run.
    isTest: !mavenOptions().skipTests && !args.includes("-DskipTests") && goals.some((g) => TEST_GOALS.test(g)),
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
  lastStarted.set(config);
  const result = await invokeStream<RunInfo>("run_start", { config, request: null }, "onOutput", (chunk) => {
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
  void call(invoke<{ maven: MavenModel | null }>("build_model"))
    .then((m) => model.set(m.maven))
    .catch((e) => failure.set(e instanceof Error ? e.message : String(e)));
  void call(invoke<RunConfig[]>("run_configs"))
    .then((list) => configs.set(list))
    .catch(() => {});
}

const syncing = signal(false);
let syncRequest: number | null = null;

/** The reference's `maven.reload`: `build_sync`, its progress ignored (it streams a summary this port needs no live view of). */
async function reload() {
  if (syncing()) return;
  const id = nextRequestId();
  syncRequest = id;
  syncing.set(true);
  failure.set("");
  try {
    const result = await invokeStream<MavenModel | null>(
      "build_sync",
      { tool: "maven", request: id, offline: false, profiles: [], buildDir: null },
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
  const m = model();
  if (!m) return [];
  const out: Node[] = [];
  if (m.profiles.length) out.push({ kind: "profiles", key: "mvn:profiles" });
  for (const project of m.projects)
    if (!project.aggregated) out.push({ kind: "project", key: projectKey(project), project });
  return out;
}

function depNodes(parent: string, deps: readonly MavenDependency[]): Node[] {
  return deps.flatMap((d, i) =>
    d.omitted == null ? [{ kind: "dep", key: `${parent}/${d.groupId}:${d.artifactId}:${i}`, dependency: d }] : [],
  );
}

function children(node: Node): Node[] | null {
  const m = model();
  if (!m) return null;
  switch (node.kind) {
    case "profiles":
      return [...m.profiles]
        .sort((a, b) => a.id.localeCompare(b.id))
        .map((profile) => ({ kind: "profile", key: `mvn:profile:${profile.id}`, profile }));
    case "project": {
      const p = node.project;
      const k = node.key;
      const out: Node[] = [
        { kind: "lifecycle", key: `${k}:lifecycle`, project: p },
        { kind: "plugins", key: `${k}:plugins`, project: p },
      ];
      if (p.dependencies.length) out.push({ kind: "deps", key: `${k}:deps`, project: p });
      const runs = projectRuns(p, configs());
      if (runs.length) out.push({ kind: "runs", key: `${k}:runs`, project: p, configs: runs });
      for (const pom of p.modules) {
        const module = m.projects.find((x) => x.pom === pom && x.projectRoot === p.projectRoot);
        if (module) out.push({ kind: "project", key: projectKey(module), project: module });
      }
      return out;
    }
    case "lifecycle":
      return LIFECYCLE.map((phase) => ({ kind: "phase", key: `${node.key}:${phase}`, project: node.project, phase }));
    case "plugins":
      return node.project.plugins.map((plugin) => ({
        kind: "plugin",
        key: `${node.key}:${plugin.groupId}:${plugin.artifactId}`,
        project: node.project,
        plugin,
      }));
    case "plugin":
      return node.plugin.goals.map((goal) => ({
        kind: "goal",
        key: `${node.key}:${goal}`,
        project: node.project,
        plugin: node.plugin,
        goal,
      }));
    case "deps":
      return depNodes(node.key, node.project.dependencies);
    case "dep": {
      const kids = depNodes(node.key, node.dependency.children);
      return kids.length ? kids : null;
    }
    case "runs":
      return node.configs.map((config) => ({ kind: "run", key: `${node.key}:${config.id}`, config }));
    default:
      return null;
  }
}

function label(node: Node): string {
  switch (node.kind) {
    case "profiles":
      return "Profiles";
    case "profile":
      return node.profile.id;
    case "project":
      return node.project.displayName;
    case "lifecycle":
      return "Lifecycle";
    case "phase":
      return node.phase;
    case "plugins":
      return "Plugins";
    case "plugin":
      return `${node.plugin.prefix} (${pluginCoordinates(node.plugin)})`;
    case "goal":
      return `${node.plugin.prefix}:${node.goal}`;
    case "deps":
      return "Dependencies";
    case "dep":
      return dependencyLabel(node.dependency);
    case "runs":
      return "Run Configurations";
    case "run":
      return node.config.name;
  }
}

function detail(node: Node): string | null {
  if (node.kind === "dep") {
    if (node.dependency.scope !== "compile")
      return `(${node.dependency.scope}${node.dependency.optional ? ", optional" : ""})`;
    if (node.dependency.optional) return "(optional)";
  }
  return null;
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
  const kids = node.kind === "phase" || node.kind === "goal" || node.kind === "run" ? false : !!children(node)?.length;
  const open = !!expanded()[node.key];
  const detailText = detail(node);
  return (
    <View class="flex-row items-center gap-1" style={{ height: metrics.row, paddingLeft: 8 + props.row.depth * 12 }}>
      {kids ? <Chevron open={open} /> : <View class="w-[10px]" />}
      <Text class="text-[12px] truncate text-fg">{props.row.label}</Text>
      <If when={detailText}>
        <Text class="text-[11px] text-fg-muted">{detailText}</Text>
      </If>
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

function MavenPanel() {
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
  return (
    <View class="flex-1">
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <View class="flex-1">
        <If when={!!model()} else={<Text class="p-2 text-[12px] text-fg-secondary">No Maven project</Text>}>
          <Tree
            class="flex-1"
            items={items()}
            expanded={expandedIds()}
            selected={selected()}
            onSelectedChange={(e) => selected.set(e.selected)}
            onExpandedChange={(e) => expanded.set(Object.fromEntries(e.expanded.map((key) => [key, true])))}
            // The reference's `activate`: a phase, a goal or a run configuration
            // runs on activation; every other node only opened its level.
            onAction={(e) => {
              const node = nodeOf(e.id);
              if (!node) return;
              if (node.kind === "phase") void start(goalConfig(node.project, [node.phase]));
              else if (node.kind === "goal")
                void start(goalConfig(node.project, [`${node.plugin.prefix}:${node.goal}`]));
              else if (node.kind === "run") void start(node.config);
            }}
            accessibilityLabel="Maven"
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
          {running() ? running()?.name : "Double-press a phase, goal or run configuration to run it"}
        </Text>
        {/*
         * The reference's build toolbar: Reload (`build_sync`), the Offline /
         * Skip Tests toggles and expand/collapse all. Profile toggles and
         * Analyze Dependencies are their own views.
         */}
        <Button
          accessibilityLabel="Toggle Offline Mode"
          accessibilityState={{ pressed: mavenOptions().offline }}
          onPress={() => toggleMavenOffline()}
          class="px-2 py-1 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Offline</Text>
        </Button>
        <Button
          accessibilityLabel="Toggle 'Skip Tests' Mode"
          accessibilityState={{ pressed: mavenOptions().skipTests }}
          onPress={() => toggleMavenSkipTests()}
          class="px-2 py-1 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Skip Tests</Text>
        </Button>
        <Button
          accessibilityLabel="Reload Maven projects"
          disabled={syncing() || !model()}
          onPress={() => void reload()}
          class="px-2 py-1 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">{syncing() ? "Syncing…" : "Reload"}</Text>
        </Button>
        <Button
          accessibilityLabel="Expand All"
          disabled={!model()}
          onPress={() => setAllExpanded(true)}
          class="px-2 py-1 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Expand</Text>
        </Button>
        <Button
          accessibilityLabel="Collapse All"
          disabled={!model()}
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
        accessibilityLabel="Maven console"
        empty={
          <View class="flex-1 items-center justify-center">
            <Text class="text-[12px] text-fg-secondary">Maven output appears here</Text>
          </View>
        }
      >
        {(line) => <LineView line={line()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "maven",
  render: () => <MavenPanel />,
};
