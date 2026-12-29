/**
 * The Services tool window: the Docker connections of the project host, each
 * with its Compose projects and the Dev Containers / Containers / Images /
 * Networks / Volumes groups, ported from the desktop app's `services` feature.
 *
 * Every backend call here exists on the server wire (verified against
 * `ide-host/src/ops/docker.rs`): `docker_settings`, `docker_snapshot`,
 * `docker_container_op`, `docker_compose_op`, `docker_events`, `cancel_request`.
 * Snapshots stay live through a `docker events` stream while the daemon is up
 * and a 10 s poll while it is not, as the reference's `watch` does.
 *
 * Not ported, deliberately rather than faked: connection and registry editing
 * (`docker_save_settings`, `docker_set_registry_password`; a project host's
 * `docker.json` is the only way in), the detail pane (dashboards, logs,
 * processes, layers, inspect), context menus, destructive actions (Delete and
 * Compose Down need a confirm dialog this port has not built, so their buttons
 * are absent, not disabled), pull / push / prune, pause / unpause, terminal
 * exec into a container, jump-to-Compose-source, dev container limits, filter
 * persistence, and keyboard navigation. The reference's header tab strip is
 * absent too: its Database and HTTP Client service views are separate tool
 * windows here, so this window hosts Docker only and the reference's own rule
 * hides a strip below two views.
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type DockerEndpoint =
  | { kind: "default" }
  | { kind: "socket"; path: string }
  | { kind: "tcp"; host: string; tlsCertDir: string | null }
  | { kind: "context"; name: string }
  | { kind: "ssh"; config: string };

type DockerConnection = { id: string; name: string; endpoint: DockerEndpoint; disconnected?: boolean };

type DockerContainer = {
  id: string;
  name: string;
  image: string;
  state: string;
  status: string;
  composeProject: string | null;
  composeService: string | null;
  composeWorkingDir: string | null;
  composeFiles: string[];
  labels?: { [key: string]: string };
};

type DockerImage = { id: string; repository: string; tag: string; size: string; createdSince: string };

type DockerVolume = { name: string; driver: string };

type DockerNetwork = { id: string; name: string; driver: string };

type DockerSnapshot = {
  availability:
    | { kind: "ready"; clientVersion: string; serverVersion: string; context: string | null }
    | { kind: "notInstalled" }
    | { kind: "daemonDown"; message: string; context: string | null };
  containers: DockerContainer[];
  images: DockerImage[];
  volumes: DockerVolume[];
  networks: DockerNetwork[];
  errors: string[];
};

type Settings = { connections: DockerConnection[] };

type ConnState = { snapshot: DockerSnapshot | null; loading: boolean; error: string | null; disconnected?: boolean };

type GroupKind = "devContainers" | "containers" | "images" | "networks" | "volumes";

type Node =
  | { kind: "conn"; key: string; conn: DockerConnection; state: ConnState }
  | {
      kind: "compose";
      key: string;
      connId: string;
      endpoint: DockerEndpoint;
      project: string;
      containers: DockerContainer[];
    }
  | { kind: "group"; key: string; connId: string; group: GroupKind; count: number }
  | { kind: "container"; key: string; connId: string; endpoint: DockerEndpoint; container: DockerContainer }
  | { kind: "image"; key: string; image: DockerImage }
  | { kind: "volume"; key: string; volume: DockerVolume }
  | { kind: "network"; key: string; network: DockerNetwork }
  | { kind: "message"; key: string; text: string; error?: boolean };

type Row = { node: Node; depth: number };

const GROUPS: Array<[GroupKind, string]> = [
  ["devContainers", "Dev Containers"],
  ["containers", "Containers"],
  ["images", "Images"],
  ["networks", "Networks"],
  ["volumes", "Volumes"],
];

const settings = signal<Settings | null>(null);
const conns = signal<Record<string, ConnState>>({});
const showStopped = signal(true);
const showUntagged = signal(true);
const busy = signal<Record<string, string>>({});
const task = signal<{ title: string; line: string; request: number } | null>(null);
const expanded = signal<Record<string, boolean>>({});
const selected = signal<string | null>(null);

/** Monotonic request ids: the backend keys cancellation by them. */
let pollTimer: ReturnType<typeof setInterval> | undefined;
let watchers = 0;
const eventRequests = new Map<string, number>();
const debounces = new Map<string, ReturnType<typeof setTimeout>>();

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

