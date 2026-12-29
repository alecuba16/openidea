/**
 * The Code › Folding › "Expand to Level N" / "Expand All to Level N" entries,
 * the reference's `code.expandToLevel1-5` / `code.expandAllToLevel1-5`
 * (`src/editor/core/actions.ts`). The whole foldable tree comes from the
 * backend's `doc_folding`; the target folded set is computed in
 * `../editor/foldLevels` and applied with `setFolds`.
 */
import { registerActions, type Action } from "../platform/actions";
import { call, invoke } from "../platform/ipc";
import { foldsAfterExpandToLevel, type FoldRange } from "../editor/foldLevels";

/** `doc_folding` answers `FoldRange` with the wire's snake_case keys. */
type WireFoldRange = { start_line: number; end_line: number };

/**
 * Runs one expand-to-level over the open buffer, as the reference's
 * `foldLevel(v, level, all)` does: the live text reaches the backend first so
 * `doc_folding` answers the folds of what the editor shows.
 */
async function expandToLevel(level: number, all: boolean): Promise<void> {
  // The editor module loads lazily, the pattern `tasks.ts` uses, so a menu
  // registration pulls no editor state at module init.
  const { caretPosition, editorRef, openDocument } = await import("../editor/EditorArea");
  const editor = editorRef();
  const doc = openDocument();
  if (!editor || !doc) return;
  const live = await editor.value();
  const snap = await call(invoke<{ text: string; version: number }>("doc_snapshot", { doc: doc.id }));
  if (snap.text !== live) {
    await call(
      invoke<number>("doc_edit", {
        doc: doc.id,
        baseVersion: snap.version,
        changes: { changes: [{ from: 0, to: snap.text.length, insert: live }] },
      }),
    );
  }
  const wire = await call(invoke<WireFoldRange[]>("doc_folding", { doc: doc.id }));
  const tree: FoldRange[] = wire.map((f) => ({ startLine: f.start_line, endLine: f.end_line }));
  const folded = await editor.folds();
  const { line } = await caretPosition();
  editor.setFolds(foldsAfterExpandToLevel(folded, tree, level, all, line));
}

/** Folding › Expand to Level / Expand All to Level (titles kept literal for the text catalog). */
const FOLDING_LEVELS: Array<[number, string, string]> = [
  [1, "Expand to Level 1", "Expand All to Level 1"],
  [2, "Expand to Level 2", "Expand All to Level 2"],
  [3, "Expand to Level 3", "Expand All to Level 3"],
  [4, "Expand to Level 4", "Expand All to Level 4"],
  [5, "Expand to Level 5", "Expand All to Level 5"],
];

export const FOLDING_LEVEL_ACTIONS: Action[] = FOLDING_LEVELS.flatMap(([level, one, allTitle]) => [
  {
    id: `code.expandToLevel${level}`,
    title: one,
    run: () => expandToLevel(level, false),
  },
  {
    id: `code.expandAllToLevel${level}`,
    title: allTitle,
    run: () => expandToLevel(level, true),
  },
]);

export function registerFoldingActions(): () => void {
  return registerActions(FOLDING_LEVEL_ACTIONS);
}
