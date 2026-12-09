//! The Maven / Gradle build tool windows, the port of
//! `src/features/build-tools` (BuildToolView.tsx + model.ts): toolbar,
//! sync banner, and the projects tree. The window is generic over a
//! [`BuildToolKind`] so Gradle (W6-2) extends the same module; this lane
//! ships the Maven arm. The Gradle arm stays a declared gap.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_build::{BuildTool, MavenDependency, MavenModel, MavenPlugin, MavenProfile, MavenProject, SyncProgress};
use ide_core::{IdeEvent, RequestId};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_run::RunConfig;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Phases under "Lifecycle" (IDEA's default list, ide-build maven.rs LIFECYCLE).
pub const LIFECYCLE: &[&str] =
    &["clean", "validate", "compile", "test", "package", "verify", "install", "site", "deploy"];

/// Tree row height, the density token scale like structure/mod.rs.
fn row_height() -> f32 {
    26.0
}

/// Which build tool the window shows. The shared architecture comes from
/// BuildToolView.tsx's `tool` prop; the Gradle arm is W6-2's lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildToolKind {
    Maven,
}

impl BuildToolKind {
    /// The reference tool-window ids (build-tools/index.ts registerToolWindow
    /// "maven" / "gradle").
    pub fn id(self) -> &'static str {
        match self {
            Self::Maven => "maven",
        }
    }

    /// The registry family prefix its actions live under (`maven.*`).
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Maven => "maven",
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

/// The window's flattened visible rows (all nodes under the expansion set).
#[derive(Clone, Debug, PartialEq)]
pub struct BuildRow {
    pub node: BuildNode,
    pub depth: usize,
}

fn flatten(model: &MavenModel, configs: &[RunConfig], expanded: &std::collections::BTreeSet<String>) -> Vec<BuildRow> {
    fn walk(
        nodes: &[BuildNode],
        depth: usize,
        model: &MavenModel,
        configs: &[RunConfig],
        expanded: &std::collections::BTreeSet<String>,
        out: &mut Vec<BuildRow>,
    ) {
        for node in nodes {
            out.push(BuildRow { node: node.clone(), depth });
            if let Some(kids) = expanded.contains(node.key()).then(|| maven_children(node, model, configs)).flatten() {
                walk(&kids, depth + 1, model, configs, expanded, out);
            }
        }
    }
    let mut rows = Vec::new();
    walk(&maven_roots(model), 0, model, configs, expanded, &mut rows);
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
    /// Open a file in the editor (Open pom.xml).
    OpenFile { path: PathBuf },
    /// Copy Coordinates of a dependency.
    CopyCoordinates { text: String },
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
    /// No pom detected: the honest empty state.
    Empty,
    Loaded(MavenModel),
}

/// The Maven tool window (BuildToolView tool="maven").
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
}

impl EventEmitter<BuildToolEvent> for BuildToolWindow {}

/// The per-root settings file, the TS localStorage key's file twin
/// ("openidea.buildTools:<root>"): `.openidea/` keeps it inside the project.
fn settings_file(root: &std::path::Path) -> PathBuf {
    root.join(".openidea").join("build-tools.json")
}

/// The on-disk settings shape (the TS localStorage JSON, Maven arm only).
#[derive(serde::Serialize, serde::Deserialize)]
struct BuildSettingsFile {
    maven: BuildSettings,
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

    /// Whether a Maven model exists at all (the build.maven context gate).
    pub fn has_projects(&self) -> bool {
        matches!(self.state, ModelState::Loaded(_))
    }

    pub fn settings(&self) -> &BuildSettings {
        &self.settings
    }