const isRunning = (c: DockerContainer) => c.state === "running" || c.state === "restarting" || c.state === "paused";

const isDevContainer = (c: DockerContainer) =>
  !!c.labels &&
  ("devcontainer.local_folder" in c.labels ||
    "com.intellij.devcontainer.id" in c.labels ||
    "vsch.local.folder" in c.labels);

const isUntaggedImage = (i: DockerImage) =>
  (!i.repository || i.repository === "<none>") && (!i.tag || i.tag === "<none>");

const imageRef = (i: DockerImage) =>
  !i.repository || i.repository === "<none>"
    ? i.id.replace(/^sha256:/, "").slice(0, 12)
    : !i.tag || i.tag === "<none>"
      ? i.repository
      : `${i.repository}:${i.tag}`;

function connectionDetail(state: ConnState): string | null {
  if (state.disconnected) return "disconnected";
  const a = state.snapshot?.availability;
  if (!a) return state.error ?? (state.loading ? "connecting…" : null);
  if (a.kind === "notInstalled") return "docker not installed";
  if (a.kind === "daemonDown") return "not running";
  return a.context ?? null;
}

/** The Docker part of the tree, mirroring the reference's `dockerItems`/`childrenOf`. */
function childrenOf(node: Node): Node[] | undefined {
  switch (node.kind) {
    case "conn": {
      const snap = node.state.snapshot;
      if (!snap || snap.availability.kind !== "ready") return undefined;
      const projects = new Map<string, DockerContainer[]>();
      for (const c of snap.containers)
        if (c.composeProject) projects.set(c.composeProject, [...(projects.get(c.composeProject) ?? []), c]);
      const out: Node[] = [...projects.entries()]
        .filter(([, containers]) => showStopped() || containers.some(isRunning))
        .sort((a, b) => a[0].localeCompare(b[0]))
        .map(([project, containers]) => ({
          kind: "compose" as const,
          key: `${node.key}:compose:${project}`,
          connId: node.conn.id,
          endpoint: node.conn.endpoint,
          project,
          containers: [...containers].sort((a, b) =>
            (a.composeService ?? a.name).localeCompare(b.composeService ?? b.name),
          ),
        }));
      for (const [group] of GROUPS)
        out.push({
          kind: "group",
          key: `${node.key}:group:${group}`,
          connId: node.conn.id,
          group,
          count: groupCount(snap, group),
        });
      for (const error of snap.errors)
        out.push({ kind: "message", key: `${node.key}:error:${error}`, text: error, error: true });
      return out;
    }
    case "compose":
      return (showStopped() ? node.containers : node.containers.filter(isRunning)).map((c) => ({
        kind: "container" as const,
        key: `${node.key}:container:${c.id}`,
        connId: node.connId,
        endpoint: node.endpoint,
        container: c,
      }));
    case "group": {
      const snap = connState(node.connId).snapshot;
      if (!snap || snap.availability.kind !== "ready") return undefined;
      const containerNode = (c: DockerContainer): Node => ({
        kind: "container",
        key: `${node.key}:container:${c.id}`,
        connId: node.connId,
        endpoint: settings()?.connections.find((c2) => c2.id === node.connId)?.endpoint ?? { kind: "default" },
        container: c,
      });
      switch (node.group) {
        case "devContainers":
          return snap.containers
            .filter((c) => !c.composeProject && isDevContainer(c) && (showStopped() || isRunning(c)))
            .map(containerNode);
        case "containers":
          return snap.containers
            .filter((c) => !c.composeProject && !isDevContainer(c) && (showStopped() || isRunning(c)))
            .map(containerNode);
        case "images": {
          const seen = new Set<string>();
          return (showUntagged() ? snap.images : snap.images.filter((i) => !isUntaggedImage(i))).flatMap((image) => {
            const key = `${node.key}:image:${image.id}:${imageRef(image)}`;
            return seen.has(key) ? [] : (seen.add(key), [{ kind: "image" as const, key, image }]);
          });
        }
        case "volumes":
          return snap.volumes.map((volume) => ({
            kind: "volume" as const,
            key: `${node.key}:volume:${volume.name}`,
            volume,
          }));
        case "networks":
          return snap.networks.map((network) => ({
            kind: "network" as const,
            key: `${node.key}:network:${network.id}`,
            network,
          }));
      }
      return undefined;
    }
    default:
      return undefined;
  }
}

