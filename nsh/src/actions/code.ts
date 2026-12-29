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
 *   `code.parameterInfo` lives in `editorSurface.ts`, with the editor, and
 *   `code.unwrap` runs here on the syntax tree.
 * - `svn.*` besides the ones registered below: merge, browse and
 *   properties take a path list or a repository URL the reference asks
 *   for in a dialog (`focusedPaths`, `promptText`); no surface here asks
 *   for one. `svn.compareWithBranch` / `svn.configureBranches` are diff and
 *   settings dialogs.
 * - `vcs.localHistory`: the history commands exist, but there is no history
 *   view to reveal (Recent Changes restores a snapshot instead of opening one).
 */
import { registerActions, type Action } from "../platform/actions";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { Clipboard } from "nsh";
import { AlertDialog } from "nsh/base";
import { caretPosition, editorRef, openDocument, backendTextUpdated, setOpenDocument } from "../editor/EditorArea";
import { pickOne } from "../ui/pickOne";
import { projectRoot } from "../panels/project";
import { showUsages } from "../panels/usages";
import { type DocumentInfo } from "../editor/tabs";
import { recentChangeLabel, recentChanges, type RecentChange } from "../platform/recentChanges";
import { unwrapOptions, type ChainNode } from "../editor/unwrap";
import { elementSwap } from "../editor/moveElement";
import { promptText } from "../editor/promptText";
import {
  openSvnExportDialog,
  openSvnLockDialog,
  openSvnRelocateDialog,
  openSvnSwitchUrlDialog,
  openSvnUnlockDialog,
  openSvnUpdateDialog,
} from "../ui/svnDialog";
import { prepareRename, rename, type Renamed } from "../editor/lsp";
import { deletionRange, outlineItemAt, UNDELETABLE, usagesOutside, type CommentSyntax } from "../editor/safeDelete";
import type { OutlineItem } from "../panels/structureView";
import { active, shown } from "../workbench/Workbench";
import { byId } from "../workbench/toolWindows";

type BranchInfo = { operation: string | null };

type SyntaxNode = {
  kind: string;
  range: { start: { line: number; col: number }; end: { line: number; col: number } };
  field: string | null;
};
type NodeAt = { node: SyntaxNode; ancestors: SyntaxNode[] };

/** Offset (UTF-16) of a line/column position of `text`, as the protocol counts. */
function posToOffset(text: string, pos: { line: number; col: number }): number {
  let offset = 0;
  for (let i = 0; i < pos.line; i++) {
    const at = text.indexOf("\n", offset);
    if (at === -1) return text.length;
    offset = at + 1;
  }
  return Math.min(offset + pos.col, text.length);
}

/**
 * Pushes the focused document's live text into the backend buffer, as the
 * editor surface's code actions do: a server ask below answers the backend, and
 * without this push it runs against stale text while the editor holds typing.
 */
async function syncLiveText(doc: DocumentInfo): Promise<void> {
  const editor = editorRef();
  const text = editor ? await editor.value() : doc.text;
  const snap = await call(invoke<{ text: string; version: number }>("doc_snapshot", { doc: doc.id }));
  if (snap.text === text) return;
  await call(
    invoke<number>("doc_edit", {
      doc: doc.id,
      baseVersion: snap.version,
      changes: { changes: [{ from: 0, to: snap.text.length, insert: text }] },
    }),
  );
}

/**
 * Code › Unwrap/Remove, as the reference's `unwrapAtCaret`: the syntax-tree
 * chain at the caret says which statements or clauses around it can be
 * unwrapped; one option applies at once, several go through the picker.
 */
