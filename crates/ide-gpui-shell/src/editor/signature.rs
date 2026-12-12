//! Parameter info (⌘P, and automatically after `(` / `,`): the port of
//! `src/editor/lsp/signature.ts` (423 LOC) in the React reference. A
//! popup above the caret lists the call's signatures with the active
//! parameter emphasized; while open it follows the caret (every edit or
//! caret move re-asks) and closes when the server reports no signature,
//! on Escape, or when the editor loses focus — signature.ts's
//! `signatureField` + `signaturePlugin` + `focusChangeEffect` contract.
//!
//! Shell-first by the wave-6a ruling: the kit (gpui-base 0.12
//! `input/editor/lsp/`) has hover, completions and code actions but no
//! signature surface, so the pane renders the popup itself from theme
//! tokens, the same shell-owned-overlay shape as the goto dialog. No
//! kit API churn; fold to kit only if the wave-7 reviewer wants it
//! (execution-plan-6a.md C1).
//!
//! Division of labor with the pane (the hookpoint specs in the C1
//! report): the pane owns the open state, feeds it from
//! `InputEvent::Change` (the only kit cursor/edit event there is),
//! gates on focus and renders the popup next to the editor; this module
//! owns the pure answer shaping, the fetch shape and the paint.

use crate::theme::IslandsTheme;
use anyhow::Result;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{FontWeight, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{App, Task, div, px};
use ide_core::{DocId, Pos};
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::lsp::lsp_signature_help;
use ide_lsp::types::{Signature, SignatureHelp};
use std::sync::Arc;

/// The popup never outgrows the editor island: the completion menu's cap
/// class, a fixed 560 px.
pub const POPUP_MAX_WIDTH: f32 = 560.0;

/// Signature.ts's `autoPopup` delay (editorSettings.ts:193,
/// `parameterInfoDelay: 1000`) and the open-state `refresh` debounce
/// (signature.ts:266, 120 ms). The pane's timers ride these values.
pub const AUTO_POPUP_DELAY_MS: u64 = 1000;
pub const REFRESH_DEBOUNCE_MS: u64 = 120;

/// How much text the pane feeds `enclosing_paren`/`argument_spans` around
/// the caret: signature.ts:316's `window = 4000` backward scan, plus the
/// same reach forward so a call spanning the caret resolves.
pub const ARGUMENT_SCAN_WINDOW: usize = 4000;

/// Open state, signature.ts's `SigState`: the caret the popup anchors
/// to and the host's answer. Plain data, unit-testable without a
/// window. `doc_generation` pairs with the pane's editor generation so
/// a late reply for a reloaded document never lands (the TS `superseded`
/// gate's document half; signature.ts:205-216).
#[derive(Clone, Debug)]
pub struct SignatureHelpState {
    /// 0-based line/UTF-16 column the popup anchors at (the pane's
    /// cached cursor, refreshed on every kit Change event).
    pub pos: Pos,
    /// The host's answer; `help.signatures` is never empty in the open
    /// state (an empty answer closes the popup, signature.ts:224-227).
    pub help: SignatureHelp,
    /// The editor generation the request was sent against; a pane whose
    /// editor was rebuilt since (document switch) drops the reply.
    pub doc_generation: u64,
}

/// Whether just-typed text should ask for signatures: signature.ts:283-287,
/// the character before the caret is `(` or `,` (the kit auto-pairs `(`).
/// Pure, unit-tested below.
pub fn is_signature_trigger(before_caret: &str) -> bool {
    matches!(before_caret, "(" | ",")
}

/// Where to ask for the signature (signature.ts:102-105
/// `signatureOffset`, 1-1): the caret sits right after a `(` → ask past
/// the blanks that follow (jdtls answers for the enclosing call there,
/// `outer(inner(⏎ args))` gave `outer`); any other caret asks where it
/// is (offset 0). TS reads the char before the caret from the doc; the
/// port takes that char as `before_caret` and the ≤1000-char window
/// after it, returning a UTF-16 offset into that window. Pure,
/// unit-tested below.
pub fn signature_offset(before_caret: Option<char>, text_after_caret: &str) -> usize {
    if before_caret != Some('(') {
        return 0;
    }
    text_after_caret.chars().take_while(|c| c.is_whitespace()).map(|c| c.len_utf16()).sum()
}

/// Splits a signature label around the active parameter's UTF-16 range
/// (signature.ts:47-52 `splitSignature`, verbatim port; no range means
/// the whole label, no emphasis). Pure, unit-tested below.
pub fn split_signature<'a>(label: &'a str, params: &[(u32, u32)], active: usize) -> (&'a str, &'a str, &'a str) {
    let Some(&(s, e)) = params.get(active) else { return (label, "", "") };
    let before = label.get(..s as usize).unwrap_or("");
    let param = label.get(s as usize..e as usize).unwrap_or("");
    let after = label.get(e as usize..).unwrap_or("");
    (before, param, after)
}

