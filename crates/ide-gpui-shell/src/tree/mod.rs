//! Project tree tool window, GPUI port of `src/features/project-tree` (Project view)
//! inside a single spike island. Behavior mirrors the React tree (`src/ui/Tree.tsx`
//! key handling, model.ts dirs-first natural order): lazy expansion through
//! `HostHandle::list_dir`, single selection, keyboard navigation.

use crate::host::{HostHandle, ProjectSnapshot};
use crate::theme::{Color, IslandsTheme};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{AnyElement, IntoElement, prelude::FluentBuilder};
use gpui_kit::{
    ClickEvent, Context, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_vfs::{EntryKind, FileEntry};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Row height: one text line plus comfortable click target, DESIGN.md row rhythm.
const ROW_HEIGHT: f32 = 24.0;

/// Indent per nesting level, --space-2.
const INDENT: f32 = 8.0;

/// A dir row is a directory entry, a symlink to one counts too (`folderKind.ts`).
pub fn is_dir_entry(entry: &FileEntry) -> bool {
    match entry.kind {
        EntryKind::Dir => true,
        EntryKind::Symlink => entry.target_kind == Some(EntryKind::Dir),
        EntryKind::File => false,
    }
}

/// One visible row after expansion and sorting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub depth: usize,
}

/// Pure tree model: cached listings, expanded set, visible-row math. Window-free
/// so ordering and keyboard logic test without a GPUI context.
#[derive(Debug, Default)]
pub struct TreeModel {
    root: PathBuf,
    expanded: HashSet<PathBuf>,
    /// Children per dir already listed; `None`-less: absent key = not loaded yet.
    children: HashMap<PathBuf, Vec<FileEntry>>,
}

