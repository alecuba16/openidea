//! The compare tab of the Git tool window (compareTool.tsx): the
//! ComparisonTree's file list for one comparison, `vcs_compare_scope`
//! resolving the selection's repositories and `vcs_compare_paths`
//! listing each repository's changed files against a revision. A file
//! row opens its revision-vs-worktree diff (the shell routes the event).
//! The window over the panes (CompareToolWindow): one closable tab per
//! comparison (aria-label "Comparisons"), Close Tab / Close All Tabs /
//! Close Other Tabs off the tab's context menu, the Jump to Source /
//! Get / Swap Sides toolbar and the tab-count badge.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, ParentElement, Render, Styled, Task,
    WeakEntity, Window, div, px,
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

/// The event a pane sends its window: a row's selection changed or its
/// diff should open. The window owns `swapped`, so it appends the toggle
/// when it forwards the diff to the shell.
pub enum ComparePaneEvent {
    /// compareTool's select: the row the toolbar buttons act on.
    Selected(Option<CompareFileRow>),
    /// The row's diff (openVcsDiff through the shell).
    OpenFileDiff { path: String, kind: ide_vcs::ChangeKind, root: PathBuf },
}

impl EventEmitter<ComparePaneEvent> for CompareTool {}

/// The event the shell reacts to: a file row's diff opens, the toolbar's
/// Jump to Source opens the working file, or the last tab closed and the
/// window goes away (compareTool's disposeCompareWindowNow).
pub enum CompareToolEvent {
    /// The file's revision-vs-worktree diff (the working-tree arm) or its
    /// two-revision pair; `swapped` is the toolbar's toggle (the shell
    /// flips the pair it opens).
    OpenFileDiff { path: String, kind: ide_vcs::ChangeKind, root: PathBuf, swapped: bool },
    /// Jump to Source (compareTool's jumpToSource): the working file opens
    /// in the editor, never a deleted file.
    JumpToSource { path: PathBuf },
    /// Close Tab / Close All Tabs / Close Other Tabs emptied the list:
    /// the shell drops the Compare surface like TS's window disposal.
    Closed,
}

