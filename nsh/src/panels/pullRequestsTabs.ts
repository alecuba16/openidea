/**
 * The Pull Requests window's header tabs, the port of the reference's
 * `PullRequestsToolWindow.tsx` `PullRequestsTabs`: the repository's display
 * name, tooltip `owner/name`, not closable, and nothing while there is no
 * connection (`if (!connection) return null` there).
 *
 * Not ported: the reference's closable `#<number>` per-PR tabs and the
 * `New Pull Request at <repo>` create tab. This wire has no `gh_pr_open` and
 * no PR detail or create view to fill them, so only the repository tab
 * remains.
 */

/** The wire's `gh_availability` answer, as `pullRequests.tsx` reads it. */
export type GhAvailability =
  | { kind: "ready"; repo: { owner: string; name: string }; login: string | null }
  | { kind: "notInstalled" }
  | { kind: "notLoggedIn"; message: string }
  | { kind: "notGitHub"; message: string }
  | { kind: "error"; message: string };

/** The reference's `repositoryDisplayName` with one known remote: the name alone. */
function repositoryDisplayName(repo: { owner: string; name: string }): string {
  return repo.name;
}

/**
 * The strip's tab while connected, or null. `gh_availability` answers one
 * repository, so the display name is the bare name and `owner/name` carries
 * the owner in the tooltip, as the reference's tooltip
 * (`nameWithOwner(connection.coordinates)`) does.
 */
export function repositoryTab(availability: GhAvailability | null): {
  id: string;
  label: string;
  tooltip: string;
} | null {
  if (!availability || availability.kind !== "ready") return null;
  const { owner, name } = availability.repo;
  return { id: "repo", label: repositoryDisplayName(availability.repo), tooltip: `${owner}/${name}` };
}