    /// Reload of the model and configs (loadModel, store.ts): build_model
    /// and run configs on the host runtime; the file settings load first.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.state = ModelState::Loading;
        cx.notify();
        let host = ipc::host(cx);
        let settings_file = self
            ._settings_file
            .clone()
            .or_else(|| host.project(WindowRegistry::MAIN).ok().map(|p| settings_file(&p.root)));
        self._settings_file = settings_file.clone();
        if let Some(file) = &settings_file
            && let Ok(text) = std::fs::read_to_string(file)
            && let Ok(saved) = serde_json::from_str::<BuildSettingsFile>(&text)
        {
            self.settings = saved.maven;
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
                    Ok(model) => match model.maven {
                        None => window.state = ModelState::Empty,
                        Some(maven) => {
                            if !window.expanded_touched {
                                window.expanded = initial_expanded(&maven, &window.configs);
                            }
                            window.state = ModelState::Loaded(maven);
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

    /// maven.reload / the banner's Load Maven Changes button: build_sync on
    /// the host runtime with the progress channel feeding the banner, the
    /// refreshed model folding back (syncTool, store.ts:713).
    pub fn sync(&mut self, cx: &mut Context<Self>) {
        if self.syncing.is_some() || !matches!(self.state, ModelState::Loaded(_)) {
            return;
        }
        let host = ipc::host(cx);
        let request = ipc::next_request_id();
        let runtime = host.runtime.clone();
        let stream = ipc::Stream::new(cx, request);
        let progress_state =
            Arc::new(std::sync::Mutex::new(Syncing { message: "Reload Maven Projects".into(), fraction: None }));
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
        self.syncing = Some(Syncing { message: "Reload Maven Projects".into(), fraction: None });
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
                        BuildTool::Maven,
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
                if let Ok(model) = &result
                    && let Some(maven) = &model.maven
                {
                    window.state = ModelState::Loaded(maven.clone());
                }
                if let Err(e) = result {
                    tracing::warn!("Maven sync failed: {e}");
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
            let saved = BuildSettingsFile { maven: self.settings.clone() };
            let _ = std::fs::write(file, serde_json::to_string(&saved).unwrap_or_default());
        }
    }

    /// maven.expandAll / maven.collapseAll.
    pub fn expand_all(&mut self, cx: &mut Context<Self>) {
        if let ModelState::Loaded(model) = &self.state {
            let model = model.clone();
            let configs = self.configs.clone();
            self.expanded = expandable_keys(&model, &configs);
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
        match &self.state {
            ModelState::Loaded(model) => flatten(model, &self.configs, &self.expanded),
            _ => Vec::new(),
        }
    }

    /// The selected row's node, for the shell's context menu.
    pub fn selected_node(&self) -> Option<BuildNode> {
        let rows = self.rows();
        rows.get(self.selected?).map(|r| r.node.clone())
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
            .aria_label(tx.tx("Maven actions", &[]));
        let reload_title = if syncing { "Stop Reloading Maven Projects" } else { "Reload All Maven Projects" };
        bar = bar.child(self.toolbar_button(
            "reload",
            &tx.tx(reload_title, &[]),
            syncing,
            if syncing { Some(format!("{prefix}.cancelReload")) } else { None },
            format!("{prefix}.reload"),
        ));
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
        bar = bar.child(self.toolbar_button(
            "run",
            &tx.tx("Run Maven Build", &[]),
            false,
            None,
            format!("{prefix}.executeGoal"),
        ));
        bar = bar.child(self.toolbar_button(
            "run-anything",
            &tx.tx("Execute Maven Goal…", &[]),
            false,
            None,
            format!("{prefix}.executeGoal"),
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
        bar = bar.child(self.toolbar_button(
            "settings",
            &tx.tx("Maven Settings…", &[]),
            false,
            None,
            format!("{prefix}.settings"),
        ));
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
                let first = error.lines().next().unwrap_or_default().to_string();
                let needs_jdk = error.contains("JDK");
                return div()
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
                    .into_any_element();
            }
        }
        div().into_any_element()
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
                    Label::new(tx.tx("No Maven projects", &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element(),
            ModelState::Loaded(_) => {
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
                    let detail = row_detail(&row.node, self.settings.skip_tests);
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
                        .child(
                            Label::new(row.node.label())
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
                        Label::new(tx.tx("Maven projects", &[]))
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
}
