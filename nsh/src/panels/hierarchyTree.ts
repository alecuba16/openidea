/**
 * The hierarchy tree's pure half: keys, targets and the flattened rows the
 * panel draws. Separate so the shape is testable without the backend.
 */
import type { HierarchyDirection, HierarchyItem, HierarchyMode, Pos } from "./hierarchy";

/** Position-unique key of an item: the same symbol always has the same one. */
export function itemKey(item: HierarchyItem): string {
  const at = item.selectionRange.start;
  return `${item.path}:${at.line}:${at.col}:${item.name}`;
}

/** A node's id: its parent chain plus its position, so the same symbol on two branches stays two nodes. */
export function idOf(parent: string, item: HierarchyItem): string {
  return `${parent}/${itemKey(item)}`;
}

/**
 * Where activating a node goes: an incoming call's first call site (as IDEA),
 * else the symbol's own identifier.
 */
export function targetOf(mode: HierarchyMode, direction: HierarchyDirection, item: HierarchyItem): Pos {
  const at =
    mode === "call" && direction === "incoming" && item.fromRanges[0]
      ? item.fromRanges[0].start
      : item.selectionRange.start;
  return at;
}

/** A node of the tree: the item, its id and the position keys of its ancestors (cycle detection). */
export type Node = {
  id: string;
  item: HierarchyItem;
  ancestors: readonly string[];
  /** The item repeats an ancestor: kept a leaf, marked "recursive". */
  recursion: boolean;
};

/** One visible row: a node, its depth, and whether it can expand. */
export type Row = {
  id: string;
  depth: number;
  item: HierarchyItem;
  ancestors: readonly string[];
  recursion: boolean;
  /** A loaded level below exists; a leaf shows no expand arrow. */
  kind: "node" | "leaf";
};

/** The tree's rows: the root, then the expanded levels under it, in display order. */
export function hierarchyRows(
  root: { id: string; item: HierarchyItem; ancestors: readonly string[] },
  children: ReadonlyMap<string, readonly HierarchyItem[]>,
  collapsed: ReadonlySet<string>,
  _mode: HierarchyMode,
  _direction: HierarchyDirection,
): Row[] {
  const out: Row[] = [];
  const walk = (node: { id: string; item: HierarchyItem; ancestors: readonly string[] }, depth: number) => {
    const level = children.get(node.id);
    const kind = level === undefined || level.length === 0 ? "leaf" : "node";
    out.push({ id: node.id, depth, item: node.item, ancestors: node.ancestors, recursion: false, kind });
    if (!level || collapsed.has(node.id)) return;
    for (const item of level) {
      const key = itemKey(item);
      const id = idOf(node.id, item);
      if (node.ancestors.includes(key)) {
        out.push({ id, depth: depth + 1, item, ancestors: [...node.ancestors, key], recursion: true, kind: "leaf" });
        continue;
      }
      walk({ id, item, ancestors: [...node.ancestors, key] }, depth + 1);
    }
  };
  walk(root, 0);
  return out;
}

/** An outline item, as `doc_outline` answers it (see the Structure panel). */
export type OutlineItem = {
  name: string;
  detail: string | null;
  kind: string;
  range: { start: Pos; end: Pos };
  selection_range: { start: Pos; end: Pos };
  children: OutlineItem[];
};

/** What a call hierarchy's root may be, as the reference's `CALLABLE` set is. */
export const CALLABLE_KINDS = new Set(["function", "method", "constructor"]);
/** What a type hierarchy's root may be, as the reference's `TYPES` set is. */
export const TYPE_KINDS = new Set(["class", "interface", "struct", "enum", "trait"]);

const before = (a: Pos, b: Pos) => a.line < b.line || (a.line === b.line && a.col <= b.col);

/** The innermost outline symbol of `kinds` whose extent contains `pos`, as the reference's `enclosingDeclaration` is. */
export function enclosingDeclaration(
  items: readonly OutlineItem[],
  pos: Pos,
  kinds: ReadonlySet<string>,
): OutlineItem | null {
  for (const item of items) {
    if (!before(item.range.start, pos) || !before(pos, item.range.end)) continue;
    return enclosingDeclaration(item.children, pos, kinds) ?? (kinds.has(item.kind) ? item : null);
  }
  return null;
}
