/**
 * The Structure tool window: the outline of the file open in the editor.
 *
 * `doc_outline` returns the language server's (or, for languages without one,
 * the syntax tree's) symbols as a tree of `OutlineItem`s: name, detail, kind,
 * the identifier range navigation lands on and the children. The panel draws
 * that on the shell's Tree primitive, nested as the outline is, as the
 * desktop app's `structure` view is.
 *
 * It follows the editor's document rather than a path of its own, which is what
 * the reference does: the window always describes what the user is looking at.
 * Its view options are the reference's too: a sort menu (source order,
 * alphabetically, by kind, by visibility), the Show Fields / Show Non-Public
 * filters, a query that narrows the rows as you type, Show Inherited, and the
 * header menu's Expand All / Collapse All / Autoscroll to Source / Autoscroll
 * from Source.
 */
import { effect, signal, computed, Clipboard, Text, View } from "nsh";
import { Input, Tooltip, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { openDocument, revealLine } from "../editor/EditorArea";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import {
  applyViewFilter,
  hasFields,
  hasVisibility,
  narrowOutline,
  sortOutline,
  type OutlineItem,
  type Pos,
  type SortMode,
} from "./structureView";
import {
  inheritedMembers,
  pythonGraph,
  pythonSupertypes,
  typesIn,
  typeKey,
  type InheritedMember,
  type PythonClass,
} from "./structureInherited";
import type { HierarchyItem } from "./hierarchy";
import { openFile } from "../editor/EditorArea";
import { caret } from "../workbench/statusBar";
import { projectRoot } from "./projectRoot";
import type { Panel } from "./types";

/** A visible row: one symbol and its stable tree id. */
type Row = { item: OutlineItem; id: string; depth: number; inheritedFrom?: { owner: string; path: string } };

const outline = signal<readonly OutlineItem[]>([]);
const failure = signal("");
const loading = signal(false);
const sortMode = signal<SortMode>("source");
const showFields = signal(true);
const showNonPublic = signal(true);
const showInherited = signal(false);
const query = signal("");

/** Show Inherited: each type's inherited members by `typeKey`, as the reference's `inherited` state. */
const inherited = signal<ReadonlyMap<string, readonly InheritedMember[]> | null>(null);
/** Whether the file's server answers type hierarchy, so Show Inherited is offered at all. */
const inheritedSupported = signal(false);
/** Which file the inherited members were read for. */
let inheritedPath: string | null = null;
/** The load in flight, so a document switch drops a late answer. */
let inheritedSeq = 0;

/*
 * Python's inheritance graph, fetched once per project visit as the reference
 * caches its whole-project graph (inheritanceGraph.ts:24-28). The port keeps
 * it until the project's root changes; the reference invalidates on file and
 * index events, which this shell's panel does not hear.
 */
const isPythonPath = (path: string) => /\.pyi?$/.test(path);
let pythonClasses: { root: string; classes: PythonClass[] } | null = null;
async function pythonInheritance(root: string): Promise<PythonClass[]> {
  if (pythonClasses?.root === root) return pythonClasses.classes;
  const classes = await call(invoke<PythonClass[]>("nav_inheritance"));
  pythonClasses = { root, classes };
  return classes;
}

/** One letter per symbol kind, as the reference's outline marks them. */
const SYMBOL_GLYPH: Record<string, string> = {
  struct: "S",
  class: "C",
  interface: "I",
  trait: "T",
  enum: "E",
  enumMember: "e",
  function: "f",
  method: "m",
  constructor: "c",
  field: "F",
  property: "p",
  variable: "v",
  constant: "c",
  module: "M",
  namespace: "N",
  package: "P",
  macro: "!",
  typeAlias: "t",
  typeParameter: "T",
};

const glyph = (kind: string) => SYMBOL_GLYPH[kind] ?? "•";

/** Stable id for the collapse set: kind, name and where it starts. */
const idOf = (item: OutlineItem) => `${item.kind}:${item.name}:${item.selection_range.start.line}`;

/** Appends each type's inherited members after its own ones, as `withInherited` (outline.ts:26-52). */
const inheritedOfItem = new WeakMap<OutlineItem, InheritedMember>();
function withInherited(
  items: readonly OutlineItem[],
  map: ReadonlyMap<string, readonly InheritedMember[]> | null,
): OutlineItem[] {
  if (!map?.size) return items as OutlineItem[];
  return items.map((item) => {
    const children = withInherited(item.children, map);
    const extra = map.get(typeKey(item));
    if (!extra?.length) return children === item.children ? item : { ...item, children };
    const seen = new Set<string>();
    const added = extra.flatMap((m) => {
      const id = `${m.owner}:${m.item.kind}:${m.item.name}`;
      if (seen.has(id)) return [];
      seen.add(id);
      const copy = { ...m.item, children: [] };
      inheritedOfItem.set(copy, m);
      return [copy];
    });
    return { ...item, children: [...children, ...added] };
  });
}

/** The outline after the view options: the reference applies filter, then sort, then the inherited members. */
const shown = computed(() => {
  let items = applyViewFilter(outline(), { fields: showFields(), nonPublic: showNonPublic() });
  items = withInherited(items, inherited());
  items = narrowOutline(items, query());
  return sortOutline(items, sortMode());
});

function flattenIds(items: readonly OutlineItem[], into: Row[], depth = 0) {
  for (const item of items) {
    const id = idOf(item);
    const member = inheritedOfItem.get(item);
    into.push(
      member ? { item, id, depth, inheritedFrom: { owner: member.owner, path: member.path } } : { item, id, depth },
    );
    if (item.children.length) flattenIds(item.children, into, depth + 1);
  }
  return into;
}

/** Every shown symbol by tree id, for the row renderer's lookups. */
const byId = computed(() => new Map(flattenIds(shown(), []).map((r) => [r.id, r.item])));

/** Every shown inherited member by tree id, so its row names its owner and its press opens the declaring file. */
const inheritedRowById = computed(() => {
  const out = new Map<string, { owner: string; path: string; line: number }>();
  for (const r of flattenIds(shown(), []))
    if (r.inheritedFrom)
      out.set(r.id, {
        owner: r.inheritedFrom.owner,
        path: r.inheritedFrom.path,
        line: r.item.selection_range.start.line,
      });
  return out;
});

const inheritedRowOf = (id: string) => inheritedRowById().get(id) ?? null;

/** Every symbol's stable id, for the reveal and expansion sets. */
const shownIds = computed(() => flattenIds(shown(), []).map((r) => r.id));

/** The symbols the user collapsed; the outline starts fully open, as the reference's does. */
const collapsed = signal<ReadonlySet<string>>(new Set());
const expanded = computed(() => shownIds().filter((id) => !collapsed().has(id)));

/** The reference's autoscroll pair (store.ts:292-295, 313-314): to source on, from source off. */
const autoscrollToSource = signal(true);
const autoscrollFromSource = signal(false);

/** The reference's `toSource`: press a row, the editor moves (StructureView.tsx:128-146). */
function toSource(rowId: string) {
  const member = inheritedRowOf(rowId);
  if (member) {
    // The declaring file is another document, so open it and then reveal the line.
    void openFile(member.path).then(() => revealLine(member.line));
    return;
  }
  const symbol = byId().get(rowId);
  if (symbol) revealLine(symbol.selection_range.start.line);
}

/** The reference's `fromSource`: the cursor moves, the tree reveals and selects the symbol that holds it. */
function fromSource(line: number) {
  const rows = flattenIds(shown(), []);
  // The innermost symbol containing the line: the deepest row whose range holds it.
  let holder: Row | null = null;
  for (const r of rows) {
    if (r.item.selection_range.start.line <= line && line <= r.item.selection_range.end.line)
      if (!holder || r.depth > holder.depth) holder = r;
  }
  if (!holder) return;
  // Expand every ancestor of the holder, leaving the rest as they are.
  const ancestors = new Set<string>();
  let depth = holder.depth;
  for (let i = rows.indexOf(holder) - 1; i >= 0; i--) {
    const r = rows[i]!;
    if (r.depth < depth) {
      ancestors.add(r.id);
      depth = r.depth;
    }
  }
  collapsed.set(new Set([...collapsed()].filter((id) => !ancestors.has(id))));
  selected.set(holder.id);
}

/** The tree's selected symbol, owned here as the keyboard moves. */
const selected = signal<string | null>(null);

async function load() {
  const doc = openDocument();
  if (!doc) {
    outline.set([]);
    inherited.set(null);
    return;
  }
  loading.set(true);
  failure.set("");
  try {
    outline.set(await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id })));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    outline.set([]);
  } finally {
    loading.set(false);
  }
  void loadInherited();
}

