//! The Coverage tool window (coverage/index.ts): "Run with Coverage" runs
//! a configuration through `coverage_prepare` and, when the run exits,
//! `coverage_collect` adds the suite; "Import a Coverage Report…" reads a
//! report collected elsewhere through `coverage_import`. The pane is
//! CoverageView's port: one suite (the last collected or imported), the
//! Element / Line, % / Branch, % tree (model.ts coverageTree + sortTree).
//!
//! Port gaps vs src/features/coverage: the editor gutter contribution
//! (gutter.ts `coverage.gutter`) needs the port editor's lane-marker
//! seam (run_gutter.rs paints LineDecoration icons, no lane-stripe
//! provider like gutterLaneMarkers), so gutter stripes stay unported;
//! project-tree badges (store.ts syncCoverageViews) and the Manage
//! Reports overlay (reports.tsx) stay out the same way. Suite tabs and
//! column resizing (columns.ts) follow: the pane shows the newest
//! suite, fixed columns.

use std::path::{Path, PathBuf};

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{AnyElement, ClickEvent, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, EventEmitter, FocusHandle, ParentElement, Render, Styled, Window, div, px};
use ide_coverage::{CoveragePrepared, CoverageReportSpec, CoverageSuite};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_run::RunConfig;

/// One coverage suite (store.ts Suite): the name and the report data.
#[derive(Clone, Debug)]
pub struct CoverageSuiteRow {
    /// Run configuration name, or the imported report's file name.
    pub name: String,
    pub data: CoverageSuite,
    /// The report file of an imported suite, None after a run.
    pub file: Option<PathBuf>,
}

/// A tree node (model.ts CoverageNode): a directory or file with sums.
#[derive(Clone, Debug)]
struct CoverageNode {
    path: PathBuf,
    name: String,
    dir: bool,
    children: Vec<CoverageNode>,
    lines_total: u32,
    lines_covered: u32,
    branches_total: u32,
    branches_covered: u32,
}

/// IDEA style: `85% (17/20)`, whole percent unless below 1 (model.ts formatPercent).
pub fn format_percent(covered: u32, total: u32) -> String {
    if total == 0 {
        return "n/a".into();
    }
    let p = (covered as f64) * 100.0 / total as f64;
    let shown = if p > 0.0 && p < 1.0 { "<1".to_string() } else { format!("{}", p.floor() as u64) };
    format!("{shown}% ({covered}/{total})")
}

/// The files of `suite` as a directory tree relative to `root`, single-child
/// directory chains compacted, every directory summing its children
/// (model.ts coverageTree, compactDirs = true).
fn coverage_tree(suite: &CoverageSuite, root: &Path) -> Vec<CoverageNode> {
    let mut top = CoverageNode {
        path: root.to_path_buf(),
        name: String::new(),
        dir: true,
        children: Vec::new(),
        lines_total: 0,
        lines_covered: 0,
        branches_total: 0,
        branches_covered: 0,
    };
    let prefix = format!("{}/", root.to_string_lossy().trim_end_matches('/'));
    for f in &suite.files {
        let path_str = f.path.to_string_lossy().to_string();
        let path = Path::new(&path_str);
        let inside = path_str.starts_with(&prefix);
        let rel: String =
            if inside { path_str[prefix.len()..].to_string() } else { path_str.trim_start_matches('/').to_string() };
        let parts: Vec<&str> = rel.split('/').collect();
        let mut node = &mut top;
        let mut base = if inside { root.to_path_buf() } else { PathBuf::new() };
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            base = if base.as_os_str().is_empty() && !inside {
                PathBuf::from(format!("/{part}"))
            } else {
                base.join(part)
            };
            let existing = node.children.iter().position(|c| c.dir && c.name == *part);
            let index = match existing {
                Some(i) => i,
                None => {
                    node.children.push(CoverageNode {
                        path: base.clone(),
                        name: (*part).to_string(),
                        dir: true,
                        children: Vec::new(),
                        lines_total: 0,
                        lines_covered: 0,
                        branches_total: 0,
                        branches_covered: 0,
                    });
                    node.children.len() - 1
                }
            };
            node = &mut node.children[index];
        }
        node.children.push(CoverageNode {
            path: path.to_path_buf(),
            name: parts[parts.len() - 1].to_string(),
            dir: false,
            children: Vec::new(),
            lines_total: f.lines_total,
            lines_covered: f.lines_covered,
            branches_total: f.branches_total,
            branches_covered: f.branches_covered,
        });
    }
    fn sum(n: &mut CoverageNode) {
        if !n.dir {
            return;
        }
        for c in &mut n.children {
            sum(c);
        }
        let (lt, lc, bt, bc) = n.children.iter().fold((0, 0, 0, 0), |a, c| {
            (a.0 + c.lines_total, a.1 + c.lines_covered, a.2 + c.branches_total, a.3 + c.branches_covered)
        });
        n.lines_total = lt;
        n.lines_covered = lc;
        n.branches_total = bt;
        n.branches_covered = bc;
    }
    fn compact(n: CoverageNode) -> CoverageNode {
        let mut cur = n;
        while cur.dir && cur.children.len() == 1 && cur.children[0].dir {
            let only = cur.children.pop().expect("length checked");
            cur = CoverageNode {
                path: only.path,
                name: if cur.name.is_empty() { only.name } else { format!("{}/{}", cur.name, only.name) },
                dir: true,
                children: only.children,
                lines_total: only.lines_total,
                lines_covered: only.lines_covered,
                branches_total: only.branches_total,
                branches_covered: only.branches_covered,
            };
        }
        cur.children = cur.children.into_iter().map(compact).collect();
        cur
    }
    sum(&mut top);
    top.children.into_iter().map(compact).collect()
}

