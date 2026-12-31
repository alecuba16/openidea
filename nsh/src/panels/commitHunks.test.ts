/**
 * The hunk layout the Commit window stages: the unified lines one file's diff
 * breaks into (`vcs_diff_hunks` between the index's text and the working
 * tree's), each carrying the hunk index the `vcs_stage_hunks` wire expects,
 * and the splice an unstage writes back into the staged text.
 */
import { expect, test } from "nsh/test";
import { unifiedLines, unstageEdit } from "./commitHunks";

const OLD = "alpha\nbeta\ngamma\ndelta";
const NEW = "alpha changed\nbeta\ngamma\ndelta\nepsilon";

// `vcs_diff_hunks(OLD, NEW)`'s answer for these texts: one modified hunk at
// line 0 and one added hunk after the file, both with old spans given.
const HUNKS = [
  { kind: "modified", start: 0, lines: 1, oldStart: 0, oldLines: 1, oldText: "alpha\n" },
  { kind: "added", start: 4, lines: 1, oldStart: 4, oldLines: 0, oldText: "" },
] as const;

test("unifiedLines lays the hunks out with the wire's own indices", () => {
  expect(unifiedLines(HUNKS, NEW.split("\n"), OLD.split("\n"))).toEqual([
    { kind: "del", text: "alpha", hunk: 0, first: true },
    { kind: "add", text: "alpha changed", hunk: 0, first: false },
    { kind: "same", text: "beta", hunk: null, first: false },
    { kind: "same", text: "gamma", hunk: null, first: false },
    { kind: "same", text: "delta", hunk: null, first: false },
    { kind: "add", text: "epsilon", hunk: 1, first: true },
  ]);
});

test("unifiedLines keeps a deletion's old line and the common lines around it", () => {
  const hunks = [{ kind: "deleted", start: 1, lines: 0, oldStart: 1, oldLines: 1, oldText: "gone\n" }] as const;
  expect(unifiedLines(hunks, ["a", "b"], ["a", "gone", "b"])).toEqual([
    { kind: "same", text: "a", hunk: null, first: false },
    { kind: "del", text: "gone", hunk: 0, first: true },
    { kind: "same", text: "b", hunk: null, first: false },
  ]);
});

test("unstageEdit replaces the hunk's new-side lines with its old text", () => {
  const edit = unstageEdit(NEW, HUNKS[0]);
  expect(NEW.slice(0, edit.from) + edit.insert + NEW.slice(edit.to)).toBe("alpha\nbeta\ngamma\ndelta\nepsilon");
});

test("unstageEdit removes an added hunk at the end together with the line break before it", () => {
  const edit = unstageEdit(NEW, HUNKS[1]);
  expect(NEW.slice(0, edit.from) + edit.insert + NEW.slice(edit.to)).toBe("alpha changed\nbeta\ngamma\ndelta");
});

test("unstageEdit keeps the terminator when the added line carried one", () => {
  const text = "alpha\nbeta\nepsilon\n";
  const hunk = { kind: "added", start: 2, lines: 1, oldStart: 2, oldLines: 0, oldText: "" } as const;
  const edit = unstageEdit(text, hunk);
  expect(text.slice(0, edit.from) + edit.insert + text.slice(edit.to)).toBe("alpha\nbeta\n");
});

test("unstageEdit rejects a version the text no longer matches", () => {
  // A start beyond the text means the version the hunk was computed over is
  // stale, so the caller must not save a splice it cannot place.
  expect(() => unstageEdit("one line", { ...HUNKS[0], start: 5 })).toThrow();
});