async function unwrapAtCaret(): Promise<void> {
  const editor = editorRef();
  const doc = openDocument();
  if (!editor || !doc) {
    notify({ kind: "info", text: "No file is open" });
    return;
  }
  let tree = false;
  try {
    tree = (await call(invoke<{ tree: boolean }>("syntax_support", { language: doc.language }))).tree;
  } catch {
    tree = false;
  }
  if (!tree) {
    notify({ kind: "info", text: "Unwrap/Remove is not available for this language" });
    return;
  }
  const text = await editor.value();
  const caret = await caretPosition();
  // The tree is the backend's, so its buffer must hold the editor's text before
  // the chain's offsets can apply here (the reference's `sync.whenIdle`).
  const snap = await call(invoke<{ text: string; version: number }>("doc_snapshot", { doc: doc.id }));
  let version = snap.version;
  if (snap.text !== text) {
    version = await call(
      invoke<number>("doc_edit", {
        doc: doc.id,
        baseVersion: snap.version,
        changes: { changes: [{ from: 0, to: snap.text.length, insert: text }] },
      }),
    );
  }
  const at = await call(
    invoke<NodeAt | null>("syntax_node_at", { doc: doc.id, range: { start: caret, end: caret }, request: null }),
  ).catch(() => null);
  if (!at) return;
  const chain: ChainNode[] = [at.node, ...at.ancestors].map((n) => ({
    kind: n.kind,
    from: posToOffset(text, n.range.start),
    to: posToOffset(text, n.range.end),
    field: n.field,
  }));
  const options = unwrapOptions(text, chain);
  if (!options.length) {
    notify({ kind: "info", text: "Nothing to unwrap here" });
    return;
  }
  let chosen = options[0]!;
  if (options.length > 1) {
    const picked = await pickOne({
      title: "Choose the Statement to Unwrap/Remove",
      items: options.map((o, i) => ({ key: `${i}`, label: o.label, value: o })),
    });
    if (!picked) return;
    chosen = picked;
    // The buffer may have changed while the picker was up; offsets would corrupt it.
    if ((await editor.value()) !== text) return;
  }
  const [from, to] = await Promise.all([editor.offsetToPosition(chosen.from), editor.offsetToPosition(chosen.to)]);
  editor.edit([{ range: { start: from, end: to }, text: chosen.insert }]);
  const caretOffset = chosen.from + /^\s*/.exec(chosen.insert)![0]!.length;
  const caretAfter = await editor.offsetToPosition(caretOffset);
  editor.setSelections([{ anchor: caretAfter, head: caretAfter }]);
  // The backend's buffer must follow the edit before any save, or it is lost.
  const after = await editor.value();
  const newVersion = await call(
    invoke<number>("doc_edit", {
      doc: doc.id,
      baseVersion: version,
      changes: { changes: [{ from: 0, to: text.length, insert: after }] },
    }),
  );
  // The focused document may have changed while the backend was busy; only the
  // buffer this edit belongs to takes the new text.
  const saved = openDocument();
  if (saved?.id === doc.id) {
    setOpenDocument({ ...saved, text: after, version: newVersion, dirty: true });
    backendTextUpdated(after);
  }
}

/** Reveals a tool window, as the shell's other action modules do. */
function showWindow(id: string) {
  const window = byId(id);
  if (!window) return;
  active.update((a) => ({ ...a, [window.anchor]: id }));
  shown.update((s) => ({ ...s, [window.anchor]: true }));
}

type LanguageInfo = { id: string; lineComment: string | null; blockComment: [string, string] | null };

/** Fetched once; the language list is static while the app runs. */
let languageTokens: Promise<LanguageInfo[]> | null = null;

/** The open document's language's comment tokens, C-like when unknown. */
async function commentTokens(language: string): Promise<CommentSyntax> {
  languageTokens ??= call(invoke<LanguageInfo[]>("languages", {})).catch(() => {
    languageTokens = null;
    return [] as LanguageInfo[];
  });
  const info = (await languageTokens).find((l) => l.id === language);
  return info ? { line: info.lineComment, block: info.blockComment } : { line: "//", block: ["/*", "*/"] };
}

/** The references `lsp_references` answers, only what the decision needs. */
type UsageLocation = {
  path: string;
  range: { start: { line: number; col: number }; end: { line: number; col: number } };
};

type References = { locations: UsageLocation[]; incomplete: string | null };

/**
 * Refactor › Safe Delete, as the reference's flow minus what no server here
 * answers: the outline names the declaration at the caret, the user confirms,
 * `lsp_references` says whether usages remain, and the deletion takes the
 * doc comments attached above and the trailing blank line.
 */
