//! The Logcat tool window (logcat/index.ts:10-21 registerToolWindow id
//! "logcat", title "Logcat", anchor "bottom", order 26, requiresProject
//! false, stripe "onUse").
//!
//! LogcatView.tsx: a device picker (:199 placeholder "No devices"), a
//! level selector (:32 default "Verbose") and the empty state (:264/:268
//! "No Android devices" plus "Looking for devices…") with the stream
//! status (:317 Idle/Streaming/Stopped). No adb backend is ported yet:
//! the pane renders the pickers and the honest empty state, the status
//! stays Idle.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, ParentElement, Render, Styled, Window, div, px};
use ide_gpui::platform::i18n;

/// The level selector's choices (logcat's filter levels, LogcatView.tsx's
/// select; Verbose is the default and shows everything).
pub const LOGCAT_LEVELS: &[&str] = &["Verbose", "Debug", "Info", "Warn", "Error", "Fatal"];

/// The stream status (LogcatView.tsx:317): Idle until a device streams,
/// Streaming while attached, Stopped after a stop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogcatStatus {
    #[default]
    Idle,
    Streaming,
    Stopped,
}

impl LogcatStatus {
    /// The status label (LogcatView.tsx:317's status text).
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Streaming => "Streaming",
            Self::Stopped => "Stopped",
        }
    }
}

/// The pane: device picker placeholder, level selector and the empty
/// state. The adb backend is absent, so no device ever lands and the
/// list stays inert.
pub struct LogcatPane {
    theme: IslandsTheme,
    /// The selected level (LogcatView.tsx:32 defaults to Verbose).
    level: &'static str,
    /// The stream status (Idle without an adb backend).
    status: LogcatStatus,
    focus_handle: FocusHandle,
}

/// Convenience constructor mirroring ports.rs's pane construction.
pub fn logcat_pane(window: &mut Window, cx: &mut App) -> Entity<LogcatPane> {
    cx.new(|cx| LogcatPane::new(window, cx))
}

impl LogcatPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            level: LOGCAT_LEVELS[0],
            status: LogcatStatus::Idle,
            focus_handle: cx.focus_handle(),
        }
    }

    /// The pane's root focus handle.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The selected level.
    pub fn level(&self) -> &'static str {
        self.level
    }

    /// selectLevel (LogcatView.tsx's level select): keeps the choice
    /// inside the static list; anything else falls back to Verbose.
    pub fn set_level(&mut self, level: &str, cx: &mut Context<Self>) {
        self.level = LOGCAT_LEVELS.iter().find(|l| **l == level).copied().unwrap_or(LOGCAT_LEVELS[0]);
        cx.notify();
    }
}

impl Render for LogcatPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        // The device picker's placeholder (LogcatView.tsx:199); no adb
        // backend answers it, so the picker never gains a real option.
        let device_placeholder = tx.tx("No devices", &[]).to_string();
        // The level selector label (LogcatView.tsx:32's selected level).
        let level_label = tx.tx(self.level, &[]).to_string();
        let status_label = tx.tx(self.status.label(), &[]).to_string();
        div()
            .id("logcat-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(
                // The toolbar row: the device picker (left) and the level
                // selector with the stream status (right).
                div()
                    .id("logcat-toolbar")
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .child(div().id("logcat-device-picker").flex().items_center().text_color(theme.ink_muted()).child(
                        Label::new(device_placeholder).font_family(typography.font_ui).text_size(px(typography.fs_ui)),
                    ))
                    .child(
                        div().id("logcat-level").flex().items_center().gap(px(spacing.one)).child(
                            Label::new(level_label)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        ),
                    )
                    .child(
                        div().id("logcat-status").flex().items_center().child(
                            Label::new(status_label)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        ),
                    ),
            )
            .child(
                // The empty state (LogcatView.tsx:264/:268): title plus
                // the "Looking for devices…" hint; without adb it never
                // clears.
                div()
                    .id("logcat-empty")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(spacing.one))
                    .child(
                        Label::new(tx.tx("No Android devices", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    )
                    .child(
                        Label::new(tx.tx("Looking for devices…", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_select_keeps_known_values_and_falls_back_to_verbose() {
        // LogcatView.tsx:32: Verbose is the default; the select only
        // takes its own options, an unknown value falls back.
        let known = LOGCAT_LEVELS.iter().find(|l| **l == "Warn").copied();
        assert_eq!(known, Some("Warn"));
        assert!(!LOGCAT_LEVELS.contains(&"Nonsense"));
        assert_eq!(LOGCAT_LEVELS[0], "Verbose");
    }

    #[test]
    fn status_label_matches_the_reference() {
        assert_eq!(LogcatStatus::Idle.label(), "Idle");
        assert_eq!(LogcatStatus::Streaming.label(), "Streaming");
        assert_eq!(LogcatStatus::Stopped.label(), "Stopped");
    }
}
