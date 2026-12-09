//! The Directory Compare window section, the port of
//! `src/features/vcs/DirectoryCompare.tsx` in the React reference over
//! `fs_compare_directories`. The shell's previous surface was a text
//! listing in the diff view (main.rs diff_compare_directories); this is
//! the real table: rows grouped under their folders (directoryRows:157),
//! each side's name/size/date columns, the status filter toggles
//! (DirectoryCompare.tsx:52-57, default leftOnly/different/rightOnly) and
//! a click on a file row opens that file's two-sided diff
//! (directoryDiff:126 -> DiffEditor). The sync column ("*", syncChoices:
//! 98) and fs_synchronize_directories are not ported: the shell has no
//! batch file-operation surface yet, a documented gap rather than a
//! silent one.

use crate::theme::IslandsTheme;
use gpui_kit::component::Sizable;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_vfs::{DirectoryCompareEntry, DirectoryCompareStatus, EntryKind};
use std::path::PathBuf;

/// The overlay's geometry, the shell overlays' shared scale.
const PANEL_WIDTH: f32 = 720.0;
const PANEL_MAX_HEIGHT: f32 = 460.0;
const PANEL_TOP: f32 = 72.0;
const ROW_HEIGHT: f32 = 26.0;

/// What the shell learns from the overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectoryCompareEvent {
    Closed,
    /// A file row's click: open this path's two-sided diff.
    OpenDiff {
        path: String,
    },
}

/// One table row: a folder that heads its group, a plain section label
/// (one-sided folders' contents collapse into their parent row, TS
/// DirectoryRow:149) or an entry.
#[derive(Clone, Debug)]
pub enum DirectoryRow {
    Section(String),
    Folder(DirectoryCompareEntry),
    Entry(DirectoryCompareEntry),
}

/// directoryRows (DirectoryCompare.tsx:157-190): entries grouped under a
/// row per folder (both-sided folder heads its group as a selectable
/// row, any other parent becomes a plain section label), `shown` filters
/// by status. Pure so the row order unit-tests without a host.
pub fn directory_rows(
    entries: &[DirectoryCompareEntry],
    shown: &dyn Fn(DirectoryCompareStatus) -> bool,
) -> Vec<DirectoryRow> {
    let directory =
        |e: &DirectoryCompareEntry| e.left_kind == Some(EntryKind::Dir) || e.right_kind == Some(EntryKind::Dir);
    let both = |e: &DirectoryCompareEntry| e.left_kind == Some(EntryKind::Dir) && e.right_kind == Some(EntryKind::Dir);
    fn parent_of(path: &str) -> &str {
        match path.rfind('/') {
            Some(at) => &path[..at],
            None => "",
        }
    }
    fn name_of(path: &str) -> &str {
        path.rsplit('/').next().unwrap_or(path)
    }
    let by_path: std::collections::HashMap<&str, &DirectoryCompareEntry> =
        entries.iter().map(|e| (e.path.as_str(), e)).collect();
    let one_sided: std::collections::HashSet<&str> = entries
        .iter()
        .filter(|e| directory(e) && (e.left_kind.is_none() || e.right_kind.is_none()))
        .map(|e| e.path.as_str())
        .collect();
    // The outermost one-sided folder owning a path: the only row for its
    // whole subtree.
    let owner = |path: &str| -> Option<String> {
        let mut found = None;
        let mut p = parent_of(path);
        while !p.is_empty() {
            if one_sided.contains(p) {
                found = Some(p.to_string());
            }
            p = parent_of(p);
        }
        found
    };
    let mut groups: std::collections::BTreeMap<String, Vec<&DirectoryCompareEntry>> = Default::default();
    for e in entries {
        if both(e) || owner(&e.path).is_some() || !shown(e.status) {
            continue;
        }
        groups.entry(parent_of(&e.path).to_string()).or_default().push(e);
    }
    let mut rows: Vec<DirectoryRow> = Vec::new();
    for (parent, mut items) in groups {
        if let Some(folder) = by_path.get(parent.as_str()).filter(|f| both(f)) {
            rows.push(DirectoryRow::Folder((*folder).clone()));
        } else if !parent.is_empty() {
            rows.push(DirectoryRow::Section(parent));
        }
        items.sort_by_key(|e| name_of(&e.path).to_lowercase());
        rows.extend(items.into_iter().map(|e| DirectoryRow::Entry(e.clone())));
    }
    rows
}

/// DirectoryCompare.tsx:45-50's STATUS labels.
fn status_label(status: DirectoryCompareStatus, cx: &App) -> String {
    let tx = i18n::text_catalogs(cx);
    match status {
        DirectoryCompareStatus::LeftOnly => tx.tx("Only on left", &[]).to_string(),
        DirectoryCompareStatus::RightOnly => tx.tx("Only on right", &[]).to_string(),
        DirectoryCompareStatus::Different => tx.tx("Contents differ", &[]).to_string(),
        DirectoryCompareStatus::Equal => tx.tx("Identical", &[]).to_string(),
    }
}

