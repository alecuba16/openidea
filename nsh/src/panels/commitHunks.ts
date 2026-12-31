/**
 * The hunk layout the Commit window stages: the unified lines one file's diff
 * breaks into (`vcs_diff_hunks` between the index's text and the working
 * tree's), each carrying the hunk index the `vcs_stage_hunks` wire expects,
 * and the splice an unstage writes back into the staged text.
 *
 * `vcs_diff_hunks` answers the hunks; this module lays them into one unified
 * column the panel draws, and turns one hunk into the edit that removes its
 * new side from the staged text, the way the reference's `writeIndexChunk`
 * splices a change out of the index (`stagingDiffEdits.ts`). Nothing here
 * talks to the backend, so both are testable on their own (`commitHunks.test.ts`).
 */

/** The kinds `ide_vcs::HunkKind` serialises to (`crates/ide-vcs/src/lib.rs:117`). */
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

/** One drawn line of the unified diff, with the hunk it belongs to. */
export type UnifiedLine = {
  kind: "same" | "del" | "add";
  text: string;
  /** The hunk's index in the answer `vcs_diff_hunks` gave, which `vcs_stage_hunks` takes. */
  hunk: number | null;
  /** Whether this line is the hunk's first, where the control belongs. */
  first: boolean;
};

/**
 * The unified lines of a diff. `newLines` and `oldLines` are the two texts
 * split by the caller; the hunks say which stretches differ, everything
 * between them is common. A hunk's deletions come first in its old text's
 * order, then its additions, so a modified hunk reads as its `-` lines then
 * its `+` lines, as a unified diff shows it.
 */
export function unifiedLines(
  hunks: readonly DiffHunk[],
  newLines: readonly string[],
  oldLines: readonly string[] = [],
): UnifiedLine[] {
  const out: UnifiedLine[] = [];
  let oldIdx = 0;
  let newIdx = 0;
  hunks.forEach((hunk, index) => {
    const hunkNew = Math.max(hunk.start, newIdx);
    const hunkOld = Math.max(hunk.oldStart, oldIdx);
    // The common stretch before this hunk: one line each side.
    while (newIdx < hunkNew && oldIdx < hunkOld) {
      out.push({ kind: "same", text: newLines[newIdx] ?? "", hunk: null, first: false });
      newIdx += 1;
      oldIdx += 1;
    }
    // A sparse answer leaves unmatched lines on one side; keep them in order.
    while (oldIdx < hunkOld) {
      out.push({ kind: "same", text: oldLines[oldIdx] ?? "", hunk: null, first: false });
      oldIdx += 1;
    }
    while (newIdx < hunkNew) {
      out.push({ kind: "same", text: newLines[newIdx] ?? "", hunk: null, first: false });
      newIdx += 1;
    }
    const oldText = hunk.oldText.split("\n");
    let first = true;
    // The hunk's old side first, as a unified diff draws its `-` lines.
    for (let i = 0; i < hunk.oldLines; i += 1) {
      out.push({ kind: "del", text: oldText[i] ?? "", hunk: index, first });
      first = false;
    }
    // Then its new side, the `+` lines.
    for (let i = 0; i < hunk.lines; i += 1) {
      out.push({ kind: "add", text: newLines[hunkNew + i] ?? "", hunk: index, first });
      first = false;
    }
    newIdx = Math.max(newIdx, hunkNew + hunk.lines);
    oldIdx = Math.max(oldIdx, hunkOld + hunk.oldLines);
  });
  // What follows the last hunk is common again, while both sides have lines.
  while (newIdx < newLines.length && oldIdx < oldLines.length) {
    out.push({ kind: "same", text: newLines[newIdx] ?? "", hunk: null, first: false });
    newIdx += 1;
    oldIdx += 1;
  }
  while (newIdx < newLines.length) {
    out.push({ kind: "same", text: newLines[newIdx] ?? "", hunk: null, first: false });
    newIdx += 1;
  }
  while (oldIdx < oldLines.length) {
    out.push({ kind: "same", text: oldLines[oldIdx] ?? "", hunk: null, first: false });
    oldIdx += 1;
  }
  return out;
}

/** One edit over a text: replace `from..to` with `insert`. */
export type Splice = { from: number; to: number; insert: string };

/**
 * The edit that removes one hunk's new side from the staged text: unstaging
 * the hunk puts its old text back. Returns the splice to save through
 * `vcs_save_staged_text`, or throws when the hunk no longer fits the text
 * (a stale version), so the caller does not save a splice it cannot place.
 */
export function unstageEdit(text: string, hunk: DiffHunk): Splice {
  const starts = lineStarts(text);
  if (hunk.start > starts.length) {
    // The hunk was computed over a different version of the text.
    throw new Error("The staged text has changed. Refresh the diff and try again.");
  }
  const from = starts[hunk.start] ?? text.length;
  const to = starts[hunk.start + hunk.lines] ?? text.length;
  // An added line that ends the text carries no terminator of its own, so the
  // break before it came with the addition: unstaging takes that break back
  // out too, or the old text would end in a blank line. A text that does end
  // in a terminator keeps it, as the reference's index does.
  if (hunk.oldLines === 0 && hunk.lines > 0 && to === text.length && from > 0 && !text.endsWith("\n")) {
    return { from: from - 1, to, insert: hunk.oldText };
  }
  return { from, to, insert: hunk.oldText };
}

/** Where each line of a text starts, and where a new one after it would. */
function lineStarts(text: string): number[] {
  const starts: number[] = [0];
  for (let i = 0; i < text.length; i += 1) {
    if (text[i] === "\n") starts.push(i + 1);
  }
  return starts;
}
