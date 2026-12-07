//! Git Remotes (round-2): the Manage Remotes overlay (gitMenuDialogs'
//! RemotesDialog + RemotesList): the rows over `vcs_remotes` with the
//! Add/Edit/Remove toolbar, the remote form (RemoteEditDialog with
//! validateRemoteName) over `vcs_edit_remote` (Add/Edit/Remove), and
//! `vcs.defineRemote` as the overlay opening straight into the add form.

use crate::theme::IslandsTheme;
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
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

pub const PANEL_WIDTH: f32 = 460.0;
const MIN_LIST_ROWS: f32 = 4.0;
const PANEL_MAX_HEIGHT: f32 = 400.0;
const ROW_HEIGHT: f32 = 28.0;

/// What the overlay is showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemotesView {
    /// The remote rows (RemotesList).
    List,
    /// The Add/Edit form (RemoteEditDialog). `Some` = editing that
    /// remote (its name/URL pre-filled, its name excluded from the
    /// existing set).
    Edit(Option<ide_vcs::Remote>),
    /// The Remove danger confirm for the selected remote.
    ConfirmRemove(String),
}

#[derive(Clone, Debug)]
pub enum RemotesEvent {
    /// A remote changed: the VCS surfaces refresh.
    Changed,
    Note {
        title: String,
        body: Option<String>,
    },
    Failed {
        message: String,
    },
    Closed,
}

impl EventEmitter<RemotesEvent> for RemotesOverlay {}

pub struct RemotesOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    rows: Vec<ide_vcs::Remote>,
    selected: usize,
    view: RemotesView,
    name_input: gpui_kit::gpui::Entity<InputState>,
    url_input: gpui_kit::gpui::Entity<InputState>,
    /// The host task while a remote edit runs.
    _op: Option<Task<()>>,
    _load: Option<Task<()>>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
}

