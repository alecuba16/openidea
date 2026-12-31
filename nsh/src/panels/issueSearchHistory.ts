/**
 * Per-project search history for the GitHub Issues panel, ported from the
 * reference's `src/features/github/issues/searchHistory.ts`. The keys are the
 * reference's own localStorage strings, so a desktop install's saved data
 * reads here too; nsh's `Storage` is async where localStorage is sync, so the
 * loads are awaited and the panel seeds its state from them.
 */
import { Storage } from "nsh";
import type { IssueSearchSort, IssueSearchValue } from "./githubIssues";

const MAX_HISTORY = 10;

export const issueSearchHistoryKey = (root: string) => `openidea.github.issueSearchHistory.v1:${root}`;
export const issueLastSearchKey = (root: string) => `openidea.github.issueLastSearch.v1:${root}`;

/** How many filters are set, the text counting as one, as the reference's `issueFilterCount`. */
export function issueFilterCount(v: IssueSearchValue): number {
  return ISSUE_SEARCH_KEYS.filter((k) => v[k] !== undefined).length;
}

/** Whether two searches agree on every field, as the reference's `sameIssueSearch`. */
export function sameIssueSearch(a: IssueSearchValue, b: IssueSearchValue): boolean {
  return ISSUE_SEARCH_KEYS.every((k) => a[k] === b[k]);
}

const ISSUE_SEARCH_KEYS = ["searchQuery", "state", "author", "label", "assignee", "sort"] as const;

const SORT_TEXT: Record<string, string> = {
  NEWEST: "Newest",
  OLDEST: "Oldest",
  MOST_COMMENTED: "Most commented",
  LEAST_COMMENTED: "Least commented",
  RECENTLY_UPDATED: "Recently updated",
  LEAST_RECENTLY_UPDATED: "Least recently updated",
};

/**
 * A search with only known, non-empty fields, or null: what the two stored
 * keys accept, as the reference's `normalizeIssueSearch`.
 */
export function normalizeIssueSearch(v: unknown): IssueSearchValue | null {
  if (!v || typeof v !== "object") return null;
  const r = v as Record<string, unknown>;
  const str = (x: unknown) => (typeof x === "string" && x !== "" ? x : undefined);
  const oneOf = <T extends string>(x: unknown, all: Record<T, unknown>): T | undefined =>
    typeof x === "string" && x in all ? (x as T) : undefined;
  const out: IssueSearchValue = {
    searchQuery: str(r.searchQuery),
    state: oneOf(r.state, { OPEN: 1, CLOSED: 1 }),
    author: str(r.author),
    label: str(r.label),
    assignee: str(r.assignee),
    sort: oneOf<IssueSearchSort>(r.sort, SORT_TEXT as Record<IssueSearchSort, string>),
  };
  for (const k of ISSUE_SEARCH_KEYS) if (out[k] === undefined) delete out[k];
  return out;
}

/**
 * The rule of the two lists: the history unchanged for a search with no filter
 * set or equal to the default, else the search first, its earlier copy dropped,
 * capped at 10, newest first.
 */
export function withIssueSearch(
  history: readonly IssueSearchValue[],
  v: IssueSearchValue,
  defaultSearch: IssueSearchValue = { state: "OPEN" },
): IssueSearchValue[] {
  // The recorder never commits an empty query, and a stored one is normalized
  // on load; normalizing here makes the rule refuse it too.
  const w = normalizeIssueSearch(v) ?? v;
  if (issueFilterCount(w) === 0 || sameIssueSearch(w, defaultSearch)) return [...history];
  return [w, ...history.filter((h) => !sameIssueSearch(h, w))].slice(0, MAX_HISTORY);
}

async function read(key: string): Promise<unknown> {
  try {
    const raw = await Storage.getItem(key);
    return raw ? JSON.parse(raw) : null;
  } catch {
    return null;
  }
}

export async function loadIssueSearchHistory(root: string): Promise<IssueSearchValue[]> {
  const v = await read(issueSearchHistoryKey(root));
  return Array.isArray(v) ? v.flatMap((x) => normalizeIssueSearch(x) ?? []) : [];
}

export async function rememberIssueSearch(
  root: string,
  v: IssueSearchValue,
  defaultSearch: IssueSearchValue = { state: "OPEN" },
): Promise<void> {
  await write(issueSearchHistoryKey(root), withIssueSearch(await loadIssueSearchHistory(root), v, defaultSearch));
}

export async function loadLastIssueSearch(root: string): Promise<IssueSearchValue | null> {
  return normalizeIssueSearch(await read(issueLastSearchKey(root)));
}

export async function saveLastIssueSearch(root: string, v: IssueSearchValue): Promise<void> {
  await write(issueLastSearchKey(root), v);
}

async function write(key: string, value: unknown): Promise<void> {
  try {
    await Storage.setItem(key, JSON.stringify(value));
  } catch {
    /* storage unavailable */
  }
}

/**
 * The text the history rows show, the reference's `issueSearchHistoryText`:
 * the query in quotes, then the chips as `key:"value"` pairs.
 */
export function issueSearchHistoryText(v: IssueSearchValue): string {
  const parts: string[] = [];
  if (v.searchQuery !== undefined) parts.push(`"${v.searchQuery}"`);
  if (v.state) parts.push(`state:"${v.state === "OPEN" ? "Open" : "Closed"}"`);
  if (v.label !== undefined) parts.push(`label:${v.label}`);
  if (v.assignee !== undefined) parts.push(`assignee:${v.assignee}`);
  if (v.author !== undefined) parts.push(`author:${v.author}`);
  if (v.sort) parts.push(`sort:"${SORT_TEXT[v.sort] ?? v.sort}"`);
  return parts.join(" ");
}
