//! "Execute Maven Goal" / "Execute Gradle Task" (ExecutePopup.tsx, the
//! IDEA Run Anything popup for a build tool): a command line with
//! completion of lifecycle phases and plugin goals (Maven) or task names
//! and `:project:task` paths (Gradle), plus the recent command lines.
//! Tab completes the selected word, Enter runs the line (or the selected
//! row's line) in the chosen project, double-click runs a row.
//!
//! The completion model ports model.ts's `goalCompletions` (:667),
//! `taskCompletions` (:696), `splitArgs` (:449), `parseGoalLine` (:472)
//! and `parseTaskLine` (:479); the run itself goes through the pane as
//! `BuildToolEvent::Execute`, which builds the mavenGoalConfig /
//! gradleTaskConfig RunConfig.

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{Select, SelectItem, SelectState};
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{MouseButton, MouseDownEvent};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent,
    ParentElement, Render, ScrollHandle, Styled, Window, div, px,
};
use ide_build::{GradleModel, GradleProject, MavenModel, MavenPlugin};
use ide_gpui::platform::i18n;
use std::collections::BTreeSet;

use super::BuildToolKind;

/// The popup's width, BuildTools.module.css:123 width 620px.
const PANEL_WIDTH: f32 = 620.0;
/// The rows list's max height, .completions max-height min(380px, 55vh).
const LIST_MAX_HEIGHT: f32 = 380.0;
const ROW_HEIGHT: f32 = 24.0;
const INPUT_HEIGHT: f32 = 26.0;
const HEADER_HEIGHT: f32 = 29.0;
/// The project Select's min width, .footerSelect min-width 180px.
const SELECT_WIDTH: f32 = 180.0;

