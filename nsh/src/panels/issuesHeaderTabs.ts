/**
 * The GitHub Issues window's header tab, the port of the reference's
 * `IssuesHeaderTabs`: one non-closable tab naming the connected repository,
 * drawn only while there is a connection. The label is the reference's
 * `repositoryDisplayName`, which keeps the bare name when one repo is in play
 * and qualifies with the owner when several remotes disagree on it.
 *
 * This port knows only the one repository `gh_availability` answers, so the
 * label is always the bare name and the tooltip carries the `owner/name`. Not
 * ported: `alwaysShowOwner` for the account badge's host list (no multi-account
 * list here), and every per-issue tab, because the window has no issue detail
 * view to open one into.
 */
import type { HeaderTab } from "./panelTabs";
import type { GhAvailability } from "./githubIssues";

/** The one header tab a ready availability answers, or none. */
export function issuesHeaderTabs(availability: GhAvailability | null): HeaderTab[] {
  if (availability?.kind !== "ready") return [];
  const { name } = splitNameWithOwner(availability.repo.nameWithOwner);
  return [{ id: "list", label: name, tooltip: availability.repo.nameWithOwner }];
}

/** `owner/name` into its parts; a value without the slash keeps its owner part empty. */
export function splitNameWithOwner(nameWithOwner: string): { owner: string; name: string } {
  const slash = nameWithOwner.indexOf("/");
  if (slash < 0) return { owner: "", name: nameWithOwner };
  return { owner: nameWithOwner.slice(0, slash), name: nameWithOwner.slice(slash + 1) };
}
