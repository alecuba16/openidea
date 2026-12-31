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
import type { DocumentInfo } from "../editor/tabs";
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
// Bumped on every registration, so a computed reading `registeredActions()`
// sees a register that landed after the computed first ran.
const registryVersion = signal(0);

/**
 * Saves one dirty tab for Save All: the focused one through the editor's own
 * save path, a background one by replacing the backend's buffer with the text
 * the tab state holds, as `actions/code.ts` edits do before a save.
 */
async function saveDirtyTab(doc: DocumentInfo, focused: number | null) {
  const { saveFile, setOpenDocument } = await import("../editor/EditorArea");
  if (doc.id === focused) {
    await saveFile(doc.text);
    return;
  }
  const snap = await call(invoke<{ text: string; version: number }>("doc_snapshot", { doc: doc.id }));
  let version = snap.version;
  if (snap.text !== doc.text) {
    version = await call(
      invoke<number>("doc_edit", {
        doc: doc.id,
        baseVersion: snap.version,
        changes: { changes: [{ from: 0, to: snap.text.length, insert: doc.text }] },
      }),
    );
  }
  await call(invoke("doc_save", { doc: doc.id }));
  setOpenDocument({ ...doc, version, dirty: false });
}

export function registerAction(action: Action): () => void {
  actions.set(action.id, action);
  registryVersion.update((n) => n + 1);
  return () => {
    if (actions.get(action.id) === action) {
      actions.delete(action.id);
      registryVersion.update((n) => n + 1);
    }
  };
}

export function registerActions(list: Action[]): () => void {
  const undo = list.map(registerAction);
  return () => undo.forEach((fn) => fn());
}

export function getAction(id: string): Action | undefined {
  return actions.get(id);
}

/** Listeners told the id of each action the user runs, as the desktop app's `onActionExecuted` does. */
const executedListeners = new Set<(id: string) => void>();

/** Subscribes to the actions the user runs; the returned function unsubscribes. */
export function onActionExecuted(listener: (id: string) => void): () => void {
  executedListeners.add(listener);
  return () => {
    executedListeners.delete(listener);
  };
}

/** Every registered action, in registration order, for the Find Action picker. */
export function registeredActions(): Action[] {
  // The read is the point: it makes callers re-run when a register lands.
  registryVersion();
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
  // Before the run, so a listener shows what was asked, not what it did.
  for (const listener of executedListeners) {
    try {
      listener(id);
    } catch {
      // A listener that fails must not break the action it watches.
    }
  }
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
        const { openDocuments } = await import("../editor/tabs");
        const { notify } = await import("./notifications");
        const focused = openDocument()?.id ?? null;
        const failed: string[] = [];
        for (const doc of openDocuments()) {
          if (!doc.dirty) continue;
          // oxlint-disable-next-line no-await-in-loop -- saves are sequential; a failed tab must not stop the rest
          await saveDirtyTab(doc, focused).catch(() => failed.push(doc.path.split("/").pop() ?? doc.path));
        }
        if (failed.length) notify({ kind: "error", text: `Could not save ${failed.join(", ")}` });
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
