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
  // The reference's fetch/pull/push set is icon-only `IconButton`s with
  // titles (FetchButton.tsx:7-13), so the row is asserted by their labels.
  await app.waitFor("label:Fetch");
  await app.waitFor("label:Pull");
  await app.waitFor("label:Push");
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
