/**
 * The execution point in the editor, ported from the reference's
 * `src/features/debugger/editor/execution.ts`: the suspended frame's line
 * drawn as the yellow gutter mark those editors put beside it. The reference
 * also highlights the line's background and draws inline values after its
 * identifiers; both need the reference's syntax tree, which this shell's
 * editor does not expose, so only the mark is ported and the rest is named
 * as left out in the panel's header.
 */
import type { EditorDecoration } from "nsh/base";

/** One mark on the suspended line, as the reference's `arrowMarkers` puts its arrow there. */
export function executionDecoration(line: number): EditorDecoration {
  return {
    range: { start: { line, column: 0 }, end: { line: line + 1, column: 0 } },
    gutter: { class: "bg-warning" },
  };
}
