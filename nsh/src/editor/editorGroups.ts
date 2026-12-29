/**
 * The editor group model, ported pure from the reference's `model/tabs.ts`
 * split section: a layout tree of panes and row/column splits (each split
 * carrying its children's percentages), one document list per group, and the
 * rules the split ids drive on it. Maximize is the reference's
 * `toggleMaximizedInSplit` collapsed to state: the pane takes every split
 * along its path, and toggling back restores equal sizes.
 *
 * Ported: the split tree and its flattening, split / remove / unsplitAll,
 * orientation flips, maximize / equalize, the opposite-group and splitter
 * walks, and a tab moving between groups. Left out (the reference keeps them
 * outside the model or outside the ten ids): drag-and-drop of a tab between
 * groups, the preview / one-tab-per-group policy, pane swap / rotate, and the
 * `editor.splitAndMove*` ids. `tabs.ts`'s single-list functions stay the
 * model of the one-group state; this module does not touch them.
 */
import type { DocumentInfo } from "./tabs";

export type PaneId = string;

export type LayoutNode =
  | { kind: "pane"; paneId: PaneId }
  | { kind: "split"; id: string; dir: "row" | "column"; children: LayoutNode[]; sizes: number[] };

/** One group: its tabs and the focused tab's index. */
export type EditorGroup = {
  tabs: DocumentInfo[];
  active: number;
};

export type GroupState = {
  panes: Record<PaneId, EditorGroup>;
  layout: LayoutNode;
  activePane: PaneId;
};

let seq = 0;
const nextId = (p: string): string => `${p}${++seq}`;

/** Below the backend's buffer id range, so a copied tab never collides with one. */
let lastCopyId = -1_000_000;

const equalSizes = (n: number): number[] => Array.from({ length: n }, () => 100 / n);

const share = (n: { children: LayoutNode[]; sizes: number[] }, i: number): number =>
  n.sizes[i] ?? 100 / n.children.length;

/** Maps a layout through `f`, rebuilding each split from its kept children and flattening same-direction nests. */
function mapLayout(n: LayoutNode, f: (n: LayoutNode) => LayoutNode | null): LayoutNode | null {
  const mapped = f(n);
  if (mapped === null) return null;
  if (mapped !== n || mapped.kind === "pane") return mapped;
  const kept: { node: LayoutNode; size: number }[] = [];
  mapped.children.forEach((c, i) => {
    const r = mapLayout(c, f);
    if (r !== null) kept.push({ node: r, size: share(mapped, i) });
  });
  if (!kept.length) return null;
  if (kept.length === 1) return kept[0]!.node;
  // Flatten nested splits in the same direction, keeping each child's share of it.
  const children: LayoutNode[] = [];
  const sizes: number[] = [];
  for (const { node, size } of kept) {
    if (node.kind === "split" && node.dir === mapped.dir) {
      node.children.forEach((c, i) => {
        children.push(c);
        sizes.push((size * share(node, i)) / 100);
      });
    } else {
      children.push(node);
      sizes.push(size);
    }
  }
  return { ...mapped, children, sizes };
}

/** The pane ids in visual order (depth-first through the layout). */
export function ids(s: GroupState): PaneId[] {
  const out: PaneId[] = [];
  const walk = (n: LayoutNode) => (n.kind === "pane" ? out.push(n.paneId) : n.children.forEach(walk));
  walk(s.layout);
  return out;
}

/** Splits `paneId`, opening a copy of its active tab (a fresh tab id) in the new group. */
export function splitPane(
  s: GroupState,
  paneId: PaneId,
  dir: "row" | "column",
): { state: GroupState; paneId: PaneId } | null {
  const src = s.panes[paneId];
  if (!src) return null;
  const active = src.tabs[src.active] ?? null;
  const copy: DocumentInfo | null = active ? { ...active, id: lastCopyId-- } : null;
  const id = nextId("pane");
  const pane: EditorGroup = { tabs: copy ? [copy] : [], active: 0 };
  let found = false;
  const layout = mapLayout(s.layout, (n) => {
    if (n.kind === "pane" && n.paneId === paneId) {
      found = true;
      return {
        kind: "split",
        id: nextId("split"),
        dir,
        children: [n, { kind: "pane", paneId: id }],
        sizes: [50, 50],
      };
    }
    return n;
  });
  if (!found || layout === null) return null;
  return { state: { ...s, layout, panes: { ...s.panes, [id]: pane }, activePane: id }, paneId: id };
}

/** Removes a pane, refusing the last one; the previous neighbour becomes active, else the next, else the first. */
export function removePane(s: GroupState, paneId: PaneId): GroupState {
  const order = ids(s);
  if (order.length <= 1 || !s.panes[paneId]) return s;
  const layout = mapLayout(s.layout, (n) => (n.kind === "pane" && n.paneId === paneId ? null : n));
  if (layout === null) return s;
  const panes = { ...s.panes };
  delete panes[paneId];
  const remaining = order.filter((id) => id !== paneId);
  const i = order.indexOf(paneId);
  const prev = order[i - 1];
  const activePane =
    s.activePane !== paneId ? s.activePane : remaining.includes(prev!) ? prev! : (order[i + 1] ?? remaining[0]!);
  return { ...s, layout, panes, activePane };
}

/** Removes every pane except `keepPane`. */
export function unsplitAll(s: GroupState, keepPane: PaneId): GroupState {
  const keep = s.panes[keepPane];
  if (!keep) return s;
  return { ...s, layout: { kind: "pane", paneId: keepPane }, panes: { [keepPane]: keep }, activePane: keepPane };
}

