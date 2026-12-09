//! The Deployment surface (deployment/index.ts + windowBridge): the
//! Remote Host tool window over the deployment settings' servers, and
//! the menu rows / actions the shell drains (upload, download, compare,
//! delete, sync, automatic upload). The transfer ops live in the host
//! (`ide_host::ops::deploy`); this module owns the server tree.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{AnyElement, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, EventEmitter, FocusHandle, InteractiveElement, ParentElement, Render, StatefulInteractiveElement, Styled,
    Window, div, px,
};
use ide_core::remote_settings::DeploymentServer;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_ssh::RemoteEntry;
use std::collections::BTreeMap;

/// serverLabel (model.ts:108): the name, else the id.
pub fn server_label(server: &DeploymentServer) -> String {
    let name = server.name.trim();
    if name.is_empty() { server.id.clone() } else { name.to_string() }
}

/// What the pane tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteHostEvent {
    /// A remote file should open for editing (remote_open's copy).
    OpenRemote { connection: ide_ssh::FsConnection, path: String },
}

impl EventEmitter<RemoteHostEvent> for RemoteHostPane {}

/// The Remote Host tool window (deployment/index.ts REMOTE_HOST_WINDOW
/// "remoteHost", anchor right, order 30): the configured servers, each
/// expandable into its remote tree over `remote_list`.
pub struct RemoteHostPane {
    theme: IslandsTheme,
    /// The configured servers, off the project's workflow settings.
    servers: Vec<DeploymentServer>,
    /// The connection each server opens with (deploymentConnection).
    connections: BTreeMap<String, ide_ssh::FsConnection>,
    /// The entries fetched per expanded server path.
    entries: BTreeMap<String, Vec<RemoteEntry>>,
    /// Expanded server paths, keyed `server id -> remote path`.
    expanded: std::collections::BTreeSet<(String, String)>,
    selected: Option<(String, String)>,
    focus_handle: FocusHandle,
    refresh_focus_handle: FocusHandle,
    _load: Option<gpui_kit::Task<()>>,
}

impl RemoteHostPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let refresh_focus_handle = tabbable(cx);
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            servers: Vec::new(),
            connections: BTreeMap::new(),
            entries: BTreeMap::new(),
            expanded: std::collections::BTreeSet::new(),
            selected: None,
            focus_handle,
            refresh_focus_handle,
            _load: None,
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Reloads the configured servers off the project settings
    /// (workflowSettings().deployment.servers).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let load = cx.spawn(async move |this, cx| {
            let inner = host.clone();
            let settings = runtime
                .spawn_blocking(move || ide_host::ops::project::settings_get(&inner, WindowRegistry::MAIN))
                .await;
            let _ = this.update(cx, |pane: &mut Self, cx| {
                pane.servers = settings.map(|s| s.deployment.servers.clone()).unwrap_or_default();
                pane.connections = pane
                    .servers
                    .iter()
                    .map(|s| (s.id.clone(), crate::settings::tools_pages::deployment_connection(s)))
                    .collect();
                pane.entries.clear();
                cx.notify();
            });
        });
        self._load = Some(load);
    }

    /// Expands a server row: fetch its root entries (RemoteHostView's
    /// first expand, `~` when the server has no root path).
    pub fn toggle_server(&mut self, server: &str, cx: &mut Context<Self>) {
        let Some(id_server) = self.servers.iter().find(|s| s.id == server) else { return };
        let root = if id_server.root_path.trim().is_empty() {
            "~".to_string()
        } else {
            id_server.root_path.trim().to_string()
        };
        self.fetch_entries(server, root, cx);
    }

    /// remote_list on the host runtime; the folder toggles in place.
    pub fn fetch_entries(&mut self, server: &str, path: String, cx: &mut Context<Self>) {
        let Some(connection) = self.connections.get(server).cloned() else { return };
        let is_expanded = self.expanded.contains(&(server.to_string(), path.clone()));
        if is_expanded {
            self.expanded.remove(&(server.to_string(), path.clone()));
            cx.notify();
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let server_id = server.to_string();
        let path_key = path.clone();
        let fetch_path = path.clone();
        let fetch = cx.spawn(async move |this, cx| {
            let entries = runtime
                .spawn(async move { ide_host::ops::deploy::remote_list(&host, connection, fetch_path.clone()).await })
                .await
                .unwrap_or_else(|_| Err(ide_core::IdeError::internal("remote list join failed")));
            let _ = this.update(cx, move |pane: &mut Self, cx| {
                let entry_key = format!("{server_id}:{path_key}");
                match entries {
                    Ok(entries) => {
                        pane.entries.insert(entry_key.clone(), entries);
                        pane.expanded.insert((server_id, path_key));
                    }
                    Err(_) => {
                        pane.entries.remove(&entry_key);
                        pane.expanded.remove(&(server_id, path_key));
                    }
                }
                cx.notify();
            });
        });
        self._load = Some(fetch);
    }

    /// A file row's click (windowBridge openRemoteFile).
    pub fn open_remote_file(&mut self, server: &str, path: &str, cx: &mut Context<Self>) {
        let Some(connection) = self.connections.get(server).cloned() else { return };
        cx.emit(RemoteHostEvent::OpenRemote { connection, path: path.to_string() });
    }

    pub fn servers(&self) -> &[DeploymentServer] {
        &self.servers
    }

    pub fn selected(&self) -> Option<(&str, &str)> {
        self.selected.as_ref().map(|(s, p)| (s.as_str(), p.as_str()))
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        server: &str,
        name: &str,
        path: &str,
        is_dir: bool,
        depth: f32,
        on_click: Option<impl Fn(&mut Self, &gpui_kit::ClickEvent, &mut Window, &mut Context<Self>) + 'static>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let selected = self.selected.as_ref().is_some_and(|(s, p)| s == server && p == path);
        let chevron = if is_dir { "▸" } else { "" };
        div()
            .id(SharedString::from(format!("remote-host-{server}-{path}")))
            .role(Role::TreeItem)
            .tab_index(0)
            .flex()
            .items_center()
            .h(px(24.0))
            .pl(px(spacing.two + depth * spacing.one * 2.0))
            .gap(px(spacing.one))
            .when(selected, |el| el.bg(theme.palette.bg_tree_hover))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .child(Label::new(chevron.to_string()).text_size(px(typography.fs_tiny)).text_color(theme.ink_muted()))
            .child(
                Label::new(name.to_string())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink()),
            )
            .when_some(on_click, |el, cb| {
                el.on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, window, cx| cb(this, e, window, cx)))
            })
            .into_any_element()
    }
}

