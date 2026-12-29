/**
 * The Compare tool window's closable comparison tabs, the pure rules of the
 * reference's `compareTool.tsx`: the caption a comparison's tab is titled
 * with, and which tab stays active after a close.
 */

/** The caption of a worktree comparison, as the reference's `comparisonTitle` reads. */
export function comparisonTitle(label: string): string {
  return `Changes between ${label} and Local Working Tree`;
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
