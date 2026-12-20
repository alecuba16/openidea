/**
 * The Structure tool window: the outline of the file open in the editor.
 *
 * `doc_outline` returns the language server's (or, for languages without one,
 * the syntax tree's) symbols as a tree of `OutlineItem`s: name, detail, kind,
 * the identifier range navigation lands on and the children. The panel is a
 * flattened tree of that, as the desktop app's `structure` view is.
 *
 * It follows the editor's document rather than a path of its own, which is what
 * the reference does: the window always describes what the user is looking at.
 * Its view options are the reference's too: a sort menu (source order,
 * alphabetically, by kind, by visibility), the Show Fields / Show Non-Public
 * filters and a query that narrows the rows as you type.
 */
import { effect, signal, computed, Clipboard, List, Text, View } from "nsh";
import { Input, Tooltip } from "nsh/base";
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

/** A visible row: one symbol and how deep it sits under the expanded ones. */
type Row = { item: OutlineItem; depth: number; id: string };

const outline = signal<readonly OutlineItem[]>([]);
const collapsed = signal<ReadonlySet<string>>(new Set());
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

function flatten(items: readonly OutlineItem[], depth: number, into: Row[]) {
  for (const item of items) {
    const id = idOf(item);
    into.push({ item, depth, id });
    if (item.children.length && !collapsed().has(id)) flatten(item.children, depth + 1, into);
  }
  return into;
}

const rows = computed((): readonly Row[] => flatten(shown(), 0, []));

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
function showSymbolMenu(row: Row, at: { x: number; y: number }) {
  const items: Array<ContextMenuItem<"reveal" | "copy-name">> = [
    { value: "reveal", label: "Jump to Source" },
    { kind: "separator" },
    { value: "copy-name", label: "Copy Symbol Name" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "reveal") revealLine(row.item.selection_range.start.line);
    else void Clipboard.writeText(row.item.name);
  });
}

function RowView(props: { row: Row }) {
  const hasChildren = () => props.row.item.children.length > 0;
  const open = () => !collapsed().has(props.row.id);
  return (
    <View
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row, paddingLeft: 4 + props.row.depth * 12 }}
      onPress={() => revealLine(props.row.item.selection_range.start.line)}
      onContextMenu={(e) => showSymbolMenu(props.row, e.pagePosition)}
    >
      <View
        role={hasChildren() ? "button" : undefined}
        accessibilityLabel={hasChildren() ? (open() ? "Collapse" : "Expand") : undefined}
        onPress={() => {
          if (!hasChildren()) return;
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
        {glyph(props.row.item.kind)}
      </Text>
      <Text class="text-[12px] text-fg truncate">{props.row.item.name}</Text>
      <If when={!!props.row.item.detail}>
        <Text class="text-[11px] text-fg-secondary truncate">{props.row.item.detail ?? ""}</Text>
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
      {props.label}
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
      <List
        class="flex-1"
        each={rows()}
        keyExtractor={(row) => row.id}
        empty={<EmptyStructure />}
        accessibilityLabel="Structure"
      >
        {(row) => <RowView row={row()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "structure",
  render: () => <StructurePanel />,
  header: () => <StructureHeader />,
};