/// model.ts formatSize: bytes, then KiB / MiB / GiB with one decimal.
pub fn format_size(size: f64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = size;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{value:.0} {}", UNITS[unit]) } else { format!("{value:.1} {}", UNITS[unit]) }
}

/// model.ts formatTime: the locale's date and time.
pub fn format_time(ms: f64) -> String {
    // The shell formats in UTC fields; the reference leans on the
    // browser's locale. Same shape, minute precision.
    let secs = (ms / 1000.0) as i64;
    let days = secs / 86_400;
    let time = secs % 86_400;
    let (h, m) = (time / 3600, (time % 3600) / 60);
    let (y, mo, d) = civil_from_days(days);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}")
}

/// days-since-epoch to civil date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The Directory Compare table overlay (DirectoryCompare.tsx:192+).
pub struct DirectoryCompareOverlay {
    theme: IslandsTheme,
    left: PathBuf,
    right: PathBuf,
    entries: Vec<DirectoryCompareEntry>,
    /// Status filter toggles (FILTERS' four, DirectoryCompare.tsx:52-57).
    show: [bool; 4],
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

impl EventEmitter<DirectoryCompareEvent> for DirectoryCompareOverlay {}

const FILTER_KEYS: [&str; 4] =
    ["Show files only on left", "Show different files", "Show identical files", "Show files only on right"];

impl DirectoryCompareOverlay {
    /// `entries` come from fs_compare_directories; the default filter set
    /// is DirectoryCompare.tsx:119's (equal hidden).
    pub fn new(
        left: PathBuf,
        right: PathBuf,
        entries: Vec<DirectoryCompareEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            left,
            right,
            entries,
            show: [true, true, false, true],
            focus_handle,
            list_scroll: ScrollHandle::new(),
        }
    }

    fn toggle_filter(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(slot) = self.show.get_mut(index) {
            *slot = !*slot;
        }
        cx.notify();
    }

    /// The title: `left <-> right` (directoryCompareTitle's shape).
    fn title(&self) -> String {
        format!("{} <-> {}", self.left.display(), self.right.display())
    }

    /// The compared roots, for the shell's per-file diff opens.
    pub fn left_path(&self) -> &PathBuf {
        &self.left
    }

    pub fn right_path(&self) -> &PathBuf {
        &self.right
    }

    fn rows(&self) -> Vec<DirectoryRow> {
        let show = self.show;
        directory_rows(&self.entries, &move |s| match s {
            DirectoryCompareStatus::LeftOnly => show[0],
            DirectoryCompareStatus::Different => show[1],
            DirectoryCompareStatus::Equal => show[2],
            DirectoryCompareStatus::RightOnly => show[3],
        })
    }

    /// One side's cells for an entry (Side, DirectoryCompare.tsx:222-248).
    fn side_cells(&self, entry: &DirectoryCompareEntry, side: bool, folder_name: bool, _cx: &App) -> AnyElement {
        let (kind, size, modified) = if side {
            (entry.left_kind, entry.left_size, entry.left_modified)
        } else {
            (entry.right_kind, entry.right_size, entry.right_modified)
        };
        let name = if folder_name {
            entry.path.clone()
        } else {
            entry.path.rsplit('/').next().unwrap_or(&entry.path).to_string()
        };
        let size_text = size.map(format_size).unwrap_or_default();
        let date_text = modified.map(format_time).unwrap_or_default();
        let name_text = if kind.is_some() { name.clone() } else { String::new() };
        div()
            .id(if side { "dc-left-cells" } else { "dc-right-cells" })
            .flex()
            .flex_1()
            .items_center()
            .gap_2()
            .overflow_hidden()
            .child(div().flex_1().overflow_x_hidden().child(Label::new(name_text)))
            .child(div().w(px(70.0)).child(Label::new(size_text)))
            .child(div().w(px(110.0)).child(Label::new(date_text)))
            .into_any_element()
    }

