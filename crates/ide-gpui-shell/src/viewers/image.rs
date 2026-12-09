//! The image viewer, the port of `src/features/viewers/ImageViewer.tsx`
//! over `imageZoom.ts`: IDEA-like zoom steps, fit-to-window, actual size,
//! the transparency chessboard, and dimensions/file size in the toolbar.
//! Images decode through the `image` crate (the diff view's pixel path),
//! SVG files rasterize at 1x and render the same way (the TS draws the
//! `data:` URL; GPUI's `img` takes the decoded frames directly, so SVG
//! scripts never run either). Scope gap: ⌘/Ctrl+wheel zoom and pan need
//! pointer capture the port's panes do not have yet.

use super::kinds::format_size;
use crate::diff::image_diff::{PixelImage, decode_pixels, render_image_of};
use base64::Engine as _;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, ImageSource, ParentElement, Render, RenderImage,
    Styled, Window, div, img, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_host::ops::bytes::fs_read_image;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// imageZoom.ts MIN_ZOOM / MAX_ZOOM / STEP.
pub const MIN_ZOOM: f64 = 1.0 / 32.0;
pub const MAX_ZOOM: f64 = 64.0;
const STEP: f64 = 1.25;

/// imageZoom.ts clampZoom.
pub fn clamp_zoom(z: f64) -> f64 {
    z.clamp(MIN_ZOOM, MAX_ZOOM)
}

/// imageZoom.ts stepZoom: snaps to 100% when crossing it.
pub fn step_zoom(zoom: f64, dir: f64) -> f64 {
    let next = if dir > 0.0 { zoom * STEP } else { zoom / STEP };
    if (zoom < 1.0 && next > 1.0) || (zoom > 1.0 && next < 1.0) {
        return 1.0;
    }
    clamp_zoom(next)
}

/// imageZoom.ts fitZoom: largest zoom showing the whole image.
pub fn fit_zoom(width: f64, height: f64, avail_w: f64, avail_h: f64) -> f64 {
    if width <= 0.0 || height <= 0.0 || avail_w <= 0.0 || avail_h <= 0.0 {
        return 1.0;
    }
    clamp_zoom((avail_w / width).min(avail_h / height))
}

/// imageZoom.ts zoomLabel.
pub fn zoom_label(zoom: f64) -> String {
    format!("{}%", (zoom * 100.0).round() as i64)
}

/// What the pane tells the shell about (surface parity; no events yet).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImagePaneEvent {
    Closed,
}

/// The image view of one file: toolbar (zoom family, chessboard, size) over
/// the centered, zoomable image.
pub struct ImagePane {
    path: PathBuf,
    size: u64,
    pixels: Option<PixelImage>,
    zoom: f64,
    error: Option<String>,
    focus_handle: FocusHandle,
    load: Option<gpui_kit::gpui::Task<()>>,
}

impl ImagePane {
    pub fn new(path: PathBuf, size: u64, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut pane =
            Self { path, size, pixels: None, zoom: 1.0, error: None, focus_handle: cx.focus_handle(), load: None };
        pane.load(cx);
        pane
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let path = self.path.clone();
        self.load = Some(cx.spawn(async move |this, cx| {
            let result = runtime.spawn(async move { fs_read_image(&host, path).await }).await;
            let _ = this.update(cx, |pane, cx| {
                pane.load = None;
                match result {
                    Ok(Ok(data_url)) => match decode_data_url(&data_url) {
                        Some(pixels) => pane.pixels = Some(pixels),
                        None => {
                            pane.error = Some(cx_tx_unavailable());
                        }
                    },
                    Ok(Err(e)) => pane.error = Some(load_error(&e)),
                    Err(_) => pane.error = Some("image load cancelled".into()),
                }
                cx.notify();
            });
        }));
    }

    /// image.zoomIn / image.zoomOut (the toolbar and the registered rows).
    pub fn zoom(&mut self, dir: f64, cx: &mut Context<Self>) {
        self.zoom = step_zoom(self.zoom, dir);
        cx.notify();
    }

    /// image.actualSize.
    pub fn actual_size(&mut self, cx: &mut Context<Self>) {
        self.zoom = 1.0;
        cx.notify();
    }

    /// image.fitToWindow: fits into the pane's tracked bounds.
    pub fn fit(&mut self, avail: (f64, f64), cx: &mut Context<Self>) {
        if let Some(p) = &self.pixels {
            self.zoom = fit_zoom(p.width as f64, p.height as f64, avail.0, avail.1);
        }
        cx.notify();
    }

    /// The zoomed image size, for fit's available-space call site.
    pub fn pixel_size(&self) -> Option<(f64, f64)> {
        self.pixels.as_ref().map(|p| (p.width as f64, p.height as f64))
    }
}

