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
 */
import { effect, signal, computed, Clipboard, List, Text, View } from "nsh";
import { call, invoke } from "../platform/ipc";
import { openDocument, revealLine } from "../editor/EditorArea";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type Pos = { line: number; col: number };
type Range = { start: Pos; end: Pos };

type OutlineItem = {
  name: string;
  detail: string | null;
  kind: string;
  range: Range;
  selection_range: Range;
  children: OutlineItem[];
};

/** A visible row: one symbol and how deep it sits under the expanded ones. */
type Row = { item: OutlineItem; depth: number; id: string };

const outline = signal<readonly OutlineItem[]>([]);
const collapsed = signal<ReadonlySet<string>>(new Set());
const failure = signal("");
const loading = signal(false);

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

function flatten(items: readonly OutlineItem[], depth: number, into: Row[]) {
  for (const item of items) {
    const id = idOf(item);
    into.push({ item, depth, id });
    if (item.children.length && !collapsed().has(id)) flatten(item.children, depth + 1, into);
  }
  return into;
}

const rows = computed((): readonly Row[] => flatten(outline(), 0, []));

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
  const text = () => (openDocument() ? (loading() ? "Reading outline…" : "No structure to show") : "No file is open");
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">{text()}</Text>
    </View>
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
};
