//! Settings › Agents › MCP External Servers: the `McpServersPage.tsx` port
//! (page id agents.mcp.servers, model.ts:24). The GPUI-free model holds
//! list/filter/import state (mcpModel.ts); host ops (`agent_mcp_*`
//! ops/agent.rs:1100-1210) run on the host runtime via the changes.rs
//! `run_op` bridge. Registration: `MCP_SERVERS_SETTINGS_PAGE` + rhino wires
//! the known-settings-page list.

use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{IconName, Sizable as _};
use gpui_kit::gpui::AnyElement;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_agent::{
    McpExternalSource, McpImportSelection, McpKeyValue, McpProbeResult, McpRegistryInputField, McpRegistryInputKind,
    McpRegistryInstallOption, McpRegistryServer, McpScope, McpServer, McpServerInput, McpTransport,
};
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

/// Registry source presets (MCP_REGISTRY_PRESETS, mcpModel.ts:28-31).
pub const MCP_REGISTRY_PRESETS: [(&str, &str, &str); 2] = [
    ("github", "GitHub MCP Registry", "https://api.mcp.github.com"),
    ("official", "Official MCP Registry", "https://registry.modelcontextprotocol.io"),
];

/// `normalizeRegistryBaseUrl` (mcpModel.ts:99-104): trim trailing slashes,
/// empty falls back to the GitHub preset.
pub fn normalize_registry_base_url(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    if trimmed.is_empty() { MCP_REGISTRY_PRESETS[0].2.to_owned() } else { trimmed.to_owned() }
}

/// `formatStarCount` (mcpModel.ts:106-110).
pub fn format_star_count(stars: u64) -> String {
    if stars >= 1_000_000 {
        format!("{:.1}M", stars as f64 / 1_000_000.0).replace(".0M", "M")
    } else if stars >= 1_000 {
        format!("{:.1}k", stars as f64 / 1_000.0).replace(".0k", "k")
    } else {
        stars.to_string()
    }
}

/// `formatOptionPreview` (mcpModel.ts:112-117).
pub fn format_option_preview(option: &McpRegistryInstallOption) -> String {
    if option.transport == McpTransport::Stdio {
        let mut parts = vec![option.command.clone().unwrap_or_default()];
        parts.extend(option.args.iter().cloned());
        parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
    } else {
        format!("{} \u{00b7} {}", transport_upper(option.transport), option.url.clone().unwrap_or_default())
    }
}

/// True when a server has a single install method whose runtime is
/// available and requires no inputs (`canOneClickInstall`, mcpModel.ts:120-124).
pub fn can_one_click_install(server: &McpRegistryServer) -> bool {
    server.install_options.len() == 1
        && server
            .install_options
            .first()
            .is_some_and(|opt| opt.runtime_available && opt.inputs.iter().all(|field| !field.required))
}

/// Picks the best default install option (`pickDefaultInstallOption`,
/// mcpModel.ts:127-130).
pub fn pick_default_install_option(server: &McpRegistryServer) -> Option<&McpRegistryInstallOption> {
    server
        .install_options
        .first()
        .map(|first| server.install_options.iter().find(|opt| opt.runtime_available).unwrap_or(first))
}

/// `initialRegistryInputValues` (mcpModel.ts:164-170).
pub fn initial_registry_input_values(option: &McpRegistryInstallOption) -> Vec<(String, String)> {
    option.inputs.iter().map(|field| (field.key.clone(), field.default_value.clone().unwrap_or_default())).collect()
}

fn replace_token(text: &str, token: &str, value: &str) -> String {
    if token.is_empty() { text.to_owned() } else { text.split(token).collect::<Vec<_>>().join(value) }
}

fn transport_upper(transport: McpTransport) -> &'static str {
    match transport {
        McpTransport::Stdio => "STDIO",
        McpTransport::Http => "HTTP",
        McpTransport::Sse => "SSE",
    }
}

/// `resolveRegistryInstallInput` (mcpModel.ts:177-261): builds a concrete
/// `McpServerInput` from an install option and user-entered values.
pub fn resolve_registry_install_input(
    entry: &McpRegistryServer,
    option: &McpRegistryInstallOption,
    values: &[(String, String)],
    scope: McpScope,
    name: Option<&str>,
    agents: Vec<String>,
    registry_url: &str,
) -> McpServerInput {
    let value_of = |field: &McpRegistryInputField| -> String {
        values
            .iter()
            .find(|(key, _)| key == &field.key)
            .map(|(_, value)| value.trim().to_owned())
            .filter(|v| !v.is_empty())
            .or_else(|| field.default_value.clone().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()))
            .unwrap_or_default()
    };
    let mut url = option.url.clone();
    let mut args = option.args.clone();
    let mut env: Vec<McpKeyValue> = Vec::new();
    let mut header_map: std::collections::BTreeMap<String, String> =
        option.headers.iter().map(|pair| (pair.name.clone(), pair.value.clone())).collect();
    for field in &option.inputs {
        let value = value_of(field);
        match field.kind {
            McpRegistryInputKind::Env => {
                if !value.is_empty() {
                    env.push(McpKeyValue { name: field.label.clone(), value });
                }
            }
            McpRegistryInputKind::UrlVar => {
                if let (Some(url_value), Some(token)) = (url.as_deref(), field.template_token.as_deref())
                    && !token.is_empty()
                    && !value.is_empty()
                {
                    url = Some(replace_token(url_value, token, &value));
                }
            }
            McpRegistryInputKind::Header => {
                let header_name = field.header_name.clone().unwrap_or_else(|| field.label.clone());
                if let Some(token) = field.template_token.as_deref() {
                    let current = header_map.get(&header_name).cloned().unwrap_or_default();
                    if !value.is_empty() {
                        header_map.insert(header_name, replace_token(&current, token, &value));
                    } else if !field.required && current.contains(token) {
                        header_map.remove(&header_name);
                    }
                } else if !value.is_empty() {
                    header_map.insert(header_name, value);
                }
            }
            McpRegistryInputKind::Arg => {
                if let Some(token) = field.template_token.as_deref() {
                    if !token.is_empty() && !value.is_empty() {
                        for arg in &mut args {
                            if arg.contains(token) {
                                *arg = replace_token(arg, token, &value);
                            }
                        }
                    }
                } else if !value.is_empty() {
                    if let Some(flag) = field.flag.as_deref() {
                        args.push(flag.to_owned());
                    }
                    args.push(value);
                }
            }
        }
    }
    let headers: Vec<McpKeyValue> = header_map
        .into_iter()
        .filter(|(_, value)| !value.trim().is_empty())
        .map(|(name, value)| McpKeyValue { name, value })
        .collect();
    let stdio = option.transport == McpTransport::Stdio;
    McpServerInput {
        id: None,
        name: name.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&entry.suggested_name).to_owned(),
        scope,
        transport: option.transport,
        enabled: true,
        command: stdio.then(|| option.command.clone()).flatten(),
        args: if stdio { args } else { Vec::new() },
        env: if stdio { env } else { Vec::new() },
        url: (!stdio).then_some(url).flatten(),
        headers: if stdio { Vec::new() } else { headers },
        agents,
        registry_name: Some(entry.name.clone()),
        registry_url: Some(normalize_registry_base_url(registry_url)),
    }
}

