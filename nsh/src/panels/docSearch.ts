/**
 * Literal, case-insensitive search over the documentation's rendered lines,
 * ported from the reference's `src/editor/lsp/docSearch.ts`. The reference
 * walks the DOM and wraps matches in `mark`s; this shell renders lines, so
 * a match is plain offsets a view can split its text by. The rules stay the
 * reference's: the query is a literal (escaped before it becomes a RegExp),
 * matches do not overlap, and one logical match spanning several lines has
 * several fragments, as the reference's had several marks.
 */

/** One fragment of a match: the part on one line. */
export interface DocSearchFragment {
  line: number;
  start: number;
  end: number;
}

/** One logical match: its fragments, one per line it spans. */
export type DocSearchMatch = DocSearchFragment[];

const REGEXP_CHAR = /[.*+?^${}()|[\]\\]/g;

/** Every non-overlapping match of `query` in `lines`, reading order. */
export function findDocMatches(lines: readonly string[], query: string): DocSearchMatch[] {
  if (!query) return [];
  const starts: number[] = [];
  let joined = "";
  for (const line of lines) {
    starts.push(joined.length);
    joined += `${line}\n`;
  }
  const pattern = new RegExp(query.replace(REGEXP_CHAR, "\\$&"), "giu");
  const matches: DocSearchMatch[] = [];
  for (let found = pattern.exec(joined); found; found = pattern.exec(joined)) {
    const from = found.index;
    const to = from + found[0].length;
    const fragments: DocSearchFragment[] = [];
    for (let i = 0; i < starts.length && starts[i]! < to; i++) {
      // Line `i`'s text runs from `starts[i]` to before its newline.
      const start = starts[i]!;
      const end = start + lines[i]!.length;
      const lo = Math.max(from, start);
      const hi = Math.min(to, end);
      if (hi > lo) fragments.push({ line: i, start: lo - start, end: hi - start });
    }
    if (fragments.length) matches.push(fragments);
  }
  return matches;
}

/** The match to show after Next (+1) / Previous (-1), wrapping as the reference's `goToMatch` does. */
export function stepMatch(active: number, count: number, delta: -1 | 1): number {
  if (count <= 0) return -1;
  return (active + delta + count) % count;
}

/** The fragments of `line`, each with the index of the match it belongs to. */
export function fragmentsOnLine(
  matches: readonly DocSearchMatch[],
  line: number,
): { match: number; start: number; end: number }[] {
  const out: { match: number; start: number; end: number }[] = [];
  for (let m = 0; m < matches.length; m++) {
    for (const fragment of matches[m]!) {
      if (fragment.line === line) out.push({ match: m, start: fragment.start, end: fragment.end });
    }
  }
  return out;
}
