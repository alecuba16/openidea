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
use gpui_kit::gpui::{App, Hsla};
use ide_core::text::{OutlineItem, SymbolKind};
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

/// implementationLens.ts inheritorsLabel: an interface has implementations and
/// other classes inheritors; an abstract method (or an interface method
/// without a default body) has implementations and other methods overrides;
/// a plain method overrides, anything else inherits.
pub fn inheritors_label(kind: SymbolKind, interface: bool, abstract_method: bool, n: usize) -> &'static str {
    if matches!(kind, SymbolKind::Method) {
        if abstract_method {
            return if n == 1 { "1 implementation" } else { "{n} implementations" };
        }
        return if n == 1 { "1 override" } else { "{n} overrides" };
    }
    if interface {
        return if n == 1 { "1 implementation" } else { "{n} implementations" };
    }
    if n == 1 { "1 inheritor" } else { "{n} inheritors" }
}

/// implementationLens.ts inheritorCandidates: extensible types and the methods
/// they can override, explicit only (Go's implicit satisfaction excluded). The
/// shell reads the method's abstractness from the parent symbol's kind, which
/// the syntax merge in doc_outline reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InheritorCandidate {
    pub kind: SymbolKind,
    /// An interface / trait: its subtypes implement it rather than inherit.
    pub interface: bool,
    /// A method of an interface / trait: its implementations.
    pub abstract_method: bool,
    pub line: usize,
    pub col: usize,
}

/// The inheritable candidates of an outline, in document order.
pub fn inheritor_candidates(items: &[OutlineItem]) -> Vec<InheritorCandidate> {
    fn collect(items: &[OutlineItem], parent_abstract: bool, out: &mut Vec<InheritorCandidate>) {
        for item in items {
            let interface = matches!(item.kind, SymbolKind::Interface | SymbolKind::Trait);
            let inheritable =
                matches!(item.kind, SymbolKind::Class | SymbolKind::Interface | SymbolKind::Trait | SymbolKind::Struct);
            if inheritable {
                out.push(InheritorCandidate {
                    kind: item.kind,
                    interface,
                    abstract_method: false,
                    line: item.selection_range.start.line as usize,
                    col: item.selection_range.start.col as usize,
                });
            } else if matches!(item.kind, SymbolKind::Method) {
                out.push(InheritorCandidate {
                    kind: item.kind,
                    interface: false,
                    abstract_method: parent_abstract,
                    line: item.selection_range.start.line as usize,
                    col: item.selection_range.start.col as usize,
                });
            }
            collect(&item.children, parent_abstract || interface, out);
        }
    }
    let mut out = Vec::new();
    collect(items, false, &mut out);
    out
}

/// One spacer row per candidate that has inheritors (implementationLens.ts
/// lensesOf): the caller resolved and counted each candidate's targets.
pub fn inheritors_spacers(
    candidates: &[InheritorCandidate],
    counts: &[usize],
    ink: Hsla,
    tx: &dyn Fn(&str) -> String,
) -> Vec<Spacer> {
    candidates
        .iter()
        .zip(counts)
        .filter(|(_, n)| **n > 0)
        .map(|(candidate, n)| {
            Spacer::above(candidate.line, 1).with_text(
                tx(inheritors_label(candidate.kind, candidate.interface, candidate.abstract_method, *n))
                    .replace("{n}", &n.to_string()),
                ink,
            )
        })
        .collect()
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
pub struct FixedSpacers {
    spacers: Vec<Spacer>,
}

impl FixedSpacers {
    pub fn new(spacers: Vec<Spacer>) -> Self {
        Self { spacers }
    }
}

impl SpacerProvider for FixedSpacers {
    fn spacers(&self, _lines: std::ops::Range<usize>, _cx: &App) -> Vec<Spacer> {
        self.spacers.clone()
    }
}

/// Push the fetched lenses into the editor as spacer rows (the
/// refresh_change_hunks shape: the pane owns the fetch, the kit paints).
pub fn apply_lenses(lenses: &[CodeLens], ink: Hsla) -> Rc<FixedSpacers> {
    Rc::new(FixedSpacers { spacers: lens_spacers(lenses, ink) })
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

    fn outline_item(kind: SymbolKind, line: u32, col: u32, children: Vec<OutlineItem>) -> OutlineItem {
        let range = ide_core::Range::new(ide_core::Pos::new(line, col), ide_core::Pos::new(line, col));
        OutlineItem {
            name: String::new(),
            detail: None,
            kind,
            range,
            selection_range: range,
            children,
            visibility: None,
            implements: None,
            self_type: None,
        }
    }

    #[test]
    fn inheritors_labels_word_by_kind() {
        let plain = |text: &str| text.to_string();
        let one = inheritors_label(SymbolKind::Class, false, false, 1);
        let many = inheritors_label(SymbolKind::Class, false, false, 3);
        assert_eq!(plain(one), "1 inheritor");
        assert_eq!(plain(many), "{n} inheritors");
        assert_eq!(plain(inheritors_label(SymbolKind::Interface, true, false, 1)), "1 implementation");
        assert_eq!(plain(inheritors_label(SymbolKind::Method, false, true, 2)), "{n} implementations");
        assert_eq!(plain(inheritors_label(SymbolKind::Method, false, false, 1)), "1 override");
    }

    #[test]
    fn inheritor_candidates_take_extensible_types_and_methods() {
        let items = vec![
            outline_item(SymbolKind::Class, 0, 6, vec![outline_item(SymbolKind::Method, 1, 4, Vec::new())]),
            outline_item(SymbolKind::Interface, 3, 10, vec![outline_item(SymbolKind::Method, 4, 4, Vec::new())]),
            outline_item(SymbolKind::Function, 6, 5, Vec::new()),
        ];
        let candidates = inheritor_candidates(&items);
        assert_eq!(candidates.len(), 4);
        assert_eq!(
            candidates[0],
            InheritorCandidate { kind: SymbolKind::Class, interface: false, abstract_method: false, line: 0, col: 6 }
        );
        // A method of a plain class is a non-abstract override candidate.
        assert_eq!(
            candidates[1],
            InheritorCandidate { kind: SymbolKind::Method, interface: false, abstract_method: false, line: 1, col: 4 }
        );
        assert_eq!(
            candidates[2],
            InheritorCandidate {
                kind: SymbolKind::Interface,
                interface: true,
                abstract_method: false,
                line: 3,
                col: 10
            }
        );
        // A method of an interface is an implementation candidate.
        assert_eq!(
            candidates[3],
            InheritorCandidate { kind: SymbolKind::Method, interface: false, abstract_method: true, line: 4, col: 4 }
        );
    }

    #[test]
    fn inheritors_spacers_skip_zero_counts() {
        let candidates = vec![
            InheritorCandidate { kind: SymbolKind::Class, interface: false, abstract_method: false, line: 2, col: 0 },
            InheritorCandidate { kind: SymbolKind::Class, interface: false, abstract_method: false, line: 8, col: 0 },
        ];
        let plain = |text: &str| text.to_string();
        let spacers = inheritors_spacers(&candidates, &[0, 2], Hsla::default(), &plain);
        assert_eq!(spacers.len(), 1);
        assert_eq!(spacers[0].line(), 8);
        assert_eq!(spacers[0].text().unwrap().0, &SharedString::from("2 inheritors"));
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
