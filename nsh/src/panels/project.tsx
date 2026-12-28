/**
 * The Project tool window: the project's files as a lazy tree, ported from the
 * desktop app's `project-tree` feature.
 *
 * `fs_read_dir` is the only backend command it needs: a directory's children
 * load the first time it expands and stay cached by path, so a row's children
 * simply are not there until they have loaded, with no spinner. The rows are a
 * virtualized `List` of the visible ones (the tree flattened), because the
 * shell's interactions differ from `Tree`'s: a single press on a file opens it,
 * and only a double press on a directory expands it.
 */
import { effect, signal, Text, View, List, Image, token, Clipboard, type ImageAsset } from "nsh";
import { AlertDialog, Tooltip } from "nsh/base";
import { promptText } from "../editor/promptText";
import type { Panel } from "./types";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { openFile, openDocument } from "../editor/EditorArea";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { runAction } from "../platform/actions";
import { metrics } from "../ui/metrics";
import { fileIconFor, folderIcon } from "../workbench/icons";
import moreHorizontal from "../../assets/icons/moreHorizontal.svg";
import locateIcon from "../../assets/icons/locate.svg";
import expandAllIcon from "../../assets/icons/expandAll.svg";
import collapseAllIcon from "../../assets/icons/collapseAll.svg";

/** The project's root path; the shell sets it after `window_take_launch` or `open_project`. */
export { projectRoot } from "./projectRoot";
import { projectRoot } from "./projectRoot";

type EntryKind = "file" | "dir" | "symlink";

/** What `fs_read_dir` returns, matching `bindings.ts`' `FileEntry`. */
type FileEntry = {
  name: string;
  path: string;
  kind: EntryKind;
  size: number;
  mtimeMs: number | null;
  /** Matched by .gitignore or the exclude settings. */
  ignored: boolean;
  /** Matched by the exclude settings: dimmed, like the desktop tree dims it. */
  excluded: boolean;
  hidden: boolean;
  /** For symlinks: what the link points to, `null` when dangling. */
  targetKind?: EntryKind | null;
};

/** A visible row: an entry and how deep it sits in the expanded tree. */
type Row = { entry: FileEntry; depth: number };

/** Children per directory path (`null`: asked, still loading; absent: never asked). */
const children = signal<Record<string, FileEntry[] | null>>({});
const expanded = signal<Record<string, boolean>>({});
const selected = signal<string | null>(null);
/** Set by a reveal, so the tree scrolls the row it just selected into view. */
const revealTarget = signal<string | null>(null);
let listRef: {
  scrollToIndex: (options: { index: number; viewPosition?: number; animated?: boolean }) => void;
} | null = null;
/** Whether the list is mounted; a reveal waiting on the panel renders once this flips. */
const listReady = signal(false);
const error = signal("");

/** The view options the port's backend can answer, as the reference's header menu keeps them. */
export const showHidden = signal(false);
export const showExcluded = signal(false);
export const foldersFirst = signal(true);

/** IDEA's titles for the options the port carries; the rest are left out (see the header's comment). */
export const PROJECT_OPTION_LABELS = {
  showHidden: "Show Hidden Files",
  showExcluded: "Show Excluded Files",
  foldersFirst: "Sort Folders First",
} as const;

/** Whether `entry` is drawn: the off switches hide, and options default as the reference's do. */
export function entryVisible(entry: FileEntry): boolean {
  if (entry.hidden && !showHidden()) return false;
  if ((entry.ignored || entry.excluded) && !showExcluded()) return false;
  return true;
}

/** The visible children of a folder whose listing is cached. */
function shownChildren(path: string): FileEntry[] {
  const entries = children()[path];
  return entries ? entries.filter(entryVisible) : [];
}

/** The selected row as a tree path, or null when the selection is a file or gone. */
function selectedDir(): string | null {
  const current = selected();
  if (!current) return null;
  for (const row of visible()) {
    if (row.entry.path === current && isDir(row.entry)) return current;
  }
  return null;
}

