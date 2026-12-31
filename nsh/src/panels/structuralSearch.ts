/**
 * Search / Replace Structurally, as the reference's `features/analysis/
 * structural.ts` shapes it: the query the wire runs, the streamed events
 * reduced to the files with matches plus the summary, and the workspace edit a
 * replacement preview applies. Free of ipc, so the tests run with no backend.
 */
import type { Pos, Range } from "./usagesView";

/** The wire's `StructuralQuery`, as `bindings.ts` serialises it. */
export type StructuralQuery = {
  pattern: string;
  language: string;
  replacement: string | null;
  /** 0 is the backend's default (5 000 matches), sent here as that number. */
  maxMatches: number;
};

/** The wire's `StructuralMatch`: a range, the matched text and its replacement when one was asked. */
export type StructuralMatch = {
  range: Range;
  text: string;
  replacement: string | null;
};

export type StructuralFile = {
  path: string;
  relPath: string;
  matches: StructuralMatch[];
};

export type StructuralSummary = {
  files: number;
  matches: number;
  limitHit: boolean;
  cancelled: boolean;
  elapsedMs: number;
};

/** The wire's `StructuralEvent`: files stream as they complete, `done` ends it. */
export type StructuralEvent = { type: "file"; file: StructuralFile } | { type: "done"; summary: StructuralSummary };

export type StructuralLanguage = { id: string; name: string };

/** The backend's default match limit (`structural.rs`'s `DEFAULT_MAX_MATCHES`). */
const DEFAULT_MAX_MATCHES = 5000;

export function buildStructuralQuery(form: {
  pattern: string;
  language: string;
  replacement: string | null;
}): StructuralQuery {
  const replacement = form.replacement?.trim();
  return {
    pattern: form.pattern.trim(),
    language: form.language,
    replacement: replacement ? form.replacement : null,
    maxMatches: DEFAULT_MAX_MATCHES,
  };
}

/** Key of one match, for excluding it from the replacement preview. */
export const matchKey = (path: string, i: number) => `${path}\u0000${i}`;

/** Locations of all matches, what the Usages view reveals one row per match. */
export function matchLocations(files: readonly StructuralFile[]): Array<{ path: string; range: Range }> {
  return files.flatMap((f) => f.matches.map((m) => ({ path: f.path, range: m.range })));
}

/**
 * One edit per match carrying a replacement, minus the excluded, as the
 * reference's `buildReplaceEdit` builds it (with the wire's `new_text` name).
 */
export function buildReplaceEdit(
  files: readonly StructuralFile[],
  excluded: ReadonlySet<string>,
): { files: Array<{ kind: "edit"; path: string; edits: Array<{ range: Range; new_text: string }> }> } {
  const out: Array<{ kind: "edit"; path: string; edits: Array<{ range: Range; new_text: string }> }> = [];
  for (const f of files) {
    const edits = f.matches
      .map((m, i) => ({ m, i }))
      .filter(({ m, i }) => m.replacement != null && !excluded.has(matchKey(f.path, i)))
      .map(({ m }) => ({ range: m.range, new_text: m.replacement! }));
    if (edits.length) out.push({ kind: "edit", path: f.path, edits });
  }
  return { files: out };
}

/** What a run collected: the files so far and the summary once it arrived. */
export type StructuralState = { files: StructuralFile[]; summary: StructuralSummary | null };

/** Reduces one streamed event into `state`, keeping files sorted by relative path. */
export function summarizeStructural(state: StructuralState | null, event: StructuralEvent | null): StructuralState {
  const base: StructuralState = state ?? { files: [], summary: null };
  if (!event) return base;
  if (event.type === "done") return { files: base.files, summary: event.summary };
  const files = [...base.files, event.file];
  files.sort((a, b) => a.relPath.localeCompare(b.relPath));
  return { files, summary: base.summary };
}

/** The pattern as one label line, collapsed and capped, as the reference's `showStructuralResults` labels it. */
export function structuralTabLabel(pattern: string): string {
  const label = pattern.replace(/\s+/g, " ").trim();
  return label.length > 60 ? `${label.slice(0, 59)}…` : label;
}

/** The Usages row's position of a match: its range's start, 1-based. */
export function matchAt(range: Range): Pos {
  return { line: range.start.line, col: range.start.col };
}
