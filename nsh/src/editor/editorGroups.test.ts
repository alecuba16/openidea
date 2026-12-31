/**
 * The group model's rules, tested against the reference's split section:
 * the split tree and its flattening, the refusals (one group, unknown pane,
 * no-op flip) and the walks the split ids take. Pure state in, pure state
 * out; no app, no backend. The fixtures hand-build the panes with stable
 * ids, because `splitPane` mints its own; what matters under them is the
 * layout the rules leave behind, asserted as structure, not as ids.
 */
import { expect, test } from "nsh/test";
import {
  changeSplitOrientation,
  equalizeSplits,
  ids,
  isMaximizedInSplit,
  maximizeInSplit,
  moveTabTo,
  nextPane,
  opposite,
  prevPane,
  removePane,
  splitPane,
  unsplitAll,
  type GroupState,
  type LayoutNode,
} from "./editorGroups";
import type { DocumentInfo } from "./tabs";

let docSeq = 0;
const doc = (path: string): DocumentInfo => ({
  id: ++docSeq,
  path,
  text: "",
  version: 0,
  language: "",
  dirty: false,
  readOnly: false,
});

const group = (paths: string[]): { tabs: DocumentInfo[]; active: number } => ({
  tabs: paths.map(doc),
  active: 0,
});

const pane = (paneId: string): LayoutNode => ({ kind: "pane", paneId });

const onePane = (paths: string[]): GroupState => ({
  panes: { p1: group(paths) },
  layout: pane("p1"),
  activePane: "p1",
});

/** Two panes side by side, each with its document, the second active. */
const twoPanes = (): GroupState => ({
  panes: { p1: group(["a.rs"]), p2: group(["b.rs"]) },
  layout: { kind: "split", id: "s0", dir: "row", children: [pane("p1"), pane("p2")], sizes: [50, 50] },
  activePane: "p2",
});

/** Three panes in a row split: p1 beside [p2 p3]. */
const threePanes = (): GroupState => ({
  panes: { p1: group(["a.rs"]), p2: group(["b.rs"]), p3: group(["c.rs"]) },
  layout: {
    kind: "split",
    id: "s0",
    dir: "row",
    children: [
      pane("p1"),
      { kind: "split", id: "s1", dir: "row", children: [pane("p2"), pane("p3")], sizes: [50, 50] },
    ],
    sizes: [50, 50],
  },
  activePane: "p3",
});

/** Four panes: p1 beside [p2 stacked [p3 p4]]. */
const fourPanes = (): GroupState => ({
  panes: {
    p1: group(["a.rs"]),
    p2: group(["b.rs"]),
    p3: group(["c.rs"]),
    p4: group(["d.rs"]),
  },
  layout: {
    kind: "split",
    id: "s0",
    dir: "row",
    children: [
      pane("p1"),
      {
        kind: "split",
        id: "s1",
        dir: "column",
        children: [
          pane("p2"),
          { kind: "split", id: "s2", dir: "row", children: [pane("p3"), pane("p4")], sizes: [50, 50] },
        ],
        sizes: [50, 50],
      },
    ],
    sizes: [50, 50],
  },
  activePane: "p4",
});

const splitOf = (s: GroupState): Extract<LayoutNode, { kind: "split" }> =>
  s.layout as Extract<LayoutNode, { kind: "split" }>;

test("ids walks the layout depth-first", () => {
  expect(ids(onePane(["a.rs"]))).toEqual(["p1"]);
  expect(ids(twoPanes())).toEqual(["p1", "p2"]);
  expect(ids(threePanes())).toEqual(["p1", "p2", "p3"]);
  expect(ids(fourPanes())).toEqual(["p1", "p2", "p3", "p4"]);
});

