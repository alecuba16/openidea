/**
 * The Find Usages window's per-search tabs: the port of the reference's
 * `UsagesState` slice (`usages.ts`), the part `UsagesTabs` draws. One tab per
 * search, and the results, options and status that search owns; a new search
 * replaces the selected tab unless it is pinned, as in IDEA. Created per
 * panel instance, so the test drives it with no backend.
 */
import { signal, computed } from "nsh";
import type { Location, SearchOptions } from "./usagesView";

/** One search: the results and status its tab owns. The reference's `UsageSearch`, minus the symbol name no `lsp_references` answer ever carries here. */
export type UsagesTabSearch = {
  locations: readonly Location[];
  incomplete: string | null;
  loading: boolean;
  failure: string;
  options: SearchOptions;
  /** Kept when a new search runs (Pin Tab). */
  pinned?: boolean;
};

/** A search plus the id its tab is known by, as the reference's `UsageSearch.id`. */
export type UsagesTab = UsagesTabSearch & { id: number };

const MAX_TABS = 8;

/** The tab's label: the reference's `usageTabLabel`, scope-only because no command answers the searched symbol's name. */
export function usageTabLabel(search: UsagesTabSearch): string {
  if (search.options.libraries) return "Usages in Project and Libraries";
  if (search.options.projectWide) return "Usages in Project Files";
  return "Usages";
}

/**
 * The tab state of one Find Usages window. `openTab` is the reference's
 * `openUsageTab`: a new search replaces the selected unpinned tab and becomes
 * it. `closeTab` is its `closeUsageTab`: the tab after the closed one is
 * selected, else the one before it. `pinTab` is its `pinUsageTab`.
 */
export function createUsagesTabs() {
  const tabs = signal<UsagesTab[]>([]);
  const active = signal<number | null>(null);

  /** The selected tab's search, falling back to the last one as the reference's `activeUsageSearch` does. */
  const activeSearch = computed<UsagesTab | null>(() => {
    const list = tabs();
    return list.find((t) => t.id === active()) ?? list.at(-1) ?? null;
  });

  return {
    state: (): { tabs: UsagesTab[]; active: number | null; activeSearch: UsagesTab | null } => ({
      tabs: tabs(),
      active: active(),
      activeSearch: activeSearch(),
    }),
    /** The live search the panel's body shows; `null` while no tab is open. */
    active: activeSearch,
    /** Shows `search` as tab `id`, replacing the selected unpinned tab, and answers the id now shown. */
    openTab: (id: number, search: UsagesTabSearch) => {
      const list = tabs();
      const reused = list.find((t) => t.id === active() && !t.pinned);
      const next = reused ? list.map((t) => (t === reused ? { ...search, id } : t)) : [...list, { ...search, id }];
      tabs.set(next.slice(-MAX_TABS));
      active.set(id);
      return id;
    },
    selectTab: (id: number) => {
      if (!tabs().some((t) => t.id === id)) return;
      active.set(id);
    },
    /** Replaces tab `id`'s contents (a finished search), keeping its pin and selection, as the reference's `replaceUsageTab` does. */
    replaceTab: (id: number, search: UsagesTabSearch) => {
      const list = tabs();
      const old = list.find((t) => t.id === id);
      if (!old) return false;
      tabs.set(list.map((t) => (t === old ? { ...search, id, pinned: old.pinned } : t)));
      return true;
    },
    pinTab: (id: number, pinned: boolean) => {
      tabs.set(tabs().map((t) => (t.id === id ? { ...t, pinned } : t)));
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
    closeAll: () => {
      tabs.set([]);
      active.set(null);
    },
  };
}
