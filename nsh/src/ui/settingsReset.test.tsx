/**
 * The per-leaf Reset's own wire trace and notification, driven through
 * `settingsResetHarness.tsx`: a scripted backend over a fake WebSocket whose
 * tree carries one boolean leaf, so the page draws exactly one Reset. One
 * Reset press must write `settings_set` with JSON null once and file one
 * notification, "Show Line Numbers reset to default"; before the fix the same
 * press also filed "Show Line Numbers saved", because resetLeaf went through
 * write's own report (seen live, laneAM 2026-12-31).
 */
import { expect, open, test } from "nsh/test";

async function app() {
  const a = await open("../../settingsResetHarness.tsx", { width: 1000, height: 700 });
  await a.waitFor("id:settings-reset-harness-ready");
  await a.press("label:Open Settings");
  await a.waitFor("text:This project");
  await a.press("label:editor");
  await a.waitFor("label:Reset Show Line Numbers to default");
  return a;
}

test("one Reset writes null once and files one notification", async () => {
  const a = await app();
  await a.press("label:Reset Show Line Numbers to default");
  // The write the backend saw: the dotted key, JSON null.
  await a.waitFor("text:write editor.showLineNumbers null");
  // Exactly one write for the press.
  expect(a.shows("id:write-1")).toBe(false);
  // One notification filed: the reset's own, not a saved one beside it.
  await a.waitFor("text:Show Line Numbers reset to default");
  expect(a.shows("text:Show Line Numbers saved")).toBe(false);
  expect(a.shows("id:note-1")).toBe(false);
});
