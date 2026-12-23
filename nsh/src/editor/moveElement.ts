/**
 * Move Element Left / Right: swaps the element at the caret with its neighbour
 * in the enclosing comma-separated list, arguments, parameters, array and
 * object literal entries. Ported from the reference's `editor/core/cm/moveElement.ts`;
 * the document is a plain string and every offset is a UTF-16 code unit.
 * Brackets inside strings are skipped by quote tracking, not a parse tree; the
 * reference uses CodeMirror's tree.
 */

export interface ElementRange {
  from: number;
  to: number;
}

export interface ElementSwap {
  a: ElementRange;
  b: ElementRange;
  caret: number;
}

const OPEN = "([{";
const CLOSE = ")]}";

/** Bracket pairs around `pos`, innermost first. Strings and comments are skipped. */
function enclosingLists(text: string, pos: number): [number, number][] {
  const stack: number[] = [];
  const pairs: [number, number][] = [];
  let quote: string | null = null;
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    if (quote) {
      if (c === "\\") i++;
      else if (c === quote) quote = null;
    } else if (c === '"' || c === "'" || c === "`") {
      quote = c;
    } else if (c === "/" && text[i + 1] === "/") {
      while (i < text.length && text[i] !== "\n") i++;
    } else if (c === "/" && text[i + 1] === "*") {
      i += 2;
      while (i + 1 < text.length && !(text[i] === "*" && text[i + 1] === "/")) i++;
    } else if (OPEN.includes(c)) {
      stack.push(i);
    } else if (CLOSE.includes(c)) {
      const open = stack.pop();
      // Containing pairs nest, so the innermost closes first and lands first.
      if (open !== undefined && open < pos && i >= pos) pairs.push([open, i]);
    }
  }
  return pairs;
}

/** The trimmed top-level elements of a comma-separated list, `from`/`to` relative to `text`. */
export function listElements(text: string): ElementRange[] {
  return splitElements(text, 0);
}

function splitElements(text: string, base: number): ElementRange[] {
  const out: ElementRange[] = [];
  let depth = 0;
  let quote: string | null = null;
  let start = 0;
  const push = (end: number) => {
    const raw = text.slice(start, end);
    const lead = raw.length - raw.trimStart().length;
    const trimmed = raw.trim();
    if (trimmed) out.push({ from: base + start + lead, to: base + start + lead + trimmed.length });
  };
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    if (quote) {
      if (c === "\\") i++;
      else if (c === quote) quote = null;
      continue;
    }
    if (c === '"' || c === "'" || c === "`") quote = c;
    else if (OPEN.includes(c)) depth++;
    else if (CLOSE.includes(c)) depth--;
    else if (c === "," && depth === 0) {
      push(i);
      start = i + 1;
    }
  }
  push(text.length);
  return out;
}

/** The swap Move Element would make at `pos`, or null when there is no neighbour. */
export function elementSwap(text: string, pos: number, dir: -1 | 1): ElementSwap | null {
  // The innermost list with more than one element: in `f(g(x), y)` at `x`, `g(x)` moves.
  const lists = enclosingLists(text, pos).slice(0, 16);
  let items: ElementRange[] = [];
  for (const [open, close] of lists) {
    items = splitElements(text.slice(open + 1, close), open + 1);
    if (items.length >= 2) break;
  }
  if (items.length < 2) return null;
  // The last element starting at or before the caret.
  let i = 0;
  items.forEach((it, k) => {
    if (it.from <= pos) i = k;
  });
  const j = i + dir;
  if (j < 0 || j >= items.length) return null;
  const cur = items[i]!;
  const other = items[j]!;
  const offset = Math.max(0, Math.min(pos - cur.from, cur.to - cur.from));
  // Where the moved element starts once both are swapped.
  const start = dir === 1 ? other.to - (cur.to - cur.from) : other.from;
  return { a: cur, b: other, caret: start + offset };
}
