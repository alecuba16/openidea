/**
 * The Refactor, Subversion and in-progress Git-operation menu entries, from
 * the desktop app's `src/editor/lsp/actions.ts` and `src/features/vcs`.
 *
 * An id is registered only when a real backend pipeline runs it; the rest
 * stays unregistered rather than pretending, as the other action modules do.
 *
 * Left unregistered, because nothing real can run them here:
 * - The extract / inline / move / signature / safe-delete / hierarchy
 *   `refactor.*` ids: the backend commands that compute their edits are
 *   one-dialog refactors the server checks and previews (Java, Python);
 *   the general servers nsh runs answer none of them directly, and this
 *   shell has no surface to build their dialogs. Rename is the exception:
 *   its pipeline is prepare, ask, apply, and that it runs here.
 * - The `code.*` ids (folding levels, completion, live templates, intentions
 *   and quick popups) are covered by `tasks.ts`, which owns the Code menu;
 *   `code.parameterInfo` lives in `editorSurface.ts`, with the editor.
 * - `svn.*` besides cleanup/copyUrl: lock, unlock, relocate, switchUrl,
 *   merge, browse, export and properties take a path list or a repository URL
 *   the reference asks for in a dialog (`focusedPaths`, `promptText`); no
 *   surface here asks for one. `svn.compareWithBranch` /
 *   `svn.configureBranches` / `svn.updateOptions` are diff and settings
 *   dialogs.
 * - `vcs.localHistory` / `localHistory.recentChanges`: the history commands
 *   exist, but there is no history view to reveal.
 */
import { registerActions, type Action } from "../platform/actions";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { Clipboard } from "nsh";
import { AlertDialog } from "nsh/base";
import { caretPosition, openDocument, backendTextUpdated, setOpenDocument } from "../editor/EditorArea";
import { prepareRename, rename, type Renamed } from "../editor/lsp";

type BranchInfo = { operation: string | null };

/** The operation the repo is in, or null: what gates continue/abort. */
async function operation(): Promise<string | null> {
  const info = await call(invoke<BranchInfo>("vcs_branch_info", { repo: null }));
  return info.operation;
}

/** Runs a continue/abort through the streaming `vcs_operation` command. */
async function controlOperation(op: "continue" | "abort", expected: string): Promise<void> {
  const current = await operation();
  if (current !== expected) {
    notify({ kind: "info", text: `No ${expected} in progress` });
    return;
  }
  await call(
    invokeStream<unknown>("vcs_operation", { request: nextRequestId(), repo: null, op }, "onOutput", () => {}),
  );
  notify({ kind: "info", text: op === "continue" ? "Continued" : "Aborted" });
}

/** Asks for one line of text, optionally prefilled; null on cancel or empty input. */
async function askText(title: string, placeholder: string, defaultValue?: string): Promise<string | null> {
  const result = await AlertDialog.show({
    title,
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: {
      placeholder,
      required: true,
      selectTextOnFocus: true,
      ...(defaultValue ? { defaultValue } : {}),
    },
  });
  if (result.action !== "ok") return null;
  const text = result.value?.trim() ?? "";
  return text || null;
}

/** Re-reads the open buffer after the backend edited it, as the code-action path does. */
async function refreshBuffer(docId: number): Promise<void> {
  const doc = openDocument();
  if (!doc || doc.id !== docId) return;
  const fresh = await call(invoke<{ text: string; version: number }>("doc_snapshot", { doc: doc.id }));
  setOpenDocument({ ...doc, text: fresh.text, version: fresh.version, dirty: true });
  backendTextUpdated(fresh.text);
}

/** The error message from a refused rename, without the wire's shape leaking into the notification. */
function failure(e: unknown): string {
  const message = e instanceof Error ? e.message : String(e);
  return message || "The server could not rename this symbol";
}

/**
 * Renames the symbol at the caret, as the reference's rename does minus the
 * preview dialog: `lsp_prepare_rename` says whether the position can be renamed
 * and what its current name is, the dialog asks for the new one, `lsp_rename`
 * computes the edit and `apply_workspace_edit` applies it on the backend, so
 * the buffer is re-read afterwards. The server can refuse (a symbol the index
 * owns); the refusal is reported, nothing is renamed.
 */
async function renameSymbol(): Promise<void> {
  const doc = openDocument();
  if (!doc) {
    notify({ kind: "info", text: "No file is open" });
    return;
  }
  const pos = await caretPosition();
  let current: string | null;
  try {
    current = await prepareRename(doc.id, pos);
  } catch (e) {
    notify({ kind: "info", text: failure(e) });
    return;
  }
  if (!current) {
    notify({ kind: "info", text: "Nothing to rename here" });
    return;
  }
  const name = await askText("Rename", "New name", current);
  if (!name) return;
  let result: Renamed;
  try {
    result = await rename(doc.id, pos, name, nextRequestId());
  } catch (e) {
    notify({ kind: "error", text: failure(e) });
    return;
  }
  try {
    await call(invoke("apply_workspace_edit", { edit: result.edit }));
  } catch (e) {
    notify({ kind: "error", text: failure(e) });
    return;
  }
  await refreshBuffer(doc.id);
  notify({ kind: "info", text: `Renamed to ${name}` });
}

const actions: Action[] = [
  {
    id: "refactor.rename",
    title: "Rename…",
    run: () => renameSymbol(),
  },
  {
    id: "vcs.cherryPick.continue",
    title: "Continue Cherry-Pick",
    run: () => controlOperation("continue", "cherry-pick"),
  },
  {
    id: "vcs.cherryPick.abort",
    title: "Abort Cherry-Pick",
    run: () => controlOperation("abort", "cherry-pick"),
  },
  {
    id: "vcs.revert.continue",
    title: "Continue Revert",
    run: () => controlOperation("continue", "revert"),
  },
  {
    id: "vcs.revert.abort",
    title: "Abort Revert",
    run: () => controlOperation("abort", "revert"),
  },
  {
    id: "svn.cleanup",
    title: "Cleanup",
    run: async () => {
      await call(invoke("svn_cleanup", { repo: null }));
      notify({ kind: "info", text: "Working copy cleaned up" });
    },
  },
  {
    id: "svn.copyUrl",
    title: "Copy URL",
    run: async () => {
      const doc = openDocument();
      if (!doc) {
        notify({ kind: "info", text: "No file is open" });
        return;
      }
      const url = await call(invoke<string>("svn_item_url", { path: doc.path }));
      await Clipboard.writeText(url);
      notify({ kind: "info", text: `Copied ${url}` });
    },
  },
  {
    id: "localHistory.putLabel",
    title: "Put Label…",
    run: async () => {
      const label = await askText("Put Label", "Label");
      if (!label) return;
      await call(invoke("history_put_label", { label }));
      notify({ kind: "info", text: `Label "${label}" put` });
    },
  },
];

export function registerCodeActions(): () => void {
  return registerActions(actions);
}
