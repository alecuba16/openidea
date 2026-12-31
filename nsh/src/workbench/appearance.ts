/**
 * The appearance flags of `View > Appearance`: Status Bar, Toolbar and Tool
 * Window Bars, each stored as a boolean leaf of the backend's
 * `AppearanceSettings` (`appearance.showStatusBar` and friends, default true)
 * and read into the workbench as signals so a toggle redraws it.
 *
 * The reference's runtime writes the same keys through `settingsSet` and reads
 * them from its project store (`appearanceRuntime.ts`); this shell has no
 * store, so the tree lands in signals here, refreshed on connect and on every
 * `settingsChanged`, as `mainToolbar.ts` keeps its own leaf.
 */
import { effect, signal } from "nsh";
import { call, invoke, onEvent, status } from "../platform/ipc";

export type AppearanceFlag = "showStatusBar" | "showMainToolbar" | "showToolWindowBars" | "widescreenToolWindows";

const tree = signal<Partial<Record<AppearanceFlag, boolean>>>({});

/** A missing key means the backend default: true, as the reference reads it. */
export function appearanceFlag(key: AppearanceFlag): boolean {
  return tree()[key] !== false;
}

/**
 * Wide-screen tool windows: the side docks take the full height and the bottom
 * dock fits between them, the reference's `styles.widescreen` grid area set
 * (`ToolWindows.module.css:63`). With it off, the default, the bottom dock's
 * area runs under both side docks. It is the one appearance leaf whose default
 * is off, so it cannot use `appearanceFlag`, whose default is on.
 */
export function widescreenToolWindows(): boolean {
  return tree().widescreenToolWindows === true;
}

/** Reads the leaves again, after a write or another window's change. */
export async function refreshAppearance(): Promise<void> {
  try {
    const settings = await call(
      invoke<{ appearance?: Partial<Record<AppearanceFlag, unknown>> }>("settings_get_global"),
    );
    const appearance = settings.appearance ?? {};
    tree.set({
      showStatusBar: appearance.showStatusBar !== false,
      showMainToolbar: appearance.showMainToolbar !== false,
      showToolWindowBars: appearance.showToolWindowBars !== false,
      // Off by default, unlike the three above: the reference's
      // `behaviorSchema.ts` `widescreenToolWindows: false`.
      widescreenToolWindows: appearance.widescreenToolWindows === true,
    });
  } catch {
    // No answer yet (no project, socket opening): the defaults stand.
  }
}

/**
 * Writes one flag through the settings write path, as the reference's
 * appearance toggles do; the signal moves first so the toggle answers at once,
 * and a refused write puts it back rather than showing a state the store lacks.
 */
export async function setAppearanceFlag(key: AppearanceFlag, value: boolean): Promise<boolean> {
  const previous = tree();
  tree.set({ ...previous, [key]: value });
  try {
    await call(invoke("settings_set", { scope: "global", key: `appearance.${key}`, value: JSON.stringify(value) }));
    await refreshAppearance();
    return true;
  } catch (e) {
    tree.set(previous);
    const { notify } = await import("../platform/notifications");
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
    return false;
  }
}

/** Keeps the flags on the settings tree, read on connect and on every change. */
export function installAppearanceSync(): void {
  effect(() => {
    if (status() !== "connected") return;
    void refreshAppearance();
  });
  effect(() => {
    onEvent("settingsChanged", () => void refreshAppearance());
  });
}