    fn panel(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let tx = i18n::text_catalogs(cx);
        let p = &theme.palette;
        let icon_variant = |cx: &App| {
            ButtonCustomVariant::new(cx).color(p.danger.alpha(0.)).foreground(p.fg_muted).hover(p.bg_toolbar_hover)
        };
        let title = self.title();
        let rows = self.rows();
        let close_label = tx.tx("Close", &[]).to_string();

        let filters = FILTER_KEYS
            .iter()
            .enumerate()
            .map(|(i, key)| {
                let label = tx.tx(key, &[]).to_string();
                let checked = self.show[i];
                div().id(("dc-filter", i)).flex().items_center().gap_1().child(
                    Checkbox::new(("dc-filter-check", i))
                        .checked(checked)
                        .label(label)
                        .on_click(cx.listener(move |this, _checked: &bool, _, cx| this.toggle_filter(i, cx))),
                )
            })
            .collect::<Vec<_>>();

        let mut list = div().id("dc-rows").flex_col();
        for (i, row) in rows.iter().enumerate() {
            list = list.child(self.row(i, row, cx));
        }

        div()
            .id("directory-compare-panel")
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
            .child(
                div()
                    .id("dc-header")
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(p.border)
                    .p_2()
                    .child(div().flex_1().overflow_x_hidden().child(Label::new(title)))
                    .child(
                        Button::new("dc-close")
                            .icon(gpui_kit::component::IconName::Close)
                            .accessibility_label(close_label.clone())
                            .tooltip(close_label)
                            .xsmall()
                            .compact()
                            .custom(icon_variant(cx))
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(DirectoryCompareEvent::Closed);
                            })),
                    ),
            )
            .child(div().id("dc-filters").flex().items_center().gap_3().p_2().children(filters))
            .child(div().id("dc-list").flex_1().overflow_y_scroll().track_scroll(&self.list_scroll).child(list))
    }

    /// One table row: the folder/section header or the two-sided entry
    /// with its status marker (DirectoryCompare.tsx's Side pair plus the
    /// status label).
    fn row(&self, i: usize, row: &DirectoryRow, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let p = &theme.palette;
        match row {
            DirectoryRow::Section(name) => div()
                .id(("dc-section", i))
                .px_2()
                .py_1()
                .bg(p.bg_toolbar_hover)
                .child(Label::new(name.clone()))
                .into_any_element(),
            DirectoryRow::Folder(entry) => self.entry_row(i, entry, true, cx),
            DirectoryRow::Entry(entry) => self.entry_row(i, entry, false, cx),
        }
    }

    fn entry_row(&self, i: usize, entry: &DirectoryCompareEntry, folder: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let p = &theme.palette;
        let is_dir = entry.left_kind == Some(EntryKind::Dir) || entry.right_kind == Some(EntryKind::Dir);
        let status = status_label(entry.status, cx);
        let path = entry.path.clone();
        let mut row = div()
            .id(("dc-entry", i))
            .flex()
            .items_center()
            .gap_2()
            .h(px(ROW_HEIGHT))
            .px_2()
            .hover(|s| s.bg(p.bg_toolbar_hover));
        if !is_dir {
            // A file row's click opens its two-sided diff
            // (directoryDiff:126 -> DiffEditor).
            row = row.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _: &MouseDownEvent, _, cx| {
                    cx.emit(DirectoryCompareEvent::OpenDiff { path: path.clone() });
                }),
            );
        }
        row.child(self.side_cells(entry, true, folder, cx))
            .child(self.side_cells(entry, false, folder, cx))
            .child(div().flex_none().child(Label::new(status)))
            .into_any_element()
    }
}

impl Render for DirectoryCompareOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let bounds = window.bounds();
        let vw = bounds.size.width.as_f32();
        let pos = px((vw - PANEL_WIDTH) / 2.0);
        div()
            .id("directory-compare-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(DirectoryCompareEvent::Closed);
                }
            }))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(DirectoryCompareEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("directory-compare-anchor")
                    .absolute()
                    .left(pos)
                    .top(px(PANEL_TOP))
                    .child(self.panel(window, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(
        path: &str,
        status: DirectoryCompareStatus,
        left: Option<EntryKind>,
        right: Option<EntryKind>,
    ) -> DirectoryCompareEntry {
        DirectoryCompareEntry {
            path: path.to_string(),
            status,
            left_kind: left,
            right_kind: right,
            left_link: None,
            right_link: None,
            left_size: None,
            right_size: None,
            left_modified: None,
            right_modified: None,
        }
    }

    #[test]
    fn rows_group_under_both_sided_folders() {
        let entries = vec![
            entry("a.txt", DirectoryCompareStatus::Different, Some(EntryKind::File), Some(EntryKind::File)),
            entry("dir", DirectoryCompareStatus::Equal, Some(EntryKind::Dir), Some(EntryKind::Dir)),
            entry("dir/b.txt", DirectoryCompareStatus::LeftOnly, Some(EntryKind::File), None),
        ];
        let rows = directory_rows(&entries, &|_| true);
        assert!(matches!(rows[0], DirectoryRow::Entry(_)));
        assert!(matches!(rows[1], DirectoryRow::Folder(_)));
        assert!(matches!(rows[2], DirectoryRow::Entry(_)));
    }

    #[test]
    fn one_sided_folder_collapses_its_subtree() {
        let entries = vec![
            entry("gone", DirectoryCompareStatus::LeftOnly, Some(EntryKind::Dir), None),
            entry("gone/x.txt", DirectoryCompareStatus::LeftOnly, Some(EntryKind::File), None),
        ];
        let rows = directory_rows(&entries, &|_| true);
        assert_eq!(rows.len(), 1);
        assert!(matches!(rows[0], DirectoryRow::Entry(_)));
    }

    #[test]
    fn filter_hides_by_status() {
        let entries = vec![
            entry("same.txt", DirectoryCompareStatus::Equal, Some(EntryKind::File), Some(EntryKind::File)),
            entry("diff.txt", DirectoryCompareStatus::Different, Some(EntryKind::File), Some(EntryKind::File)),
        ];
        let rows = directory_rows(&entries, &|s| s != DirectoryCompareStatus::Equal);
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn size_and_time_formats_match_model_ts() {
        assert_eq!(format_size(0.0), "0 B");
        assert_eq!(format_size(2048.0), "2.0 KiB");
        assert_eq!(format_time(0.0), "1970-01-01 00:00");
    }
}