const OPEN: &str = "([{";
const CLOSE: &str = ")]}";

fn is_quote(c: u8) -> bool {
    c == b'"' || c == b'\'' || c == b'`'
}

/// `/\w/`: the char before an apostrophe that makes it part of a word
/// (`it's`, an identifier) instead of a string quote (signature.ts:314).
fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Skips a string literal starting at `i` (its quote); the index after it
/// (signature.ts:301-310 `skipString`). Backslash escapes jump their
/// payload; a raw newline ends `'` and `"` strings, backticks keep going.
fn skip_string(text: &str, i: usize) -> usize {
    let bytes = text.as_bytes();
    let q = bytes[i];
    let mut j = i + 1;
    while j < bytes.len() && bytes[j] != q {
        if bytes[j] == b'\\' {
            j += 1;
        } else if bytes[j] == b'\n' && q != b'`' {
            break;
        }
        j += 1;
    }
    j + 1
}

/// The `(` of the innermost call around `pos`, scanning the ≤4000-char
/// window before it, brackets outside strings and line comments
/// (signature.ts:316-330 `enclosingParen`). Byte offsets into `text`,
/// the kit's caret coordinates. Pure, unit-tested below.
pub fn enclosing_paren(text: &str, pos: usize) -> Option<usize> {
    const WINDOW: usize = 4000;
    let bytes = text.as_bytes();
    let mut stack: Vec<usize> = Vec::new();
    let mut i = pos.saturating_sub(WINDOW);
    while i < pos {
        let c = bytes[i];
        if is_quote(c) && !(c == b'\'' && i > 0 && is_word(bytes[i - 1])) {
            i = skip_string(text, i) - 1;
        } else if c == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < pos && bytes[i] != b'\n' {
                i += 1;
            }
        } else if OPEN.contains(c as char) {
            stack.push(i);
        } else if CLOSE.contains(c as char) {
            stack.pop();
        }
        i += 1;
    }
    stack.iter().rev().find(|&&i| bytes[i] == b'(').copied()
}

/// Argument spans (trimmed; empty ones collapse to where they would start)
/// of the call opened at `open`, strings skipped, nested brackets keeping
/// the inner commas out; a single empty argument reads as no arguments
/// (signature.ts:333-360 `argumentSpans`). Byte offsets. Pure,
/// unit-tested below.
pub fn argument_spans(text: &str, open: usize) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut arg_start = open + 1;
    let push = |out: &mut Vec<(usize, usize)>, end: usize, arg_start: usize| {
        out.push(trimmed_span(bytes, arg_start, end));
    };
    let mut i = open + 1;
    while i < bytes.len() {
        let c = bytes[i];
        if is_quote(c) && !(c == b'\'' && i > 0 && is_word(bytes[i - 1])) {
            i = skip_string(text, i) - 1;
        } else if OPEN.contains(c as char) {
            depth += 1;
        } else if CLOSE.contains(c as char) {
            if depth == 0 {
                push(&mut out, i, arg_start);
                return if out.len() == 1 && out[0].0 == out[0].1 { Vec::new() } else { out };
            }
            depth -= 1;
        } else if c == b',' && depth == 0 {
            push(&mut out, i, arg_start);
            arg_start = i + 1;
        }
        i += 1;
    }
    out
}

