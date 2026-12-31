/**
 * The sbt tool window: each build's projects with their tasks and the build's
 * sbt run configurations, ported from the desktop `build-tools` feature's
 * SbtView.
 *
 * The tree comes from `build_model`'s `sbt` list: each build's root project
 * with Tasks (the basic tasks), Dependencies (what the last sync resolved)
 * and the sbt run configurations `run_configs` lists for the build, then the
 * build's other projects. Double-pressing a task starts it through `run_start`
 * as the sbt run configuration of that task, streamed over the shared socket;
 * `run_stop` ends it. Reload runs `sbt_sync` (the sbt report task of every
 * build), whose `on_progress` channel carries the sync's progress lines, and
 * the Sync Output strip keeps them (the reference's `useSyncLog`, capped at
 * its 10 000 lines) behind Show Output / Hide Output with Copy.
 *
 * A project row's context menu is the reference SbtView's own
 * (SbtView.tsx:106-130): Run for a task, Create Run Configuration for a task
 * (saved over `run_save_configs` as the reference's `run.createConfig` does),
 * Open build.sbt on the build's root project, Unlink with the reference's own
 * confirm (outside-root builds keep their files on disk) over
 * `sbt_unlink_projects`, and Reload. Link sbt Projects joins the toolbar over
 * `sbt_link_projects` (the picker browses the tree; nsh has no OS file
 * dialog), and sbt Settings opens Settings on the sbt page the backend's
 * settings tree carries (`languages.sbt`, the reference's build.sbt page).
 *
 * Not ported, deliberately rather than faked: the per-project test tasks a
 * sync reports (`SbtProject.testTasks`). The reference never draws them
 * either: its only `testTasks` consumers are Gradle's
 * (`gradleModuleTests.ts`, `androidVariantRun.ts`), so the wire field exists
 * and nothing on either side renders it. sbt has no offline / skip-tests
 * toggles in the reference, so none are faked here.
 */
import { computed, effect, signal, Clipboard, List, Text, View } from "nsh";
import { AlertDialog, Button, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent } from "../platform/ipc";
import { linkSbtBuilds, sbtUnlinkMessage, unlinkSbtBuild } from "./buildToolLinkage";
import { buildTreeItems } from "./buildToolTreeItems";
import { ToolWindowIconButton } from "./toolWindowChrome";
import expandAllIcon from "../../assets/icons/expandAll.svg";
import collapseAllIcon from "../../assets/icons/collapseAll.svg";
import refreshIcon from "../../assets/icons/refresh.svg";
import plusIcon from "../../assets/icons/plus.svg";
import stopIcon from "../../assets/icons/action.stop.svg";
import runIcon from "../../assets/icons/run.svg";
import settingsIcon from "../../assets/icons/settings.svg";
import { showContextMenu } from "../ui/contextMenu";
import { notify } from "../platform/notifications";
import { openRunConfigEditor } from "../ui/runConfigDialog";
import { openSettings } from "../ui/settingsDialog";
import { openFile } from "../editor/EditorArea";
import { configs as runConfigs, reloadConfigs } from "./run";
import { projectRoot } from "./projectRoot";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type SbtDependency = {
  group: string;
  name: string;
  version: string;
};

type SbtProject = {
  id: string;
  dir: string;
  root: boolean;
  dependencies?: SbtDependency[];
  testTasks?: { path: string; sourceFolders: string[] }[] | null;
};

