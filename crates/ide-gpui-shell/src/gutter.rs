//! Gutter diagnostic marks: the per-line colored marks the editor pane's
//! gutter shows for a file's diagnostics. React reference:
//! src/editor/lsp/diagnostics.ts (MARK_COLOR:180, diagnosticMarks:192,
//! SEVERITY_RANK:137 - errors on top, hints uncolored).
//!
//! Module-first this round: model + render built and tested; the editor pane
//! wires it through the kit editor's line decorations
//! (`GutterLineDecorations`, the provider the pane registers when its document
//! loads) with the marks from [`GutterMark::from_diagnostics`].

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{LineDecoration, LineDecorationProvider};
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{Styled, div, px};
use ide_core::{Diagnostic, Severity};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// Mark height, the problems row's compact rhythm; the mark is a short
/// colored band on the line's gutter row, not a dot.
const MARK_HEIGHT: f32 = 4.0;

/// The gutter line height the pane's gutter uses; marks center in it.
const GUTTER_ROW_HEIGHT: f32 = 28.0;

/// The whole-row band's alpha share of the mark color: a quiet tint, not the
/// loud solid the gutter icon carries (the reference's line background is a
/// subdued wash under the text).
const MARK_BAND_ALPHA: f32 = 0.25;

/// One line's diagnostic mark: the line (1-based, the gutter's numbering) and
/// the severity the reference ranks (diagnostics.ts SEVERITY_RANK: error 0,
/// warning 1, info 2, hint 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GutterMark {
    /// 1-based, the number the gutter shows.
    pub line: u32,
    pub severity: Severity,
}

impl GutterMark {
    /// The 0-based buffer row the kit editor's line decorations are keyed on
    /// (the same number, minus the gutter's 1-based offset).
    pub fn row(&self) -> usize {
        (self.line - 1) as usize
    }
    /// The marks for a file's diagnostics: one per line that has any, the
    /// line's highest severity wins (the reference's errors-on-top priority,
    /// diagnosticMarks' `3 - SEVERITY_RANK`), ordered by line.
    pub fn from_diagnostics(diagnostics: &[Diagnostic]) -> Vec<GutterMark> {
        let mut best: Vec<Option<(u32, Severity)>> = Vec::new();
        for diagnostic in diagnostics {
            // 0-based IPC line -> the 1-based gutter number.
            let line = diagnostic.range.start.line + 1;
            let rank = |s: Severity| match s {
                Severity::Error => 0,
                Severity::Warning => 1,
                Severity::Info => 2,
                Severity::Hint => 3,
            };
            let index = (line - 1) as usize;
            if best.len() <= index {
                best.resize(index + 1, None);
            }
            let slot = &mut best[index];
            match *slot {
                None => *slot = Some((line, diagnostic.severity)),
                Some((_, severity)) if rank(diagnostic.severity) < rank(severity) => {
                    *slot = Some((line, diagnostic.severity));
                }
                _ => {}
            }
        }
        best.into_iter().flatten().map(|(line, severity)| GutterMark { line, severity }).collect()
    }
}

/// The mark's color, the reference's MARK_COLOR rule (diagnostics.ts:180):
/// danger, warning, then info; hints carry no color and draw no mark, like
/// the reference skipping severities missing from MARK_COLOR.
pub fn mark_color(theme: &IslandsTheme, severity: Severity) -> Option<gpui_kit::gpui::Hsla> {
    match severity {
        Severity::Error => Some(theme.danger()),
        Severity::Warning => Some(theme.warning()),
        Severity::Info => Some(theme.palette.accent),
        Severity::Hint => None,
    }
}

/// The mark's icon in the gutter's icon column, one lucide glyph per
/// severity from the kit's asset catalog. Same skip rule as
/// [`mark_color`]: hints carry no mark at all (diagnostics.ts:180).
pub fn mark_icon(severity: Severity) -> Option<&'static str> {
    match severity {
        Severity::Error => Some("icons/circle-x.svg"),
        Severity::Warning => Some("icons/circle-alert.svg"),
        Severity::Info => Some("icons/info.svg"),
        Severity::Hint => None,
    }
}

