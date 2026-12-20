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
import { effect, signal, computed, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type FsConnection = { kind: "sftp"; ssh: string } | { kind: "local" };

type RemoteEntry = {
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

const targets = signal<readonly Target[]>([]);
const selectedId = signal<string | null>(null);
const root = signal("");
const listings = signal<Record<string, readonly RemoteEntry[]>>({});
const expanded = signal<Record<string, boolean>>({});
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
  expanded.set({});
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
  const open = [...Object.keys(expanded())].filter((p) => expanded()[p]);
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

function toggle(entry: RemoteEntry) {
  const open = !expanded()[entry.path];
  expanded.update((e) => ({ ...e, [entry.path]: open }));
  if (open) void loadFolder(entry.path);
}

/** The rows a user sees: the root listing and each expanded folder's children under it. */
const rows = computed(() => {
  const out: { entry: RemoteEntry; depth: number }[] = [];
  const walk = (dir: string, depth: number) => {
    for (const entry of listings()[dir] ?? []) {
      out.push({ entry, depth });
      if (entry.isDir && expanded()[entry.path]) walk(entry.path, depth + 1);
    }
  };
  if (root()) walk(root(), 0);
  return out;
});

function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function RowView(props: { entry: RemoteEntry; depth: number }) {
  const entry = props.entry;
  return (
    <View
      class="flex-row items-center gap-1 rounded-sm px-2 hover:bg-bg-tree-hover"
      style={{ height: metrics.row, paddingLeft: 8 + props.depth * 12 }}
      onPress={(e) => {
        if (entry.isDir) toggle(entry);
        else if (e.clickCount >= 1) void openFile(entry);
      }}
    >
      {entry.isDir ? <Chevron open={!!expanded()[entry.path]} /> : <View class="w-[10px]" />}
      <Text class={"text-[12px] truncate " + (entry.isDir ? "text-fg" : "text-fg")}>{entry.name}</Text>
      {entry.isSymlink ? <Text class="text-[11px] text-fg-muted">link</Text> : null}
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
        <Button accessibilityLabel="Refresh" onPress={() => void refresh()} class="px-2 py-1 rounded-md bg-bg-control">
          <Text class="text-[11px] text-fg">Refresh</Text>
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
      <List
        each={rows()}
        keyExtractor={(row) => row.entry.path}
        estimatedItemSize={metrics.row}
        class="flex-1"
        contentClass="py-1"
        accessibilityLabel="Remote files"
        empty={<EmptyView />}
      >
        {(row) => <RowView entry={row().entry} depth={row().depth} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "remoteHost",
  render: () => <RemoteHostPanel />,
};
