/**
 * The two-pane text diff the Compare window opens for one file.
 *
 * `vcs_diff_hunks(oldText, newText)` answers the line hunks between a revision's
 * text and what is on disk. This module turns them into the two columns a
 * side-by-side view draws: each row is a line of either side, and an unchanged
 * run becomes one row with both panes filled, while an added or removed line
 * leaves the other side blank. Nothing here talks to the backend, so the row
 * layout is testable on its own.
 */
/**
 * The kinds `ide_vcs::HunkKind` serialises to (`crates/ide-vcs/src/lib.rs:117`),
 * camel cased by the wire's `rename_all`.
 */
export type HunkKind = "added" | "modified" | "deleted";

/** A hunk as the backend reports it: 0-based `start`, `lines` long, with its old text. */
export type DiffHunk = {
  kind: HunkKind;
  start: number;
  lines: number;
  oldStart: number;
  oldLines: number;
  oldText: string;
};

/** One drawn row: a line of each side, or blank where that side has none. */
export type DiffRow = {
  /** 0-based line number on the left (the revision), or null when the row is an addition. */
  left: number | null;
  /** 0-based line number on the right (the working tree), or null when the row is a deletion. */
  right: number | null;
  /** The text of each side, empty where that side has none. */
  leftText: string;
  rightText: string;
  /** The kind of row, for the ink a view draws it in. */
  kind: "same" | HunkKind;
};

const HUNK_KINDS: ReadonlySet<string> = new Set(["added", "modified", "deleted"]);

/** Whether a value from the wire is a kind this module renders. */
export function isHunkKind(value: unknown): value is HunkKind {
  return typeof value === "string" && HUNK_KINDS.has(value);
}

/**
 * The rows of a side-by-side diff.
 *
 * `oldLines` and `newLines` are both texts split into lines by the caller. The
 * hunks say which stretches differ; everything between them is common and is
 * paired row for row. A hunk wider on one side than the other leaves the
 * shorter side blank for the extra rows, which is what a side-by-side view
 * shows rather than inventing placeholder text.
 *
 * The trailing stretch after the last hunk is common too, so it pairs both
 * sides: counting it as an addition would report a file as wholly new.
 */
export function diffRows(
  hunks: readonly DiffHunk[],
  newLines: readonly string[],
  oldLines: readonly string[] = [],
): DiffRow[] {
  const rows: DiffRow[] = [];
  // Where both sides have got to. The hunks carry their own starts, but a
  // backend that reports them sparsely must not leave lines out, so the walk
  // tracks its own cursors and uses a hunk's start only when it is ahead.
  let left = 0;
  let right = 0;

  for (const hunk of hunks) {
    const hunkRight = Math.max(hunk.start, right);
    const hunkLeft = Math.max(hunk.oldStart, left);
    // The common stretch before this hunk: paired line for line.
    while (right < hunkRight && left < hunkLeft) {
      rows.push({
        left,
        right,
        leftText: hunk.oldText.split("\n")[left - hunk.oldStart] ?? "",
        rightText: newLines[right] ?? "",
        kind: "same",
      });
      left += 1;
      right += 1;
    }
    // The hunk itself: additions and deletions side by side, the shorter side blank.
    const span = Math.max(hunk.oldLines, hunk.lines);
    const oldText = hunk.oldText.split("\n");
    for (let i = 0; i < span; i += 1) {
      const hasLeft = i < hunk.oldLines;
      const hasRight = i < hunk.lines;
      rows.push({
        left: hasLeft ? hunkLeft + i : null,
        right: hasRight ? hunkRight + i : null,
        leftText: hasLeft ? (oldText[i] ?? "") : "",
        rightText: hasRight ? (newLines[hunkRight + i] ?? "") : "",
        kind: hunk.kind,
      });
    }
    left = Math.max(left, hunkLeft + hunk.oldLines);
    right = Math.max(right, hunkRight + hunk.lines);
  }

  // What follows the last hunk is common again: paired while the old text has
  // lines left, then any extra new lines are genuinely added.
  while (right < newLines.length) {
    const paired = left < oldLines.length;
    rows.push({
      left: paired ? left : null,
      right,
      leftText: paired ? (oldLines[left] ?? "") : "",
      rightText: newLines[right] ?? "",
      kind: paired ? "same" : "added",
    });
    if (paired) left += 1;
    right += 1;
  }
  return rows;
}

/** How many lines each side adds, removes or keeps, for the view's count line. */
export function diffCounts(rows: readonly DiffRow[]): { added: number; removed: number } {
  let added = 0;
  let removed = 0;
  for (const row of rows) {
    if (row.right !== null && row.left === null) added += 1;
    if (row.left !== null && row.right === null) removed += 1;
  }
  return { added, removed };
}