/** The supertypes of the type at `pos` in `path`, through the wire both sides share. */
async function supertypesOf(path: string, pos: Pos): Promise<HierarchyItem[]> {
  if (path === (openDocument()?.path ?? "")) {
    const doc = openDocument();
    if (!doc) return [];
    return await call(
      invoke<HierarchyItem[]>("lsp_type_hierarchy", {
        request: nextRequestId(),
        doc: doc.id,
        pos,
        direction: "incoming",
      }),
    );
  }
  // The reference's `withDoc`: open the file, ask, close it again.
  const info = await call(invoke<{ id: number }>("doc_open", { path }));
  try {
    return await call(
      invoke<HierarchyItem[]>("lsp_type_hierarchy", {
        request: nextRequestId(),
        doc: info.id,
        pos,
        direction: "incoming",
      }),
    );
  } finally {
    void call(invoke("doc_close", { doc: info.id })).catch(() => {});
  }
}

/** The outline of a supertype's file, the same `withDoc` way. */
async function outlineOf(path: string): Promise<OutlineItem[]> {
  if (path === (openDocument()?.path ?? "")) {
    const doc = openDocument();
    if (!doc) return [];
    return await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id }));
  }
  const info = await call(invoke<{ id: number }>("doc_open", { path }));
  try {
    return await call(invoke<OutlineItem[]>("doc_outline", { doc: info.id }));
  } finally {
    void call(invoke("doc_close", { doc: info.id })).catch(() => {});
  }
}

