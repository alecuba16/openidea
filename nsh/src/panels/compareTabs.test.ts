/**
 * The Compare tool window's tabs: the caption a comparison is titled with and
 * the tab that stays active after a close, as the reference's `closeTab` picks.
 */
import { expect, test } from "nsh/test";
import { comparisonTitle, nextActiveAfterClose } from "./compareTabs";

test("a worktree comparison's title names what is compared, as the reference's caption", () => {
  expect(comparisonTitle("main")).toBe("Changes between main and Local Working Tree");
  expect(comparisonTitle("1a2b3c")).toBe("Changes between 1a2b3c and Local Working Tree");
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
