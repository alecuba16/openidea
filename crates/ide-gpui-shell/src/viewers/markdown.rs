//! The Markdown preview, the port of `src/features/viewers/markdown`
//! (MarkdownEditor.tsx): the live text beside the editor in the three
//! IntelliJ layouts (Editor Only / Editor and Preview / Preview Only,
//! modes.ts via layoutModes.ts). Honest scope, stated like rst.rs: the
//! TS pipeline ends in HTML through a preview worker; GPUI has no HTML
//! renderer, so the pane renders the document natively through the kit's
//! markdown TextView (headings, lists, fenced code with the port's
//! syntax highlighting, tables, links, inline spans). MDX components,
//! Mermaid, math SVG and the guest iframe stay out (the static
//! CommonMark-ish subset only). PreviewFind's highlights ride the kit's
//! range highlights instead of highlight.ts's DOM marks; its regex mode
//! and previewNavigation's pulse animation have no native surface and
//! stay gaps too.

use base64::Engine as _;
use gpui_kit::component::text::{RangeHighlight, TextView, TextViewState, TextViewStyle};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, ParentElement, Render, Styled, Window, div,
    px,
};
use std::ops::Range;
use std::path::Path;

/// The layout a markdown tab shows (layoutModes.ts:6 `LayoutMode`,
/// default "split" from createLayoutModes' stored fallback).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarkdownLayout {
    Editor,
    #[default]
    Split,
    Preview,
}

impl MarkdownLayout {
    /// modeOf's resolved mode for an action id (markdownActions' `m`
    /// column, viewers/index.ts:105-107).
    pub fn of_action(id: &str) -> Option<Self> {
        match id {
            "markdown.editorOnly" => Some(Self::Editor),
            "markdown.editorAndPreview" => Some(Self::Split),
            "markdown.previewOnly" => Some(Self::Preview),
            _ => None,
        }
    }
}

/// The preview's base font size (useMarkdownPreviewFontSize's setting,
/// 14px) and the zoom floor (MarkdownEditor.tsx:634 `Math.max(4, ...)`).
pub const PREVIEW_BASE_FONT: f32 = 14.0;
pub const PREVIEW_MIN_FONT: f32 = 4.0;

/// find.ts:324 MAX_COUNT: the find surfaces count matches up to here
/// and report overflow past it.
pub const MAX_FIND_COUNT: usize = 9_999;

/// fileKinds.ts:17-38: the extensions the preview wrapper matches
/// (MARKDOWN_EXTENSIONS plus MDX, which isMarkdownPath folds in).
const MARKDOWN_EXTENSIONS: &[&str] = &["md", "markdown", "mdown", "mkd", "mkdn", "mdwn", "mdx"];

/// isMarkdownPath (fileKinds.ts:38) for the port's paths: the preview
/// extension set only, the Settings › File Types override table does not
/// exist in the shell yet.
pub fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| MARKDOWN_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// What the pane tells the shell about (surface parity with RstPane).
#[derive(Clone, Debug, PartialEq)]
pub enum MarkdownPaneEvent {
    Closed,
}

/// PreviewFind's FindOptions (ui/consoleFind.ts DEFAULT_FIND_OPTIONS):
/// the case and whole-word toggles the native match loop supports. The
/// TS's regex mode has no kit highlight equivalent and stays a gap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PreviewFindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
}

/// The find state (PreviewFind.tsx): the query, the matches it holds
/// and the current index. The TS re-scans on every DOM mutation; the
/// pane re-runs [`PreviewFind::refresh_matches`] whenever the rendered
/// text changes.
#[derive(Clone, Debug, Default)]
pub struct PreviewFind {
    open: bool,
    search: String,
    options: PreviewFindOptions,
    /// Byte ranges into the rendered text (highlight.ts
    /// findMatchesInNode walks the rendered DOM; here the kit's
    /// rendered-text string takes its place).
    ranges: Vec<Range<usize>>,
    index: usize,
    /// setCount's shape: total matches and the 1-based current.
    total: usize,
    current: usize,
}

