//! Settings › Agents › MCP External Servers: the `McpServersPage.tsx` port
//! (page id agents.mcp.servers, model.ts:24). The GPUI-free model holds
//! list/filter/import state (mcpModel.ts); host ops (`agent_mcp_*`
//! ops/agent.rs:1100-1210) run on the host runtime via the changes.rs
//! `run_op` bridge. Registration: `MCP_SERVERS_SETTINGS_PAGE` + rhino wires
//! the known-settings-page list.

use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{IconName, Sizable as _};
use gpui_kit::gpui::AnyElement;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_agent::{McpExternalSource, McpImportSelection, McpProbeResult, McpScope, McpServer, McpTransport};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;

/// The External Servers settings page id (TS model.ts:24).
pub const MCP_SERVERS_SETTINGS_PAGE: &str = "agents.mcp.servers";

/// Row height, McpServersPage's MasterRow (AgentMasterDetail.module.css).
const ROW_HEIGHT: f32 = 30.0;

/// The `installed | registry` views' filter — the TS list filter select
/// (McpServersPage.tsx:695-701).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum McpFilter {
    #[default]
    All,
    Global,
    Project,
    Detected,
}

/// Group key of a row: configured Global/Project, or detected-from-agents
/// (unimported external sources; McpServersPage.tsx:714/:763/:814).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpRowGroup {
    User,
    Workspace,
    Detected,
}

/// One flattened visible row (configured server or discovered server).
pub struct McpRow {
    pub group: McpRowGroup,
    pub name: String,
    pub subtitle: String,
    pub server_id: Option<String>,
    /// Index into `McpModel::sources`, Detected rows only.
    pub source: Option<usize>,
    pub enabled: bool,
    pub unapproved: bool,
    pub plugin_name: Option<String>,
}

/// GPUI-free model: servers, filter, query, selection, probes, discovered
/// sources, import picks. mcpModel.ts's cache + the page's useState fold;
/// every op hands back the updated list, exactly like the TS backend.
#[derive(Default)]
pub struct McpModel {
    pub servers: Vec<McpServer>,
    pub loading: bool,
    pub error: Option<String>,
    /// One-line result banner (TS `notice`, McpServersPage.tsx:603).
    pub notice: Option<String>,
    pub sources: Vec<McpExternalSource>,
    /// (source id, server name) rows picked for import.
    pub selected_imports: Vec<(String, String)>,
    pub filter: McpFilter,
    pub query: String,
    pub selected: Option<String>,
    /// Last probe result per server id.
    pub probes: Vec<(String, McpProbeResult)>,
}

impl McpModel {
    pub fn seed(&mut self, servers: Vec<McpServer>) {
        if self.selected.as_deref().is_none_or(|id| !servers.iter().any(|s| s.id == id)) {
            self.selected = servers.first().map(|s| s.id.clone());
        }
        self.servers = servers;
        self.clamp_selection();
    }

    pub fn seed_error(&mut self, message: String) {
        self.error = Some(message);
    }

    pub fn set_filter(&mut self, filter: McpFilter) {
        self.filter = filter;
        self.clamp_selection();
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into().to_lowercase();
        self.clamp_selection();
    }

    fn matches(&self, server: &McpServer) -> bool {
        let scope_ok = match self.filter {
            McpFilter::All => true,
            McpFilter::Global => server.scope == McpScope::User,
            McpFilter::Project => server.scope == McpScope::Workspace,
            McpFilter::Detected => false,
        };
        if !scope_ok {
            return false;
        }
        let q = self.query.trim();
        q.is_empty()
            || server.name.to_lowercase().contains(q)
            || server.command.as_deref().unwrap_or_default().to_lowercase().contains(q)
            || server.url.as_deref().unwrap_or_default().to_lowercase().contains(q)
    }

