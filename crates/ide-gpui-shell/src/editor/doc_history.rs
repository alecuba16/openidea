//! Quick Documentation history, the port of `src/editor/lsp/docs.ts` +
//! `DocView.tsx` in the React reference. The kit's own hover popover
//! (gpui-component input/popovers/hover_popover.rs) paints one static
//! answer with no toolbar and no link following, so the shell overlay
//! reproduces DocView's surface instead: links to other symbols push their
//! documentation as the next history step (docs.ts followTo:196), ← / →
//! walk it (docStep:136), Edit Source jumps to the symbol's declaration
//! (editDocSource:142) and the whole view closes afterwards. Mouse hover
//! keeps the kit popover (hover.rs's provider feeds it); F1
//! (code.quickDocumentation) opens this overlay at the caret, the same
//! single DocView the TS F1 popup, hover and Documentation tool window
//! share (DocView.tsx:1-3). The tool-window host and the find bar are not
//! ported: the shell has no Documentation tool window yet (a documented
//! gap, not a silent one).

use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::text::{TextView, TextViewStyle};
use gpui_kit::component::{Disableable as _, IconName, Sizable};
use gpui_kit::gpui::{App, ClickEvent, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    WeakEntity, Window, div, px, rems,
};
use ide_gpui::platform::i18n;
use ide_lsp::types::Markup;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// DocView.tsx:74-91's geometry, scaled to the shell's overlays.
const PANEL_WIDTH: f32 = 560.0;
const PANEL_MAX_HEIGHT: f32 = 420.0;
const PANEL_TOP: f32 = 72.0;

/// One documentation page (popupStore's DocEntry): the rendered markup,
/// the file it came from and the declaration location Edit Source opens
/// (docs.ts docAt's `source` closure resolved eagerly; the shell has no
/// virtual documents to re-resolve).
#[derive(Clone, Debug)]
pub struct DocEntry {
    pub markup: Markup,
    pub file: PathBuf,
    /// The documented symbol's declaration, 0-based line/UTF-16 col.
    pub source: Option<(PathBuf, u32, u32)>,
}

/// docs.ts DocHistory: the shown pages and the cursor in them.
#[derive(Clone, Debug, Default)]
pub struct DocHistory {
    pub entries: Vec<DocEntry>,
    pub index: usize,
}

impl DocHistory {
    /// pushHistory (docs.ts:31): following a link drops the forward entries.
    pub fn push(&mut self, entry: DocEntry) {
        self.entries.truncate(self.index + 1);
        self.entries.push(entry);
        self.index = self.entries.len() - 1;
    }

    /// stepHistory (docs.ts:36): ← (-1) / → (+1), unchanged at the ends.
    pub fn step(&mut self, delta: i32) {
        let next = (self.index as i32 + delta).clamp(0, self.entries.len() as i32 - 1) as usize;
        self.index = next;
    }

    pub fn current(&self) -> Option<&DocEntry> {
        self.entries.get(self.index)
    }
}

/// What the shell learns from the overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocViewEvent {
    Closed,
    /// ← / → walk the history (docStep, docs.ts:136).
    Step(i32),
    /// Edit Source: open the declaration (path, line, col).
    EditSource {
        path: PathBuf,
        line: u32,
        col: u32,
    },
}

impl EventEmitter<DocViewEvent> for DocViewOverlay {}

/// The DocView overlay. The shell owns the DocHistory; the overlay reads
/// it each frame and emits `Closed` on Escape and outside clicks.
pub struct DocViewOverlay {
    theme: IslandsTheme,
    pub history: Rc<DocHistory>,
    focus_handle: FocusHandle,
}

