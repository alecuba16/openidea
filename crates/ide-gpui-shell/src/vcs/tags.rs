//! Git Tags (round-2): the Tag dialog (operations.tsx TagDialog) over
//! `vcs_create_tag` / `vcs_tags`, Tag › Delete with the DeletedTag undo
//! receipt (branchOps.ts deleteTag) over `vcs_delete_tag` /
//! `vcs_restore_tag`, Push Tag and Merge Tag routed through the remote
//! and merge overlays' op paths. The shell has no tag-rows surface yet
//! (the log lane owns commit rows), so this is the center overlay the
//! Stashes popup uses: tag list on top, the open form below.

use crate::theme::IslandsTheme;
use gpui_kit::component::Sizable;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{App, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

/// The overlay's geometry, the Stashes popup's (no anchor coordinates on
/// the shell's VCS surfaces yet, so it centres the same way).
pub const PANEL_WIDTH: f32 = 460.0;
/// The list's minimum footprint and the dialog's height.
const MIN_LIST_ROWS: f32 = 4.0;
const PANEL_MAX_HEIGHT: f32 = 460.0;
const ROW_HEIGHT: f32 = 28.0;

/// What the overlay is showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagView {
    /// The tag rows over `vcs_tags`.
    List,
    /// The Tag dialog (TagDialog): name, force, commit, message.
    Create,
}

/// The undo receipt while the deleted tag's Restore is offered (the TS
/// notification's action, which the shell notification surface cannot
/// carry — the branches popup's UndoOffer precedent).
#[derive(Clone, Debug)]
pub struct TagUndo {
    pub deleted: ide_vcs::DeletedTag,
    /// The remotes configured when the tag was deleted: the Delete on
    /// Remote(s) action rides the receipt.
    pub remotes: Vec<String>,
}

/// What the overlay tells the shell when an op finishes.
#[derive(Clone, Debug)]
pub enum TagEvent {
    /// A tag was created/deleted/restored: the VCS surfaces refresh.
    Changed,
    /// A plain info notification.
    Note {
        title: String,
        body: Option<String>,
    },
    /// An op failed on the host.
    Failed {
        message: String,
    },
    Closed,
}

impl EventEmitter<TagEvent> for TagsOverlay {}

pub struct TagsOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    /// The rows over `vcs_tags` (TagDialog's existing list).
    rows: Vec<String>,
    selected: usize,
    view: TagView,
    /// The Tag dialog's fields.
    name_input: gpui_kit::gpui::Entity<InputState>,
    commit_input: gpui_kit::gpui::Entity<InputState>,
    message_input: gpui_kit::gpui::Entity<InputState>,
    force: bool,
    /// The undo row while a deleted tag's Restore is pending.
    undo: Option<TagUndo>,
    /// The host task while any tag op runs, so it is not dropped.
    _op: Option<Task<()>>,
    /// The list load task.
    _load: Option<Task<()>>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
}

