/**
 * The Debug window's per-session tabs: the port of the reference's
 * `sessionTabs.ts` derivation its `DebugTabs` header strip draws, the part a
 * wire-less test can drive. One tab per root session; a child (a server a
 * debuggee spawns, a worker of a child) shows under its root's tab. Closing a
 * tab ends the sessions of its group and forgets them, the reference's
 * `closeSessionTab`: the live ones are the caller's to stop (the model owns no
 * wire), and the tab to the left is selected, else the one to its right, as the
 * reference's `removeSession` picks the neighbour.
 */
import { signal, computed } from "nsh";

/** A debug session, as `debug_sessions` reports it and the panel patches it. */
export type DebugSession = {
  id: number;
  name: string;
  status: "starting" | "running" | "paused" | "stopping" | "terminated";
  parent: number | null;
  pinned?: boolean;
};

export type DebugTab = {
  /** The session whose tab this is: a root one, never a child. */
  session: DebugSession;
  /** The session the tab's close button ends: the tab's own session's id. */
  owner: number;
  /** The child sessions grouped under the tab, in tab order, descendants included. */
  children: readonly DebugSession[];
};

export type DebugTabGroup = DebugTab & {
  /** Whether a session belongs to this group: the tab's own, or a descendant of it. */
  owns: (id: number) => boolean;
};

/**
 * Sessions in the order their tabs read, the reference's `inTabOrder`: this
 * port has no `tabOrder` of its own, so the sessions keep the order they
 * arrived in, the order the reference assigns `tabOrder` in.
 */
export function inTabOrder(sessions: readonly DebugSession[]): readonly DebugSession[] {
  return sessions;
}

/** Root tabs with their child sessions grouped under them, the reference's `sessionTabGroups`. */
export function sessionTabGroups(sessions: readonly DebugSession[]): readonly DebugTabGroup[] {
  const byId = new Map(sessions.map((s) => [s.id, s]));
  const groups: DebugTabGroup[] = [];
  const byRoot = new Map<number, DebugTabGroup>();
  const groupOf = (s: DebugSession): DebugTabGroup => {
    let group = byRoot.get(s.id);
    if (group) return group;
    // An orphaned child still gets a row instead of disappearing from the tool window.
    group = { session: s, owner: s.id, children: [] as DebugSession[], owns: (id) => id === s.id };
    groups.push(group);
    byRoot.set(s.id, group);
    return group;
  };
  for (const s of sessions) {
    if (s.parent == null || !byId.has(s.parent)) {
      groupOf(s);
      continue;
    }
    // Walk to the root, guarding against a cycle the wire should never send.
    const seen = new Set<number>([s.id]);
    let root = s;
    for (let cur = s; cur.parent != null;) {
      const p = byId.get(cur.parent);
      if (!p || seen.has(p.id)) break;
      seen.add(p.id);
      root = p;
      cur = p;
    }
    if (root.parent != null) {
      // No root of this tree is in the list; the child stands for itself.
      groupOf(s);
      continue;
    }
    const group = groupOf(root);
    (group.children as DebugSession[]).push(s);
    const owns = group.owns;
    group.owns = (id) => owns(id) || id === s.id;
  }
  return groups;
}

/**
 * The tab state of one Debug window, derived from the sessions the panel
 * feeds it. The sessions arrive through `setSessions` each time the wire
 * answers or an event lands; `closingGroup` returns the sessions a tab's
 * close takes, and `neighbourAfterClose` computes the neighbour the
 * selection passes to, the reference's left-then-right rule.
 */
export function createDebugTabs() {
  const sessions = signal<readonly DebugSession[]>([]);
  const pins = signal<ReadonlyMap<number, boolean>>(new Map());

  const pinnedOf = (s: DebugSession) => pins().get(s.id) ?? !!s.pinned;

  const groups = computed(() =>
    sessionTabGroups(sessions()).map((g) => ({
      ...g,
      session: { ...g.session, pinned: pinnedOf(g.session) },
      pinned: pinnedOf(g.session),
    })),
  );

  return {
    /** The groups the header strip draws, in tab order. */
    state: (): readonly (DebugTabGroup & { pinned: boolean })[] => groups(),
    /** Feeds the panel's sessions, as `debug_sessions` and the debug events keep them current. */
    setSessions: (list: readonly DebugSession[]) => sessions.set(list),
    /** The group a session belongs to, as the reference's `sessionTabOwner`. */
    groupOf: (id: number): DebugTabGroup | null => groups().find((g) => g.owns(id)) ?? null,
    /** Pins or unpins a tab, as the reference's `pinSession` patches the session. */
    pinTab: (owner: number, pinned: boolean) => pins.update((all) => new Map(all).set(owner, pinned)),
    /** The tab an id stands for, as the strip's ownerOf. */
    ownerOf: (id: number): number | null => groups().find((g) => g.owns(id))?.owner ?? null,
    /**
     * The sessions a tab's close takes: the tab's own session and every
     * descendant of it, as the reference's `removeSession` collects them.
     */
    closingGroup: (owner: number): readonly DebugSession[] => {
      const group = groups().find((g) => g.owner === owner);
      if (!group) return [];
      return [group.session, ...group.children];
    },
    /**
     * The neighbour a close leaves selected: the remaining session on the
     * closed tab's left, else the first on its right, as the reference's
     * `removeSession` picks it from the tab order.
     */
    neighbourAfterClose: (owner: number, remaining: readonly DebugSession[]): number | null => {
      const order = inTabOrder(sessions()).map((s) => s.id);
      const at = order.indexOf(owner);
      if (at < 0) return null;
      const remainingIds = new Set(remaining.map((s) => s.id));
      const left = order
        .slice(0, at)
        .reverse()
        .find((id) => remainingIds.has(id));
      if (left != null) return left;
      return order.slice(at + 1).find((id) => remainingIds.has(id)) ?? null;
    },
  };
}
