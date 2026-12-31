/**
 * Back/forward history for the Documentation tool window, ported from the
 * reference's `src/editor/lsp/docs.ts` (`DocHistory`, `pushHistory`,
 * `stepHistory`). Pure functions over plain state, so the panel and the tests
 * share them.
 */

export interface DocEntry {
  /** The `lsp_hover` answer the entry was built from. */
  markup: string;
  /** The document and caret line the answer was for, as `load` keyed them. */
  key: string;
  /** The position the entry was asked about: the declaration Edit Source resolves. */
  origin?: { path: string; line: number; col: number };
  /** The document's language, as the import statement row is Python-only. */
  language?: string | null;
}

export interface DocHistory {
  entries: DocEntry[];
  index: number;
}

export const EMPTY_HISTORY: DocHistory = { entries: [], index: 0 };

/** History after a new page: forward entries are dropped. An empty history takes its first page at index 0, as the reference's `moveDocPopupToWindow` seeds it. */
export function pushHistory(h: DocHistory, entry: DocEntry): DocHistory {
  if (h.entries.length === 0) return { entries: [entry], index: 0 };
  return { entries: [...h.entries.slice(0, h.index + 1), entry], index: h.index + 1 };
}

/** History index after Back (-1) / Forward (+1); unchanged at the ends. */
export function stepHistory(h: DocHistory, delta: -1 | 1): number {
  return Math.max(0, Math.min(h.entries.length - 1, h.index + delta));
}
