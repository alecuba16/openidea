/**
 * Outline-based navigation: Next / Previous Method, ported from the reference's
 * `editor/navigation/structureNav.ts`. The stops are the outline's methods and
 * types in document order, which `doc_outline` already answers for the
 * Structure window.
 */
import type { OutlineItem, Pos } from "../panels/structureView";

const METHODS = new Set(["function", "method", "constructor"]);
const TYPES = new Set(["class", "interface", "struct", "enum", "trait", "module", "namespace"]);

/** Navigation stops of Next / Previous Method: methods and types, in document order. */
export function methodStops(outline: readonly OutlineItem[]): Pos[] {
  const out: Pos[] = [];
  const walk = (items: readonly OutlineItem[]) => {
    for (const i of items) {
      if (METHODS.has(i.kind) || TYPES.has(i.kind)) out.push(i.selection_range.start);
      walk(i.children);
    }
  };
  walk(outline);
  const key = (p: Pos) => p.line * 1e6 + p.col;
  return [...new Map(out.map((p) => [key(p), p])).values()].sort((a, b) => key(a) - key(b));
}

/** The next (dir 1) / previous (-1) stop from `caret`, comparing by line like IDEA. */
export function methodStop(outline: readonly OutlineItem[], caret: Pos, dir: 1 | -1): Pos | null {
  const stops = methodStops(outline);
  if (dir === 1) return stops.find((p) => p.line > caret.line) ?? null;
  for (let i = stops.length - 1; i >= 0; i--) {
    const p = stops[i]!;
    if (p.line < caret.line || (p.line === caret.line && p.col < caret.col)) return p;
  }
  return null;
}