impl Render for RemoteHostPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS;
        let spacing = IslandsTheme::SPACING;
        let t = i18n::text_catalogs(cx);
        let servers = self.servers.clone();
        let entries = self.entries.clone();
        let expanded = self.expanded.clone();
        let mut tree: Vec<gpui_kit::AnyElement> = Vec::new();
        for server in &servers {
            let id = server.id.clone();
            let label = server_label(server);
            let expanded_here = expanded.iter().any(|(s, _)| s == &id);
            let server_id = id.clone();
            let server_id_click = id.clone();
            let server_id_click2 = server_id_click.clone();
            tree.push(self.row(
                &id,
                &label,
                "",
                false,
                0.0,
                Some(move |this: &mut Self, _: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                    this.selected = Some((server_id_click.clone(), String::new()));
                    this.toggle_server(&server_id, cx);
                    let _ = server_id_click2;
                }),
                cx,
            ));
            if expanded_here {
                // Entries render under their server: one pass per expanded path.
                let keys: Vec<String> = entries.keys().filter(|k| k.starts_with(&format!("{id}:"))).cloned().collect();
                for key in keys {
                    let rows = entries.get(&key).cloned().unwrap_or_default();
                    let depth = 1.0;
                    for entry in rows {
                        let server_of_entry = id.clone();
                        let path_of_entry = entry.path.clone();
                        let is_dir = entry.is_dir;
                        tree.push(self.row(
                            &id,
                            &entry.name,
                            &entry.path,
                            is_dir,
                            depth,
                            Some(
                                move |this: &mut Self,
                                      _: &gpui_kit::ClickEvent,
                                      _: &mut Window,
                                      cx: &mut Context<Self>| {
                                    let server_of_entry = server_of_entry.clone();
                                    let path_of_entry = path_of_entry.clone();
                                    this.selected = Some((server_of_entry.clone(), path_of_entry.clone()));
                                    if is_dir {
                                        this.fetch_entries(&server_of_entry, path_of_entry, cx);
                                    } else {
                                        this.open_remote_file(&server_of_entry, &path_of_entry, cx);
                                    }
                                },
                            ),
                            cx,
                        ));
                    }
                }
            }
        }
        let refresh_label = t.tx("Refresh", &[]).to_string();
        div()
            .id("remote-host-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.palette.bg_island)
            .child(
                div()
                    .id("remote-host-toolbar")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing.one))
                    .h(px(30.0))
                    .px(px(spacing.two))
                    .child(
                        div()
                            .id("remote-host-refresh")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.refresh_focus_handle)
                            .aria_label(refresh_label.clone())
                            .flex()
                            .items_center()
                            .h(px(24.0))
                            .px(px(spacing.two))
                            .rounded(px(radius.control))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|this, _e: &gpui_kit::ClickEvent, _window, cx| {
                                this.reload(cx);
                            }))
                            .child(
                                Label::new(refresh_label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            )
            .when(servers.is_empty(), |el| {
                let theme = theme.clone();
                let note = t.tx("No deployment server configured", &[]).to_string();
                el.child(
                    div().id("remote-host-empty").p(px(spacing.two)).child(
                        Label::new(note)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
                )
            })
            .children(tree)
    }
}