/// splitArgs (model.ts:449): whitespace-separated words, quotes group.
pub fn split_args(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in line.chars() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else {
                cur.push(c);
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
            has = true;
        } else if c.is_whitespace() {
            if has || !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            has = false;
        } else {
            cur.push(c);
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn is_maven_command(word: &str) -> bool {
    let w = word.strip_prefix("./").unwrap_or(word);
    w == "mvn" || w == "mvnw" || w == "mvnw.cmd"
}

fn is_gradle_command(word: &str) -> bool {
    let w = word.strip_prefix("./").unwrap_or(word);
    w == "gradle" || w == "gradlew" || w == "gradlew.bat"
}

/// parseGoalLine (model.ts:472): goals typed in "Execute Maven Goal"; a
/// leading `mvn` / `mvnw` is ignored.
pub fn parse_goal_line(line: &str) -> Vec<String> {
    let mut args = split_args(line.trim());
    if args.first().is_some_and(|a| is_maven_command(a)) {
        args.remove(0);
    }
    args
}

/// parseTaskLine (model.ts:479): tasks typed in "Execute Gradle Task"; a
/// leading `gradle` / `gradlew` is ignored.
pub fn parse_task_line(line: &str) -> Vec<String> {
    let mut args = split_args(line.trim());
    if args.first().is_some_and(|a| is_gradle_command(a)) {
        args.remove(0);
    }
    args
}

/// Every phase of the clean, default and site lifecycles (model.ts
/// ALL_PHASES:25): the Execute Maven Goal completion list.
pub const ALL_PHASES: &[&str] = &[
    "pre-clean",
    "clean",
    "post-clean",
    "validate",
    "initialize",
    "generate-sources",
    "process-sources",
    "generate-resources",
    "process-resources",
    "compile",
    "process-classes",
    "generate-test-sources",
    "process-test-sources",
    "generate-test-resources",
    "process-test-resources",
    "test-compile",
    "process-test-classes",
    "test",
    "prepare-package",
    "package",
    "pre-integration-test",
    "integration-test",
    "post-integration-test",
    "verify",
    "install",
    "deploy",
    "pre-site",
    "site",
    "post-site",
    "site-deploy",
];

/// model.ts Completion (:658)
#[derive(Clone, Debug, PartialEq)]
pub struct Completion {
    /// The whole line after accepting.
    pub line: String,
    /// The completed word.
    pub label: String,
    /// "recent", "phase", a plugin artifact or a task group.
    pub detail: Option<String>,
}

/// goalCompletions (model.ts:667): the last word of `line` with phases
/// and `prefix:goal`s of `plugins`, plus recent whole lines when the
/// field is otherwise empty.
pub fn goal_completions(line: &str, plugins: &[MavenPlugin], history: &[String]) -> Vec<Completion> {
    let at = line.char_indices().rev().find(|(_, c)| c.is_whitespace()).map(|(i, _)| i + 1).unwrap_or(0);
    let head = &line[..at];
    let word = line[at..].to_lowercase();
    let mut out = Vec::new();
    let mut seen: BTreeSet<String> = parse_goal_line(head).into_iter().collect();
    if head.trim().is_empty() {
        for h in history {
            if h.to_lowercase().starts_with(&line.to_lowercase()) && h != line {
                out.push(Completion { line: h.clone(), label: h.clone(), detail: Some("recent".into()) });
            }
        }
    }
    if word.starts_with('-') {
        return out;
    }
    let mut push = |label: &str, detail: Option<String>, out: &mut Vec<Completion>| {
        if seen.contains(label) || !label.to_lowercase().starts_with(&word) {
            return;
        }
        seen.insert(label.to_string());
        out.push(Completion { line: format!("{head}{label}"), label: label.to_string(), detail });
    };
    for phase in super::LIFECYCLE.iter().chain(ALL_PHASES) {
        push(phase, Some("phase".into()), &mut out);
    }
    let mut goals: Vec<(String, String)> = plugins
        .iter()
        .flat_map(|p| p.goals.iter().map(move |g| (format!("{}:{}", p.prefix, g), p.artifact_id.clone())))
        .collect();
    goals.sort_by(|a, b| a.0.cmp(&b.0));
    for (label, detail) in goals {
        push(&label, Some(detail), &mut out);
    }
    out
}

/// taskCompletions (model.ts:696): the last word with every task's name
/// and `:project:task` path, recents first, shortest label first.
pub fn task_completions(line: &str, model: &GradleModel, history: &[String]) -> Vec<Completion> {
    let at = line.char_indices().rev().find(|(_, c)| c.is_whitespace()).map(|(i, _)| i + 1).unwrap_or(0);
    let head = &line[..at];
    let word = line[at..].to_lowercase();
    let mut out = Vec::new();
    let mut seen: BTreeSet<String> = parse_task_line(head).into_iter().collect();
    if head.trim().is_empty() {
        for h in history {
            if h.to_lowercase().starts_with(&line.to_lowercase()) && h != line {
                out.push(Completion { line: h.clone(), label: h.clone(), detail: Some("recent".into()) });
            }
        }
    }
    for p in &model.projects {
        for t in &p.tasks {
            let label = if p.path == ":" { t.name.clone() } else { format!("{}:{}", p.path, t.name) };
            if seen.contains(&label) {
                continue;
            }
            if !label.to_lowercase().starts_with(&word) && !t.name.to_lowercase().starts_with(&word) {
                continue;
            }
            seen.insert(label.clone());
            out.push(Completion { line: format!("{head}{label}"), label, detail: Some(t.group.clone()) });
        }
    }
    out.sort_by(|a, b| match (a.detail.as_deref() == Some("recent"), b.detail.as_deref() == Some("recent")) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.label.len().cmp(&b.label.len()).then_with(|| a.label.cmp(&b.label)),
    });
    out
}

/// The list rows: a section heading or a completion (ExecutePopup.tsx's
/// CompletionRow).
#[derive(Clone, Debug, PartialEq)]
pub enum ListRow {
    Section { key: &'static str, label: &'static str },
    Completion(Completion),
}

impl ListRow {
    fn is_section(&self) -> bool {
        matches!(self, ListRow::Section { .. })
    }
}

/// ExecutePopup.tsx rows (:73-93): the Recent section over the completions
/// with `detail == "recent"`, then the tool's section over the rest,
/// empty sections dropped, capped at 200.
pub fn build_rows(tool: BuildToolKind, completions: &[Completion]) -> Vec<ListRow> {
    let cap = 200;
    let mut rows = Vec::new();
    let recent: Vec<&Completion> =
        completions.iter().take(cap).filter(|c| c.detail.as_deref() == Some("recent")).collect();
    let rest: Vec<&Completion> =
        completions.iter().take(cap).filter(|c| c.detail.as_deref() != Some("recent")).collect();
    if !recent.is_empty() {
        rows.push(ListRow::Section { key: "recent", label: "Recent" });
        rows.extend(recent.into_iter().cloned().map(ListRow::Completion));
    }
    if !rest.is_empty() {
        let label = match tool {
            BuildToolKind::Maven => "Maven Goals",
            BuildToolKind::Gradle => "Gradle Tasks",
        };
        rows.push(ListRow::Section { key: "commands", label });
        rows.extend(rest.into_iter().cloned().map(ListRow::Completion));
    }
    rows
}

/// The flat list's first completion index (ExecutePopup.tsx firstCompletion).
pub fn first_completion(rows: &[ListRow]) -> Option<usize> {
    rows.iter().position(|r| !r.is_section())
}

/// One arrow step skipping sections with wrap (listNavigate wrap: true).
/// `active` of -1 (no row) steps from the first / last completion.
pub fn step_selection(rows: &[ListRow], active: i64, forward: bool) -> Option<usize> {
    if rows.iter().all(ListRow::is_section) {
        return None;
    }
    let len = rows.len() as i64;
    let mut next = if active < 0 {
        if forward { first_completion(rows).map(|i| i as i64 - 1).unwrap_or(-1) } else { len - 1 }
    } else {
        if forward { active + 1 } else { active - 1 }
    };
    let mut guard = 0..=len;
    while rows.get(next.max(0) as usize).is_some_and(ListRow::is_section) && guard.next().is_some() {
        next = if forward { (next + 1).rem_euclid(len) } else { (next - 1).rem_euclid(len) };
    }
    if next < 0 || next >= len {
        return first_completion(rows);
    }
    Some(next as usize)
}

/// One project option of the footer Select: the display name rides the
/// key (value); the TS Select showed the `dir` detail next to it.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectOption {
    pub key: String,
    pub label: String,
    pub detail: String,
}

