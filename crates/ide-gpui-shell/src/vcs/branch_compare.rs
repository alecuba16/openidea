//! Compare with Current (`vcs.log.compareBranches`, CompareBranches.tsx): an
//! editor-kind tab with the two range panes — incoming (In {branch}, not in
//! {current}) and outgoing (In {current}, not in {branch}) — over `vcs_log`,
//! plus the Show Branch Diff header button (`vcs.log.compareBranchTrees`):
//! the changed-file list between the two tips, each row opening the file's
//! two-revision compare (the compare tool-window tab has no shell surface
//! yet; the per-file diff is the deviation, declared in the lane report).

use crate::history::{CommitRow, fold_commits, format_date};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, ParentElement, Render, Styled, Task, Window,
    div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_vcs::LogQuery;
use std::sync::Arc;

/// The comparison tab's input (BranchComparisonData,
/// CompareBranches.tsx:5): the branch rev is the menu row's refspec
/// (branchRef), the current rev the checked-out branch's refspec (all
/// heads equal) else HEAD.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchComparison {
    pub branch_name: String,
    pub branch_rev: String,
    pub current_name: String,
    pub current_rev: String,
}

/// comparisonFilters (logStore.ts:498): the range a pane's log runs with —
/// `from..to`, commits reachable from the right side but not the left.
/// Pure data, unit-testable.
pub fn comparison_range(from: &str, to: &str) -> String {
    format!("{from}..{to}")
}

/// The pane pair's ranges (comparisonPaneIds + the two ensureEditorLog
/// calls, BranchComparisonEditor.tsx:25-27): incoming first, outgoing
/// second. Pure data.
pub fn comparison_ranges(comparison: &BranchComparison) -> (String, String) {
    (
        comparison_range(&comparison.current_rev, &comparison.branch_rev),
        comparison_range(&comparison.branch_rev, &comparison.current_rev),
    )
}

/// A pane's log query (page_query over comparisonFilters): the range, the
/// first page. Pure data.
pub fn comparison_query(range: &str) -> LogQuery {
    LogQuery { range: Some(range.to_string()), limit: crate::history::PAGE_LIMIT, ..Default::default() }
}

/// The event the shell reacts to: a per-file two-revision compare
/// (compareBranchTrees → showCompareRevisions → the compare tab; the
/// per-file diff is this port's surface).
pub enum BranchComparisonEvent {
    /// Show Branch Diff was pressed and the changed-file list loaded; the
    /// shell opens the diff surface when a row is picked (FileDiff event).
    Loaded,
    /// The row's file should open as a two-revision compare.
    FileDiff { path: std::path::PathBuf },
}

impl EventEmitter<BranchComparisonEvent> for BranchComparisonEditor {}

enum PaneLoad {
    Loading,
    Rows(Vec<CommitRow>),
    Failed(String),
}

impl Clone for PaneLoad {
    fn clone(&self) -> Self {
        match self {
            Self::Loading => Self::Loading,
            Self::Rows(rows) => Self::Rows(rows.clone()),
            Self::Failed(message) => Self::Failed(message.clone()),
        }
    }
}

/// The comparison editor tab (BranchComparisonEditor.tsx): two commit
/// lists with the In-X-not-in-Y titles, one load each; the Show Branch
/// Diff button loads the two tips' changed files into a list.
pub struct BranchComparisonEditor {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    comparison: BranchComparison,
    incoming: PaneLoad,
    outgoing: PaneLoad,
    /// The changed-file rows between the tips (vcs_diff_revisions), None
    /// until Show Branch Diff runs.
    files: Option<Vec<String>>,
    /// The diff-revisions task, so it is not dropped.
    _files: Option<Task<()>>,
    focus_handle: FocusHandle,
}

impl BranchComparisonEditor {
    pub fn new(
        host: Arc<ide_host::Host>,
        comparison: BranchComparison,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let mut this = Self {
            theme,
            host,
            comparison,
            incoming: PaneLoad::Loading,
            outgoing: PaneLoad::Loading,
            files: None,
            _files: None,
            focus_handle: cx.focus_handle(),
        };
        this.refresh(cx);
        this
    }

