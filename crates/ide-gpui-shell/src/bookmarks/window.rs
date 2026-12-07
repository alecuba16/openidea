//! The Bookmarks tool window (search/index.ts:260-269, BookmarksView.tsx):
//! the sorted bookmark list, one row per bookmark (label + file:line), a
//! row click jumps to the bookmark. The store is the shell's shared list;
//! the window re-reads it every render and the shell notifies it after
//! every toggle.

use super::Bookmark;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Row height, the problems pane's --h-row rhythm (notifications/mod.rs).
pub const ROW_HEIGHT: f32 = 24.0;

/// What the tool window tells the shell about: a row's jump target
/// (BookmarkPopup's openLocation, 0-based line).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookmarksEvent {
    OpenBookmark { path: PathBuf, line: u32 },
}

impl EventEmitter<BookmarksEvent> for BookmarksToolWindow {}

/// The Bookmarks tool window: the shared list's rows.
pub struct BookmarksToolWindow {
    theme: IslandsTheme,
    /// The shell's shared bookmark list (the pane toggles it, the picker
    /// reads it).
    store: Arc<Mutex<Vec<Bookmark>>>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    selected: usize,
}

impl BookmarksToolWindow {
    pub fn new(store: Arc<Mutex<Vec<Bookmark>>>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            store,
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            selected: 0,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|window, cx| {
            window.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this
    }

    /// The current list snapshot.
    pub fn bookmarks(&self) -> Vec<Bookmark> {
        self.store.lock().map(|list| list.clone()).unwrap_or_default()
    }

    /// The window's focus root (the shell's left-slot focus routing).
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// A row's jump: file name:line-number right of the label
    /// (BookmarksView's location column; the line is 0-based IPC, shown 1-based).
    pub fn row_detail(path: &Path, line: u32) -> String {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        format!("{name}:{}", line + 1)
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let count = self.bookmarks().len();
        if count == 0 {
            return;
        }
        match event.keystroke.key.as_ref() {
            "up" => {
                cx.stop_propagation();
                self.selected = (self.selected + count - 1) % count;
                cx.notify();
            }
            "down" => {
                cx.stop_propagation();
                self.selected = (self.selected + 1) % count;
                cx.notify();
            }
            "enter" => {
                cx.stop_propagation();
                if let Some(bookmark) = self.bookmarks().get(self.selected) {
                    cx.emit(BookmarksEvent::OpenBookmark { path: bookmark.path.clone(), line: bookmark.line });
                }
            }
            _ => {}
        }
    }

    fn row(&self, idx: usize, bookmark: &Bookmark, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = self.theme.typography();
        let spacing = IslandsTheme::SPACING;
        let active = idx == self.selected;
        let detail = Self::row_detail(&bookmark.path, bookmark.line);
        let label = super::bookmark_label(bookmark).to_owned();
        let row_idx = idx;
        let path = bookmark.path.clone();
        let line = bookmark.line;
        div()
            .id(SharedString::from(format!("bookmark-row-{idx}")))
            .role(Role::ListItem)
            .aria_label(format!("{label} {detail}"))
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.row))
            .when(active, |s| s.bg(theme.palette.bg_tab_selected))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = row_idx;
                cx.emit(BookmarksEvent::OpenBookmark { path: path.clone(), line });
            }))
            .child(
                Label::new(label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() }),
            )
            .child(
                div().flex_1().min_w_0().overflow_hidden().child(
                    Label::new(detail)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            )
            .into_any_element()
    }
}

impl Render for BookmarksToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = theme.typography();
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let bookmarks = self.bookmarks();
        self.selected = self.selected.min(bookmarks.len().saturating_sub(1));
        let rows: Vec<_> = bookmarks.iter().enumerate().map(|(idx, b)| self.row(idx, b, cx)).collect();
        div()
            .id("bookmarks-tool-window")
            .role(Role::Group)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            .child(
                div()
                    .id("bookmarks-header")
                    .flex()
                    .flex_none()
                    .items_center()
                    .px(px(spacing.two))
                    .h(px(28.0))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(tx.tx("Bookmarks", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.ink()),
                    ),
            )
            .child(
                div()
                    .id("bookmarks-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .py(px(spacing.one))
                    .when(bookmarks.is_empty(), |list| {
                        list.child(
                            div().id("bookmarks-empty").px(px(spacing.two)).child(
                                Label::new(tx.tx("No bookmarks", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink_faint()),
                            ),
                        )
                    })
                    .children(rows),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_detail_is_file_name_and_1based_line() {
        assert_eq!(BookmarksToolWindow::row_detail(&PathBuf::from("src/main.rs"), 4), "main.rs:5");
        assert_eq!(BookmarksToolWindow::row_detail(&PathBuf::from("a.rs"), 0), "a.rs:1");
    }
}
