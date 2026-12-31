/**
 * The Compare tool window's closable comparison tabs, the pure rules of the
 * reference's `compareTool.tsx`: the caption a comparison's tab is titled
 * with, and which tab stays active after a close.
 */

/** The caption of a worktree comparison, as the reference's `comparisonTitle` reads. */
export function comparisonTitle(label: string): string {
  return `Changes between ${label} and Local Working Tree`;
}

/** The caption of a two-revision comparison, the reference's same `comparisonTitle`. */
export function revisionsTitle(fromLabel: string, toLabel: string): string {
  return `Changes between ${fromLabel} and ${toLabel}`;
}

/** A commit whose first parent the two-revision prefill reads. */
export type PrefillCommit = {
  id: string;
  parents?: readonly string[];
};

/** The short label a revision's tab title carries, as the reference's `short` cuts it. */
export function revisionLabel(rev: string): string {
  return rev.slice(0, 8);
}

/**
 * The two revisions a two-revision comparison opens with: the commit's first
 * parent and the commit itself, as the reference's `commitFileDiffData` stands
 * the parent beside the commit. A parentless commit keeps the To field alone.
 */
export function prefillRevisions(commit: PrefillCommit): { from: string; to: string } {
  return { from: commit.parents?.[0] ?? "", to: commit.id };
}

/**
 * The tab active after closing `closedId`, as the reference's `closeTab`
 * picks: the last remaining one when the active tab closed, the active one
 * kept when another did, none when the last tab closed.
 */
export function nextActiveAfterClose(ids: readonly number[], activeId: number | null, closedId: number): number | null {
  const next = ids.filter((id) => id !== closedId);
  if (!next.length) return null;
  return closedId === activeId ? (next[next.length - 1] ?? null) : activeId;
}
