/**
 * The Keymap Reference dialog's first open, driven through the harness app:
 * the groups must list the actions that registered before the open, not the
 * empty registry the dialog module loaded with. The defect this pins: the
 * dialog once cached module-load-time registry contents and only re-read them
 * on a filter change, so the first open showed "0 shortcuts".
 */
import { expect, open, test } from "nsh/test";

const WIDTH = 900;
const HEIGHT = 600;

test("the first open lists the registered shortcuts", async () => {
  const app = await open("../../keymapReferenceHarness.tsx", { width: WIDTH, height: HEIGHT, platform: "macos" });

  // Nothing is typed: the count must come straight off the registry.
  await app.press("label:open-keymap-reference");
  await app.waitFor("label:Keymap Reference");
  const texts = app.texts();
  expect(texts).toContain("Go to File");
  expect(texts.some((t) => t.includes("0 shortcuts"))).toBe(false);
});
