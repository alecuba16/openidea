//! The What's New surface, the shell port of the reference's `WhatsNewPage`
//! (src/features/whats-new/WhatsNew.tsx:29): the release notes of one
//! version, its header, its body, and the "Open Release Page" fallback.
//! The desktop workbench reads the notes from the install's manifest
//! (`app_release_notes`, a Tauri-only command, window.rs:918); the shell's
//! op layer has no manifest reader, so the dialog shows the recorded notes
//! when the shell passes them and an honest notice otherwise, with the
//! release page as the reference's fallback button (`noNotes`, :79).
//! Rendering markdown is out of scope here: the notes land as plain text.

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

/// The releases page the fallback button opens (`RELEASES`, WhatsNew.tsx:15).
pub const RELEASES: &str = "https://github.com/l0ng-ai/openidea/releases";

/// The release page of one version (`releasePage`, WhatsNew.tsx:18).
pub fn release_page(version: &str) -> String {
    if version.is_empty() { RELEASES.to_string() } else { format!("{RELEASES}/tag/v{version}") }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WhatsNewEvent {
    /// The Open Release Page button: open this URL in the browser.
    OpenReleasePage(String),
    /// Escape or Close.
    Closed,
}

const PANEL_WIDTH: f32 = 560.0;
const BODY_HEIGHT: f32 = 320.0;
const BUTTON_HEIGHT: f32 = 26.0;

pub struct WhatsNewDialog {
    /// The version whose notes these are (`version`, WhatsNew.tsx:34).
    version: String,
    /// The recorded notes in the current language, when the shell has any.
    notes: Option<String>,
    focus_handle: FocusHandle,
}

impl EventEmitter<WhatsNewEvent> for WhatsNewDialog {}

impl WhatsNewDialog {
    pub fn new(version: String, notes: Option<String>, cx: &mut Context<Self>) -> Self {
        Self { version, notes, focus_handle: cx.focus_handle() }
    }

    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.focus_handle.clone();
        window.focus(&handle, cx);
    }

    fn handle_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            cx.emit(WhatsNewEvent::Closed);
        }
    }
}

impl Render for WhatsNewDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let title = tx.tx("What's New", &[]).to_string();
        let version_line = tx.tx("OpenIDEA {version}", &[("version", &self.version)]).to_string();
        let notes = self.notes.clone().unwrap_or_default();
        let has_notes = !notes.trim().is_empty();
        let no_notes_label = tx.tx("There are no release notes for this version.", &[]).to_string();
        let open_page_label = tx.tx("Open Release Page", &[]).to_string();
        let close_label = tx.tx("Close", &[]).to_string();
        let release_url = release_page(&self.version);
        let notes_text = notes.clone();

        let body_child = if has_notes {
            div().id("whatsnew-notes").overflow_y_scroll().child(
                Label::new(notes_text)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
        } else {
            // The shell has no manifest reader: the notes stay unfetched, so
            // the notice is the honest "no notes" fallback, not "loading".
            div().id("whatsnew-empty").flex().flex_col().gap(px(spacing.two)).child(
                Label::new(no_notes_label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
            )
        };

        let footer = div()
            .id("whatsnew-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .id("whatsnew-open-page")
                    .role(Role::Button)
                    .aria_label(open_page_label.clone())
                    .tab_index(0)
                    .h(px(BUTTON_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                    .bg(theme.palette.bg_tree_hover)
                    .text_color(theme.ink())
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click({
                        let url = release_url.clone();
                        cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.emit(WhatsNewEvent::OpenReleasePage(url.clone()));
                        })
                    })
                    .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            cx.stop_propagation();
                            cx.emit(WhatsNewEvent::OpenReleasePage(release_url.clone()));
                        }
                    }))
                    .child(
                        Label::new(open_page_label.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            )
            .child(
                div()
                    .id("whatsnew-close")
                    .role(Role::Button)
                    .aria_label(close_label.clone())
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
                        cx.emit(WhatsNewEvent::Closed);
                    }))
                    .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            cx.stop_propagation();
                            cx.emit(WhatsNewEvent::Closed);
                        }
                    }))
                    .child(Label::new(close_label).font_family(typography.font_ui).text_size(px(typography.fs_ui))),
            );

        div()
            .id("whatsnew-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| this.handle_key(event, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("whatsnew-panel")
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
                            .id("whatsnew-header")
                            .flex()
                            .flex_col()
                            .gap(px(spacing.half))
                            .px(px(spacing.two))
                            .py(px(spacing.two))
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(SharedString::from(title))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_input_large))
                                    .text_color(theme.ink()),
                            )
                            .child(
                                Label::new(version_line)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    )
                    .child(
                        div()
                            .id("whatsnew-body")
                            .h(px(BODY_HEIGHT))
                            .overflow_y_scroll()
                            .px(px(spacing.two))
                            .py(px(spacing.two))
                            .child(body_child),
                    )
                    .child(footer),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{RELEASES, release_page};

    #[test]
    fn release_page_is_tagged_for_a_version() {
        assert_eq!(release_page("1.2.0"), format!("{RELEASES}/tag/v1.2.0"));
        assert_eq!(release_page(""), RELEASES);
    }
}
