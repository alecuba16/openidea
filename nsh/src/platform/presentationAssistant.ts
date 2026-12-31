/**
 * Appearance > Presentation Assistant, ported from the reference's
 * `PresentationAssistant.tsx` / `presentation.ts`: the name and the shortcut
 * of each action the user runs, held on screen for the settings' duration.
 *
 * The enabled flag lives in the settings tree
 * (`appearance.presentationAssistant.enabled`, default false), read and written
 * through `settings_get_global` / `settings_set`, as the reference's
 * `presentationAssistantAction` does. The shortcut is the default keymap's
 * first binding for the id, from `keymap.ts`'s own table.
 */
import { effect, signal } from "nsh";
import { getAction, onActionExecuted } from "./actions";
import { call, invoke, onEvent, status } from "./ipc";
import { defaultBindings } from "./keymap";

/** How long the popup holds the last action on screen, the reference's `durationSeconds` (4s). */
const DURATION_MS = 4000;

/** The settings key the enabled flag lives at. */
const KEY = "appearance.presentationAssistant.enabled";

/** The flag, as the settings tree holds it; the popup draws only while it is on. */
export const assistantEnabled = signal(false);

/** The run the popup is showing; null shows nothing. */
export const presented = signal<{ title: string; shortcut: string | null } | null>(null);

/** Reads the flag from the settings tree; a missing key means the default, false. */
export async function refreshAssistant(): Promise<void> {
  try {
    const settings = await call(
      invoke<{ appearance?: { presentationAssistant?: { enabled?: unknown } } }>("settings_get_global"),
    );
    assistantEnabled.set(settings.appearance?.presentationAssistant?.enabled === true);
  } catch {
    // No answer yet (no project, socket opening): the default stands.
  }
}

/** Writes the flag through the settings write path, as the reference's toggle does. */
export async function setAssistantEnabled(value: boolean): Promise<boolean> {
  const previous = assistantEnabled();
  assistantEnabled.set(value);
  try {
    await call(invoke("settings_set", { scope: "global", key: KEY, value: JSON.stringify(value) }));
    await refreshAssistant();
    return true;
  } catch (e) {
    assistantEnabled.set(previous);
    const { notify } = await import("./notifications");
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
    return false;
  }
}

/** What to show for an action the user ran: its title, and its first default binding. */
export function presentAction(id: string): { title: string; shortcut: string | null } | null {
  const action = getAction(id);
  if (!action?.title) return null;
  const binding = defaultBindings().find((b) => b.id === id);
  return { title: action.title, shortcut: binding?.keys[0] ?? null };
}

/** The dismiss timer of the run being shown, so a newer run replaces it. */
let dismiss: ReturnType<typeof setTimeout> | null = null;

/**
 * Keeps the popup on the actions the user runs while the flag is on, as the
 * reference's overlay does: one listener over `onActionExecuted`, held only
 * while the flag is on, its timer replaced by each newer run.
 */
export function installPresentationAssistant(): void {
  effect(() => {
    if (!assistantEnabled()) {
      presented.set(null);
      return;
    }
    const off = onActionExecuted((id) => {
      const action = presentAction(id);
      if (!action) return;
      presented.set(action);
      if (dismiss) clearTimeout(dismiss);
      dismiss = setTimeout(() => presented.set(null), DURATION_MS);
    });
    return () => {
      off();
      if (dismiss) clearTimeout(dismiss);
      presented.set(null);
    };
  });
  // The flag rides the settings tree, so it is read on connect and on every
  // settings change, as the appearance flags are.
  effect(() => {
    if (status() !== "connected") return;
    void refreshAssistant();
  });
  effect(() => {
    onEvent("settingsChanged", () => void refreshAssistant());
  });
}
