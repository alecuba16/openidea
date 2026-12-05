//! Sticky scroll (C2): the header lines of the scopes enclosing the first
//! visible line stay pinned above the viewport - TS `cm/stickyScroll.ts`,
//! the IDEA 2023+ / VS Code behaviour.
//!
//! TS splits this in three: `enclosingHeaders` picks the header lines
//! (backend folding ranges when there are any - `kind === "region"` only -
//! else the syntax tree; the port's fallback is indent, the tree's coarse
//! proxy), the `StickyScroll` measure loop grows the pinned stack row by
//! row (`lineBelow(n)`'s enclosings must reach depth `n` or the stack
//! stops), and the DOM pins the rows over the viewport.
//!
//! The port keeps the same split: the header math is here, pure and
//! unit-tested; the pinned paint is a shell overlay layer on the editor
//! island (hookpoint spec in this chunk's report), driven each render from
//! `EditorState::visible_row_range` - the kit's already-public first
//! visible buffer line. Scope ranges come from `folding.rs`'s kind-carrying
//! `FoldCandidate` list (the same feed `code.fold` walks), so sticky needs
//! no second host round-trip; with no feed yet it falls back to indent.
//!
//! Out of scope here: rainbow-bracket colouring of the pinned rows (no
//! rainbow renderer exists yet, C3), and selection painting inside the
//! rows (needs the kit's paint stage, rides the same overlay hook).

use crate::editor::folding::{CandidateKind, FoldCandidate};
use gpui_kit::component::input::{EditorOverlayLayout, EditorOverlayRow};
use gpui_kit::gpui::{App, Bounds, Hsla, SharedString, TextRun, Window, point, size};
use std::rc::Rc;

/// `stickyMaxLines`' default (stickyScroll.ts:23): 5 when no setting
/// provides one.
pub const DEFAULT_MAX_LINES: usize = 5;

/// `stickyLinesMax` bounds (settings pages/editor/general.tsx:998):
/// min 1, max 20.
pub const MIN_MAX_LINES: usize = 1;
pub const MAX_MAX_LINES: usize = 20;

/// Clamps a configured sticky row count into the setting's bounds - TS's
/// `Math.max(1, Math.min(20, v))` (stickyScroll.ts:22).
pub fn clamp_max_lines(configured: usize) -> usize {
    configured.clamp(MIN_MAX_LINES, MAX_MAX_LINES)
}

/// `enclosingHeaders` over the folding feed (stickyScroll.ts:26-55, the
/// `folds?.length` branch): 0-based start lines of the region-kind
/// candidates that contain `line` and start above it, ascending, at most
/// `max`. Candidates must be `fold_candidates`-sorted (start ascending,
/// outer first); the filter works on any order, the ascending output does
/// not depend on it.
pub fn enclosing_scope_headers(candidates: &[FoldCandidate], line: usize, max: usize) -> Vec<usize> {
    let mut headers: Vec<usize> = candidates
        .iter()
        .filter(|c| c.kind == CandidateKind::Region && c.range.start_line < line && c.range.end_line >= line)
        .map(|c| c.range.start_line)
        .collect();
    headers.sort_unstable();
    headers.dedup();
    if headers.len() > max { headers.split_off(headers.len() - max) } else { headers }
}

/// Leading-whitespace width of one line, the indent fallback's scope depth.
/// A tab counts one unit (the same width TS's syntax tree gives its block
/// nodes' first line; only the ordering matters, never the absolute value).
pub fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).count()
}

/// `enclosingHeaders`'s syntax-tree branch in the indent world: a line `l`
/// above `line` is a header when everything strictly between it and
/// `line` is indented deeper than `l` itself (the block it opens encloses
/// `line`), and `l` is shallower than `line`'s own indent. `indents[i]` is
/// `indent_of` of line `i`, the caller precomputes it once per render.
pub fn enclosing_indent_headers(indents: &[u16], line: usize, max: usize) -> Vec<usize> {
    if line == 0 || line >= indents.len() {
        return Vec::new();
    }
    let own = indents[line] as usize;
    // Deepest open scope so far walking up: anything shallower re-scopes.
    let mut threshold = own;
    let mut headers: Vec<usize> = Vec::new();
    for l in (0..line).rev() {
        let depth = indents[l] as usize;
        if depth < threshold {
            headers.push(l);
            threshold = depth;
        }
    }
    headers.reverse();
    if headers.len() > max { headers.split_off(headers.len() - max) } else { headers }
}

/// The `StickyScroll` measure loop (stickyScroll.ts:204-209): `enclosings`
/// holds, for `n = 1..=max`, the enclosing headers of the n-th line below
/// the viewport top. The stack shows `n` rows only when depth `n` exists,
/// so a shallow scope under deep ones never pins stale outer rows.
pub fn sticky_rows(enclosings: &[Vec<usize>], max: usize) -> Vec<usize> {
    let mut rows: Vec<usize> = Vec::new();
    for n in 1..=max {
        let Some(enclosing) = enclosings.get(n - 1) else { break };
        if enclosing.len() < n {
            break;
        }
        rows = enclosing[..n].to_vec();
    }
    rows
}

