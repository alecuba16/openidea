//! Semantic tokens in the editor pane: the server's `lsp_semantic_tokens`
//! push painted over the syntax colours. Reference UI behaviour:
//! lsp/semantic/index.ts (request on open, edit-debounced refresh, the
//! server's `workspace/semanticTokens/refresh` re-asking, class mapping
//! through the TYPE_CLASS table, constants and constructors overridden).
//!
//! Division of labor with the kit (gpui-base 0.12,
//! `input/editor/lsp/semantic_tokens.rs`):
//! - the kit debounces every edit into `update_semantic_tokens` (100 ms),
//!   calls our `DocumentRangeSemanticTokensProvider`, caches the decoded
//!   ranges and paints them resolved against the active highlight theme;
//! - the provider runs the host op on the host runtime (the
//!   request_save/completion pattern) and translates the host's absolute
//!   `[line, col, len, typeIdx, modifierBits]` quintuples into the LSP
//!   delta encoding over a legend of theme token names;
//! - token *names* resolve at paint time, so theme switches recolour with
//!   no refetch; modifiers carry no kit style and drop here.
//!
//! TS gaps the kit cannot express (tracked in the chunk report): rainbow
//! locals (`cm-sem-rainbow-<n>`), namespace/deprecated/static classes and
//! the per-language `languageSemantics` hooks. The HighlightingLevel gate
//! (semantic/index.ts:296,334) is ported through [`SemanticGate`]: None
//! suppresses the push, Syntax keeps the colouring.

use std::ops::Range;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use gpui_kit::component::input::{DocumentRangeSemanticTokensProvider, EditorState, Rope};
use gpui_kit::gpui::{App, Context, Entity, Task, Window};
use ide_core::DocId;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::lsp::lsp_semantic_tokens;
use ide_lsp::types::SemanticTokens as HostTokens;
use lsp_types::{SemanticToken, SemanticTokenType, SemanticTokens as LspTokens, SemanticTokensLegend};

use crate::editor::EditorPane;
use crate::editor::highlighting_level::HighlightingLevel;

/// The legend names the translation can emit, in legend order. Each is a
/// key the kit's `SyntaxColors::style` knows (`highlighter/registry.rs:245`),
/// so paint-time resolution needs no provider cooperation.
pub const LEGEND: &[&str] =
    &["attribute", "constant", "function", "keyword", "preproc", "property", "type", "variable"];

/// semantic/index.ts TYPE_CLASS, retold in the kit's token vocabulary.
/// `variable` is absent on purpose: TS's `base !== "variable"` skip keeps
/// plain locals in the default text colour.
pub fn theme_type_name(type_name: &str, modifiers: &[&str]) -> Option<&'static str> {
    // jdtls marks constructors as a class with a `constructor` modifier;
    // IDEA colours them as methods.
    if modifiers.contains(&"constructor") {
        return Some("function");
    }
    // The constant override: an explicit `constant` modifier, or a static
    // readonly variable (semantic/index.ts:203-205).
    let constant = modifiers.contains(&"constant")
        || (type_name == "variable" && modifiers.contains(&"readonly") && modifiers.contains(&"static"));
    if constant {
        return Some("constant");
    }
    match type_name {
        "type" | "class" | "enum" | "interface" | "struct" | "typeAlias" | "builtinType" | "typeParameter"
        | "record" | "recordClass" | "recordStruct" | "delegate" => Some("type"),
        "selfTypeKeyword" | "selfKeyword" | "selfParameter" | "clsParameter" => Some("keyword"),
        "function" | "method" | "member" | "annotationMember" | "extensionMethod" => Some("function"),
        "macro" => Some("preproc"),
        "decorator" | "annotation" | "attribute" | "lifetime" => Some("attribute"),
        "recordComponent" | "field" | "property" => Some("property"),
        "enumMember" => Some("constant"),
        // Closest kit token; TS gives parameters their own colour.
        "parameter" => Some("variable"),
        // TS's `base !== "variable"` skip: plain locals stay unstyled.
        "variable" => None,
        _ => None,
    }
}

fn legend_index(name: &str) -> Option<u32> {
    LEGEND.iter().position(|candidate| *candidate == name).map(|index| index as u32)
}

fn empty_tokens() -> LspTokens {
    LspTokens { result_id: None, data: Vec::new() }
}

fn utf16_len(text: &str) -> u32 {
    text.chars().map(|c| c.len_utf16() as u32).sum()
}

