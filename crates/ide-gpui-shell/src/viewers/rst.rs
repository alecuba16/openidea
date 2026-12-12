//! The reStructuredText preview, the port of `src/features/viewers/rst`
//! (RstEditor.tsx): docutils, in the project's Python interpreter, turns
//! the edited text into HTML (`rst_preview`, cancellable per render).
//! Scope gap, stated honestly: GPUI has no HTML renderer, so the pane
//! shows the rendered HTML as text plus the renderer's error surface;
//! a rich preview surface is a later slice. The layout modes (Editor /
//! Editor and Preview / Preview Only, RstLayoutActions.tsx's
//! createLayoutModes("openidea.rst.defaultMode")) ride the EXISTING
//! markdown.editorOnly / editorAndPreview / previewOnly action ids
//! (LayoutActions.tsx:14-33 dispatches them; no rst.* action ids exist
//! in the TS), routed by the active tab's file kind in the shell. The
//! split drag (SPLIT_STORAGE_KEY openidea.rst.split, RstEditor.tsx:19)
//! has no port drag handle yet and stays a gap.

use super::kinds::is_rst_path;
use super::layout::LayoutModes;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, ParentElement, Render, Styled, Window, div, px,
};
use ide_core::RequestId;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::rst::rst_preview;
use std::path::{Path, PathBuf};

/// The RST modes store (RstLayoutActions.tsx:7
/// createLayoutModes("openidea.rst.defaultMode")).
pub fn rst_modes(stored: Option<&str>) -> LayoutModes {
    LayoutModes::new("openidea.rst.defaultMode", stored)
}

/// fileKinds.ts isRstPath, for the shell's wrapper decision
/// (registerTextEditorWrapper viewers.rst, index.ts:250-255).
pub fn wrapper_matches(path: &Path) -> bool {
    is_rst_path(path)
}

/// What the pane tells the shell about (surface parity; no events yet).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RstPaneEvent {
    Closed,
}

/// The current state of one preview render.
enum Rendered {
    Pending,
    Html(String),
    Error(String),
}

/// The RST preview of one file: `rst_preview` renders the live text; a
/// newer text cancels the in-flight interpreter run.
pub struct RstPane {
    path: PathBuf,
    rendered: Rendered,
    request: Option<RequestId>,
    focus_handle: FocusHandle,
    scroll_handle: gpui_kit::gpui::ScrollHandle,
    load: Option<gpui_kit::gpui::Task<()>>,
}

impl RstPane {
    pub fn new(path: PathBuf, text: String, cx: &mut Context<Self>) -> Self {
        let mut pane = Self {
            path,
            rendered: Rendered::Pending,
            request: None,
            focus_handle: cx.focus_handle(),
            scroll_handle: gpui_kit::gpui::ScrollHandle::new(),
            load: None,
        };
        pane.render_preview(text, cx);
        pane
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the file this pane previews is `path` (the shell keeps one
    /// pane and remounts it on a non-rst tab, the markdown pane's shape).
    pub fn previews(&self, path: &Path) -> bool {
        self.path == path
    }

    /// RstPreview's effect: one cancellable render per text change.
    pub fn render_preview(&mut self, text: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        if let Some(prev) = self.request.take() {
            // Newer text replaces this render: stop the old interpreter
            // rather than let it finish (RstPreview's cleanup).
            host.cancel_request(prev);
        }
        let runtime = host.runtime.clone();
        let path = self.path.clone();
        let request = ipc::next_request_id();
        self.request = Some(request);
        self.rendered = Rendered::Pending;
        self.load = Some(cx.spawn(async move |this, cx| {
            let result =
                runtime.spawn(async move { rst_preview(&host, WindowRegistry::MAIN, request, path, text).await }).await;
            let _ = this.update(cx, |pane, cx| {
                pane.load = None;
                pane.request = None;
                match result {
                    Ok(Ok(html)) => pane.rendered = Rendered::Html(html),
                    Ok(Err(e)) => pane.rendered = Rendered::Error(e.to_string()),
                    Err(_) => pane.rendered = Rendered::Error("preview cancelled".into()),
                }
                cx.notify();
            });
        }));
    }
}

impl EventEmitter<RstPaneEvent> for RstPane {}

impl Focusable for RstPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for RstPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let tx = i18n::text_catalogs(cx);
        // The honest gap notice: the HTML the backend renders shows as
        // text until GPUI grows a rich preview surface.
        let body: AnyElement = match &self.rendered {
            Rendered::Pending => div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .child(Label::new(tx.tx("Loading…", &[])).text_color(theme.ink_muted()))
                .into_any_element(),
            Rendered::Error(error) => div()
                .flex_1()
                .min_h_0()
                .p(px(12.0))
                .child(Label::new(error.clone()).text_color(theme.danger()))
                .into_any_element(),
            Rendered::Html(html) => div()
                .id("rst-preview-body")
                .track_scroll(&self.scroll_handle)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(12.0))
                .child(Label::new(html.clone()))
                .child(
                    div()
                        .absolute()
                        .top_2()
                        .right_2()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded_md()
                        .bg(theme.raised_paper())
                        .child(
                            Label::new(tx.tx("The preview shows the rendered HTML as text in this port", &[]))
                                .text_color(theme.ink_muted()),
                        ),
                )
                .into_any_element(),
        };
        div().id("rst-pane").track_focus(&self.focus_handle).flex().flex_col().flex_1().min_h_0().child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rendered_states_hold_their_payloads() {
        let html = Rendered::Html("<p>hi</p>".into());
        let error = Rendered::Error("no docutils".into());
        assert!(matches!(html, Rendered::Html(_)));
        assert!(matches!(error, Rendered::Error(_)));
        assert!(matches!(Rendered::Pending, Rendered::Pending));
    }

    #[test]
    fn rst_paths_match_the_filekinds_extension() {
        // fileKinds.ts:34-37: the RST_EXTENSIONS set under File Types.
        assert!(wrapper_matches(Path::new("/p/index.rst")));
        assert!(wrapper_matches(Path::new("/p/notes.RST")));
        assert!(!wrapper_matches(Path::new("/p/readme.md")));
        assert!(!wrapper_matches(Path::new("/p/noext")));
    }

    #[test]
    fn rst_modes_take_the_stored_fallback() {
        // RstLayoutActions.tsx:7: createLayoutModes("openidea.rst.defaultMode").
        let modes = rst_modes(Some("preview"));
        assert_eq!(modes.storage_key, "openidea.rst.defaultMode");
        assert_eq!(modes.mode_of("t1"), super::super::layout::LayoutMode::Preview);
        let fresh = rst_modes(None);
        assert_eq!(fresh.mode_of("t1"), super::super::layout::LayoutMode::Split);
    }
}
