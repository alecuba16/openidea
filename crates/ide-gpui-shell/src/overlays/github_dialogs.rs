//! `github.dialogs` (github/index.ts:394, GithubDialogHost): one overlay
//! hosting the GitHub feature's promise-based dialogs (ui/dialogs.tsx).
//! The TS host stacks `openDialog` entries; the port hosts the two
//! dialogs the registered actions need, one at a time: the merge review's
//! commit message (`mergeCommitMessageDialog`, dialogs.tsx:41, OK reads
//! Merge) and the Checkout Pull Request number prompt (`numberDialog`,
//! dialogs.tsx:88, `#123` accepted). The shell's drain arms route the
//! answers (main.rs), like askpass's queue head drives AskpassDialog.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent,
    ParentElement, Render, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;

/// Which dialog the host shows (the TS stack holds at most one per flow).
#[derive(Clone, Debug, PartialEq)]
pub enum GithubDialog {
    /// mergeCommitMessageDialog (dialogs.tsx:41): title "Merge Review" /
    /// "Squash and Merge Review", the message to edit, OK reads Merge.
    MergeCommitMessage { title: String, initial: String },
    /// numberDialog (dialogs.tsx:88): `#123` accepted, OK enabled only on
    /// a positive integer.
    Number { title: String },
}

/// The dialog's answer (the promise's `done` value; Cancel is the `null`
/// of the TS flow).
pub enum GithubDialogEvent {
    Confirmed(String),
    Number(u32),
    Cancelled,
}

const PANEL_WIDTH: f32 = 440.0;
const INPUT_HEIGHT: f32 = 26.0;
const AREA_HEIGHT: f32 = 85.0;

pub struct GithubDialogHost {
    kind: GithubDialog,
    /// The multiline variant's field (the merge message).
    area: Option<Entity<TextareaState>>,
    /// The number prompt's field.
    input: Option<Entity<InputState>>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    ok_focus_handle: FocusHandle,
}

impl EventEmitter<GithubDialogEvent> for GithubDialogHost {}

