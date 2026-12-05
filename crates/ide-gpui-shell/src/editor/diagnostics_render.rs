//! Diagnostic wavy underlines: the per-range text decorations the editor
//! paints under a file's diagnostics. React reference: src/editor/lsp/
//! diagnostics.ts (the union of per-producer batches shown as wavy
//! underlines through `@codemirror/lint`, no lint tooltip).
//!
//! Model-first like gutter.rs: the entry building and severity mapping are
//! tested without a GPUI app; the pane owns the kit
//! `TextDecorationCollection` and swaps the decoration set after every
//! diagnostics batch (the same union `apply_diagnostics` rebuilds the gutter
//! marks from).

use crate::theme::IslandsTheme;
use gpui_kit::gpui::{HighlightStyle, UnderlineStyle, px};
use gpui_kit::component::input::TextDecoration;
use ide_core::{Diagnostic, Range, Severity};
use std::ops::Range as StdRange;

/// One diagnostic with its range resolved to the document's UTF-8 byte
/// offsets: what a kit `TextDecoration` is keyed on. Built from the pane's
/// diagnostics union, so it exists only where a diagnostic really lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticEntry {
    /// Half-open byte range into the document text.
    pub range: StdRange<usize>,
    pub severity: Severity,
}

/// The severity's underline color, the same tokens the gutter's
/// `mark_color` uses (diagnostics.ts MARK_COLOR: danger, warning, accent).
/// Hints carry no color and no underline, like the gutter drawing no mark
/// for them.
pub fn underline_color(theme: &IslandsTheme, severity: Severity) -> Option<gpui_kit::gpui::Hsla> {
    match severity {
        Severity::Error => Some(theme.danger()),
        Severity::Warning => Some(theme.warning()),
        Severity::Info => Some(theme.palette.accent),
        Severity::Hint => None,
    }
}

/// The severity's wavy underline style (decorations.rs:1115-1136's kit
/// shape: 1px wavy underline in the severity color), or `None` for hints.
pub fn wavy_style(theme: &IslandsTheme, severity: Severity) -> Option<HighlightStyle> {
    let color = underline_color(theme, severity)?;
    Some(HighlightStyle {
        underline: Some(UnderlineStyle { thickness: px(1.0), color: Some(color), wavy: true }),
        ..Default::default()
    })
}

/// The entries for a file's diagnostics union: one per diagnostic, ordered
/// by range (the union is rebuilt whole after every batch, so order comes
/// from the data, not arrival). Hints are kept: callers decide whether they
/// underline (they do not, they have no color).
pub fn diagnostic_entries(text: &str, diagnostics: &[Diagnostic]) -> Vec<DiagnosticEntry> {
    let mut entries: Vec<DiagnosticEntry> = diagnostics
        .iter()
        .map(|diagnostic| DiagnosticEntry {
            range: range_to_offsets(text, &diagnostic.range),
            severity: diagnostic.severity,
        })
        .collect();
    entries.sort_by_key(|entry| (entry.range.start, entry.range.end));
    entries
}

/// One diagnostic's IDE range (0-based, UTF-16 units, ide-core Pos) as the
/// document's UTF-8 byte offsets, the rangeToOffsets port: both ends
/// convert independently and the smaller wins, so a server that swaps
/// start and end still underlines the right span.
pub fn range_to_offsets(text: &str, range: &Range) -> StdRange<usize> {
    let start = position_to_offset(text, &range.start);
    let end = position_to_offset(text, &range.end);
    if start <= end { start..end } else { end..start }
}

/// One IDE position as a byte offset into `text`: walk line by line
/// (0-based), then the line's UTF-16 units down to the byte. Out-of-range
/// lines and columns clamp to the document end and the line's content
/// end (the terminator stays un-underlined, posToOffset's line.length).
fn position_to_offset(text: &str, pos: &ide_core::Pos) -> usize {
    let mut offset = 0;
    let mut line = pos.line;
    let mut rest = text;
    // Walk whole lines; `\r\n` counts as one separator, the kit rope's
    // LineType::LF treats `\r` as line content so the column walks it.
    while line > 0 {
        let Some(newline) = rest.find('\n') else {
            return text.len();
        };
        rest = &rest[newline + 1..];
        offset += newline + 1;
        line -= 1;
    }
    let line_end = rest.find('\n').unwrap_or(rest.len());
    let line_text = &rest[..line_end];
    let mut units = 0;
    for (byte, ch) in line_text.char_indices() {
        if units >= pos.col {
            return offset + byte;
        }
        units += ch.len_utf16() as u32;
    }
    offset + line_text.len()
}

