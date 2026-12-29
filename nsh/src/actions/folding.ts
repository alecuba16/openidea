/**
 * The Code › Folding › "Expand to Level N" / "Expand All to Level N" entries,
 * the reference's `code.expandToLevel1-5` / `code.expandAllToLevel1-5`
 * (`src/editor/core/actions.ts`). The whole foldable tree comes from the
 * backend's `doc_folding`; the target folded set is computed in
 * `../editor/foldLevels` and applied with `setFolds`. The doc-comment entries
 * (`code.collapseDocComments` / `code.expandDocComments`) sit here too: the
 * comment-kind folds of the same list, the file header excluded, computed in
 * `../editor/docComments`.
 */
import { registerActions, type Action } from "../platform/actions";
import { call, invoke } from "../platform/ipc";
import { foldsAfterExpandToLevel, type FoldRange } from "../editor/foldLevels";
import {
  docCommentFolds,
  foldsAfterDocCommentFold,
  type CommentTokens,
  type KindedFoldRange,
} from "../editor/docComments";

/** `doc_folding` answers `FoldRange` with the wire's snake_case keys. */
type WireFoldRange = { start_line: number; end_line: number };

/** `doc_folding` with the kind, as the doc-comment entries need it. */
type WireKindedFoldRange = { start_line: number; end_line: number; kind: KindedFoldRange["kind"] };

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

type LanguageInfo = { id: string; lineComment: string | null; blockComment: [string, string] | null };

/** Fetched once; the language list is static while the app runs. */
let languageTokens: Promise<LanguageInfo[]> | null = null;

/** The open document's language's comment tokens; none when unknown, as the reference decides with none. */
async function commentTokens(language: string): Promise<CommentTokens> {
  languageTokens ??= call(invoke<LanguageInfo[]>("languages", {})).catch(() => {
    languageTokens = null;
    return [] as LanguageInfo[];
  });
  const info = (await languageTokens).find((l) => l.id === language);
  return info ? { line: info.lineComment, block: info.blockComment } : { line: null, block: null };
}

/**
 * Runs "Collapse Doc Comments" / "Expand Doc Comments", as the reference's
 * `foldDocComments` does: `doc_folding`'s comment-kind folds minus the file
 * header, folded or unfolded over the current folded set. The live text
 * reaches the backend first, and its lines carry the header rule.
 */
async function foldDocComments(collapse: boolean): Promise<void> {
  const { editorRef, openDocument } = await import("../editor/EditorArea");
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
  const wire = await call(invoke<WireKindedFoldRange[]>("doc_folding", { doc: doc.id }));
  const tree: KindedFoldRange[] = wire.map((f) => ({ startLine: f.start_line, endLine: f.end_line, kind: f.kind }));
  const tokens = await commentTokens(doc.language);
  const docFolds = docCommentFolds(tree, live.split("\n"), tokens);
  const folded = await editor.folds();
  editor.setFolds(foldsAfterDocCommentFold(folded, docFolds, collapse));
}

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

export const DOC_COMMENT_ACTIONS: Action[] = [
  { id: "code.collapseDocComments", title: "Collapse Doc Comments", run: () => foldDocComments(true) },
  { id: "code.expandDocComments", title: "Expand Doc Comments", run: () => foldDocComments(false) },
];

export function registerFoldingActions(): () => void {
  return registerActions([...FOLDING_LEVEL_ACTIONS, ...DOC_COMMENT_ACTIONS]);
}
