/**
 * The Hierarchy tool window, shared by call and type hierarchies, as the
 * reference's single `hierarchy` window is (`HierarchyView.tsx` switches by
 * mode; there is no separate Type Hierarchy window to register).
 *
 * Method Hierarchy builds on the type mode: the root is the class declaring the
 * caret's method, and each class of a level is marked by whether its outline
 * declares that method (the reference marks the same, from the same outlines).
 *
 * `lsp_call_hierarchy(request, doc, pos, direction)` answers the prepared root
 * plus the level under it; `lsp_type_hierarchy(request, doc, pos, direction)`
 * answers a level the same way, and `lsp_prepare_type_hierarchy(doc, pos)`
 * names the type at the position. Every level is its own request, so an
 * expansion can be cancelled through `cancel_request` and a stale answer is
 * dropped by the generation it was asked in.
 *
 * The members section the reference's Pull/Push dialogs have is not ported:
 * `lsp_hierarchy_members` answers the Java-only pull-up / push-down moves, and
 * this window has no WorkspaceEdit preview surface to apply
 * `lsp_hierarchy_refactor` to, so listing members would promise a refactoring
 * the shell cannot run.
 */
import { computed, effect, signal, Text, View } from "nsh";
import { Button, Tree, type TreeEntry } from "nsh/base";
import { call, invoke, nextRequestId } from "../platform/ipc";
import type { DocumentInfo } from "../editor/tabs";
import { caretPosition, openDocument, openFile, revealLine } from "../editor/EditorArea";
import { TabStrip } from "./panelTabs";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";
import { typeDefinesMethod } from "../editor/structureNav";
import { createHierarchyTabs, hierarchyTitle, rootLabel, type SavedHierarchy } from "./hierarchyTabs";
import {
  CALLABLE_KINDS,
  TYPE_KINDS,
  enclosingDeclaration,
  expandable as canExpand,
  type MethodPresence,
  type OutlineItem,
  hierarchyItems,
  hierarchyRows,
  itemKey,
  methodRoot,
  targetOf,
} from "./hierarchyTree";

export type Pos = { line: number; col: number };
export type Range = { start: Pos; end: Pos };

export type HierarchyDirection = "incoming" | "outgoing";
export type HierarchyMode = "call" | "type" | "method";

export type HierarchyItem = {
  name: string;
  kind: string;
  detail: string | null;
  /** File path, or the URI of a virtual document when `uri` is set. */
  path: string;
  uri?: string | null;
  range: Range;
  selectionRange: Range;
  /** Call sites, for call hierarchy. */
  fromRanges: Range[];
  fromPath?: string | null;
};

type ReferencesIncomplete = "indexing" | "tooManyFiles" | "filesSkipped" | "serverFailed";

type CallHierarchy = {
  root?: HierarchyItem | null;
  items: HierarchyItem[];
  incomplete: ReferencesIncomplete | null;
};

export const mode = signal<HierarchyMode>("call");
export const direction = signal<HierarchyDirection>("incoming");
/** The method a method hierarchy roots on, as its outline signature names it. */
const rootMethod = signal<string | null>(null);
/** Where that method is: a reload or a direction switch asks from the method, not its class. */
const methodAt = signal<Pos | null>(null);
/** Per node: whether its class declares the root's method, or inherits it. */
const presence = signal<ReadonlyMap<string, MethodPresence>>(new Map());
const loading = signal(false);
const failure = signal("");
const incompleteNote = signal("");

/**
 * The whole hierarchy in one signal: the rows are derived from it in a single
 * step, so a new query replaces the old tree atomically instead of passing
 * through an empty state the row list would have to rebuild from.
 */
type TreeState = {
  root: HierarchyItem;
  /** Parent id → its loaded level, `ROOT` for the one under the root. */
  children: ReadonlyMap<string, readonly HierarchyItem[]>;
  /** Ids whose level failed, so they show no expand arrow rather than spinning. */
  failed: ReadonlySet<string>;
};
const tree = signal<TreeState | null>(null);

/** The level under the root, which is a node like any other with a fixed id. */
const ROOT = "root";

/** Bumped per (re)query, so answers of a replaced tree are dropped. */
let generation = 0;
/** Backend request ids in flight, cancelled when the tree they belong to is replaced. */
const inflight = new Set<number>();

