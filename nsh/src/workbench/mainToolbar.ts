/**
 * Customize Main Toolbar: the title bar's widgets per side, from
 * `appearance.mainToolbar` (global settings); unset is the default layout.
 * Entries another shell wrote but this one does not draw are kept, never shown.
 */
import { effect, signal } from "nsh";
import { call, invoke, onEvent, status } from "../platform/ipc";
import { notify } from "../platform/notifications";

export const PROJECT_WIDGET = "project";
export const VCS_WIDGET = "vcs.branch";
export const BUILD_WIDGET = "build.project";
export const RUN_WIDGET = "run.widget";
export const NEW_TASK_WIDGET = "agents.newTask";
export const SEARCH_ENTRY = "action:navigate.searchEverywhere";

/** Titles the reference's customize list and dialog show, measured on its gear menu. */
const TITLES: Record<string, string> = {
  [PROJECT_WIDGET]: "Project Widget",
  [VCS_WIDGET]: "VCS Widget",
  [BUILD_WIDGET]: "Build Project",
  [RUN_WIDGET]: "Run Widget",
  [NEW_TASK_WIDGET]: "New Agent Task",
  [SEARCH_ENTRY]: "Search Everywhere",
};

export type ToolbarSide = "left" | "center" | "right";
export const TOOLBAR_SIDES: readonly ToolbarSide[] = ["left", "center", "right"];

export type ToolbarLayout = {
  left: string[];
  center: string[];
  right: string[];
  /** Widgets the user removed, as the reference tracks them. */
  hidden: string[];
};

export type ShownToolbar = Omit<ToolbarLayout, "hidden">;

export type CustomizeItem = { id: string; label: string; checked: boolean };

const SEPARATOR_PREFIX = "separator:";
const ACTION_PREFIX = "action:";

/** `separator:1`, `separator:2`…: a vertical rule between two entries. */
export const isSeparatorEntry = (id: string) => id.startsWith(SEPARATOR_PREFIX);

/** An action added to the bar: removing it drops it, rather than hiding a widget. */
export const isActionEntry = (id: string) => id.startsWith(ACTION_PREFIX);

/** Whether this shell draws the entry; ids other shells wrote stay in the layout, unshown. */
export const isDrawnEntry = (id: string) => isSeparatorEntry(id) || id in TITLES;

export function widgetTitle(id: string): string {
  if (isSeparatorEntry(id)) return "Separator";
  return TITLES[id] ?? id;
}

/** Where a hidden entry goes back when shown again: the side it belongs to. */
export function defaultSide(id: string): ToolbarSide {
  return id === PROJECT_WIDGET || id === VCS_WIDGET ? "left" : "right";
}

/** The reference's default toolbar: project and VCS left; build, run, New Task and Search right. */
export function defaultLayout(): ToolbarLayout {
  return {
    left: [PROJECT_WIDGET, VCS_WIDGET],
    center: [],
    right: [BUILD_WIDGET, RUN_WIDGET, NEW_TASK_WIDGET, SEARCH_ENTRY],
    hidden: [],
  };
}

/** Puts a new widget after its default predecessor on the side, else before its default successor, else at the end. */
function insertAtDefault(side: string[], id: string, defaults: readonly string[]) {
  const at = defaults.indexOf(id);
  const before = defaults
    .slice(0, at)
    .reverse()
    .find((entry) => side.includes(entry));
  if (before !== undefined) return side.splice(side.indexOf(before) + 1, 0, id);
  const after = defaults.slice(at + 1).find((entry) => side.includes(entry));
  if (after !== undefined) return side.splice(side.indexOf(after), 0, id);
  side.push(id);
}

/** The saved order, plus widgets that landed since next to their default neighbours. */
export function resolveToolbar(saved: ToolbarLayout | null | undefined): ShownToolbar {
  const defaults = defaultLayout();
  if (!saved) return { left: defaults.left, center: defaults.center, right: defaults.right };
  const left = [...saved.left];
  const center = [...saved.center];
  const right = [...saved.right];
  const known = new Set([...left, ...center, ...right, ...saved.hidden]);
  for (const id of defaults.left) if (!known.has(id)) insertAtDefault(left, id, defaults.left);
  for (const id of defaults.right) if (!known.has(id) && !isActionEntry(id)) insertAtDefault(right, id, defaults.right);
  return { left, center, right };
}

/** The full editable layout, hidden entries included, for the dialog and the toggles. */
export function editableLayout(saved: ToolbarLayout | null | undefined): ToolbarLayout {
  return { ...resolveToolbar(saved), hidden: saved ? [...saved.hidden] : [] };
}

/** Shows or removes an entry, keeping the rest of the layout. */
export function toggleWidget(layout: ToolbarLayout, id: string, side: ToolbarSide): ToolbarLayout {
  const without = (list: string[]) => list.filter((entry) => entry !== id);
  if (TOOLBAR_SIDES.some((s) => layout[s].includes(id))) {
    return {
      left: without(layout.left),
      center: without(layout.center),
      right: without(layout.right),
      // An action entry leaves the bar for good; only a widget is remembered as hidden.
      hidden: [...layout.hidden.filter((entry) => entry !== id), ...(isActionEntry(id) ? [] : [id])],
    };
  }
  return { ...layout, [side]: [...layout[side], id], hidden: layout.hidden.filter((entry) => entry !== id) };
}

