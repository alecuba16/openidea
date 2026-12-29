/**
 * The editor's gutter and overview ruler marks, the native decorations the
 * reference draws with its own editor: a breakpoint's dot beside its line
 * (`EditorDecoration::gutter`) and a problem's stripe on the right edge
 * (`EditorDecoration::overview_ruler`).
 *
 * The reference marks no caret line on its ruler (its editor draws none), so
 * none is invented here either.
 */
import type { Accessor } from "nsh";
import type { EditorDecoration, EditorDiagnostic } from "nsh/base";
import { breakpointsOf, type BreakpointEntry, type BreakpointMap } from "../panels/breakpoints";

/** A range covering line `line` alone, 0-based as the editor's lines are. */
function lineRange(line: number) {
  return { start: { line, column: 0 }, end: { line: line + 1, column: 0 } };
}

/**
 * One breakpoint as a gutter mark: a bar the decorations strip's width on its
 * line. A disabled breakpoint is faded rather than solid, as IDEA's hollow
 * dot is the weaker mark of the two.
 */
export function breakpointDecoration(b: BreakpointEntry): EditorDecoration {
  return {
    range: lineRange(b.line),
    gutter: {
      class: b.enabled ? "bg-danger" : "opacity-30 bg-danger",
    },
  };
}

/** The map's own breakpoints for `path`, one gutter decoration each, by line. */
export function breakpointDecorations(map: BreakpointMap, path: string): EditorDecoration[] {
  return breakpointsOf(map, path).map(breakpointDecoration);
}

/**
 * One problem as an overview ruler mark: the range's rows on the center lane,
 * error red and warning amber, the colours IDEA's error stripes take.
 */
export function diagnosticDecoration(d: EditorDiagnostic): EditorDecoration {
  const error = (d.severity ?? "error") === "error";
  return {
    range: d.range,
    overviewRuler: {
      lane: "center",
      class: error ? "bg-danger" : "bg-warning",
    },
  };
}

/** The file's problems, one ruler mark each, worst first as `fileDiagnostics` sorts them. */
export function diagnosticDecorations(list: readonly EditorDiagnostic[]): EditorDecoration[] {
  return list.map(diagnosticDecoration);
}

/**
 * The marks of one document, as the `decorations` prop takes them: the
 * breakpoints' gutter dots and the problems' ruler stripes. An accessor, so
 * the caller re-reads it while its own accessors change.
 */
export function surfaceDecorations(options: {
  breakpoints: Accessor<BreakpointMap>;
  path: Accessor<string>;
  diagnostics: Accessor<readonly EditorDiagnostic[]>;
}): Accessor<EditorDecoration[]> {
  return () => [
    ...breakpointDecorations(options.breakpoints(), options.path()),
    ...diagnosticDecorations(options.diagnostics()),
  ];
}
