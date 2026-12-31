/**
 * The history helpers' own tests, as the reference's behaviour in
 * `src/editor/lsp/docs.ts`: pushing drops the forward entries, Back and
 * Forward clamp at the ends, and the shown index always names an entry.
 */
import { expect, test } from "nsh/test";
import { EMPTY_HISTORY, pushHistory, stepHistory, type DocEntry } from "./docHistory";

const entry = (key: string): DocEntry => ({ markup: `docs for ${key}`, key });

test("pushHistory appends after the shown step, keeping the past", () => {
  const first = pushHistory(EMPTY_HISTORY, entry("a"));
  expect(first.entries.map((e) => e.key)).toEqual(["a"]);
  expect(first.index).toBe(0);

  const second = pushHistory(first, entry("b"));
  expect(second.entries.map((e) => e.key)).toEqual(["a", "b"]);
  expect(second.index).toBe(1);
});

test("pushHistory drops the forward entries when history went back", () => {
  let h = pushHistory(EMPTY_HISTORY, entry("a"));
  h = pushHistory(h, entry("b"));
  h = pushHistory(h, entry("c"));
  h = { entries: h.entries, index: stepHistory(h, -1) };
  h = { entries: h.entries, index: stepHistory(h, -1) };
  expect(h.index).toBe(0);
  h = pushHistory(h, entry("d"));
  expect(h.entries.map((e) => e.key)).toEqual(["a", "d"]);
  expect(h.index).toBe(1);
});

test("stepHistory moves one step and clamps at the ends", () => {
  let h = pushHistory(EMPTY_HISTORY, entry("a"));
  h = pushHistory(h, entry("b"));
  h = pushHistory(h, entry("c"));
  expect(stepHistory(h, -1)).toBe(1);
  expect(stepHistory(h, 1)).toBe(2);
  // At the ends: unchanged, not past them.
  const atStart = { entries: h.entries, index: 0 };
  expect(stepHistory(atStart, -1)).toBe(0);
  const atEnd = { entries: h.entries, index: 2 };
  expect(stepHistory(atEnd, 1)).toBe(2);
  // An empty history stays at 0.
  expect(stepHistory(EMPTY_HISTORY, -1)).toBe(0);
  expect(stepHistory(EMPTY_HISTORY, 1)).toBe(0);
});

test("pushHistory never mutates the history it was given", () => {
  const first = pushHistory(EMPTY_HISTORY, entry("a"));
  const before = [...first.entries];
  pushHistory(first, entry("b"));
  expect(first.entries).toEqual(before);
  expect(first.index).toBe(0);
});
