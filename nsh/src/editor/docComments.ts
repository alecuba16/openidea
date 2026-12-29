/**
 * The doc-comment folds behind "Collapse Doc Comments" / "Expand Doc
 * Comments" (the reference's `code.collapseDocComments` /
 * `code.expandDocComments` over `docCommentFolds` in
 * `src/editor/core/model/document.ts`): every comment-kind fold of the
 * backend's list minus the file-header comment.
 */
import type { FoldRange } from "./foldLevels";

/** A fold of `doc_folding`, lines 0-based as the editor's folds are. */
export type KindedFoldRange = {
  startLine: number;
  endLine: number;
  kind: "region" | "comment" | "imports" | "compact";
};

/** A fold without its kind, the shape of the editor's folds. */
export type { FoldRange };

/** The comment tokens of the open document's language (`languages` answers these). */
export type CommentTokens = { line: string | null; block: readonly [string, string] | null };

const same = (a: FoldRange, b: FoldRange) => a.startLine === b.startLine && a.endLine === b.endLine;

/** 1-based number of the first line that is neither blank nor a shebang; 0 when there is none. */
function firstCodeLine(lines: readonly string[]): number {
  for (let n = 0; n < lines.length; n++) {
    const t = lines[n]!.trim();
    if (t && !t.startsWith("#!")) return n + 1;
  }
  return 0;
}

/**
 * Whether a comment fold starting on `foldLine` (0-based) is the file header:
 * at or before the first code line and opening with a comment token, as the
 * reference's `isFileHeaderFold` decides. A docstring opening with quotes is
 * documentation even at the top. Approximation: the fold's line, not the
 * comment node's exact offset, decides.
 */
function isHeaderComment(foldLine: number, firstCode: number, line: string, tokens: CommentTokens): boolean {
  if (firstCode === 0 || foldLine + 1 > firstCode) return false;
  const text = line.trimStart();
  if (tokens.line && text.startsWith(tokens.line)) return true;
  if (tokens.block && text.startsWith(tokens.block[0])) return true;
  return false;
}

/** The documentation comment folds: every comment-kind fold but the file header. */
export function docCommentFolds(
  folds: readonly KindedFoldRange[],
  lines: readonly string[],
  tokens: CommentTokens,
): FoldRange[] {
  const firstCode = firstCodeLine(lines);
  return folds
    .filter((f) => f.kind === "comment")
    .filter((f) => !isHeaderComment(f.startLine, firstCode, lines[f.startLine] ?? "", tokens))
    .map(({ startLine, endLine }) => ({ startLine, endLine }));
}

/**
 * The folded set after "Collapse Doc Comments" (`collapse`) or "Expand Doc
 * Comments": every doc comment of `doc` folded or unfolded, the rest of
 * `folded` kept, as the reference's `foldRegions` over `docCommentFolds`.
 */
export function foldsAfterDocCommentFold(
  folded: readonly FoldRange[],
  doc: readonly FoldRange[],
  collapse: boolean,
): FoldRange[] {
  if (collapse) {
    // `doc` may carry the wire's kind; the editor's folds are plain line ranges.
    const add = doc.map(({ startLine, endLine }) => ({ startLine, endLine }));
    const keep = folded.filter((f) => !doc.some((d) => same(d, f)));
    return [...add, ...keep].sort((a, b) => a.startLine - b.startLine || a.endLine - b.endLine);
  }
  return folded.filter((f) => !doc.some((d) => same(d, f)));
}
