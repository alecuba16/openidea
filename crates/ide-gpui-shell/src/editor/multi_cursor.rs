//! Multi-cursor occurrence math (editing.ts nextOccurrence /
//! selectAllOccurrences / unselectOccurrence): the pure range walking the
//! pane's arms run on the kit editor's state. The kit owns the
//! multi-selection model itself (gpui-base `Selections`, `add_selection`,
//! and typed edits applied to every range bottom-up through
//! `replace_text_in_ranges`), so the shell only decides which ranges to
//! add or drop.

use gpui_kit::component::input::{Rope, RopeExt};
use std::ops::Range;

/// editing.ts identifierAt: the word around the caret, the kit's
/// `word_range` (identifier characters). Byte offsets.
pub fn word_range(text: &Rope, offset: usize) -> Option<Range<usize>> {
    text.word_range(offset)
}

/// editing.ts isWholeWord: the match's neighbours are not word characters.
pub fn is_whole_word(text: &Rope, from: usize, to: usize) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let before = from > 0 && text.char_at(from - 1).is_some_and(is_word);
    let after = text.char_at(to).is_some_and(is_word);
    !(before || after)
}

/// editing.ts matches(): every range of `needle` in `text` at-or-after
/// `from`, whole-word filtered when asked, in document order.
pub fn matches(text: &Rope, needle: &str, from: usize, whole_words: bool) -> Vec<Range<usize>> {
    let len = text.len();
    let mut out = Vec::new();
    if needle.is_empty() || len < needle.len() {
        return out;
    }
    let mut i = from.min(len);
    while let Some(hit) = text.slice(i..len).to_string().find(needle) {
        let start = i + hit;
        let end = start + needle.len();
        if !whole_words || is_whole_word(text, start, end) {
            out.push(start..end);
        }
        i = end.max(start + 1);
    }
    out
}

/// One occurrence step's decision, editing.ts nextOccurrence's returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OccurrenceOutcome {
    /// Bare caret on a word: the word became the (only) selection.
    Selected(Range<usize>),
    /// A range was added for the next occurrence.
    Added(Range<usize>),
    /// No further occurrence exists.
    NotFound,
    /// Nothing at the caret to select (editing.ts "none").
    None,
}

/// editing.ts nextOccurrence against the current selection: from a bare
/// caret the word at the caret is selected (whole words), else the next
/// occurrence of the selected text after the selection is added, wrapping
/// around, unless every occurrence is already selected. `selected` is the
/// active selection, `others` the rest of the ranges.
pub fn next_occurrence(
    text: &Rope,
    selected: &Range<usize>,
    others: &[Range<usize>],
    whole_words_run: Option<bool>,
) -> OccurrenceOutcome {
    if selected.is_empty() {
        return match word_range(text, selected.start) {
            Some(word) => OccurrenceOutcome::Selected(word),
            None => OccurrenceOutcome::None,
        };
    }
    let whole_words = whole_words_run.unwrap_or(false);
    let needle = text.slice(selected.clone()).to_string();
    let has = |r: &Range<usize>| r == selected || others.iter().any(|o| o == r);
    if let Some(hit) = matches(text, &needle, selected.end, whole_words).into_iter().find(|m| !has(m)) {
        return OccurrenceOutcome::Added(hit);
    }
    // editing.ts's SearchCursor wraps to the document start.
    match matches(text, &needle, 0, whole_words).into_iter().find(|m| !has(m)) {
        Some(hit) => OccurrenceOutcome::Added(hit),
        None => OccurrenceOutcome::NotFound,
    }
}

/// editing.ts selectAllOccurrences: every occurrence of the selection
/// (or of the word at a bare caret, whole words), document order, plus
/// the main index (the range that equals the current selection).
pub fn select_all_occurrences(text: &Rope, selected: &Range<usize>) -> Option<(Vec<Range<usize>>, usize)> {
    let (needle, whole_words, main) = if selected.is_empty() {
        let word = word_range(text, selected.start)?;
        let needle = text.slice(word.clone()).to_string();
        (needle, true, word)
    } else {
        let needle = text.slice(selected.clone()).to_string();
        (needle, false, selected.clone())
    };
    let ranges = matches(text, &needle, 0, whole_words);
    if ranges.is_empty() {
        return None;
    }
    let main_index = ranges.iter().position(|r| r == &main).unwrap_or(0);
    Some((ranges, main_index))
}

/// editing.ts unselectOccurrence's main pick: with the removed range gone,
/// the new main is the one closest before it, else the last.
pub fn main_after_unselect(ranges: &[Range<usize>], removed_from: usize) -> usize {
    for (i, r) in ranges.iter().enumerate().rev() {
        if r.start < removed_from {
            return i;
        }
    }
    ranges.len().saturating_sub(1)
}

/// The pane's per-run occurrence state (editing.ts occurrenceSearch): the
/// whole-word flag set when the run started from a bare caret's word.
#[derive(Clone, Debug, Default)]
pub struct OccurrenceRun {
    pub whole_words: bool,
}

#[cfg(test)]
mod tests {
    use super::{
        OccurrenceOutcome::{Added, NotFound, Selected},
        *,
    };

    fn rope(text: &str) -> Rope {
        Rope::from_str(text)
    }

    #[test]
    fn word_range_spans_the_carets_word() {
        let text = rope("fn foo(bar: u32) {}");
        assert_eq!(word_range(&text, 4), Some(3..6));
        assert_eq!(word_range(&text, 7), Some(7..10));
        assert_eq!(word_range(&text, 11), None);
    }

    #[test]
    fn bare_caret_selects_the_word() {
        let text = rope("foo bar foo");
        assert_eq!(next_occurrence(&text, &(0..0), &[], Option::<bool>::None), Selected(0..3));
    }

    #[test]
    fn next_occurrence_adds_the_following_match_then_wraps() {
        let text = rope("foo bar foo baz foo");
        assert_eq!(next_occurrence(&text, &(0..3), &[], Option::<bool>::None), Added(8..11));
        let other = 8..11;
        assert_eq!(next_occurrence(&text, &(0..3), std::slice::from_ref(&other), Option::<bool>::None), Added(16..19));
        let others = [8..11, 16..19];
        assert_eq!(next_occurrence(&text, &(0..3), &others, Option::<bool>::None), NotFound);
    }

    #[test]
    fn whole_word_run_skips_subwords() {
        let text = rope("foo foobar foo");
        assert_eq!(next_occurrence(&text, &(0..3), &[], Some(true)), Added(11..14));
    }

    #[test]
    fn select_all_from_a_selection_lists_every_match_in_order() {
        let text = rope("a b a c a");
        let (ranges, main) = select_all_occurrences(&text, &(0..1)).unwrap();
        assert_eq!(ranges, vec![0..1, 4..5, 8..9]);
        assert_eq!(main, 0);
    }

    #[test]
    fn select_all_from_a_bare_caret_is_whole_word() {
        let text = rope("foo foobar");
        let (ranges, _) = select_all_occurrences(&text, &(0..0)).unwrap();
        assert_eq!(ranges, vec![0..3]);
    }

    #[test]
    fn unselect_main_picks_the_closest_before_else_the_last() {
        let ranges = vec![0..1, 4..5, 8..9];
        assert_eq!(main_after_unselect(&ranges, 8), 1);
        assert_eq!(main_after_unselect(&ranges, 0), 2);
    }
}