function groupCount(snap: DockerSnapshot, g: GroupKind): number {
  if (g === "devContainers")
    return snap.containers.filter((c) => !c.composeProject && isDevContainer(c) && (showStopped() || isRunning(c)))
      .length;
  if (g === "containers")
    return snap.containers.filter((c) => !c.composeProject && !isDevContainer(c) && (showStopped() || isRunning(c)))
      .length;
  if (g === "images")
    return showUntagged() ? snap.images.length : snap.images.filter((i) => !isUntaggedImage(i)).length;
  return g === "volumes" ? snap.volumes.length : snap.networks.length;
}

function connState(id: string): ConnState {
  return conns()[id] ?? { snapshot: null, loading: false, error: null };
}

function patchConn(id: string, patch: Partial<ConnState>) {
  conns.update((all) => ({ ...all, [id]: { ...connState(id), ...patch } }));
}

/** ---------------------------------------------------------------- Operations */

function refreshSoon(id: string) {
  clearTimeout(debounces.get(id));
  debounces.set(
    id,
    setTimeout(() => void refresh(id), 250),
  );
}

async function refresh(id: string) {
  const connection = settings()?.connections.find((c) => c.id === id);
  if (!connection || connState(id).disconnected) return;
  patchConn(id, { loading: true });
  try {
    const snapshot = await call(invoke<DockerSnapshot>("docker_snapshot", { endpoint: connection.endpoint }));
    if (!settings()?.connections.some((c) => c.id === id) || connState(id).disconnected) return;
    patchConn(id, { snapshot, error: null });
  } catch (e) {
    if (!connState(id).disconnected) patchConn(id, { error: msg(e) });
  } finally {
    patchConn(id, { loading: false });
    if (watchers > 0 && connState(id).snapshot?.availability.kind === "ready") startEvents(id);
  }
}

async function loadSettings() {
  try {
    const s = await call(invoke<Settings>("docker_settings"));
    const next: Record<string, ConnState> = {};
    for (const c of s.connections) next[c.id] = { ...connState(c.id), disconnected: c.disconnected };
    settings.set(s);
    conns.set(next);
  } catch (e) {
    settings.set({ connections: [] });
    patchConn("", { error: msg(e) });
  }
}

function startEvents(id: string) {
  if (eventRequests.has(id) || watchers === 0 || connState(id).disconnected) return;
  const connection = settings()?.connections.find((c) => c.id === id);
  if (!connection) return;
  const request = nextRequestId();
  eventRequests.set(id, request);
  void invokeStream("docker_events", { request, endpoint: connection.endpoint }, "onEvent", () => refreshSoon(id)).then(
    (result) => {
      if (eventRequests.get(id) !== request) return;
      eventRequests.delete(id);
      // The stream ended on its own (daemon stopped): the poll re-checks the state.
      if (watchers > 0) refreshSoon(id);
      if (result.status === "error") eventRequests.delete(id);
    },
  );
}

function stopEvents() {
  for (const request of eventRequests.values()) void call(invoke("cancel_request", { id: request })).catch(() => {});
  eventRequests.clear();
}

/** Start / stop / restart on the containers no other operation holds. */
async function containerOp(node: Extract<Node, { kind: "container" }>, op: "start" | "stop" | "restart") {
  const id = node.container.id;
  if (busy()[id]) return;
  busy.update((b) => ({ ...b, [id]: op }));
  try {
    await call(invoke("docker_container_op", { endpoint: node.endpoint, ids: [id], op }));
  } catch (e) {
    // A failed start/stop is the panel's to report: without this it became an
    // unhandled rejection and the row quietly snapped back with no reason.
    patchConn(node.connId, { error: msg(e) });
  } finally {
    busy.update((b) => {
      const next = { ...b };
      delete next[id];
      return next;
    });
    refreshSoon(node.connId);
  }
}