/*
 * The window's content tabs, as the reference's `hierarchy.ts` store owns
 * them: a new hierarchy takes the selected tab's place unless it is pinned,
 * and each tab saves its tree while another one is selected. The live tree
 * signals below are the selected tab's; the two functions swap them.
 */
const tabState = createHierarchyTabs();

/** Restores a tab's saved tree into the live signals, as the reference's `selectHierarchyTab` does. */
function restore(saved: SavedHierarchy) {
  mode.set(saved.mode);
  direction.set(saved.direction);
  rootMethod.set(saved.root?.method ?? null);
  presence.set(new Map());
  loading.set(saved.loading);
  failure.set("");
  incompleteNote.set("");
  if (!saved.root) {
    tree.set(null);
    return;
  }
  const at = saved.root;
  const range = {
    start: { line: at.line, col: at.col },
    end: { line: at.line, col: at.col },
  };
  tree.set({
    root: {
      name: at.name,
      kind: "class",
      detail: null,
      path: at.path,
      range,
      selectionRange: range,
      fromRanges: [],
    },
    children: new Map(saved.children as ReadonlyMap<string, readonly HierarchyItem[]>),
    failed: saved.failed,
  });
  // The rows the tab left open stay open: only the ones it never had collapse.
  const t = tree()!;
  const rowsNow = hierarchyRows(
    { id: ROOT, item: t.root, ancestors: [rootKeyOf(t.root)] },
    t.children,
    new Set(saved.expanded),
    mode(),
    direction(),
  );
  collapsed.set(
    new Set(
      rowsNow
        .filter((row) => row.kind === "node")
        .map((row) => row.id)
        .filter((id) => !saved.expanded.includes(id)),
    ),
  );
  selected.set(null);
}

/** Selects a tab, saving the live tree into the one left and restoring the target's. */
function selectTab(id: number) {
  if (tabState.state().active === id) return;
  const s = savedShape();
  tabState.live(s);
  tabState.selectTab(id);
  const saved = tabState.state().live;
  if (saved) restore(saved);
  if (saved?.loading) {
    const t = tree();
    if (t) void expand(ROOT, t.root, [rootKeyOf(t.root)]);
  }
}

function cancelInflight() {
  for (const id of inflight) void call(invoke<null>("cancel_request", { id })).catch(() => {});
  inflight.clear();
}

/** Drops a stale answer: it belongs to a tree the user has already replaced. */
const stale = (asked: number) => asked !== generation;

/** Opens `path` as a backend document only for `fn`'s call, as `withDocument` does. */
async function withDocument<T>(info: DocumentInfo | null, path: string, fn: (doc: number) => Promise<T>): Promise<T> {
  if (info && info.path === path) return fn(info.id);
  const doc = await call(invoke<DocumentInfo>("doc_open", { path }));
  try {
    return await fn(doc.id);
  } finally {
    void call(invoke<null>("doc_close", { doc: doc.id })).catch(() => {});
  }
}

/** One level of the hierarchy at `pos`, as the mode's command answers it. The caller owns `request`. */
async function level(request: number, doc: number, pos: Pos): Promise<HierarchyItem[]> {
  if (mode() === "call") {
    const result = await call(
      invoke<CallHierarchy>("lsp_call_hierarchy", { request, doc, pos, direction: direction() }),
    );
    return result.items;
  }
  return await call(invoke<HierarchyItem[]>("lsp_type_hierarchy", { request, doc, pos, direction: direction() }));
}

/** Which file asks for an item's level: an outgoing call's `fromPath` is the file that makes it. */
function sourcePath(item: HierarchyItem) {
  return mode() === "call" && direction() === "outgoing" && item.fromPath ? item.fromPath : item.path;
}

/** IDEA: inside a method / class body the hierarchy is the enclosing declaration's. */
async function enclosingRoot(doc: DocumentInfo, caret: Pos): Promise<Pos | null> {
  // A method hierarchy resolves its own root from the method's outline, so the
  // enclosing-declaration retry would only ask at the class instead.
  if (mode() === "method") return null;
  try {
    const outline = await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id }));
    const decl = enclosingDeclaration(outline, caret, mode() === "call" ? CALLABLE_KINDS : TYPE_KINDS);
    return decl ? decl.selection_range.start : null;
  } catch {
    return null;
  }
}