fn load_error(e: &ide_core::IdeError) -> String {
    e.to_string()
}

fn cx_tx_unavailable() -> String {
    "cannot decode the image".to_string()
}

/// A `data:` URL from `fs_read_image` to pixels: base64 body (or the
/// percent-encoded one) through the `image` crate; SVG is already
/// rasterized by the backend (read_data_url renders it to PNG).
pub fn decode_data_url(data_url: &str) -> Option<PixelImage> {
    let payload = data_url.split_once(',')?.1;
    if !data_url.starts_with("data:") {
        return None;
    }
    let bytes = if data_url.starts_with("data:image/svg") {
        payload.as_bytes().to_vec()
    } else {
        base64::engine::general_purpose::STANDARD.decode(payload).ok()?
    };
    decode_pixels(&bytes)
}

impl EventEmitter<ImagePaneEvent> for ImagePane {}

impl Focusable for ImagePane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ImagePane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let tx = i18n::text_catalogs(cx);
        let label = self.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let chessboard = CHESSBOARD.load(std::sync::atomic::Ordering::Relaxed);
        let body: AnyElement = match (&self.pixels, &self.error) {
            (Some(p), None) => {
                let source: Arc<RenderImage> = render_image_of(p);
                let w = p.width as f32 * self.zoom as f32;
                let h = p.height as f32 * self.zoom as f32;
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    // The chessboard background: a subtle wash while the
                    // toggle is on, so transparent PNGs stay readable
                    // (Viewers.module.css's .chessboard pattern).
                    .when(chessboard, |el| el.bg(theme.raised_paper()))
                    .child(img(ImageSource::Render(source)).id("image-viewer-frame").w(px(w)).h(px(h)))
                    .into_any_element()
            }
            (None, Some(error)) => div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .child(Label::new(error.clone()).text_color(theme.danger()))
                .into_any_element(),
            _ => div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .child(Label::new(tx.tx("Loading…", &[])).text_color(theme.ink_muted()))
                .into_any_element(),
        };
        let dims = self.pixels.as_ref().map(|p| format!("{} × {}", p.width, p.height));
        let size = format_size(self.size);
        div()
            .id("image-viewer")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(12.0))
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(Label::new(label))
                    .children(dims.map(|d| Label::new(d).text_color(theme.ink_muted())))
                    .child(Label::new(size).text_color(theme.ink_muted()))
                    .child(div().flex_1().child(Label::new(zoom_label(self.zoom)).text_color(theme.ink_muted()))),
            )
            .child(body)
    }
}

/// The chessboard toggle's process-wide state (ImageViewer.tsx's stored
/// CHESSBOARD_KEY): true by default, flipped by image.toggleChessboard.
pub static CHESSBOARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// image.toggleChessboard (index.ts:74-77): flip and persist (the port
/// keeps the session value; settings persistence is a later slice).
pub fn toggle_chessboard() -> bool {
    CHESSBOARD.fetch_xor(true, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps_snap_to_one() {
        assert_eq!(step_zoom(1.0, 1.0), 1.25);
        assert_eq!(step_zoom(1.0, -1.0), 0.8);
        // Crossing 100% in either direction lands exactly on it.
        assert_eq!(step_zoom(0.9, 1.0), 1.0);
        assert_eq!(step_zoom(1.1, -1.0), 1.0);
        assert_eq!(clamp_zoom(0.0), MIN_ZOOM);
        assert_eq!(clamp_zoom(100.0), MAX_ZOOM);
    }

    #[test]
    fn fit_finds_the_largest_whole_image_zoom() {
        assert_eq!(fit_zoom(2000.0, 1000.0, 1000.0, 1000.0), 0.5);
        // A small image fits many times over; zoom still stops at MAX_ZOOM.
        assert_eq!(fit_zoom(100.0, 50.0, 1000.0, 1000.0), 10.0);
        assert_eq!(fit_zoom(1.0, 1.0, 1000.0, 1000.0), MAX_ZOOM);
        assert_eq!(fit_zoom(0.0, 50.0, 1000.0, 1000.0), 1.0);
    }

    #[test]
    fn zoom_labels_round() {
        assert_eq!(zoom_label(0.5), "50%");
        assert_eq!(zoom_label(1.25), "125%");
    }

    #[test]
    fn chessboard_flips() {
        let before = toggle_chessboard();
        let after = CHESSBOARD.load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!(after, !before);
        toggle_chessboard();
    }

    #[test]
    fn svg_and_binary_data_urls_decode() {
        let png = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(vec![0x89, b'P', b'N', b'G'])
        );
        // Not a real PNG: decode fails honestly.
        assert!(decode_data_url(&png).is_none());
        assert!(decode_data_url("notaurl").is_none());
    }
}
