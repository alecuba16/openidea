//! Sort Lines / Reverse Lines (lines.ts `rewrite` family): the selected
//! lines, or the whole file without a selection, reordered in one atomic
//! edit with the selection mapped across the reordered text. Pure range
//! math the pane's arm runs on the kit editor's state (multi_cursor.rs's
//! shape): byte offsets, LF line indices the kit's `RopeExt` counts —
//! the same line model as CodeMirror (`lines_len` = `doc.lines`,
//! `line_end_offset` = `line.to`, break excluded).
//!
//! 3909f3bd0's fix lives in [`map_pos`]'s use: the range's start and end
//! are mapped (start with left bias, end with right bias) and the
//! original direction restored, so a backward selection survives the
//! reorder instead of coming back with its ends swapped onto the wrong
//! lines (which made the next Reverse Lines act on the whole file).

use gpui_kit::component::input::{Rope, RopeExt};
use std::ops::Range;

/// Which line reorder `code.sortLines` / `code.reverseLines` runs
/// (lines.ts `sortLinesSpec` / `reverseLinesSpec`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reorder {
    Sort,
    Reverse,
}

/// lines.ts `blocks`: one whole-line block per non-empty selection range
/// (a selection ending at a line start does not include that line,
/// adjacent or overlapping blocks merged), or the document without a
/// selection — the empty line after a final newline stays last (the
/// block ends at the previous line's end, break excluded).
pub fn blocks(text: &Rope, selections: &[Range<usize>]) -> Vec<Range<usize>> {
    let non_empty: Vec<&Range<usize>> = selections.iter().filter(|r| !r.is_empty()).collect();
    if non_empty.is_empty() {
        let lines = text.lines_len();
        // doc.line(doc.lines) empty && doc.lines > 1: end at line(lines-1).
        let to = if lines > 1 && text.line_len(lines - 1) == 0 { text.line_end_offset(lines - 2) } else { text.len() };
        return std::iter::once(0..to).collect();
    }
    let mut out: Vec<Range<usize>> = Vec::new();
    for r in non_empty {
        let first_row = text.offset_to_point(r.start).row;
        let mut last_row = text.offset_to_point(r.end).row;
        // lineAt(r.to).from === r.to ? r.to - 1 : r.to, only when r.to > r.from.
        if r.end > r.start && text.line_start_offset(last_row) == r.end && last_row > first_row {
            last_row -= 1;
        }
        let block = text.line_start_offset(first_row)..text.line_end_offset(last_row);
        if let Some(prev) = out.last_mut()
            && block.start <= prev.end
        {
            prev.end = prev.end.max(block.end);
        } else {
            out.push(block);
        }
    }
    out
}

/// One block's reordered text (lines.ts `rewrite`'s per-block arm):
/// `None` when the block is a single line or the transform changes
/// nothing.
fn block_rewrite(text: &Rope, block: &Range<usize>, reorder: Reorder) -> Option<String> {
    let slice = text.slice(block.start..block.end).to_string();
    let mut lines: Vec<&str> = slice.split('\n').collect();
    if lines.len() < 2 {
        return None;
    }
    match reorder {
        Reorder::Sort => lines.sort_by(|a, b| by_code_unit(a, b)),
        Reorder::Reverse => lines.reverse(),
    }
    let next = lines.join("\n");
    (next != slice).then_some(next)
}

/// lines.ts `byCodeUnit`: plain UTF-16 code-unit order, as IDEA sorts
/// (`String.compareTo`): every uppercase letter before every lowercase
/// one. The port compares Rust strings (code points): ASCII keeps the
/// same order, and no valid text puts a code unit below its surrogate's
/// high half here, so the orders agree.
pub fn by_code_unit(a: &str, b: &str) -> std::cmp::Ordering {
    a.cmp(b)
}

/// The whole reorder (lines.ts `rewrite`): the per-block replacements and
/// the selection to restore — the mapped range with its direction when a
/// selection exists (the 3909f3bd0 fix), else the mapped caret a
/// transaction without `selection` lands on. `None` when nothing
/// changes. `changes` come back sorted, disjoint, as the TS's ChangeSet
/// keeps them.
pub fn reorder_spec(
    text: &Rope,
    selections: &[Range<usize>],
    cursor: usize,
    reversed: bool,
    reorder: Reorder,
) -> Option<ReorderSpec> {
    let had_selection = selections.iter().any(|r| !r.is_empty());
    let mut changes: Vec<(Range<usize>, String)> = Vec::new();
    for b in blocks(text, selections) {
        if let Some(next) = block_rewrite(text, &b, reorder) {
            changes.push((b, next));
        }
    }
    if changes.is_empty() {
        return None;
    }
    let spec = if had_selection {
        // The fix (lines.ts:55-58): map the range's ends, then restore
        // the direction — from/to, not anchor/head.
        let r = selections.iter().find(|r| !r.is_empty())?;
        let from = map_pos(r.start, &changes, false);
        let to = map_pos(r.end, &changes, true);
        ReorderSpec { changes, selection: Some((from..to, reversed)), caret: None }
    } else {
        // No `selection` in the TS's transaction spec: CodeMirror maps the
        // caret through the change set with left bias.
        let caret = map_pos(cursor, &changes, false);
        ReorderSpec { changes, selection: None, caret: Some(caret) }
    };
    Some(spec)
}