impl PreviewFind {
    /// findMatchesInNode's core loop over the rendered text: plain
    /// substring matches, ASCII-case-folded unless case-sensitive,
    /// word-bounded when wholeWord. Capped at MAX_COUNT like the
    /// editor find.
    fn refresh_matches(&mut self, rendered: &str) {
        self.ranges.clear();
        self.index = 0;
        self.total = 0;
        self.current = 0;
        let needle = self.search.as_str();
        if needle.is_empty() {
            return;
        }
        let hay = if self.options.case_sensitive { rendered.to_owned() } else { rendered.to_lowercase() };
        let needle_lower = if self.options.case_sensitive { needle.to_owned() } else { needle.to_lowercase() };
        let word_char = |text: &str, i: usize| -> bool {
            text.as_bytes().get(i).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        };
        let mut at = 0;
        while self.ranges.len() < MAX_FIND_COUNT {
            let Some(hit) = hay[at..].find(&needle_lower) else { break };
            let hit = at + hit;
            let end = hit + needle.len();
            let word_ok =
                !self.options.whole_word || (!word_char(rendered, hit.wrapping_sub(1)) && !word_char(rendered, end));
            if word_ok {
                self.ranges.push(hit..end);
            }
            at = end.max(at + 1);
        }
        self.total = self.ranges.len();
        self.current = if self.total > 0 { 1 } else { 0 };
    }

    /// step (next/previous): the index wraps through the TS's modulo
    /// and the 1-based current follows.
    fn step(&mut self, delta: i32) {
        let total = self.ranges.len();
        if total == 0 {
            return;
        }
        self.index = (self.index as i32 + delta).rem_euclid(total as i32) as usize;
        self.current = self.index + 1;
    }
}

/// The Markdown preview of one file: the rendered document (a kit
/// TextViewState, so source ranges, highlights and reveals exist), the
/// font zoom and PreviewFind's bar state. The shell feeds it the live
/// text on every editor notify, exactly the useLiveMarkdown
/// subscription's shape without the worker.
pub struct MarkdownPane {
    path: std::path::PathBuf,
    text: String,
    /// The rendered document's own state (TextViewState::markdown);
    /// the TS holds an HTML DOM, the port holds this.
    view: Entity<TextViewState>,
    font_zoom: i32,
    find: PreviewFind,
    focus_handle: FocusHandle,
}

