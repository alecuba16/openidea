/**
 * The size of one editor selection, for the status bar's position widget: the
 * selected UTF-16 units and the line breaks the range covers, measured on the
 * document's text the way the editor reports offsets.
 */

export type Position = { line: number; column: number };

/** The selected UTF-16 units and the line breaks in them, either drag direction. */
export function selectionSize(text: string, anchor: Position, head: Position): { selected: number; breaks?: number } {
  const forward = anchor.line < head.line || (anchor.line === head.line && anchor.column <= head.column);
  const from = forward ? anchor : head;
  const to = forward ? head : anchor;
  if (from.line === to.line) return { selected: to.column - from.column };
  const lines = text.split("\n");
  let selected = (lines[from.line]?.length ?? 0) - from.column;
  let breaks = 0;
  for (let line = from.line + 1; line <= to.line; line += 1) {
    selected += 1 + (line < to.line ? (lines[line]?.length ?? 0) : to.column);
    breaks += 1;
  }
  return { selected, breaks };
}
