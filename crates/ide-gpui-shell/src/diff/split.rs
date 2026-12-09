//! Split (side-by-side) mode's row model: the unified parser's rows mapped
//! to aligned left/right pairs, the layout half of the reference's MergeView
//! (src/features/vcs/DiffEditor.tsx:910-985). The parser stays the single
//! source of the rows; this module only reshapes them for the view.
//!
//! The reference's split panes are padded so each change block's sides line
//! up (PaddedPanes when `alignChanges` or a fitted block, DiffEditor.tsx:929);
//! the filler lines IDEA draws on the short side become empty cells here.
//! Hunk headers keep their full-width band: the chunk separators F7 scrolls
//! to, and the stage popup's anchor row, stay one element per chunk.

use super::parser::{DiffRow, RowKind};

/// One side of a split pair: a row, or the filler that pads the short side
/// of a change block (the reference's PaddedPanes filler, DiffEditor.tsx:929).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitCell {
    /// The row when this side has content; None on the filler side.
    pub row: Option<DiffRow>,
    /// The row's index in the unified row list, so per-row data keyed by
    /// that index (the Highlight words marks) follows into the split view.
    pub index: Option<usize>,
}

/// One rendered split line: the hunk separator band, or a left/right pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SplitRow {
    /// A hunk header, full width like the unified band; carries its index in
    /// the unified row list so navigation (hunk_starts) keeps working.
    Header { index: usize, row: DiffRow },
    /// An aligned left/right pair (left = old side a, right = new side b).
    Pair { left: SplitCell, right: SplitCell },
}

/// One view line of a split body: the split row content at its split-list
/// position, or the fold marker that replaces a run of hidden unchanged
/// pairs. The position is the split's own row identity: synchronized
/// scrolling maps one pane's line to the same position in the other (the
/// reference's panes are CodeMirror docs with identical block structure,
/// collapsedDiffLines.ts, the port's rows are aligned pairs in one list, so
/// the position is the shared anchor).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SplitLine {
    /// A pair or header as it comes from [split_rows].
    Row { at: usize, row: SplitRow },
    /// The fold line standing for `hidden` unchanged pairs (the reference's
    /// `cm-collapsedLines` widget: "$ unchanged lines" with an expand
    /// chevron, collapsedDiffLines.ts).
    Fold { at: usize, hidden: usize },
}

/// A fold of unchanged lines: how many context pairs it hides, and the
/// split-list position it replaced (the reference's `cm-collapsedLines`
/// widget: "$ unchanged lines" with an expand chevron, collapsedDiffLines.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitFold {
    /// The split-list position the fold line renders at.
    pub at: usize,
    /// How many consecutive context pairs the fold hides.
    pub hidden: usize,
}