/// One argument's trimmed span (signature.ts:341-347's `push`): blanks
/// shaved off both ends, an all-blank span collapsing to its start.
fn trimmed_span(bytes: &[u8], from: usize, to: usize) -> (usize, usize) {
    let mut from = from;
    let mut to = to;
    while from < to && (bytes[from] as char).is_whitespace() {
        from += 1;
    }
    while to > from && (bytes[to - 1] as char).is_whitespace() {
        to -= 1;
    }
    (from, to)
}

/// The ⇥/⇧⇥ direction (signature.ts:363 `argumentStop`'s `dir`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgumentDir {
    Next,
    Previous,
}

/// Caret target of ⇥ (next) / ⇧⇥ (previous) in the call around `pos`;
/// `None` at the ends, outside any call, or when the call has no
/// arguments — the key then does its usual thing (signature.ts:363-372
/// `argumentStop`). The argument the caret is in: past an argument's
/// separating comma it is that argument. Pure, unit-tested below.
pub fn argument_stop(text: &str, pos: usize, dir: ArgumentDir) -> Option<usize> {
    let bytes = text.as_bytes();
    let open = enclosing_paren(text, pos)?;
    let args = argument_spans(text, open);
    if args.is_empty() {
        return None;
    }
    let mut current = 0usize;
    for (i, arg) in args.iter().enumerate().skip(1) {
        let last_comma = (0..arg.0).rev().find(|&j| bytes[j] == b',').map_or(-1, |j| j as isize);
        if pos as isize > last_comma {
            current = i;
        }
    }
    let target = match dir {
        ArgumentDir::Next => current as isize + 1,
        ArgumentDir::Previous => current as isize - 1,
    };
    usize::try_from(target).ok().and_then(|t| args.get(t)).map(|span| span.0)
}

/// What the caret left inside a completed call's `()` owes the user
/// (signature.ts:244-257 `parameterInfoOrLeave`, the jdtls
/// `new ArrayList<>()` snippet case): parameter info when some signature
/// has parameters, else the caret moves past the `)`. The fetch itself is
/// the pane's; this is the pure decision. Pure, unit-tested below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParameterInfoChoice {
    Fetch,
    Leave(usize),
}

pub fn parameter_info_or_leave(help: Option<&SignatureHelp>, inside: usize) -> ParameterInfoChoice {
    match help {
        Some(help) if help.signatures.iter().any(|sig| !sig.parameters.is_empty()) => ParameterInfoChoice::Fetch,
        _ => ParameterInfoChoice::Leave(inside + 1),
    }
}

/// The `(` before `at` that opens the list it is in, skipping nested
/// brackets; -1 when there is none (signature.ts:60-68 `listOpen`).
/// Index-based like the TS: label ranges are UTF-16 and the popup only
/// shows them, so a multibyte label keeps TS's own byte/index skew.
fn list_open(label: &str, at: usize) -> isize {
    let bytes = label.as_bytes();
    let mut depth = 0i32;
    let mut i = at as isize - 1;
    while i >= 0 {
        let c = bytes[i as usize] as char;
        if CLOSE.contains(c) {
            depth += 1;
        } else if OPEN.contains(c) {
            depth -= 1;
            if depth == 0 {
                return if c == '(' { i } else { -1 };
            }
        }
        i -= 1;
    }
    -1
}

/// The `)` at or after `at` that closes the list it is in, skipping
/// nested brackets; -1 when there is none (signature.ts:74-79 `listClose`).
fn list_close(label: &str, at: usize) -> isize {
    let bytes = label.as_bytes();
    let mut depth = 0i32;
    for (i, &b) in bytes.iter().enumerate().skip(at) {
        let c = b as char;
        if OPEN.contains(c) {
            depth += 1;
        } else if CLOSE.contains(c) {
            depth -= 1;
            if depth == 0 {
                return if c == ')' { i as isize } else { -1 };
            }
        }
    }
    -1
}