type SbtBuild = {
  /** Folder of `build.sbt`, relative to the project root (`""` for the root itself). */
  dir: string;
  command: string;
  version: string | null;
  projects: SbtProject[];
  syncedAt?: number | null;
  stale?: boolean;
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

type SyncProgress = { message: string; fraction: number | null; line: string | null };
type RunInfo = { id: number; name: string; running: boolean };
type OutputChunk = { kind: "stdout" | "stderr" | "system"; text: string };
type RunExitedEvent = { type: "runExited"; run: number; code: number | null };

/** The tasks listed for every project (the desktop view's default list). */
const SBT_TASKS = ["compile", "test", "run", "clean", "package", "doc", "update", "publishLocal"];

type Node =
  | { kind: "project"; key: string; build: SbtBuild; project: SbtProject }
  | { kind: "tasks"; key: string; build: SbtBuild; project: SbtProject }
  | { kind: "task"; key: string; build: SbtBuild; project: SbtProject; task: string }
  | { kind: "deps"; key: string; build: SbtBuild; project: SbtProject }
  | { kind: "dep"; key: string; dependency: SbtDependency }
  | { kind: "runs"; key: string; configs: RunConfig[] }
  | { kind: "run"; key: string; config: RunConfig };

const builds = signal<SbtBuild[] | null>(null);
const configs = signal<readonly RunConfig[]>([]);
const expanded = signal<Record<string, boolean>>({});
const selected = signal<string | null>(null);
const failure = signal("");
const running = signal<RunInfo | null>(null);
/** The configuration the Rerun button restarts. */
const lastStarted = signal<RunConfig | null>(null);
const lines = signal<readonly { key: number; kind: OutputChunk["kind"]; text: string }[]>([]);
const syncing = signal(false);
/** The last `sbt_sync` progress line. */
const syncLine = signal("");
/** The sync's whole output, the reference's `useSyncLog` capped at its 10 000 lines; null until a sync ran. */
const syncLog = signal<{ lines: readonly string[]; dropped: number } | null>(null);
/** Whether the Sync Output strip is expanded, as the reference's `open[tool]`. */
const syncLogOpen = signal(false);
const MAX_SYNC_LOG_LINES = 10_000;

let nextKey = 1;
/** Partial line per stream, kept until its closing newline arrives. */
const pending = new Map<OutputChunk["kind"], string>();
const MAX_LINES = 4000;

function projectKey(build: SbtBuild, project: SbtProject): string {
  return `sbt:${JSON.stringify([build.dir, project.id])}`;
}

const normalizeDir = (cwd: string | null | undefined) =>
  (cwd ?? "")
    .replace(/\\/g, "/")
    .replace(/^\.\/?/, "")
    .replace(/\/+$/, "");

/** The sbt run configurations started in `build`'s folder. */
function buildRuns(build: SbtBuild, all: readonly RunConfig[]): RunConfig[] {
  return all.filter((c) => c.kind === "sbt" && normalizeDir(c.cwd) === normalizeDir(build.dir));
}

/** The command line argument running `task` in `project`: unscoped on the root project. */
function taskArg(project: SbtProject, task: string): string {
  return project.root ? task : `${project.id}/${task}`;
}

/** A configuration running `tasks` of `project` in one sbt invocation. */
function taskConfig(build: SbtBuild, project: SbtProject, tasks: readonly string[]): RunConfig {
  return {
    id: `sbt:task:${JSON.stringify([build.dir, project.id])}:${tasks.join(" ")}`,
    name: `${project.id} [${tasks.join(",")}]`,
    kind: "sbt",
    command: build.command,
    args: tasks.map((t) => taskArg(project, t)),
    cwd: build.dir || null,
    env: {},
    detected: false,
    isTest: tasks.some((t) => t === "test"),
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

/** Reload: `sbt_sync` over every build, its progress line shown as it arrives. */
async function sync() {
  if (syncing()) return;
  syncing.set(true);
  failure.set("");
  syncLine.set("");
  const kept: string[] = [];
  let dropped = 0;
  const request = nextRequestId();
  const result = await invokeStream<{ sbt: SbtBuild[] | null }>("sbt_sync", { request }, "onProgress", (raw) => {
    const p = raw as SyncProgress;
    const line =
      p?.line ?? (p?.message ? p.message + (p.fraction != null ? ` ${Math.round(p.fraction * 100)}%` : "") : null);
    if (line) {
      syncLine.set(line);
      // The reference's SyncBuffer: whole lines, oldest dropped past the cap.
      kept.push(line);
      if (kept.length > MAX_SYNC_LOG_LINES) {
        kept.shift();
        dropped++;
      }
    }
  });
  syncing.set(false);
  // The reference's sync status is transient: the banner shows it only
  // while syncing (BuildToolView.tsx:334), so the line must not persist here.
  syncLine.set("");
  if (result.status === "error") failure.set(result.error.message);
  else builds.set(result.data.sbt ?? []);
  syncLog.set({ lines: [...kept], dropped });
}

/** The build.sbt path of a root project, absolute only when the build folder is. */
function buildSbtPath(build: SbtBuild): string {
  const dir = build.dir;
  if (/^(?:[A-Za-z]:[\\/]|\/)/.test(dir)) return `${dir}/build.sbt`;
  const root = projectRoot() ?? "";
  return [root, dir, "build.sbt"].filter(Boolean).join("/");
}

/**
 * The reference's `createRunConfig` (store.ts:1153): a task's configuration
 * saved as the user's own over `run_save_configs`, then the list reloaded.
 */
async function createRunConfig(config: RunConfig) {
  const existing = runConfigs().filter((c) => !c.detected);
  if (!existing.some((c) => c.id === config.id)) {
    await call(
      invoke("run_save_configs", {
        configs: [...existing, { ...config, detected: false }],
        removedDetectedIds: [],
      }),
    );
    await reloadConfigs();
    configs.set([...runConfigs()]);
  }
  void openRunConfigEditor(config.id);
}

/** Unlinks a build with the reference's own confirm, then reloads the model. */
async function unlinkBuild(build: SbtBuild) {
  const message = sbtUnlinkMessage(build.dir);
  const result = await AlertDialog.show({
    title: message.title,
    description: message.message,
    actions: [
      { id: "unlink", label: message.ok, role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (result.action !== "unlink") return;
  try {
    const model = await unlinkSbtBuild(build.dir || "");
    builds.set((model as { sbt?: SbtBuild[] }).sbt ?? []);
    notify({ text: `Unlinked ${build.dir || "the sbt project"}` });
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** A row's context menu, the reference SbtView's own entries (SbtView.tsx:106-130). */
async function rowContextMenu(node: Node, e: { pagePosition: { x: number; y: number } }) {
  const items: Array<{ kind: "separator" } | { kind?: "item"; value: string; label: string }> = [];
  const config =
    node.kind === "task" ? taskConfig(node.build, node.project, [node.task]) : node.kind === "run" ? node.config : null;
  if (config) {
    items.push({ kind: "item", value: "run", label: `Run '${config.name}'` });
    if (node.kind === "task") items.push({ kind: "item", value: "create", label: "Create Run Configuration…" });
  }
  if (node.kind === "project" && node.project.root) {
    items.push({ kind: "separator" });
    items.push({ kind: "item", value: "open", label: "Open build.sbt" });
    items.push({ kind: "item", value: "unlink", label: "Unlink sbt Project" });
  }
  if (node.kind === "project") items.push({ kind: "item", value: "reload", label: "Reload sbt Projects" });
  if (!items.length) return;
  const picked = await showContextMenu<string>({
    x: e.pagePosition.x,
    y: e.pagePosition.y,
    items: items as never,
  });
  if (picked === "run" && config) void start(config);
  else if (picked === "create" && node.kind === "task")
    void createRunConfig(taskConfig(node.build, node.project, [node.task]));
  else if (picked === "open" && node.kind === "project") void openFile(buildSbtPath(node.build));
  else if (picked === "unlink" && node.kind === "project") void unlinkBuild(node.build);
  else if (picked === "reload") void sync();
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

function load() {
  failure.set("");
  void call(invoke<{ sbt: SbtBuild[] | null }>("build_model"))
    .then((m) => builds.set(m.sbt ?? []))
    .catch((e) => failure.set(e instanceof Error ? e.message : String(e)));
  void call(invoke<RunConfig[]>("run_configs"))
    .then((list) => configs.set(list))
    .catch(() => {});
}

function roots(): Node[] {
  const all = builds();
  if (!all) return [];
  const out: Node[] = [];
  for (const build of all) {
    const root = build.projects.find((p) => p.root);
    if (root) out.push({ kind: "project", key: projectKey(build, root), build, project: root });
  }
  return out;
}

function children(node: Node): Node[] | null {
  switch (node.kind) {
    case "project": {
      const { build, project } = node;
      const key = projectKey(build, project);
      const out: Node[] = [{ kind: "tasks", key: `${key}:tasks`, build, project }];
      if (project.dependencies?.length) out.push({ kind: "deps", key: `${key}:deps`, build, project });
      if (!project.root) return out;
      const runs = buildRuns(build, configs());
      if (runs.length) out.push({ kind: "runs", key: `${key}:runs`, configs: runs });
      for (const p of build.projects)
        if (!p.root) out.push({ kind: "project", key: projectKey(build, p), build, project: p });
      return out;
    }
    case "tasks":
      return SBT_TASKS.map((task) => ({
        kind: "task",
        key: `${node.key}:${task}`,
        build: node.build,
        project: node.project,
        task,
      }));
    case "deps":
      return (node.project.dependencies ?? []).map((dependency, i) => ({
        kind: "dep",
        key: `${node.key}:${dependency.group}:${dependency.name}:${i}`,
        dependency,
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
      return node.project.id;
    case "tasks":
      return "Tasks";
    case "task":
      return node.task;
    case "deps":
      return "Dependencies";
    case "dep":
      return `${node.dependency.group}:${node.dependency.name}:${node.dependency.version}`;
    case "runs":
      return "Run Configurations";
    case "run":
      return node.config.name;
  }
}

function detail(node: Node): string | null {
  if (node.kind === "project" && node.project.root && node.build.version) return `sbt ${node.build.version}`;
  return null;
}

/** The tree's items: the roots, each expanded node's children nested under it. */
const items = computed((): TreeItem[] => buildTreeItems(roots(), children, (n) => n.key, label));

/** The expanded keys the Tree is shown, from the same record the panel keeps. */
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
  const detailText = detail(node);
  return (
    <View
      class="flex-row items-center gap-1"
      style={{ height: metrics.row, paddingLeft: 8 + props.row.depth * 12 }}
      onContextMenu={(e) => {
        void rowContextMenu(node, e);
      }}
    >
      {kids ? <Chevron open={open} /> : <View class="w-[10px]" />}
      {/* Tree rows: label fs-ui 13px fg, detail 12px fg-subtle
           (BuildTools.module.css:85-108; Tree.module.css:303). */}
      <Text class="text-[13px] truncate text-fg">{props.row.label}</Text>
      <If when={detailText}>
        <Text class="text-[12px] text-fg-subtle">{detailText}</Text>
      </If>
    </View>
  );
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

function SbtPanel() {
  effect(() => {
    load();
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
          <Text class="text-[12px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <View class="flex-1">
        <If when={builds() !== null} else={<Text class="p-2 text-[13px] text-fg-muted">No sbt projects</Text>}>
          <Tree
            class="flex-1"
            items={items()}
            expanded={expandedIds()}
            selected={selected()}
            onSelectedChange={(e) => selected.set(e.selected)}
            onExpandedChange={(e) => expanded.set(Object.fromEntries(e.expanded.map((key) => [key, true])))}
            // The reference's activation: a task or a run configuration runs on
            // activation; every other node only opened its level.
            onAction={(e) => {
              const node = nodeOf(e.id);
              if (!node) return;
              if (node.kind === "task") void start(taskConfig(node.build, node.project, [node.task]));
              else if (node.kind === "run") void start(node.config);
            }}
            accessibilityLabel="sbt"
            itemClass="rounded-sm hover:bg-bg-tree-hover selected:bg-bg-tree-selected"
            renderItem={(row) => <RowView row={row} />}
            empty={<Text class="p-2 text-[13px] text-fg-muted">Loading…</Text>}
          />
        </If>
      </View>
      <If when={!!syncLog()}>
        <View class="border-t border-border">
          <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
            {/* The Sync Output banner: fs-small 12px fg-secondary, small ghost
                 buttons (BuildTools.module.css:29-44; SyncOutput.tsx:21-32). */}
            <Text class="text-[12px] text-fg-secondary flex-1">Sync Output</Text>
            <Button
              accessibilityLabel={syncLogOpen() ? "Hide Output" : "Show Output"}
              onPress={() => syncLogOpen.set(!syncLogOpen())}
              class="h-5 rounded-md hover:bg-bg-hover px-2"
            >
              <Text class="text-[13px] text-fg-secondary">{syncLogOpen() ? "Hide Output" : "Show Output"}</Text>
            </Button>
            <If when={syncLogOpen()}>
              <Button
                accessibilityLabel="Copy sync output"
                onPress={() => void Clipboard.writeText(syncLog()?.lines.join("\n") ?? "")}
                class="h-5 rounded-md hover:bg-bg-hover px-2"
              >
                <Text class="text-[13px] text-fg-secondary">Copy</Text>
              </Button>
            </If>
          </View>
          <If when={syncLogOpen() && (syncLog()?.dropped ?? 0) > 0}>
            <View class="px-2" style={{ minHeight: metrics.row }}>
              <Text class="text-[12px] text-fg-secondary truncate">
                {(syncLog()?.dropped ?? 0).toLocaleString()} earlier lines were discarded
              </Text>
            </View>
          </If>
          <If when={syncLogOpen()}>
            <List
              each={syncLog()?.lines ?? []}
              keyExtractor={(_, i) => String(i)}
              estimatedItemSize={metrics.row}
              style={{ maxHeight: 140, minHeight: metrics.row }}
              class="bg-bg-editor"
              contentClass="p-1"
              accessibilityLabel="Sync Output"
            >
              {(line) => (
                <View class="px-1" style={{ minHeight: metrics.row }}>
                  <Text class="text-[13px] text-fg-muted" style={{ fontFamily: "var(--font-mono)" }}>
                    {line() || " "}
                  </Text>
                </View>
              )}
            </List>
          </If>
        </View>
      </If>
      <View
        style={{ height: metrics.toolwindowHeader }}
        class="flex-row items-center gap-2 px-2 border-t border-border"
      >
        {/*
         * The reference's sbt toolbar: 20x20 `IconButton size="small"`s with
         * 16px glyphs (SbtView.tsx:134-151): Reload (`refresh`), Link
         * (`plus`), expand/collapse all and Settings.
         */}
        <ToolWindowIconButton
          label={syncing() ? "Syncing…" : "Reload"}
          icon={refreshIcon}
          disabled={syncing()}
          onPress={() => void sync()}
        />
        <ToolWindowIconButton
          label="Link sbt Projects"
          icon={plusIcon}
          disabled={syncing()}
          onPress={() => void linkSbtBuilds().catch((e) => failure.set(e instanceof Error ? e.message : String(e)))}
        />
        <ToolWindowIconButton
          label="Expand All"
          icon={expandAllIcon}
          disabled={!builds()?.length}
          onPress={() => setAllExpanded(true)}
        />
        <ToolWindowIconButton
          label="Collapse All"
          icon={collapseAllIcon}
          disabled={!builds()?.length}
          onPress={() => setAllExpanded(false)}
        />
        <ToolWindowIconButton
          label="sbt Settings…"
          icon={settingsIcon}
          onPress={() => void openSettings("languages")}
        />
        {/* Status line: fs-ui 13px fg-muted. */}
        <Text class="text-[13px] text-fg-muted truncate flex-1">
          {running() ? running()?.name : syncLine() || "Double-press a task or run configuration to run it"}
        </Text>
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
        accessibilityLabel="sbt console"
        empty={
          <View class="flex-1 items-center justify-center">
            <Text class="text-[13px] text-fg-muted">sbt output appears here</Text>
          </View>
        }
      >
        {(line) => <LineView line={line()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "sbt",
  render: () => <SbtPanel />,
};
