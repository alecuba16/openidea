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
//! Out of scope here: selection painting inside the rows (needs the kit's
//! paint stage, rides the same overlay hook).
//!
//! Pinned-row bracket colours live in [`overlay_row_runs`]: the overlay
//! renderer feeds each header line's rainbow marks through and the rows
//! paint round/square/curly brackets in their source-line colours, the
//! port of stickyScroll's `renderLineContent(state, n, el, scanner?.marks(...))
//! (stickyScroll.ts:287-288, renderLineContent.ts:49-58).

use crate::editor::folding::{CandidateKind, FoldCandidate};
use gpui_kit::component::input::{EditorOverlayLayout, EditorOverlayRow};
use gpui_kit::gpui::{App, Bounds, Hsla, SharedString, TextRun, Window, point, size};
use std::rc::Rc;

/// One pinned row's text runs: `(len, color)` pairs covering the row.
pub type RowRuns = Vec<(usize, Hsla)>;

/// A pinned row's base colours: `fg` the plain text, `bg` the band.
#[derive(Clone, Copy)]
pub struct RowColors {
    pub fg: Hsla,
    pub bg: Hsla,
}

/// Supplies one header row's text runs given its line number and source text.
pub type RowRunsFn<'a> = &'a dyn Fn(usize, &str) -> RowRuns;

/// `MAX_PREVIEW_LINE_LENGTH` (renderLineContent.ts:10): a pinned row's text
/// renders no further than this many source bytes.
pub const MAX_PREVIEW_LINE_LENGTH: usize = 400;

/// The text runs of one pinned row: `len` bytes at `color`. Pure mapping from
/// a header line plus its rainbow marks (a mark's byte offset against the
/// line start) into run boundaries, the shape `renderLineContent`'s DOM walk
/// produces (renderLineContent.ts:63+): bracket bytes get the rainbow colour
/// of their depth, everything between stays `fg`.
///
/// `marks` carries `[offset_in_line, depth]` pairs; an offset at or past
/// `text.len()` (or the preview cap) is dropped, depth below zero paints the
/// unmatched colour. Beyond the cap the row runs plain `fg`, same as the TS
/// preview that stops mid-line (renderLineContent.ts:53).
pub fn overlay_row_runs(
    text: &str,
    marks: &[(usize, i64)],
    fg: Hsla,
    bracket: impl Fn(i64) -> Hsla,
) -> Vec<(usize, Hsla)> {
    let cap = text.len().min(MAX_PREVIEW_LINE_LENGTH);
    let mut marks: Vec<(usize, i64)> = marks.iter().copied().filter(|(at, _)| *at < cap).collect();
    marks.sort_unstable();
    let mut runs: Vec<(usize, Hsla)> = Vec::new();
    let mut pos = 0usize;
    for (at, depth) in marks {
        if at > pos {
            // Plain bytes between brackets always come back to fg.
            runs.push((at - pos, fg));
        }
        let color = bracket(depth);
        if at == pos && runs.last().is_some_and(|(_, c)| *c == color) {
            // Adjacent same-colour bracket bytes merge into one run.
            runs.last_mut().unwrap().0 += 1;
        } else {
            runs.push((1, color));
        }
        pos = at + 1;
    }
    if pos < cap {
        runs.push((cap - pos, fg));
    }
    runs
}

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

/// The sticky config one paint derives from: the `editor.stickyScroll`
/// toggle, the clamped `codeEditing.stickyLinesMax` row count and the
/// `codeEditing.stickyLinesDisabledLanguages` list (general.tsx:83-93's
/// StickyLanguages). Pure decision function: settings in, config out
/// (stickyScroll.ts:21-23's facet comp plus the setting rows' gate).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickyConfig {
    pub enabled: bool,
    pub max_lines: usize,
}

/// Maps the effective settings plus the document's language id into the
/// sticky config: off when `editor.stickyScroll` is false or the language
/// appears in the disabled list (TS's `StickyLanguages` row disables per
/// language without touching the global switch), else the clamped row
/// count. The language comparison is the settings' stored spelling against
/// the ide `LanguageId` (both lowercase ids like "rust").
pub fn sticky_config(
    sticky_scroll: bool,
    sticky_lines_max: usize,
    disabled_languages: &[String],
    language: &str,
) -> StickyConfig {
    let enabled = sticky_scroll && !disabled_languages.iter().any(|l| l == language);
    StickyConfig { enabled, max_lines: clamp_max_lines(sticky_lines_max) }
}