async function safeDeleteAtCaret(): Promise<void> {
  const editor = editorRef();
  const doc = openDocument();
  if (!editor || !doc) {
    notify({ kind: "info", text: "No file is open" });
    return;
  }
  const caret = await caretPosition();
  // The outline and the references below answer the backend's buffer, but the
  // deletion range is computed from the editor's text: the two must match.
  await syncLiveText(doc);
  let outline: OutlineItem[];
  try {
    outline = await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id }));
  } catch (e) {
    notify({ kind: "info", text: failure(e) });
    return;
  }
  const item = outlineItemAt(outline, caret);
  if (!item || UNDELETABLE.has(item.kind)) {
    notify({ kind: "info", text: "The caret is not on a declaration" });
    return;
  }
  const comments = await commentTokens(doc.language);
  const text = await editor.value();
  const from = posToOffset(text, item.range.start);
  const to = posToOffset(text, item.range.end);
  // Validate before asking: a declaration that cannot go by whole lines is refused up front.
  const del = deletionRange(text, from, to, comments);
  if (!del) {
    notify({ kind: "info", text: `'${item.name}' shares its line with other code` });
    return;
  }
  const confirmed = await AlertDialog.show({
    title: "Safe Delete",
    description: `Delete '${item.name}'?`,
    actions: [
      { id: "delete", label: "Delete", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (confirmed.action !== "delete") return;
  // The buffer may have changed while the dialog was up; offsets would corrupt it.
  if ((await editor.value()) !== text) return;
  const request = nextRequestId();
  let references: References;
  try {
    const result = await invokeStream<References>(
      "lsp_references",
      {
        request,
        doc: doc.id,
        pos: item.selection_range.start,
        // The declaration is what is being deleted; the reference's own search
        // asks for its usages without it too.
        includeDeclaration: false,
        projectWide: true,
        libraries: false,
      },
      "onPartial",
      () => {},
    );
    if (result.status === "error") throw result.error;
    references = result.data;
  } catch (e) {
    void call(invoke<null>("cancel_request", { id: request })).catch(() => {});
    notify({ kind: "error", text: `Cannot search usages: ${failure(e)}` });
    return;
  }
  const remaining = usagesOutside(references.locations, doc.path, item.range);
  if (remaining.length) {
    const files = new Set(remaining.map((r) => r.path)).size;
    const answer = await AlertDialog.show({
      title: "Usages Detected",
      description: `'${item.name}' has ${remaining.length === 1 ? "1 usage" : `${remaining.length} usages`} in ${files === 1 ? "1 file" : `${files} files`} that is not safe to delete.`,
      actions: [
        { id: "view", label: "View Usages", role: "default" },
        { id: "delete", label: "Delete Anyway", role: "destructive" },
        { id: "cancel", label: "Cancel", role: "cancel" },
      ],
    });
    if (answer.action === "view") {
      showUsages(remaining, references.incomplete);
      showWindow("usages");
      return;
    }
    if (answer.action !== "delete") return;
  }
  const [start, end] = await Promise.all([editor.offsetToPosition(del.from), editor.offsetToPosition(del.to)]);
  editor.edit([{ range: { start, end }, text: "" }]);
  const caretAfter = await editor.offsetToPosition(del.from);
  editor.setSelections([{ anchor: caretAfter, head: caretAfter }]);
  // The backend's buffer must follow the edit before any save, or it is lost.
  const after = await editor.value();
  const snap = await call(invoke<{ text: string; version: number }>("doc_snapshot", { doc: doc.id }));
  const version = await call(
    invoke<number>("doc_edit", {
      doc: doc.id,
      baseVersion: snap.version,
      changes: { changes: [{ from: 0, to: snap.text.length, insert: after }] },
    }),
  );
  const saved = openDocument();
  if (saved?.id === doc.id) {
    setOpenDocument({ ...saved, text: after, version, dirty: true });
    backendTextUpdated(after);
  }
  notify({ kind: "info", text: `Deleted '${item.name}'` });
}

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
  const result = await promptText({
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

/** The error message from a refused command, without the wire's shape leaking into the notification. */
function failure(e: unknown): string {
  const message = e instanceof Error ? e.message : String(e);
  return message || "The server could not rename this symbol";
}

/** The backend's Local History listing, as `bindings.ts` serializes it. */
type HistoryListing = { entries: RecentChange[] };

/**
 * View › Recent Changes: the project's latest Local History events in a
 * picker; a pick restores that snapshot (`history_restore`), the nsh
 * equivalent of the reference opening the file's history view.
 */
async function showRecentChanges(): Promise<void> {
  const root = projectRoot();
  if (!root) {
    notify({ kind: "info", text: "No project is open" });
    return;
  }
  let entries: RecentChange[];
  try {
    entries = (await call(invoke<HistoryListing>("history_list_dir", { path: root }))).entries;
  } catch (e) {
    notify({ kind: "error", text: `Cannot read Local History: ${failure(e)}` });
    return;
  }
  const rows = recentChanges(entries);
  if (!rows.length) {
    notify({ kind: "info", text: "No recent changes" });
    return;
  }
  const picked = await pickOne({
    title: "Recent Changes",
    items: rows.map((e, i) => ({
      key: `${i}`,
      label: recentChangeLabel(e, root),
      detail: e.timestampMs == null ? "" : new Date(e.timestampMs).toLocaleString(),
      value: e,
    })),
  });
  if (!picked) return;
  if (picked.kind === "label") {
    // A label entry's id is empty and points at no blob: `history_restore` would
    // reject it in `read_blob` as an invalid history id. It names a state, not a revision.
    notify({ kind: "info", text: "Local History labels have no content to restore" });
    return;
  }
  try {
    await call(invoke("history_restore", { path: picked.path, id: picked.id }));
  } catch (e) {
    const rel = picked.path.startsWith(`${root}/`) ? picked.path.slice(root.length + 1) : picked.path;
    notify({ kind: "error", text: `Cannot restore ${rel}: ${failure(e)}` });
    return;
  }
  const rel = picked.path.startsWith(`${root}/`) ? picked.path.slice(root.length + 1) : picked.path;
  notify({ kind: "info", text: `Restored ${rel}` });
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
  // The prepare, the rename and the apply below all answer the backend's
  // buffer, so the editor's unsaved typing must reach it first.
  await syncLiveText(doc);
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

/** Code › Move Element Left/Right, as the reference's `moveElement`: swaps the
 * element at the caret with its neighbour in the enclosing list. */
async function moveElementAtCaret(dir: -1 | 1): Promise<void> {
  const editor = editorRef();
  const doc = openDocument();
  if (!editor || !doc) {
    notify({ kind: "info", text: "No file is open" });
    return;
  }
  const selections = await editor.selections();
  // The reference refuses a multi-cursor move; swapping both would repeat one.
  if (selections.length > 1) return;
  const text = await editor.value();
  const pos = await editor.positionToOffset(selections[0]?.head ?? { line: 0, column: 0 });
  const swap = elementSwap(text, pos, dir);
  if (!swap) {
    notify({ kind: "info", text: "Nothing to move here" });
    return;
  }
  const { a, b } = swap;
  // Read both elements before editing: each edit would shift the other's offsets.
  const aText = text.slice(a.from, a.to);
  const bText = text.slice(b.from, b.to);
  const [aFrom, aTo, bFrom, bTo] = await Promise.all([
    editor.offsetToPosition(a.from),
    editor.offsetToPosition(a.to),
    editor.offsetToPosition(b.from),
    editor.offsetToPosition(b.to),
  ]);
  editor.edit([
    { range: { start: aFrom, end: aTo }, text: bText },
    { range: { start: bFrom, end: bTo }, text: aText },
  ]);
  const caret = await editor.offsetToPosition(swap.caret);
  editor.setSelections([{ anchor: caret, head: caret }]);
  // The backend's buffer must follow the edit before any save, or it is lost.
  const after = await editor.value();
  const snap = await call(invoke<{ text: string; version: number }>("doc_snapshot", { doc: doc.id }));
  const version = await call(
    invoke<number>("doc_edit", {
      doc: doc.id,
      baseVersion: snap.version,
      changes: { changes: [{ from: 0, to: snap.text.length, insert: after }] },
    }),
  );
  const saved = openDocument();
  if (saved?.id === doc.id) {
    setOpenDocument({ ...saved, text: after, version, dirty: true });
    backendTextUpdated(after);
  }
}

const actions: Action[] = [
  {
    id: "code.unwrap",
    title: "Unwrap/Remove…",
    run: () => unwrapAtCaret(),
  },
  {
    id: "code.moveElementLeft",
    title: "Move Element Left",
    run: () => moveElementAtCaret(-1),
  },
  {
    id: "code.moveElementRight",
    title: "Move Element Right",
    run: () => moveElementAtCaret(1),
  },
  {
    id: "refactor.rename",
    title: "Rename…",
    run: () => renameSymbol(),
  },
  {
    id: "refactor.safeDelete",
    title: "Safe Delete…",
    run: () => safeDeleteAtCaret(),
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
    id: "svn.lock",
    title: "Lock…",
    run: () => {
      openSvnLockDialog();
    },
  },
  {
    id: "svn.unlock",
    title: "Unlock",
    run: () => {
      openSvnUnlockDialog();
    },
  },
  {
    id: "svn.relocate",
    title: "Relocate…",
    run: () => void openSvnRelocateDialog(),
  },
  {
    id: "svn.switchUrl",
    title: "Switch to URL…",
    run: () => void openSvnSwitchUrlDialog(),
  },
  {
    id: "svn.updateOptions",
    title: "Update Directory…",
    run: () => {
      openSvnUpdateDialog();
    },
  },
  {
    id: "svn.export",
    title: "Export from Subversion…",
    run: () => {
      openSvnExportDialog();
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
  {
    id: "localHistory.recentChanges",
    title: "Recent Changes",
    run: () => showRecentChanges(),
  },
];

export function registerCodeActions(): () => void {
  return registerActions(actions);
}