    /// The visible rows: configured servers, then unimported discovered
    /// ones when the filter allows (listContent, McpServersPage.tsx:705-846).
    pub fn rows(&self) -> Vec<McpRow> {
        let mut out: Vec<McpRow> = self
            .servers
            .iter()
            .filter(|s| self.matches(s))
            .map(|server| McpRow {
                group: match server.scope {
                    McpScope::User => McpRowGroup::User,
                    McpScope::Workspace => McpRowGroup::Workspace,
                },
                name: server.name.clone(),
                subtitle: match server.transport {
                    McpTransport::Stdio => server.command.clone().unwrap_or_default(),
                    _ => server.url.clone().unwrap_or_default(),
                },
                server_id: Some(server.id.clone()),
                source: None,
                enabled: server.enabled,
                unapproved: server.unapproved,
                plugin_name: server.plugin_name.clone(),
            })
            .collect();
        if matches!(self.filter, McpFilter::All | McpFilter::Detected) {
            for (idx, source) in self.sources.iter().enumerate() {
                for server in &source.servers {
                    let already =
                        self.servers.iter().any(|s| s.scope == source.suggested_scope && s.name == server.name);
                    if already {
                        continue;
                    }
                    let q = self.query.trim();
                    if !q.is_empty() && !server.name.to_lowercase().contains(q) {
                        continue;
                    }
                    out.push(McpRow {
                        group: McpRowGroup::Detected,
                        name: server.name.clone(),
                        subtitle: source.label.clone(),
                        server_id: None,
                        source: Some(idx),
                        enabled: server.enabled,
                        unapproved: false,
                        plugin_name: None,
                    });
                }
            }
        }
        out
    }

    fn clamp_selection(&mut self) {
        if !self.rows().iter().any(|r| self.selected.as_deref() == Some(r.name.as_str())) {
            self.selected = self.rows().first().map(|r| r.name.clone());
        }
    }

    /// The selected configured server (detail pane's subject).
    pub fn selected_server(&self) -> Option<&McpServer> {
        self.servers.iter().find(|s| Some(s.name.as_str()) == self.selected.as_deref())
    }

    /// The selected discovered (source, server) pair when the selection is
    /// a Detected row (McpServersPage.tsx:1143-1214 detail).
    pub fn selected_detected(&self) -> Option<(&McpExternalSource, &ide_agent::McpDiscoveredServer)> {
        let row = self.rows().into_iter().find(|r| self.selected.as_deref() == Some(r.name.as_str()))?;
        let idx = row.source?;
        self.sources
            .get(idx)
            .and_then(|source| source.servers.iter().find(|s| s.name == row.name).map(|server| (source, server)))
    }

    /// Import picks as `McpImportSelection`s for `agent_mcp_import_selected`
    /// (mcpModel.ts defaultMcpBackend).
    pub fn import_selections(&self) -> Vec<McpImportSelection> {
        self.selected_imports
            .iter()
            .map(|(source, name)| McpImportSelection { source_id: source.clone(), name: name.clone() })
            .collect()
    }

    /// Toggles one discovered server's import pick.
    pub fn toggle_import(&mut self, source_id: &str, name: &str) {
        let key = (source_id.to_owned(), name.to_owned());
        match self.selected_imports.iter().position(|k| *k == key) {
            Some(idx) => {
                self.selected_imports.remove(idx);
            }
            None => self.selected_imports.push(key),
        }
    }

    /// The Add form's `agent_mcp_save` input (McpServerInput;
    /// McpServersPage.tsx:1380-1500 dialog fields).
    pub fn save_input(
        name: &str,
        scope: McpScope,
        transport: McpTransport,
        command: &str,
        url: &str,
    ) -> ide_agent::McpServerInput {
        ide_agent::McpServerInput {
            id: None,
            name: name.trim().to_owned(),
            scope,
            transport,
            enabled: true,
            command: (transport == McpTransport::Stdio).then(|| command.trim().to_owned()).filter(|c| !c.is_empty()),
            args: Vec::new(),
            env: Vec::new(),
            url: (transport != McpTransport::Stdio).then(|| url.trim().to_owned()).filter(|u| !u.is_empty()),
            headers: Vec::new(),
            agents: Vec::new(),
            registry_name: None,
            registry_url: None,
        }
    }

    /// Parsed snippet for `agent_mcp_save_json` (the JSON tab,
    /// McpServersPage.tsx:1370-1381): mcpServers / servers / single server
    /// objects all pass; deeper validation stays host-side.
    pub fn json_for_save(raw: &str) -> Result<serde_json::Value, String> {
        let value: serde_json::Value = serde_json::from_str(raw).map_err(|e| format!("Invalid JSON: {e}"))?;
        if !value.is_object() {
            return Err("Expected a JSON object".to_owned());
        }
        Ok(value)
    }

