/**
 * The Compare window's clipboard tab: the pure naming rules of the reference's
 * `clipboardDiffData`, which titles a comparison of the clipboard against a
 * file or the editor's selection.
 */
import { expect, test } from "nsh/test";
import { CLIPBOARD_LABEL, clipboardRightLabel, clipboardTitle } from "./clipboardDiff";

test("the tab's title names the file, and the selection when one is compared", () => {
  expect(clipboardTitle("/p/src/a.ts", null)).toBe("Clipboard ↔ a.ts");
  expect(clipboardTitle("/p/src/a.ts", "selected text")).toBe("Clipboard ↔ a.ts (selection)");
});

test("the right side's label is the selection's file, else the file's name", () => {
  expect(clipboardRightLabel("/p/src/a.ts", null)).toBe("a.ts");
  expect(clipboardRightLabel("/p/src/a.ts", "selected text")).toBe("Selection from a.ts");
});

test("the clipboard side's label is the reference's own", () => {
  expect(CLIPBOARD_LABEL).toBe("From Clipboard");
});
