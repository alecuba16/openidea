//! The Unit Tests tool window (run/index.ts:619-627 registerToolWindow id
//! "unitTests", title "Unit Tests", anchor "bottom", stripe "onUse",
//! order 7, component UnitTestsView): the .NET solution's test projects,
//! listed without running them (unitTests.ts:87 `discover`). Any node
//! runs, debugs or covers through the project's `dotnet-test`
//! configuration, and the last result of every run stays on its node.
//!
//! The discovery builds each test project (or reuses its last listing
//! while its assembly is unchanged, unitTests.ts:124's call) and the
//! pane groups the tests project › namespace › class › test › case
//! (testPath, unitTests.ts:75). Per-test `testMethods` filters
//! (dotnetTypes.ts:219) and result folding (applyRun, unitTests.ts:277)
//! stay out: the port's `command_args` building lacks the `--filter`
//! plumbing the run needs (detect/dotnet.rs:120), so a run always starts
//! the whole project's config, what TS `runUnitTests` does with
//! `names === null` (unitTests.ts:241).

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_run::RunConfig;
use ide_run::dotnet_tests::DiscoveredTest;

/// One discovered test (unitTests.ts:56's discovered map entry).
#[derive(Clone, Debug, PartialEq)]
pub struct DiscoveredRow {
    pub class_name: String,
    pub method: String,
    pub case: Option<String>,
    pub file: Option<String>,
    pub line: Option<u32>,
}

impl DiscoveredRow {
    fn from_test(test: &DiscoveredTest) -> Self {
        Self {
            class_name: test.class_name.clone(),
            method: test.method.clone(),
            case: test.case.clone(),
            file: test.file.clone(),
            line: test.line,
        }
    }

    /// testPath (unitTests.ts:75): project › namespace › classes ›
    /// method, the case under the test when discovery reported one.
    fn path(&self, project: &str) -> Vec<String> {
        let mut path = vec![project.to_string()];
        path.extend(class_path(&self.class_name));
        path.push(self.method.clone());
        if let Some(case) = &self.case {
            if case != &self.method {
                path.push(case.clone());
            }
        }
        path
    }
}

/// classPath (unitTests.ts:69): `Ns.Outer+Inner` -> ["Ns", "Outer",
/// "Inner"]; no namespace level for the global namespace.
pub fn class_path(class_name: &str) -> Vec<String> {
    let nested = class_name.find('+');
    let outer = match nested {
        Some(at) => &class_name[..at],
        None => class_name,
    };
    let dot = outer.rfind('.');
    match dot {
        Some(at) => {
            let mut path = vec![outer[..at].to_string()];
            path.extend(class_name[at + 1..].split('+').map(str::to_string));
            path
        }
        None => class_name.split('+').map(str::to_string).collect(),
    }
}

/// One test project row: the detected `dotnet-test` config the pane runs
/// (unitTests.ts:21 UnitTestProject) with its discovery (UnitTestRow's
/// discovered fields).
#[derive(Clone)]
pub struct UnitTestRow {
    /// The project's display name (projectName, unitTests.ts:163: the
    /// .csproj file's stem, the config's name when empty).
    pub name: String,
    /// The `project` param, relative to the root (unitTests.ts:23).
    pub project: String,
    /// The config id Run and Debug start (unitTests.ts:249 adoptTemporary
    /// keeps the detected config for a whole-project run).
    pub config: RunConfig,
    /// The test assembly (unitTests.ts:26 targetPath).
    pub target_path: String,
    /// The build's errors when the project does not build (unitTests.ts:28).
    pub error: Option<String>,
    /// Discovery still running for this project (unitTests.ts:30).
    pub discovering: bool,
    /// The project's discovered tests (discover's `discovered` map,
    /// unitTests.ts:56), sorted class › method › case (rebuild, :171).
    pub tests: Vec<DiscoveredRow>,
}

impl UnitTestRow {
    /// projectName (unitTests.ts:163): the project file's stem, the
    /// config's name when the file part is empty.
    pub fn name_of(config: &RunConfig) -> String {
        let project = config.extras.params.get("project").cloned().unwrap_or_default();
        let file = project.rsplit(['/', '\\']).next().unwrap_or_default();
        let name = file.trim_end_matches(".csproj").trim_end_matches(".fsproj").trim_end_matches(".vbproj");
        if name.is_empty() { config.name.clone() } else { name.to_string() }
    }