/// model.ts sortTree, SortKey: name (directories first) or a percentage
/// (files without data last).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverageSortKey {
    Name,
    Lines,
    Branches,
}

fn percent(covered: u32, total: u32) -> Option<f64> {
    if total > 0 { Some((covered as f64) * 100.0 / total as f64) } else { None }
}

fn sort_tree(nodes: Vec<CoverageNode>, key: CoverageSortKey, ascending: bool) -> Vec<CoverageNode> {
    let dir = if ascending { 1.0 } else { -1.0 };
    let mut sorted = nodes;
    sorted.sort_by(|a, b| {
        if key == CoverageSortKey::Name {
            if a.dir != b.dir {
                return if a.dir { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
            }
            return a.name.cmp(&b.name);
        }
        let va = if key == CoverageSortKey::Lines {
            percent(a.lines_covered, a.lines_total)
        } else {
            percent(a.branches_covered, a.branches_total)
        };
        let vb = if key == CoverageSortKey::Lines {
            percent(b.lines_covered, b.lines_total)
        } else {
            percent(b.branches_covered, b.branches_total)
        };
        match (va, vb) {
            (Some(x), Some(y)) => {
                let by_value = (dir * (x - y)).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal);
                by_value.then_with(|| a.name.cmp(&b.name))
            }
            (None, None) => a.name.cmp(&b.name),
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
        }
    });
    sorted
        .into_iter()
        .map(|n| if n.dir { CoverageNode { children: sort_tree(n.children, key, ascending), ..n } } else { n })
        .collect()
}

/// Pane events to the shell (UnitTestsEvent's shape).
pub enum CoverageEvent {
    /// The empty state's "Run with Coverage" row: run the selected
    /// configuration with coverage (CoverageView.tsx:107).
    RunRequested,
    /// The empty state's "Import a report collected in CI from disk" row
    /// (CoverageView.tsx:110): the file picker plus coverage_import.
    ImportRequested,
    /// A file row activated: open it in the editor (CoverageView.tsx:172).
    OpenFile(PathBuf),
}

/// The pane: the suite tree, or the empty state while nothing ran.
pub struct CoveragePane {
    theme: IslandsTheme,
    focus_handle: FocusHandle,
    /// The shown suite (store.ts: newest first, one active; the port keeps the last one).
    suite: Option<CoverageSuiteRow>,
    /// Whether the active suite's coverage is shown in editors (gutter gap
    /// above; the flag still mirrors coverage.show / coverage.hide).
    visible: bool,
    sort: (CoverageSortKey, bool),
    expanded: Vec<PathBuf>,
    /// Whether `expanded` was seeded for the current suite (CoverageView.tsx:96).
    expanded_seeded: bool,
}

impl EventEmitter<CoverageEvent> for CoveragePane {}