/** A Compose project operation, streamed into the banner as its output arrives. */
async function composeOp(node: Extract<Node, { kind: "compose" }>, op: "start" | "stop" | "restart") {
  if (task()) return;
  const request = nextRequestId();
  const first = node.containers[0];
  task.set({ title: `Docker-compose: ${node.project}`, line: "", request });
  try {
    const result = await invokeStream(
      "docker_compose_op",
      {
        request,
        endpoint: node.endpoint,
        project: node.project,
        files: first?.composeFiles ?? [],
        workingDir: first?.composeWorkingDir ?? null,
        op,
      },
      "onOutput",
      (line) => {
        if (typeof line === "string") task.update((t) => (t ? { ...t, line } : t));
      },
    );
    if (result.status === "error" && result.error.kind !== "cancelled")
      patchConn(node.connId, { error: result.error.message });
  } finally {
    task.set(null);
    refreshSoon(node.connId);
  }
}

function cancelTask() {
  const t = task();
  if (t) void call(invoke("cancel_request", { id: t.request })).catch(() => {});
}

/** -------------------------------------------------------------------- Rows */

const rows = computed<Row[]>(() => {
  const out: Row[] = [];
  const walk = (nodes: Node[], depth: number) => {
    for (const node of nodes) {
      out.push({ node, depth });
      if (expanded()[node.key]) {
        const kids = childrenOf(node);
        if (kids) walk(kids, depth + 1);
      }
    }
  };
  walk(
    (settings()?.connections ?? []).map((conn) => ({
      kind: "conn" as const,
      key: `docker:${conn.id}`,
      conn,
      state: connState(conn.id),
    })),
    0,
  );
  return out;
});

const nodeLabel = (node: Node): string => {
  switch (node.kind) {
    case "conn":
      return node.conn.name;
    case "group":
      return GROUPS.find(([g]) => g === node.group)![1];
    case "compose":
      return `Docker-compose: ${node.project}`;
    case "container":
      return node.container.composeService && node.container.composeProject
        ? node.container.composeService
        : node.container.name;
    case "image":
      return imageRef(node.image);
    case "volume":
      return node.volume.name;
    case "network":
      return node.network.name;
    case "message":
      return node.text;
  }
};

const nodeDetail = (node: Node): string | null => {
  switch (node.kind) {
    case "conn":
      return connectionDetail(node.state);
    case "group":
      return node.count ? String(node.count) : null;
    case "compose": {
      const up = node.containers.filter(isRunning).length;
      return `${up}/${node.containers.length} running`;
    }
    case "container":
      return `${node.container.status}${node.container.composeService ? ` · ${node.container.name}` : ` · ${node.container.image}`}`;
    case "image":
      return `${node.image.size} · ${node.image.createdSince}`;
    case "volume":
      return node.volume.driver;
    case "network":
      return node.network.driver;
    default:
      return null;
  }
};

const expandable = (node: Node): boolean => {
  if (node.kind === "conn" || node.kind === "group" || node.kind === "compose") return childrenOf(node) !== undefined;
  return false;
};

function toggle(node: Node) {
  expanded.update((e) => ({ ...e, [node.key]: !e[node.key] }));
}

