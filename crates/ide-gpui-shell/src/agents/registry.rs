//! Settings › Agents › Coding Agents and Agent Plugins: the
//! `AgentRegistryPage.tsx` (AgentList.tsx) and `AgentPluginsPage.tsx`
//! ports (page ids agents.list / agents.plugins, model.ts:16/:20).
//! GPUI-free models; host ops (`agent_registry_*` ops/agent.rs:342-443,
//! `agent_plugins_*` :2059-2243) run on the host runtime. The plugins page
//! reads the wired PluginHost-backed catalog through `agent_plugins_list`
//! (B0's wiring); nothing touches PluginHost directly here. Registration:
//! `REGISTRY_SETTINGS_PAGE` + `PLUGINS_SETTINGS_PAGE` + rhino wires the
//! known-settings-page list.

use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Disableable as _, IconName, Sizable as _};
use gpui_kit::gpui::AnyElement;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_agent::registry::{RegistryAgent, RegistryDistribution};
use ide_agent::{AgentCliOffer, AgentCliUpdateResult};
use ide_agent::{AgentPluginCatalog, AgentPluginSource, AgentPluginState, McpScope};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;

/// The Coding Agents (ACP registry) settings page id (TS model.ts:16).
pub const REGISTRY_SETTINGS_PAGE: &str = "agents.list";
/// The Agent Plugins settings page id (TS model.ts:20).
pub const PLUGINS_SETTINGS_PAGE: &str = "agents.plugins";

/// Row height, the MasterRow (AgentMasterDetail.module.css).
const ROW_HEIGHT: f32 = 30.0;

/// Distribution label (DISTRIBUTION_LABEL, registry.ts:104-108).
pub fn distribution_label(distribution: RegistryDistribution) -> &'static str {
    match distribution {
        RegistryDistribution::Binary => "Binary",
        RegistryDistribution::Npx => "npm",
        RegistryDistribution::Uvx => "uv",
    }
}

/// Featured registry ids, familiarity order (FEATURED, registry.ts:130-146).
const FEATURED: [&str; 16] = [
    "copilot",
    "gemini",
    "cursor",
    "opencode",
    "amp-acp",
    "devin",
    "factory-droid",
    "junie",
    "cline",
    "kilo",
    "antigravity-acp",
    "grok-build",
    "qoder",
    "pi-acp",
    "poolside",
    "deepagents",
];

/// GPUI-free registry model: sorted list, search, selection
/// (registry.ts sortAgents/matchesQuery/rowActions).
#[derive(Default)]
pub struct RegistryModel {
    pub agents: Vec<RegistryAgent>,
    /// `agent_providers`'s list (AgentList.tsx:220 backend.providers): the
    /// builtin providers whose CLI section the detail pane may carry.
    pub providers: Vec<ide_agent::AgentProvider>,
    pub loading: bool,
    pub error: Option<String>,
    /// Registry-unreachable warning (AgentRegistry.warning).
    pub warning: Option<String>,
    pub query: String,
    pub selected: Option<String>,
    /// Install lines streamed from the install channel (AgentList's
    /// progress rows).
    pub progress: Option<(String, String)>,
}

impl RegistryModel {
    pub fn seed(&mut self, agents: Vec<RegistryAgent>, warning: Option<String>) {
        self.warning = warning;
        self.agents = sort_agents(agents);
        if self.selected.as_deref().is_none_or(|id| !self.agents.iter().any(|a| a.id == id)) {
            self.selected = self.agents.first().map(|a| a.id.clone());
        }
        self.agents = sort_agents(self.agents.clone());
        self.clamp_selection();
    }

    pub fn seed_error(&mut self, message: String) {
        self.error = Some(message);
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into().to_lowercase();
        self.clamp_selection();
    }

    /// Every query word occurs in name/id/description/authors
    /// (matchesQuery, registry.ts:120-126).
    fn matches(&self, agent: &RegistryAgent) -> bool {
        let words: Vec<&str> = self.query.split_whitespace().filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            return true;
        }
        let text =
            format!("{} {} {} {}", agent.name, agent.id, agent.description, agent.authors.join(" ")).to_lowercase();
        words.iter().all(|w| text.contains(w))
    }

    /// The sorted filtered rows (sortAgents, registry.ts:149-157: installed
    /// first, then featured, then name).
    pub fn rows(&self) -> Vec<&RegistryAgent> {
        self.agents.iter().filter(|a| self.matches(a)).collect()
    }

    fn clamp_selection(&mut self) {
        let visible: Vec<String> = self.rows().iter().map(|a| a.id.clone()).collect();
        if let Some(selected) = &self.selected
            && visible.contains(selected)
        {
            return;
        }
        self.selected = visible.first().cloned();
    }

    /// The selected agent (detail pane's subject).
    pub fn selected_agent(&self) -> Option<&RegistryAgent> {
        self.agents.iter().find(|a| Some(a.id.as_str()) == self.selected.as_deref())
    }

    /// The selected agent's provider, when this machine knows one
    /// (AgentList.tsx:96 `provider` of the selected row).
    pub fn selected_provider(&self) -> Option<&ide_agent::AgentProvider> {
        let id = self.selected.as_deref()?;
        self.providers.iter().find(|p| p.id == id)
    }

    /// The list after `id` was installed at its current version
    /// (afterInstall, registry.ts:163-165).
    pub fn after_install(agents: Vec<RegistryAgent>, id: &str) -> Vec<RegistryAgent> {
        agents
            .into_iter()
            .map(|mut a| {
                if a.id == id {
                    a.installed = Some(a.version.clone());
                    a.update = false;
                }
                a
            })
            .collect()
    }

    /// The list after `id` was removed (afterRemove, registry.ts:167-171):
    /// non-installable leftovers drop out.
    pub fn after_remove(agents: Vec<RegistryAgent>, id: &str) -> Vec<RegistryAgent> {
        agents
            .into_iter()
            .map(|mut a| {
                if a.id == id {
                    a.installed = None;
                    a.update = false;
                }
                a
            })
            .filter(|a| a.installed.is_some() || a.distribution.is_some())
            .collect()
    }
}

/// Installed first, then featured order, then name (sortAgents,
/// registry.ts:149-157).
pub fn sort_agents(agents: Vec<RegistryAgent>) -> Vec<RegistryAgent> {
    let mut out = agents;
    out.sort_by(|a, b| {
        let rank = |a: &RegistryAgent| {
            let featured = FEATURED.iter().position(|id| *id == a.id).unwrap_or(FEATURED.len());
            (!a.installed.is_some(), featured)
        };
        let (ia, fa) = rank(a);
        let (ib, fb) = rank(b);
        ia.cmp(&ib).then(fa.cmp(&fb)).then(a.name.cmp(&b.name))
    });
    out
}

/// The agent-CLI section state of one selected provider (AgentCli.tsx's
/// AgentCliUpdate: busy kind, check/update result, error line).
#[derive(Debug, Default, PartialEq)]
pub struct CliSectionState {
    /// "check" | "update" | "remove" while an op runs (busy's union).
    pub busy: Option<&'static str>,
    /// The provider the state was computed for; a selection change resets.
    pub provider: Option<String>,
    pub result: Option<AgentCliUpdateResult>,
    pub error: Option<String>,
    /// The in-flight request, cancellable (AgentCli.tsx's active ref).
    pub request: Option<ide_core::RequestId>,
}