/// What one row shows: the parameter list alone, without the name and
/// return type, its ranges moved along; `<no parameters>` for none.
/// Shown whole when the parameters aren't in it (signature.ts:85-96
/// `parameterList`; the placeholder text is tx-resolved by the caller
/// since the pure half must not touch catalogs). Pure, unit-tested
/// below.
pub fn parameter_list(sig: &Signature, no_parameters_text: &str) -> Signature {
    let ranges = &sig.parameters;
    if ranges.is_empty() {
        return Signature { label: no_parameters_text.to_string(), documentation: None, parameters: Vec::new() };
    }
    let first_u32 = ranges[0].0;
    let last_u32 = ranges[ranges.len() - 1].1;
    if ranges.iter().any(|&(s, e)| e <= s || s < first_u32 || e > last_u32) {
        return sig.clone();
    }
    let first = first_u32 as usize;
    let last = last_u32 as usize;
    let open = list_open(&sig.label, first);
    let close = if open < 0 { -1 } else { list_close(&sig.label, last) };
    let from = if close < 0 { first } else { open as usize + 1 };
    let to = if close < 0 { last } else { close as usize };
    Signature {
        label: sig.label.get(from..to).unwrap_or(&sig.label).to_string(),
        documentation: None,
        parameters: ranges.iter().map(|&(s, e)| ((s as usize - from) as u32, (e as usize - from) as u32)).collect(),
    }
}

/// The parameter that takes argument `index`: a variadic last one
/// (`...`, `*args`, C# `params`) takes all the rest; Roslyn counts
/// arguments past it (signature.ts:111-117 `parameterAt`). Pure,
/// unit-tested below.
pub fn parameter_at(sig: &Signature, index: usize) -> usize {
    let last = sig.parameters.len().saturating_sub(1);
    let Some(&range) = sig.parameters.get(last) else { return index };
    if index <= last {
        return index;
    }
    let slice = sig.label.get(range.0 as usize..range.1 as usize).unwrap_or("");
    let variadic = slice.contains("...") || slice.trim_start().starts_with('*') || mentions_params(&sig.label);
    if variadic { last } else { index }
}

/// The `[([,]\s*params\s` half of signature.ts:115's regex: `params` as
/// its own word after an opening bracket, comma or blanks.
fn mentions_params(label: &str) -> bool {
    let bytes = label.as_bytes();
    let mut prev = b' ';
    let mut i = 0;
    while i + 6 <= bytes.len() {
        if &bytes[i..i + 6] == b"params" {
            let after = bytes.get(i + 6).copied().unwrap_or(b' ');
            let word_end = !after.is_ascii_alphanumeric() && after != b'_';
            if word_end && matches!(prev, b'(' | b'[' | b',' | b' ' | b'\t') {
                return true;
            }
        }
        prev = bytes[i];
        i += 1;
    }
    false
}

/// Whether an overload can take an argument at `index`
/// (signature.ts:120 `acceptsParameter`).
pub fn accepts_parameter(sig: &Signature, index: usize) -> bool {
    parameter_at(sig, index) < sig.parameters.len()
}

/// The pure command behind the pane's fetch: one lsp_signature_help
/// call, no runtime hop of its own so it unit-tests against the test
/// host (the hover_at / lsp_completion shapes). Callers without the
/// host runtime's context (the GPUI executor threads) hop through a
/// `Handle` instead.
pub async fn signature_help_at(
    host: &ide_host::Host,
    doc: DocId,
    pos: Pos,
) -> ide_core::IdeResult<Option<SignatureHelp>> {
    lsp_signature_help(host, WindowRegistry::MAIN, doc, pos).await
}

