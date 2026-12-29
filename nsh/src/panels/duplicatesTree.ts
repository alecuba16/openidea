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
