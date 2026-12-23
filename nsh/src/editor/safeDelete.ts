/**
 * Safe Delete's pure parts, ported from the reference's
 * `editor/refactor/safeDelete.ts`: the range a declaration's deletion takes
 * (whole lines, the comments attached above, the trailing blank line), the
 * outline item at the caret and the references its deletion would break.
 * The document is a plain string and every offset is a UTF-16 code unit, as
 * the editor's text is.
 */
import type { OutlineItem, Pos, Range } from "../panels/structureView";

export interface CommentSyntax {
  line: string | null;
  block: [string, string] | null;
}

const C_LIKE: CommentSyntax = { line: "//", block: ["/*", "*/"] };

/** Annotation / attribute / decorator lines that belong to the next declaration. */
const ANNOTATION = /^(@[A-Za-z_][\w.]*|#\[)/;

/** Kinds a file or package declares for everything in it, not one thing to delete. */
export const UNDELETABLE = new Set(["file", "package", "namespace"]);

/** One reference `lsp_references` answers, only the fields the decision needs. */
export type UsageLocation = { path: string; range: Range };

const comparePos = (a: Pos, b: Pos): number => a.line - b.line || a.col - b.col;

type Line = { from: number; to: number; text: string };

function linesOf(text: string): Line[] {
  const out: Line[] = [];
  let from = 0;
  for (const piece of text.split("\n")) {
    out.push({ from, to: from + piece.length, text: piece });
    from += piece.length + 1;
  }
  return out;
}

/** The index of the line containing `offset`; the last line past its end. */
function lineAt(lines: readonly Line[], offset: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (lines[mid]!.from <= offset) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/**
 * The text to remove for a declaration spanning `from..to`: whole lines, plus
 * the doc comments / annotations directly above it and the trailing blank
 * line (or the blank line above it when nothing follows in its block). Null
 * when the declaration shares its line with other code (e.g. `int a, b;`).
 */
export function deletionRange(
  text: string,
  from: number,
  to: number,
  comments?: CommentSyntax,
): { from: number; to: number } | null {
  const syntax = comments ?? C_LIKE;
  const lines = linesOf(text);
  const first = lineAt(lines, from);
  const last = lineAt(lines, Math.max(from, to));
  if (text.slice(lines[first]!.from, from).trim()) return null;
  const rest = text.slice(to, lines[last]!.to).trim();
  const restOk =
    !rest ||
    /^[;,]$/.test(rest) ||
    (!!syntax.line &&
      (rest.startsWith(syntax.line) ||
        (/^[;,]\s*/.test(rest) && rest.replace(/^[;,]\s*/, "").startsWith(syntax.line))));
  if (!restOk) return null;

  // Attached comments and annotations above (no blank line in between).
  let startLine = first;
  const block = syntax.block;
  for (let i = first - 1; i >= 0; i--) {
    const trimmed = lines[i]!.text.trim();
    if (!trimmed) break;
    if (block && trimmed.endsWith(block[1])) {
      let open = i;
      while (open >= 0 && !lines[open]!.text.includes(block[0])) open--;
      if (open < 0 || lines[open]!.text.trim().indexOf(block[0]) !== 0) break;
      startLine = open;
      i = open;
      continue;
    }
    if ((syntax.line && trimmed.startsWith(syntax.line)) || ANNOTATION.test(trimmed)) {
      startLine = i;
      continue;
    }
    break;
  }

  let start = lines[startLine]!.from;
  let end = lines[last]!.to;
  const blank = (i: number) => i >= 0 && i < lines.length && !lines[i]!.text.trim();
  if (last < lines.length - 1) {
    end = lines[last]!.to + 1;
    const next = last + 1;
    if (blank(next) && next < lines.length - 1) end = lines[next]!.to + 1;
    else if (blank(next)) end = lines[next]!.to;
    else if (blank(startLine - 1) && /^[}\])]|^end\b/.test(lines[next]!.text.trim()))
      start = lines[startLine - 1]!.from;
  } else if (startLine > 0) {
    // Last line: take the line break before it (and a blank line above).
    start = lines[blank(startLine - 1) && startLine > 1 ? startLine - 2 : startLine - 1]!.to;
  }
  return { from: start, to: end };
}

const rangeContains = (range: Range, pos: Pos): boolean =>
  comparePos(pos, range.start) >= 0 && comparePos(pos, range.end) <= 0;

/** Innermost outline item whose name range contains `pos`. */
export function outlineItemAt(items: readonly OutlineItem[], pos: Pos): OutlineItem | null {
  for (const item of items) {
    if (!rangeContains(item.range, pos)) continue;
    const inner = outlineItemAt(item.children, pos);
    if (inner) return inner;
    if (rangeContains(item.selection_range, pos)) return item;
  }
  return null;
}

/** The references outside `range` in `path`: the ones deleting it would break. */
export function usagesOutside(locations: readonly UsageLocation[], path: string, range: Range): UsageLocation[] {
  return locations.filter(
    (l) => l.path !== path || comparePos(l.range.start, range.start) < 0 || comparePos(l.range.start, range.end) > 0,
  );
}
