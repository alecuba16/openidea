/**
 * Inlay hints for the open document, as empty-range label decorations: the
 * editor's own `label` of an `EditorDecoration`, documented for exactly this
 * ("inserted inline at an empty range without hiding any text"), is the
 * primitive that stands in for the dedicated `inlayHints` prop the reference's
 * CodeMirror editor has.
 *
 * `lsp_inlay_hints` takes no request id, so a stale answer is dropped by a
 * generation counter, the same way `lsp.ts` drops a hover the pointer left.
 */
import { signal } from "nsh";
import type { EditorDecoration } from "nsh/base";
import { call, invoke } from "../platform/ipc";

type Pos = { line: number; col: number };
type BackendHint = {
  position: Pos;
  label: string;
  kind: "type" | "parameter" | "other" | "closingLabel";
  paddingLeft: boolean;
  paddingRight: boolean;
};

/** The hints of the focused document, as decorations; empty when none or the request failed. */
export const inlayDecorations = signal<EditorDecoration[]>([]);

/** Later asks drop earlier answers: the document switched or saved again in between. */
let generation = 0;

/**
 * Maps a hint to its decoration: an empty range at the hint's position, the
 * label framed by the server's paddings, muted as hints read (the reference's
 * own hints are grey on the code's colour).
 */
export function toInlayDecoration(hint: BackendHint): EditorDecoration {
  const pos = { line: hint.position.line, column: hint.position.col };
  const pad = (edge: boolean) => (edge ? " " : "");
  return {
    range: { start: pos, end: pos },
    label: `${pad(hint.paddingLeft)}${hint.label}${pad(hint.paddingRight)}`,
    labelClass: "text-fg-secondary",
  };
}

/** The last line's number a text has, as the range `lsp_inlay_hints` wants its end. */
function lastLine(text: string): number {
  let count = 0;
  for (let i = 0; i < text.length; i++) if (text.charCodeAt(i) === 10) count += 1;
  return count;
}

/**
 * Asks the server for the hints of `doc` and shows them.
 *
 * The range covers the whole document: one ask per refresh is the cheap way
 * for an editor whose decorations are set as one list, and between refreshes
 * the editor itself carries the decorations through edits.
 */
export async function refreshInlayHints(doc: { id: number; text: string }): Promise<void> {
  const current = ++generation;
  try {
    const range = {
      start: { line: 0, col: 0 },
      end: { line: lastLine(doc.text), col: 0 },
    };
    const hints = await call(invoke<BackendHint[]>("lsp_inlay_hints", { doc: doc.id, range }));
    if (current !== generation) return;
    inlayDecorations.set(hints.map(toInlayDecoration));
  } catch {
    if (current !== generation) return;
    inlayDecorations.set([]);
  }
}

/** Drops the hints of a document that closed or lost focus, so none leak into the next one. */
export function clearInlayHints() {
  generation += 1;
  inlayDecorations.set([]);
}