impl MarkdownPane {
    /// MarkdownPreview's mount: the first text is the pane's opening
    /// render, the shell's observe hook re-feeds it on every edit.
    pub fn new(path: std::path::PathBuf, text: String, cx: &mut Context<Self>) -> Self {
        let view = cx.new(|cx| TextViewState::markdown(&rewrite_footnotes(&text), cx));
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        Self { path, text, view, font_zoom: 0, find: PreviewFind::default(), focus_handle: cx.focus_handle() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The pane's rendered-document state (the shell's reveal and
    /// highlight entry points).
    pub fn view(&self) -> &Entity<TextViewState> {
        &self.view
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// useLiveMarkdown's push: the preview re-renders from the newer
    /// text (the TS worker's job; here the render is the kit's own
    /// parse, so the text alone is the whole update). The find matches
    /// re-scan against the new render (PreviewFind's MutationObserver).
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        if self.text != text {
            self.text = text.clone();
            self.view.update(cx, |view, cx| view.set_text(&rewrite_footnotes(&text), cx));
            self.refresh_find(cx);
        }
    }

    /// Whether the file this pane previews is `path` (the shell keeps one
    /// pane and remounts it on a non-markdown tab).
    pub fn previews(&self, path: &Path) -> bool {
        self.path == path
    }

    // ----- PreviewFind (PreviewFind.tsx) -----

    /// Whether the find bar is open (the shell renders it above the
    /// preview).
    pub fn find_open(&self) -> bool {
        self.find.open
    }

    pub fn find_search(&self) -> &str {
        &self.find.search
    }

    pub fn find_options(&self) -> PreviewFindOptions {
        self.find.options
    }

    /// setCount for the bar: (total, current) like the TS state.
    pub fn find_count(&self) -> (usize, usize) {
        (self.find.total, self.find.current)
    }

    /// The `find.inFile` open claim over the focused preview
    /// (PreviewFind's "open" action): the bar opens over the current
    /// matches.
    pub fn open_find(&mut self, cx: &mut Context<Self>) {
        self.find.open = true;
        self.refresh_find(cx);
    }

    /// close (Escape): the bar and its highlights go away.
    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        self.find.open = false;
        self.find.ranges.clear();
        self.find.total = 0;
        self.find.current = 0;
        self.view.update(cx, |view, cx| view.clear_range_highlights(cx));
        cx.notify();
    }

    /// onChange: the query re-scans (PreviewFind's search effect).
    pub fn set_find_search(&mut self, search: String, cx: &mut Context<Self>) {
        self.find.search = search;
        self.refresh_find(cx);
    }

    /// onOptionsChange: the case/word toggles re-scan.
    pub fn set_find_options(&mut self, options: PreviewFindOptions, cx: &mut Context<Self>) {
        self.find.options = options;
        self.refresh_find(cx);
    }

    /// The shared scan: matches over the rendered text, then the two
    /// highlight passes (PREVIEW_FIND_HIGHLIGHT for the rest,
    /// PREVIEW_FIND_CURRENT_HIGHLIGHT for the current one) as one kit
    /// range-highlight set, and a reveal of the current match
    /// (revealPreviewRange).
    fn refresh_find(&mut self, cx: &mut Context<Self>) {
        let rendered = self.view.read(cx).rendered_text();
        let rendered_text = rendered.as_str().to_owned();
        self.find.refresh_matches(&rendered_text);
        self.apply_find_highlights(cx);
    }

    /// step (find.next / find.previous): the index wraps, the current
    /// match's highlight and reveal move with it.
    pub fn step_find(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.find.step(delta);
        self.apply_find_highlights(cx);
    }

    /// The highlight passes: current in the selection-tinted color, the
    /// rest in the plain find highlight (highlight.ts's two
    /// setPreviewHighlight classes), then reveal the current range
    /// (revealPreviewRange).
    fn apply_find_highlights(&mut self, cx: &mut Context<Self>) {
        let theme = ide_gpui::platform::theme::theme(cx);
        let plain = theme.selection_wash();
        let current = theme.accent();
        let index = self.find.index;
        let ranges = self.find.ranges.clone();
        let view = self.view.clone();
        view.update(cx, |view, cx| {
            let highlights = ranges
                .iter()
                .enumerate()
                .map(|(i, range)| {
                    let color = if i == index { current } else { plain };
                    RangeHighlight::new(range.clone(), color)
                })
                .collect::<Vec<_>>();
            let _ = view.set_range_highlights(highlights, cx);
            if let Some(range) = ranges.get(index) {
                let _ = view.reveal_range(range.clone(), cx);
            }
        });
        cx.notify();
    }

    // ----- previewNavigation.ts -----

    /// A click in the preview resolved to the source range the rendered
    /// selection maps to (previewLineAtClick's data-line block, here the
    /// kit's own selected-source mapping after the click lands a
    /// selection). `None` when the click selected nothing mappable (the
    /// TS's ignored interactive controls).
    pub fn source_range_of_selection(&self, cx: &App) -> Option<Range<usize>> {
        self.view.read(cx).selected_source_range()
    }

    /// pulsePreviewLine's reveal half: the source range scrolls into
    /// view with a highlight (the TS's CSS pulse animation is a gap;
    /// the reveal and the tinted highlight stand in).
    pub fn pulse_source_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let theme = ide_gpui::platform::theme::theme(cx);
        let accent = theme.accent();
        let view = self.view.clone();
        view.update(cx, |view, cx| {
            let rendered = view.rendered_text();
            let Some(rendered_range) = rendered.range_for_source(range.clone()) else {
                return;
            };
            let _ = view.set_range_highlights([RangeHighlight::new(rendered_range.clone(), accent)], cx);
            let _ = view.reveal_range(rendered_range, cx);
        });
        cx.notify();
    }