/// `findInstalledRegistryServer` (mcpModel.ts:133-162): registry name,
/// then suggested/name match, then stdio command+args fingerprint.
pub fn find_installed_registry_server<'a>(
    servers: &'a [McpServer],
    entry: &McpRegistryServer,
    preferred_scope: Option<McpScope>,
) -> Option<&'a McpServer> {
    let standalone: Vec<&McpServer> = servers.iter().filter(|s| s.plugin_id.is_none()).collect();
    let mut by_scope = standalone.clone();
    if let Some(scope) = preferred_scope {
        by_scope.sort_by_key(|s| if s.scope == scope { 0 } else { 1 });
    }
    if let Some(found) = by_scope.iter().find(|s| s.registry_name.as_deref() == Some(entry.name.as_str())) {
        return Some(found);
    }
    if let Some(found) = by_scope.iter().find(|s| s.name == entry.suggested_name || s.name == entry.name) {
        return Some(found);
    }
    for opt in &entry.install_options {
        if opt.transport == McpTransport::Stdio
            && let Some(command) = opt.command.as_deref()
        {
            let joined = opt.args.join("\0");
            if let Some(found) = by_scope.iter().find(|s| {
                s.transport == McpTransport::Stdio
                    && s.command.as_deref() == Some(command)
                    && s.args.join("\0") == joined
            }) {
                return Some(found);
            }
        }
    }
    None
}

/// The Registry tab's state (McpRegistryBrowse's useState fold,
/// McpRegistryBrowse.tsx:88-119): pages append with seen-name dedup
/// and a repeated-cursor stop (fetchPage, :140-153).
#[derive(Default)]
pub struct RegistryModel {
    /// Active preset url or custom url (`activeRegistryUrl`).
    pub registry_url: String,
    pub items: Vec<McpRegistryServer>,
    pub next_cursor: Option<String>,
    pub total: Option<u64>,
    pub loading: bool,
    pub loading_more: bool,
    pub error: Option<String>,
    pub load_more_error: Option<String>,
    pub busy: Option<String>,
    /// Expanded registry rows (`expanded`, :100).
    pub expanded: Vec<String>,
}

impl RegistryModel {
    /// Appends a page, deduping by name (`fetchPage` :146-152); a repeated
    /// cursor stops auto-paging (:143).
    pub fn apply_page(&mut self, page: ide_agent::McpRegistryPage, append: bool, cursor: Option<&str>) {
        self.registry_url = page.registry_url;
        let returned = page.next_cursor.clone();
        self.next_cursor = if append && returned.as_deref() == cursor { None } else { returned };
        self.total = page.total;
        if !append {
            self.items = page.servers;
        } else {
            let seen: std::collections::HashSet<String> = self.items.iter().map(|s| s.name.clone()).collect();
            self.items.extend(page.servers.into_iter().filter(|s| !seen.contains(&s.name)));
        }
    }

    pub fn toggle_expanded(&mut self, name: &str) {
        match self.expanded.iter().position(|n| n == name) {
            Some(idx) => {
                self.expanded.remove(idx);
            }
            None => self.expanded.push(name.to_owned()),
        }
    }