impl GithubDialogHost {
    /// The merge dialog (dialogs.tsx:41): `title` is "Merge Review" or
    /// "Squash and Merge Review", `initial` the message to edit.
    pub fn merge(
        title: impl Into<String>,
        initial: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = title.into();
        let initial = initial.into();
        let area = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(initial.clone(), window, cx);
            state
        });
        cx.subscribe(&area, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self {
            kind: GithubDialog::MergeCommitMessage { title, initial },
            area: Some(area),
            input: None,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            ok_focus_handle: tabbable(cx),
        }
    }

    /// The number prompt (dialogs.tsx:88), titled by the flow
    /// ("Checkout Pull Request").
    pub fn number(title: impl Into<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = title.into();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("#123"));
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self {
            kind: GithubDialog::Number { title },
            area: None,
            input: Some(input),
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            ok_focus_handle: tabbable(cx),
        }
    }

    /// Focuses the field (data-autofocus, dialogs.tsx:77/:108).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match (&self.area, &self.input) {
            (Some(area), _) => area.update(cx, |state, cx| state.focus(window, cx)),
            (_, Some(input)) => input.update(cx, |state, cx| state.focus(window, cx)),
            _ => {
                let handle = self.focus_handle.clone();
                window.focus(&handle, cx);
            }
        }
    }

    fn value(&self, cx: &gpui_kit::gpui::App) -> String {
        match (&self.area, &self.input) {
            (Some(area), _) => area.read(cx).value().to_string(),
            (_, Some(input)) => input.read(cx).value().to_string(),
            _ => String::new(),
        }
    }

    /// The OK gate: an empty merge message keeps the dialog (dialogs.tsx:57),
    /// a non-positive-integer number keeps it (dialogs.tsx:100).
    fn ok_enabled(&self, cx: &gpui_kit::gpui::App) -> bool {
        match self.kind {
            GithubDialog::MergeCommitMessage { .. } => !self.value(cx).trim().is_empty(),
            GithubDialog::Number { .. } => parse_number(&self.value(cx)).is_some(),
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        match self.kind {
            GithubDialog::MergeCommitMessage { .. } => {
                let message = self.value(cx);
                if message.trim().is_empty() {
                    return;
                }
                cx.stop_propagation();
                cx.emit(GithubDialogEvent::Confirmed(message));
            }
            GithubDialog::Number { .. } => {
                let Some(number) = parse_number(&self.value(cx)) else { return };
                cx.stop_propagation();
                cx.emit(GithubDialogEvent::Number(number));
            }
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(GithubDialogEvent::Cancelled);
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.cancel(cx);
        }
    }

    fn button(
        &mut self,
        id: &'static str,
        label: &str,
        accent: bool,
        disabled: bool,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static + Clone,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = if accent { self.ok_focus_handle.clone() } else { tabbable(cx) };
        let disabled_look = disabled;
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .track_focus(&focus)
            .tab_index(0)
            .h(px(INPUT_HEIGHT))
            .px(px(IslandsTheme::SPACING.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .when(accent, |s| {
                s.bg(if disabled_look { theme.palette.bg_stripe } else { theme.accent() })
                    .text_color(if disabled_look { theme.ink_faint() } else { theme.palette.fg_on_accent })
            })
            .when(!accent, |s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
            .when(disabled, |s| s.cursor_not_allowed())
            .hover(|s| {
                if disabled {
                    s
                } else if accent {
                    s.opacity(0.9)
                } else {
                    s.bg(theme.palette.bg_stripe_hover)
                }
            })
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener({
                let on_click = on_click.clone();
                move |this, _: &ClickEvent, _window, cx| {
                    if disabled {
                        return;
                    }
                    on_click(this, cx);
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if disabled {
                    return;
                }
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    on_click(this, cx);
                }
            }))
            .child(Label::new(label))
            .into_any_element()
    }
}

/// NumberDialog's parse (dialogs.tsx:99): `#123` accepted, positive integer.
fn parse_number(value: &str) -> Option<u32> {
    let trimmed = value.trim();
    let trimmed = trimmed.strip_prefix('#').unwrap_or(trimmed);
    trimmed.parse::<u32>().ok().filter(|n| *n > 0)
}

impl Render for GithubDialogHost {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let (title, ok_label, field_label, field_aria) = match &self.kind {
            GithubDialog::MergeCommitMessage { title, .. } => (
                title.clone(),
                tx.tx("Merge", &[]).to_string(),
                tx.tx("Merge commit message:", &[]).to_string(),
                tx.tx("Merge commit message", &[]).to_string(),
            ),
            GithubDialog::Number { title } => (
                title.clone(),
                tx.tx("OK", &[]).to_string(),
                tx.tx("Pull request number:", &[]).to_string(),
                tx.tx("Pull request number", &[]).to_string(),
            ),
        };
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let close_label = tx.tx("Close", &[]).to_string();
        let ok_enabled = self.ok_enabled(cx);

        let mut body = div().id("github-dialog-body").flex().flex_col().gap(px(spacing.two)).p(px(spacing.two));
        body = body.child(
            div().id("github-dialog-field-label").child(
                Label::new(field_label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            ),
        );
        match (&self.area, &self.input) {
            (Some(area), _) => {
                body = body.child(
                    // Plain Enter edits the multiline message; the primary
                    // modifier confirms (the reference form's submit).
                    div()
                        .id("github-dialog-area-wrap")
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                            if event.keystroke.key == "enter"
                                && (event.keystroke.modifiers.control || event.keystroke.modifiers.platform)
                            {
                                this.submit(cx);
                            }
                        }))
                        .child(
                            gpui_kit::component::input::Textarea::new(area)
                                .h(px(AREA_HEIGHT))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .aria_label(SharedString::from(field_aria)),
                        ),
                );
            }
            (None, Some(input)) => {
                let input = input.clone();
                body = body.child(
                    div()
                        .id("github-dialog-input-wrap")
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                            if event.keystroke.key == "enter" {
                                this.submit(cx);
                            }
                        }))
                        .child(
                            Input::new(&input)
                                .h(px(INPUT_HEIGHT))
                                .bordered(true)
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_ui)),
                        ),
                );
            }
            (None, None) => {}
        }

        let close_focus = self.close_focus_handle.clone();
        let footer = div()
            .id("github-dialog-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .child(self.button(
                "github-dialog-cancel",
                &cancel_label,
                false,
                false,
                |_, cx| {
                    cx.stop_propagation();
                    cx.emit(GithubDialogEvent::Cancelled);
                },
                cx,
            ))
            .child(self.button("github-dialog-ok", &ok_label, true, !ok_enabled, |this, cx| this.submit(cx), cx));

        let panel = div()
            .id("github-dialog-panel")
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
                    .id("github-dialog-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title)
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id("github-dialog-close")
                            .role(Role::Button)
                            .aria_label(close_label.clone())
                            .track_focus(&close_focus)
                            .tab_index(0)
                            .h(px(INPUT_HEIGHT))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| {
                                s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring())
                            })
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                cx.emit(GithubDialogEvent::Cancelled);
                            }))
                            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                    cx.stop_propagation();
                                    cx.emit(GithubDialogEvent::Cancelled);
                                }
                            }))
                            .child(
                                Label::new(close_label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            )
            .child(body)
            .child(footer);

        div()
            .id("github-dialog-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::parse_number;

    #[test]
    fn parses_hash_and_plain_numbers() {
        assert_eq!(parse_number("#123"), Some(123));
        assert_eq!(parse_number("42"), Some(42));
        assert_eq!(parse_number("0"), None);
        assert_eq!(parse_number(""), None);
        assert_eq!(parse_number("abc"), None);
        assert_eq!(parse_number("#-1"), None);
    }
}