/**
 * Show Inherited, as the reference's `loadInherited` (store.ts:110-141): probe
 * the first type once, then read every type's supertypes' members. A server
 * with no type hierarchy leaves the option out, exactly as the reference's
 * `inheritedSupported` does.
 */
async function loadInherited() {
  const doc = openDocument();
  const my = ++inheritedSeq;
  if (!doc) {
    inherited.set(null);
    inheritedSupported.set(false);
    return;
  }
  if (!showInherited()) {
    inherited.set(null);
    return;
  }
  const path = doc.path;
  const types = typesIn(outline());
  if (!types.length) {
    inherited.set(null);
    inheritedSupported.set(false);
    return;
  }
  /*
   * Python needs no probe: its servers declare no type hierarchy, and the
   * reference marks the option supported from the outline alone
   * (`store.ts:213-216`). Every other language probes the first type, as the
   * reference's `probeHierarchy` does.
   */
  if (isPythonPath(path)) {
    if (!showInherited()) {
      inherited.set(null);
      return;
    }
    inheritedSupported.set(true);
    const graph = pythonGraph(await pythonInheritance(projectRoot() ?? "").catch(() => []));
    if (my !== inheritedSeq || openDocument()?.path !== path) return;
    const entries = await Promise.all(
      types.map(
        async (t) =>
          [
            typeKey(t),
            await inheritedMembers(path, t, {
              supertypes: (p, pos) => Promise.resolve(pythonSupertypes(graph, p, pos)),
              outline: outlineOf,
            }).catch(() => []),
          ] as const,
      ),
    );
    if (my !== inheritedSeq || openDocument()?.path !== path) return;
    inherited.set(new Map(entries.filter(([, m]) => m.length)));
    inheritedPath = path;
    return;
  }
  try {
    await supertypesOf(path, types[0]!.selection_range.start);
    if (my !== inheritedSeq) return;
    inheritedSupported.set(true);
  } catch {
    if (my !== inheritedSeq) return;
    inheritedSupported.set(false);
    inherited.set(null);
    return;
  }
  if (inheritedPath !== path || inherited() === null) {
    const entries = await Promise.all(
      types.map(
        async (t) =>
          [
            typeKey(t),
            await inheritedMembers(path, t, { supertypes: supertypesOf, outline: outlineOf }).catch(() => []),
          ] as const,
      ),
    );
    if (my !== inheritedSeq || openDocument()?.path !== path) return;
    inherited.set(new Map(entries.filter(([, m]) => m.length)));
    inheritedPath = path;
  }
}

/*
 * The reference's structure view has no row menu of its own; this one keeps
 * to the panel's own navigation, so a right click reaches the same place a
 * press does.
 */
