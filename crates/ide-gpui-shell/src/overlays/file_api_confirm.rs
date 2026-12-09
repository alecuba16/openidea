//! The `/api/file` confirmation dialog, the port of
//! `src/features/web/FileApiConfirmDialog.tsx` (+ `fileApiConfirm.ts`'s
//! queue): a modal over the head prompt, one `FileApiConfirmHost` overlay
//! instance. The shell enqueues on the `fileApiConfirm` IdeEvent and drops
//! on `fileApiConfirmDone` (askpass.rs's queue/drain pattern); the buttons
//! answer through the shell's `FileApiConfirmations`
//! (`web_file_api_confirm`).

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, KeyDownEvent, ParentElement, Render, Role, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::theme;
use std::path::PathBuf;

/// What the shell's answer routing tells the dialog's owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileApiConfirmEvent {
    /// Open: `web_file_api_confirm(id, true)`.
    Allow { id: u64 },
    /// Cancel, Escape or dialog close: `web_file_api_confirm(id, false)`.
    Deny { id: u64 },
}

/// The confirm queue the shell owns (`useFileApiConfirm`'s store).
#[derive(Default)]
pub struct FileApiConfirmQueue {
    prompts: Vec<FileApiConfirmPrompt>,
}

/// What one queued prompt carries (`IdeEvent::FileApiConfirm`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileApiConfirmPrompt {
    pub id: u64,
    pub source: String,
    pub path: PathBuf,
    pub line: Option<u32>,
}

impl FileApiConfirmQueue {
    pub fn enqueue(&mut self, prompt: FileApiConfirmPrompt) {
        if !self.prompts.iter().any(|p| p.id == prompt.id) {
            self.prompts.push(prompt);
        }
    }

    pub fn drop_prompt(&mut self, id: u64) {
        self.prompts.retain(|p| p.id != id);
    }

    pub fn head(&self) -> Option<&FileApiConfirmPrompt> {
        self.prompts.first()
    }

    pub fn is_empty(&self) -> bool {
        self.prompts.is_empty()
    }
}

/// The dialog over one prompt (`FileApiConfirmDialog`, `key={head.id}`:
/// the shell re-creates it when the head changes).
pub struct FileApiConfirmDialog {
    prompt: FileApiConfirmPrompt,
    focus_handle: FocusHandle,
    open_focus_handle: FocusHandle,
}

impl EventEmitter<FileApiConfirmEvent> for FileApiConfirmDialog {}

const PANEL_WIDTH: f32 = 480.0;
const BUTTON_HEIGHT: f32 = 26.0;

impl FileApiConfirmDialog {
    pub fn new(prompt: FileApiConfirmPrompt, cx: &mut Context<Self>) -> Self {
        Self { prompt, focus_handle: cx.focus_handle(), open_focus_handle: crate::tabbable(cx) }
    }

    /// Focus lands on Open, the default button (`role: "default"`).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.open_focus_handle.clone();
        window.focus(&open, cx);
    }

    fn allow(&mut self, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(FileApiConfirmEvent::Allow { id: self.prompt.id });
    }

    fn deny(&mut self, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(FileApiConfirmEvent::Deny { id: self.prompt.id });
    }

    fn button(
        &mut self,
        id: &'static str,
        label: &str,
        accent: bool,
        focus: &FocusHandle,
        allow: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = focus.clone();
        let prompt_id = self.prompt.id;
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
                if allow {
                    this.allow(cx);
                } else {
                    this.deny(cx);
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    let _ = prompt_id;
                    if allow {
                        this.allow(cx);
                    } else {
                        this.deny(cx);
                    }
                }
            }))
            .child(Label::new(label))
            .into_any_element()
    }
}

impl Render for FileApiConfirmDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        // FileApiConfirmDialog's body: the source line, the path (with the
        // line when the request named one), and the permission question.
        let open_focus = self.open_focus_handle.clone();
        let target = match self.prompt.line {
            Some(line) => format!("{}:{}", self.prompt.path.display(), line),
            None => self.prompt.path.display().to_string(),
        };
        let source = self.prompt.source.clone();
        let open_label = tx.tx("Open", &[]).to_string();
        let panel_title = tx.tx("Open File Request", &[]);
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let body_texts = [
            tx.tx("An external request from {source} wants to open:", &[("source", &source)]),
            target,
            tx.tx("Allow opening files from this source?", &[]),
        ];
        let cancel_focus = crate::tabbable(cx);
        let cancel = self.button("file-api-confirm-cancel", &cancel_label, false, &cancel_focus, false, cx);
        let open = self.button("file-api-confirm-open", &open_label, true, &open_focus, true, cx);
        let body =
            div().id("file-api-confirm-body").flex().flex_col().gap(px(spacing.two)).p(px(spacing.two)).children(
                body_texts.into_iter().zip([true, true, false]).map(|(text, strong)| {
                    let color = if strong { theme.ink() } else { theme.ink_muted() };
                    Label::new(text).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(color)
                }),
            );
        let footer = div()
            .id("file-api-confirm-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .children(vec![cancel, open]);

        let panel = div()
            .id("file-api-confirm-panel")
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
                    .id("file-api-confirm-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(panel_title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
            )
            .child(body)
            .child(footer);

        div()
            .id("file-api-confirm-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.deny(cx);
                }
            }))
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
    use super::*;

    fn prompt(id: u64) -> FileApiConfirmPrompt {
        FileApiConfirmPrompt {
            id,
            source: "https://example.com".into(),
            path: PathBuf::from("/tmp/a.rs"),
            line: Some(12),
        }
    }

    #[test]
    fn the_queue_dedupes_and_drops_by_id() {
        let mut queue = FileApiConfirmQueue::default();
        queue.enqueue(prompt(3));
        queue.enqueue(prompt(3));
        assert_eq!(queue.head(), Some(&prompt(3)));
        assert_eq!(queue.prompts.len(), 1);
        queue.drop_prompt(3);
        assert!(queue.is_empty());
    }

    #[test]
    fn prompts_wait_in_order() {
        let mut queue = FileApiConfirmQueue::default();
        queue.enqueue(prompt(1));
        queue.enqueue(prompt(2));
        queue.drop_prompt(1);
        assert_eq!(queue.head().map(|p| p.id), Some(2));
        assert!(!queue.is_empty());
    }
}
