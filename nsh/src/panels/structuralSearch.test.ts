/**
 * The Search / Replace Structurally pure helpers: the query the wire runs, the
 * event stream reduced to what the Usages view shows, and the replacement
 * preview rows. Free of ipc so each one tests on its own.
 */
import { expect, test } from "nsh/test";
import {
  buildStructuralQuery,
  matchLocations,
  matchKey,
  buildReplaceEdit,
  summarizeStructural,
  structuralTabLabel,
  type StructuralFile,
  type StructuralSummary,
} from "./structuralSearch";

const range = (line: number, col: number, endLine = line, endCol = col + 3) => ({
  start: { line, col },
  end: { line, col: endCol },
});

const file = (path: string, relPath: string, matches: StructuralFile["matches"]): StructuralFile => ({
  path,
  relPath,
  matches,
});

test("buildStructuralQuery defaults maxMatches to the wire's 5000 and trims the pattern", () => {
  expect(buildStructuralQuery({ pattern: "  $a$.equals($b$) ", language: "java", replacement: null })).toEqual({
    pattern: "$a$.equals($b$)",
    language: "java",
    replacement: null,
    maxMatches: 5000,
  });
  expect(buildStructuralQuery({ pattern: "foo($$$A)", language: "typescript", replacement: "bar($$$A)" })).toEqual({
    pattern: "foo($$$A)",
    language: "typescript",
    replacement: "bar($$$A)",
    maxMatches: 5000,
  });
  // An empty replacement template is no replacement, as the dialog treats it.
  expect(buildStructuralQuery({ pattern: "p", language: "rust", replacement: "  " }).replacement).toBeNull();
});

test("matchLocations turns files into one location per match", () => {
  const a = file("/r/a.rs", "a.rs", [{ range: range(3, 0), text: "foo()", replacement: null }]);
  const b = file("/r/b.rs", "src/b.rs", [
    { range: range(0, 1), text: "foo()", replacement: null },
    { range: range(9, 2), text: "foo()", replacement: null },
  ]);
  expect(matchLocations([a, b])).toEqual([
    { path: "/r/a.rs", range: range(3, 0) },
    { path: "/r/b.rs", range: range(0, 1) },
    { path: "/r/b.rs", range: range(9, 2) },
  ]);
});

test("buildReplaceEdit keeps one edit per match carrying a replacement, minus the excluded", () => {
  const files = [
    file("/r/a.rs", "a.rs", [
      { range: range(1, 0), text: "x.equals(y)", replacement: "Objects.equals(x, y)" },
      { range: range(5, 0, 5, 12), text: "x.equals(z)", replacement: null },
    ]),
    file("/r/b.rs", "b.rs", [{ range: range(2, 0), text: "q.equals(w)", replacement: "Objects.equals(q, w)" }]),
  ];
  const excluded = new Set([matchKey("/r/a.rs", 0)]);
  const edit = buildReplaceEdit(files, excluded);
  expect(edit.files).toEqual([
    {
      kind: "edit",
      path: "/r/b.rs",
      edits: [{ range: range(2, 0), new_text: "Objects.equals(q, w)" }],
    },
  ]);
});

test("matchKey names file and index, so two matches in one file differ", () => {
  expect(matchKey("/r/a.rs", 0)).not.toBe(matchKey("/r/a.rs", 1));
  expect(matchKey("/r/a.rs", 0)).not.toBe(matchKey("/r/b.rs", 0));
});

test("summarizeStructural reduces file and done events and keeps the last summary", () => {
  let state = summarizeStructural(null, null);
  const fa = file("/r/a.rs", "a.rs", [
    { range: range(0, 0), text: "foo()", replacement: null },
    { range: range(1, 0), text: "foo()", replacement: null },
  ]);
  state = summarizeStructural(state, { type: "file", file: fa });
  expect(state.files).toEqual([fa]);
  expect(state.summary).toBeNull();
  const summary: StructuralSummary = { files: 1, matches: 2, limitHit: false, cancelled: false, elapsedMs: 12 };
  state = summarizeStructural(state, { type: "done", summary });
  expect(state.files).toEqual([fa]);
  expect(state.summary).toEqual(summary);
  const fb = file("/r/b.rs", "b.rs", [{ range: range(0, 0), text: "foo()", replacement: null }]);
  state = summarizeStructural(state, { type: "file", file: fb });
  expect(state.files.map((f) => f.relPath)).toEqual(["a.rs", "b.rs"]);
  // Files stream sorted by relative path, as the reference sorts its results.
  const first = summarizeStructural(null, { type: "file", file: fb });
  const sorted = summarizeStructural(first, { type: "file", file: fa });
  expect(sorted.files.map((f) => f.relPath)).toEqual(["a.rs", "b.rs"]);
});

test("structuralTabLabel collapses whitespace and truncates the pattern as the reference's label does", () => {
  expect(structuralTabLabel("$a$.equals($b$)")).toBe("$a$.equals($b$)");
  expect(structuralTabLabel("  foo($$$A)\n  ")).toBe("foo($$$A)");
  const long = `${"a".repeat(80)}`;
  expect(structuralTabLabel(long)).toBe(`${"a".repeat(59)}…`);
});
