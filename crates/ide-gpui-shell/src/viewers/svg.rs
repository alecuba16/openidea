//! The SVG editor surface, the port of `src/features/viewers/svg`
//! (SvgEditor.tsx): the source beside the image it draws, in the three
//! IntelliJ layouts (Editor Only / Editor and Preview / Preview Only,
//! layoutModes.ts). Honest scope, stated like rst.rs: the TS preview is
//! ImageViewer.tsx fed by a live `data:` URL the browser re-rasterizes as
//! the text is typed (svg/live.ts's useLiveSvg, viewers/index.ts:249
//! registerSvgLiveSource); the shell decodes SVG through the `image`
//! crate, which has no SVG decoder feature (no `resvg` anywhere in the
//! workspace and `fs_read_image` returns the raw SVG bytes, bytes.rs:193),
//! so the preview pane honestly reports the missing renderer instead of
//! painting anything. The source editor, the per-tab layout modes and the
//! live-text feed (the exact live.ts registration shape) are real: the
//! text a set_text carries is the same live source the TS preview
//! consumes. The split drag (SPLIT_STORAGE_KEY openidea.svg.split,
//! SvgEditor.tsx:15) has no port drag handle yet and stays a gap.

use super::layout::LayoutModes;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, ParentElement, Render, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use std::path::{Path, PathBuf};

/// The SVG modes store (SvgEditor.tsx:20
/// createLayoutModes("openidea.svg.defaultMode")).
pub fn svg_modes(stored: Option<&str>) -> LayoutModes {
    LayoutModes::new("openidea.svg.defaultMode", stored)
}

/// What the pane tells the shell about (surface parity with RstPane).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SvgPaneEvent {
    Closed,
}

/// The SVG preview of one file: the live source (useLiveSvg's per-file
/// text) held for the renderer the shell does not have yet.
pub struct SvgPane {
    path: PathBuf,
    text: String,
    focus_handle: FocusHandle,
}

impl SvgPane {
    /// SvgPreview's mount: the pane opens on the live text the wrapper
    /// already holds (useLiveSvg(path)).
    pub fn new(path: PathBuf, text: String, cx: &mut Context<Self>) -> Self {
        Self { path, text, focus_handle: cx.focus_handle() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The live source, for the honest-gap notice's reasoning (svg/live.ts
    /// useLiveSvg: the latest text of `path` as typed).
    pub fn text(&self) -> &str {
        &self.text
    }

    /// useLiveSvg's push: the text as typed is the whole update (the TS
    /// re-rasterizes from it; the port holds it for the renderer).
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        if self.text != text {
            self.text = text;
            cx.notify();
        }
    }

    /// Whether the file this pane previews is `path` (the shell keeps one
    /// pane and remounts it on a non-svg tab).
    pub fn previews(&self, path: &Path) -> bool {
        self.path == path
    }
}

impl EventEmitter<SvgPaneEvent> for SvgPane {}

impl Focusable for SvgPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SvgPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let tx = i18n::text_catalogs(cx);
        // The honest gap notice: no SVG decoder in the pixel path, so
        // nothing paints until one lands.
        let body: AnyElement = div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(12.0))
            .child(
                Label::new(tx.tx("SVG preview rendering is not available in this port", &[]))
                    .text_color(theme.ink_muted()),
            )
            .into_any_element();
        div().id("svg-pane").track_focus(&self.focus_handle).flex().flex_col().flex_1().min_h_0().child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewers::kinds::is_svg_path;

    #[test]
    fn svg_paths_match_the_filekinds_extension() {
        assert!(is_svg_path(Path::new("/a/b/diagram.svg")));
        assert!(is_svg_path(Path::new("/a/b/icon.SVG")));
        assert!(!is_svg_path(Path::new("/a/b/readme.md")));
        assert!(!is_svg_path(Path::new("/a/b/noext")));
    }

    #[test]
    fn svg_modes_take_the_stored_fallback() {
        // SvgEditor.tsx:20: createLayoutModes("openidea.svg.defaultMode").
        let modes = svg_modes(Some("editor"));
        assert_eq!(modes.storage_key, "openidea.svg.defaultMode");
        assert_eq!(modes.mode_of("t1"), super::super::layout::LayoutMode::Editor);
        let fresh = svg_modes(None);
        assert_eq!(fresh.mode_of("t1"), super::super::layout::LayoutMode::Split);
    }
}
