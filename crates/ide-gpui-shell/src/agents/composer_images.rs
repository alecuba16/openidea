//! Composer image attachments, the port of `src/features/agents/
//! composerImages.ts` + `imageActions.ts` (the pure parts). The strip and
//! preview UI (ImageStrip.tsx / ImagePreview.tsx) live in the panes.
//!
//! Scope, honest: the ACP backend prompt carries `AgentPrompt::images`,
//! and this slice fills the strip, the preview, the count badge and the
//! remove/copy hover actions. Paste and OS file drops attach images
//! through the panes' clipboard/drop handlers; the inline `[Image #n]`
//! renumbering on edit-resend (`prependImagePrompt`) stays with the
//! conversation history slice that owns take-back.

use base64::Engine as _;
use gpui_kit::gpui::{ClipboardEntry, ClipboardItem, ExternalPaths, ImageFormat};
use ide_agent::AgentImage;
use std::path::Path;
use std::sync::Arc;

use crate::diff::image_diff::{PixelImage, render_image_of};

/// imageSrc (imageActions.ts:8): the data URL the strip and preview show.
pub fn image_src(image: &AgentImage) -> String {
    format!("data:{};base64,{}", image.mime_type, image.data)
}

/// The base64 bytes behind an attachment.
pub fn image_bytes(image: &AgentImage) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(image.data.as_bytes()).unwrap_or_default()
}

/// imageLabel (composerImages.ts:5): the prompt text that references an
/// inline attachment.
pub fn image_label(number: u32) -> String {
    format!("[Image #{number}]")
}

/// highestImageNumber (composerImages.ts:53): the next inline number a
/// paste takes, one above every inline label already attached.
pub fn next_inline_number(images: &[AgentImage]) -> u32 {
    images.iter().filter_map(|i| i.inline_number).max().unwrap_or(0) + 1
}

/// A pasted image from a clipboard item: the first image entry, as the
/// browser's paste hands PNG bytes and a name is not part of the payload.
pub fn image_from_clipboard(clipboard: &ClipboardItem, tx_image: &str) -> Option<AgentImage> {
    for entry in &clipboard.entries {
        if let ClipboardEntry::Image(image) = entry {
            return Some(AgentImage {
                mime_type: image.format.mime_type().to_owned(),
                data: base64::engine::general_purpose::STANDARD.encode(&image.bytes),
                name: Some(tx_image.to_owned()),
                inline_number: None,
            });
        }
    }
    None
}

/// A dropped image file: bytes read here (small enough not to need the
/// async fs hop), named after the file, and only when the extension says
/// the drag actually carried an image.
pub fn image_from_path(path: &Path) -> Option<AgentImage> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let format = match ext.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "webp" => ImageFormat::Webp,
        "bmp" => ImageFormat::Bmp,
        "svg" => ImageFormat::Svg,
        "ico" => ImageFormat::Ico,
        "tiff" | "tif" => ImageFormat::Tiff,
        _ => return None,
    };
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(AgentImage {
        mime_type: format.mime_type().to_owned(),
        data: base64::engine::general_purpose::STANDARD.encode(bytes),
        name: path.file_name().map(|n| n.to_string_lossy().to_string()),
        inline_number: None,
    })
}

/// The image paths inside an OS file drop, keeping the drag's order.
pub fn image_paths_in(drop: &ExternalPaths) -> Vec<std::path::PathBuf> {
    drop.paths().iter().filter(|p| p.is_file() && image_from_path(p).is_some()).cloned().collect()
}

/// imageSrc through the image crate (image.rs's decode_data_url body):
/// the pixels the strip thumbnail and the preview render. `None` keeps
/// the strip's placeholder for an undecodable attachment.
pub fn pixels_of(image: &AgentImage) -> Option<PixelImage> {
    crate::diff::image_diff::decode_pixels(&image_bytes(image))
}

/// The GPUI render source for a decoded attachment (image_diff's BGRA
/// conversion; the strip and preview are its only users here).
pub fn render_of(pixels: &PixelImage) -> Arc<gpui_kit::RenderImage> {
    render_image_of(pixels)
}

/// The decoded thumbnails of a draft, aligned with the attachment list;
/// an undecodable image is `None` and renders as a labeled chip.
pub fn thumbnails(images: &[AgentImage]) -> Vec<Option<PixelImage>> {
    images.iter().map(pixels_of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_image() -> AgentImage {
        // 1x1 red PNG.
        AgentImage {
            mime_type: "image/png".into(),
            data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
                .into(),
            name: None,
            inline_number: None,
        }
    }

    #[test]
    fn image_src_is_the_data_url() {
        assert_eq!(image_src(&png_image()).starts_with("data:image/png;base64,"), true);
    }

    #[test]
    fn image_bytes_decodes_base64() {
        assert_eq!(image_bytes(&png_image()).starts_with(&[0x89, b'P', b'N', b'G']), true);
    }

    #[test]
    fn image_label_matches_the_ts_regex() {
        assert_eq!(image_label(3), "[Image #3]");
    }

    #[test]
    fn next_inline_number_steps_past_the_highest() {
        let mut first = png_image();
        first.inline_number = Some(2);
        let second = png_image();
        assert_eq!(next_inline_number(&[first, second]), 3);
        assert_eq!(next_inline_number(&[]), 1);
    }

    #[test]
    fn pixels_of_decodes_and_renders() {
        let image = png_image();
        let pixels = pixels_of(&image).expect("the fixture decodes");
        assert_eq!(pixels.width, 1);
        assert_eq!(pixels.height, 1);
        let rendered = render_of(&pixels);
        assert_eq!(
            rendered.size(0),
            gpui_kit::gpui::Size { width: gpui_kit::gpui::DevicePixels(1), height: gpui_kit::gpui::DevicePixels(1) }
        );
    }

    #[test]
    fn image_from_clipboard_takes_the_first_image_entry() {
        let image = gpui_kit::gpui::Image::from_bytes(ImageFormat::Png, vec![0x89, b'P', b'N', b'G']);
        let clipboard = ClipboardItem { entries: vec![ClipboardEntry::Image(image)] };
        let attached = image_from_clipboard(&clipboard, "Image").expect("an image entry attaches");
        assert_eq!(attached.mime_type, "image/png");
        assert_eq!(attached.name.as_deref(), Some("Image"));
        let text_only = ClipboardItem::new_string("hello".into());
        assert!(image_from_clipboard(&text_only, "Image").is_none());
    }

    #[test]
    fn image_from_path_filters_non_images() {
        let dir = std::env::temp_dir().join("l11-image-from-path");
        std::fs::create_dir_all(&dir).ok();
        let png = dir.join("shot.png");
        std::fs::write(&png, [0x89u8, b'P', b'N', b'G']).ok();
        let attached = image_from_path(&png).expect("the png attaches");
        assert_eq!(attached.mime_type, "image/png");
        assert_eq!(attached.name.as_deref(), Some("shot.png"));
        let txt = dir.join("note.txt");
        std::fs::write(&txt, "no").ok();
        assert!(image_from_path(&txt).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn thumbnails_align_with_attachments() {
        let images = vec![png_image(), png_image()];
        let thumbs = thumbnails(&images);
        assert_eq!(thumbs.len(), 2);
        assert!(thumbs.iter().all(Option::is_some));
    }
}
