/**
 * IntelliJ's own comparison cases (LineComparisonUtilTest,
 * WordComparisonUtilTest, MergeListTest, LineFragmentSplitterTest), from the
 * reference's `src/features/vcs/comparison/__tests__/`: each case's before
 * and after texts, the changed ranges each policy must produce, and for some
 * cases the exact characters and lines matched. This port must draw the same
 * alignments the reference does, so it runs the same cases against
 * `./ideaDiff`, the folded module behind the Compare window's rows.
 */
import { describe, expect, test } from "nsh/test";
import {
  compareLineFragments,
  compareLinesInner,
  compareWords,
  ideaDiffCounts,
  ideaDiffRows,
  processBlocks,
  type LineFragment,
  type Range,
} from "./ideaDiff";
import cases from "./ideaCases.json";

type Policy = "default" | "trim" | "ignore";
type Change = [number, number, number, number];

interface Case {
  source: string;
  test: string;
  type: "lines" | "lines_inner" | "splitter" | "words";
  squash: boolean;
  trim: boolean;
  before: string;
  after: string;
  changes: Partial<Record<Policy, Change[]>>;
  matchings: Partial<Record<Policy, [string, string]>>;
  policies: Policy[];
}

/** PolicyData.get: "ignore" falls back to "trim", then "default". */
const forPolicy = <T>(data: Partial<Record<Policy, T>>, policy: Policy): T | undefined =>
  policy === "ignore"
    ? (data.ignore ?? data.trim ?? data.default)
    : policy === "trim"
      ? (data.trim ?? data.default)
      : data.default;

/** Changed character offsets marked by non-space characters, '.' skipped (DiffTestCase.parseMatching). */
function parseMatching(matching: string): number[] {
  return [...matching.replace(/\./g, "")].flatMap((c, i) => (c !== " " ? [i] : []));
}

/** Changed lines: lines (split at '_' / '*') with a character other than ' ' and '_' (parseLineMatching). */
function parseLineMatching(matching: string): number[] {
  const out: number[] = [];
  let line = 0;
  let index = 0;
  while (index < matching.length) {
    let end = matching.slice(index).search(/[_*]/) + 1;
    end = end === 0 ? matching.length : index + end;
    if (/[^ _]/.test(matching.slice(index, end))) out.push(line);
    line++;
    index = end;
  }
  return out;
}

const charSets = (fragments: readonly Range[]) => {
  const s1 = new Set<number>();
  const s2 = new Set<number>();
  for (const f of fragments) {
    for (let i = f.start1; i < f.end1; i++) s1.add(i);
    for (let i = f.start2; i < f.end2; i++) s2.add(i);
  }
  return [[...s1].sort((a, b) => a - b), [...s2].sort((a, b) => a - b)];
};

const lineSets = (fragments: readonly LineFragment[]) =>
  charSets(fragments.map((f) => ({ start1: f.startLine1, end1: f.endLine1, start2: f.startLine2, end2: f.endLine2 })));

const lineChanges = (fragments: readonly LineFragment[]): Change[] =>
  fragments.map((f) => [f.startLine1, f.endLine1, f.startLine2, f.endLine2]);

const rangeChanges = (fragments: readonly Range[]): Change[] =>
  fragments.map((f) => [f.start1, f.end1, f.start2, f.end2]);

function checkWords(fragments: readonly Range[], changes?: Change[], matching?: [string, string]) {
  if (changes) expect(rangeChanges(fragments)).toEqual(changes);
  if (matching) expect(charSets(fragments)).toEqual([parseMatching(matching[0]), parseMatching(matching[1])]);
}

