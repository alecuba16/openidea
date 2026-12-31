/**
 * The Problems tree's pure helpers: the text filter, the severity gates and the
 * per-problem strings the panel and its tests share. No signal, backend or
 * view lives here, so every rule is testable without a server.
 */

export type Severity = "error" | "warning" | "info" | "hint";
export type Pos = { line: number; col: number };
export type Diagnostic = {
  range: { start: Pos; end: Pos };
  severity: Severity;
  message: string;
  source: string | null;
  /** The producer's own code, an inspection keyed `lsp:<server>:<code>`. */
  code?: string | null;
};

export const SEVERITIES: readonly Severity[] = ["error", "warning", "info", "hint"];

/** Worst first, as the reference sorts a file's problems. */
export const SEVERITY_ORDER: Record<Severity, number> = { error: 0, warning: 1, info: 2, hint: 3 };

/** The group a severity's filter button stands for, as the reference's `show` record: hint rides with info. */
export function severityGroup(s: Severity): "error" | "warning" | "info" {
  return s === "hint" ? "info" : s;
}

/** The button names, as the reference's toolbar's titles spell them. */
export const FILTER_LABELS: Record<"error" | "warning" | "info", string> = {
  error: "Show Errors",
  warning: "Show Warnings",
  info: "Show Infos and Hints",
};

/**
 * The words of `query` that a problem's text has to match, lowercased and
 * split on whitespace, as the reference's pickers narrow their rows: every
 * word must occur, in any order, in the message, the path or the position.
 */
function queryWords(query: string): string[] {
  return query.toLowerCase().split(/\s+/).filter(Boolean);
}

/** Whether `query` matches a problem in `path`, as the words above decide. */
export function matchesQuery(path: string, d: Diagnostic, query: string): boolean {
  const words = queryWords(query);
  if (!words.length) return true;
  const haystack = `${d.message} ${path}`.toLowerCase();
  return words.every((word) => haystack.includes(word));
}

/**
 * One problem's text as the reference's `problemText` copies it: the message,
 * then the source and its code in parentheses when the diagnostic carries them.
 */
export function problemText(d: Diagnostic): string {
  const code = (d as { code?: number | string }).code;
  return `${d.message}${d.source ? ` (${d.source}${code ? `(${code})` : ""})` : ""}`;
}

/** The problem's location as the reference's rows show and the terminal links write it. */
export function problemLocation(path: string, d: Diagnostic): string {
  return `${path}:${d.range.start.line + 1}:${d.range.start.col + 1}`;
}

export type ShowSeverities = Record<"error" | "warning" | "info", boolean>;

export type ProblemRow = {
  path: string;
  d: Diagnostic;
};

/**
 * The rows the filters leave: every problem whose severity's group is shown and
 * whose text matches the query, in its file's existing order. Files whose every
 * problem is filtered out contribute nothing, so no empty group stays behind.
 */
export function visibleRows(
  files: ReadonlyArray<{ path: string; items: readonly Diagnostic[] }>,
  show: ShowSeverities,
  query: string,
): ProblemRow[] {
  const out: ProblemRow[] = [];
  for (const file of files) {
    for (const d of file.items) {
      if (!show[severityGroup(d.severity)]) continue;
      if (!matchesQuery(file.path, d, query)) continue;
      out.push({ path: file.path, d });
    }
  }
  return out;
}

/** The Problems window's scope tabs, in the reference's order: File first, then Project Errors. */
export type ProblemsTab = "file" | "project";

/**
 * The problems a scope tab holds, as the reference's `roots` picks them: File is
 * the focused document's alone, Project Errors is every file's errors only.
 */
export function scopedFiles(
  all: ReadonlyArray<{ path: string; items: readonly Diagnostic[] }>,
  scope: ProblemsTab,
  current: string | null,
): ReadonlyArray<{ path: string; items: readonly Diagnostic[] }> {
  if (scope === "file") {
    const own = all.find((f) => f.path === current);
    return own ? [own] : [];
  }
  return all.flatMap((f) => {
    const items = f.items.filter((d) => d.severity === "error");
    return items.length ? [{ ...f, items }] : [];
  });
}

/** The tree's empty text per scope, as the reference's `EmptyState` titles read. */
export function problemsEmptyText(scope: ProblemsTab, current: string | null): string {
  if (scope === "file") return current ? "No problems in this file" : "No file is open";
  return "No problems found";
}
