//! The Services tool window (services.tsx + run/services.tsx, IDEA's Run
//! Dashboard slice): run configurations grouped by kind, one group root per
//! kind, with Run All / Restart All / Stop All over a group and Run / Stop
//! per configuration. The pane rides the Run tool window's session model
//! (an `Entity<RunPane>`): a start opens its tab there, the Services tree
//! only reads the live state back. Deferred per the reference's richer
//! surface: folders, per-service debug sessions, HTTP port details and the
//! Open in Browser target (`RunInfo` carries no http port), the detail
//! pane's console (the Run window owns it), reorder and hidden-config
//! persistence.

use super::pane::RunPane;
use super::session::RunState;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_docker::DockerSnapshot;
use ide_gpui::platform::i18n;
use ide_run::RunConfig;
use std::collections::BTreeMap;
use std::collections::BTreeSet;

/// services.tsx:68 `TYPE_PREFIX`, a kind group's key.
pub const TYPE_PREFIX: &str = "run:type:";
/// services.tsx:68 `CONFIG_PREFIX`, a configuration's key.
pub const CONFIG_PREFIX: &str = "run:config:";
/// services.tsx:95 `DOCKER_PROVIDER_KINDS`: Docker run kinds whose
/// containers show under the Docker provider, so their run groups stay
/// out of the run side of the tree.
pub const DOCKER_PROVIDER_KINDS: [&str; 3] = ["docker-compose", "docker-dockerfile", "docker-image"];

/// configs.ts:118 `kindLabel` over the shell's registered types: the
/// registered label, else the known table, else title case.
pub fn kind_label(kind: &str) -> String {
    super::config_types::kind_label(kind)
}

/// One tree node (ServiceTreeItem, services.tsx:30): the key the actions
/// take, the label, and the grey detail (a running count or the state).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceItem {
    pub key: String,
    pub label: String,
    /// `{count} running` on a group, the config's state on a leaf.
    pub detail: Option<String>,
    /// A configuration node: its config id (services.tsx `run:config:`).
    pub config_id: Option<String>,
    pub children: Vec<ServiceItem>,
}

impl ServiceItem {
    fn group(kind: &str, detail: Option<String>, children: Vec<ServiceItem>) -> Self {
        Self { key: format!("{TYPE_PREFIX}{kind}"), label: kind_label(kind), detail, config_id: None, children }
    }

    fn config(config: &RunConfig, detail: Option<String>) -> Self {
        Self {
            key: format!("{CONFIG_PREFIX}{}", config.id),
            label: config.name.clone(),
            detail,
            config_id: Some(config.id.clone()),
            children: Vec::new(),
        }
    }
}

/// services.tsx:303 `sessionStatus`: the state's word, `Failed (exit n)`
/// carrying the code.
pub fn session_status(state: &RunState) -> Option<String> {
    match state {
        RunState::Starting => Some("Starting".to_string()),
        RunState::Running => Some("Running".to_string()),
        RunState::Exited { code: None } => Some("Stopped".to_string()),
        RunState::Exited { code: Some(code) } => Some(format!("Failed (exit {code})")),
        RunState::Failed(_) => Some("Failed".to_string()),
    }
}

/// services.tsx:429-439 `runServiceItems`: the kinds of `configs` grouped,
/// each group's children its configurations (kind order stable, configs in
/// their list order), `live` the per-config live state map and `t` the
/// catalog translator for `{count} running`.
///
/// The catalog translator the Services surfaces take (results.rs's `Tx`).
pub type Tx<'a> = &'a dyn Fn(&str, &[(&str, &str)]) -> String;

pub fn run_service_items(configs: &[RunConfig], live: &BTreeMap<String, RunState>, t: Tx) -> Vec<ServiceItem> {
    let mut kinds: Vec<String> = Vec::new();
    for config in configs {
        if !kinds.contains(&config.kind) && !DOCKER_PROVIDER_KINDS.contains(&config.kind.as_str()) {
            kinds.push(config.kind.clone());
        }
    }
    kinds
        .into_iter()
        .map(|kind| {
            let entries: Vec<&RunConfig> = configs.iter().filter(|c| c.kind == kind).collect();
            let running = entries.iter().filter(|c| live.get(&c.id).is_some_and(RunState::is_live)).count();
            let detail = (running > 0).then(|| t("{count} running", &[("count", &running.to_string())]));
            let children =
                entries.iter().map(|c| ServiceItem::config(c, live.get(&c.id).and_then(session_status))).collect();
            ServiceItem::group(&kind, detail, children)
        })
        .collect()
}

