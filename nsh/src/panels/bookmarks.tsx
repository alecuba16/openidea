/**
 * The Bookmarks tool window: line bookmarks and path bookmarks, per project.
 *
 * The reference keeps these in `localStorage` rather than the backend
 * (`src/features/search/bookmarks/store.ts`), so this panel uses nsh's `Storage`
 * module, which is the same thing on every target: persistent, per app, and
 * shared between windows. The key includes the project root, so two projects do
 * not mix their bookmarks, as the reference's per-project key does.
 *
 * Ported: line bookmarks with their text, a description, the mnemonic letters
 * and the default list. Not ported yet: named multiple lists and path (file /
 * folder) bookmarks, which need project-tree and editor-tab context menus this
 * port has not built.
 */
import { computed, effect, signal, Clipboard, Storage, Text, View } from "nsh";
import { Button, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { promptText } from "../editor/promptText";
import { caretLine, openDocument, revealLine } from "../editor/EditorArea";
import { projectRoot } from "./project";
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
};

const MNEMONICS = [..."1234567890", ..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"];

export const bookmarks = signal<readonly Bookmark[]>([]);
const loaded = signal(false);
const failure = signal("");

/** The reference's per-project key, with the root in it. */
const storageKey = () => `openidea.bookmarks:${projectRoot() ?? ""}`;

const idOf = (b: Bookmark) => `${b.path}:${b.line}`;

async function load() {
  loaded.set(false);
  const root = projectRoot();
  if (!root) {
    bookmarks.set([]);
    loaded.set(true);
    return;
  }
  try {
    const raw = await Storage.getItem(storageKey());
    bookmarks.set(raw ? (JSON.parse(raw) as Bookmark[]) : []);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    bookmarks.set([]);
  } finally {
    loaded.set(true);
  }
}

async function persist(next: readonly Bookmark[]) {
  bookmarks.set(next);
  try {
    await Storage.setItem(storageKey(), JSON.stringify(next));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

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
  if (list.some((b) => b.path === doc.path && b.line === line)) return;
  const text = doc.text.split("\n")[line] ?? "";
  const next: Bookmark = {
    path: doc.path,
    line,
    text,
    created: Date.now(),
    mnemonic: nextMnemonic(list),
  };
  await persist([...list, next]);
}

async function remove(bookmark: Bookmark) {
  await persist(bookmarks().filter((b) => idOf(b) !== idOf(bookmark)));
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
  const at = list.findIndex((b) => idOf(b) === idOf(bookmark));
  if (at === -1) return;
  await persist([...list.slice(0, at), { ...list[at]!, description: description || undefined }, ...list.slice(at + 1)]);
}

/*
 * The row's menu, as the reference's bookmarks view has. Move to Another
 * List is left out: this port has the default list only.
 */
function showBookmarkMenu(bookmark: Bookmark, at: { x: number; y: number }) {
  const items: Array<ContextMenuItem<"jump" | "rename" | "copy-path" | "delete">> = [
    { value: "jump", label: "Jump to Source" },
    { value: "rename", label: "Rename…" },
    { kind: "separator" },
    { value: "copy-path", label: "Copy Path" },
    { kind: "separator" },
    { value: "delete", label: "Delete Bookmark" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "jump") void openBookmark(bookmark);
    else if (picked === "rename") void describe(bookmark);
    else if (picked === "copy-path") void Clipboard.writeText(bookmark.path);
    else if (picked === "delete") void remove(bookmark);
  });
}

/** Toggles the caret's line bookmark: the Navigate menu's entry point. */
export async function toggleAtCaret() {
  const doc = openDocument();
  if (!doc) {
    failure.set("No file is open");
    return;
  }
  const line = await caretLine();
  const existing = bookmarks().find((b) => b.path === doc.path && b.line === line);
  if (existing) {
    await remove(existing);
    return;
  }
  await addHere();
}

function RowView(props: { row: TreeEntry }) {
  const bookmark = () => bookmarkById().get(props.row.id);
  const name = () => bookmark()?.path.split("/").pop() ?? "";
  const label = () => bookmark()?.description || bookmark()?.text.trim() || "(empty line)";
  return (
    <View
      class="flex-row items-center gap-2"
      style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}
      onContextMenu={(e) => {
        const b = bookmark();
        if (b) showBookmarkMenu(b, e.pagePosition);
      }}
    >
      <Text class="text-[10px] text-fg-secondary" style={{ width: 12 }}>
        {bookmark()?.mnemonic ?? ""}
      </Text>
      <If when={props.row.folder}>
        <Chevron open={expanded().includes(props.row.id)} />
      </If>
      <If when={props.row.depth === 0}>
        {/* A file group: its own name plus how many bookmarks it holds. */}
        <Text class="text-[12px] font-medium text-fg truncate">{props.row.label}</Text>
        <Text class="text-[11px] text-fg-secondary">{String(fileCounts().get(props.row.id) ?? 0)}</Text>
      </If>
      <If when={props.row.depth > 0}>
        <Text class="text-[12px] font-medium text-fg truncate">{name()}</Text>
        <Text class="text-[11px] text-fg-secondary" style={{ width: 30 }}>
          {String((bookmark()?.line ?? 0) + 1)}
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
      </If>
    </View>
  );
}

