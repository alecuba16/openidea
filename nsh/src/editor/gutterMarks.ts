/**
 * The editor's gutter and overview ruler marks, the native decorations the
 * reference draws with its own editor: a breakpoint's dot beside its line
 * (`EditorDecoration::gutter`) and a problem's stripe on the right edge
 * (`EditorDecoration::overview_ruler`).
 *
 * The reference marks no caret line on its ruler (its editor draws none), so
 * none is invented here either.
 */
import { token, type Accessor } from "nsh";
import type { EditorDecoration, EditorDiagnostic } from "nsh/base";
import { breakpointsOf, type BreakpointEntry, type BreakpointMap } from "../panels/breakpoints";
import { lineState, type LineCoverage } from "../panels/coverage";

/** The theme class each line state takes, as the reference's `COLOR` map. */
const COVERAGE_CLASS = {
  covered: "bg-coverage-covered",
  partial: "bg-coverage-partial",
  uncovered: "bg-coverage-uncovered",
} as const;

/** A range covering line `line` alone, 0-based as the editor's lines are. */
function lineRange(line: number) {
  return { start: { line, column: 0 }, end: { line: line + 1, column: 0 } };
}

/**
 * One breakpoint as a gutter mark: the reference's dot beside its line
 * (editor.module.css `.bp::before`: 1em, radius 50%, `--danger`, centred on
 * the line), a disabled one the same hollow circle IDEA draws (transparent
 * fill, 1.5px `--danger` ring) rather than a faded solid one.
 */
export function breakpointDecoration(b: BreakpointEntry): EditorDecoration {
  return {
    range: lineRange(b.line),
    gutter: {
      class: b.enabled ? "bg-danger" : null,
      style: {
        width: 13,
        height: 13,
        borderRadius: 6.5,
        marginTop: 3.5,
        ...(b.enabled ? {} : { borderWidth: 1.5, borderColor: token("danger") }),
      },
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
 * One covered line as a gutter stripe: green covered, yellow when only some
 * branches were taken, red not covered, the reference's `lineState` colours.
 */
export function coverageLineDecoration(l: LineCoverage): EditorDecoration {
  return {
    range: lineRange(l.line),
    gutter: { class: COVERAGE_CLASS[lineState(l)] },
  };
}

/** The file's lines, one gutter stripe each, as the reference's `coverageMarkers` RangeSet. */
export function coverageDecorations(file: { lines: readonly LineCoverage[] } | null): EditorDecoration[] {
  return (file?.lines ?? []).map(coverageLineDecoration);
}

/**
 * The marks of one document, as the `decorations` prop takes them: the
 * breakpoints' gutter dots, the problems' ruler stripes and the coverage
 * stripes. An accessor, so the caller re-reads it while its own accessors change.
 */
export function surfaceDecorations(options: {
  breakpoints: Accessor<BreakpointMap>;
  path: Accessor<string>;
  diagnostics: Accessor<readonly EditorDiagnostic[]>;
  coverage?: Accessor<{ lines: readonly LineCoverage[] } | null>;
}): Accessor<EditorDecoration[]> {
  return () => [
    ...breakpointDecorations(options.breakpoints(), options.path()),
    ...diagnosticDecorations(options.diagnostics()),
    ...(options.coverage ? coverageDecorations(options.coverage()) : []),
  ];
}