/// services.tsx:91 `expandableKeys`: the keys of every node with children
/// (Expand All's target set).
pub fn expandable_keys(items: &[ServiceItem]) -> Vec<String> {
    items.iter().filter(|i| !i.children.is_empty()).map(|i| i.key.clone()).collect()
}

/// runningServiceCount (services.tsx:289): how many listed services run,
/// `None` at zero like the TS `count || null`.
pub fn running_service_count(items: &[ServiceItem], live: &BTreeMap<String, RunState>) -> Option<usize> {
    let mut running = BTreeSet::new();
    for item in items {
        for child in &item.children {
            if child.config_id.as_ref().is_some_and(|id| live.get(id).is_some_and(RunState::is_live)) {
                running.insert(child.config_id.clone());
            }
        }
    }
    (!running.is_empty()).then_some(running.len())
}

/// What the Services pane tells the shell about (the drain's targets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServicesPaneEvent {
    /// The running count changed (the stripe badge re-reads it).
    RunningCountChanged,
}

impl EventEmitter<ServicesPaneEvent> for ServicesPane {}

/// The Services tool window pane: the tree over the run configs and their
/// live states, Run All / Restart All / Stop All on the selected group.
pub struct ServicesPane {
    theme: IslandsTheme,
    /// The Run tool window the starts and stops go through (a run's console
    /// lives there, services.tsx `show: false` on startRun).
    run: Entity<RunPane>,
    configs: Vec<RunConfig>,
    /// The Docker provider's roots (docker.tsx `dockerItems`): the saved
    /// connections and their latest snapshots, one root per connection.
    docker_connections: Vec<ide_docker::DockerConnection>,
    docker_snapshots: BTreeMap<String, DockerSnapshot>,
    /// model.ts:7 `DockerFilters` (docker.toggleStoppedContainers /
    /// docker.toggleUntaggedImages flip these).
    docker_filters: super::docker::DockerFilters,
    selected: Option<String>,
    expanded: BTreeSet<String>,
    focus_handle: FocusHandle,
    run_focus_handle: FocusHandle,
    restart_focus_handle: FocusHandle,
    stop_focus_handle: FocusHandle,
    docker_refresh: Option<gpui_kit::Task<()>>,
}

