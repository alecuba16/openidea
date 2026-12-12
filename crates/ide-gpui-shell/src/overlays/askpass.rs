//! The askpass credential dialog, the shell port of the reference's
//! `AskpassDialog` (src/features/ssh/AskpassDialog.tsx:13): the oldest
//! pending prompt of the backend askpass queue as a modal. The queue
//! itself is the shell's (askpass.ts's `useAskpass`): `IdeEvent::Askpass`
//! (tag "askpass") enqueues, `AskpassDone` (tag "askpassDone") drops,
//! answers go back through `AskpassServer::answer` and svn's
//! `answer_prompt` (the desktop `ssh_askpass_answer` route, commands/ssh.rs).
//!
//! Confirm prompts (an unknown host key) render Yes/No/Cancel; Secret and
//! Text prompts render the prompt, a masked or plain input, and the
//! "Remember for this host" checkbox for prompts the server marked so (git
//! HTTPS passwords). Escape cancels; focus lands in the input on open.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent,
    ParentElement, Render, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_host::svn;

/// One pending credential prompt (`AskpassPrompt`, askpass.ts:9).
#[derive(Clone, Debug, PartialEq)]
pub struct AskpassPrompt {
    pub id: u64,
    pub prompt: String,
    pub kind: ide_core::event::AskpassKind,
    /// The dialog offers "Remember" (git HTTPS passwords).
    pub remember: bool,
}

/// The dialog title (`askpassTitle`, askpass.ts:50): git asks for HTTPS
/// credentials (a token as the password) as well as ssh; svn's own prompts
/// come here too. The key is a catalog key; callers resolve it through tx.
pub fn askpass_title(kind: ide_core::event::AskpassKind, prompt: &str) -> &'static str {
    let svn_prompt = prompt.starts_with("Subversion ")
        || prompt.starts_with("Client certificate ")
        || prompt.starts_with("Passphrase for client certificate ")
        || prompt.starts_with("Error validating server certificate ")
        || prompt.ends_with("Store the password unencrypted?");
    let https = prompt.contains("http://") || prompt.contains("https://");
    use ide_core::event::AskpassKind as K;
    match kind {
        K::Secret => {
            if is_key_passphrase(prompt) {
                "SSH Key Passphrase"
            } else if https || svn_prompt {
                "Password"
            } else {
                "SSH Password"
            }
        }
        K::Text => {
            if svn_prompt {
                if prompt.starts_with("Subversion username") { "Username" } else { "Subversion" }
            } else if https {
                "Username"
            } else {
                "SSH"
            }
        }
        K::Confirm => "SSH",
    }
}

/// `ssh`'s prompt for a private key's passphrase (asked again after a wrong
/// one), `isKeyPassphrase` in askpass.ts:58.
pub fn is_key_passphrase(prompt: &str) -> bool {
    prompt.starts_with("Enter passphrase for ") || prompt.starts_with("Bad passphrase, try again for ")
}

/// The answer a choice maps to (`askpassAnswer`, askpass.ts:28): the typed
/// text, `yes`/`no` for a confirmation, None when cancelled.
pub fn askpass_answer(kind: ide_core::event::AskpassKind, choice: Option<&str>) -> Option<String> {
    let text = choice?;
    match kind {
        ide_core::event::AskpassKind::Confirm => {
            if text == "yes" || text == "no" {
                Some(text.to_string())
            } else {
                None
            }
        }
        _ => Some(text.to_string()),
    }
}

/// How the dialog tells the shell a prompt was answered or cancelled; the
/// shell routes the answer and drops the prompt from the queue.
#[derive(Clone, Debug, PartialEq)]
pub enum AskpassEvent {
    /// Yes/No/OK: the answer text (`askpass_answer` already mapped) plus
    /// the Remember checkbox's state.
    Answered { id: u64, answer: String, remember: bool },
    /// Cancel or Escape: no answer (the server fails the prompt).
    Cancelled { id: u64 },
}

const PANEL_WIDTH: f32 = 440.0;
/// The Confirm prompt's width (AskpassDialog.tsx: width={480}).
const CONFIRM_WIDTH: f32 = 480.0;
const BUTTON_HEIGHT: f32 = 26.0;

/// The askpass queue the shell owns: prompts wait in order, the head is
/// what the dialog shows (`useAskpass`'s queue).
#[derive(Default)]
pub struct AskpassQueue {
    prompts: Vec<AskpassPrompt>,
}

impl AskpassQueue {
    pub fn enqueue(&mut self, prompt: AskpassPrompt) {
        if !self.prompts.iter().any(|p| p.id == prompt.id) {
            self.prompts.push(prompt);
        }
    }