/** Position key of the root, matching `itemKey` of the item its position resolves to. */
function rootKeyOf(item: HierarchyItem) {
  const at = item.selectionRange.start;
  return `${item.path}:${at.line}:${at.col}:${item.name}`;
}

/** A level without the items that repeat an ancestor, so cycles stay flat. */
function deduped(ancestors: readonly string[], items: readonly HierarchyItem[]) {
  const seen = new Set(ancestors);
  const level: HierarchyItem[] = [];
  for (const item of items) {
    if (seen.has(itemKey(item))) continue;
    seen.add(itemKey(item));
    level.push(item);
  }
  return level;
}

function note(reason: ReferencesIncomplete | null, word: string) {
  if (reason === "indexing") incompleteNote.set("May be incomplete: the language server is still indexing");
  else if (reason === "tooManyFiles")
    incompleteNote.set(`May be incomplete: too many files mention ${word} to search them all`);
  else if (reason === "filesSkipped") incompleteNote.set("May be incomplete: some files were too large to check");
  else if (reason === "serverFailed")
    incompleteNote.set("May be incomplete: the language server could not check this name");
  else incompleteNote.set("");
}

/**
 * How many queries are running or about to: while any is, the panel's own
 * seed must not start a competing one. A count rather than a flag, because
 * a retry chains a second query before the first's caller lets go.
 */
let running = 0;

/**
 * Sets the root and loads its level, as the reference's `showHierarchy` does:
 * the caret's symbol is the root, and the level under it is the first request.
 * A position with no symbol retries at the enclosing declaration before giving up.
 * The old tree stays until the answer replaces it, so the rows never pass
 * through an empty state the list would have to rebuild from.
 */
async function showFor(caret: Pos) {
  const doc = openDocument();
  if (!doc) return;
  running += 1;
  try {
    await showAt(caret);
    if (tree()) return;
    // Nothing at the caret: retry at the enclosing method / class.
    const at = await enclosingRoot(doc, caret);
    if (at && (at.line !== caret.line || at.col !== caret.col)) await showAt(at);
  } finally {
    running -= 1;
  }
}

/** Opens the content tab a new hierarchy takes, as the reference's `openTab` before a query. */
function openTab() {
  const before = tabState.state().active;
  const snap = savedShape();
  tabState.live(snap);
  const took = tabState.openTab();
  if (took === before) return false;
  // A tab of its own: its tree starts empty, not the one the last tab showed.
  tree.set(null);
  presence.set(new Map());
  loading.set(false);
  failure.set("");
  incompleteNote.set("");
  return true;
}

async function showAt(caret: Pos) {
  const doc = openDocument();
  if (!doc) return;
  // Cancel what is in flight first: the request below must not be one of them.
  const asked = generation + 1;
  cancelInflight();
  generation = asked;
  const request = nextRequestId();
  inflight.add(request);
  loading.set(true);
  failure.set("");
  incompleteNote.set("");
  presence.set(new Map());
  try {
    if (mode() === "method") {
      const outline = await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id }));
      const found = methodRoot(outline, caret);
      if (stale(asked)) return;
      if (!found) {
        tree.set(null);
        rootMethod.set(null);
        failure.set("No method at the caret to show the method hierarchy of");
        return;
      }
      rootMethod.set(found.method);
      methodAt.set(caret);
      // The server resolves the declaring type from the method's own position,
      // which is what makes this work where the outline nests methods under an
      // `impl` block no type kind names (Rust); the outline's type is the
      // fallback for servers that only answer at a type's declaration.
      let prepared = await call(
        invoke<HierarchyItem | null>("lsp_prepare_type_hierarchy", { doc: doc.id, pos: found.inMethod }),
      );
      if (!prepared)
        prepared = await call(
          invoke<HierarchyItem | null>("lsp_prepare_type_hierarchy", { doc: doc.id, pos: found.pos }),
        );
      if (stale(asked)) return;
      if (!prepared) {
        tree.set(null);
        return;
      }
      const items = await withDocument(doc, prepared.path, (id) =>
        call(
          invoke<HierarchyItem[]>("lsp_type_hierarchy", {
            request,
            doc: id,
            pos: { line: prepared.selectionRange.start.line, col: prepared.selectionRange.start.col },
            direction: direction(),
          }),
        ),
      );
      if (stale(asked)) return;
      tree.set({
        root: prepared,
        children: new Map([[ROOT, deduped([itemKey(prepared)], items)]]),
        failed: new Set(),
      });
      void markPresence(asked, ROOT);
    } else if (mode() === "call") {
      const result = await call(
        invoke<CallHierarchy>("lsp_call_hierarchy", {
          request,
          doc: doc.id,
          pos: caret,
          direction: direction(),
        }),
      );
      if (stale(asked)) return;
      if (!result.root) {
        tree.set(null);
        return;
      }
      tree.set({
        root: result.root,
        children: new Map([[ROOT, deduped([rootKeyOf(result.root)], result.items)]]),
        failed: new Set(),
      });
      note(result.incomplete, result.root.name);
    } else {
      const prepared = await call(
        invoke<HierarchyItem | null>("lsp_prepare_type_hierarchy", { doc: doc.id, pos: caret }),
      );
      if (stale(asked)) return;
      if (!prepared) {
        tree.set(null);
        return;
      }
      const items = await withDocument(doc, prepared.path, (id) =>
        call(
          invoke<HierarchyItem[]>("lsp_type_hierarchy", {
            request,
            doc: id,
            pos: { line: prepared.selectionRange.start.line, col: prepared.selectionRange.start.col },
            direction: direction(),
          }),
        ),
      );
      if (stale(asked)) return;
      tree.set({
        root: prepared,
        children: new Map([[ROOT, deduped([itemKey(prepared)], items)]]),
        failed: new Set(),
      });
    }
  } catch (e) {
    if (stale(asked)) return;
    // The new mode or position has nothing to show: drop the old tree rather
    // than leaving its rows under a header they do not belong to.
    tree.set(null);
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (!stale(asked)) loading.set(false);
    inflight.delete(request);
  }
}

