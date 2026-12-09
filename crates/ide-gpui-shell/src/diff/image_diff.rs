//! The image diff view, the port of `src/features/vcs/ImageDiff.tsx` +
//! `imagePixels.ts` in the React reference. Where the TS canvas draws
//! `<img>` elements, GPUI is immediate mode: each side decodes to a
//! `gpui::RenderImage` (BGRA, gpui-pre's Frame::new convention,
//! platform.rs decode_static_image_from_decoder's channel swap) shown
//! through `img()`, and the Highlight-changed-pixels mask is the verbatim
//! port of paintPixelDifference (imagePixels.ts:22) into a second
//! RenderImage. The pixel math is pure: same bounds rule (imageBounds),
//! same 16384 side / 8_388_608-pixel comparison limit (canComparePixels),
//! same grey-unchanged / magenta-changed palette.
//!
//! Scope gaps, honest ones: Git-rev sides (vcsImageAt) are not ported,
//! the shell's Git diff stays textual; the fit/actual-size zoom pair,
//! the three-revision pair selector and the SVG dirty-draft data URL are
//! not ported either (the shell has no dirty SVG document surface). The
//! compare opens on two image files (Compare Files and the
//! DirectoryCompare row click), as imageDiffKind's two-sided file case.

use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, EventEmitter, FocusHandle, ImageSource, InteractiveElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, Render, RenderImage, Styled, Window, div, img, px,
};
use ide_gpui::platform::i18n;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The overlay's geometry, the shell overlays' shared scale.
const PANEL_WIDTH: f32 = 760.0;
const PANEL_TOP: f32 = 72.0;
const PANE_MAX_IMAGE_HEIGHT: f32 = 300.0;

/// imagePixels.ts ImageSize + PixelImage: RGBA bytes, row-major.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelImage {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// imageBounds (imagePixels.ts:9): the enclosing dimensions.
pub fn image_bounds(sizes: &[Option<(u32, u32)>]) -> (u32, u32) {
    sizes.iter().flatten().fold((0, 0), |(w, h), (bw, bh)| (w.max(*bw), h.max(*bh)))
}

/// canComparePixels (imagePixels.ts:16): non-empty, each side at most
/// 16384 and the enclosing area at most 8_388_608 pixels.
pub fn can_compare_pixels(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && width <= 16384 && height <= 16384 && (width as u64) * (height as u64) <= 8_388_608
}

/// The packed RGBA word at (x, y); None outside the frame (the TS's -1
/// index sentinel, imagePixels.ts:37-38).
fn word(frame: Option<&PixelImage>, x: u32, y: u32) -> Option<u32> {
    let frame = frame?;
    if x >= frame.width || y >= frame.height {
        return None;
    }
    let i = 4 * ((y * frame.width + x) as usize);
    frame.data.get(i..i + 4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]]))
}

/// paintPixelDifference (imagePixels.ts:22): the mask over the enclosing
/// bounds, coordinates anchored at each revision's top left; equal pixels
/// keep a desaturated grey of the right side, changed ones the magenta
/// (240, 48, 141). Returns the changed count.
pub fn paint_pixel_difference(before: Option<&PixelImage>, after: Option<&PixelImage>, mask: &mut PixelImage) -> usize {
    let mut changed = 0usize;
    for y in 0..mask.height {
        for x in 0..mask.width {
            let i = 4 * ((y * mask.width + x) as usize);
            let left = word(before, x, y);
            let right = word(after, x, y);
            match (left, right) {
                (None, None) => continue,
                (Some(l), Some(r)) if l == r => {
                    // Equal words: desaturated grey of the right side
                    // (luminance / 4, base 90, imagePixels.ts:47-53).
                    let after = after.expect("right side present");
                    let offset = 4 * ((y * after.width + x) as usize);
                    let rgba = &after.data;
                    let luminance =
                        (rgba[offset] as f64 + 2.0 * rgba[offset + 1] as f64 + rgba[offset + 2] as f64) / 4.0;
                    let gray = (90.0 + luminance * 0.4) as u8;
                    mask.data[i] = gray;
                    mask.data[i + 1] = gray;
                    mask.data[i + 2] = gray;
                    mask.data[i + 3] = rgba[offset + 3];
                }
                _ => {
                    changed += 1;
                    mask.data[i..i + 4].copy_from_slice(&[240, 48, 141, 255]);
                }
            }
        }
    }
    changed
}