/** Opens the bookmarked file when it is not the open one, then reveals its line. */
export async function openBookmark(bookmark: Bookmark) {
  const { openFile } = await import("../editor/EditorArea");
  if (openDocument()?.path !== bookmark.path) await openFile(bookmark.path);
  revealLine(bookmark.line);
}

function EmptyBookmarks() {
  const text = () => (loaded() ? "No bookmarks in this project" : "Reading bookmarks…");
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">{text()}</Text>
    </View>
  );
}

/** The bookmarks sorted by file then line, as the reference's view groups them. */
const sorted = computed(() => [...bookmarks()].sort((a, b) => a.path.localeCompare(b.path) || a.line - b.line));

/** Every bookmark by tree id (`<path>:<line>`), for the row renderer. */
const bookmarkById = computed(() => new Map(sorted().map((b) => [idOf(b), b])));

/** How many bookmarks each file holds, shown on its group row. */
const fileCounts = computed(() => {
  const counts = new Map<string, number>();
  for (const b of sorted()) counts.set(b.path, (counts.get(b.path) ?? 0) + 1);
  return counts;
});

/** The tree: a file group per bookmarked file, its bookmarks under it. */
const items = computed((): TreeItem[] => {
  const byFile = new Map<string, Bookmark[]>();
  for (const b of sorted()) {
    const list = byFile.get(b.path);
    if (list) list.push(b);
    else byFile.set(b.path, [b]);
  }
  return [...byFile].map(([path, list]) => ({
    id: path,
    label: path.split("/").pop() ?? path,
    children: list.map((b) => ({ id: idOf(b), label: b.description || b.text.trim() || `(line ${b.line + 1})` })),
  }));
});

/** The file groups the user collapsed; every group starts open, as the reference's does. */
const collapsed = signal<ReadonlySet<string>>(new Set());
const expanded = computed(() => [...fileCounts().keys()].filter((path) => !collapsed().has(path)));

/** The tree's selected row, owned here as the keyboard moves. */
const selected = signal<string | null>(null);

/** Chevron for a file group row: the Tree draws none on macOS, so the row draws its own. */
function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function BookmarksPanel() {
  // Reloads when the project changes: the storage key carries its root.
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
          collapsed.set(new Set([...fileCounts().keys()].filter((p) => !e.expanded.includes(p))))
        }
        onItemPress={(e) => {
          if (e.clicks > 1) return;
          const bookmark = bookmarkById().get(e.id);
          if (bookmark) void openBookmark(bookmark);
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
  const existing = bookmarks().find((b) => b.path === doc.path && b.line === line);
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
  const next = { path: doc.path, line, text, created: Date.now(), mnemonic: picked };
  // A mnemonic is unique across the project, so taking one frees the bookmark holding it.
  await persist([...bookmarks().filter((b) => b.mnemonic !== picked && idOf(b) !== idOf(next)), next]);
  if (taken) notify({ kind: "info", text: `Bookmark ${picked} moved to this line` });
}

export const panel: Panel = {
  id: "bookmarks",
  render: () => <BookmarksPanel />,
};
