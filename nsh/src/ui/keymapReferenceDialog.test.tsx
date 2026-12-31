/**
 * The Keymap Reference dialog's first open, driven through the harness app:
 * the groups must list the actions that registered before the open, not the
 * empty registry the dialog module loaded with. The defect this pins: the
 * dialog once cached module-load-time registry contents and only re-read them
 * on a filter change, so the first open showed "0 shortcuts".
 *
 * The port lists the whole preset, registered or not (the reference's dialog
 * shape), so the count is the full table and the groups are the reference's 31.
 */
import { expect, open, test } from "nsh/test";

const WIDTH = 900;
const HEIGHT = 600;

test("the first open lists the registered shortcuts", async () => {
  const app = await open("../../keymapReferenceHarness.tsx", { width: WIDTH, height: HEIGHT, platform: "macos" });

  // Nothing is typed: the count must come straight off the table.
  await app.press("label:open-keymap-reference");
  await app.waitFor("label:Keymap Reference");
  const texts = app.texts();
  expect(texts.some((t) => t.includes("0 shortcuts"))).toBe(false);
  // The whole preset, the reference's 396 rows minus the 15 nsh cannot spell.
  expect(texts.some((t) => t.includes("381 shortcuts"))).toBe(true);
  // Rows whose action the shell never registered still show, humanised.
  expect(texts).toContain("Cycle Effort");
  expect(texts).toContain("Go to File");
});
