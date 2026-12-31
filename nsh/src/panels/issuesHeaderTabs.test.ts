/**
 * The GitHub Issues header tab (`issuesHeaderTabs`, the port of the
 * reference's `IssuesHeaderTabs`): no tab until `gh_availability` answers
 * `ready`, then one non-closable tab whose label is the repository display
 * name (bare here, one repo only) and tooltip the `owner/name`. Pure, so the
 * test drives it with no backend.
 */
import { expect, test } from "nsh/test";
import { issuesHeaderTabs } from "./issuesHeaderTabs";

const ready = (nameWithOwner: string) => ({
  kind: "ready" as const,
  repo: { nameWithOwner, url: "https://github.com/" + nameWithOwner },
  login: "me",
});

test("no tab until availability is ready: null and every not-available kind answer none", () => {
  expect(issuesHeaderTabs(null)).toEqual([]);
  expect(issuesHeaderTabs({ kind: "notInstalled" })).toEqual([]);
  expect(issuesHeaderTabs({ kind: "notLoggedIn", message: "run `gh auth login`" })).toEqual([]);
  expect(issuesHeaderTabs({ kind: "notGitHub", message: "no GitHub remote" })).toEqual([]);
  expect(issuesHeaderTabs({ kind: "error", message: "boom" })).toEqual([]);
});

test("a ready availability answers one tab: the display name as label, owner/name as tooltip", () => {
  // The reference's `repositoryDisplayName`: the bare name while one repo is in
  // play, which is all `gh_availability` answers here.
  expect(issuesHeaderTabs(ready("me/app"))).toEqual([{ id: "list", label: "app", tooltip: "me/app" }]);
});