/** Select Opened File, as the reference's action does when its always-select switch is off. */
async function selectOpenedFile() {
  const doc = openDocument();
  if (doc) await revealInTree(doc.path);
}

/** Expand Selected, reduced to what a folder listing can do: the selected folders open. */
function expandSelected() {
  const dir = selectedDir();
  if (!dir) return;
  expanded.update((e) => ({ ...e, [dir]: true }));
  void load(dir);
}

/** Collapse All, as the reference's action does: every expansion goes at once. */
function collapseAll() {
  expanded.set({});
}

function isDir(entry: FileEntry): boolean {
  if (entry.kind === "dir") return true;
  return entry.kind === "symlink" && entry.targetKind === "dir";
}

function sortEntries(entries: FileEntry[]): FileEntry[] {
  return [...entries].sort((a, b) => {
    if (foldersFirst()) {
      const aDir = isDir(a);
      const bDir = isDir(b);
      if (aDir !== bDir) return aDir ? -1 : 1;
    }
    return a.name.localeCompare(b.name);
  });
}

/** Reads a directory's children into the cache, once per path. */
async function load(path: string) {
  if (children()[path] !== undefined) return;
  children.update((c) => ({ ...c, [path]: null }));
  try {
    const entries = await call(invoke<FileEntry[]>("fs_read_dir", { path }));
    children.update((c) => ({ ...c, [path]: sortEntries(entries) }));
  } catch (e) {
    children.update((c) => {
      const next = { ...c };
      delete next[path];
      return next;
    });
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** The rows a user sees: the root's children, and each expanded directory's under it. */
function visible(): Row[] {
  const root = projectRoot();
  const rootChildren = root ? shownChildren(root) : [];
  if (!rootChildren.length) return [];
  const rows: Row[] = [];
  const walk = (entries: FileEntry[], depth: number) => {
    for (const entry of entries) {
      rows.push({ entry, depth });
      if (isDir(entry) && expanded()[entry.path]) walk(shownChildren(entry.path), depth + 1);
    }
  };
  walk(rootChildren, 0);
  return rows;
}

/** The next visible row's path in `rows`, or `null` at the ends. */
function neighbour(rows: Row[], path: string, step: number): string | null {
  const index = rows.findIndex((row) => row.entry.path === path);
  if (index === -1) return null;
  const next = rows[index + step];
  return next ? next.entry.path : null;
}

function toggle(path: string) {
  const open = !expanded()[path];
  expanded.update((e) => ({ ...e, [path]: open }));
  if (open) void load(path);
}

/** Where a new entry is created and where Rename starts: the row's own folder. */
function folderOf(entry: FileEntry): string {
  if (isDir(entry)) return entry.path;
  const root = projectRoot();
  if (root && entry.path === root) return root;
  return entry.path.split("/").slice(0, -1).join("/") || "/";
}

/** Sibling name for a `New…` pick: the folder plus what the user typed. */
export function childPath(dir: string, name: string): string {
  return `${dir.replace(/\/$/, "")}/${name}`;
}

/** `Foo.kt` → `["Foo", ".kt"]`; a name with no extension keeps all of it. */
export function splitExtension(name: string): [string, string] {
  const i = name.lastIndexOf(".");
  if (i <= 0) return [name, ""];
  return [name.slice(0, i), name.slice(i)];
}

/**
 * Finding-style non-conflicting name, as the reference's `uniqueName` picks the
 * Copy dialog's default: `Foo.kt` → `Foo copy.kt` → `Foo copy 2.kt`, and a Java
 * source keeps a name its type can take: `Foo.java` → `FooCopy.java`.
 */
export function uniqueName(name: string, taken: (candidate: string) => boolean, isDir = false): string {
  if (!taken(name)) return name;
  const [stem, ext] = isDir ? [name, ""] : splitExtension(name);
  const java = ext === ".java";
  for (let n = 1; ; n++) {
    const suffix = n > 1 ? (java ? `${n}` : ` ${n}`) : "";
    const candidate = java ? `${stem}Copy${suffix}${ext}` : `${stem} copy${suffix}${ext}`;
    if (!taken(candidate)) return candidate;
  }
}

/** The tree's selected row, for the actions that act on the selection. */
export function selectedPath(): string | null {
  return selected();
}

/**
 * The directories above `path` inside `root`, outermost first; `null` when
 * `path` is outside the root. The root itself is never in the list.
 */
export function ancestorDirs(root: string, path: string): string[] | null {
  const base = root.replace(/\/$/, "");
  if (path !== base && !path.startsWith(`${base}/`)) return null;
  const inner = path.slice(base.length + 1);
  if (!inner) return [];
  const parts = inner.split("/").slice(0, -1);
  const dirs: string[] = [];
  let dir = base;
  for (const part of parts) {
    dir = `${dir}/${part}`;
    dirs.push(dir);
  }
  return dirs;
}

/**
 * Reveals `path` in the tree, as the reference's Select In does: every folder
 * above it expands (its children loaded), the path becomes the selected row.
 * Returns whether the path is inside the project root.
 */
export async function revealInTree(path: string): Promise<boolean> {
  const root = projectRoot();
  if (!root) return false;
  const dirs = ancestorDirs(root, path);
  if (!dirs) return false;
  // The root's own children may not be read yet when the panel never rendered.
  await load(root);
  for (const dir of dirs) {
    expanded.update((e) => ({ ...e, [dir]: true }));
    // oxlint-disable-next-line no-await-in-loop -- each folder's children must load before the next folder is drawn
    await load(dir);
  }
  selected.set(path);
  revealTarget.set(path);
  return true;
}

/** Asks for a name and creates the file; the tree reloads its folder when it lands. */
async function createFile(dir: string) {
  const name = await askName("New File", "file name");
  if (!name) return;
  try {
    await call(invoke("fs_create_file", { path: childPath(dir, name) }));
    reload(dir);
  } catch (e) {
    notify({ kind: "error", text: message(e) });
  }
}

/** Asks for a name and creates the folder, then expands it. */
async function createDir(dir: string) {
  const name = await askName("New Folder", "folder name");
  if (!name) return;
  try {
    const made = childPath(dir, name);
    await call(invoke("fs_create_dir", { path: made }));
    reload(dir);
    expanded.update((e) => ({ ...e, [made]: true }));
    void load(made);
  } catch (e) {
    notify({ kind: "error", text: message(e) });
  }
}

/** Asks for the new name and moves the entry, then reloads the folders both sides of it. */
async function renameEntry(entry: FileEntry) {
  const name = await askName("Rename", "new name", entry.name);
  if (!name || name === entry.name) return;
  const dir = folderOf(entry);
  try {
    await call(invoke("fs_rename", { from: entry.path, to: childPath(dir, name) }));
    reload(dir);
    selected.set(childPath(dir, name));
  } catch (e) {
    notify({ kind: "error", text: message(e) });
  }
}

/**
 * Copies `path` into its own folder under a name the user picks, the reference's
 * Copy dialog reduced to the name field: no destination picker and no "Open copy
 * in editor" box, so the copy always lands beside the original.
 */
export async function copyEntry(path: string): Promise<string | null> {
  const parent = path.split("/").slice(0, -1).join("/") || "/";
  const own = path.split("/").pop() ?? path;
  const siblings = new Set((children()[parent] ?? []).map((e) => e.name));
  // A dotted folder keeps its whole name as the stem, so its kind decides.
  const isDirectory = (children()[parent] ?? []).some((e) => e.path === path && isDir(e));
  // The source name counts as taken even when the folder has not been read yet,
  // so accepting the suggested name never silently does nothing.
  const name = await askName(
    "Copy",
    "new name",
    uniqueName(own, (candidate) => candidate === own || siblings.has(candidate), isDirectory),
  );
  if (!name || name === own) return null;
  const to = childPath(parent, name);
  try {
    await call(invoke("fs_copy", { from: path, to }));
  } catch (e) {
    notify({ kind: "error", text: message(e) });
    return null;
  }
  reload(parent);
  await revealInTree(to);
  return to;
}

/**
 * Save As for an open file: copies the buffer (unsaved edits included, as the
 * reference's editor-service copy does) to a new name in the same folder and
 * opens it. `doc_copy_as` refuses a target that is already open and never
 * replaces a file on disk, so the refusal is reported rather than forced.
 */
export async function copyBufferAs(doc: { id: number; path: string }): Promise<string | null> {
  const parent = doc.path.split("/").slice(0, -1).join("/") || "/";
  const own = doc.path.split("/").pop() ?? doc.path;
  const siblings = new Set((children()[parent] ?? []).map((e) => e.name));
  const name = await askName(
    "Save As",
    "new name",
    uniqueName(own, (candidate) => candidate === own || siblings.has(candidate)),
  );
  if (!name || name === own) return null;
  const to = childPath(parent, name);
  try {
    const copied = await call(invoke<boolean>("doc_copy_as", { doc: doc.id, path: to }));
    if (!copied) return null;
  } catch (e) {
    notify({ kind: "error", text: message(e) });
    return null;
  }
  await openFile(to);
  reload(parent);
  return to;
}

/** The confirm + delete behind the project tree's Delete, shared with the Git panel. */
export async function deletePath(path: string): Promise<boolean> {
  const name = path.split("/").pop() ?? path;
  const result = await AlertDialog.show({
    title: "Delete",
    description: `Delete ${name}?`,
    actions: [
      { id: "delete", label: "Delete", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (result.action !== "delete") return false;
  try {
    const trash = await call(invoke<boolean>("fs_has_trash"));
    await call(invoke("fs_delete", { path, permanently: !trash }));
    return true;
  } catch (e) {
    notify({ kind: "error", text: message(e) });
    return false;
  }
}

/** Asks the confirmation the reference's dialog asks, then deletes (trash when there is one). */
async function deleteEntry(entry: FileEntry) {
  if (!(await deletePath(entry.path))) return;
  const dir = folderOf(entry);
  reload(dir);
  if (selected() === entry.path) selected.set(null);
}

/** One line of text through the same alert the VCS actions use; null on cancel or empty. */
async function askName(title: string, placeholder: string, defaultValue?: string): Promise<string | null> {
  const result = await promptText({
    title,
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

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** Reloads a folder's children from the server, expanded state kept as it is. */
function reload(path: string) {
  children.update((c) => {
    const next = { ...c };
    delete next[path];
    return next;
  });
  void load(path);
}

type RowPick = "new-file" | "new-dir" | "rename" | "delete" | "copy-path" | "copy-name" | "refresh" | "open-terminal";

/** One row's context menu, as the reference's project view has, reduced to the commands the shell can run. */
function showRowMenu(entry: FileEntry, at: { x: number; y: number }) {
  const dir = isDir(entry);
  const items: Array<ContextMenuItem<RowPick>> = [
    { value: "new-file", label: "New File" },
    { value: "new-dir", label: "New Folder" },
    { kind: "separator" },
    { value: "rename", label: "Rename…" },
    { value: "delete", label: "Delete…" },
    { kind: "separator" },
    { value: "copy-path", label: "Copy Path" },
    { value: "copy-name", label: "Copy File Name" },
    { kind: "separator" },
    { value: "refresh", label: "Reload from Disk" },
    { value: "open-terminal", label: "Open in Terminal" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "new-file") void createFile(folderOf(entry));
    else if (picked === "new-dir") void createDir(folderOf(entry));
    else if (picked === "rename") void renameEntry(entry);
    else if (picked === "delete") void deleteEntry(entry);
    else if (picked === "copy-path") void Clipboard.writeText(entry.path);
    else if (picked === "copy-name") void Clipboard.writeText(entry.name);
    else if (picked === "refresh") reload(dir ? entry.path : folderOf(entry));
    else if (picked === "open-terminal") openInTerminal(dir ? entry.path : folderOf(entry));
  });
}

/** Opens the Terminal window on the folder: the panel spawns where this says. */
function openInTerminal(dir: string) {
  void import("../panels/terminal").then(({ setTerminalCwd }) => setTerminalCwd(dir));
  void runAction("toolwindow.terminal");
}

function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function RowView(props: { row: () => Row; isSelected: () => boolean }) {
  // The list recycles its cells, so the row is read where it is used, not
  // destructured once: a project switch reuses these cells for other files.
  const entry = () => props.row().entry;
  const depth = () => props.row().depth;
  const dir = () => isDir(entry());
  const open = () => !!expanded()[entry().path];
  const loading = () => dir() && open() && children()[entry().path] === null;
  // IDEA's "excluded" look: ignored / excluded entries are dimmed.
  const dim = () => entry().ignored || entry().excluded || entry().hidden;
  const nameClass = () => "text-[12px] truncate " + (dim() ? "text-fg-muted" : "text-fg");
  // A file-type icon keeps its own palette; the folder's is the theme's icon ink.
  const iconSrc = () => (dir() ? folderIcon() : fileIconFor(entry().name));
  const iconTint = () => (dir() ? "fg-icon" : undefined);
  return (
    <View
      class={
        "flex-row items-center gap-1 rounded-sm px-2 hover:bg-bg-tree-hover " +
        (props.isSelected() ? "bg-bg-tree-selected" : "")
      }
      style={{ height: metrics.row, paddingLeft: 8 + depth() * 12 }}
      onPress={(e) => {
        const current = entry();
        selected.set(current.path);
        if (e.clickCount === 2) {
          if (dir()) toggle(current.path);
          else void openFile(current.path);
        } else if (!dir()) {
          void openFile(current.path);
        }
      }}
      onContextMenu={(e) => showRowMenu(entry(), e.pagePosition)}
    >
      {dir() ? <Chevron open={open()} /> : <View class="w-[10px]" />}
      <Image
        src={iconSrc()}
        style={{ width: 16, height: 16, ...(iconTint() ? { tintColor: token(iconTint()!) } : {}) }}
      />
      <Text class={nameClass()}>{entry().name}</Text>
      <If when={loading()}>
        <Text class="text-[11px] text-fg-muted">…</Text>
      </If>
    </View>
  );
}

type OptionPick = "showHidden" | "showExcluded" | "foldersFirst";

/**
 * The Project header, as the reference's own reads: Select Opened File,
 * Expand Selected, Collapse All and an Options menu, in that order. Left out,
 * with the reason: the pane switcher and the sort / behavior options run off
 * view modes and settings this shell has no backend wire for, so the Options
 * menu carries only the three a folder listing answers (Show Hidden Files,
 * Show Excluded Files, Sort Folders First) and no pane switcher is drawn.
 */
function ProjectHeader() {
  const optionsMenu = (at: { x: number; y: number }) =>
    void showContextMenu<OptionPick>({
      x: at.x,
      y: at.y,
      items: [
        { value: "showHidden", label: PROJECT_OPTION_LABELS.showHidden, checked: showHidden() },
        { value: "showExcluded", label: PROJECT_OPTION_LABELS.showExcluded, checked: showExcluded() },
        { value: "foldersFirst", label: PROJECT_OPTION_LABELS.foldersFirst, checked: foldersFirst() },
      ],
    }).then((picked) => {
      if (picked === "showHidden") showHidden.set(!showHidden());
      else if (picked === "showExcluded") showExcluded.set(!showExcluded());
      else if (picked === "foldersFirst") {
        foldersFirst.set(!foldersFirst());
        children.update((c) => {
          const next: Record<string, FileEntry[] | null> = {};
          for (const [path, entries] of Object.entries(c)) next[path] = entries ? sortEntries(entries) : null;
          return next;
        });
      }
    });
  return (
    <>
      <HeaderIconButton title="Select Opened File" icon={locateIcon} onPress={() => void selectOpenedFile()} />
      <HeaderIconButton title="Expand Selected" icon={expandAllIcon} onPress={() => expandSelected()} />
      <HeaderIconButton title="Collapse All" icon={collapseAllIcon} onPress={() => collapseAll()} />
      <HeaderIconButton title="Options" icon={moreHorizontal} onPress={optionsMenu} />
    </>
  );
}

/** The header's own button: the base `Button` drops the press position, so this is the kebab button's shape. */
function HeaderIconButton(props: { title: string; icon: ImageAsset; onPress: (at: { x: number; y: number }) => void }) {
  return (
    <View
      role="button"
      accessibilityLabel={props.title}
      onPress={(e: { pagePosition: { x: number; y: number } }) => props.onPress(e.pagePosition)}
      tooltip={
        <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
          <Text class="text-[11px] text-fg-tooltip">{props.title}</Text>
        </Tooltip>
      }
      class="items-center justify-center rounded-md hover:bg-bg-hover"
      style={{ width: metrics.toolwindowHeader - 8, height: metrics.toolwindowHeader - 8 }}
    >
      <Image src={props.icon} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} />
    </View>
  );
}

function ProjectTree() {
  const root = () => projectRoot();
  const rows = () => visible();
  return (
    <View
      class="flex-1"
      focusable
      onKeyDown={(e) => {
        const current = selected();
        if (!current) return;
        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
          const next = neighbour(rows(), current, e.key === "ArrowDown" ? 1 : -1);
          if (next) selected.set(next);
        } else if (e.key === "ArrowRight") {
          const row = rows().find((r) => r.entry.path === current);
          if (row && isDir(row.entry) && !expanded()[row.entry.path]) toggle(row.entry.path);
        } else if (e.key === "ArrowLeft") {
          const row = rows().find((r) => r.entry.path === current);
          if (row && isDir(row.entry) && expanded()[row.entry.path]) toggle(row.entry.path);
        } else if (e.key === "Enter") {
          const row = rows().find((r) => r.entry.path === current);
          if (row && isDir(row.entry)) toggle(row.entry.path);
        }
      }}
    >
      <If when={!!root()} else={<Text class="p-2 text-[12px] text-fg-secondary">No project open</Text>}>
        <List
          each={rows()}
          keyExtractor={(row) => row.entry.path}
          style={{ flex: 1 }}
          ref={(r) => {
            listRef = r;
            listReady.set(!!r);
          }}
          empty={<Text class="p-2 text-[12px] text-fg-secondary">Loading…</Text>}
        >
          {(row) => <RowView row={row} isSelected={() => selected() === row().entry.path} />}
        </List>
      </If>
      <If when={!!error()}>
        <Text class="px-2 pb-1 text-[11px] text-fg-muted">{error()}</Text>
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "project",
  render: () => <ProjectTree />,
  header: () => <ProjectHeader />,
};

// The root's children load as soon as the root is known, and a new project starts
// from a clean tree: expansions, selection and cached listings belong to the one
// that closed.
let loadedRoot: string | null = null;
effect(() => {
  const root = projectRoot();
  if (!root || root === loadedRoot) return;
  loadedRoot = root;
  children.set({});
  expanded.set({});
  selected.set(null);
  error.set("");
  void load(root);
});

// A reveal scrolls its row in once the tree has laid the rows out.
effect(() => {
  const target = revealTarget();
  if (!target || !listReady() || !listRef) return;
  const index = visible().findIndex((row) => row.entry.path === target);
  if (index === -1) return;
  listRef.scrollToIndex({ index, viewPosition: 0.5, animated: false });
  revealTarget.set(null);
});
