/**
 * The selection size the position widget reports. The same-line cases are the
 * ones a drag can go either way, so both directions are pinned here.
 */
import { expect, test } from "nsh/test";
import { selectionSize } from "./selectionSize";

const at = (line: number, column: number) => ({ line, column });

test("a same-line selection counts the same dragged either way", () => {
  const text = "hello world";
  expect(`${selectionSize(text, at(0, 3), at(0, 10)).selected}`).toBe("7");
  expect(`${selectionSize(text, at(0, 10), at(0, 3)).selected}`).toBe("7");
  expect(`${selectionSize(text, at(0, 4), at(0, 4)).selected}`).toBe("0");
});

test("a selection across lines counts the characters and the breaks in them", () => {
  const text = "abc\ndef\nghi";
  expect(JSON.stringify(selectionSize(text, at(0, 1), at(2, 1)))).toBe(`{"selected":8,"breaks":2}`);
  expect(JSON.stringify(selectionSize(text, at(2, 1), at(0, 1)))).toBe(`{"selected":8,"breaks":2}`);
  expect(JSON.stringify(selectionSize(text, at(0, 0), at(2, 3)))).toBe(`{"selected":11,"breaks":2}`);
});

test("an empty line inside the selection does not stop the count", () => {
  expect(JSON.stringify(selectionSize("a\n\nb", at(0, 0), at(2, 1)))).toBe(`{"selected":4,"breaks":2}`);
});