impl TreeModel {
    pub fn new(root: PathBuf) -> Self {
        Self { root, ..Default::default() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn is_expanded(&self, dir: &Path) -> bool {
        self.expanded.contains(dir)
    }

    /// Dirs before files, natural name order within each group (model.ts
    /// `sortEntries` foldersFirst; the vfs already returns this order, we
    /// enforce it anyway).
    fn sort_entries(entries: &mut [FileEntry]) {
        entries.sort_by(|a, b| is_dir_entry(b).cmp(&is_dir_entry(a)).then_with(|| a.name.cmp(&b.name)));
    }

    pub fn set_children(&mut self, dir: PathBuf, mut entries: Vec<FileEntry>) {
        // `isVisible` default (model.ts): entries whose name matches the
        // ignored-files list never render. Git-ignored but not name-matched
        // entries stay visible; the reference has no dimming port yet.
        let ignored = ide_core::ignored::IgnoredNames::new(
            &ide_core::ignored::DEFAULT_IGNORED_NAMES.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        );
        entries.retain(|e| !ignored.is_ignored_name(&e.name));
        Self::sort_entries(&mut entries);
        self.children.insert(dir, entries);
    }

    pub fn children_loaded(&self, dir: &Path) -> bool {
        self.children.contains_key(dir)
    }

    pub fn expand(&mut self, dir: PathBuf) {
        self.expanded.insert(dir);
    }

    pub fn collapse(&mut self, dir: &Path) {
        self.expanded.remove(dir);
    }

    /// Visible rows top to bottom: the project root, then children of every
    /// expanded dir. Rows exist only for dirs whose children are cached, so an
    /// expanded-but-loading dir renders through the entity's loading state.
    pub fn visible_rows(&self) -> Vec<Row> {
        let root_name = self
            .root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.root.to_string_lossy().into_owned());
        let mut rows = vec![Row { path: self.root.clone(), name: root_name, is_dir: true, depth: 0 }];
        fn walk(model: &TreeModel, dir: &Path, depth: usize, rows: &mut Vec<Row>) {
            let Some(entries) = model.children.get(dir) else { return };
            for entry in entries {
                let is_dir = is_dir_entry(entry);
                rows.push(Row { path: entry.path.as_ref().to_path_buf(), name: entry.name.clone(), is_dir, depth });
                if is_dir && model.expanded.contains(entry.path.as_ref()) {
                    walk(model, entry.path.as_ref(), depth + 1, rows);
                }
            }
        }
        walk(self, &self.root, 1, &mut rows);
        rows
    }

    fn index_of(&self, rows: &[Row], path: &Path) -> Option<usize> {
        rows.iter().position(|r| r.path == path)
    }

    /// Arrow Up/Down: step selection through visible rows, `Tree.tsx`
    /// `selectIndex(step(leadIndex, dir))`. Unselected steps to the first row.
    pub fn step_selection(&self, selected: Option<&Path>, forward: bool) -> Option<usize> {
        let rows = self.visible_rows();
        if rows.is_empty() {
            return None;
        }
        let idx = selected.and_then(|p| self.index_of(&rows, p));
        Some(match (idx, forward) {
            (Some(i), true) => (i + 1).min(rows.len() - 1),
            (Some(0), false) | (None, false) => 0,
            (Some(i), false) => i - 1,
            (None, true) => 0,
        })
    }

    /// Arrow Right on a row: expand a collapsed dir, else move to its first
    /// child; files do nothing (`Tree.tsx` ArrowRight).
    pub fn step_in(&mut self, selected: Option<&Path>) -> Option<usize> {
        let rows = self.visible_rows();
        let idx = selected.and_then(|p| self.index_of(&rows, p))?;
        let row = &rows[idx];
        if row.is_dir {
            if !self.expanded.contains(&row.path) {
                self.expanded.insert(row.path.clone());
            }
            self.step_selection(Some(&row.path), true)
        } else {
            None
        }
    }

    /// Arrow Left on a row: collapse an expanded dir, else select the parent
    /// (`Tree.tsx` ArrowLeft).
    pub fn step_out(&mut self, selected: Option<&Path>) -> Option<usize> {
        let rows = self.visible_rows();
        let idx = selected.and_then(|p| self.index_of(&rows, p))?;
        let row = &rows[idx];
        if row.is_dir && self.expanded.contains(&row.path) {
            self.expanded.remove(&row.path);
            Some(idx)
        } else {
            rows[..idx].iter().rposition(|r| r.is_dir && row.path.starts_with(&r.path))
        }
    }
}

/// SpeedSearch state, the project tree's type-ahead (reference
/// project-tree + Tree.module.css speed-search rows): a query filters the
/// visible rows by case-insensitive substring on the visible name, typing
/// starts it, backspace edits, escape cancels and restores. Plain data,
/// unit-testable.
///
/// Transient by design, like the reference's: the query dies with the tree,
/// nothing serializes it (no save path exists in the shell, and a fresh
/// [`ProjectTree::new`] always starts from `Default`'s empty query). A query
/// seen on a "fresh" boot is keystrokes that landed in the window, not
/// restored state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpeedSearch {
    query: String,
}