/// Which settings keys sticky re-reads on (the SettingsChanged keys whose
/// writes must refresh the pinned rows): the global toggle and the two
/// code-editing rows.
pub const SETTINGS_KEYS: [&str; 3] =
    ["editor.stickyScroll", "editor.codeEditing.stickyLinesMax", "editor.codeEditing.stickyLinesDisabledLanguages"];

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
    row_runs: Option<RowRunsFn<'_>>,
    colors: RowColors,
    window: &mut Window,
    _cx: &App,
) -> Vec<EditorOverlayRow> {
    if headers.is_empty() {
        return Vec::new();
    }
    let fg = colors.fg;
    let bg = colors.bg;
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
            let source: SharedString = line_text(*header).into();
            let (text, runs): (SharedString, Vec<(usize, Hsla)>) = match row_runs {
                Some(runs_of) => (source.clone(), runs_of(*header, &source)),
                None => (source.clone(), vec![(source.len().max(1), fg)]),
            };
            let runs: Vec<TextRun> = runs
                .into_iter()
                .map(|(len, color)| TextRun {
                    len,
                    font: font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                })
                .collect();
            let line = window.text_system().shape_line(text, font_size, &runs, None);
            EditorOverlayRow { bounds, background: bg, line: Some(line) }
        })
        .collect()
}

/// Whether the rainbow paint must follow a scroll: true when the first
/// visible line moved past what the last paint covered. Pure companion of
/// the overlay renderer's scroll-follow (the TS build repaints the
/// bracket decorations on every `updateViewport`, rainbowBrackets.ts:295;
/// the kit has no scroll event, its overlay pass runs each scrolled
/// frame instead).
pub fn scroll_follow_needs_repaint(painted: Option<std::ops::Range<usize>>, first_visible_line: usize) -> bool {
    painted.as_ref().is_none_or(|rows| rows.start != first_visible_line)
}

