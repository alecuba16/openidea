//! Settings window: the SettingsWindow.tsx port. A centered overlay panel
//! entity over the workbench (the shell renders it), with a left page list
//! and the page's rows. Rows edit one settings key each: value shown from
//! the effective settings, Enter commits through `ops::project::settings_set`
//! (D1, in-process), errors render inline. Only pages whose keys the
//! backend really consumes ship; a settings row that lies is worse than
//! a missing page.
//!
//! Theme mode changes also emit [`SettingsWindowEvent::ThemeModeChanged`]; the
//! shell (main.rs) swaps the whole-app theme on it. The overlay itself keeps
//! showing the committed value, which is its own honest preview.

pub mod build_pages;
pub mod color_scheme_page;
pub mod dialogs;
pub mod file_types_page;
pub mod json_schemas_page;
pub mod keymap_page;
pub mod model;
pub mod plugins_page;
pub mod project_structure_page;
pub mod scopes_page;
pub mod spelling_page;
pub mod swarm_page;
pub mod system_pages;
pub mod templates_builtins;
pub mod templates_pages;
pub mod tools_pages;
pub mod trust_page;
pub mod vcs_pages;
pub mod vim_page;

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::settings::Settings;
use ide_gpui::platform::i18n;
use ide_gpui::platform::key_adapter;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::project::{settings_get, settings_set};
use ide_host::ops::{deploy, ssh};
use ide_sdk::SdkKind;
use ide_workspace::settings::SettingsScope;
use model::{PageId, active_page_rows, encode_value, page_list, theme_mode_of};
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::welcome::set_global_setting;
use gpui_kit::App;

/// What the settings window tells the shell about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsWindowEvent {
    /// The user committed a theme mode ("light"/"dark"/"system"); the shell
    /// swaps the whole-app theme. The overlay already shows the value.
    ThemeModeChanged(String),
    /// The user committed a UI locale (`appearance.locale`); the shell swaps
    /// the active text catalog and re-localizes action titles
    /// (`installLocaleSync`, locale.ts). The overlay already shows the value.
    LocaleChanged(String),
    /// The user committed `appearance.zoom`; the shell re-derives the
    /// theme's font sizes (appearanceRuntime.ts setZoom).
    ZoomChanged(u32),
    /// The user asked to close the window (Escape or the close button).
    Closed,
}

impl EventEmitter<SettingsWindowEvent> for SettingsWindow {}

/// One row's text input state, keyed by the row's settings key.
struct RowInput {
    input: Entity<InputState>,
}

