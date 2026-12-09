//! The Unit Tests tool window (run/index.ts:619-627 registerToolWindow id
//! "unitTests", title "Unit Tests", anchor "bottom", stripe "onUse",
//! order 7, component UnitTestsView): the .NET solution's test projects,
//! listed without running them (unitTests.ts:87 `discover`). Any node
//! runs, debugs or covers through the project's `dotnet-test`
//! configuration, and the last result of every run stays on its node.
//!
//! The reference discovers every test method through the
//! `runDotnetDiscoverTests` host op (unitTests.ts:127) and groups them
//! project › namespace › class › test › case (testPath, unitTests.ts:75).
//! The port's host has no such op (no dotnet test discovery op exists in
//! ide-host/src/ops/run), so this pane honestly lists the detected
//! `dotnet-test` configurations themselves (ide-run detect/dotnet.rs:108,
//! kind "dotnet-test" with the project param): one row per test project,
//! its Run and Debug starting that config through the Run pane, exactly
//! what TS `runUnitTests` does for a whole-project selection
//! (unitTests.ts:241, `names === null`). Per-test discovery, per-method
//! `testMethods` filters (dotnetTypes.ts:219) and result folding
//! (applyRun, unitTests.ts:277) need the discovery op plus the
//! `--filter` command-line building the port's `command_args` lacks
//! (detect/dotnet.rs:120); both stay out until the host grows them.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_run::RunConfig;

/// One test project row: the detected `dotnet-test` config the pane runs
/// (unitTests.ts:21 UnitTestProject, the discovered-fields honest slice).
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
        Self { name, project, config }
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

/// The pane: the toolbar (run/debug/refresh rows), the project list and
/// the selection's output. Keyboard: Up/Down move the selection, Enter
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
}

pub fn unit_tests_pane(window: &mut Window, cx: &mut App) -> Entity<UnitTestsPane> {
    cx.new(|cx| UnitTestsPane::new(window, cx))
}

impl UnitTestsPane {
    /// The row count (runUnitTests' every-project walk, unitTests.ts:241).
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// The row's config (adoptTemporary's detected config, unitTests.ts:249).
    pub fn row_config(&self, index: usize) -> Option<&RunConfig> {
        self.rows.get(index).map(|row| &row.config)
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
    /// project rows rebuild from the fresh configs.
    pub fn configs_updated(&mut self, configs: Vec<RunConfig>, cx: &mut Context<Self>) {
        self.rows = project_rows(&configs);
        if self.selected.is_some_and(|i| i >= self.rows.len()) {
            self.selected = self.rows.len().checked_sub(1);
        }
        self.loading = false;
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

    fn select(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if self.selected != index && index.is_some_and(|i| i < self.rows.len()) {
            self.selected = index;
            cx.notify();
        }
    }

    /// The output pane's lines (UnitTestsView.tsx:74): a project's build
    /// error, nothing else without a discovery op.
    fn output_lines(&self, row: &UnitTestRow) -> Vec<String> {
        // No build error surface exists without discovery (the honest
        // slice: the project rows carry no error field until the
        // runDotnetDiscoverTests op lands).
        let _ = row;
        Vec::new()
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selected) = self.selected else { return };
        match event.keystroke.key.as_str() {
            "up" if selected > 0 => self.select(Some(selected - 1), cx),
            "down" if selected + 1 < self.rows.len() => self.select(Some(selected + 1), cx),
            "enter" => cx.emit(UnitTestsEvent::Run(selected)),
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
        // The toolbar (UnitTestsView.tsx:114): the run/debug/refresh
        // rows. Refresh reloads; stopDiscovery (the Stop row while
        // discovering, :126) stays off: the pane's one-shot load has no
        // cancellable discovery (the runDotnetDiscoverTests op the host
        // lacks would own the RequestId; unitTests.stopDiscovery,
        // index.ts:672).
        let shell_refresh = cx.entity().downgrade();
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
                    row.child(Label::new(tx.tx("Discovering tests…", &[])).text_color(theme.ink_muted()))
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
        // The project rows: the Tree's nodes (UnitTestsView.tsx:167),
        // one per test project. Each row's Run and Debug buttons start
        // the project's config (the context menu rows, :84-85); the
        // per-test rows stay out until the discovery op lands.
        let mut list = div().id("unit-tests-list").flex().flex_col().flex_1().overflow_y_scroll();
        for (index, row) in rows.iter().enumerate() {
            let selected = self.selected == Some(index);
            let run_label = tx.tx("Run '{name}'", &[("name", row.name.as_str())]).to_string();
            let debug_label = tx.tx("Debug '{name}'", &[("name", row.name.as_str())]).to_string();
            let weak = cx.entity().downgrade();
            let weak_debug = weak.clone();
            let run_row = div()
                .id(("unit-tests-row", index))
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .px(px(spacing.two))
                .py(px(spacing.one))
                .when(selected, |row| row.bg(theme.palette.bg_selected))
                .hover(|row| row.bg(theme.palette.bg_hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select(Some(index), cx);
                }))
                .child(Label::new(row.name.clone()).text_size(px(typography.fs_ui)).text_color(theme.ink()))
                .child(
                    div()
                        .id(("unit-tests-run", index))
                        .cursor_pointer()
                        .child(Label::new(run_label).text_size(px(typography.fs_small)).text_color(theme.ink_faint()))
                        .on_click(move |_, _window, cx| {
                            if let Some(pane) = weak.upgrade() {
                                pane.update(cx, |_, cx| cx.emit(UnitTestsEvent::Run(index)));
                            }
                        }),
                )
                .child(
                    div()
                        .id(("unit-tests-debug", index))
                        .cursor_pointer()
                        .child(Label::new(debug_label).text_size(px(typography.fs_small)).text_color(theme.ink_faint()))
                        .on_click(move |_, _window, cx| {
                            if let Some(pane) = weak_debug.upgrade() {
                                pane.update(cx, |_, cx| cx.emit(UnitTestsEvent::Debug(index)));
                            }
                        }),
                );
            list = list.child(run_row);
        }
        page = page.child(list);
        // The output pane (UnitTestsView.tsx:212): the selection's
        // output, the empty row without a selection.
        let output = match self.selected.and_then(|i| rows.get(i).map(|r| self.output_lines(r))) {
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
}
