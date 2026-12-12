//! Reusable modal prompts, the shell port of the reference's VCS dialog
//! primitives (`src/features/vcs/dialogs.tsx`): `promptText` (:81), the
//! `confirmDialog` (:293) wrapper over the platform confirm, and `chooseMany`
//! (:321) with its Filter input (:363). One entity renders every variant;
//! Enter confirms, Escape cancels, focus lands in the first field on open
//! and returns to the workbench through the shell's `focus_*_after_overlay`
//! handlers (the goto dialog's F2 pattern, editor/goto_dialog.rs).

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::AnyElement;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use std::collections::BTreeSet;

/// How the prompt tells the workbench it is done; the shell closes the
/// overlay on both variants and restores focus.
#[derive(Clone, Debug, PartialEq)]
pub enum PromptEvent {
    /// Enter on a valid value: the confirmed result.
    Confirmed(PromptResult),
    /// Escape, the close button, or a cancel button.
    Cancelled,
}

/// What a text prompt confirms (`PromptResult`, dialogs.tsx:24-30).
#[derive(Clone, Debug, PartialEq)]
pub struct PromptResult {
    pub value: String,
    pub checked: bool,
}

/// The prompt's shape. `Filter` is `chooseMany`'s query row, `Choices` its
/// checkbox list; `Custom` is the free-text row's label.
pub struct PromptSpec {
    pub title: String,
    /// The input's label (`label`, or the title when absent).
    pub label: Option<String>,
    /// Prefill (`initial`).
    pub initial: String,
    /// The input's placeholder.
    pub placeholder: Option<String>,
    /// The OK button's label (default "OK").
    pub ok_label: String,
    /// The optional checkbox's label (`checkbox.label`).
    pub checkbox_label: Option<String>,
    /// `chooseMany`'s offered values.
    pub options: Vec<String>,
    /// `chooseMany`'s initially checked values.
    pub initial_checked: Vec<String>,
    /// The free-text row's label (`customLabel`).
    pub custom_label: Option<String>,
    /// Confirm-only prompt: no input, just the message and OK/Cancel.
    pub confirm_message: Option<String>,
    /// Secret prompt (run/dialogs.tsx:71 `SecretDialog`): the input
    /// renders masked and the checkbox reads Save. When set, the input
    /// is the secret and `PromptResult.checked` carries the checkbox.
    pub secret: bool,
    /// Multi-line prompt (stackTrace.tsx:157 textarea): the field renders
    /// as a kit Textarea, plain Enter edits, Ctrl/Meta+Enter confirms.
    pub multi_line: bool,
}

impl PromptSpec {
    /// `promptText` (dialogs.tsx:81): a titled text input with OK/Cancel.
    pub fn text(title: impl Into<String>, label: Option<String>, initial: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            label,
            initial: initial.into(),
            placeholder: None,
            ok_label: "OK".into(),
            checkbox_label: None,
            options: Vec::new(),
            initial_checked: Vec::new(),
            custom_label: None,
            confirm_message: None,
            secret: false,
            multi_line: false,
        }
    }

    /// A multi-line text prompt (stackTrace.tsx:150-207): titled
    /// textarea, OK label set by the caller, empty value keeps the dialog.
    pub fn text_area(title: impl Into<String>, label: Option<String>, initial: impl Into<String>) -> Self {
        let mut spec = Self::text(title, label, initial);
        spec.multi_line = true;
        spec
    }

    /// `promptValue` (run/dialogs.tsx:58): the External Tools `$Prompt$`
    /// input, titled with the tool's name. Same shape as `text`.
    pub fn value(title: impl Into<String>) -> Self {
        Self::text(title, None, "")
    }

    /// `promptSecret` (run/dialogs.tsx:63): the SSH password or key
    /// passphrase of a run target. The message is the backend's error
    /// line, the checkbox always reads Save (SecretDialog's footer,
    /// dialogs.tsx:84) prefilled with `save`, OK reads Connect
    /// (SecretDialog.tsx:86).
    pub fn secret(message: impl Into<String>, save: bool) -> Self {
        let mut spec = Self::text("SSH Authentication", None, "");
        spec.label = Some(message.into());
        spec.ok_label = "Connect".into();
        spec.secret = true;
        spec.initial_checked = if save { vec!["Save".to_string()] } else { Default::default() };
        spec.checkbox_label = Some("Save".into());
        spec
    }

    /// `confirmDialog` (dialogs.tsx:293): title + message, OK/Cancel.
    pub fn confirm(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            label: None,
            initial: String::new(),
            placeholder: None,
            ok_label: "OK".into(),
            checkbox_label: None,
            options: Vec::new(),
            initial_checked: Vec::new(),
            custom_label: None,
            confirm_message: Some(message.into()),
            secret: false,
            multi_line: false,
        }
    }

    /// `chooseMany` (dialogs.tsx:321): filter input, checkbox list, an
    /// optional free-text row, OK/Cancel.
    pub fn choose_many(
        title: impl Into<String>,
        options: Vec<String>,
        initial: Vec<String>,
        custom_label: Option<String>,
    ) -> Self {
        Self {
            title: title.into(),
            label: None,
            initial: String::new(),
            placeholder: None,
            ok_label: "OK".into(),
            checkbox_label: None,
            options,
            initial_checked: initial,
            custom_label,
            confirm_message: None,
            secret: false,
            multi_line: false,
        }
    }

    pub fn with_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    pub fn with_ok_label(mut self, ok_label: impl Into<String>) -> Self {
        self.ok_label = ok_label.into();
        self
    }

    pub fn with_checkbox(mut self, label: impl Into<String>) -> Self {
        self.checkbox_label = Some(label.into());
        self
    }
}