/// The entries as kit text decorations: one wavy underline per entry, the
/// severity color carrying it; hint entries are dropped (no color, no
/// underline), the gutter's skip rule.
pub fn text_decorations(theme: &IslandsTheme, entries: &[DiagnosticEntry]) -> Vec<TextDecoration> {
    entries
        .iter()
        .filter_map(|entry| {
            let style = wavy_style(theme, entry.severity)?;
            Some(TextDecoration::new(entry.range.clone(), style))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::Pos;

    const TEXT: &str = "fn main() {\n    let 中 = \"文\";\n}\n";

    fn diagnostic(range: Range, severity: Severity) -> Diagnostic {
        Diagnostic {
            range,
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
    fn underline_colors_follow_the_severity_tokens_and_hints_carry_none() {
        let theme = IslandsTheme::light();
        let error = underline_color(&theme, Severity::Error).unwrap();
        assert_eq!(error, theme.danger());
        let warning = underline_color(&theme, Severity::Warning).unwrap();
        assert_eq!(warning, theme.warning());
        let info = underline_color(&theme, Severity::Info).unwrap();
        assert_eq!(info, theme.palette.accent);
        assert_eq!(underline_color(&theme, Severity::Hint), None);
    }

    #[test]
    fn wavy_styles_are_wavy_1px_underlines_in_the_severity_color() {
        let theme = IslandsTheme::light();
        let style = wavy_style(&theme, Severity::Error).unwrap();
        let underline = style.underline.unwrap();
        assert!(underline.wavy);
        assert_eq!(underline.thickness, px(1.0));
        assert_eq!(underline.color, Some(theme.danger()));
        assert_eq!(style.color, None);
        assert!(wavy_style(&theme, Severity::Hint).is_none());
    }

    #[test]
    fn entries_resolve_utf16_ranges_to_byte_offsets() {
        // Line 1 starts at byte 12, so col 4 is byte 16. The `中` spans
        // UTF-16 units 8-9: col 9 (its second unit) walks past the whole
        // char to byte 23 — a per-char walk would stop at its start (20).
        let entries = diagnostic_entries(
            TEXT,
            &[diagnostic(Range::new(Pos::new(1, 4), Pos::new(1, 9)), Severity::Error)],
        );
        assert_eq!(entries, vec![DiagnosticEntry { range: 16..23, severity: Severity::Error }]);
    }

    #[test]
    fn entries_are_sorted_by_range() {
        let entries = diagnostic_entries(
            TEXT,
            &[
                diagnostic(Range::new(Pos::new(2, 0), Pos::new(2, 1)), Severity::Error),
                diagnostic(Range::new(Pos::new(0, 0), Pos::new(0, 2)), Severity::Warning),
            ],
        );
        assert_eq!(entries[0].range, 0..2);
        assert_eq!(entries[1].range.start, "fn main() {\n    let 中 = \"文\";\n".len());
    }

    #[test]
    fn out_of_range_positions_clamp_to_the_document_end() {
        let entries = diagnostic_entries(
            TEXT,
            &[diagnostic(Range::new(Pos::new(9, 0), Pos::new(10, 4)), Severity::Error)],
        );
        assert_eq!(entries, vec![DiagnosticEntry { range: TEXT.len()..TEXT.len(), severity: Severity::Error }]);
    }

    #[test]
    fn columns_past_the_line_clamp_to_the_line_end() {
        let entries = diagnostic_entries(
            TEXT,
            &[diagnostic(Range::new(Pos::new(0, 0), Pos::new(0, 99)), Severity::Warning)],
        );
        assert_eq!(entries[0].range, 0.."fn main() {".len());
    }

    #[test]
    fn swapped_ends_are_ordered() {
        let entries = diagnostic_entries(
            TEXT,
            &[diagnostic(Range::new(Pos::new(0, 3), Pos::new(0, 0)), Severity::Info)],
        );
        assert_eq!(entries[0].range, 0..3);
    }

    #[test]
    fn decorations_underline_every_severity_but_hints() {
        let theme = IslandsTheme::light();
        let entries = [
            DiagnosticEntry { range: 0..2, severity: Severity::Error },
            DiagnosticEntry { range: 4..6, severity: Severity::Warning },
            DiagnosticEntry { range: 8..10, severity: Severity::Info },
            DiagnosticEntry { range: 12..14, severity: Severity::Hint },
        ];
        let decorations = text_decorations(&theme, &entries);
        assert_eq!(decorations.len(), 3);
        assert_eq!(decorations[0].range, 0..2);
        assert_eq!(decorations[0].style.underline.unwrap().color, Some(theme.danger()));
        assert_eq!(decorations[1].style.underline.unwrap().color, Some(theme.warning()));
        assert_eq!(decorations[2].style.underline.unwrap().color, Some(theme.palette.accent));
    }
}