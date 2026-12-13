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

use gpui_kit::component::input::{InlayHintRow, Spacer, SpacerProvider};
use gpui_kit::gpui::{App, Hsla};
use ide_core::text::{OutlineItem, SymbolKind};
use ide_lsp::types::{CodeLens, InlayHint};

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
/// method's abstractness follows lineMarkers.ts:204: an interface/trait member
/// without a `default` body, an `abstract`-keyword declaration
/// (lineMarkers.ts:84), or in Rust a trait member without a body.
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

/// The inheritable candidates of an outline, in document order. `text` is the
/// document's current text (lineMarkers.ts's lineText), `rust` whether it is
/// Rust (implementationGutter.ts:181 `rustTraits: ctx.language === "rust"`).
pub fn inheritor_candidates(items: &[OutlineItem], text: &str, rust: bool) -> Vec<InheritorCandidate> {
    fn collect(
        items: &[OutlineItem],
        parent_abstract: bool,
        out: &mut Vec<InheritorCandidate>,
        text: &str,
        rust: bool,
    ) {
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
                // lineMarkers.ts:204: a Rust trait member is abstract without
                // a body; otherwise an interface/trait member without
                // `default`, or an `abstract`-keyword declaration.
                let prefix = declaration_prefix(item, text);
                let abstract_method = if rust {
                    parent_abstract && rust_bodyless(item, text)
                } else {
                    (parent_abstract && !has_word(&prefix, "default")) || has_word(&prefix, "abstract")
                };
                out.push(InheritorCandidate {
                    kind: item.kind,
                    interface: false,
                    abstract_method,
                    line: item.selection_range.start.line as usize,
                    col: item.selection_range.start.col as usize,
                });
            }
            collect(&item.children, parent_abstract || interface, out, text, rust);
        }
    }
    let mut out = Vec::new();
    collect(items, false, &mut out, text, rust);
    out
}

/// The declaration's text before its identifier, annotations stripped
/// (declarationPrefix, lineMarkers.ts:88-103).
fn declaration_prefix(item: &OutlineItem, text: &str) -> String {
    let start = item.range.start;
    let at = item.selection_range.start;
    let line = |l: u32| line_text(text, l as usize).unwrap_or("").to_string();
    if start.line > at.line {
        return line(at.line).chars().take(at.col as usize).collect();
    }
    let mut lines = Vec::new();
    let mut l = start.line;
    while l <= at.line && lines.len() < 12 {
        let raw = line(l);
        lines.push(if l == at.line {
            let from = if l == start.line { start.col as usize } else { 0 };
            let to = at.col as usize;
            raw.chars().skip(from).take(to.saturating_sub(from)).collect::<String>()
        } else if l == start.line {
            raw.chars().skip(start.col as usize).collect()
        } else {
            raw
        });
        l += 1;
    }
    // Annotation arguments (`@Foo(final = ...)` in the joined text) are not
    // modifiers (lineMarkers.ts:102).
    static ANNOTATION: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let annotation = ANNOTATION.get_or_init(|| regex::Regex::new(r"@[\w.]+(\([^)]*\))?").expect("static pattern"));
    annotation.replace_all(&lines.join(" "), " ").trim().to_string()
}

/// `text`'s `line`-th line (`lineText` in lineMarkers.ts).
fn line_text(text: &str, line: usize) -> Option<&str> {
    text.lines().nth(line)
}

/// codeLens.ts PREFIX_LINE (upstream 3e4a68b1c): attribute / annotation /
/// decorator lines that belong to the declaration below. Doc comments
/// (`///`, `/**`) and regular comments are not prefix lines: the lens row
/// stays below them, right above the code it describes.
fn is_prefix_line(line: &str) -> bool {
    static PREFIX: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    PREFIX.get_or_init(|| regex::Regex::new(r"^\s*(#!?\[|@[\w.])").expect("static pattern")).is_match(line)
}

/// codeLens.ts declarationStart (upstream 3e4a68b1c): the line a
/// declaration's lens row goes above - above its attributes and
/// annotations (`#[test]`, `@Test`), but below its documentation comments.
/// At most 50 prefix lines, like upstream.
pub fn declaration_start(text: &str, line: usize) -> usize {
    let mut n = line;
    for _ in 0..50 {
        if n == 0 {
            break;
        }
        let Some(prev) = line_text(text, n - 1) else { break };
        if !is_prefix_line(prev) {
            break;
        }
        n -= 1;
    }
    n
}