/** Flips the split directly holding `paneId` between side by side and stacked, absorbing splits that now run its way. */
export function changeSplitOrientation(s: GroupState, paneId: PaneId): GroupState {
  let changed = false;
  const layout = mapLayout(s.layout, (n) => {
    if (n.kind !== "split" || !n.children.some((c) => c.kind === "pane" && c.paneId === paneId)) return n;
    changed = true;
    const dir = n.dir === "row" ? "column" : "row";
    const children: LayoutNode[] = [];
    const sizes: number[] = [];
    n.children.forEach((c, i) => {
      const size = share(n, i);
      if (c.kind === "split" && c.dir === dir) {
        c.children.forEach((g, j) => {
          children.push(g);
          sizes.push((size * share(c, j)) / 100);
        });
      } else {
        children.push(c);
        sizes.push(size);
      }
    });
    return { ...n, dir, children, sizes };
  });
  return changed && layout !== null ? { ...s, layout } : s;
}

type SplitStep = { split: Extract<LayoutNode, { kind: "split" }>; childIndex: number };

/** The splits around `paneId`, outermost first, each with the index of its child on the way to the pane. */
function splitPath(n: LayoutNode, paneId: PaneId): SplitStep[] | null {
  if (n.kind === "pane") return n.paneId === paneId ? [] : null;
  for (let i = 0; i < n.children.length; i++) {
    const rest = splitPath(n.children[i]!, paneId);
    if (rest) return [{ split: n, childIndex: i }, ...rest];
  }
  return null;
}

/** Every split around the pane gives it all its size, by the action or by dragging. */
export function isMaximizedInSplit(layout: LayoutNode, paneId: PaneId): boolean {
  const path = splitPath(layout, paneId);
  if (!path || !path.length) return false;
  return path.every(
    ({ split, childIndex }) =>
      share(split, childIndex) > 0 && split.children.every((_, i) => i === childIndex || share(split, i) === 0),
  );
}

/** Grows the pane in every split around it, or, if it already is maximized, gives every split equal sizes. */
export function maximizeInSplit(layout: LayoutNode, paneId: PaneId): LayoutNode {
  const path = splitPath(layout, paneId);
  if (!path) return layout;
  if (isMaximizedInSplit(layout, paneId)) return equalizeSplits(layout);
  const targets = new Map(path.map((p) => [p.split.id, p.childIndex]));
  const rewrite = (n: LayoutNode): LayoutNode => {
    if (n.kind === "pane") return n;
    const idx = targets.get(n.id);
    const sizes = idx === undefined ? n.sizes : n.children.map((_, i) => (i === idx ? 100 : 0));
    return { ...n, sizes, children: n.children.map(rewrite) };
  };
  return rewrite(layout);
}

/** Gives every split's children equal sizes. */
export function equalizeSplits(layout: LayoutNode): LayoutNode {
  const rewrite = (n: LayoutNode): LayoutNode =>
    n.kind === "pane" ? n : { ...n, sizes: equalSizes(n.children.length), children: n.children.map(rewrite) };
  return rewrite(layout);
}

/** First or last leaf reached when entering `node` from the side facing the pane. */
function entryLeaf(node: LayoutNode, fromEnd: boolean): PaneId {
  let cur = node;
  while (cur.kind === "split") cur = fromEnd ? cur.children[cur.children.length - 1]! : cur.children[0]!;
  return cur.paneId;
}

/** The group opposite this one: the sibling pane in the parent split, else its nearest leaf. */
export function opposite(s: GroupState, paneId: PaneId): PaneId | null {
  const path = splitPath(s.layout, paneId);
  if (!path || !path.length) return null;
  const { split, childIndex } = path[path.length - 1]!;
  const after = split.children[childIndex + 1];
  const before = split.children[childIndex - 1];
  const node = after ?? before;
  return node ? entryLeaf(node, !after) : null;
}

/** The pane `delta` steps away in visual order, wrapping; groups without tabs are skipped, as the reference's walk does. */
export function nextPane(s: GroupState, delta: number): PaneId | null {
  const order = ids(s).filter((id) => s.panes[id] && s.panes[id]!.tabs.length > 0);
  if (order.length < 2) return null;
  const idx = order.indexOf(s.activePane);
  const next = order[(((idx + delta) % order.length) + order.length) % order.length]!;
  return next === s.activePane ? null : next;
}

export function prevPane(s: GroupState, delta: number): PaneId | null {
  return nextPane(s, -delta);
}

/** Moves a tab to another group; a duplicate in the target keeps the tab already there, and the focus follows. */
export function moveTabTo(s: GroupState, fromPane: PaneId, tabId: number, toPane: PaneId): GroupState {
  const src = s.panes[fromPane];
  const dst = s.panes[toPane];
  const tab = src?.tabs.find((t) => t.id === tabId);
  if (!src || !dst || !tab || fromPane === toPane) return s;
  const dup = dst.tabs.findIndex((t) => t.path === tab.path);
  if (dup >= 0) {
    const empty = { tabs: src.tabs.filter((t) => t.id !== tabId), active: 0 };
    return {
      ...s,
      panes: { ...s.panes, [fromPane]: clampActive(empty), [toPane]: { ...dst, active: dup } },
      activePane: toPane,
    };
  }
  const tabs = [...dst.tabs, tab];
  const rest = { tabs: src.tabs.filter((t) => t.id !== tabId), active: 0 };
  return {
    ...s,
    panes: { ...s.panes, [fromPane]: clampActive(rest), [toPane]: { tabs, active: tabs.length - 1 } },
    activePane: toPane,
  };
}

/** The focused index, clamped when the list shrank or emptied. */
function clampActive(group: { tabs: DocumentInfo[]; active: number }): EditorGroup {
  return { tabs: group.tabs, active: Math.min(group.active, Math.max(group.tabs.length - 1, 0)) };
}
