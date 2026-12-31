/**
 * The Duplicates tree's pure shape: each clone group under its own root, with
 * the group's fragments as children, as the reference's `DuplicatesView` tree
 * reads. Separate so the nesting is testable without a backend.
 */
import type { TreeItem } from "nsh/base";

export type Pos = { line: number; col: number };
export type Range = { start: Pos; end: Pos };

export type Fragment = { path: string; relPath: string; range: Range; text: string };
export type DuplicateGroup = { tokens: number; lines: number; language: string; fragments: Fragment[] };
export type DuplicatesReport = {
  groups: DuplicateGroup[];
  files: number;
  tokens: number;
  truncated: boolean;
  cancelled: boolean;
  elapsedMs: number;
};

/** One group's id: the report's order, as the reference's `g${index}` keys. */
export function groupId(index: number): string {
  return `g:${index}`;
}

/** One fragment's id: its group and place in it, as the reference's `${key}:${at}`. */
export function fragmentId(index: number, at: number): string {
  return `f:${index}:${at}`;
}

/** The status line's summary, as the reference composes it above the tree. */
export function summaryText(report: DuplicatesReport): string {
  const groups = `${report.groups.length}${report.truncated ? "+" : ""} duplicate group${report.groups.length === 1 ? "" : "s"} in ${report.files} files (${report.tokens} tokens)`;
  const extra = `${report.cancelled ? " (stopped)" : ""}${report.truncated && !report.cancelled ? " (truncated)" : ""}`;
  return groups + extra;
}

/** The scope choices this panel offers, the reference's `SCOPE_LABELS` (`src/features/analysis/scope.ts:22-28`). */
export type ScopeKind = "project" | "directory" | "file" | "changed";

export const SCOPE_LABELS: Record<ScopeKind, string> = {
  project: "Whole project",
  directory: "Module or directory",
  file: "Current file",
  changed: "Uncommitted files",
};

/**
 * The scope the wire takes (`analysis_locate_duplicates`'s `SearchScope`,
 * `crates/ide-search/src/lib.rs:145-163`), from a choice and its argument:
 * a directory's absolute path, a file's, or the paths `vcs_status` lists.
 * `null` when the choice has nothing to scan yet.
 */
export function scopeOf(
  choice: ScopeKind,
  arg: { directory: string; file: string | null; changed: readonly string[] },
): { kind: "project" } | { kind: "directory"; path: string } | { kind: "files"; paths: string[] } | null {
  switch (choice) {
    case "project":
      return { kind: "project" };
    case "directory":
      return arg.directory.trim() ? { kind: "directory", path: arg.directory.trim() } : null;
    case "file":
      return arg.file ? { kind: "files", paths: [arg.file] } : null;
    case "changed":
      return arg.changed.length ? { kind: "files", paths: [...arg.changed] } : null;
  }
}

/**
 * The status line's scope name, the reference's `describeScope`
 * (`src/features/analysis/scope.ts:83-99`), `relPath` cutting the root.
 */
export function describeScope(
  choice: Exclude<ScopeKind, "project">,
  scope: { kind: "directory"; path: string } | { kind: "files"; paths: string[] },
  root: string | null,
): string {
  const rel = (p: string) => (root && p.startsWith(`${root}/`) ? p.slice(root.length + 1) : p);
  switch (choice) {
    case "directory":
      return `Directory ${rel(scope.kind === "directory" ? scope.path : "")}`;
    case "file":
      return `File ${rel(scope.kind === "files" ? (scope.paths[0] ?? "") : "")}`;
    case "changed": {
      const count = scope.kind === "files" ? scope.paths.length : 0;
      return `${count} uncommitted file${count === 1 ? "" : "s"}`;
    }
  }
}

/**
 * The tree the panel draws: group > fragment. The reference opens a fragment's
 * file at the fragment itself, its row naming the fragment's first line.
 */
export function duplicatesItems(groups: readonly DuplicateGroup[]): TreeItem[] {
  return groups.map((group, index) => ({
    id: groupId(index),
    label: `${group.fragments.length} occurrences · ${group.lines} lines`,
    children: group.fragments.map((fragment, at) => ({
      id: fragmentId(index, at),
      label: `${fragment.relPath}:${fragment.range.start.line + 1}`,
    })),
  }));
}
