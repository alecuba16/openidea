/**
 * The execution point's gutter mark and line background, `executionMark.ts`,
 * checked against the reference's own placement (`arrowMarkers` and
 * `Decoration.line` in `src/features/debugger/editor/execution.ts:301,311`):
 * one mark on the suspended line, none anywhere else, and the row painted
 * with the debug line ink the reference's `execLine` class carries
 * (`--openidea-line-bg: var(--bg-debug-line)`).
 */
import { expect, test } from "nsh/test";
import { executionDecoration } from "./executionMark";

test("one mark covers the suspended line alone", () => {
  const d = executionDecoration(4);
  expect(d.range).toEqual({ start: { line: 4, column: 0 }, end: { line: 5, column: 0 } });
  expect(d.gutter?.class).toBe("bg-warning");
  expect(d.lineClass).toBe("bg-debug-line");
});

test("the line is 0-based, as the editor's lines are", () => {
  expect(executionDecoration(0).range.start.line).toBe(0);
});
