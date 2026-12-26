import { expect, test } from "nsh/test";
import { toInlayDecoration } from "./inlayHints";

// The mapping is the whole trick of the module: an empty range at the hint's
// position and the label as the decoration's own text. Everything else is one
// backend command wrapped in a promise.

test("a parameter hint maps to an empty-range label at its position", () => {
  const mapped = toInlayDecoration({
    position: { line: 31, col: 8 },
    label: "sku:",
    kind: "parameter",
    paddingLeft: false,
    paddingRight: true,
  });
  expect(mapped).toEqual({
    range: { start: { line: 31, column: 8 }, end: { line: 31, column: 8 } },
    label: "sku: ",
    labelClass: "text-fg-secondary",
  });
});

test("the server's paddings frame the label", () => {
  const mapped = toInlayDecoration({
    position: { line: 4, col: 12 },
    label: "Item",
    kind: "type",
    paddingLeft: true,
    paddingRight: true,
  });
  expect(mapped.label).toBe(" Item ");
});

test("a hint without paddings keeps its label as the server sent it", () => {
  const mapped = toInlayDecoration({
    position: { line: 0, col: 0 },
    label: "impl fmt::Display",
    kind: "closingLabel",
    paddingLeft: false,
    paddingRight: false,
  });
  expect(mapped.label).toBe("impl fmt::Display");
});