/// The mark's whole-row band color: the same severity token as
/// [`mark_color`] at a low alpha, so the tint reads as a wash instead of a
/// highlight. `None` when the severity draws no mark (hints).
pub fn mark_band_color(theme: &IslandsTheme, severity: Severity) -> Option<gpui_kit::gpui::Hsla> {
    let mut color = mark_color(theme, severity)?;
    color.a *= MARK_BAND_ALPHA;
    Some(color)
}

/// One mark as a kit line decoration: the whole-row tint band plus the
/// severity icon in the gutter's icon column. Hints return `None`, the
/// reference draws nothing for them.
pub fn line_decoration(theme: &IslandsTheme, mark: &GutterMark) -> Option<LineDecoration> {
    let color = mark_color(theme, mark.severity)?;
    let mut decoration = LineDecoration::new(mark.row()).with_background(mark_band_color(theme, mark.severity)?);
    if let Some(icon) = mark_icon(mark.severity) {
        decoration = decoration.with_gutter_icon(icon, color);
    }
    Some(decoration)
}

/// One breakpoint dot as a kit line decoration: the marker in the gutter's
/// icon column, no row band (breakpointGutter.ts paints only the marker
/// class). Colour by look: Normal/Verified the danger red (the reference's
/// breakpoint red), Disabled/Muted the muted grey, Conditional the dashed
/// accent circle, Log the diamond, Unverified the dashed muted circle.
pub fn breakpoint_line_decoration(
    theme: &IslandsTheme,
    mark: &crate::debugger::breakpoints::BreakpointMark,
) -> LineDecoration {
    use crate::debugger::breakpoints::BreakpointLook;
    let (icon, color) = match mark.look {
        BreakpointLook::Normal | BreakpointLook::Verified => ("icons/circle-dot.svg", theme.danger()),
        BreakpointLook::Disabled | BreakpointLook::Muted => ("icons/circle-off.svg", theme.palette.fg_muted),
        BreakpointLook::Conditional => ("icons/circle-dot-dashed.svg", theme.palette.accent),
        BreakpointLook::Log => ("icons/diamond.svg", theme.palette.accent),
        BreakpointLook::Unverified => ("icons/circle-dot-dashed.svg", theme.palette.fg_muted),
    };
    LineDecoration::new((mark.line - 1) as usize).with_gutter_icon(icon, color)
}

/// The breakpoint provider: same shape as GutterLineDecorations but over
/// the breakpoint marks vector. has_gutter_icons true so the gutter
/// reserves the icon column; the marker only paints on marked rows.
pub struct BreakpointLineDecorations {
    marks: Rc<RefCell<Vec<crate::debugger::breakpoints::BreakpointMark>>>,
}

impl BreakpointLineDecorations {
    pub fn new(marks: Rc<RefCell<Vec<crate::debugger::breakpoints::BreakpointMark>>>) -> Self {
        Self { marks }
    }
}

