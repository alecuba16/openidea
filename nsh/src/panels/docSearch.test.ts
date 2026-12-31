/**
 * The find helpers' own tests, as the reference's `docSearch.ts` rules: a
 * literal, case-insensitive query; matches do not overlap; one logical match
 * spanning several lines is one match with several fragments.
 */
import { expect, test } from "nsh/test";
import { findDocMatches, stepMatch, type DocSearchMatch } from "./docSearch";

test("findDocMatches counts non-overlapping case-insensitive matches", () => {
  const lines = ["The array stores items", "an Array of things", "nothing here"];
  const matches = findDocMatches(lines, "array");
  expect(matches.length).toBe(2);
  // The two occurrences keep their own line and column.
  expect(matches[0]).toEqual([{ line: 0, start: 4, end: 9 }]);
  expect(matches[1]).toEqual([{ line: 1, start: 3, end: 8 }]);
});

test("findDocMatches treats the query as a literal, not a pattern", () => {
  const lines = ["a.b", "axb", "a.*b"];
  // Two literal dots: one in `a.b`, one in `a.*b`; `axb` has none.
  expect(findDocMatches(lines, ".").length).toBe(2);
  expect(findDocMatches(lines, "a.*b").length).toBe(1);
  // Overlapping occurrences count once, as the reference's RegExp does.
  expect(findDocMatches(["aaaa"], "aa").length).toBe(2);
});

test("findDocMatches returns no match for an empty query", () => {
  expect(findDocMatches(["anything"], "")).toEqual([]);
});

test("a match spanning lines is one match with several fragments", () => {
  const lines = ["start of the", "wrapped text", "end"];
  const matches = findDocMatches(lines, "the\nwrapped");
  expect(matches.length).toBe(1);
  expect(matches[0]).toEqual([
    { line: 0, start: 9, end: 12 },
    { line: 1, start: 0, end: 7 },
  ]);
});

test("a match ending exactly at a line's end stays on that line", () => {
  const lines = ["value", "next"];
  const matches = findDocMatches(lines, "value");
  expect(matches.length).toBe(1);
  expect(matches[0]).toEqual([{ line: 0, start: 0, end: 5 }]);
});

test("stepMatch moves by one and wraps around, as the reference's goToMatch", () => {
  expect(stepMatch(-1, 3, 1)).toBe(0);
  expect(stepMatch(0, 3, 1)).toBe(1);
  expect(stepMatch(2, 3, 1)).toBe(0);
  expect(stepMatch(0, 3, -1)).toBe(2);
  expect(stepMatch(-1, 0, 1)).toBe(-1);
});

test("fragments report their line-relative offsets", () => {
  const matches: DocSearchMatch[] = findDocMatches(["one two one"], "one");
  const onLine: { match: number; start: number; end: number }[] = [];
  for (let m = 0; m < matches.length; m++) {
    for (const fragment of matches[m]!) onLine.push({ match: m, ...fragment });
  }
  expect(onLine).toEqual([
    { match: 0, start: 0, end: 3, line: 0 },
    { match: 1, start: 8, end: 11, line: 0 },
  ]);
});