/// AutoUpload's on/off for the deployment menu's checked row
/// (autoUploadOn, actions.tsx).
pub fn auto_upload_on(settings: &ide_core::remote_settings::DeploymentSettings) -> bool {
    !matches!(settings.auto_upload, ide_core::remote_settings::AutoUpload::Never)
}

/// The transfer menu rows (transferMenuEntries, model.ts:193): a default
/// group uploads to each of its servers; downloads and syncs pick one.
pub fn transfer_menu_entries(
    settings: &ide_core::remote_settings::DeploymentSettings,
    single_file: bool,
) -> Vec<(&'static str, String)> {
    let group = settings.groups.iter().find(|g| settings.default_server == g.id).or_else(|| settings.groups.first());
    if let Some(group) = group {
        let mut out = vec![("deployment.uploadToDefault", format!("Upload to {}", group.name))];
        out.push(("deployment.uploadTo", String::new()));
        out.push(("deployment.downloadFrom", String::new()));
        out.push(("deployment.syncWith", String::new()));
        if single_file {
            out.push(("deployment.compareWith", String::new()));
        }
        return out;
    }
    let target = settings.servers.iter().find(|s| settings.default_server == s.id).or_else(|| settings.servers.first());
    let mut out = Vec::new();
    if let Some(target) = target {
        let name = server_label(target);
        out.push(("deployment.uploadToDefault", format!("Upload to {name}")));
        out.push(("deployment.downloadFromDefault", format!("Download from {name}")));
        out.push(("deployment.syncWithDefault", format!("Sync with Deployed to {name}…")));
    }
    if settings.servers.len() > 1 || target.is_none() {
        out.push(("deployment.uploadTo", String::new()));
        out.push(("deployment.downloadFrom", String::new()));
        out.push(("deployment.syncWith", String::new()));
    }
    if single_file && target.is_some() {
        out.push(("deployment.compareWithDefault", String::new()));
        out.push(("deployment.compareWith", String::new()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(id: &str, name: &str) -> DeploymentServer {
        DeploymentServer { id: id.into(), name: name.into(), ..Default::default() }
    }

    #[test]
    fn server_label_prefers_the_name() {
        assert_eq!(server_label(&server("a", "Prod")), "Prod");
        assert_eq!(server_label(&server("a", "  ")), "a");
    }

    /// transferMenuEntries: one server names its rows; several add the
    /// chooser rows (model.ts:193-222).
    #[test]
    fn transfer_entries_follow_the_ts_shapes() {
        let mut settings =
            ide_core::remote_settings::DeploymentSettings { servers: vec![server("a", "Prod")], ..Default::default() };
        let one = transfer_menu_entries(&settings, false);
        assert_eq!(one[0].0, "deployment.uploadToDefault");
        assert_eq!(one[0].1, "Upload to Prod");
        assert_eq!(one[1].0, "deployment.downloadFromDefault");
        assert!(!one.iter().any(|(id, _)| *id == "deployment.uploadTo"));
        settings.servers.push(server("b", "Stage"));
        let two = transfer_menu_entries(&settings, true);
        assert!(two.iter().any(|(id, _)| *id == "deployment.uploadTo"));
        assert!(two.iter().any(|(id, _)| *id == "deployment.compareWith"));
    }

    #[test]
    fn auto_upload_reads_the_setting() {
        let settings = ide_core::remote_settings::DeploymentSettings::default();
        assert!(!auto_upload_on(&settings));
    }
}
