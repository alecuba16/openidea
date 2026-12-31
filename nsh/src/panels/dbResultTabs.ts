/**
 * The Database Output window's result tabs: the pure rules of the reference's
 * result store (`src/features/database/store.ts`), separate so the pinning
 * and replacement behaviour is testable without a backend. IDEA reuses result
 * tabs: a console's new result sets take the place of its unpinned ones
 * (where the first of them was), others stay; nothing is replaced when the
 * run returned no result set (an UPDATE keeps the SELECT); older tabs beyond
 * `MAX_TABS` drop off, pinned and newly arrived grids kept.
 */
export interface StatementOutcome {
  statement: { from: number; to: number; text: string };
  result: {
    statement: string;
    columns: { name: string; typeName: string }[];
    rows: (string | null)[][];
    affected: number | null;
    hasMore: boolean;
    elapsedMs: number | null;
    executionMs: number | null;
  } | null;
  error: string | null;
}

export const OUTPUT_TAB = 0;

/** The reference's `MAX_TABS`. */
export const MAX_TABS = 12;

export interface ResultTab {
  id: number;
  /** `Result N`, `Result N-2`… (N numbers a console execution, like IDEA). */
  title: string;
  /** Console file the statement came from. */
  path: string;
  sourceId: string;
  outcome: StatementOutcome;
  /** Kept when the console runs again (Pin Tab); results otherwise replace the console's last ones. */
  pinned?: boolean;
}

/**
 * A run's new tabs placed into the list, as the reference's `replaceResults`:
 * where the console's first unpinned tab was, others kept; nothing replaced
 * when the run returned no result set; the list capped to `MAX_TABS`.
 */
export function replaceResults(
  results: readonly ResultTab[],
  path: string,
  tabs: readonly ResultTab[],
  fresh: ReadonlySet<number>,
): ResultTab[] {
  if (!tabs.length) return capResults(results, fresh);
  const replaced = (r: ResultTab) => r.path === path && !r.pinned;
  const at = results.findIndex(replaced);
  const kept = results.filter((r) => !replaced(r));
  const index = at < 0 ? kept.length : at;
  return capResults([...kept.slice(0, index), ...tabs, ...kept.slice(index)], fresh);
}

/** Drops older tabs beyond `MAX_TABS`, keeping pinned and newly arrived grids. */
export function capResults(results: readonly ResultTab[], fresh: ReadonlySet<number>): ResultTab[] {
  let extra = results.length - MAX_TABS;
  if (extra <= 0) return [...results];
  return results.filter((r) => r.pinned || fresh.has(r.id) || extra-- <= 0);
}

/** The tabs of one console, oldest first, as the reference's `resultsFor`. */
export function resultsFor(results: readonly ResultTab[], path: string): ResultTab[] {
  return results.filter((r) => r.path === path);
}

/** Sets a tab's pin, as the reference's `pinResult`. */
export function pinResult(results: readonly ResultTab[], id: number, pinned: boolean): ResultTab[] {
  return results.map((r) => (r.id === id ? { ...r, pinned } : r));
}

/** Drops a tab, as the reference's `closeResult`; the caller picks the next active one. */
export function closeResult(results: readonly ResultTab[], id: number): ResultTab[] {
  return results.filter((r) => r.id !== id);
}

/** The next tab to show after `id` closes: the one before it in the list, else the first other, as the reference's `selectResult` caller does. */
export function nextAfterClose(results: readonly ResultTab[], closing: number, active: number): number {
  const kept = results.filter((r) => r.id !== closing);
  if (!kept.length) return OUTPUT_TAB;
  if (active !== closing) return active;
  const at = results.findIndex((r) => r.id === closing);
  const before = at > 0 ? results[at - 1] : undefined;
  const after = results[at + 1];
  return (before ?? after)!.id;
}

/** The titles a run's tabs take, as the reference numbers them: `Result N`, then `Result N-2` and on. */
export function resultTitles(runNumber: number, count: number): string[] {
  return Array.from({ length: count }, (_, i) => (i === 0 ? `Result ${runNumber}` : `Result ${runNumber}-${i + 1}`));
}
