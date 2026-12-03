//! Gutter diagnostic marks: the per-line colored marks the editor pane's
//! gutter shows for a file's diagnostics. React reference:
//! src/editor/lsp/diagnostics.ts (MARK_COLOR:180, diagnosticMarks:192,
//! SEVERITY_RANK:137 - errors on top, hints uncolored).
//!
//! Module-first this round: model + render built and tested, the editor-pane
//! hookup deferred until the editor lane (duck) and main.rs (frog) settle;
//! the pane will call [`GutterMark::from_diagnostics`] on the diagnostics
//! already flowing through the problems store and pass the marks to
//! [`render_gutter_marks`].

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{Styled, div, px};
use ide_core::{Diagnostic, Severity};

/// Mark height, the problems row's compact rhythm; the mark is a short
/// colored band on the line's gutter row, not a dot.
const MARK_HEIGHT: f32 = 4.0;

/// The gutter line height the pane's gutter uses; marks center in it.
const GUTTER_ROW_HEIGHT: f32 = 28.0;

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
        Severity::Error => Some(theme.danger().hsla()),
        Severity::Warning => Some(theme.warning().hsla()),
        Severity::Info => Some(theme.palette.accent.hsla()),
        Severity::Hint => None,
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
            div().id(format!("gutter-mark-band-{}", mark.line)).h(px(MARK_HEIGHT)).w_full().rounded(px(1.0)).bg(color),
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
}
