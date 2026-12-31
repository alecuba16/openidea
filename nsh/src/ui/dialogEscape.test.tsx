/**
 * The dialogs' Escape key, driven the way the shell runs: the default keymap
 * is bound (`bindDefaultKeymap`, `escape` lands on `toolwindow.focusEditor`,
 * keymap.ts:466), which is what shadowed the Dialog primitive's own close
 * before each dialog took the key itself. A test harness that binds nothing
 * would not reproduce the defect, so the harness binds the real preset.
 *
 * The field heights ride along: a form input is 28 tall as the reference's
 * `--h-field` (Input.module.css:3), where the port's Input drew at its text's
 * height (17) until the call sites stated one.
 */
import { expect, open, test } from "nsh/test";

async function app() {
  const a = await open("../../dialogEscapeHarness.tsx", { width: 1000, height: 700 });
  await a.waitFor("id:dialog-escape-harness-ready");
  return a;
}

test("Escape closes a dialog with the default keymap bound", async () => {
  const a = await app();
  await a.press("label:Open Pair Mobile");
  await a.waitFor("text:Pair Mobile Device with This Computer");
  // The dialog's own binding took the key from `toolwindow.focusEditor`.
  await a.keyboard.press("Escape");
  expect(a.layout("text:Pair Mobile Device with This Computer")).toBeNull();
});

test("Escape closes a dialog while one of its inputs holds the focus", async () => {
  const a = await app();
  await a.press("label:Open Workspace");
  await a.waitFor("text:New Workspace");
  await a.type("label:Workspace name", "demo");
  // `when: "always"` is what takes Escape inside a focused input.
  await a.keyboard.press("Escape");
  expect(a.layout("text:New Workspace")).toBeNull();
});

test("the newest dialog closes first, the one under it on the next Escape", async () => {
  const a = await app();
  await a.press("label:Open Workspace");
  await a.waitFor("text:New Workspace");
  // The Browse row opens the folder picker over the workspace dialog: the
  // picker bound Escape last, so it holds the key, not the dialog under it.
  await a.press("label:Choose workspace location");
  await a.waitFor("text:Show hidden folders");
  await a.keyboard.press("Escape");
  expect(a.layout("text:Show hidden folders")).toBeNull();
  expect(a.layout("text:New Workspace")).not.toBeNull();
  await a.keyboard.press("Escape");
  expect(a.layout("text:New Workspace")).toBeNull();
});

test("a form input draws at the reference's field height, 28", async () => {
  const a = await app();
  await a.press("label:Open Workspace");
  await a.waitFor("text:New Workspace");
  const name = a.layout("label:Workspace name");
  expect(name).not.toBeNull();
  expect(Math.round(name!.height)).toBe(28);
});

test("a data source field draws at 28 too, from its field class", async () => {
  const a = await app();
  await a.press("label:Open Data Source");
  await a.waitFor("text:New Data Source");
  const field = a.layout("label:Name");
  expect(field).not.toBeNull();
  expect(Math.round(field!.height)).toBe(28);
});