/// Convenience constructor mirroring ports.rs's pane construction.
pub fn coverage_pane(window: &mut Window, cx: &mut App) -> Entity<CoveragePane> {
    cx.new(|cx| CoveragePane::new(window, cx))
}

impl CoveragePane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            focus_handle: cx.focus_handle(),
            suite: None,
            visible: false,
            sort: (CoverageSortKey::Name, true),
            expanded: Vec::new(),
            expanded_seeded: false,
        }
    }

    /// The pane's root focus handle.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// addSuite (store.ts:61): the newest suite becomes the shown one.
    pub fn add_suite(&mut self, name: String, data: CoverageSuite, file: Option<PathBuf>, cx: &mut Context<Self>) {
        self.suite = Some(CoverageSuiteRow { name, data, file });
        self.visible = true;
        // The tree starts with every directory expanded (CoverageView.tsx:96).
        cx.notify();
    }

    /// setCoverageVisible (store.ts:91): the pane keeps the flag that
    /// coverage.show / coverage.hide flip.
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.visible = visible && self.suite.is_some();
        cx.notify();
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn has_suite(&self) -> bool {
        self.suite.is_some()
    }

    /// The active suite's data (shownFileCoverage's suite half).
    pub fn suite(&self) -> Option<&CoverageSuite> {
        self.suite.as_ref().map(|s| &s.data)
    }

    fn toggle_dir(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Some(i) = self.expanded.iter().position(|p| p == path) {
            self.expanded.remove(i);
        } else {
            self.expanded.push(path.to_path_buf());
        }
        cx.notify();
    }

    fn cycle_sort(&mut self, key: CoverageSortKey, cx: &mut Context<Self>) {
        // toggleSort (CoverageView.tsx:131): same key flips direction, a
        // new key starts ascending.
        let (current, ascending) = self.sort;
        self.sort = if current == key { (key, !ascending) } else { (key, key == CoverageSortKey::Name) };
        cx.notify();
    }

    fn metric(&self, covered: u32, total: u32) -> impl IntoElement {
        let typography = IslandsTheme::TYPOGRAPHY;
        let theme = self.theme.clone();
        Label::new(format_percent(covered, total))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_small))
            .text_color(theme.ink_muted())
    }

    fn row(&self, node: &CoverageNode, depth: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let name = node.name.clone();
        let expanded = self.expanded.iter().any(|p| p == &node.path);
        let is_dir = node.dir;
        let lines = self.metric(node.lines_covered, node.lines_total);
        let branches = self.metric(node.branches_covered, node.branches_total).into_any_element();
        let path = node.path.clone();
        let dir_path = node.path.clone();
        let row = div()
            .id(SharedString::from(format!("coverage-row-{}", node.path.to_string_lossy())))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .pl(px(depth as f32 * spacing.two + spacing.two))
            .py(px(spacing.one_half))
            .hover(|row| row.bg(theme.palette.bg_hover))
            .child(div().flex().w(px(spacing.two)).text_color(theme.ink_muted()).child(Label::new(if is_dir {
                if expanded { "▾" } else { "▸" }
            } else {
                ""
            })))
            .child(
                div().flex_1().child(
                    Label::new(name)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                ),
            )
            .child(lines)
            .child(branches)
            .cursor_pointer();
        if is_dir {
            row.on_click(cx.listener(move |this: &mut CoveragePane, _: &ClickEvent, _window, cx| {
                this.toggle_dir(&dir_path, cx);
            }))
        } else {
            row.on_click(cx.listener(move |_: &mut CoveragePane, _: &ClickEvent, _window, cx| {
                cx.emit(CoverageEvent::OpenFile(path.clone()));
            }))
        }
    }

    fn tree_rows(&self, nodes: &[CoverageNode], depth: usize, out: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        for node in nodes {
            let collapsed = node.dir && !self.expanded.iter().any(|p| p == &node.path);
            out.push(self.row(node, depth, cx).into_any_element());
            if node.dir && !collapsed {
                self.tree_rows(&node.children, depth + 1, out, cx);
            }
        }
    }
}