/// One reorder's outcome: the replacements (old range, new text) plus the
/// selection or caret to land on afterwards.
pub struct ReorderSpec {
    pub changes: Vec<(Range<usize>, String)>,
    /// The mapped selection range and whether it stays backward.
    pub selection: Option<(Range<usize>, bool)>,
    /// Where the caret lands without a selection.
    pub caret: Option<usize>,
}

/// CodeMirror ChangeDesc.mapPos over the sorted, disjoint `changes`:
/// positions before a change stay, positions past it shift by its delta,
/// positions inside take the `assoc` side. `assoc` false is `-1` (left
/// bias), true is `1` (right bias).
fn map_pos(pos: usize, changes: &[(Range<usize>, String)], assoc: bool) -> usize {
    let mut delta = 0usize;
    for (range, next) in changes {
        let (from, to) = (range.start, range.end);
        let insert_len = next.len();
        if pos < from {
            return pos + delta;
        }
        if pos == from {
            // pos == posA in CM's section walk: the change's start, both
            // sides — a pure insert with right bias keeps its end instead.
            return if from == to && assoc { from + delta + insert_len } else { from + delta };
        }
        if pos < to {
            return if assoc { from + delta + insert_len } else { from + delta };
        }
        delta = delta.wrapping_add(insert_len).wrapping_sub(to - from);
    }
    pos + delta
}

