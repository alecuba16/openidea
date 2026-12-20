/**
 * The Terminal panel's session list, as the reference's `store.ts` keeps its
 * tabs: the ordered sessions, the selected one, and the rules for adding,
 * selecting, closing and naming. The state is signals, the PTYs and the wire
 * stay in `terminal.tsx`; these pure list rules are tested without a backend.
 *
 * Refused window operations (no backend command or primitive backs them):
 * split right/down and find in terminal output. Split: the reference splits
 * its pane layout (`GroupLayout`); nsh's `Terminal` primitive draws one session
 * per instance and `nsh/base` has no pane-splitting primitive. Find: the
 * reference searches through xterm.js's `SearchAddon`; `nsh/base`'s
 * `TerminalRef` offers `write`, `reset`, `text`, `focus` and `clearInput`
 * only, nothing search-like.
 */
import { signal } from "nsh";

export type TerminalSession = {
  /** Stable across list changes, so a tab's emulator instance follows it. */
  key: number;
  /** The backend's PTY id, null while its spawn is in flight. */
  id: number | null;
  title: string;
  /** Where it spawned; the reference names an "Open in Terminal" tab after it. */
  cwd: string;
};

/** The panel's sessions, in strip order. */
export const sessions = signal<TerminalSession[]>([]);
/** The selected session's key, null when the strip is empty. */
export const selectedKey = signal<number | null>(null);

let nextKey = 1;

/** Clears both signals: the panel's panes are dropped separately, the sessions' PTYs stay for the remount. */
export function resetSessions() {
  sessions.set([]);
  selectedKey.set(null);
}

/**
 * Next free default name, as the reference's `nextTabName`: the base plain,
 * then "Local (2)", "Local (3)" ...
 */
export function nextSessionName(existing: readonly string[], base: string): string {
  if (!existing.includes(base)) return base;
  for (let i = 2; ; i++) {
    const name = `${base} (${i})`;
    if (!existing.includes(name)) return name;
  }
}

/**
 * Where selection goes after the session at `index` closes: the same place if
 * a later session takes it, else the one before, as the reference picks for
 * its tabs; null when that was the last session.
 */
export function selectionAfterClose(list: readonly TerminalSession[], index: number): TerminalSession | null {
  return list[index + 1] ?? list[index - 1] ?? null;
}

/** Adds `session`, numbered like the reference names a new tab, with a fresh key. */
export function addSession(list: readonly TerminalSession[], session: Omit<TerminalSession, "key">): TerminalSession {
  const title = nextSessionName(
    list.map((s) => s.title),
    session.title,
  );
  return { ...session, title, key: nextKey++ };
}

/**
 * Removes the session at `index` and moves the selection as
 * `selectionAfterClose` picks. Resolves with the removed session, or null
 * when no session sat at the index.
 */
export function removeSessionAt(
  list: readonly TerminalSession[],
  index: number,
): { list: TerminalSession[]; selected: TerminalSession | null; removed: TerminalSession | null } {
  const session = list[index];
  if (!session) return { list: [...list], selected: null, removed: null };
  const rest = list.filter((_, i) => i !== index);
  return { list: rest, selected: selectionAfterClose(list, index), removed: session };
}

/** What a remount must do with one session the backend lists: bind the pane of a tab that already exists, or attach a new one. */
export type ReconcileOp<T> = { kind: "bind"; session: TerminalSession & { id: number } } | { kind: "attach"; info: T };

/**
 * What a remount does with the wire's live sessions: one op per wire session, in
 * wire order, binding the ids the strip already lists (their panes went away
 * with the unmount, their tabs stay) and attaching the rest. Stale lists the
 * strip entries whose PTY the backend no longer has, so the tabs follow them;
 * a session whose spawn is still in flight (null id) stays untouched.
 */
export function reconcilePlan<T extends { id: number }>(
  list: readonly TerminalSession[],
  existing: readonly T[],
): { ops: ReconcileOp<T>[]; stale: TerminalSession[] } {
  const ops: ReconcileOp<T>[] = existing.map((info) => {
    const known = list.find((s): s is TerminalSession & { id: number } => s.id === info.id);
    return known ? { kind: "bind", session: known } : { kind: "attach", info };
  });
  const live = new Set(existing.map((info) => info.id));
  const stale = list.filter((s) => s.id !== null && !live.has(s.id));
  return { ops, stale };
}
