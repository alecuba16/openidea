/**
 * The Bookmarks tool window: line bookmarks, path bookmarks and named lists,
 * per project, ported from `src/features/search/bookmarks`.
 *
 * The reference keeps these in `localStorage` rather than the backend
 * (`src/features/search/bookmarks/store.ts`), so this panel uses nsh's `Storage`
 * module, which is the same thing on every target: persistent, per app, and
 * shared between windows. The keys are the reference's own strings with the
 * project root in them (`openidea.bookmarks.v1:<root>` for line bookmarks,
 * `openidea.bookmarkLists.v1:<root>` for the lists and the file / folder
 * bookmarks), so two projects do not mix their bookmarks and a desktop
 * install's saved data reads here too.
 *
 * Ported: line bookmarks with their text, a description, the mnemonic letters,
 * named multiple lists (the default one new bookmarks go to), file and folder
 * bookmarks (added from the project tree's and the editor tabs' context menus),
 * Move to Another List, Make Default, and the delete flows with their
 * confirmations.
 */
import { computed, effect, signal, Clipboard, Storage, Text, View } from "nsh";
import { Button, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { promptText } from "../editor/promptText";
import { caretLine, openDocument, revealLine } from "../editor/EditorArea";
// From `./projectRoot`, not `./project`: `./project` imports this module for the path bookmark menu entries, so the static import would cycle.
import { projectRoot } from "./projectRoot";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import { notify } from "../platform/notifications";
import type { Panel } from "./types";

/** 0-based line plus what the user saw when they set it. */
export type Bookmark = {
  path: string;
  line: number;
  /** Line text at the time it was set. */
  text: string;
  created: number;
  /** One of `MNEMONICS`, unique across the project. */
  mnemonic?: string;
  /** Shown instead of the line text. */
  description?: string;
  /** Id of its bookmark list; the default one when unset. */
  list?: string;
};

/** A bookmarked file or folder (project view / editor tab), the reference's `PathBookmark`. */
export type PathBookmark = {
  path: string;
  dir: boolean;
  list: string;
  created: number;
};

/** A named bookmark list, the reference's `BookmarkList`. */
export type BookmarkList = { id: string; name: string };

/** Everything persisted for a project, the reference's `BookmarkData`. */
export type BookmarkData = {
  items: Bookmark[];
  paths: PathBookmark[];
  lists: BookmarkList[];
  defaultList: string;
};

export const MNEMONICS = [..."1234567890", ..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"];

/** The reference's own list id and key prefixes. */
const DEFAULT_LIST_ID = "default";
const KEY_PREFIX = "openidea.bookmarks.v1:";
const LISTS_PREFIX = "openidea.bookmarkLists.v1:";

export const bookmarks = signal<readonly Bookmark[]>([]);
export const pathBookmarks = signal<readonly PathBookmark[]>([]);
export const lists = signal<readonly BookmarkList[]>([]);
export const defaultList = signal<string>(DEFAULT_LIST_ID);
const loaded = signal(false);
const failure = signal("");

const itemsKey = () => `${KEY_PREFIX}${projectRoot() ?? ""}`;
const listsKey = () => `${LISTS_PREFIX}${projectRoot() ?? ""}`;

/** A bookmark's identity: where it points (the reference's `isSameMark`, simplified to a line's). */
const sameMark = (a: Bookmark, path: string, line: number) => a.path === path && a.line === line;

/** What a folder bookmark is keyed by, as the reference's `targetKey` tells folders from files. */
const targetKey = (b: { path: string; dir: boolean }) => (b.dir ? `${b.path}/` : b.path);

const sortPaths = (list: readonly PathBookmark[]): PathBookmark[] =>
  [...list].sort((a, b) => a.path.localeCompare(b.path));

/** Reads both keys into the panel's state, as the reference's `loadBookmarks`. */
async function load() {
  loaded.set(false);
  const root = projectRoot();
  if (!root) {
    bookmarks.set([]);
    pathBookmarks.set([]);
    lists.set([]);
    defaultList.set(DEFAULT_LIST_ID);
    loaded.set(true);
    return;
  }
  try {
    const [rawItems, rawData] = await Promise.all([Storage.getItem(itemsKey()), Storage.getItem(listsKey())]);
    const items: Bookmark[] = Array.isArray(JSON.parse(rawItems ?? "[]"))
      ? (JSON.parse(rawItems ?? "[]") as Bookmark[])
      : [];
    const parsedData = (JSON.parse(rawData ?? "null") ?? {}) as Partial<BookmarkData>;
    const next = sanitizeData(parsedData, items, root.split("/").pop() ?? root);
    bookmarks.set(next.items);
    pathBookmarks.set(next.paths);
    lists.set(next.lists);
    defaultList.set(next.defaultList);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    bookmarks.set([]);
    pathBookmarks.set([]);
    lists.set([]);
    defaultList.set(DEFAULT_LIST_ID);
  } finally {
    loaded.set(true);
  }
}

/**
 * The reference's `sanitizeData`: a list per entry with an id and a name, a
 * default list when none was saved (named for the project), path bookmarks
 * only with a known list, line bookmarks assigned the default when theirs is
 * gone.
 */
function sanitizeData(raw: Partial<BookmarkData>, items: readonly Bookmark[], projectName: string): BookmarkData {
  const out: BookmarkList[] = [];
  for (const l of Array.isArray(raw.lists) ? raw.lists : []) {
    if (l && typeof l.id === "string" && l.id && typeof l.name === "string" && !out.some((x) => x.id === l.id))
      out.push({ id: l.id, name: l.name.trim() || l.id });
  }
  if (!out.length) out.push({ id: DEFAULT_LIST_ID, name: projectName });
  const ids = new Set(out.map((l) => l.id));
  const fallback = typeof raw.defaultList === "string" && ids.has(raw.defaultList) ? raw.defaultList : out[0]!.id;
  const paths = (Array.isArray(raw.paths) ? raw.paths : [])
    .filter((b): b is PathBookmark => !!b && typeof b.path === "string")
    .map((b) => ({
      path: b.path,
      dir: b.dir === true,
      list: typeof b.list === "string" && ids.has(b.list) ? b.list : fallback,
      created: Number(b.created) || 0,
    }));
  return {
    items: items.map((b) => (b.list && ids.has(b.list) ? b : { ...b, list: fallback })),
    paths: sortPaths(paths),
    lists: out,
    defaultList: fallback,
  };
}

/** Writes both keys with what the state holds, as the reference's `updateBookmarkData`. */
async function persist(next: {
  items: readonly Bookmark[];
  paths: readonly PathBookmark[];
  lists: readonly BookmarkList[];
  defaultList: string;
}) {
  bookmarks.set(next.items);
  pathBookmarks.set(next.paths);
  lists.set(next.lists);
  defaultList.set(next.defaultList);
  try {
    await Promise.all([
      Storage.setItem(itemsKey(), JSON.stringify(next.items)),
      Storage.setItem(
        listsKey(),
        JSON.stringify({ lists: next.lists, defaultList: next.defaultList, paths: next.paths }),
      ),
    ]);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** The current data as one object, the input of every update, with the default list in place. */
const data = (): BookmarkData => {
  const all = [...lists()];
  if (!all.length) all.push({ id: DEFAULT_LIST_ID, name: projectRoot()?.split("/").pop() ?? "Bookmarks" });
  return {
    items: [...bookmarks()],
    paths: [...pathBookmarks()],
    lists: all,
    defaultList: all.some((l) => l.id === defaultList()) ? defaultList() : all[0]!.id,
  };
};

/** The first mnemonic nothing uses, or none when all 36 are taken. */
function nextMnemonic(list: readonly Bookmark[], wanted?: string): string | undefined {
  if (wanted && !list.some((b) => b.mnemonic === wanted)) return wanted;
  const used = new Set(list.map((b) => b.mnemonic).filter(Boolean));
  return MNEMONICS.find((m) => !used.has(m));
}

/** Bookmarks the open document's line can be attached to: the first free slot. */
async function addHere() {
  const doc = openDocument();
  if (!doc) {
    failure.set("No file is open");
    return;
  }
  const line = await caretLine();
  const list = bookmarks();
  if (list.some((b) => sameMark(b, doc.path, line))) return;
  const text = doc.text.split("\n")[line] ?? "";
  const next: Bookmark = {
    path: doc.path,
    line,
    text,
    created: Date.now(),
    mnemonic: nextMnemonic(list),
    list: defaultList(),
  };
  await persist({ ...data(), items: [...list, next] });
}

async function remove(bookmark: Bookmark) {
  await persist({
    ...data(),
    items: bookmarks().filter((b) => !(sameMark(b, bookmark.path, bookmark.line) && b.created === bookmark.created)),
  });
}

/** Sets the description the row shows, as the reference's Rename… does. */
async function describe(bookmark: Bookmark) {
  const result = await promptText({
    title: "Rename Bookmark",
    description: `A description for ${bookmark.path.split("/").pop() ?? bookmark.path}:${bookmark.line + 1}`,
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: {
      placeholder: "description",
      selectTextOnFocus: true,
      ...(bookmark.description ? { defaultValue: bookmark.description } : {}),
    },
  });
  if (result.action !== "ok") return;
  const description = result.value?.trim() ?? "";
  const list = bookmarks();
  const at = list.findIndex((b) => sameMark(b, bookmark.path, bookmark.line) && b.created === bookmark.created);
  if (at === -1) return;
  const next = [...list];
  next[at] = { ...next[at]!, description: description || undefined };
  await persist({ ...data(), items: next });
}

/** Error text for a proposed list name, or null when valid (the reference's `validateListName`). */
export function validateListName(all: readonly BookmarkList[], name: string, ownId?: string): string | null {
  const n = name.trim();
  if (!n) return "Name cannot be empty";
  return all.some((l) => l.id !== ownId && l.name === n) ? `A list named '${n}' already exists` : null;
}

/** The next free `listN` id, as the reference's `newListId`. */
function newListId(all: readonly BookmarkList[]): string {
  for (let i = all.length + 1; ; i++) if (!all.some((l) => l.id === `list${i}`)) return `list${i}`;
}

/** The New / Rename Bookmark List dialog, the reference's `ListNameDialog`. */
async function nameList(listId?: string, then?: (id: string) => void): Promise<void> {
  const all = lists();
  const current = listId ? all.find((l) => l.id === listId) : undefined;
  let name = current?.name ?? "";
  let error: string | null = null;
  // The alert is one shot: ask again while the name is invalid, as the
  // reference's dialog keeps its error inline.
  for (;;) {
    const result = await promptText({
      title: current ? "Rename Bookmark List" : "New Bookmark List",
      description: error,
      actions: [
        { id: "cancel", label: "Cancel", role: "cancel" },
        { id: "save", label: current ? "Rename" : "Create", role: "default" },
      ],
      input: { placeholder: "Name", selectTextOnFocus: true, defaultValue: name },
    });
    if (result.action !== "save") return;
    name = result.value?.trim() ?? "";
    error = validateListName(all, name, current?.id);
    if (!error) break;
  }
  if (current) {
    await persist({
      ...data(),
      lists: all.map((l) => (l.id === current.id ? { ...l, name } : l)),
    });
    return;
  }
  const id = newListId(all);
  await persist({ ...data(), lists: [...all, { id, name }] });
  then?.(id);
}

/** Deletes a list with its bookmarks; the default moves to the first remaining (the reference's `deleteList`). */
async function deleteList(list: BookmarkList) {
  const count =
    bookmarks().filter((b) => b.list === list.id).length + pathBookmarks().filter((p) => p.list === list.id).length;
  if (count) {
    const result = await promptText({
      title: "Delete Bookmark List",
      description:
        count === 1
          ? `Delete the list '${list.name}' with its ${count} bookmark?`
          : `Delete the list '${list.name}' with its ${count} bookmarks?`,
      actions: [
        { id: "cancel", label: "Cancel", role: "cancel" },
        { id: "delete", label: "Delete", role: "destructive" },
      ],
    });
    if (result.action !== "delete") return;
  }
  const d = data();
  let all = d.lists.filter((l) => l.id !== list.id);
  if (!all.length) all = [{ id: DEFAULT_LIST_ID, name: projectRoot()?.split("/").pop() ?? "Bookmarks" }];
  let nextDefault = d.defaultList;
  if (!all.some((l) => l.id === nextDefault)) nextDefault = all[0]!.id;
  await persist({
    items: d.items.filter((b) => b.list !== list.id),
    paths: d.paths.filter((p) => p.list !== list.id),
    lists: all,
    defaultList: nextDefault,
  });
}

/**
 * Adds `targets` to the default list, or removes them all when every one is
 * bookmarked already (the reference's `togglePathBookmarks`).
 */
export async function togglePathBookmark(targets: ReadonlyArray<{ path: string; dir: boolean }>) {
  if (!targets.length) return;
  const d = data();
  const all = targets.every((t) => d.paths.some((p) => p.path === t.path && p.dir === t.dir));
  if (all) {
    const set = new Set(targets.map(targetKey));
    await persist({ ...d, paths: d.paths.filter((p) => !set.has(targetKey(p))) });
    return;
  }
  const added = targets
    .filter((t) => !d.paths.some((p) => p.path === t.path && p.dir === t.dir))
    .map((t) => ({ path: t.path, dir: t.dir, list: d.defaultList, created: Date.now() }));
  await persist({ ...d, paths: sortPaths([...d.paths, ...added]) });
}

/**
 * Moves the bookmarks the keys name to list `to`, the reference's
 * `moveBookmarks`: a line's by its mark, a path's by its key.
 */
async function moveBookmarksTo(
  refs: ReadonlyArray<{ path: string; line?: number; dir?: boolean; created?: number }>,
  to: string,
) {
  const d = data();
  if (!d.lists.some((l) => l.id === to)) return;
  const pathKeys = new Set(
    refs
      .filter((r): r is { path: string; dir?: boolean; created?: number } => r.line === undefined)
      .map((r) => targetKey({ path: r.path, dir: r.dir === true })),
  );
  await persist({
    ...d,
    items: d.items.map((b) =>
      refs.some((r) => r.line !== undefined && sameMark(b, r.path, r.line) && r.created === b.created)
        ? { ...b, list: to }
        : b,
    ),
    paths: d.paths.map((p) => (pathKeys.has(targetKey(p)) ? { ...p, list: to } : p)),
  });
}

/**
 * Puts `files` into a new list, the reference's Bookmark Open Tabs: one file
 * bookmark per file, so one in another list moves.
 */
export async function bookmarkOpenTabs() {
  const { openDocuments } = await import("../editor/tabs");
  const files = openDocuments()
    .map((doc) => doc.path)
    .filter((path, i, all) => all.indexOf(path) === i);
  if (!files.length) return;
  await nameList(undefined, async (id) => {
    const d = data();
    const keys = new Set(files.map((p) => targetKey({ path: p, dir: false })));
    const moved = d.paths.map((p) => (keys.has(targetKey(p)) ? { ...p, list: id } : p));
    const have = new Set(moved.map(targetKey));
    const added = files
      .filter((p) => !have.has(targetKey({ path: p, dir: false })))
      .map((p) => ({ path: p, dir: false, list: id, created: Date.now() }));
    await persist({ ...d, paths: sortPaths([...moved, ...added]) });
  });
}

/*
 * The row's menu, as the reference's bookmarks view builds from the node. The
 * submenu picks arrive as their own values, the list ids, so `Move` handles
 * them apart from the entries that name themselves.
 */
async function showBookmarkMenu(bookmark: Bookmark, at: { x: number; y: number }) {
  const items: Array<ContextMenuItem<string>> = [
    { value: "jump", label: "Jump to Source" },
    { value: "rename", label: "Rename…" },
    ...(lists().length > 1
      ? ([
          { kind: "separator" },
          { value: "move", label: "Move to Another List", submenu: moveItems(bookmark) },
        ] as Array<ContextMenuItem<string>>)
      : []),
    { kind: "separator" },
    { value: "copy-path", label: "Copy Path" },
    { kind: "separator" },
    { value: "delete", label: "Delete Bookmark" },
  ];
  const picked = await showContextMenu<string>({ x: at.x, y: at.y, items });
  if (picked === null) return;
  if (picked === "jump") void openBookmark(bookmark);
  else if (picked === "rename") void describe(bookmark);
  else if (picked === "copy-path") void Clipboard.writeText(bookmark.path);
  else if (picked === "delete") void remove(bookmark);
  else void moveBookmarksTo([bookmark], picked);
}

/** The Move to Another List submenu, the reference's `moveMenu`. */
function moveItems(target: { path: string; line?: number; dir?: boolean; created?: number; list?: string }) {
  return lists().map((l) => ({
    value: l.id,
    label: l.name,
    disabled: target.list === l.id,
  }));
}

/** The list row's menu, the reference's `listMenu`. */
type ListPick = "new" | "rename" | "default" | "delete";

async function showListMenu(list: BookmarkList, isDefault: boolean, count: number, at: { x: number; y: number }) {
  const items: Array<ContextMenuItem<ListPick>> = [
    { value: "new", label: "New List…" },
    { value: "rename", label: "Rename List…" },
    { value: "default", label: "Make Default", disabled: isDefault },
    { kind: "separator" },
    { value: "delete", label: "Delete List" },
  ];
  const picked = await showContextMenu<ListPick>({ x: at.x, y: at.y, items });
  if (picked === null) return;
  if (picked === "new") void nameList();
  else if (picked === "rename") void nameList(list.id);
  else if (picked === "default") void persist({ ...data(), defaultList: list.id });
  else if (picked === "delete") void deleteList(list);
  void count;
}

/** A file or folder bookmark row's menu, the reference's node menu; `Move` picks arrive as list ids. */
async function showPathMenu(bookmark: PathBookmark, at: { x: number; y: number }) {
  const items: Array<ContextMenuItem<string>> = [
    ...(bookmark.dir ? [] : ([{ value: "jump", label: "Jump to Source" }] as Array<ContextMenuItem<string>>)),
    ...(lists().length > 1
      ? ([
          {
            value: "move",
            label: "Move to Another List",
            submenu: moveItems({ ...bookmark, list: bookmark.list }),
          },
        ] as Array<ContextMenuItem<string>>)
      : []),
    { kind: "separator" },
    { value: "copy-path", label: "Copy Path" },
    { kind: "separator" },
    { value: "delete", label: "Delete Bookmark" },
  ];
  const picked = await showContextMenu<string>({ x: at.x, y: at.y, items });
  if (picked === null) return;
  if (picked === "jump" && !bookmark.dir) void openFile(bookmark.path);
  else if (picked === "copy-path") void Clipboard.writeText(bookmark.path);
  else if (picked === "delete") {
    const set = new Set([targetKey(bookmark)]);
    void persist({ ...data(), paths: pathBookmarks().filter((p) => !set.has(targetKey(p))) });
  } else void moveBookmarksTo([bookmark], picked);
}

/** Opens the bookmarked file when it is not the open one, then reveals its line. */
export async function openBookmark(bookmark: Bookmark) {
  const { openFile } = await import("../editor/EditorArea");
  if (openDocument()?.path !== bookmark.path) await openFile(bookmark.path);
  revealLine(bookmark.line);
}

/** Opens a path bookmark: a file opens, a folder reveals in the Project view. */
async function openFile(path: string) {
  const { openFile } = await import("../editor/EditorArea");
  await openFile(path);
}

/** Toggles the caret's line bookmark: the Navigate menu's entry point. */
export async function toggleAtCaret() {
  const doc = openDocument();
  if (!doc) {
    failure.set("No file is open");
    return;
  }
  const line = await caretLine();
  const existing = bookmarks().find((b) => sameMark(b, doc.path, line));
  if (existing) {
    await remove(existing);
    return;
  }
  await addHere();
}

function RowView(props: { row: TreeEntry }) {
  const node = () => nodeById().get(props.row.id);
  const bookmark = () => {
    const n = node();
    return n?.kind === "mark" ? n.bookmark : null;
  };
  const label = () => bookmark()?.description || bookmark()?.text.trim() || "(empty line)";
  return (
    <View
      class="flex-row items-center gap-2"
      style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}
      onContextMenu={(e) => {
        const n = node();
        if (n?.kind === "mark") showBookmarkMenu(n.bookmark, e.pagePosition);
        else if (n?.kind === "folder" || n?.kind === "file") showPathMenu(n.bookmarked, e.pagePosition);
        else if (n?.kind === "list") showListMenu(n.list, n.id === defaultList(), n.count, e.pagePosition);
      }}
    >
      <Text class="text-[10px] text-fg-secondary" style={{ width: 12 }}>
        {bookmark()?.mnemonic ?? ""}
      </Text>
      <If when={props.row.folder}>
        <Chevron open={expanded().includes(props.row.id)} />
      </If>
      <If when={node()?.kind === "list"}>
        {() => {
          const n = node() as Extract<TreeNode, { kind: "list" }>;
          return (
            <>
              <Text class="text-[12px] font-medium text-fg truncate">{n.list.name}</Text>
              <Text class="text-[11px] text-fg-secondary">
                {`${n.count}${n.id === defaultList() ? " · default" : ""}`}
              </Text>
            </>
          );
        }}
      </If>
      <If when={node()?.kind === "file" || node()?.kind === "folder"}>
        {() => {
          const n = node() as Extract<TreeNode, { kind: "file" | "folder" }>;
          return (
            <>
              <Text class="text-[12px] text-fg truncate">{props.row.label}</Text>
              <Text class="flex-1 text-[11px] text-fg-secondary truncate">{n.dir}</Text>
            </>
          );
        }}
      </If>
      <If when={node()?.kind === "mark"}>
        {() => {
          const n = node() as Extract<TreeNode, { kind: "mark" }>;
          return (
            <>
              <Text class="text-[12px] font-medium text-fg truncate">{n.name}</Text>
              <Text class="text-[11px] text-fg-secondary" style={{ width: 30 }}>
                {String(n.bookmark.line + 1)}
              </Text>
              <Text class="flex-1 text-[11px] text-fg-secondary truncate">{label()}</Text>
              <Button
                accessibilityLabel="Remove bookmark"
                onPress={() => {
                  const b = bookmark();
                  if (b) void remove(b);
                }}
                class="px-1 rounded-sm"
              >
                <Text class="text-[11px] text-fg-secondary">✕</Text>
              </Button>
            </>
          );
        }}
      </If>
    </View>
  );
}

function EmptyBookmarks() {
  const text = () => (loaded() ? "No bookmarks in this project" : "Reading bookmarks…");
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">{text()}</Text>
    </View>
  );
}

/** One tree node: a list, a bookmarked file or folder, or a line mark. */
type TreeNode =
  | { kind: "list"; id: string; list: BookmarkList; count: number }
  | { kind: "file"; id: string; bookmarked: PathBookmark; name: string; dir: string }
  | { kind: "folder"; id: string; bookmarked: PathBookmark; name: string; dir: string }
  | { kind: "mark"; id: string; bookmark: Bookmark; name: string };

/** The tree: one root per list, its folder and file bookmarks, each file its marks. */
const nodes = computed((): TreeNode[] => {
  const out: TreeNode[] = [];
  for (const list of lists()) {
    const items = bookmarks().filter((b) => (b.list ?? defaultList()) === list.id);
    const paths = pathBookmarks().filter((p) => p.list === list.id);
    const children: TreeNode[] = [];
    for (const p of paths) {
      const rel = p.path.startsWith(`${projectRoot() ?? ""}/`)
        ? p.path.slice((projectRoot() ?? "").length + 1)
        : p.path;
      const name = rel.split("/").pop() ?? rel;
      const dir = rel.slice(0, Math.max(0, rel.length - name.length - 1));
      const node: TreeNode = p.dir
        ? { kind: "folder", id: `d:${list.id}:${p.path}`, bookmarked: p, name, dir }
        : { kind: "file", id: `f:${list.id}:${p.path}`, bookmarked: p, name, dir };
      children.push(node);
    }
    const byFile = new Map<string, Bookmark[]>();
    for (const b of items) {
      const file = byFile.get(b.path);
      if (file) file.push(b);
      else byFile.set(b.path, [b]);
    }
    for (const [path, fileMarks] of byFile) {
      const rel = path.startsWith(`${projectRoot() ?? ""}/`) ? path.slice((projectRoot() ?? "").length + 1) : path;
      const name = rel.split("/").pop() ?? rel;
      const dir = rel.slice(0, Math.max(0, rel.length - name.length - 1));
      const id = `f:${list.id}:${path}`;
      const existing = children.find((c) => c.id === id && c.kind === "file") as
        | Extract<TreeNode, { kind: "file" }>
        | undefined;
      const marks = fileMarks.map((b): TreeNode => ({
        kind: "mark",
        id: `b:${b.path}:${b.line}:${b.created}`,
        bookmark: b,
        name: b.path.split("/").pop() ?? b.path,
      }));
      if (existing) children.push(...marks);
      else
        children.push(
          { kind: "file", id, bookmarked: { path, dir: false, list: list.id, created: 0 }, name, dir },
          ...marks,
        );
    }
    out.push({
      kind: "list",
      id: `l:${list.id}`,
      list,
      count: items.length + paths.length,
    });
    childrenOf.set(list.id, children);
  }
  return out;
});

/** The children of each list node, filled by the computed above. */
const childrenOf = new Map<string, TreeNode[]>();

/** Every node by tree id, for the row renderer. */
const nodeById = computed(() => {
  const map = new Map<string, TreeNode>();
  for (const n of nodes()) {
    map.set(n.id, n);
    for (const c of childrenOf.get((n as Extract<TreeNode, { kind: "list" }>).list.id) ?? []) map.set(c.id, c);
  }
  return map;
});

/** The tree's items, nested as the nodes are. */
const items = computed((): TreeItem[] =>
  nodes().map((n) => {
    const list = (n as Extract<TreeNode, { kind: "list" }>).list;
    const children = childrenOf.get(list.id) ?? [];
    return {
      id: n.id,
      label: list.name,
      children: children.map((c): TreeItem => ({
        id: c.id,
        label:
          c.kind === "mark"
            ? c.bookmark.description || c.bookmark.text.trim() || `(line ${c.bookmark.line + 1})`
            : c.kind === "list"
              ? c.list.name
              : c.name,
      })),
    };
  }),
);

/** The roots the user collapsed; every list starts open, as the reference's does. */
const collapsed = signal<ReadonlySet<string>>(new Set());
const expanded = computed(() =>
  nodes()
    .map((n) => n.id)
    .filter((id) => !collapsed().has(id)),
);

/** The tree's selected row, owned here as the keyboard moves. */
const selected = signal<string | null>(null);

/** Chevron for a list row: the Tree draws none on macOS, so the row draws its own. */
function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function BookmarksPanel() {
  // Reloads when the project changes: the storage keys carry its root.
  effect(() => {
    const root = projectRoot();
    void root;
    void load();
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button
          accessibilityLabel="Add bookmark at the caret"
          onPress={() => void addHere()}
          class="px-2 rounded-md bg-bg-field"
        >
          <Text class="text-[11px] text-fg">Add</Text>
        </Button>
        <Button
          accessibilityLabel="New Bookmark List…"
          onPress={() => void nameList()}
          class="px-2 rounded-md bg-bg-field"
        >
          <Text class="text-[11px] text-fg">New List…</Text>
        </Button>
        <View class="flex-1" />
        <If when={!!failure()}>
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </If>
      </View>
      <Tree
        class="flex-1"
        items={items()}
        expanded={expanded()}
        selected={selected()}
        onSelectedChange={(e) => selected.set(e.selected)}
        onExpandedChange={(e) =>
          collapsed.set(
            new Set(
              nodes()
                .map((n) => n.id)
                .filter((id) => !e.expanded.includes(id)),
            ),
          )
        }
        onItemPress={(e) => {
          if (e.clicks > 1) return;
          const node = nodeById().get(e.id);
          if (!node) return;
          if (node.kind === "mark") void openBookmark(node.bookmark);
          else if (node.kind === "file" && node.bookmarked.created) void openFile(node.bookmarked.path);
          else if (node.kind === "folder") {
            void import("./project").then(({ revealInTree }) => revealInTree(node.bookmarked.path));
          }
        }}
        accessibilityLabel="Bookmarks"
        itemClass="rounded-sm hover:bg-bg-tree-hover"
        renderItem={(row) => <RowView row={row} />}
        empty={<EmptyBookmarks />}
      />
    </View>
  );
}

/**
 * Toggles the caret's line bookmark with a mnemonic the user picks, as the
 * reference's chooser does. An existing bookmark on the line is removed, which
 * is the plain toggle; a new one takes the chosen mnemonic.
 */
export async function toggleAtCaretWithMnemonic(): Promise<void> {
  const doc = openDocument();
  if (!doc) return;
  const line = await caretLine();
  const existing = bookmarks().find((b) => sameMark(b, doc.path, line));
  if (existing) {
    await remove(existing);
    return;
  }
  const { pickOne } = await import("../ui/pickOne");
  const used = new Set(
    bookmarks()
      .map((b) => b.mnemonic)
      .filter(Boolean),
  );
  const picked = await pickOne<string>({
    title: "Bookmark Mnemonic",
    items: MNEMONICS.map((m) => ({
      key: m,
      label: m,
      detail: used.has(m) ? "in use" : undefined,
      value: m,
    })),
  });
  if (!picked) return;
  const text = doc.text.split("\n")[line] ?? "";
  const taken = bookmarks().find((b) => b.mnemonic === picked);
  const next = { path: doc.path, line, text, created: Date.now(), mnemonic: picked, list: defaultList() };
  // A mnemonic is unique across the project, so taking one frees the bookmark holding it.
  const withoutTaken = bookmarks().filter(
    (b) => b.mnemonic !== picked && !(sameMark(b, next.path, next.line) && b.created === next.created),
  );
  await persist({ ...data(), items: [...withoutTaken, next] });
  if (taken) notify({ kind: "info", text: `Bookmark ${picked} moved to this line` });
}

export const panel: Panel = {
  id: "bookmarks",
  render: () => <BookmarksPanel />,
};
