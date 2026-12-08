//! Code lenses and inlay hints in the editor pane. Reference UI behaviour:
//!
//! - codeLens.ts: "N usages" lenses above declarations (the server's
//!   `textDocument/codeLens` answer, resolved titles), one hint row per
//!   declaration line;
//! - inlay.ts: the visible range's `textDocument/inlayHint` labels painted
//!   at the end of their lines.
//!
//! Division of labor with the kit (gpui-base 0.12):
//! - the lens row is a [`Spacer`] with text (`Spacer::with_text`): a blank
//!   row above the declaration line, its label painted by the kit's
//!   element paint, never joining the buffer's offsets;
//! - the inlay hint label is an [`InlayHintRow`] set through
//!   `EditorState::set_inlay_hints`, painted at the line end.
//!
//! The pane fetches on open (and on the LspRefresh kinds the server
//! pushes, the semantic drain's shape) and errors map to an empty answer:
//! a file without a provider must not surface an error.

use std::rc::Rc;

use gpui_kit::component::input::{EditorState, InlayHintRow, Spacer, SpacerProvider};
use gpui_kit::gpui::{App, Context, Entity, Hsla};
use ide_lsp::types::{CodeLens, InlayHint};

use crate::editor::EditorPane;

/// codeLens.ts usagesLabel: 0 is "no usages", 1 is singular, n the plural
/// with the count as the `{n}` param.
pub fn usages_label(count: usize, tx: &dyn Fn(&str) -> String) -> String {
    if count == 0 {
        return tx("no usages");
    }
    if count == 1 {
        return tx("1 usage");
    }
    tx("{n} usages").replace("{n}", &count.to_string())
}

/// The spacers that show one lens row above each resolved code lens
/// (codeLens.ts's declarations): the server's command title is the label,
/// the lens's range start names its buffer line. The ink is the caller's
/// (the pane passes the muted foreground).
pub fn lens_spacers(lenses: &[CodeLens], ink: Hsla) -> Vec<Spacer> {
    lenses
        .iter()
        .filter_map(|lens| {
            let title = lens.command.as_ref()?.title.clone();
            let line = lens.range.start.line as usize;
            Some(Spacer::above(line, 1).with_text(title, ink))
        })
        .collect()
}

/// The inlay rows the kit paints at line ends (inlay.ts's labels): one per
/// hint, keyed by its zero-based line, the plain label string (the parts
/// concatenate to it).
pub fn inlay_rows(hints: &[InlayHint], ink: Hsla) -> Vec<InlayHintRow> {
    hints
        .iter()
        .map(|hint| InlayHintRow { line: hint.position.line as usize, label: hint.label.clone().into(), color: ink })
        .collect()
}

/// A fixed spacer set: the lens answer is per-document state, replaced
/// whole on each fetch (not asked per layout).
struct LensSpacers {
    spacers: Vec<Spacer>,
}

impl SpacerProvider for LensSpacers {
    fn spacers(&self, _lines: std::ops::Range<usize>, _cx: &App) -> Vec<Spacer> {
        self.spacers.clone()
    }
}

/// Push the fetched lenses into the editor as spacer rows (the
/// refresh_change_hunks shape: the pane owns the fetch, the kit paints).
pub fn apply_lenses(editor: &Entity<EditorState>, lenses: &[CodeLens], ink: Hsla, cx: &mut Context<EditorPane>) {
    let spacers = Rc::new(LensSpacers { spacers: lens_spacers(lenses, ink) });
    editor.update(cx, |state, cx| state.set_spacer_provider(Some(spacers), cx));
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::gpui::SharedString;

    fn lens(line: u32, title: &str) -> CodeLens {
        CodeLens {
            range: ide_core::Range::new(ide_core::Pos::new(line, 0), ide_core::Pos::new(line, 0)),
            command: Some(ide_lsp::types::Command {
                title: title.to_string(),
                command: String::new(),
                arguments: Vec::new(),
            }),
        }
    }

    #[test]
    fn usages_labels_follow_the_count() {
        let plain = |text: &str| text.to_string();
        assert_eq!(usages_label(0, &plain), "no usages");
        assert_eq!(usages_label(1, &plain), "1 usage");
        assert_eq!(usages_label(3, &plain), "{n} usages".replace("{n}", "3"));
    }

    #[test]
    fn lens_spacers_carry_the_title_above_the_line() {
        let lenses = vec![lens(10, "3 usages")];
        let spacers = lens_spacers(&lenses, Hsla::default());
        assert_eq!(spacers.len(), 1);
        assert!(spacers[0].is_above());
        assert_eq!(spacers[0].line(), 10);
        assert_eq!(spacers[0].text().unwrap().0, &SharedString::from("3 usages"));
    }

    #[test]
    fn inlay_rows_key_by_line() {
        let hint = InlayHint {
            position: ide_core::Pos::new(4, 2),
            label: "x: i32".to_string(),
            kind: ide_lsp::types::InlayKind::Type,
            padding_left: true,
            padding_right: false,
            tooltip: None,
            parts: Vec::new(),
            text_edits: Vec::new(),
        };
        let rows = inlay_rows(&[hint], Hsla::default());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].line, 4);
        assert_eq!(rows[0].label, SharedString::from("x: i32"));
    }
}