impl LineDecorationProvider for BreakpointLineDecorations {
    fn line_decorations(&self, rows: Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        let theme = ide_gpui::platform::theme::theme(cx);
        let marks = self.marks.borrow();
        marks
            .iter()
            .filter(|mark| rows.contains(&((mark.line - 1) as usize)))
            .map(|mark| breakpoint_line_decoration(theme, mark))
            .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// One bookmark as a kit line decoration (bookmarks/gutter.ts's marker,
/// non-mnemonic arm): the bookmark glyph in the gutter's icon column, no
/// row band. The accent token matches the reference's --accent bookmark.
pub fn bookmark_line_decoration(theme: &IslandsTheme, mark: &crate::bookmarks::Bookmark) -> LineDecoration {
    LineDecoration::new(mark.line as usize).with_gutter_icon("icons/bookmark.svg", theme.palette.accent)
}

/// The bookmark provider: same shape as the breakpoint one, over the
/// shell's bookmark list filtered to the pane's file (the store is global,
/// the marks are per-file, bookmarks/gutter.ts fileBookmarks).
pub struct BookmarkLineDecorations {
    marks: Rc<RefCell<Vec<crate::bookmarks::Bookmark>>>,
}

impl BookmarkLineDecorations {
    pub fn new(marks: Rc<RefCell<Vec<crate::bookmarks::Bookmark>>>) -> Self {
        Self { marks }
    }
}

impl LineDecorationProvider for BookmarkLineDecorations {
    fn line_decorations(&self, rows: Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        let theme = ide_gpui::platform::theme::theme(cx);
        let marks = self.marks.borrow();
        marks
            .iter()
            .filter(|mark| rows.contains(&(mark.line as usize)))
            .map(|mark| bookmark_line_decoration(theme, mark))
            .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// The pane's gutter provider: the editor asks it every frame for the visible
/// rows, it answers from the shared marks snapshot. Icon column on: the kit
/// reserves the column for every row so the gutter keeps its width while
/// marked rows scroll in and out (line_decorations.rs has_gutter_icons).
pub struct GutterLineDecorations {
    marks: Rc<RefCell<Vec<GutterMark>>>,
}

impl GutterLineDecorations {
    pub fn new(marks: Rc<RefCell<Vec<GutterMark>>>) -> Self {
        Self { marks }
    }

    /// The decorations for `rows` straight from the marks snapshot, painted
    /// with the live global theme. The trait impl is a one-line pass-through
    /// so the row filter stays testable without a GPUI app.
    pub fn visible_decorations(&self, rows: Range<usize>, theme: &IslandsTheme) -> Vec<LineDecoration> {
        let marks = self.marks.borrow();
        marks.iter().filter(|mark| rows.contains(&mark.row())).filter_map(|mark| line_decoration(theme, mark)).collect()
    }
}

impl LineDecorationProvider for GutterLineDecorations {
    fn line_decorations(&self, rows: Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        self.visible_decorations(rows, ide_gpui::platform::theme::theme(cx))
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// One gutter row's element for a mark: the colored band centered in the
/// line's gutter row. No mark (or a hint, which has no color) renders
/// nothing.
pub fn gutter_mark_row(theme: &IslandsTheme, mark: &GutterMark) -> Option<impl IntoElement> {
    let color = mark_color(theme, mark.severity)?;
    let row = div()
        .id(format!("gutter-mark-{}", mark.line))
        .h(px(GUTTER_ROW_HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .child(
            // diagnostics.ts MARK_COLOR has no corner rounding: the band is a
            // straight 4px strip, not a pill.
            div().id(format!("gutter-mark-band-{}", mark.line)).h(px(MARK_HEIGHT)).w_full().bg(color),
        )
        // The line number stays the accessible content of the gutter row.
        .child(Label::new(mark.line.to_string()).invisible());
    Some(row)
}

/// The marks' gutter column: one row per marked line, gaps for unmarked
/// lines collapse because the pane lays rows by line; this helper renders
/// only the marked lines, dense, for the lane's later pane wiring to
/// interleave with its line-number rows.
pub fn render_gutter_marks(theme: &IslandsTheme, marks: &[GutterMark]) -> impl IntoElement {
    div().id("gutter-marks").flex().flex_col().children(marks.iter().filter_map(|mark| gutter_mark_row(theme, mark)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::{Pos, Range};

    fn diagnostic(line: u32, severity: Severity) -> Diagnostic {
        Diagnostic {
            range: Range { start: Pos { line, col: 0 }, end: Pos { line, col: 1 } },
            severity,
            message: "m".into(),
            source: None,
            code: None,
            unnecessary: false,
            deprecated: false,
            server: None,
        }
    }

    #[test]
    fn no_diagnostics_mean_no_marks() {
        assert!(GutterMark::from_diagnostics(&[]).is_empty());
    }

    #[test]
    fn one_diagnostic_is_one_mark_on_its_line() {
        let marks = GutterMark::from_diagnostics(&[diagnostic(4, Severity::Warning)]);
        assert_eq!(marks, vec![GutterMark { line: 5, severity: Severity::Warning }]);
    }

    #[test]
    fn the_highest_severity_wins_on_the_same_line() {
        let marks = GutterMark::from_diagnostics(&[
            diagnostic(2, Severity::Warning),
            diagnostic(2, Severity::Info),
            diagnostic(2, Severity::Error),
        ]);
        assert_eq!(marks, vec![GutterMark { line: 3, severity: Severity::Error }]);
        // Order of arrival does not matter.
        let marks = GutterMark::from_diagnostics(&[diagnostic(2, Severity::Error), diagnostic(2, Severity::Warning)]);
        assert_eq!(marks, vec![GutterMark { line: 3, severity: Severity::Error }]);
    }

    #[test]
    fn marks_are_ordered_by_line_and_0based_lines_become_gutter_numbers() {
        let marks = GutterMark::from_diagnostics(&[
            diagnostic(30, Severity::Error),
            diagnostic(0, Severity::Info),
            diagnostic(7, Severity::Warning),
        ]);
        assert_eq!(
            marks,
            vec![
                GutterMark { line: 1, severity: Severity::Info },
                GutterMark { line: 8, severity: Severity::Warning },
                GutterMark { line: 31, severity: Severity::Error },
            ]
        );
    }

    #[test]
    fn hints_take_a_mark_but_never_beat_others() {
        let marks = GutterMark::from_diagnostics(&[diagnostic(1, Severity::Hint)]);
        assert_eq!(marks, vec![GutterMark { line: 2, severity: Severity::Hint }]);
        let marks = GutterMark::from_diagnostics(&[diagnostic(1, Severity::Hint), diagnostic(1, Severity::Info)]);
        assert_eq!(marks, vec![GutterMark { line: 2, severity: Severity::Info }]);
    }

    #[test]
    fn rows_are_the_zero_based_buffer_rows() {
        assert_eq!(GutterMark { line: 1, severity: Severity::Error }.row(), 0);
        assert_eq!(GutterMark { line: 31, severity: Severity::Warning }.row(), 30);
    }

    #[test]
    fn icons_follow_the_severity_and_hints_carry_none() {
        assert_eq!(mark_icon(Severity::Error), Some("icons/circle-x.svg"));
        assert_eq!(mark_icon(Severity::Warning), Some("icons/circle-alert.svg"));
        assert_eq!(mark_icon(Severity::Info), Some("icons/info.svg"));
        assert_eq!(mark_icon(Severity::Hint), None);
    }

    #[test]
    fn band_colors_are_the_severity_tokens_at_a_low_alpha() {
        let theme = IslandsTheme::light();
        let error = mark_band_color(&theme, Severity::Error).unwrap();
        let solid = theme.danger();
        assert_eq!(error.h, solid.h);
        assert!((error.a - solid.a * MARK_BAND_ALPHA).abs() < 1e-6);
        assert!(error.a < solid.a);
        assert_eq!(mark_band_color(&theme, Severity::Hint), None);
    }

    #[test]
    fn a_hint_mark_builds_no_decoration_but_others_do() {
        let theme = IslandsTheme::light();
        assert!(line_decoration(&theme, &GutterMark { line: 2, severity: Severity::Hint }).is_none());
        let decoration = line_decoration(&theme, &GutterMark { line: 2, severity: Severity::Error }).unwrap();
        assert_eq!(decoration.row(), 1);
        assert!(decoration.background().is_some());
        assert_eq!(decoration.gutter_icon().map(|(icon, _)| icon.to_string()), Some("icons/circle-x.svg".into()));
    }

    #[test]
    fn the_provider_answers_only_the_visible_rows_and_skips_hints() {
        let theme = IslandsTheme::light();
        let marks = vec![
            GutterMark { line: 1, severity: Severity::Error },
            GutterMark { line: 3, severity: Severity::Hint },
            GutterMark { line: 5, severity: Severity::Warning },
        ];
        let provider = GutterLineDecorations::new(Rc::new(RefCell::new(marks)));
        assert!(provider.has_gutter_icons());
        // Rows 2..5 hold the hint (row 2, no decoration) and the warning
        // (row 4); the error on row 0 is out of range.
        let decorations = provider.visible_decorations(2..5, &theme);
        assert_eq!(decorations.len(), 1);
        assert_eq!(decorations[0].row(), 4);
        let decorations = provider.visible_decorations(0..2, &theme);
        assert_eq!(decorations.len(), 1);
        assert_eq!(decorations[0].row(), 0);
    }

    #[test]
    fn bookmark_decorations_paint_the_gutter_icon_on_the_0based_row() {
        use crate::bookmarks::Bookmark;
        let theme = IslandsTheme::light();
        let mark = Bookmark { path: std::path::PathBuf::from("a.rs"), line: 4, text: "let x".into() };
        let decoration = bookmark_line_decoration(&theme, &mark);
        assert_eq!(decoration.row(), 4, "IPC 0-based line is the row");
        assert!(decoration.background().is_none(), "no row band");
        assert_eq!(decoration.gutter_icon().map(|(icon, _)| icon.to_string()), Some("icons/bookmark.svg".into()));
    }
}