impl TagsOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let name_input = cx.new(|cx| InputState::new(window, cx));
        let commit_input = cx.new(|cx| InputState::new(window, cx).placeholder(SharedString::from("HEAD")));
        let message_input = cx.new(|cx| InputState::new(window, cx));
        let focus_handle = cx.focus_handle();
        let mut this = Self {
            theme,
            host,
            rows: Vec::new(),
            selected: 0,
            view: TagView::List,
            name_input,
            commit_input,
            message_input,
            force: false,
            undo: None,
            _op: None,
            _load: None,
            focus_handle,
            scroll_handle: ScrollHandle::new(),
        };
        this.refresh(cx);
        this
    }

    /// Reloads the rows (`vcs_tags`, TagDialog's existing effect).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let tags = ide_host::ops::vcs::vcs_tags(&host, WindowRegistry::MAIN, None).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.rows = tags.unwrap_or_default();
                if this.selected >= this.rows.len() {
                    this.selected = this.rows.len().saturating_sub(1);
                }
                cx.notify();
            });
        }));
    }

    /// The Tag dialog (Git › New Tag…): name, Force, Commit, Message.
    pub fn open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = TagView::Create;
        self.force = false;
        for input in [&self.name_input, &self.commit_input, &self.message_input] {
            input.update(cx, |state, cx| state.set_value(String::new(), window, cx));
        }
        self.name_input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// The Tag dialog's submit (Create Tag): `vcs_create_tag` with the
    /// fields, then a refresh and the Created tag note.
    pub fn submit_create(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().trim().to_string();
        let commit = {
            let value = self.commit_input.read(cx).value().trim().to_string();
            if value.is_empty() { "HEAD".to_string() } else { value }
        };
        let message = {
            let value = self.message_input.read(cx).value().trim().to_string();
            (!value.is_empty()).then_some(value)
        };
        let existing = &self.rows;
        if let Some(error) = validate_tag_name(&name, self.force, existing) {
            cx.emit(TagEvent::Failed { message: error.params_text(cx) });
            return;
        }
        let force = self.force;
        self.view = TagView::List;
        let host = self.host.clone();
        let tag = name;
        self._op = Some(cx.spawn(async move |this, cx| {
            let created = ide_host::ops::vcs::vcs_create_tag(
                &host,
                WindowRegistry::MAIN,
                None,
                tag.clone(),
                commit,
                message,
                force,
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| match created {
                Ok(()) => {
                    this.refresh(cx);
                    let title = i18n::text_catalogs(cx).tx("Created tag {tag}", &[("tag", &tag)]);
                    cx.emit(TagEvent::Note { title, body: None });
                    cx.emit(TagEvent::Changed);
                }
                Err(e) => {
                    cx.emit(TagEvent::Failed { message: e.message });
                }
            });
        }));
        cx.notify();
    }

    /// Tag › Delete (branchOps.ts deleteTag): `vcs_delete_tag`, then the
    /// DeletedTag receipt is offered as Restore (and Delete on Remote(s)
    /// when remotes exist).
    pub fn delete_selected(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.rows.get(self.selected).cloned() else { return };
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let deleted = ide_host::ops::vcs::vcs_delete_tag(&host, WindowRegistry::MAIN, None, name.clone()).await;
            let remotes = ide_host::ops::vcs::vcs_remotes(&host, WindowRegistry::MAIN, None)
                .await
                .map(|remotes| remotes.into_iter().map(|r| r.name).collect())
                .unwrap_or_default();
            let _ = this.update(cx, |this: &mut Self, cx| match deleted {
                Ok(deleted) => {
                    this.refresh(cx);
                    this.undo = Some(TagUndo { deleted, remotes });
                    let title = i18n::text_catalogs(cx).tx("Deleted tag {name}", &[("name", &name)]);
                    cx.emit(TagEvent::Note { title, body: None });
                    cx.emit(TagEvent::Changed);
                }
                Err(e) => {
                    cx.emit(TagEvent::Failed { message: e.message });
                }
            });
        }));
        cx.notify();
    }

    /// The undo row's Restore (deleteTag's notification action):
    /// `vcs_restore_tag` with the receipt.
    pub fn restore_undo(&mut self, cx: &mut Context<Self>) {
        let Some(undo) = self.undo.take() else { return };
        let name = undo.deleted.name.clone();
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let restored = ide_host::ops::vcs::vcs_restore_tag(&host, WindowRegistry::MAIN, None, undo.deleted).await;
            let _ = this.update(cx, |this: &mut Self, cx| match restored {
                Ok(()) => {
                    this.refresh(cx);
                    let title = i18n::text_catalogs(cx).tx("Restored tag {name}", &[("name", &name)]);
                    cx.emit(TagEvent::Note { title, body: None });
                    cx.emit(TagEvent::Changed);
                }
                Err(e) => {
                    cx.emit(TagEvent::Failed { message: e.message });
                }
            });
        }));
        cx.notify();
    }

    /// The undo row's Delete on Remote(s) (runRemote deleteTagOnRemotes
    /// over the remote overlay's channel): the receipt holds the tag's
    /// target, so the remote op runs fire-and-forget through
    /// `vcs_remote` and the undo row clears.
    pub fn delete_on_remotes(&mut self, cx: &mut Context<Self>) {
        let Some(undo) = self.undo.clone() else { return };
        let remotes = undo.remotes.clone();
        if remotes.is_empty() {
            return;
        }
        let name = undo.deleted.name.clone();
        self.undo = None;
        let host = self.host.clone();
        let request = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request);
        let queue = remote_output_queue(&stream);
        let channel = stream.ops_channel::<String>();
        let op = ide_host::ops::vcs::RemoteOp::DeleteTagOnRemotes { deleted: undo.deleted };
        self._op = Some(cx.spawn(async move |this, cx| {
            let result =
                ide_host::ops::vcs::vcs_remote(&host, WindowRegistry::MAIN, None, request, op, channel, None).await;
            let _ = queue.take();
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.refresh(cx);
                let title = match result {
                    Ok(_) => i18n::text_catalogs(cx).tx("Deleted tag {name}", &[("name", &name)]),
                    Err(e) => e.message,
                };
                cx.emit(TagEvent::Note { title, body: None });
            });
        }));
        cx.notify();
    }

    /// Push Tag (branchOps.ts pushTag: runRemote pushTag over the
    /// remote op machinery): the tag goes to `remote` through the same
    /// `vcs_remote` channel, never a new push path.
    pub fn push_tag(&mut self, tag: &str, remote: &str, cx: &mut Context<Self>) {
        let tag = tag.to_string();
        let remote_name = remote.to_string();
        let title = format!("{tag} \u{2192} {remote_name}");
        let host = self.host.clone();
        let request = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request);
        let queue = remote_output_queue(&stream);
        let channel = stream.ops_channel::<String>();
        let op = ide_host::ops::vcs::RemoteOp::PushTag { tag: tag.clone(), remote: remote_name };
        self._op = Some(cx.spawn(async move |this, cx| {
            let result =
                ide_host::ops::vcs::vcs_remote(&host, WindowRegistry::MAIN, None, request, op, channel, None).await;
            let _ = queue.take();
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.refresh(cx);
                let note = match result {
                    Ok(_) => title,
                    Err(e) => e.message,
                };
                cx.emit(TagEvent::Note { title: note, body: None });
            });
        }));
        cx.notify();
    }

    /// Merge Tag (actions.tsx vcs.mergeTag: mergeIntoCurrent over
    /// refs/tags/{tag}): the tag merges into the current branch through
    /// `vcs_merge`, the merge overlay's own op.
    pub fn merge_tag(&mut self, tag: &str, cx: &mut Context<Self>) {
        if self._op.is_some() {
            let message = i18n::text_catalogs(cx).tx("Another operation is in progress", &[]);
            cx.emit(TagEvent::Failed { message });
            return;
        }
        let host = self.host.clone();
        let reference = format!("refs/tags/{tag}");
        let label = tag.to_string();
        let current = "HEAD".to_string();
        self._op = Some(cx.spawn(async move |this, cx| {
            let merged =
                ide_host::ops::vcs::vcs_merge(&host, WindowRegistry::MAIN, None, reference.clone(), None, false).await;
            let _ = this.update(cx, |_this: &mut Self, cx| match merged {
                Ok(ide_vcs::MergeOutcome::Done) => {
                    let title = i18n::text_catalogs(cx).tx(
                        "Merged {branch} into {current}",
                        &[("branch", label.as_str()), ("current", current.as_str())],
                    );
                    cx.emit(TagEvent::Note { title, body: None });
                    cx.emit(TagEvent::Changed);
                }
                Ok(ide_vcs::MergeOutcome::AlreadyUpToDate) => {
                    let title = i18n::text_catalogs(cx).tx("Already up to date", &[]);
                    cx.emit(TagEvent::Note { title, body: None });
                }
                Ok(_) => {
                    let title = i18n::text_catalogs(cx).tx(
                        "Merge {branch} into {current}",
                        &[("branch", label.as_str()), ("current", current.as_str())],
                    );
                    cx.emit(TagEvent::Failed { message: title });
                }
                Err(e) => {
                    cx.emit(TagEvent::Failed { message: e.message });
                }
            });
        }));
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            if self.view != TagView::List {
                self.view = TagView::List;
                cx.notify();
            } else {
                cx.emit(TagEvent::Closed);
            }
            return;
        }
        let len = if self.view == TagView::List { self.rows.len() } else { return };
        match event.keystroke.key.as_ref() {
            "enter" => {
                cx.stop_propagation();
                match self.view {
                    TagView::List => self.activate_row(window, cx),
                    TagView::Create => self.submit_create(window, cx),
                }
            }
            "up" => {
                cx.stop_propagation();
                if len > 0 {
                    self.selected = (self.selected + len - 1) % len;
                    cx.notify();
                }
            }
            "down" => {
                cx.stop_propagation();
                if len > 0 {
                    self.selected = (self.selected + 1) % len;
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// A list row's activation: Enter deletes the tag the reference's
    /// tag-menu does from a row (the list row is the shell's tag row).
    fn activate_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_selected(window, cx);
    }

    // ---- uitest seams ----

    /// The visible rows (the uitest row assert).
    pub fn visible_rows(&self) -> &[String] {
        &self.rows
    }

    /// The open view: 1 list, 2 create.
    pub fn view_kind(&self) -> u8 {
        match self.view {
            TagView::List => 1,
            TagView::Create => 2,
        }
    }

    /// The pending undo's tag name.
    pub fn undo_pending(&self) -> Option<&str> {
        self.undo.as_ref().map(|undo| undo.deleted.name.as_str())
    }

    pub fn uitest_open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_create(window, cx);
    }

    pub fn uitest_set_name(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.name_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_set_commit(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_set_message(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.message_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_toggle_force(&mut self, cx: &mut Context<Self>) {
        self.force = !self.force;
        cx.notify();
    }

    pub fn uitest_submit_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit_create(window, cx);
    }

    pub fn uitest_select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.rows.len() {
            self.selected = index;
            cx.notify();
        }
    }

    pub fn uitest_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_selected(window, cx);
    }

    pub fn uitest_restore(&mut self, cx: &mut Context<Self>) {
        self.restore_undo(cx);
    }

    pub fn uitest_delete_on_remotes(&mut self, cx: &mut Context<Self>) {
        self.delete_on_remotes(cx);
    }

    fn list_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let has_rows = !self.rows.is_empty();
        let rows: Vec<_> = self.rows.iter().enumerate().map(|(i, _)| self.row(i, cx)).collect();
        let empty = if has_rows { String::new() } else { tx.tx("No tags", &[]) };
        let toolbar_button = |id: &'static str, label: String, disabled: bool| {
            let theme = theme.clone();
            let typography = IslandsTheme::TYPOGRAPHY;
            div()
                .id(id)
                .role(Role::Button)
                .tab_index(0)
                .aria_label(label.clone())
                .h(px(ROW_HEIGHT))
                .flex()
                .items_center()
                .px(px(spacing.one))
                .rounded(px(IslandsTheme::RADIUS.small))
                .when(disabled, |s| s.opacity(0.4))
                .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                .child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
        };
        div()
            .id("tag-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(spacing.one_half))
            .gap(px(spacing.one))
            .child(
                div()
                    .id("tag-toolbar")
                    .role(Role::Toolbar)
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(toolbar_button("tag-toolbar-create", tx.tx("New Tag…", &[]), false).on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.open_create(window, cx);
                        },
                    )))
                    .child(toolbar_button("tag-toolbar-delete", tx.tx("Delete Tag", &[]), !has_rows).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.delete_selected(window, cx);
                        }),
                    )),
            )
            .child(
                div()
                    .id("tag-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .when(!has_rows, |list| {
                        list.child(
                            div().id("tag-rows-empty").px(px(spacing.two)).py(px(spacing.one)).child(
                                Label::new(empty)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            ),
                        )
                    })
                    .children(rows)
                    .child(
                        div().id("tag-rows-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll_handle)
                                .id("tag-scrollbar-thumb")
                                .styles(|styles| {
                                    styles
                                        .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                        .thumb(|thumb| {
                                            thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb)
                                        })
                                        .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                })
                                .viewport_from_layout(),
                        ),
                    ),
            )
            .when_some(self.undo.clone(), |list, undo| {
                let theme = theme.clone();
                let typography = IslandsTheme::TYPOGRAPHY;
                let remotes = undo.remotes.clone();
                let multi = remotes.len() > 1;
                list.child(
                    div()
                        .id("tag-undo")
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(spacing.one))
                        .p(px(spacing.one_half))
                        .border_t_1()
                        .border_color(theme.hairline())
                        .child(
                            Label::new(
                                i18n::text_catalogs(cx).tx("Deleted tag {name}", &[("name", &undo.deleted.name)]),
                            )
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("tag-undo-restore")
                                .role(Role::Button)
                                .tab_index(0)
                                .aria_label(i18n::text_catalogs(cx).tx("Restore", &[]))
                                .h(px(ROW_HEIGHT))
                                .flex()
                                .items_center()
                                .px(px(spacing.one))
                                .rounded(px(IslandsTheme::RADIUS.small))
                                .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.restore_undo(cx);
                                }))
                                .child(
                                    Label::new(i18n::text_catalogs(cx).tx("Restore", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink()),
                                ),
                        )
                        .when(!remotes.is_empty(), |row| {
                            row.child(
                                div()
                                    .id("tag-undo-delete-remote")
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .aria_label(
                                        i18n::text_catalogs(cx)
                                            .tx(if multi { "Delete on Remotes" } else { "Delete on Remote" }, &[]),
                                    )
                                    .h(px(ROW_HEIGHT))
                                    .flex()
                                    .items_center()
                                    .px(px(spacing.one))
                                    .rounded(px(IslandsTheme::RADIUS.small))
                                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.delete_on_remotes(cx);
                                    }))
                                    .child(
                                        Label::new(
                                            i18n::text_catalogs(cx)
                                                .tx(if multi { "Delete on Remotes" } else { "Delete on Remote" }, &[]),
                                        )
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary()),
                                    ),
                            )
                        }),
                )
            })
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let active = index == self.selected;
        let name = self.rows[index].clone();
        div()
            .id(SharedString::from(format!("tag-row-{index}")))
            .role(Role::ListItem)
            .aria_label(name.clone())
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .when(active, |s| s.bg(theme.palette.bg_tab_selected))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = index;
                cx.notify();
            }))
            .child(
                Label::new(name)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() }),
            )
            .into_any_element()
    }

    /// The Tag dialog's form (TagDialog): Tag name, Force, Commit, Message.
    fn create_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let name = self.name_input.clone();
        let commit = self.commit_input.clone();
        let message = self.message_input.clone();
        let force = self.force;
        let error = {
            let value = self.name_input.read(cx).value().to_string();
            validate_tag_name(value.trim(), force, &self.rows)
        };
        let error_text = error.as_ref().map(|error| error.params_text(cx));
        div()
            .id("tag-create-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                Label::new(tx.tx("Tag name:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&name).h(px(28.)).w_full().aria_label(tx.tx("Tag name:", &[])))
            .child(
                div()
                    .id("tag-create-force")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one_half))
                    .child(
                        Checkbox::new(SharedString::from("tag-force"))
                            .checked(force)
                            .accessibility_label(tx.tx("Force", &[]))
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.force = *on;
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(tx.tx("Force", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            .child(
                Label::new(tx.tx("Commit:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&commit).h(px(28.)).w_full().aria_label(tx.tx("Commit:", &[])))
            .child(
                Label::new(tx.tx("Message:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&message).h(px(28.)).w_full().aria_label(tx.tx("Message:", &[])))
            .when_some(error_text, |form, error_text| {
                form.child(
                    div().id("tag-create-error").child(
                        Label::new(error_text)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    ),
                )
            })
            .child(
                div()
                    .id("tag-create-footer")
                    .flex()
                    .flex_none()
                    .justify_end()
                    .gap(px(spacing.one))
                    .p(px(spacing.one_half))
                    .child(
                        div()
                            .id("tag-create-submit")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Create Tag", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(error.is_some(), |s| s.opacity(0.4))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.submit_create(window, cx);
                            }))
                            .child(
                                Label::new(tx.tx("Create Tag", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("tag-create-cancel")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Cancel", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.view = TagView::List;
                                cx.notify();
                            }))
                            .child(
                                Label::new(tx.tx("Cancel", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
    }
}

impl Render for TagsOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - PANEL_WIDTH) / 2.0).max(0.0);
        let list_h =
            (self.rows.len() as f32 * ROW_HEIGHT + 64.0).clamp(MIN_LIST_ROWS * ROW_HEIGHT + 64.0, PANEL_MAX_HEIGHT);
        let view = self.view.clone();
        let height = match view {
            TagView::List => list_h,
            TagView::Create => 300.0,
        };
        let body = match view {
            TagView::List => self.list_view(cx).into_any_element(),
            TagView::Create => self.create_view(cx).into_any_element(),
        };
        let tx = i18n::text_catalogs(cx);
        let title = match view {
            TagView::List => tx.tx("Tags", &[]),
            TagView::Create => tx.tx("Tag", &[]),
        };
        div()
            .id("tags-overlay")
            .aria_label(tx.tx("Tags", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(TagEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("tags-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("tags-panel")
                        .w(px(PANEL_WIDTH))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .bg(theme.palette.bg_popup)
                        .border_1()
                        .border_color(theme.hairline())
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .overflow_hidden()
                        .shadow_lg()
                        .child(
                            div()
                                .id("tags-header")
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_between()
                                .px(px(spacing.two))
                                .h(px(32.0))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(
                                    Label::new(title)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme.ink()),
                                ),
                        )
                        .child(div().id("tags-body").flex_1().min_h_0().flex().flex_col().child(body)),
                ),
            )
    }
}

/// The tag-name rules (operations.tsx validateTagName): the charset
/// git refuses, the empty name, the existing-tag duplicate (Force
/// overwrites, so it is not an error then).
pub fn validate_tag_name(name: &str, force: bool, existing: &[String]) -> Option<TagNameError> {
    let n = name.trim();
    if n.is_empty() {
        return Some(TagNameError::Empty);
    }
    let invalid = n.chars().any(|c| c.is_control() || matches!(c, ' ' | '~' | '^' | '?' | ':' | '*' | '[' | '\\'))
        || n.starts_with('-')
        || n.ends_with('.')
        || n.ends_with('/')
        || n.ends_with(".lock")
        || n.contains("..")
        || n.contains("//")
        || n.contains("@{")
        || n == "@";
    if invalid {
        return Some(TagNameError::Invalid);
    }
    if !force && existing.iter().any(|e| e == n) {
        return Some(TagNameError::Exists { name: n.to_string() });
    }
    None
}

/// validateTagName's error kinds (the tx strings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagNameError {
    Empty,
    Invalid,
    Exists { name: String },
}

impl TagNameError {
    /// The catalog key + params for the error text.
    pub fn parts(&self) -> (&'static str, Vec<(&'static str, String)>) {
        match self {
            TagNameError::Empty => ("Tag name must not be empty", Vec::new()),
            TagNameError::Invalid => ("Invalid tag name", Vec::new()),
            TagNameError::Exists { name } => ("Tag '{name}' already exists", vec![("name", name.clone())]),
        }
    }

    pub fn params_text(&self, cx: &App) -> String {
        let (key, params) = self.parts();
        let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
        i18n::text_catalogs(cx).tx(key, &borrowed)
    }
}

/// The delete-on-remotes output queue: the remote channel pushes lines
/// here from the host runtime (remote.rs's OutputQueue is private, so a
/// minimal queue of the same shape).
#[derive(Default)]
struct RemoteOutputQueue {
    lines: std::sync::Mutex<Vec<String>>,
}

impl RemoteOutputQueue {
    fn push(&self, line: String) {
        self.lines.lock().unwrap().push(line);
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.lines.lock().unwrap())
    }
}

/// The streaming channel for the delete-on-remotes op: the stream's
/// handler queues every line (the op's own output is not surfaced in this
/// overlay, the notification carries the result).
fn remote_output_queue(stream: &ipc::Stream) -> Arc<RemoteOutputQueue> {
    let queue = Arc::new(RemoteOutputQueue::default());
    let push = queue.clone();
    let _subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
        if let Ok(line) = serde_json::from_value::<String>(value.clone()) {
            push.push(line);
        }
    }));
    queue
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_tag_name_follows_the_ts_rules() {
        assert_eq!(validate_tag_name("", false, &[]), Some(TagNameError::Empty));
        assert_eq!(validate_tag_name("  ", false, &[]), Some(TagNameError::Empty));
        assert_eq!(validate_tag_name("v1.0", false, &[]), None);
        assert_eq!(validate_tag_name("has space", false, &[]), Some(TagNameError::Invalid));
        assert_eq!(validate_tag_name("-bad", false, &[]), Some(TagNameError::Invalid));
        assert_eq!(validate_tag_name("bad.", false, &[]), Some(TagNameError::Invalid));
        assert_eq!(validate_tag_name("a..b", false, &[]), Some(TagNameError::Invalid));
        assert_eq!(validate_tag_name("@", false, &[]), Some(TagNameError::Invalid));
        assert_eq!(
            validate_tag_name("v1.0", false, ["v1.0".to_string()].as_slice()),
            Some(TagNameError::Exists { name: "v1.0".to_string() })
        );
        assert_eq!(validate_tag_name("v1.0", true, ["v1.0".to_string()].as_slice()), None);
    }

    /// The full tag cycle through the real host: create, list, delete
    /// (the receipt), restore, list again.
    #[test]
    fn tag_create_list_delete_restore_through_the_host() {
        let (_base, root) = crate::vcs::tests::temp_repo();
        let host = crate::vcs::tests::open_host(&root);
        let inner = host.host().clone();
        let runtime = host.runtime().clone();
        let repo = root.clone();
        runtime
            .block_on(async move {
                ide_host::ops::vcs::vcs_create_tag(
                    &inner,
                    "main",
                    Some(repo),
                    "v1.0".to_string(),
                    "HEAD".to_string(),
                    None,
                    false,
                )
                .await
            })
            .unwrap();
        let tags = host.runtime().block_on(ide_host::ops::vcs::vcs_tags(host.host(), "main", None)).unwrap();
        assert_eq!(tags, ["v1.0".to_string()]);
        let deleted = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_delete_tag(host.host(), "main", None, "v1.0".to_string()))
            .unwrap();
        assert_eq!(deleted.name, "v1.0");
        let tags = host.runtime().block_on(ide_host::ops::vcs::vcs_tags(host.host(), "main", None)).unwrap();
        assert!(tags.is_empty());
        host.runtime().block_on(ide_host::ops::vcs::vcs_restore_tag(host.host(), "main", None, deleted)).unwrap();
        let tags = host.runtime().block_on(ide_host::ops::vcs::vcs_tags(host.host(), "main", None)).unwrap();
        assert_eq!(tags, ["v1.0".to_string()]);
    }
}