    /// The comparison input (the FileDiff event's revs live here).
    pub fn comparison(&self) -> BranchComparison {
        self.comparison.clone()
    }

    /// The tab's focus (the strip's surface activation).
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The tab's title (branchComparisonTitle, CompareBranches.tsx:31).
    pub fn tab_title(comparison: &BranchComparison, cx: &gpui_kit::gpui::App) -> String {
        i18n::text_catalogs(cx).tx(
            "Compare {current} with {branch}",
            &[("current", comparison.current_name.as_str()), ("branch", comparison.branch_name.as_str())],
        )
    }

    /// Loads both panes (the two ensureEditorLog ranges).
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (incoming_range, outgoing_range) = comparison_ranges(&self.comparison);
        let host = self.host.clone();
        let incoming_host = host.clone();
        self.load_pane(Pane::Incoming, &incoming_range, &incoming_host, cx);
        self.load_pane(Pane::Outgoing, &outgoing_range, &host, cx);
        cx.notify();
    }

    fn load_pane(&mut self, pane: Pane, range: &str, host: &Arc<ide_host::Host>, cx: &mut Context<Self>) {
        let query = comparison_query(range);
        let host = host.clone();
        self.set_pane(pane, PaneLoad::Loading);
        cx.spawn(async move |this, cx| {
            let commits = ide_host::ops::vcs::vcs_log(&host, WindowRegistry::MAIN, None, query).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.set_pane(
                    pane,
                    match commits {
                        Ok(commits) => PaneLoad::Rows(fold_commits(&commits)),
                        Err(e) => PaneLoad::Failed(e.message),
                    },
                );
                cx.notify();
            });
        })
        .detach();
    }

    fn set_pane(&mut self, pane: Pane, load: PaneLoad) {
        match pane {
            Pane::Incoming => self.incoming = load,
            Pane::Outgoing => self.outgoing = load,
        }
    }

    /// Show Branch Diff (compareBranchTrees, logPaneActions.ts:135): the
    /// changed files between the two tips (`vcs_diff_revisions`), listed
    /// under the panes; a row opens the file's compare (the FileDiff
    /// event).
    pub fn show_branch_diff(&mut self, cx: &mut Context<Self>) {
        if self._files.is_some() {
            return;
        }
        let host = self.host.clone();
        let from = self.comparison.branch_rev.clone();
        let to = self.comparison.current_rev.clone();
        self._files = Some(cx.spawn(async move |this, cx| {
            let files = ide_host::ops::vcs::vcs_diff_revisions(&host, WindowRegistry::MAIN, None, from, to).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                match files {
                    Ok(files) => {
                        this.files = Some(files.into_iter().map(|f| f.path).collect());
                        cx.emit(BranchComparisonEvent::Loaded);
                    }
                    Err(e) => {
                        this.files = Some(Vec::new());
                        let _ = e;
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    // ---- uitest seams ----

    /// The loaded changed-file count, `branch_diff_files`.
    pub fn uitest_file_count(&self) -> Option<usize> {
        self.files.as_ref().map(|f| f.len())
    }

    /// Runs the row's diff, `branch_diff_select idx`.
    pub fn uitest_select_file(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(path) = self.files.as_ref().and_then(|f| f.get(idx)) {
            let root = self.host.project(WindowRegistry::MAIN).ok().map(|p| p.root.clone()).unwrap_or_default();
            cx.emit(BranchComparisonEvent::FileDiff { path: root.join(path) });
        }
    }
}

enum Pane {
    Incoming,
    Outgoing,
}

impl Copy for Pane {}

impl Clone for Pane {
    fn clone(&self) -> Self {
        *self
    }
}

impl Render for BranchComparisonEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let comparison = self.comparison.clone();
        let title = Self::tab_title(&comparison, cx);
        let incoming_title = tx.tx(
            "In {left}, not in {right}",
            &[("left", comparison.branch_name.as_str()), ("right", comparison.current_name.as_str())],
        );
        let outgoing_title = tx.tx(
            "In {left}, not in {right}",
            &[("left", comparison.current_name.as_str()), ("right", comparison.branch_name.as_str())],
        );
        div()
            .id("branch-comparison-editor")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            .child(
                div()
                    .id("branch-comparison-header")
                    .min_h(px(40.0))
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.one_half))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div()
                            .id("branch-comparison-show-diff")
                            .ml_auto()
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label("Show Branch Diff")
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink())
                            .hover(|s| s.bg(theme.palette.bg_tab_hover))
                            .on_click(cx.listener(|this, _e: &ClickEvent, _window, cx| {
                                this.show_branch_diff(cx);
                            }))
                            .child(Label::new(tx.tx("Show Branch Diff", &[]))),
                    ),
            )
            .child(self.pane_list(&incoming_title, &self.incoming.clone()))
            .child(self.pane_list(&outgoing_title, &self.outgoing.clone()))
            .when_some(self.files.clone(), |this, files| {
                this.child(
                    div()
                        .id("branch-comparison-files")
                        .flex()
                        .flex_col()
                        .border_t_1()
                        .border_color(theme.hairline())
                        .max_h(px(220.0))
                        .overflow_y_scroll()
                        .map(|list| {
                            files.iter().enumerate().fold(list, |list, (idx, path)| {
                                list.child(
                                    div()
                                        .id(SharedString::from(format!("branch-comparison-file-{idx}")))
                                        .role(Role::Button)
                                        .tab_index(0)
                                        .aria_label(path.as_str())
                                        .px(px(spacing.one))
                                        .h(px(28.0))
                                        .flex()
                                        .items_center()
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary())
                                        .hover(|s| s.bg(theme.palette.bg_tab_hover))
                                        .on_click(cx.listener(move |this, _e: &ClickEvent, _window, cx| {
                                            this.uitest_select_file(idx, cx);
                                        }))
                                        .child(Label::new(path.clone())),
                                )
                            })
                        }),
                )
            })
    }
}

