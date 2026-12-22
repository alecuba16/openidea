/** Next / Previous Method over the document outline, as the reference walks it. */
import { expect, test } from "nsh/test";
import type { OutlineItem } from "../panels/structureView";
import { methodStop, methodStops } from "./structureNav";

const item = (name: string, kind: string, line: number, col = 0, children: OutlineItem[] = []): OutlineItem => ({
  name,
  detail: null,
  kind,
  range: { start: { line, col }, end: { line: line + 2, col: 0 } },
  selection_range: { start: { line, col }, end: { line, col: col + name.length } },
  children,
});

const outline: OutlineItem[] = [
  item("Thing", "struct", 0, 6, [
    item("count", "field", 2, 4),
    item("new", "method", 5, 7),
    item("total", "method", 9, 7),
  ]),
  item("helper", "function", 14, 3),
];

test("the stops are the types and methods in document order, without fields", () => {
  expect(methodStops(outline)).toEqual([
    { line: 0, col: 6 },
    { line: 5, col: 7 },
    { line: 9, col: 7 },
    { line: 14, col: 3 },
  ]);
});

test("Next Method lands on the first stop past the caret's line", () => {
  expect(methodStop(outline, { line: 0, col: 0 }, 1)).toEqual({ line: 5, col: 7 });
  expect(methodStop(outline, { line: 6, col: 0 }, 1)).toEqual({ line: 9, col: 7 });
  expect(methodStop(outline, { line: 14, col: 0 }, 1)).toBeNull();
});

test("Previous Method lands on the last stop before the caret, by line then column", () => {
  expect(methodStop(outline, { line: 14, col: 0 }, -1)).toEqual({ line: 9, col: 7 });
  expect(methodStop(outline, { line: 9, col: 8 }, -1)).toEqual({ line: 9, col: 7 });
  expect(methodStop(outline, { line: 9, col: 7 }, -1)).toEqual({ line: 5, col: 7 });
  expect(methodStop(outline, { line: 0, col: 6 }, -1)).toBeNull();
});

test("an outline with nothing to walk to answers null either way", () => {
  expect(methodStops([])).toEqual([]);
  expect(methodStop([], { line: 3, col: 0 }, 1)).toBeNull();
  expect(methodStop([], { line: 3, col: 0 }, -1)).toBeNull();
});