impl RemotesOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            host,
            rows: Vec::new(),
            selected: 0,
            view: RemotesView::List,
            name_input: cx.new(|cx| InputState::new(window, cx)),
            url_input: cx.new(|cx| InputState::new(window, cx)),
            _op: None,
            _load: None,
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
        }
    }

    /// Reloads the rows (`vcs_remotes`).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let remotes = ide_host::ops::vcs::vcs_remotes(&host, WindowRegistry::MAIN, None).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.rows = remotes.unwrap_or_default();
                if this.selected >= this.rows.len() {
                    this.selected = this.rows.len().saturating_sub(1);
                }
                cx.notify();
            });
        }));
    }

    /// `vcs.manageRemotes`: the overlay with the rows loaded.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.view = RemotesView::List;
        self.refresh(cx);
    }

    /// `vcs.defineRemote`: straight into the add form (showDefineRemote).
    pub fn open_define(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh(cx);
        self.open_form(None, window, cx);
    }

    /// The Add/Edit form (RemoteEditDialog): name defaults to "origin"
    /// when free (the dialog's default), URL to the remote's.
    pub fn open_form(&mut self, remote: Option<ide_vcs::Remote>, window: &mut Window, cx: &mut Context<Self>) {
        let default_name =
            if remote.is_none() && !self.rows.iter().any(|r| r.name == "origin") { "origin" } else { "" };
        let name = remote.as_ref().map(|r| r.name.as_str()).unwrap_or(default_name);
        let url = remote.as_ref().map(|r| r.url.as_str()).unwrap_or("");
        self.name_input.update(cx, |state, cx| state.set_value(name.to_string(), window, cx));
        self.url_input.update(cx, |state, cx| state.set_value(url.to_string(), window, cx));
        self.view = RemotesView::Edit(remote);
        self.name_input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// The form's submit (OK): `vcs_edit_remote` Add or Edit.
    pub fn submit_form(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().trim().to_string();
        let url = self.url_input.read(cx).value().trim().to_string();
        let editing = match self.view.clone() {
            RemotesView::Edit(remote) => remote,
            _ => return,
        };
        let existing: Vec<&str> = self
            .rows
            .iter()
            .map(|r| r.name.as_str())
            .filter(|n| editing.as_ref().map(|r| r.name.as_str()) != Some(*n))
            .collect();
        if let Some(error) = validate_remote_name(&name, &existing) {
            let message = error.text(cx);
            cx.emit(RemotesEvent::Failed { message });
            return;
        }
        if url.is_empty() {
            let message = i18n::text_catalogs(cx).tx("Enter the remote URL", &[]);
            cx.emit(RemotesEvent::Failed { message });
            return;
        }
        let edit = match &editing {
            Some(remote) => ide_vcs::RemoteEdit::Edit { name: remote.name.clone(), new_name: name, url },
            None => ide_vcs::RemoteEdit::Add { name, url },
        };
        let title_name = match &editing {
            Some(remote) => remote.name.clone(),
            None => match &edit {
                ide_vcs::RemoteEdit::Add { name, .. } => name.clone(),
                _ => String::new(),
            },
        };
        let was_add = editing.is_none();
        self.view = RemotesView::List;
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let applied = ide_host::ops::vcs::vcs_edit_remote(&host, WindowRegistry::MAIN, None, edit).await;
            let _ = this.update(cx, |this: &mut Self, cx| match applied {
                Ok(()) => {
                    this.refresh(cx);
                    let title = if was_add {
                        i18n::text_catalogs(cx).tx("Remote '{n}' added", &[("n", title_name.as_str())])
                    } else {
                        i18n::text_catalogs(cx).tx("Remote '{n}' updated", &[("n", title_name.as_str())])
                    };
                    cx.emit(RemotesEvent::Note { title, body: None });
                    cx.emit(RemotesEvent::Changed);
                }
                Err(e) => {
                    cx.emit(RemotesEvent::Failed { message: e.message });
                }
            });
        }));
        cx.notify();
    }

    /// Remove's danger confirm (RemotesList remove): the selected
    /// remote's name.
    pub fn ask_remove(&mut self, cx: &mut Context<Self>) {
        let Some(remote) = self.rows.get(self.selected) else { return };
        let name = remote.name.clone();
        self.view = RemotesView::ConfirmRemove(name);
        cx.notify();
    }

    /// The confirm's primary: `vcs_edit_remote` Remove.
    pub fn accept_remove(&mut self, cx: &mut Context<Self>) {
        let name = match self.view.clone() {
            RemotesView::ConfirmRemove(name) => name,
            _ => return,
        };
        self.view = RemotesView::List;
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let removed = ide_host::ops::vcs::vcs_edit_remote(
                &host,
                WindowRegistry::MAIN,
                None,
                ide_vcs::RemoteEdit::Remove { name },
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| match removed {
                Ok(()) => {
                    this.refresh(cx);
                    cx.emit(RemotesEvent::Changed);
                }
                Err(e) => {
                    cx.emit(RemotesEvent::Failed { message: e.message });
                }
            });
        }));
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        match self.view {
            RemotesView::Edit(_) | RemotesView::ConfirmRemove(_) => {
                self.view = RemotesView::List;
                cx.notify();
            }
            RemotesView::List => cx.emit(RemotesEvent::Closed),
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            self.cancel(cx);
            return;
        }
        let len = match &self.view {
            RemotesView::List => self.rows.len(),
            _ => return,
        };
        match event.keystroke.key.as_ref() {
            "enter" => {
                cx.stop_propagation();
                if let Some(remote) = self.rows.get(self.selected).cloned() {
                    self.open_form(Some(remote), window, cx);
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

    // ---- uitest seams ----

    pub fn visible_rows(&self) -> &[ide_vcs::Remote] {
        &self.rows
    }

    /// The open view: 1 list, 2 form, 3 confirm-remove.
    pub fn view_kind(&self) -> u8 {
        match &self.view {
            RemotesView::List => 1,
            RemotesView::Edit(_) => 2,
            RemotesView::ConfirmRemove(_) => 3,
        }
    }

    pub fn uitest_open(&mut self, cx: &mut Context<Self>) {
        self.open(cx);
    }

    pub fn uitest_open_define(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_define(window, cx);
    }

    pub fn uitest_open_form(&mut self, remote: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let remote = remote.and_then(|i| self.rows.get(i).cloned());
        self.open_form(remote, window, cx);
    }

    pub fn uitest_set_name(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.name_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_set_url(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.url_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit_form(window, cx);
    }

    pub fn uitest_select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.rows.len() {
            self.selected = index;
            cx.notify();
        }
    }

    pub fn uitest_ask_remove(&mut self, cx: &mut Context<Self>) {
        self.ask_remove(cx);
    }

    pub fn uitest_accept_remove(&mut self, cx: &mut Context<Self>) {
        self.accept_remove(cx);
    }

    fn list_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let has_rows = !self.rows.is_empty();
        let rows: Vec<_> = self.rows.iter().enumerate().map(|(i, _)| self.row(i, cx)).collect();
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
            .id("remotes-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(spacing.one_half))
            .gap(px(spacing.one))
            .child(
                div()
                    .id("remotes-toolbar")
                    .role(Role::Toolbar)
                    .aria_label(tx.tx("Remotes", &[]))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(toolbar_button("remotes-toolbar-add", tx.tx("Add Remote…", &[]), false).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_form(None, window, cx);
                        }),
                    ))
                    .child(toolbar_button("remotes-toolbar-remove", tx.tx("Remove Remote", &[]), !has_rows).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.ask_remove(cx);
                        }),
                    ))
                    .child(toolbar_button("remotes-toolbar-edit", tx.tx("Edit Remote…", &[]), !has_rows).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            if let Some(remote) = this.rows.get(this.selected).cloned() {
                                this.open_form(Some(remote), window, cx);
                            }
                        }),
                    )),
            )
            .child(
                div()
                    .id("remotes-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .when(!has_rows, |list| {
                        list.child(
                            div().id("remotes-rows-empty").px(px(spacing.two)).py(px(spacing.one)).child(
                                Label::new(tx.tx("No remotes", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            ),
                        )
                    })
                    .children(rows),
            )
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let active = index == self.selected;
        let remote = &self.rows[index];
        let name = remote.name.clone();
        let url = remote.url.clone();
        div()
            .id(SharedString::from(format!("remote-row-{index}")))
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
            .child(
                div().flex_1().min_w_0().overflow_hidden().flex().justify_end().child(
                    Label::new(url)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            )
            .into_any_element()
    }

    /// The remote form (RemoteEditDialog's two fields + OK/Cancel).
    fn form_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let title = match &self.view {
            RemotesView::Edit(Some(_)) => tx.tx("Edit Remote", &[]),
            _ => tx.tx("Define Remote", &[]),
        };
        let name = self.name_input.clone();
        let url = self.url_input.clone();
        div()
            .id("remotes-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                div().id("remotes-form-title").child(
                    Label::new(title)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                ),
            )
            .child(
                Label::new(tx.tx("Name:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&name).h(px(28.)).w_full().aria_label(tx.tx("Name:", &[])))
            .child(
                Label::new(tx.tx("URL:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&url).h(px(28.)).w_full().aria_label(tx.tx("URL:", &[])))
            .child(
                div()
                    .id("remotes-form-footer")
                    .flex()
                    .flex_none()
                    .justify_end()
                    .gap(px(spacing.one))
                    .p(px(spacing.one_half))
                    .child(
                        div()
                            .id("remotes-form-ok")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("OK", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.submit_form(window, cx);
                            }))
                            .child(
                                Label::new(tx.tx("OK", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("remotes-form-cancel")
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
                                this.view = RemotesView::List;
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

    fn confirm_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let name = match &self.view {
            RemotesView::ConfirmRemove(name) => name.clone(),
            _ => String::new(),
        };
        let message =
            tx.tx("Remove remote '{name}'? Its remote-tracking branches are deleted.", &[("name", name.as_str())]);
        div()
            .id("remotes-confirm")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                div().id("remotes-confirm-text").child(
                    Label::new(message)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                ),
            )
            .child(
                div()
                    .id("remotes-confirm-ok")
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(tx.tx("Remove", &[]))
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.one))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.accept_remove(cx);
                    }))
                    .child(
                        Label::new(tx.tx("Remove", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    ),
            )
            .child(
                div()
                    .id("remotes-confirm-cancel")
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
                        this.view = RemotesView::List;
                        cx.notify();
                    }))
                    .child(
                        Label::new(tx.tx("Cancel", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
    }
}

impl Render for RemotesOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - PANEL_WIDTH) / 2.0).max(0.0);
        let list_h =
            (self.rows.len() as f32 * ROW_HEIGHT + 64.0).clamp(MIN_LIST_ROWS * ROW_HEIGHT + 64.0, PANEL_MAX_HEIGHT);
        let height = match &self.view {
            RemotesView::List => list_h,
            RemotesView::Edit(_) => 260.0,
            RemotesView::ConfirmRemove(_) => 160.0,
        };
        let body = match &self.view {
            RemotesView::List => self.list_view(cx).into_any_element(),
            RemotesView::Edit(_) => self.form_view(cx).into_any_element(),
            RemotesView::ConfirmRemove(_) => self.confirm_view(cx).into_any_element(),
        };
        let tx = i18n::text_catalogs(cx);
        let title = tx.tx("Git Remotes", &[]);
        div()
            .id("remotes-overlay")
            .aria_label(title.clone())
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(RemotesEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("remotes-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("remotes-panel")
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
                                .id("remotes-header")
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
                        .child(div().id("remotes-body").flex_1().min_h_0().flex().flex_col().child(body)),
                ),
            )
    }
}

