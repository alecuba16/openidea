/**
 * The expression Quick Evaluate evaluates at the caret, ported from the
 * reference's `debugger/editor/valueTooltip.ts` (`expressionAt`) minus the
 * syntax-tree branch: nsh's editor exposes the line's text, not a parse tree,
 * so an operator's enclosing expression (`!flag`, `a > 1`) cannot be found and
 * the caret on one answers nothing.
 */

const IDENT = /[\p{L}\p{N}_$]/u;
const OPEN: Record<string, string> = { ")": "(", "]": "[" };
const CLOSE: Record<string, string> = { "(": ")", "[": "]" };

/** Index just past the bracket group opening at `i` (strings skipped), or -1 when it doesn't close on the line. */
function closeOf(t: string, i: number): number {
  const stack: string[] = [];
  for (let j = i; j < t.length; j++) {
    const c = t[j]!;
    if (c === '"' || c === "'" || c === "`") {
      j++;
      while (j < t.length && t[j] !== c) j += t[j] === "\\" ? 2 : 1;
      if (j >= t.length) return -1;
    } else if (CLOSE[c]) stack.push(CLOSE[c]);
    else if (c === ")" || c === "]") {
      if (stack.pop() !== c) return -1;
      if (!stack.length) return j + 1;
    }
  }
  return -1;
}

/** Index of the bracket opening the group that closes at `i - 1`, or -1. */
function openOf(t: string, i: number): number {
  for (let start = i - 1; start >= 0; start--) {
    if (t[start] === OPEN[t[i - 1]!] && closeOf(t, start) === i) return start;
  }
  return -1;
}

/** The code point at `i`, so a supplementary-plane letter counts as one character. */
function charAround(text: string, i: number): string {
  if (i < 0 || i >= text.length) return "";
  const low = text.charCodeAt(i) >= 0xdc00 && text.charCodeAt(i) <= 0xdfff;
  const start = low && i > 0 && text.charCodeAt(i - 1) >= 0xd800 && text.charCodeAt(i - 1) <= 0xdbff ? i - 1 : i;
  return String.fromCodePoint(text.codePointAt(start)!);
}

const at = (t: string, i: number) => charAround(t, i);
const isChar = (c: string) => c !== "" && IDENT.test(c);

/**
 * The identifier (with `a.b.c` member access) around `col` of `line`. With
 * `calls`, as for Quick Evaluate: member chains through calls and indexing
 * (`a.getB().c`, `items[i].name`) and the identifier's own call
 * (`o.getX()`, `f(a, b)`). A caret on whitespace or an operator answers null.
 */
export function expressionAt(
  line: string,
  col: number,
  calls = false,
): { text: string; start: number; end: number } | null {
  const t = line;
  let start = Math.max(0, Math.min(col, t.length));
  let end = start;
  if (!isChar(at(t, end)) && !isChar(at(t, start - 1))) return null;
  while (end < t.length && isChar(at(t, end))) end++;
  for (;;) {
    while (start > 0 && isChar(at(t, start - 1))) start--;
    if (t[start - 1] === "." && isChar(at(t, start - 2))) start--;
    else if (calls && t[start - 1] === "." && OPEN[t[start - 2] ?? ""]) {
      let open = openOf(t, start - 1);
      // `a.b()[0].c`: walk back over every group, then the name they follow.
      while (open > 0 && OPEN[t[open - 1]!]) open = openOf(t, open);
      if (open <= 0 || !isChar(at(t, open - 1))) break;
      start = open;
    } else break;
  }
  if (calls) {
    let next = end;
    while (t[next] === " ") next++;
    if (t[next] === "(") {
      const close = closeOf(t, next);
      if (close > 0) end = close;
    }
  }
  const text = t.slice(start, end);
  if (!text || /^\d/.test(text)) return null;
  return { text, start, end };
}
