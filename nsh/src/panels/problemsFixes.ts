/**
 * A problem row's quick fix: the server's code actions for the problem's own
 * position, whatever file it is in, applied through the same commands the
 * editor's `code.showIntentions` uses (`lsp_code_actions`, then
 * `lsp_apply_code_action`, then `doc_snapshot` to re-read the buffer).
 *
 * The difference from that action is the document: it runs on the focused one,
 * while a Problems row names a file that may not be open. `lsp_code_actions`
 * takes a backend `DocId`, not a path, so the row's document is looked up
 * among the open tabs first (`doc_open` answers a path that is already open
 * with the same handle, but the tab list is the cheaper source of truth and
 * its text is the one the editor is showing); a file no tab holds is opened
 * with `doc_open` and released after the fix applies, as `EditorArea`'s
 * `openFile` holds the buffers it shows.
 *
 * What applying leaves behind on a non-focused tab: the buffer's text and
 * version, refreshed from `doc_snapshot`, so a later focus or save diffs
 * against what the backend holds, and the tab marked dirty. The focused
 * document is refreshed exactly as `code.showIntentions` does, so the edit
 * shows in the editor at once.
 */

import { Clipboard } from "nsh";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { pickOne } from "../ui/pickOne";
import { backendTextUpdated, editorRef, openDocument, setOpenDocument } from "../editor/EditorArea";
import { openDocuments, type DocumentInfo } from "../editor/tabs";
import { problemLocation, problemText, type Diagnostic } from "./problemsFilters";

type CodeAction = {
  title: string;
  kind: string | null;
  disabledReason: string | null;
  isPreferred: boolean;
} & Record<string, unknown>;

type DocSnapshot = { text: string; version: number };

/** `lsp_code_actions` names a document by its backend handle, never its path. */
async function documentFor(path: string): Promise<DocumentInfo> {
  const open = openDocuments().find((d) => d.path === path);
  if (open) return open;
  return call(invoke<DocumentInfo>("doc_open", { path }));
}

/** Puts a refreshed buffer back where its tab shows it, as the editor surface does. */
function refreshTab(doc: DocumentInfo, fresh: DocSnapshot) {
  const current = openDocuments().find((d) => d.id === doc.id);
  if (!current) return;
  setOpenDocument({ ...current, text: fresh.text, version: fresh.version, dirty: true });
  if (openDocument()?.id === doc.id) backendTextUpdated(fresh.text);
}

/**
 * Pushes an open tab's live text into the backend buffer, as the editor
 * surface's code actions do: the server answers the backend, and without this
 * push the apply below discards the tab's unsaved typing.
 */
async function syncLiveText(doc: DocumentInfo): Promise<void> {
  const editor = editorRef();
  const text = openDocument()?.id === doc.id && editor ? await editor.value() : doc.text;
  const snap = await call(invoke<DocSnapshot>("doc_snapshot", { doc: doc.id }));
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
 * Lists the server's actions for a problem and applies the one picked.
 *
 * A problem that is not on a word boundary can get no action from a caret at
 * its start column; the reference asks the actions of the range the diagnostic
 * covers, so the same range is passed here.
 */
export async function quickFix(path: string, d: Diagnostic): Promise<void> {
  let doc: DocumentInfo;
  try {
    doc = await documentFor(path);
  } catch {
    return void notify({ kind: "error", text: `${path.split("/").pop() ?? path} could not be opened` });
  }
  const wasOpen = openDocuments().some((t) => t.id === doc.id);
  const range = { start: d.range.start, end: d.range.end };
  let actions: CodeAction[];
  try {
    // A tab already open may hold unsaved typing; the server must see it, or
    // its answer and apply run against stale text.
    if (wasOpen) await syncLiveText(doc);
    // The wire takes a sequence here; null is rejected (`only: invalid
    // type: null, expected a sequence`), and an empty one means every kind.
    actions = await call(invoke<CodeAction[]>("lsp_code_actions", { doc: doc.id, range, only: [] }));
  } catch {
    if (!wasOpen) void call(invoke<null>("doc_close", { doc: doc.id })).catch(() => {});
    return void notify({ kind: "error", text: "The server could not be asked for fixes" });
  }
  const usable = actions.filter((a) => !a.disabledReason);
  if (!usable.length) {
    if (!wasOpen) void call(invoke<null>("doc_close", { doc: doc.id })).catch(() => {});
    return void notify({ kind: "info", text: "No quick fixes for this problem" });
  }
  const picked = await pickOne<CodeAction>({
    title: "Quick Fixes",
    items: usable.map((a) => ({ key: a.title, label: a.title, detail: a.kind ?? undefined, value: a })),
    empty: "No quick fixes for this problem",
  });
  if (!picked) {
    if (!wasOpen) void call(invoke<null>("doc_close", { doc: doc.id })).catch(() => {});
    return;
  }
  try {
    await call(invoke("lsp_apply_code_action", { doc: doc.id, action: picked }));
  } catch {
    if (!wasOpen) void call(invoke<null>("doc_close", { doc: doc.id })).catch(() => {});
    return void notify({ kind: "error", text: "The server could not apply that action" });
  }
  try {
    refreshTab(doc, await call(invoke<DocSnapshot>("doc_snapshot", { doc: doc.id })));
  } catch {
    // The edit is in the backend buffer; only this shell's tab is behind now.
  }
  if (!wasOpen) void call(invoke<null>("doc_close", { doc: doc.id })).catch(() => {});
  notify({ kind: "info", text: `Applied: ${picked.title}` });
}

/** Copies the problem's description, as the reference's menu does. */
export function copyProblem(path: string, d: Diagnostic): void {
  void Clipboard.writeText(problemText(d));
}

/** Copies the problem's text with its location, as IDEs paste it into reports. */
export function copyProblemWithLocation(path: string, d: Diagnostic): void {
  void Clipboard.writeText(`${problemLocation(path, d)}\n${problemText(d)}`);
}