    fn from_config(config: RunConfig) -> Self {
        let name = Self::name_of(&config);
        let project = config.extras.params.get("project").cloned().unwrap_or_default();
        Self { name, project, config, target_path: String::new(), error: None, discovering: true, tests: Vec::new() }
    }

    /// Whether the row renders anything (UnitTestsView's `hasChildren`).
    fn is_empty(&self) -> bool {
        self.tests.is_empty() && self.error.is_none()
    }
}

/// The window's test projects from the run store's detected configs
/// (discover, unitTests.ts:87): the dotnet-test rows of `run_configs`.
/// Pure, so the fold's filter stays testable.
pub fn project_rows(configs: &[RunConfig]) -> Vec<UnitTestRow> {
    let mut seen: Vec<String> = Vec::new();
    let mut rows: Vec<UnitTestRow> = Vec::new();
    for config in configs {
        if config.kind != "dotnet-test" || !config.detected {
            continue;
        }
        let project = config.extras.params.get("project").cloned().unwrap_or_default();
        // discover's seen set (unitTests.ts:96): one row per project.
        if project.is_empty() || seen.contains(&project) {
            continue;
        }
        seen.push(project.clone());
        rows.push(UnitTestRow::from_config(config.clone()));
    }
    rows
}

/// The pane: the toolbar (run/debug/refresh rows), the project › test tree
/// and the selection's output. Keyboard: Up/Down move the selection, Enter
/// runs, Escape hands focus back (the Tree's nav rows, UnitTestsView.tsx:167).
pub struct UnitTestsPane {
    theme: IslandsTheme,
    rows: Vec<UnitTestRow>,
    selected: Option<usize>,
    loading: bool,
    /// Why the load could not start (the State's error, unitTests.ts:41).
    error: Option<String>,
    focus_handle: FocusHandle,
}

/// What the pane asks the shell to do (UnitTestsView's toolbar buttons
/// and context rows, UnitTestsView.tsx:77-101).
pub enum UnitTestsEvent {
    /// Run the project at the index (contextMenu's run, :84).
    Run(usize),
    /// Debug the project at the index (contextMenu's debug, :85).
    Debug(usize),
    /// unitTests.refresh (index.ts:664 discover(true)): reload the
    /// configs and re-list the projects.
    Refresh,
    /// stopDiscovery (unitTests.ts:142): cancel discovery's requests.
    Stop,
}

/// The pane's flattened visible rows: a project with its tests under it
/// (the Tree's nodes, UnitTestsView.tsx:167), so keyboard selection
/// walks tests too.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneRow {
    /// The project row's index in `rows`.
    pub project: usize,
    /// The path under the project (testPath, unitTests.ts:75).
    pub path: Vec<String>,
    /// The discovered test, when this row is a test (methods' entry,
    /// unitTests.ts:54: the project and `Class.Method` a run filters).
    pub test: Option<DiscoveredRow>,
}

pub fn unit_tests_pane(window: &mut Window, cx: &mut App) -> Entity<UnitTestsPane> {
    cx.new(|cx| UnitTestsPane::new(window, cx))
}

impl UnitTestsPane {
    /// The project row count (runUnitTests' every-project walk,
    /// unitTests.ts:241).
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// The row's config (adoptTemporary's detected config, unitTests.ts:249).
    pub fn row_config(&self, index: usize) -> Option<&RunConfig> {
        self.rows.get(index).map(|row| &row.config)
    }