#[cfg(test)]
// A selection is a list of ranges, so a test that exercises one cursor or one
// selection legitimately builds a one-element list of ranges.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn rope(text: &str) -> Rope {
        Rope::from_str(text)
    }

    fn apply(doc: &str, sel: &[Range<usize>], reorder: Reorder) -> Option<String> {
        let text = rope(doc);
        let cursor = sel.first().map(|r| r.end).unwrap_or(0);
        let spec = reorder_spec(&text, sel, cursor, false, reorder)?;
        let mut out = doc.to_string();
        for (range, next) in spec.changes.iter().rev() {
            out.replace_range(range.start..range.end, next);
        }
        Some(out)
    }

    /// lines.test.ts "sorts the whole file without a selection".
    #[test]
    fn sorts_the_whole_file_without_a_selection() {
        let cursor_only = [0..0];
        assert_eq!(apply("c\na\nb", &cursor_only, Reorder::Sort).as_deref(), Some("a\nb\nc"));
        assert_eq!(apply("c\na\nb", &cursor_only, Reorder::Reverse).as_deref(), Some("b\na\nc"));
        assert_eq!(apply("c\nb\na\n", &cursor_only, Reorder::Sort).as_deref(), Some("a\nb\nc\n"));
        assert_eq!(apply("c\nb\na\n", &cursor_only, Reorder::Reverse).as_deref(), Some("a\nb\nc\n"));
    }

    /// lines.test.ts "sorts only the selected lines (a selection ending
    /// at a line start excludes that line)".
    #[test]
    fn sorts_only_the_selected_lines() {
        let doc = "z\nc\nb\na\ny";
        let text = rope(doc);
        let selection = [2..8];
        assert_eq!(blocks(&text, &selection), vec![2..7]);
        assert_eq!(apply(doc, &selection, Reorder::Sort).as_deref(), Some("z\na\nb\nc\ny"));
    }

    /// lines.test.ts "%s keeps a backward selection across reordered
    /// lines" (3909f3bd0's fix, both transforms): the selection maps to
    /// the reordered block, backward direction kept, and a second
    /// Reverse Lines restores the document.
    #[test]
    fn keeps_a_backward_selection_across_reordered_lines() {
        for reorder in [Reorder::Sort, Reorder::Reverse] {
            let doc = "top\nccc\naaa\nend";
            let text = rope(doc);
            // EditorSelection.single(9, 4): anchor 9, head 4, backward.
            let backward = [4..9];
            let spec = reorder_spec(&text, &backward, 4, true, reorder).unwrap();
            let (from, to, reversed) = match spec.selection {
                Some((range, reversed)) => (range.start, range.end, reversed),
                None => panic!("selection lost"),
            };
            assert_eq!((from, to, reversed), (4, 11, true));
            let mut out = doc.to_string();
            for (range, next) in spec.changes.iter().rev() {
                out.replace_range(range.start..range.end, next);
            }
            assert_eq!(out, "top\naaa\nccc\nend");
            // The next Reverse Lines through the mapped backward selection
            // restores the document (the bug made it reorder the whole file).
            let after = rope(&out);
            let mapped = [from..to];
            let spec = reorder_spec(&after, &mapped, from, reversed, Reorder::Reverse).unwrap();
            let mut restored = out.clone();
            for (range, next) in spec.changes.iter().rev() {
                restored.replace_range(range.start..range.end, next);
            }
            assert_eq!(restored, doc);
        }
    }

    /// lines.test.ts "handles several selections independently" (the kit
    /// exposes only the active selection, so the pane arm passes one; the
    /// pure spec still handles several).
    #[test]
    fn handles_several_selections_independently() {
        let doc = "b\na\n--\nd\nc";
        assert_eq!(apply(doc, &[0..3, 7..10], Reorder::Sort).as_deref(), Some("a\nb\n--\nc\nd"));
    }

    /// lines.test.ts "sorts by code unit, uppercase before lowercase".
    #[test]
    fn sorts_by_code_unit_uppercase_first() {
        let doc = "\"github:opentofu/tofu-ls\" = \"0.5\"\n\"github:PowerShell/PowerShellEditorServices\" = \"4.7\"";
        assert_eq!(
            apply(doc, &[0..0], Reorder::Sort).as_deref(),
            Some("\"github:PowerShell/PowerShellEditorServices\" = \"4.7\"\n\"github:opentofu/tofu-ls\" = \"0.5\"")
        );
        assert_eq!(apply("b\nB\na\nA\n_\n1", &[0..0], Reorder::Sort).as_deref(), Some("1\nA\nB\n_\na\nb"));
    }

    /// lines.test.ts "does nothing for a single line or an already sorted
    /// block".
    #[test]
    fn does_nothing_for_single_or_sorted() {
        let single = rope("only");
        assert!(reorder_spec(&single, &[0..0], 0, false, Reorder::Sort).is_none());
        let sorted = rope("a\nb");
        assert!(reorder_spec(&sorted, &[0..0], 0, false, Reorder::Sort).is_none());
    }

    /// Without a selection the caret maps through the change (CM's
    /// implicit left-bias mapping): a caret inside the reordered block
    /// lands on the change's start.
    #[test]
    fn maps_the_caret_without_a_selection() {
        let doc = "c\nb\na";
        let text = rope(doc);
        let spec = reorder_spec(&text, &[0..0], 2, false, Reorder::Sort).unwrap();
        assert_eq!(spec.caret, Some(0));
        let spec = reorder_spec(&text, &[0..0], 0, false, Reorder::Sort).unwrap();
        assert_eq!(spec.caret, Some(0));
    }

    /// CM mapPos ground truths: the section walk over sorted disjoint
    /// changes (pos at a change's start stays, inside takes the assoc
    /// side, past it shifts by the delta).
    #[test]
    fn map_pos_matches_codemirror() {
        // change 2..7 -> "a\nb\nc" (same length), doc "z\nc\nb\na\ny".
        let changes = vec![(2..7, "a\nb\nc".to_string())];
        for pos in [1usize, 2, 7, 8, 9] {
            assert_eq!(map_pos(pos, &changes, false), pos, "left bias at {pos}");
            assert_eq!(map_pos(pos, &changes, true), pos, "right bias at {pos}");
        }
        // change 4..11 -> "aaa\nccc" (7 bytes), doc "top\nccc\naaa\nend":
        // from 4 stays, inside 9 takes the assoc side.
        let changes = vec![(4..11, "aaa\nccc".to_string())];
        assert_eq!(map_pos(4, &changes, false), 4);
        assert_eq!(map_pos(9, &changes, true), 11);
        // Two disjoint changes with a length delta (doc "bb\na\n--\nd\nc":
        // "bb\na" 0..4 -> "a\nbb\nx", "d\nc" 8..11 -> "c\nd"): CM maps
        // 5 to 7, 8 to 10, 9 to 10/13, 11 to 13.
        let changes = vec![(0..4, "a\nbb\nx".to_string()), (8..11, "c\nd".to_string())];
        assert_eq!(map_pos(5, &changes, false), 7);
        assert_eq!(map_pos(8, &changes, true), 10);
        assert_eq!(map_pos(9, &changes, false), 10);
        assert_eq!(map_pos(9, &changes, true), 13);
        assert_eq!(map_pos(11, &changes, true), 13);
    }
}
