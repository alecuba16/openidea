/**
 * The action registry: one id per user-invocable behaviour, as the desktop app
 * has (`src/platform/actions.ts`). Menu items, toolbar buttons, stripes and
 * keybindings all name an action; this module runs it.
 *
 * An action either calls the backend (`invoke`) or runs local shell code (toggle
 * a tool window, open a dialog). Panels register the actions they own, so the
 * menu and the keymap stay the same whatever is ported.
 */
import { signal } from "nsh";
import { call, invoke } from "./ipc";

export type ActionContext = { arg?: unknown };

export type Action = {
  id: string;
  title?: string;
  /** Runs the action; throwing surfaces as a notification. */
  run: (ctx: ActionContext) => void | Promise<void>;
};

const actions = new Map<string, Action>();
const running = signal<string[]>([]);

export function registerAction(action: Action): () => void {
  actions.set(action.id, action);
  return () => {
    if (actions.get(action.id) === action) actions.delete(action.id);
  };
}

export function registerActions(list: Action[]): () => void {
  const undo = list.map(registerAction);
  return () => undo.forEach((fn) => fn());
}

export function getAction(id: string): Action | undefined {
  return actions.get(id);
}

/** Every registered action, in registration order, for the Find Action picker. */
export function registeredActions(): Action[] {
  return [...actions.values()];
}

export const runningActions = running;

/** Runs an action by id; an unknown id is reported, never swallowed. */
export async function runAction(id: string, arg?: unknown) {
  const action = actions.get(id);
  if (!action) {
    console.warn(`no action registered for ${id}`);
    return;
  }
  if (running().includes(id)) return;
  running.update((r) => [...r, id]);
  try {
    await action.run({ arg });
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    console.error(`${id}: ${message}`);
    const { notify } = await import("./notifications");
    notify({ kind: "error", text: message });
  } finally {
    running.update((r) => r.filter((x) => x !== id));
  }
}

/**
 * The document-scoped menu entries. Each names the open buffer, which these
 * commands take as `doc`: calling them without it fails the argument check on
 * the server, so they cannot go through the one-command table below.
 */
export function registerDocumentActions(): () => void {
  return registerActions([
    {
      id: "file.saveAll",
      title: "Save All",
      run: async () => {
        const { openDocument } = await import("../editor/EditorArea");
        const doc = openDocument();
        if (!doc) return;
        await call(invoke("doc_autosave", { doc: doc.id }));
      },
    },
    {
      id: "file.reloadFromDisk",
      title: "Reload from Disk",
      run: async () => {
        const { openDocument } = await import("../editor/EditorArea");
        const doc = openDocument();
        if (!doc) return;
        await call(invoke("doc_reload_from_disk", { doc: doc.id }));
      },
    },
  ]);
}

// `invalidateCaches` is not registered: `index_set_paused` takes the id of a
// running scan task and a flag, and no panel here starts one with an id, so it
// would only be able to fail.

/**
 * Saves the open buffer. Separate from the table above because it carries the
 * editor's live text: `doc_edit` needs the version it applies to, which only the
 * editor knows. Imported lazily so this module stays free of editor state.
 */
export function registerEditorActions(): () => void {
  return registerAction({
    id: "file.save",
    title: "Save",
    run: async () => {
      const { openDocument, saveFile } = await import("../editor/EditorArea");
      const doc = openDocument();
      if (doc) await saveFile(doc.text);
    },
  });
}
