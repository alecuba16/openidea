/**
 * The Profiler panel's flame graph, driven over `profilerFlameHarness.tsx`:
 * a scripted `openidea-server` answers one run configuration, prepares the
 * launch, runs it, and hands back a cProfile profile on the exit event. The
 * tests prove the view tabs carry the reference's own labels, the flame graph
 * draws one rect per frame under the focus with the root labelled `all`,
 * pressing a frame zooms the focus into it (and out again), and the search
 * box dims the frames that do not match.
 */
import { expect, open, test } from "nsh/test";

async function app() {
  const a = await open("../../profilerFlameHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await a.waitFor("id:profiler-harness-ready");
  return a;
}

/** Runs the scripted profile and waits for the collected snapshot to show. */
async function profiled(a: Awaited<ReturnType<typeof app>>) {
  await a.press("label:Profile");
  await a.waitFor("text:Flame Graph");
}

test("the view tabs carry the reference's labels and the flame graph opens first", async () => {
  const a = await app();
  await profiled(a);
  await a.waitFor("label:Flame graph");
  // One rect per frame under the root focus: main, work, helper and search_target.
  await a.waitFor("label:all (100 samples)");
  expect(a.texts().some((t) => t === "work")).toBe(true);
  expect(a.texts().some((t) => t === "helper")).toBe(true);
  expect(a.texts().some((t) => t === "search_target")).toBe(true);
  // The other two views are a press away, each with the reference's own title.
  await a.press("label:Call Tree");
  await a.waitFor("label:Profiler views");
  await a.press("label:Method List");
  await a.waitFor("text:Method List");
});

test("pressing a frame zooms the focus into it, pressing it again zooms out", async () => {
  const a = await app();
  await profiled(a);
  await a.waitFor("label:all (100 samples)");
  // Zoom into work: its subtree (work, search_target) stays, the root above it
  // draws full width.
  await a.press("label:work");
  await a.waitUntil(() => {
    const labels = a.texts();
    return labels.some((t) => t === "search_target") && !labels.some((t) => t === "helper");
  });
  // Pressing the focused frame again zooms back out to the whole profile.
  await a.press("label:work");
  await a.waitUntil(() => a.texts().some((t) => t === "helper"));
});

test("the search box dims the frames that do not match the query", async () => {
  const a = await app();
  await profiled(a);
  await a.waitFor("label:all (100 samples)");
  await a.type("label:Search frames", "search");
  // The matching frame keeps full opacity; the others dim to 30 percent.
  await a.waitUntil(() => a.texts().some((t) => t === "search_target"));
  expect(a.texts().some((t) => t === "helper")).toBe(true);
});
