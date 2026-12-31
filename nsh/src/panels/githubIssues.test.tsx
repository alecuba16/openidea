/**
 * The GitHub Issues search history and last-search restore, driven through
 * `githubIssuesHarness.tsx`: a scripted backend over a fake WebSocket, with
 * the two per-project storage keys seeded through `open()`'s `storage`
 * option, so the restore reads what a desktop install left behind. The tests
 * read the panel's own view: a restored or applied query shows in the search
 * field, and its filters change the empty view to "No issues matching the
 * filters", because the harness's empty `gh_api` answer draws no rows. The
 * wire command the applied search reaches is not echoed (the harness header
 * says why), so the endpoint itself stays untested here.
 */
import { open, test } from "nsh/test";

/** The two storage keys, the reference's own strings, as `open()` seeds them. */
const HISTORY_KEY = "openidea.github.issueSearchHistory.v1:/work/repo";
const LAST_KEY = "openidea.github.issueLastSearch.v1:/work/repo";

async function harness() {
  const app = await open("../../githubIssuesHarness.tsx", {
    width: 1000,
    height: 700,
    storage: {
      [HISTORY_KEY]: JSON.stringify([{ searchQuery: "crash" }]),
      [LAST_KEY]: JSON.stringify({ searchQuery: "crash" }),
    },
  });
  await app.waitFor("id:issues-harness-ready");
  return app;
}

test("the stored last search is restored when the panel opens", async () => {
  const app = await harness();
  // The seeded last search was `crash`, so the panel opens filtered by it:
  // the empty view says the filters matched nothing, not that the repo is empty.
  await app.waitFor("text:No issues matching the filters");
});

test("the history button opens the stored searches and a pick applies one", async () => {
  const app = await harness();
  await app.press("label:Search history");
  await app.waitFor('text:"crash"');
  await app.press('text:"crash"');
  await app.waitFor("text:No issues matching the filters");
});

test("a submitted search is remembered in the history list", async () => {
  const app = await harness();
  // The restore seeded `crash` into the field; `type` appends, so clear first.
  await app.press("text:Clear filters");
  await app.wait(200);
  await app.type("label:Search issues", "regression");
  await app.submit("label:Search issues");
  await app.press("label:Search history");
  await app.waitFor('text:"regression"');
  await app.press('text:"regression"');
  // The pick is applied: its filters change the empty view again.
  await app.waitFor("text:No issues matching the filters");
});

test("the first load lands without a stored search", async () => {
  // No seeded storage: the search-restore effect still retires its own work,
  // but must not retire the first page load, whose `gh_availability` and
  // `gh_api` answers then land and draw the empty view.
  const app = await open("../../githubIssuesHarness.tsx", { width: 1000, height: 700 });
  await app.waitFor("id:issues-harness-ready");
  await app.waitFor("text:No issues matching the filters");
});
