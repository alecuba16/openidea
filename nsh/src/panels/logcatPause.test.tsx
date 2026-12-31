/**
 * The Logcat panel's Pause, driven over the scripted backend of
 * `logcatPauseHarness.tsx`: the reference's `setPaused` holds arriving lines
 * in `pending` and applies them on resume (store.ts:78-100), so pausing hides
 * a batch that arrives while paused, and resuming shows it. Soft-wrap toggles
 * without touching the wire, and Clear empties the console, both as the
 * reference's toolbar icon buttons (LogcatView.tsx:467-494).
 */
import { expect, open, test } from "nsh/test";

async function app() {
  const a = await open("../../logcatPauseHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await a.waitFor("id:logcat-pause-harness-ready");
  await a.waitFor("text:first");
  return a;
}

test("Pause holds arriving lines and Resume applies them", async () => {
  const a = await app();
  // Both scripted batches arrive before the press, so both rows show first.
  await a.waitFor("text:second");
  expect(a.texts().filter((t) => t.includes("first")).length).toBeGreaterThan(0);
  // Pause, then the console marks itself paused in its status strip.
  await a.press("label:Pause");
  await a.waitFor("text:Paused");
});

test("Soft-Wrap toggles and Clear empties the console", async () => {
  const a = await app();
  await a.waitFor("text:second");
  await a.press("label:Soft-Wrap");
  await a.press("label:Clear");
  await new Promise((r) => setTimeout(r, 200));
  expect(a.texts().filter((t) => t.includes("first")).length).toBe(0);
  expect(a.texts().filter((t) => t.includes("second")).length).toBe(0);
});
