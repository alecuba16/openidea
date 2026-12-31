/**
 * The Compare tool window's tabs: the caption a comparison is titled with and
 * the tab that stays active after a close, as the reference's `closeTab` picks.
 */
import { expect, test } from "nsh/test";
import { comparisonTitle, nextActiveAfterClose, prefillRevisions, revisionsTitle } from "./compareTabs";

test("a worktree comparison's title names what is compared, as the reference's caption", () => {
  expect(comparisonTitle("main")).toBe("Changes between main and Local Working Tree");
  expect(comparisonTitle("1a2b3c")).toBe("Changes between 1a2b3c and Local Working Tree");
});

test("a two-revision comparison's title names both, as the reference's caption", () => {
  expect(revisionsTitle("main", "feature")).toBe("Changes between main and feature");
  expect(revisionsTitle("1a2b3c", "4d5e6f")).toBe("Changes between 1a2b3c and 4d5e6f");
});

test("prefill picks the commit's first parent and the commit itself, as Compare Versions does", () => {
  const newer = { id: "4d5e6f", shortId: "4d5e6f", parents: ["1a2b3c"] };
  expect(prefillRevisions(newer)).toEqual({ from: "1a2b3c", to: "4d5e6f" });
});

test("prefill falls back to the commit alone when it has no parent known", () => {
  const root = { id: "1a2b3c", shortId: "1a2b3c", parents: [] };
  expect(prefillRevisions(root)).toEqual({ from: "", to: "1a2b3c" });
});

test("closing the active tab activates the last remaining one", () => {
  expect(nextActiveAfterClose([1, 2, 3], 2, 2)).toBe(3);
  expect(nextActiveAfterClose([1, 2, 3], 1, 1)).toBe(3);
});

test("closing a background tab keeps the active one", () => {
  expect(nextActiveAfterClose([1, 2, 3], 3, 1)).toBe(3);
});

test("closing the last tab leaves none active", () => {
  expect(nextActiveAfterClose([1], 1, 1)).toBe(null);
  expect(nextActiveAfterClose([1, 2], 2, 2)).toBe(1);
});