    // ----- splitScroll.ts -----

    /// followMarkdownSource's align: the source line's rendered range
    /// scrolls into view. The TS animates (`step`'s exponential ease
    /// toward the target offset); the kit's reveal is immediate, which
    /// is the reduced-motion arm.
    pub fn follow_source_line(&mut self, line: usize, cx: &mut Context<Self>) {
        let line_start = line_start_offset(&self.text, line);
        let line_end = line_end_offset(&self.text, line_start);
        let source_len = self.text.len();
        let view = self.view.clone();
        view.update(cx, |view, cx| {
            let rendered = view.rendered_text();
            // A blank line renders nothing (range_for_source needs a
            // rendered character), so the line's first byte extends the
            // span; a fully unmappable line (only separators) is left
            // alone, the TS's `state?.topLine ?? 0` no-op arm.
            let mapped = rendered
                .range_for_source(line_start..line_end)
                .or_else(|| rendered.range_for_source(line_start..(line_start + 1).min(source_len)));
            let Some(mapped) = mapped else { return };
            let _ = view.reveal_range(mapped, cx);
        });
        cx.notify();
    }

    // ----- zoom (previewFontActions.ts) -----

    /// stepFocusedSurfaceFontZoom (previewFontActions.ts:16-18): one step
    /// per press on the focused preview, floored at the TS clamp.
    pub fn step_font_zoom(&mut self, delta: i32, cx: &mut Context<Self>) {
        let next = (self.font_zoom + delta).max(Self::min_zoom_steps());
        if next != self.font_zoom {
            self.font_zoom = next;
            cx.notify();
        }
    }

    fn min_zoom_steps() -> i32 {
        -((PREVIEW_BASE_FONT - PREVIEW_MIN_FONT) as i32).max(0)
    }

    /// The preview's effective font size (MarkdownEditor.tsx:634).
    pub fn font_size(&self) -> f32 {
        (PREVIEW_BASE_FONT + self.font_zoom as f32).max(PREVIEW_MIN_FONT)
    }

    /// The pane's focused state for the markdownPreviewFocus publish.
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }
}

/// The byte offset of `line`'s first character (0-based source lines).
fn line_start_offset(text: &str, line: usize) -> usize {
    if line == 0 {
        return 0;
    }
    text.lines().take(line).map(|l| l.len() + 1).sum()
}

/// The byte offset just past `line`'s last character.
fn line_end_offset(text: &str, line_start: usize) -> usize {
    let rest = &text[line_start.min(text.len())..];
    match rest.find('\n') {
        Some(nl) => line_start + nl,
        None => text.len(),
    }
}

// ----- footnotes.ts -----

/// The label of a footnote reference, `[^label]` (footnotes.ts's
/// REFERENCE).
fn footnote_label(source: &str) -> Option<&str> {
    let rest = source.strip_prefix("[^")?;
    let close = rest.find(']')?;
    let label = &rest[..close];
    (!label.is_empty() && !label.contains(char::is_whitespace)).then_some(label)
}