/// Host absolute quintuples (UTF-16 line/col/len, ide-core coordinates) as
/// LSP delta-encoded tokens over [`LEGEND`]. Ranges clamp to their line the
/// semanticRanges way (col to the line's UTF-16 length, len to what remains,
/// lines past the document dropped), and unknown type names drop: the kit
/// resolves only legend names anyway.
pub fn to_lsp_tokens(text: &str, host: Option<&HostTokens>) -> LspTokens {
    let Some(host) = host else { return empty_tokens() };
    if host.data.len() % 5 != 0 {
        return empty_tokens();
    }
    // CM6's doc.lines: a trailing newline owns one final empty line.
    let lines: Vec<&str> = text.split('\n').collect();
    let mut spans: Vec<(u32, u32, u32, u32)> = Vec::with_capacity(host.data.len() / 5);
    for chunk in host.data.as_chunks::<5>().0 {
        let (line, col, len, type_idx, mods) = (chunk[0], chunk[1], chunk[2], chunk[3], chunk[4]);
        if len == 0 {
            continue;
        }
        let Some(line_text) = lines.get(line as usize).map(|l| l.strip_suffix('\r').unwrap_or(l)) else {
            continue;
        };
        let line_len = utf16_len(line_text);
        let col = col.min(line_len);
        let len = len.min(line_len - col);
        if len == 0 {
            continue;
        }
        let Some(type_name) = host.token_types.get(type_idx as usize).map(String::as_str) else {
            continue;
        };
        let modifier_names: Vec<&str> = host
            .token_modifiers
            .iter()
            .enumerate()
            .filter(|(bit, _)| mods & (1u32 << bit) != 0)
            .map(|(_, name)| name.as_str())
            .collect();
        let Some(name) = theme_type_name(type_name, &modifier_names).and_then(legend_index) else {
            continue;
        };
        spans.push((line, col, len, name));
    }
    spans.sort_unstable();
    let mut data = Vec::with_capacity(spans.len());
    let mut prev_line = 0u32;
    let mut prev_char = 0u32;
    for (line, col, len, name) in spans {
        let (delta_line, delta_start) = if line == prev_line { (0, col - prev_char) } else { (line - prev_line, col) };
        data.push(SemanticToken { delta_line, delta_start, length: len, token_type: name, token_modifiers_bitset: 0 });
        prev_line = line;
        prev_char = col;
    }
    LspTokens { result_id: None, data }
}

/// The pane's HighlightingLevel as shared push gate: None suppresses the
/// push, Syntax and Inspections keep it (semantic/index.ts:296,334 via
/// HighlightingLevel::applies_semantic). Arc + Mutex so the provider's
/// async capture stays Send.
#[derive(Debug, Default)]
pub struct SemanticGate {
    level: Mutex<HighlightingLevel>,
}

impl SemanticGate {
    pub fn new(level: HighlightingLevel) -> Self {
        Self { level: Mutex::new(level) }
    }

    pub fn set(&self, level: HighlightingLevel) {
        *self.level.lock().unwrap() = level;
    }

    pub fn level(&self) -> HighlightingLevel {
        *self.level.lock().unwrap()
    }

    /// None drops the semantic decorations entirely.
    pub fn applies(&self) -> bool {
        self.level().applies_semantic()
    }
}

/// Out-of-band refetch kick: the kit refetches on edits alone, so a
/// `workspace/semanticTokens/refresh` (or a level switch back over the
/// gate) asks through the kit's own pending-update path.
pub fn request_refresh(editor: &Entity<EditorState>, cx: &mut Context<EditorPane>) {
    editor.update(cx, |state, cx| state.refresh(cx));
}

/// One host-driven provider per open document, the HostCompletionProvider
/// shape (completion.rs:54): own Arc<Host> + runtime handle, ops on the
/// host runtime, never the GPUI executor thread. `last_count` is the pane's
/// uitest surface (expect_semantic_tokens).
pub struct HostSemanticTokensProvider {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
    gate: Arc<SemanticGate>,
    last_count: Arc<AtomicUsize>,
}

impl HostSemanticTokensProvider {
    pub fn new(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        doc: DocId,
        gate: Arc<SemanticGate>,
        last_count: Arc<AtomicUsize>,
    ) -> Rc<Self> {
        Rc::new(Self { host, runtime, doc, gate, last_count })
    }
}

impl DocumentRangeSemanticTokensProvider for HostSemanticTokensProvider {
    fn legend(&self) -> SemanticTokensLegend {
        SemanticTokensLegend {
            token_types: LEGEND.iter().map(|name| SemanticTokenType::from(*name)).collect(),
            token_modifiers: Vec::new(),
        }
    }

