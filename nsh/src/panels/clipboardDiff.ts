/**
 * The Compare window's clipboard comparison: the file (or the editor's
 * selection) against the clipboard's plain text, as the reference's
 * `clipboardDiffData` shapes it. The wire's `vcs_diff_hunks(oldText, newText)`
 * diffs two arbitrary texts with no revision, so the clipboard tab needs no
 * git object: this module carries only the naming and the read of the two
 * sides, the panel draws the rows `diffRows` lays out.
 */
import { Clipboard } from "nsh";
import { call, invoke } from "../platform/ipc";
import { openDocument } from "../editor/EditorArea";

/** The clipboard side's label, the reference's own. */
export const CLIPBOARD_LABEL = "From Clipboard";

/**
 * The tab's title, as the reference's `clipboardDiffData` reads: the file's
 * base name, and the selection's when one is the compared side.
 */
export function clipboardTitle(path: string, selection: string | null): string {
  const file = path.split("/").pop() ?? path;
  return selection !== null ? `Clipboard ↔ ${file} (selection)` : `Clipboard ↔ ${file}`;
}

/** The right side's label: the selection's file, else the file's own name. */
export function clipboardRightLabel(path: string, selection: string | null): string {
  const file = path.split("/").pop() ?? path;
  return selection !== null ? `Selection from ${file}` : file;
}

/** The file to compare, as the reference's `contextPath` resolves it: the
 * action's argument, else the editor's own file. */
export function clipboardComparePath(arg?: unknown): string | null {
  if (typeof arg === "string") return arg;
  if (arg && typeof arg === "object" && typeof (arg as { path?: unknown }).path === "string")
    return (arg as { path: string }).path;
  return openDocument()?.path ?? null;
}

/**
 * The file's text to compare against the clipboard: the open buffer when the
 * file is open, so an unsaved edit shows, else what the file reader returns.
 */
export async function clipboardFileText(path: string): Promise<string> {
  const doc = openDocument();
  if (doc && doc.path === path) return doc.text;
  return call(invoke<string>("fs_read_text", { path }));
}

/**
 * Reads the clipboard's plain text, as the reference's
 * `readClipboardPlainText` does. The error is the caller's to report.
 */
export async function readClipboardText(): Promise<string> {
  return Clipboard.readText();
}

/** Both sides of the clipboard comparison, or the reason it cannot run. */
export type ClipboardComparison =
  | { kind: "ok"; path: string; selection: string | null; clipboard: string; fileText: string; title: string }
  | { kind: "noFile" }
  | { kind: "noClipboard" };

/**
 * Gathers the clipboard comparison: the file to compare (the editor's own when
 * one is open, else the Project tree's selected row), the clipboard's text,
 * and the editor selection the reference takes as the file side when one
 * stands. The texts themselves are loaded by the tab once it is open.
 */
export async function gatherClipboardComparison(arg?: unknown): Promise<ClipboardComparison> {
  const path = clipboardComparePath(arg);
  if (!path) return { kind: "noFile" };
  let clipboard: string;
  try {
    clipboard = await readClipboardText();
  } catch {
    return { kind: "noClipboard" };
  }
  const selection = await clipboardSelection(path);
  return { kind: "ok", path, selection, clipboard, fileText: "", title: clipboardTitle(path, selection) };
}

/**
 * The editor's selection of `path` when one stands, as the reference's
 * `diff.compareWithClipboard` takes it, or null. Imported lazily so this
 * module stays loadable without the editor area's full state.
 */
async function clipboardSelection(path: string): Promise<string | null> {
  const { editorRef } = await import("../editor/EditorArea");
  const editor = editorRef();
  const doc = openDocument();
  if (!editor || !doc || doc.path !== path) return null;
  const selections = await editor.selections();
  const primary = selections[selections.length - 1];
  if (!primary) return null;
  const from = await editor.positionToOffset(primary.anchor);
  const to = await editor.positionToOffset(primary.head);
  const start = Math.min(from, to);
  const end = Math.max(from, to);
  return end - start > 0 ? doc.text.slice(start, end) : null;
}