/// Whether `word` appears as a modifier of the prefix (the ABSTRACT and
/// DEFAULT word tests, lineMarkers.ts:84, :86).
fn has_word(prefix: &str, word: &str) -> bool {
    prefix.split_whitespace().any(|w| w.trim_matches(|c: char| !c.is_alphanumeric()) == word)
}

/// A declaration whose range ends with `;`: a Rust trait method without a
/// default body (rustBodyless, lineMarkers.ts:223-227).
fn rust_bodyless(item: &OutlineItem, text: &str) -> bool {
    let end = item.range.end;
    line_text(text, end.line as usize)
        .and_then(|l| l.chars().nth(end.col.saturating_sub(1) as usize))
        .is_some_and(|c| c == ';')
}

/// One spacer row per candidate that has inheritors (implementationLens.ts
/// lensesOf): the caller resolved and counted each candidate's targets.
/// The row goes above the candidate's attributes and annotations, below its
/// doc comments (declarationStart, upstream 3e4a68b1c).
pub fn inheritors_spacers(
    candidates: &[InheritorCandidate],
    counts: &[usize],
    ink: Hsla,
    text: &str,
    tx: &dyn Fn(&str) -> String,
) -> Vec<Spacer> {
    candidates
        .iter()
        .zip(counts)
        .filter(|(_, n)| **n > 0)
        .map(|(candidate, n)| {
            // ADAPTED: upstream routes every Code Vision row through
            // groupLenses' declarationStart (3e4a68b1c); the shell's
            // inheritors row is placed here, so the walk runs where the
            // row's line number comes from, not on the candidate's query
            // position (lsp_implementations still asks at the name).
            let line = declaration_start(text, candidate.line);
            Spacer::above(line, 1).with_text(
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
pub fn lens_spacers(lenses: &[CodeLens], text: &str, ink: Hsla) -> Vec<Spacer> {
    lenses
        .iter()
        .filter_map(|lens| {
            let title = lens.command.as_ref()?.title.clone();
            // ADAPTED: upstream groups each lens through declarationStart
            // (3e4a68b1c) so the row sits below doc comments, above
            // attributes; the shell places the row here.
            let line = declaration_start(text, lens.range.start.line as usize);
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
pub fn apply_lenses(lenses: &[CodeLens], text: &str, ink: Hsla) -> Rc<FixedSpacers> {
    Rc::new(FixedSpacers { spacers: lens_spacers(lenses, text, ink) })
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
        let spacers = lens_spacers(&lenses, "", Hsla::default());
        assert_eq!(spacers.len(), 1);
        assert!(spacers[0].is_above());
        assert_eq!(spacers[0].line(), 10);
        assert_eq!(spacers[0].text().unwrap().0, &SharedString::from("3 usages"));
    }

    // codeLens.test.ts (upstream 3e4a68b1c): the row lands above
    // attributes and annotations, below doc comments.
    #[test]
    fn lens_rows_sit_below_doc_comments_above_attributes() {
        let text = "mod a {\n    /// Docs\n    #[test]\n    #[ignore]\n    fn t() {}\n}\n@Test\nvoid x() {}\n/**\n * doc\n */\nfunction f() {}";
        // `fn t()` at 0-based line 4: above both attributes (line 2),
        // below the `///` doc comment (upstream expects 1-based 3).
        assert_eq!(declaration_start(text, 4), 2);
        // `void x()` at line 7: above `@Test`, line numbers unchanged.
        assert_eq!(declaration_start(text, 7), 6);
        // `function f()` at line 11: the doc block above is not skipped.
        assert_eq!(declaration_start(text, 11), 11);
        // `mod a` at line 0: nothing above.
        assert_eq!(declaration_start(text, 0), 0);
    }

    #[test]
    fn lens_rows_anchor_to_the_declaration_line() {
        // A C#-style doc block above the declaration stays above the row.
        let text =
            "/// <summary>\n/// Processes the booking request.\n/// </summary>\npublic void ProcessBooking()\n{\n}\n";
        assert_eq!(declaration_start(text, 3), 3);
    }

    #[test]
    fn lens_rows_stay_below_regular_comments() {
        let text = "/** Docs */\n@Test\nvoid x() {}\n// A regular comment\nprivate int _maxRetries = 3;\n";
        assert_eq!(declaration_start(text, 2), 1);
        assert_eq!(declaration_start(text, 4), 4);
    }

    #[test]
    fn lens_spacers_walk_above_attributes() {
        // The spacer row for a lens on `fn t()` lands above `#[test]`, not
        // above the doc comment.
        let text = "/// Docs\n#[test]\nfn t() {}\n";
        let lenses = vec![lens(2, "3 usages")];
        let spacers = lens_spacers(&lenses, text, Hsla::default());
        assert_eq!(spacers.len(), 1);
        assert_eq!(spacers[0].line(), 1);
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

    /// An outline item whose declaration spans `range` (the text the prefix
    /// rules read).
    fn outlined(
        kind: SymbolKind,
        range: ide_core::Range,
        selection_start: ide_core::Pos,
        children: Vec<OutlineItem>,
    ) -> OutlineItem {
        OutlineItem {
            name: String::new(),
            detail: None,
            kind,
            range,
            selection_range: ide_core::Range::new(selection_start, selection_start),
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
        let candidates = inheritor_candidates(&items, "", false);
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
    fn abstract_keyword_method_reads_implementations() {
        // A Java abstract class: its `abstract` methods read implementations
        // (lineMarkers.ts:204 ABSTRACT.test(p)), a plain one stays overrides.
        let text = "abstract class A {\n  abstract void fill();\n  void done() {}\n}\n";
        let klass = outlined(
            SymbolKind::Class,
            ide_core::Range::new(ide_core::Pos::new(0, 0), ide_core::Pos::new(3, 1)),
            ide_core::Pos::new(0, 13),
            vec![
                outlined(
                    SymbolKind::Method,
                    ide_core::Range::new(ide_core::Pos::new(1, 2), ide_core::Pos::new(1, 22)),
                    ide_core::Pos::new(1, 16),
                    Vec::new(),
                ),
                outlined(
                    SymbolKind::Method,
                    ide_core::Range::new(ide_core::Pos::new(2, 2), ide_core::Pos::new(2, 15)),
                    ide_core::Pos::new(2, 7),
                    Vec::new(),
                ),
            ],
        );
        let candidates = inheritor_candidates(&[klass], text, false);
        assert_eq!(candidates.len(), 3);
        assert!(candidates[1].abstract_method, "the abstract keyword marks the method");
        assert!(!candidates[2].abstract_method, "a plain method stays an override");
        let plain = |t: &str| t.to_string();
        assert_eq!(plain(inheritors_label(candidates[1].kind, false, true, 2)), "{n} implementations");
        assert_eq!(plain(inheritors_label(candidates[2].kind, false, false, 2)), "{n} overrides");
    }

    #[test]
    fn rust_bodyless_trait_method_reads_implementations() {
        // A Rust trait: a bodyless member is abstract, one with a default body
        // is not (rustBodyless, lineMarkers.ts:223-227).
        let text = "trait T {\n    fn required(&self);\n    fn provided(&self) {}\n}\n";
        // Upstream's fixture ends the range at the line's full length
        // (lineMarkers.test.ts:1753), so `end.col - 1` reads the `;`.
        let tr = outlined(
            SymbolKind::Trait,
            ide_core::Range::new(ide_core::Pos::new(0, 0), ide_core::Pos::new(3, 1)),
            ide_core::Pos::new(0, 6),
            vec![
                outlined(
                    SymbolKind::Method,
                    ide_core::Range::new(ide_core::Pos::new(1, 4), ide_core::Pos::new(1, 23)),
                    ide_core::Pos::new(1, 7),
                    Vec::new(),
                ),
                outlined(
                    SymbolKind::Method,
                    ide_core::Range::new(ide_core::Pos::new(2, 4), ide_core::Pos::new(2, 26)),
                    ide_core::Pos::new(2, 7),
                    Vec::new(),
                ),
            ],
        );
        let candidates = inheritor_candidates(&[tr], text, true);
        assert_eq!(candidates.len(), 3);
        assert!(candidates[1].abstract_method, "a bodyless trait member is abstract");
        assert!(!candidates[2].abstract_method, "a default body is not abstract");
    }

    #[test]
    fn interface_default_method_is_not_abstract() {
        // A Java interface method with a `default` body stays an override
        // (lineMarkers.ts:204 !DEFAULT.test(p)).
        let text = "interface I {\n  default void warm() {}\n  void cold();\n}\n";
        let iface = outlined(
            SymbolKind::Interface,
            ide_core::Range::new(ide_core::Pos::new(0, 0), ide_core::Pos::new(3, 1)),
            ide_core::Pos::new(0, 10),
            vec![
                outlined(
                    SymbolKind::Method,
                    ide_core::Range::new(ide_core::Pos::new(1, 2), ide_core::Pos::new(1, 24)),
                    ide_core::Pos::new(1, 15),
                    Vec::new(),
                ),
                outlined(
                    SymbolKind::Method,
                    ide_core::Range::new(ide_core::Pos::new(2, 2), ide_core::Pos::new(2, 14)),
                    ide_core::Pos::new(2, 7),
                    Vec::new(),
                ),
            ],
        );
        let candidates = inheritor_candidates(&[iface], text, false);
        assert_eq!(candidates.len(), 3);
        assert!(!candidates[1].abstract_method, "a default interface method is not abstract");
        assert!(candidates[2].abstract_method, "a plain interface method is abstract");
    }

    #[test]
    fn annotation_arguments_are_not_modifiers() {
        // `@SuppressWarnings("final")` must not read as a modifier on a
        // method of an interface (declarationPrefix, lineMarkers.ts:102).
        let text = "interface I {\n  @SuppressWarnings(\"abstract\") void odd();\n}\n";
        let iface = outlined(
            SymbolKind::Interface,
            ide_core::Range::new(ide_core::Pos::new(0, 0), ide_core::Pos::new(2, 1)),
            ide_core::Pos::new(0, 10),
            vec![outlined(
                SymbolKind::Method,
                ide_core::Range::new(ide_core::Pos::new(1, 2), ide_core::Pos::new(1, 46)),
                ide_core::Pos::new(1, 32),
                Vec::new(),
            )],
        );
        let candidates = inheritor_candidates(&[iface], text, false);
        // Abstract as an interface member, not from the annotation argument.
        assert!(candidates[1].abstract_method);
        // The same method of a plain class would not read abstract.
        let klass = outlined(
            SymbolKind::Class,
            ide_core::Range::new(ide_core::Pos::new(0, 0), ide_core::Pos::new(2, 1)),
            ide_core::Pos::new(0, 6),
            vec![outlined(
                SymbolKind::Method,
                ide_core::Range::new(ide_core::Pos::new(1, 2), ide_core::Pos::new(1, 46)),
                ide_core::Pos::new(1, 32),
                Vec::new(),
            )],
        );
        let candidates = inheritor_candidates(&[klass], text, false);
        assert!(!candidates[1].abstract_method);
    }

    #[test]
    fn inheritors_spacers_skip_zero_counts() {
        let candidates = vec![
            InheritorCandidate { kind: SymbolKind::Class, interface: false, abstract_method: false, line: 2, col: 0 },
            InheritorCandidate { kind: SymbolKind::Class, interface: false, abstract_method: false, line: 8, col: 0 },
        ];
        let plain = |text: &str| text.to_string();
        let spacers = inheritors_spacers(&candidates, &[0, 2], Hsla::default(), "", &plain);
        assert_eq!(spacers.len(), 1);
        assert_eq!(spacers[0].line(), 8);
        assert_eq!(spacers[0].text().unwrap().0, &SharedString::from("2 inheritors"));
    }

    #[test]
    fn inheritors_spacers_walk_above_attributes_below_docs() {
        // The inheritors row for `#[test] fn t()` sits above the attribute,
        // below the doc comment (declarationStart, 3e4a68b1c).
        let text = "/// Docs\n#[test]\nfn t() {}\n";
        let candidates = vec![InheritorCandidate {
            kind: SymbolKind::Method,
            interface: false,
            abstract_method: false,
            line: 2,
            col: 3,
        }];
        let plain = |text: &str| text.to_string();
        let spacers = inheritors_spacers(&candidates, &[1], Hsla::default(), text, &plain);
        assert_eq!(spacers.len(), 1);
        assert_eq!(spacers[0].line(), 1);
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