    fn semantic_tokens(
        &self,
        text: &Rope,
        _range: Range<usize>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<LspTokens>> {
        // semantic/index.ts:296: the None level drops the push.
        if !self.gate.applies() {
            self.last_count.store(0, Ordering::Relaxed);
            return Task::ready(Ok(empty_tokens()));
        }
        // Read the rope before leaving the app context; the async block owns
        // only Send data (the code_actions pattern, code_actions.rs:160).
        let text = text.to_string();
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc = self.doc;
        let last_count = self.last_count.clone();
        cx.spawn(async move |_| {
            // Errors map to an empty answer, the featureBackoff stance: a
            // file without a server must not hammer the op on every debounced
            // edit, and the kit skips failed fetches anyway.
            let fetched =
                runtime.spawn(async move { lsp_semantic_tokens(&host, WindowRegistry::MAIN, doc).await }).await;
            let tokens = match fetched {
                Ok(Ok(tokens)) => tokens,
                _ => None,
            };
            let tokens = to_lsp_tokens(&text, tokens.as_ref());
            last_count.store(tokens.data.len(), Ordering::Relaxed);
            Ok(tokens)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host_tokens(data: Vec<u32>, token_types: &[&str], token_modifiers: &[&str]) -> HostTokens {
        HostTokens {
            data,
            token_types: token_types.iter().map(|s| s.to_string()).collect(),
            token_modifiers: token_modifiers.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn decoded(tokens: &LspTokens) -> Vec<(u32, u32, u32, u32)> {
        let mut line = 0;
        let mut character = 0;
        tokens
            .data
            .iter()
            .map(|t| {
                if t.delta_line > 0 {
                    line += t.delta_line;
                    character = t.delta_start;
                } else {
                    character += t.delta_start;
                }
                (line, character, t.length, t.token_type)
            })
            .collect()
    }

    #[test]
    fn type_table_follows_the_ts_classes() {
        // semantic/index.ts TYPE_CLASS spot checks, in kit vocabulary.
        assert_eq!(theme_type_name("property", &[]), Some("property"));
        assert_eq!(theme_type_name("method", &[]), Some("function"));
        assert_eq!(theme_type_name("interface", &[]), Some("type"));
        assert_eq!(theme_type_name("macro", &[]), Some("preproc"));
        assert_eq!(theme_type_name("annotation", &[]), Some("attribute"));
        assert_eq!(theme_type_name("enumMember", &[]), Some("constant"));
        assert_eq!(theme_type_name("selfKeyword", &[]), Some("keyword"));
        // Servers send names TS never mapped; they drop.
        assert_eq!(theme_type_name("namespace", &[]), None);
        assert_eq!(theme_type_name("mysteryKind", &[]), None);
    }

    #[test]
    fn plain_variables_stay_uncoloured() {
        // semantic/index.ts:225 `base !== "variable"`: locals keep the
        // default text colour, no base class.
        assert_eq!(theme_type_name("variable", &[]), None);
        // Parameters get a colour in TS; the kit's closest token is variable.
        assert_eq!(theme_type_name("parameter", &[]), Some("variable"));
    }

    #[test]
    fn constructor_and_constant_overrides_win() {
        // jdtls: a class with the `constructor` modifier paints as a method.
        assert_eq!(theme_type_name("class", &["constructor"]), Some("function"));
        // An explicit `constant` modifier beats the base class.
        assert_eq!(theme_type_name("property", &["constant"]), Some("constant"));
        // A static readonly variable is a constant (semantic/index.ts:203-205).
        assert_eq!(theme_type_name("variable", &["readonly", "static"]), Some("constant"));
        // Readonly alone is not enough.
        assert_eq!(theme_type_name("variable", &["readonly"]), None);
    }

    #[test]
    fn every_mapped_name_has_a_legend_slot() {
        let kinds = [
            "type",
            "class",
            "enum",
            "interface",
            "struct",
            "typeAlias",
            "builtinType",
            "typeParameter",
            "record",
            "recordClass",
            "recordStruct",
            "delegate",
            "selfTypeKeyword",
            "selfKeyword",
            "selfParameter",
            "clsParameter",
            "function",
            "method",
            "member",
            "annotationMember",
            "extensionMethod",
            "macro",
            "decorator",
            "annotation",
            "attribute",
            "lifetime",
            "recordComponent",
            "field",
            "property",
            "enumMember",
            "parameter",
        ];
        for kind in kinds {
            let name = theme_type_name(kind, &[]).expect("mapped kind");
            assert!(legend_index(name).is_some(), "legend lacks {name}");
        }
    }

    #[test]
    fn legend_lists_the_emitted_names() {
        // legend() reads LEGEND alone, so the name set is the contract.
        let legend = SemanticTokensLegend {
            token_types: LEGEND.iter().map(|n| SemanticTokenType::from(*n)).collect(),
            token_modifiers: Vec::new(),
        };
        let names: Vec<&str> = legend.token_types.iter().map(|t| t.as_str()).collect();
        assert_eq!(names, LEGEND.to_vec());
        // No duplicates: a duplicate slot would make delta tokens ambiguous.
        let mut sorted = LEGEND.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), LEGEND.len());
    }

    #[test]
    fn translates_absolute_quintuples_to_delta_tokens() {
        let fn_idx = legend_index("function").unwrap();
        let type_idx = legend_index("type").unwrap();
        // (0,4,4) `method`, (0,10,3) `variable` (dropped by the table),
        // (1,0,3) `class`.
        let host =
            host_tokens(vec![0, 4, 4, 0, 0, 0, 10, 3, 1, 0, 1, 0, 3, 2, 0], &["method", "variable", "class"], &[]);
        let tokens = to_lsp_tokens("fn main() {}\nstruct S;\n", Some(&host));
        assert_eq!(decoded(&tokens), vec![(0, 4, 4, fn_idx), (1, 0, 3, type_idx)]);
    }

    #[test]
    fn same_line_tokens_delta_against_the_previous_start() {
        let fn_idx = legend_index("function").unwrap();
        let host = host_tokens(vec![0, 0, 3, 0, 0, 0, 5, 2, 0, 0], &["method"], &[]);
        let tokens = to_lsp_tokens("aaa bbbb cc\n", Some(&host));
        assert_eq!(tokens.data.len(), 2);
        assert_eq!((tokens.data[1].delta_line, tokens.data[1].delta_start), (0, 5));
        assert_eq!(decoded(&tokens), vec![(0, 0, 3, fn_idx), (0, 5, 2, fn_idx)]);
    }

    #[test]
    fn clamps_columns_and_lengths_to_the_line() {
        // Col 99 on "ab" clamps to 2 with no length left: the token drops.
        // The CR of a CRLF terminator is not content (line 0 is "ab").
        let host = host_tokens(vec![0, 99, 99, 0, 0, 1, 1, 2, 0, 0], &["method"], &[]);
        let tokens = to_lsp_tokens("ab\r\ncdef\n", Some(&host));
        let fn_idx = legend_index("function").unwrap();
        assert_eq!(decoded(&tokens), vec![(1, 1, 2, fn_idx)]);
    }

    #[test]
    fn multibyte_columns_count_utf16_units() {
        // 中 is 1 UTF-16 unit, 3 bytes: a token at col 3 len 1 covers it.
        let host = host_tokens(vec![0, 3, 1, 0, 0], &["method"], &[]);
        let tokens = to_lsp_tokens("let 中 = 1;\n", Some(&host));
        assert_eq!(decoded(&tokens), vec![(0, 3, 1, legend_index("function").unwrap())]);
    }

    #[test]
    fn skips_lines_past_the_document_and_unknown_types() {
        let host = host_tokens(vec![7, 0, 3, 0, 0, 0, 0, 3, 9, 0], &["method"], &[]);
        let tokens = to_lsp_tokens("abc\n", Some(&host));
        assert!(tokens.data.is_empty());
    }

    #[test]
    fn none_and_empty_hosts_answer_empty() {
        assert!(to_lsp_tokens("abc", None).data.is_empty());
        let host = host_tokens(Vec::new(), &[], &[]);
        assert!(to_lsp_tokens("abc", Some(&host)).data.is_empty());
        // A malformed payload (a dangling tail) answers empty, never panics.
        let host = host_tokens(vec![0, 0, 3, 0], &["method"], &[]);
        assert!(to_lsp_tokens("abc", Some(&host)).data.is_empty());
    }

    #[test]
    fn gate_follows_the_highlighting_level() {
        let gate = SemanticGate::new(HighlightingLevel::Inspections);
        assert!(gate.applies());
        gate.set(HighlightingLevel::Syntax);
        assert!(gate.applies());
        // semantic/index.ts:296: None drops the push.
        gate.set(HighlightingLevel::None);
        assert!(!gate.applies());
        assert_eq!(gate.level(), HighlightingLevel::None);
    }
}
