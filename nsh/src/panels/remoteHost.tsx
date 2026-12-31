/**
 * The Remote Host tool window: the files of a deployment server, an SSH
 * configuration, or this machine, browsed through the server's `remote_*`
 * commands. Targets come from `settings_get` (`deployment.servers` and
 * `ssh.configs`), plus "This Computer" (`FsConnection` `local`) so the window
 * is usable with no configured server; paired P2P hosts are not offered, the
 * same way the Ports window is blocked: `iroh_hosts` is a desktop-only
 * `#[desktop_command]` (src-tauri/src/remote_iroh.rs), not registered on the
 * server. Browsing is `remote_resolve_root` + `remote_list`, folders expand
 * on demand, a file opens in the editor through `remote_open`. The row menu
 * carries the reference's New Folder (`remote_mkdir`), Rename
 * (`remote_rename`) and Delete (`remote_delete`) over the same connection,
 * its Upload Files… / Upload Folder… (`remote_upload_into`, local files the
 * picker chooses, with the reference's Replace Existing Files? confirm) and
 * its Download to… (`remote_download_into`, into a local folder the picker
 * chooses), each one reloading the folder it touched. The header's Sync runs
 * the deployment sync (`deploy_compare` + `deploy_sync` with the reference's
 * default actions) on the current deployment target.
 *
 * Not ported yet, deliberately rather than faked: drag out (no OS drag
 * surface to hand a remote file to), Download to Project, Sync with Local…
 * and Compare with Local Version (they need the reference's per-server
 * mapping tree this panel has no wire for), Start SSH Session in Directory
 * (the session's PTY is desktop-only, `ssh_open_terminal`; the reference's
 * own comment says so, ssh/session.ts:153) and the FTP path (a
 * `FtpConnection` is only built from settings the Deployment dialog writes;
 * targets here are SFTP or local).
 */
import { effect, signal, computed, Text, View } from "nsh";
import { AlertDialog, Button, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { runAction } from "../platform/actions";
import { notify } from "../platform/notifications";
import { promptText } from "../editor/promptText";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { pickFiles, pickFolder } from "../ui/folderPicker";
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

/** Joins an absolute remote folder and a name, the reference's `joinRemote`. */
export function joinRemote(dir: string, rel: string): string {
  const r = rel.replace(/^\/+|\/+$/g, "");
  if (!r) return dir;
  return dir.endsWith("/") ? `${dir}${r}` : `${dir}/${r}`;
}

/** The basename of a remote path, the reference's `remoteName`. */
export function remoteName(path: string): string {
  const trimmed = path.replace(/\/+$/, "");
  return trimmed.slice(trimmed.lastIndexOf("/") + 1) || "/";
}

/**
 * The reference's prompt validation: a non-empty name with no path separator. The
 * alert has no inline validation, so a bad name is refused after it closes.
 */
export function remoteNameIssue(name: string): string | null {
  if (!name.trim()) return "Enter a name";
  if (name.includes("/")) return "A name cannot contain “/”";
  return null;
}

/** The name prompt's seam, so harnesses can script what a headless run cannot type. */
let askName: (title: string, label: string, placeholder: string, defaultValue?: string) => Promise<string | null> =
  askNameDialog;

export function setAskNameForTests(fn: typeof askName): void {
  askName = fn;
}

/** One line of text through the same alert the VCS actions use; null on cancel or empty. */
async function askNameDialog(
  title: string,
  label: string,
  placeholder: string,
  defaultValue?: string,
): Promise<string | null> {
  const result = await promptText({
    title,
    description: label,
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: { placeholder, required: true, selectTextOnFocus: true, ...(defaultValue ? { defaultValue } : {}) },
  });
  if (result.action !== "ok") return null;
  const text = result.value?.trim() ?? "";
  return text || null;
}

/** A wire's error as text, the panel's own reads. */
function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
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

/** One row's menu, the reference's transfers plus its own three actions; a null entry serves the tree background. */
export function showRowMenu(entry: RemoteEntry | null, at: { x: number; y: number }) {
  // The reference's `dest`: a folder row uploads into itself, a file row into
  // its parent, no row into the root.
  const dest = entry ? (entry.isDir ? entry.path : parent(entry.path)) : root();
  // Nothing under the pointer downloads a copy of the whole root, as the
  // reference's menu does.
  const downloads = entry ? [entry] : [];
  const items: Array<ContextMenuItem<"upload" | "uploadFolder" | "download" | "newFolder" | "rename" | "delete">> = [
    { value: "upload", label: "Upload Files…", disabled: !dest },
    { value: "uploadFolder", label: "Upload Folder…", disabled: !dest },
    { value: "download", label: "Download to…", disabled: !downloads.length && !root() },
    { value: "newFolder", label: "New Folder…", disabled: !entry?.isDir },
    { value: "rename", label: "Rename…", disabled: !entry },
    { value: "delete", label: "Delete…", disabled: !entry },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    const folder = entry ? (entry.isDir ? entry.path : parent(entry.path)) : root();
    if (picked === "upload" && dest) void uploadFiles(dest);
    else if (picked === "uploadFolder" && dest) void uploadFolder(dest);
    else if (picked === "download") void downloadTo(downloads);
    else if (picked === "newFolder" && folder) void newFolder(folder);
    else if (picked === "rename" && entry) void renameEntry(entry);
    else if (picked === "delete" && entry) void deleteEntry(entry);
  });
}