impl EventEmitter<CompareToolEvent> for CompareWindow {}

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
    host: Arc<ide_host::Host>,
    comparison: Comparison,
    state: ComparisonState,
    /// compareTool's `current`: the row the toolbar buttons act on.
    selected: Option<CompareFileRow>,
    /// The Get confirm's guard (compareTool's getFile first asks
    /// getFilesFromRevision's confirmDialog).
    get_guard: bool,
    focus_handle: FocusHandle,
    _load: Option<Task<()>>,
    _get: Option<Task<()>>,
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
            host: host.clone(),
            comparison,
            state: ComparisonState::Loading,
            selected: None,
            get_guard: false,
            focus_handle: cx.focus_handle(),
            _load: None,
            _get: None,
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

    /// compareTool's `current`: the row the toolbar acts on (the getter
    /// the window's Jump to Source / Get enable states read).
    pub fn selected(&self) -> Option<&CompareFileRow> {
        self.selected.as_ref()
    }

    /// The Get guard's question answer (logChanges.ts:396's confirmDialog
    /// okLabel "Get"): the save-all sweep runs first, then the working
    /// file takes the revision content and the list reloads without it
    /// (compareTool's getFile bumps `reloads`). A file the revision
    /// deleted is removed (the deleted arm).
    pub fn confirm_get(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.get_guard {
            self.get_guard = false;
            let Some(row) = self.selected.clone() else { return };
            let deleted = row.kind == ide_vcs::ChangeKind::Deleted;
            let full = row.root.join(&row.path);
            let revision = self.compare_revision();
            let host = self.host.clone();
            self._get = Some(cx.spawn_in(window, async move |this, cx| {
                crate::editor::save_all::sweep_dirty_docs(&host);
                let result = crate::history::ops::get_file_from_revision(&host, revision, full, deleted).await;
                let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                    this._get = None;
                    match result {
                        Ok(()) => {
                            crate::notifications::notify(
                                crate::notifications::NotificationLevel::Info,
                                &i18n::text_catalogs(cx).tx("Got 1 file from revision", &[]),
                                None,
                            );
                            // compareTool's select(null) after Get.
                            this.selected = None;
                            let host = this.host.clone();
                            this.load(host, cx);
                        }
                        Err(e) => crate::notifications::notify(
                            crate::notifications::NotificationLevel::Error,
                            &e.message,
                            None,
                        ),
                    }
                    let _ = window;
                    cx.notify();
                });
            }));
            cx.notify();
        }
    }

    /// The Get guard's cancel arm.
    pub fn cancel_get(&mut self, cx: &mut Context<Self>) {
        self.get_guard = false;
        cx.notify();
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
                                .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                                    pane.selected = Some(event_file.clone());
                                    cx.emit(ComparePaneEvent::Selected(Some(event_file.clone())));
                                    cx.emit(ComparePaneEvent::OpenFileDiff {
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
        let root = div()
            .id("compare-tool")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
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
            .child(body);
        // The Get confirm (getFilesFromRevision's confirmDialog, okLabel
        // "Get", danger): one question card over the list.
        if self.get_guard {
            let file = self
                .selected
                .as_ref()
                .map(|row| row.path.rsplit('/').next().unwrap_or(row.path.as_str()).to_string())
                .unwrap_or_default();
            let deleted = self.selected.as_ref().map(|row| row.kind == ide_vcs::ChangeKind::Deleted).unwrap_or(false);
            let body_text = if deleted {
                t.tx("'{file}' is deleted in the revision. Delete the local copy?", &[("file", file.as_str())]).clone()
            } else {
                t.tx(
                    "Replace '{file}' with its content from the revision? Local changes to it are lost.",
                    &[("file", file.as_str())],
                )
                .clone()
            };
            return root.child(
                div()
                    .id("compare-get-guard")
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .flex()
                    .items_start()
                    .justify_center()
                    .pt(px(spacing.island_gap))
                    .child(
                        div()
                            .id("compare-get-guard-card")
                            .w(px(420.0))
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .bg(theme.palette.bg_popup)
                            .border_1()
                            .border_color(theme.hairline())
                            .p(px(spacing.three))
                            .flex()
                            .flex_col()
                            .gap(px(spacing.two))
                            .child(
                                Label::new(t.tx("Get from Revision", &[]).clone())
                                    .id("compare-get-guard-title")
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            )
                            .child(
                                Label::new(body_text)
                                    .id("compare-get-guard-body")
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            )
                            .child(
                                div()
                                    .id("compare-get-guard-buttons")
                                    .flex()
                                    .justify_end()
                                    .gap(px(spacing.one))
                                    .child(
                                        div()
                                            .id("compare-get-guard-cancel")
                                            .h(px(GET_BUTTON_HEIGHT))
                                            .px(px(spacing.two))
                                            .flex()
                                            .items_center()
                                            .rounded(px(IslandsTheme::RADIUS.control))
                                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                            .role(Role::Button)
                                            .on_click(cx.listener(|pane, _: &ClickEvent, _, cx| {
                                                pane.cancel_get(cx);
                                            }))
                                            .child(
                                                Label::new(t.tx("Cancel", &[]).clone())
                                                    .id("compare-get-guard-cancel-label")
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink_secondary()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("compare-get-guard-ok")
                                            .h(px(GET_BUTTON_HEIGHT))
                                            .px(px(spacing.two))
                                            .flex()
                                            .items_center()
                                            .rounded(px(IslandsTheme::RADIUS.control))
                                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                            .role(Role::Button)
                                            .on_click(cx.listener(|pane, _: &ClickEvent, window, cx| {
                                                pane.confirm_get(window, cx);
                                            }))
                                            .child(
                                                Label::new(t.tx("Get", &[]).clone())
                                                    .id("compare-get-guard-ok-label")
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.danger()),
                                            ),
                                    ),
                            ),
                    ),
            );
        }
        root
    }
}

/// The compare tool window's toolbar row height (history's BUTTON_HEIGHT).
const GET_BUTTON_HEIGHT: f32 = 28.0;

/// One comparison tab (compareTool's CompareTab): the pane plus the
/// TS tab's identity fields the window's close/activate logic keys on.
struct CompareTabRecord {
    id: u32,
    pane: Entity<CompareTool>,
    /// comparisonTitle's `to`; the Get button shows only for the
    /// working-tree arm (`!active.to`).
    to_revision: Option<String>,
}

/// The Compare tool window (CompareToolWindow): the closable tab strip
/// with its context menu, the Jump to Source / Get / Swap Sides toolbar
/// and the active pane's list. The tab-count badge is the window's
/// `tabs.len()` (the shell's stripe shows it).
pub struct CompareWindow {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    tabs: Vec<CompareTabRecord>,
    active_id: Option<u32>,
    /// compareTool's `swapped`: Swap Sides toggles it, the diff the
    /// shell opens flips its pair.
    swapped: bool,
    /// compareTool's `current`, the active pane's selected row (the
    /// toolbar's enable state).
    current: Option<CompareFileRow>,
    focus_handle: FocusHandle,
}

impl CompareWindow {
    /// Opens one comparison as a new active tab (useCompareTool.show).
    /// The pane's events forward through the window with `swapped`
    /// appended.
    pub fn open(
        &mut self,
        host: Arc<ide_host::Host>,
        comparison: Comparison,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to_revision = comparison.to_revision.clone();
        let pane = cx.new(|cx| CompareTool::new(host, comparison, window, cx));
        cx.subscribe_in(&pane, window, {
            let weak = cx.entity().downgrade();
            move |_, _, event: &ComparePaneEvent, _window, cx| {
                if let Some(window_entity) = weak.upgrade() {
                    window_entity.update(cx, |window: &mut Self, cx| match event {
                        ComparePaneEvent::Selected(row) => {
                            window.current = row.clone();
                            cx.notify();
                        }
                        ComparePaneEvent::OpenFileDiff { path, kind, root } => {
                            let swapped = window.swapped;
                            cx.emit(CompareToolEvent::OpenFileDiff {
                                path: path.clone(),
                                kind: *kind,
                                root: root.clone(),
                                swapped,
                            });
                        }
                    });
                }
            }
        })
        .detach();
        let id = self.tabs.last().map(|tab| tab.id).unwrap_or(0) + 1;
        self.tabs.push(CompareTabRecord { id, pane, to_revision });
        self.active_id = Some(id);
        // show(): each new tab resets the swap and the selection.
        self.swapped = false;
        self.current = None;
        cx.notify();
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The badge (useBadge: tabs.length), None at zero.
    pub fn badge(&self) -> Option<usize> {
        (!self.tabs.is_empty()).then_some(self.tabs.len())
    }

    /// The active pane's compared revision (the shell's diff opens use
    /// it, compare_revision's window form).
    pub fn compare_revision(&self, cx: &gpui_kit::gpui::App) -> Option<String> {
        self.active_pane().map(|pane| pane.read(cx).compare_revision())
    }

    fn active_pane(&self) -> Option<&Entity<CompareTool>> {
        let active = self.active_id?;
        self.tabs.iter().find(|tab| tab.id == active).map(|tab| &tab.pane)
    }

    fn active_index(&self) -> Option<usize> {
        let active = self.active_id?;
        self.tabs.iter().position(|tab| tab.id == active)
    }

    /// activate(id): the tab strip's select.
    fn activate(&mut self, id: u32, cx: &mut Context<Self>) {
        self.active_id = Some(id);
        self.swapped = false;
        self.current = None;
        cx.notify();
    }

    /// closeTab(id): the active tab closed falls to the last remaining
    /// (useCompareTool's next.at(-1)); the last tab closes the window.
    fn close_tab(&mut self, id: u32, cx: &mut Context<Self>) {
        let was_active = self.active_id == Some(id);
        self.tabs.retain(|tab| tab.id != id);
        self.active_id = match (self.tabs.is_empty(), was_active) {
            (true, _) => None,
            (false, true) => self.tabs.last().map(|tab| tab.id),
            (false, false) => self.active_id,
        };
        if self.tabs.is_empty() {
            self.swapped = false;
            self.current = None;
            cx.emit(CompareToolEvent::Closed);
        }
        cx.notify();
    }

    /// Get (compareTool's getFile): the active pane's confirm guard opens.
    /// Never on a two-revision tab (the TS `!active.to` button).
    fn request_get(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.active_index() else { return };
        if self.tabs[active].to_revision.is_some() {
            return;
        }
        let pane = self.tabs[active].pane.clone();
        pane.update(cx, |pane, cx| {
            pane.get_guard = true;
            cx.notify();
        });
    }

    /// Jump to Source: never a deleted file (jumpToSource's guard).
    fn jump_to_source(&mut self) -> Option<PathBuf> {
        let row = self.current.clone()?;
        if row.kind == ide_vcs::ChangeKind::Deleted {
            return None;
        }
        Some(row.root.join(&row.path))
    }

    /// toggleSwapped: the diff the shell opens for later row clicks flips.
    /// TS also re-opens the already-open diff tabs (openComparisonSwaps);
    /// the port's diff view is one surface, so the toggle rides the next
    /// open: the honest single-surface equivalent, declared here.
    fn toggle_swapped(&mut self, cx: &mut Context<Self>) {
        self.swapped = !self.swapped;
        cx.notify();
    }
}

impl Render for CompareWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let weak: WeakEntity<Self> = cx.entity().downgrade();
        let mut root = div().id("compare-window").track_focus(&self.focus_handle).size_full().flex().flex_col();
        if self.tabs.is_empty() {
            return root.child(
                div()
                    .id("compare-window-empty")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(
                        Label::new(t.tx("No comparison", &[]))
                            .id("compare-window-empty-label")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    ),
            );
        }
        // The tab strip (Tabs aria-label "Comparisons", compact, closable,
        // tooltip = the tab's title).
        let many = self.tabs.len() >= 2;
        let mut strip = div()
            .id("compare-window-tabs")
            .flex_none()
            .h(px(crate::history::COMMIT_ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .overflow_x_scroll()
            .border_b_1()
            .border_color(theme.hairline())
            .aria_label(t.tx("Comparisons", &[]).clone());
        for tab in &self.tabs {
            let selected = Some(tab.id) == self.active_id;
            let tab_id = tab.id;
            let title = tab.pane.read(cx).tab_title(cx);
            strip = strip.child(
                div()
                    .id(SharedString::from(format!("compare-window-tab-{tab_id}")))
                    .h(px(crate::history::COMMIT_ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .when(selected, |s| s.bg(theme.palette.bg_tab_selected))
                    .when(!selected, |s| s.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .on_click(cx.listener(move |window: &mut Self, _: &ClickEvent, _, cx| {
                        window.activate(tab_id, cx);
                    }))
                    .child(
                        Label::new(title.clone())
                            .id(SharedString::from(format!("compare-window-tab-{tab_id}-label")))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("compare-window-tab-{tab_id}-close")))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                            .role(Role::Button)
                            .aria_label(t.tx("Close Tab", &[]).clone())
                            .on_click(cx.listener(move |window: &mut Self, _: &ClickEvent, _, cx| {
                                window.close_tab(tab_id, cx);
                            }))
                            .child(
                                Label::new("\u{2715}")
                                    .id(SharedString::from(format!("compare-window-tab-{tab_id}-close-label")))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    )
                    // The per-tab context menu (Tabs' onContextMenu): Close
                    // Tab / Close All Tabs / Close Other Tabs, the last
                    // disabled under two tabs.
                    .context_menu({
                        let weak = weak.clone();
                        move |menu, _window, cx| {
                            let tx = i18n::text_catalogs(cx);
                            let weak_close = weak.clone();
                            let weak_all = weak.clone();
                            let weak_others = weak.clone();
                            menu.item(
                                gpui_kit::component::menu::PopupMenuItem::new(tx.tx("Close Tab", &[]).clone())
                                    .on_click({
                                        let weak = weak_close.clone();
                                        move |_, _window, cx| {
                                            weak.update(cx, |window: &mut Self, cx| {
                                                window.close_tab(tab_id, cx);
                                            })
                                            .ok();
                                        }
                                    }),
                            )
                            .item(
                                gpui_kit::component::menu::PopupMenuItem::new(tx.tx("Close All Tabs", &[]).clone())
                                    .on_click({
                                        let weak = weak_all.clone();
                                        move |_, _window, cx| {
                                            weak.update(cx, |window: &mut Self, cx| {
                                                let ids: Vec<u32> = window.tabs.iter().map(|tab| tab.id).collect();
                                                for id in ids {
                                                    window.close_tab(id, cx);
                                                }
                                            })
                                            .ok();
                                        }
                                    }),
                            )
                            .item(
                                gpui_kit::component::menu::PopupMenuItem::new(tx.tx("Close Other Tabs", &[]).clone())
                                    .disabled(!many)
                                    .on_click({
                                        let weak = weak_others.clone();
                                        move |_, _window, cx| {
                                            weak.update(cx, |window: &mut Self, cx| {
                                                let ids: Vec<u32> = window
                                                    .tabs
                                                    .iter()
                                                    .map(|tab| tab.id)
                                                    .filter(|id| *id != tab_id)
                                                    .collect();
                                                for id in ids {
                                                    window.close_tab(id, cx);
                                                }
                                            })
                                            .ok();
                                        }
                                    }),
                            )
                        }
                    }),
            );
        }
        root = root.child(strip);
        // The toolbar (compareToolbar): Jump to Source, Get (working-tree
        // tabs only), Swap Sides (primary when swapped).
        let current = self.current.clone();
        let active_to = self.active_index().map(|idx| self.tabs[idx].to_revision.clone());
        let jump_disabled = current.as_ref().map(|row| row.kind == ide_vcs::ChangeKind::Deleted).unwrap_or(true);
        let get_visible = active_to.as_ref().is_none();
        let get_disabled = current.is_none();
        let swapped = self.swapped;
        let mut toolbar = div()
            .id("compare-window-toolbar")
            .flex_none()
            .h(px(crate::history::COMMIT_ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .id("compare-window-jump")
                    .h(px(GET_BUTTON_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .when(!jump_disabled, |s| s.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .when(jump_disabled, |s| s.opacity(0.5))
                    .role(Role::Button)
                    .on_click(cx.listener(move |window: &mut Self, _: &ClickEvent, _, cx| {
                        if let Some(path) = window.jump_to_source() {
                            cx.emit(CompareToolEvent::JumpToSource { path });
                        }
                    }))
                    .child(
                        Label::new(t.tx("Jump to Source", &[]).clone())
                            .id("compare-window-jump-label")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            );
        if get_visible {
            toolbar = toolbar.child(
                div()
                    .id("compare-window-get")
                    .h(px(GET_BUTTON_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .when(!get_disabled, |s| s.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .when(get_disabled, |s| s.opacity(0.5))
                    .role(Role::Button)
                    .on_click(cx.listener(move |window: &mut Self, _: &ClickEvent, window_, cx| {
                        window.request_get(window_, cx);
                    }))
                    .child(
                        Label::new(t.tx("Get", &[]).clone())
                            .id("compare-window-get-label")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            );
        }
        toolbar = toolbar.child(
            div()
                .id("compare-window-swap")
                .h(px(GET_BUTTON_HEIGHT))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .rounded(px(IslandsTheme::RADIUS.control))
                .when(swapped, |s| s.bg(theme.palette.bg_tab_selected))
                .when(!swapped, |s| s.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                .role(Role::Button)
                .on_click(cx.listener(move |window: &mut Self, _: &ClickEvent, _, cx| {
                    window.toggle_swapped(cx);
                }))
                .child(
                    Label::new(t.tx("Swap Sides", &[]).clone())
                        .id("compare-window-swap-label")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(if swapped { theme.ink() } else { theme.ink_secondary() }),
                ),
        );
        root = root.child(toolbar);
        // The active pane's list (comparisonWindowBody).
        let Some(active) = self.active_pane().cloned() else { return root };
        root.child(active)
    }
}

impl CompareWindow {
    /// The window's entity for the shell's slot (called once per shell).
    pub fn new(host: Arc<ide_host::Host>, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            host,
            tabs: Vec::new(),
            active_id: None,
            swapped: false,
            current: None,
            focus_handle: cx.focus_handle(),
        }
    }

    /// The host the window opens panes with.
    pub fn host(&self) -> &Arc<ide_host::Host> {
        &self.host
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