/** The submenu's items: every drawn entry checkable, in the reference's order. */
export function customizeItems(shown: ShownToolbar, hidden: readonly string[]): CustomizeItem[] {
  const entries = [...shown.left, ...shown.center, ...shown.right, ...hidden.filter((id) => !isActionEntry(id))];
  return entries
    .filter((id) => isDrawnEntry(id) && !isSeparatorEntry(id))
    .map((id) => ({ id, label: widgetTitle(id), checked: !hidden.includes(id) }));
}

/** Moves entry `index` of `side` to the end of the group `to`. */
export function moveToGroup(layout: ToolbarLayout, side: ToolbarSide, index: number, to: ToolbarSide): ToolbarLayout {
  const id = layout[side][index];
  if (id === undefined || to === side) return layout;
  return { ...layout, [side]: layout[side].filter((_, i) => i !== index), [to]: [...layout[to], id] };
}

/** Swaps an entry with its neighbour `delta` places away. */
export function moveEntry(layout: ToolbarLayout, side: ToolbarSide, index: number, delta: -1 | 1): ToolbarLayout {
  const list = [...layout[side]];
  const at = index + delta;
  if (at < 0 || at >= list.length) return layout;
  [list[index], list[at]] = [list[at]!, list[index]!];
  return { ...layout, [side]: list };
}

/** Drops an entry from its side, remembering a widget as hidden. */
export function removeEntry(layout: ToolbarLayout, side: ToolbarSide, index: number): ToolbarLayout {
  const id = layout[side][index];
  if (id === undefined) return layout;
  const hidden =
    isActionEntry(id) || isSeparatorEntry(id) || layout.hidden.includes(id) ? layout.hidden : [...layout.hidden, id];
  return { ...layout, [side]: layout[side].filter((_, i) => i !== index), hidden };
}

/** Inserts an entry after `index` of `side`, dropping it from wherever it was. */
export function addEntry(layout: ToolbarLayout, side: ToolbarSide, index: number, id: string): ToolbarLayout {
  const at = index < 0 ? layout[side].length : index + 1;
  const list = [...layout[side].filter((entry) => entry !== id)];
  list.splice(Math.min(at, list.length), 0, id);
  return {
    left: side === "left" ? list : layout.left.filter((entry) => entry !== id),
    center: side === "center" ? list : layout.center.filter((entry) => entry !== id),
    right: side === "right" ? list : layout.right.filter((entry) => entry !== id),
    hidden: layout.hidden.filter((entry) => entry !== id),
  };
}

/** A separator entry the layout does not have yet. */
export function newSeparator(layout: ToolbarLayout): string {
  const used = new Set(TOOLBAR_SIDES.flatMap((side) => layout[side]));
  let n = 1;
  while (used.has(`${SEPARATOR_PREFIX}${n}`)) n++;
  return `${SEPARATOR_PREFIX}${n}`;
}

/** The widgets the user removed, which Add… offers back. */
export const hiddenEntries = (layout: ToolbarLayout): string[] =>
  layout.hidden.filter(
    (id) => id in TITLES && !layout.left.includes(id) && !layout.center.includes(id) && !layout.right.includes(id),
  );

/** `appearance.mainToolbar` as read, or null while unset: the default toolbar. */
export const toolbarLayout = signal<ToolbarLayout | null>(null);

/** The icons another shell saved per entry, kept as they are so a write does not drop them. */
let savedIcons: Record<string, string> = {};

const strings = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((entry): entry is string => typeof entry === "string") : [];

function asLayout(value: unknown): ToolbarLayout | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  savedIcons = raw.icons && typeof raw.icons === "object" ? { ...(raw.icons as Record<string, string>) } : {};
  return {
    left: strings(raw.left),
    center: strings(raw.center),
    right: strings(raw.right),
    hidden: strings(raw.hidden),
  };
}

function readTree(tree: { appearance?: { mainToolbar?: unknown } } | undefined): void {
  toolbarLayout.set(asLayout(tree?.appearance?.mainToolbar));
}

/** Reads the saved layout again, after a write or a settings change. */
export async function refreshToolbar(): Promise<void> {
  try {
    readTree(await call(invoke<{ appearance?: { mainToolbar?: unknown } }>("settings_get_global")));
  } catch {
    // No answer yet (no project, socket opening): the default toolbar stands.
  }
}

/**
 * Keeps the bar on `appearance.mainToolbar`, read on connect and on every
 * settings change so another window's write shows here too.
 */
export function installToolbarSync(): void {
  effect(() => {
    if (status() !== "connected") return;
    void refreshToolbar();
  });
  effect(() => {
    onEvent("settingsChanged", () => void refreshToolbar());
  });
}

/**
 * Saves `layout` (`null` restores the default: `settings_set` drops the key on
 * JSON null); a refused write puts the bar back.
 */
export async function saveToolbar(layout: ToolbarLayout | null): Promise<void> {
  const previous = toolbarLayout();
  toolbarLayout.set(layout);
  try {
    await call(
      invoke("settings_set", {
        scope: "global",
        key: "appearance.mainToolbar",
        value: JSON.stringify(layout ? { ...layout, icons: savedIcons } : null),
      }),
    );
    await refreshToolbar();
  } catch (e) {
    toolbarLayout.set(previous);
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
  }
}

/** Shows or hides one entry from the Customize Main Toolbar submenu. */
export async function toggleEntry(id: string): Promise<void> {
  const layout = editableLayout(toolbarLayout());
  await saveToolbar(toggleWidget(layout, id, defaultSide(id)));
}