    /// Each row's project and framework params (discover's call,
    /// unitTests.ts:127: `config.params?.framework ?? ""`).
    pub fn row_ids(&self) -> Vec<(String, String)> {
        self.rows
            .iter()
            .map(|row| (row.project.clone(), row.config.extras.params.get("framework").cloned().unwrap_or_default()))
            .collect()
    }

    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            rows: Vec::new(),
            selected: None,
            loading: true,
            error: None,
            focus_handle: cx.focus_handle(),
        }
    }

    /// The pane's root focus handle (focus_bottom_window's target).
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// run_configs answered (discover's loop, unitTests.ts:119): the
    /// project rows rebuild from the fresh configs, every one
    /// discovering (unitTests.ts:105).
    pub fn configs_updated(&mut self, configs: Vec<RunConfig>, cx: &mut Context<Self>) {
        self.rows = project_rows(&configs);
        if self.selected.is_some_and(|i| i >= self.rows.len()) {
            self.selected = self.rows.len().checked_sub(1);
        }
        self.loading = false;
        self.error = None;
        cx.notify();
    }

    /// The load failed (the catch of discover's call, unitTests.ts:131).
    pub fn load_failed(&mut self, error: String, cx: &mut Context<Self>) {
        self.error = Some(error);
        self.loading = false;
        cx.notify();
    }

    /// Discovering again (unitTests.refresh / the pane's first load).
    pub fn set_loading(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        cx.notify();
    }

    /// One project's discovery answered (discover's patch, unitTests.ts:129:
    /// targetPath, the build error, the tests).
    pub fn discovery_updated(
        &mut self,
        project: &str,
        target_path: String,
        error: Option<String>,
        tests: Option<Vec<DiscoveredTest>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.project == project) {
            row.target_path = target_path;
            row.error = error;
            row.discovering = false;
            if let Some(tests) = tests {
                row.tests = tests.iter().map(DiscoveredRow::from_test).collect();
                row.tests.sort_by(|a, b| {
                    a.class_name.cmp(&b.class_name).then(a.method.cmp(&b.method)).then(a.case.cmp(&b.case))
                });
            }
        }
        cx.notify();
    }

    /// Discovery ended (discover's closing setState, unitTests.ts:136).
    pub fn discovery_finished(&mut self, cx: &mut Context<Self>) {
        self.loading = false;
        cx.notify();
    }

    /// stopDiscovery (unitTests.ts:148): every project stops discovering
    /// and the pane stops loading; its requests were already cancelled.
    pub fn stop_discovery(&mut self, cx: &mut Context<Self>) {
        self.loading = false;
        for row in &mut self.rows {
            row.discovering = false;
        }
        cx.notify();
    }

    /// The pane's flattened rows: each project with its tests under it.
    pub fn pane_rows(&self) -> Vec<PaneRow> {
        let mut pane_rows = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            pane_rows.push(PaneRow { project: index, path: vec![row.name.clone()], test: None });
            for test in &row.tests {
                pane_rows.push(PaneRow { project: index, path: test.path(&row.name), test: Some(test.clone()) });
            }
        }
        pane_rows
    }

    fn select(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if self.selected != index && index.is_some_and(|i| i < self.pane_rows().len()) {
            self.selected = index;
            cx.notify();
        }
    }

    /// The output pane's lines (UnitTestsView.tsx:212): a project's build
    /// error, the empty row without one.
    fn output_lines(&self, row: &UnitTestRow) -> Vec<String> {
        row.error.clone().map(|e| e.lines().map(str::to_string).collect()).unwrap_or_default()
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.pane_rows().len();
        match event.keystroke.key.as_str() {
            "up" => {
                let next = self.selected.unwrap_or(0).saturating_sub(1);
                self.select(Some(next), cx);
            }
            "down" if self.selected.unwrap_or(count.saturating_sub(1)) + 1 < count => {
                self.select(Some(self.selected.unwrap_or(count.saturating_sub(1)) + 1), cx);
            }
            "enter" if self.selected.is_some() => {
                let index = self.selected.unwrap();
                let project = self.pane_rows()[index].project;
                cx.emit(UnitTestsEvent::Run(project));
            }
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }
}

impl EventEmitter<UnitTestsEvent> for UnitTestsPane {}

