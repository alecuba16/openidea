/**
 * The Remote Host tool window: the files of a deployment server, an SSH
 * configuration, or this machine, browsed through the server's `remote_*`
 * commands. Targets come from `settings_get` (`deployment.servers` and
 * `ssh.configs`), plus "This Computer" (`FsConnection` `local`) so the window
 * is usable with no configured server; paired P2P hosts are not offered, the
 * same way the Ports window is blocked: `iroh_hosts` is a desktop-only
 * `#[desktop_command]` (src-tauri/src/remote_iroh.rs), not registered on the
 * server. Browsing is `remote_resolve_root` + `remote_list`, folders expand
 * on demand, a file opens in the editor through `remote_open`.
 *
 * Not ported yet, deliberately rather than faked: New Folder (`remote_mkdir`
 * exists but this panel has no name prompt), rename (`remote_rename`), delete
 * (`remote_delete`), uploads and downloads (`remote_upload_into` /
 * `remote_download_into` need file pickers this shell does not expose), Sync
 * with Deployed, drag out, and the FTP path (a `FtpConnection` is only built
 * from settings the Deployment dialog writes; targets here are SFTP or
 * local).
 */
import { effect, signal, computed, Text, View } from "nsh";
import { Button, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { runAction } from "../platform/actions";
import { notify } from "../platform/notifications";
import { projectRoot } from "./project";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type FsConnection = { kind: "sftp"; ssh: string } | { kind: "local" };

export type RemoteEntry = {
  name: string;
  /** Absolute remote path. */
  path: string;
  isDir: boolean;
  isSymlink: boolean;
  size: number;
  /** Seconds since the Unix epoch. */
  mtime: number | null;
  /** `rwxr-xr-x`. */
  permissions: string;
};

type SshConfiguration = { id: string; name: string; host: string };

type DeploymentServer = { id: string; name: string; kind: string; sshConfig: string };

type Settings = {
  deployment: { servers: DeploymentServer[] } | undefined;
  ssh: { configs: SshConfiguration[] } | undefined;
};

type Target = { id: string; label: string; connection: FsConnection };

type FileStamp = { size: number; mtime: number | null };

type SyncEntry = {
  /** Project-relative, `/`-separated. */
  path: string;
  remotePath: string;
  local: FileStamp | null;
  remote: FileStamp | null;
  status: "localOnly" | "remoteOnly" | "localNewer" | "remoteNewer" | "different" | "same";
};

type SyncStep = { path: string; action: "upload" | "download" | "deleteRemote" | "deleteLocal" };

type TransferReport = { files: number; skipped: number; errors: unknown[] };

const targets = signal<readonly Target[]>([]);
const selectedId = signal<string | null>(null);
const root = signal("");
const listings = signal<Record<string, readonly RemoteEntry[]>>({});
/** The expanded folders' remote paths. */
const expandedPaths = signal<ReadonlySet<string>>(new Set());
const failure = signal("");
const loading = signal(false);

const selected = computed(() => targets().find((t) => t.id === selectedId()) ?? null);

/** Targets of the window: this machine, then deployment servers, then SSH configurations. */
function targetsOf(settings: Settings): Target[] {
  const out: Target[] = [{ id: "local", label: "This Computer", connection: { kind: "local" } }];
  for (const server of settings.deployment?.servers ?? []) {
    if (server.kind === "sftp" && server.sshConfig) {
      out.push({
        id: `deployment:${server.id}`,
        label: server.name || server.id,
        connection: { kind: "sftp", ssh: server.sshConfig },
      });
    }
  }
  for (const config of settings.ssh?.configs ?? []) {
    if (config.host.trim()) {
      out.push({
        id: `ssh:${config.id}`,
        label: `SSH: ${config.name || config.id}`,
        connection: { kind: "sftp", ssh: config.id },
      });
    }
  }
  return out;
}

/** The parent of a remote path (`/` for top-level entries). */
function parent(path: string): string {
  const trimmed = path.length > 1 ? path.replace(/\/+$/, "") : path;
  const at = trimmed.lastIndexOf("/");
  return at <= 0 ? "/" : trimmed.slice(0, at);
}

async function loadFolder(path: string) {
  const target = selected();
  if (!target) return;
  try {
    const entries = await call(invoke<RemoteEntry[]>("remote_list", { connection: target.connection, path }));
    const sorted = [...entries].sort((a, b) => (a.isDir === b.isDir ? a.name.localeCompare(b.name) : a.isDir ? -1 : 1));
    listings.update((all) => ({ ...all, [path]: sorted }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Resolves the target's root (`~`), then lists it. */
async function openTarget(target: Target, path = "~") {
  failure.set("");
  loading.set(true);
  listings.set({});
  expandedPaths.set(new Set());
  try {
    const resolved = await call(invoke<string>("remote_resolve_root", { connection: target.connection, path }));
    root.set(resolved);
    await loadFolder(resolved);
  } catch (e) {
    root.set("");
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    loading.set(false);
  }
}

async function refresh() {
  const target = selected();
  if (!target) return;
  const open = [...expandedPaths()];
  listings.set({});
  await openTarget(target, root() || "~");
  await Promise.all(open.map((path) => loadFolder(path)));
}

async function openFile(entry: RemoteEntry) {
  const target = selected();
  if (!target) return;
  try {
    const local = await call(invoke<string>("remote_open", { connection: target.connection, path: entry.path }));
    const { openFile } = await import("../editor/EditorArea");
    await openFile(local);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** `localNewer`/`different` upload, `remoteNewer`/`remoteOnly` download, `same` skips; the reference's defaults. */
function defaultSyncAction(status: SyncEntry["status"]): SyncStep["action"] | null {
  switch (status) {
    case "localOnly":
    case "localNewer":
    case "different":
      return "upload";
    case "remoteOnly":
    case "remoteNewer":
      return "download";
    default:
      return null;
  }
}

/** The deployment server of the current target, when it is one. */
function currentDeploymentServerId(): string | null {
  const target = selected();
  if (!target?.id.startsWith("deployment:")) return null;
  return target.id.slice("deployment:".length);
}

/** Compares the project with the deployed copy, then syncs every difference with the reference's default actions. */
async function syncWithDeployed() {
  const server = currentDeploymentServerId();
  const root = projectRoot();
  if (!server || !root) {
    notify({ kind: "info", text: "Select a deployment server target first" });
    return;
  }
  failure.set("");
  try {
    const request = nextRequestId();
    const entries = await call(invoke<SyncEntry[]>("deploy_compare", { path: root, server, request }));
    const steps = entries.flatMap((entry) => {
      const action = defaultSyncAction(entry.status);
      return action ? [{ path: entry.path, action }] : [];
    });
    if (!steps.length) {
      notify({ kind: "info", text: "Everything already matches the deployed copy" });
      return;
    }
    const report = await call(invoke<TransferReport>("deploy_sync", { steps, server, request: nextRequestId() }));
    const failed = report.errors.length;
    notify(
      failed
        ? { kind: "warn", text: `Sync: ${report.files} file(s), ${failed} failed` }
        : { kind: "info", text: `Sync: ${report.files} file(s)` },
    );
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Loads a folder's listing into the tree, as the reference's `onExpand` does. */
function expandFolder(path: string) {
  expandedPaths.update((open) => new Set(open).add(path));
  void loadFolder(path);
}

function collapseFolder(path: string) {
  expandedPaths.update((open) => {
    const next = new Set(open);
    next.delete(path);
    return next;
  });
}

/**
 * Every loaded folder as the Tree primitive nests it: a folder's children
 * under it while it is expanded, an unloaded one a folder that expands (its
 * listing loads on expansion, as the reference's lazy tree does).
 */
export function buildFileTree(
  listings: Record<string, readonly RemoteEntry[]>,
  expanded: ReadonlySet<string>,
  root: string,
): TreeItem[] {
  const itemOf = (entry: RemoteEntry): TreeItem => ({
    id: entry.path,
    label: entry.name,
    expandable: entry.isDir,
    ...(entry.isDir && expanded.has(entry.path) ? { children: (listings[entry.path] ?? []).map(itemOf) } : {}),
  });
  return (listings[root] ?? []).map(itemOf);
}

/** The tree the window shows: the root listing, the expanded folders nested under it. */
const treeItems = computed(() => buildFileTree(listings(), expandedPaths(), root()));

/** Every loaded entry by path, for the row that draws one and the press that opens it. */
const byPath = computed(() => {
  const out = new Map<string, RemoteEntry>();
  for (const list of Object.values(listings())) for (const entry of list) out.set(entry.path, entry);
  return out;
});

function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function RowView(props: { row: TreeEntry }) {
  const entry = () => byPath().get(props.row.id);
  return (
    <View
      class="flex-row items-center gap-1 rounded-sm px-2 hover:bg-bg-tree-hover"
      style={{ height: metrics.row, paddingLeft: 4 + 12 * props.row.depth }}
    >
      {props.row.folder ? <Chevron open={expandedPaths().has(props.row.id)} /> : <View class="w-[10px]" />}
      <Text class="text-[12px] truncate text-fg">{props.row.label}</Text>
      {entry()?.isSymlink ? <Text class="text-[11px] text-fg-muted">link</Text> : null}
    </View>
  );
}

function EmptyView() {
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">{root() ? "Empty folder" : "Select a target to browse"}</Text>
    </View>
  );
}

function RemoteHostPanel() {
  effect(() => {
    void (async () => {
      try {
        const settings = await call(invoke<Settings>("settings_get"));
        const list = targetsOf(settings);
        targets.set(list);
        const target = list[0];
        if (target) {
          selectedId.set(target.id);
          await openTarget(target);
        }
      } catch (e) {
        failure.set(e instanceof Error ? e.message : String(e));
      }
    })();
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button
          accessibilityLabel="Deployment server"
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1"
          onPress={() => {
            const list = targets();
            const at = list.findIndex((t) => t.id === selectedId());
            const next = list[(at + 1) % list.length] ?? list[0];
            if (next) {
              selectedId.set(next.id);
              void openTarget(next);
            }
          }}
        >
          <Text class="text-[12px] text-fg truncate">{selected()?.label ?? "No target"}</Text>
        </Button>
        <Button
          accessibilityLabel="Parent Folder"
          disabled={!root() || root() === "/"}
          onPress={() => {
            const target = selected();
            const up = parent(root());
            if (target && root()) void openTarget(target, up);
          }}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg">Up</Text>
        </Button>
      </View>
      <View class="px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] text-fg-secondary truncate">{root() ? `Remote path: ${root()}` : ""}</Text>
      </View>
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <Tree
        class="flex-1"
        items={treeItems()}
        expanded={[...expandedPaths()]}
        onExpandedChange={(e) => {
          const open = new Set(e.expanded);
          for (const path of [...expandedPaths()].filter((p) => !open.has(p))) collapseFolder(path);
          for (const path of [...open].filter((p) => !expandedPaths().has(p))) expandFolder(path);
        }}
        onItemPress={(e) => {
          // A file opens on a single press, as before; folders the tree itself expands.
          if (e.clicks < 2) {
            const entry = byPath().get(e.id);
            if (entry && !entry.isDir) void openFile(entry);
          }
        }}
        renderItem={(row) => <RowView row={row} />}
        accessibilityLabel="Remote files"
        empty={<EmptyView />}
      />
    </View>
  );
}

export const panel: Panel = {
  id: "remoteHost",
  render: () => <RemoteHostPanel />,
  header: () => (
    <>
      <Button
        accessibilityLabel="Refresh remote listing"
        onPress={() => void refresh()}
        class="h-6 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Refresh</Text>
      </Button>
      <Button
        accessibilityLabel="Upload changed files to the deployed copy"
        onPress={() => void runAction("deployment.uploadTo")}
        class="h-6 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Upload…</Text>
      </Button>
      <Button
        accessibilityLabel="Download changed files from the deployed copy"
        onPress={() => void runAction("deployment.downloadFrom")}
        class="h-6 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Download…</Text>
      </Button>
      <Button
        accessibilityLabel="Sync with the deployed copy"
        disabled={!currentDeploymentServerId() || !projectRoot()}
        onPress={() => void syncWithDeployed()}
        class="h-6 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Sync</Text>
      </Button>
    </>
  ),
};
