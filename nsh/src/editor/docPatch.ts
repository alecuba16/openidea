/**
 * The server-driven document patch: `docPatched` carries the backend's own
 * edits (a refactoring, a formatter, the property editor's argument write) as
 * `TextChange`s, in UTF-16 offsets over the text of `baseVersion`. The rules
 * are pure so a test proves them without a socket, as `tabs.ts`'s list work is.
 */
import type { DocumentInfo } from "./tabs";

/** `bindings.ts`' `TextChange`: replace `[from, to)` with `insert`, UTF-16 offsets into the base text. */
export type TextChange = { from: number; to: number; insert: string };

/** The wire's `docPatched` event. */
export type DocPatchedEvent = {
  doc: number;
  baseVersion: number;
  version: number;
  changes: TextChange[];
  workspaceEdit?: boolean;
};

/**
 * Applies ordered, non-overlapping changes, each against the base text. The
 * offsets are UTF-16 code units, which is how both the protocol and a JS
 * string count, so no conversion is involved.
 */
export function applyTextChanges(text: string, changes: TextChange[]): string {
  let out = "";
  let at = 0;
  for (const change of changes) {
    out += text.slice(at, change.from) + change.insert;
    at = change.to;
  }
  return out + text.slice(at);
}

/**
 * Decides a `docPatched` event for one open document: applied in place when
 * the view sits clean on the patch's base version, or re-read from the backend
 * when it does not (a dirty view may hold typing the patch was not made
 * against, since typing here marks dirty without moving the version), so the
 * buffer cannot diverge from what the server holds.
 */
export function patchDocument(
  doc: DocumentInfo,
  event: Pick<DocPatchedEvent, "baseVersion" | "version" | "changes">,
): { kind: "apply"; doc: DocumentInfo } | { kind: "reread" } {
  if (doc.version !== event.baseVersion) return { kind: "reread" };
  return {
    kind: "apply",
    doc: { ...doc, text: applyTextChanges(doc.text, event.changes), version: event.version, dirty: true },
  };
}