/// A split body as view lines: pairs and headers, with runs of unchanged
/// pairs folded away when `collapse` is on. The fold margins follow the
/// reference's `collapseUnchanged: { margin: 3, minSize: 6 }`
/// (DiffEditor.tsx:905): margin context pairs stay visible at a change's
/// edge, and a gap is folded only when its interior (what hides after the
/// margins) reaches minSize. The fold carries `hidden` so the line can read
/// "$ unchanged lines".
/// `expanded` names the fold whose `at` position the user clicked open:
/// its pairs all stay visible. Pure, unit-testable without a view.
pub fn split_lines(rows: &[DiffRow], collapse: bool, expanded: Option<usize>) -> (Vec<SplitLine>, Vec<SplitFold>) {
    let split = split_rows(rows);
    let is_context = |row: &SplitRow| {
        matches!(row, SplitRow::Pair { left, right }
            if left.row.as_ref().is_some_and(|r| r.kind == RowKind::Context)
                && right.row.as_ref().is_some_and(|r| r.kind == RowKind::Context))
    };
    let mut lines: Vec<SplitLine> = Vec::new();
    let mut folds: Vec<SplitFold> = Vec::new();
    if !collapse {
        // No folding: every split row is a view line, in order.
        for (at, row) in split.iter().enumerate() {
            lines.push(SplitLine::Row { at, row: row.clone() });
        }
        return (lines, folds);
    }
    // One gap being walked: its start, and the head-margin lines buffered
    // so far (flushed back when the gap turns out too small to fold).
    let mut gap_start: Option<usize> = None;
    let mut margin_lines: Vec<SplitLine> = Vec::new();
    for (at, row) in split.iter().enumerate() {
        if is_context(row) {
            // The first margin context pairs buffer as the gap's head; from
            // the next one the gap is open and absorbs the line.
            if gap_start.is_none() && margin_lines.len() < SPLIT_MARGIN {
                margin_lines.push(SplitLine::Row { at, row: row.clone() });
                continue;
            }
            gap_start.get_or_insert(at);
            continue;
        }
        // A non-context line closes an open gap: emit the head margin, a
        // fold for the interior, the tail margin, or everything back when
        // the interior never reaches minSize.
        if let Some(start) = gap_start.take() {
            let gap_len = at - start;
            let interior = gap_len.saturating_sub(SPLIT_MARGIN);
            if interior >= SPLIT_MIN_FOLD {
                if expanded == Some(start) {
                    // Left open: every pair of the run stays visible.
                    lines.append(&mut margin_lines);
                    for offset in 0..gap_len {
                        lines.push(SplitLine::Row { at: start + offset, row: split[start + offset].clone() });
                    }
                } else {
                    lines.append(&mut margin_lines);
                    folds.push(SplitFold { at: start, hidden: interior });
                    lines.push(SplitLine::Fold { at: start, hidden: interior });
                    for offset in 0..SPLIT_MARGIN {
                        let at = start + interior + offset;
                        lines.push(SplitLine::Row { at, row: split[at].clone() });
                    }
                }
            } else {
                // Too small to fold: the buffered head margin goes back
                // with the gap's pairs.
                lines.append(&mut margin_lines);
                for offset in 0..gap_len {
                    lines.push(SplitLine::Row { at: start + offset, row: split[start + offset].clone() });
                }
                lines.push(SplitLine::Row { at, row: row.clone() });
                continue;
            }
        }
        // No gap open: the buffered head margin was a plain short run.
        if !margin_lines.is_empty() {
            lines.append(&mut margin_lines);
        }
        lines.push(SplitLine::Row { at, row: row.clone() });
    }
    // A trailing gap folds the same way (margin at the top only, the list
    // ends under it).
    if let Some(start) = gap_start.take() {
        let gap_len = split.len() - start;
        // No tail margin under the fold: the whole gap hides.
        let interior = gap_len;
        if interior >= SPLIT_MIN_FOLD {
            if expanded == Some(start) {
                lines.append(&mut margin_lines);
                for offset in 0..gap_len {
                    lines.push(SplitLine::Row { at: start + offset, row: split[start + offset].clone() });
                }
            } else {
                lines.append(&mut margin_lines);
                folds.push(SplitFold { at: start, hidden: interior });
                lines.push(SplitLine::Fold { at: start, hidden: interior });
            }
        } else {
            lines.append(&mut margin_lines);
            for offset in 0..gap_len {
                lines.push(SplitLine::Row { at: start + offset, row: split[start + offset].clone() });
            }
        }
    } else if !margin_lines.is_empty() {
        lines.append(&mut margin_lines);
    }
    (lines, folds)
}

/// The context pairs kept at each edge of a fold (the reference's margin,
/// DiffEditor.tsx:905).
const SPLIT_MARGIN: usize = 3;
/// The smallest interior a fold hides (the reference's minSize,
/// DiffEditor.tsx:905).
const SPLIT_MIN_FOLD: usize = 6;

