/**
 * The Commit tool window's content tabs, ported from the reference's
 * `gitTabs.ts`: the Commit tab itself lives in the panel, which appends these.
 * The combined "Stashes and Shelves" tab belongs to the "Combine stashes and
 * shelves" workflow setting, which this shell has no settings surface for, so
 * the panel always passes `combine: false` and Shelf and Stash stay separate.
 */
export type CommitTab = "changes" | "shelf" | "stashes";

export interface ContentTab {
  id: CommitTab;
  label: string;
  /** Count shown after the label (shelves / stashes). */
  count?: number;
}

export interface StashTabsInput {
  combine: boolean;
  shelfCount: number;
  stashCount: number;
  /** The selected tab: an empty Shelf tab stays while it is shown. */
  tab: CommitTab;
}

/** Shelf and Stash tabs (Shelf only when there are shelves), or the combined one. */
export function stashTabs({ combine, shelfCount, stashCount, tab }: StashTabsInput): ContentTab[] {
  if (combine)
    return [{ id: "stashes" as const, label: "Stashes and Shelves", count: stashCount + shelfCount || undefined }];
  return [
    ...(shelfCount || tab === "shelf"
      ? [{ id: "shelf" as const, label: "Shelf", count: shelfCount || undefined }]
      : []),
    { id: "stashes" as const, label: "Stash", count: stashCount || undefined },
  ];
}

/**
 * Splits a stash subject ("WIP on main: msg", "On main: msg") into the branch
 * and the user-facing text, as the reference's `stashLabel` shows them.
 */
export function stashLabel(message: string): { branch: string | null; text: string } {
  const m = /^(?:WIP on|On) ([^:]+): ?([\s\S]*)$/.exec(message);
  if (!m) return { branch: null, text: message };
  return { branch: m[1] ?? null, text: (m[2] ?? "").trim() || message };
}