function showSymbolMenu(row: TreeEntry, at: { x: number; y: number }) {
  const item = () => byId().get(row.id);
  const items: Array<ContextMenuItem<"reveal" | "copy-name">> = [
    { value: "reveal", label: "Jump to Source" },
    { kind: "separator" },
    { value: "copy-name", label: "Copy Symbol Name" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    const symbol = item();
    if (!symbol) return;
    if (picked === "reveal") revealLine(symbol.selection_range.start.line);
    else void Clipboard.writeText(symbol.name);
  });
}

function RowView(props: { row: TreeEntry }) {
  const item = () => byId().get(props.row.id);
  const member = () => inheritedRowOf(props.row.id);
  const hasChildren = () => (item()?.children.length ?? 0) > 0;
  return (
    <View
      class="flex-row items-center gap-2"
      style={{ height: metrics.row, paddingLeft: 4 + 12 * props.row.depth }}
      onContextMenu={(e) => showSymbolMenu(props.row, e.pagePosition)}
    >
      <If when={hasChildren()}>
        <Chevron open={expanded().includes(props.row.id)} />
      </If>
      <Text class="text-[11px] text-fg-icon" style={{ width: 12 }}>
        {glyph(item()?.kind ?? "")}
      </Text>
      {/* Tree rows: fs-ui 13px name, detail inherits the row size in the
           reference's `.detail` (Tree.module.css:303; StructureView.module.css:51-56). */}
      <Text class="text-[13px] text-fg truncate">{props.row.label}</Text>
      <If when={!!item()?.detail}>
        <Text class="text-[13px] text-fg-subtle truncate">{item()?.detail ?? ""}</Text>
      </If>
      <If when={!!member()}>
        {/* The reference's inherited row: `↑owner` naming the supertype (StructureView.tsx:162). */}
        <Text class="text-[13px] text-fg-subtle truncate">{`↑${member()!.owner}`}</Text>
      </If>
    </View>
  );
}

function EmptyStructure() {
  const text = () => {
    if (!openDocument()) return "No file is open";
    if (loading()) return "Reading outline…";
    if (query().trim() && outline().length) return "No matches";
    return "No structure to show";
  };
  return (
    <View class="flex-1 items-center justify-center">
      {/* Empty states: fs-ui 13px fg-muted (Feedback.module.css:79-93,110-113). */}
      <Text class="text-[13px] text-fg-muted">{text()}</Text>
    </View>
  );
}

const SORT_LABEL: Record<SortMode, string> = {
  source: "Source Order",
  name: "Sort Alphabetically",
  kind: "Sort by Kind",
  visibility: "Sort by Visibility",
};

/** Chevron for a symbol row with children: the Tree draws none on macOS, so the row draws its own. */
function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

/** The reference's View Options menu: the sort entries, then the Show ones. */
function showOptionsMenu(at: { x: number; y: number }) {
  type Choice = "source" | "name" | "kind" | "visibility" | "fields" | "nonPublic" | "inherited" | "header";
  const items: ContextMenuItem<Choice>[] = [];
  items.push({ label: SORT_LABEL.source, value: "source", checked: sortMode() === "source" });
  items.push({ label: SORT_LABEL.name, value: "name", checked: sortMode() === "name" });
  items.push({ label: SORT_LABEL.kind, value: "kind", checked: sortMode() === "kind" });
  if (hasVisibility(outline()))
    items.push({ label: SORT_LABEL.visibility, value: "visibility", checked: sortMode() === "visibility" });
  const show: ContextMenuItem<Choice>[] = [];
  if (hasFields(outline()) || !showFields())
    show.push({ label: "Show Fields", value: "fields", checked: showFields() });
  if (hasVisibility(outline()) || !showNonPublic())
    show.push({ label: "Show Non-Public", value: "nonPublic", checked: showNonPublic() });
  if (inheritedSupported() || showInherited())
    show.push({ label: "Show Inherited", value: "inherited", checked: showInherited() });
  if (show.length) items.push({ kind: "separator" }, { label: "Show", value: "header", disabled: true }, ...show);
  void showContextMenu<Choice>({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null || picked === "header") return;
    if (picked === "fields") showFields.set(!showFields());
    else if (picked === "nonPublic") showNonPublic.set(!showNonPublic());
    else if (picked === "inherited") {
      showInherited.set(!showInherited());
      void loadInherited();
    } else sortMode.set(picked);
  });
}