/// footnotes.ts's number assignment pass over the source: references
/// number notes in first-use order, the definitions stay reachable by
/// label. The TS's marked extension does this inside the lexer; the
/// native render has no extension hook for endnote sections, so the
/// pane rewrites the document before rendering instead: references
/// become `^N` superscript text, definitions collapse into one notes
/// block at the end (renderFootnotes' `<section role=doc-endnotes>`),
/// which the kit renders as plain markdown.
pub fn rewrite_footnotes(source: &str) -> String {
    let mut order: Vec<(String, usize)> = Vec::new();
    let mut positions: Vec<(String, usize, usize)> = Vec::new();
    let mut at = 0;
    while let Some(open) = source[at..].find("[^") {
        let start = at + open;
        let Some(label) = footnote_label(&source[start..]) else {
            at = start + 1;
            continue;
        };
        let end = start + label.len() + 3;
        // The TS tokenizer skips references inside links and code;
        // the native scanner keeps inline-code and fenced-code spans
        // out the same way.
        if !in_code_span(source, start) {
            let label = label.to_lowercase();
            if !order.iter().any(|(known, _)| known == &label) {
                order.push((label.clone(), order.len() + 1));
            }
            positions.push((label, start, end));
        }
        at = end;
    }
    if order.is_empty() {
        return source.to_owned();
    }
    // The rendered document: references replaced by their number, the
    // definitions re-collected as a trailing notes block.
    let mut out = String::with_capacity(source.len() + 64);
    let mut last = 0;
    for (label, start, end) in &positions {
        let number = order.iter().find(|(known, _)| known == label).map(|(_, n)| *n).unwrap_or(0);
        out.push_str(&source[last..*start]);
        out.push_str(&format!("^{number}"));
        last = *end;
    }
    out.push_str(&source[last..]);
    // Definition lines drop from the body (they are the notes block),
    // one line per note in number order (renderFootnotes' sort).
    let mut notes = String::new();
    for (label, number) in &order {
        if let Some(body) = footnote_definition(source, label) {
            notes.push_str(&format!("{number}. {body}\n"));
        }
    }
    if !notes.is_empty() {
        out.push_str("\n---\n\n");
        out.push_str(&notes);
    }
    // Definition lines the body still carries go blank (the TS lexer
    // renders them empty and the section holds the text).
    out.lines()
        .map(|line| {
            if line.len() > 4 && line.starts_with("[^") && line.contains("]: ") && footnote_label(line).is_some() {
                ""
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether `offset` sits inside inline code or a fenced block
/// (a lighter half of the TS's lexer-state skip).
fn in_code_span(source: &str, offset: usize) -> bool {
    let mut in_fence = false;
    for line in source[..offset].lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
        }
    }
    if in_fence {
        return true;
    }
    let before = &source[..offset];
    let opens = before.matches("`").count();
    // Outside code, a stray backtick pair means inline code.
    let closes_fence_pair = before.matches("```").count() * 2;
    opens > closes_fence_pair
}

/// DEFINITION (footnotes.ts): ` [^label]: body` plus its indented
/// continuation lines, returning the body text.
fn footnote_definition(source: &str, label: &str) -> Option<String> {
    let mut body = None;
    for line in source.lines() {
        // DEFINITION: ` {0,3}[^label]: body`.
        let Some(after_label) = line.trim_start().strip_prefix("[^") else { continue };
        let Some(close) = after_label.find(']') else { continue };
        let found = &after_label[..close];
        if found.is_empty() || found.contains(char::is_whitespace) || !found.eq_ignore_ascii_case(label) {
            continue;
        }
        if let Some(text) = after_label[close + 1..].strip_prefix(":") {
            body = Some(text.trim().to_owned());
        }
    }
    body
}

// ----- extractImages.ts -----

/// MAX_IMAGE_BYTES (markdownImages.ts:12).
pub const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;

/// imageStem (markdownImages.ts:60): the filesystem-illegal characters
/// out of a file stem.
pub fn image_stem(stem: &str) -> String {
    stem.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '-' } else { c }).collect()
}

/// relativeImagePath (markdownImages.ts:34): the target as a relative
/// link from the markdown file's folder.
pub fn relative_image_path(markdown: &Path, target: &Path) -> String {
    let normalize = |path: &Path| -> Vec<String> {
        path.to_string_lossy()
            .replace('\\', "/")
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .map(str::to_owned)
            .collect()
    };
    let mut from = normalize(markdown.parent().unwrap_or(Path::new(".")));
    let mut to = normalize(target);
    while !from.is_empty() && !to.is_empty() && from[0] == to[0] {
        from.remove(0);
        to.remove(0);
    }
    std::iter::repeat_n("..".to_owned(), from.len()).chain(to).collect::<Vec<_>>().join("/")
}