test("splitPane copies the source's active tab with a fresh tab id and activates the new group", () => {
  const r = splitPane(onePane(["a.rs", "b.rs"]), "p1", "column");
  expect(r).not.toBeNull();
  expect(ids(r!.state)).toEqual(["p1", r!.paneId]);
  const split = splitOf(r!.state);
  expect(split.dir).toBe("column");
  expect(split.children).toEqual([pane("p1"), pane(r!.paneId)]);
  expect(split.sizes).toEqual([50, 50]);
  const created = r!.state.panes[r!.paneId]!;
  expect(created.tabs.map((t) => t.path)).toEqual(["a.rs"]);
  expect(created.tabs[0]!.id).not.toBe(r!.state.panes.p1!.tabs[0]!.id);
  expect(r!.state.activePane).toBe(r!.paneId);
  expect(r!.state.panes.p1!.tabs.map((t) => t.path)).toEqual(["a.rs", "b.rs"]);
});

test("splitPane of a group without tabs yields an empty group", () => {
  const r = splitPane({ panes: { p1: { tabs: [], active: 0 } }, layout: pane("p1"), activePane: "p1" }, "p1", "row");
  expect(r!.state.panes[r!.paneId]!.tabs).toEqual([]);
});

test("splitPane flattens a nested split in the same direction and nests a perpendicular one", () => {
  const base = twoPanes();
  const r = splitPane(base, "p2", "row");
  const split = splitOf(r!.state);
  // [p1 [p2 p3]] row flattened both ways: the outer split runs them all.
  expect(ids(r!.state)).toEqual(["p1", "p2", r!.paneId]);
  expect(split.dir).toBe("row");
  expect(split.children.map((c) => c.kind)).toEqual(["pane", "pane", "pane"]);
  // Three children from two splits: equal thirds.
  expect(split.sizes).toEqual([50, 25, 25]);

  const nested = splitPane(base, "p2", "column");
  const outer = splitOf(nested!.state);
  expect(outer.dir).toBe("row");
  expect(outer.children).toHaveLength(2);
  const inner = outer.children[1] as Extract<LayoutNode, { kind: "split" }>;
  expect(inner.dir).toBe("column");
  expect(ids(nested!.state)).toEqual(["p1", "p2", nested!.paneId]);
});

test("splitPane refuses an unknown pane", () => {
  const s = onePane(["a.rs"]);
  expect(splitPane(s, "ghost", "row")).toBeNull();
  expect(Object.keys(s.panes)).toEqual(["p1"]);
});

test("removePane refuses the last group and picks the previous neighbour, else the next, else the first", () => {
  const one = onePane(["a.rs"]);
  expect(removePane(one, "p1")).toBe(one);
  expect(removePane(one, "ghost")).toBe(one);

  // Active pane removed: the previous neighbour takes over.
  const gone = removePane(twoPanes(), "p2");
  expect(ids(gone)).toEqual(["p1"]);
  expect(gone.activePane).toBe("p1");
  expect("p2" in gone.panes).toBe(false);
  expect(gone.layout).toEqual(pane("p1"));

  // A middle pane removed while another is active: the active stays.
  const s3 = threePanes();
  const middle = removePane(s3, "p2");
  expect(ids(middle)).toEqual(["p1", "p3"]);
  expect(middle.activePane).toBe("p3");

  // First of three removed while it is active: the next pane takes over.
  const first = removePane({ ...s3, activePane: "p1" }, "p1");
  expect(ids(first)).toEqual(["p2", "p3"]);
  expect(first.activePane).toBe("p2");
  expect("p1" in first.panes).toBe(false);

  // The active pane removed from the middle of three: the previous neighbour.
  const midActive = { ...s3, activePane: "p2" };
  const removed = removePane(midActive, "p2");
  expect(removed.activePane).toBe("p1");
});

test("unsplitAll keeps only the given group and its tabs", () => {
  const kept = unsplitAll(threePanes(), "p2");
  expect(kept.layout).toEqual(pane("p2"));
  expect(Object.keys(kept.panes)).toEqual(["p2"]);
  expect(kept.activePane).toBe("p2");
  expect(kept.panes.p2!.tabs.map((t) => t.path)).toEqual(["b.rs"]);
  const s = threePanes();
  expect(unsplitAll(s, "ghost")).toBe(s);
});