function run(c: Case, policy: Policy) {
  const p = policy;
  const changes = forPolicy(c.changes, policy);
  const matching = forPolicy(c.matchings, policy);
  if (changes === undefined && matching === undefined) throw new Error("the case has no expectations");
  switch (c.type) {
    case "lines": {
      const fragments = compareLineFragments(c.before, c.after, p);
      if (changes) expect(lineChanges(fragments)).toEqual(changes);
      if (matching)
        expect(lineSets(fragments)).toEqual([parseLineMatching(matching[0]), parseLineMatching(matching[1])]);
      break;
    }
    case "lines_inner": {
      const fragments = processBlocks(compareLinesInner(c.before, c.after, p), c.before, c.after, p, true, false);
      expect(fragments).toHaveLength(1);
      const [f] = fragments;
      expect([f!.startOffset1, f!.endOffset1, f!.startOffset2, f!.endOffset2]).toEqual([
        0,
        c.before.length,
        0,
        c.after.length,
      ]);
      checkWords(f!.inner!, changes, matching);
      checkWords(compareWords(c.before, c.after, p), changes, matching);
      break;
    }
    case "words":
      checkWords(compareWords(c.before, c.after, p), changes, matching);
      break;
    case "splitter": {
      const inner = compareLinesInner(c.before, c.after, p);
      expect(lineChanges(processBlocks(inner, c.before, c.after, p, c.squash, c.trim))).toEqual(changes);
      break;
    }
  }
}

describe("IntelliJ comparison tests", () => {
  (cases as Case[]).forEach((c, i) => {
    for (const policy of new Set(c.policies))
      test(`${c.source}.${c.test} #${i} ${c.type} ${JSON.stringify(c.before)} - ${JSON.stringify(c.after)} (${policy})`, () =>
        run(c, policy));
  });
});

test("ideaDiffRows pairs equal texts row for row with no changed words", () => {
  const rows = ideaDiffRows("one\ntwo", "one\ntwo");
  expect(rows.map((r) => [r.left, r.right, r.kind])).toEqual([
    [0, 0, "same"],
    [1, 1, "same"],
  ]);
  expect(ideaDiffCounts(rows)).toEqual({ added: 0, removed: 0 });
});

test("ideaDiffRows leaves the shorter side of a replacement blank", () => {
  const rows = ideaDiffRows("a\nbb\nc", "a\nb\nc");
  expect(rows.map((r) => [r.left, r.right, r.kind])).toEqual([
    [0, 0, "same"],
    [1, 1, "modified"],
    [2, 2, "same"],
  ]);
  const inner = rows[1]!.inner;
  expect(inner.length).toBeGreaterThan(0);
  expect(inner.every((r) => r.end1 <= "bb".length && r.end2 <= "b".length)).toBe(true);
});

test("ideaDiffRows marks an inserted line added and a deleted line removed", () => {
  const added = ideaDiffRows("x\ny", "x\nnew\ny");
  expect(added.map((r) => [r.left, r.right, r.kind])).toEqual([
    [0, 0, "same"],
    [null, 1, "added"],
    [1, 2, "same"],
  ]);
  expect(ideaDiffCounts(added)).toEqual({ added: 1, removed: 0 });
  const removed = ideaDiffRows("x\nold\ny", "x\ny");
  expect(removed.map((r) => [r.left, r.right, r.kind])).toEqual([
    [0, 0, "same"],
    [1, null, "deleted"],
    [2, 1, "same"],
  ]);
  expect(ideaDiffCounts(removed)).toEqual({ added: 0, removed: 1 });
});

test("ideaDiffRows highlights only the changed word inside a modified pair", () => {
  const rows = ideaDiffRows("return alpha;", "return beta;");
  expect(rows).toHaveLength(1);
  const [row] = rows;
  expect(row!.kind).toBe("modified");
  const words = row!.inner.map((r) => row!.leftText.slice(r.start1, r.end1));
  expect(words.join("|")).toBe("alpha");
});

test("ideaDiffRows walks every line of both sides exactly once", () => {
  const oldText = "a\nbb bbb\n{ c }\nlast line stays";
  const newText = "a\nb bbbb\n{ c }\nlast line stays";
  const rows = ideaDiffRows(oldText, newText);
  const lefts = rows.flatMap((r) => (r.left === null ? [] : [r.left]));
  const rights = rows.flatMap((r) => (r.right === null ? [] : [r.right]));
  expect(lefts).toEqual([...Array(oldText.split("\n").length).keys()]);
  expect(rights).toEqual([...Array(newText.split("\n").length).keys()]);
  for (const r of rows) {
    if (r.left !== null) expect(r.leftText).toBe(oldText.split("\n")[r.left]!);
    if (r.right !== null) expect(r.rightText).toBe(newText.split("\n")[r.right]!);
  }
});
