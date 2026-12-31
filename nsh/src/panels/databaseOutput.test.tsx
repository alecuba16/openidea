/**
 * The follow rule's driven half: the panel against a scripted backend over
 * `databaseOutputHarness.tsx`, the focus moved by the harness's own buttons
 * because no harness mounts an editor area, and the manual pick taken by the
 * harness's pick button because a headless run cannot open the Select's
 * popup (the svn dialog's test says the same); the readout is the panel's own
 * selected console, because the Select is a native component whose trigger
 * text is not on screen. Focusing a listed SQL document switches the console
 * to it, a manual pick overrides the follow until another console is
 * focused, and other focuses keep what is shown.
 */
import { expect, open, test } from "nsh/test";

const SHOP = "/proj/consoles/db/shop/console.sql";
const NOTES = "/proj/scratch/notes.sql";

async function harness() {
  const app = await open("../../databaseOutputHarness.tsx", { width: 1000, height: 700 });
  await app.waitFor("id:database-output-harness-ready");
  await app.waitFor("id:database-output-harness-selected");
  // The harness boots focused on main.rs, so the panel keeps its first console.
  expect(app.texts("id:database-output-harness-selected")).toEqual([SHOP]);
  return app;
}

test("focusing a listed SQL document switches the console to it", async () => {
  const app = await harness();
  await app.press("label:Focus notes.sql");
  await app.waitUntil(() => app.texts("id:database-output-harness-selected")[0] === NOTES);
  expect(app.texts("id:database-output-harness-selected")).toEqual([NOTES]);
});

test("a manual pick overrides the follow until another console is focused", async () => {
  const app = await harness();
  await app.press("label:Focus notes.sql");
  await app.waitUntil(() => app.texts("id:database-output-harness-selected")[0] === NOTES);
  await app.press("label:Pick console.sql");
  await app.waitUntil(() => app.texts("id:database-output-harness-selected")[0] === SHOP);
  // The pick stands under focuses that name no console, and under its own.
  await app.press("label:Focus main.rs");
  await app.waitFor("id:database-output-harness-focused");
  expect(app.texts("id:database-output-harness-selected")).toEqual([SHOP]);
  await app.press("label:Focus notes.sql");
  await app.waitFor("id:database-output-harness-focused");
  expect(app.texts("id:database-output-harness-selected")).toEqual([SHOP]);
  await app.press("label:Focus query.sql");
  await app.waitFor("id:database-output-harness-focused");
  expect(app.texts("id:database-output-harness-selected")).toEqual([SHOP]);
  // The move to another console is the move that follows again.
  await app.press("label:Focus console.sql");
  await app.waitUntil(() => app.texts("id:database-output-harness-selected")[0] === SHOP);
  expect(app.texts("id:database-output-harness-selected")).toEqual([SHOP]);
});