/// Decoded file bytes -> RGBA pixels (image crate decode, TS loadImageFrames).
pub fn decode_pixels(bytes: &[u8]) -> Option<PixelImage> {
    let loaded = image::load_from_memory(bytes).ok()?;
    let rgba = loaded.into_rgba8();
    Some(PixelImage { width: rgba.width(), height: rgba.height(), data: rgba.into_raw() })
}

/// RGBA pixels -> a GPUI RenderImage (BGRA, gpui-pre's pixel convention:
/// decode_static_image_from_decoder swaps channels).
pub fn render_image_of(image: &PixelImage) -> Arc<RenderImage> {
    let mut bgra = image.data.clone();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(image.width, image.height, bgra).expect("dimensions match");
    let frames: smallvec::SmallVec<[image::Frame; 1]> = smallvec::smallvec![image::Frame::new(buffer)];
    Arc::new(RenderImage::new(frames))
}

/// imageDiffInput.ts' /\.(png|jpe?g|webp)$/i extension check (SVG is the
/// renderer's own path, not the pixel compare's).
pub fn is_image_path(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp")
    )
}

/// What the shell learns from the overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageDiffEvent {
    Closed,
}

/// The Highlight-changed-pixels result (PixelDifference, ImageDiff.tsx:
/// 40-103): the mask plus its count, or the message the TS pane shows.
#[derive(Clone, Debug)]
pub enum PixelResult {
    Mask(PixelImage, usize),
    TooLarge,
    Unavailable,
}

/// The Image Diff overlay (ImageDiff.tsx): the two sides' panes, the
/// Highlight-changed-pixels toggle, its changed-pixel count and mask pane.
pub struct ImageDiffOverlay {
    theme: IslandsTheme,
    left_path: PathBuf,
    right_path: PathBuf,
    frames: [Option<PixelImage>; 2],
    errors: [Option<String>; 2],
    highlight: bool,
    focus_handle: FocusHandle,
}

impl EventEmitter<ImageDiffEvent> for ImageDiffOverlay {}

impl ImageDiffOverlay {
    pub fn new(
        left_path: PathBuf,
        right_path: PathBuf,
        frames: [Option<PixelImage>; 2],
        errors: [Option<String>; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            left_path,
            right_path,
            frames,
            errors,
            highlight: false,
            focus_handle,
        }
    }

    pub fn left_path(&self) -> &PathBuf {
        &self.left_path
    }

    pub fn right_path(&self) -> &PathBuf {
        &self.right_path
    }

    fn pixel_difference(&self) -> PixelResult {
        let (Some(before), Some(after)) = (&self.frames[0], &self.frames[1]) else {
            return PixelResult::Unavailable;
        };
        let (width, height) = image_bounds(&[Some((before.width, before.height)), Some((after.width, after.height))]);
        if !can_compare_pixels(width, height) {
            return PixelResult::TooLarge;
        }
        let mut mask = PixelImage { width, height, data: vec![0; 4 * (width as usize) * (height as usize)] };
        let changed = paint_pixel_difference(Some(before), Some(after), &mut mask);
        PixelResult::Mask(mask, changed)
    }