/**
 * Marks each class of a method hierarchy level by whether its outline declares
 * the root's method, as the reference's `markPresence` does; a class whose
 * outline cannot tell (a library class, no outline) stays unmarked.
 */
async function markPresence(asked: number, parent: string) {
  const t = tree();
  const method = rootMethod();
  if (!t || !method || mode() !== "method") return;
  const nodes = t.children.get(parent) ?? [];
  const outlines = new Map<string, Promise<OutlineItem[] | null>>();
  const outlineOf = (path: string) => {
    let outline = outlines.get(path);
    if (!outline) {
      outline = withDocument(openDocument()?.path === path ? openDocument() : null, path, (doc) =>
        call(invoke<OutlineItem[]>("doc_outline", { doc })),
      ).catch(() => null);
      outlines.set(path, outline);
    }
    return outline;
  };
  const marks = await Promise.all(
    nodes.map(async (node): Promise<[string, MethodPresence] | null> => {
      const outline = await outlineOf(node.path);
      if (!outline) return null;
      // The type's own outline says whether it declares the method; where it
      // cannot tell (Rust nests methods under `impl`), the class stays unmarked.
      const defines = typeDefinesMethod(outline, node, method);
      return defines === null ? null : [`${parent}/${itemKey(node)}`, defines ? "defines" : "absent"];
    }),
  );
  if (stale(asked)) return;
  presence.update((map) => {
    const next = new Map(map);
    for (const mark of marks) if (mark) next.set(...mark);
    return next;
  });
}

/** Loads `item`'s level under its node `id`, as expanding the row asks for it. */
async function expand(id: string, item: HierarchyItem, ancestors: readonly string[]) {
  const current = tree();
  if (!current || current.children.has(id) || current.failed.has(id)) return;
  const doc = openDocument();
  const asked = generation;
  const request = nextRequestId();
  inflight.add(request);
  try {
    const at = item.selectionRange.start;
    const items = await withDocument(doc, sourcePath(item), (d) => level(request, d, at));
    if (stale(asked)) return;
    setChildren(id, ancestors, items);
    if (mode() === "method") void markPresence(asked, id);
  } catch (e) {
    if (stale(asked)) return;
    const t = tree();
    if (!t) return;
    tree.set({ ...t, failed: new Set(t.failed).add(id) });
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    inflight.delete(request);
  }
}

function setChildren(parent: string, ancestors: readonly string[], items: readonly HierarchyItem[]) {
  const t = tree();
  if (!t) return;
  tree.set({ ...t, children: new Map(t.children).set(parent, deduped(ancestors, items)) });
}