/// Whether the provider row carries the CLI version section (AgentList.tsx:1227
/// `agent.installed && agent.canCheckCliUpdate`).
pub fn cli_section_visible(provider: &ide_agent::AgentProvider) -> bool {
    provider.installed && provider.can_check_cli_update
}

/// Whether the Remove OpenIDEA copy button renders (AgentList.tsx:1232
/// `managed={usesManagedCli(agent)}`, AgentList.tsx:1030-1036: a builtin,
/// installed, command not overridden, running something other than the
/// default program, i.e. the IDE-managed prefix).
pub fn uses_managed_cli(provider: &ide_agent::AgentProvider) -> bool {
    provider.source == ide_agent::AgentSource::Builtin
        && provider.installed
        && !provider.command_overridden
        && provider.default_program.as_deref() != Some(provider.program.as_str())
}

/// The one-line status of a finished check/update (AgentCli.tsx:250-300
/// result paragraphs, tx templates). `None` for the error status, which
/// renders through the error line instead (AgentCli.tsx:303-305).
pub fn cli_status_line(result: &AgentCliUpdateResult) -> Option<String> {
    match result {
        AgentCliUpdateResult::Available(offer) => {
            Some(format!("Installed: {} · npm latest: {} · {}", offer.current, offer.latest, offer.prefix.display()))
        }
        // AgentCli.tsx:263-266.
        AgentCliUpdateResult::InstallManaged(offer) => Some(format!(
            "Installed: {} · npm latest: {}. OpenIDEA can install and manage {} at {}.",
            offer.current,
            offer.latest,
            offer.latest,
            offer.prefix.display()
        )),
        AgentCliUpdateResult::Permission { current, latest, prefix, .. } => Some(format!(
            "Installed: {} · npm latest: {}. No write permission for the npm installation at {}.",
            current,
            latest,
            prefix.display()
        )),
        AgentCliUpdateResult::Current { current } => Some(format!("Installed: {current} · No newer npm release.")),
        AgentCliUpdateResult::Channel { current } => {
            Some(format!("Installed: {current}. Use your installer to manage this release channel."))
        }
        AgentCliUpdateResult::Updated { current } => {
            Some(format!("Updated to {current}. New sessions will use this version."))
        }
        // AgentCli.tsx:284-293: both versions, current only, or bare.
        AgentCliUpdateResult::Unmanaged { current: Some(current), latest: Some(latest) } => Some(format!(
            "Installed: {} · npm latest: {}. This is not a global npm install OpenIDEA can update. Use its original installer.",
            current, latest
        )),
        AgentCliUpdateResult::Unmanaged { current: Some(current), latest: None } => Some(format!(
            "Installed: {}. This is not a global npm install OpenIDEA can update. Use its original installer.",
            current
        )),
        AgentCliUpdateResult::Unmanaged { current: None, .. } => {
            Some("This is not a global npm install OpenIDEA can update. Use its original installer.".to_string())
        }
        AgentCliUpdateResult::Error { .. } => None,
    }
}

/// The error-status reply line (AgentCli.tsx:303-305), rendered through
/// the error paragraph like `error`.
pub fn cli_status_error(result: &AgentCliUpdateResult) -> Option<String> {
    match result {
        AgentCliUpdateResult::Error { code } => Some(format!("npm could not complete the operation ({code}).")),
        _ => None,
    }
}

/// What the registry page asks the shell to do (openAgentSettingsFile,
/// AgentList.tsx's reveal links).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryPageEvent {
    OpenFile(String),
}

impl EventEmitter<RegistryPageEvent> for RegistryPage {}

/// Settings › Agents › Coding Agents (AgentRegistryPage + AgentList).
pub struct RegistryPage {
    theme: IslandsTheme,
    pub model: RegistryModel,
    search: Entity<InputState>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    /// The selected provider's CLI section (AgentCli.tsx), if it has one.
    pub cli: CliSectionState,
    _load: Option<Task<()>>,
    _op: Option<Task<()>>,
    _cli_op: Option<Task<()>>,
}

/// Convenience constructor; the settings-surface registration is rhino's
/// hunk.
pub fn registry_page(window: &mut Window, cx: &mut App) -> Entity<RegistryPage> {
    cx.new(|cx| RegistryPage::new(window, cx))
}

