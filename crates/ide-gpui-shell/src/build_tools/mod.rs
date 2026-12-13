//! The Maven / Gradle build tool windows, the port of
//! `src/features/build-tools` (BuildToolView.tsx + model.ts): toolbar,
//! sync banner, and the projects tree. The window is generic over a
//! [`BuildToolKind`]; the Gradle arm is W7-4's lane (model.ts's gradle
//! tree + gradleTaskConfig).

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_build::{
    BuildTool, GradleModel, GradleProject, GradleTask, MavenDependency, MavenModel, MavenPlugin, MavenProfile,
    MavenProject, SyncProgress,
};
use ide_core::{IdeEvent, RequestId};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_run::RunConfig;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

pub mod execute;
pub mod sbt;
pub mod version_catalog;
pub use execute::ExecutePopup;

/// Phases under "Lifecycle" (IDEA's default list, ide-build maven.rs LIFECYCLE).
pub const LIFECYCLE: &[&str] =
    &["clean", "validate", "compile", "test", "package", "verify", "install", "site", "deploy"];

/// Tree row height, the density token scale like structure/mod.rs.
pub(crate) fn row_height() -> f32 {
    26.0
}

/// Which build tool the window shows. The shared architecture comes from
/// BuildToolView.tsx's `tool` prop; the Gradle arm is W6-2's lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildToolKind {
    Maven,
    Gradle,
}

impl BuildToolKind {
    /// The reference tool-window ids (build-tools/index.ts registerToolWindow
    /// "maven" / "gradle").
    pub fn id(self) -> &'static str {
        match self {
            Self::Maven => "maven",
            Self::Gradle => "gradle",
        }
    }

    /// The registry family prefix its actions live under (`maven.*` /
    /// `gradle.*`).
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Maven => "maven",
            Self::Gradle => "gradle",
        }
    }
}

/// One visible tree node, model.ts BuildNode's Maven subset. The key is the
/// TS node key verbatim so expansion sets survive model reloads.
#[derive(Clone, Debug, PartialEq)]
pub enum BuildNode {
    Profiles { key: String, project_root: Option<String> },
    Profile { key: String, profile: MavenProfile },
    Project { key: String, project: MavenProject },
    Lifecycle { key: String, project: MavenProject },
    Phase { key: String, project: MavenProject, phase: String },
    Plugins { key: String, project: MavenProject },
    Plugin { key: String, project: MavenProject, plugin: MavenPlugin },
    Goal { key: String, project: MavenProject, plugin: MavenPlugin, goal: String },
    Dependencies { key: String, project: MavenProject },
    Dependency { key: String, dependency: MavenDependency },
    RunConfigs { key: String, configs: Vec<RunConfig> },
    RunConfig { key: String, config: RunConfig },
}

impl BuildNode {
    pub fn key(&self) -> &str {
        match self {
            Self::Profiles { key, .. }
            | Self::Profile { key, .. }
            | Self::Project { key, .. }
            | Self::Lifecycle { key, .. }
            | Self::Phase { key, .. }
            | Self::Plugins { key, .. }
            | Self::Plugin { key, .. }
            | Self::Goal { key, .. }
            | Self::Dependencies { key, .. }
            | Self::Dependency { key, .. }
            | Self::RunConfigs { key, .. }
            | Self::RunConfig { key, .. } => key,
        }
    }

    /// nodeLabel, model.ts:367-402 (Maven arm). English keys; the catalog
    /// resolves them at render.
    pub fn label(&self) -> String {
        match self {
            Self::Profiles { .. } => "Profiles".into(),
            Self::Profile { profile, .. } => profile.id.clone(),
            Self::Project { project, .. } => project.display_name.clone(),
            Self::Lifecycle { .. } => "Lifecycle".into(),
            Self::Phase { phase, .. } => phase.clone(),
            Self::Plugins { .. } => "Plugins".into(),
            Self::Plugin { plugin, .. } => format!("{} ({})", plugin.prefix, plugin_coordinates(plugin)),
            Self::Goal { plugin, goal, .. } => format!("{}:{}", plugin.prefix, goal),
            Self::Dependencies { .. } => "Dependencies".into(),
            Self::Dependency { dependency, .. } => dependency_label(dependency),
            Self::RunConfigs { .. } => "Run Configurations".into(),
            Self::RunConfig { config, .. } => config.name.clone(),
        }
    }

    /// The run configuration a runnable node starts, nodeConfig's Maven arm
    /// (BuildToolView.tsx:74-81 via mavenGoalConfig, model.ts:566-591): the
    /// goal line, offline / skip-tests / profile choices applied. `None`
    /// for nodes that run nothing.
    pub fn run_config(&self, maven: &MavenModel, settings: &BuildSettings) -> Option<RunConfig> {
        let (project, goals): (&MavenProject, Vec<String>) = match self {
            Self::Phase { project, phase, .. } => (project, vec![phase.clone()]),
            Self::Goal { project, plugin, goal, .. } => (project, vec![format!("{}:{}", plugin.prefix, goal)]),
            Self::RunConfig { config, .. } => return Some(config.clone()),
            _ => return None,
        };
        Some(maven_goal_config(project, &goals, maven, settings))
    }
}

/// pluginCoordinates, model.ts:102-106.
pub fn plugin_coordinates(plugin: &MavenPlugin) -> String {
    match &plugin.version {
        Some(version) => format!("{}:{}:{}", plugin.group_id, plugin.artifact_id, version),
        None => format!("{}:{}", plugin.group_id, plugin.artifact_id),
    }
}

/// dependencyLabel, model.ts:95-101.
pub fn dependency_label(dependency: &MavenDependency) -> String {
    let mut parts = vec![dependency.group_id.clone(), dependency.artifact_id.clone()];
    if let Some(classifier) = &dependency.classifier {
        parts.push(classifier.clone());
    }
    if let Some(version) = &dependency.version {
        parts.push(version.clone());
    }
    parts.join(":")
}

/// profileKey, model.ts:107-113: choices in different workspace members are
/// independent.
pub fn profile_key(profile: &MavenProfile) -> String {
    match &profile.project_root {
        Some(root) => format!("[{},{}]", profile.id, root),
        None => profile.id.clone(),
    }
}

/// The TS store's BuildSettings (store.ts:43-53): toolbar toggles and
/// profile choices, persisted as JSON per project root in the shell
/// (the TS kept them in localStorage under "openidea.buildTools:<root>").
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BuildSettings {
    #[serde(default)]
    pub offline: bool,
    #[serde(default)]
    pub skip_tests: bool,
    /// Explicit profile choices by profile_key; absent = default.
    #[serde(default)]
    pub profiles: BTreeMap<String, bool>,
}

/// mavenArgs, model.ts:485-501: offline, skip-tests and the `-P` line the
/// explicit profile choices produce.
fn maven_args(
    goals: &[String],
    maven: &MavenModel,
    project_root: Option<&str>,
    settings: &BuildSettings,
) -> Vec<String> {
    let mut args = goals.to_vec();
    let has = |flag: &str, args: &[String]| args.iter().any(|a| a == flag || a.starts_with(&format!("{flag}=")));
    if settings.offline && !has("-o", &args) && !has("--offline", &args) {
        args.push("-o".into());
    }
    if settings.skip_tests && !args.iter().any(|a| a == "-DskipTests") {
        args.push("-DskipTests".into());
    }
    if let Some(profiles) = profiles_arg(maven, project_root, settings).filter(|_p| {
        !args.iter().any(|a| a.starts_with("-P") || a == "--activate-profiles" || a.starts_with("--activate-profiles="))
    }) {
        args.push(format!("-P{profiles}"));
    }
    args
}

/// profilesArg, model.ts:133-141: `a,!b` of the explicit choices.
pub fn profiles_arg(maven: &MavenModel, project_root: Option<&str>, settings: &BuildSettings) -> Option<String> {
    let mut ids = Vec::new();
    for profile in maven.profiles.iter().filter(|p| p.project_root.as_deref() == project_root) {
        match settings.profiles.get(&profile_key(profile)) {
            Some(true) => ids.push(profile.id.clone()),
            Some(false) if profile.active_by_default => ids.push(format!("!{}", profile.id)),
            _ => {}
        }
    }
    (!ids.is_empty()).then(|| ids.join(","))
}