/// Splits a comma-separated list, trimming blanks (`splitList`, dialogs.tsx:313).
pub fn split_list(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

/// The kind a `chooseMany` choice reports for the result: the options
/// list's checked rows first (options order), then the custom row's
/// split values, the TS submit's order (dialogs.tsx:380).
fn chosen(options: &[String], checked: &BTreeSet<String>, custom: &[String], has_custom: bool) -> Vec<String> {
    let mut out: Vec<String> = options.iter().filter(|o| checked.contains(o.as_str())).cloned().collect();
    if has_custom {
        out.extend(split_list(&custom.join(", ")));
    }
    out
}

const PANEL_WIDTH: f32 = 420.0;
const INPUT_HEIGHT: f32 = 26.0;
const LIST_HEIGHT: f32 = 180.0;
const AREA_HEIGHT: f32 = 180.0;

pub struct PromptDialog {
    spec: PromptSpec,
    input: Entity<InputState>,
    /// The multi-line variant's field.
    area: Entity<TextareaState>,
    /// `chooseMany`'s Filter row.
    filter: Entity<InputState>,
    /// `chooseMany`'s free-text row.
    custom: Entity<InputState>,
    checked: BTreeSet<String>,
    custom_checked: bool,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    ok_focus_handle: FocusHandle,
}

impl EventEmitter<PromptEvent> for PromptDialog {}

impl PromptDialog {
    pub fn new(spec: PromptSpec, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(spec.initial.clone(), window, cx);
            if let Some(placeholder) = &spec.placeholder {
                state.set_placeholder(placeholder.clone(), window, cx);
            }
            if spec.secret {
                state = state.masked(true);
            }
            state
        });
        let area = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(spec.initial.clone(), window, cx);
            state
        });
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Filter", &[])));
        let custom = cx.new(|cx| {
            let initial = spec
                .initial_checked
                .iter()
                .filter(|v| !spec.options.contains(v))
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let mut state = InputState::new(window, cx);
            state.set_value(initial, window, cx);
            state
        });
        let checked =
            spec.initial_checked.iter().filter(|v| spec.options.contains(v)).cloned().collect::<BTreeSet<_>>();
        // The single checkbox (Save / Do not ask again) prefill
        // (SecretDialog's `initialSave`, dialogs.tsx:73).
        let checkbox_checked = spec.options.is_empty() && !spec.initial_checked.is_empty();
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&area, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&custom, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self {
            spec,
            input,
            area,
            filter,
            custom,
            checked,
            custom_checked: checkbox_checked,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            ok_focus_handle: tabbable(cx),
        }
    }

    fn is_chooser(&self) -> bool {
        !self.spec.options.is_empty()
    }

    fn query(&self, cx: &App) -> String {
        self.filter.read(cx).value().to_string()
    }

    /// The options matching the filter row's query (ChooseManyDialog's
    /// `shown`, dialogs.tsx:371).
    fn shown(&self, cx: &App) -> Vec<&String> {
        let q = self.query(cx).trim().to_lowercase();
        if q.is_empty() {
            return self.spec.options.iter().collect();
        }
        self.spec.options.iter().filter(|o| o.to_lowercase().contains(&q)).collect()
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let result = if self.is_chooser() {
            let checked = self.checked.clone();
            let custom = self.custom.read(cx).value().to_string();
            PromptResult { value: chosen(&self.spec.options, &checked, &[custom], true).join(", "), checked: false }
        } else if self.spec.confirm_message.is_some() {
            PromptResult { value: String::new(), checked: false }
        } else {
            let text = if self.spec.multi_line {
                self.area.read(cx).value().trim().to_string()
            } else {
                self.input.read(cx).value().trim().to_string()
            };
            // promptText's non-empty guard (dialogs.tsx:144): an empty
            // value confirms nothing.
            if text.is_empty() {
                return;
            }
            PromptResult { value: text, checked: self.custom_checked }
        };
        cx.stop_propagation();
        cx.emit(PromptEvent::Confirmed(result));
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            cx.emit(PromptEvent::Cancelled);
        }
    }

    /// Focuses the first field so the dialog is keyboard-operable the
    /// moment it opens (data-autofocus, dialogs.tsx:207/:361).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.spec.confirm_message.is_some() {
            let ok = self.ok_focus_handle.clone();
            window.focus(&ok, cx);
            return;
        }
        if self.spec.multi_line {
            self.area.update(cx, |state, cx| state.focus(window, cx));
            return;
        }
        let target = if self.is_chooser() { &self.filter } else { &self.input };
        target.update(cx, |state, cx| {
            state.focus(window, cx);
            let len = state.value().len();
            state.set_selected_range(0..len, cx);
        });
    }

    fn choice_row(&mut self, option: &str, _index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let checked = self.checked.contains(option);
        let key = option.to_string();
        let checkbox = Checkbox::new(SharedString::from(format!("prompt-choice-{option}")))
            .checked(checked)
            .label(SharedString::from(option))
            .on_click(cx.listener(move |this, checked: &bool, _window, cx| {
                if *checked {
                    this.checked.insert(key.clone());
                } else {
                    this.checked.remove(&key);
                }
                cx.notify();
            }));
        div()
            .id(SharedString::from(format!("prompt-choice-row-{option}")))
            .flex()
            .items_center()
            .py(px(IslandsTheme::SPACING.one))
            .px(px(IslandsTheme::SPACING.one))
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .text_color(theme.ink())
            .child(checkbox)
            .into_any_element()
    }

    fn ok_disabled(&self, cx: &App) -> bool {
        if self.spec.confirm_message.is_some() {
            return false;
        }
        if self.is_chooser() {
            return false;
        }
        if self.spec.multi_line {
            return self.area.read(cx).value().trim().is_empty();
        }
        self.input.read(cx).value().trim().is_empty()
    }

    fn button(
        &mut self,
        id: &'static str,
        label: &str,
        accent: bool,
        disabled: bool,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static + Clone,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = if accent { self.ok_focus_handle.clone() } else { tabbable(cx) };
        let on_click_key = on_click.clone();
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
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if disabled {
                    return;
                }
                on_click(this, window, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if disabled {
                    return;
                }
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    on_click_key(this, window, cx);
                }
            }))
            .child(Label::new(label))
            .into_any_element()
    }

    fn panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let title = self.spec.title.clone();
        let ok_label = self.spec.ok_label.clone();
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let label_close = tx.tx("Close", &[]).to_string();
        let is_confirm = self.spec.confirm_message.is_some();
        let has_custom = self.spec.custom_label.is_some();
        let custom_label_text = self.spec.custom_label.clone().unwrap_or_default();
        let close_focus = self.close_focus_handle.clone();
        let chooser = self.is_chooser();
        let confirm_message = self.spec.confirm_message.clone();
        let label = self.spec.label.clone();
        let checkbox_label = self.spec.checkbox_label.clone();
        let shown: Vec<String> = self.shown(cx).into_iter().cloned().collect();
        let ok_disabled = self.ok_disabled(cx);
        let input = self.input.clone();
        let filter = self.filter.clone();
        let custom = self.custom.clone();
        let custom_checked = self.custom_checked;
        let has_checkbox = checkbox_label.is_some();

        let mut body = div().id("prompt-body").flex().flex_col().gap(px(spacing.one)).p(px(spacing.two));

        let is_multi = !chooser && !is_confirm && self.spec.multi_line;

        if let Some(message) = &confirm_message {
            body = body.child(
                div().id("prompt-message").child(
                    Label::new(message.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                ),
            );
        }

        if chooser {
            body = body
                .child(
                    div()
                        .id("prompt-filter-wrap")
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key == "enter" {
                                cx.stop_propagation();
                                this.submit(window, cx);
                            }
                        }))
                        .child(
                            Input::new(&filter)
                                .h(px(INPUT_HEIGHT))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui)),
                        ),
                )
                .child({
                    let mut rows: Vec<AnyElement> = Vec::new();
                    for option in &shown {
                        rows.push(self.choice_row(option, 0, cx));
                    }
                    div().id("prompt-choices").flex().flex_col().h(px(LIST_HEIGHT)).overflow_y_scroll().children(rows)
                });
            if has_custom {
                body = body
                    .child(
                        div()
                            .id("prompt-custom-label")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink())
                            .child(Label::new(custom_label_text.clone())),
                    )
                    .child(
                        div()
                            .id("prompt-custom-wrap")
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key == "enter" {
                                    cx.stop_propagation();
                                    this.submit(window, cx);
                                }
                            }))
                            .child(
                                Input::new(&custom)
                                    .h(px(INPUT_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                    );
            }
        } else if is_multi {
            if let Some(label) = &label {
                body = body.child(
                    div()
                        .id("prompt-area-label")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink())
                        .child(Label::new(label.clone())),
                );
            }
            let area = self.area.clone();
            let area_label = label.clone().unwrap_or_else(|| title.clone());
            body = body.child(
                div()
                    .id("prompt-area-wrap")
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        // Plain Enter edits the multiline text; the
                        // primary modifier confirms (stackTrace.tsx's OK).
                        if event.keystroke.key == "enter"
                            && (event.keystroke.modifiers.control || event.keystroke.modifiers.platform)
                        {
                            cx.stop_propagation();
                            this.submit(window, cx);
                        }
                    }))
                    .child(
                        gpui_kit::component::input::Textarea::new(&area)
                            .h(px(AREA_HEIGHT))
                            .bordered(true)
                            // The trace text is code, the reference styles
                            // the textarea with the editor's mono font.
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_ui))
                            .aria_label(SharedString::from(area_label)),
                    ),
            );
        } else if !is_confirm {
            if let Some(label) = &label {
                body = body.child(
                    div()
                        .id("prompt-field-label")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink())
                        .child(Label::new(label.clone())),
                );
            }
            body = body.child(
                div()
                    .id("prompt-input-wrap")
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" {
                            cx.stop_propagation();
                            this.submit(window, cx);
                        }
                    }))
                    .child(
                        Input::new(&input)
                            .h(px(INPUT_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            );
        }

        if has_checkbox {
            let label = checkbox_label.clone().unwrap_or_default();
            let checkbox = Checkbox::new("prompt-checkbox")
                .checked(custom_checked)
                .label(SharedString::from(label))
                .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                    this.custom_checked = *checked;
                    cx.notify();
                }));
            body = body.child(div().id("prompt-checkbox-row").flex().items_center().child(checkbox));
        }

        let footer = div()
            .id("prompt-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .child(self.button(
                "prompt-cancel",
                &cancel_label,
                false,
                false,
                |_, _, cx| {
                    cx.emit(PromptEvent::Cancelled);
                },
                cx,
            ))
            .child(self.button(
                "prompt-ok",
                &ok_label,
                true,
                ok_disabled,
                |this, window, cx| {
                    this.submit(window, cx);
                },
                cx,
            ));

        div()
            .id("prompt-panel")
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
                    .id("prompt-header")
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
                            .id("prompt-close")
                            .role(Role::Button)
                            .aria_label(label_close.clone())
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
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(PromptEvent::Cancelled)))
                            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                    cx.emit(PromptEvent::Cancelled);
                                }
                            }))
                            .child(
                                Label::new(label_close)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            )
            .child(body)
            .child(footer)
    }
}

