//! Document banner (Banner.tsx documentBanner): the notice strip above the
//! editor for too-large and code-insight-disabled documents. Same stack
//! position as the TS pane (EditorArea.tsx:594 renders EditorBreadcrumbs
//! above PaneBreadcrumbs above the code; the port's banner sits above the
//! breadcrumb strip), Islands tokens for `--bg-editor-banner` and the
//! message colour, text through the catalog.

use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{div, px};
use ide_gpui::platform::theme::Theme;

/// What the strip shows for one document, `bannerFor`'s output
/// (document.ts:155-162). `None` renders nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentBanner {
    TooLarge,
    CodeInsightDisabled,
}

/// bannerFor's large-file slice: tooLarge wins, then large alone.
pub fn banner_for(editable: bool, keeps_code_insight: bool) -> Option<DocumentBanner> {
    if !editable {
        Some(DocumentBanner::TooLarge)
    } else if !keeps_code_insight {
        Some(DocumentBanner::CodeInsightDisabled)
    } else {
        None
    }
}

/// The banner's text key, the exact catalog strings Banner.tsx carries.
pub fn text_key(banner: DocumentBanner) -> &'static str {
    match banner {
        DocumentBanner::TooLarge => "This file is too large: editing and code insight are disabled.",
        DocumentBanner::CodeInsightDisabled => "Code insight is disabled for this file because of its size.",
    }
}

/// Renders the strip (Banner.tsx's div.banner: message row on
/// `--bg-editor-banner`, the accent-tinted info wash, `--fs-ui` text).
pub fn render_strip(text: &str, theme: &Theme) -> gpui_kit::gpui::AnyElement {
    let typography = Theme::TYPOGRAPHY;
    let spacing = Theme::SPACING;
    div()
        .id("document-banner")
        .flex_none()
        .flex()
        .items_center()
        .gap(px(spacing.two))
        .px(px(spacing.three))
        .py(px(spacing.two + spacing.half))
        .bg(theme.palette.bg_editor_banner)
        .border_b_1()
        .border_color(theme.palette.border)
        .child(Label::new(text).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(theme.ink()))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_document_has_no_banner() {
        assert_eq!(banner_for(true, true), None);
    }

    #[test]
    fn large_document_shows_code_insight_banner() {
        assert_eq!(banner_for(true, false), Some(DocumentBanner::CodeInsightDisabled));
    }

    #[test]
    fn too_large_document_shows_the_too_large_banner() {
        assert_eq!(banner_for(false, true), Some(DocumentBanner::TooLarge));
        assert_eq!(banner_for(false, false), Some(DocumentBanner::TooLarge));
    }
}
