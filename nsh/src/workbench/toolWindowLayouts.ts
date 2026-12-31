/**
 * Window > Tool Window Layouts, ported from the reference's
 * `src/workbench/toolwindows/layouts.ts`: named snapshots of the tool window
 * layout (the active window, whether each anchor shows and its size) shared by
 * every project, kept in nsh's `Storage` so a saved layout survives a restart.
 *
 * The signals the snapshots read and write are the Workbench's own exports,
 * the ones its default reset touches, so this store needs nothing else.
 */
import { signal } from "nsh";
import { Storage } from "nsh";
import type { Anchor } from "./toolWindows";
import {
  active,
  DEFAULT_ACTIVE,
  DEFAULT_SHOWN,
  DEFAULT_SIZES,
  DEFAULT_SPLIT_ACTIVE,
  DEFAULT_SPLIT_SHOWN,
  shown,
  sizes,
  splitActive,
  splitShown,
  type SideAnchor,
} from "./Workbench";

/** The reference's key shape, over this port's storage. */
export const LAYOUTS_STORAGE_KEY = "openidea.toolWindowLayouts.v1";

/** One named snapshot of the layout, as the reference's `ToolWindowLayoutSnapshot` is. */
export type LayoutSnapshot = {
  active: Readonly<Record<Anchor, string | null>>;
  shown: Readonly<Record<Anchor, boolean>>;
  sizes: Readonly<Record<Anchor, number>>;
  /** The side docks' split slots; absent in a layout the previous version saved. */
  splitActive?: Readonly<Record<SideAnchor, string | null>>;
  splitShown?: Readonly<Record<SideAnchor, boolean>>;
};

/** Saved layouts by name, in save order, and the name last saved or restored. */
export type LayoutsState = {
  layouts: ReadonlyArray<{ name: string; layout: LayoutSnapshot }>;
  active: string | null;
};

const ANCHORS: readonly Anchor[] = ["left", "right", "bottom"];
const SIDE_ANCHORS: readonly SideAnchor[] = ["left", "right"];

const isAnchorRecord = <T>(value: unknown, check: (v: unknown) => v is T): value is Record<Anchor, T> =>
  typeof value === "object" &&
  value !== null &&
  ANCHORS.every((a) => a in (value as Record<string, unknown>)) &&
  ANCHORS.every((a) => check((value as Record<string, unknown>)[a]));

const str = (v: unknown): v is string => typeof v === "string";

const isSideRecord = <T>(value: unknown, check: (v: unknown) => v is T): value is Record<SideAnchor, T> =>
  typeof value === "object" &&
  value !== null &&
  SIDE_ANCHORS.every((a) => a in (value as Record<string, unknown>)) &&
  SIDE_ANCHORS.every((a) => check((value as Record<string, unknown>)[a]));

/** A snapshot with anything malformed replaced by the default layout's values. */
function sanitizeSnapshot(value: unknown): LayoutSnapshot {
  const v = value as { splitActive?: unknown; splitShown?: unknown } | null;
  return {
    active: isAnchorRecord<string | null>(
      value && (value as { active: unknown }).active,
      (w): w is string | null => w === null || str(w),
    )
      ? (value as { active: Record<Anchor, string | null> }).active
      : { ...DEFAULT_ACTIVE },
    shown: isAnchorRecord<boolean>(
      value && (value as { shown: unknown }).shown,
      (w): w is boolean => typeof w === "boolean",
    )
      ? (value as { shown: Record<Anchor, boolean> }).shown
      : { ...DEFAULT_SHOWN },
    sizes: isAnchorRecord<number>(
      value && (value as { sizes: unknown }).sizes,
      (w): w is number => typeof w === "number",
    )
      ? (value as { sizes: Record<Anchor, number> }).sizes
      : { ...DEFAULT_SIZES },
    // A layout saved before the split slots existed has neither record, so it
    // keeps the default: no split window open.
    splitActive: isSideRecord<string | null>(v?.splitActive, (w): w is string | null => w === null || str(w))
      ? v!.splitActive
      : { ...DEFAULT_SPLIT_ACTIVE },
    splitShown: isSideRecord<boolean>(v?.splitShown, (w): w is boolean => typeof w === "boolean")
      ? v!.splitShown
      : { ...DEFAULT_SPLIT_SHOWN },
  };
}

/** The stored state in `raw`, with malformed entries dropped as the reference's `read` drops them. */
export function parseLayoutsState(raw: string | null): LayoutsState {
  let parsed: unknown;
  try {
    parsed = raw === null ? null : JSON.parse(raw);
  } catch {
    return { layouts: [], active: null };
  }
  if (!parsed || typeof parsed !== "object") return { layouts: [], active: null };
  const r = parsed as { layouts?: unknown; active?: unknown };
  const layouts = Array.isArray(r.layouts)
    ? r.layouts.filter(
        (l): l is { name: string; layout: unknown } =>
          !!l && typeof l === "object" && str((l as { name: unknown }).name) && !!(l as { name: string }).name.trim(),
      )
    : [];
  const named = layouts.map((l) => ({ name: l.name, layout: sanitizeSnapshot(l.layout) }));
  const activeName = typeof r.active === "string" && named.some((l) => l.name === r.active) ? r.active : null;
  return { layouts: named, active: activeName };
}

