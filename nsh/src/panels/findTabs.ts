/**
 * The Find window's per-search tabs: the port of the reference's
 * `windowStore.ts` (`openInFindWindow` / `closeFindTab` / `pinFindTab`), the
 * part its header strip draws. One tab per search, the results and status the
 * search owns; a new search replaces the selected tab unless it is pinned, at
 * most `MAX_TABS` with the earliest unpinned one going, exactly the
 * reference's rule. Created per panel instance, as `usagesTabs` is.
 */
import { signal, computed } from "nsh";
import type { FileMatches } from "./findTree";

/** The wire's search summary, as `search_start`'s `done` event answers it. */
export type SearchSummary = {
  files: number;
  matches: number;
  limitHit: boolean;
  cancelled: boolean;
  elapsedMs: number;
};

/** The search the wire runs, as the panel builds it. */
export type FindQuery = {
  pattern: string;
  isRegex: boolean;
  caseSensitive: boolean;
  wholeWord: boolean;
  /** The backend scope; this port's searches are project-wide. */
  scope: { kind: "project" };
  /** The masks the query carries (`include`), for the title's parenthetical. */
  include?: readonly string[];
  /** The search context, for the title's trailing note; absent = anywhere. */
  context?: string;
};

/** One search's state, as the reference's `FindTab.state` slice holds it, with the results' view state per tab. */
export type FindTabSearch = {
  files: readonly FileMatches[];
  summary: SearchSummary | null;
  running: boolean;
  failure: string;
  /** The file roots the user collapsed in this tab's results. */
  collapsed: ReadonlySet<string>;
  /** The result tree's selected row, as the keyboard moved it in this tab. */
  selected: string | null;
  /** Kept when a new search runs (Pin Tab), as the reference's `pinned`. */
  pinned?: boolean;
};

/** A search plus the id and title its tab is known by, as the reference's `FindTab`. */
export type FindTab = FindTabSearch & { id: number; title: string; query: FindQuery };

const MAX_TABS = 8;

/**
 * The tab's title, the reference's `describeQuery` (`store.ts:285`): the
 * pattern, "Project" for the where, the include masks in a parenthetical and
 * a non-any context in a trailing note, both only when the query carries them.
 */
export function findTabTitle(query: FindQuery): string {
  const masks = (query.include ?? []).join(", ");
  const parenthetical = masks ? ` (${masks})` : "";
  const context = query.context && query.context !== "any" ? `, ${query.context}` : "";
  return `'${query.pattern}' in Project${parenthetical}${context}`;
}

/**
 * The tab state of one Find window. `openTab` is the reference's
 * `openInFindWindow`: a new search replaces the selected unpinned tab, else it
 * opens beside it, and the earliest unpinned one goes past `MAX_TABS`, the
 * selected one only as the last resort, as the reference's `while` does.
 * `closeTab` is its `closeFindTab`: the neighbour after the closed one is
 * selected, else the one before it.
 */
export function createFindTabs() {
  const tabs = signal<readonly FindTab[]>([]);
  const active = signal<number | null>(null);

  const activeTab = computed<FindTab | null>(() => {
    const list = tabs();
    return list.find((t) => t.id === active()) ?? list.at(-1) ?? null;
  });

  return {
    state: (): { tabs: readonly FindTab[]; active: number | null } => ({ tabs: tabs(), active: active() }),
    /** The tab the results read; the last one while none is selected, as the reference's fallback. */
    activeTab,
    /** Shows `search` as a tab titled `title`, and answers the id it took. */
    openTab: (id: number, search: FindTabSearch, query: FindQuery): number => {
      const list = tabs();
      const reused = list.find((t) => t.id === active() && !t.pinned);
      const tab: FindTab = { ...search, id, title: findTabTitle(query), query };
      let next = reused ? list.map((t) => (t === reused ? tab : t)) : [...list, tab];
      while (next.length > MAX_TABS) {
        // A pinned first tab stays while an unpinned one can go: the earliest
        // search (ids grow; a reused tab keeps its place), the selected one
        // only when it is the last unpinned, as the reference's own rule.
        const earliest = (tabs: readonly FindTab[]) =>
          tabs.reduce<FindTab | undefined>((a, t) => (a && a.id < t.id ? a : t), undefined);
        const unpinned = next[0]!.pinned ? next.filter((t) => !t.pinned && t.id !== id) : [];
        const spare = earliest(unpinned.filter((t) => t.id !== active())) ?? earliest(unpinned) ?? next[0]!;
        next = next.filter((t) => t !== spare);
      }
      tabs.set(next);
      active.set(id);
      return id;
    },
    patchTab: (id: number, patch: Partial<FindTabSearch>) => {
      tabs.update((all) => all.map((t) => (t.id === id ? { ...t, ...patch } : t)));
    },
    selectTab: (id: number) => {
      if (tabs().some((t) => t.id === id)) active.set(id);
    },
    pinTab: (id: number, pinned: boolean) => {
      tabs.update((all) => all.map((t) => (t.id === id ? { ...t, pinned } : t)));
    },
    /** Closes tab `id`; the tab after it is selected, else the one before it. */
    closeTab: (id: number) => {
      const list = tabs();
      const i = list.findIndex((t) => t.id === id);
      if (i < 0) return;
      const next = list.filter((t) => t.id !== id);
      tabs.set(next);
      if (active() === id) active.set(next[Math.min(i, next.length - 1)]?.id ?? null);
    },
  };
}
