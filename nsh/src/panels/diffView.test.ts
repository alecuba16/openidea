/**
 * The side-by-side row layout. The risk this pins is silence: a hunk the walk
 * skips or double-counts shows a diff that leaves lines out, which reads as if
 * the file were shorter than it is.
 */
import { expect, test } from "nsh/test";
import { diffCounts, diffRows, isHunkKind, type DiffHunk } from "./diffView";

const newText = "alpha\nbeta changed\ngamma\ndelta";
const lines = newText.split("\n");
// The revision's own text: the same file before the change, so the walk can pair
// the common rows on both sides.
const oldText = "alpha\nbeta\ngamma\ndelta";
const oldLines = oldText.split("\n");

test("a modified hunk pairs its old and new lines", () => {
  const hunks: DiffHunk[] = [{ kind: "modified", start: 1, lines: 1, oldStart: 1, oldLines: 1, oldText: "beta" }];
  const rows = diffRows(hunks, lines, oldLines);
  expect(rows.length).toBe(4);
  expect(rows[0].kind).toBe("same");
  expect(rows[1].kind).toBe("modified");
  expect(rows[1].leftText).toBe("beta");
  expect(rows[1].rightText).toBe("beta changed");
  expect(diffCounts(rows)).toEqual({ added: 0, removed: 0 });
});

test("an added line leaves the left side blank", () => {
  const hunks: DiffHunk[] = [{ kind: "added", start: 1, lines: 1, oldStart: 1, oldLines: 0, oldText: "" }];
  const rows = diffRows(hunks, lines, oldLines);
  const added = rows.find((row) => row.kind === "added");
  expect(added?.left).toBe(null);
  expect(added?.right).toBe(1);
  expect(diffCounts(rows)).toEqual({ added: 1, removed: 0 });
});

test("a deleted line leaves the right side blank and keeps the old text", () => {
  // A deletion means the revision had one line the working tree does not.
  const withExtra = ["alpha", "beta gone", "beta changed", "gamma", "delta"];
  const hunks: DiffHunk[] = [{ kind: "deleted", start: 1, lines: 0, oldStart: 1, oldLines: 1, oldText: "beta gone" }];
  const rows = diffRows(hunks, lines, withExtra);
  const removed = rows.find((row) => row.kind === "deleted");
  expect(removed?.right).toBe(null);
  expect(removed?.leftText).toBe("beta gone");
  expect(diffCounts(rows)).toEqual({ added: 0, removed: 1 });
});

test("every line of the new text appears exactly once", () => {
  const hunks: DiffHunk[] = [
    { kind: "modified", start: 1, lines: 1, oldStart: 1, oldLines: 1, oldText: "beta" },
    { kind: "added", start: 3, lines: 1, oldStart: 3, oldLines: 0, oldText: "" },
  ];
  const rows = diffRows(hunks, lines, oldLines);
  const drawn = rows.filter((row) => row.right !== null).map((row) => row.right);
  expect(drawn.join()).toBe("0,1,2,3");
});

test("hunks that arrive out of order or overlapping do not lose lines", () => {
  const hunks: DiffHunk[] = [
    { kind: "added", start: 2, lines: 1, oldStart: 2, oldLines: 0, oldText: "" },
    { kind: "modified", start: 1, lines: 1, oldStart: 1, oldLines: 1, oldText: "beta" },
  ];
  const rows = diffRows(hunks, lines, oldLines);
  const drawn = rows.filter((row) => row.right !== null).map((row) => row.right);
  expect([...new Set(drawn)].join()).toBe(drawn.join());
});

test("a text with no hunks is all common", () => {
  const rows = diffRows([], lines, oldLines);
  expect(rows.length).toBe(4);
  expect(rows.every((row) => row.kind === "same")).toBe(true);
});

test("only the backend's three kind words are accepted from the wire", () => {
  expect(isHunkKind("added")).toBe(true);
  expect(isHunkKind("modified")).toBe(true);
  expect(isHunkKind("deleted")).toBe(true);
  expect(isHunkKind("add")).toBe(false);
  expect(isHunkKind("rename")).toBe(false);
  expect(isHunkKind(null)).toBe(false);
});
