/**
 * The execution point's gutter mark, `executionMark.ts`, checked against the
 * reference's own placement (`arrowMarkers` in
 * `src/features/debugger/editor/execution.ts:311`): one mark on the suspended
 * line, none anywhere else.
 */
import { expect, test } from "nsh/test";
import { executionDecoration } from "./executionMark";

test("one mark covers the suspended line alone", () => {
  const d = executionDecoration(4);
  expect(d.range).toEqual({ start: { line: 4, column: 0 }, end: { line: 5, column: 0 } });
  expect(d.gutter?.class).toBe("bg-warning");
});

test("the line is 0-based, as the editor's lines are", () => {
  expect(executionDecoration(0).range.start.line).toBe(0);
});