impl ServicesPane {
    pub fn new(run: Entity<RunPane>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let run_focus_handle = tabbable(cx);
        let restart_focus_handle = tabbable(cx);
        let stop_focus_handle = tabbable(cx);
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            run,
            configs: Vec::new(),
            docker_connections: Vec::new(),
            docker_snapshots: BTreeMap::new(),
            docker_filters: super::docker::DockerFilters::default(),
            selected: None,
            expanded: BTreeSet::new(),
            focus_handle,
            run_focus_handle,
            restart_focus_handle,
            stop_focus_handle,
            docker_refresh: None,
        }
    }

    /// The shell hands the detected configs over (the run pane's list,
    /// `useRoots` reading useRun's configs).
    pub fn set_configs(&mut self, configs: Vec<RunConfig>, cx: &mut Context<Self>) {
        self.expanded.retain(|key| configs.iter().any(|c| format!("{TYPE_PREFIX}{}", c.kind) == *key));
        self.configs = configs;
        cx.notify();
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// The live state per config id, off the run pane's session tabs.
    fn live(&self, cx: &App) -> BTreeMap<String, RunState> {
        self.run.read(cx).config_states()
    }

    /// The tree rows (runServiceItems over the pane's state) plus the
    /// Docker provider's roots (docker.tsx `dockerItems`, the provider
    /// order after the run configurations).
    fn items(&self, cx: &App) -> Vec<ServiceItem> {
        let live = self.live(cx);
        let t = |key: &str, params: &[(&str, &str)]| i18n::text_catalogs(cx).tx(key, params);
        let mut items = run_service_items(&self.configs, &live, &t);
        for connection in &self.docker_connections {
            items.extend(super::docker::docker_items(
                &connection.id,
                &connection.name,
                self.docker_snapshots.get(&connection.id),
                &self.docker_filters,
                &|key, params| t(key, params),
            ));
        }
        items
    }

    /// Loads the saved Docker connections and each one's snapshot
    /// (docker.tsx `watch`'s refresh; the settings arrive through
    /// `docker_settings`, ops/docker.rs:335). Re-entrant: a running refresh
    /// is not restarted.
    pub fn refresh_docker(&mut self, cx: &mut Context<Self>) {
        if self.docker_refresh.is_some() {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let inner = host.clone();
        let task = cx.spawn(async move |this, cx| {
            // On the host runtime: the settings read and each snapshot hit the
            // docker CLI, never the UI loop.
            let result = runtime
                .spawn(async move {
                    let Ok(settings) = ide_host::ops::docker::docker_settings(&inner).await else { return None };
                    let live: Vec<&ide_docker::DockerConnection> =
                        settings.connections.iter().filter(|c| !c.disconnected).collect();
                    let mut out = BTreeMap::new();
                    for connection in &live {
                        if let Ok(snap) =
                            ide_host::ops::docker::docker_snapshot(&inner, connection.endpoint.clone()).await
                        {
                            out.insert(connection.id.clone(), snap);
                        }
                    }
                    Some((settings.connections, out))
                })
                .await;
            let Some(Some((connections, snapshots))) = result.ok() else { return };
            let _ = this.update(cx, |pane, cx| {
                pane.docker_connections = connections.iter().filter(|c| !c.disconnected).cloned().collect();
                pane.docker_snapshots = snapshots;
                pane.docker_refresh = None;
                cx.notify();
            });
        });
        self.docker_refresh = Some(task);
    }

    /// The stripe badge (useServicesBadge): the listed running count.
    pub fn running_count(&self, cx: &App) -> Option<usize> {
        running_service_count(&self.items(cx), &self.live(cx))
    }

    /// The selected group's kind, if a group node is selected.
    fn selected_kind(&self) -> Option<String> {
        self.selected.as_ref().and_then(|key| key.strip_prefix(TYPE_PREFIX).map(str::to_string))
    }

    /// The selected config's id, if a configuration node is selected.
    fn selected_config(&self) -> Option<String> {
        self.selected.as_ref().and_then(|key| key.strip_prefix(CONFIG_PREFIX).map(str::to_string))
    }

    /// The kind a drain's target acts on: the selected group's, else the
    /// selected configuration's, else the only kind when one exists.
    pub fn target_kind(&self) -> Option<String> {
        self.selected_kind()
            .or_else(|| {
                let id = self.selected_config()?;
                self.configs.iter().find(|c| c.id == id).map(|c| c.kind.clone())
            })
            .or_else(|| {
                (!self.configs.is_empty()
                    && self.configs.iter().map(|c| c.kind.clone()).collect::<BTreeSet<_>>().len() == 1)
                    .then(|| self.configs[0].kind.clone())
            })
    }

    /// The group's configuration ids (`groupConfigs`, services.tsx:520).
    fn group_configs(&self, kind: &str) -> Vec<RunConfig> {
        self.configs.iter().filter(|c| c.kind == kind).cloned().collect()
    }

    /// Run All on the target group (startAll, services.tsx:571): every
    /// config that is not already live.
    pub fn run_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.target_kind() else { return };
        let live = self.live(cx);
        let entries: Vec<RunConfig> =
            self.group_configs(&kind).into_iter().filter(|c| !live.get(&c.id).is_some_and(|s| s.is_live())).collect();
        self.start_entries(entries, window, cx);
    }

    /// Restart All (startAll's restart branch, services.tsx:574): stop the
    /// live ones, then start every config.
    pub fn restart_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.target_kind() else { return };
        let live = self.live(cx);
        for config in self.group_configs(&kind) {
            if live.get(&config.id).is_some_and(|s| s.is_live()) {
                self.run.update(cx, |run, cx| run.stop_config_id(&config.id, cx));
            }
        }
        self.start_entries(self.group_configs(&kind), window, cx);
    }

    /// Stop All (stopServiceSessions, services.tsx:636): the group's live
    /// configurations stop; a selected configuration stops alone.
    pub fn stop_all(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_config() {
            self.run.update(cx, |run, cx| run.stop_config_id(&id, cx));
            return;
        }
        let Some(kind) = self.target_kind() else { return };
        let live = self.live(cx);
        for config in self.group_configs(&kind) {
            if live.get(&config.id).is_some_and(|s| s.is_live()) {
                self.run.update(cx, |run, cx| run.stop_config_id(&config.id, cx));
            }
        }
    }

    /// Run / Rerun on the selected configuration (services.tsx:502 `run`).
    pub fn run_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected_config() else { return };
        self.run.update(cx, |run, cx| run.start_config_id(&id, window, cx));
    }

    /// Remove from Services on the selected configuration
    /// (run.services.hideConfig): the config leaves the tree at once, even
    /// while it runs (its console stays in the Run window).
    pub fn hide_selected(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected_config() else { return };
        self.configs.retain(|c| c.id != id);
        self.selected = None;
        cx.notify();
    }

    /// Add Service on the selected group (run.services.addType over
    /// pickForKind): every config of the kind not yet listed joins.
    pub fn add_selected_type(&mut self, configs: &[RunConfig], cx: &mut Context<Self>) {
        let Some(kind) = self.target_kind() else { return };
        let missing: Vec<RunConfig> = configs
            .iter()
            .filter(|c| c.kind == kind && !self.configs.iter().any(|known| known.id == c.id))
            .cloned()
            .collect();
        for config in missing {
            self.configs.push(config);
        }
        cx.notify();
    }

    /// Expand All / Collapse All (HeaderActions' pair).
    pub fn expand_all(&mut self, cx: &mut Context<Self>) {
        let keys = expandable_keys(&self.items(cx));
        self.expanded.extend(keys);
        cx.notify();
    }

    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.expanded.clear();
        cx.notify();
    }

    fn start_entries(&mut self, entries: Vec<RunConfig>, window: &mut Window, cx: &mut Context<Self>) {
        for config in entries {
            let id = config.id.clone();
            self.run.update(cx, |run, cx| run.start_config_id(&id, window, cx));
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

    fn select(&mut self, key: &str, cx: &mut Context<Self>) {
        self.selected = Some(key.to_string());
        cx.notify();
    }

    /// Runs a container operation on the selected Docker container
    /// (docker.tsx `actions`'s start/stop/restart over
    /// `docker_container_op`, ops/docker.rs:91); the op runs on the host
    /// runtime and the snapshot refreshes after it.
    pub fn container_op(&mut self, op: ide_docker::ContainerOp, cx: &mut Context<Self>) {
        let Some(key) = self.selected.clone() else { return };
        let Some((conn, container)) = super::docker::container_of_key(&self.docker_snapshots, &key) else { return };
        let Some(connection) = self.docker_connections.iter().find(|c| c.id == conn).cloned() else { return };
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let inner = host.clone();
        let id = container.id.clone();
        let endpoint = connection.endpoint.clone();
        let _task = cx.spawn(async move |this, cx| {
            let _ = runtime
                .spawn(async move {
                    let _ = ide_host::ops::docker::docker_container_op(&inner, endpoint, vec![id], op).await;
                })
                .await;
            let _ = this.update(cx, |pane, cx| pane.refresh_docker(cx));
        });
    }

    /// Whether the selected Docker row is a running container (the
    /// toolbar's Stop enable over `isRunning`, model.ts:70).
    pub fn selected_container_running(&self) -> bool {
        let Some(key) = self.selected.as_deref() else { return false };
        let Some((_, local)) = super::docker::parse_tree_key(key) else { return false };
        let Some(id) = local.strip_prefix("container:") else { return false };
        self.docker_snapshots
            .values()
            .flat_map(|s| s.containers.iter())
            .any(|c| c.id == id && super::docker::is_running(c))
    }

    /// The connection's endpoint (`endpointOf`, store.ts): None when the
    /// connection id is unknown.
    pub fn docker_endpoint_of(&self, conn: &str) -> Option<ide_docker::DockerEndpoint> {
        self.docker_connections.iter().find(|c| c.id == conn).map(|c| c.endpoint.clone())
    }

    /// The connection's latest snapshot (`connectionState(id).snapshot`):
    /// the docker executable and global args the exec line builds from.
    pub fn docker_snapshot_of(&self, conn: &str) -> Option<DockerSnapshot> {
        self.docker_snapshots.get(conn).cloned()
    }

    /// Whether the connection's container reports running (the log pane's
    /// live flag, logEditor.tsx:131), true when unknown so the stream tries.
    pub fn docker_container_running(&self, conn: &str, id: &str) -> bool {
        self.docker_snapshots
            .get(conn)
            .and_then(|s| s.containers.iter().find(|c| c.id == id))
            .map(super::docker::is_running)
            .unwrap_or(true)
    }

    /// docker.toggleStoppedContainers (index.ts:322): flips the stopped
    /// filter (setDockerFilters).
    pub fn toggle_stopped_containers(&mut self, cx: &mut Context<Self>) {
        self.docker_filters.show_stopped_containers = !self.docker_filters.show_stopped_containers;
        cx.notify();
    }

    /// docker.toggleUntaggedImages (index.ts:331): flips the untagged
    /// filter.
    pub fn toggle_untagged_images(&mut self, cx: &mut Context<Self>) {
        self.docker_filters.show_untagged_images = !self.docker_filters.show_untagged_images;
        cx.notify();
    }

    /// docker.refresh (index.ts:181): all connections re-read. A running
    /// refresh is dropped first so the re-read always restarts.
    pub fn docker_refresh_now(&mut self, cx: &mut Context<Self>) {
        self.docker_refresh = None;
        self.refresh_docker(cx);
    }

    /// The connection id and name the selection sits on
    /// (`currentConnection`, store.ts: the selected row's connection).
    pub fn current_connection(&self) -> Option<(String, String)> {
        let (conn, _) = super::docker::parse_tree_key(self.selected.as_deref()?)?;
        self.docker_connections.iter().find(|c| c.id == conn).map(|c| (c.id.clone(), c.name.clone()))
    }

    /// The endpoint the selected Docker row's connection uses.
    fn endpoint_of_selected(&self) -> Option<ide_docker::DockerEndpoint> {
        super::docker::parse_tree_key(self.selected.as_deref()?).and_then(|(conn, _)| self.docker_endpoint_of(&conn))
    }

    /// Runs a Compose op on the selected project (ops.ts `composeAction`:
    /// start/stop/restart/down through `docker_compose_op`, the files and
    /// working dir off the first container's labels). The op's output
    /// stream is dropped: the port has no Services task surface.
    pub fn compose_op(&mut self, op: ide_docker::ComposeOp, cx: &mut Context<Self>) {
        let Some(key) = self.selected.clone() else { return };
        let Some((conn, containers)) =
            super::docker::compose_of_key(&self.docker_snapshots, &key).map(|(conn, _, containers)| (conn, containers))
        else {
            return;
        };
        let Some(endpoint) = self.docker_endpoint_of(&conn) else { return };
        let (files, working_dir) = match containers.first() {
            Some(c) => (c.compose_files.clone(), c.compose_working_dir.clone()),
            None => (Vec::new(), None),
        };
        let project = key.rsplit(':').next().unwrap_or_default().to_string();
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let inner = host.clone();
        let request = ide_gpui::platform::ipc::next_request_id();
        let channel = ide_host::ops::Channel::new(|_line: String| {});
        let _task = cx.spawn(async move |this, cx| {
            let _ = runtime
                .spawn(async move {
                    let _ = ide_host::ops::docker::docker_compose_op(
                        &inner,
                        request,
                        endpoint,
                        project,
                        files,
                        working_dir,
                        op,
                        channel,
                    )
                    .await;
                })
                .await;
            let _ = this.update(cx, |pane, cx| pane.refresh_docker(cx));
        });
    }

    /// docker.remove's op body (ops.ts `removeObjects` over
    /// `docker_remove`): the object, its id and whether the confirm's
    /// force checkbox was checked. The snapshot refreshes after it.
    pub fn docker_remove(
        &mut self,
        object: ide_docker::DockerObject,
        ids: Vec<String>,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(endpoint) = self.endpoint_of_selected() else { return };
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let inner = host.clone();
        let _task = cx.spawn(async move |this, cx| {
            let _ = runtime
                .spawn(async move {
                    let _ = ide_host::ops::docker::docker_remove(&inner, endpoint, object, ids, force).await;
                })
                .await;
            let _ = this.update(cx, |pane, cx| pane.refresh_docker(cx));
        });
    }

    /// docker.pullImage's op body (ops.ts `pullImage` over `docker_pull`,
    /// on `currentConnection`): the output stream is dropped, the
    /// snapshot refreshes when the pull ends.
    pub fn docker_pull(&mut self, reference: String, cx: &mut Context<Self>) {
        let Some((conn, _)) = self.current_connection() else { return };
        let Some(endpoint) = self.docker_endpoint_of(&conn) else { return };
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let inner = host.clone();
        let request = ide_gpui::platform::ipc::next_request_id();
        let channel = ide_host::ops::Channel::new(|_line: String| {});
        let _task = cx.spawn(async move |this, cx| {
            let _ = runtime
                .spawn(async move {
                    let _ = ide_host::ops::docker::docker_pull(&inner, request, endpoint, reference, channel).await;
                })
                .await;
            let _ = this.update(cx, |pane, cx| pane.refresh_docker(cx));
        });
    }

    /// docker.pushImage's op body (ops.ts `pushImage` over `docker_push`):
    /// `source` tagged as `target` when they differ; the output stream is
    /// dropped, the snapshot refreshes when the push ends.
    pub fn docker_push(&mut self, source: String, target: String, cx: &mut Context<Self>) {
        let Some((conn, _)) = self.current_connection() else { return };
        let Some(endpoint) = self.docker_endpoint_of(&conn) else { return };
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let inner = host.clone();
        let request = ide_gpui::platform::ipc::next_request_id();
        let channel = ide_host::ops::Channel::new(|_line: String| {});
        let _task = cx.spawn(async move |this, cx| {
            let _ = runtime
                .spawn(async move {
                    let _ =
                        ide_host::ops::docker::docker_push(&inner, request, endpoint, source, target, channel).await;
                })
                .await;
            let _ = this.update(cx, |pane, cx| pane.refresh_docker(cx));
        });
    }

    /// docker.prune's op body (ops.ts `prune` over `docker_prune`): the
    /// target the confirm was for, the output stream dropped.
    pub fn docker_prune(&mut self, target: ide_docker::PruneTarget, cx: &mut Context<Self>) {
        let Some(endpoint) = self.endpoint_of_selected() else { return };
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let inner = host.clone();
        let request = ide_gpui::platform::ipc::next_request_id();
        let channel = ide_host::ops::Channel::new(|_line: String| {});
        let _task = cx.spawn(async move |this, cx| {
            let _ = runtime
                .spawn(async move {
                    let _ = ide_host::ops::docker::docker_prune(&inner, request, endpoint, target, channel).await;
                })
                .await;
            let _ = this.update(cx, |pane, cx| pane.refresh_docker(cx));
        });
    }

    /// The selected Docker node's Compose target (ops.ts's `DockerTarget`
    /// compose arm): its label and containers.
    pub fn selected_compose(&self) -> Option<(String, Vec<ide_docker::DockerContainer>)> {
        let key = self.selected.as_deref()?;
        let (_, label, containers) = super::docker::compose_of_key(&self.docker_snapshots, key)?;
        Some((label, containers))
    }

    /// The selected Docker node's containers (ops.ts `canStart`/`canStop`/
    /// `canRestart` over `nodeContainers`): a container node acts alone,
    /// a Compose project on all its containers.
    pub fn selected_containers(&self) -> Option<Vec<ide_docker::DockerContainer>> {
        let key = self.selected.as_deref()?;
        if let Some((_, c)) = super::docker::container_of_key(&self.docker_snapshots, key) {
            return Some(vec![c.clone()]);
        }
        if let Some((_, _, containers)) = super::docker::compose_of_key(&self.docker_snapshots, key) {
            return Some(containers.to_vec());
        }
        None
    }

    /// The selected Docker node's image (ops.ts `remove`'s image arm).
    pub fn selected_image(&self) -> Option<(String, ide_docker::DockerImage)> {
        let key = self.selected.as_deref()?;
        let (conn, image) = super::docker::image_of_key(&self.docker_snapshots, key)?;
        self.docker_endpoint_of(&conn)?;
        Some((conn, image.clone()))
    }

    /// The selected Docker node's volume (ops.ts `remove`'s volume arm).
    pub fn selected_volume(&self) -> Option<(String, ide_docker::DockerVolume)> {
        let key = self.selected.as_deref()?;
        let (conn, volume) = super::docker::volume_of_key(&self.docker_snapshots, key)?;
        self.docker_endpoint_of(&conn)?;
        Some((conn, volume.clone()))
    }

    /// The selected Docker node's network (ops.ts `remove`'s network arm).
    pub fn selected_network(&self) -> Option<(String, ide_docker::DockerNetwork)> {
        let key = self.selected.as_deref()?;
        let (conn, network) = super::docker::network_of_key(&self.docker_snapshots, key)?;
        self.docker_endpoint_of(&conn)?;
        Some((conn, network.clone()))
    }
}

fn tabbable(cx: &mut App) -> FocusHandle {
    cx.focus_handle()
}

impl ServicesPane {
    /// The toolbar row (ServicesHeaderActions, ServicesHost.tsx): the
    /// group trio over the selection.
    fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS;
        let spacing = IslandsTheme::SPACING;
        let t = i18n::text_catalogs(cx);
        let kind = self.target_kind();
        let live = self.live(cx);
        let can_run = kind
            .as_ref()
            .is_some_and(|k| self.group_configs(k).iter().any(|c| !live.get(&c.id).is_some_and(|s| s.is_live())));
        let can_stop = kind
            .as_ref()
            .is_some_and(|k| self.group_configs(k).iter().any(|c| live.get(&c.id).is_some_and(|s| s.is_live())))
            || self.selected_config().is_some_and(|id| live.get(&id).is_some_and(|s| s.is_live()));
        let control = |id: &str, label: String, focus: &FocusHandle, danger: bool, enabled: bool| {
            div()
                .id(SharedString::from(format!("services-toolbar-{id}")))
                .role(Role::Button)
                .tab_index(0)
                .track_focus(focus)
                .aria_label(label.clone())
                .flex()
                .items_center()
                .h(px(24.0))
                .px(px(spacing.two))
                .rounded(px(radius.control))
                .text_color(if danger { theme.danger() } else { theme.ink_secondary() })
                .when(!enabled, |b| b.opacity(0.4))
                .when(enabled, |b| b.hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink())))
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
        };
        div()
            .id("services-toolbar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .h(px(30.0))
            .px(px(spacing.two))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                control("run-all", t.tx("Run All", &[]), &self.run_focus_handle.clone(), false, can_run)
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| pane.run_all(window, cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" || event.keystroke.key == " " {
                            pane.run_all(window, cx);
                        }
                    })),
            )
            .child(
                control(
                    "restart-all",
                    t.tx("Restart All", &[]),
                    &self.restart_focus_handle.clone(),
                    false,
                    kind.is_some(),
                )
                .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| pane.restart_all(window, cx)))
                .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "enter" || event.keystroke.key == " " {
                        pane.restart_all(window, cx);
                    }
                })),
            )
            .child(
                control("stop-all", t.tx("Stop All", &[]), &self.stop_focus_handle.clone(), true, can_stop)
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _window, cx| pane.stop_all(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                        if event.keystroke.key == "enter" || event.keystroke.key == " " {
                            pane.stop_all(cx);
                        }
                    })),
            )
    }

    fn row(&self, item: &ServiceItem, depth: usize, has_children: bool, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let indent = px(spacing.two) + px(depth as f32 * 14.0);
        let selected = self.selected.as_deref() == Some(item.key.as_str());
        let expanded = self.expanded.contains(&item.key);
        let detail = item.detail.clone();
        let key = item.key.clone();
        let caret = if has_children { if expanded { "▾" } else { "▸" } } else { "" };
        let toggle = cx.listener(move |pane, _e: &gpui_kit::ClickEvent, _window, cx| {
            if has_children {
                pane.toggle(&key, cx);
            }
            pane.select(&key, cx);
        });
        div()
            .id(SharedString::from(format!("services-row-{}", item.key)))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .pl(indent)
            .h(px(24.0))
            .when(selected, |el| el.bg(theme.palette.bg_tree_hover))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(toggle)
            .child(
                Label::new(caret)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint()),
            )
            .child(
                Label::new(item.label.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
            )
            .when(detail.is_some(), |el| {
                el.child(
                    div().ml_auto().pr(px(spacing.two)).child(
                        Label::new(detail.unwrap_or_default())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_faint()),
                    ),
                )
            })
    }

    /// The tree body: groups under their kind label, children indented;
    /// the Docker roots nest one level deeper (connection > group > node),
    /// so rows recurse while expanded.
    fn tree(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let items = self.items(cx);
        let empty_text = i18n::text_catalogs(cx).tx("No configurations of this type", &[]);
        let mut rows: Vec<gpui_kit::AnyElement> = Vec::new();
        fn walk(
            pane: &ServicesPane,
            item: &ServiceItem,
            depth: usize,
            out: &mut Vec<gpui_kit::AnyElement>,
            cx: &Context<ServicesPane>,
        ) {
            out.push(pane.row(item, depth, !item.children.is_empty(), cx).into_any_element());
            if pane.expanded.contains(&item.key) {
                for child in &item.children {
                    walk(pane, child, depth + 1, out, cx);
                }
            }
        }
        for item in &items {
            walk(self, item, 0, &mut rows, cx);
        }
        let empty = items.is_empty().then(|| {
            div().id("services-empty").p(px(IslandsTheme::SPACING.two)).child(
                Label::new(empty_text)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            )
        });
        div()
            .id("services-tree")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pt(px(IslandsTheme::SPACING.one))
            .children(empty)
            .children(rows)
    }
}

