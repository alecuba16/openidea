/**
 * Breakpoint condition, hit count and log message editing, over
 * `debugBreakpointsHarness.tsx`: a scripted server answers the breakpoint
 * wire and echoes what the panel sends as rows. The asks are scripted by the
 * harness's answer buttons, through the panel's test seam, because a
 * headless run auto-cancels an `AlertDialog` the test cannot type into.
 * Untested here: the alert's own layout (a real platform's dialog), gutter
 * marks, and per-file persistence beyond the sync the harness's single file
 * covers.
 */
import { expect, open, test } from "nsh/test";

/** The breakpoint lists the harness echoed, newest last. */
function sent(a: Awaited<ReturnType<typeof openApp>>): Record<string, unknown>[] {
  return a
    .texts()
    .filter((t) => t.startsWith("bp "))
    .flatMap((t) => (JSON.parse(t.slice(3)) as { breakpoints: Record<string, unknown>[] }).breakpoints ?? []);
}

async function openApp() {
  const a = await open("../../debugBreakpointsHarness.tsx", { width: 1000, height: 700, platform: "macos" });
  await a.waitFor("id:debug-bps-ready");
  await a.press("label:Add breakpoint");
  await a.waitFor("text::2");
  return a;
}

test("a condition ask sets the field, sends it and marks the row", async () => {
  const a = await openApp();
  await a.press("label:Answer count over 3");
  await a.press("label:Edit breakpoint at :2");
  await a.waitUntil(() => sent(a).some((b) => b.condition === "count > 3"));
  // The reference's mark for a condition.
  await a.waitFor("text:if");
  expect(a.texts()).toContain("count > 3");
  const last = sent(a).at(-1);
  expect(last).toMatchObject({ line: 1, condition: "count > 3" });
});

test("a log message ask marks the row log and sends logMessage", async () => {
  const a = await openApp();
  await a.press("label:Answer hit total");
  // The log field is a menu item away, as the reference's fields row is.
  await a.rightClick("label:Edit breakpoint at :2");
  await a.press("text:Evaluate and log");
  await a.waitUntil(() => sent(a).some((b) => b.logMessage === "hit {total}"));
  await a.waitFor("text:log");
  expect(a.texts()).toContain("hit {total}");
  const last = sent(a).at(-1);
  expect(last).toMatchObject({ line: 1, logMessage: "hit {total}" });
});

test("an empty answer clears the field and the wire sends null again", async () => {
  const a = await openApp();
  await a.press("label:Answer count over 3");
  await a.press("label:Edit breakpoint at :2");
  await a.waitUntil(() => sent(a).some((b) => b.condition === "count > 3"));
  // A second ask answered with nothing clears it, as the reference's empty form does.
  await a.press("label:Answer empty");
  await a.press("label:Edit breakpoint at :2");
  await a.waitUntil(() => {
    const last = sent(a).at(-1);
    return last?.condition === null;
  });
  expect(a.texts()).not.toContain("count > 3");
  expect(a.texts()).not.toContain("if");
});

test("the row menu names each field and its current value", async () => {
  const a = await openApp();
  await a.press("label:Answer count over 3");
  await a.press("label:Edit breakpoint at :2");
  await a.waitUntil(() => sent(a).some((b) => b.condition === "count > 3"));
  await a.rightClick("label:Edit breakpoint at :2");
  await a.waitFor("text:Hit count");
  const texts = a.texts();
  expect(texts).toContain("Evaluate and log");
  expect(texts).toContain("Condition (count > 3)");
});

test("a cancelled ask changes nothing on the wire", async () => {
  const a = await openApp();
  await a.press("label:Answer cancel");
  const before = sent(a).length;
  await a.press("label:Edit breakpoint at :2");
  await a.wait(200);
  expect(sent(a).length).toBe(before);
});
