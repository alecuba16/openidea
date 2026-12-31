/**
 * Looks up a ported panel by tool window id.
 *
 * Kept apart from `index.ts` so the shell never imports the panel modules: they
 * pull their backend state on import, and the registry is filled by `index.ts`
 * once, at boot.
 */
import type { Panel } from "./types";

const byId = new Map<string, Panel>();

/** Registers a panel; `panels/index.ts` calls this for every ported one. */
export function addPanel(panel: Panel) {
  byId.set(panel.id, panel);
}

export function panelFor(id: string): Panel | undefined {
  return byId.get(id);
}

/** Every registered panel, in registration order. */
export function registeredPanels(): Panel[] {
  return [...byId.values()];
}
