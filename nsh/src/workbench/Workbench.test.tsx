/**
 * The tool window header action row: the panel's own actions render next to
 * the title (git's fetch/pull/push set), and the kebab button opens the same
 * tool-window menu the stripe runs. Driven through the harness app
 * (`workbenchHeaderHarness.tsx`), because `open()` runs a bundle of its own.
 */
import { expect, open, test } from "nsh/test";

test("the git tool window header renders its action row", async () => {
  const app = await open("../../workbenchHeaderHarness.tsx", { width: 900, height: 600 });
  await app.waitFor("label:More tool window actions");
  expect(app.texts()).toContain("Refresh");
  expect(app.texts()).toContain("Fetch");
  expect(app.texts()).toContain("Pull");
  expect(app.texts()).toContain("Push");
});

test("the kebab menu opens the tool window actions and runs one", async () => {
  const app = await open("../../workbenchHeaderHarness.tsx", { width: 900, height: 600 });
  await app.press("label:More tool window actions");
  await app.waitFor("text:Hide Side Tool Windows");
  expect(app.texts()).toContain("Maximize Tool Window");
  // Hide Side Tool Windows clears the left dock, so the panel disappears.
  await app.press("text:Hide Side Tool Windows");
  await app.waitUntil(() => !app.texts().includes("Commit message"));
});
