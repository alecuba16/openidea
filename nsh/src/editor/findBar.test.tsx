/**
 * The find bar's readout, which is the only part of it with logic worth
 * pinning: the matching itself is the native editor's.
 */
import { expect, test } from "nsh/test";
import { findStatusText } from "./findBar";

const base = {
  open: true,
  replace: false,
  query: "item",
  replacement: "",
  caseSensitive: false,
  wholeWord: false,
  regex: false,
  count: 0,
  current: null as number | null,
  error: null as string | null,
};

test("an empty query says nothing at all", () => {
  expect(findStatusText({ ...base, query: "" })).toBe("");
});

test("a search with matches counts from one, the way a caret reads", () => {
  expect(findStatusText({ ...base, count: 17, current: 2 })).toBe("3 of 17");
});

test("a match the editor has not placed yet still reads as the first", () => {
  expect(findStatusText({ ...base, count: 4, current: null })).toBe("1 of 4");
});

test("no matches says so instead of showing a count", () => {
  expect(findStatusText({ ...base, count: 0 })).toBe("No results");
});

test("a regex that did not compile reports why, over any count", () => {
  expect(findStatusText({ ...base, count: 9, current: 0, error: "unclosed group" })).toBe("unclosed group");
});
