/**
 * In-Editor Results: the outcome of each statement of a console run, shown
 * inside the SQL editor under the statement that produced it, ported from
 * the reference's `In-Editor Results` (`src/features/database/console.tsx`'s
 * `cm-openidea-db-inline` widgets over its `inline` tabs,
 * `store.ts:3116-3192`, the `db.toggleInEditorResults` action of
 * `index.ts:638-647`, default off as `settings/model/schema.ts:308` has it).
 *
 * The reference draws an interactive grid per result through a CodeMirror
 * block widget; the shell's editor has no widget slot, but its
 * `EditorDecoration.label` at an empty range inserts text inline under a
 * statement (the primitive `inlayHints.ts` already uses for hints), so that
 * is what this port draws: IDEA's own summary line of the outcome, the same
 * "2 rows retrieved starting from 1 in …" the Output log carries, where the
 * reference's widget sits. The grid itself stays in the result tabs: this
 * port's label is the summary, so a run keeps opening its tabs as before,
 * which the reference's never did (its widget was the grid).
 *
 * Placement follows the reference's `inlineField`: a run's outcomes replace
 * the console's earlier ones, and editing the document re-anchors each one
 * to the statement of its own text (`db_statements` splits the document as
 * the run split the query), so a result whose statement is gone drops, as the
 * reference's anchors mapped through a change drop a deleted statement's
 * result.
 */
import { effect, signal } from "nsh";
import type { EditorDecoration } from "nsh/base";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { focusedDocument } from "../editor/tabs";

type SqlStatement = { from: number; to: number; text: string };

/** One statement's outcome to show under it: the run's summary line. */
type InlineResult = {
  /** The statement's own text, as the run sent it. */
  statement: string;
  /** IDEA's summary of the outcome, as the log's own result line reads. */
  text: string;
  /** The console document's path. */
  path: string;
};

/** The runs' in-editor results, as the reference's `inline` tabs. */
const inline = signal<readonly InlineResult[]>([]);

/** Whether results show in the editor, as the reference's setting. */
const inEditor = signal(false);

/** The data source each console's last run used, for the document's split. */
const consoleIds: Record<string, string> = {};

export function inEditorResults(): boolean {
  return inEditor();
}

export function setInEditorResults(on: boolean): void {
  inEditor.set(on);
}

/**
 * Records a run's outcomes as the console's in-editor results, as the
 * reference's `publish` places its `inline` tabs: they replace the console's
 * earlier ones, keeping each outcome's own summary line.
 */
export function showInlineResults(path: string, id: string, outcomes: { statement: string; text: string }[]): void {
  consoleIds[path] = id;
  inline.update((all) => [...all.filter((r) => r.path !== path), ...outcomes.map((o) => ({ ...o, path }))]);
}

/** The decorations of the focused document, empty unless it is the console with results. */
export const inlineDecorations = signal<EditorDecoration[]>([]);

function lineCol(text: string, offset: number): { line: number; col: number } {
  let line = 0;
  let col = 0;
  for (let i = 0; i < offset && i < text.length; i++) {
    if (text.charCodeAt(i) === 10) {
      line += 1;
      col = 0;
    } else col += 1;
  }
  return { line, col };
}

/**
 * Places the results the document still carries, as the reference's
 * decorations under `doc.lineAt(a.to).to`: each outcome under the last line
 * of the first statement of its own text, claimed in order, and an outcome
 * whose statement is no longer in the document drops.
 */
export function placeInline(
  statements: readonly SqlStatement[],
  results: readonly { statement: string; text: string }[],
  text: string,
): EditorDecoration[] {
  const claimed = new Set<number>();
  const out: EditorDecoration[] = [];
  for (const r of results) {
    const at = statements.findIndex((s, i) => !claimed.has(i) && s.text === r.statement);
    if (at < 0) continue;
    claimed.add(at);
    const st = statements[at]!;
    const end = lineCol(text, Math.min(st.to, text.length));
    const pos = end.col === 0 && st.to > st.from ? lineCol(text, Math.min(st.to, text.length) - 1) : end;
    out.push({
      range: { start: { line: pos.line, column: pos.col }, end: { line: pos.line, column: pos.col } },
      label: r.text,
      labelClass: "text-fg-secondary",
    });
  }
  return out;
}

/** Later re-anchors drop earlier answers: the document moved again in between. */
let generation = 0;

/**
 * Follows the focused document, as the reference's per-console decorations
 * draw only in that console's editor: the console with results shows them
 * (re-anchored to the document's own statements, so edits move them), any
 * other focus draws nothing and keeps them.
 */
effect(() => {
  const doc = focusedDocument();
  const mine = doc ? inline().filter((r) => r.path === doc.path) : [];
  if (!doc || !mine.length || !inEditor()) {
    generation += 1;
    inlineDecorations.set([]);
    return;
  }
  const current = ++generation;
  const { path, text } = doc;
  void (async () => {
    let statements: SqlStatement[] = [];
    try {
      statements = await call(
        invoke<SqlStatement[]>("db_statements", {
          id: consoleIds[path] ?? null,
          text,
          from: 0,
          to: text.length,
          request: nextRequestId(),
        }),
      );
    } catch {
      statements = [];
    }
    if (current !== generation) return;
    inlineDecorations.set(
      placeInline(
        statements,
        inline().filter((r) => r.path === path),
        text,
      ),
    );
  })();
});
