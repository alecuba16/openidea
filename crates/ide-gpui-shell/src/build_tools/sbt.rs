//! The sbt tool window (build-tools/index.ts :176 "sbt", anchor right,
//! order 12, over SbtView.tsx + sbt.ts): each build's root project with
//! its Tasks, the build's sbt run configurations and its other projects.
//! The tree model is sbt.ts's port; runs go through the shell's Launch
//! event like the Maven window's nodes.

use ide_build::SbtBuild;
use ide_run::RunConfig;
use std::collections::BTreeSet;

/// sbt.ts SBT_TASKS: the tasks listed for every project.
pub const SBT_TASKS: &[&str] = &["compile", "test", "run", "clean", "package", "doc", "update", "publishLocal"];

/// One tree node, sbt.ts SbtNode's shape.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum SbtNode {
    Project { key: String, build: SbtBuild, project: ide_build::SbtProject },
    Tasks { key: String, build: SbtBuild, project: ide_build::SbtProject },
    Task { key: String, build: SbtBuild, project: ide_build::SbtProject, task: String },
    RunConfigs { key: String, configs: Box<[RunConfig]> },
    RunConfig { key: String, config: RunConfig },
}

impl SbtNode {
    pub fn key(&self) -> &str {
        match self {
            Self::Project { key, .. }
            | Self::Tasks { key, .. }
            | Self::Task { key, .. }
            | Self::RunConfigs { key, .. }
            | Self::RunConfig { key, .. } => key,
        }
    }

    /// sbtLabel (sbt.ts:87).
    pub fn label(&self) -> String {
        match self {
            Self::Project { project, .. } => project.id.clone(),
            Self::Tasks { .. } => "Tasks".into(),
            Self::Task { task, .. } => task.clone(),
            Self::RunConfigs { .. } => "Run Configurations".into(),
            Self::RunConfig { config, .. } => config.name.clone(),
        }
    }
}

/// projectKey (sbt.ts:18): `sbt:[dir,id]`.
fn project_key(build: &SbtBuild, project: &ide_build::SbtProject) -> String {
    format!("sbt:[{},{}]", build.dir, project.id)
}

/// sbtRoots (sbt.ts:20): each build's root project.
pub fn sbt_roots(builds: &[SbtBuild]) -> Vec<SbtNode> {
    builds
        .iter()
        .filter_map(|build| {
            let root = build.projects.iter().find(|p| p.root)?;
            Some(SbtNode::Project { key: project_key(build, root), build: build.clone(), project: root.clone() })
        })
        .collect()
}

/// normalizeDir (model.ts): `/`-separated, no trailing slash.
fn normalize_dir(dir: &str) -> String {
    let trimmed = dir.trim_end_matches('/');
    if trimmed.is_empty() { "/".into() } else { trimmed.replace('\\', "/") }
}

/// sbtRunConfigs (sbt.ts:36): the sbt configurations started in build's folder.
pub fn sbt_run_configs(build: &SbtBuild, configs: &[RunConfig]) -> Vec<RunConfig> {
    configs
        .iter()
        .filter(|c| {
            c.kind == "sbt"
                && normalize_dir(c.cwd.as_ref().map(|p| p.display().to_string()).as_deref().unwrap_or(""))
                    == normalize_dir(&build.dir)
        })
        .cloned()
        .collect()
}

/// sbtChildren (sbt.ts:44).
pub fn sbt_children(node: &SbtNode, configs: &[RunConfig]) -> Option<Vec<SbtNode>> {
    match node {
        SbtNode::Project { build, project, .. } => {
            let key = project_key(build, project);
            let mut out =
                vec![SbtNode::Tasks { key: format!("{key}:tasks"), build: build.clone(), project: project.clone() }];
            if !project.root {
                return Some(out);
            }
            let runs = sbt_run_configs(build, configs);
            if !runs.is_empty() {
                out.push(SbtNode::RunConfigs { key: format!("{key}:runs"), configs: runs.clone().into_boxed_slice() });
            }
            for p in &build.projects {
                if !p.root {
                    out.push(SbtNode::Project { key: project_key(build, p), build: build.clone(), project: p.clone() });
                }
            }
            Some(out)
        }
        SbtNode::Tasks { key, build, project } => Some(
            SBT_TASKS
                .iter()
                .map(|task| SbtNode::Task {
                    key: format!("{key}:{task}"),
                    build: build.clone(),
                    project: project.clone(),
                    task: task.to_string(),
                })
                .collect(),
        ),
        SbtNode::RunConfigs { key, configs } => Some(
            configs
                .iter()
                .map(|config| SbtNode::RunConfig { key: format!("{key}:{}", config.id), config: config.clone() })
                .collect(),
        ),
        _ => None,
    }
}