impl Render for PromptDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        // Modal overlay: the goto dialog's pattern - scrim, centered panel,
        // Escape closes at the root, focus restored by the shell's handler.
        div()
            .id("prompt-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(self.panel(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{PromptSpec, chosen, split_list};

    #[test]
    fn split_list_trims_and_drops_blanks() {
        assert_eq!(split_list("a, b ,, c"), vec!["a".to_string(), "b".to_string(), "c".to_string()]);
        assert!(split_list(" , ").is_empty());
    }

    #[test]
    fn chosen_keeps_options_order_then_custom() {
        let options = vec!["beta".to_string(), "alpha".to_string()];
        let mut checked = std::collections::BTreeSet::new();
        checked.insert("alpha".to_string());
        let out = chosen(&options, &checked, &["zeta".to_string()], true);
        assert_eq!(out, vec!["alpha".to_string(), "zeta".to_string()]);
    }

    #[test]
    fn confirm_spec_carries_message() {
        let spec = PromptSpec::confirm("Title", "Really?");
        assert_eq!(spec.confirm_message.as_deref(), Some("Really?"));
        assert!(spec.options.is_empty());
    }

    #[test]
    fn text_area_spec_sets_multi_line() {
        let spec = PromptSpec::text_area("Analyze Stack Trace", Some("Trace".into()), "");
        assert!(spec.multi_line);
        assert!(!spec.secret);
        let plain = PromptSpec::text("Title", None, "");
        assert!(!plain.multi_line);
    }
}
