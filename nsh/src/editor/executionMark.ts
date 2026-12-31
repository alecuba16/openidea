/**
 * The execution point in the editor, ported from the reference's
 * `src/features/debugger/editor/execution.ts`: the suspended frame's line
 * drawn as the yellow gutter mark those editors put beside it, its row
 * painted with the debug line ink (`Decoration.line`'s `execLine`, whose
 * `--openidea-line-bg` is `--bg-debug-line`). The reference also draws
 * inline values after the line's identifiers; those need its syntax tree,
 * which this shell's editor does not expose, so they are named as left
 * out in the panel's header.
 */
import type { EditorDecoration } from "nsh/base";

/** One mark on the suspended line, as the reference's `arrowMarkers` puts its arrow there. */
export function executionDecoration(line: number): EditorDecoration {
  return {
    range: { start: { line, column: 0 }, end: { line: line + 1, column: 0 } },
    lineClass: "bg-debug-line",
    gutter: { class: "bg-warning" },
  };
}
