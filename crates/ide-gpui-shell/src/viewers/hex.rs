//! The hex view, the port of `src/features/viewers/HexViewer.tsx` over the
//! model of `hex.ts`: fixed 16-byte rows over pages read from the backend
//! (`fs_read_range`, base64) on demand, offset / hex / ASCII columns.
//! GPUI has no browser pixel cap, so the virtualization keeps the TS row
//! window math without the MAX_SCROLL_PX scaling (a plain scroll range).

use base64::Engine as _;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, ParentElement, Render, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_host::ops::bytes::fs_read_range;
use ide_vfs::MAX_RANGE_LEN;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Bytes per row (hex.ts BYTES_PER_ROW).
pub const BYTES_PER_ROW: u64 = 16;
/// Bytes per backend read, 4096 rows (hex.ts PAGE_SIZE): a multiple of the
/// row size, so rows never straddle pages.
pub const PAGE_SIZE: u64 = 64 * 1024;

/// hex.ts offsetDigits: at least 8 hex digits, more for files past 4 GiB.
pub fn offset_digits(total: u64) -> usize {
    let hex = format!("{:X}", total.saturating_sub(1));
    hex.len().max(8)
}

/// hex.ts formatOffset.
pub fn format_offset(offset: u64, digits: usize) -> String {
    format!("{:0width$X}", offset, width = digits)
}

/// hex.ts hexByte.
pub fn hex_byte(b: u8) -> String {
    format!("{b:02X}")
}

/// hex.ts asciiChar: printable ASCII as is, everything else a dot.
pub fn ascii_char(b: u8) -> char {
    if (0x20..0x7f).contains(&b) { char::from(b) } else { '.' }
}

/// hex.ts rowCount.
pub fn row_count(total: u64) -> u64 {
    total.div_ceil(BYTES_PER_ROW)
}

/// hex.ts pageOf.
pub fn page_of(offset: u64) -> u64 {
    offset / PAGE_SIZE
}

/// hex.ts pagesForRows: the pages rows [first, last] need.
pub fn pages_for_rows(first: u64, last: u64) -> Vec<u64> {
    let a = page_of(first.saturating_mul(BYTES_PER_ROW));
    let b = page_of(last.saturating_mul(BYTES_PER_ROW));
    (a..=b).collect()
}

/// hex.ts rowBytes: the row's slice from its loaded page, `None` while missing.
pub fn row_bytes(pages: &BTreeMap<u64, Vec<u8>>, row: u64, total: u64) -> Option<Vec<u8>> {
    let start = row * BYTES_PER_ROW;
    let page = pages.get(&page_of(start))?;
    let from = (start % PAGE_SIZE) as usize;
    let end = (from as u64 + BYTES_PER_ROW).min(from as u64 + total.saturating_sub(start));
    let end = end.min(page.len() as u64) as usize;
    Some(page[from.min(page.len())..end].to_vec())
}

/// The row window the viewport shows (hex.ts hexViewport's first/last,
/// without the browser scroll-cap scaling).
pub fn visible_rows(scroll_top: f32, view_h: f32, rows: u64, row_h: f32) -> (u64, u64) {
    let full = (rows as f32 * row_h).max(0.0);
    let top = scroll_top.clamp(0.0, (full - view_h).max(0.0));
    let first = (top / row_h).floor() as u64;
    let count = (view_h / row_h).ceil() as u64 + 1;
    (first.min(rows.saturating_sub(1)), (first + count).min(rows))
}

/// What the hex pane tells the shell about (kept for surface parity; the
/// pane currently has no outward events).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HexPaneEvent {
    Closed,
}

/// The hex view of one file: pages load on demand as the scroll window
/// moves, rows render offset / hex / ASCII like the reference.
pub struct HexPane {
    path: PathBuf,
    total: u64,
    pages: BTreeMap<u64, Vec<u8>>,
    focus_handle: FocusHandle,
    scroll_handle: gpui_kit::gpui::ScrollHandle,
    load: Option<gpui_kit::gpui::Task<()>>,
}

impl HexPane {
    const ROW_H: f32 = 22.0;