const collapsed = signal<ReadonlySet<string>>(new Set());

/** Rows in display order: kept for the presence marks and the expand ask. */
const rows = computed(() => {
  const t = tree();
  if (!t) return [];
  return hierarchyRows(
    { id: ROOT, item: t.root, ancestors: [rootKeyOf(t.root)] },
    t.children,
    collapsed(),
    mode(),
    direction(),
  );
});

/** The Tree's items: the root, its loaded levels nested under it. */
const items = computed(() => {
  const t = tree();
  if (!t) return [];
  return hierarchyItems({ id: ROOT, item: t.root, ancestors: [rootKeyOf(t.root)] }, t.children, t.failed, collapsed());
});

/** The expanded ids the Tree is shown: every node row the user did not collapse. */
const expandedIds = computed(() =>
  rows()
    .filter((row) => row.kind === "node" && !collapsed().has(row.id))
    .map((row) => row.id),
);

/** The live tree's saved shape, for a switch to snapshot into the tab left. */
const savedShape = computed<SavedHierarchy>(() => {
  const t = tree();
  return {
    mode: mode(),
    direction: direction(),
    root: t
      ? {
          name: t.root.name,
          method: rootMethod(),
          path: t.root.path,
          line: t.root.selectionRange.start.line,
          col: t.root.selectionRange.start.col,
        }
      : null,
    children: t?.children ?? new Map(),
    failed: t?.failed ?? new Set(),
    loading: loading(),
    expanded: [...expandedIds()],
  };
});

/** The row a tree id names, for the renderer's item detail and marks. */
function rowOf(id: string): Row | null {
  return rows().find((row) => row.id === id) ?? null;
}

/** The selected row of the tree, owned here and set as the keyboard moves. */
const selected = signal<string | null>(null);

/** Opens the target a press navigates to, as the reference's `hierarchyTarget` picks it. */
async function openTarget(item: HierarchyItem) {
  const { uri, path } = item;
  if (uri && !uri.startsWith("file:")) {
    failure.set(`${item.name} lives outside the project (${uri})`);
    return;
  }
  const at = targetOf(mode(), direction(), item);
  if (openDocument()?.path !== path) await openFile(path);
  revealLine(at.line);
}

type Row = ReturnType<typeof hierarchyRows>[number];

function RowView(props: { row: TreeEntry }) {
  // The tree only makes rows in view, so the row is read where it is used,
  // not destructured once: a new tree replaces the old rows under it.
  const row = () => rowOf(props.row.id);
  const item = () => row()?.item;
  const open = () => !collapsed().has(props.row.id);
  const hasChildren = () => {
    const t = tree();
    return !!t && canExpand(t.children, t.failed, props.row.id);
  };
  const kind = () => item()?.kind;
  return (
    <View class="flex-row items-center gap-2 px-2">
      <View
        role={hasChildren() ? "button" : undefined}
        accessibilityLabel={hasChildren() ? (open() ? "Collapse" : "Expand") : undefined}
        onPress={() => {
          collapsed.update((set) => {
            const next = new Set(set);
            if (next.has(props.row.id)) next.delete(props.row.id);
            else next.add(props.row.id);
            return next;
          });
        }}
        class="items-center justify-center"
        style={{ width: 12 }}
      >
        <Text class="text-[10px] text-fg-icon">{hasChildren() ? (open() ? "▾" : "▸") : ""}</Text>
      </View>
      <Text class="text-[11px] text-fg-icon" style={{ width: 12 }}>
        {kind() === "function" || kind() === "method" ? "ƒ" : kind() === "class" || kind() === "struct" ? "C" : "•"}
      </Text>
      <Text class="text-[12px] text-fg truncate">{props.row.label}</Text>
      <If when={!!item()?.detail}>
        <Text class="text-[11px] text-fg-secondary truncate">{item()?.detail ?? ""}</Text>
      </If>
      <Text class="flex-1 text-[11px] text-fg-secondary truncate">{item()?.path.split("/").pop()}</Text>
      <If when={!!row()?.recursion}>
        <Text class="text-[10px] text-fg-secondary">recursive</Text>
      </If>
      <If when={mode() === "method" && !!presence().get(props.row.id)}>
        <Text class="text-[10px] text-fg-secondary">
          {presence().get(props.row.id) === "defines" ? "declares method" : "inherits method"}
        </Text>
      </If>
    </View>
  );
}

