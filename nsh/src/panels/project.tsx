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
import { effect, signal, Text, View, List, Image, token } from "nsh";
import type { Panel } from "./types";
import { call, invoke } from "../platform/ipc";
import { openFile } from "../editor/EditorArea";
import { metrics } from "../ui/metrics";
import { fileIconFor, folderIcon } from "../workbench/icons";

/** The project's root path; the shell sets it after `window_take_launch` or `open_project`. */
export const projectRoot = signal<string | null>(null);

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
const error = signal("");

function isDir(entry: FileEntry): boolean {
  if (entry.kind === "dir") return true;
  return entry.kind === "symlink" && entry.targetKind === "dir";
}

function sortEntries(entries: FileEntry[]): FileEntry[] {
  return [...entries].sort((a, b) => {
    const aDir = isDir(a);
    const bDir = isDir(b);
    if (aDir !== bDir) return aDir ? -1 : 1;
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
  const rootChildren = root ? children()[root] : undefined;
  if (!rootChildren) return [];
  const rows: Row[] = [];
  const walk = (entries: FileEntry[], depth: number) => {
    for (const entry of entries) {
      rows.push({ entry, depth });
      if (isDir(entry) && expanded()[entry.path]) walk(children()[entry.path] ?? [], depth + 1);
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

function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function RowView(props: { row: Row; isSelected: () => boolean }) {
  const { entry, depth } = props.row;
  const dir = isDir(entry);
  const open = () => !!expanded()[entry.path];
  const loading = () => dir && open() && children()[entry.path] === null;
  // IDEA's "excluded" look: ignored / excluded entries are dimmed.
  const dim = entry.ignored || entry.excluded || entry.hidden;
  const nameClass = "text-[12px] truncate " + (dim ? "text-fg-muted" : "text-fg");
  // A file-type icon keeps its own palette; the folder's is the theme's icon ink.
  const iconSrc = dir ? folderIcon() : fileIconFor(entry.name);
  const iconTint = dir ? "fg-icon" : undefined;
  return (
    <View
      class={
        "flex-row items-center gap-1 rounded-sm px-2 hover:bg-bg-tree-hover " +
        (props.isSelected() ? "bg-bg-tree-selected" : "")
      }
      style={{ height: metrics.row, paddingLeft: 8 + depth * 12 }}
      onPress={(e) => {
        selected.set(entry.path);
        if (e.clickCount === 2) {
          if (dir) toggle(entry.path);
          else void openFile(entry.path);
        } else if (!dir) {
          void openFile(entry.path);
        }
      }}
    >
      {dir ? <Chevron open={open()} /> : <View class="w-[10px]" />}
      <Image src={iconSrc} style={{ width: 16, height: 16, ...(iconTint ? { tintColor: token(iconTint) } : {}) }} />
      <Text class={nameClass}>{entry.name}</Text>
      <If when={loading()}>
        <Text class="text-[11px] text-fg-muted">…</Text>
      </If>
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
          empty={<Text class="p-2 text-[12px] text-fg-secondary">Loading…</Text>}
        >
          {(row) => <RowView row={row()} isSelected={() => selected() === row().entry.path} />}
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
};

// The root's children load as soon as the root is known.
effect(() => {
  const root = projectRoot();
  if (root) void load(root);
});