/// The unified rows as split lines. Meta and note rows stay out (the split
/// view shows content only); each hunk becomes its header band followed by
/// pairs. Context rows pair one to one; within a run of changes the removed
/// rows make the left side, the added rows the right, and the short side is
/// padded with fillers so the block's sides line up.
pub fn split_rows(rows: &[DiffRow]) -> Vec<SplitRow> {
    let mut out = Vec::new();
    let mut pending: Vec<(usize, DiffRow)> = Vec::new();
    let flush = |pending: &mut Vec<(usize, DiffRow)>, out: &mut Vec<SplitRow>| {
        if pending.is_empty() {
            return;
        }
        let removed: Vec<(usize, DiffRow)> =
            pending.iter().filter(|(_, r)| r.kind == RowKind::Removed).cloned().collect();
        let added: Vec<(usize, DiffRow)> = pending.iter().filter(|(_, r)| r.kind == RowKind::Added).cloned().collect();
        // Equal runs pair row for row; the longer side's tail faces fillers.
        for i in 0..removed.len().max(added.len()) {
            out.push(SplitRow::Pair {
                left: SplitCell { row: removed.get(i).map(|(_, r)| r.clone()), index: removed.get(i).map(|(i, _)| *i) },
                right: SplitCell { row: added.get(i).map(|(_, r)| r.clone()), index: added.get(i).map(|(i, _)| *i) },
            });
        }
        pending.clear();
    };
    for (index, row) in rows.iter().enumerate() {
        match row.kind {
            RowKind::Meta | RowKind::Note => {}
            RowKind::HunkHeader => {
                flush(&mut pending, &mut out);
                out.push(SplitRow::Header { index, row: row.clone() });
            }
            // A context row closes the change run: it pairs with itself,
            // both sides show it with their own numbers.
            RowKind::Context => {
                flush(&mut pending, &mut out);
                out.push(SplitRow::Pair {
                    left: SplitCell { row: Some(row.clone()), index: Some(index) },
                    right: SplitCell { row: Some(row.clone()), index: Some(index) },
                });
            }
            RowKind::Added | RowKind::Removed => pending.push((index, row.clone())),
        }
    }
    flush(&mut pending, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Vec<DiffRow> {
        super::super::parser::parse_diff(text).rows
    }

    #[test]
    fn a_change_run_aligns_its_sides_and_pads_the_short_one() {
        // Two removed, one added: the left side carries both removed rows,
        // the right side fills its second slot (PaddedPanes alignment).
        let rows = parse("--- a/f\n+++ b/f\n@@ -1,4 +1,3 @@\n keep\n-a\n-b\n+x\n tail\n");
        let split = split_rows(&rows);
        let cells = |pick: fn(&SplitRow) -> &SplitCell| -> Vec<&SplitCell> {
            split
                .iter()
                .filter_map(|r| match r {
                    SplitRow::Pair { .. } => Some(pick(r)),
                    _ => None,
                })
                .collect()
        };
        let lefts = cells(|r| match r {
            SplitRow::Pair { left, .. } => left,
            _ => unreachable!(),
        });
        let rights = cells(|r| match r {
            SplitRow::Pair { right, .. } => right,
            _ => unreachable!(),
        });
        assert_eq!(lefts[0].row.as_ref().map(|r| r.text.as_str()), Some("keep"), "context pairs with itself");
        assert_eq!(rights[0].row.as_ref().map(|r| r.text.as_str()), Some("keep"));
        assert_eq!(lefts[1].row.as_ref().map(|r| r.text.as_str()), Some("a"));
        assert_eq!(rights[1].row.as_ref().map(|r| r.text.as_str()), Some("x"));
        assert_eq!(lefts[2].row.as_ref().map(|r| r.text.as_str()), Some("b"), "the long side keeps its rows");
        assert!(rights[2].row.is_none(), "the short side is padded after its rows");
        assert_eq!(lefts.len(), 4, "keep, a, b, tail");
        assert_eq!(rights.len(), 4);
    }

    #[test]
    fn hunk_headers_keep_their_unified_index_for_navigation() {
        let rows = parse("--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+b\n");
        let split = split_rows(&rows);
        // The header is the first split row with its unified-list index.
        assert!(matches!(split[0], SplitRow::Header { index: 2, .. }));
        let (index, header) = match &split[0] {
            SplitRow::Header { index, row } => (*index, row),
            _ => unreachable!(),
        };
        assert_eq!(rows[index].kind, RowKind::HunkHeader);
        assert_eq!(header.kind, RowKind::HunkHeader);
    }

    #[test]
    fn numbers_stay_on_their_own_side() {
        // Removed keeps its old number on the left; added its new one on
        // the right, like the reference's per-side gutters.
        let rows = parse("--- a/f\n+++ b/f\n@@ -2 +2 @@\n-old\n+new\n");
        let split = split_rows(&rows);
        let (left, right) = match &split[1] {
            SplitRow::Pair { left, right } => (left, right),
            _ => unreachable!(),
        };
        assert_eq!(left.row.as_ref().and_then(|r| r.old_line), Some(2));
        assert_eq!(left.row.as_ref().and_then(|r| r.new_line), None);
        assert_eq!(right.row.as_ref().and_then(|r| r.new_line), Some(2));
        assert_eq!(right.row.as_ref().and_then(|r| r.old_line), None);
    }

    #[test]
    fn meta_and_notes_stay_out_of_the_split() {
        let rows = parse("diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+b\n");
        let split = split_rows(&rows);
        assert!(split.iter().all(|r| match r {
            SplitRow::Header { row, .. } => row.kind == RowKind::HunkHeader,
            SplitRow::Pair { .. } => true,
        }));
        assert_eq!(split.len(), 2, "header + one pair only");
    }

    #[test]
    fn change_runs_across_two_hunks_flush_per_hunk() {
        // The flush happens at each hunk header too, so a hunk's changes
        // never bleed into the next one's pairs.
        let rows = parse("--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+b\n@@ -5 +5 @@\n-c\n+d\n");
        let split = split_rows(&rows);
        let headers = split.iter().filter(|r| matches!(r, SplitRow::Header { .. })).count();
        assert_eq!(headers, 2);
        assert_eq!(split.len(), 4, "two headers, one pair each");
    }

    fn context_run(top: usize, tail: usize) -> Vec<DiffRow> {
        // One hunk, `top` context pairs above a one-line change and `tail`
        // below: a run of 12+ folds under margin 3 / minSize 6
        // (DiffEditor.tsx:905).
        let mut text = String::from("--- a/f\n+++ b/f\n@@ -1,9 +1,9 @@\n");
        for i in 0..top {
            text.push_str(&format!(" top{i}\n"));
        }
        text.push_str("-old\n+new\n");
        for i in 0..tail {
            text.push_str(&format!(" tail{i}\n"));
        }
        parse(&text)
    }

    #[test]
    fn collapse_folds_long_unchanged_runs_with_margins() {
        // 12 context pairs on each side of a change: 3 stay, 6 fold, 3 stay
        // (the reference's margin 3 / minSize 6, DiffEditor.tsx:905).
        let rows = context_run(12, 12);
        let (lines, folds) = split_lines(&rows, true, None);
        assert_eq!(folds.len(), 2, "one fold per long run");
        assert_eq!(folds[0].hidden, 6, "inner gap: margin at both edges");
        assert_eq!(folds[1].hidden, 9, "trailing gap: head margin only, the rest hides");
        assert!(
            lines.iter().filter(|l| matches!(l, SplitLine::Fold { .. })).count() == 2,
            "each fold line replaces its hidden run"
        );
        // Header, 3 + fold + 3, change, 3 + fold: the trailing run keeps
        // no tail margin (the list ends under the fold).
        assert_eq!(lines.len(), 13);
        let unfolded = split_lines(&rows, false, None).0.len();
        assert_eq!(unfolded, 1 + 25, "unfolded: header, 24 pairs, change");
    }

    #[test]
    fn short_gaps_never_fold() {
        // 5 context pairs each side: below the fold threshold, every line
        // stays.
        let rows = context_run(5, 5);
        let (lines, folds) = split_lines(&rows, true, None);
        assert!(folds.is_empty());
        assert_eq!(lines.len(), split_lines(&rows, false, None).0.len());
        assert!(lines.iter().all(|l| matches!(l, SplitLine::Row { .. })));
    }

    #[test]
    fn no_collapse_keeps_every_line() {
        // With the toggle off the long run stays fully visible.
        let rows = context_run(20, 20);
        let (lines, folds) = split_lines(&rows, false, None);
        assert!(folds.is_empty());
        assert!(lines.iter().all(|l| matches!(l, SplitLine::Row { .. })));
    }

    #[test]
    fn a_trailing_gap_folds_with_its_head_margin() {
        // Context to the end of the file: head margin then the fold.
        let rows = context_run(0, 14);
        let (lines, folds) = split_lines(&rows, true, None);
        assert_eq!(folds.len(), 1);
        assert_eq!(folds[0].hidden, 11, "14 tail pairs: 3 margin, 11 folded");
        assert!(matches!(lines.last(), Some(SplitLine::Fold { .. })));
    }
}