function EmptyHierarchy() {
  const text = () => {
    if (loading()) return "Asking the language server…";
    if (!openDocument()) return "No file is open";
    if (mode() === "call") {
      return direction() === "incoming"
        ? "No callers of the symbol at the caret"
        : "No callees of the symbol at the caret";
    }
    if (mode() === "method") {
      return direction() === "incoming" ? "No supertypes of the method's class" : "No subtypes of the method's class";
    }
    return direction() === "incoming"
      ? "No supertypes of the type at the caret"
      : "No subtypes of the type at the caret";
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

/** The mode and direction buttons, as the reference's header row has them. */
function Header() {
  return (
    <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
      <Button
        accessibilityLabel="Call Hierarchy"
        selected={mode() === "call"}
        onPress={() => setMode("call")}
        class="px-2 rounded-md hover:bg-bg-hover"
      >
        <Text class={mode() === "call" ? "text-[11px] text-accent" : "text-[11px] text-fg-secondary"}>
          Call Hierarchy
        </Text>
      </Button>
      <Button
        accessibilityLabel="Type Hierarchy"
        selected={mode() === "type"}
        onPress={() => setMode("type")}
        class="px-2 rounded-md hover:bg-bg-hover"
      >
        <Text class={mode() === "type" ? "text-[11px] text-accent" : "text-[11px] text-fg-secondary"}>
          Type Hierarchy
        </Text>
      </Button>
      <Button
        accessibilityLabel="Method Hierarchy"
        selected={mode() === "method"}
        onPress={() => setMode("method")}
        class="px-2 rounded-md hover:bg-bg-hover"
      >
        <Text class={mode() === "method" ? "text-[11px] text-accent" : "text-[11px] text-fg-secondary"}>
          Method Hierarchy
        </Text>
      </Button>
      <Button
        accessibilityLabel={mode() === "call" ? "Callers" : "Supertypes"}
        selected={direction() === "incoming"}
        onPress={() => setDirection("incoming")}
        class="px-2 rounded-md hover:bg-bg-hover"
      >
        <Text class={direction() === "incoming" ? "text-[11px] text-accent" : "text-[11px] text-fg-secondary"}>
          {mode() === "call" ? "Callers" : "Supertypes"}
        </Text>
      </Button>
      <Button
        accessibilityLabel={mode() === "call" ? "Callees" : "Subtypes"}
        selected={direction() === "outgoing"}
        onPress={() => setDirection("outgoing")}
        class="px-2 rounded-md hover:bg-bg-hover"
      >
        <Text class={direction() === "outgoing" ? "text-[11px] text-accent" : "text-[11px] text-fg-secondary"}>
          {mode() === "call" ? "Callees" : "Subtypes"}
        </Text>
      </Button>
      <View class="flex-1" />
      <Text class="text-[11px] text-fg-secondary truncate">{tree()?.root.name ?? ""}</Text>
    </View>
  );
}

/** The panel's own copy of `showFor`, so actions can trigger a fresh hierarchy. */
export async function showHierarchy(at: Pos, next?: HierarchyMode) {
  if (next) {
    mode.set(next);
    direction.set(next === "call" ? "incoming" : "outgoing");
    if (next !== "method") {
      rootMethod.set(null);
      methodAt.set(null);
    }
  }
  openTab();
  await showFor(at);
}

/** Switches mode, as the reference keeps the position and asks again. */
export function setMode(next: HierarchyMode) {
  if (mode() === next) return;
  mode.set(next);
  direction.set(next === "call" ? "incoming" : "outgoing");
  presence.set(new Map());
  if (next !== "method") {
    rootMethod.set(null);
    methodAt.set(null);
  }
  void reload();
}

/** Switches direction and reloads, as the reference's `setDirection` does. */
export function setDirection(next: HierarchyDirection) {
  if (direction() === next) return;
  direction.set(next);
  void reload();
}

async function reload() {
  const r = tree()?.root;
  if (!r) return;
  // A method hierarchy reloads from its method: the class the root names has
  // no method at its first line for the outline to find.
  if (mode() === "method") {
    const at = methodAt();
    if (!at) return;
    await showFor(at);
    return;
  }
  await showFor(r.selectionRange.start);
}

/** Seeds the window at the caret, as the reference opens it on the caret's symbol. */
async function seed() {
  const at = await caretPosition();
  if (running === 0 && !tree()) await showFor(at);
}

/** The reference's `HierarchyTabs`: one closable, pinnable tab per hierarchy. */
function HierarchyTabsStrip() {
  // The gate and the items are computed inside JSX: a component body runs once,
  // so an early return while no hierarchy is shown would keep the strip out.
  const shown = () => {
    const { tabs, active, live } = tabState.state();
    return tabs.flatMap((tab) => {
      const shownTree = tab.saved ?? (tab.id === active ? live : null);
      if (!shownTree?.root) return [];
      return [{ tab, label: hierarchyTitle(shownTree.mode, shownTree.direction, rootLabel(shownTree.root)) }];
    });
  };
  const activeId = () => tabState.state().active;
  return (
    <If when={shown().length > 0 && activeId() !== null} else={null}>
      <TabStrip
        accessibilityLabel="Hierarchies"
        items={shown().map(({ tab, label }) => ({ id: String(tab.id), label, pinned: tab.pinned }))}
        activeId={String(activeId())}
        onSelect={(id) => selectTab(Number(id))}
        onClose={(id) => closeTab(Number(id))}
        onTogglePin={(id) => {
          const tab = tabState.state().tabs.find((t) => t.id === Number(id));
          if (tab) tabState.pinTab(tab.id, !tab.pinned);
        }}
      />
    </If>
  );
}

/** Closes a tab, restoring the neighbour the reference's `closeHierarchyTab` selects. */
function closeTab(id: number) {
  const s = tabState.state();
  const at = s.tabs.findIndex((t) => t.id === id);
  if (at < 0) return;
  if (id === s.active) tabState.live(savedShape());
  tabState.closeTab(id);
  const after = tabState.state();
  if (id !== s.active) return;
  const saved = after.live;
  if (saved) restore(saved);
  // A swapped-in tree that was still loading asks again, as the reference re-runs `loadRoot`.
  if (saved?.loading) {
    const t = tree();
    if (t) void expand(ROOT, t.root, [rootKeyOf(t.root)]);
  }
}

function HierarchyPanel() {
  // Seeds the window when it opens with no tree; a running query is not a
  // missing one, so the guard is re-checked after the caret is read.
  effect(() => {
    const doc = openDocument();
    void doc;
    if (!tree() && doc && running === 0) void seed();
  });
  // A level the tree shows as expandable but has not loaded yet is asked for
  // here, whether the expansion came from a press or from a reveal.
  effect(() => {
    const t = tree();
    void items();
    if (!t) return;
    for (const row of rows()) {
      if (row.kind !== "node" || collapsed().has(row.id)) continue;
      if (!t.children.has(row.id) && !t.failed.has(row.id)) void expand(row.id, row.item, row.ancestors);
    }
  });
  return (
    <View class="flex-1">
      <HierarchyTabsStrip />
      <Header />
      <If when={!!incompleteNote()}>
        <View class="px-2">
          <Text class="text-[11px] text-fg-secondary">{incompleteNote()}</Text>
        </View>
      </If>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <Tree
        class="flex-1"
        items={items()}
        expanded={expandedIds()}
        selected={selected()}
        onSelectedChange={(e) => selected.set(e.selected)}
        onExpandedChange={(e) =>
          collapsed.set(
            new Set(
              rows()
                .filter((row) => row.kind === "node" && !e.expanded.includes(row.id))
                .map((row) => row.id),
            ),
          )
        }
        // The reference's row press opens the target: a single press, every
        // time, as the reference's `show` does.
        onItemPress={(e) => {
          const row = rowOf(e.id);
          if (row && e.clicks < 2) void openTarget(row.item);
        }}
        onAction={(e) => {
          const row = rowOf(e.id);
          if (row) void openTarget(row.item);
        }}
        itemClass="rounded-sm hover:bg-bg-tree-hover selected:bg-bg-tree-selected"
        renderItem={(row) => <RowView row={row} />}
        empty={<EmptyHierarchy />}
        accessibilityLabel={
          mode() === "call" ? "Call hierarchy" : mode() === "type" ? "Type hierarchy" : "Method hierarchy"
        }
      />
    </View>
  );
}

export const panel: Panel = {
  id: "hierarchy",
  render: () => <HierarchyPanel />,
};