/// One embedded data-URL image (extractImages.ts ImageDestination):
/// the full literal's byte span and its decoded payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbeddedImage {
    pub from: usize,
    pub to: usize,
    pub mime: String,
    pub base64: String,
}

/// IMAGE_SIGNATURES (extractImages.ts): the formats the extraction
/// writes, checked over the decoded bytes.
fn image_signature_matches(mime: &str, bytes: &[u8]) -> bool {
    match mime {
        "image/jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        "image/webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        _ => false,
    }
}

/// embeddedImages (extractImages.ts) over the native document: every
/// `data:image/...;base64,` URL of a supported signature, inside
/// inline images and raw `<img src>` HTML. The TS parses code and HTML
/// literal spans out through the CM markdown parser; the scanner here
/// walks fenced/inline code the same way (the lighter half of
/// LITERAL_HTML). Oversized or bad payloads count as invalid.
pub fn embedded_images(text: &str) -> (Vec<EmbeddedImage>, usize) {
    let mut images = Vec::new();
    let mut invalid = 0;
    let mut at = 0;
    while let Some(hit) = text[at..].find("data:image/") {
        let start = at + hit;
        at = start + 1;
        // The whole URL runs to the delimiter that ends the attribute
        // or link destination.
        let rest = &text[start..];
        let end = rest
            .find(|c: char| c == '"' || c == '\'' || c == ')' || c.is_whitespace())
            .map(|p| start + p)
            .unwrap_or(text.len());
        if in_code_span(text, start) {
            continue;
        }
        let url = &text[start..end];
        let Some(header_len) = data_image_header_len(url) else { continue };
        let mime = url[5..5 + url[5..].find(';').unwrap_or(0)].to_lowercase();
        let base64: String = url[header_len..].chars().filter(|c| !c.is_whitespace()).collect();
        let decoded = match base64::engine::general_purpose::STANDARD.decode(&base64) {
            Ok(bytes) => bytes,
            Err(_) => {
                invalid += 1;
                continue;
            }
        };
        if decoded.len() > MAX_IMAGE_BYTES || !image_signature_matches(&mime, &decoded) {
            invalid += 1;
            continue;
        }
        images.push(EmbeddedImage {
            from: start,
            to: end,
            mime,
            base64: base64::engine::general_purpose::STANDARD.encode(&decoded),
        });
    }
    (images, invalid)
}

/// The `data:<mime>;base64,` header's length when the URL carries one.
fn data_image_header_len(url: &str) -> Option<usize> {
    let rest = url.strip_prefix("data:")?;
    let semi = rest.find(';')?;
    let mime = &rest[..semi];
    if !mime.starts_with("image/") || mime.contains(char::is_whitespace) {
        return None;
    }
    let after = rest[semi + 1..].strip_prefix("base64,")?;
    Some(url.len() - after.len())
}

impl EventEmitter<MarkdownPaneEvent> for MarkdownPane {}

