//! The compare tab of the Git tool window (compareTool.tsx): the
//! ComparisonTree's file list for one comparison, `vcs_compare_scope`
//! resolving the selection's repositories and `vcs_compare_paths`
//! listing each repository's changed files against a revision. A file
//! row opens its revision-vs-worktree diff (the shell routes the event).

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, ParentElement, Render, Styled, Task, Window,
    div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use std::path::PathBuf;
use std::sync::Arc;

/// One comparison open in the tab, compareTool's CompareTab: the revision
/// label, the compared paths' scope and the loaded result.
#[derive(Clone, Debug)]
pub struct Comparison {
    /// The revision label the title shows (comparisonTitle's from.label).
    pub from_label: String,
    /// The revision `vcs_compare_paths` compares against.
    pub revision: String,
    /// None = the working tree (comparisonTitle's `to` arm).
    pub to_revision: Option<String>,
    /// The compared paths (the tree selection or the dialog's picks).
    pub paths: Vec<PathBuf>,
    /// The scope `vcs_compare_scope` resolved; None before the load.
    pub scope: Option<ide_vcs::CompareScope>,
    /// Each repository's changed files (CompareResult.repositories);
    /// None before the load.
    pub files: Option<Vec<ide_vcs::RepositoryComparison>>,
    /// The skipped paths banner's data (CompareResult.skipped_paths).
    pub skipped_paths: Vec<PathBuf>,
}

/// comparisonTitle (compareTool.tsx:43-46). Pure, unit-testable.
pub fn comparison_title(from: &str, to: Option<&str>) -> String {
    match to {
        Some(to) => format!("Changes between {from} and {to}"),
        None => format!("Changes between {from} and Local Working Tree"),
    }
}

/// The event the shell reacts to: a file row's diff opens.
pub enum CompareToolEvent {
    /// The file's revision-vs-worktree diff (the working-tree arm) or its
    /// two-revision pair (Get/swap stay out of this lane).
    OpenFileDiff { path: String, kind: ide_vcs::ChangeKind, root: PathBuf },
}

impl EventEmitter<CompareToolEvent> for CompareTool {}

/// One file row of the tree, WorkingTreeChange joined to its repository
/// root (the row's path is repository-relative).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareFileRow {
    /// Repository root, for the shell's join.
    pub root: PathBuf,
    pub path: String,
    pub kind: ide_vcs::ChangeKind,
}

/// CompareResult → the pane's rows. Pure, unit-testable.
pub fn compare_rows(result: &ide_vcs::CompareResult) -> Vec<CompareFileRow> {
    let mut rows = Vec::new();
    for repo in &result.repositories {
        for file in &repo.files {
            rows.push(CompareFileRow { root: repo.root.0.clone(), path: file.path.clone(), kind: file.kind });
        }
    }
    rows
}

/// The compare tool-window tab (ComparisonTree over CompareResult).
pub struct CompareTool {
    theme: IslandsTheme,
    comparison: Comparison,
    state: ComparisonState,
    focus_handle: FocusHandle,
    _load: Option<Task<()>>,
}

/// The tab's honest states, the shell's VcsState shape.
#[derive(Clone, Debug, PartialEq)]
enum ComparisonState {
    Loading,
    Loaded,
    Failed(String),
}

impl CompareTool {
    /// Opens one comparison: the scope resolves first, then the file list
    /// loads over it (compareTool's show: vcs_compare_scope + the
    /// comparisonRevisionFiles family).
    pub fn new(
        host: Arc<ide_host::Host>,
        comparison: Comparison,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            comparison,
            state: ComparisonState::Loading,
            focus_handle: cx.focus_handle(),
            _load: None,
        };
        this.load(host, cx);
        this
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The comparison's data for asserts.
    pub fn comparison(&self) -> &Comparison {
        &self.comparison
    }

    /// The compared revision `vcs_compare_paths` used (the RepositoryComparison's
    /// resolved commit, when the load landed).
    pub fn compare_revision(&self) -> String {
        self.comparison
            .files
            .as_ref()
            .and_then(|repos| repos.iter().find_map(|repo| repo.revision.clone()))
            .unwrap_or_else(|| self.comparison.revision.clone())
    }