/// mavenGoalConfig, model.ts:566-591: the temporary configuration a tree
/// node runs, `mvn <goals> [options]` in the project directory.
pub fn maven_goal_config(
    project: &MavenProject,
    goals: &[String],
    maven: &MavenModel,
    settings: &BuildSettings,
) -> RunConfig {
    let args = maven_args(goals, maven, project.project_root.as_deref(), settings);
    let name = format!(
        "{} [{}]",
        project.display_name,
        goals.iter().filter(|g| !g.starts_with('-')).cloned().collect::<Vec<_>>().join(",")
    );
    let command = if project.command.rsplit('/').next().is_some_and(|n| n.starts_with("mvnw")) {
        project.command.clone()
    } else {
        "mvn".into()
    };
    let is_test = !settings.skip_tests
        && !args.iter().any(|a| a == "-DskipTests")
        && goals.iter().any(|g| {
            matches!(
                g.as_str(),
                "test"
                    | "verify"
                    | "integration-test"
                    | "install"
                    | "deploy"
                    | "surefire:test"
                    | "failsafe:integration-test"
            )
        });
    RunConfig {
        id: format!("maven:goal:{}:{}", project.pom, goals.join(" ")),
        name,
        kind: "maven".into(),
        command,
        args,
        cwd: Some(project.dir.clone().into()),
        env: BTreeMap::new(),
        detected: false,
        is_test,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// mavenRoots, model.ts:148-154: one Profiles node per project root, then
/// every non-aggregated project.
pub fn maven_roots(model: &MavenModel) -> Vec<BuildNode> {
    let mut roots = Vec::new();
    let mut roots_seen: Vec<Option<String>> = Vec::new();
    for profile in &model.profiles {
        if !roots_seen.contains(&profile.project_root) {
            roots_seen.push(profile.project_root.clone());
            roots.push(BuildNode::Profiles {
                key: format!("mvn:profiles{}", profile.project_root.clone().unwrap_or_default()),
                project_root: profile.project_root.clone(),
            });
        }
    }
    for project in &model.projects {
        if !project.aggregated {
            roots.push(BuildNode::Project { key: format!("mvn:{}", project.pom), project: project.clone() });
        }
    }
    roots
}

/// mavenChildren, model.ts:197-257.
pub fn maven_children(node: &BuildNode, model: &MavenModel, configs: &[RunConfig]) -> Option<Vec<BuildNode>> {
    match node {
        BuildNode::Profiles { project_root, .. } => {
            let mut profiles: Vec<MavenProfile> =
                model.profiles.iter().filter(|p| p.project_root == *project_root).cloned().collect();
            profiles.sort_by_key(|p| p.id.to_lowercase());
            Some(
                profiles
                    .into_iter()
                    .map(|profile| BuildNode::Profile {
                        key: format!("mvn:profile:{}", profile_key(&profile)),
                        profile,
                    })
                    .collect(),
            )
        }
        BuildNode::Project { key, project } => {
            let mut out = vec![
                BuildNode::Lifecycle { key: format!("{key}:lifecycle"), project: project.clone() },
                BuildNode::Plugins { key: format!("{key}:plugins"), project: project.clone() },
            ];
            if !project.dependencies.is_empty() {
                out.push(BuildNode::Dependencies { key: format!("{key}:deps"), project: project.clone() });
            }
            let runs = maven_run_configs(project, configs);
            if !runs.is_empty() {
                out.push(BuildNode::RunConfigs { key: format!("{key}:runs"), configs: runs });
            }
            for pom in &project.modules {
                if let Some(module) = model.projects.iter().find(|p| &p.pom == pom) {
                    out.push(BuildNode::Project { key: format!("mvn:{}", module.pom), project: module.clone() });
                }
            }
            Some(out)
        }
        BuildNode::Lifecycle { key, project } => Some(
            LIFECYCLE
                .iter()
                .map(|phase| BuildNode::Phase {
                    key: format!("{key}:{phase}"),
                    project: project.clone(),
                    phase: (*phase).into(),
                })
                .collect(),
        ),
        BuildNode::Plugins { key, project } => Some(
            project
                .plugins
                .iter()
                .map(|plugin| BuildNode::Plugin {
                    key: format!("{key}:{}:{}", plugin.group_id, plugin.artifact_id),
                    project: project.clone(),
                    plugin: plugin.clone(),
                })
                .collect(),
        ),
        BuildNode::Plugin { key, project, plugin } => Some(
            plugin
                .goals
                .iter()
                .map(|goal| BuildNode::Goal {
                    key: format!("{key}:{goal}"),
                    project: project.clone(),
                    plugin: plugin.clone(),
                    goal: goal.clone(),
                })
                .collect(),
        ),
        BuildNode::Dependencies { key, project } => Some(dependency_nodes(key, &project.dependencies)),
        BuildNode::Dependency { key, dependency } => {
            let kids = dependency_nodes(key, &dependency.children);
            (!kids.is_empty()).then_some(kids)
        }
        BuildNode::RunConfigs { key, configs } => Some(
            configs
                .iter()
                .map(|config| BuildNode::RunConfig { key: format!("{key}:{}", config.id), config: config.clone() })
                .collect(),
        ),
        _ => None,
    }
}

/// mavenRunConfigs, model.ts:162-164: `maven` configs whose directory is
/// the project's. normalizeDir, model.ts:190-195.
fn normalize_dir(cwd: &str) -> String {
    let replaced = cwd.replace('\\', "/");
    let normalized = replaced.trim_start_matches("./").trim_end_matches('/');
    if normalized == "." { String::new() } else { normalized.to_string() }
}

fn maven_run_configs(project: &MavenProject, configs: &[RunConfig]) -> Vec<RunConfig> {
    configs
        .iter()
        .filter(|c| {
            c.kind == "maven"
                && c.cwd
                    .as_ref()
                    .is_some_and(|d| normalize_dir(&d.clone().into_path_buf().to_string_lossy()) == project.dir)
        })
        .cloned()
        .collect()
}

/// dependencyNodes, model.ts:260-272: resolved occurrences only.
fn dependency_nodes(parent: &str, deps: &[MavenDependency]) -> Vec<BuildNode> {
    deps.iter()
        .enumerate()
        .filter(|(_, d)| d.omitted.is_none())
        .map(|(i, d)| BuildNode::Dependency {
            key: format!("{parent}/{}:{}:{i}", d.group_id, d.artifact_id),
            dependency: d.clone(),
        })
        .collect()
}

/// The Gradle tree's BuildNode arms (model.ts BuildNode kind
/// "gradleProject" / "tasks" / "taskGroup" / "task"). The build and
/// project snapshots ride the nodes so the tree survives model reloads.
/// Tasks sorted per group; group keys keep the taskGroup stable.
#[derive(Clone, Debug, PartialEq)]
pub enum GradleNode {
    Project { key: String, build: GradleModel, project: GradleProject },
    Tasks { key: String, build: GradleModel, project: GradleProject },
    TaskGroup { key: String, build: GradleModel, project: GradleProject, group: String, tasks: Vec<GradleTask> },
    Task { key: String, build: GradleModel, project: GradleProject, task: GradleTask },
    RunConfigs { key: String, configs: Vec<RunConfig> },
    RunConfig { key: String, config: RunConfig },
}

impl GradleNode {
    pub fn key(&self) -> &str {
        match self {
            Self::Project { key, .. }
            | Self::Tasks { key, .. }
            | Self::TaskGroup { key, .. }
            | Self::Task { key, .. }
            | Self::RunConfigs { key, .. }
            | Self::RunConfig { key, .. } => key,
        }
    }

    /// nodeLabel, model.ts:393+ (gradle arm). English keys; the catalog
    /// resolves them at render.
    pub fn label(&self) -> String {
        match self {
            Self::Project { project, .. } => project.name.clone(),
            Self::Tasks { .. } => "Tasks".into(),
            Self::TaskGroup { group, .. } => group.clone(),
            Self::Task { task, .. } => task.name.clone(),
            Self::RunConfigs { .. } => "Run Configurations".into(),
            Self::RunConfig { config, .. } => config.name.clone(),
        }
    }

    /// The run configuration a runnable node starts (nodeConfig's gradle
    /// arm, BuildToolView.tsx:63-105): a task runs its `:project:task`
    /// path with the toolbar toggles applied.
    pub fn run_config(&self, models: &[GradleModel], settings: &BuildSettings) -> Option<RunConfig> {
        match self {
            Self::Task { build, project, task, .. } => {
                let build = models.iter().find(|g| g.dir == build.dir)?;
                let project = build.projects.iter().find(|p| p.path == project.path)?;
                Some(gradle_task_config(build, project, std::slice::from_ref(&task.name), settings))
            }
            // nodeConfig's runConfig arm: a saved `gradle` config runs with
            // the toolbar toggles applied (withGradleOptions, model.ts:647-654).
            Self::RunConfig { config, .. } => {
                Some(with_gradle_options(config.clone(), settings, gradle_has_test_task(models)))
            }
            _ => None,
        }
    }
}

/// gradleTaskGroups, model.ts:277-289: alphabetical groups, "other" last;
/// tasks alphabetical.
pub fn gradle_task_groups(project: &GradleProject) -> Vec<(String, Vec<GradleTask>)> {
    let mut groups: BTreeMap<String, Vec<GradleTask>> = BTreeMap::new();
    for t in &project.tasks {
        let g = if t.group.is_empty() { "other".to_string() } else { t.group.clone() };
        groups.entry(g).or_default().push(t.clone());
    }
    let mut out: Vec<(String, Vec<GradleTask>)> = groups.into_iter().collect();
    out.sort_by(|a, b| (a.0 == "other", &a.0).cmp(&(b.0 == "other", &b.0)));
    for (_, tasks) in &mut out {
        tasks.sort_by_key(|t| t.name.to_lowercase());
    }
    out
}

/// gradleProjectKey, model.ts:290-291: identity of a project within one
/// independently linked build. JSON.stringify's shape verbatim so
/// expansion sets survive model reloads.
pub fn gradle_project_key(build: &GradleModel, project: &GradleProject) -> String {
    format!("gradle:[\"{}\",\"{}\"]", build.dir, project.path)
}

/// gradleRoots, model.ts:304-309: each build's root project (or first).
pub fn gradle_roots(models: &[GradleModel]) -> Vec<GradleNode> {
    models
        .iter()
        .filter_map(|build| {
            let root = build.projects.iter().find(|p| p.path == ":").or_else(|| build.projects.first())?;
            Some(GradleNode::Project {
                key: gradle_project_key(build, root),
                build: build.clone(),
                project: root.clone(),
            })
        })
        .collect()
}

/// gradleSubprojects, model.ts:312-320: direct children of `path`.
pub fn gradle_subprojects(model: &GradleModel, path: &str) -> Vec<GradleProject> {
    model
        .projects
        .iter()
        .filter(|p| {
            if p.path == path || p.path == ":" {
                return false;
            }
            let parent = match p.path.rfind(':') {
                Some(at) if at > 0 => &p.path[..at],
                _ => ":",
            };
            if parent == path {
                return true;
            }
            // `include(":a:b")` without `:a`: shown under the root.
            path == ":" && !model.projects.iter().any(|q| q.path == parent)
        })
        .cloned()
        .collect()
}

/// gradleRunConfigs, model.ts:167-194: `gradle` configs whose directory is
/// inside the deepest owning build.
fn gradle_run_configs(
    model: &GradleModel,
    models: &[GradleModel],
    configs: &[RunConfig],
    root: &str,
) -> Vec<RunConfig> {
    let absolute = |path: &str| -> String {
        if path.starts_with('/') || path.contains(':') && path.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            normalize_dir(path)
        } else {
            normalize_dir(&format!("{root}/{path}"))
        }
    };
    configs
        .iter()
        .filter(|c| {
            if c.kind != "gradle" {
                return false;
            }
            let cwd = absolute(
                &c.cwd.as_ref().map(|d| d.clone().into_path_buf().to_string_lossy().to_string()).unwrap_or_default(),
            );
            let contains = |dir: &str| cwd == dir || cwd.starts_with(&format!("{dir}/"));
            let owner_depth = |build: &GradleModel| {
                let dir = absolute(&build.dir);
                if contains(&dir) { dir.split('/').count() } else { 0 }
            };
            let mut owners: Vec<&GradleModel> = models
                .iter()
                .filter(|build| {
                    let dirs: Vec<&str> = std::iter::once(build.dir.as_str())
                        .chain(build.projects.iter().map(|p| p.dir.as_str()))
                        .collect();
                    dirs.iter().any(|dir| contains(&absolute(dir)))
                })
                .collect();
            owners.sort_by_key(|b| std::cmp::Reverse(owner_depth(b)));
            owners.first().is_some_and(|o| o.dir == model.dir)
        })
        .cloned()
        .collect()
}

/// gradleChildren, model.ts:322-356: Tasks folder, the root's run
/// configurations, then the direct subprojects.
pub fn gradle_children(
    node: &GradleNode,
    models: &[GradleModel],
    configs: &[RunConfig],
    root: &str,
) -> Option<Vec<GradleNode>> {
    match node {
        GradleNode::Project { key, build, project } => {
            let mut out =
                vec![GradleNode::Tasks { key: format!("{key}:tasks"), build: build.clone(), project: project.clone() }];
            if project.path == ":" {
                let runs = gradle_run_configs(build, models, configs, root);
                if !runs.is_empty() {
                    out.push(GradleNode::RunConfigs { key: format!("{key}:runs"), configs: runs });
                }
            }
            for sub in gradle_subprojects(build, &project.path) {
                out.push(GradleNode::Project {
                    key: gradle_project_key(build, &sub),
                    build: build.clone(),
                    project: sub,
                });
            }
            Some(out)
        }
        GradleNode::Tasks { key, build, project } => Some(
            gradle_task_groups(project)
                .into_iter()
                .map(|(group, tasks)| GradleNode::TaskGroup {
                    key: format!("{key}:{group}"),
                    build: build.clone(),
                    project: project.clone(),
                    group,
                    tasks,
                })
                .collect(),
        ),
        GradleNode::TaskGroup { key, build, project, tasks, .. } => Some(
            tasks
                .iter()
                .map(|task| GradleNode::Task {
                    key: format!("{key}:{}", task.name),
                    build: build.clone(),
                    project: project.clone(),
                    task: task.clone(),
                })
                .collect(),
        ),
        GradleNode::Task { .. } => None,
        GradleNode::RunConfigs { key, configs } => Some(
            configs
                .iter()
                .map(|config| GradleNode::RunConfig { key: format!("{key}:{}", config.id), config: config.clone() })
                .collect(),
        ),
        GradleNode::RunConfig { .. } => None,
    }
}

/// withGradleOptions, model.ts:647-654: the toggles applied to a saved
/// configuration started from the tree.
pub fn with_gradle_options(config: RunConfig, settings: &BuildSettings, has_test_task: bool) -> RunConfig {
    let mut args = config.args.clone();
    if settings.offline && !args.iter().any(|a| a == "--offline") {
        args.push("--offline".into());
    }
    if settings.skip_tests && has_test_task && !excludes_test(&args) {
        args.push("-x".into());
        args.push("test".into());
    }
    if args == config.args { config } else { RunConfig { args, ..config } }
}

/// gradleTaskPath, model.ts:594-596: `:app:test` for task `test` of
/// `:app`, plain `test` in the root project.
pub fn gradle_task_path(project: &GradleProject, task: &str) -> String {
    if project.path == ":" { task.into() } else { format!("{}:{}", project.path, task) }
}

/// gradleHasTestTask, model.ts:602-604.
pub fn gradle_has_test_task(models: &[GradleModel]) -> bool {
    models.iter().any(|m| m.projects.iter().any(|p| p.tasks.iter().any(|t| t.name == "test")))
}

/// Whether the command line already excludes the `test` task,
/// excludesTest, model.ts:606-617.
fn excludes_test(args: &[String]) -> bool {
    args.iter().enumerate().any(|(i, a)| {
        let value = if a == "-x" || a == "--exclude-task" {
            args.get(i + 1).map(String::as_str)
        } else if let Some(rest) = a.strip_prefix("--exclude-task=") {
            Some(rest)
        } else {
            a.strip_prefix("-x")
        };
        value == Some("test")
    })
}

/// gradleTaskConfig, model.ts:621-646: the temporary configuration a task
/// node runs, `gradle <tasks>` with `--offline` / `-x test` applied.
pub fn gradle_task_config(
    model: &GradleModel,
    project: &GradleProject,
    tasks: &[String],
    settings: &BuildSettings,
) -> RunConfig {
    let mut args: Vec<String> = tasks
        .iter()
        .map(|t| if t.starts_with('-') || t.starts_with(':') { t.clone() } else { gradle_task_path(project, t) })
        .collect();
    if settings.offline && !args.iter().any(|a| a == "--offline") {
        args.push("--offline".into());
    }
    if settings.skip_tests && gradle_has_test_task(std::slice::from_ref(model)) && !excludes_test(&args) {
        args.push("-x".into());
        args.push("test".into());
    }
    let names: Vec<&str> = tasks.iter().filter(|t| !t.starts_with('-')).map(String::as_str).collect();
    RunConfig {
        id: format!("gradle:task:[\"{}\",\"{}\"]:{}", model.dir, project.path, tasks.join(" ")),
        name: format!("{} [{}]", project.name, names.join(",")),
        kind: "gradle".into(),
        command: model.command.clone(),
        args,
        cwd: Some(if model.dir.is_empty() { ".".into() } else { model.dir.clone().into() }),
        env: BTreeMap::new(),
        detected: false,
        is_test: !settings.skip_tests
            && names.iter().any(|t| {
                let bare = t.rsplit(':').next().unwrap_or(t);
                matches!(bare, "test" | "check" | "build" | "integrationTest")
            }),
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// The window's flattened visible rows (all nodes under the expansion set).
#[derive(Clone, Debug, PartialEq)]
pub struct BuildRow {
    pub node: BuildNode,
    pub gradle: Option<GradleNode>,
    pub depth: usize,
}

fn flatten(
    tool: BuildToolKind,
    maven: &MavenModel,
    gradle: &[GradleModel],
    root: &str,
    configs: &[RunConfig],
    expanded: &std::collections::BTreeSet<String>,
) -> Vec<BuildRow> {
    fn walk(
        nodes: &[BuildNode],
        depth: usize,
        maven: &MavenModel,
        configs: &[RunConfig],
        expanded: &std::collections::BTreeSet<String>,
        out: &mut Vec<BuildRow>,
    ) {
        for node in nodes {
            out.push(BuildRow { node: node.clone(), gradle: None, depth });
            if let Some(kids) = expanded.contains(node.key()).then(|| maven_children(node, maven, configs)).flatten() {
                walk(&kids, depth + 1, maven, configs, expanded, out);
            }
        }
    }
    fn walk_gradle(
        nodes: &[GradleNode],
        depth: usize,
        models: &[GradleModel],
        root: &str,
        configs: &[RunConfig],
        expanded: &std::collections::BTreeSet<String>,
        out: &mut Vec<BuildRow>,
    ) {
        for node in nodes {
            out.push(BuildRow {
                node: BuildNode::RunConfigs { key: String::new(), configs: Vec::new() },
                gradle: Some(node.clone()),
                depth,
            });
            if let Some(kids) =
                expanded.contains(node.key()).then(|| gradle_children(node, models, configs, root)).flatten()
            {
                walk_gradle(&kids, depth + 1, models, root, configs, expanded, out);
            }
        }
    }
    let mut rows = Vec::new();
    match tool {
        BuildToolKind::Maven => walk(&maven_roots(maven), 0, maven, configs, expanded, &mut rows),
        BuildToolKind::Gradle => walk_gradle(&gradle_roots(gradle), 0, gradle, root, configs, expanded, &mut rows),
    }
    rows
}

/// Every expandable key below the roots, expandAll's target set (the
/// Dependencies folder opens; dependency leaves do not, model.ts:728-743).
fn expandable_keys(model: &MavenModel, configs: &[RunConfig]) -> std::collections::BTreeSet<String> {
    fn walk(node: &BuildNode, model: &MavenModel, configs: &[RunConfig], set: &mut std::collections::BTreeSet<String>) {
        if matches!(node, BuildNode::Dependency { .. }) {
            return;
        }
        if let Some(kids) = maven_children(node, model, configs)
            && !kids.is_empty()
        {
            set.insert(node.key().to_string());
            for kid in &kids {
                walk(kid, model, configs, set);
            }
        }
    }
    let mut out = std::collections::BTreeSet::new();
    for root in maven_roots(model) {
        walk(&root, model, configs, &mut out);
    }
    out
}

/// initialExpanded, store.ts: the roots plus one level down.
fn initial_expanded(model: &MavenModel, configs: &[RunConfig]) -> std::collections::BTreeSet<String> {
    let mut set = std::collections::BTreeSet::new();
    for root in maven_roots(model) {
        set.insert(root.key().to_string());
        if let Some(kids) = maven_children(&root, model, configs) {
            for kid in &kids {
                if matches!(kid, BuildNode::Project { .. }) {
                    set.insert(kid.key().to_string());
                }
            }
        }
    }
    set
}

/// What the window asks the shell to do. The shell owns the panes and the
/// action ids, so the window emits and the shell drains (the tree/mod.rs
/// event pattern).
#[derive(Clone, Debug, PartialEq)]
pub enum BuildToolEvent {
    /// Start `config` (Run/Debug of a node, toolbar Run, context menu).
    Launch { config: Box<RunConfig>, debug: bool },
    /// Open a file in the editor (Open pom.xml / build.gradle).
    OpenFile { path: PathBuf },
    /// Copy Coordinates of a dependency.
    CopyCoordinates { text: String },
    /// Edit Configuration… of the selected saved configuration
    /// (contextMenu's run.editConfigs row, BuildToolView.tsx:412).
    EditConfig { id: String },
    /// Open the Execute Maven Goal / Execute Gradle Task popup
    /// (openExecute, index.ts:95), preselecting the row's project: the
    /// pom (Maven) or the gradleProjectKey (Gradle).
    ExecuteOpen { project: Option<String> },
    /// A confirmed goals / tasks line runs in the project the popup
    /// selected (executeBuildLine, runAnything.ts:95); the pane resolves
    /// it to a mavenGoalConfig / gradleTaskConfig Launch.
    ExecuteRun { line: String, project: String },
}

/// The sync state the banner shows, SyncState (store.ts:63-67).
#[derive(Clone, Debug, PartialEq)]
pub struct Syncing {
    pub message: String,
    pub fraction: Option<f32>,
}

enum ModelState {
    Loading,
    Failed(String),
    /// No pom / settings.gradle detected: the honest empty state.
    Empty,
    Loaded(MavenModel),
    GradleLoaded(Vec<GradleModel>),
}

/// The Maven / Gradle tool window (BuildToolView tool="maven"|"gradle").
pub struct BuildToolWindow {
    tool: BuildToolKind,
    theme: IslandsTheme,
    state: ModelState,
    configs: Vec<RunConfig>,
    expanded: std::collections::BTreeSet<String>,
    expanded_touched: bool,
    selected: Option<usize>,
    settings: BuildSettings,
    syncing: Option<Syncing>,
    sync_request: Option<RequestId>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    _load: Option<Task<()>>,
    _drain: Option<Task<()>>,
    _settings_file: Option<PathBuf>,
    /// The opened project root (gradleChildren's `root`).
    project_root: Option<String>,
    /// The Execute popup's recent command lines (readHistory, store.ts:175).
    history: Vec<String>,
}

impl EventEmitter<BuildToolEvent> for BuildToolWindow {}

/// The per-root settings file, the TS localStorage key's file twin
/// ("openidea.buildTools:<root>"): `.openidea/` keeps it inside the project.
fn settings_file(root: &std::path::Path) -> PathBuf {
    root.join(".openidea").join("build-tools.json")
}

/// The on-disk settings shape (the TS localStorage JSON, one arm per tool)
/// plus the Execute popup's recent lines (readHistory / pushHistory,
/// store.ts:175-193, kept per root like the TS localStorage key).
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct BuildSettingsFile {
    maven: BuildSettings,
    #[serde(default)]
    gradle: BuildSettings,
    #[serde(default)]
    maven_history: Vec<String>,
    #[serde(default)]
    gradle_history: Vec<String>,
}

impl BuildToolWindow {
    pub fn new(tool: BuildToolKind, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut window = Self {
            tool,
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            state: ModelState::Loading,
            configs: Vec::new(),
            expanded: std::collections::BTreeSet::new(),
            expanded_touched: false,
            selected: None,
            settings: BuildSettings::default(),
            syncing: None,
            sync_request: None,
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            _load: None,
            _drain: None,
            _settings_file: None,
            project_root: None,
            history: Vec::new(),
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|window, cx| {
            window.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        window.listen_host(cx);
        window.reload(cx);
        window
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The pane's tool (the TS `tool` prop), the Execute popup's arm.
    pub fn tool(&self) -> BuildToolKind {
        self.tool
    }

    /// The registry reads this for the toggle rows (maven.toggleOffline,
    /// maven.toggleSkipTests: `toggled: () => useBuild.getState().settings...`).
    pub fn offline(&self) -> bool {
        self.settings.offline
    }

    pub fn skip_tests(&self) -> bool {
        self.settings.skip_tests
    }

    pub fn is_syncing(&self) -> bool {
        self.syncing.is_some()
    }

    /// Whether a model exists at all (the build.maven / build.gradle
    /// context gate).
    pub fn has_projects(&self) -> bool {
        matches!(self.state, ModelState::Loaded(_) | ModelState::GradleLoaded(_))
    }

    pub fn settings(&self) -> &BuildSettings {
        &self.settings
    }

    /// Reload of the model and configs (loadModel, store.ts): build_model
    /// and run configs on the host runtime; the file settings load first.
    /// The load's captured `tool` must ride the task; capture it up front.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.state = ModelState::Loading;
        cx.notify();
        let tool = self.tool;
        let host = ipc::host(cx);
        self.project_root = host.project(WindowRegistry::MAIN).ok().map(|p| p.root.to_string_lossy().to_string());
        let settings_file = self
            ._settings_file
            .clone()
            .or_else(|| host.project(WindowRegistry::MAIN).ok().map(|p| settings_file(&p.root)));
        self._settings_file = settings_file.clone();
        if let Some(file) = &settings_file
            && let Ok(text) = std::fs::read_to_string(file)
            && let Ok(saved) = serde_json::from_str::<BuildSettingsFile>(&text)
        {
            self.settings = match tool {
                BuildToolKind::Maven => saved.maven,
                BuildToolKind::Gradle => saved.gradle,
            };
            self.history = match tool {
                BuildToolKind::Maven => saved.maven_history,
                BuildToolKind::Gradle => saved.gradle_history,
            };
        }
        let runtime = host.runtime.clone();
        let host_model = host.clone();
        let host_configs = host.clone();
        let load = cx.spawn(async move |this, cx| {
            let model = runtime
                .spawn(async move { ide_host::ops::build::build_model(&host_model, WindowRegistry::MAIN).await })
                .await
                .map_err(|e| ide_core::error::IdeError::internal(e.to_string()))
                .and_then(|r| r);
            let model: Result<ide_build::BuildModel, ide_core::error::IdeError> = model;
            let configs = runtime
                .spawn(async move { ide_host::ops::run::configs(&host_configs, WindowRegistry::MAIN) })
                .await
                .map(|r| r.unwrap_or_default())
                .unwrap_or_default();
            let _ = this.update(cx, move |window: &mut Self, cx| {
                window.configs = configs;
                match model {
                    Ok(model) => match tool {
                        BuildToolKind::Maven => match model.maven {
                            None => window.state = ModelState::Empty,
                            Some(maven) => {
                                if !window.expanded_touched {
                                    window.expanded = initial_expanded(&maven, &window.configs);
                                }
                                window.state = ModelState::Loaded(maven);
                            }
                        },
                        BuildToolKind::Gradle => {
                            if model.gradle.is_empty() {
                                window.state = ModelState::Empty;
                            } else {
                                if !window.expanded_touched {
                                    // initialExpanded, store.ts:689-693: the
                                    // root project of every build.
                                    window.expanded =
                                        gradle_roots(&model.gradle).into_iter().map(|n| n.key().to_string()).collect();
                                }
                                window.state = ModelState::GradleLoaded(model.gradle);
                            }
                        }
                    },
                    Err(e) => window.state = ModelState::Failed(e.to_string()),
                }
                cx.notify();
            });
        });
        self._load = Some(load);
    }

    /// Watch settings changes and project root changes: both re-read the
    /// model (a linked project or a settings edit changes it; a sync emits
    /// ProjectRootsChanged itself).
    fn listen_host(&mut self, cx: &mut Context<Self>) {
        let notify = Arc::new(tokio::sync::Notify::new());
        let bus = cx.global::<ipc::EventBus>();
        let settings_notify = notify.clone();
        let _settings_sub = bus.subscribe(
            WindowRegistry::MAIN,
            "settingsChanged",
            Arc::new(move |_event: &IdeEvent| settings_notify.notify_one()),
        );
        let roots_notify = notify.clone();
        let _roots_sub = bus.subscribe(
            WindowRegistry::MAIN,
            "projectRootsChanged",
            Arc::new(move |_event: &IdeEvent| roots_notify.notify_one()),
        );
        // The subscriptions live as long as the drain task holds them.
        self._drain = Some(cx.spawn(async move |this, cx| {
            let (_settings, _roots) = (_settings_sub, _roots_sub);
            loop {
                notify.notified().await;
                let _ = this.update(cx, |window: &mut Self, cx| window.reload(cx));
            }
        }));
    }

    /// maven.reload / gradle.reload and the banner's Load Maven / Gradle
    /// Changes button: build_sync on the host runtime with the progress
    /// channel feeding the banner, the refreshed model folding back
    /// (syncTool, store.ts:713).
    pub fn sync(&mut self, cx: &mut Context<Self>) {
        if self.syncing.is_some() || !matches!(self.state, ModelState::Loaded(_) | ModelState::GradleLoaded(_)) {
            return;
        }
        let tool = self.tool;
        let build_tool = match tool {
            BuildToolKind::Maven => BuildTool::Maven,
            BuildToolKind::Gradle => BuildTool::Gradle,
        };
        let sync_title = match tool {
            BuildToolKind::Maven => "Syncing Maven projects",
            BuildToolKind::Gradle => "Syncing Gradle projects",
        };
        let host = ipc::host(cx);
        let request = ipc::next_request_id();
        let runtime = host.runtime.clone();
        let stream = ipc::Stream::new(cx, request);
        let progress_state = Arc::new(std::sync::Mutex::new(Syncing { message: sync_title.into(), fraction: None }));
        let progress_notify = Arc::new(tokio::sync::Notify::new());
        let handler_state = progress_state.clone();
        let handler_notify = progress_notify.clone();
        let _progress_sub = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            if let Ok(p) = serde_json::from_value::<SyncProgress>(value.clone()) {
                *handler_state.lock().unwrap() = Syncing { message: p.message, fraction: p.fraction };
                handler_notify.notify_one();
            }
        }));
        let channel = stream.ops_channel::<SyncProgress>();
        self.syncing = Some(Syncing { message: sync_title.into(), fraction: None });
        self.sync_request = Some(request);
        cx.notify();
        let offline = self.settings.offline;
        let profiles: Vec<String> = match &self.state {
            ModelState::Loaded(maven) => {
                let mut roots: Vec<Option<String>> = Vec::new();
                for p in &maven.profiles {
                    if !roots.contains(&p.project_root) {
                        roots.push(p.project_root.clone());
                    }
                }
                roots
                    .into_iter()
                    .filter_map(|root| profiles_arg(maven, root.as_deref(), &self.settings))
                    .flat_map(|arg| arg.split(',').map(str::to_string).collect::<Vec<_>>())
                    .collect()
            }
            _ => Vec::new(),
        };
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
                .spawn(async move {
                    ide_host::ops::build::build_sync(
                        &host,
                        WindowRegistry::MAIN,
                        build_tool,
                        request,
                        offline,
                        profiles,
                        None,
                        channel,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::error::IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |window: &mut Self, cx| {
                window.syncing = None;
                window.sync_request = None;
                match &result {
                    Ok(model) => match tool {
                        BuildToolKind::Maven => {
                            if let Some(maven) = &model.maven {
                                window.state = ModelState::Loaded(maven.clone());
                            }
                        }
                        BuildToolKind::Gradle => {
                            if !model.gradle.is_empty() {
                                window.state = ModelState::GradleLoaded(model.gradle.clone());
                            }
                        }
                    },
                    Err(e) => tracing::warn!("{tool:?} sync failed: {e}"),
                }
                cx.notify();
            });
            let _progress_fold = progress_fold;
        });
        self._drain = Some(drain);
    }

    /// maven.cancelReload: the sync request id back to the host.
    pub fn cancel_sync(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.sync_request.take() {
            let host = ipc::host(cx);
            host.cancel_request(request);
        }
        self.syncing = None;
        cx.notify();
    }

    /// maven.toggleOffline / maven.toggleSkipTests: flip, persist, and
    /// reload (toggleMavenOffline, store.ts:134; the profile line of the
    /// next run follows the persisted choices).
    pub fn toggle_offline(&mut self, cx: &mut Context<Self>) {
        self.settings.offline = !self.settings.offline;
        self.persist_settings();
        self.reload(cx);
    }

    pub fn toggle_skip_tests(&mut self, cx: &mut Context<Self>) {
        self.settings.skip_tests = !self.settings.skip_tests;
        self.persist_settings();
        cx.notify();
    }

    /// A profile checkbox (setProfile, store.ts:155-158).
    pub fn toggle_profile(&mut self, profile: &MavenProfile, cx: &mut Context<Self>) {
        let key = profile_key(profile);
        match self.settings.profiles.get(&key) {
            Some(false) => {
                self.settings.profiles.insert(key, true);
            }
            Some(true) => {
                self.settings.profiles.remove(&key);
            }
            None => {
                self.settings.profiles.insert(key, !profile.active_by_default);
            }
        }
        self.persist_settings();
        self.reload(cx);
    }

    fn persist_settings(&self) {
        if let Some(file) = &self._settings_file {
            let _ = std::fs::create_dir_all(file.parent().unwrap_or(file));
            // The other tool's choices ride along: read-modify-write keeps
            // them (the TS localStorage kept one JSON per root).
            let mut saved = std::fs::read_to_string(file)
                .ok()
                .and_then(|t| serde_json::from_str::<BuildSettingsFile>(&t).ok())
                .unwrap_or_default();
            match self.tool {
                BuildToolKind::Maven => saved.maven = self.settings.clone(),
                BuildToolKind::Gradle => saved.gradle = self.settings.clone(),
            }
            match self.tool {
                BuildToolKind::Maven => saved.maven_history = self.history.clone(),
                BuildToolKind::Gradle => saved.gradle_history = self.history.clone(),
            }
            let _ = std::fs::write(file, serde_json::to_string(&saved).unwrap_or_default());
        }
    }

    /// The model the Execute popup completes against (useBuild's `model`).
    pub fn execute_model(&self) -> Option<execute::Model> {
        match (&self.state, self.tool) {
            (ModelState::Loaded(model), BuildToolKind::Maven) => Some(execute::Model::Maven(Box::new(model.clone()))),
            (ModelState::GradleLoaded(models), BuildToolKind::Gradle) => Some(execute::Model::Gradle(models.clone())),
            _ => None,
        }
    }

    /// The pane's recent command lines (readHistory).
    pub fn execute_history(&self) -> &[String] {
        &self.history
    }

    /// pushHistory (store.ts:185): the line first (once), capped at 20,
    /// persisted with the settings file.
    pub fn push_execute_history(&mut self, line: &str) {
        let text = line.trim();
        if text.is_empty() {
            return;
        }
        self.history.retain(|h| h != text);
        self.history.insert(0, text.to_string());
        self.history.truncate(20);
        self.persist_settings();
    }

    /// executeBuildLine (runAnything.ts:82): the goals / tasks of `line`
    /// in `project` as a temporary run configuration; `None` when the
    /// project is gone or the line parses to nothing.
    pub fn execute_config(&self, line: &str, project: &str) -> Option<RunConfig> {
        match (&self.state, self.tool) {
            (ModelState::Loaded(maven), BuildToolKind::Maven) => {
                let found = maven.projects.iter().find(|p| p.pom == project).or_else(|| maven.projects.first())?;
                let goals = execute::parse_goal_line(line);
                if goals.is_empty() {
                    return None;
                }
                Some(maven_goal_config(found, &goals, maven, &self.settings))
            }
            (ModelState::GradleLoaded(models), BuildToolKind::Gradle) => {
                let (build, found) = execute::gradle_project_for_key(models, Some(project))
                    .or_else(|| models.first().and_then(|build| build.projects.first().map(|p| (build, p))))?;
                let tasks = execute::parse_task_line(line);
                if tasks.is_empty() {
                    return None;
                }
                Some(gradle_task_config(build, found, &tasks, &self.settings))
            }
            _ => None,
        }
    }

    /// maven.expandAll / gradle.expandAll: every expandable key below the
    /// roots (expandAll, index.ts:68-83).
    pub fn expand_all(&mut self, cx: &mut Context<Self>) {
        match (&self.state, self.tool) {
            (ModelState::Loaded(model), BuildToolKind::Maven) => {
                let model = model.clone();
                let configs = self.configs.clone();
                self.expanded = expandable_keys(&model, &configs);
            }
            (ModelState::GradleLoaded(models), BuildToolKind::Gradle) => {
                let models = models.clone();
                let configs = self.configs.clone();
                let root = self.project_root.clone().unwrap_or_default();
                let mut set = std::collections::BTreeSet::new();
                let mut stack = gradle_roots(&models);
                while let Some(node) = stack.pop() {
                    if let Some(kids) = gradle_children(&node, &models, &configs, &root)
                        && !kids.is_empty()
                    {
                        set.insert(node.key().to_string());
                        stack.extend(kids);
                    }
                }
                self.expanded = set;
            }
            _ => {}
        }
        self.expanded_touched = true;
        cx.notify();
    }

    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.expanded.clear();
        self.expanded_touched = true;
        cx.notify();
    }

    fn rows(&self) -> Vec<BuildRow> {
        let root = self.project_root.clone().unwrap_or_default();
        match &self.state {
            ModelState::Loaded(model) => {
                flatten(BuildToolKind::Maven, model, &[], &root, &self.configs, &self.expanded)
            }
            ModelState::GradleLoaded(models) => {
                flatten(BuildToolKind::Gradle, &MavenModel::default(), models, &root, &self.configs, &self.expanded)
            }
            _ => Vec::new(),
        }
    }

    /// The selected row's node, for the shell's context menu.
    pub fn selected_node(&self) -> Option<BuildNode> {
        let rows = self.rows();
        rows.get(self.selected?).map(|r| r.node.clone())
    }

    /// The selected Gradle node (the Gradle arm of selected_node).
    pub fn selected_gradle(&self) -> Option<GradleNode> {
        let rows = self.rows();
        rows.get(self.selected?).and_then(|r| r.gradle.clone())
    }

    /// The selected Maven project, the context menu's pom owner.
    pub fn selected_pom(&self) -> Option<String> {
        match self.selected_node()? {
            BuildNode::Project { project, .. } => Some(project.pom),
            _ => None,
        }
    }

    /// Activate (Enter / double-click): run a runnable node, toggle a
    /// profile (BuildToolView.tsx:503-509).
    fn activate_row(&mut self, idx: usize, cx: &mut Context<Self>) {
        let rows = self.rows();
        let Some(row) = rows.get(idx) else { return };
        if let Some(gradle) = &row.gradle
            && let ModelState::GradleLoaded(models) = &self.state
            && let Some(config) = gradle.run_config(models, &self.settings)
        {
            cx.emit(BuildToolEvent::Launch { config: Box::new(config), debug: false });
            return;
        }
        match &row.node {
            BuildNode::Profile { profile, .. } => {
                let profile = profile.clone();
                self.toggle_profile(&profile, cx);
            }
            node => {
                if let ModelState::Loaded(model) = &self.state
                    && let Some(config) = node.run_config(model, &self.settings)
                {
                    cx.emit(BuildToolEvent::Launch { config: Box::new(config), debug: false });
                }
            }
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows();
        if rows.is_empty() {
            return;
        }
        let last = rows.len().saturating_sub(1);
        match event.keystroke.key.as_ref() {
            "down" => {
                self.selected = Some(self.selected.map_or(0, |at| (at + 1).min(last)));
                cx.notify();
                cx.stop_propagation();
            }
            "up" => {
                self.selected = Some(self.selected.map_or(last, |at| at.saturating_sub(1)));
                cx.notify();
                cx.stop_propagation();
            }
            "enter" => {
                if let Some(at) = self.selected {
                    self.activate_row(at, cx);
                }
            }
            _ => {}
        }
    }

    /// The toolbar row, Toolbar (BuildToolView.tsx:167-251) with the full
    /// (non-compact) set; the compact More Actions overflow is a later
    /// slice (the shell window never goes narrow here).
    fn toolbar(&self, cx: &Context<Self>) -> AnyElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let prefix = self.tool.prefix();
        let syncing = self.syncing.is_some();
        let maven = self.tool == BuildToolKind::Maven;
        let reload_title = if maven {
            if syncing { "Stop Reloading Maven Projects" } else { "Reload All Maven Projects" }
        } else if syncing {
            "Stop Reloading Gradle Projects"
        } else {
            "Reload All Gradle Projects"
        };
        let run_title = if maven { "Run Maven Build" } else { "Run Gradle Task" };
        let execute_title = if maven { "Execute Maven Goal…" } else { "Execute Gradle Task…" };
        let mut bar = div()
            .id("build-toolbar")
            .flex_none()
            .h(px(row_height()))
            .flex()
            .items_center()
            .gap(px(spacing.half))
            .px(px(spacing.one))
            .border_b_1()
            .border_color(theme.hairline())
            .role(gpui_kit::gpui::accesskit::Role::Toolbar)
            .aria_label(tx.tx(if maven { "Maven actions" } else { "Gradle actions" }, &[]));
        bar = bar.child(self.toolbar_button(
            "reload",
            &tx.tx(reload_title, &[]),
            syncing,
            if syncing { Some(format!("{prefix}.cancelReload")) } else { None },
            format!("{prefix}.reload"),
        ));
        if maven {
            bar = bar.child(self.toolbar_button(
                "generate-sources",
                &tx.tx("Generate Sources and Update Folders For All Projects", &[]),
                false,
                None,
                format!("{prefix}.generateSources"),
            ));
            bar = bar.child(self.toolbar_button(
                "add",
                &tx.tx("Add Maven Projects", &[]),
                false,
                None,
                format!("{prefix}.addProjects"),
            ));
        } else {
            bar = bar.child(self.toolbar_button(
                "link",
                &tx.tx("Link Gradle Projects", &[]),
                false,
                None,
                format!("{prefix}.linkProjects"),
            ));
        }
        bar =
            bar.child(self.toolbar_button("run", &tx.tx(run_title, &[]), false, None, format!("{prefix}.executeTask")));
        bar = bar.child(self.toolbar_button(
            "run-anything",
            &tx.tx(execute_title, &[]),
            false,
            None,
            format!("{prefix}.executeTask"),
        ));
        bar = bar.child(self.toolbar_button(
            "offline",
            &tx.tx("Toggle Offline Mode", &[]),
            self.settings.offline,
            None,
            format!("{prefix}.toggleOffline"),
        ));
        bar = bar.child(self.toolbar_button(
            "analyze",
            &tx.tx("Analyze Dependencies…", &[]),
            false,
            None,
            format!("{prefix}.analyzeDependencies"),
        ));
        bar = bar.child(self.toolbar_button(
            "skip-tests",
            &tx.tx("Toggle 'Skip Tests' Mode", &[]),
            self.settings.skip_tests,
            None,
            format!("{prefix}.toggleSkipTests"),
        ));
        bar = bar.child(self.toolbar_button(
            "expand-all",
            &tx.tx("Expand All", &[]),
            false,
            None,
            format!("{prefix}.expandAll"),
        ));
        bar = bar.child(self.toolbar_button(
            "collapse-all",
            &tx.tx("Collapse All", &[]),
            false,
            None,
            format!("{prefix}.collapseAll"),
        ));
        if maven {
            bar = bar.child(self.toolbar_button(
                "settings",
                &tx.tx("Maven Settings…", &[]),
                false,
                None,
                format!("{prefix}.settings"),
            ));
        }
        bar.into_any_element()
    }

    /// One toolbar icon button: a click pushes the ShellAction the maven.*
    /// id chains to, so the button and any bound key run the same drain
    /// arm. No icon set in this slice: the label's first letter keeps the
    /// target honest until the icon port.
    fn toolbar_button(
        &self,
        id: &'static str,
        label: &str,
        pressed: bool,
        stop_action: Option<String>,
        run_action: String,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let glyph = label.chars().next().map(|c| c.to_string()).unwrap_or_default();
        let stop_action = stop_action.clone();
        div()
            .id(gpui_kit::gpui::ElementId::Name(format!("build-tool-{id}").into()))
            .role(gpui_kit::gpui::Role::Button)
            .tab_index(0)
            .aria_label(label.to_string())
            .flex()
            .items_center()
            .justify_center()
            .size(px(18.))
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .when(pressed, |el| el.bg(theme.palette.bg_tree_selected))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .child(
                Label::new(glyph)
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_tiny))
                    .text_color(if pressed { theme.accent() } else { theme.ink_secondary() }),
            )
            .on_click(move |_: &ClickEvent, _window, _cx: &mut App| {
                let action = stop_action.clone().unwrap_or_else(|| run_action.clone());
                crate::actions::push(crate::actions::ShellAction::BuildToolAction { id: action });
            })
    }

    /// Banner, Banner + BuildBanner (BuildToolView.tsx:253-296): the sync
    /// message and percent, the stale notice with Load Maven Changes, and
    /// the sync error with the Download JDK fix.
    fn banner(&self, cx: &Context<Self>) -> AnyElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        if let Some(sync) = &self.syncing {
            let pct = sync.fraction.map(|f| format!("{}%", (f * 100.0).round() as u32));
            return div()
                .id("build-sync-banner")
                .flex_none()
                .h(px(row_height()))
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .px(px(spacing.two))
                .border_b_1()
                .border_color(theme.hairline())
                .role(gpui_kit::gpui::accesskit::Role::Status)
                .child(Label::new(sync.message.clone()).text_color(theme.ink_secondary()))
                .when_some(pct, |el, pct| el.child(Label::new(pct).text_color(theme.ink_faint())))
                .into_any_element();
        }
        if let ModelState::Loaded(model) = &self.state {
            if model.stale {
                return div()
                    .id("build-stale-banner")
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
                            .text_color(theme.ink_secondary()),
                    )
                    .child(self.banner_button("maven.reload", tx.tx("Load Maven Changes", &[])))
                    .into_any_element();
            }
            if let Some(error) = &model.sync_error {
                return self.error_banner(error, tx, &theme, spacing);
            }
        }
        if let ModelState::GradleLoaded(models) = &self.state {
            for model in models {
                if model.stale {
                    return div()
                        .id("build-stale-banner")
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
                                .text_color(theme.ink_secondary()),
                        )
                        .child(self.banner_button("gradle.reload", tx.tx("Load Gradle Changes", &[])))
                        .into_any_element();
                }
            }
            for model in models {
                if let Some(error) = &model.sync_error {
                    return self.error_banner(error, tx, &theme, spacing);
                }
            }
        }
        div().into_any_element()
    }

    /// BuildBanner's sync-error row (BuildToolView.tsx:296+): the first
    /// line plus the Download JDK fix the error text asks for.
    fn error_banner(
        &self,
        error: &str,
        tx: &ide_gpui::platform::i18n::TextCatalogs,
        theme: &IslandsTheme,
        spacing: crate::theme::Spacing,
    ) -> AnyElement {
        let first = error.lines().next().unwrap_or_default().to_string();
        let needs_jdk = error.contains("JDK");
        div()
            .id("build-error-banner")
            .flex_none()
            .min_h(px(row_height()))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .border_b_1()
            .border_color(theme.hairline())
            .child(Label::new(first).text_color(theme.danger()))
            .when(needs_jdk, |el| el.child(self.banner_button("java.downloadJdk", tx.tx("Download JDK…", &[]))))
            .into_any_element()
    }

    fn banner_button(&self, action: &'static str, label: String) -> impl IntoElement {
        let theme = self.theme.clone();
        div()
            .id(gpui_kit::gpui::ElementId::Name(format!("build-banner-{action}").into()))
            .role(gpui_kit::gpui::Role::Button)
            .tab_index(0)
            .aria_label(label.clone())
            .px(px(IslandsTheme::SPACING.one))
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .child(
                Label::new(label)
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                    .text_color(theme.accent()),
            )
            .on_click(move |_: &ClickEvent, _window, _cx: &mut App| {
                crate::actions::push(crate::actions::ShellAction::BuildToolAction { id: action.to_string() });
            })
    }

    /// The row's context menu, contextMenu (BuildToolView.tsx:398-474):
    /// Run/Debug of a runnable node, Edit Configuration… of a saved one,
    /// the project node's tool rows, Copy Coordinates of a dependency.
    /// The selected row is what the menu acts on (the shell's single
    /// selection stands in for the TS multi-selection).
    fn build_context_menu(&mut self, idx: usize, mut menu: PopupMenu, cx: &mut Context<Self>) -> PopupMenu {
        let tx = i18n::text_catalogs(cx);
        let rows = self.rows();
        let Some(row) = rows.get(idx) else { return menu };
        let node = row.node.clone();
        let gradle = row.gradle.clone();
        let settings = self.settings.clone();
        let config = match (&gradle, &self.state) {
            (Some(gradle), ModelState::GradleLoaded(models)) => gradle.run_config(models, &settings),
            _ => match (&self.state, &node) {
                (ModelState::Loaded(model), node) => node.run_config(model, &settings),
                _ => None,
            },
        };
        let is_run_config = matches!(&gradle, Some(GradleNode::RunConfig { .. }));
        if let Some(config) = &config {
            menu = menu
                .item(PopupMenuItem::new(tx.tx("Run '{name}'", &[("name", &config.name)])).on_click({
                    let config = config.clone();
                    let weak = cx.entity().downgrade();
                    move |_, _, cx| {
                        weak.update(cx, |_, cx| {
                            cx.emit(BuildToolEvent::Launch { config: Box::new(config.clone()), debug: false })
                        })
                        .ok();
                    }
                }))
                .item(PopupMenuItem::new(tx.tx("Debug '{name}'", &[("name", &config.name)])).on_click({
                    let config = config.clone();
                    let weak = cx.entity().downgrade();
                    move |_, _, cx| {
                        weak.update(cx, |_, cx| {
                            cx.emit(BuildToolEvent::Launch { config: Box::new(config.clone()), debug: true })
                        })
                        .ok();
                    }
                }))
                .separator()
                .item(
                    // A saved configuration edits itself; a temporary one
                    // offers the same row (the TS routes Create Run
                    // Configuration…; the shell's edit dialog covers both).
                    PopupMenuItem::new(tx.tx("Edit Configuration…", &[])).on_click({
                        let id = config.id.clone();
                        let weak = cx.entity().downgrade();
                        move |_, _, cx| {
                            weak.update(cx, |_, cx| cx.emit(BuildToolEvent::EditConfig { id: id.clone() })).ok();
                        }
                    }),
                );
            let _ = is_run_config;
        }
        match &node {
            BuildNode::Project { project, .. } => {
                menu = menu
                    .item(self.menu_run_action(tx, "Unlink Maven Projects", "maven.unlinkProjects"))
                    .item({
                        let weak = cx.entity().downgrade();
                        let root = self.project_root.clone().unwrap_or_default();
                        // Open pom.xml resolves the pom like mavenPomAtPath:
                        // absolute when the model carries a project root.
                        let path = if project.project_root.is_some() {
                            std::path::PathBuf::from(&project.pom)
                        } else {
                            std::path::PathBuf::from(format!("{root}/{}", project.pom.trim_start_matches('/')))
                        };
                        PopupMenuItem::new(tx.tx("Open pom.xml", &[])).on_click(move |_, _, cx| {
                            weak.update(cx, |_, cx| cx.emit(BuildToolEvent::OpenFile { path: path.clone() })).ok();
                        })
                    })
                    .item(self.menu_run_action(tx, "Reload All Maven Projects", "maven.reload"))
                    .item(self.menu_run_action(tx, "Generate Sources and Update Folders", "maven.generateSources"))
                    .item({
                        let weak = cx.entity().downgrade();
                        let project = project.pom.clone();
                        PopupMenuItem::new(tx.tx("Execute Maven Goal…", &[])).on_click(move |_, _, cx| {
                            weak.update(cx, |_, cx| {
                                cx.emit(BuildToolEvent::ExecuteOpen { project: Some(project.clone()) })
                            })
                            .ok();
                        })
                    })
                    .item(self.menu_run_action(tx, "Analyze Dependencies…", "maven.analyzeDependencies"));
            }
            BuildNode::Dependencies { .. } => {
                menu = menu.item(self.menu_run_action(tx, "Analyze Dependencies…", "maven.analyzeDependencies"));
            }
            BuildNode::Dependency { dependency, .. } => {
                let coords = [
                    Some(dependency.group_id.clone()),
                    Some(dependency.artifact_id.clone()),
                    dependency.version.clone(),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(":");
                let weak = cx.entity().downgrade();
                menu = menu.item(PopupMenuItem::new(tx.tx("Copy Coordinates", &[])).on_click(move |_, _, cx| {
                    weak.update(cx, |_, cx| cx.emit(BuildToolEvent::CopyCoordinates { text: coords.clone() })).ok();
                }));
            }
            _ => {}
        }
        if let Some(GradleNode::Project { build, project, .. }) = &gradle {
            if let Some(file) = &project.build_file {
                let weak = cx.entity().downgrade();
                let root = self.project_root.clone().unwrap_or_default();
                let path = if file.starts_with('/') {
                    std::path::PathBuf::from(file)
                } else {
                    std::path::PathBuf::from(format!("{root}/{}", file.trim_start_matches('/')))
                };
                let file_name = file.rsplit('/').next().unwrap_or(file).to_string();
                let label = format!("Open {file_name}");
                menu = menu.item(PopupMenuItem::new(tx.tx(&label, &[])).on_click(move |_, _, cx| {
                    weak.update(cx, |_, cx| cx.emit(BuildToolEvent::OpenFile { path: path.clone() })).ok();
                }));
            }
            menu = menu
                .item(self.menu_run_action(tx, "Reload Gradle Project", "gradle.reload"))
                .item({
                    let weak = cx.entity().downgrade();
                    let project_key = gradle_project_key(build, project);
                    PopupMenuItem::new(tx.tx("Execute Gradle Task…", &[])).on_click(move |_, _, cx| {
                        weak.update(cx, |_, cx| {
                            cx.emit(BuildToolEvent::ExecuteOpen { project: Some(project_key.clone()) })
                        })
                        .ok();
                    })
                })
                .item(self.menu_run_action(tx, "Analyze Dependencies…", "gradle.analyzeDependencies"));
        }
        menu
    }

    /// One menu row that runs a registry action (the TS `{ kind: "action" }
    /// items: the id's drain arm decides what happens).
    fn menu_run_action(
        &self,
        tx: &ide_gpui::platform::i18n::TextCatalogs,
        label: &str,
        id: &'static str,
    ) -> PopupMenuItem {
        PopupMenuItem::new(tx.tx(label, &[])).on_click(move |_, _, _cx| {
            crate::actions::push(crate::actions::ShellAction::BuildToolAction { id: id.to_string() })
        })
    }

    fn body(&self, cx: &Context<Self>) -> AnyElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let row_h = row_height();
        match &self.state {
            ModelState::Loading => div()
                .id("build-loading")
                .flex_1()
                .py(px(spacing.two))
                .px(px(spacing.two))
                .child(Label::new(tx.tx("Loading…", &[])).text_size(px(typography.fs_ui)).text_color(theme.ink_muted()))
                .into_any_element(),
            ModelState::Failed(e) => div()
                .id("build-error")
                .flex_1()
                .py(px(spacing.two))
                .px(px(spacing.two))
                .child(Label::new(e.clone()).text_size(px(typography.fs_ui)).text_color(theme.danger()))
                .into_any_element(),
            ModelState::Empty => div()
                .id("build-empty")
                .flex_1()
                .py(px(spacing.two))
                .px(px(spacing.two))
                .child(
                    Label::new(tx.tx(
                        if self.tool == BuildToolKind::Maven { "No Maven projects" } else { "No Gradle projects" },
                        &[],
                    ))
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted()),
                )
                .into_any_element(),
            ModelState::Loaded(_) | ModelState::GradleLoaded(_) => {
                let rows = self.rows();
                let mut list = div()
                    .id("build-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col();
                for (idx, row) in rows.iter().enumerate() {
                    let selected = self.selected == Some(idx);
                    let detail = row_detail(&row.node, self.settings.skip_tests)
                        .or_else(|| gradle_row_detail(&row.gradle, self.settings.skip_tests));
                    let label = row.gradle.as_ref().map(GradleNode::label).unwrap_or_else(|| row.node.label());
                    let weak = cx.entity().downgrade();
                    let el = div()
                        .id(("build-row", idx))
                        .h(px(row_h))
                        .pl(px(spacing.two + 14.0 * row.depth as f32))
                        .pr(px(spacing.two))
                        .flex()
                        .items_center()
                        .gap(px(spacing.half))
                        .overflow_hidden()
                        .when(selected, |el| {
                            el.bg(theme.palette.bg_tree_selected).border_l_2().border_color(theme.accent())
                        })
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .on_click(cx.listener(move |window, _: &ClickEvent, _, cx| {
                            window.selected = Some(idx);
                            cx.notify();
                            window.activate_row(idx, cx);
                        }))
                        .context_menu(move |menu: PopupMenu, _window: &mut Window, cx: &mut Context<PopupMenu>| {
                            let mut menu = Some(menu);
                            let built = weak.update(cx, |window, cx| {
                                window.build_context_menu(idx, menu.take().expect("closure runs once"), cx)
                            });
                            built.unwrap_or_else(|_| menu.take().expect("closure runs once"))
                        })
                        .child(
                            Label::new(label)
                                .id(("build-row-label", idx))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(if selected { theme.accent() } else { theme.ink() }),
                        )
                        .when_some(detail, |el, detail| {
                            el.child(
                                Label::new(detail)
                                    .id(("build-row-detail", idx))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(theme.ink_faint()),
                            )
                        });
                    list = list.child(el);
                }
                list.into_any_element()
            }
        }
    }
}

