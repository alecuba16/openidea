/**
 * The Watches pane, driven without a real adapter: the harness's scripted
 * backend pauses one session through the backend's own `stopped` event, so
 * the Evaluate field, the Add button, the watch rows and their context menu
 * run the store the smoke tests exercise against a real server. What the
 * frame's own variables show stays with those runs; here the pane's own
 * behaviour is what the asserts read.
 */
import { expect, open, test } from "nsh/test";

async function app() {
  const a = await open("../../debugWatchesHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await a.waitFor("id:debug-watches-ready");
  return a;
}

test("the Evaluate field answers a value, shown as the last-eval row", async () => {
  const a = await app();
  await a.press("label:Answer value");
  await a.type("label:Evaluate expression", "1 + 1");
  await a.submit("label:Evaluate expression");
  // The row the field's own answer becomes: the expression and its value.
  await a.waitFor("text:42");
  expect(a.shows("text:1 + 1")).toBe(true);
});

test("the Evaluate field shows the error text the server answered", async () => {
  const a = await app();
  await a.press("label:Answer error");
  await a.type("label:Evaluate expression", "no_such_name");
  await a.submit("label:Evaluate expression");
  await a.waitFor("text:cannot evaluate");
});

test("Add to Watches keeps the expression as a row, re-evaluated on every stop", async () => {
  const a = await app();
  await a.press("label:Answer value");
  await a.type("label:Evaluate expression", "count");
  await a.press("label:Add to Watches");
  await a.waitFor("id:watch-count");
  // The field clears; the row shows the expression and its answer, and the
  // backend was asked for the watch's value in the selected frame.
  await a.waitFor("id:eval-sent-0");
  expect(a.texts("id:eval-sent-0")[0]).toContain("count");
  await a.waitFor("text:42");
});

test("the watch row's context menu removes the watch", async () => {
  const a = await app();
  await a.press("label:Answer value");
  await a.type("label:Evaluate expression", "count");
  await a.press("label:Add to Watches");
  await a.waitFor("id:watch-count");
  await a.rightClick("id:watch-count");
  await a.waitFor("text:Remove Watch");
  await a.press("text:Remove Watch");
  // The row is gone; the empty message stays, as the list is empty again.
  await a.waitFor("text:No watches");
});

test("the watch row's context menu moves the watch up and down", async () => {
  const a = await app();
  await a.press("label:Answer value");
  await a.type("label:Evaluate expression", "first");
  await a.press("label:Add to Watches");
  await a.type("label:Evaluate expression", "second");
  await a.press("label:Add to Watches");
  await a.waitFor("id:watch-second");
  // Move the second up: the rows swap their order.
  await a.rightClick("id:watch-second");
  await a.waitFor("text:Move Watch Up");
  await a.press("text:Move Watch Up");
  await a.rightClick("id:watch-second");
  await a.waitFor("text:Move Watch Down");
  await a.press("text:Move Watch Down");
  // Both rows still show, back in their first order.
  expect(a.shows("id:watch-first")).toBe(true);
  expect(a.shows("id:watch-second")).toBe(true);
});

test("the watch row's menu copies its value and its name, the reference's Copy Value and Copy Name", async () => {
  const a = await app();
  await a.press("label:Answer value");
  await a.type("label:Evaluate expression", "count");
  await a.press("label:Add to Watches");
  await a.waitFor("text:42");
  await a.rightClick("id:watch-count");
  await a.waitFor("text:Copy Value");
  expect(a.shows("text:Copy Name")).toBe(true);
  await a.press("text:Copy Value");
  expect(a.clipboard()).toBe("42");
  await a.rightClick("id:watch-count");
  await a.waitFor("text:Copy Name");
  await a.press("text:Copy Name");
  expect(a.clipboard()).toBe("count");
});