    pub fn new(path: PathBuf, size: u64, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut pane = Self {
            path,
            total: size,
            pages: BTreeMap::new(),
            focus_handle: cx.focus_handle(),
            scroll_handle: gpui_kit::gpui::ScrollHandle::new(),
            load: None,
        };
        pane.ensure_pages(0.0, 400.0, cx);
        pane
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// The pages the current window needs and does not hold yet, read one
    /// at a time (the TS keeps 4 in flight; one keeps the op honest).
    fn ensure_pages(&mut self, scroll_top: f32, view_h: f32, cx: &mut Context<Self>) {
        let (first, last) = visible_rows(scroll_top, view_h, row_count(self.total), Self::ROW_H);
        let missing: Vec<u64> =
            pages_for_rows(first, last).into_iter().filter(|p| !self.pages.contains_key(p)).collect();
        let Some(page) = missing.first().copied() else { return };
        if self.load.is_some() {
            return;
        }
        let runtime = ipc::host(cx).runtime.clone();
        let path = self.path.clone();
        let len = u32::try_from(PAGE_SIZE).unwrap_or(MAX_RANGE_LEN);
        self.load = Some(cx.spawn(async move |this, cx| {
            let result = runtime.spawn(async move { fs_read_range(path, page * PAGE_SIZE, len).await }).await;
            let _ = this.update(cx, |pane, cx| {
                pane.load = None;
                if let Ok(Ok(range)) = result {
                    let bytes = decode_base64(&range.data);
                    pane.pages.insert(page, bytes);
                }
                cx.notify();
            });
        }));
    }
}

fn decode_base64(data: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(data).unwrap_or_default()
}

impl EventEmitter<HexPaneEvent> for HexPane {}

impl Focusable for HexPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for HexPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        // The scroll handle owns the position; the visible window follows it
        // every frame, and a missing page schedules its own read.
        let scroll_top = -self.scroll_handle.offset().y.as_f32();
        let view_h = self.scroll_handle.bounds().size.height.as_f32();
        if view_h > 0.0 {
            self.ensure_pages(scroll_top, view_h, cx);
        }
        let tx = i18n::text_catalogs(cx);
        let total_rows = row_count(self.total);
        let digits = offset_digits(self.total);
        let (first, last) = visible_rows(scroll_top, view_h.max(0.0), total_rows, Self::ROW_H);
        let rows: Vec<AnyElement> = (first..last)
            .filter_map(|row| {
                let bytes = row_bytes(&self.pages, row, self.total)?;
                let offset = format_offset(row * BYTES_PER_ROW, digits);
                let hex = bytes.iter().map(|b| hex_byte(*b)).collect::<Vec<_>>().join(" ");
                let ascii: String = bytes.iter().map(|b| ascii_char(*b)).collect();
                Some(
                    div()
                        .id(row)
                        .flex()
                        .flex_row()
                        .gap(px(16.0))
                        .px(px(12.0))
                        .h(px(Self::ROW_H))
                        .child(
                            div()
                                .w(px(digits as f32 * 9.0 + 8.0))
                                .text_color(theme.ink_muted())
                                .child(Label::new(offset)),
                        )
                        .child(div().w(px(BYTES_PER_ROW as f32 * 24.0 - 12.0)).child(Label::new(hex)))
                        .child(div().flex_1().min_w_0().child(Label::new(ascii)))
                        .into_any_element(),
                )
            })
            .collect();
        let loading = if pages_for_rows(first, last).iter().any(|p| !self.pages.contains_key(p)) {
            Label::new(tx.tx("Loading…", &[])).text_color(theme.ink_muted()).into_any_element()
        } else {
            div().into_any_element()
        };
        div()
            .id("hex-pane")
            .track_focus(&self.focus_handle)
            .track_scroll(&self.scroll_handle)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(div().h(px((total_rows as f32 * Self::ROW_H).max(1.0))).children(rows))
            .child(
                div()
                    .absolute()
                    .bottom_2()
                    .right_2()
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded_md()
                    .bg(theme.raised_paper())
                    .child(loading),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_and_rows() {
        assert_eq!(offset_digits(0), 8);
        assert_eq!(offset_digits(256), 8);
        assert_eq!(offset_digits(1 << 32), 8);
        // Past 4 GiB the last offset needs a ninth digit.
        assert_eq!(offset_digits((1 << 32) + 1), 9);
        assert_eq!(offset_digits(1 << 40), 10);
        assert_eq!(format_offset(0, 8), "00000000");
        assert_eq!(format_offset(255, 8), "000000FF");
        assert_eq!(row_count(0), 0);
        assert_eq!(row_count(1), 1);
        assert_eq!(row_count(17), 2);
    }

    #[test]
    fn pages_never_straddle_rows() {
        assert_eq!(PAGE_SIZE % BYTES_PER_ROW, 0);
        assert_eq!(page_of(0), 0);
        assert_eq!(page_of(PAGE_SIZE), 1);
        assert_eq!(pages_for_rows(0, 0), vec![0]);
        // 4095 rows is the last row of page 0; 4096 the first of page 1.
        assert_eq!(pages_for_rows(4095, 4096), vec![0, 1]);
    }

    #[test]
    fn row_bytes_slice_the_page() {
        let mut pages = BTreeMap::new();
        pages.insert(0u64, (0u8..=255).collect::<Vec<u8>>());
        assert_eq!(row_bytes(&pages, 0, 256).unwrap(), (0u8..16).collect::<Vec<u8>>());
        assert_eq!(row_bytes(&pages, 15, 256).unwrap(), (240u8..=255).collect::<Vec<u8>>());
        // Row 16 sits past the 256-byte file: `total` caps the slice
        // to empty (the render window never asks for it).
        assert_eq!(row_bytes(&pages, 16, 256), Some(Vec::<u8>::new()));
        // A row in a page that was never read is None (the TS null page).
        assert_eq!(row_bytes(&pages, 5000, 256), None);
        // A short tail: the last row of a 20-byte file has 4 bytes.
        pages.insert(0u64, (0u8..20).collect::<Vec<u8>>());
        assert_eq!(row_bytes(&pages, 1, 20).unwrap(), vec![16, 17, 18, 19]);
    }

    #[test]
    fn visible_window_clamps_to_rows() {
        assert_eq!(visible_rows(0.0, 100.0, 10, 22.0), (0, 6));
        assert_eq!(visible_rows(1e9, 100.0, 10, 22.0), (5, 10));
        assert_eq!(visible_rows(0.0, 100.0, 0, 22.0), (0, 0));
    }

    #[test]
    fn base64_decodes_the_backend_range() {
        assert_eq!(decode_base64("AAEC"), vec![0, 1, 2]);
        assert_eq!(decode_base64("AAEC/w=="), vec![0, 1, 2, 255]);
        assert_eq!(decode_base64(""), Vec::<u8>::new());
        assert_eq!(decode_base64("SGVsbG8="), b"Hello".to_vec());
    }

    #[test]
    fn ascii_and_hex_digits() {
        assert_eq!(ascii_char(b'A'), 'A');
        assert_eq!(ascii_char(0), '.');
        assert_eq!(ascii_char(0x7f), '.');
        assert_eq!(hex_byte(0), "00");
        assert_eq!(hex_byte(255), "FF");
    }
}
