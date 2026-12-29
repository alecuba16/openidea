/**
 * Where View > Appearance > Navigation Bar puts the file path chain, ported
 * from the reference's `appearanceRuntime.ts`: the backend's
 * `appearance.navigationBar` leaf, a three-way radio ("top", "statusBar" or
 * "hidden", default "statusBar") the reference reads through its project
 * store. This shell has no store, so the leaf lands in a signal here,
 * refreshed on connect and on every `settingsChanged`, as `appearance.ts`
 * keeps its own flags.
 */
import { effect, signal } from "nsh";
import { call, invoke, onEvent, status } from "../platform/ipc";

export type NavigationBarPosition = "top" | "statusBar" | "hidden";

const position = signal<NavigationBarPosition>("statusBar");

/** Whether a wire value is one of the three the backend's enum serializes to. */
function valid(value: unknown): value is NavigationBarPosition {
  return value === "top" || value === "statusBar" || value === "hidden";
}

/** The position the chain is drawn at; a malformed leaf reads as the backend default. */
export function navigationBarPosition(): NavigationBarPosition {
  return position();
}

/** Reads the leaf again, after a write or another window's change. */
export async function refreshNavigationBar(): Promise<void> {
  try {
    const settings = await call(invoke<{ appearance?: { navigationBar?: unknown } }>("settings_get_global"));
    const value = settings.appearance?.navigationBar;
    position.set(valid(value) ? value : "statusBar");
  } catch {
    // No answer yet (no project, socket opening): the default stands.
  }
}

/**
 * Writes the leaf through the settings write path, as the reference's three
 * Navigation Bar actions do; the signal moves first so the pick answers at
 * once, and a refused write puts it back rather than showing a state the
 * store lacks.
 */
export async function setNavigationBarPosition(value: NavigationBarPosition): Promise<boolean> {
  const previous = position();
  position.set(value);
  try {
    await call(
      invoke("settings_set", { scope: "global", key: "appearance.navigationBar", value: JSON.stringify(value) }),
    );
    await refreshNavigationBar();
    return true;
  } catch (e) {
    position.set(previous);
    const { notify } = await import("../platform/notifications");
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
    return false;
  }
}

/** Keeps the position on the settings tree, read on connect and on every change. */
export function installNavigationBarSync(): void {
  effect(() => {
    if (status() !== "connected") return;
    void refreshNavigationBar();
  });
  effect(() => {
    onEvent("settingsChanged", () => void refreshNavigationBar());
  });
}
