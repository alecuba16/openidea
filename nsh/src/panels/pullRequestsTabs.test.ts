/**
 * The Pull Requests window's repository header tab (`pullRequestsTabs.ts`,
 * the reference's `PullRequestsTabs`): one non-closable tab with the
 * repository display name while `gh_availability` answers ready, nothing
 * while there is no connection. The reference's `#N` and create tabs are not
 * ported: they need a PR detail view and this wire has no `gh_pr_open`.
 */
import { expect, test } from "nsh/test";
import { repositoryTab, type GhAvailability } from "./pullRequestsTabs";

const ready = (owner = "me", name = "app"): GhAvailability => ({
  kind: "ready",
  repo: { owner, name },
  login: "me",
});

test("a ready availability answers the repository tab with the display name", () => {
  const tab = repositoryTab(ready());
  expect(tab?.id).toBe("repo");
  expect(tab?.label).toBe("app");
  expect(tab?.tooltip).toBe("me/app");
});

test("no tab while there is no connection", () => {
  expect(repositoryTab(null)).toBe(null);
  expect(repositoryTab({ kind: "notInstalled" })).toBe(null);
  expect(repositoryTab({ kind: "notLoggedIn", message: "run gh auth login" })).toBe(null);
  expect(repositoryTab({ kind: "notGitHub", message: "no github remote" })).toBe(null);
  expect(repositoryTab({ kind: "error", message: "gh failed" })).toBe(null);
});
