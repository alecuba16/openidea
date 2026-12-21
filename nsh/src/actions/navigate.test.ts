import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { parseLineCol, registerNavigateActions } from "./navigate";

// The reference's `parseLineCol` (`src/editor/core/view/GotoLineDialog.tsx`):
// `line[:column]` or `line[,column]`, 1-based in, 0-based out.
test("Go to Line:Column parses line[:column] the way the reference does", () => {
  expect(parseLineCol("12")).toEqual({ line: 11, col: 0 });
  expect(parseLineCol("12:5")).toEqual({ line: 11, col: 4 });
  expect(parseLineCol(" 12 , 5 ")).toEqual({ line: 11, col: 4 });
  expect(parseLineCol("1")).toEqual({ line: 0, col: 0 });
  for (const bad of ["", "0", "0:5", "12:0", "-3", "abc", "12:", "12:5:1"]) expect(parseLineCol(bad)).toBeNull();
});

test("registers navigate.gotoLine", () => {
  const undo = registerNavigateActions();
  expect(getAction("navigate.gotoLine")?.id).toBe("navigate.gotoLine");
  undo();
  expect(getAction("navigate.gotoLine")).toBeUndefined();
});
