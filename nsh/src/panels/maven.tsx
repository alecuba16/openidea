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
 * `openidea.buildTools:<root>` and shaping the launched arguments, plus the
 * reference's Execute Maven Goal popup (completion of phases and
 * `prefix:goal`s plus the recent command lines) and its stale banner: a model
 * a sync imported (`syncedAt`) whose build files changed since (`stale`)
 * offers Load Maven Changes. Double-pressing a phase or a goal starts it as
 * a `maven` run configuration through `run_start`, whose `onOutput` channel
 * streams the console over the shared socket; `run_stop` ends it.
 *
 * A profile row is the reference's own checkbox (BuildToolView.tsx:362-372):
 * checked for active-by-default (muted) and explicitly enabled, unchecked for
 * explicitly disabled and off, the press cycling disabled -> enabled ->
 * default as IDEA's Toggle Profile does, the choice persisted under
 * `settings.maven.profiles` and shaping `-P` (an active default profile chosen
 * off goes in as `!id`, so `-P` does not deactivate it). A new choice
 * debounces the reference's 800 ms profile reload (store.ts:167-192): the
 * language server resolves the project with the last sync's profiles, so the
 * choice reloads it through `build_sync` with the profile list.
 *
 * A project row carries the reference's context menu (BuildToolView.tsx:484-
 * 506): Open pom.xml, Reload All Maven Projects, Execute Maven Goal… and
 * Unlink Maven Projects (the reference's own confirm, store.ts:385, then
 * `settings_set` moves the pom into `languages.java.maven.unlinkedProjects`).
 *
 * Not ported yet, deliberately rather than faked: the Dependency Analyzer, Edit
 * Starters, dependency completion, goto / managed declarations. The other
 * `maven_*` commands are editor features of the desktop app, not this window.
 */
import { computed, effect, signal, List, Overlay, Text, View } from "nsh";
import { AlertDialog, Button, Checkbox, Input, Select, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent } from "../platform/ipc";
import {
  buildToolSettings,
  loadBuildToolSettings,
  mavenArgs,
  mavenOptions,
  nextProfileChoice,
  profileKey,
  profileState,
  profilesList,
  setProfile,
  toggleMavenOffline,
  toggleMavenSkipTests,
} from "./buildToolSettings";
import { buildTreeItems } from "./buildToolTreeItems";
import { ToolWindowIconButton } from "./toolWindowChrome";
import toggleOfflineModeIcon from "../../assets/icons/toggleOfflineMode.svg";
import skipTestsIcon from "../../assets/icons/skipTests.svg";
import expandAllIcon from "../../assets/icons/expandAll.svg";
import collapseAllIcon from "../../assets/icons/collapseAll.svg";
import refreshIcon from "../../assets/icons/refresh.svg";
import stopIcon from "../../assets/icons/action.stop.svg";
import runIcon from "../../assets/icons/run.svg";
import {
  goalCompletions,
  loadHistory,
  MAVEN_COMMAND,
  parseGoalLine,
  popupRows,
  pushHistory,
  readHistory,
  type PopupRow,
} from "./executePopup";
import { projectRoot } from "./projectRoot";
import { showContextMenu } from "../ui/contextMenu";
import { openFile } from "../editor/EditorArea";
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

