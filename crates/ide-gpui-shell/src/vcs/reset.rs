//! Git Reset (vcs.resetHead, historyActions.tsx:374's showResetDialog /
//! operations.tsx:724-840 ResetDialog): target revision + reset type, run
//! through `vcs_operation`'s `GitOperation::Reset`. The TS dialog reads
//! the current head to show the branch and confirm the rewrite; the shell
//! shows the same mode radios and runs the op, reporting the failure the
//! op returns.

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{
    Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, SharedString, Task, Window,
};
use gpui_kit::prelude::*;
use gpui_kit::{MouseButton, MouseDownEvent, ParentElement, Render, Styled, div, px};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_vcs::ResetMode;
use std::sync::Arc;

/// The modes ResetDialog's RESET_MODES offers, with their TS hint strings.
pub const RESET_MODES: [(ResetMode, &str, &str); 4] = [
    (ResetMode::Soft, "Soft", "Files won't change, differences will be staged for commit."),
    (ResetMode::Mixed, "Mixed", "Files won't change, differences won't be staged."),
    (
        ResetMode::Hard,
        "Hard",
        "Files will be reverted to the state of the selected commit. Warning: any local changes will be lost.",
    ),
    (
        ResetMode::Keep,
        "Keep",
        "Files will be reverted to the state of the selected commit, but local changes will be kept intact.",
    ),
];

/// What the dialog tells the workbench about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResetEvent {
    /// The reset ran (`vcs_operation` returned Ok); the body is the success title.
    Reset(String),
    /// The reset failed on the host; the body is the error message.
    Failed(String),
    Closed,
}

impl EventEmitter<ResetEvent> for ResetOverlay {}

pub struct ResetOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    target_input: gpui_kit::gpui::Entity<InputState>,
    mode: ResetMode,
    focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

impl ResetOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let target_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value("HEAD".to_string(), window, cx);
            state
        });
        cx.subscribe(&target_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self { theme, host, target_input, mode: ResetMode::Mixed, focus_handle: cx.focus_handle(), _task: None }
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.target_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn mode_key(&self) -> &'static str {
        RESET_MODES.iter().find(|(m, _, _)| *m == self.mode).map(|(_, k, _)| *k).unwrap_or("Mixed")
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let target = self.target_input.read(cx).value().trim().to_string();
        if target.is_empty() {
            return;
        }
        let host = self.host.clone();
        let mode = self.mode;
        let mode_key = self.mode_key().to_string();
        self._task = Some(cx.spawn(async move |this, cx| {
            let channel = ide_host::ops::Channel::new(|_line: String| {});
            let request = ipc::next_request_id();
            let result = ide_host::ops::vcs::vcs_operation(
                &host,
                WindowRegistry::MAIN,
                None,
                request,
                ide_host::ops::vcs::GitOperation::Reset { commit: target.clone(), mode },
                channel,
            )
            .await;
            let _ = this.update(cx, |_this: &mut Self, cx| match result {
                Ok(_) => cx.emit(ResetEvent::Reset(
                    i18n::text_catalogs(cx)
                        .tx("Reset HEAD to {ref} ({mode})", &[("ref", target.as_str()), ("mode", mode_key.as_str())])
                        .clone(),
                )),
                Err(e) => cx.emit(ResetEvent::Failed(e.to_string())),
            });
        }));
    }
}

impl Render for ResetOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let target = self.target_input.read(cx).value().trim().to_string();
        let empty = target.is_empty();
        div()
            .id("reset-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(ResetEvent::Closed)))
            .on_key_down(cx.listener(|_this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(ResetEvent::Closed);
                }
            }))
            .child(
                div()
                    .id("reset-card")
                    .w(px(440.0))
                    .p(px(IslandsTheme::SPACING.two))
                    .rounded_lg()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .flex()
                    .flex_col()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Git Reset", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Reset type:", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .children(RESET_MODES.iter().map(|&(mode, label, hint)| {
                        let selected = mode == self.mode;
                        div()
                            .id(SharedString::from(format!("reset-mode-{label}")))
                            .role(Role::RadioButton)
                            .aria_label(label)
                            .cursor_pointer()
                            .pl(px(IslandsTheme::SPACING.one))
                            .py(px(IslandsTheme::SPACING.half))
                            .rounded_md()
                            .when(selected, |s| s.bg(theme.palette.bg_tab_selected))
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.mode = mode;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(IslandsTheme::SPACING.half))
                                    .child(
                                        Label::new(i18n::text_catalogs(cx).tx(label, &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    )
                                    .child(
                                        Label::new(i18n::text_catalogs(cx).tx(hint, &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_tiny))
                                            .text_color(theme.ink_faint()),
                                    ),
                            )
                    }))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Reset HEAD to", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div()
                            .id("reset-target-wrap")
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key == "enter" {
                                    this.submit(window, cx);
                                }
                            }))
                            .child(
                                Input::new(&self.target_input)
                                    .h(px(26.0))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(IslandsTheme::SPACING.one))
                            .child(
                                div()
                                    .id("reset-cancel")
                                    .role(Role::Button)
                                    .aria_label("Cancel")
                                    .px(px(IslandsTheme::SPACING.one))
                                    .py(px(IslandsTheme::SPACING.half))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ResetEvent::Closed)))
                                    .child(
                                        Label::new(i18n::text_catalogs(cx).tx("Cancel", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            )
                            .child(
                                div()
                                    .id("reset-ok")
                                    .role(Role::Button)
                                    .aria_label("Reset")
                                    .px(px(IslandsTheme::SPACING.one))
                                    .py(px(IslandsTheme::SPACING.half))
                                    .rounded_md()
                                    .when(empty, |b| b.opacity(0.5))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                                    .child(
                                        Label::new(i18n::text_catalogs(cx).tx("Reset", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_match_the_reference_set() {
        assert_eq!(RESET_MODES.len(), 4);
        assert_eq!(RESET_MODES[0].0, ResetMode::Soft);
        assert_eq!(RESET_MODES[1].0, ResetMode::Mixed);
        assert_eq!(RESET_MODES[2].0, ResetMode::Hard);
        assert_eq!(RESET_MODES[3].0, ResetMode::Keep);
    }
}