function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function RowView(props: { row: Row }) {
  const { node, depth } = props.row;
  const isMessage = node.kind === "message";
  const dim =
    (node.kind === "conn" && node.state.snapshot?.availability.kind !== "ready") ||
    (node.kind === "container" && !isRunning(node.container));
  const canExpand = expandable(node);
  const containers: DockerContainer[] =
    node.kind === "container" ? [node.container] : node.kind === "compose" ? node.containers : [];
  const busyHere = () => containers.some((c) => !!busy()[c.id]);
  const running = () => containers.some(isRunning);
  const stopped = () => containers.some((c) => !isRunning(c));
  return (
    <View
      class={
        "flex-row items-center gap-1 rounded-sm px-2 hover:bg-bg-tree-hover " +
        (selected() === node.key && !isMessage ? "bg-bg-tree-selected" : "")
      }
      style={{ height: metrics.row, paddingLeft: 8 + depth * 12 }}
      onPress={() => {
        if (isMessage) return;
        selected.set(node.key);
        if (canExpand) toggle(node);
      }}
    >
      {canExpand ? <Chevron open={!!expanded()[node.key]} /> : <View class="w-[10px]" />}
      <If when={node.kind === "conn" && node.state.snapshot?.availability.kind === "ready"}>
        <View class="rounded-full bg-success" style={{ width: 6, height: 6 }} />
      </If>
      <Text
        class={
          "text-[12px] truncate " +
          (isMessage ? (node.error ? "text-danger" : "text-fg-muted") : dim ? "text-fg-secondary" : "text-fg")
        }
      >
        {nodeLabel(node)}
      </Text>
      <View class="flex-1" />
      <If when={!!nodeDetail(node)}>
        <Text class="text-[11px] text-fg-secondary truncate">{nodeDetail(node) ?? ""}</Text>
      </If>
      <If when={node.kind === "container" || node.kind === "compose"}>
        <View class="flex-row items-center gap-1">
          <Button
            accessibilityLabel={`Start ${nodeLabel(node)}`}
            disabled={busyHere() || !stopped()}
            onPress={() => {
              if (node.kind === "container") void containerOp(node, "start");
              else if (node.kind === "compose") void composeOp(node, "start");
            }}
            class="h-5 rounded-md bg-bg-control px-1"
          >
            <Text class="text-[11px] text-fg">Start</Text>
          </Button>
          <Button
            accessibilityLabel={`Stop ${nodeLabel(node)}`}
            disabled={busyHere() || !running()}
            onPress={() => {
              if (node.kind === "container") void containerOp(node, "stop");
              else if (node.kind === "compose") void composeOp(node, "stop");
            }}
            class="h-5 rounded-md bg-bg-control px-1"
          >
            <Text class="text-[11px] text-fg">Stop</Text>
          </Button>
          <Button
            accessibilityLabel={`Restart ${nodeLabel(node)}`}
            disabled={busyHere()}
            onPress={() => {
              if (node.kind === "container") void containerOp(node, "restart");
              else if (node.kind === "compose") void composeOp(node, "restart");
            }}
            class="h-5 rounded-md bg-bg-control px-1"
          >
            <Text class="text-[11px] text-fg">Restart</Text>
          </Button>
        </View>
      </If>
    </View>
  );
}

function EmptyTree() {
  return (
    <View class="flex-1 items-center justify-center px-4 gap-1">
      <Text class="text-[12px] text-fg-secondary text-center">No Docker connections</Text>
      <Text class="text-[11px] text-fg-muted text-center">
        Add one with the desktop app; this port has no connection dialog.
      </Text>
    </View>
  );
}

function ServicesPanel() {
  effect(() => {
    watchers++;
    void loadSettings().then(() => {
      for (const c of settings()?.connections ?? []) void refresh(c.id);
    });
    if (watchers === 1) {
      pollTimer = setInterval(() => {
        for (const c of settings()?.connections ?? []) {
          const state = connState(c.id);
          if (state.disconnected) continue;
          const ready = state.snapshot?.availability.kind === "ready";
          if (!ready || !eventRequests.has(c.id)) void refresh(c.id);
        }
      }, 10_000);
    }
    return () => {
      watchers--;
      if (watchers === 0) {
        clearInterval(pollTimer);
        stopEvents();
        cancelTask();
      }
    };
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button
          onPress={() => {
            for (const c of settings()?.connections ?? []) void refresh(c.id);
          }}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg">Refresh</Text>
        </Button>
        <Button
          accessibilityLabel="Stopped Containers"
          accessibilityState={{ selected: showStopped() }}
          onPress={() => showStopped.set(!showStopped())}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class={"text-[11px] " + (showStopped() ? "text-fg" : "text-fg-secondary")}>Stopped Containers</Text>
        </Button>
        <Button
          accessibilityLabel="Untagged Images"
          accessibilityState={{ selected: showUntagged() }}
          onPress={() => showUntagged.set(!showUntagged())}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class={"text-[11px] " + (showUntagged() ? "text-fg" : "text-fg-secondary")}>Untagged Images</Text>
        </Button>
        <View class="flex-1" />
        <If when={!!task()}>
          <Button accessibilityLabel="Stop Task" onPress={cancelTask} class="h-6 rounded-md bg-bg-control px-2">
            <Text class="text-[11px] text-danger">Stop Task</Text>
          </Button>
        </If>
      </View>
      <If when={!!task()}>
        <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">{task()!.line || task()!.title}</Text>
        </View>
      </If>
      <If when={!!connState("").error}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-danger truncate">{connState("").error}</Text>
        </View>
      </If>
      <List
        each={rows()}
        keyExtractor={(row) => row.node.key}
        estimatedItemSize={metrics.row}
        class="flex-1"
        accessibilityLabel="Services"
        empty={<EmptyTree />}
      >
        {(row) => <RowView row={row()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "services",
  render: () => <ServicesPanel />,
};
