//! The Markdown preview, the port of `src/features/viewers/markdown`
//! (MarkdownEditor.tsx): the live text beside the editor in the three
//! IntelliJ layouts (Editor Only / Editor and Preview / Preview Only,
//! modes.ts via layoutModes.ts). Honest scope, stated like rst.rs: the
//! TS pipeline ends in HTML through a preview worker; GPUI has no HTML
//! renderer, so the pane renders the document natively through the kit's
//! markdown TextView (headings, lists, fenced code with the port's
//! syntax highlighting, tables, links, inline spans). MDX components,
//! Mermaid, math SVG and the guest iframe stay out (the static
//! CommonMark-ish subset only).

use gpui_kit::component::label::Label;
use gpui_kit::component::text::{TextView, TextViewStyle};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, ParentElement, Render, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkdownPaneEvent {
    Closed,
}

/// The Markdown preview of one file: the pane itself is pure state (the
/// text, the font zoom), the shell feeds it the live document on every
/// editor notify, exactly the useLiveMarkdown subscription's shape
/// without the worker.
pub struct MarkdownPane {
    path: std::path::PathBuf,
    text: String,
    font_zoom: i32,
    focus_handle: FocusHandle,
}

impl MarkdownPane {
    /// MarkdownPreview's mount: the first text is the pane's opening
    /// render, the shell's observe hook re-feeds it on every edit.
    pub fn new(path: std::path::PathBuf, text: String, cx: &mut Context<Self>) -> Self {
        Self { path, text, font_zoom: 0, focus_handle: cx.focus_handle() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// useLiveMarkdown's push: the preview re-renders from the newer
    /// text (the TS worker's job; here the render is the kit's own
    /// parse, so the text alone is the whole update).
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        if self.text != text {
            self.text = text;
            cx.notify();
        }
    }

    /// Whether the file this pane previews is `path` (the shell keeps one
    /// pane and remounts it on a non-markdown tab).
    pub fn previews(&self, path: &Path) -> bool {
        self.path == path
    }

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

impl EventEmitter<MarkdownPaneEvent> for MarkdownPane {}

impl Focusable for MarkdownPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for MarkdownPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let tx = i18n::text_catalogs(cx);
        let body: AnyElement = if self.text.trim().is_empty() {
            // The empty document's honest placeholder.
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .child(Label::new(tx.tx("Nothing to preview", &[])).text_color(theme.ink_muted()))
                .into_any_element()
        } else {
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
        assert_eq!((PREVIEW_BASE_FONT + MarkdownPane::min_zoom_steps() as f32).max(PREVIEW_MIN_FONT), PREVIEW_MIN_FONT);
        let size = |zoom: i32| (PREVIEW_BASE_FONT + zoom as f32).max(PREVIEW_MIN_FONT);
        assert_eq!(size(2), 16.0);
        assert_eq!(size(-20), PREVIEW_MIN_FONT);
    }
}