/// The row detail, NodeRow (BuildToolView.tsx:316-328): dependency scope /
/// optional; the skip-tests strike-through marks the `test` phase.
fn row_detail(node: &BuildNode, skip_tests: bool) -> Option<String> {
    match node {
        BuildNode::Dependency { dependency, .. } => {
            let mut parts = Vec::new();
            if dependency.scope != "compile" {
                parts.push(dependency.scope.clone());
            }
            if dependency.optional {
                parts.push("optional".into());
            }
            (!parts.is_empty()).then(|| format!("({})", parts.join(", ")))
        }
        BuildNode::Phase { phase, .. } if skip_tests && phase == "test" => Some("(skipped)".into()),
        _ => None,
    }
}

/// NodeRow's gradle details (BuildToolView.tsx:316-328): the skip-tests
/// strike-through marker rides the row detail; task descriptions ride the
/// label's tooltip (not in this slice).
fn gradle_row_detail(gradle: &Option<GradleNode>, skip_tests: bool) -> Option<String> {
    match gradle {
        Some(GradleNode::Task { task, .. }) if skip_tests && task.name == "test" => Some("(skipped)".into()),
        _ => None,
    }
}

impl Render for BuildToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        div()
            .id("build-tool")
            .track_focus(&self.focus_handle)
            .key_context("BuildTool")
            .on_key_down(cx.listener(|window, event: &KeyDownEvent, window_handle, cx| {
                window.handle_key(event, window_handle, cx);
            }))
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("build-header")
                    .flex_none()
                    .h(px(row_height()))
                    .flex()
                    .items_center()
                    .px(px(IslandsTheme::SPACING.two))
                    .border_b_1()
                    .border_color(self.theme.hairline())
                    .child(
                        Label::new(tx.tx(
                            if self.tool == BuildToolKind::Maven { "Maven projects" } else { "Gradle projects" },
                            &[],
                        ))
                        .id("build-title")
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                        .text_color(self.theme.ink_secondary()),
                    )
                    .role(gpui_kit::gpui::accesskit::Role::Heading),
            )
            .child(self.toolbar(cx))
            .child(self.banner(cx))
            .child(self.body(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(pom: &str, artifact: &str) -> MavenProject {
        MavenProject {
            pom: pom.into(),
            dir: pom.strip_suffix("/pom.xml").unwrap_or("").to_string(),
            artifact_id: artifact.into(),
            display_name: artifact.into(),
            ..Default::default()
        }
    }

    fn model() -> MavenModel {
        let mut m = MavenModel::default();
        m.projects = vec![project("pom.xml", "greeter-app"), project("core/pom.xml", "greeter-core")];
        m
    }

    #[test]
    fn roots_skip_aggregated_projects() {
        let mut m = model();
        m.projects[1].aggregated = true;
        m.projects[0].modules = vec!["core/pom.xml".into()];
        let roots = maven_roots(&m);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].key(), "mvn:pom.xml");
        let kids = maven_children(&roots[0], &m, &[]).unwrap();
        let keys: Vec<&str> = kids.iter().map(BuildNode::key).collect();
        assert!(keys.contains(&"mvn:core/pom.xml"));
        assert!(keys.contains(&"mvn:pom.xml:lifecycle"));
    }

    #[test]
    fn section_order_is_lifecycle_plugins_dependencies_runs() {
        let mut m = model();
        m.projects[0].dependencies = vec![MavenDependency {
            group_id: "junit".into(),
            artifact_id: "junit".into(),
            scope: "test".into(),
            ..Default::default()
        }];
        let configs = vec![RunConfig {
            id: "maven:1".into(),
            name: "greeter [package]".into(),
            kind: "maven".into(),
            command: "mvn".into(),
            args: vec!["package".into()],
            cwd: Some(".".into()),
            env: Default::default(),
            detected: false,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        }];
        let root = &maven_roots(&m)[0];
        let kids = maven_children(root, &m, &configs).unwrap();
        let order: Vec<String> = kids
            .iter()
            .map(|k| match k {
                BuildNode::Lifecycle { .. } => "Lifecycle".into(),
                BuildNode::Plugins { .. } => "Plugins".into(),
                BuildNode::Dependencies { .. } => "Dependencies".into(),
                BuildNode::RunConfigs { .. } => "RunConfigs".into(),
                _ => "other".into(),
            })
            .collect();
        assert_eq!(order, ["Lifecycle", "Plugins", "Dependencies", "RunConfigs"]);
    }

    #[test]
    fn goal_config_carries_offline_and_skip_tests() {
        let m = model();
        let settings = BuildSettings { offline: true, skip_tests: true, ..Default::default() };
        let config = maven_goal_config(&m.projects[0], &["package".into()], &m, &settings);
        assert!(config.args.contains(&"-o".to_string()));
        assert!(config.args.contains(&"-DskipTests".to_string()));
        assert!(!config.is_test);
    }

    #[test]
    fn profile_key_scopes_by_project_root() {
        let a = MavenProfile { project_root: None, id: "dev".into(), active_by_default: false };
        let b = MavenProfile { project_root: Some("ws/member".into()), id: "dev".into(), active_by_default: false };
        assert_ne!(profile_key(&a), profile_key(&b));
    }

    #[test]
    fn expandable_keys_skip_dependency_leaves() {
        let mut m = model();
        m.projects[0].dependencies = vec![MavenDependency {
            group_id: "g".into(),
            artifact_id: "a".into(),
            scope: "compile".into(),
            children: vec![MavenDependency {
                group_id: "g".into(),
                artifact_id: "b".into(),
                scope: "compile".into(),
                ..Default::default()
            }],
            ..Default::default()
        }];
        let keys = expandable_keys(&m, &[]);
        let deps_key = "mvn:pom.xml:deps".to_string();
        assert!(keys.contains(&deps_key));
        assert!(keys.iter().all(|k| !k.starts_with("mvn:pom.xml:deps/g:a:")));
    }

    fn gradle_model() -> GradleModel {
        let mut build = GradleModel { dir: "".into(), command: "gradle".into(), ..Default::default() };
        build.projects = vec![
            GradleProject {
                path: ":".into(),
                name: "root".into(),
                dir: "".into(),
                build_file: Some("build.gradle".into()),
                ..Default::default()
            },
            GradleProject {
                path: ":app".into(),
                name: "app".into(),
                dir: "app".into(),
                tasks: vec![
                    GradleTask { name: "test".into(), group: "verification".into(), description: None },
                    GradleTask { name: "build".into(), group: "build".into(), description: None },
                ],
                ..Default::default()
            },
        ];
        build
    }

    #[test]
    fn gradle_roots_and_children_shape() {
        let build = gradle_model();
        let roots = gradle_roots(std::slice::from_ref(&build));
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].key(), format!("gradle:[\"{}\",\":\"]", build.dir));
        let kids = gradle_children(&roots[0], std::slice::from_ref(&build), &[], "").unwrap();
        // Tasks folder first, then the subproject; no run configs without
        // saved gradle runs.
        assert!(matches!(kids[0], GradleNode::Tasks { .. }));
        assert!(matches!(kids[1], GradleNode::Project { .. }));
    }

    #[test]
    fn gradle_task_groups_other_last() {
        let project = GradleProject {
            tasks: vec![
                GradleTask { name: "z".into(), group: "other".into(), description: None },
                GradleTask { name: "a".into(), group: "build".into(), description: None },
            ],
            ..Default::default()
        };
        let groups = gradle_task_groups(&project);
        let names: Vec<&str> = groups.iter().map(|(g, _)| g.as_str()).collect();
        assert_eq!(names, ["build", "other"]);
    }

    #[test]
    fn gradle_task_config_paths_and_toggles() {
        let build = gradle_model();
        let project = build.projects[1].clone();
        let settings = BuildSettings { offline: true, skip_tests: true, ..Default::default() };
        let config = gradle_task_config(&build, &project, &["test".into()], &settings);
        assert_eq!(
            config.args,
            [":app:test".to_string(), "--offline".to_string(), "-x".to_string(), "test".to_string()]
        );
        assert_eq!(config.name, "app [test]");
        assert!(!config.is_test);
    }

    #[test]
    fn gradle_run_config_resolves_task_node() {
        let build = gradle_model();
        let models = vec![build.clone()];
        let root = gradle_roots(&models).remove(0);
        let kids = gradle_children(&root, &models, &[], "").unwrap();
        let app =
            kids.iter().find(|k| matches!(k, GradleNode::Project { project, .. } if project.path == ":app")).unwrap();
        let tasks = gradle_children(app, &models, &[], "").unwrap().remove(0);
        let groups = gradle_children(&tasks, &models, &[], "").unwrap();
        let group = groups
            .iter()
            .find(|g| matches!(g, GradleNode::TaskGroup { group, .. } if group == "verification"))
            .unwrap();
        let task = gradle_children(group, &models, &[], "").unwrap().remove(0);
        let config = task.run_config(&models, &BuildSettings::default()).unwrap();
        assert_eq!(config.args, [":app:test".to_string()]);
        assert_eq!(config.name, "app [test]");
        assert!(config.is_test);
    }
}