    fn load(&mut self, host: Arc<ide_host::Host>, cx: &mut Context<Self>) {
        let paths = self.comparison.paths.clone();
        let revision = self.comparison.revision.clone();
        let request = ide_gpui::platform::ipc::next_request_id();
        self.state = ComparisonState::Loading;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let scope = ide_host::ops::vcs::vcs_compare_scope(&host, WindowRegistry::MAIN, paths.clone()).await;
            let _ = this.update(cx, |this: &mut Self, cx| match scope {
                Ok(scope) => {
                    this.comparison.scope = Some(scope);
                    cx.notify();
                }
                Err(e) => {
                    this.state = ComparisonState::Failed(e.message.clone());
                    cx.notify();
                }
            });
            let result =
                ide_host::ops::vcs::vcs_compare_paths(&host, WindowRegistry::MAIN, paths, revision, None, request)
                    .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.state = match result {
                    Ok(result) => {
                        this.comparison.skipped_paths = result.skipped_paths.iter().map(|p| p.0.clone()).collect();
                        this.comparison.files = Some(result.repositories.clone());
                        ComparisonState::Loaded
                    }
                    Err(e) => ComparisonState::Failed(e.message.clone()),
                };
                cx.notify();
            });
        }));
    }

    /// The loaded rows in display order; empty until the load lands.
    fn rows(&self) -> Vec<CompareFileRow> {
        self.comparison
            .files
            .as_ref()
            .map(|repos| compare_rows(&ide_vcs::CompareResult { repositories: repos.clone(), skipped_paths: vec![] }))
            .unwrap_or_default()
    }

    /// The tab's title, comparisonTitle through the catalogs.
    pub fn tab_title(&self, cx: &gpui_kit::gpui::App) -> String {
        i18n::text_catalogs(cx)
            .tx(&comparison_title(&self.comparison.from_label, self.comparison.to_revision.as_deref()), &[])
    }
}

impl Render for CompareTool {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let title = self.tab_title(cx);
        let mut body = match &self.state {
            ComparisonState::Loading => div().id("compare-loading").flex_1().p(px(spacing.two)).child(
                Label::new(t.tx("Loading…", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            ),
            ComparisonState::Failed(e) => div().id("compare-error").flex_1().p(px(spacing.two)).child(
                Label::new(e.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger()),
            ),
            ComparisonState::Loaded => {
                let rows = self.rows();
                if rows.is_empty() {
                    div().id("compare-empty").flex_1().p(px(spacing.two)).child(
                        Label::new(t.tx("No comparison", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    )
                } else {
                    let mut list = div().id("compare-rows").flex_1().min_h_0().overflow_y_scroll().flex().flex_col();
                    for (idx, row) in rows.iter().enumerate() {
                        let file = row.clone();
                        let event_file = row.clone();
                        list = list.child(
                            div()
                                .id(SharedString::from(format!("compare-row-{idx}")))
                                .h(px(crate::history::row_height(&self.theme)))
                                .px(px(spacing.two))
                                .flex()
                                .items_center()
                                .gap(px(spacing.one))
                                .overflow_hidden()
                                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                    cx.emit(CompareToolEvent::OpenFileDiff {
                                        path: event_file.path.clone(),
                                        kind: event_file.kind,
                                        root: event_file.root.clone(),
                                    });
                                }))
                                .child(
                                    Label::new(crate::history::kind_key(file.kind))
                                        .id(SharedString::from(format!("compare-row-{idx}-kind")))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint()),
                                )
                                .child(
                                    Label::new(file.path.clone())
                                        .id(SharedString::from(format!("compare-row-{idx}-path")))
                                        .font_family(typography.font_mono)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink()),
                                ),
                        );
                    }
                    list
                }
            }
        };
        // The skipped paths (selection content outside repositories) show as
        // a banner above the list, CompareResult.skipped_paths.
        if !self.comparison.skipped_paths.is_empty() {
            let skipped =
                self.comparison.skipped_paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
            body = div()
                .id("compare-body")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("compare-skipped")
                        .flex_none()
                        .px(px(spacing.two))
                        .py(px(spacing.one))
                        .child(
                            Label::new(t.tx("Selection is outside Git repositories", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.warning()),
                        )
                        .child(
                            Label::new(skipped)
                                .id("compare-skipped-paths")
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        ),
                )
                .child(body);
        }
        div()
            .id("compare-tool")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("compare-title")
                    .flex_none()
                    .h(px(crate::history::COMMIT_ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title)
                            .id("compare-title-label")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    ),
            )
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_title_matches_the_ts_caption() {
        assert_eq!(comparison_title("main", None), "Changes between main and Local Working Tree");
        assert_eq!(comparison_title("main", Some("feature")), "Changes between main and feature");
    }

    #[test]
    fn compare_rows_join_root_path_and_kind() {
        let result = ide_vcs::CompareResult {
            repositories: vec![ide_vcs::RepositoryComparison {
                root: ide_core::IpcPath(PathBuf::from("/repo")),
                revision: Some("abc".into()),
                files: vec![ide_vcs::WorkingTreeChange {
                    path: "src/a.rs".into(),
                    kind: ide_vcs::ChangeKind::Modified,
                    old_path: None,
                    added: 1,
                    removed: 2,
                }],
                error: None,
                missing_revision: false,
            }],
            skipped_paths: Vec::new(),
        };
        let rows = compare_rows(&result);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, "src/a.rs");
        assert_eq!(rows[0].root, PathBuf::from("/repo"));
        assert_eq!(rows[0].kind, ide_vcs::ChangeKind::Modified);
    }
}
