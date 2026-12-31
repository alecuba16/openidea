/**
 * The Watches list's own persistence, as the reference's `localStorage` map is
 * (state.ts:1741): per project root, kept on every add, remove and move. The
 * pane's own behaviour is covered by `debugWatches.test.tsx` over the harness;
 * these drive the store directly, as the breakpoints tests drive theirs.
 */
import { Storage } from "nsh";
import { expect, test } from "nsh/test";
import { projectRoot } from "./projectRoot";
import { watchesForTests } from "./debug";

/** The reference's own key, as `watchKey` builds it (state.ts:1742). */
const key = (root: string) => `openidea.debugger.watches:${root}`;

test("an add persists the project's watches under the reference's key", async () => {
  const root = "/tmp/watch-persist";
  projectRoot.set(root);
  await Storage.removeItem(key(root));
  watchesForTests.watches.set([]);
  watchesForTests.addWatch("count");
  watchesForTests.addWatch("items.length");
  // A duplicate stays one row, as the reference's `addWatch` keeps it.
  watchesForTests.addWatch("count");
  const raw = await Storage.getItem(key(root));
  expect(JSON.parse(raw ?? "null")).toEqual(["count", "items.length"]);
});

test("a removal and a move persist the new list", async () => {
  const root = "/tmp/watch-persist";
  projectRoot.set(root);
  watchesForTests.watches.set(["count", "items.length", "total"]);
  watchesForTests.removeWatch("items.length");
  watchesForTests.moveWatch("total", -1);
  const raw = await Storage.getItem(key(root));
  expect(JSON.parse(raw ?? "null")).toEqual(["total", "count"]);
});

test("without a project nothing is stored", async () => {
  projectRoot.set(null);
  watchesForTests.watches.set(["count"]);
  watchesForTests.addWatch("other");
  // The shared pre-project key is only written by a load that finds none of
  // the project's own; an add without a project stores nothing, as the
  // reference's `persistWatches` returns early.
  expect(await Storage.getItem("openidea.debugger.watches")).toBeNull();
});