    /// A server's settings id from scope+name (mcpModel.ts's shape).
    pub fn server_id(scope: McpScope, name: &str) -> String {
        match scope {
            McpScope::User => format!("user:{name}"),
            McpScope::Workspace => format!("workspace:{name}"),
        }
    }
}

/// What the page asks the shell to do (openAgentSettingsFile,
/// AgentMasterDetail.tsx:16).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpPageEvent {
    OpenFile(String),
}

impl EventEmitter<McpPageEvent> for McpServersPage {}

pub struct McpServersPage {
    theme: IslandsTheme,
    pub model: McpModel,
    /// Add Server form open (Configure MCP Server, McpServersPage.tsx:1312).
    pub add_open: bool,
    add_name: Entity<InputState>,
    add_command: Entity<InputState>,
    add_url: Entity<InputState>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    _load: Option<Task<()>>,
    _discover: Option<Task<()>>,
    _op: Option<Task<()>>,
}

/// Convenience constructor, `agents_pane`'s shape; the settings-surface
/// registration is rhino's hunk.
pub fn mcp_servers_page(window: &mut Window, cx: &mut App) -> Entity<McpServersPage> {
    cx.new(|cx| McpServersPage::new(window, cx))
}

impl McpServersPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: McpModel::default(),
            add_open: false,
            add_name: cx.new(|cx| InputState::new(window, cx)),
            add_command: cx.new(|cx| InputState::new(window, cx)),
            add_url: cx.new(|cx| InputState::new(window, cx)),
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _load: None,
            _discover: None,
            _op: None,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|page, cx| {
            page.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        page
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// `agent_mcp_list` (mcpModel.ts `list`): sync op, so `spawn_blocking`
    /// on the host runtime (ops/mod.rs:160 needs a reactor there).
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model.loading = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn_blocking(move || ide_host::ops::agent::agent_mcp_list(&host, WindowRegistry::MAIN))
                .await
                .map_err(|e| ide_core::IdeError::internal(e.to_string()))
                .and_then(|r| r);
            this.update(cx, |page, cx| {
                page.model.loading = false;
                match result {
                    Ok(servers) => page.model.seed(servers),
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `agent_mcp_discover_sources` (the Detected rows, mcpModel.ts).
    pub fn discover(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._discover = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(
                    async move { ide_host::ops::agent::agent_mcp_discover_sources(&host, WindowRegistry::MAIN).await },
                )
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                match result {
                    Ok(sources) => page.model.sources = sources,
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Any list-returning `agent_mcp_*` op on the host runtime; the result
    /// seeds the model (every TS backend resolves to a list refresh).
    fn run_list_op<F>(&mut self, cx: &mut Context<Self>, op: F)
    where
        F: std::future::Future<Output = ide_core::IdeResult<Vec<McpServer>>> + Send + 'static,
    {
        let runtime = ipc::host(cx).runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime.spawn(op).await.unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                match result {
                    Ok(servers) => page.model.seed(servers),
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The Add form's save: `agent_mcp_save` (McpServersPage.tsx:1380-1500).
    pub fn save_added(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let name = self.add_name.read(cx).value().to_string();
        let command = self.add_command.read(cx).value().to_string();
        let url = self.add_url.read(cx).value().to_string();
        let transport = if url.trim().is_empty() { McpTransport::Stdio } else { McpTransport::Http };
        let input = McpModel::save_input(&name, McpScope::User, transport, &command, &url);
        self.add_open = false;
        self.run_list_op(cx, async move { ide_host::ops::agent::agent_mcp_save(&host, WindowRegistry::MAIN, input) });
    }

    /// `agent_mcp_set_enabled` (McpServersPage.tsx:1009).
    pub fn set_enabled(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let id = id.to_owned();
        self.run_list_op(cx, async move {
            ide_host::ops::agent::agent_mcp_set_enabled(&host, WindowRegistry::MAIN, id, enabled)
        });
    }

    /// Unapproved workspace server approved+enabled in one step
    /// (Approve & Enable, McpServersPage.tsx:1005).
    pub fn approve_and_enable(&mut self, id: &str, cx: &mut Context<Self>) {
        self.set_enabled(id, true, cx);
    }

    /// `agent_mcp_remove` (Delete Server, McpServersPage.tsx:1048).
    pub fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let id = id.to_owned();
        self.run_list_op(cx, async move { ide_host::ops::agent::agent_mcp_remove(&host, WindowRegistry::MAIN, id) });
    }

    /// `agent_mcp_import` (Import from Project Files, :558); the notice is
    /// the list delta (Imported {count}… / No new…, :433-434).
    pub fn import_project_files(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let before = self.model.servers.len();
        let runtime = ipc::host(cx).runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn_blocking(move || ide_host::ops::agent::agent_mcp_import(&host, WindowRegistry::MAIN))
                .await
                .map_err(|e| ide_core::IdeError::internal(e.to_string()))
                .and_then(|r| r);
            this.update(cx, |page, cx| {
                match result {
                    Ok(servers) => {
                        let added = servers.len().saturating_sub(before);
                        page.model.notice = Some(if added > 0 { format!("added {added}") } else { "none".to_owned() });
                        page.model.seed(servers);
                    }
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `agent_mcp_import_selected` for the picked discovered rows
    /// (mcpModel.ts importSelected).
    pub fn import_selected(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let selections = self.model.import_selections();
        let scope = self.model.sources.first().map(|s| s.suggested_scope).unwrap_or(McpScope::User);
        self.model.selected_imports.clear();
        self.run_list_op(cx, async move {
            ide_host::ops::agent::agent_mcp_import_selected(&host, WindowRegistry::MAIN, scope, selections, false).await
        });
    }

    /// `agent_mcp_test` (Test Connection, McpServersPage.tsx:1030).
    pub fn test(&mut self, id: &str, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let id = id.to_owned();
        let probe_id = id.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { ide_host::ops::agent::agent_mcp_test(&host, WindowRegistry::MAIN, id).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                if let Ok(probe) = result {
                    match page.model.probes.iter_mut().find(|(pid, _)| *pid == probe_id) {
                        Some(entry) => entry.1 = probe,
                        None => page.model.probes.push((probe_id, probe)),
                    }
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Group header label (McpServersPage.tsx:717/:763/:814).
    fn group_title(&self, group: McpRowGroup) -> &'static str {
        match group {
            McpRowGroup::User => "Global",
            McpRowGroup::Workspace => "This project",
            McpRowGroup::Detected => "Detected from Agents",
        }
    }

    fn render_row(&self, row: &McpRow, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let selected = self.model.selected.as_deref() == Some(row.name.as_str());
        let name = row.name.clone();
        let probe_count = row
            .server_id
            .as_deref()
            .and_then(|id| self.model.probes.iter().find(|(pid, _)| pid == id))
            .map(|(_, p)| p.tools.len())
            .unwrap_or(0);
        let enabled = row.enabled;
        let server_id = row.server_id.clone();
        let unapproved = row.unapproved;
        let mut el = div()
            .id(("mcp-row", idx))
            .h(px(ROW_HEIGHT))
            .flex_none()
            .px(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .rounded(px(5.0))
            .overflow_hidden()
            .when(selected, |el| el.bg(theme.selection_wash()))
            .hover(|s| if selected { s } else { s.bg(theme.palette.bg_tree_hover) })
            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                page.model.selected = Some(name.clone());
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(Label::new(row.name.clone()).text_size(px(typography.fs_ui)).text_color(if enabled {
                        theme.palette.fg_strong
                    } else {
                        theme.ink_faint()
                    }))
                    .when(!row.subtitle.is_empty(), |el| {
                        el.child(
                            Label::new(row.subtitle.clone())
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                    }),
            );
        if probe_count > 0 {
            // "{count} MCP tools" pill, McpServersPage.tsx:738.
            el = el.child(
                Label::new(tx.tx("{count} MCP tools", &[("count", &probe_count.to_string())]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );
        }
        if let Some(plugin) = row.plugin_name.as_deref() {
            // "From plugin {name}", McpServersPage.tsx:996.
            el = el.child(
                Label::new(tx.tx("From plugin {name}", &[("name", plugin)]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        if unapproved {
            // The workspace server waiting for approval, :1005-1022.
            let id = server_id.clone().unwrap_or_default();
            el =
                el.child(
                    Button::new(("approve", idx)).label(tx.tx("Approve & Enable", &[])).small().primary().on_click(
                        cx.listener(move |page, _: &ClickEvent, _, cx| page.approve_and_enable(&id.clone(), cx)),
                    ),
                );
        } else if let Some(id) = server_id.as_deref() {
            let id = id.to_owned();
            el = el.child(
                Button::new(("toggle", idx))
                    .label(if enabled { tx.tx("Disable", &[]) } else { tx.tx("Enable", &[]) })
                    .small()
                    .on_click(
                        cx.listener(move |page, _: &ClickEvent, _, cx| page.set_enabled(&id.clone(), !enabled, cx)),
                    ),
            );
        } else if let Some(source_idx) = row.source {
            let source = self.model.sources[source_idx].id.clone();
            let name = row.name.clone();
            let picked = self.model.selected_imports.contains(&(source.clone(), name.clone()));
            el = el.child(
                Button::new(("import", idx))
                    .label(if picked { tx.tx("Imported", &[]) } else { tx.tx("Import", &[]) })
                    .small()
                    .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                        page.model.toggle_import(&source.clone(), &name.clone());
                        cx.notify();
                    })),
            );
        }
        el.into_any_element()
    }

    /// The detail pane: Configuration + probe result, McpServersPage.tsx:
    /// 1055-1214 (fields) and :186-280 (tools).
    fn render_detail(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut detail =
            div().id("mcp-detail").flex_1().min_w_0().p(px(spacing.two)).flex().flex_col().gap(px(spacing.one));
        if let Some(server) = self.model.selected_server() {
            detail = detail
                .child(
                    Label::new(server.name.clone()).text_size(px(typography.fs_ui)).text_color(theme.palette.fg_strong),
                )
                .child(
                    Label::new(if server.scope == McpScope::Workspace {
                        tx.tx("This project", &[])
                    } else {
                        tx.tx("Global", &[])
                    })
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
                )
                .child(
                    Label::new(if server.agents.is_empty() {
                        tx.tx("All agents", &[])
                    } else {
                        server.agents.join(", ")
                    })
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
                )
                // Configuration grid, :1055-1103.
                .child(Label::new(tx.tx("Configuration", &[])).text_size(px(typography.fs_ui)).text_color(theme.ink()))
                .child(
                    Label::new(format!("{}: {}", tx.tx("Transport", &[]), transport_label(server.transport)))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            if server.transport == McpTransport::Stdio {
                if let Some(command) = server.command.as_deref() {
                    detail = detail.child(
                        Label::new(format!("{}: {}", tx.tx("Command", &[]), command))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    );
                }
                for pair in &server.env {
                    detail = detail.child(
                        Label::new(format!("{}: {}", pair.name, pair.value))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    );
                }
            } else if let Some(url) = server.url.as_deref() {
                detail = detail.child(
                    Label::new(format!("{}: {}", tx.tx("URL", &[]), url))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
                for pair in &server.headers {
                    detail = detail.child(
                        Label::new(format!("{}: {}", pair.name, pair.value))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    );
                }
            }
            // Probe result, :186-280.
            if let Some(probe) = self.model.probes.iter().find(|(id, _)| id == &server.id).map(|(_, p)| p) {
                detail = detail.child(
                    Label::new(if probe.ok {
                        tx.tx("Tools & Connection", &[])
                    } else {
                        tx.tx("Connection failed", &[])
                    })
                    .text_size(px(typography.fs_ui))
                    .text_color(if probe.ok { theme.ink() } else { theme.danger() }),
                );
                if let Some(error) = probe.error.as_deref() {
                    detail = detail.child(
                        Label::new(error.to_owned()).text_size(px(typography.fs_small)).text_color(theme.danger()),
                    );
                }
                for tool in &probe.tools {
                    detail = detail.child(
                        Label::new(tool.name.clone())
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    );
                }
                if probe.ok && probe.tools.is_empty() {
                    detail = detail.child(
                        Label::new(tx.tx("Connected, no tools advertised by this server.", &[]))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    );
                }
            }
            // Actions, :1030-1048.
            let id = server.id.clone();
            let test_id = server.id.clone();
            detail = detail.child(
                div()
                    .id("mcp-detail-actions")
                    .flex()
                    .gap(px(spacing.one))
                    .child(
                        Button::new("mcp-test")
                            .label(tx.tx("Test Connection", &[]))
                            .small()
                            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.test(&test_id.clone(), cx))),
                    )
                    .child(
                        Button::new("mcp-delete")
                            .label(tx.tx("Delete Server", &[]))
                            .small()
                            .danger()
                            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.remove(&id.clone(), cx))),
                    ),
            );
        } else if let Some((source, server)) = self.model.selected_detected() {
            // Detected configuration detail, :1184-1214.
            detail = detail
                .child(
                    Label::new(server.name.clone()).text_size(px(typography.fs_ui)).text_color(theme.palette.fg_strong),
                )
                .child(
                    Label::new(tx.tx("Detected Configuration", &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .child(
                    Label::new(format!("{}: {}", tx.tx("Source", &[]), source.label))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .child(
                    Label::new(format!("{}: {}", tx.tx("Config file", &[]), source.path.display()))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .child(
                    Label::new(transport_label(server.transport))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                );
            if let Some(url) = server.url.as_deref() {
                detail = detail.child(
                    Label::new(format!("{}: {}", tx.tx("Endpoint", &[]), url))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            }
            let source_id = source.id.clone();
            let name = server.name.clone();
            let scope = source.suggested_scope;
            detail = detail.child(
                Button::new("mcp-import-detected")
                    .label(if scope == McpScope::Workspace {
                        tx.tx("Import to Project", &[])
                    } else {
                        tx.tx("Import to Global", &[])
                    })
                    .small()
                    .primary()
                    .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                        let host = ipc::host(cx);
                        let selections = vec![McpImportSelection { source_id: source_id.clone(), name: name.clone() }];
                        page.run_list_op(cx, async move {
                            ide_host::ops::agent::agent_mcp_import_selected(
                                &host,
                                WindowRegistry::MAIN,
                                scope,
                                selections,
                                false,
                            )
                            .await
                        });
                    })),
            );
        } else {
            // Empty detail, :899-911.
            detail = detail
                .child(
                    Label::new(tx.tx("No MCP server selected", &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.palette.fg_strong),
                )
                .child(
                    Label::new(
                        tx.tx("Add an external MCP server or browse the registry to give agents access to tools.", &[]),
                    )
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
                );
        }
        detail.into_any_element()
    }

    /// The Add Server inline form (Configure MCP Server's Form tab,
    /// McpServersPage.tsx:1355-1483, reduced to name/command/url).
    fn render_add(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let field = |label: String, input: &Entity<InputState>| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(Label::new(label).text_size(px(typography.fs_small)).text_color(theme.ink_secondary()))
                .child(Input::new(input).h(px(26.0)).bordered(true))
        };
        div()
            .id("mcp-add")
            .w(px(360.0))
            .p(px(spacing.two))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .bg(theme.palette.bg_dialog)
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .child(Label::new(tx.tx("Add MCP Server", &[])).text_size(px(typography.fs_ui)).text_color(theme.ink()))
            .child(field(tx.tx("Name:", &[]), &self.add_name))
            .child(field(tx.tx("Command:", &[]), &self.add_command))
            .child(field(tx.tx("URL:", &[]), &self.add_url))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(spacing.one))
                    .child(Button::new("mcp-add-cancel").label(tx.tx("Cancel", &[])).small().on_click(cx.listener(
                        |page, _: &ClickEvent, _, cx| {
                            page.add_open = false;
                            cx.notify();
                        },
                    )))
                    .child(
                        Button::new("mcp-add-save")
                            .label(tx.tx("Create", &[]))
                            .small()
                            .primary()
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.save_added(cx))),
                    ),
            )
            .into_any_element()
    }
}

/// Transport label, the Type picker's option text (McpServersPage.tsx:1399-1401).
pub fn transport_label(transport: McpTransport) -> &'static str {
    match transport {
        McpTransport::Stdio => "stdio (Local Command)",
        McpTransport::Http => "http (Streamable HTTP)",
        McpTransport::Sse => "sse (Server-Sent Events)",
    }
}

impl Render for McpServersPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let rows = self.model.rows();

        let body: AnyElement = if self.model.loading {
            div()
                .flex_1()
                .p(px(spacing.two))
                .child(Label::new(tx.tx("Loading…", &[])).text_size(px(typography.fs_ui)).text_color(theme.ink_muted()))
                .into_any_element()
        } else if rows.is_empty() {
            div()
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(tx.tx("No external MCP servers configured yet.", &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element()
        } else {
            // Group runs of the same group key under one header row
            // (Installed/This project/Detected, the TS MasterGroup rows).
            let mut children: Vec<AnyElement> = Vec::new();
            let mut last_group: Option<McpRowGroup> = None;
            for (idx, row) in rows.iter().enumerate() {
                if last_group != Some(row.group) {
                    let title = self.group_title(row.group);
                    children.push(
                        div()
                            .id(("mcp-group", idx))
                            .h(px(24.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .child(
                                Label::new(tx.tx(title, &[]))
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            )
                            .into_any_element(),
                    );
                    last_group = Some(row.group);
                }
                children.push(self.render_row(row, idx, cx));
            }
            div()
                .id("mcp-list")
                .track_scroll(&self.scroll)
                .flex_1()
                .min_w_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(children)
                .into_any_element()
        };

        let toolbar = div()
            .id("mcp-toolbar")
            .p(px(spacing.one))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .child(
                Button::new("mcp-add")
                    .icon(IconName::Plus)
                    .accessibility_label(tx.tx("Add Server…", &[]))
                    .tooltip(tx.tx("Add Server…", &[]))
                    .xsmall()
                    .compact()
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                        page.add_open = true;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("mcp-import")
                    .label(tx.tx("Import from Project Files", &[]))
                    .small()
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.import_project_files(cx))),
            )
            .child(
                Button::new("mcp-refresh")
                    .icon(IconName::RefreshCw)
                    .accessibility_label(tx.tx("Rescan", &[]))
                    .tooltip(tx.tx("Rescan", &[]))
                    .xsmall()
                    .compact()
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.fetch(cx))),
            )
            .when(!self.model.selected_imports.is_empty(), |el| {
                el.child(
                    Button::new("mcp-import-selected")
                        .label(tx.tx("Import", &[]))
                        .small()
                        .primary()
                        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.import_selected(cx))),
                )
            });

        div()
            .id("mcp-servers-page")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .when_some(self.model.error.clone(), |el, err| {
                el.child(Label::new(err).id("mcp-error").text_size(px(typography.fs_small)).text_color(theme.danger()))
            })
            .when_some(self.model.notice.clone(), |el, note| {
                el.child(
                    Label::new(note).id("mcp-notice").text_size(px(typography.fs_small)).text_color(theme.ink_faint()),
                )
            })
            .child(
                div()
                    .id("mcp-split")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("mcp-list-wrap")
                            .relative()
                            .w(px(340.0))
                            .h_full()
                            .border_r_1()
                            .border_color(theme.hairline())
                            .child(body)
                            .child(
                                div().id("mcp-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                                    Scrollbar::vertical(&self.scroll)
                                        .id("mcp-scrollbar-thumb")
                                        .styles(|styles| {
                                            styles
                                                .track(|track| {
                                                    track.width(px(10.)).bg(gpui_kit::gpui::transparent_black())
                                                })
                                                .thumb(|thumb| {
                                                    thumb.inset(px(2.)).radius(px(5.)).bg(theme.palette.scrollbar_thumb)
                                                })
                                        })
                                        .viewport_from_layout(),
                                ),
                            ),
                    )
                    .child(self.render_detail(cx))
                    .when(self.add_open, |el| el.child(self.render_add(cx))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_agent::{McpDiscoveredServer, McpKeyValue};

    fn server(id: &str, name: &str, scope: McpScope, enabled: bool) -> McpServer {
        McpServer {
            id: id.to_owned(),
            name: name.to_owned(),
            scope,
            transport: McpTransport::Stdio,
            enabled,
            command: Some("echo".into()),
            args: Vec::new(),
            env: vec![McpKeyValue { name: "K".into(), value: "V".into() }],
            url: None,
            headers: Vec::new(),
            agents: Vec::new(),
            unapproved: false,
            plugin_id: None,
            plugin_name: None,
            registry_name: None,
            registry_url: None,
        }
    }

    fn source(id: &str, label: &str, names: &[&str]) -> McpExternalSource {
        McpExternalSource {
            id: id.to_owned(),
            label: label.to_owned(),
            path: Default::default(),
            suggested_scope: McpScope::User,
            native_provider: None,
            servers: names
                .iter()
                .map(|n| McpDiscoveredServer {
                    name: n.to_string(),
                    transport: McpTransport::Stdio,
                    enabled: true,
                    command: Some("c".into()),
                    args: Vec::new(),
                    url: None,
                    env_keys: Vec::new(),
                    header_keys: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn save_input_round_trip() {
        let input = McpModel::save_input(" fs ", McpScope::User, McpTransport::Stdio, " uvx ", "");
        assert_eq!(input.name, "fs");
        assert_eq!(input.command.as_deref(), Some("uvx"));
        assert!(input.url.is_none());
        assert!(input.enabled);

        let http = McpModel::save_input("web", McpScope::User, McpTransport::Http, "c", " http://x ");
        assert!(http.command.is_none());
        assert_eq!(http.url.as_deref(), Some("http://x"));
    }

    #[test]
    fn server_id_shape() {
        assert_eq!(McpModel::server_id(McpScope::User, "fs"), "user:fs");
        assert_eq!(McpModel::server_id(McpScope::Workspace, "fs"), "workspace:fs");
    }

    #[test]
    fn json_for_save_rejects_non_object() {
        assert!(McpModel::json_for_save(r#"{"mcpServers":{"a":{}}}"#).is_ok());
        assert!(McpModel::json_for_save("[1]").is_err());
        assert!(McpModel::json_for_save("nope").is_err());
    }

    #[test]
    fn seed_keeps_or_clamps_selection() {
        let mut model = McpModel::default();
        model.seed(vec![server("user:a", "a", McpScope::User, true)]);
        assert_eq!(model.selected.as_deref(), Some("a"));
        model.seed(Vec::new());
        assert!(model.selected.is_none());
    }

    #[test]
    fn rows_filter_and_detected() {
        let mut model = McpModel::default();
        model.seed(vec![
            server("user:a", "a", McpScope::User, true),
            server("workspace:b", "b", McpScope::Workspace, false),
        ]);
        model.sources = vec![source("copilot-cli", "GitHub Copilot CLI", &["c"])];

        assert_eq!(model.rows().len(), 3, "all: 2 configured + 1 detected");
        model.set_filter(McpFilter::Global);
        assert_eq!(model.rows().len(), 1);
        assert_eq!(model.rows()[0].name, "a");
        model.set_filter(McpFilter::Project);
        assert_eq!(model.rows().len(), 1);
        assert_eq!(model.rows()[0].name, "b");
        model.set_filter(McpFilter::Detected);
        let rows = model.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].group, McpRowGroup::Detected);
        assert!(rows[0].server_id.is_none());
    }

    #[test]
    fn already_imported_discovered_rows_hidden() {
        let mut model = McpModel::default();
        model.seed(vec![server("user:c", "c", McpScope::User, true)]);
        model.sources = vec![source("copilot-cli", "GitHub Copilot CLI", &["c"])];
        assert!(model.rows().iter().all(|r| r.server_id.is_some()), "imported one hides the detected row");
    }

    #[test]
    fn query_filters_rows() {
        let mut model = McpModel::default();
        model.seed(vec![
            server("user:a", "alpha", McpScope::User, true),
            server("user:b", "beta", McpScope::User, true),
        ]);
        model.set_query("alp");
        let rows = model.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "alpha");
    }

    #[test]
    fn import_selections_round_trip() {
        let mut model = McpModel::default();
        model.toggle_import("copilot-cli", "c");
        model.toggle_import("copilot-cli", "d");
        model.toggle_import("copilot-cli", "c");
        let selections = model.import_selections();
        assert_eq!(selections.len(), 1);
        assert_eq!(selections[0].source_id, "copilot-cli");
        assert_eq!(selections[0].name, "d");
    }

    #[test]
    fn selected_detected_pair() {
        let mut model =
            McpModel { sources: vec![source("copilot-cli", "GitHub Copilot CLI", &["c"])], ..Default::default() };
        model.set_filter(McpFilter::Detected);
        model.selected = Some("c".into());
        let (source, server) = model.selected_detected().expect("detected pair");
        assert_eq!(source.id, "copilot-cli");
        assert_eq!(server.name, "c");
    }

    #[test]
    fn transport_labels_ts_exact() {
        assert_eq!(transport_label(McpTransport::Stdio), "stdio (Local Command)");
        assert_eq!(transport_label(McpTransport::Http), "http (Streamable HTTP)");
        assert_eq!(transport_label(McpTransport::Sse), "sse (Server-Sent Events)");
    }
}