impl SelectItem for ProjectOption {
    type Value = String;

    fn title(&self) -> SharedString {
        SharedString::from(self.label.clone())
    }

    fn value(&self) -> &Self::Value {
        &self.key
    }
}

/// The Maven projects list (ExecutePopup.tsx :38-47): every project,
/// keyed by its pom.
pub fn maven_project_options(model: &MavenModel) -> Vec<ProjectOption> {
    model
        .projects
        .iter()
        .map(|p| ProjectOption {
            key: p.pom.clone(),
            label: p.display_name.clone(),
            detail: if p.dir.is_empty() { ".".into() } else { p.dir.clone() },
        })
        .collect()
}

/// The Gradle projects list (ExecutePopup.tsx :48-56): every project of
/// every build, keyed by gradleProjectKey.
pub fn gradle_project_options(models: &[GradleModel]) -> Vec<ProjectOption> {
    models
        .iter()
        .flat_map(|build| {
            build.projects.iter().map(move |p| ProjectOption {
                key: super::gradle_project_key(build, p),
                label: p.name.clone(),
                detail: if build.dir.is_empty() { ".".into() } else { build.dir.clone() },
            })
        })
        .collect()
}

/// The project a Gradle key addresses (gradleProjectForKey, model.ts:293):
/// the matching project, else (only for a null key) the first build's
/// first project.
pub fn gradle_project_for_key<'a>(
    models: &'a [GradleModel],
    key: Option<&str>,
) -> Option<(&'a GradleModel, &'a GradleProject)> {
    for build in models {
        for p in &build.projects {
            if let Some(key) = key
                && super::gradle_project_key(build, p) == key
            {
                return Some((build, p));
            }
        }
    }
    if key.is_some() {
        return None;
    }
    models.first().and_then(|build| build.projects.first().map(|p| (build, p)))
}

/// What the popup tells the shell; both close it. `Run` carries the
/// command line to run and the project key to run it in
/// (executeBuildLine, runAnything.ts:95).
#[derive(Clone, Debug, PartialEq)]
pub enum ExecuteEvent {
    Run { line: String, project: String },
    Closed,
}

impl EventEmitter<ExecuteEvent> for ExecutePopup {}