/// `stickyScrollMargin` (stickyScroll.ts:394-396), the top scroll-margin
/// rule in pixels: the caret's own rows are reserved while the caret sits
/// above where they would stick, otherwise only what sticks now counts.
/// Pure geometry, unit-tested against the TS shape.
pub fn sticky_scroll_margin(caret_top: f64, visible_top: f64, reserve: f64, shown: f64) -> f64 {
    if caret_top < visible_top + reserve { reserve.max(shown) } else { shown }
}

/// stickyScroll's pinned rows as kit overlay rows: one band + shaped line
/// per header, stacked from the code area's top. `theme.island()`-style
/// background hides the code under the pin; the line text is the header's
/// own line. Row n's band covers the y the header's code line would occupy
/// at the top (stickyScroll.ts:394-406's geometry, the shell world's
/// read of it: rows stack down from the top of the code area).
pub fn render_overlay_rows(
    layout: EditorOverlayLayout,
    headers: &[usize],
    line_text: &dyn Fn(usize) -> String,
    fg: Hsla,
    bg: Hsla,
    window: &mut Window,
    _cx: &App,
) -> Vec<EditorOverlayRow> {
    if headers.is_empty() {
        return Vec::new();
    }
    let style = window.text_style();
    let font = style.font();
    let font_size = style.font_size.to_pixels(window.rem_size());
    headers
        .iter()
        .enumerate()
        .map(|(i, header)| {
            let top = layout.code_bounds.origin.y + layout.line_height * i as f32;
            let bounds = Bounds::new(
                point(layout.code_bounds.origin.x, top),
                size(layout.code_bounds.size.width, layout.line_height),
            );
            let text: SharedString = line_text(*header).into();
            let len = text.len().max(1);
            let run = TextRun {
                len,
                font: font.clone(),
                color: fg,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().shape_line(text, font_size, &[run], None);
            EditorOverlayRow { bounds, background: bg, line: Some(line) }
        })
        .collect()
}

/// The overlay renderer the pane registers on its kit editor: reads the
/// pinned headers off the pane each frame (a weak handle to the pane rides
/// the closure) and shapes them. Registered once at load; `None` while
/// sticky is disabled clears the layer.
pub fn overlay_renderer(
    pane: gpui_kit::gpui::WeakEntity<crate::editor::EditorPane>,
    enabled: bool,
    theme: &crate::theme::IslandsTheme,
) -> Option<gpui_kit::component::input::EditorOverlayRenderer> {
    if !enabled {
        return None;
    }
    let fg = theme.palette.fg;
    let bg = theme.island();
    Some(Rc::new(move |layout: EditorOverlayLayout, window: &mut Window, cx: &mut App| {
        let Some(pane) = pane.upgrade() else { return Vec::new() };
        let (headers, text) = {
            let pane = pane.read(cx);
            let headers = pane.sticky_lines(cx);
            let text = match &pane.state {
                crate::editor::PaneState::Ready { doc, .. } => Some(doc.text.clone()),
                _ => None,
            };
            (headers, text)
        };
        let Some(text) = text else { return Vec::new() };
        let lines: Vec<&str> = text.lines().collect();
        render_overlay_rows(
            layout,
            &headers,
            &|row: usize| lines.get(row).copied().unwrap_or("").to_string(),
            fg,
            bg,
            window,
            cx,
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::folding::CandidateKind;
    use gpui_kit::component::input::FoldRange;

    fn candidate(start: usize, end: usize, kind: CandidateKind) -> FoldCandidate {
        FoldCandidate { range: FoldRange::new(start, end), kind }
    }

    fn indents(rows: &[u16]) -> Vec<u16> {
        rows.to_vec()
    }

    #[test]
    fn max_lines_default_matches_ts() {
        assert_eq!(DEFAULT_MAX_LINES, 5);
    }

    #[test]
    fn clamp_matches_the_setting_bounds() {
        assert_eq!(clamp_max_lines(0), 1);
        assert_eq!(clamp_max_lines(3), 3);
        assert_eq!(clamp_max_lines(99), 20);
    }

    #[test]
    fn scope_headers_take_region_candidates_only() {
        let candidates = vec![
            candidate(0, 9, CandidateKind::Region),
            candidate(1, 2, CandidateKind::Comment),
            candidate(20, 30, CandidateKind::Region),
        ];
        // Line 5 sits inside only the first region.
        assert_eq!(enclosing_scope_headers(&candidates, 5, 5), vec![0]);
        // A comment kind enclosing the line is not a sticky header (TS's
        // `f.kind !== "region"` continue).
        assert_eq!(enclosing_scope_headers(&[candidate(0, 9, CandidateKind::Comment)], 5, 5), Vec::<usize>::new());
    }

    #[test]
    fn scope_headers_start_above_and_contain() {
        let candidates = vec![
            candidate(2, 40, CandidateKind::Region),
            candidate(10, 30, CandidateKind::Region),
            candidate(50, 60, CandidateKind::Region),
        ];
        // Nested: both headers, ascending; the later region (50) does not
        // contain line 25.
        assert_eq!(enclosing_scope_headers(&candidates, 25, 5), vec![2, 10]);
        // The header's own line is not "above" itself (start < line).
        assert_eq!(enclosing_scope_headers(&candidates, 10, 5), vec![2]);
        // End line counts as contained (TS `f.to >= linePos`): line 30 is
        // the inner region's end.
        assert_eq!(enclosing_scope_headers(&candidates, 30, 5), vec![2, 10]);
    }

    #[test]
    fn scope_headers_cap_at_max_keeping_outermost_tail() {
        let candidates = vec![
            candidate(0, 100, CandidateKind::Region),
            candidate(10, 90, CandidateKind::Region),
            candidate(20, 80, CandidateKind::Region),
            candidate(30, 70, CandidateKind::Region),
        ];
        // TS sorts ascending and slices the last `max` (outermost dropped
        // from view, innermost pinned - they are the tightest context).
        assert_eq!(enclosing_scope_headers(&candidates, 50, 2), vec![20, 30]);
    }

    #[test]
    fn indent_of_counts_leading_whitespace() {
        assert_eq!(indent_of("fn main() {"), 0);
        assert_eq!(indent_of("    let x = 1;"), 4);
        assert_eq!(indent_of("\t}"), 1);
        assert_eq!(indent_of(""), 0);
    }

    #[test]
    fn indent_headers_take_the_last_shallower_line_per_depth() {
        // impl block at 0, method at 4, body at 8; line 9 is inside the
        // method's body: both the method header and the impl header stick.
        let rows = indents(&[0, 4, 8, 8, 8, 8, 8, 8, 8, 8]);
        assert_eq!(enclosing_indent_headers(&rows, 9, 5), vec![0, 1]);
        // Blank-depth lines between (same indent) do not open scopes.
        let flat = indents(&[0, 2, 2, 2]);
        assert_eq!(enclosing_indent_headers(&flat, 3, 5), vec![0]);
    }

    #[test]
    fn indent_headers_line_zero_and_past_end_are_empty() {
        let indents = indents(&[0, 4, 8]);
        assert_eq!(enclosing_indent_headers(&indents, 0, 5), Vec::<usize>::new());
        assert_eq!(enclosing_indent_headers(&indents, 10, 5), Vec::<usize>::new());
    }

    #[test]
    fn indent_headers_cap_keeping_outermost_tail() {
        let indents: Vec<u16> = std::iter::repeat_n(0u16, 1)
            .chain(std::iter::repeat_n(4, 4))
            .chain(std::iter::repeat_n(8, 4))
            .chain(std::iter::repeat_n(12, 4))
            .chain(std::iter::repeat_n(16, 4))
            .collect();
        // Depth 4 exists: cap at 3 keeps the three innermost headers.
        assert_eq!(enclosing_indent_headers(&indents, indents.len() - 1, 3), vec![4, 8, 12]);
    }

    #[test]
    fn sticky_stack_grows_only_while_depth_reaches() {
        // Depth 1 from line 1's view, depth 2 never exists past row 1.
        let enclosings = vec![vec![0], vec![0], vec![0]];
        assert_eq!(sticky_rows(&enclosings, 5), vec![0]);
        // Row n needs n distinct enclosings of the n-th line below.
        let enclosings = vec![vec![0], vec![0, 2], vec![0, 2], vec![0, 2, 5]];
        // n=3 is the first to fail: only 2 rows stick (rows 1-2 succeeded).
        assert_eq!(sticky_rows(&enclosings, 5), vec![0, 2]);
        // Deep enough: three rows.
        let enclosings = vec![vec![0], vec![0, 2], vec![0, 2, 5]];
        assert_eq!(sticky_rows(&enclosings, 5), vec![0, 2, 5]);
    }

    #[test]
    fn sticky_stack_stops_at_max() {
        let deep = vec![vec![0], vec![0, 2], vec![0, 2, 5], vec![0, 2, 5, 8]];
        assert_eq!(sticky_rows(&deep, 2), vec![0, 2]);
        // No enclosings at all: nothing sticks.
        assert_eq!(sticky_rows(&[], 5), Vec::<usize>::new());
    }

    #[test]
    fn scroll_margin_reserves_caret_rows_only_above_the_stick() {
        // Caret inside the reserved zone: reserve wins over shown.
        assert_eq!(sticky_scroll_margin(10.0, 0.0, 30.0, 12.0), 30.0);
        // Caret below the reserve: only the shown rows count.
        assert_eq!(sticky_scroll_margin(50.0, 0.0, 30.0, 12.0), 12.0);
        // Shown taller than the reserve: shown wins either way.
        assert_eq!(sticky_scroll_margin(10.0, 0.0, 30.0, 45.0), 45.0);
        assert_eq!(sticky_scroll_margin(50.0, 0.0, 30.0, 45.0), 45.0);
    }
}
