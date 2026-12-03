//! Status bar strip (StatusBar.tsx): ~28px on the frame colour, no divider.
//! Shows real host data only: project name left, git branch of the primary
//! repository right when there is one. No invented widgets.

use crate::host::{HostHandle, MAIN_WINDOW};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::IntoElement;
use gpui_kit::{InteractiveElement, ParentElement, Styled, div, px};

/// --h-statusbar (DESIGN.md status bar; 28px in the spike build).
pub const STATUSBAR_HEIGHT: f32 = 28.0;

/// What the bar renders. `None` means the widget is omitted, never faked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusData {
    pub project: String,
    /// The primary repository's branch; `None` = no repository, and
    /// `Detached` = detached HEAD, both omit the branch widget.
    pub branch: Option<BranchState>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchState {
    On(String),
    Detached,
}

impl StatusData {
    pub fn new(project: impl Into<String>, branch: Option<BranchState>) -> Self {
        Self { project: project.into(), branch }
    }
}

/// Reads the current branch of the project's primary Git repository on the
/// host runtime. `Repo::head` is a cheap ref read, the same source the React
/// VCS branch widget serves from; no repository means no branch shown.
pub async fn collect_branch(host: &HostHandle) -> Option<BranchState> {
    let project = host.host().project(MAIN_WINDOW).ok()?;
    let host = host.host().clone();
    let head = host
        .blocking(move || {
            project
                .repos()
                .primary()
                .map(|repo| repo.head())
                .transpose()
        })
        .await
        .ok()??;
    match head.0 {
        Some(name) => Some(BranchState::On(name)),
        None => Some(BranchState::Detached),
    }
}

/// The right-side label text: the branch name, or nothing (detached HEAD or
/// no repository render no branch widget, like the React fallback rules).
pub fn branch_label(data: &StatusData) -> Option<String> {
    match &data.branch {
        Some(BranchState::On(name)) => Some(name.clone()),
        _ => None,
    }
}

/// Renders the strip.
pub fn status_bar(theme: IslandsTheme, data: &StatusData) -> impl IntoElement {
    let typography = IslandsTheme::TYPOGRAPHY;
    let spacing = IslandsTheme::SPACING;
    let mut bar = div()
        .id("status-bar")
        .flex()
        .flex_none()
        .h(px(STATUSBAR_HEIGHT))
        .items_center()
        .px(px(spacing.two + spacing.two))
        .child(
            Label::new(data.project.clone())
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_muted().hsla()),
        )
        .child(div().id("status-spacer").flex_1());
    if let Some(branch) = branch_label(data) {
        bar = bar.child(
            Label::new(branch)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_secondary().hsla()),
        );
    }
    bar
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(branch: Option<BranchState>) -> StatusData {
        StatusData::new("proj", branch)
    }

    #[test]
    fn statusbar_height_matches_design() {
        assert_eq!(STATUSBAR_HEIGHT, 28.0);
    }

    #[test]
    fn branch_label_shows_only_a_real_branch_name() {
        assert_eq!(branch_label(&data(Some(BranchState::On("main".into())))).as_deref(), Some("main"));
        assert_eq!(branch_label(&data(Some(BranchState::Detached))), None);
        assert_eq!(branch_label(&data(None)), None);
    }

    #[test]
    fn default_status_data_is_empty_honest() {
        assert_eq!(StatusData::default(), StatusData::new("", None));
    }
}