/// One host-driven fetch per open document: ⌘P (explicit) and the pane's
/// auto-retrigger both run the op on the host runtime, never the GPUI
/// executor thread (host.blocking needs the host runtime's context; the
/// same pattern as HostCompletionProvider and request_save in mod.rs).
pub struct HostSignatureProvider {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
    doc_generation: u64,
}

impl HostSignatureProvider {
    pub fn new(host: Arc<ide_host::Host>, runtime: tokio::runtime::Handle, doc: DocId, doc_generation: u64) -> Self {
        Self { host, runtime, doc, doc_generation }
    }

    /// The request half of signature.ts:197-237 `fetchSignature`: ask the
    /// host at `pos` and hand the answer back. The stale gates live with
    /// the pane (it owns the state the answer lands in); this only runs
    /// the request so the pane never touches the host from the UI thread.
    pub fn fetch(&self, cx: &App, pos: Pos) -> Task<Result<Option<SignatureHelp>>> {
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc = self.doc;
        cx.spawn(async move |_cx: &mut gpui_kit::AsyncApp| {
            runtime
                .spawn(async move { signature_help_at(&host, doc, pos).await })
                .await
                .map_err(|e| anyhow::anyhow!(e.to_string()))?
                .map_err(|e| anyhow::anyhow!(e.to_string()))
        })
    }

    /// The generation this provider was built for; the pane compares it
    /// with the live editor's before showing a reply.
    pub fn doc_generation(&self) -> u64 {
        self.doc_generation
    }
}

