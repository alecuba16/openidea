//! The Bookmarks tool window (search/index.ts:260-269, BookmarksView.tsx):
//! the sorted bookmark list, one row per bookmark (label + file:line), a
//! row click jumps to the bookmark. The store is the shell's shared list;
//! the window re-reads it every render and the shell notifies it after
//! every toggle.

use super::{Bookmark, BookmarkList};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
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
/// (BookmarkPopup's openLocation, 0-based line) and the list management
/// rows (BookmarksView.tsx listMenu:275-285 + moveMenu:333, the names
/// resolve through the shell's prompt).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookmarksEvent {
    OpenBookmark {
        path: PathBuf,
        line: u32,
    },
    /// New List…: the shell asks for the name and creates it
    /// (store.ts createList).
    NewList,
    /// Rename List… on `id`.
    RenameList {
        id: String,
    },
    /// Delete List on `id` (its bookmarks go with it, store.ts deleteList).
    DeleteList {
        id: String,
    },
    /// Move to Another List: the selected row moves to `to`.
    MoveBookmark {
        path: PathBuf,
        line: u32,
        to: String,
    },
}

impl EventEmitter<BookmarksEvent> for BookmarksToolWindow {}

/// The Bookmarks tool window: the shared list's rows.
pub struct BookmarksToolWindow {
    theme: IslandsTheme,
    /// The shell's shared bookmark list (the pane toggles it, the picker
    /// reads it).
    store: Arc<Mutex<Vec<Bookmark>>>,
    /// The shell's shared named lists (store.ts lists).
    lists: Arc<Mutex<Vec<BookmarkList>>>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    selected: usize,
}

impl BookmarksToolWindow {
    pub fn new(
        store: Arc<Mutex<Vec<Bookmark>>>,
        lists: Arc<Mutex<Vec<BookmarkList>>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            store,
            lists,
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

    /// The named lists snapshot (store.ts lists; the store's empty start
    /// reads as the implicit default list).
    pub fn lists(&self) -> Vec<BookmarkList> {
        self.lists
            .lock()
            .map(|lists| {
                let lists = lists.clone();
                if lists.is_empty() {
                    vec![BookmarkList { id: super::DEFAULT_LIST_ID.into(), name: "Bookmarks".into() }]
                } else {
                    lists
                }
            })
            .unwrap_or_default()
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

    fn row(
        &self,
        idx: usize,
        bookmark: &Bookmark,
        lists: &[BookmarkList],
        cx: &Context<Self>,
    ) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = self.theme.typography();
        let spacing = IslandsTheme::SPACING;
        let active = idx == self.selected;
        let detail = Self::row_detail(&bookmark.path, bookmark.line);
        let label = super::bookmark_label(bookmark).to_owned();
        let row_idx = idx;
        let path = bookmark.path.clone();
        let line = bookmark.line;
        let list_of_row = bookmark.list.clone();
        // The context menu closure owns its copies (the row rebuilds each
        // render, the borrow must not escape into it).
        let menu_lists = lists.to_vec();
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
            .on_click({
                let path = path.clone();
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.selected = row_idx;
                    cx.emit(BookmarksEvent::OpenBookmark { path: path.clone(), line });
                })
            })
            // The row's context menu: Move to Another List
            // (BookmarksView.tsx:333's moveMenu) plus the target list's
            // own rows.
            .context_menu({
                let weak = cx.entity().downgrade();
                move |menu, _window, cx| {
                    let tx = i18n::text_catalogs(cx);
                    let move_label = tx.tx("Move to Another List", &[]);
                    let new_list = tx.tx("New List…", &[]);
                    let rename_list = tx.tx("Rename List…", &[]);
                    let delete_list = tx.tx("Delete List", &[]);
                    let others: Vec<(String, String)> = menu_lists
                        .iter()
                        .filter(|l| l.id != list_of_row)
                        .map(|l| (l.id.clone(), l.name.clone()))
                        .collect();
                    let current = menu_lists.iter().find(|l| l.id == list_of_row);
                    let mut menu = menu.item(PopupMenuItem::new(move_label).disabled(others.is_empty()));
                    for (id, name) in others {
                        let weak = weak.clone();
                        let path = path.clone();
                        menu = menu.item(PopupMenuItem::new(SharedString::from(name)).on_click(move |_, _, cx| {
                            weak.update(cx, |_, cx| {
                                cx.emit(BookmarksEvent::MoveBookmark { path: path.clone(), line, to: id.clone() });
                            })
                            .ok();
                        }));
                    }
                    // New List… on the move path: the shell asks the name
                    // and moves the row into the fresh list.
                    let weak_new = weak.clone();
                    menu = menu.item(PopupMenuItem::new(new_list).on_click(move |_, _, cx| {
                        weak_new
                            .update(cx, |_, cx| {
                                cx.emit(BookmarksEvent::NewList);
                            })
                            .ok();
                    }));
                    if let Some(current) = current {
                        let rename_id = current.id.clone();
                        let delete_id = current.id.clone();
                        let weak_rename = weak.clone();
                        let weak_delete = weak.clone();
                        menu = menu
                            .separator()
                            .item(PopupMenuItem::new(rename_list).on_click(move |_, _, cx| {
                                weak_rename
                                    .update(cx, |_, cx| {
                                        cx.emit(BookmarksEvent::RenameList { id: rename_id.clone() });
                                    })
                                    .ok();
                            }))
                            .item(PopupMenuItem::new(delete_list).danger().on_click(move |_, _, cx| {
                                weak_delete
                                    .update(cx, |_, cx| {
                                        cx.emit(BookmarksEvent::DeleteList { id: delete_id.clone() });
                                    })
                                    .ok();
                            }));
                    }
                    menu
                }
            })
            .when_some(bookmark.mnemonic.clone(), |el, mnemonic| {
                // markRow :352-354: the mnemonic shows in place of the
                // bookmark icon.
                el.child(
                    Label::new(mnemonic)
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.accent()),
                )
            })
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
        let new_list_label = tx.tx("New List…", &[]);
        let bookmarks = self.bookmarks();
        let lists = self.lists();
        self.selected = self.selected.min(bookmarks.len().saturating_sub(1));
        let rows: Vec<_> = bookmarks.iter().enumerate().map(|(idx, b)| self.row(idx, b, &lists, cx)).collect();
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
                    .justify_between()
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
                    )
                    // New List… (BookmarksView.tsx:276, the tree header's
                    // plus): the shell asks the name.
                    .child(
                        div()
                            .id("bookmarks-new-list")
                            .role(Role::Button)
                            .tab_index(0)
                            .cursor_pointer()
                            .rounded(px(IslandsTheme::RADIUS.row))
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                            .child(
                                Label::new(new_list_label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(BookmarksEvent::NewList);
                            })),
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