/// sbtTaskArg (sbt.ts:70): unscoped on the root project.
pub fn sbt_task_arg(project: &ide_build::SbtProject, task: &str) -> String {
    if project.root { task.to_string() } else { format!("{}/{}", project.id, task) }
}

/// sbtTaskConfig (sbt.ts:77).
pub fn sbt_task_config(build: &SbtBuild, project: &ide_build::SbtProject, tasks: &[String]) -> RunConfig {
    RunConfig {
        id: format!("sbt:task:[{},{}]:{}", build.dir, project.id, tasks.join(" ")),
        name: format!("{} [{}]", project.id, tasks.join(",")),
        kind: "sbt".into(),
        command: build.command.clone(),
        args: tasks.iter().map(|t| sbt_task_arg(project, t)).collect(),
        cwd: if build.dir.is_empty() { None } else { Some(ide_core::IpcPath::from(build.dir.as_str())) },
        env: Default::default(),
        detected: false,
        is_test: tasks.iter().any(|t| t == "test"),
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// sbtNodeConfig (sbt.ts:82): the configuration selected nodes start.
pub fn sbt_node_config(nodes: &[SbtNode]) -> Option<RunConfig> {
    let first = nodes.first()?;
    if let SbtNode::RunConfig { config, .. } = first {
        return Some(config.clone());
    }
    let SbtNode::Task { build, project, .. } = first else { return None };
    let tasks: Vec<String> = nodes
        .iter()
        .filter_map(|n| match n {
            SbtNode::Task { build: b, project: p, task, .. } if b.dir == build.dir && p.id == project.id => {
                Some(task.clone())
            }
            _ => None,
        })
        .collect();
    Some(sbt_task_config(build, project, &tasks))
}

/// sbtExpandableKeys (SbtView's expand-all): every project, tasks and
/// run-configs key of the tree.
pub fn sbt_expandable_keys(builds: &[SbtBuild], configs: &[RunConfig]) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for build in builds {
        for project in &build.projects {
            let key = project_key(build, project);
            keys.insert(key.clone());
            keys.insert(format!("{key}:tasks"));
            if project.root && !sbt_run_configs(build, configs).is_empty() {
                keys.insert(format!("{key}:runs"));
            }
        }
    }
    keys.into_iter().collect()
}

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled, Task, Window,
    div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;

use super::{BuildToolEvent, row_height};

/// The sbt tool window's event family rides the Maven window's
/// BuildToolEvent (Launch runs through the run pane).
impl EventEmitter<BuildToolEvent> for SbtToolWindow {}

/// SbtView.tsx's pane: the builds tree over the sbt model, expand/collapse,
/// Run on a task row, the toolbar's reload / expand all / collapse all.
pub struct SbtToolWindow {
    theme: IslandsTheme,
    builds: Vec<SbtBuild>,
    configs: Vec<RunConfig>,
    expanded: BTreeSet<String>,
    selected: Option<usize>,
    focus_handle: FocusHandle,
    reload_focus_handle: FocusHandle,
    expand_focus_handle: FocusHandle,
    collapse_focus_handle: FocusHandle,
    _load: Option<Task<()>>,
}

impl SbtToolWindow {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let reload_focus_handle = crate::tabbable(cx);
        let expand_focus_handle = crate::tabbable(cx);
        let collapse_focus_handle = crate::tabbable(cx);
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            builds: Vec::new(),
            configs: Vec::new(),
            expanded: BTreeSet::new(),
            selected: None,
            focus_handle,
            reload_focus_handle,
            expand_focus_handle,
            collapse_focus_handle,
            _load: None,
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// loadModel (store.ts): build_model's sbt arm plus the run configs.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let load = cx.spawn(async move |this, cx| {
            let inner = host.clone();
            let model = runtime
                .spawn(async move { ide_host::ops::build::build_model(&inner, WindowRegistry::MAIN).await })
                .await
                .ok()
                .and_then(|r| r.ok());
            let inner_configs = host.clone();
            let configs = runtime
                .spawn(async move { ide_host::ops::run::configs(&inner_configs, WindowRegistry::MAIN) })
                .await
                .map(|r| r.unwrap_or_default())
                .unwrap_or_default();
            let _ = this.update(cx, |pane: &mut Self, cx| {
                pane.builds = model.map(|m| m.sbt).unwrap_or_default();
                pane.configs = configs;
                cx.notify();
            });
        });
        self._load = Some(load);
    }

    /// The visible rows: roots then every expanded node's children.
    fn rows(&self) -> Vec<(SbtNode, f32)> {
        let mut out = Vec::new();
        for root in sbt_roots(&self.builds) {
            out.push((root.clone(), 0.0));
            walk(root, &self.configs, &self.expanded, 1.0, &mut out);
        }
        out
    }

    fn activate_row(&mut self, key: &str, cx: &mut Context<Self>) {
        let rows = self.rows();
        let Some((node, _)) = rows.iter().find(|(n, _)| n.key() == key).cloned() else { return };
        match &node {
            SbtNode::Task { .. } | SbtNode::RunConfig { .. } => {
                if let Some(config) = sbt_node_config(&[node]) {
                    cx.emit(BuildToolEvent::Launch { config: Box::new(config), debug: false });
                }
            }
            _ => self.toggle(key, cx),
        }
    }

    fn toggle(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.expanded.contains(key) {
            self.expanded.remove(key);
        } else {
            self.expanded.insert(key.to_string());
        }
        cx.notify();
    }

    /// sbt.expandAll / sbt.collapseAll (index.ts:581-590).
    pub fn expand_all(&mut self, cx: &mut Context<Self>) {
        self.expanded.extend(sbt_expandable_keys(&self.builds, &self.configs));
        cx.notify();
    }

    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.expanded.clear();
        cx.notify();
    }

    /// sbt.reload (index.ts:571): loadModel again.
    pub fn sync(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    fn toolbar(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS;
        let t = i18n::text_catalogs(cx);
        let control = |id: &str, label: String, focus: &FocusHandle| {
            div()
                .id(SharedString::from(format!("sbt-toolbar-{id}")))
                .role(Role::Button)
                .tab_index(0)
                .track_focus(focus)
                .aria_label(label.clone())
                .flex()
                .items_center()
                .h(px(24.0))
                .px(px(spacing.two))
                .rounded(px(radius.control))
                .text_color(theme.ink_secondary())
                .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
        };
        div()
            .id("sbt-toolbar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .h(px(30.0))
            .px(px(spacing.two))
            .child(control("reload", t.tx("Reload sbt Projects", &[]).to_string(), &self.reload_focus_handle))
            .child(control("expand", t.tx("Expand All", &[]).to_string(), &self.expand_focus_handle))
            .child(control("collapse", t.tx("Collapse All", &[]).to_string(), &self.collapse_focus_handle))
    }
}

/// Depth-first expansion into `out`.
fn walk(node: SbtNode, configs: &[RunConfig], expanded: &BTreeSet<String>, depth: f32, out: &mut Vec<(SbtNode, f32)>) {
    let key = node.key().to_string();
    if !expanded.contains(&key) {
        return;
    }
    if let Some(children) = sbt_children(&node, configs) {
        for child in children {
            out.push((child.clone(), depth));
            walk(child, configs, expanded, depth + 1.0, out);
        }
    }
}

impl Render for SbtToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let rows = self.rows();
        let last = rows.len().saturating_sub(1);
        let mut body = div().id("sbt-body").flex_1().min_h_0().overflow_y_scroll();
        for (at, (node, depth)) in rows.iter().enumerate() {
            let key = node.key().to_string();
            let label = node.label();
            let expanded = self.expanded.contains(&key);
            let selected = self.selected == Some(at);
            let has_children = sbt_children(node, &self.configs).is_some_and(|c| !c.is_empty());
            body = body.child(
                div()
                    .id(SharedString::from(format!("sbt-row-{key}")))
                    .role(Role::TreeItem)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(px(row_height()))
                    .pl(px(spacing.two + depth * spacing.one * 2.0))
                    .gap(px(spacing.one))
                    .when(selected, |el| el.bg(theme.palette.bg_tree_hover))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener({
                        let key = key.clone();
                        move |this, _e: &gpui_kit::ClickEvent, _window, cx| {
                            this.selected = Some(at);
                            this.activate_row(&key, cx);
                        }
                    }))
                    .child(
                        Label::new(if has_children {
                            if expanded { "▾".into() } else { "▸".into() }
                        } else {
                            String::new()
                        })
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_muted()),
                    )
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    ),
            );
        }
        let empty_note = t.tx("No sbt build in this project", &[]).to_string();
        div()
            .id("sbt-tool")
            .track_focus(&self.focus_handle)
            .key_context("BuildTool")
            .on_key_down(cx.listener(
                move |this, event: &KeyDownEvent, _window, cx| match event.keystroke.key.as_ref() {
                    "down" => {
                        this.selected = Some(this.selected.map_or(0, |at| (at + 1).min(last)));
                        cx.notify();
                        cx.stop_propagation();
                    }
                    "up" => {
                        this.selected = Some(this.selected.map_or(last, |at| at.saturating_sub(1)));
                        cx.notify();
                        cx.stop_propagation();
                    }
                    "enter" => {
                        if let Some(at) = this.selected
                            && let Some((node, _)) = this.rows().get(at)
                        {
                            let key = node.key().to_string();
                            this.activate_row(&key, cx);
                        }
                    }
                    _ => {}
                },
            ))
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("sbt-header")
                    .flex_none()
                    .h(px(row_height()))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .role(Role::Heading)
                    .child(
                        Label::new(t.tx("sbt projects", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            .child(self.toolbar(cx))
            .when(self.builds.is_empty(), |el| {
                el.child(
                    div().id("sbt-empty").p(px(spacing.two)).child(
                        Label::new(empty_note)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
                )
            })
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(dir: &str, projects: &[(&str, &str, bool)]) -> SbtBuild {
        SbtBuild {
            dir: dir.into(),
            command: "sbt".into(),
            version: None,
            projects: projects
                .iter()
                .map(|(id, d, root)| ide_build::SbtProject { id: id.to_string(), dir: d.to_string(), root: *root })
                .collect(),
        }
    }

    #[test]
    fn roots_are_the_builds_root_projects() {
        let builds = vec![build("", &[("root", "", true), ("core", "core", false)])];
        let roots = sbt_roots(&builds);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].key(), "sbt:[,root]");
        assert_eq!(roots[0].label(), "root");
    }

    /// sbtChildren: a root project carries Tasks and the other
    /// projects (runs only when the kind has configurations, sbt.ts:44-67);
    /// a subproject only Tasks.
    #[test]
    fn children_follow_the_ts_shape() {
        let builds = vec![build("", &[("root", "", true), ("core", "core", false)])];
        let root = sbt_roots(&builds).remove(0);
        let children = sbt_children(&root, &[]).unwrap();
        assert_eq!(children.len(), 2);
        assert_eq!(children[0].label(), "Tasks");
        assert_eq!(children[1].label(), "core");
        let core = children[1].clone();
        let core_children = sbt_children(&core, &[]).unwrap();
        assert_eq!(core_children.len(), 1);
        let tasks = sbt_children(&core_children[0], &[]).unwrap();
        assert_eq!(tasks.len(), SBT_TASKS.len());
        assert_eq!(tasks[0].label(), "compile");
    }

    /// sbtTaskConfig: unscoped on the root, scoped elsewhere (sbt.ts:70).
    #[test]
    fn task_config_scopes_off_the_root() {
        let b = build("", &[("root", "", true)]);
        let root = &b.projects[0];
        let config = sbt_task_config(&b, root, &["test".to_string()]);
        assert_eq!(config.args, vec!["test".to_string()]);
        assert!(config.is_test);
        let core = ide_build::SbtProject { id: "core".into(), dir: "core".into(), root: false };
        let scoped = sbt_task_config(&b, &core, &["run".to_string()]);
        assert_eq!(scoped.args, vec!["core/run".to_string()]);
    }

    #[test]
    fn node_config_joins_tasks_of_one_project() {
        let b = build("", &[("root", "", true)]);
        let root = ide_build::SbtProject { id: "root".into(), dir: String::new(), root: true };
        let tasks = vec![
            SbtNode::Task { key: "k1".into(), build: b.clone(), project: root.clone(), task: "compile".into() },
            SbtNode::Task { key: "k2".into(), build: b.clone(), project: root.clone(), task: "test".into() },
        ];
        let config = sbt_node_config(&tasks).unwrap();
        assert_eq!(config.args, vec!["compile".to_string(), "test".to_string()]);
    }
}
