//! Code folding enablement (S8): backend fold ranges pushed into the kit
//! editor, TS `cm/folding.ts`'s backend-feed half.
//!
//! The TS side splits folding in two: `document.ts` fetches `doc_folding`
//! (tree-sitter/LSP ranges, backend `ide-language/src/syntax/folding.rs`)
//! after open and debounced (450ms) after edits, and pushes them into CM6
//! through the `setBackendFolds` state effect; CodeMirror merges them with
//! its own syntax folds and owns the chevron gutter, the placeholders and
//! the fold/unfold commands (`foldAtCaret` / `unfoldAtCaret` walk the
//! candidate ranges, `collapseAll`/`expandAll` map over them).
//!
//! The kit owns the same rendering half: `EditorState::fold_candidates`
//! feeds the chevron gutter, `set_folded` / `fold_all` / `unfold_all`
//! drive the projection (gpui-base state.rs:14275-14334), and a fold hides
//! `start_line + 1 ..= end_line - 1` so both bracket lines stay visible
//! (fold_map.rs:347-352 — IDEA's same keep-the-delimiters rule). What the
//! port must add is the feed: the backend ranges translated to kit
//! `FoldRange`s, asked for on open and re-asked debounced after every edit
//! batch, plus the caret's candidate for code.fold (the innermost
//! candidate containing the caret that is not folded yet, `enclosingFoldRange`).
//!
//! Sibling surfaces live elsewhere: gutter chevrons, the folded-chip
//! painting and the mouse fold toggle are the kit's; `code.foldAll` /
//! `code.unfoldAll` shell arms call the kit's `fold_all`/`unfold_all`
//! through the drain (hookpoint specs in this chunk's report, rhino
//! applies). This file owns the translation + the feed + the caret math.

use gpui_kit::component::input::FoldRange;
use ide_core::DocId;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::sync::Arc;

/// `REFRESH_DELAY`, document.ts:148: the debounce between an edit batch and
/// the re-fetch of folding ranges (and outline/highlights in TS).
pub const REFRESH_DELAY_MS: u64 = 450;

/// The pure command the pane's feed runs on the host runtime: `doc_folding`
/// (commands.rs:182), the same op `backend.folding` wraps in TS
/// (backend.ts:121 → `commands.docFolding`).
pub async fn folding_at(host: &Arc<Host>, doc: DocId) -> ide_core::IdeResult<Vec<ide_language::FoldRange>> {
    ide_host::ops::doc::doc_folding(host, WindowRegistry::MAIN, doc).await
}

/// Backend `FoldKind` → kit candidate kind tag. The kit's `FoldRange`
/// carries lines only (no kind), but the kinds decide `foldByDefault`
/// (document.ts:741-769: imports, file-header/doc comments, Go short
/// blocks) and S4-adjacent features (sticky scroll keeps header lines);
/// the port keeps the kind with the candidate list so those consumers can
/// filter without a second host round-trip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CandidateKind {
    Region,
    Comment,
    Imports,
    Compact,
}

impl From<ide_language::FoldKind> for CandidateKind {
    fn from(kind: ide_language::FoldKind) -> Self {
        match kind {
            ide_language::FoldKind::Region => CandidateKind::Region,
            ide_language::FoldKind::Comment => CandidateKind::Comment,
            ide_language::FoldKind::Imports => CandidateKind::Imports,
            ide_language::FoldKind::Compact => CandidateKind::Compact,
        }
    }
}

/// One backend range kept with its kind, the port's `BackendFold` minus the
/// offset math CM6 needed (the kit works in lines natively).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldCandidate {
    pub range: FoldRange,
    pub kind: CandidateKind,
}

/// `foldsFromRanges` (cm/folding.ts:105-137) reduced to the line world:
/// drop ranges that do not fit the document (the backend may answer for a
/// version newer than the pane's text — the TS check `r.start_line + 1 >
/// lines || r.end_line + 1 > lines || r.end_line <= r.start_line`), clamp
/// nothing else, and sort outer-first (TS sorts by `from` ascending, then
/// longer `to` first; for line-based ranges, same order by start_line then
/// descending end_line) so the innermost-enclosing walk below finds the
/// tightest region first.
///
/// The offset-level refinements TS layers on top (Allman header start,
/// import-statement head start, trailing-delimiter visibility, comment
/// placeholder folds) shape what the *fold hides at the character level*
/// inside CodeMirror; the kit's fold always hides whole middle lines of
/// the range, so they have no equivalent here and are out of scope.
pub fn fold_candidates(ranges: &[ide_language::FoldRange], line_count: usize) -> Vec<FoldCandidate> {
    let mut out: Vec<FoldCandidate> = ranges
        .iter()
        .filter(|r| {
            let start = r.start_line as usize;
            let end = r.end_line as usize;
            start < line_count && end < line_count && end > start
        })
        .map(|r| FoldCandidate {
            range: FoldRange::new(r.start_line as usize, r.end_line as usize),
            kind: CandidateKind::from(r.kind),
        })
        .collect();
    // start ascending, then longer (outer) ranges first at equal starts.
    out.sort_by(|a, b| {
        a.range.start_line.cmp(&b.range.start_line).then_with(|| b.range.end_line.cmp(&a.range.end_line))
    });
    out
}