test("changeSplitOrientation flips the split directly holding the pane", () => {
  const flipped = changeSplitOrientation(twoPanes(), "p2");
  expect(splitOf(flipped).dir).toBe("column");
  expect(splitOf(changeSplitOrientation(flipped, "p1")).dir).toBe("row");
});

test("changeSplitOrientation flattens what the flipped split absorbs", () => {
  // [p1 [p2 [p3 p4] row] column]: flipping the column to row, both it and the
  // outer row now run the same way, so the layout collapses to one row split.
  const s = fourPanes();
  const afterFlip = changeSplitOrientation(s, "p2");
  const outer = splitOf(afterFlip);
  expect(outer.dir).toBe("row");
  expect(ids(afterFlip)).toEqual(["p1", "p2", "p3", "p4"]);
  expect(outer.children).toEqual([pane("p1"), pane("p2"), pane("p3"), pane("p4")]);
  // p2 kept its half of the flipped split, and p3 / p4 halved it again.
  expect(outer.sizes).toEqual([50, 25, 12.5, 12.5]);
});

test("changeSplitOrientation is a no-op when no split holds the pane", () => {
  const one = onePane(["a.rs"]);
  expect(changeSplitOrientation(one, "p1")).toBe(one);
  const two = twoPanes();
  expect(changeSplitOrientation(two, "ghost")).toBe(two);
});

test("maximizeInSplit grows the pane in every split around it, and toggling back equalizes", () => {
  const s = threePanes();
  const maxed = maximizeInSplit(s.layout, "p3");
  expect(isMaximizedInSplit(maxed, "p3")).toBe(true);
  expect(isMaximizedInSplit(maxed, "p1")).toBe(false);
  const outer = maxed as Extract<LayoutNode, { kind: "split" }>;
  const inner = outer.children[1] as Extract<LayoutNode, { kind: "split" }>;
  expect(outer.sizes).toEqual([0, 100]);
  expect(inner.sizes).toEqual([0, 100]);

  // Toggling again restores equal sizes everywhere.
  const back = maximizeInSplit(maxed, "p3");
  expect(isMaximizedInSplit(back, "p3")).toBe(false);
  const outerBack = back as Extract<LayoutNode, { kind: "split" }>;
  const innerBack = outerBack.children[1] as Extract<LayoutNode, { kind: "split" }>;
  expect(outerBack.sizes).toEqual([50, 50]);
  expect(innerBack.sizes).toEqual([50, 50]);
});

test("maximizeInSplit and isMaximizedInSplit refuse panes outside any split", () => {
  const single = pane("p1");
  expect(isMaximizedInSplit(single, "p1")).toBe(false);
  expect(maximizeInSplit(single, "p1")).toBe(single);
  const s = threePanes();
  expect(maximizeInSplit(s.layout, "ghost")).toBe(s.layout);
  expect(isMaximizedInSplit(s.layout, "ghost")).toBe(false);
  // A pane in a split that shares nothing is not maximized by default.
  expect(isMaximizedInSplit(s.layout, "p3")).toBe(false);
});

test("equalizeSplits gives every split's children equal sizes", () => {
  const s = threePanes();
  const maxed = maximizeInSplit(s.layout, "p3");
  const equalized = equalizeSplits(maxed);
  const outer = equalized as Extract<LayoutNode, { kind: "split" }>;
  expect(outer.sizes).toEqual([50, 50]);
  const inner = outer.children[1] as Extract<LayoutNode, { kind: "split" }>;
  expect(inner.sizes).toEqual([50, 50]);
  expect(isMaximizedInSplit(equalized, "p3")).toBe(false);
  const single = pane("p1");
  expect(equalizeSplits(single)).toBe(single);
});

