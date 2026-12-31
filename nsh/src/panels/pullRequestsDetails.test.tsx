/**
 * The Pull Requests `#N` detail tab driven through
 * `pullRequestsDetailsHarness.tsx`: a scripted backend over a fake WebSocket,
 * so the detail tab loads from the four REST `gh_api` answers the harness
 * scripts and the list from its `gh_pr_list` answer. The tests read the tab's
 * own view: its title, its timeline entries, its status section and the
 * Compare tab Show Diff opens. The pure wording rules are covered by
 * `pullRequestsDetails.test.ts`; this file covers the wiring.
 */
import { open, test } from "nsh/test";

async function harness() {
  const app = await open("../../pullRequestsDetailsHarness.tsx", { width: 1000, height: 700, platform: "macos" });
  await app.waitFor("id:pull-requests-harness-ready");
  return app;
}

/** Opens the #1 tab the way the shell can: the row's context menu, View Pull Request. */
async function openDetail(app: Awaited<ReturnType<typeof open>>) {
  await app.rightClick("text:Fix the widget");
  await app.press("text:View Pull Request");
  await app.waitFor("text:opened this pull request");
}

test("the list's row opens the #1 tab with its title and branch pair", async () => {
  const app = await harness();
  await openDetail(app);
  await app.waitFor("text:Fix the widget");
  await app.waitFor("text:fix-widget → main");
});

test("the timeline draws the open event, the comment, and the reviews with the reference's wording", async () => {
  const app = await harness();
  await openDetail(app);
  await app.waitFor("text:Please add a test");
  await app.waitFor("text:Second line");
  await app.waitFor("text:approved the changes");
  await app.waitFor("text:requested changes");
});

test("the status section draws the CI summary and the reviewer rows", async () => {
  const app = await harness();
  await openDetail(app);
  await app.waitFor("text:Checks in progress…");
  await app.waitFor("text:bob approved review");
  await app.waitFor("text:eve is waiting for updates");
});

test("Show Diff opens the Compare tab over the prepared revisions and their files", async () => {
  const app = await harness();
  await openDetail(app);
  await app.press("label:Show diff");
  await app.waitFor("text:Pull Request #1");
  await app.waitFor("text:lib.rs");
  await app.waitFor("text:added.rs");
});
