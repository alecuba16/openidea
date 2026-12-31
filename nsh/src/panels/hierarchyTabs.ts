/**
 * The Hierarchy window's content tabs: the port of the reference's
 * `HierarchyTab` slice (`hierarchy.ts`) and the labels its `HierarchyTabs`
 * draws (`hierarchyTitle`, `rootLabel` in `HierarchyView.tsx`). One tab per
 * hierarchy; a new hierarchy takes the selected tab's place unless it is
 * pinned, then opens beside it. Each tab saves its own tree when another is
 * selected, and the live signals (`mode`/`direction`/`tree`) are swapped by
 * the selection, so the panel body needs no per-tab wiring of its own.
 *
 * The tree, its children map and expanded ids are shared shapes with
 * `hierarchy.tsx`; only the saved copy belongs to this module.
 */
import { signal, computed } from "nsh";
import type { HierarchyDirection, HierarchyMode } from "./hierarchy";

/** The root a saved tree holds, as the reference's `HierarchyRoot`. */
export type HierarchyTabRoot = {
  name: string;
  /** The method a method hierarchy roots on, as its outline signature names it. */
  method: string | null;
  path: string;
  line: number;
  col: number;
};

/** The tree a tab owns while it is not selected: the reference's `SavedHierarchy`. Null root while its hierarchy was still loading when the selection left it. */
export type SavedHierarchy = {
  mode: HierarchyMode;
  direction: HierarchyDirection;
  root: HierarchyTabRoot | null;
  /** Parent id → its loaded level, `ROOT` for the one under the root. */
  children: ReadonlyMap<string, unknown>;
  /** Ids whose level failed, so they show no expand arrow rather than spinning. */
  failed: ReadonlySet<string>;
  loading: boolean;
  /** Ids of the expanded nodes, so a tab shown again keeps its tree open. */
  expanded: readonly string[];
};

/** A content tab: the selected one is live, the others hold a saved tree. */
export type HierarchyTab = {
  id: number;
  /** Pinned: a new hierarchy opens beside it instead of taking its place. */
  pinned: boolean;
  /** Null while the tab is the selected one. */
  saved: SavedHierarchy | null;
};

/** The name a tab shows: a method hierarchy's root is `Class.method`, as the reference's `rootLabel`. */
export function rootLabel(root: HierarchyTabRoot): string {
  return root.method ? `${root.name}.${root.method.replace(/\(.*$/, "")}` : root.name;
}

/** The tab title, the reference's `hierarchyTitle`: e.g. "Callers of main". */
export function hierarchyTitle(mode: HierarchyMode, direction: HierarchyDirection, name: string): string {
  if (mode === "call") return direction === "incoming" ? `Callers of ${name}` : `Callees of ${name}`;
  if (mode === "method") return `Method Hierarchy of ${name}`;
  return direction === "incoming" ? `Supertypes of ${name}` : `Subtypes of ${name}`;
}

/**
 * The tab state of one Hierarchy window. `openTab` is the reference's
 * `openTab`: with a selected unpinned tab it only bumps the generation (the
 * caller resets the live tree and reloads); with none it appends a tab and
 * selects it. `selectTab` swaps the saved tree in and the live tree out, as
 * the reference's `selectHierarchyTab` does, and `closeTab` its
 * `closeHierarchyTab`.
 */
export function createHierarchyTabs() {
  const tabs = signal<HierarchyTab[]>([]);
  const active = signal<number | null>(null);
  /** The live tree's saved shape, written by the panel as it loads. */
  const live = signal<SavedHierarchy | null>(null);
  /** Bumped per tab switch, so a swapped-out tree's late answers are dropped. */
  const generation = signal(0);

  const state = computed(() => ({ tabs: tabs(), active: active(), live: live(), generation: generation() }));

  return {
    state,
    /** Saves the live tree as it stands, for the next switch to snapshot into the tab left. */
    live: (s: SavedHierarchy) => live.set(s),
    openTab: () => {
      const current = tabs().find((t) => t.id === active());
      if (current && !current.pinned) {
        generation.update((g) => g + 1);
        return current.id;
      }
      const id = (tabs().at(-1)?.id ?? 0) + 1;
      const before = active();
      const list = [
        ...tabs().map((t) => (t.id === before ? { ...t, saved: live() } : t)),
        { id, pinned: false, saved: null },
      ];
      tabs.set(list);
      active.set(id);
      generation.update((g) => g + 1);
      live.set(null);
      return id;
    },
    selectTab: (id: number) => {
      if (id === active()) return;
      const target = tabs().find((t) => t.id === id);
      if (!target) return;
      const before = active();
      const next = target.saved;
      tabs.set(
        tabs().map((t) => (t.id === before ? { ...t, saved: live() } : t.id === id ? { ...t, saved: null } : t)),
      );
      active.set(id);
      live.set(next);
      generation.update((g) => g + 1);
    },
    pinTab: (id: number, pinned: boolean) => {
      tabs.set(tabs().map((t) => (t.id === id ? { ...t, pinned } : t)));
    },
    /** Closes `id`; the tab after it is selected, else the one before it. */
    closeTab: (id: number) => {
      const list = tabs();
      const at = list.findIndex((t) => t.id === id);
      if (at < 0) return;
      const rest = list.filter((t) => t.id !== id);
      tabs.set(rest);
      if (id !== active()) return;
      if (!rest.length) {
        active.set(null);
        live.set(null);
        generation.update((g) => g + 1);
        return;
      }
      // The reference routes through selectHierarchyTab, which swaps the trees.
      const target = rest[at] ?? rest[at - 1];
      tabs.set(rest.map((t) => (t.id === target.id ? { ...t, saved: null } : t)));
      live.set(target.saved);
      active.set(target.id);
      generation.update((g) => g + 1);
    },
  };
}
