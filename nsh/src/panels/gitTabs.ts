/**
 * The Git window's content tabs, ported from the reference's `gitTabs.ts`:
 * Local Changes (this shell always shows the modal layout's changes), Log and
 * Worktrees, in IntelliJ's `ChangesViewContentManager` order. Not ported, with
 * the reasons: Console (no `vcs_console` or console-line command exists on this
 * wire), Incoming / `svnInfo` / Subversion Update Info tabs (this shell has no
 * Subversion), the stash tabs (the Commit window owns them, in `commitTabs.ts`)
 * and the extra per-target log tabs (no editor log tab store here; the Log tab
 * is the one log this port has).
 */

export type GitTab = "changes" | "log" | "worktrees";

export interface ContentTab {
  id: GitTab;
  label: string;
}

/** The tabs this port can draw, in the reference's order: Local Changes, Log, Worktrees. */
export function gitTabs(): ContentTab[] {
  return [
    { id: "changes", label: "Local Changes" },
    { id: "log", label: "Log" },
    { id: "worktrees", label: "Worktrees" },
  ];
}

/** The tab shown for `tab`: a tab no longer listed (the window's set changed) falls back to the Log. */
export function shownTab(tab: string, tabs: readonly ContentTab[]): string {
  return tabs.some((t) => t.id === tab) ? tab : "log";
}

/** The base name of a path, as the reference's `baseName` reads it for log tab titles. */
export function baseName(path: string): string {
  const p = path.replace(/[\\/]+$/, "");
  const i = p.lastIndexOf("/");
  return i < 0 ? p : p.slice(i + 1);
}

/** Title of a log tab of its own, as the reference names the kinds it opens. */
export function logTabLabel(kind: "log" | "history" | "update", target: string): string {
  if (kind === "update") return `Update Info: ${target}`;
  return kind === "history" ? `History: ${baseName(target)}` : `Log: ${target}`;
}

/** A worktree's label, as the reference's `worktreeName` reads it: the folder's base name. */
export function worktreeName(path: string): string {
  return baseName(path.replaceAll("\\", "/")) || path;
}
