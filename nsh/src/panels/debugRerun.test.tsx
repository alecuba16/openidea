/**
 * The Debug toolbar's Rerun, driven without a real adapter: the harness's
 * scripted backend answers `debug_start` with a session id, so the panel
 * adopts the session, and the test reads the start and stop frames back. The
 * reference's rerun repeats the root session's launch, stopping the live root
 * first (state.ts:1343 `rerunSession`); the button's gate is the reference's
 * `debugCanRerun`.
 */
import { expect, open, test } from "nsh/test";

async function app() {
  const a = await open("../../debugRerunHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await a.waitFor("id:debug-rerun-ready");
  return a;
}

test("Rerun stays hidden before a session and stops the live root before repeating its launch", async () => {
  const a = await app();
  // No session yet: the Start side of the toolbar shows, no Rerun.
  expect(a.shows("label:Rerun")).toBe(false);
  await a.press("label:Launch");
  await a.waitFor("id:start-sent-0");
  // The session is live, so the toolbar shows Stop and Rerun.
  await a.waitFor("label:Rerun");
  await a.press("label:Rerun");
  // The live root is stopped first, then its launch repeats: the same config,
  // a second start frame.
  await a.waitFor("id:stop-sent-0");
  expect(a.texts("id:stop-sent-0")[0]).toContain("session");
  await a.waitFor("id:start-sent-1");
  expect(a.texts("id:start-sent-1")[0]).toBe(a.texts("id:start-sent-0")[0]);
});
