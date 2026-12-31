/**
 * The Compare window's two-revision tab, driven through
 * `compareRevisionsHarness.tsx`: a scripted backend over a fake WebSocket, so
 * the comparison loads from the `vcs_diff_revisions` answer the server echoes.
 * The tests read the panel's own view: the reference's tab title, the files
 * the scripted answer carries, and the wire call the list came from.
 */
import { expect, open, test } from "nsh/test";

const PARENT = "1a2b3c4567890123456789012345678901234567";
const COMMIT = "4d5e6f7890123456789012345678901234567890";

async function harness() {
  const app = await open("../../compareRevisionsHarness.tsx", { width: 1200, height: 800 });
  await app.waitFor("id:compare-revisions-harness-ready");
  return app;
}

/** The JSON args of every `cmd` frame the app sent, in send order. */
function sent(app: Awaited<ReturnType<typeof harness>>, cmd: string): unknown[] {
  return app
    .texts()
    .filter((text) => text.startsWith(`${cmd} `))
    .map((text) => JSON.parse(text.slice(cmd.length + 1)));
}

test("a two-revision comparison opens with the reference's title and its files", async () => {
  const app = await harness();
  // The log chip prefills both revisions: the commit's parent and the commit.
  await app.waitFor("label:Compare 4d5e6f7 with its parent");
  await app.press("label:Compare 4d5e6f7 with its parent");
  await app.waitFor("text:2 files");
  expect(app.shows("text:lib.rs")).toBe(true);
  expect(app.shows("text:added.rs")).toBe(true);
  expect(app.shows("text:2 files")).toBe(true);
  // The tab's title is the reference's caption, the parent first as from.
  expect(app.shows(`label:Changes between 1a2b3c4 and 4d5e6f7`)).toBe(true);
  // The list came from the scripted `vcs_diff_revisions` answer.
  const calls = sent(app, "vcs_diff_revisions");
  expect(calls[calls.length - 1]).toMatchObject({ from: PARENT, to: COMMIT });
});

test("typed From and To revisions compare without the log's prefill", async () => {
  const app = await harness();
  await app.type("label:From revision", "1a2b3c4");
  await app.type("label:To revision", "4d5e6f7");
  await app.press("label:Compare two revisions");
  await app.waitFor("text:2 files");
  expect(app.shows("text:lib.rs")).toBe(true);
  expect(app.shows("text:added.rs")).toBe(true);
  expect(app.shows(`label:Changes between 1a2b3c4 and 4d5e6f7`)).toBe(true);
  const calls = sent(app, "vcs_diff_revisions");
  expect(calls[calls.length - 1]).toMatchObject({ from: "1a2b3c4", to: "4d5e6f7" });
});

test("nothing is compared until a revision pair is given", async () => {
  const app = await harness();
  expect(app.shows("text:Changes between")).toBe(false);
  expect(sent(app, "vcs_diff_revisions")).toEqual([]);
});
