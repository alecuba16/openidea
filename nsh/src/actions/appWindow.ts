/**
 * The app and window menu ids the reference registers in `appActions.ts`,
 * `sharedWindowActions.ts` and `projectActions.ts`, and this shell can do
 * honestly: Quit, Toggle Full Screen and Power Save Mode. The reference's
 * close-guard confirmations are desktop dialogs this shell does not have, so
 * Quit goes straight to the platform, as the menu's own quit role does.
 *
 * `window.next` / `window.previous` stay unregistered: the reference cycles
 * open project windows (`windowCycle`), and this shell has one window, so
 * there is nothing to cycle (see the list in `shell.ts`).
 */
import { effect, signal } from "nsh";
import { Application, windows } from "nsh/desktop";
import { call, invoke, onEvent, status } from "../platform/ipc";
import { registerActions, type Action } from "../platform/actions";

const powerSave = signal(false);

/** File › Power Save Mode (`general.powerSaveMode`, default false). */
export function powerSaveMode(): boolean {
  return powerSave();
}

/** Reads the leaf again, after a write or another window's change. */
export async function refreshPowerSave(): Promise<void> {
  try {
    const settings = await call(invoke<{ general?: { powerSaveMode?: unknown } }>("settings_get_global"));
    powerSave.set(settings.general?.powerSaveMode === true);
  } catch {
    // No answer yet (no project, socket opening): the default stands.
  }
}

/**
 * Writes the leaf through the settings write path, as `setAppearanceFlag`
 * does: the signal moves first so the toggle answers at once, and a refused
 * write puts it back rather than showing a state the store lacks.
 */
export async function setPowerSaveMode(value: boolean): Promise<boolean> {
  const previous = powerSave();
  powerSave.set(value);
  try {
    await call(invoke("settings_set", { scope: "global", key: "general.powerSaveMode", value: JSON.stringify(value) }));
    await refreshPowerSave();
    return true;
  } catch (e) {
    powerSave.set(previous);
    const { notify } = await import("../platform/notifications");
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
    return false;
  }
}

/** Keeps the leaf on the settings tree, read on connect and on every change. */
export function installPowerSaveSync(): void {
  effect(() => {
    if (status() !== "connected") return;
    void refreshPowerSave();
  });
  effect(() => {
    onEvent("settingsChanged", () => void refreshPowerSave());
  });
}

const actions: Action[] = [
  {
    id: "app.quit",
    // The reference's title on macOS; `Application.quit` does nothing off the
    // desktops except inside a `quitRequest` listener, and this shell adds none.
    title: "Quit OpenIDEA",
    run: () => {
      Application.quit();
    },
  },
  {
    id: "window.toggleFullScreen",
    title: "Toggle Full Screen",
    // `currentWindow()` is a render-time API; menu actions run in callbacks,
    // so the one window this shell has comes from `windows()` instead. The
    // mode is read from `state()` at each run, never kept in a local flag.
    run: async () => {
      const { notify } = await import("../platform/notifications");
      const win = windows().find((w) => w.main) ?? windows()[0];
      const mode = win?.state()?.mode;
      if (!win || !mode) {
        // Off the desktops the platform reports no window state, and the
        // web has no fullscreen API here: say so instead of doing nothing.
        notify({ kind: "info", text: "Full screen needs the desktop app" });
        return;
      }
      win.setMode(mode === "fullScreen" ? "normal" : "fullScreen");
    },
  },
  {
    id: "file.togglePowerSave",
    title: "Power Save Mode",
    // The reference shows a banner above the editor while the mode is on; this
    // shell has no editor banner surface, so the notification stack carries it.
    run: async () => {
      const { notify } = await import("../platform/notifications");
      const on = await setPowerSaveMode(!powerSaveMode());
      if (on) notify({ kind: "info", text: powerSaveMode() ? "Power save on" : "Power save off" });
    },
  },
];

/** Registers this lane's ids; App.tsx calls it alongside the other groups. */
export function registerAppWindowActions(): () => void {
  return registerActions(actions);
}