/// The settings overlay: page list left, the page's rows right.
pub struct SettingsWindow {
    theme: IslandsTheme,
    page: PageId,
    /// Effective settings read at open and after each commit; rows show values from it.
    settings: Settings,
    /// Per-row input states, rebuilt on page switch and after a commit.
    rows: Vec<RowInput>,
    /// The key whose last commit failed, with the backend's message.
    error: Option<(&'static str, String)>,
    /// The Keymap page entity, mounted while that page is selected (the
    /// other pages are row-driven; this one owns its editing state).
    keymap_page: Option<gpui_kit::Entity<keymap_page::KeymapPage>>,
    /// The File Types page entity, mounted while that page is selected
    /// (custom body, same mounting rule as the Keymap page).
    file_types_page: Option<gpui_kit::Entity<file_types_page::FileTypesPage>>,
    /// The agents pages' entities, mounted while their page is selected
    /// (the agents/* models own their editing state, Keymap's mounting rule).
    memory_page: Option<gpui_kit::Entity<crate::agents::memory::MemoryPage>>,
    skills_page: Option<gpui_kit::Entity<crate::agents::skills::SkillsPage>>,
    automations_page: Option<gpui_kit::Entity<crate::agents::automations::AutomationsPane>>,
    registry_page: Option<gpui_kit::Entity<crate::agents::registry::RegistryPage>>,
    plugins_page: Option<gpui_kit::Entity<crate::agents::registry::PluginsPage>>,
    /// The Agents › Swarm machines page entity (SwarmSettingsPage.tsx).
    swarm_page: Option<gpui_kit::Entity<swarm_page::SwarmPage>>,
    /// The File Colors page entity, mounted while that page is selected
    /// (scopes.ts:10, ScopesBody.tsx FileColorsEditor).
    file_colors_page: Option<gpui_kit::Entity<scopes_page::FileColorsPage>>,
    /// The Scopes page entity, mounted while that page is selected
    /// (scopes.ts:26, ScopesBody.tsx ScopesEditor).
    scopes_page: Option<gpui_kit::Entity<scopes_page::ScopesPage>>,
    /// The Project Structure page entity (settings.projectStructure,
    /// settings/index.ts:85), mounted while that page is selected.
    project_structure_page: Option<gpui_kit::Entity<project_structure_page::ProjectStructurePage>>,
    /// The Toolchains page entity (toolchains.tsx ToolchainsBody).
    build_toolchains_page: Option<gpui_kit::Entity<build_pages::ToolchainsPage>>,
    /// The CMake page entity (cmake.tsx).
    build_cmake_page: Option<gpui_kit::Entity<build_pages::CMakePage>>,
    /// The Run Targets page entity (RunTargetsBody.tsx).
    build_run_targets_page: Option<gpui_kit::Entity<build_pages::RunTargetsPage>>,
    /// The Issue Navigation page entity (vcs.tsx IssueTable).
    vcs_issue_navigation_page: Option<gpui_kit::Entity<vcs_pages::IssueNavigationPage>>,
    /// The Directory Mappings page entity (vcs.tsx MappingsTable).
    vcs_mappings_page: Option<gpui_kit::Entity<vcs_pages::MappingsPage>>,
    /// The HTTP Proxy page entity (httpProxy.tsx).
    http_proxy_page: Option<gpui_kit::Entity<system_pages::HttpProxyPage>>,
    web_server_page: Option<gpui_kit::Entity<system_pages::WebServerPage>>,
    /// The Web Server page's `webServerStatusChanged` subscription
    /// (webServer.tsx:30 onIdeEvent), dropped when the page unmounts.
    _web_server_events: Option<ide_gpui::platform::ipc::Subscription>,
    /// The Settings Sync page entity (settingsSync.tsx SyncNowRow).
    settings_sync_page: Option<gpui_kit::Entity<system_pages::SettingsSyncPage>>,
    /// The Notifications per-group section entity (behavior.tsx:894).
    notifications_page: Option<gpui_kit::Entity<system_pages::NotificationsPage>>,
    /// The All Interpreters page entity (PythonInterpretersPage.tsx).
    interpreters_page: Option<gpui_kit::Entity<system_pages::InterpretersPage>>,
    /// The .NET SDK page (DotnetPage.tsx), mounted on PageId::Dotnet.
    dotnet_page: Option<gpui_kit::Entity<system_pages::DotnetPage>>,
    /// The Inspections profile page entity (InspectionsBody.tsx:114).
    inspections_page: Option<gpui_kit::Entity<system_pages::InspectionsPage>>,
    /// The Settings › Editor › TODO page entity (TodoSettingsPage.tsx).
    todo_page: Option<gpui_kit::Entity<system_pages::TodoSettingsPage>>,
    /// The Color Scheme page entity (colorScheme.tsx), mounted while that
    /// page is selected (TS's 30+ scheme subpages folded into it).
    color_scheme_page: Option<gpui_kit::Entity<color_scheme_page::ColorSchemePage>>,
    /// The Postfix Completion page entity (PostfixPage.tsx).
    postfix_page: Option<gpui_kit::Entity<templates_pages::PostfixPage>>,
    /// The File and Code Templates page entity (FileTemplatesPage.tsx).
    file_templates_page: Option<gpui_kit::Entity<templates_pages::FileTemplatesPage>>,
    /// The Live Templates page entity (LiveTemplatesPage.tsx).
    live_templates_page: Option<gpui_kit::Entity<templates_pages::LiveTemplatesPage>>,
    /// The IDE Plugins page entity (PluginsPage.tsx port), mounted while
    /// its page is selected.
    ide_plugins_page: Option<gpui_kit::Entity<plugins_page::PluginsPage>>,
    /// The Project Trust page entity (project-trust index.tsx TrustSettings).
    trust_page: Option<gpui_kit::Entity<trust_page::TrustPage>>,
    /// The Language Servers page entity (LanguageServersPage.tsx).
    languages_servers_page: Option<gpui_kit::Entity<system_pages::LanguageServersPage>>,
    /// The Vim page entity (VimSettingsPage.tsx).
    vim_page: Option<gpui_kit::Entity<vim_page::VimSettingsPage>>,
    /// The Spelling page entity (spelling.tsx SpellingPage).
    spelling_page: Option<gpui_kit::Entity<spelling_page::SpellingPage>>,
    /// The Natural Languages page entity (spelling.tsx NaturalLanguagesPage).
    natural_languages_page: Option<gpui_kit::Entity<spelling_page::NaturalLanguagesPage>>,
    /// The JSON Schema Mappings page entity (JsonSchemasBody.tsx).
    json_schemas_page: Option<gpui_kit::Entity<json_schemas_page::JsonSchemasPage>>,
    /// The External Tools page entity (tools.tsx ExternalToolsEditor).
    tools_external_tools_page: Option<gpui_kit::Entity<tools_pages::ExternalToolsPage>>,
    /// The SSH Configurations page entity (SshBody.tsx SshConfigsEditor).
    tools_ssh_configs_page: Option<gpui_kit::Entity<tools_pages::SshConfigsPage>>,
    /// The Deployment page entity (DeploymentBody.tsx).
    build_deployment_page: Option<gpui_kit::Entity<tools_pages::DeploymentPage>>,
    /// The Deployment Options page entity (deployment.ts Options).
    build_deployment_options_page: Option<gpui_kit::Entity<tools_pages::DeploymentOptionsPage>>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    /// The search field's input state (SettingsDialog.tsx:335 SearchField,
    /// `data-autofocus`), filtering the page list.
    search_input: gpui_kit::Entity<InputState>,
    /// The per-page scope the ScopeSwitch edits (SettingsDialog.tsx:117
    /// setPageScope): page rows commit against it. None keeps the model's
    /// row scopes (pages without a project variant).
    page_scope: Option<SettingsScope>,
    /// Whether the open page has a project-scope variant (the ScopeSwitch's
    /// `projectScope` gate, PageHost).
    page_has_project_scope: bool,
    /// The error the footer's status shows (SettingsStatus), the same
    /// error the rows render inline.
    footer_error: Option<String>,
    /// Tracks the settings page list scroll for its themed scrollbar.
    list_scroll: ScrollHandle,
    /// Tracks the settings page content scroll for its themed scrollbar.
    page_scroll: ScrollHandle,
    page_focus_handles: Vec<FocusHandle>,
}

const PANEL_WIDTH: f32 = 720.0;
const PANEL_HEIGHT: f32 = 480.0;
const LIST_WIDTH: f32 = 180.0;
/// Field height, the reference's --h-field.
const ROW_INPUT_HEIGHT: f32 = 28.0;
/// Settings tree row height, the reference's --h-row.
const PAGE_ROW_HEIGHT: f32 = 24.0;
/// Small control height, the reference's --h-control-small.
const CONTROL_SMALL_HEIGHT: f32 = 20.0;
/// The search field's sidebar insets (SettingsDialog.module.css .search:
/// margin 7px 8px 9px).
const SEARCH_MARGIN_V: f32 = 7.0;
const SEARCH_MARGIN_H: f32 = 8.0;

impl SettingsWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = settings_get(&ide_gpui::platform::ipc::host(cx), WindowRegistry::MAIN);
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            page: PageId::Appearance,
            settings,
            rows: Vec::new(),
            error: None,
            keymap_page: None,
            file_types_page: None,
            memory_page: None,
            skills_page: None,
            automations_page: None,
            registry_page: None,
            plugins_page: None,
            swarm_page: None,
            file_colors_page: None,
            scopes_page: None,
            project_structure_page: None,
            build_toolchains_page: None,
            build_cmake_page: None,
            build_run_targets_page: None,
            vcs_issue_navigation_page: None,
            vcs_mappings_page: None,
            http_proxy_page: None,
            web_server_page: None,
            _web_server_events: None,
            settings_sync_page: None,
            notifications_page: None,
            interpreters_page: None,
            dotnet_page: None,
            inspections_page: None,
            todo_page: None,
            color_scheme_page: None,
            postfix_page: None,
            file_templates_page: None,
            live_templates_page: None,
            ide_plugins_page: None,
            trust_page: None,
            languages_servers_page: None,
            vim_page: None,
            spelling_page: None,
            natural_languages_page: None,
            json_schemas_page: None,
            tools_external_tools_page: None,
            tools_ssh_configs_page: None,
            build_deployment_page: None,
            build_deployment_options_page: None,
            focus_handle: cx.focus_handle(),
            // The close button is a DOM control, a tab stop in the reference
            // (DialogButtons' Cancel, SettingsDialog.tsx:440); the page list
            // is the reference's Tree, whose rows rove inside the container's
            // tabIndex-0 root (ui/Tree.tsx:860), so page items stay plain.
            close_focus_handle: tabbable(cx),
            search_input: cx.new(|cx| {
                let placeholder = i18n::text_catalogs(cx).tx("Search settings", &[]);
                InputState::new(window, cx).placeholder(placeholder)
            }),
            page_scope: None,
            page_has_project_scope: false,
            footer_error: None,
            list_scroll: ScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
            page_focus_handles: page_list().iter().map(|_| cx.focus_handle()).collect(),
        };
        this.refresh_scope_gate();
        cx.subscribe(&this.search_input, |_, _, _: &InputEvent, cx| {
            cx.notify();
        })
        .detach();
        this.build_rows(window, cx);
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this
    }

    /// The ScopeSwitch's `projectScope` gate (SettingsDialog.tsx
    /// PageHost): a page shows the switch when its rows carry a
    /// project-scope variant; the chosen scope persists across visits.
    fn refresh_scope_gate(&mut self) {
        let rows = active_page_rows(self.page);
        let has_project = rows.iter().any(|row| row.scope == SettingsScope::Project);
        self.page_has_project_scope = has_project;
        if !has_project {
            self.page_scope = None;
        } else if self.page_scope.is_none() {
            self.page_scope = Some(SettingsScope::Project);
        }
    }

    /// The scope a row commit uses: the ScopeSwitch's choice, else the
    /// row's own scope (pages without the switch).
    fn commit_scope(&self, row_scope: SettingsScope) -> SettingsScope {
        self.page_scope.unwrap_or(row_scope)
    }

    /// Text input state per row, prefilled with the effective value.
    fn build_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The Keymap page swaps its entity in and out like the row pages
        // swap their inputs; it owns its state, so nothing else rebuilds.
        self.keymap_page = if self.page == PageId::Keymap {
            let page = cx.new(|cx| keymap_page::KeymapPage::new(&self.settings, window, cx));
            cx.subscribe(&page, |this, _, _: &keymap_page::KeymapPageEvent, cx| {
                this.commit_keymap(cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.file_types_page = if self.page == PageId::FileTypes {
            let settings = self.settings.clone();
            let registry = ide_gpui::platform::ipc::host(cx).languages.clone();
            let page = cx.new(|cx| file_types_page::FileTypesPage::new(&settings, &registry, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &file_types_page::FileTypesPageEvent, window, cx| {
                let file_types_page::FileTypesPageEvent::Commit(key, raw) = event;
                this.commit_file_types(key.clone(), raw.clone(), window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        // The agents pages mount their entity the same way; their events
        // are self-contained (the pages own their host ops).
        self.memory_page = if self.page == PageId::AgentsMemory {
            Some(cx.new(|cx| {
                let mut page = crate::agents::memory::MemoryPage::new(window, cx);
                page.fetch(cx);
                page
            }))
        } else {
            None
        };
        self.skills_page = if self.page == PageId::AgentsSkills {
            Some(cx.new(|cx| {
                let mut page = crate::agents::skills::SkillsPage::new(window, cx);
                page.fetch(cx);
                page
            }))
        } else {
            None
        };
        self.automations_page = if self.page == PageId::AgentsAutomations {
            Some(cx.new(|cx| {
                let mut pane = crate::agents::automations::AutomationsPane::new(window, cx);
                pane.fetch(cx);
                pane
            }))
        } else {
            None
        };
        self.registry_page = if self.page == PageId::AgentRegistry {
            Some(cx.new(|cx| {
                let mut page = crate::agents::registry::RegistryPage::new(window, cx);
                page.fetch(cx);
                page
            }))
        } else {
            None
        };
        self.plugins_page = if self.page == PageId::AgentPlugins {
            Some(cx.new(|cx| {
                let mut page = crate::agents::registry::PluginsPage::new(window, cx);
                page.fetch(cx);
                page
            }))
        } else {
            None
        };
        // The Swarm machines page (SwarmSettingsPage.tsx): mounted the
        // same way; its settings writes ride the window's settings
        // connection (its SwarmPageEvent).
        self.swarm_page = if self.page == PageId::AgentsSwarm {
            let page = cx.new(|cx| {
                let mut page = swarm_page::SwarmPage::new(window, cx);
                page.settings_updated(&self.settings);
                page.fetch(cx);
                page
            });
            cx.subscribe_in(&page, window, |this, _, event: &swarm_page::SwarmPageEvent, window, cx| {
                match event {
                    swarm_page::SwarmPageEvent::OpenSshConfigurations => {
                        // The PageLink target (SwarmSettingsPage.tsx:75).
                        this.select_page(PageId::ToolsSshConfigurations, window, cx);
                    }
                    _ => this.commit_swarm_page(event, window, cx),
                }
            })
            .detach();
            Some(page)
        } else {
            None
        };
        // The File Colors / Scopes pages mount their entity the same way;
        // their commits ride the window's settings connection.
        self.file_colors_page = if self.page == PageId::FileColors {
            let settings = self.settings.clone();
            let page = cx.new(|cx| scopes_page::FileColorsPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &scopes_page::ScopesPageEvent, window, cx| {
                this.commit_scopes_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.scopes_page = if self.page == PageId::ScopesPage {
            let settings = self.settings.clone();
            let page = cx.new(|cx| scopes_page::ScopesPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &scopes_page::ScopesPageEvent, window, cx| {
                this.commit_scopes_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        // The Project Structure page mounts its entity the same way; its
        // commits ride the window's settings connection and Apply also
        // creates missing web.xml descriptors (projectFacets.ts:96-121).
        self.project_structure_page = if self.page == PageId::ProjectStructure {
            let settings = self.settings.clone();
            let page = cx.new(|cx| project_structure_page::ProjectStructurePage::new(&settings, window, cx));
            cx.subscribe_in(
                &page,
                window,
                |this, _, event: &project_structure_page::ProjectStructurePageEvent, window, cx| {
                    this.commit_project_structure_page(event, window, cx);
                },
            )
            .detach();
            Some(page)
        } else {
            None
        };
        // The build pages mount their entities the same way. Their commits
        // ride the window's settings connection; the Toolchains page also
        // asks the host to detect toolchains, the CMake page to read
        // CMakePresets.json.
        self.build_toolchains_page = if self.page == PageId::BuildToolchains {
            let settings = self.settings.clone();
            let page = cx.new(|cx| build_pages::ToolchainsPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &build_pages::BuildPageEvent, window, cx| {
                this.commit_build_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.build_cmake_page = if self.page == PageId::BuildCmake {
            let settings = self.settings.clone();
            let page = cx.new(|cx| build_pages::CMakePage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &build_pages::BuildPageEvent, window, cx| {
                this.commit_build_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.build_run_targets_page = if self.page == PageId::BuildRunTargets {
            let settings = self.settings.clone();
            let page = cx.new(|cx| build_pages::RunTargetsPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &build_pages::BuildPageEvent, window, cx| {
                this.commit_build_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        // The VCS pages mount their entities the same way. Mappings commits
        // are project-scoped (vcs.tsx projectScope), and its roots refresh
        // through the host's VCS ops.
        self.vcs_issue_navigation_page = if self.page == PageId::VcsIssueNavigation {
            let settings = self.settings.clone();
            let page = cx.new(|cx| vcs_pages::IssueNavigationPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &vcs_pages::VcsPageEvent, window, cx| {
                this.commit_vcs_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.vcs_mappings_page = if self.page == PageId::VcsMappings {
            let settings = self.settings.clone();
            let page = cx.new(|cx| vcs_pages::MappingsPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &vcs_pages::VcsPageEvent, window, cx| {
                this.commit_vcs_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        // The Tools / Deployment list pages mount their entities the same
        // way; their commits ride the window's settings connection, and
        // their test buttons ride the host's ssh / deploy ops.
        self.tools_external_tools_page = if self.page == PageId::ToolsExternalTools {
            let settings = self.settings.clone();
            let page = cx.new(|cx| tools_pages::ExternalToolsPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &tools_pages::ToolsPageEvent, window, cx| {
                this.commit_tools_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.tools_ssh_configs_page = if self.page == PageId::ToolsSshConfigurations {
            let settings = self.settings.clone();
            let page = cx.new(|cx| tools_pages::SshConfigsPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &tools_pages::ToolsPageEvent, window, cx| {
                this.commit_tools_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.build_deployment_page = if self.page == PageId::BuildDeployment {
            let settings = self.settings.clone();
            let page = cx.new(|cx| tools_pages::DeploymentPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &tools_pages::ToolsPageEvent, window, cx| {
                this.commit_tools_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.build_deployment_options_page = if self.page == PageId::BuildDeploymentOptions {
            let settings = self.settings.clone();
            let page = cx.new(|cx| tools_pages::DeploymentOptionsPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &tools_pages::ToolsPageEvent, window, cx| {
                this.commit_tools_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        // The system pages mount their entities the same way; their events
        // ride the window's settings connection and host ops.
        self.http_proxy_page = if self.page == PageId::HttpProxy {
            let settings = self.settings.clone();
            let page = cx.new(|cx| system_pages::HttpProxyPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &system_pages::SystemPageEvent, window, cx| {
                this.commit_system_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        // The Web Server page mounts its entity the same way; its events
        // ride the window's settings connection and the web_server ops.
        self.web_server_page = if self.page == PageId::ToolsWebServer {
            let settings = self.settings.clone();
            let page = cx.new(|cx| system_pages::WebServerPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &system_pages::SystemPageEvent, window, cx| {
                this.commit_system_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        // webServer.tsx:30: reload the status row when the server reports a
        // new status (the start/stop ops emit it), and when a webServer*
        // setting changes (the settingsChanged filter).
        self._web_server_events = self.web_server_page.as_ref().and_then(|page| {
            if !cx.has_global::<ide_gpui::platform::ipc::EventBus>() {
                return None;
            }
            let weak = page.downgrade();
            let notify = Arc::new(tokio::sync::Notify::new());
            let handler_notify = notify.clone();
            let bus = cx.global::<ide_gpui::platform::ipc::EventBus>();
            let subscription = bus.subscribe(
                WindowRegistry::MAIN,
                "webServerStatusChanged",
                Arc::new(move |event: &ide_core::IdeEvent| {
                    if matches!(event, ide_core::IdeEvent::WebServerStatusChanged) {
                        handler_notify.notify_one();
                    }
                }),
            );
            cx.spawn(async move |_, cx| {
                loop {
                    notify.notified().await;
                    if let Some(handle) = weak.upgrade() {
                        let _ = handle.update(cx, |_, cx: &mut Context<system_pages::WebServerPage>| {
                            cx.emit(system_pages::SystemPageEvent::WebServerLoad)
                        });
                    }
                }
            })
            .detach();
            Some(subscription)
        });
        self.settings_sync_page = if self.page == PageId::SettingsSync {
            let settings = self.settings.clone();
            let page = cx.new(|cx| system_pages::SettingsSyncPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &system_pages::SystemPageEvent, window, cx| {
                this.commit_system_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.notifications_page = if self.page == PageId::Notifications {
            let settings = self.settings.clone();
            let page = cx.new(|cx| system_pages::NotificationsPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &system_pages::SystemPageEvent, window, cx| {
                this.commit_system_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.interpreters_page = if self.page == PageId::PythonInterpreters {
            let settings = self.settings.clone();
            let page = cx.new(|cx| system_pages::InterpretersPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &system_pages::SystemPageEvent, window, cx| {
                this.commit_system_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.dotnet_page = if self.page == PageId::Dotnet {
            let page = cx.new(|cx| system_pages::DotnetPage::new(window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &system_pages::SystemPageEvent, window, cx| {
                this.commit_system_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.inspections_page = if self.page == PageId::EditorInspections {
            let settings = self.settings.clone();
            let has_project = self.project_root(cx).is_some();
            let page = cx.new(|cx| system_pages::InspectionsPage::new(&settings, has_project, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &system_pages::SystemPageEvent, window, cx| {
                this.commit_system_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.todo_page = if self.page == PageId::EditorTodo {
            let page = cx.new(|cx| system_pages::TodoSettingsPage::new(window, cx));
            Some(page)
        } else {
            None
        };
        self.color_scheme_page = if self.page == PageId::EditorColorScheme {
            let settings = self.settings.clone();
            let page = cx.new(|cx| color_scheme_page::ColorSchemePage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &system_pages::SystemPageEvent, window, cx| {
                this.commit_system_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.postfix_page = if self.page == PageId::EditorGeneralPostfixCompletion {
            let page = cx.new(|cx| templates_pages::PostfixPage::new(window, cx));
            Some(page)
        } else {
            None
        };
        self.file_templates_page = if self.page == PageId::EditorFileTemplates {
            let page = cx.new(|cx| templates_pages::FileTemplatesPage::new(window, cx));
            Some(page)
        } else {
            None
        };
        self.live_templates_page = if self.page == PageId::EditorLiveTemplates {
            let page = cx.new(|cx| templates_pages::LiveTemplatesPage::new(window, cx));
            Some(page)
        } else {
            None
        };
        self.ide_plugins_page = if self.page == PageId::Plugins {
            let page = plugins_page::PluginsPage::new(window, cx);
            Some(page)
        } else {
            None
        };
        self.trust_page = if self.page == PageId::ProjectTrust {
            let page = cx.new(|cx| trust_page::TrustPage::new(cx));
            cx.subscribe_in(&page, window, |this, _, event: &trust_page::TrustPageEvent, window, cx| {
                this.commit_trust_page(event, window, cx);
            })
            .detach();
            // The first decisions load (refresh's useEffect): the page shows
            // Loading… until they land.
            let host = ide_gpui::platform::ipc::host(cx);
            let runtime = host.runtime.clone();
            let result = runtime.spawn_blocking({
                let host = host.clone();
                move || ide_host::ops::project::project_trust_list(&host)
            });
            let page_for_load = page.clone();
            cx.spawn_in(window, async move |_, cx| {
                let decisions = result.await.map_err(|e| e.to_string()).and_then(|d| d.map_err(|e| e.to_string()));
                let _ = page_for_load.update(cx, |page, cx| page.refreshed(decisions, cx));
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.languages_servers_page = if self.page == PageId::LanguagesServers {
            let settings = self.settings.clone();
            let page = cx.new(|cx| system_pages::LanguageServersPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &system_pages::SystemPageEvent, window, cx| {
                this.commit_system_page(event, window, cx);
            })
            .detach();
            // The page emitted ToolsList in new(); answer it with the host's
            // language list right away.
            let host = ide_gpui::platform::ipc::host(cx);
            let langs = host.languages.all().into_iter().map(|l| (l.name, l.id.to_string())).collect();
            page.update(cx, |page, cx| page.languages_updated(langs, cx));
            Some(page)
        } else {
            None
        };
        self.vim_page = if self.page == PageId::EditorVim {
            let settings = self.settings.clone();
            Some(cx.new(|cx| vim_page::VimSettingsPage::new(&settings, window, cx)))
        } else {
            None
        };
        self.spelling_page = if self.page == PageId::EditorSpelling {
            let settings = self.settings.clone();
            let page = cx.new(|cx| spelling_page::SpellingPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &spelling_page::SpellingPageEvent, window, cx| {
                this.commit_spelling_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.natural_languages_page = if self.page == PageId::EditorNaturalLanguages {
            Some(cx.new(|cx| spelling_page::NaturalLanguagesPage::new(window, cx)))
        } else {
            None
        };
        self.json_schemas_page = if self.page == PageId::JsonSchemas {
            let settings = self.settings.clone();
            let page = cx.new(|cx| json_schemas_page::JsonSchemasPage::new(&settings, window, cx));
            cx.subscribe_in(&page, window, |this, _, event: &json_schemas_page::JsonSchemasPageEvent, window, cx| {
                this.commit_json_schemas_page(event, window, cx);
            })
            .detach();
            Some(page)
        } else {
            None
        };
        self.rows = active_page_rows(self.page)
            .iter()
            .map(|row| {
                let value = row.display_value(&self.settings);
                let input = cx.new(|cx| {
                    let mut state = InputState::new(window, cx);
                    state.set_value(value, window, cx);
                    state
                });
                cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                RowInput { input }
            })
            .collect();
    }

    /// Persists the Keymap page's edits (KeymapChanged): `keymap`,
    /// `keymapOverrides` and `customKeymaps`, Global scope, then rebuilds the
    /// live dispatcher table from the returned effective settings (the
    /// `preset_switch` route). KeymapPage.tsx commits through
    /// setGlobalSetting the same way the row pages commit one key.
    fn commit_keymap(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &self.keymap_page else { return };
        let (keymap, overrides, customs) = page.read(cx).commit_values();
        let raw_overrides = serde_json::to_string(&overrides).unwrap_or_else(|_| "{}".into());
        let raw_customs = serde_json::to_string(&serde_json::to_value(&customs).unwrap_or(serde_json::json!({})))
            .unwrap_or_else(|_| "{}".into());
        for (key, raw) in [
            ("keymap", serde_json::Value::from(keymap).to_string()),
            ("keymapOverrides", raw_overrides),
            ("customKeymaps", raw_customs),
        ] {
            let weak = cx.weak_entity();
            set_global_setting(
                move |cx: &mut App, settings: Settings| {
                    weak.update(cx, |this, cx| {
                        this.settings = settings;
                        this.apply_live_keymap(cx);
                    })
                    .ok();
                },
                key,
                raw,
                cx,
            );
        }
    }

    /// Persists a File Types page commit (Global scope, the page's raw
    /// JSON): `files.fileTypes`, `files.ignoredNames` or `files.exclude`.
    /// The effective settings come back and rebuild the page's fields
    /// (the same commit-and-refresh contract `commit_row` has).
    fn commit_file_types(&mut self, key: String, raw: String, window: &mut Window, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let result =
            runtime.spawn_blocking(move || settings_set(&host, WindowRegistry::MAIN, SettingsScope::Global, key, raw));
        cx.spawn_in(window, async move |this, cx| {
            let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
            let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                match outcome {
                    Ok(settings) => {
                        this.settings = settings;
                        this.error = None;
                        this.footer_error = None;
                    }
                    Err(message) => this.error = Some(("files.fileTypes", message)),
                }
                if let Some(page) = this.file_types_page.clone() {
                    let settings = this.settings.clone();
                    page.update(cx, |page, cx| page.settings_updated(settings, window, cx));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The Swarm machines page's settings write (SwarmSettingsPage.tsx:31-32):
    /// `agents.swarm.machines` / `agents.swarm.memberModels`, user scope
    /// (ide-core marks `[agents.swarm]` user-only, settings.rs:207).
    fn commit_swarm_page(&mut self, event: &swarm_page::SwarmPageEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, raw) = match event {
            swarm_page::SwarmPageEvent::SetMachines(raw) => ("agents.swarm.machines", raw.clone()),
            swarm_page::SwarmPageEvent::SetMemberModels(raw) => ("agents.swarm.memberModels", raw.clone()),
            // Routed to select_page in the mount subscription.
            swarm_page::SwarmPageEvent::OpenSshConfigurations => return,
        };
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let result = runtime.spawn_blocking(move || {
            settings_set(&host, WindowRegistry::MAIN, SettingsScope::Global, key.to_owned(), raw)
        });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
            let _ = this.update_in(cx, move |this: &mut SettingsWindow, _window, cx| {
                match outcome {
                    Ok(settings) => {
                        this.settings = settings;
                        this.error = None;
                        this.footer_error = None;
                    }
                    Err(message) => this.error = Some(("agents.swarm", message)),
                }
                if let Some(page) = this.swarm_page.clone() {
                    let settings = this.settings.clone();
                    page.update(cx, |page, cx| {
                        page.settings_updated(&settings);
                        cx.notify();
                    });
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Persists a File Colors / Scopes page commit (ScopesPageEvent::Commit:
    /// `fileColors` or `scopes`, Project scope per scopes.ts). The effective
    /// settings come back and refresh the mounted page.
    fn commit_scopes_page(
        &mut self,
        event: &scopes_page::ScopesPageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scopes_page::ScopesPageEvent::Commit(key, raw) = event;
        let commit_key: &'static str = if key == "fileColors" { "fileColors" } else { "scopes" };
        let key = key.clone();
        let raw = raw.clone();
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let result = runtime.spawn_blocking(move || {
            settings_set(&host, WindowRegistry::MAIN, SettingsScope::Project, key.clone(), raw.clone())
        });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
            let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                match outcome {
                    Ok(settings) => {
                        this.settings = settings;
                        this.error = None;
                        this.footer_error = None;
                    }
                    Err(message) => this.error = Some((commit_key, message)),
                }
                if let Some(page) = this.file_colors_page.clone() {
                    let settings = this.settings.clone();
                    page.update(cx, |page, cx| page.settings_updated(settings, cx));
                }
                if let Some(page) = this.scopes_page.clone() {
                    let settings = this.settings.clone();
                    page.update(cx, |page, cx| page.settings_updated(settings, window, cx));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Persists a Project Structure page commit (projectStructure.facets,
    /// Project scope like the TS dialog's useProjectSetting) and, on the
    /// CreateWebDescriptors event, creates the facets' missing web.xml
    /// descriptors off the UI thread (projectFacets.ts:96-121).
    fn commit_project_structure_page(
        &mut self,
        event: &project_structure_page::ProjectStructurePageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let result = match event {
            project_structure_page::ProjectStructurePageEvent::Commit(raw) => {
                let raw = raw.clone();
                runtime.spawn_blocking(move || {
                    settings_set(
                        &host,
                        WindowRegistry::MAIN,
                        SettingsScope::Project,
                        "projectStructure.facets".to_string(),
                        raw,
                    )
                    .map_err(|e| e.to_string())
                })
            }
            project_structure_page::ProjectStructurePageEvent::CreateWebDescriptors { facets, versions } => {
                let Some(root) = self.project_root(cx) else { return };
                let root = std::path::PathBuf::from(root);
                let facets = facets.clone();
                let versions = versions.clone();
                let current = self.settings.clone();
                runtime.spawn_blocking(move || {
                    project_structure_page::create_web_descriptors(&root, &facets, &versions)
                        // The pass only writes files; the settings stay as they are.
                        .map(|_| current)
                })
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            let outcome = result.await.map_err(|e| e.to_string()).and_then(|inner| inner);
            let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                match outcome {
                    Ok(settings) => {
                        this.settings = settings;
                        this.error = None;
                        this.footer_error = None;
                    }
                    Err(message) => this.error = Some(("projectStructure.facets", message)),
                }
                if let Some(page) = this.project_structure_page.clone() {
                    let settings = this.settings.clone();
                    page.update(cx, |page, cx| page.settings_updated(settings, window, cx));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Persists a Spelling page commit (spelling.tsx's useSetting scopes):
    /// `spelling.projectWords` at Project scope, `spelling.ideWords`,
    /// `spelling.customDictionaries` and `spelling.defaultDictionary` at
    /// Global scope (ide-core inspection_settings.rs SpellingSettings).
    /// Persists a Spelling page commit (spelling.tsx's useSetting scopes):
    /// `spelling.projectWords` at Project scope, `spelling.ideWords`,
    /// `spelling.customDictionaries` and `spelling.defaultDictionary` at
    /// Global scope (ide-core inspection_settings.rs SpellingSettings).
    fn commit_spelling_page(
        &mut self,
        event: &spelling_page::SpellingPageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spelling_page::SpellingPageEvent::Commit(scope, key, raw) = event;
        let (key, raw, scope) = (key.clone(), raw.clone(), *scope);
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let result = runtime.spawn_blocking(move || settings_set(&host, WindowRegistry::MAIN, scope, key, raw));
        cx.spawn_in(window, async move |this, cx| {
            let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
            let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                match outcome {
                    Ok(settings) => {
                        this.settings = settings;
                        this.error = None;
                        this.footer_error = None;
                    }
                    Err(message) => this.error = Some(("spelling", message)),
                }
                if let Some(page) = this.spelling_page.clone() {
                    let settings = this.settings.clone();
                    page.update(cx, |page, cx| page.settings_updated(settings, window, cx));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Persists a JSON Schema Mappings commit (`jsonSchemas`, Project
    /// scope per languages.tsx:229): one settings_set writing the whole list.
    fn commit_json_schemas_page(
        &mut self,
        event: &json_schemas_page::JsonSchemasPageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let json_schemas_page::JsonSchemasPageEvent::Commit(key, raw) = event;
        let (key, raw) = (key.clone(), raw.clone());
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let result =
            runtime.spawn_blocking(move || settings_set(&host, WindowRegistry::MAIN, SettingsScope::Project, key, raw));
        cx.spawn_in(window, async move |this, cx| {
            let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
            let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                match outcome {
                    Ok(settings) => {
                        this.settings = settings;
                        this.error = None;
                        this.footer_error = None;
                    }
                    Err(message) => this.error = Some(("jsonSchemas", message)),
                }
                if let Some(page) = this.json_schemas_page.clone() {
                    let settings = this.settings.clone();
                    page.update(cx, |page, cx| page.settings_updated(settings, window, cx));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Persists a build page commit (BuildPageEvent::Commit: `toolchains`,
    /// `cmake.*` or `runTargets` / `run.defaultTarget`, Global scope) and
    /// runs the page's side effects: `toolchains_detect` for the Toolchains
    /// Detect button, `cmake_profiles` for the CMake page's presets.
    fn commit_build_page(&mut self, event: &build_pages::BuildPageEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            build_pages::BuildPageEvent::Commit(key, raw) => {
                let key = key.clone();
                let raw = raw.clone();
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime
                    .spawn_blocking(move || settings_set(&host, WindowRegistry::MAIN, SettingsScope::Global, key, raw));
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                        match outcome {
                            Ok(settings) => {
                                this.settings = settings;
                                this.error = None;
                                this.footer_error = None;
                            }
                            Err(message) => this.error = Some(("toolchains", message)),
                        }
                        this.refresh_build_pages(window, cx);
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            }
            build_pages::BuildPageEvent::DetectToolchains => {
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result =
                    runtime.spawn_blocking(move || host.runtime.block_on(ide_host::ops::build::toolchains_detect()));
                cx.spawn_in(window, async move |this, cx| {
                    let found = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        if let Some(page) = this.build_toolchains_page.clone()
                            && let Ok(found) = found
                        {
                            page.update(cx, |page, cx| page.detection_updated(found, cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            build_pages::BuildPageEvent::RefreshPresets => {
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || {
                    host.runtime.block_on(ide_host::ops::build::cmake_profiles(&host, WindowRegistry::MAIN))
                });
                cx.spawn_in(window, async move |this, cx| {
                    let presets = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                        if let Some(page) = this.build_cmake_page.clone() {
                            let (profiles, error) = match presets {
                                Ok(list) => (list.profiles, list.presets_error),
                                Err(message) => (Vec::new(), Some(message)),
                            };
                            page.update(cx, |page, cx| page.presets_updated(profiles, error, window, cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    /// Refreshes the mounted build pages after the effective settings come
    /// back from a commit (the commit-and-refresh contract of `commit_row`).
    fn refresh_build_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        if let Some(page) = self.build_toolchains_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings.clone(), window, cx));
        }
        if let Some(page) = self.build_cmake_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings.clone(), window, cx));
        }
        if let Some(page) = self.build_run_targets_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings, window, cx));
        }
    }

    /// Persists a VCS page commit (VcsPageEvent::Commit, Project scope per
    /// vcs.tsx `projectScope: true`), refreshes the detected roots when the
    /// Mappings page asks, and opens the folder picker for its Add button.
    fn commit_vcs_page(&mut self, event: &vcs_pages::VcsPageEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            vcs_pages::VcsPageEvent::Commit(key, raw) => {
                let key = key.clone();
                let raw = raw.clone();
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || {
                    settings_set(&host, WindowRegistry::MAIN, SettingsScope::Project, key, raw)
                });
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                        match outcome {
                            Ok(settings) => {
                                this.settings = settings;
                                this.error = None;
                                this.footer_error = None;
                            }
                            Err(message) => this.error = Some(("vcs.mappings", message)),
                        }
                        if let Some(page) = this.vcs_issue_navigation_page.clone() {
                            let settings = this.settings.clone();
                            page.update(cx, |page, cx| page.settings_updated(settings, window, cx));
                        }
                        if let Some(page) = this.vcs_mappings_page.clone() {
                            let settings = this.settings.clone();
                            page.update(cx, |page, cx| page.settings_updated(settings, cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            }
            vcs_pages::VcsPageEvent::RefreshRoots => {
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || {
                    let detected = host
                        .runtime
                        .block_on(ide_host::ops::vcs::commands::vcs_detected_roots(&host, WindowRegistry::MAIN));
                    let roots =
                        host.runtime.block_on(ide_host::ops::vcs::commands::vcs_roots(&host, WindowRegistry::MAIN));
                    (detected, roots)
                });
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await;
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        if let Some(page) = this.vcs_mappings_page.clone() {
                            // Any project open at all carries its root; the
                            // detected list distinguishes "host says none"
                            // from "no project".
                            let root = this.project_root(cx);
                            let (detected, registered) = match outcome {
                                Ok((Ok(detected), Ok(roots))) => (
                                    Some(
                                        detected
                                            .into_iter()
                                            .map(|p| p.to_string_lossy().into_owned())
                                            .collect::<Vec<_>>(),
                                    ),
                                    roots
                                        .into_iter()
                                        .map(|r| {
                                            let kind = serde_json::to_value(r.kind)
                                                .ok()
                                                .and_then(|v| v.as_str().map(str::to_string))
                                                .unwrap_or_else(|| "git".into());
                                            (r.root.to_string_lossy().into_owned(), kind)
                                        })
                                        .collect::<Vec<_>>(),
                                ),
                                _ => (None, Vec::new()),
                            };
                            let detected = detected.filter(|_| root.is_some());
                            page.update(cx, |page, cx| page.roots_updated(root, detected, registered, cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            vcs_pages::VcsPageEvent::PickRoot => {
                // The Add button picks a folder (vcs.tsx FolderPicker): its
                // absolute path becomes the mapping key.
                let root = self.project_root(cx);
                let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: None,
                });
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Ok(Some(paths))) = receiver.await else { return };
                    let Some(path) = paths.into_iter().next() else { return };
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        let key = vcs_pages::mapping_key(root.as_deref().unwrap_or_default(), &path.to_string_lossy());
                        if let Some(page) = this.vcs_mappings_page.clone() {
                            page.update(cx, |page, cx| page.root_picked(key, cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    /// Persists a Tools / Deployment page event. Commits ride `settings_set`
    /// with the page's scope (externalTools / ssh.configs Global,
    /// deployment.* Project, their TS `projectScope`); the test buttons
    /// ride the host's ssh / deploy ops, which block, so on the runtime.
    fn commit_tools_page(&mut self, event: &tools_pages::ToolsPageEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            tools_pages::ToolsPageEvent::Commit(scope, key, raw) => {
                let scope = *scope;
                let key = key.clone();
                let raw = raw.clone();
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || settings_set(&host, WindowRegistry::MAIN, scope, key, raw));
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                        match outcome {
                            Ok(settings) => {
                                this.settings = settings;
                                this.error = None;
                                this.footer_error = None;
                            }
                            Err(message) => this.error = Some(("externalTools", message)),
                        }
                        this.refresh_tools_pages(window, cx);
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            }
            tools_pages::ToolsPageEvent::TestSsh(config, secret) => {
                let config = config.clone();
                let secret = secret.clone();
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result =
                    runtime.spawn_blocking(move || host.runtime.block_on(ssh::ssh_test(&host, config, secret)));
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result
                        .await
                        .map_err(|e| (None, e.to_string()))
                        .and_then(|r| r.map_err(|e| (Some(e.kind), e.message)));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        if let Some(page) = this.tools_ssh_configs_page.clone() {
                            page.update(cx, |page, cx| page.ssh_test_finished(outcome, cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            tools_pages::ToolsPageEvent::TrustSsh(id) => {
                let id = id.clone();
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || host.runtime.block_on(ssh::ssh_trust_host(&host, id)));
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result
                        .await
                        .map_err(|e| (None, e.to_string()))
                        .and_then(|r| r.map_err(|e| (Some(e.kind), e.message)));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        if let Some(page) = this.tools_ssh_configs_page.clone() {
                            page.update(cx, |page, cx| {
                                if outcome.is_ok() {
                                    page.ssh_trust_finished(cx);
                                } else {
                                    let (kind, message) = outcome.err().unwrap_or((None, String::new()));
                                    page.ssh_test_finished(Err((kind, message)), cx);
                                }
                            });
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            tools_pages::ToolsPageEvent::SetSshSecret(id, secret, save) => {
                let id = id.clone();
                let secret = secret.clone();
                let save = *save;
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                runtime.spawn_blocking(move || ssh::ssh_set_secret(&host, WindowRegistry::MAIN, id, secret, save));
            }
            tools_pages::ToolsPageEvent::TestDeployment(connection, path, password) => {
                let connection = connection.clone();
                let path = path.clone();
                let password = password.clone();
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || {
                    host.runtime.block_on(deploy::deploy_test_connection(&host, connection, path, password))
                });
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.message));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        if let Some(page) = this.build_deployment_page.clone() {
                            page.update(cx, |page, cx| page.deploy_test_finished(outcome, cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    /// Refreshes the mounted Tools / Deployment pages after the effective
    /// settings come back from a commit.
    fn refresh_tools_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        if let Some(page) = self.tools_external_tools_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings.clone(), window, cx));
        }
        if let Some(page) = self.tools_ssh_configs_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings.clone(), window, cx));
        }
        if let Some(page) = self.build_deployment_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings.clone(), window, cx));
        }
        if let Some(page) = self.build_deployment_options_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings, window, cx));
        }
    }

    /// Persists a system page commit (SystemPageEvent::Commit at its own
    /// scope), runs the host calls Sync Now / Check Connection / sdk_detect
    /// ask for, and refreshes the mounted system pages with the effective
    /// settings that come back.
    fn commit_system_page(
        &mut self,
        event: &system_pages::SystemPageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            system_pages::SystemPageEvent::Commit(scope, key, raw) => {
                let scope = *scope;
                let key = key.clone();
                let raw = raw.clone();
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || settings_set(&host, WindowRegistry::MAIN, scope, key, raw));
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                        match outcome {
                            Ok(settings) => {
                                this.settings = settings;
                                this.error = None;
                                this.footer_error = None;
                            }
                            Err(message) => this.error = Some(("system", message)),
                        }
                        this.refresh_system_pages(window, cx);
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            }
            system_pages::SystemPageEvent::QueryLocalChanges => {
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime
                    .spawn_blocking(move || ide_host::ops::settings_sync::has_local_changes(&host, &BTreeMap::new()));
                cx.spawn_in(window, async move |this, cx| {
                    let changed = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        if let Some(page) = this.settings_sync_page.clone() {
                            page.update(cx, |page, cx| page.local_changes_updated(changed.ok(), cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::SyncNow => {
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                if let Some(page) = self.settings_sync_page.clone() {
                    page.update(cx, |page, cx| page.sync_updated(system_pages::SyncState::Running, cx));
                }
                let result = runtime.spawn_blocking(move || {
                    ide_host::ops::settings_sync::sync_now(&host, &BTreeMap::new(), None, true)
                });
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        let text = match outcome {
                            Ok(result) => {
                                if result.needs_choice {
                                    "The repository already holds settings. Sync Now to choose what happens to this computer's.".into()
                                } else {
                                    "Settings synced".into()
                                }
                            }
                            Err(message) => message,
                        };
                        if let Some(page) = this.settings_sync_page.clone() {
                            page.update(cx, |page, cx| {
                                page.sync_updated(system_pages::SyncState::Done(text), cx)
                            });
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::CheckConnection(proxy, url) => {
                let proxy = proxy.clone();
                let url = url.clone();
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                if let Some(page) = self.http_proxy_page.clone() {
                    page.update(cx, |page, cx| page.check_updated(system_pages::CheckState::Running, cx));
                }
                let result = runtime.spawn_blocking(move || {
                    let cancel = tokio_util::sync::CancellationToken::new();
                    host.runtime.block_on(ide_http::client::check_connection(&proxy, &url, &cancel))
                });
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        let state = match outcome {
                            Ok(status) => system_pages::CheckState::Ok(status),
                            Err(message) => system_pages::CheckState::Failed(message),
                        };
                        if let Some(page) = this.http_proxy_page.clone() {
                            page.update(cx, |page, cx| page.check_updated(state, cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::DetectInterpreters => {
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || {
                    host.runtime.block_on(ide_host::ops::sdk::sdk_detect(&host, WindowRegistry::MAIN, SdkKind::Python))
                });
                cx.spawn_in(window, async move |this, cx| {
                    let found = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        if let Some(page) = this.interpreters_page.clone()
                            && let Ok(found) = found
                        {
                            let rows: Vec<system_pages::InterpreterRow> = found
                                .into_iter()
                                .map(|sdk| system_pages::InterpreterRow {
                                    path: sdk.path.to_string_lossy().into_owned(),
                                    name: sdk.name,
                                    source: sdk.source,
                                    added: false,
                                })
                                .collect();
                            page.update(cx, |page, cx| page.detection_updated(rows, cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::ToolsList => {
                // refreshTools + checkToolUpdates (store.ts).
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let list_host = host.clone();
                let result = runtime.spawn_blocking(move || {
                    list_host.runtime.block_on(ide_host::ops::tools::tools_list(&list_host, WindowRegistry::MAIN))
                });
                let updates_request = ide_gpui::platform::ipc::next_request_id();
                let updates_host = host.clone();
                let updates = host.runtime.spawn_blocking(move || {
                    updates_host.runtime.block_on(ide_host::ops::tools::tools_updates(
                        &updates_host,
                        WindowRegistry::MAIN,
                        updates_request,
                    ))
                });
                cx.spawn_in(window, async move |this, cx| {
                    let tools = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.message));
                    let found_updates = updates.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.message));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                        if let Some(page) = this.languages_servers_page.clone() {
                            let (list, error) = match tools {
                                Ok(list) => (list, None),
                                Err(message) => (Vec::new(), Some(message)),
                            };
                            page.update(cx, |page, cx| page.tools_updated(list, error, window, cx));
                            if let Ok(list) = found_updates {
                                page.update(cx, |page, cx| page.updates_updated(list, cx));
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::ToolsInstall(name) => {
                // tools_install with the streamed log (store.ts installTool);
                // lines drain at completion like the JDK download overlay.
                let name = name.clone();
                let request = ide_gpui::platform::ipc::next_request_id();
                let stream = ide_gpui::platform::ipc::Stream::new(cx, request);
                let queue = Arc::new(system_pages::InstallLogQueue::default());
                let log_queue = queue.clone();
                let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
                    if value.get("type").and_then(serde_json::Value::as_str) == Some("line")
                        && let Some(text) = value.get("text").and_then(serde_json::Value::as_str)
                    {
                        log_queue.push(text.to_string());
                    }
                }));
                let channel = stream.ops_channel::<ide_tools::InstallEvent>();
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let install_name = name.clone();
                let result = runtime.spawn_blocking(move || {
                    host.runtime.block_on(ide_host::ops::tools::tools_install(
                        &host,
                        WindowRegistry::MAIN,
                        install_name,
                        request,
                        channel,
                    ))
                });
                if let Some(page) = self.languages_servers_page.clone() {
                    page.update(cx, |page, cx| page.install_started(&name, request, cx));
                }
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.message));
                    let drained = queue.take();
                    let _ = subscription;
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                        if let Some(page) = this.languages_servers_page.clone() {
                            let error = outcome.err();
                            page.update(cx, |page, cx| page.install_finished(&name, drained, error, window, cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::ToolsCancel(request) => {
                ide_gpui::platform::ipc::host(cx).cancel_request(*request);
            }
            system_pages::SystemPageEvent::ToolsUninstall(name) => {
                let name = name.clone();
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || {
                    host.runtime.block_on(ide_host::ops::tools::tools_uninstall(&host, WindowRegistry::MAIN, name))
                });
                cx.spawn_in(window, async move |this, cx| {
                    let _ = result.await;
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _window, cx| {
                        // The status refreshes through a new list.
                        if let Some(page) = this.languages_servers_page.clone() {
                            page.update(cx, |page, cx| {
                                page.refresh_started();
                                cx.emit(system_pages::SystemPageEvent::ToolsList);
                            });
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::BrowseServerExecutable(name) => {
                // chooseExecutable: the picked path writes the field's commit
                // (ExecutableRow set).
                let prompt = i18n::text_catalogs(cx).tx("Select the server executable", &[]);
                let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(prompt.into()),
                });
                let name = name.clone();
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Ok(Some(paths))) = receiver.await else { return };
                    let Some(path) = paths.into_iter().next() else { return };
                    let value = path.to_string_lossy().to_string();
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                        if let Some(page) = this.languages_servers_page.clone() {
                            page.update(cx, |page, cx| page.executable_picked(&name, value, window, cx));
                        }
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::AddInterpreter => {
                crate::actions::push(crate::actions::ShellAction::OpenAddInterpreterDialog);
            }
            system_pages::SystemPageEvent::ProfileNameDialog(mode, level) => {
                if let Some(page) = self.inspections_page.clone() {
                    page.update(cx, |page, cx| page.name_dialog_requested(*mode, *level, window, cx));
                }
            }
            system_pages::SystemPageEvent::RemoveInterpreter
            | system_pages::SystemPageEvent::ProfileNameCancel
            | system_pages::SystemPageEvent::ProfileNameConfirm => {
                // Handled inside the page entities; nothing to do here.
            }
            system_pages::SystemPageEvent::DotnetStatus => {
                // DotnetPage.tsx load: sdk_dotnet_status; the page rebuilds
                // its rows from the answer (its first `dotnet` run can take
                // a while, so the op stays off the UI thread).
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || {
                    host.runtime.block_on(ide_host::ops::sdk::sdk_dotnet_status(&host, WindowRegistry::MAIN))
                });
                cx.spawn_in(window, async move |this, cx| {
                    let answer = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                        if let Some(page) = this.dotnet_page.clone() {
                            let answer = answer.clone();
                            page.update(cx, move |page, cx| {
                                page.status_updated(answer, window, cx);
                            });
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::DotnetPin(version) => {
                // DotnetPage.tsx run(change): sdk_dotnet_pin, then the whole
                // status reloads (pin_finished).
                let version = version.clone();
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || {
                    host.runtime.block_on(ide_host::ops::sdk::sdk_dotnet_pin(&host, WindowRegistry::MAIN, version))
                });
                cx.spawn_in(window, async move |this, cx| {
                    let _outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _window, cx| {
                        // Success or failure alike, DotnetPage.tsx's run(change)
                        // reloads the whole status (the load's change path
                        // shows the SDK the pin left behind).
                        if let Some(page) = this.dotnet_page.clone() {
                            page.update(cx, |page, cx| page.pin_finished(cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::WebServerLoad => {
                // webServer.tsx useStatus's load (web_server_status).
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let result = runtime.spawn_blocking(move || ide_host::ops::web::web_server_status(&host));
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        if let Some(page) = this.web_server_page.clone() {
                            page.update(cx, |page, cx| page.status_updated(outcome, cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::WebServerStatus(result) => {
                if let Some(page) = self.web_server_page.clone() {
                    page.update(cx, |page, cx| page.status_updated(result.clone(), cx));
                }
                cx.notify();
            }
            system_pages::SystemPageEvent::WebServerToggle => {
                // ServerControl's toggle: start when stopped, stop when
                // running (the page already flipped pending).
                let host = ide_gpui::platform::ipc::host(cx);
                let runtime = host.runtime.clone();
                let running = self.web_server_page.as_ref().and_then(|page| page.read(cx).running()).unwrap_or(false);
                let result = runtime.spawn_blocking(move || {
                    if running {
                        host.runtime.block_on(ide_host::ops::web::web_server_stop(&host))
                    } else {
                        host.runtime.block_on(ide_host::ops::web::web_server_start(&host)).map(|_| ())
                    }
                });
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _, cx| {
                        if let Some(page) = this.web_server_page.clone() {
                            match outcome {
                                // done(): reload the status row.
                                Ok(()) => page.update(cx, |page, cx| page.toggle_done(cx)),
                                Err(message) => page.update(cx, |page, cx| page.toggle_failed(message, cx)),
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            system_pages::SystemPageEvent::WebServerOpenUrl(url) => {
                // webServer.tsx's Open in Browser (web_open).
                let url = url.clone();
                let _ = ide_web::open(&url, None);
            }
        }
    }

    /// Runs a Project Trust page event: every button is a host op
    /// (project_trust_set / project_trust_remove_location /
    /// project_trust_add_location after the folder pick), then the fresh
    /// decisions come back (index.tsx refresh after each call).
    fn commit_trust_page(&mut self, event: &trust_page::TrustPageEvent, window: &mut Window, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let finish = move |this: &mut SettingsWindow,
                           cx: &mut Context<SettingsWindow>,
                           outcome: Result<(), String>,
                           runtime: tokio::runtime::Handle,
                           host: std::sync::Arc<ide_host::Host>| {
            if let Err(message) = outcome {
                this.error = Some(("projectTrust", message.to_string()));
            }
            // refresh: the fresh decisions whatever the outcome.
            let result = runtime.spawn_blocking({
                let host = host.clone();
                move || ide_host::ops::project::project_trust_list(&host)
            });
            cx.spawn(async move |this, cx| {
                let decisions = result.await.map_err(|e| e.to_string()).and_then(|d| d.map_err(|e| e.to_string()));
                let _ = this.update(cx, move |this: &mut SettingsWindow, cx| {
                    if let Some(page) = this.trust_page.clone() {
                        page.update(cx, |page, cx| page.refreshed(decisions, cx));
                    }
                    cx.notify();
                });
            })
            .detach();
        };
        match event {
            trust_page::TrustPageEvent::AddLocation => {
                let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: None,
                });
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Ok(Some(paths))) = receiver.await else { return };
                    let Some(path) = paths.into_iter().next() else { return };
                    let outcome = {
                        let host = host.clone();
                        runtime
                            .spawn(async move { ide_host::ops::project::project_trust_add_location(&host, path).await })
                            .await
                    };
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _window, cx| {
                        finish(
                            this,
                            cx,
                            outcome.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())),
                            runtime,
                            host,
                        );
                        cx.notify();
                    });
                })
                .detach();
            }
            trust_page::TrustPageEvent::Revoke(path) => {
                let path = path.clone();
                let result = runtime.spawn({
                    let host = host.clone();
                    async move { ide_host::ops::project::project_trust_set(&host, path, false, false).await }
                });
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _window, cx| {
                        finish(this, cx, outcome, runtime, host);
                        cx.notify();
                    });
                })
                .detach();
            }
            trust_page::TrustPageEvent::Trust(path) => {
                let path = path.clone();
                let result = runtime.spawn({
                    let host = host.clone();
                    async move { ide_host::ops::project::project_trust_set(&host, path, true, false).await }
                });
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _window, cx| {
                        finish(this, cx, outcome, runtime, host);
                        cx.notify();
                    });
                })
                .detach();
            }
            trust_page::TrustPageEvent::RemoveLocation(path) => {
                let path = path.clone();
                let result = runtime.spawn({
                    let host = host.clone();
                    async move { ide_host::ops::project::project_trust_remove_location(&host, path).await }
                });
                cx.spawn_in(window, async move |this, cx| {
                    let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                    let _ = this.update_in(cx, move |this: &mut SettingsWindow, _window, cx| {
                        finish(this, cx, outcome, runtime, host);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    /// Refreshes the mounted system pages after the effective settings come
    /// back from a commit.
    fn refresh_system_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        if let Some(page) = self.http_proxy_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings.clone(), window, cx));
        }
        if let Some(page) = self.web_server_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings.clone(), window, cx));
        }
        if let Some(page) = self.settings_sync_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings.clone(), cx));
        }
        if let Some(page) = self.notifications_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings.clone(), cx));
        }
        if let Some(page) = self.interpreters_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings.clone(), cx));
        }
        if let Some(page) = self.inspections_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings.clone(), cx));
        }
        if let Some(page) = self.color_scheme_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(&settings, window, cx));
        }
        if let Some(page) = self.languages_servers_page.clone() {
            page.update(cx, |page, cx| page.settings_updated(settings, window, cx));
        }
    }

    /// The open project's root path, if one is.
    fn project_root(&self, cx: &App) -> Option<String> {
        let host = ide_gpui::platform::ipc::host(cx);
        host.project(WindowRegistry::MAIN).ok().map(|p| p.root.to_string_lossy().into_owned())
    }

    /// Rebuilds the live dispatcher table from the effective settings
    /// (keymap.ts:258-296 cachedBindings: preset + overrides; a custom
    /// keymap contributes its own overrides, keymap.ts:210-224).
    fn apply_live_keymap(&mut self, cx: &mut App) {
        let draft = keymap_page::draft_from_settings(&self.settings);
        let table = keymap_page::binding_table(&draft);
        let _ = key_adapter::with_dispatcher(cx, |d| d.set_table(table));
    }

    /// Switches the page: rebuilds the rows from the current settings.
    /// `pub` for the uitest runner's `settings_page` verb, which drives this
    /// exactly as a page-list click does (the item's on_click handler);
    /// keyboard traversal cannot reach the list (the kit input binds
    /// tab/shift-tab in its own context, kit issue #4069).
    /// The mounted Keymap page entity, when the Keymap page is selected
    /// (the uitest runner's keymap verbs reach through this).
    pub fn keymap_page(&self) -> Option<gpui_kit::Entity<keymap_page::KeymapPage>> {
        self.keymap_page.clone()
    }

    /// The session Vim state moved (vim.toggle from outside the page);
    /// the open Vim page re-reads it.
    pub fn vim_state_updated(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.vim_page.clone() {
            page.update(cx, |page, cx| page.state_updated(cx));
        }
    }

    pub fn select_page(&mut self, page: PageId, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            self.error = None;
            self.refresh_scope_gate();
            self.build_rows(window, cx);
            cx.notify();
        }
    }

    /// The settings page scroll for the uitest `scroll` verb: make settings
    /// row `row` the first visible row. The scrolled div's children are
    /// [page title, row 0, row 1, ...], so settings row N is child N+1
    /// (ScrollHandle::scroll_to_top_of_item, the kit's public path).
    pub fn scroll_row_top(&self, row: u32) {
        self.page_scroll.scroll_to_top_of_item(row as usize + 1);
    }

    /// Commits one row's value through `settings_set` on the host runtime,
    /// off the render thread (D1: the op walks the settings files).
    fn commit_row(&mut self, row_idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let rows = active_page_rows(self.page);
        let Some(row) = rows.get(row_idx) else { return };
        let Some(input) = self.rows.get(row_idx) else { return };
        let text = input.input.read(cx).value().trim().to_string();
        let Some(raw) = encode_value(row.kind, &text).map(|value| value.to_string()) else {
            self.error = Some((
                row.key,
                i18n::text_catalogs(cx).tx("\"{value}\" is not a valid value", &[("value", text.as_str())]),
            ));
            cx.notify();
            return;
        };
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let key = row.key.to_string();
        let scope = self.commit_scope(row.scope);
        let theme_key = row.key == "appearance.theme";
        let locale_key = row.key == "appearance.locale";
        let zoom_key = row.key == "appearance.zoom";
        let row_key = row.key;
        let commit_idx = row_idx;
        let result = runtime.spawn_blocking(move || settings_set(&host, WindowRegistry::MAIN, scope, key, raw));
        cx.spawn_in(window, async move |this, cx| {
            let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
            let _ = this.update_in(cx, move |this: &mut SettingsWindow, window, cx| {
                match outcome {
                    Ok(settings) => {
                        this.settings = settings;
                        this.error = None;
                        this.footer_error = None;
                        if theme_key {
                            cx.emit(SettingsWindowEvent::ThemeModeChanged(theme_mode_of(
                                this.settings.appearance.theme.as_str(),
                            )));
                        }
                        if locale_key {
                            cx.emit(SettingsWindowEvent::LocaleChanged(this.settings.appearance.locale.clone()));
                        }
                        if zoom_key {
                            cx.emit(SettingsWindowEvent::ZoomChanged(this.settings.appearance.zoom));
                        }
                    }
                    Err(message) => {
                        this.error = Some((row_key, message.clone()));
                        this.footer_error = Some(message);
                    }
                }
                this.build_rows(window, cx);
                // System page entities share the settings the row pages
                // commit (the sync page's applied repository, the
                // notifications groups).
                this.refresh_system_pages(window, cx);
                // build_rows drops the InputState the user was typing into;
                // without a refocus every later key dies (GPUI delivers keys
                // only along a live focused path).
                if let Some(row) = this.rows.get(commit_idx) {
                    let input = row.input.clone();
                    input.update(cx, |state, cx| state.focus(window, cx));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Claims window focus when the overlay opens, the reference's
    /// `[data-autofocus]` pattern: the search field gets focus so keys land
    /// in a real control immediately, and Escape still closes via the overlay
    /// root's handler since the input sits inside it.
    pub fn focus_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The reference's `data-autofocus` lands on the search field
        // (SettingsDialog.tsx:335), so it is the first tab stop on open.
        self.search_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            // IDEA: Esc clears the filter before it closes the dialog
            // (SettingsDialog.tsx:340-344); the search input owns the
            // key first, this root handler only closes.
            if self.search_input.read(cx).value().is_empty() {
                cx.emit(SettingsWindowEvent::Closed);
                cx.stop_propagation();
            }
        }
    }

    /// The sidebar's search field (SettingsDialog.tsx:335): 28px field
    /// in 7/8px margins, filtering the page list (SD.module.css .search).
    /// Escape clears the filter before the overlay's root handler closes
    /// the dialog (SettingsDialog.tsx:340-344).
    fn search_field(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .id("settings-search")
            .flex()
            .flex_none()
            .mx(px(SEARCH_MARGIN_H))
            .mt(px(SEARCH_MARGIN_V))
            .mb(px(SEARCH_MARGIN_V + 2.0))
            .h(px(ROW_INPUT_HEIGHT))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !this.search_input.read(cx).value().is_empty() {
                    this.search_input.update(cx, |state, cx| state.set_value("", window, cx));
                    cx.stop_propagation();
                }
            }))
            .child(
                Input::new(&self.search_input)
                    .h(px(ROW_INPUT_HEIGHT))
                    .bordered(true)
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui)),
            )
    }

    /// The ScopeSwitch (SettingsDialog.tsx:117-135, SD.module.css
    /// .scope): a radiogroup of two pill buttons in a bordered track;
    /// the on button gets the bg-active wash.
    fn scope_switch(&self, cx: &Context<Self>) -> Option<impl IntoElement> {
        if !self.page_has_project_scope {
            return None;
        }
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let current = self.page_scope.unwrap_or(SettingsScope::Project);
        let mut track = div()
            .id("settings-scope")
            .role(Role::RadioGroup)
            .aria_label(tx.tx("Settings scope", &[]))
            .flex()
            .flex_none()
            .items_center()
            .p(px(2.0))
            .rounded(px(IslandsTheme::RADIUS.small))
            .border_1()
            .border_color(theme.control_edge());
        for (scope, label) in [(SettingsScope::Global, "Global"), (SettingsScope::Project, "This project")] {
            let on = current == scope;
            let mut button = div()
                .id(match scope {
                    SettingsScope::Global => "settings-scope-global",
                    SettingsScope::Project => "settings-scope-project",
                })
                .role(Role::RadioButton)
                .aria_selected(on)
                .tab_index(0)
                .h(px(CONTROL_SMALL_HEIGHT))
                .px(px(10.0))
                .flex()
                .items_center()
                .rounded(px(3.0))
                .track_focus(&self.close_focus_handle_of(scope))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_page_scope(scope, cx);
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    if key_activates(event) {
                        this.set_page_scope(scope, cx);
                    }
                }))
                .child(
                    Label::new(tx.tx(label, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(if on { theme.ink() } else { theme.ink_muted() }),
                );
            if on {
                button = button.bg(theme.palette.bg_active);
            } else {
                button = button.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            track = track.child(button);
        }
        Some(track)
    }

    /// The page header's scope control slot (the ScopeSwitch's home in
    /// the reference's pageHeader).
    fn set_page_scope(&mut self, scope: SettingsScope, cx: &mut Context<Self>) {
        if self.page_has_project_scope && self.page_scope != Some(scope) {
            self.page_scope = Some(scope);
            cx.notify();
        }
    }

    fn close_focus_handle_of(&self, _scope: SettingsScope) -> FocusHandle {
        self.close_focus_handle.clone()
    }

    /// A footer action button: accent-filled for the default (OK), plain
    /// for the rest (Button.tsx primary/secondary).
    fn footer_button(&self, cx: &Context<Self>, id: &'static str, label: &str, primary: bool) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let mut button = div()
            .id(id)
            .role(Role::Button)
            .aria_label(tx.tx(label, &[]))
            .tab_index(0)
            .h(px(CONTROL_SMALL_HEIGHT))
            .px(px(IslandsTheme::SPACING.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.control));
        if primary {
            button = button.bg(theme.accent()).hover(|s| s.bg(theme.accent().opacity(0.85))).child(
                Label::new(tx.tx(label, &[]))
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                    .text_color(theme.palette.fg_button_primary),
            );
        } else {
            button = button
                .border_1()
                .border_color(theme.control_edge())
                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                .child(
                    Label::new(tx.tx(label, &[]))
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                        .text_color(theme.ink()),
                );
        }
        button
    }

    /// One settings row: label, value input (Enter commits, the find window's
    /// wrapper-div key pattern), inline error or hint.
    fn row(&self, idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let rows = active_page_rows(self.page);
        let spec = &rows[idx];
        let input = &self.rows[idx].input;
        let error = self.error.as_ref().filter(|(key, _)| **key == *spec.key);
        let mut row = div()
            .id(SharedString::from(spec.key))
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .py(px(spacing.one))
            .child(
                div().w(px(220.0)).child(
                    Label::new(tx.tx(spec.label, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{}-value", spec.key)))
                    .flex_1()
                    .max_w(px(260.0))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" {
                            this.commit_row(idx, window, cx);
                        }
                    }))
                    .child(
                        Input::new(input)
                            .h(px(ROW_INPUT_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            );
        let (note, color) = match &error {
            Some((_, message)) => (message.clone(), theme.danger()),
            None => (tx.tx(spec.hint, &[]), theme.ink_faint()),
        };
        row = row.child(
            div().id(SharedString::from(format!("{}-note", spec.key))).flex_1().min_w_0().overflow_hidden().child(
                Label::new(note).font_family(typography.font_ui).text_size(px(typography.fs_small)).text_color(color),
            ),
        );
        row
    }

    fn page_list(&self, cx: &Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let query = self.search_input.read(cx).value().to_string();
        let pages = model::search_pages(&query);
        let mut list = div().id("settings-pages").flex().flex_col().gap(px(spacing.half)).p(px(spacing.one));
        if pages.is_empty() {
            // SD.module.css .noMatch: 8/12px pad, faint ink.
            return div().id("settings-pages").flex().flex_col().p(px(spacing.one)).child(
                Label::new(tx.tx("No settings found", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for (id, title) in pages.iter() {
            let selected = self.page == *id;
            let Some((focus_idx, _)) = page_list().iter().enumerate().find(|(_, (listed, _))| listed == id) else {
                continue;
            };
            let focus = self.page_focus_handles[focus_idx].clone();
            let page = *id;
            // The settings tree's selection (SD.css:37-43): solid
            // bg_tree_selected, full width, radius 0; ink stays plain.
            let mut item = div()
                .id(SharedString::from(*title))
                .role(Role::Button)
                .aria_label(tx.tx(title, &[]))
                .track_focus(&focus)
                .tab_index(0)
                .h(px(PAGE_ROW_HEIGHT))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .rounded(px(0.0))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.select_page(page, window, cx)))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if key_activates(event) {
                        this.select_page(page, window, cx);
                    }
                }))
                .child(
                    Label::new(tx.tx(title, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
                );
            item = if selected {
                item.bg(theme.palette.bg_tree_selected).focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            } else {
                item.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
            };
            list = list.child(item);
        }
        list
    }
}

fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

/// The English label of a row for the search index: the catalog carries the
/// localized text, and a search must hit what the user sees, so the window
/// owns the lookup (the catalog is window-level state in this shell).
pub fn localized_label(_page: PageId, label: &str) -> &str {
    label
}

impl Render for SettingsWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let error_banner = self.error.as_ref().map(|(_, message)| {
            div().id("settings-error").px(px(spacing.two)).py(px(spacing.one)).child(
                // Backend errors arrive as English text, not catalog keys; tx
                // passes unknown text through unchanged, so localized
                // validation messages stay intact.
                Label::new(tx.tx(message, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger()),
            )
        });
        let close_focus = self.close_focus_handle.clone();
        let panel = div()
            .id("settings-panel")
            .w(px(PANEL_WIDTH))
            .h(px(PANEL_HEIGHT))
            .flex()
            .flex_col()
            .relative()
            .bg(theme.palette.bg_dialog)
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .overflow_hidden()
            .shadow_lg()
            .child(
                div()
                    .id("settings-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(tx.tx("Settings", &[]))
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .children(self.scope_switch(cx))
                    .child(
                        div()
                            .id("settings-close")
                            .role(Role::Button)
                            .aria_label(tx.tx("Close settings", &[]))
                            .track_focus(&close_focus)
                            .tab_index(0)
                            .h(px(ROW_INPUT_HEIGHT))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsWindowEvent::Closed)))
                            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                                if key_activates(event) {
                                    cx.emit(SettingsWindowEvent::Closed);
                                }
                            }))
                            .focus_visible(|s| {
                                s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring())
                            })
                            .child(
                                Label::new(tx.tx("Close", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            )
            .children(error_banner)
            .child(
                div()
                    .id("settings-body")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        // Relative wrapper so the overlay scrollbar hangs off the
                        // list column box, not the dialog: the overlay's layout
                        // bounds must equal the scroll viewport (gpui-base
                        // scrollbar.rs viewport_from_layout), and it must stay
                        // a sibling of the scroll container so the scroll
                        // offset never translates it (gpui-fast div.rs
                        // begin_children).
                        div()
                            .id("settings-list-wrap")
                            .relative()
                            .w(px(LIST_WIDTH))
                            .h_full()
                            .border_r_1()
                            .border_color(theme.hairline())
                            .child(
                                div()
                                    .id("settings-list-col")
                                    .h_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.list_scroll)
                                    .child(self.search_field(cx))
                                    .child(self.page_list(cx)),
                            )
                            // Themed scrollbar over the page list. Metrics per
                            // the reference: SettingsDialog.module.css declares
                            // no own ::-webkit-scrollbar (.tree and .pageBody
                            // only scroll, :25/:203), both inherit the global
                            // one (styles/global.css:280-298): 10px track, thumb
                            // var(--scrollbar-thumb) with 2px transparent border
                            // + background-clip content-box, radius 6, hover
                            // var(--scrollbar-thumb-hover). A web vertical
                            // scrollbar paints on the container's right edge
                            // (the list/page boundary in the reference layout).
                            .child(
                                div()
                                    .id("settings-list-scrollbar")
                                    .absolute()
                                    .top(px(0.))
                                    .right(px(0.))
                                    .bottom(px(0.))
                                    .child(
                                        Scrollbar::vertical(&self.list_scroll)
                                            .id("settings-list-scrollbar-thumb")
                                            .styles(|styles| {
                                                styles
                                                    .track(|track| {
                                                        track.width(px(10.)).bg(gpui_kit::gpui::transparent_black())
                                                    })
                                                    .thumb(|thumb| {
                                                        thumb
                                                            .inset(px(2.))
                                                            .radius(px(6.))
                                                            .bg(theme.palette.scrollbar_thumb)
                                                    })
                                                    .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                                    .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                            })
                                            .viewport_from_layout(),
                                    ),
                            ),
                    )
                    .child(
                        // Relative wrapper, same anchor contract as the list
                        // column: overlay bounds == scroll viewport, sibling
                        // of the scroll container (gpui-base scrollbar.rs
                        // viewport_from_layout, gpui-fast div.rs
                        // begin_children).
                        div()
                            .id("settings-page-wrap")
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(
                                div()
                                    .id("settings-page")
                                    .min_w_0()
                                    .h_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.page_scroll)
                                    .p(px(spacing.two))
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing.one))
                                    .child(
                                        Label::new(tx.tx(self.page.title(), &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_ui))
                                            .text_color(theme.ink()),
                                    )
                                    .children(if self.page.is_self_rendered() {
                                        // Self-rendered pages (Keymap, File Types,
                                        // the agents pages) render their own
                                        // island; the row list is empty for them.
                                        Vec::new()
                                    } else {
                                        (0..self.rows.len()).map(|idx| self.row(idx, cx)).collect()
                                    })
                                    .children(self.keymap_page.iter().cloned())
                                    .children(self.file_types_page.iter().cloned())
                                    .children(self.memory_page.iter().cloned())
                                    .children(self.skills_page.iter().cloned())
                                    .children(self.automations_page.iter().cloned())
                                    .children(self.registry_page.iter().cloned())
                                    .children(self.plugins_page.iter().cloned())
                                    .children(self.swarm_page.iter().cloned())
                                    .children(self.file_colors_page.iter().cloned())
                                    .children(self.scopes_page.iter().cloned())
                                    .children(self.project_structure_page.iter().cloned())
                                    .children(self.build_toolchains_page.iter().cloned())
                                    .children(self.build_cmake_page.iter().cloned())
                                    .children(self.build_run_targets_page.iter().cloned())
                                    .children(self.vcs_issue_navigation_page.iter().cloned())
                                    .children(self.vcs_mappings_page.iter().cloned())
                                    .children(self.http_proxy_page.iter().cloned())
                                    .children(self.web_server_page.iter().cloned())
                                    .children(self.settings_sync_page.iter().cloned())
                                    .children(self.notifications_page.iter().cloned())
                                    .children(self.interpreters_page.iter().cloned())
                                    .children(self.dotnet_page.iter().cloned())
                                    .children(self.inspections_page.iter().cloned())
                                    .children(self.todo_page.iter().cloned())
                                    .children(self.color_scheme_page.iter().cloned())
                                    .children(self.postfix_page.iter().cloned())
                                    .children(self.file_templates_page.iter().cloned())
                                    .children(self.live_templates_page.iter().cloned())
                                    .children(self.ide_plugins_page.iter().cloned())
                                    .children(self.trust_page.iter().cloned())
                                    .children(self.languages_servers_page.iter().cloned())
                                    .children(self.vim_page.iter().cloned())
                                    .children(self.spelling_page.iter().cloned())
                                    .children(self.natural_languages_page.iter().cloned())
                                    .children(self.json_schemas_page.iter().cloned())
                                    .children(self.tools_external_tools_page.iter().cloned())
                                    .children(self.tools_ssh_configs_page.iter().cloned())
                                    .children(self.build_deployment_page.iter().cloned())
                                    .children(self.build_deployment_options_page.iter().cloned()),
                            )
                            // Themed scrollbar over the content page, same
                            // global metrics (styles/global.css:280-299).
                            .child(
                                div()
                                    .id("settings-page-scrollbar")
                                    .absolute()
                                    .top(px(0.))
                                    .right(px(0.))
                                    .bottom(px(0.))
                                    .child(
                                        Scrollbar::vertical(&self.page_scroll)
                                            .id("settings-page-scrollbar-thumb")
                                            .styles(|styles| {
                                                styles
                                                    .track(|track| {
                                                        track.width(px(10.)).bg(gpui_kit::gpui::transparent_black())
                                                    })
                                                    .thumb(|thumb| {
                                                        thumb
                                                            .inset(px(2.))
                                                            .radius(px(6.))
                                                            .bg(theme.palette.scrollbar_thumb)
                                                    })
                                                    .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                                    .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                            })
                                            .viewport_from_layout(),
                                    ),
                            ),
                    ),
            );
        // The footer (SettingsDialog.tsx:425-447 SettingsFooter): the save
        // error status left, OK / Apply / Close right, 12/16px pad, hairline
        // top border (Dialog.module.css .footer).
        let footer = div()
            .id("settings-footer")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.three))
            .px(px(spacing.four))
            .py(px(spacing.three))
            .border_t_1()
            .border_color(theme.hairline())
            .child(div().id("settings-footer-status").flex_1().min_w_0().overflow_hidden().role(Role::Status).children(
                self.footer_error.as_ref().map(|message| {
                    Label::new(tx.tx(message, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger())
                }),
            ))
            .child(self.footer_button(cx, "settings-ok", "OK", true))
            .child(self.footer_button(cx, "settings-apply", "Apply", false))
            .child(
                div()
                    .id("settings-footer-close")
                    .role(Role::Button)
                    .aria_label(tx.tx("Close", &[]))
                    .tab_index(0)
                    .track_focus(&close_focus)
                    .h(px(CONTROL_SMALL_HEIGHT))
                    .px(px(spacing.one_half))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(theme.ink())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsWindowEvent::Closed)))
                    .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            cx.emit(SettingsWindowEvent::Closed);
                        }
                    }))
                    .child(
                        Label::new(tx.tx("Close", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            );
        let panel = panel.child(footer);
        // Modal overlay: frame scrim, centered panel. Escape closes at the
        // root; the panel keeps its own focusable controls.
        div()
            .id("settings-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The event surface of `commit_row`'s outcome branches: theme commits
    /// report the mode, locale commits the tag, both with the committed
    /// value (the overlay is its own preview). A unit test over the enum
    /// wiring; the commit path needs the host runtime, which its
    /// integration suites cover.
    #[test]
    fn locale_commit_event_carries_the_committed_tag() {
        let event = SettingsWindowEvent::LocaleChanged("zh".to_string());
        assert_eq!(event, SettingsWindowEvent::LocaleChanged("zh".to_string()));
        assert_ne!(event, SettingsWindowEvent::ThemeModeChanged("zh".to_string()));
        // The enum stays Debug/Clone/Eq for the shell's subscription match.
        let clone = event.clone();
        assert!(format!("{event:?}").contains("zh"));
        assert_eq!(clone, event);
    }

    // A live host for the settings commit, installed through ipc::set_host
    // like boot does. TestHost joins its runtime thread on drop, so the
    // parked-runtime leak of the old hand-rolled harness is gone.
    #[gpui_kit::test]
    fn committing_the_locale_row_swaps_the_setting_and_emits(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{Bounds, WindowBounds, WindowOptions, px, size};
        let events: std::sync::Arc<std::sync::Mutex<Vec<SettingsWindowEvent>>> = Default::default();
        let mut opened: Option<(gpui_kit::AnyWindowHandle, gpui_kit::Entity<SettingsWindow>)> = None;
        let mut locale_idx = usize::MAX;
        // Owned here so the host outlives the update closures: the second
        // commit below hops to its runtime thread.
        let host = crate::test_host::TestHost::with_temp_base().0;
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.background_executor().allow_parking();
            ide_gpui::platform::theme::init(
                cx,
                ide_gpui::platform::theme::Theme::new(ide_gpui::platform::theme::ThemeMode::Light),
            );
            let _ = ide_gpui::platform::i18n::init(
                cx,
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
                None,
                "en",
            );
            ide_gpui::platform::ipc::set_host(cx, host.host().clone());
            let bounds = Bounds { origin: Default::default(), size: size(px(900.), px(700.)) };
            let for_subscription = events.clone();
            let (window, settings) = gpui_kit::open_window(
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                cx,
                |window, cx| {
                    let settings = cx.new(|cx| SettingsWindow::new(window, cx));
                    cx.subscribe(&settings, move |_, event: &SettingsWindowEvent, _| {
                        for_subscription.lock().unwrap().push(event.clone());
                    })
                    .detach();
                    settings
                },
            )
            .unwrap();

            // The locale row on its page: drive the same commit the Enter
            // key takes (commit_row reads the row input's value). The theme
            // row first (Appearance page): its commit takes the theme branch
            // (locale_key false), the locale commit the other one.
            let theme_rows = active_page_rows(PageId::Appearance);
            let theme_idx = theme_rows.iter().position(|r| r.key == "appearance.theme").unwrap();
            let rows = active_page_rows(PageId::LanguageRegion);
            let idx = rows.iter().position(|r| r.key == "appearance.locale").unwrap();
            locale_idx = idx;
            cx.update_window(window, |_, window, cx| {
                settings.update(cx, |settings, cx| {
                    let theme_input = settings.rows[theme_idx].input.clone();
                    theme_input.update(cx, |state, cx| state.set_value("dark".to_string(), window, cx));
                    settings.commit_row(theme_idx, window, cx);
                });
            })
            .unwrap();
            opened = Some((window, settings));
        });
        // The theme commit must land before the locale one: two overlapping
        // commits resolve in completion order, and the later snapshot would
        // carry the earlier commit's value away.
        for _ in 0..100 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let (window, settings) = opened.clone().expect("window");
        cx.update_window(window, |_, window, cx| {
            settings.update(cx, |settings, cx| {
                settings.select_page(PageId::LanguageRegion, window, cx);
                let input = settings.rows[locale_idx].input.clone();
                input.update(cx, |state, cx| state.set_value("zh".to_string(), window, cx));
                settings.commit_row(locale_idx, window, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        // The commit hops to the host's runtime thread (spawn_blocking), so
        // drain until the settings update lands back on the main thread.
        for _ in 0..100 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        let (window, settings) = opened.expect("window");
        let mut locale = String::new();
        cx.update_window(window, |_, _window, cx| {
            settings.update(cx, |s, _| {
                locale = s.settings.appearance.locale.clone();
                if let Some((key, message)) = &s.error {
                    panic!("commit failed for {key}: {message}");
                }
            });
        })
        .unwrap();
        let fired = events.lock().unwrap().clone();
        assert_eq!(locale, "zh");
        assert!(
            fired.iter().any(|e| matches!(e, SettingsWindowEvent::LocaleChanged(tag) if tag == "zh")),
            "expected LocaleChanged(\"zh\") among {fired:?}"
        );
    }
}