impl Render for ServicesPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        div()
            .id("services-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.palette.bg_island)
            .child(self.toolbar(cx))
            .child(self.tree(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t_en(text: &str, params: &[(&str, &str)]) -> String {
        let mut out = text.to_string();
        for (name, value) in params {
            out = out.replace(&format!("{{{name}}}"), value);
        }
        out
    }

    fn config(id: &str, kind: &str, name: &str) -> RunConfig {
        RunConfig {
            id: id.into(),
            name: name.into(),
            kind: kind.into(),
            command: String::new(),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
            detected: true,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        }
    }

    fn live_map(live: &[(&str, RunState)]) -> BTreeMap<String, RunState> {
        live.iter().map(|(id, s)| (id.to_string(), s.clone())).collect()
    }

    /// runServiceItems: one group per kind in config order, children in
    /// list order, the group detail `{count} running`, leaf detail the
    /// state word.
    #[test]
    fn items_group_by_kind_with_running_detail() {
        let configs = vec![
            config("npm:dev", "npm", "dev"),
            config("cargo:run:app", "cargo", "run app"),
            config("npm:test", "npm", "test"),
        ];
        let live = live_map(&[("npm:dev", RunState::Running), ("npm:test", RunState::Exited { code: Some(1) })]);
        let items = run_service_items(&configs, &live, &t_en);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].key, "run:type:npm");
        assert_eq!(items[0].label, "npm");
        assert_eq!(items[0].detail.as_deref(), Some("1 running"));
        assert_eq!(items[0].children.len(), 2);
        assert_eq!(items[0].children[0].key, "run:config:npm:dev");
        assert_eq!(items[0].children[0].detail.as_deref(), Some("Running"));
        assert_eq!(items[0].children[1].detail.as_deref(), Some("Failed (exit 1)"));
        assert_eq!(items[1].key, "run:type:cargo");
        assert_eq!(items[1].detail, None);
        assert_eq!(items[1].children[0].detail, None);
    }

    /// sessionStatus: Starting/Running/Stopped/Failed carry the state.
    #[test]
    fn session_status_words() {
        assert_eq!(session_status(&RunState::Starting).as_deref(), Some("Starting"));
        assert_eq!(session_status(&RunState::Running).as_deref(), Some("Running"));
        assert_eq!(session_status(&RunState::Exited { code: None }).as_deref(), Some("Stopped"));
        assert_eq!(session_status(&RunState::Failed("x".into())).as_deref(), Some("Failed"));
    }

    /// runningServiceCount (services.tsx:289): the distinct live configs,
    /// `None` at zero.
    #[test]
    fn running_count_is_distinct_live_configs() {
        let configs = vec![config("a", "npm", "dev"), config("b", "npm", "test"), config("c", "cargo", "run")];
        let items = run_service_items(&configs, &BTreeMap::new(), &t_en);
        assert_eq!(running_service_count(&items, &BTreeMap::new()), None);
        let live = live_map(&[("a", RunState::Running), ("b", RunState::Starting)]);
        assert_eq!(running_service_count(&items, &live), Some(2));
        let done = live_map(&[("a", RunState::Exited { code: Some(0) })]);
        assert_eq!(running_service_count(&items, &done), None);
    }

    /// expandableKeys: the group keys (children never nest in slice 1).
    #[test]
    fn expandable_keys_list_groups() {
        let configs = vec![config("a", "npm", "dev"), config("b", "cargo", "run")];
        let items = run_service_items(&configs, &BTreeMap::new(), &t_en);
        assert_eq!(expandable_keys(&items), vec!["run:type:npm", "run:type:cargo"]);
    }

    /// kind_label rides the run lane's type table (configs.ts:118).
    #[test]
    fn kind_label_reads_the_type_table() {
        assert_eq!(kind_label("npm"), "npm");
        assert_eq!(kind_label("cargo"), "Cargo");
    }
}