    pub fn is_expanded(&self, name: &str) -> bool {
        self.expanded.iter().any(|n| n == name)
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
    /// Installed | Registry tabs (`mainTab`, McpServersPage.tsx:62).
    pub tab: McpMainTab,
    pub registry: RegistryModel,
    pub registry_query: String,
    /// The registry select's value: preset url or "" for custom
    /// (CUSTOM_REGISTRY_ID, McpRegistryBrowse.tsx:28).
    pub registry_source: String,
    pub registry_custom_url: String,
    pub install_scope: McpScope,
    /// The Configure dialog's (entry, option) pair, plus the per-field
    /// input values (`configuring`, McpRegistryBrowse.tsx:100).
    pub configuring: Option<(String, String)>,
    pub configure_values: Vec<(String, String)>,
    /// Add Server form open (Configure MCP Server, McpServersPage.tsx:1312).
    pub add_open: bool,
    /// Add from JSON… form open (McpServersPage.tsx:546's item + the
    /// editor dialog's JSON tab, :1248-1381).
    pub json_open: bool,
    add_name: Entity<InputState>,
    add_command: Entity<InputState>,
    add_url: Entity<InputState>,
    registry_search: Entity<InputState>,
    json_text: Entity<TextareaState>,
    configure_name: Entity<InputState>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    _load: Option<Task<()>>,
    _discover: Option<Task<()>>,
    _op: Option<Task<()>>,
    _registry: Option<Task<()>>,
    /// The in-flight registry search's RequestId (activeReqRef,
    /// McpRegistryBrowse.tsx:103).
    active_registry_request: Option<ide_core::RequestId>,
}

/// Installed | Registry (`MainTab`, McpServersPage.tsx:62).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum McpMainTab {
    #[default]
    Installed,
    Registry,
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
            tab: McpMainTab::Installed,
            registry: RegistryModel::default(),
            registry_query: String::new(),
            registry_source: MCP_REGISTRY_PRESETS[0].2.to_owned(),
            registry_custom_url: String::new(),
            install_scope: McpScope::User,
            configuring: None,
            configure_values: Vec::new(),
            add_open: false,
            json_open: false,
            add_name: cx.new(|cx| InputState::new(window, cx)),
            add_command: cx.new(|cx| InputState::new(window, cx)),
            add_url: cx.new(|cx| InputState::new(window, cx)),
            registry_search: cx.new(|cx| {
                InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search MCP registry...", &[]))
            }),
            json_text: cx.new(|cx| TextareaState::new(window, cx)),
            configure_name: cx.new(|cx| InputState::new(window, cx)),
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _load: None,
            _discover: None,
            _op: None,
            _registry: None,
            active_registry_request: None,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|page, cx| {
            page.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        // The search box: each change becomes the query and refetches
        // (the TS debounced effect, McpRegistryBrowse.tsx:171-184; the
        // debounce is dropped, one fetch per change).
        cx.subscribe(&page.registry_search, |page, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                page.registry_query = page.registry_search.read(cx).value().to_string();
                page.registry_fetch(None, cx);
            }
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

    /// `agent_mcp_registry_search` (mcpModel.ts searchRegistry), the
    /// Registry tab's page fetch (`fetchPage`, McpRegistryBrowse.tsx:
    /// 107-167); limit 30 like TS (:140), cancellable through the
    /// UI-allocated RequestId (cancelInFlight, :95-101).
    pub fn registry_fetch(&mut self, cursor: Option<String>, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        // cancelInFlight: the in-flight request is dropped so a new one wins
        // (McpRegistryBrowse.tsx:95-101); its Task is left to finish ignored.
        if let Some(previous) = self.active_registry_request.take() {
            host.cancel_request(previous);
        }
        let request = ipc::next_request_id();
        self.active_registry_request = Some(request);
        let registry_url = if self.registry_source.is_empty() {
            normalize_registry_base_url(&self.registry_custom_url)
        } else {
            self.registry_source.clone()
        };
        let query = self.registry_query.trim().to_owned();
        let append = cursor.is_some();
        let busy_cursor = cursor.clone();
        if append {
            self.registry.loading_more = true;
            self.registry.load_more_error = None;
        } else {
            self.registry.loading = true;
            self.registry.error = None;
            self.registry.load_more_error = None;
        }
        cx.notify();
        self._registry = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::agent::agent_mcp_registry_search(
                        &host,
                        Some(registry_url),
                        (!query.is_empty()).then_some(query),
                        cursor.clone(),
                        Some(30),
                        request,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                page.registry.loading = false;
                page.registry.loading_more = false;
                match result {
                    Ok(next) => page.registry.apply_page(next, append, busy_cursor.as_deref()),
                    Err(e) => {
                        if append {
                            page.registry.load_more_error = Some(e.to_string());
                        } else {
                            page.registry.error = Some(e.to_string());
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The registry select change (`selectRegistrySource`,
    /// McpRegistryBrowse.tsx:210-216): preset urls swap immediately and
    /// persist (empty string for the GitHub preset, like TS).
    pub fn select_registry_source(&mut self, source: &str, cx: &mut Context<Self>) {
        if source.is_empty() {
            return; // custom: applied through apply_custom_registry
        }
        self.registry_source = source.to_owned();
        self.registry.items.clear();
        self.registry_fetch(None, cx);
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let value = if source == MCP_REGISTRY_PRESETS[0].2 { String::new() } else { source.to_owned() };
        runtime.spawn_blocking(move || {
            let _ = ide_host::ops::project::settings_set(
                &host,
                WindowRegistry::MAIN,
                ide_workspace::settings::SettingsScope::Global,
                "agents.mcpRegistryUrl".to_owned(),
                format!("\"{}\"", value),
            );
        });
    }

    /// `applyCustomRegistry` (McpRegistryBrowse.tsx:150-166): fetch to
    /// verify, then persist the URL (saveRegistryUrl, mcpModel.ts:91-95).
    pub fn apply_custom_registry(&mut self, cx: &mut Context<Self>) {
        let clean = self.registry_custom_url.trim().to_owned();
        if clean.is_empty() {
            return;
        }
        self.registry_source = String::new();
        self.registry_custom_url = clean.clone();
        self.registry_fetch(None, cx);
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        runtime.spawn_blocking(move || {
            let _ = ide_host::ops::project::settings_set(
                &host,
                WindowRegistry::MAIN,
                ide_workspace::settings::SettingsScope::Global,
                "agents.mcpRegistryUrl".to_owned(),
                format!("\"{}\"", normalize_registry_base_url(&clean)),
            );
        });
    }

    /// One-click install (`runDirectInstall`, McpRegistryBrowse.tsx:
    /// 240-255): default values, effective scope, then `agent_mcp_save`.
    pub fn registry_install_direct(&mut self, entry_name: &str, cx: &mut Context<Self>) {
        let Some(entry) = self.registry.items.iter().find(|s| s.name == entry_name) else { return };
        let Some(option) = pick_default_install_option(entry) else { return };
        self.registry_install_option(entry_name, &option.id.clone(), cx);
    }

    /// The drawer's per-option install (McpRegistryBrowse.tsx:529-534):
    /// one-click when the option has no required inputs.
    pub fn registry_install_option(&mut self, entry_name: &str, option_id: &str, cx: &mut Context<Self>) {
        let Some(entry) = self.registry.items.iter().find(|s| s.name == entry_name) else { return };
        let Some(option) = entry.install_options.iter().find(|o| o.id == option_id) else { return };
        let values = initial_registry_input_values(option);
        let input = resolve_registry_install_input(
            entry,
            option,
            &values,
            self.install_scope,
            None,
            Vec::new(),
            &self.registry.registry_url,
        );
        self.registry.busy = Some(entry.name.clone());
        cx.notify();
        let notice_name = input.name.clone();
        let scope = input.scope;
        self.run_registry_save(input, Some((notice_name, scope)), cx);
    }

    /// Uninstall an installed registry entry (`runUninstall`, :257-267).
    pub fn registry_uninstall(&mut self, entry_name: &str, cx: &mut Context<Self>) {
        let Some(entry) = self.registry.items.iter().find(|s| s.name == entry_name) else { return };
        let Some(installed) =
            find_installed_registry_server(&self.model.servers, entry, Some(self.install_scope)).cloned()
        else {
            return;
        };
        self.registry.busy = Some(entry.name.clone());
        cx.notify();
        let removed_name = installed.name.clone();
        let host = ipc::host(cx);
        let id = installed.id;
        let runtime = ipc::host(cx).runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn_blocking(move || ide_host::ops::agent::agent_mcp_remove(&host, WindowRegistry::MAIN, id))
                .await
                .map_err(|e| ide_core::IdeError::internal(e.to_string()))
                .and_then(|r| r);
            this.update(cx, |page, cx| {
                page.registry.busy = None;
                match result {
                    Ok(servers) => {
                        page.model.seed(servers);
                        page.model.notice =
                            Some(i18n::text_catalogs(cx).tx("Uninstalled {name}.", &[("name", removed_name.as_str())]));
                    }
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Shared save path for registry installs: `agent_mcp_save` seeds the
    /// list and raises the Installed notice (McpServersPage.tsx:620-632).
    fn run_registry_save(&mut self, input: McpServerInput, notice: Option<(String, McpScope)>, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = ipc::host(cx).runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn_blocking(move || ide_host::ops::agent::agent_mcp_save(&host, WindowRegistry::MAIN, input))
                .await
                .map_err(|e| ide_core::IdeError::internal(e.to_string()))
                .and_then(|r| r);
            this.update(cx, |page, cx| {
                page.registry.busy = None;
                match result {
                    Ok(servers) => {
                        page.model.seed(servers);
                        if let Some((name, scope)) = notice {
                            let key = if scope == McpScope::Workspace {
                                "Installed {name} into Project MCP servers."
                            } else {
                                "Installed {name} into Global MCP servers."
                            };
                            page.model.notice = Some(i18n::text_catalogs(cx).tx(key, &[("name", name.as_str())]));
                        }
                    }
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Opens the Configure dialog for a non-one-click entry
    /// (`setConfiguring({entry, optionId})`, McpRegistryBrowse.tsx:471).
    pub fn open_configure(&mut self, entry_name: &str, option_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.registry.items.iter().find(|s| s.name == entry_name) else { return };
        let Some(option) = entry.install_options.iter().find(|o| o.id == option_id) else { return };
        self.configure_values = initial_registry_input_values(option);
        self.configuring = Some((entry.name.clone(), option.id.clone()));
        self.configure_name.update(cx, |state, cx| {
            state.set_value(entry.suggested_name.clone(), window, cx);
        });
        cx.notify();
    }

    /// The Configure dialog's submit (`submit`, McpRegistryBrowse.tsx:
    /// 715-742): name required, first missing required field reported.
    pub fn configure_submit(&mut self, cx: &mut Context<Self>) {
        let Some((entry_name, option_id)) = self.configuring.clone() else { return };
        let Some(entry) = self.registry.items.iter().find(|s| s.name == entry_name) else { return };
        let Some(option) = entry.install_options.iter().find(|o| o.id == option_id) else { return };
        let tx = i18n::text_catalogs(cx);
        let server_name = self.configure_name.read(cx).value().trim().to_string();
        if server_name.is_empty() {
            self.registry.error = Some(tx.tx("Server name is required", &[]));
            cx.notify();
            return;
        }
        if let Some(missing) = option.inputs.iter().find(|field| {
            field.required
                && !self.configure_values.iter().any(|(key, value)| key == &field.key && !value.trim().is_empty())
        }) {
            self.registry.error = Some(tx.tx("Required field missing: {name}", &[("name", missing.label.as_str())]));
            cx.notify();
            return;
        }
        self.registry.busy = Some(entry.name.clone());
        let input = resolve_registry_install_input(
            entry,
            option,
            &self.configure_values,
            self.install_scope,
            Some(&server_name),
            Vec::new(),
            &self.registry.registry_url,
        );
        self.configuring = None;
        self.registry.error = None;
        let notice = Some((input.name.clone(), input.scope));
        self.run_registry_save(input, notice, cx);
    }

    /// `agent_mcp_save_json` (the Add from JSON form, mcpModel.ts:62);
    /// workspace scope seeds the notice off the saved names (the op returns
    /// the saved list there, ops/agent.rs:1203).
    pub fn save_json(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let raw = self.json_text.read(cx).value().to_string();
        if raw.trim().is_empty() {
            return;
        }
        let scope = self.install_scope;
        self.json_open = false;
        let runtime = ipc::host(cx).runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn_blocking(move || {
                    ide_host::ops::agent::agent_mcp_save_json(&host, WindowRegistry::MAIN, scope, raw, None, Vec::new())
                })
                .await
                .map_err(|e| ide_core::IdeError::internal(e.to_string()))
                .and_then(|r| r);
            this.update(cx, |page, cx| {
                match result {
                    Ok(servers) => {
                        page.model.seed(servers.clone());
                        if scope == McpScope::Workspace && !servers.is_empty() {
                            let names = servers.iter().map(|s| s.name.clone()).collect::<Vec<_>>().join(", ");
                            page.model.notice =
                                Some(i18n::text_catalogs(cx).tx("Imported {name}.", &[("name", names.as_str())]));
                        }
                    }
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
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

    /// The Registry tab body (McpRegistryBrowse.tsx:380-555): rows with
    /// expand/details and Install/Uninstall actions, Load more at the end
    /// (the infinite scroll sentinel, :180-199, as an explicit button).
    fn render_registry(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut children: Vec<AnyElement> = Vec::new();
        if self.registry.loading {
            children.push(
                Label::new(tx.tx("Loading MCP registry…", &[]))
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted())
                    .into_any_element(),
            );
        } else if let Some(error) = self.registry.error.clone() {
            children.push(
                Label::new(error).text_size(px(typography.fs_small)).text_color(theme.danger()).into_any_element(),
            );
        } else if self.registry.items.is_empty() {
            let empty = if self.registry_query.trim().is_empty() {
                tx.tx("No MCP servers found in this registry.", &[])
            } else {
                tx.tx("No MCP servers matching “{query}”.", &[("query", self.registry_query.trim())])
            };
            children.push(
                Label::new(empty).text_size(px(typography.fs_ui)).text_color(theme.ink_faint()).into_any_element(),
            );
        } else {
            if let Some(total) = self.registry.total {
                children.push(
                    Label::new(tx.tx("{count} servers", &[("count", &total.to_string())]))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted())
                        .into_any_element(),
                );
            }
            for (idx, entry) in self.registry.items.iter().enumerate() {
                children.push(self.render_registry_row(entry, idx, cx));
            }
            if let Some(cursor) = self.registry.next_cursor.clone() {
                let loading_more = self.registry.loading_more;
                children.push(
                    div()
                        .id("mcp-load-more")
                        .p(px(spacing.one))
                        .flex()
                        .justify_center()
                        .child(
                            Button::new("mcp-load-more-btn")
                                .label(if loading_more { tx.tx("Loading…", &[]) } else { tx.tx("Load more", &[]) })
                                .small()
                                .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                                    page.registry_fetch(Some(cursor.clone()), cx);
                                })),
                        )
                        .into_any_element(),
                );
            }
        }
        div()
            .id("mcp-registry-list")
            .track_scroll(&self.scroll)
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .p(px(spacing.two))
            .gap(px(spacing.half))
            .children(children)
            .into_any_element()
    }

    /// One registry row (McpRegistryBrowse.tsx:400-478).
    fn render_registry_row(&self, entry: &McpRegistryServer, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let name = entry.name.clone();
        let expanded = self.registry.is_expanded(&entry.name);
        let installed = find_installed_registry_server(&self.model.servers, entry, Some(self.install_scope));
        let busy = self.registry.busy.as_deref() == Some(entry.name.as_str());
        let primary = pick_default_install_option(entry);
        let one_click = can_one_click_install(entry);
        // The row: header line always, drawer when expanded (:397, :489).
        let mut header = div()
            .id(("mcp-registry-row-header", idx))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(ROW_HEIGHT))
            .when(!expanded, |el| el.rounded(px(5.0)))
            .overflow_hidden()
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                page.registry.toggle_expanded(&name.clone());
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        Label::new(entry.display_name.clone())
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.palette.fg_strong),
                    )
                    .when_some(
                        (!entry.description.is_empty()).then(|| entry.description.clone()),
                        |el, description| {
                            el.child(
                                Label::new(description)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                        },
                    ),
            );
        if let Some(option) = primary.as_ref() {
            header = header.child(
                Label::new(transport_upper(option.transport))
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_muted()),
            );
        }
        if !entry.version.is_empty() {
            header = header.child(
                Label::new(format!("v{}", entry.version))
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint()),
            );
        }
        if let Some(stars) = entry.stars.filter(|stars| *stars > 0) {
            header = header.child(
                Label::new(format_star_count(stars)).text_size(px(typography.fs_tiny)).text_color(theme.ink_faint()),
            );
        }
        if let Some(installed) = installed {
            let key = if installed.scope == McpScope::Workspace { "Installed (Project)" } else { "Installed" };
            header =
                header.child(Label::new(tx.tx(key, &[])).text_size(px(typography.fs_tiny)).text_color(theme.accent()));
        }
        if let Some(option) = primary.as_ref()
            && !option.runtime_available
            && let Some(command) = option.command.as_deref()
        {
            header = header.child(
                Label::new(tx.tx("Needs {cmd}", &[("cmd", command)]))
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.danger()),
            );
        }
        if busy {
            // Row action disabled while its op runs (`busyKey`, :245).
        } else if installed.is_some() {
            let name = entry.name.clone();
            header = header.child(
                Button::new(("mcp-registry-uninstall", idx)).label(tx.tx("Uninstall", &[])).small().on_click(
                    cx.listener(move |page, _: &ClickEvent, _, cx| {
                        page.registry_uninstall(&name.clone(), cx);
                    }),
                ),
            );
        } else if let Some(option) = primary.as_ref() {
            let name = entry.name.clone();
            let option_id = option.id.clone();
            if one_click {
                header = header.child(
                    Button::new(("mcp-registry-install", idx)).label(tx.tx("Install", &[])).small().primary().on_click(
                        cx.listener(move |page, _: &ClickEvent, _, cx| {
                            page.registry_install_direct(&name.clone(), cx);
                        }),
                    ),
                );
            } else {
                header = header.child(
                    Button::new(("mcp-registry-install-config", idx))
                        .label(tx.tx("Install…", &[]))
                        .small()
                        .primary()
                        .on_click(cx.listener(move |page, _: &ClickEvent, window, cx| {
                            page.open_configure(&name.clone(), &option_id.clone(), window, cx);
                        })),
                );
            }
        } else {
            header = header.child(
                Label::new(tx.tx("Manual setup", &[])).text_size(px(typography.fs_tiny)).text_color(theme.ink_faint()),
            );
        }
        let mut el = div()
            .id(("mcp-registry-row", idx))
            .flex()
            .flex_col()
            .when(expanded, |el| el.rounded(px(5.0)))
            .child(header);
        if expanded {
            // The drawer (`isExpanded && …`, :489-545): the meta grid, then
            // every install option with its own install button.
            let mut drawer = div()
                .id(("mcp-registry-drawer", idx))
                .px(px(spacing.two))
                .pb(px(spacing.one))
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    div()
                        .flex()
                        .gap(px(spacing.one))
                        .child(
                            Label::new(tx.tx("Registry ID", &[]))
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_muted()),
                        )
                        .child(
                            Label::new(entry.name.clone())
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        ),
                );
            if let Some(publisher) = entry.publisher.as_deref() {
                drawer = drawer.child(
                    div()
                        .flex()
                        .gap(px(spacing.one))
                        .child(
                            Label::new(tx.tx("Publisher", &[]))
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_muted()),
                        )
                        .child(Label::new(publisher).text_size(px(typography.fs_tiny)).text_color(theme.ink_faint())),
                );
            }
            if let Some(license) = entry.license.as_deref() {
                drawer = drawer.child(
                    div()
                        .flex()
                        .gap(px(spacing.one))
                        .child(
                            Label::new(tx.tx("License", &[]))
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_muted()),
                        )
                        .child(Label::new(license).text_size(px(typography.fs_tiny)).text_color(theme.ink_faint())),
                );
            }
            for (option_idx, option) in entry.install_options.iter().enumerate() {
                let name = entry.name.clone();
                let option_id = option.id.clone();
                let option_one_click = option.runtime_available && option.inputs.iter().all(|f| !f.required);
                let row_key = idx * 100 + option_idx;
                let mut option_row = div()
                    .id(("mcp-registry-option", row_key))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(Label::new(option.label.clone()).text_size(px(typography.fs_small)).text_color(theme.ink()))
                    .child(
                        Label::new(format_option_preview(option))
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_faint()),
                    );
                if !installed.is_some()
                    && let Some(command) = option.command.as_deref()
                    && !option.runtime_available
                {
                    option_row = option_row.child(
                        Label::new(tx.tx("Missing {cmd} on PATH", &[("cmd", command)]))
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.danger()),
                    );
                }
                if !option.inputs.is_empty() {
                    option_row = option_row.child(
                        Label::new(tx.tx("{count} inputs", &[("count", &option.inputs.len().to_string())]))
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_muted()),
                    );
                }
                if installed.is_none() && !busy {
                    if option_one_click {
                        option_row = option_row.child(
                            Button::new(("mcp-registry-option-install", row_key))
                                .label(tx.tx("Install", &[]))
                                .small()
                                .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                                    page.registry_install_option(&name.clone(), &option_id.clone(), cx);
                                })),
                        );
                    } else {
                        option_row = option_row.child(
                            Button::new(("mcp-registry-option-config", row_key))
                                .label(tx.tx("Install…", &[]))
                                .small()
                                .on_click(cx.listener(move |page, _: &ClickEvent, window, cx| {
                                    page.open_configure(&name.clone(), &option_id.clone(), window, cx);
                                })),
                        );
                    }
                }
                drawer = drawer.child(option_row);
            }
            el = el.child(drawer);
        }
        el.into_any_element()
    }

    /// The Add from JSON form (the editor dialog's JSON tab,
    /// McpServersPage.tsx:1248-1381).
    fn render_json_dialog(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        div()
            .id("mcp-json-dialog")
            .absolute()
            .top(px(40.0))
            .right(px(spacing.two))
            .w(px(440.0))
            .p(px(spacing.two))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .bg(theme.palette.bg_dialog)
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .shadow_sm()
            .child(Label::new(tx.tx("Add from JSON…", &[])).text_size(px(typography.fs_ui)).text_color(theme.ink()))
            .child(Textarea::new(&self.json_text))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(spacing.one))
                    .child(Button::new("mcp-json-cancel").label(tx.tx("Cancel", &[])).small().on_click(cx.listener(
                        |page, _: &ClickEvent, _, cx| {
                            page.json_open = false;
                            cx.notify();
                        },
                    )))
                    .child(
                        Button::new("mcp-json-save")
                            .label(tx.tx("Create", &[]))
                            .small()
                            .primary()
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.save_json(cx))),
                    ),
            )
            .into_any_element()
    }

    /// The Configure dialog (Install MCP Server — {name},
    /// McpRegistryBrowse.tsx:748-935).
    fn render_configure(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let Some((entry_name, option_id)) = self.configuring.as_ref() else {
            return div().into_any_element();
        };
        let Some(entry) = self.registry.items.iter().find(|s| &s.name == entry_name) else {
            return div().into_any_element();
        };
        let Some(option) = entry.install_options.iter().find(|o| &o.id == option_id) else {
            return div().into_any_element();
        };
        let field = |label: String, input: &Entity<InputState>| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(Label::new(label).text_size(px(typography.fs_small)).text_color(theme.ink_secondary()))
                .child(Input::new(input).h(px(26.0)).bordered(true))
        };
        div()
            .id("mcp-configure-dialog")
            .absolute()
            .top(px(40.0))
            .right(px(spacing.two))
            .w(px(440.0))
            .p(px(spacing.two))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .bg(theme.palette.bg_dialog)
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .shadow_sm()
            .child(
                Label::new(tx.tx("Install MCP Server — {name}", &[("name", entry.display_name.as_str())]))
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(field(tx.tx("Name:", &[]), &self.configure_name))
            .children(option.inputs.iter().map(|input| {
                let label = if input.required { format!("{}*", input.label) } else { input.label.clone() };
                Label::new(label).text_size(px(typography.fs_small)).text_color(theme.ink_secondary())
            }))
            .when_some(self.registry.error.clone(), |el, err| {
                el.child(Label::new(err).text_size(px(typography.fs_small)).text_color(theme.danger()))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(spacing.one))
                    .child(Button::new("mcp-configure-cancel").label(tx.tx("Cancel", &[])).small().on_click(
                        cx.listener(|page, _: &ClickEvent, _, cx| {
                            page.configuring = None;
                            cx.notify();
                        }),
                    ))
                    .child(
                        Button::new("mcp-configure-install")
                            .label(tx.tx("Install", &[]))
                            .small()
                            .primary()
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.configure_submit(cx))),
                    ),
            )
            .into_any_element()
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

        let body: AnyElement = if self.tab == McpMainTab::Registry {
            self.render_registry(cx)
        } else if self.model.loading {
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

        // The Installed | Registry tabs (McpServersPage.tsx:574-592).
        let tabs = div()
            .id("mcp-tabs")
            .p(px(spacing.one))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .child(
                Button::new("mcp-tab-installed")
                    .label(tx.tx("Installed", &[]))
                    .small()
                    .when(self.tab == McpMainTab::Installed, |el| el.primary())
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                        page.tab = McpMainTab::Installed;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("mcp-tab-registry")
                    .label(tx.tx("Registry", &[]))
                    .small()
                    .when(self.tab == McpMainTab::Registry, |el| el.primary())
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                        page.tab = McpMainTab::Registry;
                        if page.registry.items.is_empty() {
                            page.registry_fetch(None, cx);
                        }
                        cx.notify();
                    })),
            );

        // The toolbar differs per tab: Installed keeps the Add/Import actions
        // (:540-562); Registry shows the search + source/scope pickers
        // (McpRegistryBrowse.tsx:282-349).
        let toolbar = if self.tab == McpMainTab::Registry {
            div()
                .id("mcp-registry-toolbar")
                .p(px(spacing.one))
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .child(Input::new(&self.registry_search).w(px(200.0)).bordered(true))
                .child(
                    Button::new("mcp-registry-source")
                        .label(if self.registry_source.is_empty() {
                            tx.tx("Custom Registry…", &[])
                        } else {
                            MCP_REGISTRY_PRESETS
                                .iter()
                                .find(|(_, _, url)| *url == self.registry_source)
                                .map(|(_, label, _)| tx.tx(label, &[]))
                                .unwrap_or_else(|| self.registry_source.clone())
                        })
                        .small()
                        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                            // Cycles GitHub -> Official -> Custom, the TS Select.
                            page.registry_source = match page.registry_source.as_str() {
                                url if url == MCP_REGISTRY_PRESETS[0].2 => MCP_REGISTRY_PRESETS[1].2.to_owned(),
                                url if url == MCP_REGISTRY_PRESETS[1].2 => String::new(),
                                _ => MCP_REGISTRY_PRESETS[0].2.to_owned(),
                            };
                            page.registry.items.clear();
                            if !page.registry_source.is_empty() {
                                page.registry_fetch(None, cx);
                            }
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("mcp-install-scope")
                        .label(if self.install_scope == McpScope::Workspace {
                            tx.tx("This project", &[])
                        } else {
                            tx.tx("Global", &[])
                        })
                        .small()
                        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                            page.install_scope = if page.install_scope == McpScope::Workspace {
                                McpScope::User
                            } else {
                                McpScope::Workspace
                            };
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("mcp-registry-refresh")
                        .icon(IconName::RefreshCw)
                        .accessibility_label(tx.tx("Refresh registry", &[]))
                        .tooltip(tx.tx("Refresh registry", &[]))
                        .xsmall()
                        .compact()
                        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.registry_fetch(None, cx))),
                )
        } else {
            div()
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
                .child(Button::new("mcp-add-json").label(tx.tx("Add from JSON…", &[])).small().on_click(cx.listener(
                    |page, _: &ClickEvent, _, cx| {
                        page.json_open = true;
                        cx.notify();
                    },
                )))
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
                })
        };

        div()
            .id("mcp-servers-page")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(tabs)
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
                    .when(self.add_open, |el| el.child(self.render_add(cx)))
                    .when(self.json_open, |el| el.child(self.render_json_dialog(cx)))
                    .when(self.configuring.is_some(), |el| el.child(self.render_configure(cx))),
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

    fn registry_entry(name: &str, suggested: &str, options: Vec<McpRegistryInstallOption>) -> McpRegistryServer {
        McpRegistryServer {
            name: name.to_owned(),
            display_name: name.to_owned(),
            suggested_name: suggested.to_owned(),
            description: String::new(),
            version: "1.0".into(),
            publisher: None,
            icon_url: None,
            icon_dark_url: None,
            repository_url: None,
            website_url: None,
            license: None,
            stars: Some(1200),
            install_options: options,
        }
    }

    fn registry_option(id: &str, runtime: bool, inputs: Vec<McpRegistryInputField>) -> McpRegistryInstallOption {
        McpRegistryInstallOption {
            id: id.to_owned(),
            label: "npm (npx)".into(),
            transport: McpTransport::Stdio,
            registry_type: "npm".into(),
            package_identifier: None,
            command: Some("npx".into()),
            args: vec!["-y".into(), "pkg".into()],
            url: None,
            headers: Vec::new(),
            inputs,
            runtime_available: runtime,
        }
    }

    #[test]
    fn star_count_formats_ts_exact() {
        assert_eq!(format_star_count(999), "999");
        assert_eq!(format_star_count(1200), "1.2k");
        assert_eq!(format_star_count(2_500_000), "2.5M");
    }

    #[test]
    fn one_click_needs_single_runtime_available_option() {
        let inputs = vec![McpRegistryInputField {
            key: "k".into(),
            label: "K".into(),
            kind: McpRegistryInputKind::Env,
            description: None,
            required: false,
            secret: false,
            default_value: None,
            placeholder: None,
            choices: Vec::new(),
            header_name: None,
            flag: None,
            template_token: None,
        }];
        assert!(can_one_click_install(&registry_entry("a", "a", vec![registry_option("npm", true, Vec::new())])));
        assert!(!can_one_click_install(&registry_entry(
            "a",
            "a",
            vec![registry_option("npm", true, inputs.clone()), registry_option("uv", true, Vec::new())]
        )));
        assert!(!can_one_click_install(&registry_entry("a", "a", vec![registry_option("npm", false, Vec::new())])));
    }

    #[test]
    fn registry_page_dedup_and_repeated_cursor_stop() {
        let mut model = RegistryModel::default();
        let page = |cursor: Option<&str>| ide_agent::McpRegistryPage {
            registry_url: "https://api.mcp.github.com".into(),
            servers: vec![registry_entry("a", "a", Vec::new())],
            next_cursor: cursor.map(str::to_owned),
            total: Some(2),
        };
        model.apply_page(page(Some("c1")), false, None);
        assert_eq!(model.items.len(), 1);
        assert_eq!(model.next_cursor.as_deref(), Some("c1"));
        model.apply_page(page(Some("c1")), true, Some("c1"));
        assert_eq!(model.items.len(), 1, "same name deduped");
        assert_eq!(model.next_cursor, None, "repeated cursor stops paging");
    }

    #[test]
    fn resolve_registry_input_fills_env_and_registry_fields() {
        let entry = registry_entry("microsoft/playwright-mcp", "playwright-mcp", Vec::new());
        let option = registry_option("npm", true, Vec::new());
        let input = resolve_registry_install_input(
            &entry,
            &option,
            &[],
            McpScope::User,
            Some(" pw "),
            Vec::new(),
            "https://api.mcp.github.com/",
        );
        assert_eq!(input.name, "pw");
        assert_eq!(input.command.as_deref(), Some("npx"));
        assert_eq!(input.args, vec!["-y", "pkg"]);
        assert_eq!(input.registry_name.as_deref(), Some("microsoft/playwright-mcp"));
        assert_eq!(input.registry_url.as_deref(), Some("https://api.mcp.github.com"));
        assert!(input.url.is_none());
    }

    #[test]
    fn find_installed_matches_registry_name_then_fingerprint() {
        let entry = registry_entry("x/y", "y", Vec::new());
        let by_name = server("user:y", "y", McpScope::User, true);
        assert_eq!(
            find_installed_registry_server(&[by_name.clone()][..], &entry, None).map(|s| s.id.clone()),
            Some("user:y".into())
        );
        let mut fingerprinted = server("user:other", "other", McpScope::User, true);
        fingerprinted.command = Some("npx".into());
        fingerprinted.args = vec!["-y".into(), "pkg".into()];
        let entry_fp = registry_entry("x/fp", "fp", vec![registry_option("npm", true, Vec::new())]);
        assert_eq!(
            find_installed_registry_server(&[fingerprinted], &entry_fp, None).map(|s| s.id.clone()),
            Some("user:other".into())
        );
        assert!(
            find_installed_registry_server(&[server("user:zz", "zz", McpScope::User, true)], &entry, None).is_none()
        );
    }

    #[test]
    fn normalize_registry_url_trims_and_defaults() {
        assert_eq!(normalize_registry_base_url(""), MCP_REGISTRY_PRESETS[0].2);
        assert_eq!(normalize_registry_base_url("https://r.example//"), "https://r.example");
    }

    #[test]
    fn expanded_rows_toggle() {
        let mut model = RegistryModel::default();
        model.toggle_expanded("a");
        assert!(model.is_expanded("a"));
        model.toggle_expanded("a");
        assert!(!model.is_expanded("a"));
    }
}
