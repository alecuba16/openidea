/**
 * The Run panel's Rerun, driven over the scripted backend of
 * `runRerunHarness.tsx`: the reference's `rerunSession` stops the live
 * session first and repeats its launch (`rerunSession`, store.ts:2488-2491),
 * so the wire shows a `run_stop` between the two `run_start` frames, the
 * second with the same configuration. Before any run, Rerun stays disabled,
 * as the reference's toolbar shows it only on a session.
 */
import { expect, open, test } from "nsh/test";

type Call = { cmd: string; args: Record<string, unknown> };

async function app() {
  const a = await open("../../runRerunHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await a.waitFor("id:run-rerun-harness-ready");
  return a;
}

/** The commands the harness was sent, parsed from the rows it echoes per frame. */
function wire(a: Awaited<ReturnType<typeof app>>): Call[] {
  return a
    .texts()
    .filter((t) => t.startsWith("cmd "))
    .map((t) => {
      const rest = t.slice("cmd ".length);
      const space = rest.indexOf(" ");
      return { cmd: rest.slice(0, space), args: JSON.parse(rest.slice(space + 1) || "{}") };
    });
}

test("Rerun repeats the session's launch, stopping the live one first", async () => {
  const a = await app();
  // The configuration is scripted; the window's toolbar lives on a session
  // (the reference's empty state shows only the hints), so the probe starts it.
  await a.waitFor("text:cargo run probe");
  a.waitUntil(() => wire(a).some((c) => c.cmd === "run_configs"));
  await a.press("label:Start first run");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "run_start"));
  await a.waitFor("text:hello");
  // The live session's console: Rerun repeats its launch.
  await a.press("label:Rerun");
  // The reference stops the live session before the repeat.
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "run_stop"));
  const stops = wire(a).filter((c) => c.cmd === "run_stop");
  expect(stops.length).toBe(1);
  // Then the same configuration starts again.
  await a.waitUntil(() => wire(a).filter((c) => c.cmd === "run_start").length === 2);
  const starts = wire(a).filter((c) => c.cmd === "run_start");
  expect(JSON.stringify(starts[0]?.args.config)).toBe(JSON.stringify(starts[1]?.args.config));
});