test("opposite finds the sibling pane, and the nearest leaf when the sibling is a split", () => {
  const one = onePane(["a.rs"]);
  expect(opposite(one, "p1")).toBeNull();
  expect(opposite(one, "ghost")).toBeNull();

  const two = twoPanes();
  expect(opposite(two, "p1")).toBe("p2");
  expect(opposite(two, "p2")).toBe("p1");

  const s3 = threePanes(); // p1 [p2 p3]
  expect(opposite(s3, "p1")).toBe("p2");
  expect(opposite(s3, "p2")).toBe("p3");
  expect(opposite(s3, "p3")).toBe("p2");

  const s4 = fourPanes(); // p1 [p2 [p3 p4]]
  expect(opposite(s4, "p1")).toBe("p2");
  expect(opposite(s4, "p4")).toBe("p3");
  expect(opposite(s4, "p3")).toBe("p4");
  expect(opposite(s4, "p2")).toBe("p3");
});

test("nextPane and prevPane walk the layout order and wrap, skipping empty groups", () => {
  const one = onePane(["a.rs"]);
  expect(nextPane(one, 1)).toBeNull();
  expect(prevPane(one, 1)).toBeNull();
  expect(nextPane(one, 5)).toBeNull();

  const s3 = { ...threePanes(), activePane: "p3" };
  expect(nextPane(s3, 1)).toBe("p1");
  expect(nextPane(s3, 2)).toBe("p2");
  expect(prevPane(s3, 1)).toBe("p2");
  expect(prevPane(s3, 2)).toBe("p1");

  // The active pane itself is not the answer.
  expect(nextPane(s3, 0)).toBeNull();

  // A group without tabs is skipped, as the reference's walk does.
  const quiet: GroupState = { ...s3, panes: { ...s3.panes, p2: { tabs: [], active: 0 } }, activePane: "p3" };
  expect(nextPane(quiet, 1)).toBe("p1");
  // Two candidates left, so a second step wraps back to the active pane itself.
  expect(nextPane(quiet, 2)).toBeNull();
});

test("moveTabTo moves a tab between groups, keeping an existing duplicate in the target", () => {
  const base = twoPanes();
  // p2 holds a copy of a.rs already; the move focuses that tab instead of duplicating.
  const dup: GroupState = { ...base, panes: { ...base.panes, p2: group(["c.rs", "a.rs"]) } };
  const moved = moveTabTo(dup, "p1", dup.panes.p1!.tabs[0]!.id, "p2");
  expect(moved.panes.p1!.tabs).toEqual([]);
  expect(moved.panes.p2!.tabs.map((t) => t.path)).toEqual(["c.rs", "a.rs"]);
  expect(moved.activePane).toBe("p2");
  expect(moved.panes.p2!.active).toBe(1);

  // No duplicate: the tab lands at the end of the target and takes the focus.
  const fresh = moveTabTo(base, "p1", base.panes.p1!.tabs[0]!.id, "p2");
  expect(fresh.panes.p1!.tabs).toEqual([]);
  expect(fresh.panes.p2!.tabs.map((t) => t.path)).toEqual(["b.rs", "a.rs"]);
  expect(fresh.panes.p2!.active).toBe(1);
  expect(fresh.activePane).toBe("p2");
});

test("moveTabTo moves a tab between groups, keeping the source's active tab focused", () => {
  const s3 = threePanes(); // active p3
  const src = moveTabTo(s3, "p2", s3.panes.p2!.tabs[0]!.id, "p1");
  expect(src.panes.p2!.tabs).toEqual([]);
  expect(src.panes.p1!.tabs.map((t) => t.path)).toEqual(["a.rs", "b.rs"]);
  expect(src.panes.p1!.active).toBe(1);
  expect(src.activePane).toBe("p1");
  // A source emptied of its active tab keeps a valid focus.
  expect(src.panes.p2!.active).toBe(0);
});

test("moveTabTo refuses unknown panes, unknown tabs and a same-pane move", () => {
  const base = twoPanes();
  const tabId = base.panes.p1!.tabs[0]!.id;
  expect(moveTabTo(base, "ghost", tabId, "p2")).toBe(base);
  expect(moveTabTo(base, "p1", 999, "p2")).toBe(base);
  expect(moveTabTo(base, "p1", tabId, "ghost")).toBe(base);
  expect(moveTabTo(base, "p1", tabId, "p1")).toBe(base);
});