impl DocViewOverlay {
    pub fn new(history: Rc<DocHistory>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self { theme: ide_gpui::platform::theme::theme(cx).clone(), history, focus_handle }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                cx.emit(DocViewEvent::Closed);
            }
            "left" => self.step_shell(-1, window, cx),
            "right" => self.step_shell(1, window, cx),
            "f4" => {
                // DocView.tsx:138: F4 runs Edit Source directly.
                cx.stop_propagation();
                self.edit_source(cx);
            }
            _ => {}
        }
    }

    fn step_shell(&mut self, delta: i32, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DocViewEvent::Step(delta));
        cx.notify();
    }

    fn edit_source(&mut self, cx: &mut Context<Self>) {
        let Some((path, line, col)) = self.history.current().and_then(|e| e.source.clone()) else {
            return;
        };
        cx.emit(DocViewEvent::EditSource { path, line, col });
    }

    /// markdown.ts sourceLink (219): a `file://` link points at the
    /// documentation's subject; `#L20` / `#L20,3` are 1-based there, so
    /// they shift down here. Virtual URIs (jdtls's `jdt://contents/…#L42`)
    /// share the shape minus the scheme.
    fn source_target(href: &str) -> Option<(PathBuf, u32, u32)> {
        let rest = href.strip_prefix("file://")?;
        let (path, hash) = rest.split_once('#').unwrap_or((rest, ""));
        if path.is_empty() {
            return None;
        }
        let path = percent_decode(path);
        // #L20,3 (the comma may arrive percent-encoded, typescript-language-server).
        let hash = hash.trim_start_matches('L').trim_start_matches('#').replace("%2C", ",");
        let nums: Vec<&str> = hash.split(',').collect();
        let line = nums.first().and_then(|s| s.parse::<u32>().ok()).map(|n| n.saturating_sub(1)).unwrap_or(0);
        let col = nums.get(1).and_then(|s| s.parse::<u32>().ok()).map(|n| n.saturating_sub(1)).unwrap_or(0);
        Some((PathBuf::from(path), line, col))
    }

    /// The documentation body (DocView.tsx:211-221's renderMarkup +
    /// docLinkHandler). A `file://` link click asks the shell for that
    /// symbol's docs (a new history step, docs.ts followTo:196); anything
    /// else opens as a URL the way the kit's own popover does.
    fn body(&self, entry: &DocEntry, weak: WeakEntity<Self>, _window: &mut Window, _cx: &mut App) -> AnyElement {
        let value: SharedString = entry.markup.value.clone().into();
        TextView::markdown("doc-history-body", value)
            .style(TextViewStyle::default().paragraph_gap(rems(0.5)).heading_font_size(|level, rem_size| match level {
                1..=3 => rem_size * 1,
                4 => rem_size * 0.9,
                _ => rem_size * 0.8,
            }))
            .selectable(true)
            .on_link_click(move |href: &SharedString, event: &ClickEvent, _window: &mut Window, cx: &mut App| {
                let primary = match event {
                    ClickEvent::Mouse(click) => click.up.modifiers.secondary(cx),
                    _ => false,
                };
                let Some(target) = Self::source_target(href) else {
                    if href.starts_with("http://") || href.starts_with("https://") {
                        cx.open_url(href);
                    }
                    return;
                };
                let (path, line, col) = target;
                // ⌘-click opens the source instead (docLinkHandler:216);
                // a plain click follows in place.
                if primary {
                    weak.update(cx, |_, cx| {
                        cx.emit(DocViewEvent::EditSource { path, line, col });
                    })
                    .ok();
                    return;
                }
                weak.update_in(cx, move |this, window, cx| {
                    this.fetch_entry(path, line, col, window, cx);
                })
                .ok();
            })
            .into_any_element()
    }

    /// docs.ts docAt (170): read the linked line and ask the host at the
    /// link's column, then at the identifiers after declaration keywords
    /// (hoverCandidates:160); the first non-empty hover becomes the next
    /// history step. Without docs the source opens (followTo:199).
    fn fetch_entry(&mut self, path: PathBuf, line: u32, col: u32, window: &mut Window, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        cx.spawn_in(window, async move |this, cx| {
            let entry = doc_at(&host, &path, line, col).await.ok().flatten();
            _ = this.update_in(cx, |this, _window, cx| match entry {
                Some((markup, source)) => {
                    if let Some(history) = Rc::get_mut(&mut this.history) {
                        history.push(DocEntry { markup, file: path.clone(), source });
                    }
                    cx.notify();
                }
                // No docs for the target: open its source and close
                // (followTo:199-204).
                None => cx.emit(DocViewEvent::EditSource { path, line, col }),
            });
        })
        .detach();
    }

    fn panel(&mut self, weak: WeakEntity<Self>, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let tx = i18n::text_catalogs(cx);
        let back_label = tx.tx("Back", &[]).to_string();
        let forward_label = tx.tx("Forward", &[]).to_string();
        let edit_label = tx.tx("Edit Source", &[]).to_string();
        let empty_label = tx.tx("Nothing to show", &[]).to_string();
        let p = &theme.palette;
        let icon_variant = |cx: &App| {
            ButtonCustomVariant::new(cx).color(p.danger.alpha(0.)).foreground(p.fg_muted).hover(p.bg_toolbar_hover)
        };
        let history = self.history.clone();
        let at_start = history.index == 0;
        let at_end = history.index + 1 >= history.entries.len();
        let entry = history.current().cloned();

        // DocView.tsx:235-265: back/forward, then Edit Source when the
        // entry knows its declaration.
        let back = Button::new("doc-back")
            .icon(IconName::ArrowLeft)
            .accessibility_label(back_label.clone())
            .tooltip(back_label)
            .xsmall()
            .compact()
            .custom(icon_variant(cx))
            .disabled(at_start)
            .on_click(cx.listener(move |this, _, window, cx| this.step_shell(-1, window, cx)));
        let forward = Button::new("doc-forward")
            .icon(IconName::ArrowRight)
            .accessibility_label(forward_label.clone())
            .tooltip(forward_label)
            .xsmall()
            .compact()
            .custom(icon_variant(cx))
            .disabled(at_end)
            .on_click(cx.listener(move |this, _, window, cx| this.step_shell(1, window, cx)));
        let edit = history.current().and_then(|e| e.source.clone()).map(|(path, line, col)| {
            Button::new("doc-edit-source")
                .icon(IconName::FileText)
                .accessibility_label(edit_label.clone())
                .tooltip(edit_label)
                .xsmall()
                .compact()
                .custom(icon_variant(cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.emit(DocViewEvent::EditSource { path: path.clone(), line, col });
                    let _ = this;
                }))
        });

        div()
            .id("doc-history-panel")
            .occlude()
            .rounded_lg()
            .border_1()
            .border_color(p.border)
            .bg(p.bg_selected)
            .shadow_md()
            .w(px(PANEL_WIDTH))
            .max_h(px(PANEL_MAX_HEIGHT))
            .flex()
            .flex_col()
            .overflow_hidden()
            .map(|this| match entry {
                Some(entry) => this
                    .child(div().id("doc-history-body-scroll").flex_1().overflow_y_scroll().p_3().child(self.body(
                        &entry,
                        weak.clone(),
                        window,
                        cx,
                    )))
                    .child(
                        div()
                            .id("doc-history-toolbar")
                            .flex()
                            .items_center()
                            .gap_1()
                            .border_t_1()
                            .border_color(p.border)
                            .p_1()
                            .child(back)
                            .child(forward)
                            .children(edit),
                    ),
                None => this.child(Label::new(empty_label).p_3()),
            })
    }
}

