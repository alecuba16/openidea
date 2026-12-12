//! Project Trust: the port of `src/features/project-trust/index.tsx`
//! (TrustDialog + promptForTrust). Opening a project the trust store has
//! no decision for shows the trust dialog over the workbench: Trust
//! Project (or Trust Folder through the checkbox) persists the decision
//! through `project_trust_set` — the same host op the TS
//! `project.trust` action calls — Preview in Restricted Mode opens it
//! untrusted, Don't Open leaves it untrusted too (the shell has no
//! close-project path; see the module report). The workbench banner and
//! the settings page are later lanes; restricted (decided, untrusted)
//! projects open without a prompt, exactly the TS
//! `status.decided -> true` arm.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_host::trust::TrustStatus;
use std::path::Path;

/// The dialog's width, index.tsx Dialog width={600}.
const PANEL_WIDTH: f32 = 600.0;
const ROW_HEIGHT: f32 = 26.0;

/// Whether the boot's trust status needs the prompt, promptForTrust's
/// gating (index.tsx activate: `if (status.decided) return true`): an
/// already-decided project — trusted or restricted — opens as-is, only
/// an undecided one asks.
pub fn needs_prompt(status: &TrustStatus) -> bool {
    !status.trusted && !status.decided
}

/// What the dialog tells the shell about; every variant closes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrustEvent {
    /// project.trust: persist (trusted, folder) through project_trust_set.
    Trusted { folder: bool },
    /// project.previewRestricted: open the project untrusted.
    PreviewRestricted,
    /// project.dontOpen: close without a decision. The TS keeps the
    /// project unopened; the port's single boot project stays open in
    /// Restricted Mode (no close-project path exists in the shell).
    DontOpen,
}

impl EventEmitter<TrustEvent> for TrustOverlay {}

/// The trust dialog entity, the TrustDialog overlay's port.
pub struct TrustOverlay {
    theme: IslandsTheme,
    /// The path shown and decided on, TrustStatus.root.
    root: String,
    /// The parent folder checkbox's state (decide() passes it as
    /// project_trust_set's `folder`).
    folder: bool,
    focus_handle: FocusHandle,
    trust_focus: FocusHandle,
}

impl TrustOverlay {
    pub fn new(root: &Path, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let trust_focus = tabbable(cx);
        window.focus(&trust_focus, cx);
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            root: root.to_string_lossy().into_owned(),
            folder: false,
            focus_handle: cx.focus_handle(),
            trust_focus,
        }
    }

    /// The root the decision applies to.
    pub fn root(&self) -> &str {
        &self.root
    }

    /// The checkbox's state, for tests driving the entity.
    pub fn folder(&self) -> bool {
        self.folder
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            // The dialog owns the key: it closes and consumes it, the same
            // stop the goto dialog's and SE's esc handlers make. Escape is
            // Don't Open (the Dialog's onClose -> project.dontOpen).
            cx.stop_propagation();
            cx.emit(TrustEvent::DontOpen);
        }
    }

    fn button(
        &self,
        id: &'static str,
        label: String,
        primary: bool,
        focus: Option<FocusHandle>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .when_some(focus, |b, f| b.track_focus(&f))
            .h(px(ROW_HEIGHT))
            .px(px(IslandsTheme::SPACING.two))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .text_color(if primary { theme.island() } else { theme.ink_secondary() })
            .when(primary, |b| b.bg(theme.accent()).focus_visible(|s| s.border_1().border_color(theme.focus_ring())))
            .when(!primary, |b| {
                b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            })
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .on_click(move |event: &ClickEvent, window, cx| on_click(event, window, cx))
    }

    fn panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let trust_focus = self.trust_focus.clone();
        let tx = i18n::text_catalogs(cx);
        let folder = self.folder;
        let root = self.root.clone();
        let trust_label = tx.tx(if folder { "Trust Folder" } else { "Trust Project" }, &[]);
        div()
            .id("trust-panel")
            .w(px(PANEL_WIDTH))
            .flex()
            .flex_col()
            .bg(theme.palette.bg_popup)
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.popup))
            .overflow_hidden()
            .shadow_lg()
            // The reference's warning icon column (Dialog icon="warning")
            // renders as the accent's left edge in the port.
            .border_l_2()
            .child(
                div()
                    .id("trust-title")
                    .p(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(tx.tx("Trust and Open Project?", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
            )
            .child(
                div()
                    .id("trust-body")
                    .p(px(spacing.two))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .child(
                        Label::new(root)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Label::new(tx.tx(
                            "Loading, running or building a project may execute potentially malicious code from its build scripts.",
                            &[],
                        ))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(tx.tx(
                            "If you don't trust the source, preview the project in Restricted Mode, where project commands and tools can't run.",
                            &[],
                        ))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                    ),
            )
            .child(
                div()
                    .id("trust-folder-row")
                    .px(px(spacing.two))
                    .pb(px(spacing.one))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(
                        Checkbox::new("trust-folder-check")
                            .checked(folder)
                            .accessibility_label(tx.tx("Trust projects in", &[]))
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.folder = *checked;
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(tx.tx("Trust projects in", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            .child(
                div()
                    .id("trust-buttons")
                    .p(px(spacing.two))
                    .border_t_1()
                    .border_color(theme.hairline())
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(spacing.one))
                    .child(self.button(
                        "trust-preview-button",
                        tx.tx("Preview in Restricted Mode", &[]),
                        false,
                        None,
                        cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(TrustEvent::PreviewRestricted)),
                    ))
                    .child(self.button(
                        "trust-dont-open-button",
                        tx.tx("Don't Open", &[]),
                        false,
                        None,
                        cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(TrustEvent::DontOpen)),
                    ))
                    .child(self.button(
                        "trust-button",
                        trust_label,
                        true,
                        Some(trust_focus),
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            let folder = this.folder;
                            cx.emit(TrustEvent::Trusted { folder });
                        }),
                    )),
            )
    }
}
impl Render for TrustOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        div()
            .id("trust-overlay")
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
    use super::*;

    fn status(root: &str, trusted: bool, decided: bool) -> TrustStatus {
        TrustStatus { root: ide_core::IpcPath::from(root), trusted, decided }
    }

    #[test]
    fn trusted_projects_never_prompt() {
        assert!(!needs_prompt(&status("/p", true, true)));
        assert!(!needs_prompt(&status("/p", true, false)));
    }

    #[test]
    fn undecided_untrusted_projects_prompt() {
        // The boot gate: no decision yet -> the dialog asks.
        assert!(needs_prompt(&status("/p", false, false)));
    }

    #[test]
    fn restricted_projects_open_without_prompt() {
        // promptForTrust's `status.decided -> true` arm: a revoked
        // (restricted) project is already decided, Restricted Mode is its
        // state, no dialog.
        assert!(!needs_prompt(&status("/p", false, true)));
    }
}
