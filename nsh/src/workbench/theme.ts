/**
 * The theme the backend says to use, applied to the nsh host.
 *
 * `settings.toml` holds `appearance.theme` (`dark` in the reference's own
 * profile), and the reference's whole palette hangs off it. nsh reads its theme
 * file's `light` or `dark` appearance by the system's, so a port that ignores the
 * setting draws Islands Light while the reference draws Islands Dark: every
 * colour then reads as wrong, including the selected stripe button's ink.
 *
 * `setColorScheme` is the host's own lever: it shows the app in the appearance
 * asked for whatever the system's is, and the theme file's two palettes are
 * already the reference's tokens. So the setting maps to it one-to-one.
 */
import { effect, setColorScheme, signal } from "nsh";
import { call, invoke, status } from "../platform/ipc";

/** `appearance.theme` as the settings tree carries it; `light` until the backend answers. */
export const themeName = signal<string>("light");

/** Whether `appearance.syncWithOs` is on, which outranks the theme id. */
export const syncWithOs = signal<boolean>(false);

/** The appearance a theme id asks for; the light ids are the default. */
export function schemeOf(name: string): "light" | "dark" {
  return name === "dark" || name === "dark-hc" || name === "solarized-dark" ? "dark" : "light";
}

/**
 * The appearance the settings ask for. `syncWithOs` and the `system` theme both
 * mean Follow System, which nsh answers itself, so the setting passes through
 * rather than being flattened to one of the two palettes.
 */
export function appearanceOf(name: string, followSystem: boolean): "light" | "dark" | "system" {
  return followSystem || name === "system" ? "system" : schemeOf(name);
}

/** Applies a theme id to the host. */
export function applyTheme(name: string, followSystem = false): void {
  setColorScheme(appearanceOf(name, followSystem));
}

/** Reads `appearance` out of a settings tree; absent fields leave the signals alone. */
function read(tree: Record<string, Record<string, unknown> | undefined> | undefined): void {
  const appearance = tree?.appearance;
  if (!appearance) return;
  if (typeof appearance.theme === "string" && appearance.theme) themeName.set(appearance.theme);
  if (typeof appearance.syncWithOs === "boolean") syncWithOs.set(appearance.syncWithOs);
}

/**
 * Keeps the host's appearance on `appearance.theme`: on boot, when the socket
 * comes up, and whenever the settings change under it (a project's own settings
 * can name one, and the Settings window writes the key through `settings_set`).
 */
export function installThemeSync(): void {
  effect(() => {
    applyTheme(themeName(), syncWithOs());
  });
  effect(() => {
    status();
    void call(invoke<Record<string, Record<string, unknown> | undefined>>("settings_get"))
      .then((tree) => {
        read(tree);
        return undefined;
      })
      .catch(() => {
        // No settings yet (no project, socket opening): the built theme stands.
      });
  });
}

/** Re-reads `appearance` after a write, so a new theme shows at once. */
export async function refreshTheme(): Promise<void> {
  try {
    read(await call(invoke<Record<string, Record<string, unknown> | undefined>>("settings_get")));
  } catch {
    // A failed read leaves the theme as it was.
  }
}
