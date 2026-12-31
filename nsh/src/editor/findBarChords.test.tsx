/**
 * The find bar chords, driven through the harness app: the chords run through
 * the real keymap with the editor focused, because the point is that they
 * reach the bar and not the editor's own keys. The replace row is asserted by
 * its "Replace with" input, the find row by its absence.
 */
import { expect, open, test } from "nsh/test";

const WIDTH = 900;
const HEIGHT = 600;

test("mod+f opens the bar in find mode and mod+r in replace mode", async () => {
  const app = await open("../../findBarHarness.tsx", { width: WIDTH, height: HEIGHT, platform: "macos" });
  await app.waitFor("text:main.rs");

  // Find: the bar opens with the query row only, no replace row.
  await app.keyboard.press("mod+f");
  await app.waitFor("label:Find in file");
  expect(app.texts()).not.toContain("Replace all");

  // Close, then replace: the same bar now draws the replace row too, and
  // announces it: the bar's label names the mode it is in.
  await app.keyboard.press("Escape");
  expect(app.layout("label:Find in file")).toBeNull();
  await app.keyboard.press("mod+r");
  await app.waitFor("label:Replace in file");
  expect(app.texts()).toContain("Replace All");
});