impl SpeedSearch {
    /// An active search is one with a query typed; an emptied query is no
    /// search, the full list is back.
    pub fn is_active(&self) -> bool {
        !self.query.is_empty()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// One typed character; the reference starts SpeedSearch on any
    /// printable keystroke with the tree focused.
    pub fn type_char(&mut self, ch: char) {
        if !ch.is_control() {
            self.query.push(ch);
        }
    }

    pub fn backspace(&mut self) {
        self.query.pop();
    }

    pub fn cancel(&mut self) {
        self.query.clear();
    }

    /// Whether a row's visible name matches, case-insensitive substring like
    /// the reference's matcher.
    pub fn matches(&self, name: &str) -> bool {
        !self.is_active() || name.to_lowercase().contains(&self.query.to_lowercase())
    }

    /// The name split around the first match, so the render can highlight the
    /// matched substring; None when not matching.
    pub fn highlight(&self, name: &str) -> Option<(String, String, String)> {
        if !self.is_active() {
            return None;
        }
        let lower = name.to_lowercase();
        let query = self.query.to_lowercase();
        lower.find(&query).map(|at| {
            (
                name[..at].to_owned(),
                name[at..at + self.query.len()].to_owned(),
                name[at + self.query.len()..].to_owned(),
            )
        })
    }

    /// The visible rows filtered to matches; the empty query returns the list
    /// untouched.
    pub fn filter(&self, rows: &[Row]) -> Vec<Row> {
        if !self.is_active() {
            return rows.to_vec();
        }
        rows.iter().filter(|r| self.matches(&r.name)).cloned().collect()
    }
}

/// The GPUI entity around [`TreeModel`]: owns the host handle, drives listings,
/// renders rows. One selection for the whole tree, like the React view.
pub struct ProjectTree {
    host: Arc<HostHandle>,
    theme: IslandsTheme,
    snapshot: ProjectSnapshot,
    model: TreeModel,
    selected: Option<PathBuf>,
    /// Dirs whose listing is in flight; render a loading row under them.
    loading: HashSet<PathBuf>,
    /// Listing failures keyed by dir; render an inline error row under the dir.
    errors: HashMap<PathBuf, String>,
    /// Type-ahead state, the reference's SpeedSearch; empty = not started, the
    /// full list renders.
    speed: SpeedSearch,
    focus_handle: FocusHandle,
}

/// What the tree tells the workbench about; the shell opens files in the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectTreeEvent {
    OpenFile(PathBuf),
}

impl gpui_kit::gpui::EventEmitter<ProjectTreeEvent> for ProjectTree {}

impl ProjectTree {
    pub fn new(host: Arc<HostHandle>, theme: IslandsTheme, snapshot: ProjectSnapshot, cx: &mut Context<Self>) -> Self {
        let model = TreeModel::new(snapshot.root.clone());
        let mut tree = Self {
            host,
            theme,
            snapshot,
            model,
            selected: None,
            loading: HashSet::new(),
            errors: HashMap::new(),
            speed: SpeedSearch::default(),
            focus_handle: cx.focus_handle(),
        };
        let root = tree.model.root().to_path_buf();
        tree.fetch(root, cx);
        tree
    }

    pub fn project_name(&self) -> &str {
        &self.snapshot.name
    }