impl Render for DocViewOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let bounds = window.bounds();
        let vw = bounds.size.width.as_f32();
        let pos = px((vw - PANEL_WIDTH) / 2.0);
        let weak = cx.weak_entity();
        div()
            .id("doc-history-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(DocViewEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("doc-history-anchor")
                    .absolute()
                    .left(pos)
                    .top(px(PANEL_TOP))
                    .child(self.panel(weak, window, cx)),
            )
    }
}

/// percent-decodes the path of a `file://` doc link (URL-encoded spaces
/// and non-ASCII in symbol paths).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            let hex = |b: u8| (b as char).to_digit(16).unwrap() as u8;
            out.push(hex(bytes[i + 1]) << 4 | hex(bytes[i + 2]));
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// docs.ts hoverCandidates (160): the link's own column, then the
/// identifiers after declaration keywords (links often point at the start
/// of `export class Foo`).
fn hover_candidates(line_text: &str, col: u32) -> Vec<u32> {
    const KEYWORDS: &[&str] = &[
        "export",
        "default",
        "declare",
        "abstract",
        "pub",
        "public",
        "private",
        "protected",
        "internal",
        "static",
        "final",
        "async",
        "const",
        "let",
        "var",
        "val",
        "function",
        "fun",
        "fn",
        "func",
        "def",
        "class",
        "interface",
        "struct",
        "enum",
        "trait",
        "type",
        "impl",
        "mod",
        "object",
        "record",
        "override",
        "readonly",
        "open",
        "data",
        "sealed",
        "extends",
        "implements",
    ];
    let mut out = vec![col];
    let mut rest = line_text;
    let mut base = 0u32;
    while out.len() < 5 {
        let Some(at) = rest.find(|c: char| c.is_alphanumeric() || c == '_' || c == '$') else { break };
        let before = &rest[..at];
        base += before.chars().count() as u32;
        let word: String = rest[at..].chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$').collect();
        let word_len = word.chars().count() as u32;
        if base >= col && !KEYWORDS.contains(&word.as_str()) && !out.contains(&base) {
            out.push(base);
        }
        base += word_len;
        rest = &rest[at + word.len()..];
    }
    out
}