impl RegistryPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: RegistryModel::default(),
            search: cx
                .new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search agents", &[]))),
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            cli: CliSectionState::default(),
            _load: None,
            _op: None,
            _cli_op: None,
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

    /// `agent_registry_list` (registry.ts list) on the host runtime; the
    /// UI-allocated RequestId rides ipc's next id, cancellable like TS.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let host2 = host.clone();
        let runtime = host.runtime.clone();
        let request = ipc::next_request_id();
        self.model.loading = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            // backend.providers() (AgentList.tsx:220): the builtin and
            // custom providers, for the selected row's CLI section.
            let providers = runtime
                .spawn(async move { ide_host::ops::agent::agent_providers(&host2, WindowRegistry::MAIN).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let result = runtime
                .spawn(async move { ide_host::ops::agent::agent_registry_list(&host, request).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                page.model.loading = false;
                if let Ok(providers) = providers {
                    page.model.providers = providers;
                }
                match result {
                    Ok(registry) => page.model.seed(registry.agents, registry.warning),
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `agent_registry_install` (AgentList.tsx:672 Install). Progress rides
    /// the Channel; the shell already shows host Task events in the status
    /// area, so the page only folds the result back into the list.
    pub fn install(&mut self, id: &str, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let request = ipc::next_request_id();
        let id = id.to_owned();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn({
                    let id = id.clone();
                    async move {
                        let channel = ide_host::ops::Channel::new(|event| {
                            let _ = event;
                        });
                        ide_host::ops::agent::agent_registry_install(&host, id, request, channel).await
                    }
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                match result {
                    Ok(()) => {
                        page.model.agents = RegistryModel::after_install(page.model.agents.clone(), &id);
                    }
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `agent_registry_remove` (AgentList.tsx:403 Remove).
    pub fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let id = id.to_owned();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn({
                    let id = id.clone();
                    async move { ide_host::ops::agent::agent_registry_remove(&host, id).await }
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                match result {
                    Ok(()) => page.model.agents = RegistryModel::after_remove(page.model.agents.clone(), &id),
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `agent_cli_update_check` (AgentCli.tsx:158 check without an offer):
    /// the UI-allocated RequestId is cancellable via `cli_cancel`, and the
    /// state resets when the selection moves to another provider
    /// (AgentCli.tsx:141-150, prevProgram).
    pub fn cli_check(&mut self, provider: &str, cx: &mut Context<Self>) {
        self.cli_run(provider, None, cx);
    }

    /// `agent_cli_update` (AgentCli.tsx:158 check with an offer: Update /
    /// Install in OpenIDEA).
    pub fn cli_update(&mut self, provider: &str, offer: AgentCliOffer, cx: &mut Context<Self>) {
        self.cli_run(provider, Some(offer), cx);
    }

    fn cli_run(&mut self, provider: &str, offer: Option<AgentCliOffer>, cx: &mut Context<Self>) {
        if self.cli.busy.is_some() {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let request = ipc::next_request_id();
        let id = provider.to_owned();
        let provider_label = provider.to_owned();
        self.cli.busy = Some(if offer.is_some() { "update" } else { "check" });
        self.cli.provider = Some(id.clone());
        self.cli.result = None;
        self.cli.error = None;
        self.cli.request = Some(request);
        cx.notify();
        self._cli_op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn({
                    let id = id.clone();
                    let offer = offer.clone();
                    async move {
                        match &offer {
                            Some(offer) => {
                                ide_host::ops::agent::agent_cli_update(
                                    &host,
                                    WindowRegistry::MAIN,
                                    id,
                                    offer.clone(),
                                    request,
                                )
                                .await
                            }
                            None => {
                                ide_host::ops::agent::agent_cli_update_check(&host, WindowRegistry::MAIN, id, request)
                                    .await
                            }
                        }
                    }
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                if page.cli.provider.as_deref() == Some(provider_label.as_str()) {
                    page.cli.busy = None;
                    page.cli.request = None;
                    match result {
                        Ok(reply) => page.cli.result = Some(reply),
                        // An update for this agent is already running
                        // (AgentCli.tsx:180-185, the alreadyExists kind).
                        Err(e) if e.kind == ide_core::error::ErrorKind::AlreadyExists => {
                            page.cli.error =
                                Some(i18n::text_catalogs(cx).tx("An update for this agent is already running.", &[]));
                        }
                        Err(e) => page.cli.error = Some(e.to_string()),
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `agent_cli_remove_managed` (AgentCli.tsx:194 removeManaged, the
    /// Remove OpenIDEA copy button).
    pub fn cli_remove_managed(&mut self, provider: &str, cx: &mut Context<Self>) {
        if self.cli.busy.is_some() {
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let id = provider.to_owned();
        let provider_label = provider.to_owned();
        self.cli.busy = Some("remove");
        self.cli.provider = Some(id.clone());
        self.cli.result = None;
        self.cli.error = None;
        cx.notify();
        self._cli_op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn({
                    let id = id.clone();
                    async move { ide_host::ops::agent::agent_cli_remove_managed(&host, WindowRegistry::MAIN, id).await }
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                if page.cli.provider.as_deref() == Some(provider_label.as_str()) {
                    page.cli.busy = None;
                    if let Err(e) = result {
                        page.cli.error = Some(e.to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Cancels the in-flight check/update (AgentCli.tsx's Cancel button,
    /// backend.cancel on the active request).
    pub fn cli_cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.cli.request.take() {
            ipc::host(cx).cancel_request(request);
        }
        self.cli.busy = None;
        cx.notify();
    }

    fn render_row(&self, agent: &RegistryAgent, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let selected = self.model.selected.as_deref() == Some(agent.id.as_str());
        let id = agent.id.clone();
        let mut el = div()
            .id(("registry-row", idx))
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
                page.model.selected = Some(id.clone());
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        Label::new(agent.name.clone())
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.palette.fg_strong),
                    )
                    .child(
                        Label::new(agent.description.clone())
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            )
            .when_some(agent.distribution, |el, dist| {
                // The distribution chip, AgentList.tsx:631.
                el.child(
                    Label::new(tx.tx(distribution_label(dist), &[]))
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_muted()),
                )
            });
        if agent.installed.is_some() {
            el = el.child(
                Label::new(tx.tx("Installed", &[])).text_size(px(typography.fs_tiny)).text_color(theme.success()),
            );
        }
        // rowActions, registry.ts:137-143.
        let row_id = agent.id.clone();
        if agent.installed.is_some() {
            let remove_id = agent.id.clone();
            el = el.child(
                Button::new(("registry-remove", idx))
                    .label(tx.tx("Remove", &[]))
                    .small()
                    .danger()
                    .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.remove(&remove_id.clone(), cx))),
            );
        } else if agent.distribution.is_some() {
            el = el.child(
                Button::new(("registry-install", idx))
                    .label(tx.tx("Install", &[]))
                    .small()
                    .primary()
                    .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.install(&row_id.clone(), cx))),
            );
        }
        el.into_any_element()
    }

    fn render_detail(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut detail =
            div().id("registry-detail").flex_1().min_w_0().p(px(spacing.two)).flex().flex_col().gap(px(spacing.one));
        if let Some(agent) = self.model.selected_agent() {
            detail = detail
                .child(
                    Label::new(agent.name.clone()).text_size(px(typography.fs_ui)).text_color(theme.palette.fg_strong),
                )
                .child(
                    Label::new(agent.description.clone())
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .child(
                    Label::new(format!("{}: {}", tx.tx("Version", &[]), agent.version))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            if let Some(installed) = agent.installed.as_deref() {
                detail = detail.child(
                    Label::new(format!("{}: {}", tx.tx("Installed", &[]), installed))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            }
            if !agent.authors.is_empty() {
                detail = detail.child(
                    Label::new(format!("{}: {}", tx.tx("Author", &[]), agent.authors.join(", ")))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            }
            if let Some(url) = agent.repository.as_deref().or(agent.website.as_deref()) {
                detail = detail
                    .child(Label::new(url.to_owned()).text_size(px(typography.fs_small)).text_color(theme.ink_faint()));
            }
            // The CLI version section (AgentList.tsx:1227-1244 mounts
            // AgentCli under the detail header).
            if let Some(provider) = self.model.selected_provider()
                && cli_section_visible(provider)
            {
                detail = detail.child(self.render_cli_section(provider, cx));
            }
        } else {
            // AgentList.tsx:466/:471.
            detail = detail
                .child(
                    Label::new(tx.tx("Loading the ACP Registry…", &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.palette.fg_strong),
                )
                .child(
                    Button::new("registry-retry")
                        .label(tx.tx("Install", &[]))
                        .small()
                        .primary()
                        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.fetch(cx))),
                );
        }
        detail.into_any_element()
    }

    /// The CLI version section (AgentCli.tsx:214-308): title, the action
    /// row (Check for updates, Update, Remove OpenIDEA copy, Cancel),
    /// the busy line and the result/error paragraphs. `provider` is the
    /// selected provider when the section is visible.
    fn render_cli_section(&self, provider: &ide_agent::AgentProvider, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let busy = self.cli.busy;
        let managed = uses_managed_cli(provider);
        let id = provider.id.clone();
        let mut actions = div().id("cli-actions").flex().flex_wrap().items_center().gap(px(spacing.one));
        actions = actions.child(
            Button::new("cli-check")
                .label(if busy == Some("check") { tx.tx("Checking…", &[]) } else { tx.tx("Check for updates", &[]) })
                .small()
                .disabled(busy.is_some())
                .on_click(cx.listener({
                    let id = id.clone();
                    move |page, _: &ClickEvent, _, cx| page.cli_check(&id, cx)
                })),
        );
        if busy.is_some() && busy != Some("remove") {
            actions = actions.child(
                Button::new("cli-cancel")
                    .label(tx.tx("Cancel", &[]))
                    .small()
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.cli_cancel(cx))),
            );
        }
        // AgentCli.tsx:229-245: the offer buttons run the update with the
        // checked offer; permission results offer the managed prefix copy
        // when the backend attached one (AgentCli.tsx:241-245).
        let offer_button =
            |result: &AgentCliUpdateResult, tx: &i18n::TextCatalogs| -> Option<(AgentCliOffer, String)> {
                match result {
                    AgentCliUpdateResult::Available(offer) => {
                        Some((offer.clone(), tx.tx("Update to {latest}", &[("latest", offer.latest.as_str())])))
                    }
                    // AgentCli.tsx:232-240.
                    AgentCliUpdateResult::InstallManaged(offer) => {
                        Some((offer.clone(), tx.tx_template(&format!("Install {} in OpenIDEA", offer.latest))))
                    }
                    // AgentCli.tsx:241-245: only when a managed offer is attached.
                    AgentCliUpdateResult::Permission { managed_offer: Some(offer), .. } => {
                        Some((offer.clone(), tx.tx_template(&format!("Install {} in OpenIDEA", offer.latest))))
                    }
                    _ => None,
                }
            };
        if let Some(result) = &self.cli.result
            && let Some((offer, label)) = offer_button(result, tx)
            && busy.is_none()
        {
            actions =
                actions.child(
                    Button::new("cli-update").label(label).small().primary().on_click(
                        cx.listener(move |page, _: &ClickEvent, _, cx| page.cli_update(&id, offer.clone(), cx)),
                    ),
                );
        }
        // The Remove OpenIDEA copy button (AgentCli.tsx:244-248), only
        // for a managed builtin.
        if managed {
            let remove_id = provider.id.clone();
            actions = actions.child(
                Button::new("cli-remove-managed")
                    .label(if busy == Some("remove") {
                        tx.tx_template("Removing…")
                    } else {
                        tx.tx("Remove OpenIDEA copy", &[])
                    })
                    .small()
                    .danger()
                    .disabled(busy.is_some())
                    .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.cli_remove_managed(&remove_id, cx))),
            );
        }
        let mut section = div()
            .id("cli-section")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .child(
                div()
                    .id("cli-title")
                    .flex()
                    .items_center()
                    .gap(px(spacing.half))
                    .child(
                        Label::new(tx.tx("CLI version", &[]))
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.palette.fg_strong),
                    )
                    .child(div().flex_1().h(px(1.)).bg(theme.hairline())),
            )
            .child(actions);
        // The aria-live block (AgentCli.tsx:250-306).
        if busy == Some("update") {
            section = section.child(
                Label::new(tx.tx("Updating the npm installation…", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            );
        }
        if let Some(result) = &self.cli.result
            && let Some(line) = cli_status_line(result)
        {
            let mut line_el = div().flex().flex_wrap().items_center().gap(px(spacing.one)).child(
                Label::new(tx.tx_template(&line)).text_size(px(typography.fs_small)).text_color(theme.ink_secondary()),
            );
            // The permission fix link (AgentCli.tsx:269-279).
            if matches!(result, AgentCliUpdateResult::Permission { .. }) {
                line_el = line_el.child(
                    Button::new("cli-permission-fixes")
                        .label(tx.tx("View permission fixes", &[]))
                        .small()
                        .on_click(|_, _, cx| {
                            cx.open_url(
                                "https://docs.npmjs.com/resolving-eacces-permissions-errors-when-installing-packages-globally",
                            )
                        }),
                );
            }
            section = section.child(line_el);
        }
        if let Some(error) = self
            .cli
            .error
            .clone()
            .or_else(|| self.cli.result.as_ref().and_then(cli_status_error).map(|line| tx.tx_template(&line)))
        {
            section = section.child(Label::new(error).text_size(px(typography.fs_small)).text_color(theme.danger()));
        }
        section.into_any_element()
    }
}

impl Render for RegistryPage {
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
                    Label::new(tx.tx("No agents match", &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element()
        } else {
            div()
                .id("registry-list")
                .track_scroll(&self.scroll)
                .flex_1()
                .min_w_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(rows.iter().enumerate().map(|(idx, agent)| self.render_row(agent, idx, cx)))
                .into_any_element()
        };

        div()
            .id("registry-page")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("registry-toolbar")
                    .p(px(spacing.one))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(Input::new(&self.search).w(px(200.0)).h(px(26.0)).bordered(true))
                    .child(
                        Button::new("registry-refresh")
                            .icon(IconName::RefreshCw)
                            .accessibility_label(tx.tx("Rescan", &[]))
                            .tooltip(tx.tx("Rescan", &[]))
                            .xsmall()
                            .compact()
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.fetch(cx))),
                    ),
            )
            .when_some(self.model.warning.clone(), |el, warn| {
                el.child(
                    Label::new(warn)
                        .id("registry-warning")
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
            })
            .when_some(self.model.error.clone(), |el, err| {
                el.child(
                    Label::new(err).id("registry-error").text_size(px(typography.fs_small)).text_color(theme.danger()),
                )
            })
            .child(
                div()
                    .id("registry-split")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("registry-list-wrap")
                            .relative()
                            .flex_1()
                            .h_full()
                            .border_r_1()
                            .border_color(theme.hairline())
                            .child(body)
                            .child(
                                div()
                                    .id("registry-scrollbar")
                                    .absolute()
                                    .top(px(0.))
                                    .right(px(0.))
                                    .bottom(px(0.))
                                    .child(
                                        Scrollbar::vertical(&self.scroll)
                                            .id("registry-scrollbar-thumb")
                                            .styles(|styles| {
                                                styles
                                                    .track(|track| {
                                                        track.width(px(10.)).bg(gpui_kit::gpui::transparent_black())
                                                    })
                                                    .thumb(|thumb| {
                                                        thumb
                                                            .inset(px(2.))
                                                            .radius(px(5.))
                                                            .bg(theme.palette.scrollbar_thumb)
                                                    })
                                            })
                                            .viewport_from_layout(),
                                    ),
                            ),
                    )
                    .child(self.render_detail(cx)),
            )
    }
}

// ---------------------------------------------------------------------------
// Agent Plugins page
// ---------------------------------------------------------------------------

/// Group label for a plugin source (PLUGIN_SOURCE_GROUPS,
/// pluginsModel.ts:61-95).
pub fn plugin_source_label(source: AgentPluginSource) -> &'static str {
    match source {
        AgentPluginSource::CopilotUser => "GitHub Copilot",
        AgentPluginSource::ClaudeUser => "Claude Code",
        AgentPluginSource::CodexUser => "Codex",
        AgentPluginSource::GeminiUser => "Gemini CLI",
    }
}

/// GPUI-free plugins model: catalog, search, selection, marketplace source
/// input (AgentPluginsPage's useState + pluginsModel.ts helpers).
#[derive(Default)]
pub struct PluginsModel {
    pub catalog: AgentPluginCatalog,
    pub loading: bool,
    pub error: Option<String>,
    pub query: String,
    pub selected: Option<String>,
    /// Marketplace source typed into the Add field.
    pub market_source: String,
}

impl PluginsModel {
    pub fn seed(&mut self, catalog: AgentPluginCatalog) {
        self.catalog = catalog;
        self.clamp_selection();
    }

    pub fn seed_error(&mut self, message: String) {
        self.error = Some(message);
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into().to_lowercase();
        self.clamp_selection();
    }

    fn matches(&self, state: &AgentPluginState) -> bool {
        let q = self.query.trim();
        q.is_empty()
            || state.plugin.name.to_lowercase().contains(q)
            || state.plugin.display_name.to_lowercase().contains(q)
            || state.plugin.description.to_lowercase().contains(q)
    }

    /// The filtered rows (the Installed tab's list,
    /// AgentPluginsPage.tsx:348-466).
    pub fn rows(&self) -> Vec<&AgentPluginState> {
        self.catalog.plugins.iter().filter(|p| self.matches(p)).collect()
    }

    fn clamp_selection(&mut self) {
        let visible: Vec<String> = self.rows().iter().map(|p| p.plugin.id.clone()).collect();
        if let Some(selected) = &self.selected
            && visible.contains(selected)
        {
            return;
        }
        self.selected = visible.first().cloned();
    }

    /// The selected plugin (detail pane's subject).
    pub fn selected_plugin(&self) -> Option<&AgentPluginState> {
        self.catalog.plugins.iter().find(|p| Some(p.plugin.id.as_str()) == self.selected.as_deref())
    }

    /// Whether a marketplace source may be added (addMarketplace's trim +
    /// dedup, ops-side validation stays host-side): non-empty and not
    /// already registered in the scope.
    pub fn can_add_marketplace(&self, source: &str, scope: McpScope) -> bool {
        let clean = source.trim();
        !clean.is_empty() && !self.catalog.marketplaces.iter().any(|m| m.source == clean && m.scope == scope)
    }

    /// The suggested marketplaces not yet registered
    /// (unregisteredSuggestedMarketplaces, pluginsModel.ts:160-165):
    /// canonical keys drop host, ref and trailing bits.
    pub fn unregistered_suggested(&self) -> Vec<(&'static str, &'static str, &'static str)> {
        // SUGGESTED_PLUGIN_MARKETPLACES, pluginsModel.ts:139-152.
        const SUGGESTED: [(&str, &str, &str); 2] = [
            ("Awesome Copilot", "github/awesome-copilot#marketplace", "Official GitHub Copilot plugins marketplace"),
            (
                "Claude Official Plugins",
                "anthropics/claude-plugins-official",
                "Official Anthropic Claude plugins marketplace",
            ),
        ];
        SUGGESTED
            .into_iter()
            .filter(|(_, source, _)| {
                let key = canonical_marketplace_key(source);
                !self.catalog.marketplaces.iter().any(|m| canonical_marketplace_key(&m.source) == key)
            })
            .collect()
    }
}

/// Canonical marketplace comparison key (canonicalMarketplaceKey,
/// pluginsModel.ts:127-133).
pub fn canonical_marketplace_key(source: &str) -> String {
    let trimmed = source.trim().to_lowercase();
    let without_host = trimmed.strip_prefix("https://github.com/").unwrap_or(&trimmed);
    let without_host = trimmed.strip_prefix("http://github.com/").unwrap_or(without_host).to_owned();
    let without_ref = without_host.split('#').next().unwrap_or(&without_host).to_owned();
    without_ref
        .trim_end_matches(".git/")
        .trim_end_matches(".git")
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .to_owned()
}

/// What the plugins page asks the shell to do (Open README / Manifest,
/// AgentPluginsPage.tsx:879-888).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginsPageEvent {
    OpenFile(String),
}

impl EventEmitter<PluginsPageEvent> for PluginsPage {}

/// Settings › Agents › Agent Plugins (AgentPluginsPage).
pub struct PluginsPage {
    theme: IslandsTheme,
    pub model: PluginsModel,
    search: Entity<InputState>,
    market_input: Entity<InputState>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    _load: Option<Task<()>>,
    _op: Option<Task<()>>,
}

/// Convenience constructor; the settings-surface registration is rhino's
/// hunk.
pub fn plugins_page(window: &mut Window, cx: &mut App) -> Entity<PluginsPage> {
    cx.new(|cx| PluginsPage::new(window, cx))
}

impl PluginsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: PluginsModel::default(),
            search: cx.new(|cx| {
                InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search installed plugins...", &[]))
            }),
            market_input: cx.new(|cx| InputState::new(window, cx)),
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _load: None,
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

    /// `agent_plugins_list` (pluginsModel.ts list) on the host runtime; the
    /// catalog itself comes from the wired PluginHost discovery.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model.loading = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { ide_host::ops::agent::agent_plugins_list(&host, WindowRegistry::MAIN).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                page.model.loading = false;
                match result {
                    Ok(catalog) => page.model.seed(catalog),
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Any catalog-returning `agent_plugins_*` op on the host runtime.
    fn run_catalog_op<F>(&mut self, cx: &mut Context<Self>, op: F)
    where
        F: std::future::Future<Output = ide_core::IdeResult<AgentPluginCatalog>> + Send + 'static,
    {
        let runtime = ipc::host(cx).runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime.spawn(op).await.unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                match result {
                    Ok(catalog) => page.model.seed(catalog),
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `agent_plugins_set_enabled` (Enable/Review & Enable,
    /// AgentPluginsPage.tsx:714).
    pub fn set_enabled(&mut self, id: &str, scope: McpScope, enabled: bool, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let id = id.to_owned();
        self.run_catalog_op(cx, async move {
            // Capabilities approval rides the host's own consent flow; the
            // page asks enabled and the op refuses until approved
            // (ops/agent.rs:2103-2113).
            ide_host::ops::agent::agent_plugins_set_enabled(
                &host,
                WindowRegistry::MAIN,
                id,
                scope,
                enabled,
                false,
                None,
            )
            .await
        });
    }

    /// `agent_plugins_add_marketplace` (Add Marketplace,
    /// AgentPluginsPage.tsx:939/:1200).
    pub fn add_marketplace(&mut self, scope: McpScope, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let source = self.market_input.read(cx).value().to_string();
        if !self.model.can_add_marketplace(&source, scope) {
            return;
        }
        self.run_catalog_op(cx, async move {
            ide_host::ops::agent::agent_plugins_add_marketplace(&host, WindowRegistry::MAIN, scope, source).await
        });
    }

    /// `agent_plugins_remove_marketplace` (Remove, :1165).
    pub fn remove_marketplace(&mut self, scope: McpScope, source: &str, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let source = source.to_owned();
        self.run_catalog_op(cx, async move {
            ide_host::ops::agent::agent_plugins_remove_marketplace(&host, WindowRegistry::MAIN, scope, source).await
        });
    }

    fn render_row(&self, plugin: &AgentPluginState, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let selected = self.model.selected.as_deref() == Some(plugin.plugin.id.as_str());
        let id = plugin.plugin.id.clone();
        let enabled = plugin.enabled;
        let consent = plugin.consent_required;
        let mut el = div()
            .id(("plugin-row", idx))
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
                page.model.selected = Some(id.clone());
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        Label::new(plugin.plugin.display_name.clone())
                            .text_size(px(typography.fs_ui))
                            .text_color(if enabled { theme.palette.fg_strong } else { theme.ink_faint() }),
                    )
                    .child(
                        Label::new(plugin.plugin.description.clone())
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            )
            .child(
                // Group + scope chip, AgentPluginsPage.tsx:406/:702.
                Label::new(format!(
                    "{} · {}",
                    tx.tx(plugin_source_label(plugin.plugin.source), &[]),
                    tx.tx(if plugin.plugin.scope == McpScope::Workspace { "Workspace" } else { "User" }, &[])
                ))
                .text_size(px(typography.fs_tiny))
                .text_color(theme.ink_muted()),
            );
        if consent && !enabled {
            // Approval-required mark, AgentPluginsPage.tsx:434-436.
            el = el.child(
                Label::new(tx.tx("Approval required", &[]))
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.danger()),
            );
        }
        let row_id = plugin.plugin.id.clone();
        let scope = plugin.plugin.scope;
        el = el.child(
            Button::new(("plugin-toggle", idx))
                .label(if enabled { tx.tx("Disable", &[]) } else { tx.tx("Enable", &[]) })
                .small()
                .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                    page.set_enabled(&row_id.clone(), scope, !enabled, cx)
                })),
        );
        el.into_any_element()
    }

    /// The detail pane (PluginDetail, AgentPluginsPage.tsx:675-888,
    /// read-only labels + actions).
    fn render_detail(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut detail =
            div().id("plugin-detail").flex_1().min_w_0().p(px(spacing.two)).flex().flex_col().gap(px(spacing.one));
        if let Some(plugin) = self.model.selected_plugin() {
            let cap = &plugin.plugin.capabilities;
            detail = detail
                .child(
                    Label::new(plugin.plugin.display_name.clone())
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.palette.fg_strong),
                )
                .child(
                    Label::new(plugin.plugin.description.clone())
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            if let Some(version) = plugin.plugin.version.as_deref() {
                detail = detail.child(
                    Label::new(format!("{}: {}", tx.tx("Version", &[]), version))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            }
            // Includes, AgentPluginsPage.tsx:760-824.
            detail = detail
                .child(Label::new(tx.tx("Includes", &[])).text_size(px(typography.fs_ui)).text_color(theme.ink()))
                .child(
                    Label::new(format!(
                        "{} · {} · {}",
                        tx.tx("{count} skills", &[("count", &cap.skill_count.to_string())]),
                        tx.tx("{count} MCP servers", &[("count", &cap.mcp_count.to_string())]),
                        tx.tx("{count} rules", &[("count", &cap.rule_count.to_string())]),
                    ))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
                );
            if plugin.consent_required {
                // The consent warning, :1024-1045.
                detail = detail.child(
                    Label::new(tx.tx(
                        "Approval required: this plugin declares local MCP commands or lifecycle hooks. Review its capabilities before enabling.",
                        &[],
                    ))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                );
            }
            // Actions, :879-888.
            let id = plugin.plugin.id.clone();
            let scope = plugin.plugin.scope;
            let enabled = plugin.enabled;
            detail = detail.child(
                div().id("plugin-detail-actions").flex().gap(px(spacing.one)).child(
                    Button::new("plugin-toggle-detail")
                        .label(if enabled { tx.tx("Disable", &[]) } else { tx.tx("Enable", &[]) })
                        .small()
                        .primary()
                        .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                            page.set_enabled(&id.clone(), scope, !enabled, cx)
                        })),
                ),
            );
        } else {
            // Empty detail, AgentPluginsPage.tsx:468.
            detail = detail
                .child(
                    Label::new(tx.tx("No plugin selected", &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.palette.fg_strong),
                )
                .child(
                    Label::new(tx.tx("No agent plugins found.", &[]))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                );
        }
        detail.into_any_element()
    }

    /// The marketplaces strip (Plugin Marketplaces, :1121-1200): registered
    /// sources with Remove, the Add input, suggested presets.
    fn render_marketplaces(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut strip =
            div()
                .id("plugin-marketplaces")
                .p(px(spacing.one))
                .flex()
                .flex_col()
                .gap(px(spacing.one))
                .border_t_1()
                .border_color(theme.hairline())
                .child(
                    div()
                        .id("plugin-marketplaces-add")
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(Input::new(&self.market_input).w(px(240.0)).h(px(26.0)).bordered(true))
                        .child(Button::new("plugin-market-add").label(tx.tx("Add", &[])).small().primary().on_click(
                            cx.listener(|page, _: &ClickEvent, _, cx| page.add_marketplace(McpScope::User, cx)),
                        )),
                );
        if self.model.catalog.marketplaces.is_empty() {
            // Raw <T>, AgentPluginsPage.tsx:1173.
            strip = strip.child(
                Label::new(
                    "No marketplaces registered yet. Add a GitHub owner/repo or local marketplace folder above."
                        .to_owned(),
                )
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_faint()),
            );
        } else {
            for market in &self.model.catalog.marketplaces {
                let scope = market.scope;
                let source = market.source.clone();
                strip = strip.child(
                    div()
                        .id(gpui_kit::gpui::SharedString::from(format!("plugin-market-{}", market.id)))
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(
                            Label::new(format!(
                                "{} ({})",
                                market.name,
                                tx.tx(if scope == McpScope::Workspace { "Workspace" } else { "Global" }, &[])
                            ))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                        )
                        .child(
                            Button::new(gpui_kit::gpui::SharedString::from(format!(
                                "plugin-market-remove-{}",
                                market.id
                            )))
                            .label(tx.tx("Remove", &[]))
                            .xsmall()
                            .compact()
                            .danger()
                            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                                page.remove_marketplace(scope, &source.clone(), cx)
                            })),
                        ),
                );
            }
        }
        // Suggested marketplaces, :1181-1200.
        let suggestions = self.model.unregistered_suggested();
        if !suggestions.is_empty() {
            let mut list = div().id("plugin-market-suggested").flex().flex_col().gap(px(2.0)).child(
                Label::new(tx.tx("Suggested Marketplaces", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );
            for (name, source, description) in suggestions {
                let source = source.to_owned();
                let description = description.to_owned();
                let name = name.to_owned();
                list = list.child(
                    div()
                        .id(gpui_kit::gpui::SharedString::from(format!("plugin-market-sug-{}", source)))
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    Label::new(name)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary()),
                                )
                                .child(
                                    Label::new(description)
                                        .text_size(px(typography.fs_tiny))
                                        .text_color(theme.ink_faint()),
                                ),
                        )
                        .child(
                            Button::new(gpui_kit::gpui::SharedString::from(format!(
                                "plugin-market-sug-add-{}",
                                source
                            )))
                            .label(tx.tx("Add", &[]))
                            .xsmall()
                            .compact()
                            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                                let host = ipc::host(cx);
                                let source = source.clone();
                                page.run_catalog_op(cx, async move {
                                    ide_host::ops::agent::agent_plugins_add_marketplace(
                                        &host,
                                        WindowRegistry::MAIN,
                                        McpScope::User,
                                        source,
                                    )
                                    .await
                                });
                            })),
                        ),
                );
            }
            strip = strip.child(list);
        }
        strip.into_any_element()
    }
}

impl Render for PluginsPage {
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
                    Label::new(tx.tx("No agent plugins found.", &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element()
        } else {
            let mut children: Vec<AnyElement> = Vec::new();
            let mut last_source: Option<AgentPluginSource> = None;
            for (idx, plugin) in rows.iter().enumerate() {
                if last_source != Some(plugin.plugin.source) {
                    // Group header: "Label · Scope", :406.
                    children.push(
                        div()
                            .id(("plugin-group", idx))
                            .h(px(24.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .child(
                                Label::new(tx.tx(plugin_source_label(plugin.plugin.source), &[]))
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            )
                            .into_any_element(),
                    );
                    last_source = Some(plugin.plugin.source);
                }
                children.push(self.render_row(plugin, children.len(), cx));
            }
            div()
                .id("plugin-list")
                .track_scroll(&self.scroll)
                .flex_1()
                .min_w_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(children)
                .into_any_element()
        };

        div()
            .id("plugins-page")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("plugin-toolbar")
                    .p(px(spacing.one))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(Input::new(&self.search).w(px(220.0)).h(px(26.0)).bordered(true))
                    .child(
                        Button::new("plugin-refresh")
                            .icon(IconName::RefreshCw)
                            .accessibility_label(tx.tx("Rescan", &[]))
                            .tooltip(tx.tx("Rescan", &[]))
                            .xsmall()
                            .compact()
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.fetch(cx))),
                    ),
            )
            .when_some(self.model.error.clone(), |el, err| {
                el.child(
                    Label::new(err).id("plugin-error").text_size(px(typography.fs_small)).text_color(theme.danger()),
                )
            })
            .child(
                div()
                    .id("plugin-split")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("plugin-list-wrap")
                            .relative()
                            .flex_1()
                            .h_full()
                            .border_r_1()
                            .border_color(theme.hairline())
                            .child(body)
                            .child(
                                div().id("plugin-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                                    Scrollbar::vertical(&self.scroll)
                                        .id("plugin-scrollbar-thumb")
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
                    .child(self.render_detail(cx)),
            )
            // The footer note, AgentPluginsPage.tsx:346/:477.
            .child(
                Label::new(tx.tx("Plugin changes apply immediately.", &[]))
                    .id("plugin-footer")
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint()),
            )
            .child(self.render_marketplaces(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_agent::AgentMarketplaceInfo;
    use ide_agent::{AgentPlugin, AgentPluginCapabilities, AgentPluginOrigin};

    fn registry_agent(
        id: &str,
        name: &str,
        installed: Option<&str>,
        distribution: Option<RegistryDistribution>,
    ) -> RegistryAgent {
        RegistryAgent {
            id: id.to_owned(),
            name: name.to_owned(),
            version: "1.0".to_owned(),
            description: format!("{name} agent"),
            repository: None,
            website: None,
            authors: vec!["acme".into()],
            license: None,
            distribution,
            no_checksum: false,
            installed: installed.map(str::to_owned),
            update: false,
            installing: false,
        }
    }

    fn plugin(id: &str, display: &str, enabled: bool, source: AgentPluginSource, scope: McpScope) -> AgentPluginState {
        AgentPluginState {
            plugin: AgentPlugin {
                id: id.to_owned(),
                name: display.to_lowercase().replace(' ', "-"),
                display_name: display.to_owned(),
                version: None,
                description: format!("{display} plugin"),
                author: None,
                homepage: None,
                repository: None,
                license: None,
                marketplace: None,
                source,
                scope,
                also_in: Vec::new(),
                workspace_root: None,
                formats: Vec::new(),
                root_path: Default::default(),
                manifest_path: None,
                readme_path: None,
                default_enabled: true,
                approx_tokens: 0,
                capabilities: AgentPluginCapabilities::default(),
                config_fields: Vec::new(),
                valid: true,
                warnings: Vec::new(),
            },
            enabled,
            origin: AgentPluginOrigin::None,
            consent_required: false,
        }
    }

    // ---- registry model ----

    #[test]
    fn sort_installed_first_then_featured() {
        let sorted = sort_agents(vec![
            registry_agent("zzz", "Zeta", Some("1.0"), None),
            registry_agent("devin", "Devin", None, Some(RegistryDistribution::Npx)),
            registry_agent("gemini", "Gemini", None, Some(RegistryDistribution::Binary)),
            registry_agent("aaa", "Alpha", None, Some(RegistryDistribution::Uvx)),
        ]);
        assert_eq!(sorted[0].id, "zzz", "installed first");
        assert_eq!(sorted[1].id, "gemini", "featured before the rest");
        assert_eq!(sorted[2].id, "devin");
        assert_eq!(sorted[3].id, "aaa", "unfeatured by name");
    }

    #[test]
    fn matches_query_all_words() {
        let mut model = RegistryModel::default();
        model.seed(
            vec![
                registry_agent("copilot", "GitHub Copilot", None, Some(RegistryDistribution::Binary)),
                registry_agent("gemini", "Gemini", None, Some(RegistryDistribution::Npx)),
            ],
            None,
        );
        model.set_query("github copilot");
        assert_eq!(model.rows().len(), 1);
        assert_eq!(model.rows()[0].id, "copilot");
        model.set_query("copilot nothing");
        assert!(model.rows().is_empty(), "every word must occur");
    }

    #[test]
    fn after_install_and_remove() {
        let agents = vec![
            registry_agent("gemini", "Gemini", None, Some(RegistryDistribution::Npx)),
            registry_agent("copilot", "Copilot", Some("1.0"), Some(RegistryDistribution::Binary)),
        ];
        let installed = RegistryModel::after_install(agents.clone(), "gemini");
        assert_eq!(installed[0].installed.as_deref(), Some("1.0"));
        assert!(!installed[0].update);
        let removed = RegistryModel::after_remove(agents, "copilot");
        assert!(removed.iter().all(|a| a.id != "copilot" || a.distribution.is_some()));
        assert_eq!(removed.len(), 2, "copilot still installable, stays");
    }

    #[test]
    fn selection_clamps() {
        let mut model = RegistryModel::default();
        model.seed(vec![registry_agent("gemini", "Gemini", None, None)], None);
        assert_eq!(model.selected.as_deref(), Some("gemini"));
        model.set_query("nothing-matches");
        assert!(model.selected.is_none());
    }

    #[test]
    fn distribution_labels_ts_exact() {
        assert_eq!(distribution_label(RegistryDistribution::Binary), "Binary");
        assert_eq!(distribution_label(RegistryDistribution::Npx), "npm");
        assert_eq!(distribution_label(RegistryDistribution::Uvx), "uv");
    }

    // ---- plugins model ----

    #[test]
    fn plugin_query_filters() {
        let mut model = PluginsModel::default();
        model.catalog.plugins = vec![
            plugin("a", "Alpha Tools", true, AgentPluginSource::ClaudeUser, McpScope::User),
            plugin("b", "Beta Kit", false, AgentPluginSource::CodexUser, McpScope::User),
        ];
        model.set_query("beta");
        assert_eq!(model.rows().len(), 1);
        assert_eq!(model.rows()[0].plugin.id, "b");
    }

    #[test]
    fn can_add_marketplace_dedup() {
        let mut model = PluginsModel::default();
        model.catalog.marketplaces = vec![AgentMarketplaceInfo {
            id: "m1".into(),
            name: "One".into(),
            source: "anthropics/claude-plugins-official".into(),
            scope: McpScope::User,
            discovered: false,
        }];
        assert!(!model.can_add_marketplace("anthropics/claude-plugins-official", McpScope::User));
        assert!(model.can_add_marketplace("github/awesome-copilot#marketplace", McpScope::User));
        assert!(!model.can_add_marketplace("   ", McpScope::User));
        assert!(model.can_add_marketplace("anthropics/claude-plugins-official", McpScope::Workspace));
    }

    #[test]
    fn canonical_marketplace_keys() {
        assert_eq!(
            canonical_marketplace_key("https://github.com/anthropics/claude-plugins-official"),
            "anthropics/claude-plugins-official"
        );
        assert_eq!(canonical_marketplace_key("GitHub/Awesome-Copilot#marketplace"), "github/awesome-copilot");
        assert_eq!(canonical_marketplace_key("  anthropics/x.git/ "), "anthropics/x");
    }

    #[test]
    fn unregistered_suggested_filter() {
        let mut model = PluginsModel::default();
        assert_eq!(model.unregistered_suggested().len(), 2);
        model.catalog.marketplaces = vec![AgentMarketplaceInfo {
            id: "m1".into(),
            name: "Official Anthropic Claude plugins marketplace".into(),
            source: "https://github.com/anthropics/claude-plugins-official".into(),
            scope: McpScope::User,
            discovered: false,
        }];
        let left = model.unregistered_suggested();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].0, "Awesome Copilot");
    }

    #[test]
    fn plugin_source_labels_ts_exact() {
        assert_eq!(plugin_source_label(AgentPluginSource::CopilotUser), "GitHub Copilot");
        assert_eq!(plugin_source_label(AgentPluginSource::GeminiUser), "Gemini CLI");
    }

    fn test_provider(installed: bool, can_check: bool, overridden: bool, program: &str) -> ide_agent::AgentProvider {
        ide_agent::AgentProvider {
            id: "claude-code".into(),
            name: "Claude Code".into(),
            command: program.to_owned(),
            program: program.to_owned(),
            args: vec![],
            additional_args: None,
            default_program: Some("claude".into()),
            default_args: vec![],
            login_hint: None,
            command_overridden: overridden,
            command_editable: false,
            command_read_only_reason: None,
            installed,
            cli_install_command: None,
            can_sign_in: false,
            can_check_cli_update: can_check,
            base: None,
            can_duplicate: false,
            env: Default::default(),
            config: vec![],
            thought_levels: Default::default(),
            commands: vec![],
            source: ide_agent::AgentSource::Builtin,
        }
    }

    #[test]
    fn cli_section_visible_matches_agent_list_gate() {
        // AgentList.tsx:1227 `agent.installed && agent.canCheckCliUpdate`.
        assert!(cli_section_visible(&test_provider(true, true, false, "claude")));
        assert!(!cli_section_visible(&test_provider(false, true, false, "claude")));
        assert!(!cli_section_visible(&test_provider(true, false, false, "claude")));
    }

    #[test]
    fn uses_managed_cli_matches_ts_predicate() {
        // AgentList.tsx:1030-1036: builtin, installed, not overridden, and
        // running the managed prefix rather than the default program.
        assert!(uses_managed_cli(&test_provider(true, true, false, "openidea/agents/claude/claude")));
        assert!(!uses_managed_cli(&test_provider(true, true, false, "claude")));
        assert!(!uses_managed_cli(&test_provider(true, true, true, "openidea/agents/claude/claude")));
        assert!(!uses_managed_cli(&test_provider(false, true, false, "openidea/agents/claude/claude")));
    }

    #[test]
    fn cli_status_line_matches_ts_paragraphs() {
        let offer = AgentCliOffer {
            current: "1.0.0".into(),
            latest: "1.1.0".into(),
            prefix: "/usr/local".into(),
            managed_install: false,
        };
        assert_eq!(
            cli_status_line(&AgentCliUpdateResult::Available(offer.clone())),
            Some("Installed: 1.0.0 · npm latest: 1.1.0 · /usr/local".into())
        );
        assert_eq!(
            cli_status_line(&AgentCliUpdateResult::InstallManaged(offer.clone())),
            Some("Installed: 1.0.0 · npm latest: 1.1.0. OpenIDEA can install and manage 1.1.0 at /usr/local.".into())
        );
        let permission = AgentCliUpdateResult::Permission {
            current: "1.0.0".into(),
            latest: "1.1.0".into(),
            prefix: "/usr/local".into(),
            managed_offer: None,
        };
        assert_eq!(
            cli_status_line(&permission),
            Some(
                "Installed: 1.0.0 · npm latest: 1.1.0. No write permission for the npm installation at /usr/local."
                    .into()
            )
        );
        assert_eq!(
            cli_status_line(&AgentCliUpdateResult::Current { current: "1.0.0".into() }),
            Some("Installed: 1.0.0 · No newer npm release.".into())
        );
        assert_eq!(
            cli_status_line(&AgentCliUpdateResult::Channel { current: "1.0.0".into() }),
            Some("Installed: 1.0.0. Use your installer to manage this release channel.".into())
        );
        assert_eq!(
            cli_status_line(&AgentCliUpdateResult::Updated { current: "1.1.0".into() }),
            Some("Updated to 1.1.0. New sessions will use this version.".into())
        );
        // AgentCli.tsx:284-293: the three unmanaged branches.
        assert_eq!(
            cli_status_line(&AgentCliUpdateResult::Unmanaged { current: Some("1.0.0".into()), latest: Some("1.1.0".into()) }),
            Some(
                "Installed: 1.0.0 · npm latest: 1.1.0. This is not a global npm install OpenIDEA can update. Use its original installer."
                    .into()
            )
        );
        assert_eq!(
            cli_status_line(&AgentCliUpdateResult::Unmanaged { current: Some("1.0.0".into()), latest: None }),
            Some(
                "Installed: 1.0.0. This is not a global npm install OpenIDEA can update. Use its original installer."
                    .into()
            )
        );
        assert_eq!(
            cli_status_line(&AgentCliUpdateResult::Unmanaged { current: None, latest: None }),
            Some("This is not a global npm install OpenIDEA can update. Use its original installer.".into())
        );
        // AgentCli.tsx:303-305: an error status renders through the error line.
        assert_eq!(cli_status_line(&AgentCliUpdateResult::Error { code: "io".into() }), None);
        assert_eq!(
            cli_status_error(&AgentCliUpdateResult::Error { code: "io".into() }),
            Some("npm could not complete the operation (io).".into())
        );
        assert_eq!(cli_status_error(&AgentCliUpdateResult::Current { current: "1.0.0".into() }), None);
    }
}