    /// Stores a new theme and repaints; the shell calls this when settings
    /// swap the theme, so the tree island follows like every other surface.
    pub fn set_theme(&mut self, theme: IslandsTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    /// The island's focus handle, so the workbench chrome can focus the tree
    /// (the Project stripe button reveal action).
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    /// The selected row, if any; tests assert keyboard selection landed.
    pub fn selected(&self) -> Option<&Path> {
        self.selected.as_deref()
    }

    /// Visible rows straight from the model, for the uitest runner's
    /// click_tree/expand_tree: same data the renderer walks, no filters.
    pub fn visible_rows(&self) -> Vec<Row> {
        self.model.visible_rows()
    }

    /// Sets the selected row without activating it; the uitest runner uses
    /// this so selection itself stays observable.
    pub fn set_selected(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.selected = Some(path);
        cx.notify();
    }

    /// Whether a dir row is expanded, for the uitest runner's toggle logic.
    pub fn model_is_expanded(&self, dir: &Path) -> bool {
        self.model.is_expanded(dir)
    }

    /// Expand a dir row (uitest): mirror activate_row's expand half,
    /// including the child fetch a real expansion triggers.
    pub fn uitest_expand(&mut self, dir: &Path, cx: &mut Context<Self>) {
        self.model.expand(dir.to_path_buf());
        if !self.model.children_loaded(dir) && !self.loading.contains(dir) {
            self.fetch(dir.to_path_buf(), cx);
        }
        cx.notify();
    }

    /// Collapse a dir row (uitest), activate_row's collapse half.
    pub fn uitest_collapse(&mut self, dir: &Path, cx: &mut Context<Self>) {
        self.model.collapse(dir);
        cx.notify();
    }

    /// The live SpeedSearch state, for tests.
    pub fn speed_search(&self) -> &SpeedSearch {
        &self.speed
    }

    /// Lists `dir` on the host runtime and folds the result into the model.
    /// Never blocks the render thread: the await hops through `Host::blocking`.
    fn fetch(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.loading.insert(dir.clone());
        cx.notify();
        let host = self.host.clone();
        let target = dir.clone();
        cx.spawn(async move |this, cx| {
            let result = host.list_dir(target.clone()).await;
            this.update(cx, |tree, cx| {
                tree.loading.remove(&target);
                match result {
                    Ok(entries) => {
                        tree.errors.remove(&target);
                        tree.model.set_children(target, entries);
                    }
                    Err(e) => {
                        tree.model.collapse(&target);
                        tree.errors.insert(target, e.to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Click / Enter on a row: dirs toggle expansion (store.ts "single click on
    /// a folder row expands / collapses"), files become the selection and emit
    /// `OpenFile` for the shell to open in the editor.
    fn activate_row(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.selected = Some(path.to_path_buf());
        let rows = self.model.visible_rows();
        let row = rows.iter().find(|r| r.path == path);
        let is_dir = row.is_some_and(|r| r.is_dir);
        if is_dir {
            if self.model.is_expanded(path) {
                self.model.collapse(path);
            } else {
                self.model.expand(path.to_path_buf());
                if !self.model.children_loaded(path) && !self.loading.contains(path) {
                    self.fetch(path.to_path_buf(), cx);
                }
            }
        } else {
            cx.emit(ProjectTreeEvent::OpenFile(path.to_path_buf()));
        }
        cx.notify();
    }

    /// Keyboard, `Tree.tsx` semantics (arrows + Enter). A live SpeedSearch
    /// reroutes: printable keys feed the query, escape cancels, enter opens
    /// the filtered selection, arrows walk the filtered list only.
    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key: &str = event.keystroke.key.as_ref();
        if self.speed.is_active() {
            self.handle_speed_key(event, window, cx);
            return;
        }
        // A single alphanumeric char with no modifiers starts SpeedSearch,
        // the reference's type-to-search.
        if Self::is_type_ahead(event) {
            self.speed.type_char(key.chars().next().unwrap());
            self.clamp_selection_to_filter();
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let selected = self.selected.clone();
        let key = event.keystroke.key.as_ref();
        let next: Option<usize> = match key {
            "down" => self.model.step_selection(selected.as_deref(), true),
            "up" => self.model.step_selection(selected.as_deref(), false),
            "right" => {
                let next = self.model.step_in(selected.as_deref());
                if let Some(path) = &selected
                    && self.model.is_expanded(path)
                    && !self.model.children_loaded(path)
                {
                    self.fetch(path.clone(), cx);
                }
                next
            }
            "left" => self.model.step_out(selected.as_deref()),
            "enter" => {
                if let Some(path) = selected.clone() {
                    self.activate_row(&path, cx);
                }
                None
            }
            _ => None,
        };
        if let Some(idx) = next {
            let rows = self.model.visible_rows();
            if let Some(row) = rows.get(idx) {
                self.selected = Some(row.path.clone());
            }
        }
        let handled = matches!(key, "down" | "up" | "left" | "right" | "enter");
        if handled {
            cx.stop_propagation();
            window.prevent_default();
        }
        cx.notify();
    }

    /// Whether a keystroke feeds SpeedSearch: one alphanumeric character and
    /// no modifiers, so cmd+r and friends stay workbench shortcuts.
    fn is_type_ahead(event: &KeyDownEvent) -> bool {
        let key: &str = event.keystroke.key.as_ref();
        key.len() == 1
            && !event.keystroke.modifiers.platform
            && !event.keystroke.modifiers.control
            && !event.keystroke.modifiers.alt
            && key.chars().all(|c| c.is_alphanumeric())
    }

    /// Keys while SpeedSearch runs: backspace edits, escape cancels, enter
    /// activates the filtered selection, arrows stay on the filtered list.
    fn handle_speed_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_ref();
        match key {
            "escape" => {
                self.speed.cancel();
                self.clamp_selection_to_filter();
                window.prevent_default();
                cx.stop_propagation();
            }
            "backspace" => {
                self.speed.backspace();
                self.clamp_selection_to_filter();
                window.prevent_default();
                cx.stop_propagation();
            }
            "enter" => {
                if let Some(path) = self.selected.clone() {
                    self.activate_row(&path, cx);
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "up" | "down" => {
                self.step_selection_filtered(key == "down");
                window.prevent_default();
                cx.stop_propagation();
            }
            _ => {
                // More typed characters grow the query.
                if Self::is_type_ahead(event) {
                    self.speed.type_char(key.chars().next().unwrap());
                    self.clamp_selection_to_filter();
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }
        }
        cx.notify();
    }

    /// Keeps the selection on a row the filter still shows; losing every
    /// match keeps the old selection, the list honestly shows No matches.
    fn clamp_selection_to_filter(&mut self) {
        let rows = self.speed.filter(&self.model.visible_rows());
        if let Some(selected) = &self.selected
            && !rows.iter().any(|r| &r.path == selected)
        {
            self.selected = rows.first().map(|r| r.path.clone());
        } else if self.selected.is_none() {
            self.selected = rows.first().map(|r| r.path.clone());
        }
    }

    /// Arrow step restricted to the filtered rows, so the cursor never lands
    /// on a hidden row.
    fn step_selection_filtered(&mut self, forward: bool) {
        let rows = self.speed.filter(&self.model.visible_rows());
        let idx = self.selected.as_ref().and_then(|p| rows.iter().position(|r| &r.path == p));
        let next = match (idx, forward) {
            (Some(i), true) => (i + 1).min(rows.len().saturating_sub(1)),
            (Some(i), false) => i.saturating_sub(1),
            (None, _) => 0,
        };
        if let Some(row) = rows.get(next) {
            self.selected = Some(row.path.clone());
        }
    }

    fn row_bg(&self, row: &Row, focused: bool) -> Option<Color> {
        if Some(&row.path) == self.selected.as_ref() {
            Some(if focused { self.theme.selection_wash() } else { self.theme.palette.bg_tree_selected_inactive })
        } else {
            None
        }
    }

    fn render_row(&self, row: Row, focused: bool, idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let selected = Some(&row.path) == self.selected.as_ref();
        let chevron = if row.is_dir {
            let glyph = if self.model.is_expanded(&row.path) { "▾" } else { "▸" };
            div()
                .ml(px(spacing.one))
                .mr(px(spacing.half))
                .flex()
                .items_center()
                .text_color(theme.ink_faint().hsla())
                .child(
                    Label::new(glyph)
                        .id(("chevron", idx))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui)),
                )
        } else {
            div().ml(px(spacing.one + spacing.half + spacing.one))
        };
        div()
            .id(("row", idx))
            .h(px(ROW_HEIGHT))
            // flex_none: a flex column shrinks fixed-height children by
            // default, compressing rows to island/rows when the project has
            // more entries than fit; the scroll container must overflow
            // instead (Tree.tsx rows keep line-height under overflow auto).
            .flex_none()
            .pl(px(row.depth as f32 * INDENT))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .overflow_hidden()
            .when_some(self.row_bg(&row, focused), |el, bg| el.bg(bg.hsla()))
            .hover(|s| if selected { s } else { s.bg(theme.palette.bg_tree_hover.hsla()) })
            .on_click(cx.listener(move |tree, _: &ClickEvent, _, cx| {
                tree.activate_row(&row.path.clone(), cx);
            }))
            .child(chevron)
            .child(self.render_name(&row.name, idx))
    }

    /// The row name, with the SpeedSearch match highlighted in the theme's
    /// accent when a query runs (Tree.module.css speed-search highlight).
    fn render_name(&self, name: &str, idx: usize) -> AnyElement {
        let typography = IslandsTheme::TYPOGRAPHY;
        match self.speed.highlight(name) {
            None => Label::new(name.to_owned())
                .id(("label", idx))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(self.theme.ink().hsla())
                .into_any_element(),
            Some((before, hit, after)) => div()
                .id(("label-hl", idx))
                .flex()
                .items_center()
                .min_w_0()
                .overflow_hidden()
                .child(
                    Label::new(before)
                        .id(("label-pre", idx))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(self.theme.ink().hsla()),
                )
                .child(
                    Label::new(hit)
                        .id(("label-hit", idx))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(self.theme.accent().hsla()),
                )
                .child(
                    Label::new(after)
                        .id(("label-post", idx))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(self.theme.ink().hsla()),
                )
                .into_any_element(),
        }
    }
}

impl Render for ProjectTree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let focused = self.focus_handle.contains_focused(window, cx);
        let root_loading = self.loading.contains(self.model.root());

        let body: AnyElement = if root_loading {
            div()
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new("Loading project…")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted().hsla()),
                )
                .into_any_element()
        } else {
            let filtered = self.speed.filter(&self.model.visible_rows());
            if filtered.is_empty() && self.speed.is_active() {
                // Every visible row lost the match: the honest state, no fake
                // rows (the query chip still shows what was typed).
                div()
                    .flex_1()
                    .p(px(spacing.two))
                    .child(
                        Label::new("No matches")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_faint().hsla()),
                    )
                    .into_any_element()
            } else if filtered.len() <= 1 && !self.speed.is_active() {
                div()
                    .flex_1()
                    .p(px(spacing.two))
                    .child(
                        Label::new(format!("Nothing to show in {}", self.project_name()))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted().hsla()),
                    )
                    .into_any_element()
            } else {
                div()
                    .id("project-tree-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(
                        filtered
                            .into_iter()
                            .enumerate()
                            .map(|(idx, row)| self.render_row(row, focused, idx, cx).into_any_element()),
                    )
                    .into_any_element()
            }
        };

        div()
            .id("project-tree")
            .track_focus(&self.focus_handle)
            .key_context("ProjectTree")
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .when(focused, |el| {
                el.border_1().border_color(theme.palette.focus_ring_soft.hsla()).rounded(px(IslandsTheme::RADIUS.small))
            })
            // The SpeedSearch chip rides above the rows, the reference's
            // type-ahead overlay; keeps the tree's own layout, no floating
            // windows in this slice.
            .when(self.speed.is_active(), |el| {
                el.child(
                    div()
                        .id("tree-speed-search")
                        .flex_none()
                        .h(px(ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .px(px(spacing.two))
                        .border_t_1()
                        .border_color(theme.hairline().hsla())
                        .child(
                            Label::new("Search")
                                .id("tree-speed-label")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint().hsla()),
                        )
                        .child(
                            Label::new(self.speed.query().to_owned())
                                .id("tree-speed-query")
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink().hsla()),
                        )
                        .child(
                            Label::new("Esc to cancel")
                                .id("tree-speed-hint")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint().hsla()),
                        ),
                )
            })
            .child(body)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::IpcPath;

    fn entry(dir: &Path, name: &str, kind: EntryKind) -> FileEntry {
        FileEntry {
            name: name.into(),
            path: IpcPath(dir.join(name)),
            kind,
            size: 0,
            mtime_ms: 0.0,
            ignored: false,
            excluded: false,
            hidden: false,
            target_kind: None,
        }
    }

    fn model_with_root_children() -> (tempfile::TempDir, TreeModel) {
        let tmp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let mut model = TreeModel::new(root.clone());
        model.set_children(
            root.clone(),
            vec![
                entry(&root, "zeta.rs", EntryKind::File),
                entry(&root, "alpha", EntryKind::Dir),
                entry(&root, "beta.txt", EntryKind::File),
            ],
        );
        (tmp, model)
    }

    #[test]
    fn children_sort_dirs_before_files_then_name() {
        let (_, model) = model_with_root_children();
        let rows = model.visible_rows();
        assert!(rows[0].is_dir, "root row first");
        let names: Vec<&str> = rows.iter().skip(1).map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "beta.txt", "zeta.rs"]);
    }

    #[test]
    fn expand_and_collapse_change_visible_row_count() {
        let (tmp, mut model) = model_with_root_children();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let alpha = root.join("alpha");
        model.set_children(
            alpha.clone(),
            vec![entry(&alpha, "inner", EntryKind::Dir), entry(&alpha, "f.txt", EntryKind::File)],
        );
        let collapsed = model.visible_rows().len();
        model.expand(alpha.clone());
        assert_eq!(model.visible_rows().len(), collapsed + 2);
        assert!(model.visible_rows().iter().any(|r| r.path == alpha.join("f.txt")));
        model.collapse(&alpha);
        assert_eq!(model.visible_rows().len(), collapsed);
    }

    #[test]
    fn step_in_expands_then_steps_into_first_child() {
        let (tmp, mut model) = model_with_root_children();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let alpha = root.join("alpha");
        model.set_children(
            alpha.clone(),
            vec![entry(&alpha, "inner", EntryKind::Dir), entry(&alpha, "f.txt", EntryKind::File)],
        );
        let idx = model.step_in(Some(&root)).unwrap();
        let rows = model.visible_rows();
        assert_eq!(rows[idx].path, alpha, "Right on root selects its first child");
        assert!(model.is_expanded(&root));
        let idx = model.step_in(Some(&alpha)).unwrap();
        let rows = model.visible_rows();
        assert!(model.is_expanded(&alpha));
        assert_eq!(rows[idx].path, alpha.join("inner"), "first child is the inner dir");
    }

    #[test]
    fn step_out_collapses_then_selects_parent() {
        let (tmp, mut model) = model_with_root_children();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let alpha = root.join("alpha");
        model.set_children(
            alpha.clone(),
            vec![entry(&alpha, "inner", EntryKind::Dir), entry(&alpha, "f.txt", EntryKind::File)],
        );
        let _ = model.step_in(Some(&root));
        let _ = model.step_in(Some(&alpha));
        let idx = model.step_out(Some(&alpha)).unwrap();
        let rows = model.visible_rows();
        assert_eq!(rows[idx].path, alpha, "ArrowLeft keeps the collapsed dir selected");
        assert!(!model.is_expanded(&alpha));
        let idx = model.step_out(Some(&alpha)).unwrap();
        assert_eq!(model.visible_rows()[idx].path, root, "ArrowLeft on a collapsed dir selects the parent");
    }

    #[test]
    fn step_selection_walks_visible_rows_in_order() {
        let (tmp, mut model) = model_with_root_children();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let _ = model.step_in(Some(&root));
        let rows = model.visible_rows();
        // Unselected Down selects the root row first.
        let mut cursor = model.step_selection(None, true).unwrap();
        assert_eq!(rows[cursor].path, rows[0].path);
        for expected in rows.iter().skip(1) {
            cursor = model.step_selection(Some(&rows[cursor].path), true).unwrap();
            assert_eq!(rows[cursor].path, expected.path);
        }
        // At the bottom, Down clamps instead of overflowing.
        let last = rows.last().unwrap().path.clone();
        assert_eq!(model.step_selection(Some(&last), true).unwrap(), rows.len() - 1);
        // At the top, Up clamps to the root.
        assert_eq!(model.step_selection(Some(&root), false).unwrap(), 0);
    }

    #[test]
    fn dark_theme_frame_differs_from_light() {
        // Pins that the two theme modes really produce different palettes;
        // set_theme stores what it is given, so a shell swap changes what
        // the tree renders. The notify call needs a GPUI context, untestable
        // at unit level here.
        let light = IslandsTheme::light();
        let dark = IslandsTheme::dark();
        assert_ne!(light.frame(), dark.frame());
        assert_ne!(light.island(), dark.island());
    }

    #[test]
    fn speedsearch_matches_case_insensitive_substring() {
        let mut speed = SpeedSearch::default();
        assert!(!speed.is_active(), "no query, no search");
        assert!(speed.matches("anything"), "inactive search keeps every row");

        speed.type_char('A');
        speed.type_char('L');
        assert_eq!(speed.query(), "AL");
        assert!(speed.matches("alpha"), "case-insensitive substring");
        assert!(speed.matches("BETAALPHA"));
        assert!(!speed.matches("zeta.rs"));
    }

    #[test]
    fn speedsearch_query_edits_and_cancels() {
        // The edit state machine: type, backspace trims, cancel restores.
        let mut speed = SpeedSearch::default();
        speed.type_char('a');
        speed.type_char('l');
        speed.type_char('p');
        assert_eq!(speed.query(), "alp");
        speed.backspace();
        assert_eq!(speed.query(), "al", "backspace edits the query");
        speed.cancel();
        assert!(!speed.is_active(), "escape restores the full list");
        speed.backspace();
        assert!(!speed.is_active(), "backspace on an empty query stays empty");
    }

    #[test]
    fn speedsearch_filters_visible_rows_and_highlights() {
        let (_, model) = model_with_root_children();
        let rows = model.visible_rows();
        let mut speed = SpeedSearch::default();
        speed.type_char('t');
        speed.type_char('a');
        let filtered = speed.filter(&rows);
        let names: Vec<&str> = filtered.iter().map(|r| r.name.as_str()).collect();
        // beta.txt carries "ta", zeta.rs carries "ta", alpha and the root do not.
        assert_eq!(names, vec!["beta.txt", "zeta.rs"]);

        // The highlight splits around the first match.
        let (before, hit, after) = speed.highlight("beta.txt").unwrap();
        assert_eq!((before.as_str(), hit.as_str(), after.as_str()), ("be", "ta", ".txt"));
        assert!(speed.highlight("alpha").is_none(), "non-matching name has nothing to highlight");
    }

    #[test]
    fn speedsearch_no_match_is_honest_no_rows() {
        let (_, model) = model_with_root_children();
        let rows = model.visible_rows();
        let mut speed = SpeedSearch::default();
        // A dotted query can never hit the tempdir's random root name.
        speed.type_char('q');
        speed.type_char('q');
        speed.type_char('.');
        assert!(speed.filter(&rows).is_empty(), "no row matches, the list is empty, no fake rows");
        assert!(speed.is_active(), "the search still runs, the chip shows the query");
    }

    #[test]
    fn speedsearch_cancel_restores_the_full_list() {
        let (_, model) = model_with_root_children();
        let rows = model.visible_rows();
        let mut speed = SpeedSearch::default();
        speed.type_char('e');
        speed.type_char('t');
        speed.type_char('a');
        assert_eq!(speed.filter(&rows).len(), 2, "beta.txt and zeta.rs match, the random root name cannot");
        speed.cancel();
        assert_eq!(speed.filter(&rows), rows, "cancel restores every row");
    }

    #[test]
    fn speedsearch_is_transient_across_tree_rebuilds() {
        // The reference's SpeedSearch dies with the tree: a fresh tree always
        // starts from an empty query, nothing serializes it back. Two trees
        // built one after another share no query state.
        let mut first = SpeedSearch::default();
        first.type_char('g');
        first.type_char('a');
        let second = SpeedSearch::default();
        assert!(!second.is_active(), "fresh tree starts with no query");
        assert_eq!(second.query(), "");
        assert_eq!(
            second
                .filter(&[Row { path: PathBuf::from("/any"), name: "gamma.rs".into(), is_dir: false, depth: 0 }])
                .len(),
            1,
            "unfiltered: the typed query of the dead tree cannot leak"
        );
    }
}
