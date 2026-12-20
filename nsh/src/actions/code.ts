/**
 * The Refactor, Subversion and in-progress Git-operation menu entries, from
 * the desktop app's `src/editor/lsp/actions.ts` and `src/features/vcs`.
 *
 * An id is registered only when a real backend pipeline runs it; the rest
 * stays unregistered rather than pretending, as the other action modules do.
 *
 * Left unregistered, because nothing real can run them here:
 * - The extract / inline / move / signature / safe-delete / hierarchy
 *   `refactor.*` ids: the desktop runs them through preview dialogs or a
 *   hierarchy tree (`startRefactoring`, `startHierarchyRefactoring`); this
 *   shell has no preview surface for a WorkspaceEdit, and `refactor.thisMenu`
 *   is that dialog's own menu.
 * - The `code.*` ids (folding levels, completion, live templates, intentions
 *   and quick popups) are covered by `tasks.ts`, which owns the Code menu.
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
import { caretPosition, openDocument } from "../editor/EditorArea";

type Renamed = { edit: unknown; incomplete: unknown };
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

/** Asks for one line of text; null on cancel or empty input. */
async function askText(title: string, placeholder: string): Promise<string | null> {
  const result = await AlertDialog.show({
    title,
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: { placeholder, required: true, selectTextOnFocus: true },
  });
  if (result.action !== "ok") return null;
  const text = result.value?.trim() ?? "";
  return text || null;
}

/**
 * Renames the symbol at the caret, as the reference's rename does minus the
 * preview dialog: the server returns a WorkspaceEdit, and it is applied
 * without preview unless the server requires one (`preview` set).
 */
async function rename(): Promise<void> {
  const doc = openDocument();
  if (!doc) {
    notify({ kind: "info", text: "No file is open" });
    return;
  }
  const pos = await caretPosition();
  const name = await askText("Rename", "New name");
  if (!name) return;
  const result = await call(
    invoke<Renamed>("lsp_rename", {
      request: nextRequestId(),
      doc: doc.id,
      pos: { line: pos.line, col: pos.col },
      newName: name,
    }),
  );
  await call(invoke("apply_workspace_edit", { edit: result.edit }));
  notify({ kind: "info", text: `Renamed to ${name}` });
}

const actions: Action[] = [
  {
    id: "refactor.rename",
    title: "Rename…",
    run: () => rename(),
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