/// validateRemoteName (gitMenuDialogs.tsx:966), for the form and the
/// add default ("origin" only when free).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteNameError {
    Empty,
    Invalid,
    Exists,
}

impl RemoteNameError {
    pub fn key(self) -> &'static str {
        match self {
            RemoteNameError::Empty => "Enter a remote name",
            RemoteNameError::Invalid => "Invalid remote name",
            RemoteNameError::Exists => "Remote '{n}' already exists",
        }
    }

    pub fn text(&self, cx: &App) -> String {
        i18n::text_catalogs(cx).tx(self.key(), &[])
    }
}

pub fn validate_remote_name(name: &str, existing: &[&str]) -> Option<RemoteNameError> {
    let n = name.trim();
    if n.is_empty() {
        return Some(RemoteNameError::Empty);
    }
    let invalid = n.chars().any(char::is_whitespace)
        || n.starts_with('-')
        || ['~', '^', ':', '?', '*', '[', '\\'].iter().any(|c| n.contains(*c))
        || n.contains("..");
    if invalid {
        return Some(RemoteNameError::Invalid);
    }
    if existing.contains(&n) {
        return Some(RemoteNameError::Exists);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_remote_name_follows_the_ts_rules() {
        assert_eq!(validate_remote_name("", &[]), Some(RemoteNameError::Empty));
        assert_eq!(validate_remote_name("a b", &[]), Some(RemoteNameError::Invalid));
        assert_eq!(validate_remote_name("-x", &[]), Some(RemoteNameError::Invalid));
        assert_eq!(validate_remote_name("a~b", &[]), Some(RemoteNameError::Invalid));
        assert_eq!(validate_remote_name("a..b", &[]), Some(RemoteNameError::Invalid));
        assert_eq!(validate_remote_name("origin", &["origin"]), Some(RemoteNameError::Exists));
        assert_eq!(validate_remote_name("upstream", &["origin"]), None);
    }

    /// A real add/list/edit/remove cycle on a temp repository through
    /// `vcs_edit_remote` + `vcs_remotes`.
    #[test]
    fn remote_add_list_edit_remove_through_the_host() {
        let (_base, root) = crate::vcs::tests::temp_repo();
        let host = crate::vcs::tests::open_host(&root);
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_edit_remote(
                host.host(),
                "main",
                None,
                ide_vcs::RemoteEdit::Add {
                    name: "upstream".to_string(),
                    url: "https://example.com/upstream.git".to_string(),
                },
            ))
            .unwrap();
        let remotes = host.runtime().block_on(ide_host::ops::vcs::vcs_remotes(host.host(), "main", None)).unwrap();
        assert_eq!(remotes.len(), 1);
        assert_eq!(remotes[0].name, "upstream");
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_edit_remote(
                host.host(),
                "main",
                None,
                ide_vcs::RemoteEdit::Edit {
                    name: "upstream".to_string(),
                    new_name: "up".to_string(),
                    url: "https://example.com/u.git".to_string(),
                },
            ))
            .unwrap();
        let remotes = host.runtime().block_on(ide_host::ops::vcs::vcs_remotes(host.host(), "main", None)).unwrap();
        assert_eq!(remotes[0].name, "up");
        assert_eq!(remotes[0].url, "https://example.com/u.git");
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_edit_remote(
                host.host(),
                "main",
                None,
                ide_vcs::RemoteEdit::Remove { name: "up".to_string() },
            ))
            .unwrap();
        let remotes = host.runtime().block_on(ide_host::ops::vcs::vcs_remotes(host.host(), "main", None)).unwrap();
        assert!(remotes.is_empty());
    }
}
