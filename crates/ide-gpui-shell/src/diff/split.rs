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

/// The unified rows as split lines. Meta and note rows stay out (the split
/// view shows content only); each hunk becomes its header band followed by
/// pairs. Context rows pair one to one; within a run of changes the removed
/// rows make the left side, the added rows the right, and the short side is
/// padded with fillers so the block's sides line up.
pub fn split_rows(rows: &[DiffRow]) -> Vec<SplitRow> {
    let mut out = Vec::new();
    let mut pending: Vec<DiffRow> = Vec::new();
    let flush = |pending: &mut Vec<DiffRow>, out: &mut Vec<SplitRow>| {
        if pending.is_empty() {
            return;
        }
        let removed: Vec<DiffRow> = pending.iter().filter(|r| r.kind == RowKind::Removed).cloned().collect();
        let added: Vec<DiffRow> = pending.iter().filter(|r| r.kind == RowKind::Added).cloned().collect();
        // Equal runs pair row for row; the longer side's tail faces fillers.
        for i in 0..removed.len().max(added.len()) {
            out.push(SplitRow::Pair {
                left: SplitCell { row: removed.get(i).cloned() },
                right: SplitCell { row: added.get(i).cloned() },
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
                    left: SplitCell { row: Some(row.clone()) },
                    right: SplitCell { row: Some(row.clone()) },
                });
            }
            RowKind::Added | RowKind::Removed => pending.push(row.clone()),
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
}