impl BranchComparisonEditor {
    fn pane_list(&self, title: &str, load: &PaneLoad) -> gpui_kit::gpui::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let mut list = div()
            .id(SharedString::from(format!("branch-comparison-pane-{title}")))
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(theme.hairline())
            .max_h(px(260.0))
            .overflow_y_scroll()
            .child(
                div().id("pane-title").px(px(spacing.one)).py(px(spacing.half)).child(
                    Label::new(title.to_string())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                ),
            );
        match load {
            PaneLoad::Loading => {
                list = list.child(
                    div().id("pane-loading").px(px(spacing.one)).py(px(spacing.half)).child(
                        Label::new("…")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
                );
            }
            PaneLoad::Failed(message) => {
                list = list.child(
                    div().id("pane-error").px(px(spacing.one)).py(px(spacing.half)).child(
                        Label::new(message.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    ),
                );
            }
            PaneLoad::Rows(rows) => {
                for (idx, row) in rows.iter().enumerate() {
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("pane-row-{idx}")))
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .px(px(spacing.one))
                            .h(px(28.0))
                            .child(
                                Label::new(row.short_id.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                            .child(
                                Label::new(row.summary.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            )
                            .child(
                                div().ml_auto().child(
                                    Label::new(format!("{} · {}", row.author, format_date(row.time_ms)))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint()),
                                ),
                            ),
                    );
                }
            }
        }
        list.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_ranges_pair_the_two_directions() {
        // comparisonPaneIds + the two ensureEditorLog ranges: incoming is
        // current..branch, outgoing the reverse.
        let comparison = BranchComparison {
            branch_name: "feature".into(),
            branch_rev: "refs/heads/feature".into(),
            current_name: "main".into(),
            current_rev: "refs/heads/main".into(),
        };
        assert_eq!(
            comparison_ranges(&comparison),
            ("refs/heads/main..refs/heads/feature".into(), "refs/heads/feature..refs/heads/main".into())
        );
        let query = comparison_query("a..b");
        assert_eq!(query.range.as_deref(), Some("a..b"));
        assert_eq!(query.limit, crate::history::PAGE_LIMIT);
        assert_eq!(query.branch, None, "the range takes precedence over branch");
    }
}