/** A header button that anchors its menu where it was pressed: the base `Button` drops the press position, so this is the kebab button's shape. */
function HeaderButton(props: {
  label: string;
  title: string;
  onPress: (e: { pagePosition: { x: number; y: number } }) => void;
}) {
  return (
    <View
      role="button"
      accessibilityLabel={props.label}
      onPress={props.onPress}
      tooltip={
        <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
          <Text class="text-[11px] text-fg-tooltip">{props.title}</Text>
        </Tooltip>
      }
      class="flex-row items-center rounded-md px-2 hover:bg-bg-hover"
      style={{ height: 24 }}
    >
      {/* Header text buttons: fs-ui 13px fg-secondary. */}
      <Text class="text-[13px] text-fg-secondary">{props.label}</Text>
    </View>
  );
}

/** The panel's kebab menu, the reference's header menu (store.ts:425-453): expand, collapse, autoscroll. */
function showHeaderMenu(at: { x: number; y: number }) {
  type Choice = "expand" | "collapse" | "toSource" | "fromSource";
  const items: ContextMenuItem<Choice>[] = [
    { label: "Expand All", value: "expand" },
    { label: "Collapse All", value: "collapse" },
    { kind: "separator" },
    { label: "Autoscroll to Source", value: "toSource", checked: autoscrollToSource() },
    { label: "Autoscroll from Source", value: "fromSource", checked: autoscrollFromSource() },
  ];
  void showContextMenu<Choice>({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "expand") collapsed.set(new Set());
    else if (picked === "collapse")
      collapsed.set(
        new Set(shownIds().filter((id) => flattenIds(shown(), []).find((r) => r.id === id)?.item.children.length)),
      );
    else if (picked === "toSource") autoscrollToSource.set(!autoscrollToSource());
    else if (picked === "fromSource") autoscrollFromSource.set(!autoscrollFromSource());
  });
}

function StructureHeader() {
  const label = () =>
    sortMode() === "source" ? "Sort" : sortMode() === "name" ? "A→Z" : sortMode() === "kind" ? "Kind" : "Visibility";
  return (
    <>
      <HeaderButton label="Sort" title="View Options" onPress={(e) => showOptionsMenu(e.pagePosition)} />
      {/* The sort status: fs-small 12px fg-muted (StructureView.module.css:111-117). */}
      <Text class="text-[12px] text-fg-muted" accessibilityLabel={`Sorted by ${SORT_LABEL[sortMode()]}`}>
        {label()}
      </Text>
      <HeaderButton label="⋯" title="Header Menu" onPress={(e) => showHeaderMenu(e.pagePosition)} />
    </>
  );
}

function StructurePanel() {
  // Reloads whenever another document is shown; `doc_outline` is cheap, and the
  // backend answers from the language server's cache for an unchanged file.
  effect(() => {
    const doc = openDocument();
    void doc;
    void load();
  });
  // The reference's Autoscroll from Source: the caret moves, the tree follows (StructureView.tsx:248, 266-271).
  effect(() => {
    if (!autoscrollFromSource()) return;
    const at = caret();
    const doc = openDocument();
    void doc;
    if (at) fromSource(at.line);
  });
  const toItems = (items: readonly OutlineItem[]): TreeItem[] =>
    items.map((item) => ({
      id: idOf(item),
      label: item.name,
      children: item.children.length ? toItems(item.children) : undefined,
    }));
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Input
          value={query()}
          placeholder="Type to filter symbols"
          accessibilityLabel="Filter symbols"
          onChange={(e) => query.set(e.value)}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[13px] text-fg"
          style={{ height: 20 }}
        />
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[12px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <Tree
        class="flex-1"
        items={toItems(shown())}
        expanded={expanded()}
        selected={selected()}
        onSelectedChange={(e) => selected.set(e.selected)}
        onExpandedChange={(e) => collapsed.set(new Set(shownIds().filter((id) => !e.expanded.includes(id))))}
        onItemPress={(e) => {
          if (e.clicks > 1) return;
          // The reference's tree: a selection change navigates only when Autoscroll
          // to Source is on (StructureView.tsx:214-216); an activate always does.
          if (autoscrollToSource()) toSource(e.id);
        }}
        accessibilityLabel="Structure"
        itemClass="rounded-sm hover:bg-bg-tree-hover"
        renderItem={(row) => <RowView row={row} />}
        empty={<EmptyStructure />}
      />
    </View>
  );
}

export const panel: Panel = {
  id: "structure",
  render: () => <StructurePanel />,
  header: () => <StructureHeader />,
};