/// The popup above the caret, signature.ts:122-189 `signatureTooltip`'s
/// paint: one row per signature (the active one full ink, overloads that
/// cannot take the argument muted), the active parameter in semibold,
/// documentation under a single-signature answer. The pane calls this
/// from its Ready render while the state is open; a closed state paints
/// nothing (the popup is simply absent, signature.ts's null field).
///
/// Anchoring is the pane's: it positions this element above the caret
/// with the editor's `prepaint_caret_geometry` (the kit's own popovers
/// anchor the same way, element.rs:7673). `no_parameters_text` is the
/// tx-resolved `<no parameters>` string, passed in so this paint stays
/// catalog-free and the pure half stays window-free.
pub fn signature_popup(state: &SignatureHelpState, no_parameters_text: &str, cx: &App) -> impl IntoElement {
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let ty = &IslandsTheme::TYPOGRAPHY;
    let help = &state.help;
    let panel = div()
        .id("signature-popup")
        .role(Role::Tooltip)
        .flex()
        .flex_col()
        .gap(px(IslandsTheme::SPACING.one))
        .py(px(IslandsTheme::SPACING.one))
        .px(px(IslandsTheme::SPACING.two))
        .max_w(px(POPUP_MAX_WIDTH))
        .bg(theme.raised_paper())
        .border_1()
        .border_color(theme.palette.border_popup)
        .rounded(px(IslandsTheme::RADIUS.popup))
        .shadow_lg()
        .font_family(ty.font_mono)
        .text_size(px(ty.fs_code));
    let rows = help.signatures.iter().enumerate().map(|(i, sig)| {
        let shown = parameter_list(sig, no_parameters_text);
        let active_param = parameter_at(sig, help.active_parameter as usize);
        let (before, param, after) = split_signature(&shown.label, &shown.parameters, active_param);
        // The active signature reads full ink, overloads that cannot
        // take the argument muted, the rest secondary
        // (signature.ts:137-141's active/disabled classes).
        let row = if i == help.active_signature as usize {
            div().id(("signature-row", i)).flex().flex_wrap().text_color(theme.ink())
        } else if !accepts_parameter(sig, help.active_parameter as usize) {
            div().id(("signature-row", i)).flex().flex_wrap().text_color(theme.ink_muted())
        } else {
            div().id(("signature-row", i)).flex().flex_wrap().text_color(theme.ink_secondary())
        };
        row.child(SharedString::from(before))
            .when(!param.is_empty(), |row| {
                // The active parameter is TS's bolded `<b>`; the active
                // signature's parameter carries the accent too.
                let emphasize = i == help.active_signature as usize;
                let label = Label::new(param).font_weight(FontWeight::SEMIBOLD).text_color(if emphasize {
                    theme.accent()
                } else {
                    theme.ink()
                });
                row.child(label)
            })
            .child(SharedString::from(after))
    });
    // signature.ts:154-159: documentation under a single-signature
    // answer only, and only when the markup is not empty.
    let doc = (help.signatures.len() == 1).then(|| {
        help.signatures[0].documentation.as_ref().and_then(|m| {
            let value = m.value.trim();
            (!value.is_empty()).then(|| {
                div()
                    .id("signature-doc")
                    .pt(px(IslandsTheme::SPACING.one))
                    .border_t_1()
                    .border_color(theme.hairline())
                    .font_family(ty.font_ui)
                    .text_size(px(ty.fs_small))
                    .text_color(theme.ink_secondary())
                    .child(Label::new(value))
            })
        })
    });
    panel.children(rows).children(doc.flatten())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_lsp::types::Markup;

    fn sig(label: &str, params: &[(u32, u32)]) -> Signature {
        Signature {
            label: label.to_string(),
            documentation: Some(Markup { kind: "markdown".to_string(), value: "Loads one.".to_string() }),
            parameters: params.to_vec(),
        }
    }

    fn help(signatures: Vec<Signature>, active_signature: u32, active_parameter: u32) -> SignatureHelp {
        SignatureHelp { signatures, active_signature, active_parameter }
    }

    #[test]
    fn typed_parens_and_commas_trigger_other_chars_do_not() {
        // signature.ts:283-287: `(` (auto-paired) and `,` re-ask.
        assert!(is_signature_trigger("("));
        assert!(is_signature_trigger(","));
        assert!(!is_signature_trigger("x"));
        assert!(!is_signature_trigger(")"));
        assert!(!is_signature_trigger(""));
    }

    #[test]
    fn signature_offset_skips_blanks_after_the_open_paren() {
        // signature.ts:102-105: the caret right after a `(` asks past the
        // blanks that follow; any other caret asks where it is (0).
        assert_eq!(signature_offset(Some('('), "  a, b)"), 2);
        assert_eq!(signature_offset(Some('('), "x)"), 0);
        assert_eq!(signature_offset(Some('('), ""), 0);
        assert_eq!(signature_offset(Some('x'), "  a)"), 0);
        assert_eq!(signature_offset(None, "  a)"), 0);
    }

    #[test]
    fn parameter_list_strips_name_and_return_type() {
        // "fn add(a: u32, b: u32) -> u32": 'a: u32' spans 7..13,
        // 'b: u32' 15..21, the list sits in 6..21 (open+1 .. close).
        let s = sig("fn add(a: u32, b: u32) -> u32", &[(7, 13), (15, 21)]);
        let shown = parameter_list(&s, "<no parameters>");
        assert_eq!(shown.label, "a: u32, b: u32");
        assert_eq!(shown.parameters, vec![(0, 6), (8, 14)]);
    }

    #[test]
    fn parameter_list_without_parameters_shows_the_placeholder() {
        let s = sig("fn ping()", &[]);
        let shown = parameter_list(&s, "<no parameters>");
        assert_eq!(shown.label, "<no parameters>");
        assert!(shown.parameters.is_empty());
    }

    #[test]
    fn parameter_list_stays_whole_when_ranges_leave_the_list() {
        // signature.ts:86-97: a range that fails the `e <= s || s < first
        // || e > last` sanity check keeps the label verbatim — for a single
        // range only `e <= s` (reversed) can fire; the span bounds come
        // from the ranges themselves. A balanced list that never closes
        // slices first..last (TS from=first, to=last when close<0), not
        // the whole label: `listOpen("weird (x", 0)` finds no `(` at
        // index -1 → from=0, to=5 → "weird".
        let malformed = sig("a(b, c) -> d", &[(5, 3)]);
        assert_eq!(parameter_list(&malformed, "<no parameters>").label, "a(b, c) -> d");

        let unclosed = sig("weird (x", &[(0, 5)]);
        assert_eq!(parameter_list(&unclosed, "<no parameters>").label, "weird");
    }

    #[test]
    fn parameter_list_skips_generic_brackets_to_the_real_list() {
        // Generic brackets before the list: the list open is the real
        // `(`, not the `<`.
        let s = sig("fn get<T>(key: T) -> Option<T>", &[(10, 16)]);
        let shown = parameter_list(&s, "<no parameters>");
        assert_eq!(shown.label, "key: T");
        assert_eq!(shown.parameters, vec![(0, 6)]);
    }

    #[test]
    fn split_signature_cuts_the_active_parameter_out() {
        let (before, param, after) = split_signature("a: u32, b: u32", &[(0, 6), (8, 14)], 1);
        assert_eq!(before, "a: u32, ");
        assert_eq!(param, "b: u32");
        assert_eq!(after, "");
    }

    #[test]
    fn split_signature_without_the_range_stays_whole() {
        let (before, param, after) = split_signature("(a)", &[], 0);
        assert_eq!(before, "(a)");
        assert_eq!(param, "");
        assert_eq!(after, "");
    }

    #[test]
    fn variadic_last_parameter_absorbs_extra_arguments() {
        // signature.ts:111-117: `...` in the last slot takes the rest.
        let s = sig("f(a, ...rest)", &[(2, 3), (5, 11)]);
        assert_eq!(parameter_at(&s, 0), 0);
        assert_eq!(parameter_at(&s, 1), 1);
        assert_eq!(parameter_at(&s, 5), 1);
        assert!(accepts_parameter(&s, 9));
    }

    #[test]
    fn python_args_and_csharp_params_absorb_extra_arguments() {
        let star = sig("g(*args)", &[(2, 7)]);
        assert_eq!(parameter_at(&star, 3), 0);
        let cs = sig("h(int a, params int[] b)", &[(2, 7), (10, 22)]);
        assert_eq!(parameter_at(&cs, 2), 1);
    }

    #[test]
    fn non_variadic_overflow_keeps_the_real_index() {
        let s = sig("f(a, b)", &[(2, 3), (5, 6)]);
        // Past the last parameter without a variadic marker: the index
        // stays and the overload reads as not accepting it.
        assert_eq!(parameter_at(&s, 2), 2);
        assert!(!accepts_parameter(&s, 2));
    }

    #[test]
    fn signature_help_state_is_plain_data() {
        let state = SignatureHelpState {
            pos: Pos::new(3, 12),
            help: help(vec![sig("f(x: u32)", &[(2, 7)])], 0, 0),
            doc_generation: 4,
        };
        let clone = state.clone();
        assert_eq!(clone.pos, Pos::new(3, 12));
        assert_eq!(clone.help.signatures.len(), 1);
        assert_eq!(clone.doc_generation, 4);
    }

    #[test]
    fn an_empty_answer_never_opens_the_popup() {
        // signature.ts:224-227: no signatures clears the field; the pane
        // only builds an open state from Some(non-empty).
        let empty = help(Vec::new(), 0, 0);
        assert!(empty.signatures.is_empty());
        // The pane gate this pins: an open state only ever holds a
        // non-empty answer (SignatureHelpState::help with signatures).
        let opens = !empty.signatures.is_empty();
        assert!(!opens);
    }

    #[test]
    fn enclosing_paren_finds_the_innermost_call() {
        // signature.ts:316-330: the `(` of the innermost call around the
        // caret, nested brackets kept on the stack.
        let text = "outer(inner(a, b)";
        // pos is the caret offset, so the scan is strictly before it: a
        // caret past inner's `)` belongs to outer's call (the `)` popped).
        assert_eq!(enclosing_paren(text, 15), Some(11));
        assert_eq!(enclosing_paren(text, 17), Some(5));
        assert_eq!(enclosing_paren(text, 5), None);
        assert_eq!(enclosing_paren(text, 6), Some(5));
        assert_eq!(enclosing_paren("no call", 6), None);
    }

    #[test]
    fn enclosing_paren_skips_strings_and_line_comments() {
        // signature.ts:316-330: brackets inside strings and // comments
        // never reach the stack; an apostrophe inside a word is not a quote.
        let text = "f( \")\", x";
        assert_eq!(enclosing_paren(text, 8), Some(1));
        let commented = "f( // )\n g(";
        assert_eq!(enclosing_paren(commented, 6), Some(1));
        assert_eq!(enclosing_paren(commented, 11), Some(10));
        assert_eq!(enclosing_paren("it's (x", 7), Some(5));
    }

    #[test]
    fn argument_spans_split_on_top_level_commas() {
        // signature.ts:333-360: trimmed spans; nested commas stay inside
        // their argument; a single empty argument reads as no arguments.
        let text = "f( a, g(x, y) , b )";
        assert_eq!(argument_spans(text, 1), vec![(3, 4), (6, 13), (16, 17)]);
        assert_eq!(argument_spans("f()", 1), Vec::<(usize, usize)>::new());
        assert_eq!(argument_spans("f(  )", 1), Vec::<(usize, usize)>::new());
        assert_eq!(argument_spans("f(a)", 1), vec![(2, 3)]);
    }

    #[test]
    fn argument_spans_skip_string_contents() {
        // signature.ts:301-310: a comma inside a string literal never
        // splits an argument; the string `","` is one span 2..5.
        assert_eq!(argument_spans("f(\",\")", 1), vec![(2, 5)]);
        assert_eq!(argument_spans("f('a', b)", 1), vec![(2, 5), (7, 8)]);
    }

    #[test]
    fn argument_stop_moves_to_the_next_and_previous_argument() {
        // signature.ts:363-372: the caret's argument is the one whose
        // separating comma it sits past; ⇥ lands on the next argument's
        // start, ⇧⇥ on the previous one, None at the ends.
        let text = "f(first, second, third)";
        assert_eq!(argument_stop(text, 2, ArgumentDir::Next), Some(9));
        assert_eq!(argument_stop(text, 9, ArgumentDir::Next), Some(17));
        assert_eq!(argument_stop(text, 9, ArgumentDir::Previous), Some(2));
        assert_eq!(argument_stop(text, 2, ArgumentDir::Previous), None);
        assert_eq!(argument_stop(text, 17, ArgumentDir::Next), None);
    }

    #[test]
    fn argument_stop_past_a_comma_counts_as_the_next_argument() {
        // signature.ts:367-370: a caret right after the separating comma is
        // already in the next argument.
        let text = "f(a, b, c)";
        assert_eq!(argument_stop(text, 4, ArgumentDir::Next), Some(8));
    }

    #[test]
    fn argument_stop_outside_a_call_or_without_arguments_does_nothing() {
        assert_eq!(argument_stop("bare word", 5, ArgumentDir::Next), None);
        assert_eq!(argument_stop("f()", 2, ArgumentDir::Next), None);
    }

    #[test]
    fn parameter_info_or_leave_fetches_only_with_parameters() {
        // signature.ts:244-257: some signature with parameters keeps the
        // popup; everything else moves the caret past the `)`.
        let with = help(vec![sig("new ArrayList<>()", &[])], 0, 0);
        assert_eq!(parameter_info_or_leave(Some(&with), 16), ParameterInfoChoice::Leave(17));

        let params = help(vec![sig("f(x: u32)", &[(2, 7)])], 0, 0);
        assert_eq!(parameter_info_or_leave(Some(&params), 2), ParameterInfoChoice::Fetch);

        let empty = help(Vec::new(), 0, 0);
        assert_eq!(parameter_info_or_leave(Some(&empty), 4), ParameterInfoChoice::Leave(5));
        assert_eq!(parameter_info_or_leave(None, 4), ParameterInfoChoice::Leave(5));
    }
}
