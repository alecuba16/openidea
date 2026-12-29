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
 * filters and a query that narrows the rows as you type.
 */
import { effect, signal, computed, Clipboard, Text, View } from "nsh";
import { Input, Tooltip, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke } from "../platform/ipc";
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
  type SortMode,
} from "./structureView";
import type { Panel } from "./types";

/** A visible row: one symbol and its stable tree id. */
type Row = { item: OutlineItem; id: string };

const outline = signal<readonly OutlineItem[]>([]);
const failure = signal("");
const loading = signal(false);
const sortMode = signal<SortMode>("source");
const showFields = signal(true);
const showNonPublic = signal(true);
const query = signal("");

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

/** The outline after the view options: the reference applies filter, then sort. */
const shown = computed(() => {
  let items = applyViewFilter(outline(), { fields: showFields(), nonPublic: showNonPublic() });
  items = narrowOutline(items, query());
  return sortOutline(items, sortMode());
});

function flattenIds(items: readonly OutlineItem[], into: Row[]) {
  for (const item of items) {
    const id = idOf(item);
    into.push({ item, id });
    if (item.children.length) flattenIds(item.children, into);
  }
  return into;
}

/** Every shown symbol by tree id, for the row renderer's lookups. */
const byId = computed(() => new Map(flattenIds(shown(), []).map((r) => [r.id, r.item])));

/** Every symbol's stable id, for the reveal and expansion sets. */
const shownIds = computed(() => flattenIds(shown(), []).map((r) => r.id));

/** The symbols the user collapsed; the outline starts fully open, as the reference's does. */
const collapsed = signal<ReadonlySet<string>>(new Set());
const expanded = computed(() => shownIds().filter((id) => !collapsed().has(id)));

/** The tree's selected symbol, owned here as the keyboard moves. */
const selected = signal<string | null>(null);

async function load() {
  const doc = openDocument();
  if (!doc) {
    outline.set([]);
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
      <Text class="text-[12px] text-fg truncate">{props.row.label}</Text>
      <If when={!!item()?.detail}>
        <Text class="text-[11px] text-fg-secondary truncate">{item()?.detail ?? ""}</Text>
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
      <Text class="text-[12px] text-fg-secondary">{text()}</Text>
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
  type Choice = "source" | "name" | "kind" | "visibility" | "fields" | "nonPublic" | "header";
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
  if (show.length) items.push({ kind: "separator" }, { label: "Show", value: "header", disabled: true }, ...show);
  void showContextMenu<Choice>({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null || picked === "header") return;
    if (picked === "fields") showFields.set(!showFields());
    else if (picked === "nonPublic") showNonPublic.set(!showNonPublic());
    else sortMode.set(picked);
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
      class="flex-row items-center rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
      style={{ height: 24 }}
    >
      <Text class="text-[11px] text-fg-secondary">{props.label}</Text>
    </View>
  );
}

function StructureHeader() {
  const label = () =>
    sortMode() === "source" ? "Sort" : sortMode() === "name" ? "A→Z" : sortMode() === "kind" ? "Kind" : "Visibility";
  return (
    <>
      <HeaderButton label="Sort" title="View Options" onPress={(e) => showOptionsMenu(e.pagePosition)} />
      <Text class="text-[10px] text-fg-secondary" accessibilityLabel={`Sorted by ${SORT_LABEL[sortMode()]}`}>
        {label()}
      </Text>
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
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
          style={{ height: 20 }}
        />
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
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
          const symbol = byId().get(e.id);
          if (symbol) revealLine(symbol.selection_range.start.line);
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
