/**
 * The tool window header tab strips this wave ports from the reference:
 * Build (Build Output / Sync, Sync only once a Gradle sync ran), TODO
 * (Project / Scope Based / Changes) and Terminal (one closable tab per
 * session). Driven through `headerTabsHarness.tsx`, because `open()` runs
 * a bundle of its own; the harness seeds the strips' state where the wire
 * would fill it, so the strips draw without a backend.
 *
 * The strips are measured with `layout`, not `texts`: the header scrolls, so
 * a clipped tab is still in the text list while its frame is off the island.
 */
import { expect, open, test } from "nsh/test";

const WIDTH = 1200;
const HEIGHT = 800;

async function app() {
  const a = await open("../../headerTabsHarness.tsx", { width: WIDTH, height: HEIGHT });
  await a.waitFor("id:header-tabs-harness-ready");
  return a;
}

/**
 * The strip of `id`, as the header drew it when `id`'s window was active.
 */
function stripFrame(a: Awaited<ReturnType<typeof app>>, id: string) {
  const frame = a.layout(`id:${id}-tabs`);
  expect(frame).not.toBeNull();
  return frame!;
}

/** Opens `title`'s tool window: the stripe's own button when it has one, else the "…" menu. */
async function openWindow(a: Awaited<ReturnType<typeof app>>, title: string, onStripe = false) {
  if (onStripe) {
    await a.press(`label:${title}`);
  } else {
    await a.press("label:More Tool Windows");
    await a.press(`text:${title}`);
  }
  await a.waitFor(`text:${title}`);
}

test("the Build header draws Build Output and Sync once a sync ran", async () => {
  const a = await app();
  expect(a.shows("text:Build Output")).toBe(true);
  expect(a.shows("text:Sync")).toBe(true);
  // The strip sits inside the tool window header's 41px row.
  const frame = stripFrame(a, "build");
  expect(Math.round(frame.height)).toBeLessThanOrEqual(41);
});

test("the Build header's Sync tab switches the body and back", async () => {
  const a = await app();
  await a.press("text:Sync");
  await a.waitFor("text:Gradle sync");
  // The strip still draws while the Sync body is on.
  expect(a.shows("text:Build Output")).toBe(true);
  await a.press("text:Build Output");
  await a.waitFor("text:Build completed successfully in 450 ms");
  expect(a.texts()).not.toContain("Gradle sync");
});

test("the TODO header draws Project, Scope Based and Changes", async () => {
  const a = await app();
  await openWindow(a, "TODO");
  expect(a.shows("text:Scope Based")).toBe(true);
  expect(a.shows("text:Changes")).toBe(true);
});

test("the TODO header's Scope Based tab shows the reference's scope choice row", async () => {
  const a = await app();
  await openWindow(a, "TODO");
  await a.press("text:Scope Based");
  await a.waitFor("text:Scope:");
});

test("the Terminal header draws one closable tab per session", async () => {
  const a = await app();
  // Terminal is pinned on the bottom stripe, so its own stripe button opens it.
  await openWindow(a, "Terminal", true);
  // The harness seeded two sessions; both numbered names show.
  expect(a.shows("text:Local")).toBe(true);
  expect(a.shows("text:Local (2)")).toBe(true);
  expect(a.shows("label:Close Local (2)")).toBe(true);
});

test("a Terminal tab's close drops its session and moves the selection", async () => {
  const a = await app();
  await openWindow(a, "Terminal", true);
  await a.press("label:Close Local (2)");
  await a.waitUntil(() => !a.texts().includes("Local (2)"));
  expect(a.shows("text:Local")).toBe(true);
});

test("the Terminal strip keeps its New Session button beside the tabs", async () => {
  const a = await app();
  await openWindow(a, "Terminal", true);
  expect(a.shows("label:New Session")).toBe(true);
});

test("a strip with onClose draws a close button per tab", async () => {
  const a = await app();
  const strip = a.layout("id:panel-tabs-close");
  expect(strip).not.toBeNull();
  expect(a.shows("label:Close one")).toBe(true);
  await a.press("label:Close one");
  expect(a.texts()).toContain("closed one");
});

test("the Find strip appears on the first search, not only when it mounts with one", async () => {
  const a = await app();
  // The harness opens Find with no searches, as a fresh window has none.
  await openWindow(a, "Find");
  expect(a.layout("id:find-tabs")).toBeNull();
  await a.press("label:Seed find search");
  // A component body runs once: a strip that returned null while its list was
  // empty never draws, so the search's own tab has to bring it in.
  await a.waitUntil(() => a.layout("id:find-tabs") !== null);
  expect(a.shows("text:'parse' in Project")).toBe(true);
});