/// Kotlin LSP flattens the primary constructor, even when the source puts
/// each property on its own line (src/editor/lsp/semantic/kotlin/
/// documentation.ts formatDocSignature, upstream 171b87fbe). Rewrites a
/// `data class` constructor one parameter per line, closing paren on its
/// own line; anything ambiguous stays as received.
//
// ADAPTED: ported as a pure function taking the code block's text. The
// caller locates the leading fenced block (upstream's markdown.ts picks
// the first `pre > code` child); Kotlin's LS otherwise delivers the whole
// signature on one line, which overflows the narrow doc panel.
pub fn format_doc_signature(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    // >80 chars, no newline, raw strings and interpolation keep their
    // source formatting (unescaped quotes and commas inside them).
    if chars.len() <= 80 || text.contains('\n') || text.contains("\"\"\"") || text.contains("${") {
        return text.to_string();
    }
    // Only reflow unambiguous constructor lists; `\p{L}` covers Kotlin's
    // Unicode identifiers. No lookbehind needed: the `->` skip is handled
    // in the walk below.
    static HEADER: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let header = HEADER.get_or_init(|| {
        regex::Regex::new(
            r"^(?:(?:\w|\p{L})+ )*data class [\p{L}\p{N}_]+(?:<[^()]+>)?(?: (?:(?:\w|\p{L})+ )*constructor)? *\(",
        )
        .expect("static pattern")
    });
    let Some(header) = header.find(text) else { return text.to_string() };
    if header.start() != 0 {
        return text.to_string();
    }
    let header_prefix: String = header.as_str().chars().collect();
    let header_len = header_prefix.chars().count();

    // Skip commas in strings, type arguments, function types and default
    // expressions (nested parens: each opener pushes its closer).
    let closer = |c: char| match c {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '<' => Some('>'),
        _ => None,
    };
    let mut fields: Vec<String> = Vec::new();
    let mut stack: Vec<char> = Vec::new();
    let mut quote = '\0';
    let mut start = header_len;
    let mut i = header_len;
    while i < chars.len() {
        let ch = chars[i];
        if quote != '\0' {
            if ch == '\\' && quote != '`' {
                i += 1;
            } else if ch == quote {
                quote = '\0';
            }
        } else if ch == '"' || ch == '\'' || ch == '`' {
            quote = ch;
        } else if ch == '/' && i + 1 < chars.len() && (chars[i + 1] == '/' || chars[i + 1] == '*') {
            return text.to_string();
        } else if let Some(open) = closer(ch) {
            stack.push(open);
        } else if ch == '>' && i > 0 && chars[i - 1] == '-' {
            // Lambda `->`, not a type-argument closer.
        } else if stack.is_empty() && (ch == ',' || ch == ')') {
            let field: String = chars[start..i].iter().collect::<String>().trim().to_string();
            if !field.is_empty() {
                fields.push(format!("{field}{}", if ch == ',' { "," } else { "" }));
            } else if ch == ',' {
                return text.to_string();
            }
            if ch == ')' {
                if fields.len() < 2 {
                    return text.to_string();
                }
                let joined = fields.join("\n    ");
                let tail: String = chars[i..].iter().collect();
                return format!("{header_prefix}\n    {joined}\n{tail}");
            }
            start = i + 1;
        } else if matches!(ch, ')' | ']' | '}' | '>') && stack.pop() != Some(ch) {
            return text.to_string();
        }
        i += 1;
    }
    text.to_string()
}

