/**
 * The result tab rules the reference's store pins (`replaceResults`,
 * `capResults`, `pinResult`, `closeResult` of `src/features/database/store.ts`):
 * a run's grids replace the console's unpinned tabs where the first was, a
 * pinned tab survives, a run with no grid changes nothing, and the list caps
 * at `MAX_TABS` keeping pinned and fresh tabs.
 */
import { expect, test } from "nsh/test";
import {
  MAX_TABS,
  OUTPUT_TAB,
  capResults,
  closeResult,
  nextAfterClose,
  pinResult,
  replaceResults,
  resultTitles,
} from "./dbResultTabs";
import type { ResultTab } from "./dbResultTabs";

const tab = (id: number, path = "a.sql", pinned = false): ResultTab => ({
  id,
  title: `Result ${id}`,
  path,
  sourceId: "db",
  outcome: { statement: { from: 0, to: 1, text: "select 1" }, result: null, error: null },
  pinned,
});

test("a run's grids replace the console's unpinned tabs where the first was", () => {
  const results = [tab(1, "a.sql"), tab(2, "b.sql"), tab(3, "a.sql", true)];
  const next = replaceResults(results, "a.sql", [tab(4, "a.sql"), tab(5, "a.sql")], new Set([4, 5]));
  expect(next.map((r) => r.id)).toEqual([4, 5, 2, 3]);
});

test("a run with no result set changes nothing", () => {
  const results = [tab(1, "a.sql")];
  expect(replaceResults(results, "a.sql", [], new Set()).map((r) => r.id)).toEqual([1]);
});

test("pinned tabs stay when the console runs again", () => {
  const results = [tab(1, "a.sql", true), tab(2, "a.sql")];
  const next = replaceResults(results, "a.sql", [tab(3, "a.sql")], new Set([3]));
  expect(next.map((r) => r.id)).toEqual([1, 3]);
  const unpinned = pinResult(next, 1, false);
  const after = replaceResults(unpinned, "a.sql", [tab(4, "a.sql")], new Set([4]));
  expect(after.map((r) => r.id)).toEqual([4]);
});

test("the list caps at MAX_TABS keeping pinned and fresh tabs", () => {
  const many = Array.from({ length: MAX_TABS + 2 }, (_, i) => tab(i + 1, "a.sql", i === 1));
  const capped = capResults(many, new Set([MAX_TABS + 2]));
  expect(capped).toHaveLength(MAX_TABS);
  expect(capped.some((r) => r.id === 1)).toBe(false);
  expect(capped.some((r) => r.id === 2)).toBe(true);
  expect(capped.some((r) => r.id === MAX_TABS + 2)).toBe(true);
});

test("closing a tab picks the one before it, and the output when none is left", () => {
  const results = [tab(1), tab(2), tab(3)];
  expect(nextAfterClose(results, 2, 2)).toBe(1);
  expect(nextAfterClose(results, 3, 3)).toBe(2);
  expect(nextAfterClose(results, 2, 3)).toBe(3);
  expect(nextAfterClose(results, 1, 1)).toBe(2);
  expect(nextAfterClose([], 1, 1)).toBe(OUTPUT_TAB);
  expect(closeResult(results, 1).map((r) => r.id)).toEqual([2, 3]);
});

test("a run's titles number like IDEA: Result N, then Result N-2 and on", () => {
  expect(resultTitles(7, 1)).toEqual(["Result 7"]);
  expect(resultTitles(7, 3)).toEqual(["Result 7", "Result 7-2", "Result 7-3"]);
});
