/**
 * The New Workspace dialog's browse rows end to end, against
 * `workspaceDialogHarness.tsx`'s scripted backend: the Location row's Browse
 * and the Add Projects button both ask the folder picker with the
 * reference's own titles, the returned path lands in the location (the
 * discovery scan is sent over the wire with the chosen folder for Add
 * Projects), and a cancelled pick leaves the draft untouched. The picker is
 * scripted through the dialog's test seam, so the real `folderPicker.tsx`
 * browser is not what these tests drive.
 */
import { expect, open, test } from "nsh/test";

async function harness() {
  const app = await open("../../workspaceDialogHarness.tsx", { width: 800, height: 600, network: "live" });
  await app.wait(1200);
  await app.waitFor("text:create");
  return app;
}

/** The harness's own draft row, `<path>|<projects>`, once it reads `value`. */
async function draftRow(app: Awaited<ReturnType<typeof harness>>, value: string): Promise<boolean> {
  await app.wait(500);
  return app.texts().some((t) => t === value);
}

test("Location's Browse asks the picker with the reference's title and writes the chosen path", async () => {
  const app = await harness();
  await app.press("label:Open the dialog");
  await app.waitFor("text:New Workspace");
  await app.press("label:Choose workspace location");
  // The scripted picker was asked with the reference's title, starting at the
  // form's own location, and answered /work, which the draft now holds.
  await app.waitFor("text:pick Workspace Location /work/workspace");
  expect(await draftRow(app, "/work|/work/repo")).toBe(true);
});

test("Add Projects asks the picker with the reference's title and scans the chosen folder", async () => {
  const app = await harness();
  await app.press("label:Open the dialog");
  await app.waitFor("text:New Workspace");
  await app.press("label:Add Projects");
  // The scripted picker answered /work, so the discovery wire carries it.
  await app.waitFor("text:pick Add Projects -");
  await app.waitUntil(() =>
    app.texts().some((t) => t.startsWith("cmd workspace_discover_projects ") && t.includes('"/work"')),
  );
});

test("a cancelled pick leaves the draft unchanged", async () => {
  const app = await harness();
  await app.press("label:Cancel the pick");
  await app.waitFor("text:New Workspace");
  await app.press("label:Choose workspace location");
  // The scripted picker answered nothing, so the location stays the default.
  await app.waitFor("text:pick Workspace Location /work/workspace");
  expect(await draftRow(app, "/work/workspace|/work/repo")).toBe(true);
  expect(app.texts().some((t) => t === "|/work/repo")).toBe(false);
});