/** Asks a name, then creates the folder and reloads the listing it joins. */
async function newFolder(folder: string) {
  const target = selected();
  if (!target) return;
  const name = await askName("New Folder", "Name:", "folder name");
  if (!name) return;
  const issue = remoteNameIssue(name);
  if (issue) {
    notify({ kind: "error", text: issue });
    return;
  }
  try {
    await call(invoke("remote_mkdir", { connection: target.connection, path: joinRemote(folder, name) }));
    // The reference expands the parent and reloads it, so the new folder shows.
    expandFolder(folder);
  } catch (e) {
    notify({ kind: "error", text: `Cannot create folder: ${message(e)}` });
  }
}

/** Asks the new name, then renames and reloads the folder above the entry. */
async function renameEntry(entry: RemoteEntry) {
  const target = selected();
  if (!target) return;
  const name = await askName("Rename", "New name:", "new name", entry.name);
  if (!name || name === entry.name) return;
  const issue = remoteNameIssue(name);
  if (issue) {
    notify({ kind: "error", text: issue });
    return;
  }
  const dir = parent(entry.path);
  try {
    await call(invoke("remote_rename", { connection: target.connection, from: entry.path, to: joinRemote(dir, name) }));
    await loadFolder(dir);
  } catch (e) {
    notify({ kind: "error", text: `Cannot rename ${entry.name}: ${message(e)}` });
  }
}

