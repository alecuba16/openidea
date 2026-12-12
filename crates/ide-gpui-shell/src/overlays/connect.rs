//! The remote-development Connect dialog, the shell port of the reference's
//! `ConnectDialog` (src/features/remote-dev/ConnectDialog.tsx:74): pick an
//! SSH configuration, then a project on the host, and connect. The
//! reference's connect flow is desktop-only: it spawns the Remote
//! Development window through `connectWindow.tsx`, browses the host
//! through window-scoped ops, and opens dev containers. The shell's op
//! layer has the ssh settings and `ssh_test` but not the connect flow, so
//! this dialog lists the configured hosts read-only with an honest notice,
//! and the shell can drive a plain connection later without touching this
//! surface.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Window, div, px,
};
use ide_gpui::platform::i18n;

/// One SSH configuration row (`SshConfiguration`, ide-core remote_settings).
#[derive(Clone, Debug, PartialEq)]
pub struct SshConfigView {
    pub id: String,
    /// The label the reference's picker shows (`sshLabel`, remoteSettings).
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConnectEvent {
    Closed,
}

const PANEL_WIDTH: f32 = 560.0;
const LIST_HEIGHT: f32 = 200.0;
const ROW_HEIGHT: f32 = 30.0;
const BUTTON_HEIGHT: f32 = 26.0;

pub struct ConnectDialog {
    configs: Vec<SshConfigView>,
    selected: usize,
    focus_handle: FocusHandle,
}

impl EventEmitter<ConnectEvent> for ConnectDialog {}

impl ConnectDialog {
    pub fn new(configs: Vec<SshConfigView>, cx: &mut Context<Self>) -> Self {
        Self { configs, selected: 0, focus_handle: cx.focus_handle() }
    }

    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.focus_handle.clone();
        window.focus(&handle, cx);
    }

    fn handle_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        match event.keystroke.key.as_ref() {
            "escape" => {
                cx.stop_propagation();
                cx.emit(ConnectEvent::Closed);
            }
            "up" => {
                cx.stop_propagation();
                self.selected = self.selected.saturating_sub(1);
                cx.notify();
            }
            "down" => {
                cx.stop_propagation();
                self.selected = (self.selected + 1).min(self.configs.len().saturating_sub(1));
                cx.notify();
            }
            _ => {}
        }
    }
}

impl Render for ConnectDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let title = tx.tx("Remote Development", &[]).to_string();
        let ssh_label = tx.tx("SSH", &[]).to_string();
        let empty_label = tx.tx("No SSH configurations yet.", &[]).to_string();
        // The honest notice: the connect flow needs the desktop app.
        let notice = tx
            .tx(
                "Connecting to a remote host needs the desktop app. Configure hosts under Tools > SSH Configurations.",
                &[],
            )
            .to_string();
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let configs = self.configs.clone();
        let selected = self.selected;

        let list = if configs.is_empty() {
            div().id("connect-empty").flex().h(px(LIST_HEIGHT)).items_center().justify_center().child(
                Label::new(empty_label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
            )
        } else {
            div().id("connect-list").flex().flex_col().h(px(LIST_HEIGHT)).overflow_y_scroll().children(
                configs.iter().enumerate().map(|(index, config)| {
                    let is_selected = index == selected;
                    div()
                        .id(SharedString::from(format!("connect-row-{}", config.id)))
                        .flex()
                        .items_center()
                        .h(px(ROW_HEIGHT))
                        .px(px(spacing.two))
                        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                        .when(is_selected, |s| s.bg(theme.palette.bg_stripe_hover))
                        .when(!is_selected, |s| s.hover(|s| s.bg(theme.palette.bg_tree_hover)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.selected = index;
                            cx.notify();
                        }))
                        .child(
                            Label::new(ssh_label.clone())
                                .mr(px(spacing.one))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                        .child(
                            Label::new(config.label.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(if is_selected { theme.ink() } else { theme.ink_secondary() }),
                        )
                }),
            )
        };

        div()
            .id("connect-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| this.handle_key(event, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("connect-panel")
                    .w(px(PANEL_WIDTH))
                    .flex()
                    .flex_col()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(IslandsTheme::RADIUS.island))
                    .overflow_hidden()
                    .shadow_lg()
                    .child(
                        div()
                            .id("connect-header")
                            .h(px(spacing.four + spacing.two))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(title)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div().id("connect-body").flex().flex_col().p(px(spacing.two)).child(list).child(
                            Label::new(notice)
                                .mt(px(spacing.two))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        ),
                    )
                    .child(
                        div()
                            .id("connect-footer")
                            .flex()
                            .justify_end()
                            .px(px(spacing.two))
                            .py(px(spacing.two))
                            .border_t_1()
                            .border_color(theme.hairline())
                            .child(
                                div()
                                    .id("connect-cancel")
                                    .role(Role::Button)
                                    .aria_label(cancel_label.clone())
                                    .tab_index(0)
                                    .h(px(BUTTON_HEIGHT))
                                    .px(px(spacing.two))
                                    .flex()
                                    .items_center()
                                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                                    .bg(theme.accent())
                                    .text_color(theme.palette.fg_on_accent)
                                    .hover(|s| s.opacity(0.9))
                                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                        cx.emit(ConnectEvent::Closed);
                                    }))
                                    .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                            cx.stop_propagation();
                                            cx.emit(ConnectEvent::Closed);
                                        }
                                    }))
                                    .child(
                                        Label::new(cancel_label)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_ui)),
                                    ),
                            ),
                    ),
            )
    }
}