    pub fn drop_prompt(&mut self, id: u64) {
        self.prompts.retain(|p| p.id != id);
    }

    pub fn head(&self) -> Option<&AskpassPrompt> {
        self.prompts.first()
    }

    pub fn is_empty(&self) -> bool {
        self.prompts.is_empty()
    }
}

/// The rendered dialog over one prompt. The shell re-creates it when the
/// queue head changes (the TS `key={head.id}` remount).
pub struct AskpassDialog {
    prompt: AskpassPrompt,
    input: Entity<InputState>,
    remember: bool,
    focus_handle: FocusHandle,
    ok_focus_handle: FocusHandle,
}

impl EventEmitter<AskpassEvent> for AskpassDialog {}

impl AskpassDialog {
    pub fn new(prompt: AskpassPrompt, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let secret = matches!(prompt.kind, ide_core::event::AskpassKind::Secret);
        let initial = String::new();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(initial, window, cx);
            if secret {
                state = state.masked(true);
            }
            state
        });
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        let remember = prompt.remember;
        Self { prompt, input, remember, focus_handle: cx.focus_handle(), ok_focus_handle: tabbable(cx) }
    }

    /// Focuses the input (Confirm prompts focus Yes, AskpassDialog.tsx's
    /// data-autofocus input).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.prompt.kind, ide_core::event::AskpassKind::Confirm) {
            let ok = self.ok_focus_handle.clone();
            window.focus(&ok, cx);
            return;
        }
        self.input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn submit_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        if text.is_empty() {
            return;
        }
        cx.stop_propagation();
        cx.emit(AskpassEvent::Answered { id: self.prompt.id, answer: text, remember: self.remember });
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(AskpassEvent::Cancelled { id: self.prompt.id });
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            self.cancel(cx);
        }
        if event.keystroke.key == "enter" && matches!(self.prompt.kind, ide_core::event::AskpassKind::Confirm) {
            cx.stop_propagation();
            // Enter on a Confirm prompt answers Yes (the default button).
            cx.emit(AskpassEvent::Answered { id: self.prompt.id, answer: "yes".into(), remember: false });
        }
    }

    fn button(
        &mut self,
        id: &'static str,
        label: &str,
        accent: bool,
        focus: &FocusHandle,
        answer: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = focus.clone();
        let answer = answer.map(str::to_string);
        let prompt_id = self.prompt.id;
        let remember = self.remember;
        let on_key = answer.clone();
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
                let Some(answer) = answer.clone() else {
                    this.cancel(cx);
                    return;
                };
                cx.stop_propagation();
                cx.emit(AskpassEvent::Answered { id: prompt_id, answer, remember });
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    let Some(answer) = on_key.clone() else {
                        this.cancel(cx);
                        return;
                    };
                    cx.emit(AskpassEvent::Answered { id: prompt_id, answer, remember });
                }
            }))
            .child(Label::new(label))
            .into_any_element()
    }
}

impl Render for AskpassDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use ide_core::event::AskpassKind as K;
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let confirm = matches!(self.prompt.kind, K::Confirm);
        let title = if confirm {
            tx.tx("SSH", &[]).to_string()
        } else {
            tx.tx(askpass_title(self.prompt.kind, &self.prompt.prompt), &[]).to_string()
        };
        let prompt_text = self.prompt.prompt.clone();
        let remember_offered = self.prompt.remember && !confirm;

        let mut body = div().id("askpass-body").flex().flex_col().gap(px(spacing.two)).p(px(spacing.two)).child(
            div().id("askpass-prompt").child(
                Label::new(prompt_text)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            ),
        );
        if !confirm {
            let input = self.input.clone();
            body = body.child(
                div()
                    .id("askpass-input-wrap")
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" {
                            cx.stop_propagation();
                            this.submit_text(window, cx);
                        }
                    }))
                    .child(
                        Input::new(&input)
                            .h(px(BUTTON_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            );
            if remember_offered {
                let checked = self.remember;
                // AskpassDialog.tsx:63: the checkbox reads "Save passphrase" for a
                // key passphrase, "Remember for this host" otherwise.
                let key_passphrase = matches!(self.prompt.kind, K::Secret) && is_key_passphrase(&self.prompt.prompt);
                let remember_label = if key_passphrase { "Save passphrase" } else { "Remember for this host" };
                let checkbox = Checkbox::new("askpass-remember")
                    .checked(checked)
                    .label(SharedString::from(tx.tx(remember_label, &[]).to_string()))
                    .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                        this.remember = *checked;
                        cx.notify();
                    }));
                body = body.child(div().id("askpass-remember-row").flex().items_center().child(checkbox));
            }
        }

        let ok_focus = self.ok_focus_handle.clone();
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let no_label = tx.tx("No", &[]).to_string();
        let yes_label = tx.tx("Yes", &[]).to_string();
        let ok_label = tx.tx("OK", &[]).to_string();
        let footer = div()
            .id("askpass-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .child(self.button("askpass-cancel", &cancel_label, false, &tabbable(cx), None, cx));
        let footer =
            if confirm {
                footer
                    .child(self.button("askpass-no", &no_label, false, &tabbable(cx), Some("no"), cx))
                    .child(self.button("askpass-yes", &yes_label, true, &ok_focus, Some("yes"), cx))
            } else {
                let ok = div()
                    .id("askpass-ok")
                    .role(Role::Button)
                    .aria_label(ok_label.clone())
                    .track_focus(&ok_focus)
                    .tab_index(0)
                    .h(px(BUTTON_HEIGHT))
                    .px(px(IslandsTheme::SPACING.three))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .bg(theme.accent())
                    .text_color(theme.palette.fg_on_accent)
                    .hover(|s| s.opacity(0.9))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.submit_text(window, cx)))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            cx.stop_propagation();
                            this.submit_text(window, cx);
                        }
                    }))
                    .child(Label::new(ok_label));
                footer.child(ok)
            };

        let panel = div()
            .id("askpass-panel")
            .w(px(if confirm { CONFIRM_WIDTH } else { PANEL_WIDTH }))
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
                    .id("askpass-header")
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
            .child(body)
            .child(footer);

        div()
            .id("askpass-overlay")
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

