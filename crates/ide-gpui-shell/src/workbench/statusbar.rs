//! Status bar strip (StatusBar.tsx): ~30px on the frame colour, no divider.
//! Shows real host data only: project name left, git branch of the primary
//! repository right when there is one. No invented widgets.

use crate::host::{HostHandle, MAIN_WINDOW};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::IntoElement;
use gpui_kit::{InteractiveElement, ParentElement, Styled, div, px};

/// --h-statusbar (DESIGN.md status bar; 30px measured in the reference).
pub const STATUSBAR_HEIGHT: f32 = 30.0;

/// What the bar renders. `None` means the widget is omitted, never faked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusData {
    pub project: String,
    /// The primary repository's branch; `None` = no repository, and
    /// `Detached` = detached HEAD, both omit the branch widget.
    pub branch: Option<BranchState>,
    /// Caret of the open editor, 0-based (kit convention); `None` = no
    /// editor open, the Ln/Col widget is omitted (StatusBar.tsx hides it
    /// without an editor too).
    pub caret: Option<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchState {
    On(String),
    Detached,
}

impl StatusData {
    pub fn new(project: impl Into<String>, branch: Option<BranchState>) -> Self {
        Self { project: project.into(), branch, caret: None }
    }

    /// Caret readout for the bar; `None` keeps the widget hidden.
    pub fn with_caret(mut self, caret: Option<(u32, u32)>) -> Self {
        self.caret = caret;
        self
    }
}

/// The caret label, 1-based "Ln X, Col Y" like the reference bar (the kit
/// cursor is 0-based, so both parts get +1).
pub fn caret_label(data: &StatusData) -> Option<String> {
    data.caret.map(|(line, col)| format!("Ln {}, Col {}", line + 1, col + 1))
}

/// Reads the current branch of the project's primary Git repository on the
/// host runtime. `Repo::head` is a cheap ref read, the same source the React
/// VCS branch widget serves from; no repository means no branch shown.
pub async fn collect_branch(host: &HostHandle) -> Option<BranchState> {
    // repo head read hits tokio spawn_blocking, so it must run on the host
    // runtime, never a bare GPUI executor thread.
    let handle = host.runtime().clone();
    let inner = host.host().clone();
    let project = inner.project(MAIN_WINDOW).ok()?;
    let head = handle
        .spawn(
            async move { inner.blocking(move || project.repos().primary().map(|repo| repo.head()).transpose()).await },
        )
        .await
        .ok()?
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
    if let Some(caret) = caret_label(data) {
        bar = bar.child(
            Label::new(caret)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_secondary().hsla()),
        );
    }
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
        assert_eq!(STATUSBAR_HEIGHT, 30.0);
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
        assert_eq!(StatusData::default().caret, None);
    }

    #[test]
    fn caret_label_converts_zero_based_kit_to_one_based_display() {
        let caret = StatusData::new("proj", None).with_caret(Some((0, 0)));
        assert_eq!(caret_label(&caret).as_deref(), Some("Ln 1, Col 1"));
        let caret = StatusData::new("proj", None).with_caret(Some((4, 7)));
        assert_eq!(caret_label(&caret).as_deref(), Some("Ln 5, Col 8"));
    }

    #[test]
    fn caret_label_hides_when_no_editor_is_open() {
        assert_eq!(caret_label(&data(None)), None);
        assert_eq!(caret_label(&StatusData::default()), None);
    }
}
