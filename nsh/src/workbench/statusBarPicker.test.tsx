/**
 * The status bar's Line Separator picker: the reference's LineEndingStatus is a
 * button that opens a menu of the three separators, the current one checked
 * (`src/editor/core/view/StatusItems.tsx:582-612`). This port drew the label as
 * plain text, with a comment saying the shell had no separator action, while it
 * carried file.lineSeparators.lf / .cr / .crLf all along.
 */
import { expect, open, test } from "nsh/test";

test("the line-ending item is pressable and opens the reference's menu", async () => {
  const app = await open("../../statusBarPickerHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await app.waitFor("id:picker-ready");
  await app.waitFor("id:statusbar");

  // A pressable item, not plain text: the reference's own widget is a button.
  await app.press("label:Line Separator");
  await app.waitFor("text:Windows (\\r\\n)");
  expect(app.shows("text:Unix and macOS (\\n)")).toBe(true);
  expect(app.shows("text:Classic Mac OS (\\r)")).toBe(true);
});
