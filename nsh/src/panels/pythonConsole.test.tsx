/**
 * The Python Console's Stop button holds: one driver starts on mount, and
 * pressing Stop leaves the console stopped instead of starting another one.
 *
 * Driven over `pythonConsoleHarness.tsx`, the panel's own buttons. The panel's
 * mount effect used to read `status()` through `startConsole`, so the status
 * write a Stop makes re-ran the effect and started a fresh driver at once:
 * `run_start` went out twice for one press, which the raw socket showed. The
 * effect starts the driver untracked now.
 */
import { expect, open, test } from "nsh/test";

/** `S<starts>T<stops>`, as the probe draws the two counts. */
function counters(app: Awaited<ReturnType<typeof open>>) {
  const text = app.texts("id:probe-counters")[0] ?? "S0T0";
  const match = /^S(\d+)T(\d+)$/.exec(text);
  return { starts: Number(match?.[1] ?? "0"), stops: Number(match?.[2] ?? "0") };
}

async function harness() {
  const app = await open("../../pythonConsoleHarness.tsx", { width: 900, height: 600 });
  await app.waitFor("id:probe-counters");
  await app.waitUntil(() => counters(app).starts === 1);
  return app;
}

test("the panel starts one driver on mount", async () => {
  const app = await harness();
  expect(counters(app).starts).toBe(1);
});

test("Stop leaving the console stopped starts no second driver", async () => {
  const app = await harness();
  await app.press("label:Stop Console");
  await app.waitUntil(() => counters(app).stops === 1);
  await app.wait(50);
  // One start for the whole visit: the Stop's own status write did not restart it.
  expect(counters(app).starts).toBe(1);
  expect(app.enabled("label:Stop Console")).toBe(false);
});

test("Restart stops the driver and starts another", async () => {
  const app = await harness();
  await app.press("label:Restart Console");
  await app.waitUntil(() => counters(app).stops === 1 && counters(app).starts === 2);
  expect(counters(app).stops).toBe(1);
  expect(counters(app).starts).toBe(2);
});
