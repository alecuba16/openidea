/**
 * The Pull Requests window's header tabs, the port of the reference's
 * `PullRequestsToolWindow.tsx` `PullRequestsTabs`: the repository's display
 * name, tooltip `owner/name`, not closable, and nothing while there is no
 * connection (`if (!connection) return null` there).
 *
 * The reference's closable `#N` tabs live here too, as its `useGhTabs` keeps
 * them: `openPullRequestTab` opens (or reuses) one, `selectPrTab` picks the
 * list or a `#N`, and `closePrTab` returns to the list, as its `closeTab`
 * picks the next tab. The reference's "New Pull Request at <repo>" create tab
 * is not ported: this wire has no `gh_pr_create` command and no create view.
 */
import { signal } from "nsh";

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

/** The open `#N` tabs, as the reference's `useGhTabs` keeps its PR tabs. */
const tabs = signal<number[]>([]);
/** The active tab: null for the list, the number for a `#N` tab. */
const active = signal<number | null>(null);

/** The open `#N` tabs, in open order. */
export function prTabs(): readonly number[] {
  return tabs();
}

/** The active tab: the list when null, a `#N` tab by its number. */
export function activePrTabId(): number | null {
  return active();
}

/** Opens the `#N` tab, reusing the open one, as the reference's `openPullRequestTab`. */
export function openPrTab(number: number) {
  if (!tabs().includes(number)) tabs.update((all) => [...all, number]);
  active.set(number);
}

/** Selects the list or a `#N` tab, as the reference's `selectTab`. */
export function selectPrTab(number: number | null) {
  if (number === null || tabs().includes(number)) active.set(number);
}

/** Closes a `#N` tab, as the reference's `closeTab` falls back to the list. */
export function closePrTab(number: number) {
  tabs.update((all) => all.filter((n) => n !== number));
  if (active() === number) active.set(null);
}