/// Routes an answer back the way the desktop command does (commands/ssh.rs):
/// svn's prompts first, then the askpass server. Returns whether any
/// pending prompt consumed it.
pub fn route_answer(
    server: Option<&ide_ssh::askpass::AskpassServer>,
    id: u64,
    answer: Option<String>,
    remember: bool,
) -> bool {
    if svn::answer_prompt(id, answer.clone()) {
        return true;
    }
    server.is_some_and(|server| {
        server.answer(id, answer, remember);
        true
    })
}

#[cfg(test)]
mod tests {
    use super::{AskpassPrompt, AskpassQueue, askpass_answer, askpass_title};
    use ide_core::event::AskpassKind;

    fn prompt(id: u64, kind: AskpassKind, text: &str) -> AskpassPrompt {
        AskpassPrompt { id, prompt: text.into(), kind, remember: false }
    }

    #[test]
    fn title_reads_the_prompt_family() {
        assert_eq!(askpass_title(AskpassKind::Secret, "user@host's password:"), "SSH Password");
        assert_eq!(askpass_title(AskpassKind::Secret, "Password for 'https://github.com':"), "Password");
        assert_eq!(askpass_title(AskpassKind::Text, "Username for 'https://x':"), "Username");
        assert_eq!(askpass_title(AskpassKind::Text, "Subversion username: alice"), "Username");
        assert_eq!(askpass_title(AskpassKind::Text, "Client certificate passphrase:"), "Subversion");
        assert_eq!(askpass_title(AskpassKind::Confirm, "continue connecting (yes/no)?"), "SSH");
    }

    #[test]
    fn key_passphrase_titles_the_dialog() {
        // askpass.ts:58: both spellings ssh prints, also after a wrong one.
        assert_eq!(
            askpass_title(AskpassKind::Secret, "Enter passphrase for key '/home/u/.ssh/id_ed25519':"),
            "SSH Key Passphrase"
        );
        assert_eq!(
            askpass_title(AskpassKind::Secret, "Bad passphrase, try again for key '/k': "),
            "SSH Key Passphrase"
        );
    }

    #[test]
    fn answer_maps_choice_per_kind() {
        assert_eq!(askpass_answer(AskpassKind::Confirm, Some("yes")).as_deref(), Some("yes"));
        assert!(askpass_answer(AskpassKind::Confirm, Some("text")).is_none());
        assert_eq!(askpass_answer(AskpassKind::Secret, Some("hunter2")).as_deref(), Some("hunter2"));
        assert!(askpass_answer(AskpassKind::Secret, None).is_none());
    }

    #[test]
    fn queue_keeps_order_and_dedups() {
        let mut queue = AskpassQueue::default();
        queue.enqueue(prompt(1, AskpassKind::Secret, "p1"));
        queue.enqueue(prompt(1, AskpassKind::Secret, "p1"));
        queue.enqueue(prompt(2, AskpassKind::Confirm, "p2"));
        assert_eq!(queue.head().map(|p| p.id), Some(1));
        queue.drop_prompt(1);
        assert_eq!(queue.head().map(|p| p.id), Some(2));
        queue.drop_prompt(2);
        assert!(queue.is_empty());
    }
}
