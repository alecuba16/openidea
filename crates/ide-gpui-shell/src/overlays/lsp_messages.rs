//! The language-server question dialog, the shell port of the reference's
//! `lsp-messages` feature (src/features/lsp-messages/index.ts): a server's
//! `window/showMessageRequest` question (Dart's rename warning) as a modal
//! with one button per action. The event carries a 20s recv timeout
//! (ide-lsp handler.rs:553-600), so `IdeEvent::LspMessageRequest` (tag
//! "lspMessageRequest") enqueues, `LspMessageRequestDone` (tag
//! "lspMessageRequestDone") drops; answers go back through the
//! `lsp_message_request_answer` op, which forwards to
//! `ide_lsp::answer_message_request` (ops/lsp.rs:2552).
//!
//! The server may already offer its own Cancel action; only when it does
//! not, the dialog adds its own Cancel button (index.ts:27). Escape
//! dismisses (choice None, the server cancels). Focus lands on the first
//! action on open.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Styled, Window, div, px,
};

/// One pending server question (`lspMessageRequest`, index.ts:18).
#[derive(Clone, Debug, PartialEq)]
pub struct LspQuestion {
    pub id: u32,
    pub server: String,
    pub message: String,
    pub actions: Vec<String>,
}

/// Whether the dialog adds its own Cancel (index.ts:27): skipped when an
/// action already reads Cancel, the server offers its own.
pub fn needs_cancel(actions: &[String]) -> bool {
    !actions.iter().any(|a| a.to_ascii_lowercase().contains("cancel"))
}

/// How the dialog tells the shell a question was answered or dismissed; the
/// shell routes the choice to `lsp_message_request_answer` (None cancels).
#[derive(Clone, Debug, PartialEq)]
pub enum LspQuestionEvent {
    Answered { id: u32, choice: Option<String> },
    Dismissed { id: u32 },
}

/// The question queue the shell owns: questions wait in order, the head is
/// what the dialog shows.
#[derive(Default)]
pub struct LspQuestionQueue {
    questions: Vec<LspQuestion>,
}

impl LspQuestionQueue {
    pub fn enqueue(&mut self, question: LspQuestion) {
        if !self.questions.iter().any(|q| q.id == question.id) {
            self.questions.push(question);
        }
    }

    pub fn drop_question(&mut self, id: u32) {
        self.questions.retain(|q| q.id != id);
    }

    pub fn head(&self) -> Option<&LspQuestion> {
        self.questions.first()
    }
}

const PANEL_WIDTH: f32 = 440.0;
const BUTTON_HEIGHT: f32 = 26.0;

/// The rendered dialog over one question; the shell re-creates it when the
/// queue head changes (the TS ask's per-id dialog).
pub struct LspQuestionDialog {
    question: LspQuestion,
    focus_handle: FocusHandle,
    first_action_focus: FocusHandle,
}

impl EventEmitter<LspQuestionEvent> for LspQuestionDialog {}

impl LspQuestionDialog {
    pub fn new(question: LspQuestion, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _ = window;
        Self { question, focus_handle: cx.focus_handle(), first_action_focus: tabbable(cx) }
    }

    /// Focuses the first action (the primary button, index.ts:21).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.first_action_focus.clone();
        window.focus(&focus, cx);
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(LspQuestionEvent::Dismissed { id: self.question.id });
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            self.dismiss(cx);
        }
        if event.keystroke.key == "enter" {
            cx.stop_propagation();
            // Enter answers the first action (the primary button).
            cx.emit(LspQuestionEvent::Answered {
                id: self.question.id,
                choice: self.question.actions.first().cloned(),
            });
        }
    }

    fn button(
        &mut self,
        id: &'static str,
        label: &str,
        accent: bool,
        focus: &FocusHandle,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = focus.clone();
        let question_id = self.question.id;
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .track_focus(&focus)
            .tab_index(0)
            .h(px(BUTTON_HEIGHT))
            .px(px(IslandsTheme::SPACING.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .when(accent, |s| s.bg(theme.accent()).text_color(theme.palette.fg_on_accent))
            .when(!accent, |s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
            .hover(|s| if accent { s.opacity(0.9) } else { s.bg(theme.palette.bg_stripe_hover) })
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                cx.stop_propagation();
                cx.emit(LspQuestionEvent::Answered {
                    id: question_id,
                    choice: this.question.actions.get(index).cloned(),
                });
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(LspQuestionEvent::Answered {
                        id: question_id,
                        choice: this.question.actions.get(index).cloned(),
                    });
                }
            }))
            .child(Label::new(label))
            .into_any_element()
    }
}

impl Render for LspQuestionDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;

        let first_focus = self.first_action_focus.clone();
        let mut footer = div()
            .id("lsp-question-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline());
        // The server's own Cancel is a real action (an answer); only add the
        // dialog's own dismiss-Cancel when none reads Cancel (index.ts:27).
        if needs_cancel(&self.question.actions) {
            footer = footer.child(self.button("lsp-question-cancel", "Cancel", false, &tabbable(cx), usize::MAX, cx));
        }
        let actions: Vec<String> = self.question.actions.clone();
        for (index, action) in actions.iter().enumerate() {
            let focus = if index == 0 { first_focus.clone() } else { tabbable(cx) };
            footer = footer.child(self.button("lsp-question-action", action, index == 0, &focus, index, cx));
        }

        let panel = div()
            .id("lsp-question-panel")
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
                    .id("lsp-question-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(self.question.server.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
            )
            .child(
                div().id("lsp-question-body").flex().flex_col().gap(px(spacing.two)).p(px(spacing.two)).child(
                    Label::new(self.question.message.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                ),
            )
            .child(footer);

        div()
            .id("lsp-question-overlay")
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
    use super::{LspQuestion, LspQuestionQueue, needs_cancel};

    #[test]
    fn cancel_added_only_when_server_has_none() {
        assert!(needs_cancel(&["Rename Anyway".into(), "Skip".into()]));
        assert!(!needs_cancel(&["Rename Anyway".into(), "Cancel".into()]));
    }

    #[test]
    fn queue_keeps_order_and_dedups() {
        let mut queue = LspQuestionQueue::default();
        queue.enqueue(LspQuestion { id: 1, server: "dart".into(), message: "m1".into(), actions: vec!["Ok".into()] });
        queue.enqueue(LspQuestion { id: 1, server: "dart".into(), message: "m1".into(), actions: vec!["Ok".into()] });
        queue.enqueue(LspQuestion { id: 2, server: "dart".into(), message: "m2".into(), actions: vec![] });
        assert_eq!(queue.head().map(|q| q.id), Some(1));
        queue.drop_question(1);
        assert_eq!(queue.head().map(|q| q.id), Some(2));
        queue.drop_question(2);
        assert!(queue.head().is_none());
    }
}
