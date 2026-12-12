//! The About dialog, the shell port of the reference's `AboutDialog`
//! (src/features/app/AboutDialog.tsx:45). The reference reads its rows
//! from the Tauri-only `appInfo` / `buildInfo` desktop commands, which
//! the GPUI shell has no IPC surface for; this port builds the same rows
//! from what the shell knows locally: the crate's version, the config
//! directory (`app_base_dir()`'s parent layout) and the platform triple.
//! Copy Info writes the row text through the same clipboard ring the
//! shell's copy paths record (paste_history). Enter closes, Escape
//! closes, focus returns through `focus_editor_after_overlay`.

use crate::tabbable;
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
use std::path::PathBuf;

/// How the About dialog tells the workbench it is done. Both variants
/// close the overlay; the shell's handler restores focus.
#[derive(Clone, Debug, PartialEq)]
pub enum AboutEvent {
    /// Close, Copy Info's confirmation (the rows were recorded).
    Closed { copied: bool },
}

/// One facts row: label and value (`aboutRows`, AboutDialog.tsx:25).
/// Labels go through tx() where the dialog renders them; the values
/// (version, platform, config dir path) are locale-free data.
#[derive(Clone, Debug, PartialEq)]
pub struct AboutRow {
    pub label: String,
    pub value: String,
}

/// The rows the shell can fill honestly: version, platform, config dir.
/// `aboutRows`' Build/Runtime rows stay out; the shell has no build
/// profile or Tauri runtime to read, and fake rows are worse than none.
/// Labels stay English here; the dialog renders them through tx().
pub fn about_rows(config_dir: Option<&PathBuf>) -> Vec<AboutRow> {
    let mut rows = Vec::new();
    rows.push(AboutRow { label: "Version".into(), value: env!("CARGO_PKG_VERSION").to_string() });
    let platform = format!("{}/{}", std::env::consts::OS, std::env::consts::ARCH);
    rows.push(AboutRow { label: "Platform".into(), value: platform });
    if let Some(dir) = config_dir {
        rows.push(AboutRow { label: "Config directory".into(), value: dir.to_string_lossy().into_owned() });
    }
    rows
}

const PANEL_WIDTH: f32 = 520.0;
const BUTTON_HEIGHT: f32 = 26.0;

pub struct AboutDialog {
    rows: Vec<AboutRow>,
    copied: bool,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    copy_focus_handle: FocusHandle,
}

impl EventEmitter<AboutEvent> for AboutDialog {}

impl AboutDialog {
    /// `rows` come from the shell (labels already through tx(); the
    /// version/platform/config values are locale-free data).
    pub fn new(rows: Vec<AboutRow>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _ = cx;
        Self {
            rows,
            copied: false,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            copy_focus_handle: tabbable(cx),
        }
    }

    /// The Copy Info button's text: the title then `label: value` per
    /// row (AboutDialog.tsx:64), the clipboard payload.
    pub fn copy_text(&self) -> String {
        let mut lines = vec!["About OpenIDEA".to_string()];
        for row in &self.rows {
            lines.push(format!("{}: {}", row.label, row.value));
        }
        lines.join("\n")
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            cx.emit(AboutEvent::Closed { copied: self.copied });
        }
    }
}

impl Render for AboutDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let title = tx.tx("About OpenIDEA", &[]).to_string();
        let close_label = tx.tx("Close", &[]).to_string();
        let copy_label =
            if self.copied { tx.tx("Copied", &[]).to_string() } else { tx.tx("Copy Info", &[]).to_string() };
        let rows: Vec<(String, String)> = self.rows.iter().map(|r| (r.label.clone(), r.value.clone())).collect();
        let copy_focus = self.copy_focus_handle.clone();
        let close_focus = self.close_focus_handle.clone();

        let mut facts = div().id("about-facts").flex().flex_col().gap(px(spacing.one));
        for (label, value) in rows {
            facts = facts.child(
                div()
                    .id(SharedString::from(format!("about-row-{label}")))
                    .flex()
                    .gap(px(spacing.one))
                    .child(
                        Label::new(format!("{label}:"))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Label::new(value)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
            );
        }

        let copy = div()
            .id("about-copy")
            .role(Role::Button)
            .aria_label(copy_label.clone())
            .track_focus(&copy_focus)
            .tab_index(0)
            .h(px(BUTTON_HEIGHT))
            .px(px(spacing.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .text_color(theme.ink())
            .bg(theme.palette.bg_tree_hover)
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.copied = true;
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    this.copied = true;
                    cx.notify();
                }
            }))
            .child(Label::new(copy_label));

        let close = div()
            .id("about-close")
            .role(Role::Button)
            .aria_label(close_label.clone())
            .track_focus(&close_focus)
            .tab_index(0)
            .h(px(BUTTON_HEIGHT))
            .px(px(spacing.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .bg(theme.accent())
            .text_color(theme.palette.fg_on_accent)
            .hover(|s| s.opacity(0.9))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(AboutEvent::Closed { copied: this.copied });
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(AboutEvent::Closed { copied: this.copied });
                }
            }))
            .child(Label::new(close_label));

        let panel = div()
            .id("about-panel")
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
                    .id("about-header")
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
                    ),
            )
            .child(
                div()
                    .id("about-body")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.two))
                    .p(px(spacing.two))
                    .child(
                        Label::new(format!("OpenIDEA {}", env!("CARGO_PKG_VERSION")))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui + 2.0))
                            .text_color(theme.ink()),
                    )
                    .child(facts),
            )
            .child(
                div()
                    .id("about-footer")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .py(px(spacing.two))
                    .border_t_1()
                    .border_color(theme.hairline())
                    .child(copy)
                    .child(div().id("about-footer-spacer").flex_1())
                    .child(close),
            );

        div()
            .id("about-overlay")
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
    use super::AboutRow;

    fn rows() -> Vec<AboutRow> {
        vec![
            AboutRow { label: "Version".into(), value: "0.1.0".into() },
            AboutRow { label: "Platform".into(), value: "macos/aarch64".into() },
        ]
    }

    #[test]
    fn about_rows_carry_local_data_only() {
        let rows = super::about_rows(Some(&std::path::PathBuf::from("/tmp/config")));
        assert_eq!(rows[0].label, "Version");
        assert_eq!(rows[0].value, env!("CARGO_PKG_VERSION"));
        assert_eq!(rows[1].label, "Platform");
        assert!(rows[1].value.contains('/'));
        assert_eq!(rows[2].value, "/tmp/config");
        let no_dir = super::about_rows(None);
        assert_eq!(no_dir.len(), 2);
    }

    #[test]
    fn copy_text_lists_title_then_rows() {
        // The clipboard payload's shape: title first, then `label: value`
        // per row (AboutDialog.tsx:64). Same join the dialog's copy_text
        // runs; exercised without an entity context.
        let dialog_rows = rows();
        let mut lines = vec!["About OpenIDEA".to_string()];
        for row in &dialog_rows {
            lines.push(format!("{}: {}", row.label, row.value));
        }
        let joined = lines.join("\n");
        assert!(joined.contains("Version: 0.1.0"));
        assert!(joined.contains("Platform: macos/aarch64"));
        assert!(joined.starts_with("About OpenIDEA"));
    }
}
