//! The GitHub Actions tool window (github/index.ts:433-438
//! registerToolWindow id "githubActions", title "GitHub Actions",
//! anchor "bottom", stripe "onUse", component ActionsToolWindow).
//!
//! ActionsToolWindow.tsx:107-113: while the project has no GitHub
//! connection the window shows the Placeholder "Not connected to a
//! GitHub repository" with a Button "View Pull Requests"
//! (executeAction github.pullRequests). The connected state polls runs
//! (POLL_MS, refreshRuns); no runs backend is ported yet, so the pane
//! stops at the gate: a connected repository keeps an honest inert body.

use crate::github::model::{GateState, GithubModel};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::github::gh_availability;

/// The pane: connection gate plus the not-connected placeholder with its
/// View Pull Requests button; a connected repo shows the inert body.
pub struct GithubActionsPane {
    theme: IslandsTheme,
    pub model: GithubModel,
    focus_handle: FocusHandle,
    pr_button_handle: FocusHandle,
    /// The availability refresh task, kept per the Option<Task<()>> rule.
    _event_task: Option<Task<()>>,
}

/// Convenience constructor mirroring github/list.rs's `github_pane`.
pub fn github_actions_pane(window: &mut Window, cx: &mut App) -> Entity<GithubActionsPane> {
    cx.new(|cx| GithubActionsPane::new(window, cx))
}

impl GithubActionsPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: GithubModel::default(),
            focus_handle: cx.focus_handle(),
            pr_button_handle: cx.focus_handle(),
            _event_task: None,
        }
    }

    /// useOnShown: every show re-checks the connection (the gate alone;
    /// no runs fetch exists to poll).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    gh_availability(&host, WindowRegistry::MAIN, None)
                        .await
                        .map(|a| GateState::from_availability(&a))
                        .unwrap_or_else(GateState::from_error)
                })
                .await;
            let gate = result.unwrap_or_else(|e| GateState::from_error(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update(cx, |pane, cx| {
                pane.model.set_availability(gate);
                cx.notify();
            });
        });
        self._event_task = Some(task);
    }

    /// The pane's root focus handle.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for GithubActionsPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let tx = i18n::text_catalogs(cx);
        let connected = self.model.gate.is_ready();
        let pr_button = div()
            .id("actions-view-prs")
            .role(Role::Button)
            .tab_index(0)
            .track_focus(&self.pr_button_handle.clone())
            .aria_label(tx.tx("View Pull Requests", &[]))
            .flex()
            .items_center()
            .h(px(24.0))
            .px(px(spacing.two))
            .rounded(px(radius.control))
            .text_color(theme.ink_secondary())
            .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(|_: &ClickEvent, _window, _cx| {
                // executeAction github.pullRequests (ActionsToolWindow.tsx:
                // the same action the F1 row runs; the shell drain shows
                // the PR window).
                crate::actions::push(crate::actions::ShellAction::ActivateGithubPullRequests);
            })
            .on_key_down(|event: &KeyDownEvent, _window, _cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    crate::actions::push(crate::actions::ShellAction::ActivateGithubPullRequests);
                }
            })
            .child(
                Label::new(tx.tx("View Pull Requests", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small)),
            );
        let body = if connected {
            // refreshRuns has no ported backend: the connected body says
            // so instead of a fake runs list.
            Label::new(tx.tx("Workflow runs require the GitHub actions backend", &[]))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink_muted())
        } else {
            // ActionsToolWindow.tsx:107-113 Placeholder + Button.
            Label::new(tx.tx("Not connected to a GitHub repository", &[]))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink_muted())
        };
        div()
            .id("github-actions-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.two))
            .child(body)
            .child(pr_button)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_checking_counts_as_not_connected() {
        // Before the first availability answer the pane shows the
        // placeholder (ActionsToolWindow's not-connected state), and a
        // Ready gate flips it to the connected body.
        let mut model = GithubModel::default();
        assert!(!model.gate.is_ready());
        model.set_availability(GateState::MissingBinary);
        assert!(!model.gate.is_ready());
        model.set_availability(GateState::Ready {
            repo: crate::github::model::RepositoryCoordinates { owner: "octocat".into(), name: "Hello-World".into() },
            login: None,
        });
        assert!(model.gate.is_ready());
    }
}