/** Confirms with the reference's wording, then deletes and reloads the folder above. */
async function deleteEntry(entry: RemoteEntry) {
  const target = selected();
  if (!target) return;
  const confirmed = await AlertDialog.show({
    title: "Delete",
    description: `Delete ${entry.isDir ? "folder" : "file"} “${entry.path}” from the server?`,
    actions: [
      { id: "delete", label: "Delete", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (confirmed.action !== "delete") return;
  try {
    await call(invoke("remote_delete", { connection: target.connection, path: entry.path }));
    await loadFolder(parent(entry.path));
  } catch (e) {
    notify({ kind: "error", text: `Cannot delete ${entry.name}: ${message(e)}` });
  }
}

/**
 * The pickers' seam, so harnesses can script what a headless run cannot
 * choose. The defaults are the real pickers.
 */
let chooseUploadFiles: (title: string) => Promise<string[]> = async (title) => pickFiles(title);
let chooseUploadFolder: (title: string) => Promise<string | null> = (title) => pickFolder(title);
let chooseDownloadFolder: (title: string) => Promise<string | null> = (title) => pickFolder(title);

/** Swaps every picker at once, the harness's one call. */
export function setPickersForTests(pickers: {
  uploadFiles: (title: string) => Promise<string[]>;
  uploadFolder: (title: string) => Promise<string | null>;
  downloadFolder: (title: string) => Promise<string | null>;
}): void {
  chooseUploadFiles = pickers.uploadFiles;
  chooseUploadFolder = pickers.uploadFolder;
  chooseDownloadFolder = pickers.downloadFolder;
}

/** Reports a finished transfer the way the reference's `showReport` does. */
function reportTransfer(report: TransferReport, done: string) {
  const failed = report.errors.length;
  notify(
    failed
      ? { kind: "warn", text: `${done}: ${report.files} file(s), ${failed} failed` }
      : { kind: "info", text: `${done}: ${report.files} file(s)` },
  );
}

/**
 * Uploads local files into a remote folder, the reference's `uploadLocalInto`:
 * ad-hoc uploads deliberately consult no project mapping. A name that exists
 * in the folder asks Replace Existing Files? first, exactly as the reference
 * words it, and the folder reloads after the transfer whatever it did.
 */
async function uploadInto(paths: string[], targetDir: string) {
  const target = selected();
  if (!target || !paths.length) return;
  try {
    const entries = await call(
      invoke<RemoteEntry[]>("remote_list", { connection: target.connection, path: targetDir }),
    );
    const names = new Set(
      paths.map((path) =>
        path
          .replace(/[\\/]+$/, "")
          .split(/[\\/]/)
          .pop(),
      ),
    );
    const count = entries.filter((entry) => names.has(entry.name)).length;
    let replace = false;
    if (count) {
      const answer = await AlertDialog.show({
        title: "Replace Existing Files?",
        description:
          count === 1
            ? `An item with the same name already exists in ${targetDir}. Replace files and merge folders?`
            : `${count} items already exist in ${targetDir}. Replace files and merge folders?`,
        actions: [
          { id: "replace", label: "Replace", role: "default" },
          { id: "cancel", label: "Cancel", role: "cancel" },
        ],
      });
      if (answer.action !== "replace") return;
      replace = true;
    }
    const report = await call(
      invoke<TransferReport>("remote_upload_into", {
        connection: target.connection,
        paths,
        target: targetDir,
        replace,
        request: nextRequestId(),
      }),
    );
    reportTransfer(report, "Uploaded");
  } catch (e) {
    notify({ kind: "error", text: `Cannot upload files: ${message(e)}` });
  } finally {
    await loadFolder(targetDir);
  }
}

/** Upload Files…: the picker's local files into the destination folder. */
async function uploadFiles(dest: string) {
  const paths = await chooseUploadFiles("Upload Files");
  await uploadInto(paths, dest);
}

/** Upload Folder…: the picker's local folder into the destination folder. */
async function uploadFolder(dest: string) {
  const path = await chooseUploadFolder("Upload Folder");
  if (path) await uploadInto([path], dest);
}

/**
 * Download to…: the remote entries into the local folder the picker chooses,
 * the reference's `downloadTo` without the server path above them. Nothing
 * selected downloads a copy of the whole root, as the reference's menu does.
 */
async function downloadTo(entries: RemoteEntry[]) {
  const target = selected();
  if (!target) return;
  const list: RemoteEntry[] = entries.length
    ? entries
    : [
        {
          name: remoteName(root()),
          path: root(),
          isDir: true,
          isSymlink: false,
          size: 0,
          mtime: null,
          permissions: "",
        },
      ];
  const local = await chooseDownloadFolder("Download to");
  if (!local) return;
  try {
    const report = await call(
      invoke<TransferReport>("remote_download_into", {
        connection: target.connection,
        paths: list.map((e) => e.path),
        target: local,
        request: nextRequestId(),
      }),
    );
    reportTransfer(report, "Downloaded");
  } catch (e) {
    notify({ kind: "error", text: `Cannot download files: ${message(e)}` });
  }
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
      onContextMenu={(e) => {
        const current = entry();
        if (current) showRowMenu(current, e.pagePosition);
      }}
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
      <Text class={root() ? "text-[13px] text-fg-faint" : "text-[13px] text-fg-muted"}>
        {root() ? "Empty folder" : "Select a target to browse"}
      </Text>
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
      <View class="flex-1" onContextMenu={(e) => showRowMenu(null, e.pagePosition)}>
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
