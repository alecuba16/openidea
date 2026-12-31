/**
 * Cyclic Expand Word (Alt+/) and its backward twin, IDEA's "hippie" completion:
 * completes the word prefix at the caret from words in the current file
 * (nearest first in the search direction), then from other open editors, and
 * repeated presses cycle through the candidates and back to the typed prefix.
 * Ported from the reference's `editor/core/wordCompletion.ts`; the caret and
 * the text come from the native editor, so this module is the pure half.
 */

const WORD_CHAR = /[\p{L}\p{N}_$]/u;
const WORD = /[\p{L}\p{N}_$]+/gu;

/** Start of the word prefix ending at `caret`. */
export function prefixStart(text: string, caret: number): number {
  let i = Math.min(caret, text.length);
  while (i > 0) {
    const ch = text[i - 1]!;
    // Low surrogates belong to the character before them.
    const cp = ch >= "\udc00" && ch <= "\udfff" && i > 1 ? text.slice(i - 2, i) : ch;
    if (!WORD_CHAR.test(cp)) break;
    i -= cp.length;
  }
  return i;
}

/**
 * Candidates for the prefix `text[from, caret)`: words starting with it (and
 * longer), nearest first in `direction`, then the other way, then `others`.
 * The word being completed itself is skipped.
 */
export function expandCandidates(
  text: string,
  from: number,
  caret: number,
  direction: "backward" | "forward",
  others: readonly string[] = [],
): string[] {
  const prefix = text.slice(from, caret);
  if (!prefix) return [];
  const before: string[] = [];
  const after: string[] = [];
  for (const m of text.matchAll(WORD)) {
    const start = m.index;
    if (start <= from && start + m[0].length >= caret) continue;
    const w = m[0];
    if (w.length <= prefix.length || !w.startsWith(prefix)) continue;
    (start < from ? before : after).push(w);
  }
  before.reverse();
  const ordered = direction === "backward" ? [...before, ...after] : [...after, ...before];
  for (const other of others)
    for (const m of other.matchAll(WORD))
      if (m[0].length > prefix.length && m[0].startsWith(prefix)) ordered.push(m[0]);
  return [...new Set(ordered)];
}

/** One expansion session: the prefix, its candidates and where the cycle is. */
export type ExpandSession = {
  from: number;
  prefix: string;
  candidates: readonly string[];
  /** Index into candidates; `candidates.length` shows the bare prefix again. */
  index: number;
  /** The document after our last expansion; any other edit ends the session. */
  doc: string;
  /** Where the caret stood after the last expansion. */
  end: number;
};

/** The next text and session of a press at `caret`, continuing `session` when it applies. */
export function expandAt(
  text: string,
  caret: number,
  direction: "backward" | "forward",
  others: readonly string[],
  session: ExpandSession | null,
):
  | { text: string; session: ExpandSession; caret: number; from: number; to: number; insert: string; hint: null }
  | { hint: string } {
  let s = session;
  const at = Math.min(caret, text.length);
  if (!s || s.doc !== text || s.end !== at) {
    const from = prefixStart(text, at);
    const candidates = expandCandidates(text, from, at, direction, others);
    if (!candidates.length) {
      return { hint: from === at ? "No word to expand at the caret" : "No suitable completions found" };
    }
    s = { from, prefix: text.slice(from, at), candidates, index: -1, doc: text, end: at };
  }
  const index = (s.index + 1) % (s.candidates.length + 1);
  const insert = s.candidates[index] ?? s.prefix;
  const next = text.slice(0, s.from) + insert + text.slice(s.end);
  return {
    text: next,
    session: { ...s, index, doc: next, end: s.from + insert.length },
    caret: s.from + insert.length,
    // The range the press replaces, in the old text's offsets, and what goes in.
    from: s.from,
    to: s.end,
    insert,
    hint: null,
  };
}