/// The Execute Maven Goal / Execute Gradle Task popup.
pub struct ExecutePopup {
    tool: BuildToolKind,
    theme: IslandsTheme,
    model: Model,
    history: Vec<String>,
    line_input: Entity<InputState>,
    project_select: Entity<SelectState<Vec<ProjectOption>>>,
    rows: Vec<ListRow>,
    /// -1 = the typed line; >= 0 selects a row (ExecutePopup.tsx `active`).
    selected: i64,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

/// The pane's model the popup completes against.
pub enum Model {
    Maven(Box<MavenModel>),
    Gradle(Vec<GradleModel>),
}

impl ExecutePopup {
    /// `project` is the TS `current[tool]` selection; the first project is
    /// the fallback (ExecutePopup.tsx :58-60).
    pub fn new(
        tool: BuildToolKind,
        model: Model,
        history: Vec<String>,
        project: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let options = match &model {
            Model::Maven(model) => maven_project_options(model),
            Model::Gradle(models) => gradle_project_options(models),
        };
        let initial = if let Some(key) = project
            && options.iter().any(|o| o.key == key)
        {
            key.to_string()
        } else {
            options.first().map(|o| o.key.clone()).unwrap_or_default()
        };
        let line_input = cx.new(|cx| {
            let placeholder = match tool {
                BuildToolKind::Maven => "clean install -DskipTests",
                BuildToolKind::Gradle => "build --info",
            };
            InputState::new(window, cx).placeholder(placeholder)
        });
        let project_select = cx.new(|cx| {
            let mut state = SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(0)), window, cx);
            state.set_selected_value(&initial, window, cx);
            state
        });
        cx.subscribe(&line_input, |this, _, _: &InputEvent, cx| {
            // A typed edit moves the selection back to the plain line
            // (ExecutePopup.tsx onChange resets `active` to -1).
            this.selected = -1;
            this.rebuild_rows(cx);
        })
        .detach();
        let mut popup = Self {
            tool,
            theme,
            model,
            history,
            line_input,
            project_select,
            rows: Vec::new(),
            selected: -1,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
        };
        popup.rebuild_rows(cx);
        popup
    }

    /// Focuses the command field on open (data-autofocus).
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.line_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn typed(&self, cx: &App) -> String {
        self.line_input.read(cx).value().to_string()
    }

    fn project(&self, cx: &App) -> String {
        self.project_select.read(cx).selected_value().map(String::as_str).map(str::to_string).unwrap_or_default()
    }

    /// The field shows the selected row's line (the TS `selected?.line ??
    /// line` value binding).
    fn display_line(&self, cx: &App) -> String {
        if self.selected >= 0
            && let Some(ListRow::Completion(c)) = self.rows.get(self.selected as usize)
        {
            return c.line.clone();
        }
        self.typed(cx)
    }

    fn rebuild_rows(&mut self, cx: &App) {
        let line = self.typed(cx);
        let completions = match (&self.model, self.tool) {
            (Model::Maven(model), BuildToolKind::Maven) => {
                let plugins = model
                    .projects
                    .iter()
                    .find(|p| p.pom == self.project(cx))
                    .map(|p| p.plugins.clone())
                    .unwrap_or_default();
                goal_completions(&line, &plugins, &self.history)
            }
            (Model::Gradle(models), BuildToolKind::Gradle) => gradle_project_for_key(models, Some(&self.project(cx)))
                .map(|(build, _)| task_completions(&line, build, &self.history))
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        self.rows = build_rows(self.tool, &completions);
    }

    /// Enter (execute, ExecutePopup.tsx :103): the selected row's line,
    /// else the typed line; a non-empty line runs and closes.
    fn accept(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let text = self.display_line(cx).trim().to_string();
        if text.is_empty() {
            return;
        }
        cx.emit(ExecuteEvent::Run { line: text, project: self.project(cx) });
    }

    /// Tab (accept, ExecutePopup.tsx :108): the selected row (or the
    /// first completion) fills the field; a recent line replaces it
    /// whole, a completion gets a trailing space, then the selection
    /// returns to the plain line.
    fn complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = std::mem::take(&mut self.rows);
        let idx =
            if self.selected >= 0 { self.selected as usize } else { first_completion(&rows).unwrap_or(usize::MAX) };
        let picked = match rows.get(idx) {
            Some(ListRow::Completion(c)) => Some(c.clone()),
            _ => None,
        };
        self.rows = rows;
        let Some(c) = picked else { return };
        let recent = c.detail.as_deref() == Some("recent");
        let value = if recent { c.line } else { format!("{} ", c.line) };
        self.line_input.update(cx, |state, cx| state.set_value(value, window, cx));
        self.selected = -1;
        self.rebuild_rows(cx);
        cx.notify();
    }

    /// Selecting a row (click or arrows) shows its line in the field
    /// (onActiveChange / accept, ExecutePopup.tsx :111/:179).
    fn set_active(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = idx as i64;
        if let Some(ListRow::Completion(c)) = self.rows.get(idx) {
            let line = c.line.clone();
            self.line_input.update(cx, |state, cx| state.set_value(line, window, cx));
        }
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_ref();
        if event.keystroke.modifiers.alt || event.keystroke.modifiers.control || event.keystroke.modifiers.platform {
            return;
        }
        match key {
            "escape" => {
                cx.stop_propagation();
                cx.emit(ExecuteEvent::Closed);
            }
            "down" | "up" | "pagedown" | "pageup" => {
                // PageUp/PageDown step ten like listNavigate's pageSize.
                let (forward, steps) = match key {
                    "down" => (true, 1),
                    "up" => (false, 1),
                    "pagedown" => (true, 10),
                    _ => (false, 10),
                };
                let mut active = self.selected;
                for _ in 0..steps {
                    match step_selection(&self.rows, active, forward) {
                        Some(next) => active = next as i64,
                        None => break,
                    }
                }
                if let Some(next) = active.max(0).try_into().ok().filter(|&n: &usize| n < self.rows.len()) {
                    self.set_active(next, window, cx);
                }
                cx.stop_propagation();
            }
            "tab" => {
                if !event.keystroke.modifiers.shift && first_completion(&self.rows).is_some() {
                    cx.stop_propagation();
                    self.complete(window, cx);
                }
            }
            "enter" => {
                cx.stop_propagation();
                self.accept(window, cx);
            }
            _ => {}
        }
    }

    fn header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let title = tx.tx(
            match self.tool {
                BuildToolKind::Maven => "Execute Maven Goal",
                BuildToolKind::Gradle => "Execute Gradle Task",
            },
            &[],
        );
        div()
            .id("execute-header")
            .h(px(HEADER_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .child(
                Label::new(title.clone())
                    .flex_1()
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(tx.tx("Tab to complete, Enter to run", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            .role(Role::Dialog)
            .aria_label(title)
    }

    /// The `mvn` / `gradle` prefix icon and word before the bare input
    /// (inputRow, ExecutePopup.tsx :153-168). The command glyph is the
    /// same first-letter stand-in the toolbar uses until the icon port.
    fn command_icon(&self) -> &'static str {
        match self.tool {
            BuildToolKind::Maven => "mvn",
            BuildToolKind::Gradle => "gradle",
        }
    }

    fn row(&self, row: &ListRow, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let command = self.command_icon();
        let active = self.selected == idx as i64;
        match row {
            ListRow::Section { key, label } => div()
                .id(SharedString::from(format!("execute-section-{key}")))
                .h(px(ROW_HEIGHT))
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .px(px(spacing.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx(label, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element(),
            ListRow::Completion(c) => {
                let recent = c.detail.as_deref() == Some("recent");
                let detail = if recent { None } else { c.detail.clone() };
                let is_active = active;
                div()
                    .id(SharedString::from(format!("execute-row-{idx}")))
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(active, |row| row.bg(theme.palette.bg_tab_selected))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        this.set_active(idx, window, cx);
                        // A double-click runs the row (onActivate's
                        // e.detail >= 2, ExecutePopup.tsx :182).
                        if e.click_count() >= 2 {
                            this.accept(window, cx);
                        }
                    }))
                    .child(
                        Label::new(format!("{command} {}", c.line))
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(if is_active { theme.ink() } else { theme.ink_secondary() }),
                    )
                    .children(detail.map(|detail| {
                        Label::new(detail)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_faint())
                    }))
                    .into_any_element()
            }
        }
    }

    fn panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let command_label = i18n::text_catalogs(cx).tx(
            match self.tool {
                BuildToolKind::Maven => "Maven command line",
                BuildToolKind::Gradle => "Gradle command line",
            },
            &[],
        );
        let project_label = i18n::text_catalogs(cx).tx("Project:", &[]);
        let project_aria = i18n::text_catalogs(cx).tx("Project to run in", &[]);
        let typed = self.typed(cx);
        let rows = std::mem::take(&mut self.rows);
        let has_rows = first_completion(&rows).is_some();
        let body = if has_rows {
            div()
                .id("execute-list")
                .min_h_0()
                .max_h(px(LIST_MAX_HEIGHT))
                .overflow_y_scroll()
                .track_scroll(&self.list_scroll)
                .flex()
                .flex_col()
                .py(px(spacing.half))
                .children(rows.iter().enumerate().map(|(idx, row)| self.row(row, idx, cx)))
                .into_any_element()
        } else {
            // The List's empty row: "No completions" once something is
            // typed, "Type a goal" before (ExecutePopup.tsx :189).
            let empty = if typed.trim().is_empty() { "Type a goal" } else { "No completions" };
            let empty_label = i18n::text_catalogs(cx).tx(empty, &[]);
            div()
                .id("execute-empty")
                .p(px(spacing.two))
                .child(
                    Label::new(empty_label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element()
        };
        self.rows = rows;
        let project_select = self.project_select.clone();
        div()
            .id("execute-panel")
            .w(px(PANEL_WIDTH))
            .flex()
            .flex_col()
            .bg(theme.palette.bg_popup)
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.popup))
            .overflow_hidden()
            .shadow_lg()
            .child(self.header(cx))
            .child(
                div()
                    .id("execute-input-row")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(self.command_icon())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Input::new(&self.line_input)
                            .h(px(INPUT_HEIGHT))
                            .bordered(false)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .aria_label(command_label),
                    ),
            )
            .child(body)
            .child(
                div()
                    .id("execute-footer")
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .border_t_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(project_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div().id("execute-project-select").min_w(px(SELECT_WIDTH)).child(
                            Select::new(&project_select)
                                .id("execute-project")
                                .accessibility_label(project_aria)
                                .appearance(true),
                        ),
                    ),
            )
    }
}