/** The workbench layout as it stands, the port's `toolWindowLayoutSnapshot`. */
export function currentSnapshot(): LayoutSnapshot {
  return {
    active: { ...active() },
    shown: { ...shown() },
    sizes: { ...sizes() },
    splitActive: { ...splitActive() },
    splitShown: { ...splitShown() },
  };
}

/** Writes `snapshot` back into the workbench's signals. */
function applySnapshot(snapshot: LayoutSnapshot) {
  active.set({ ...snapshot.active });
  shown.set({ ...snapshot.shown });
  sizes.set({ ...snapshot.sizes });
  splitActive.set({ ...(snapshot.splitActive ?? DEFAULT_SPLIT_ACTIVE) });
  splitShown.set({ ...(snapshot.splitShown ?? DEFAULT_SPLIT_SHOWN) });
}

export const toolWindowLayouts = signal<LayoutsState>({ layouts: [], active: null });

/** Whether `Storage` holds something newer than the state in memory. */
let stale = true;
let loadPromise: Promise<void> | null = null;

function requestLoad(): Promise<void> {
  if (!loadPromise)
    loadPromise = Storage.getItem(LAYOUTS_STORAGE_KEY).then(
      (raw) => {
        // Only the parse wins: a save that raced the load keeps its state.
        const next = parseLayoutsState(raw);
        const current = toolWindowLayouts();
        toolWindowLayouts.set(next.layouts === current.layouts && next.active === current.active ? current : next);
        stale = false;
      },
      () => {
        stale = false;
      },
    );
  return loadPromise;
}

function write(next: LayoutsState) {
  toolWindowLayouts.set(next);
  stale = true;
  loadPromise = null;
  void Storage.setItem(LAYOUTS_STORAGE_KEY, JSON.stringify(next)).catch(() => {
    /* a full or blocked storage keeps the state in memory */
  });
}

/** Reads the state, after the first load landed when one has not. */
async function loaded(): Promise<LayoutsState> {
  if (stale) await requestLoad();
  return toolWindowLayouts();
}

/** Test helper: re-reads storage into the state, as the reference's `_reloadLayouts` does. */
export async function reloadLayouts(): Promise<void> {
  stale = true;
  await requestLoad();
}

/** Saves `snapshot` under `name`: a layout of the same name is replaced, and the saved one becomes active. */
export function putLayout(state: LayoutsState, name: string, snapshot: LayoutSnapshot): LayoutsState {
  const n = name.trim();
  if (!n) return state;
  const entry = { name: n, layout: snapshot };
  const i = state.layouts.findIndex((l) => l.name === n);
  return {
    layouts: i >= 0 ? state.layouts.map((l, j) => (j === i ? entry : l)) : [...state.layouts, entry],
    active: n,
  };
}

/** The snapshot saved as `name` and the state with it active, or null when there is none. */
export function restoreFrom(
  state: LayoutsState,
  name: string,
): { snapshot: LayoutSnapshot; state: LayoutsState } | null {
  const found = state.layouts.find((l) => l.name === name);
  if (!found) return null;
  return { snapshot: found.layout, state: { ...state, active: name } };
}

/** The reference's two rejections: an empty name, and one another layout already has. */
export function layoutNameIssue(names: readonly string[], value: string, current?: string): string | null {
  const n = value.trim();
  if (!n) return "Enter a layout name";
  if (n !== current && names.includes(n)) return "A layout with this name exists";
  return null;
}

/** Save Current Layout as...: the same name replaces, and the new one is active. */
export async function saveLayout(name: string): Promise<boolean> {
  const state = await loaded();
  if (!name.trim()) return false;
  write(putLayout(state, name, currentSnapshot()));
  return true;
}

/** The saved names, in save order, for the menu and the name checks. */
export function layoutNames(): string[] {
  return toolWindowLayouts().layouts.map((l) => l.name);
}

/** Restores the layout saved as `name`; false when there is none. */
export async function restoreLayout(name: string): Promise<boolean> {
  const state = await loaded();
  const found = restoreFrom(state, name);
  if (!found) return false;
  applySnapshot(found.snapshot);
  write(found.state);
  return true;
}

/** Restore Current Layout: the active saved layout again, or the default one when none is active. */
export async function restoreCurrentLayout(): Promise<void> {
  const { active: name } = await loaded();
  if (!name || !(await restoreLayout(name))) await restoreDefaultLayout();
}

/** Save Changes in Current Layout: the active saved layout takes the windows as they are now. */
export async function saveCurrentLayout(): Promise<boolean> {
  const state = await loaded();
  const done = saveIntoActive(state, currentSnapshot());
  if (done.saved) write(done.state);
  return done.saved;
}

/** The pure half of `saveCurrentLayout`: overwriting the active layout, refusing without one. */
export function saveIntoActive(state: LayoutsState, snapshot: LayoutSnapshot): { saved: boolean; state: LayoutsState } {
  if (!state.active) return { saved: false, state };
  return { saved: true, state: putLayout(state, state.active, snapshot) };
}

/** Restore Default Layout: the workbench's own reset, and no layout active. */
export async function restoreDefaultLayout(): Promise<void> {
  await loaded();
  applySnapshot({
    active: { ...DEFAULT_ACTIVE },
    shown: { ...DEFAULT_SHOWN },
    sizes: { ...DEFAULT_SIZES },
    splitActive: { ...DEFAULT_SPLIT_ACTIVE },
    splitShown: { ...DEFAULT_SPLIT_SHOWN },
  });
  write({ ...toolWindowLayouts(), active: null });
}