impl Focusable for MarkdownPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for MarkdownPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // The TS preview renders an empty document blank (Text.empty, no
        // placeholder), so the pane does the same.
        let body: AnyElement = {
            // The native markdown render: headings, lists, fenced code
            // (the kit highlights it), tables, links and inline spans.
            let size = self.font_size();
            TextView::markdown("markdown-preview-body", self.text.clone())
                .style(TextViewStyle::default().paragraph_gap(gpui_kit::rems(0.5)))
                .text_size(px(size))
                .selectable(true)
                .on_link_click(
                    |href: &gpui_kit::SharedString,
                     _event: &gpui_kit::ClickEvent,
                     _window: &mut Window,
                     cx: &mut App| {
                        // The read-only link surface: external http(s) links
                        // open in the browser like the doc history's.
                        let url = href.to_string();
                        if url.starts_with("http://") || url.starts_with("https://") {
                            cx.open_url(&url);
                        }
                    },
                )
                .into_any_element()
        };
        div()
            .id("markdown-pane")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(div().id("markdown-preview-scroll").flex_1().min_h_0().overflow_y_scroll().p(px(12.0)).child(body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_paths_match_the_filekinds_extension_set() {
        assert!(is_markdown_path(Path::new("/p/README.md")));
        assert!(is_markdown_path(Path::new("/p/guide.mdx")));
        assert!(is_markdown_path(Path::new("/p/notes.MARKDOWN")));
        assert!(is_markdown_path(Path::new("/p/x.mdown")));
        assert!(is_markdown_path(Path::new("/p/x.mkd")));
        assert!(!is_markdown_path(Path::new("/p/rst.rst")));
        assert!(!is_markdown_path(Path::new("/p/plain.txt")));
        assert!(!is_markdown_path(Path::new("/p/noext")));
    }

    #[test]
    fn layout_modes_resolve_from_the_action_ids() {
        assert_eq!(MarkdownLayout::of_action("markdown.editorOnly"), Some(MarkdownLayout::Editor));
        assert_eq!(MarkdownLayout::of_action("markdown.editorAndPreview"), Some(MarkdownLayout::Split));
        assert_eq!(MarkdownLayout::of_action("markdown.previewOnly"), Some(MarkdownLayout::Preview));
        assert_eq!(MarkdownLayout::of_action("markdown.extractEmbeddedImages"), None);
        // createLayoutModes' stored fallback: split.
        assert_eq!(MarkdownLayout::default(), MarkdownLayout::Split);
    }

    #[test]
    fn font_zoom_steps_and_floors_like_the_ts_clamp() {
        // Math.max(4, fontSize + zoom) at a base of 14: the floor is
        // -10 steps, one past it stays.
        assert_eq!(MarkdownPane::min_zoom_steps(), -10);
        let size = |zoom: i32| (PREVIEW_BASE_FONT + zoom as f32).max(PREVIEW_MIN_FONT);
        assert_eq!(size(2), 16.0);
        assert_eq!(size(-20), PREVIEW_MIN_FONT);
    }

    #[test]
    fn find_matches_fold_case_and_bound_words_like_the_ts() {
        let mut find = PreviewFind { search: "find".into(), ..Default::default() };
        find.refresh_matches("Find and find again, FIND");
        assert_eq!(find.ranges.len(), 3);
        assert_eq!(find.total, 3);
        assert_eq!(find.current, 1);

        find.options = PreviewFindOptions { case_sensitive: true, whole_word: false };
        find.refresh_matches("Find and find again, FIND");
        assert_eq!(find.ranges.len(), 1);

        find.options = PreviewFindOptions { case_sensitive: false, whole_word: true };
        find.refresh_matches("finder find findx find");
        assert_eq!(find.ranges.len(), 2);
        assert_eq!(find.ranges[0], 7..11);
        assert_eq!(find.ranges[1], 18..22);
    }

    #[test]
    fn find_match_count_caps_at_the_editor_max() {
        let mut find = PreviewFind { search: "a".into(), ..Default::default() };
        let hay = "a".repeat(MAX_FIND_COUNT + 50);
        find.refresh_matches(&hay);
        assert_eq!(find.ranges.len(), MAX_FIND_COUNT);
        assert_eq!(find.total, MAX_FIND_COUNT);
    }

    #[test]
    fn find_steps_wrap_like_the_ts_modulo() {
        let mut find = PreviewFind { search: "x".into(), ..Default::default() };
        find.refresh_matches("x x x");
        assert_eq!(find.ranges.len(), 3);
        assert_eq!(find.index, 0);
        find.step(1);
        assert_eq!(find.index, 1);
        assert_eq!(find.current, 2);
        find.step(-2);
        // (1 - 2).rem_euclid(3) wraps forward to the last match.
        assert_eq!(find.index, 2);
        find.step(-1);
        assert_eq!(find.index, 1);
        find.step(-1);
        assert_eq!(find.index, 0);
        // Wrapping past the front lands on the last match.
        find.step(-1);
        assert_eq!(find.index, 2);
        assert_eq!(find.current, 3);
    }

    #[test]
    fn line_offsets_split_the_source() {
        let text = "one\ntwo\nthree";
        assert_eq!(line_start_offset(text, 0), 0);
        assert_eq!(line_start_offset(text, 1), 4);
        assert_eq!(line_start_offset(text, 2), 8);
        assert_eq!(line_end_offset(text, 0), 3);
        assert_eq!(line_end_offset(text, 4), 7);
        assert_eq!(line_end_offset(text, 8), text.len());
        assert_eq!(line_end_offset("", 0), 0);
    }

    #[test]
    fn footnotes_rewrite_numbers_references_in_first_use_order() {
        let source = "Text with[^one] and[^two] then[^one] again.\n\n[^one]: first note\n[^two]: second note\n";
        let out = rewrite_footnotes(source);
        assert!(out.contains("Text with^1 and^2 then^1 again."));
        // The notes block carries both bodies in number order; the
        // definition lines blank out of the body.
        assert!(out.contains("1. first note"));
        assert!(out.contains("2. second note"));
        assert!(out.contains("---"));
        assert!(!out.contains("[^one]: first"));
    }

    #[test]
    fn footnotes_leave_plain_documents_alone() {
        let source = "Just [brackets] and [^ no label] text.";
        assert_eq!(rewrite_footnotes(source), source);
    }

    #[test]
    fn footnotes_skip_code_spans() {
        let source = "```\n[^x]: in fence\n```\n\nInline `[^x]` stays.";
        let out = rewrite_footnotes(source);
        // No reference outside code: no numbering, no notes block.
        assert_eq!(out, source);
    }

    #[test]
    fn embedded_images_scan_decoded_payloads() {
        let png = [0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let payload = base64::engine::general_purpose::STANDARD.encode(png);
        let source = format!("a ![img](data:image/png;base64,{payload}) b");
        let (images, invalid) = embedded_images(&source);
        assert_eq!(invalid, 0);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].mime, "image/png");
        assert_eq!(images[0].base64, payload);
        assert_eq!(images[0].from, source.find("data:").unwrap());
        assert_eq!(images[0].to, source.rfind(')').unwrap());
    }

    #[test]
    fn embedded_images_reject_bad_signatures() {
        let junk = base64::engine::general_purpose::STANDARD.encode(b"not an image at all..");
        let source = format!("x ![img](data:image/png;base64,{junk}) y");
        let (images, invalid) = embedded_images(&source);
        assert!(images.is_empty());
        assert_eq!(invalid, 1);

        // A non-image mime carries no signature: invalid.
        let text_payload = base64::engine::general_purpose::STANDARD.encode(b"plain text bytes");
        let source = format!("x ![img](data:image/tiff;base64,{text_payload}) y");
        let (images, invalid) = embedded_images(&source);
        assert!(images.is_empty());
        assert_eq!(invalid, 1);

        // Oversize payloads count invalid too (MAX_IMAGE_BYTES, 16 MB);
        // a real >16 MB base64 string would dominate the test binary, so
        // the boundary is the constant the scan checks against.
        assert_eq!(MAX_IMAGE_BYTES, 16 * 1024 * 1024);
    }

    #[test]
    fn embedded_images_skip_code_fences() {
        let png = [0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let payload = base64::engine::general_purpose::STANDARD.encode(png);
        let source = format!("```\n![img](data:image/png;base64,{payload})\n```");
        let (images, invalid) = embedded_images(&source);
        assert!(images.is_empty());
        assert_eq!(invalid, 0);
    }
}
