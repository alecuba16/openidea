//! The sbt tool window (build-tools/index.ts :176 "sbt", anchor right,
//! order 12, over SbtView.tsx + sbt.ts): each build's root project with
//! its Tasks, the build's sbt run configurations and its other projects.
//! The tree model is sbt.ts's port; runs go through the shell's Launch
//! event like the Maven window's nodes.

use ide_build::{SbtBuild, SyncProgress};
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
    AnyElement, App, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    Styled, Task, Window, div, px,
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
    syncing: Option<Syncing>,
    sync_request: Option<ide_core::RequestId>,
    _sync_task: Option<Task<()>>,
}

/// One live reload's progress (store.ts's Syncing state).
#[derive(Clone, Debug)]
struct Syncing {
    message: String,
    fraction: Option<f32>,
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
            syncing: None,
            sync_request: None,
            _sync_task: None,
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

    /// sbt.reload (index.ts:571, store.ts syncSbt:816): run the report
    /// task through sbt_sync and fold the evaluated model back; failures
    /// reload the pane so a recorded error stops the stale banner.
    ///
    /// Declared gap: TS cancels an in-flight reload through the tasks store
    /// (store.ts:812-823, task "build-sync:sbt" with a cancel that calls
    /// cancelRequest); the shell has no tasks surface, so the ticket is kept
    /// in `sync_request` (cancellable via cancel_request) but no cancel
    /// affordance is drawn. The follow-up lands with a tasks surface.
    pub fn sync(&mut self, cx: &mut Context<Self>) {
        if self.syncing.is_some() {
            return;
        }
        let host = ipc::host(cx);
        let request = ipc::next_request_id();
        let runtime = host.runtime.clone();
        let stream = ipc::Stream::new(cx, request);
        let progress_state = std::sync::Arc::new(std::sync::Mutex::new(Syncing {
            message: "Syncing sbt projects".into(),
            fraction: None,
        }));
        let progress_notify = std::sync::Arc::new(tokio::sync::Notify::new());
        let handler_state = progress_state.clone();
        let handler_notify = progress_notify.clone();
        let _progress_sub = stream.subscribe(std::sync::Arc::new(move |value: &serde_json::Value| {
            if let Ok(p) = serde_json::from_value::<SyncProgress>(value.clone()) {
                *handler_state.lock().unwrap() = Syncing { message: p.message, fraction: p.fraction };
                handler_notify.notify_one();
            }
        }));
        let channel = stream.ops_channel::<SyncProgress>();
        self.syncing = Some(Syncing { message: "Syncing sbt projects".into(), fraction: None });
        self.sync_request = Some(request);
        cx.notify();
        let progress_fold = cx.spawn(async move |this, cx| {
            let _sub = _progress_sub;
            loop {
                progress_notify.notified().await;
                let snapshot = progress_state.lock().unwrap().clone();
                let stop = this
                    .update(cx, |window: &mut Self, cx| {
                        if window.syncing.is_some() {
                            window.syncing = Some(snapshot);
                            cx.notify();
                        }
                        window.syncing.is_none()
                    })
                    .unwrap_or(true);
                if stop {
                    break;
                }
            }
        });
        let drain = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(
                    async move { ide_host::ops::build::sbt_sync(&host, WindowRegistry::MAIN, request, channel).await },
                )
                .await
                .unwrap_or_else(|e| Err(ide_core::error::IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |window: &mut Self, cx| {
                window.syncing = None;
                window.sync_request = None;
                match &result {
                    Ok(model) => {
                        window.builds = model.sbt.clone();
                    }
                    Err(e) => {
                        // A failed run was still recorded: reload so the
                        // model no longer reports the build as stale.
                        tracing::warn!("sbt sync failed: {e}");
                        window.reload(cx);
                    }
                }
                cx.notify();
            });
            let _progress_fold = progress_fold;
        });
        self._sync_task = Some(drain);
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

impl SbtToolWindow {
    /// Banner (BuildToolView.tsx:253 + reloadBanner.ts:44): the sync
    /// message, the stale notice with Load sbt Changes, or nothing.
    fn banner(&self, cx: &Context<Self>) -> AnyElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        if let Some(sync) = &self.syncing {
            let pct = sync.fraction.map(|f| format!("{}%", (f * 100.0).round() as u32));
            return div()
                .id("sbt-sync-banner")
                .flex_none()
                .h(px(row_height()))
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .px(px(spacing.two))
                .border_b_1()
                .border_color(theme.hairline())
                .role(Role::Status)
                .child(Label::new(sync.message.clone()).text_color(theme.ink_secondary()))
                .when_some(pct, |el, pct| el.child(Label::new(pct).text_color(theme.ink_faint())))
                .into_any_element();
        }
        if self.builds.iter().any(|b| b.synced_at.is_some() && b.stale) {
            return div()
                .id("sbt-stale-banner")
                .flex_none()
                .h(px(row_height()))
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .px(px(spacing.two))
                .border_b_1()
                .border_color(theme.hairline())
                .child(
                    Label::new(tx.tx("Build files changed since the last reload", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .child(self.banner_button("sbt.reload", tx.tx("Load sbt Changes", &[])))
                .into_any_element();
        }
        div().into_any_element()
    }

    /// The banner's action row (mod.rs's banner_button, sbt flavour).
    fn banner_button(&self, action: &'static str, label: String) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(gpui_kit::gpui::ElementId::Name(format!("sbt-banner-{action}").into()))
            .role(Role::Button)
            .tab_index(0)
            .aria_label(label.clone())
            .px(px(IslandsTheme::SPACING.one))
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .child(
                Label::new(label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.accent()),
            )
            .on_click(move |_: &gpui_kit::ClickEvent, _window, _cx: &mut App| {
                crate::actions::push(crate::actions::ShellAction::BuildToolAction { id: action.to_string() });
            })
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
            .child(self.banner(cx))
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
                .map(|(id, d, root)| ide_build::SbtProject {
                    id: id.to_string(),
                    dir: d.to_string(),
                    root: *root,
                    dependencies: Vec::new(),
                })
                .collect(),
            synced_at: None,
            stale: false,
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
        let core =
            ide_build::SbtProject { id: "core".into(), dir: "core".into(), root: false, dependencies: Vec::new() };
        let scoped = sbt_task_config(&b, &core, &["run".to_string()]);
        assert_eq!(scoped.args, vec!["core/run".to_string()]);
    }

    #[test]
    fn node_config_joins_tasks_of_one_project() {
        let b = build("", &[("root", "", true)]);
        let root =
            ide_build::SbtProject { id: "root".into(), dir: String::new(), root: true, dependencies: Vec::new() };
        let tasks = vec![
            SbtNode::Task { key: "k1".into(), build: b.clone(), project: root.clone(), task: "compile".into() },
            SbtNode::Task { key: "k2".into(), build: b.clone(), project: root.clone(), task: "test".into() },
        ];
        let config = sbt_node_config(&tasks).unwrap();
        assert_eq!(config.args, vec!["compile".to_string(), "test".to_string()]);
    }
}