/// The overlay renderer the pane registers on its kit editor: reads the
/// pinned headers off the pane each frame (a weak handle to the pane rides
/// the closure) and shapes them. Registered once at load; `sticky_lines`
/// returning empty while sticky is disabled clears the layer, so the
/// enabled flag is not baked into the registration.
///
/// The same per-frame read is the shell's scroll signal (see
/// [`scroll_follow_needs_repaint`]): the renderer kicks the pane's
/// rainbow repaint when the visible window moved.
pub fn overlay_renderer(
    pane: gpui_kit::gpui::WeakEntity<crate::editor::EditorPane>,
    theme: &crate::theme::IslandsTheme,
) -> gpui_kit::component::input::EditorOverlayRenderer {
    let fg = theme.palette.fg;
    let bg = theme.island();
    let colors = RowColors { fg, bg };
    let theme = theme.clone();
    Rc::new(move |layout: EditorOverlayLayout, window: &mut Window, cx: &mut App| {
        let Some(pane) = pane.upgrade() else { return Vec::new() };
        let window_moved = scroll_follow_needs_repaint(pane.read(cx).rainbow_painted_rows(), layout.first_visible_line);
        if window_moved {
            let pane = pane.clone();
            window.defer(cx, move |_window, cx| {
                pane.update(cx, |pane, cx| pane.refresh_rainbow_window(cx));
            });
        }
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
        let runs_of =
            |row: usize, line: &str| -> RowRuns { pane.read(cx).sticky_row_bracket_runs(row, line, fg, &theme) };
        render_overlay_rows(
            layout,
            &headers,
            &|row: usize| lines.get(row).copied().unwrap_or("").to_string(),
            Some(&runs_of),
            colors,
            window,
            cx,
        )
    })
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
    fn config_off_when_the_toggle_or_the_language_excludes_it() {
        // general.tsx:998's toggle is the master switch.
        assert_eq!(sticky_config(false, 5, &[], "rust"), StickyConfig { enabled: false, max_lines: 5 });
        // StickyLanguages (general.tsx:83-93): a listed language pins
        // nothing while other languages keep the global behaviour.
        let disabled = vec!["markdown".to_string()];
        assert!(!sticky_config(true, 5, &disabled, "markdown").enabled);
        assert_eq!(sticky_config(true, 5, &disabled, "rust"), StickyConfig { enabled: true, max_lines: 5 });
    }

    #[test]
    fn config_clamps_the_row_count() {
        // general.tsx:1001: min 1, max 20; stickyScroll.ts:22 clamps.
        assert_eq!(sticky_config(true, 0, &[], "rust").max_lines, 1);
        assert_eq!(sticky_config(true, 99, &[], "rust").max_lines, 20);
        assert_eq!(sticky_config(true, 3, &[], "rust").max_lines, 3);
    }

    #[test]
    fn scroll_follow_repaints_only_when_the_window_moved() {
        // rainbowBrackets.ts:295 repaints the decorations on every
        // updateViewport; the shell's signal is the frame's first visible
        // line against the last paint's window.
        let painted = 10..40;
        assert!(!scroll_follow_needs_repaint(Some(painted.clone()), 10));
        assert!(scroll_follow_needs_repaint(Some(painted), 11));
        // Never painted yet: repaint.
        assert!(scroll_follow_needs_repaint(None, 0));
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

    #[test]
    fn row_runs_colour_bracket_bytes_only() {
        // stickyScroll.ts:287-288 / renderLineContent.ts:49-58: the header
        // line's brackets take their rainbow colour, the rest stays fg.
        let fg = Hsla::default();
        let bracket = |depth: i64| Hsla { h: 1.0 + depth as f32, ..Default::default() };
        let line = "fn a(b: Vec<[u8]>) {";
        let open_sq = line.find('[').unwrap();
        let close_sq = line.find(']').unwrap();
        let curly = line.find('{').unwrap();
        let paren = line.find('(').unwrap();
        let close_paren = line.find(')').unwrap();
        let marks = vec![(paren, 0i64), (close_paren, 0), (close_sq, 2), (open_sq, 1), (curly, 0)];
        let runs = overlay_row_runs(line, &marks, fg, bracket);
        assert_eq!(runs[0], (paren, fg));
        assert_eq!(runs[1], (1, bracket(0)));
        assert_eq!(runs[2], (open_sq - paren - 1, fg));
        let mut byt = std::collections::HashMap::new();
        for (at, depth) in &marks {
            byt.insert(*at, *depth);
        }
        let total: usize = runs.iter().map(|(l, _)| l).sum();
        assert_eq!(total, line.len());
        // Every marked bracket byte got its depth's colour, the line's other
        // bytes (bracket-shaped or not) stay fg.
        let mut pos = 0usize;
        for (len, color) in &runs {
            for at in pos..pos + len {
                match byt.get(&at) {
                    Some(depth) => assert_eq!(*color, bracket(*depth), "byte {at}"),
                    None => assert_eq!(*color, fg, "byte {at}"),
                }
            }
            pos += len;
        }
        // The closing paren and the `{` (both depth 0, separated by `> `)
        // come back to fg between them and colour again after.
        let mut pos = 0usize;
        let at_close = runs
            .iter()
            .find(|(l, _)| {
                let hit = pos <= close_paren && close_paren < pos + l;
                pos += l;
                hit
            })
            .map(|(_, c)| *c)
            .unwrap();
        assert_eq!(at_close, bracket(0));
    }

    #[test]
    fn row_runs_paint_unmatched_and_merge_adjacent_brackets() {
        // A depth below zero takes the unmatched colour (BracketMark's -1);
        // two same-depth brackets with nothing between merge into one run.
        let fg = Hsla::default();
        let b0 = Hsla { h: 1.0, ..Default::default() };
        let runs = overlay_row_runs("() x", &[(0, 0), (1, 0)], fg, |d| if d == 0 { b0 } else { fg });
        assert_eq!(runs, vec![(2, b0), (2, fg)]);
        let inv = Hsla { h: 2.0, ..Default::default() };
        let runs = overlay_row_runs(") ]", &[(0, -1)], fg, |d| if d < 0 { inv } else { fg });
        assert_eq!(runs, vec![(1, inv), (2, fg)]);
    }

    #[test]
    fn row_runs_cap_at_the_preview_length_and_drop_past_line_marks() {
        // MAX_PREVIEW_LINE_LENGTH (renderLineContent.ts:10): bytes past the
        // cap render plain fg; marks at or past the cap (or past the line
        // end) are dropped.
        assert_eq!(MAX_PREVIEW_LINE_LENGTH, 400);
        let fg = Hsla::default();
        let b = Hsla { h: 1.0, ..Default::default() };
        let short = "(abc";
        let runs = overlay_row_runs(short, &[(0, 0), (2, 0)], fg, |_| b);
        assert_eq!(runs, vec![(1, b), (1, fg), (1, b), (1, fg)]);
        let runs = overlay_row_runs(short, &[(0, 0), (9, 0), (99, 0)], fg, |_| b);
        assert_eq!(runs, vec![(1, b), (3, fg)]);
    }
}