type MavenModel = {
  projects: MavenProject[];
  profiles: MavenProfile[];
  /** When the effective build was last read; `null` = only the static POM parse. */
  syncedAt: number | null;
  /** Build files changed since that sync. */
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
/** Readable alias, so the pure helpers below can read the model without shadowing `model()`. */
const modelSignal = model;
const configs = signal<readonly RunConfig[]>([]);
const expanded = signal<Record<string, boolean>>({});
const selected = signal<string | null>(null);
const failure = signal("");
const running = signal<RunInfo | null>(null);
/** The configuration the Rerun button restarts. */
const lastStarted = signal<RunConfig | null>(null);
const lines = signal<readonly { key: number; kind: OutputChunk["kind"]; text: string }[]>([]);
/** The reference's `executeOpen`: whether the Execute Maven Goal popup shows. */
const executeOpen = signal(false);
/** The popup's typed command line, and the project it runs in. */
const executeLine = signal("");
const executeProject = signal<string | null>(null);
/** The popup's active completion row, -1 while none is chosen. */
const executeActive = signal(-1);
const EXECUTE_MAX_ROWS = 200;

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
    modelSignal()?.profiles ?? [],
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

/**
 * Runs a typed line as the reference's `executeBuildLine` does
 * (runAnything.ts:102): its goals in the chosen project (the first one
 * without a choice), shaped by `mavenArgs` with the toggles and profile
 * choices, and recorded in the history under the reference's own key.
 * Returns false when there is nothing to run.
 */
function executeBuildLine(text: string): boolean {
  const m = model();
  if (!m) return false;
  const wanted = executeProject() ?? m.projects[0]?.pom ?? null;
  const project = m.projects.find((p) => p.pom === wanted) ?? m.projects[0];
  const goals = parseGoalLine(text);
  if (!project || !goals.length) return false;
  void start(goalConfig(project, goals));
  void pushHistory("maven", text.replace(new RegExp(MAVEN_COMMAND.source, "i"), "").trim());
  return true;
}

/** The popup's completions for the typed line: the reference's `goalCompletions`, capped as its popup does. */
const executeCompletions = computed(() => {
  const m = model();
  const wanted = executeProject() ?? m?.projects[0]?.pom ?? null;
  const project = m?.projects.find((p) => p.pom === wanted) ?? m?.projects[0] ?? null;
  return goalCompletions(executeLine(), project?.plugins ?? [], readHistory("maven")).slice(0, EXECUTE_MAX_ROWS);
});

/** The popup's rows: "Recent" then "Maven Goals" sections, the reference's own layout. */
const executeRows = computed(() => popupRows("maven", executeCompletions()));

/** The first completion row, for keyboard moves that skip section headers. */
const firstCompletionIndex = () => executeRows().findIndex((row) => row.kind === "completion");

/** Runs `line` and closes the popup, as the reference's `execute` does. */
function executeAcceptLine(line: string) {
  const text = line.trim();
  if (text && executeBuildLine(text)) {
    executeOpen.set(false);
    executeLine.set("");
    executeActive.set(-1);
  }
}

/** Puts a completion into the input, as the reference's `accept`: a recent line verbatim, a goal with a space after. */
function executeAccept(row: PopupRow | undefined) {
  if (row?.kind !== "completion" || row.line === undefined) return;
  executeLine.set(row.detail === "recent" ? row.line : `${row.line} `);
  executeActive.set(-1);
}

/** The popup the reference's `maven.executeGoal` opens (ExecutePopup.tsx): the command line and its completions. */
function ExecutePopup() {
  const m = model();
  const projects = (m?.projects ?? []).map((p) => ({ value: p.pom, title: p.displayName }));
  const active = executeActive();
  const selectedRow = active >= 0 ? executeRows()[active] : undefined;
  const selectedLine = selectedRow?.kind === "completion" ? selectedRow.line : null;
  return (
    <Overlay
      anchor={{ x: 600, y: 72 }}
      placement="bottom"
      align="start"
      margin={8}
      onCancel={() => executeOpen.set(false)}
      onPressOutside={() => executeOpen.set(false)}
    >
      <View
        class="rounded-md border border-border bg-popover"
        style={{ width: 460 }}
        accessibilityLabel="Execute Maven Goal"
      >
        <View class="flex-row items-center gap-2 px-2 py-1">
          {/* The popup header row: fs-small 12px, title fg-strong
               (BuildTools.module.css:150-168). */}
          <Text class="text-[12px] font-semibold text-fg">Execute Maven Goal</Text>
          <Text class="text-[12px] text-fg-muted">Tab to complete, Enter to run</Text>
        </View>
        <View class="flex-row items-center gap-1 px-2">
          {/* The `mvn` prefix: fs-ui 13px fg-strong (BuildTools.module.css:176-180). */}
          <Text class="text-[13px] text-fg-strong">mvn</Text>
          <Input
            value={executeLine()}
            placeholder="clean install -DskipTests"
            accessibilityLabel="Maven command line"
            onChange={(e) => {
              executeLine.set(e.value);
              executeActive.set(-1);
            }}
            onKeyPress={(e) => {
              const rows = executeRows();
              if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                const step = e.key === "ArrowDown" ? 1 : -1;
                const from = active >= 0 ? active : firstCompletionIndex();
                let next = from;
                for (let i = 0; i < rows.length; i++) {
                  next = (next + step + rows.length) % rows.length;
                  if (rows[next]?.kind === "completion") break;
                }
                if (rows[next]?.kind === "completion") executeActive.set(next);
              } else if (e.key === "Tab") {
                executeAccept(rows[active >= 0 ? active : firstCompletionIndex()]);
              } else if (e.key === "Enter") {
                executeAcceptLine(selectedLine ?? executeLine());
              }
            }}
            class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[13px] text-fg"
          />
        </View>
        <List
          each={executeRows()}
          keyExtractor={(row) => row.key}
          estimatedItemSize={metrics.row}
          style={{ maxHeight: 240 }}
          accessibilityLabel="Completions"
          empty={
            <View class="px-2 py-1">
              <Text class="text-[12px] text-fg-subtle">{executeLine().trim() ? "No completions" : "Type a goal"}</Text>
            </View>
          }
        >
          {(row) => {
            const r = row();
            const chosen = executeRows()[active] === r;
            if (r.kind === "section")
              return (
                <View class="px-2 py-0.5">
                  {/* Completion sections: fs-small 12px fg-subtle
                       (BuildTools.module.css:214-221). */}
                  <Text class="text-[12px] font-semibold text-fg-subtle">{r.label}</Text>
                </View>
              );
            return (
              <Button
                accessibilityLabel={`${r.label}${r.detail && r.detail !== "recent" && r.detail !== "phase" ? ` ${r.detail}` : ""}`}
                onPress={() => executeAcceptLine(r.line ?? "")}
                class={
                  "flex-row items-center gap-2 rounded-sm px-2 py-1" +
                  (chosen ? " bg-accent-soft" : " hover:bg-bg-tree-hover")
                }
              >
                {/* Completion rows: label fs-ui 13px, detail fs-small 12px fg-subtle
                     (BuildTools.module.css:222-253). */}
                <Text class="text-[13px] text-fg truncate flex-1">{r.label}</Text>
                <If when={!!r.detail && r.detail !== "recent" && r.detail !== "phase"}>
                  <Text class="text-[12px] text-fg-subtle truncate">{r.detail ?? ""}</Text>
                </If>
              </Button>
            );
          }}
        </List>
        <View class="flex-row items-center gap-2 px-2 py-1 border-t border-border">
          {/* The popup footer: fs-small 12px fg-subtle (BuildTools.module.css:254-259). */}
          <Text class="text-[12px] text-fg-subtle">Project:</Text>
          <Select
            items={projects}
            value={executeProject() ?? projects[0]?.value ?? null}
            onChange={(e) => executeProject.set(e.value)}
            accessibilityLabel="Project to run in"
            class="flex-1"
          />
        </View>
      </View>
    </Overlay>
  );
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
      { tool: "maven", request: id, offline: false, profiles: activeProfiles(), buildDir: null },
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

/**
 * Unlinks a project as the reference's `unlinkProjects` does (store.ts:385):
 * its own confirm, then the pom moves from
 * `languages.java.maven.linkedProjects` to `unlinkedProjects` over
 * `settings_set` and the model reloads. The reference's skipped-pom list
 * (its banner's Skip) is its own localStorage state, so it is not faked here.
 */
async function unlinkProject(project: MavenProject) {
  const message = project.aggregated
    ? "Remove this module and its submodules from Maven? The Java language server stops importing them, so they no longer use memory. Files will remain in the Project view; add the pom.xml again to restore them."
    : "Remove this project and its modules from Maven? Files will remain in the Project view.";
  const result = await AlertDialog.show({
    title: "Unlink Maven projects?",
    description: message,
    actions: [
      { id: "unlink", label: "Unlink", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (result.action !== "unlink") return;
  try {
    const tree = await call(invoke<Record<string, unknown>>("settings_get", { scope: "project" }));
    const maven = field(field(tree, "languages"), "java")?.maven as
      | { unlinkedProjects?: string[]; linkedProjects?: string[] }
      | undefined;
    const unlinked = [...(maven?.unlinkedProjects ?? []).filter((p) => p !== project.pom), project.pom];
    await call(
      invoke("settings_set", {
        scope: "project",
        key: "languages.java.maven.unlinkedProjects",
        value: JSON.stringify(unlinked),
      }),
    );
    load();
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Reads one record field without assuming the tree's shape. */
function field(value: unknown, key: string): Record<string, unknown> | undefined {
  return typeof value === "object" && value !== null
    ? ((value as Record<string, unknown>)[key] as Record<string, unknown> | undefined)
    : undefined;
}

/** A project row's context menu, the reference's own entries (BuildToolView.tsx:484-506). */
async function rowContextMenu(node: Node, e: { pagePosition: { x: number; y: number } }) {
  if (node.kind !== "project") return;
  const picked = await showContextMenu<string>({
    x: e.pagePosition.x,
    y: e.pagePosition.y,
    items: [
      { kind: "item", value: "open", label: "Open pom.xml" },
      { kind: "item", value: "reload", label: "Reload All Maven Projects" },
      { kind: "item", value: "execute", label: "Execute Maven Goal…" },
      { kind: "item", value: "unlink", label: "Unlink Maven Projects" },
    ] as never,
  });
  if (picked === "open") {
    const pom = node.project.pom;
    void openFile(/^(?:[A-Za-z]:[\\/]|\/)/.test(pom) ? pom : [projectRoot() ?? "", pom].filter(Boolean).join("/"));
  } else if (picked === "reload") void reload();
  else if (picked === "execute") executeOpen.set(true);
  else if (picked === "unlink") void unlinkProject(node.project);
}

/**
 * The profile choices as a sync's `profiles` list: one `-P` entry per
 * explicit choice (the reference's `profilesList`), all workspace members'
 * profiles with their choices.
 */
function activeProfiles(): string[] {
  const m = modelSignal();
  if (!m) return [];
  return profilesList(m.profiles, buildToolSettings().maven.profiles);
}

/** The reference's `PROFILE_RELOAD_DELAY_MS` (store.ts:167): a rapid toggle runs one sync. */
const PROFILE_RELOAD_DELAY_MS = 800;
let profileReloadTimer: ReturnType<typeof setTimeout> | null = null;

/**
 * A profile choice's debounced reload (the reference's `scheduleMavenReload`,
 * store.ts:181-192): the language server resolves the project with the
 * profiles of the last sync, so a new choice re-imports it.
 */
function scheduleProfileReload() {
  if (profileReloadTimer !== null) clearTimeout(profileReloadTimer);
  profileReloadTimer = setTimeout(() => {
    profileReloadTimer = null;
    void reload();
  }, PROFILE_RELOAD_DELAY_MS);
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
        .map((profile) => ({ kind: "profile", key: `mvn:profile:${profileKey(profile)}`, profile }));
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
  const profile = node.kind === "profile" ? node : null;
  const profileRow = profile ? profileState(profile.profile, buildToolSettings().maven.profiles) : null;
  return (
    <View
      class="flex-row items-center gap-1"
      style={{ height: metrics.row, paddingLeft: 8 + props.row.depth * 12 }}
      onContextMenu={(e) => {
        void rowContextMenu(node, e);
      }}
    >
      {profileRow ? (
        <Checkbox
          // The reference's own three states: checked for default and
          // enabled, unchecked for disabled and off, the default dimmed
          // (styles.profileDefault) so it reads as Maven's own doing, not the
          // user's choice.
          checked={profileRow === "default" || profileRow === "enabled"}
          accessibilityLabel={profile ? `Toggle profile ${profile.profile.id}` : "Toggle profile"}
          onChange={() => {
            if (profile) toggleProfile(profile);
          }}
        >
          {/* Profile rows are tree rows: fs-ui 13px, the implicit profile muted
               (Tree.module.css:303; BuildTools.module.css:85-99). */}
          <Text
            class={profileRow === "default" ? "text-[13px] text-fg-muted truncate" : "text-[13px] text-fg truncate"}
          >
            {profile ? profile.profile.id : ""}
          </Text>
        </Checkbox>
      ) : (
        <>
          {kids ? <Chevron open={open} /> : <View class="w-[10px]" />}
          {/* Tree rows: label fs-ui 13px fg, detail 12px fg-subtle
               (BuildTools.module.css:85-108; Tree.module.css:303). */}
          <Text class="text-[13px] truncate text-fg">{props.row.label}</Text>
          <If when={detailText}>
            <Text class="text-[12px] text-fg-subtle">{detailText}</Text>
          </If>
        </>
      )}
    </View>
  );
}

/** Cycles a profile's choice as IDEA's Toggle Profile does, then schedules the reload. */
function toggleProfile(node: Extract<Node, { kind: "profile" }>) {
  setProfile(node.profile, nextProfileChoice(node.profile, buildToolSettings().maven.profiles));
  scheduleProfileReload();
}

function LineView(props: { line: { kind: OutputChunk["kind"]; text: string } }) {
  const line = props.line;
  const color = line.kind === "stderr" ? "text-danger" : line.kind === "system" ? "text-fg-secondary" : "text-fg";
  return (
    <View class="px-1" style={{ minHeight: metrics.row }}>
      {/* Console lines: the reference's console font, --fs-code 13px mono
           (consoleFont.ts:24,38; fonts.ts:357). */}
      <Text class={`text-[13px] ${color}`} style={{ fontFamily: "var(--font-mono)" }}>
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
    void loadHistory("maven");
    const off = onEvent("runExited", (event) => {
      const e = event as RunExitedEvent;
      if (running()?.id !== e.run) return;
      running.set(null);
    });
    return off;
  });
  // The reference's stale banner (BuildToolView.tsx:313-327): only a model a
  // sync imported can be stale; the static POM parse is what it is.
  const stale = () => {
    const m = model();
    return !!m && m.stale && m.syncedAt !== null;
  };
  return (
    <View class="flex-1">
      <If when={stale()}>
        {/* The stale banner: fs-small 12px fg-secondary, small ghost buttons
             (BuildTools.module.css:29-44; Button.module.css:55-66). */}
        <View class="flex-row items-center gap-2 px-2 py-1 border-b border-border bg-bg-hover">
          <Text class="text-[12px] text-fg-secondary flex-1 truncate">Build files changed since the last reload</Text>
          <Button
            accessibilityLabel="Load Maven Changes"
            disabled={syncing()}
            onPress={() => void reload()}
            class="px-2 py-0.5 rounded-md hover:bg-bg-control"
          >
            <Text class="text-[13px] text-fg-secondary">Load Maven Changes</Text>
          </Button>
        </View>
      </If>
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[12px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <View class="flex-1">
        <If when={!!model()} else={<Text class="p-2 text-[13px] text-fg-muted">No Maven project</Text>}>
          <Tree
            class="flex-1"
            items={items()}
            expanded={expandedIds()}
            selected={selected()}
            onSelectedChange={(e) => selected.set(e.selected)}
            onExpandedChange={(e) => expanded.set(Object.fromEntries(e.expanded.map((key) => [key, true])))}
            // The reference's `activate`: a profile toggles its choice
            // (BuildToolView.tsx:459-462), a phase, a goal or a run
            // configuration runs; every other node only opened its level.
            onAction={(e) => {
              const node = nodeOf(e.id);
              if (!node) return;
              if (node.kind === "profile") toggleProfile(node);
              else if (node.kind === "phase") void start(goalConfig(node.project, [node.phase]));
              else if (node.kind === "goal")
                void start(goalConfig(node.project, [`${node.plugin.prefix}:${node.goal}`]));
              else if (node.kind === "run") void start(node.config);
            }}
            accessibilityLabel="Maven"
            itemClass="rounded-sm hover:bg-bg-tree-hover selected:bg-bg-tree-selected"
            renderItem={(row) => <RowView row={row} />}
            empty={<Text class="p-2 text-[13px] text-fg-muted">Loading…</Text>}
          />
        </If>
      </View>
      <View
        style={{ height: metrics.toolwindowHeader }}
        class="flex-row items-center gap-2 px-2 border-t border-border"
      >
        {/* Status line: fs-ui 13px fg-muted. */}
        <Text class="text-[13px] text-fg-muted truncate flex-1">
          {running() ? running()?.name : "Double-press a phase, goal or run configuration to run it"}
        </Text>
        {/*
         * The reference's build toolbar: 20x20 `IconButton size="small"`s with
         * 16px glyphs (BuildToolView.tsx:188-198,281-306): Reload (`refresh`),
         * the Offline / Skip Tests toggles (`build-offline`, `skip-tests`) and
         * expand/collapse all. Execute Goal is the popup the reference's
         * `maven.executeGoal` opens. Profile toggles and Analyze Dependencies
         * are their own views.
         */}
        <ToolWindowIconButton
          label="Execute Maven Goal…"
          icon={runIcon}
          disabled={!model()}
          onPress={() => executeOpen.set(!executeOpen())}
        />
        <ToolWindowIconButton
          label="Toggle Offline Mode"
          icon={toggleOfflineModeIcon}
          pressed={mavenOptions().offline}
          onPress={() => toggleMavenOffline()}
        />
        <ToolWindowIconButton
          label="Toggle 'Skip Tests' Mode"
          icon={skipTestsIcon}
          pressed={mavenOptions().skipTests}
          onPress={() => toggleMavenSkipTests()}
        />
        <ToolWindowIconButton
          label={syncing() ? "Syncing…" : "Reload"}
          icon={refreshIcon}
          disabled={syncing() || !model()}
          onPress={() => void reload()}
        />
        <ToolWindowIconButton
          label="Expand All"
          icon={expandAllIcon}
          disabled={!model()}
          onPress={() => setAllExpanded(true)}
        />
        <ToolWindowIconButton
          label="Collapse All"
          icon={collapseAllIcon}
          disabled={!model()}
          onPress={() => setAllExpanded(false)}
        />
        <If
          when={!!running()}
          else={
            <ToolWindowIconButton
              label="Rerun"
              icon={runIcon}
              disabled={!lastStarted()}
              onPress={() => void start(lastStarted()!)}
            />
          }
        >
          <ToolWindowIconButton label="Stop" icon={stopIcon} onPress={() => void stop()} />
        </If>
      </View>
      <List
        each={lines()}
        keyExtractor={(line) => String(line.key)}
        estimatedItemSize={metrics.row}
        initialScrollAtEnd
        /* The reference's sync log console: 40% height, 96px floor
           (BuildTools.module.css:60-64). */
        style={{ height: "40%", minHeight: 96 }}
        class="bg-bg-editor"
        contentClass="p-1"
        accessibilityLabel="Maven console"
        empty={
          <View class="flex-1 items-center justify-center">
            <Text class="text-[13px] text-fg-muted">Maven output appears here</Text>
          </View>
        }
      >
        {(line) => <LineView line={line()} />}
      </List>
      <If when={executeOpen()}>
        <ExecutePopup />
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "maven",
  render: () => <MavenPanel />,
};