/// The same candidates as kit `FoldRange`s, what
/// `EditorState::apply_highlighter_fold_candidates` (gpui-base
/// state.rs:1275) takes: the pane pushes these after every fetch.
pub fn kit_ranges(candidates: &[FoldCandidate]) -> Vec<FoldRange> {
    candidates.iter().map(|c| c.range).collect()
}

/// `enclosingFoldRange` (cm/folding.ts:216-238) in the line world: the
/// innermost NOT-yet-folded candidate that contains the caret — the one on
/// the caret's own line first, then enclosing ones above it. TS scans
/// upwards line by line (MAX_SCAN_LINES = 2000); over sorted candidates
/// the same answer is "smallest containing range whose fold is not
/// applied", which the walk below computes without the line scan.
/// Takes the kit's own `FoldRange`s (`EditorState::fold_candidates`), so
/// the pane reads the live, edit-adjusted set rather than its backend copy.
///
/// `folded_start_lines` are the `start_line`s of the currently folded
/// candidates, the state CM's `foldedRanges(state)` provided in TS.
pub fn enclosing_fold(candidates: &[FoldRange], caret_line: usize, folded_start_lines: &[usize]) -> Option<FoldRange> {
    candidates
        .iter()
        .filter(|c| {
            // Containing: the caret line is inside the range, the caret's
            // own header line included (TS's onCaretLine first pass).
            c.start_line <= caret_line && caret_line <= c.end_line && !folded_start_lines.contains(&c.start_line)
        })
        // Smallest range wins: the kit forbids two candidates at one start
        // line (fold_map "unique start_line"), so at any caret the
        // containing candidates differ only in end_line.
        .min_by_key(|c| c.end_line - c.start_line)
        .copied()
}

/// `foldToExpand` (cm/folding.ts:248-267) in the line world: the visible
/// fold to expand at the caret — the outermost folded range containing
/// it, else a fold starting on its line. Used by code.unfold's arm and the
/// folded-chip click path.
pub fn fold_to_expand(candidates: &[FoldRange], caret_line: usize, folded_start_lines: &[usize]) -> Option<FoldRange> {
    let folded = |start: usize| folded_start_lines.contains(&start);
    let mut containing: Option<FoldRange> = None;
    let mut on_line: Option<FoldRange> = None;
    for c in candidates {
        if !folded(c.start_line) {
            continue;
        }
        if c.start_line <= caret_line && caret_line <= c.end_line {
            if containing.is_none_or(|r| c.end_line - c.start_line > r.end_line - r.start_line) {
                containing = Some(*c);
            }
        } else if c.start_line == caret_line
            && on_line.is_none_or(|r| c.end_line - c.start_line > r.end_line - r.start_line)
        {
            on_line = Some(*c);
        }
    }
    containing.or(on_line)
}

/// The start lines to fold for `collapseAllEffects` (cm/folding.ts:
/// 456-468) reduced to the kit's `fold_all` precondition: TS filters out
/// already-folded regions; the kit's `fold_all` sets the folded set
/// wholesale (display_map `set_folded_lines` clears first), so the port
/// only needs the not-yet-folded gate when the selection-scoped variant
/// arrives (selection scope is S9-adjacent; the shell arm folds all).
pub fn unfoldable_starts(candidates: &[FoldRange], folded_start_lines: &[usize]) -> Vec<usize> {
    candidates.iter().filter(|c| !folded_start_lines.contains(&c.start_line)).map(|c| c.start_line).collect()
}

/// Stale-answer guard, `refresh()`'s `counter !== this.changeCounter`
/// (document.ts:714-718): a fetch that left before an edit batch and lands
/// after it describes the wrong text. The pane stamps each request with
/// the edit counter and drops answers whose stamp no longer matches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RefreshGuard {
    counter: u64,
}

impl RefreshGuard {
    pub fn new() -> Self {
        Self { counter: 0 }
    }

    /// Bump on every edit batch: answers stamped with older counters are
    /// stale however quickly they arrive.
    pub fn edited(&mut self) {
        self.counter += 1;
    }

    pub fn stamp(&self) -> u64 {
        self.counter
    }

    /// Whether an answer stamped `stamp` still matches the current text.
    pub fn still_current(&self, stamp: u64) -> bool {
        stamp == self.counter
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_language::FoldKind;

    fn backend(start: u32, end: u32, kind: FoldKind) -> ide_language::FoldRange {
        ide_language::FoldRange { start_line: start, end_line: end, kind }
    }

    #[test]
    fn filters_ranges_outside_the_document() {
        let out = fold_candidates(
            &[backend(0, 2, FoldKind::Region), backend(9, 20, FoldKind::Region), backend(3, 1, FoldKind::Region)],
            10,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].range, FoldRange::new(0, 2));
    }