/// docs.ts prepareDocSignature (171b87fbe): the leading fenced code block
/// of a Kotlin hover reflows through [`format_doc_signature`]; other blocks
/// (KDoc examples) stay as received. Returns the rewritten markup when
/// anything changed.
//
// ADAPTED: upstream calls a per-language formatter from markdown.ts
// (`code.parentElement === root.firstElementChild`); the shell's
// TextView::markdown renders the value, so the reflow happens on the markup
// string before it reaches the view. The `sourceLines` weakmap half (link
// search line counting, docs.ts:231) has no counterpart here: the shell's
// links are markdown links resolved from `entry.source`, no textContent
// line search exists, and it is deliberately not ported.
fn prepare_doc_signature(markup: &Markup, language: &str) -> Option<Markup> {
    if markup.kind != "markdown" || language != "kotlin" {
        return None;
    }
    let value = markup.value.as_str();
    // The first fenced block, whichever info string it carries.
    let after = value.strip_prefix("```")?;
    let nl = after.find('\n')?;
    let (info, rest) = (&after[..nl], &after[nl + 1..]);
    if info.contains('`') {
        return None;
    }
    let (body, tail) = rest.split_once("\n```")?;
    let formatted = format_doc_signature(body);
    if formatted == body {
        return None;
    }
    let rewritten = format!("```{info}\n{formatted}\n```{tail}");
    Some(Markup { kind: markup.kind.clone(), value: rewritten })
}

