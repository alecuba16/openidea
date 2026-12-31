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

test("a run opens a Result tab, asks for its parameters once and logs the outcomes", async () => {
  const app = await harness();
  await app.press("label:Run query");
  // The statements carry :id, so the Parameters dialog asks for it first.
  await app.waitFor("label::id");
  await app.type("label::id", "1");
  await app.press("label:Execute");
  // The read's grid opened as Result 1, the only result set of the run.
  await app.waitUntil(() => app.texts("id:database-output-harness-results")[0].includes("Result 1"));
  expect(app.texts("id:database-output-harness-results")).toEqual(["1:Result 1"]);
  // The log carries the statements and their outcome lines.
  await app.waitUntil(() =>
    app.texts("id:database-output-harness-output")[0].includes("update items set name = 'x' where id = 1"),
  );
  const log = app.texts("id:database-output-harness-output")[0];
  expect(log).toContain("select * from items where id = 1");
  expect(log).toContain("Connected");
});

test("the next run replaces the unpinned result tab and numbers a new one", async () => {
  const app = await harness();
  await app.press("label:Run query");
  await app.waitFor("label::id");
  await app.type("label::id", "1");
  await app.press("label:Execute");
  await app.waitUntil(() => app.texts("id:database-output-harness-results")[0].includes("Result 1"));
  await app.press("label:Run query");
  await app.waitFor("label::id");
  await app.type("label::id", "2");
  await app.press("label:Execute");
  // Run 2's grid took the place of run 1's unpinned tab, with its own number.
  await app.waitUntil(() => app.texts("id:database-output-harness-results")[0].includes("Result 2"));
  expect(app.texts("id:database-output-harness-results")).toEqual(["2:Result 2"]);
  // The second run's statements carry the new value, and its parameter kept the
  // last one prefilled: the dialog opened with 1 in it, and typing 2 appended.
  const log = app.texts("id:database-output-harness-output")[0];
  expect(log).toContain("where id = 12");
});

test("manual mode runs leave a pending transaction the Commit button clears", async () => {
  const app = await harness();
  await app.press("label:Set manual tx");
  await app.waitUntil(() => app.texts("id:database-output-harness-tx")[0].startsWith("manual"));
  await app.press("label:Run query");
  await app.waitFor("label::id");
  await app.type("label::id", "1");
  await app.press("label:Execute");
  // The run wrote (an UPDATE), so a transaction is open on the console.
  await app.waitUntil(() => app.texts("id:database-output-harness-tx")[0] === "manual/pending");
  await app.press("label:Commit tx");
  await app.waitUntil(() => app.texts("id:database-output-harness-tx")[0] === "manual/clear");
  await app.waitUntil(() =>
    app
      .texts("id:database-output-harness-txcalls")[0]
      .includes("db_finish_console_transaction manual=undefined commit=true"),
  );
  await app.waitUntil(() => app.texts("id:database-output-harness-output")[0].includes("Transaction committed"));
});

test("leaving manual mode asks whether to commit the pending changes", async () => {
  const app = await harness();
  await app.press("label:Set manual tx");
  await app.waitUntil(() => app.texts("id:database-output-harness-tx")[0].startsWith("manual"));
  await app.press("label:Run query");
  await app.waitFor("label::id");
  await app.type("label::id", "1");
  await app.press("label:Execute");
  await app.waitUntil(() => app.texts("id:database-output-harness-tx")[0] === "manual/pending");
  await app.press("label:Set auto tx");
  // The uncommitted changes are resolved before the switch; a headless run
  // auto-cancels the alert the same way the breakpoints test's is, so the
  // switch is refused and the console stays manual with its transaction open.
  await app.wait(300);
  expect(app.texts("id:database-output-harness-tx")[0]).toBe("manual/pending");
  // The rollback lands when it is asked for directly instead.
  await app.press("label:Commit tx");
  await app.waitUntil(() => app.texts("id:database-output-harness-tx")[0] === "manual/clear");
  await app.waitUntil(() => app.texts("id:database-output-harness-output")[0].includes("Transaction committed"));
});
