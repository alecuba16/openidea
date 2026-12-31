/**
 * The rows the Recent Changes picker shows, as the desktop app's
 * `src/features/vcs/recentChanges.ts`: the project's latest Local History
 * events, newest first. Pure; the action in `actions/code.ts` does the ipc.
 */

/** The fields of the backend's `HistoryEntry` this list needs. */
export type RecentChange = {
  id: string;
  path: string;
  timestampMs: number | null;
  label: string;
  kind: string;
};

const MAX_ROWS = 40;

/**
 * Newest first; consecutive non-label revisions of one file with the same
 * label collapse into the newest (typing saves often).
 */
export function recentChanges(entries: readonly RecentChange[], limit = MAX_ROWS): RecentChange[] {
  const sorted = [...entries].sort((a, b) => (b.timestampMs ?? 0) - (a.timestampMs ?? 0));
  const out: RecentChange[] = [];
  for (const e of sorted) {
    const prev = out[out.length - 1];
    if (prev && prev.kind !== "label" && e.kind !== "label" && prev.path === e.path && prev.label === e.label) continue;
    out.push(e);
    if (out.length >= limit) break;
  }
  return out;
}

/** The row's text: a label entry names itself; a revision names its file, and its label when it has one. */
export function recentChangeLabel(e: RecentChange, root: string): string {
  if (e.kind === "label") return e.label;
  const rel = e.path.startsWith(`${root}/`) ? e.path.slice(root.length + 1) : e.path;
  return e.label ? `${rel} (${e.label})` : rel;
}