impl Render for CoveragePane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let Some(suite) = self.suite.clone() else {
            // The empty state (CoverageView.tsx:100-116): the two rows
            // run the selected configuration with coverage / open the
            // import picker.
            return div()
                .id("coverage-root")
                .track_focus(&self.focus_handle)
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(spacing.one))
                .p(px(spacing.two))
                .child(
                    Label::new(tx.tx("No coverage data", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .child(
                    Label::new(tx.tx("Run a configuration with coverage to see which lines its tests execute.", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .child(
                    div()
                        .id("coverage-actions")
                        .flex()
                        .gap(px(spacing.two))
                        .child(
                            div()
                                .id("coverage-run")
                                .cursor_pointer()
                                .child(
                                    Label::new(tx.tx("Run with Coverage", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_muted()),
                                )
                                .on_click(cx.listener(move |_: &mut CoveragePane, _: &ClickEvent, _window, cx| {
                                    cx.emit(CoverageEvent::RunRequested);
                                })),
                        )
                        .child(
                            div()
                                .id("coverage-import")
                                .cursor_pointer()
                                .child(
                                    Label::new(tx.tx("Import a report collected in CI from disk", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_muted()),
                                )
                                .on_click(cx.listener(move |_: &mut CoveragePane, _: &ClickEvent, _window, cx| {
                                    cx.emit(CoverageEvent::ImportRequested);
                                })),
                        ),
                )
                .into_any_element();
        };
        let branches = suite.data.has_branches;
        // Translated strings resolved up front: header_cell and tree_rows
        // borrow cx mutably.
        let banner_text = if self.visible {
            None
        } else {
            Some(tx.tx("Coverage is hidden in editors and the project view.", &[]).to_string())
        };
        let empty_text = tx.tx("The report covers no files", &[]).to_string();
        // `tx`'s borrow of cx ends here: header_cell and tree_rows take cx
        // mutably below.
        let _ = tx;
        // The column headers (CoverageView.tsx:67-71, columns verbatim),
        // sortable buttons.
        let (sort_key, sort_ascending) = self.sort;
        let header_cell = |key: CoverageSortKey, label: &str, cx: &mut Context<Self>| {
            let tx = i18n::text_catalogs(cx);
            let marker = if sort_key == key { if sort_ascending { " ↑" } else { " ↓" } } else { "" };
            let mut cell = div()
                .id(SharedString::from(format!("coverage-sort-{label}")))
                .cursor_pointer()
                .child(
                    Label::new(format!("{}{}", tx.tx(label, &[]), marker))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
                .on_click(cx.listener(move |this: &mut CoveragePane, _: &ClickEvent, _window, cx| {
                    this.cycle_sort(key, cx);
                }));
            if key != CoverageSortKey::Name {
                cell = cell.w(px(120.0));
            } else {
                cell = cell.flex_1();
            }
            cell
        };
        let name_header = header_cell(CoverageSortKey::Name, "Element", cx);
        let lines_header = header_cell(CoverageSortKey::Lines, "Line, %", cx);
        let branches_header = if branches {
            header_cell(CoverageSortKey::Branches, "Branch, %", cx).into_any_element()
        } else {
            div().into_any_element()
        };
        // The suite's tree, sorted and with every directory expanded by
        // default (CoverageView.tsx:96 effectiveExpanded).
        let project_root =
            ide_gpui::platform::ipc::host(cx).project(WindowRegistry::MAIN).map(|p| p.root.clone()).unwrap_or_default();
        let roots = coverage_tree(&suite.data, &project_root);
        if !self.expanded_seeded {
            // The tree starts with every directory expanded (CoverageView.tsx:96).
            self.expanded = roots.iter().filter(|n| n.dir).map(|n| n.path.clone()).collect();
            self.expanded_seeded = true;
        }
        let sorted = sort_tree(roots, sort_key, sort_ascending);
        let mut rows = Vec::new();
        self.tree_rows(&sorted, 0, &mut rows, cx);
        let banner = if let Some(text) = banner_text {
            div()
                .id("coverage-hidden-banner")
                .p(px(spacing.one))
                .child(
                    Label::new(text)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        };
        div()
            .id("coverage-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(banner)
            .child(
                div()
                    .id("coverage-header")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .child(name_header)
                    .child(lines_header)
                    .child(branches_header),
            )
            .child(div().id("coverage-tree").flex_1().flex().flex_col().overflow_y_scroll().children(rows).children(
                if sorted.is_empty() {
                    vec![
                        Label::new(empty_text)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint())
                            .into_any_element(),
                    ]
                } else {
                    Vec::new()
                },
            ))
            .into_any_element()
    }
}

/// prepare (executor.ts:68): how to run `config` with coverage, or which
/// tool is missing / why it is unsupported. The missing-tool notification's
/// Install action (notifyMissingTool, executor.ts:36) stays out: the
/// notification actions surface has no run-config arm in the port.
pub async fn coverage_prepare(host: &std::sync::Arc<ide_host::Host>, config: RunConfig) -> Result<PreparedRun, String> {
    match ide_host::ops::coverage::coverage_prepare(host, WindowRegistry::MAIN, config).await {
        Ok(CoveragePrepared::Ready { runner: _runner, launch, report }) => Ok(PreparedRun { launch: *launch, report }),
        Ok(CoveragePrepared::MissingTool { tool, message, install: _ }) => {
            Err(format!("{tool} is not installed: {message}"))
        }
        Ok(CoveragePrepared::Unsupported { reason }) => Err(reason),
        Err(e) => Err(e.to_string()),
    }
}

/// What to launch instead of the configuration, and where the report will be.
pub struct PreparedRun {
    pub launch: RunConfig,
    pub report: CoverageReportSpec,
}

/// collect (executor.ts:107): reads the report a run left behind.
pub async fn coverage_collect(
    host: &std::sync::Arc<ide_host::Host>,
    report: &CoverageReportSpec,
) -> Result<CoverageSuite, String> {
    ide_host::ops::coverage::coverage_collect(host, WindowRegistry::MAIN, report.clone())
        .await
        .map_err(|e| e.to_string())
}

/// importReport (reports.tsx:59): reads a report collected elsewhere.
pub async fn coverage_import(host: &std::sync::Arc<ide_host::Host>, path: &Path) -> Result<CoverageSuite, String> {
    let ipc_path = ide_core::IpcPath::from(path.to_path_buf());
    ide_host::ops::coverage::coverage_import(host, WindowRegistry::MAIN, ipc_path).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::IpcPath;
    use ide_coverage::{CoverageSuite, FileCoverage};

    fn suite(files: Vec<FileCoverage>) -> CoverageSuite {
        CoverageSuite { runner: "test".into(), has_branches: true, files }
    }

    fn file(path: &str, lines_total: u32, lines_covered: u32) -> FileCoverage {
        FileCoverage {
            path: IpcPath::from(PathBuf::from(path)),
            lines: Vec::new(),
            lines_total,
            lines_covered,
            branches_total: 4,
            branches_covered: 2,
        }
    }

    #[test]
    fn format_percent_matches_model_ts() {
        // model.ts formatPercent: whole percent, "<1" under one, n/a empty.
        assert_eq!(format_percent(17, 20), "85% (17/20)");
        assert_eq!(format_percent(1, 400), "<1% (1/400)");
        assert_eq!(format_percent(0, 0), "n/a");
    }

    #[test]
    fn tree_compacts_single_child_chains_and_sums() {
        let root = Path::new("/p");
        let data =
            suite(vec![file("/p/src/lib/a.rs", 10, 5), file("/p/src/lib/b.rs", 10, 9), file("/other/x.py", 4, 4)]);
        let nodes = coverage_tree(&data, root);
        // src/lib is one compacted row named src/lib, with two file children.
        assert_eq!(nodes.len(), 2, "src/lib and the outside /other");
        let src = nodes.iter().find(|n| n.name.contains("src")).expect("src chain");
        assert_eq!(src.name, "src/lib");
        assert_eq!(src.children.len(), 2);
        assert_eq!(src.lines_total, 20);
        assert_eq!(src.lines_covered, 14);
    }

    #[test]
    fn sort_tree_by_lines_orders_directories_first_then_percent() {
        let root = Path::new("/p");
        let data = suite(vec![file("/p/low.rs", 10, 2), file("/p/high.rs", 10, 8), file("/p/empty.rs", 0, 0)]);
        let nodes = coverage_tree(&data, root);
        let ascending = sort_tree(nodes, CoverageSortKey::Lines, true);
        let names: Vec<&str> = ascending.iter().map(|n| n.name.as_str()).collect();
        // empty (no data) last, low before high.
        assert_eq!(names, vec!["low.rs", "high.rs", "empty.rs"]);
    }
}