    /// One pane (ImageDiff.tsx's Pane): the side's file name, dimensions
    /// and the image at its natural size (fit-to-window is a gap; the
    /// pane scrolls).
    fn pane(
        &self,
        id: &'static str,
        path: &Path,
        frame: Option<&PixelImage>,
        error: Option<&str>,
        cx: &App,
    ) -> AnyElement {
        let surface_id: (&'static str, usize) = (id, 0);
        let art_id: (&'static str, usize) = (id, 1);
        let message_id: (&'static str, usize) = (id, 2);
        let theme = self.theme.clone();
        let p = &theme.palette;
        let tx = i18n::text_catalogs(cx);
        let title = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut pane = div()
            .id(id)
            .flex()
            .flex_1()
            .flex_col()
            .gap_1()
            .border_1()
            .border_color(p.border)
            .rounded_lg()
            .p_2()
            .child(Label::new(title));
        let body = match frame {
            Some(frame) => {
                pane = pane.child(Label::new(format!("{} × {}", frame.width, frame.height)));
                div()
                    .id(surface_id)
                    .overflow_y_scroll()
                    .max_h(px(PANE_MAX_IMAGE_HEIGHT))
                    .child(img(ImageSource::Render(render_image_of(frame))).id(art_id))
                    .into_any_element()
            }
            None => {
                let message = match error {
                    Some(error) => tx.tx("Cannot show the image: {error}", &[("error", error)]).to_string(),
                    None => tx.tx("No image on this side", &[]).to_string(),
                };
                div().id(message_id).child(Label::new(message)).into_any_element()
            }
        };
        pane.child(body).into_any_element()
    }
}

impl Render for ImageDiffOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let p = &theme.palette;
        let tx = i18n::text_catalogs(cx);
        let has_image = self.frames.iter().any(|f| f.is_some());
        let highlight_label = tx.tx("Highlight changed pixels", &[]).to_string();
        let close_label = tx.tx("Close", &[]).to_string();
        let icon_variant = |cx: &App| {
            ButtonCustomVariant::new(cx).color(p.danger.alpha(0.)).foreground(p.fg_muted).hover(p.bg_toolbar_hover)
        };

        // The mask pane (PixelDifference) while highlighting; the message
        // pane takes its place when the compare cannot run.
        let mask_pane = if self.highlight {
            match self.pixel_difference() {
                PixelResult::Mask(mask, count) => {
                    // vcs.imageDiff.changedPixels in the reference (ImageDiff.tsx:86)
                    // is an ICU plural, which the port catalog does not format
                    // (i18n.rs format_message); the one/other split lives here so
                    // the rendered text still reads like the reference.
                    let pixels_key = if count == 1 { "{count} changed pixel" } else { "{count} changed pixels" };
                    div()
                        .id("image-diff-mask-pane")
                        .flex()
                        .flex_1()
                        .flex_col()
                        .gap_1()
                        .border_1()
                        .border_color(p.border)
                        .rounded_lg()
                        .p_2()
                        .child(Label::new(tx.tx("Pixel difference mask", &[]).to_string()))
                        .child(Label::new(tx.tx(pixels_key, &[("count", count.to_string().as_str())]).to_string()))
                        .child(
                            div()
                                .id("image-diff-mask-scroll")
                                .overflow_y_scroll()
                                .max_h(px(PANE_MAX_IMAGE_HEIGHT))
                                .child(img(ImageSource::Render(render_image_of(&mask))).id("pixel-mask")),
                        )
                        .into_any_element()
                }
                PixelResult::TooLarge => div()
                    .id("image-diff-mask-pane")
                    .flex_1()
                    .p_2()
                    .child(Label::new(tx.tx("Image dimensions exceed the pixel comparison limit", &[]).to_string()))
                    .into_any_element(),
                PixelResult::Unavailable => div()
                    .id("image-diff-mask-pane")
                    .flex_1()
                    .p_2()
                    .child(Label::new(tx.tx("Pixel differences unavailable", &[]).to_string()))
                    .into_any_element(),
            }
        } else {
            div().into_any_element()
        };

        let bounds = window.bounds();
        let vw = bounds.size.width.as_f32();
        let left = px((vw - PANEL_WIDTH) / 2.0);

        div()
            .id("image-diff-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(ImageDiffEvent::Closed);
                }
            }))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ImageDiffEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("image-diff-anchor")
                    .absolute()
                    .left(left)
                    .top(px(PANEL_TOP))
                    .occlude()
                    .rounded_lg()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.bg_selected)
                    .shadow_md()
                    .w(px(PANEL_WIDTH))
                    .flex()
                    .flex_col()
                    .p_2()
                    .gap_2()
                    .child(
                        div()
                            .id("image-diff-toolbar")
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("image-diff-highlight")
                                    .label(highlight_label)
                                    .xsmall()
                                    .compact()
                                    .custom(icon_variant(cx))
                                    .disabled(!has_image && !self.highlight)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.highlight = !this.highlight;
                                        cx.notify();
                                    })),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new("image-diff-close")
                                    .icon(gpui_kit::component::IconName::Close)
                                    .accessibility_label(close_label.clone())
                                    .tooltip(close_label)
                                    .xsmall()
                                    .compact()
                                    .custom(icon_variant(cx))
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(ImageDiffEvent::Closed);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id("image-diff-panes")
                            .flex()
                            .gap_2()
                            .child(self.pane(
                                "image-diff-left",
                                &self.left_path,
                                self.frames[0].as_ref(),
                                self.errors[0].as_deref(),
                                cx,
                            ))
                            .child(self.pane(
                                "image-diff-right",
                                &self.right_path,
                                self.frames[1].as_ref(),
                                self.errors[1].as_deref(),
                                cx,
                            )),
                    )
                    .child(div().id("image-diff-mask-row").flex().child(mask_pane)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(w: u32, h: u32, fill: [u8; 4]) -> PixelImage {
        PixelImage { width: w, height: h, data: fill.repeat((w as usize) * (h as usize)) }
    }

    #[test]
    fn bounds_enclose_both_sides() {
        assert_eq!(image_bounds(&[Some((10, 20)), Some((30, 5))]), (30, 20));
        assert_eq!(image_bounds(&[None, None]), (0, 0));
    }

    #[test]
    fn comparison_limit_matches_image_pixels_ts() {
        assert!(can_compare_pixels(1, 1));
        assert!(can_compare_pixels(2896, 2896)); // 8_386_816 pixels, inside
        assert!(!can_compare_pixels(2897, 2897)); // 8_392_409 pixels, outside
        assert!(!can_compare_pixels(0, 10));
        assert!(!can_compare_pixels(16385, 1));
    }

    #[test]
    fn equal_pixels_grey_changed_magenta() {
        let before = pixels(2, 1, [0, 0, 0, 255]);
        let mut after = pixels(2, 1, [10, 20, 30, 255]);
        // First pixel equal, second changed.
        after.data[0..4].copy_from_slice(&[0, 0, 0, 255]);
        let mut mask = PixelImage { width: 2, height: 1, data: vec![0; 8] };
        let changed = paint_pixel_difference(Some(&before), Some(&after), &mut mask);
        assert_eq!(changed, 1);
        // Equal: grey of the right side, 90 + luminance * 0.4 = 90 for black.
        assert_eq!(&mask.data[0..4], &[90, 90, 90, 255]);
        // Changed: magenta.
        assert_eq!(&mask.data[4..8], &[240, 48, 141, 255]);
    }

    #[test]
    fn grey_follows_the_right_side_luminance() {
        let before = pixels(1, 1, [0, 0, 0, 255]);
        let after = pixels(1, 1, [40, 40, 40, 255]);
        let mut mask = PixelImage { width: 1, height: 1, data: vec![0; 4] };
        // Words differ: changed.
        let changed = paint_pixel_difference(Some(&before), Some(&after), &mut mask);
        assert_eq!(changed, 1);
        let equal = pixels(1, 1, [40, 40, 40, 255]);
        let changed = paint_pixel_difference(Some(&equal), Some(&after), &mut mask);
        assert_eq!(changed, 0);
        // Luminance (40 + 2*40 + 40) / 4 = 40, grey 90 + 16 = 106.
        assert_eq!(&mask.data[0..4], &[106, 106, 106, 255]);
    }

    #[test]
    fn one_sided_pixels_count_as_changed() {
        let left = pixels(1, 1, [1, 2, 3, 255]);
        let mut mask = PixelImage { width: 2, height: 1, data: vec![0; 8] };
        let changed = paint_pixel_difference(Some(&left), None, &mut mask);
        assert_eq!(changed, 1);
        let changed = paint_pixel_difference(None, None, &mut mask);
        assert_eq!(changed, 0);
    }

    #[test]
    fn image_extensions_match_image_diff_input() {
        assert!(is_image_path(Path::new("a/b.PNG")));
        assert!(is_image_path(Path::new("x.jpeg")));
        assert!(is_image_path(Path::new("y.webp")));
        assert!(!is_image_path(Path::new("z.svg")));
        assert!(!is_image_path(Path::new("note.txt")));
    }
}