    #[test]
    fn sorts_outer_first_and_inner_after() {
        let out = fold_candidates(
            &[backend(4, 5, FoldKind::Region), backend(2, 9, FoldKind::Region), backend(2, 6, FoldKind::Region)],
            10,
        );
        let starts: Vec<(usize, usize)> = out.iter().map(|c| (c.range.start_line, c.range.end_line)).collect();
        // start ascending; at equal starts the longer (outer) first.
        assert_eq!(starts, vec![(2, 9), (2, 6), (4, 5)]);
    }

    #[test]
    fn kind_maps_one_to_one() {
        let out = fold_candidates(
            &[
                backend(0, 1, FoldKind::Comment),
                backend(2, 3, FoldKind::Imports),
                backend(4, 6, FoldKind::Compact),
                backend(7, 8, FoldKind::Region),
            ],
            10,
        );
        let kinds: Vec<CandidateKind> = out.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            vec![CandidateKind::Comment, CandidateKind::Imports, CandidateKind::Compact, CandidateKind::Region]
        );
    }

    #[test]
    fn kit_ranges_drop_the_kind() {
        let candidates = fold_candidates(&[backend(0, 4, FoldKind::Region), backend(1, 2, FoldKind::Comment)], 10);
        let ranges = kit_ranges(&candidates);
        assert_eq!(ranges, vec![FoldRange::new(0, 4), FoldRange::new(1, 2)]);
    }

    #[test]
    fn enclosing_fold_prefers_the_caret_line_then_innermost() {
        let candidates = kit_ranges(&fold_candidates(
            &[backend(0, 9, FoldKind::Region), backend(2, 6, FoldKind::Region), backend(4, 5, FoldKind::Region)],
            10,
        ));
        // Caret inside the innermost region: tightest wins (TS scans up and
        // returns the first foldable at the caret's line).
        assert_eq!(enclosing_fold(&candidates, 4, &[]), Some(FoldRange::new(4, 5)));
        // Caret on the middle region's body: that region, not the outer one.
        assert_eq!(enclosing_fold(&candidates, 3, &[]), Some(FoldRange::new(2, 6)));
        // Header line of the outer region counts as containing it.
        assert_eq!(enclosing_fold(&candidates, 0, &[]), Some(FoldRange::new(0, 9)));
    }

    #[test]
    fn enclosing_fold_skips_already_folded() {
        let candidates =
            kit_ranges(&fold_candidates(&[backend(0, 9, FoldKind::Region), backend(2, 6, FoldKind::Region)], 10));
        // The inner region folded: the caret inside it falls to the outer
        // one, the not-yet-folded enclosing region (TS's isFolded check).
        assert_eq!(enclosing_fold(&candidates, 3, &[2]), Some(FoldRange::new(0, 9)));
        // Both folded: nothing to fold (expand is the next action).
        assert_eq!(enclosing_fold(&candidates, 3, &[0, 2]), None);
    }

    #[test]
    fn fold_to_expand_takes_the_outermost_containing() {
        let candidates =
            kit_ranges(&fold_candidates(&[backend(0, 9, FoldKind::Region), backend(2, 6, FoldKind::Region)], 10));
        // Caret inside both (inner hidden within the outer): the outer one
        // expands, exactly foldToExpand's `containing ?? onLine`.
        assert_eq!(fold_to_expand(&candidates, 3, &[0, 2]), Some(FoldRange::new(0, 9)));
        // Only the inner folded: that is the containing one.
        assert_eq!(fold_to_expand(&candidates, 3, &[2]), Some(FoldRange::new(2, 6)));
        // Caret on a folded region's header line, not inside a bigger one.
        assert_eq!(fold_to_expand(&candidates, 2, &[2]), Some(FoldRange::new(2, 6)));
        // Nothing folded: nothing to expand.
        assert_eq!(fold_to_expand(&candidates, 3, &[]), None);
    }

    #[test]
    fn unfoldable_starts_skip_folded_candidates() {
        let candidates = kit_ranges(&fold_candidates(
            &[backend(0, 4, FoldKind::Region), backend(1, 2, FoldKind::Comment), backend(6, 8, FoldKind::Imports)],
            10,
        ));
        assert_eq!(unfoldable_starts(&candidates, &[1]), vec![0, 6]);
    }

    #[test]
    fn refresh_guard_drops_stale_answers() {
        let mut guard = RefreshGuard::new();
        let stamp = guard.stamp();
        assert!(guard.still_current(stamp));
        guard.edited();
        assert!(!guard.still_current(stamp));
        assert!(guard.still_current(guard.stamp()));
    }

    #[test]
    fn refresh_delay_matches_ts() {
        assert_eq!(REFRESH_DELAY_MS, 450);
    }
}
