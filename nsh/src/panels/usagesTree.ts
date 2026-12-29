/**
 * The Find Usages tree's pure shape: the summary root, its file groups and
 * each file's usages, as the reference's `UsagesView` tree reads. Separate
 * so the nesting is testable without a backend.
 */
import type { Location } from "./usagesView";
import type { TreeItem } from "nsh/base";

export type UsageFileGroup = { path: string; usages: Location[] };

/** The summary row's id, as the reference's `SUMMARY_KEY`. */
export const SUMMARY_ID = "usages:summary";

/**
 * The files the locations group into, in first-seen order: the reference's
 * `shownGroups` keeps the server's own order and so does this.
 */
export function groupByFile(locations: readonly Location[]): UsageFileGroup[] {
  const byFile = new Map<string, Location[]>();
  for (const location of locations) {
    const list = byFile.get(location.path);
    if (list) list.push(location);
    else byFile.set(location.path, [location]);
  }
  return [...byFile.entries()].map(([path, usages]) => ({ path, usages }));
}

/** One usage's id: its position, so the same line twice stays two rows. */
export function usageId(path: string, at: Location): string {
  return `u:${path}:${at.range.start.line}:${at.range.start.col}`;
}

/** The tree the panel draws: summary > file > usage, as the reference's roots nest. */
export function usageItems(groups: readonly UsageFileGroup[], total: number): TreeItem[] {
  const summaryLabel = `Found usages (${total} ${total === 1 ? "result" : "results"})`;
  return [
    {
      id: SUMMARY_ID,
      label: summaryLabel,
      children: groups.map((group) => ({
        id: group.path,
        label: group.path.split("/").pop() ?? group.path,
        children: group.usages.map((at) => ({
          id: usageId(group.path, at),
          label: `${at.range.start.line + 1}:${at.range.start.col + 1}`,
        })),
      })),
    },
  ];
}
