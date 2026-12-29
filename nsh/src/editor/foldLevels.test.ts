/**
 * The pure fold-level computation, pinned against the reference's own
 * `expandToLevelEffects` tests (`src/editor/core/cm/folding.test.ts`).
 */
import { expect, test } from "nsh/test";
import { foldsAfterExpandToLevel, type FoldRange } from "./foldLevels";

const f = (startLine: number, endLine: number): FoldRange => ({ startLine, endLine });

// Two top-level functions, the first with a fold inside it: levels 1, 2, 1.
const TREE = [f(0, 10), f(2, 5), f(20, 30)];

test("Expand All to Level 1 folds nested regions and keeps top-level ones open", () => {
  const out = foldsAfterExpandToLevel([], TREE, 1, true, 0);
  expect(out).toEqual([f(2, 5)]);
});

test("Expand All to Level 2 leaves nothing folded in a two-deep tree", () => {
  const out = foldsAfterExpandToLevel([f(0, 10), f(2, 5)], TREE, 2, true, 0);
  expect(out).toEqual([]);
});

test("Expand to Level (all=false) counts from the region around the caret", () => {
  // Caret inside the nested fold: it is level 1 there, so level 1 expands it.
  const inner = foldsAfterExpandToLevel([f(2, 5)], TREE, 1, false, 3);
  expect(inner).toEqual([]);
  // Caret inside the outer function only: the nested fold is level 2, so it stays.
  const outer = foldsAfterExpandToLevel([f(2, 5)], TREE, 1, false, 7);
  expect(outer).toEqual([f(2, 5)]);
  // A fold outside the region around the caret keeps standing; the reference emits no effect for it.
  const outside = foldsAfterExpandToLevel([f(20, 30)], TREE, 1, false, 3);
  expect(outside).toEqual([f(20, 30)]);
});

test("all=false with no region around the caret changes nothing", () => {
  const out = foldsAfterExpandToLevel([f(20, 30)], TREE, 2, false, 15);
  expect(out).toEqual([f(20, 30)]);
});

test("level 5 of a shallow tree leaves nothing folded", () => {
  const out = foldsAfterExpandToLevel([f(0, 10), f(2, 5), f(20, 30)], TREE, 5, true, 0);
  expect(out).toEqual([]);
});