/// docs.ts docAt (170) with the source closure resolved: read the linked
/// line (fs_read + the doc's synced text), ask lsp_hover at each candidate
/// column, return the first non-empty answer plus the declaration
/// location Edit Source opens.
pub async fn doc_at(
    host: &std::sync::Arc<ide_host::Host>,
    path: &Path,
    line: u32,
    col: u32,
) -> ide_core::IdeResult<Option<(Markup, Option<(PathBuf, u32, u32)>)>> {
    use ide_gpui::platform::window::WindowRegistry;
    // doc_open is idempotent for open files (main.rs:2743).
    let doc = ide_host::ops::doc::doc_open(host, WindowRegistry::MAIN, path.to_path_buf()).await?;
    // DocView.tsx:215 renderMarkup's prepareDocSignature runs with the doc's
    // language; the shell knows it from the document it just opened
    // (upstream 171b87fbe).
    let language = doc.language.as_str().to_string();
    let line_text = doc.text.lines().nth(line as usize).unwrap_or("").to_string();
    for candidate in hover_candidates(&line_text, col) {
        let pos = ide_core::Pos::new(line, candidate);
        let request = ide_core::RequestId::next();
        let hover = ide_host::ops::lsp::lsp_hover(host, WindowRegistry::MAIN, request, doc.id, pos).await?;
        if let Some(hover) = hover
            && !hover.contents.value.trim().is_empty()
        {
            let contents = prepare_doc_signature(&hover.contents, &language).unwrap_or_else(|| hover.contents.clone());
            let source = Some((path.to_path_buf(), line, candidate));
            return Ok(Some((contents, source)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_drops_forward_entries() {
        let mut h = DocHistory::default();
        let entry = |file: &str| DocEntry {
            markup: ide_lsp::types::Markup { kind: "markdown".into(), value: file.into() },
            file: PathBuf::from(file),
            source: None,
        };
        h.push(entry("a"));
        h.push(entry("b"));
        h.step(-1);
        h.push(entry("c"));
        assert_eq!(h.entries.len(), 2);
        assert_eq!(h.entries[h.index].markup.value, "c");
    }

    #[test]
    fn step_clamps_at_the_ends() {
        let mut h = DocHistory::default();
        h.push(DocEntry {
            markup: ide_lsp::types::Markup { kind: "markdown".into(), value: String::new() },
            file: PathBuf::new(),
            source: None,
        });
        assert_eq!(h.index, 0);
        h.step(-1);
        assert_eq!(h.index, 0);
        h.step(1);
        assert_eq!(h.index, 0);
    }

    #[test]
    fn source_link_parses_line_and_col() {
        let (path, line, col) = DocViewOverlay::source_target("file:///a%20b.rs#L20,3").unwrap();
        assert_eq!(path, PathBuf::from("/a b.rs"));
        assert_eq!((line, col), (19, 2));
        let (path, line, col) = DocViewOverlay::source_target("file:///c.rs#L42").unwrap();
        assert_eq!(path, PathBuf::from("/c.rs"));
        assert_eq!((line, col), (41, 0));
        assert!(DocViewOverlay::source_target("https://example.com").is_none());
    }

    #[test]
    fn candidates_skip_declaration_keywords_and_back_columns() {
        let c = hover_candidates("export class Foo", 0);
        assert_eq!(c, vec![0, 13]);
        assert_eq!(hover_candidates("fn foo", 3)[0], 3);
    }

    // Upstream docs.test.ts "Quick Documentation signatures" + the wrapped
    // Popups.test.tsx case (171b87fbe).
    const LONG_FIELDS: &str = "val id: String, val label: String, val options: Map<String, List<String>> = ...";

    #[test]
    fn short_kotlin_signature_is_untouched() {
        assert_eq!(
            format_doc_signature("data class Point(val x: Int, val y: Int)"),
            "data class Point(val x: Int, val y: Int)"
        );
    }

    #[test]
    fn multiline_and_truncated_signatures_are_untouched() {
        // Already multiline.
        let already = format!("data class Record(\n  {LONG_FIELDS}\n)");
        assert_eq!(format_doc_signature(&already), already);
        // Unclosed constructor: not ambiguous, stays as received.
        let open = format!("data class Record({LONG_FIELDS}");
        assert_eq!(format_doc_signature(&open), open);
        // Not a data class.
        let other = format!("class Record({LONG_FIELDS})");
        assert_eq!(format_doc_signature(&other), other);
    }

    #[test]
    fn annotation_before_constructor_is_untouched() {
        let annotated = format!("data class Record @Inject(a, b) constructor({LONG_FIELDS})");
        assert_eq!(format_doc_signature(&annotated), annotated);
    }

    #[test]
    fn raw_string_default_keeps_source_formatting() {
        // A raw string contains unescaped quotes and commas: skipped whole.
        let raw = "data class RawExample(val first: String = \"\"\"x\", y\"\"\", val second: String = \"\"\"p\", q\"\"\", val third: Int = 1)";
        assert_eq!(format_doc_signature(raw), raw);
    }

    #[test]
    fn interpolation_default_keeps_source_formatting() {
        let template =
            "data class Template(val first: String = \"${join(\"a, b\")}\", val second: String = \"example\")";
        assert_eq!(format_doc_signature(template), template);
    }

    #[test]
    fn long_constructor_wraps_one_parameter_per_line() {
        // Popups.test.tsx: one property per line, closing paren alone.
        let fields = [
            "val region: String",
            "val tags: Map<String, List<Pair<Int, String>>> = ...",
            "val service: String? = \"door, to door\"",
            "val onChange: (Int, String) -> Unit = ...",
        ];
        let signature = format!("data class DeliveryOptions({})", fields.join(", "));
        let expected = format!("data class DeliveryOptions(\n    {}\n)", fields.join(",\n    "));
        assert_eq!(format_doc_signature(&signature), expected);
    }

    #[test]
    fn long_constructor_keeps_trailing_supertype() {
        // docs.test.ts: `) : Container<T>` stays after the closing paren.
        let fields = ["val label: String = join(\"a, b\", \"c\")", "val contents: List<Item> = emptyList()"];
        let signature = format!("internal data class Box<T>({},) : Container<T>", fields.join(", "));
        let expected = format!("internal data class Box<T>(\n    {},\n) : Container<T>", fields.join(",\n    "));
        assert_eq!(format_doc_signature(&signature), expected);
    }

    #[test]
    fn prepare_signature_reflows_only_the_leading_kotlin_fence() {
        let fields = [
            "val region: String",
            "val tags: Map<String, List<Pair<Int, String>>> = ...",
            "val service: String? = \"door, to door\"",
            "val onChange: (Int, String) -> Unit = ...",
        ];
        let signature = format!("data class DeliveryOptions({})", fields.join(", "));
        let fence = format!("```kotlin\n{signature}\n```");
        let value = format!("{fence}\n\nExample\n\n{fence}");
        let markup = Markup { kind: "markdown".into(), value };
        let rewritten = prepare_doc_signature(&markup, "kotlin").expect("the leading fence reflows");
        let wrapped = format!("data class DeliveryOptions(\n    {}\n)", fields.join(",\n    "));
        let expected_fence = format!("```kotlin\n{wrapped}\n```");
        assert_eq!(rewritten.value.as_str(), format!("{expected_fence}\n\nExample\n\n{fence}"));
        // A non-kotlin doc never reflows.
        let java = Markup { kind: "markdown".into(), value: fence };
        assert!(prepare_doc_signature(&java, "java").is_none());
    }
}