impl Render for ExecutePopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let bounds = window.bounds();
        let vw = bounds.size.width.as_f32();
        // Popup anchored at the horizontal center, 72px down
        // (ExecutePopup.tsx's innerWidth/2, 72 DOMRect).
        let pos = px((vw - PANEL_WIDTH) / 2.0);
        div()
            .id("execute-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ExecuteEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(div().id("execute-anchor").absolute().left(pos).top(px(72.0)).child(self.panel(cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_build::{GradleTask, MavenProject};

    fn gradle(tasks: &[(&str, &str)]) -> GradleModel {
        let mut model = GradleModel { dir: String::new(), command: "gradle".into(), ..Default::default() };
        model.projects = vec![GradleProject { path: ":".into(), name: "root".into(), ..Default::default() }];
        model.projects[0].tasks = tasks
            .iter()
            .map(|(name, group)| GradleTask { name: name.to_string(), group: group.to_string(), description: None })
            .collect();
        model
    }

    fn hist(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn split_args_groups_quotes_and_drops_blanks() {
        assert_eq!(split_args("  clean \"skip me\"  install "), vec!["clean", "skip me", "install"]);
        assert_eq!(split_args(""), Vec::<String>::new());
        assert_eq!(split_args("'a b'"), vec!["a b"]);
    }

    #[test]
    fn parse_goal_line_strips_mvn_command() {
        assert_eq!(parse_goal_line("mvn clean install"), vec!["clean", "install"]);
        assert_eq!(parse_goal_line("./mvnw clean"), vec!["clean"]);
        assert_eq!(parse_goal_line("clean install"), vec!["clean", "install"]);
    }

    #[test]
    fn parse_task_line_strips_gradle_command() {
        assert_eq!(parse_task_line("gradle :app:test"), vec![":app:test"]);
        assert_eq!(parse_task_line("./gradlew build"), vec!["build"]);
        assert_eq!(parse_task_line("build --info"), vec!["build", "--info"]);
    }

    #[test]
    fn goal_completions_recent_first_when_head_empty() {
        let history = hist(&["clean install", "verify"]);
        let out = goal_completions("clean", &[], &history);
        // "clean" is a prefix of the first history line, so it is offered.
        assert!(out.iter().any(|c| c.detail.as_deref() == Some("recent")));
        assert!(out.iter().any(|c| c.label == "clean" && c.detail.as_deref() == Some("phase")));
    }

    #[test]
    fn goal_completions_do_not_repeat_typed_goals() {
        let out = goal_completions("clean ", &[], &[]);
        assert!(!out.iter().any(|c| c.label == "clean"));
        assert!(out.iter().any(|c| c.label == "install"));
    }

    #[test]
    fn goal_completions_offer_plugin_goals_sorted() {
        let plugin = MavenPlugin {
            group_id: "g".into(),
            artifact_id: "spring-boot".into(),
            version: None,
            prefix: "spring-boot".into(),
            goals: vec!["run".into()],
        };
        let out = goal_completions("", std::slice::from_ref(&plugin), &[]);
        let idx = out.iter().position(|c| c.label == "spring-boot:run").unwrap();
        assert_eq!(out[idx].detail.as_deref(), Some("spring-boot"));
        assert!(out.iter().any(|c| c.label == "clean" && c.detail.as_deref() == Some("phase")));
    }

    #[test]
    fn task_completions_match_name_and_path() {
        let model = gradle(&[("build", "build"), ("test", "build")]);
        let out = task_completions("te", &model, &[]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].label, "test");
        assert_eq!(out[0].line, "test");
        assert_eq!(out[0].detail.as_deref(), Some("build"));
    }

    #[test]
    fn task_completions_shortest_label_first() {
        let mut model = gradle(&[]);
        model.projects[0].tasks = vec![
            GradleTask { name: "compile".into(), group: "build".into(), description: None },
            GradleTask { name: "clean".into(), group: "build".into(), description: None },
        ];
        let out = task_completions("", &model, &[]);
        assert_eq!(out.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["clean", "compile"]);
    }

    #[test]
    fn build_rows_sections_and_caps() {
        let completions = vec![
            Completion { line: "clean install".into(), label: "clean install".into(), detail: Some("recent".into()) },
            Completion { line: "clean".into(), label: "clean".into(), detail: Some("phase".into()) },
        ];
        let rows = build_rows(BuildToolKind::Maven, &completions);
        assert!(matches!(rows[0], ListRow::Section { key: "recent", .. }));
        assert!(matches!(rows[2], ListRow::Section { key: "commands", .. }));
        assert_eq!(rows.len(), 4);
        let gradle_rows = build_rows(BuildToolKind::Gradle, &completions);
        assert!(matches!(gradle_rows[2], ListRow::Section { label: "Gradle Tasks", .. }));
    }

    #[test]
    fn step_selection_skips_sections_and_wraps() {
        let completions = vec![
            Completion { line: "a".into(), label: "a".into(), detail: Some("recent".into()) },
            Completion { line: "b".into(), label: "b".into(), detail: Some("phase".into()) },
        ];
        let rows = build_rows(BuildToolKind::Maven, &completions);
        // 0 section, 1 item, 2 section, 3 item.
        assert_eq!(step_selection(&rows, -1, true), Some(1));
        assert_eq!(step_selection(&rows, 1, true), Some(3));
        assert_eq!(step_selection(&rows, 3, true), Some(1));
        assert_eq!(step_selection(&rows, 1, false), Some(3));
        assert_eq!(first_completion(&rows), Some(1));
    }

    #[test]
    fn project_options_carry_keys() {
        let mut model = MavenModel::default();
        model.projects = vec![MavenProject { pom: "pom.xml".into(), display_name: "app".into(), ..Default::default() }];
        let options = maven_project_options(&model);
        assert_eq!(options[0].key, "pom.xml");
        assert_eq!(options[0].label, "app");
        assert_eq!(options[0].detail, ".");
    }

    #[test]
    fn gradle_project_for_key_resolves() {
        let model = gradle(&[]);
        let options = gradle_project_options(std::slice::from_ref(&model));
        let key = options[0].key.clone();
        assert!(gradle_project_for_key(std::slice::from_ref(&model), Some(&key)).is_some());
        assert!(gradle_project_for_key(std::slice::from_ref(&model), Some("nope")).is_none());
        assert!(gradle_project_for_key(std::slice::from_ref(&model), None).is_some());
    }
}