impl Render for UnitTestsPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let rows = self.rows.clone();
        let mut page = div()
            .id("unit-tests")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_key(event, window, cx)))
            .flex()
            .flex_col()
            .size_full();
        // The toolbar (UnitTestsView.tsx:114): the run/debug/refresh rows
        // and the Stop row while discovering (Stop Test Discovery,
        // unitTests.stopDiscovery, index.ts:672).
        let shell_refresh = cx.entity().downgrade();
        let shell_stop = shell_refresh.clone();
        page = page.child(
            div()
                .id("unit-tests-toolbar")
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .px(px(spacing.two))
                .py(px(spacing.one))
                .child(
                    div()
                        .id("unit-tests-refresh")
                        .cursor_pointer()
                        .text_size(px(typography.fs_ui))
                        .text_color(if self.loading { theme.ink_faint() } else { theme.ink() })
                        .child(Label::new(tx.tx("Refresh Unit Tests", &[])))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _window, cx| {
                            if let Some(pane) = shell_refresh.upgrade() {
                                pane.update(cx, |_, cx| cx.emit(UnitTestsEvent::Refresh));
                            }
                        })),
                )
                .when(self.loading, |row| {
                    row.child(
                        div()
                            .id("unit-tests-stop")
                            .cursor_pointer()
                            .text_size(px(typography.fs_ui))
                            .child(Label::new(tx.tx("Stop Test Discovery", &[])).text_color(theme.ink_muted()))
                            .on_click(cx.listener(move |_, _: &ClickEvent, _window, cx| {
                                if let Some(pane) = shell_stop.upgrade() {
                                    pane.update(cx, |_, cx| cx.emit(UnitTestsEvent::Stop));
                                }
                            })),
                    )
                }),
        );
        // The empty row (UnitTestsView.tsx:104): the load's error, no
        // test projects, or no tests.
        if self.rows.is_empty() {
            let empty = if let Some(error) = &self.error {
                error.clone()
            } else {
                tx.tx("No .NET test projects", &[]).to_string()
            };
            return page
                .child(
                    div()
                        .id("unit-tests-empty")
                        .flex()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .child(Label::new(empty).text_color(theme.ink_muted())),
                )
                .into_any_element();
        }
        // The tree (UnitTestsView.tsx:167): each project with its tests
        // under it, project › namespace › class › test › case. Each
        // row's Run and Debug buttons start the project's config (the
        // context menu rows, :84-85).
        let mut list = div().id("unit-tests-list").flex().flex_col().flex_1().overflow_y_scroll();
        let pane_rows = self.pane_rows();
        for (index, pane_row) in pane_rows.iter().enumerate() {
            let selected = self.selected == Some(index);
            let indent = px(spacing.two) * (pane_row.path.len().saturating_sub(1) as f32);
            let row = &rows[pane_row.project];
            let (label, detail) = match &pane_row.test {
                Some(_) => {
                    let name = pane_row.path.last().cloned().unwrap_or_default();
                    (name, None)
                }
                None => {
                    // UnitTestsView.tsx:204: the project's detail is the
                    // build failure; a test count on a built project.
                    let detail = if row.discovering {
                        Some(tx.tx("Discovering tests…", &[]).to_string())
                    } else if row.error.is_some() {
                        Some(tx.tx("build failed", &[]).to_string())
                    } else if row.is_empty() {
                        Some(tx.tx("No tests", &[]).to_string())
                    } else {
                        None
                    };
                    (pane_row.path[0].clone(), detail)
                }
            };
            let run_label = tx.tx("Run '{name}'", &[("name", row.name.as_str())]).to_string();
            let debug_label = tx.tx("Debug '{name}'", &[("name", row.name.as_str())]).to_string();
            let weak = cx.entity().downgrade();
            let weak_debug = weak.clone();
            let project = pane_row.project;
            let mut line = div()
                .id(("unit-tests-row", index))
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .pl(indent)
                .pr(px(spacing.two))
                .py(px(spacing.one))
                .when(selected, |row| row.bg(theme.palette.bg_selected))
                .hover(|row| row.bg(theme.palette.bg_hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select(Some(index), cx);
                }))
                .child(Label::new(label).text_size(px(typography.fs_ui)).text_color(theme.ink()));
            if let Some(detail) = detail {
                line = line.child(Label::new(detail).text_size(px(typography.fs_small)).text_color(theme.ink_muted()));
            }
            if pane_row.test.is_none() {
                line = line
                    .child(
                        div()
                            .id(("unit-tests-run", index))
                            .cursor_pointer()
                            .child(
                                Label::new(run_label).text_size(px(typography.fs_small)).text_color(theme.ink_faint()),
                            )
                            .on_click(move |_, _window, cx| {
                                if let Some(pane) = weak.upgrade() {
                                    pane.update(cx, |_, cx| cx.emit(UnitTestsEvent::Run(project)));
                                }
                            }),
                    )
                    .child(
                        div()
                            .id(("unit-tests-debug", index))
                            .cursor_pointer()
                            .child(
                                Label::new(debug_label)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                            .on_click(move |_, _window, cx| {
                                if let Some(pane) = weak_debug.upgrade() {
                                    pane.update(cx, |_, cx| cx.emit(UnitTestsEvent::Debug(project)));
                                }
                            }),
                    );
            }
            list = list.child(line);
        }
        page = page.child(list);
        // The output pane (UnitTestsView.tsx:212): the selection's
        // output, the empty row without a selection.
        let output = match self
            .selected
            .and_then(|i| pane_rows.get(i).map(|p| p.project))
            .map(|p| &rows[p])
            .map(|row| self.output_lines(row))
        {
            Some(lines) if !lines.is_empty() => lines.join("\n"),
            _ => tx.tx("Select a test to see its output", &[]).to_string(),
        };
        page = page.child(
            div()
                .id("unit-tests-output")
                .flex()
                .border_t_1()
                .border_color(theme.palette.border)
                .px(px(spacing.two))
                .py(px(spacing.one))
                .child(Label::new(output).text_size(px(typography.fs_small)).text_color(theme.ink_muted())),
        );
        page.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_run::RunConfig;
    use std::collections::BTreeMap;

    fn dotnet_test(project: &str, detected: bool) -> RunConfig {
        let mut config = RunConfig {
            id: format!("dotnet:{project}:test:"),
            name: format!("dotnet test ({project})"),
            kind: "dotnet-test".into(),
            command: "dotnet".into(),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
            detected,
            is_test: true,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        };
        config.extras.params.insert("project".into(), project.to_string());
        config
    }

    #[test]
    fn project_rows_filter_the_dotnet_test_configs() {
        let rows = project_rows(&[
            dotnet_test("tests/Calc.Tests.csproj", true),
            // The same project twice keeps one row (discover's seen set).
            dotnet_test("tests/Calc.Tests.csproj", true),
            // Not a test config, and an undetected one stays out too.
            {
                let mut c = dotnet_test("tests/Other.csproj", true);
                c.kind = "dotnet".into();
                c
            },
            dotnet_test("tests/Undetected.csproj", false),
            dotnet_test("tests/Web.Tests.csproj", true),
        ]);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Calc.Tests", "Web.Tests"]);
    }

    #[test]
    fn row_names_take_the_project_file_stem() {
        // projectName (unitTests.ts:163): the file's stem without the
        // extension, on any of the three project extensions.
        assert_eq!(UnitTestRow::name_of(&dotnet_test("a/b/Calc.Tests.csproj", true)), "Calc.Tests");
        assert_eq!(UnitTestRow::name_of(&dotnet_test("x/Other.fsproj", true)), "Other");
        assert_eq!(UnitTestRow::name_of(&dotnet_test("x/y.vbproj", true)), "y");
        // The config's name when the project param is empty.
        let mut empty = dotnet_test("", true);
        empty.name = "dotnet test (fallback)".into();
        assert_eq!(UnitTestRow::name_of(&empty), "dotnet test (fallback)");
    }

    #[test]
    fn row_names_split_paths_on_windows_separators() {
        // The TS splits on [\\/], unitTests.ts:164.
        assert_eq!(UnitTestRow::name_of(&dotnet_test("a\\b\\Win.csproj", true)), "Win");
    }

    #[test]
    fn class_paths_split_namespace_and_nested_classes() {
        // classPath (unitTests.ts:69): namespace once, classes at '+'.
        assert_eq!(class_path("Shop.Orders.OrderTests"), ["Shop.Orders", "OrderTests"]);
        assert_eq!(class_path("OrderTests+Nested"), ["OrderTests", "Nested"]);
        assert_eq!(class_path("Ns.Outer+Mid+Inner"), ["Ns", "Outer", "Mid", "Inner"]);
        // No namespace level for the global namespace.
        assert_eq!(class_path("OrderTests"), ["OrderTests"]);
    }

    #[test]
    fn test_paths_group_project_class_method_case() {
        // testPath (unitTests.ts:75): the case under the test, and a
        // case named like the method adds no level (rebuild's filter).
        let test = DiscoveredRow {
            class_name: "Ns.OrderTests".into(),
            method: "Positive".into(),
            case: Some("Positive(n: 1)".into()),
            file: None,
            line: None,
        };
        assert_eq!(test.path("Shop.Tests"), ["Shop.Tests", "Ns", "OrderTests", "Positive", "Positive(n: 1)"]);
        let plain = DiscoveredRow {
            class_name: "OrderTests".into(),
            method: "Counts".into(),
            case: None,
            file: None,
            line: None,
        };
        assert_eq!(plain.path("Shop.Tests"), ["Shop.Tests", "OrderTests", "Counts"]);
    }
}
