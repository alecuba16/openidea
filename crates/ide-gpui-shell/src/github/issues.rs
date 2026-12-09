//! The GitHub Issues tool window (github/index.ts:421-431 registerToolWindow
//! id "githubIssues", title "GitHub Issues", anchor "left", order 3,
//! stripe "onUse", component IssuesToolWindow, headerContent
//! IssuesHeaderTabs, headerActions IssuesHeaderActions).
//!
//! The issues backend is not ported yet: the port's github/ module family
//! covers pull requests only (list.rs, model.rs). The pane reuses the
//! connection gate (gh_availability through GithubModel's GateState) and
//! renders the gate states honestly; the list body stays an inert empty
//! panel until an issue search op exists.

use crate::github::model::{GateState, GithubModel};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::github::gh_availability;

/// The pane: connection gate plus an inert list panel. The gate mirrors
/// GithubConnectionGate.tsx's states; the list is IssuesListPanel.tsx:201
/// without its rows (no backend).
pub struct GithubIssuesPane {
    theme: IslandsTheme,
    /// The gate state only; the issues search itself is absent, so the
    /// model never carries issue rows.
    pub model: GithubModel,
    focus_handle: FocusHandle,
    refresh_handle: FocusHandle,
    /// The availability refresh task, kept per the Option<Task<()>> rule.
    _event_task: Option<Task<()>>,
}

/// Convenience constructor mirroring github/list.rs's `github_pane`.
pub fn github_issues_pane(window: &mut Window, cx: &mut App) -> Entity<GithubIssuesPane> {
    cx.new(|cx| GithubIssuesPane::new(window, cx))
}

impl GithubIssuesPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: GithubModel::default(),
            focus_handle: cx.focus_handle(),
            refresh_handle: cx.focus_handle(),
            _event_task: None,
        }
    }

    /// useOnShown (IssuesToolWindow.tsx): every show re-checks the
    /// connection; without an issue search op the refresh stops at the
    /// gate answer.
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

    /// The gate surface: GithubConnectionGate.tsx:286,300 Checking state
    /// ("Connecting to GitHub…" with a spinner); the ready state shows
    /// the inert list panel, the unavailable states their honest message
    /// (the same titles the PR pane's render_gate uses).
    fn render_gate(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        match &self.model.gate {
            GateState::Checking => div()
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(tx.tx("Connecting to GitHub…", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element(),
            GateState::Ready { repo, .. } => {
                // The list panel exists but no issue search op answers it;
                // the empty state says so instead of a fake list.
                let placeholder = tx.tx("Issues list requires the GitHub issues backend", &[]).to_string();
                div()
                    .id("issues-list-panel")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .p(px(spacing.two))
                    .child(
                        Label::new(SharedString::from(repo.name_with_owner()))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(placeholder)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    )
                    .into_any_element()
            }
            GateState::MissingBinary => self.render_unavailable(
                cx,
                "GitHub CLI is not installed",
                format!(
                    "{} gh {} gh auth login.",
                    tx.tx("Pull requests use the", &[]),
                    tx.tx("command line tool. Install it, then run", &[]),
                ),
            ),
            GateState::GitIntegrationDisabled => self.render_unavailable(
                cx,
                "Git integration is disabled",
                "Enable Git integration in Settings › Version Control › Git to view pull requests.".to_owned(),
            ),
            GateState::Unauthenticated { .. } => self.render_unavailable(
                cx,
                "Not logged in to GitHub",
                "Sign in with GitHub CLI to view and review pull requests.".to_owned(),
            ),
            GateState::NotGitHub { message } => self.render_unavailable(cx, "No GitHub repository", message.clone()),
            GateState::Error { message } => self.render_unavailable(cx, "Could not reach GitHub", message.clone()),
        }
    }

    /// The unavailable gate states with the Retry button of the PR pane's
    /// gate (GithubConnectionGate.tsx's retry).
    fn render_unavailable(&self, cx: &mut Context<Self>, title: &str, hint: String) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let tx = i18n::text_catalogs(cx);
        div()
            .flex_1()
            .p(px(spacing.two))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .child(
                Label::new(tx.tx(title, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(tx.tx(&hint, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted()),
            )
            .child(
                div()
                    .id("issues-retry")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.refresh_handle.clone())
                    .aria_label(tx.tx("Retry", &[]))
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .rounded(px(radius.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _e: &ClickEvent, _window, cx| pane.refresh(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            pane.refresh(cx);
                        }
                    }))
                    .child(
                        Label::new(tx.tx("Retry", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .into_any_element()
    }
}

impl Render for GithubIssuesPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("github-issues-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_gate(cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_starts_checking_and_a_ready_repo_flips_it() {
        // GithubConnectionGate.tsx: the availability is null before the
        // first answer, so the pane's gate starts Checking; a Ready answer
        // flips it and clears nothing else (the model has no issue rows).
        let mut model = GithubModel::default();
        assert_eq!(model.gate, GateState::Checking);
        model.set_availability(GateState::Ready {
            repo: crate::github::model::RepositoryCoordinates { owner: "octocat".into(), name: "Hello-World".into() },
            login: None,
        });
        assert!(model.gate.is_ready());
        assert!(model.rows.is_empty());
    }
}
