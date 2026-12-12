//! New Task page (wave 6b B4): the `agent-home` editor kind's model and
//! pane — the provider / model / effort pickers, the context meter, the
//! submission gate and task creation through `agent_create`. React
//! reference: HomeEditor.tsx (heading :198/:205, start :179, canStart
//! :166, the where row :334-399, the notes row :402-425, useProbe :433),
//! model.ts:10-11 (HOME_KIND, HOME_KEY), ConfigPickers.tsx (ModelChip
//! :510-680, the model refresh states :616), SubmitButton.tsx:10-30,
//! session/ContextMeter.tsx (usageLabel at composerModel.ts:719,
//! meterTone :814). Image attachments and the MCP/skills/memory pickers
//! are follow-on slices; the branch/isolation row needs the vcs ops B4
//! does not own (registration ask, see the report).
//!
//! Host ops (ide-host ops/agent.rs): `agent_providers` :83,
//! `agent_refresh_models` :105, `agent_probe` :680,
//! `agent_context_usage` :687, `agent_create` :514. All hop through
//! `ipc::host(cx).runtime` (agents/list.rs fetch() shape).

use super::composer::{
    AgentContext, Completion, ComposerDraft, ContextSourceInputs, apply_completion, can_send, completion_at,
    context_sources, fenced, match_commands, match_context_sources, mention_of, shell_command, to_prompt,
    utf16_to_byte,
};
use super::composer_images;
use super::pickers::{
    next_auto_memory_override, next_mcp_overrides, next_skill_overrides, resolve_session_mcp, resolve_session_memory,
    resolve_session_skills,
};
use super::swarm::strip_swarm_command;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::gpui::{AnyElement, Focusable, Role, prelude::FluentBuilder};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, ExternalPaths, FocusHandle, ImageSource, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Task, Window, div, img, px,
};
use ide_agent::{
    AgentCommand, AgentCommandChoice, AgentCommandSource, AgentConfigChoice, AgentContextUsage, AgentImage,
    AgentMemoryOverrides, AgentProvider, AgentSkillState, AgentTask, Isolation, McpExternalSource, McpServer,
    NewAgentTask,
};
use ide_core::settings::{AgentSkillMode, AutoMemoryMode};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::collections::BTreeMap;
use std::sync::Arc;

/// `HOME_KIND`, model.ts:10.
pub const HOME_KIND: &str = "agent-home";

/// `HOME_KEY`, model.ts:11.
pub const HOME_KEY: &str = "agent:new";

/// What the pane tells the shell about: a task was created (the shell
/// opens B3's session editor, HomeEditor's `openTask(task.id)`), or the
/// agent picker asked for the registry page (`agents.addAgent`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeEvent {
    TaskCreated {
        id: String,
    },
    /// `agents.addAgent` (NewTaskTitleItem.tsx:35, providerOptions' More
    /// agents… row): Settings › Agents › Registry.
    OpenAgentSettings,
    /// The pickers' settings links (SessionPicker.tsx:113 openSettings):
    /// the family's Settings › Agents page.
    OpenPickerSettings(crate::settings::model::PageId),
}

/// The three session pickers (HomeEditor.tsx:405-427's McpPicker /
/// SkillsPicker / MemoryPicker families).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerFamily {
    Mcp,
    Skills,
    Memory,
}

/// The New Task page's model: the providers, the pickers' selections, the
/// submission gate (HomeEditor.tsx:166's `canStart`) and the create
/// request. GPUI-free.
#[derive(Clone, Debug, Default)]
pub struct HomeModel {
    pub loading: bool,
    pub error: Option<String>,
    /// `agent_providers`'s list.
    pub providers: Vec<AgentProvider>,
    /// The draft provider (store.ts `draft.provider`).
    pub provider: Option<String>,
    /// The selected model value, store.ts `draft.config[modelId]`.
    pub model: Option<String>,
    /// The selected effort (thought_level) value.
    pub effort: Option<String>,
    /// Per-option explicit choices, store.ts `draft.config` (id -> value).
    pub config: Vec<(String, String)>,
    /// The composer draft.
    pub draft: ComposerDraft,
    /// `agent_refresh_models`'s latest catalog for the provider.
    pub models_refreshing: bool,
    /// The catalog fetch's error line (`agent_refresh_models`'s Err side,
    /// ModelRefreshFooter's `error`).
    pub model_catalog_error: Option<String>,
    /// The probe's error line (HomeEditor.tsx:415 `probe?.error`).
    pub probe_error: Option<String>,
    /// The create call's state.
    pub starting: bool,
    pub create_error: Option<String>,
    /// `draft.mcpOverrides` (HomeEditor.tsx:359): per-session MCP toggles.
    pub mcp_overrides: BTreeMap<String, bool>,
    /// `draft.skillOverrides`: per-session skill modes.
    pub skill_overrides: BTreeMap<String, AgentSkillMode>,
    /// `draft.memoryOverrides`: the per-session auto-memory override.
    pub memory_overrides: Option<AgentMemoryOverrides>,
    /// `draft.swarm` (HomeEditor.tsx:320 `swarmOn`): the task starts a
    /// swarm, either through the Swarm chip (SwarmToggle.tsx:9-17) or a
    /// leading `/swarm` in the prompt (store.ts:1410 `typedSwarm`).
    pub swarm: bool,
    /// `useSwarmAvailable` (SwarmToggle.tsx:56-68): `agent_swarm_available`
    /// holds while the pane loads; the fetch failure keeps the default
    /// (`useState(true)`'s optimistic start, refetched on focus in TS;
    /// the pane refetches with `fetch`).
    pub swarm_available: bool,
}

/// One Choose Agent menu row (providerOptions.ts): the provider id, its
/// name, its version or update line (registry agents), the command it
/// needs when missing, and whether it is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderOption {
    pub id: String,
    pub name: String,
    pub detail: Option<String>,
    pub installed: bool,
    /// The built-in agent this one copies (`base`, model.ts:100's second
    /// argument: a copy shows the logo of its base).
    pub base: Option<String>,
}

impl HomeModel {
    /// `providerOptions` (providerOptions.ts:13): installed agents first
    /// with their registry version or update line, the rest under a "Not
    /// installed" section headed by their command, then More agents…
    /// (the caller appends that row and the separator).
    pub fn provider_options(&self) -> (Vec<ProviderOption>, bool) {
        let version = |p: &AgentProvider| match &p.source {
            ide_agent::AgentSource::Registry { version, update, .. } => {
                Some(update.clone().unwrap_or_else(|| version.clone()))
            }
            _ => None,
        };
        let mut installed = Vec::new();
        let mut missing = Vec::new();
        for p in &self.providers {
            let row = ProviderOption {
                id: p.id.clone(),
                name: p.name.clone(),
                detail: if p.installed { version(p) } else { Some(p.command.clone()) },
                installed: p.installed,
                base: p.base.clone(),
            };
            if p.installed {
                installed.push(row);
            } else {
                missing.push(row);
            }
        }
        let has_missing = !missing.is_empty();
        let mut rows = installed;
        rows.extend(missing);
        (rows, has_missing)
    }
}

impl HomeModel {
    /// The picked provider record (HomeEditor.tsx:104: draft provider or
    /// the first).
    pub fn provider(&self) -> Option<&AgentProvider> {
        self.providers.iter().find(|p| Some(&p.id) == self.provider.as_ref()).or_else(|| self.providers.first())
    }

    /// The model option (ConfigPickers' `model`, HomeEditor.tsx:112).
    pub fn model_option(&self) -> Option<ide_agent::AgentConfigOption> {
        self.config_options().into_iter().find(|o| o.category.as_deref() == Some("model"))
    }

    /// The effort option (ConfigPickers' thought_level chip).
    pub fn effort_option(&self) -> Option<ide_agent::AgentConfigOption> {
        self.config_options().into_iter().find(|o| o.category.as_deref() == Some("thought_level"))
    }

    /// draftConfig's base, store.ts:279: the provider's offered options
    /// with the draft's explicit choices applied as `current`.
    pub fn config_options(&self) -> Vec<ide_agent::AgentConfigOption> {
        let provider = self.provider();
        provider.map(|p| p.config.clone()).unwrap_or_default()
    }

    fn chosen(&self, id: &str) -> Option<&str> {
        self.config.iter().find(|(k, _)| k == id).map(|(_, v)| v.as_str())
    }

    /// `unavailableModel`, HomeEditor.tsx:152: an explicit model choice the
    /// provider's values no longer hold.
    pub fn unavailable_model(&self) -> bool {
        let Some(option) = self.model_option() else { return false };
        match self.chosen(&option.id) {
            Some(value) => !option.values.iter().any(|v| v.value == *value),
            None => false,
        }
    }

    /// `canStart`, HomeEditor.tsx:166: a sendable composer, an installed
    /// provider, a valid model, not starting.
    pub fn can_start(&self) -> bool {
        can_send(&self.draft)
            && self.provider().is_some_and(|p| p.installed)
            && !self.unavailable_model()
            && !self.starting
    }

    /// The `agent_create` request (store.ts:1343 `startTask`): the prompt,
    /// the picked config values (each must be one the provider offers),
    /// local isolation. A `!` command creates the task idle (store.ts:1382).
    /// The swarm rides `draft.swarm` or a leading `/swarm` (store.ts:1408-1411:
    /// only without a shell command, `canStartSwarm = command === null`),
    /// and the command itself is stripped from the prompt (store.ts:1412
    /// `sent`).
    pub fn create_request(&self) -> Option<NewAgentTask> {
        if !self.can_start() {
            return None;
        }
        let provider = self.provider()?;
        let mut config: Vec<AgentConfigChoice> = Vec::new();
        for option in &provider.config {
            let value = self.chosen(&option.id);
            if let Some(value) = value
                && option.values.iter().any(|v| v.value == value)
            {
                config.push(AgentConfigChoice { id: option.id.clone(), value: value.to_owned() });
            }
        }
        // store.ts:1409-1411: `canStartSwarm` and `typedSwarm` need no `!`
        // shell command in the composer.
        let typed = if shell_command(&self.draft).is_some() { None } else { strip_swarm_command(&self.draft.text) };
        let swarm = self.swarm_available && (self.swarm || typed.is_some());
        let mut prompt = to_prompt(&self.draft);
        if let Some(text) = typed
            && swarm
        {
            prompt.text = text.trim().to_owned();
        }
        Some(NewAgentTask {
            project_root: None,
            prompt,
            provider: provider.id.clone(),
            config,
            isolation: Isolation::Local,
            base: None,
            worktree_path: None,
            mcp_overrides: self.mcp_overrides.clone(),
            skill_overrides: self.skill_overrides.clone(),
            memory_overrides: self.memory_overrides.clone().filter(|m| !m.is_empty()),
            idle: shell_command(&self.draft).is_some(),
            ephemeral: false,
            swarm,
        })
    }
}

/// `usageLabel`, composerModel.ts:719: "167k/1M (17%)" of the context
/// window. The tokens scale is `tokens()` (composerModel.ts:898).
pub fn tokens(n: u32) -> String {
    if n >= 1_000_000 {
        format!("{}M", (n as f64 / 1_000_000.0 * 10.0).round() / 10.0)
    } else if n >= 1000 {
        let k = n as f64 / 1000.0;
        if n >= 100_000 { format!("{}k", k.round()) } else { format!("{}k", (k * 10.0).round() / 10.0) }
    } else {
        n.to_string()
    }
}

/// `usageLabel` short form + percent (composerModel.ts:719).
pub fn usage_label(used: u32, size: u32) -> (String, u32) {
    let percent = if size == 0 { 0 } else { ((used as f64 / size as f64) * 100.0).round() as u32 }.min(100);
    (format!("{}/{} ({percent}%)", tokens(used), tokens(size)), percent)
}

/// `meterTone`, composerModel.ts:814: quiet until nearing the cap.
pub fn meter_tone(percent: u32) -> Option<MeterTone> {
    if percent >= 95 {
        Some(MeterTone::Danger)
    } else if percent >= 80 {
        Some(MeterTone::Warning)
    } else {
        None
    }
}

/// `MeterTone`, composerModel.ts:812.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeterTone {
    Warning,
    Danger,
}

impl EventEmitter<HomeEvent> for HomePane {}

/// The New Task pane. The model holds all state; render reads it.
pub struct HomePane {
    theme: IslandsTheme,
    model: HomeModel,
    /// The composer's textarea (Composer.tsx's CodeMirror box).
    input: Entity<TextareaState>,
    usage: Option<AgentContextUsage>,
    focus_handle: FocusHandle,
    _load: Option<Task<()>>,
    _create: Option<Task<()>>,
    /// The open Choose Agent menu (NewTaskTitleItem.tsx:61 / the picker's
    /// Select), the popup entity plus its anchor point.
    agent_menu: Option<Entity<PopupMenu>>,
    agent_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The ModelPicker popup (ConfigPickers.tsx:552), its anchor point.
    model_menu: Option<Entity<PopupMenu>>,
    model_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The open session picker (SessionPicker's Popup; one at a time), its
    /// family and anchor point.
    picker: Option<Entity<PopupMenu>>,
    picker_family: Option<PickerFamily>,
    picker_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The picker's catalog fetch (one flight per open).
    _pickers: Option<Task<()>>,
    /// The open @/slash completion menu (Composer.tsx's list popup), the
    /// query it was built from and its anchor point.
    completion: Option<Entity<PopupMenu>>,
    completion_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The strip's preview (ImageStrip.tsx:13 `open`): the attachment
    /// index shown full-size, `None` closed.
    preview: Option<usize>,
}

/// Convenience constructor; the editor-kind registration (HOME_KIND) is
/// rhino's main.rs hunk.
pub fn home_pane(window: &mut Window, cx: &mut App) -> Entity<HomePane> {
    cx.new(|cx| HomePane::new(window, cx))
}

impl HomePane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = HomeModel { loading: true, ..HomeModel::default() };
        let placeholder = i18n::text_catalogs(cx).tx("Describe a task. @ for files, / for commands", &[]);
        let input = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_placeholder(placeholder, window, cx);
            state
        });
        cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            match event {
                InputEvent::Change => {
                    this.model.draft.text = this.input.read(cx).value().to_string();
                    this.sync_completion(window, cx);
                    cx.notify();
                }
                InputEvent::PressEnter { secondary: false, shift: false } if this.completion.is_some() => {
                    // The menu owns Enter while open (Composer.tsx's
                    // completion popup accepts on Enter; the kit's menu
                    // reads it through its own focus).
                }
                _ => {}
            }
        })
        .detach();
        let pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model,
            input,
            usage: None,
            focus_handle: cx.focus_handle(),
            _load: None,
            _create: None,
            agent_menu: None,
            agent_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            model_menu: None,
            model_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            picker: None,
            picker_family: None,
            picker_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            _pickers: None,
            completion: None,
            completion_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            preview: None,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        pane
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    pub fn model(&self) -> &HomeModel {
        &self.model
    }

    pub fn model_mut(&mut self) -> &mut HomeModel {
        &mut self.model
    }

    /// The composer's draft text, for the uitest runner.
    pub fn draft_text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Loads providers, then refreshes the model catalog, agents/list.rs
    /// fetch()'s shape: the ops run on the host runtime, results fold on
    /// the main thread. The swarm availability probe rides along
    /// (SwarmToggle.tsx:60's first `check()`; the focus refetch stays
    /// TS-only, `fetch` covers it).
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model.loading = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(load_providers(host.clone()))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            let available = runtime
                .spawn(load_swarm_available(host))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                pane.model.loading = false;
                match result {
                    Ok(providers) => {
                        pane.model.providers = providers;
                        if pane.model.provider.is_none() {
                            pane.model.provider = pane.model.providers.first().map(|p| p.id.clone());
                        }
                    }
                    Err(e) => pane.model.error = Some(e.to_string()),
                }
                // SwarmToggle.tsx:60: a failed check keeps the default on.
                if let Ok(available) = available {
                    pane.model.swarm_available = available;
                }
                pane.refresh_models(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// `agent_refresh_models` for the picked provider (store.ts
    /// refreshModels), host-runtime hop.
    pub fn refresh_models(&mut self, cx: &mut Context<Self>) {
        let Some(provider) = self.model.provider.clone() else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model.models_refreshing = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(refresh_models(host, provider))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                pane.model.models_refreshing = false;
                pane.model.model_catalog_error = result.err().map(|e| e.to_string());
                cx.notify();
            })
            .ok();
        }));
    }

    /// Probes the picked agent (HomeEditor.tsx:433 useProbe): its error
    /// line renders under the box.
    pub fn probe(&mut self, cx: &mut Context<Self>) {
        let Some(provider) = self.model.provider.clone() else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(probe(host, provider))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                match result {
                    Ok(probe) => pane.model.probe_error = probe.error,
                    Err(_) => pane.model.probe_error = None,
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The context meter's read (`agent_context_usage`). New tasks have no
    /// session yet, so it stays empty until a task exists (the meter
    /// renders when the caller set one; a follow-on wires the session's).
    pub fn context_usage(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(load_context_usage(host))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                pane.usage = result.ok();
                cx.notify();
            })
            .ok();
        }));
    }

    /// `start`, HomeEditor.tsx:179: creates the task, emits `TaskCreated`.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.model.create_request() else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model.starting = true;
        self.model.create_error = None;
        cx.notify();
        self._create = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(create_task(host, request))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            let _ = this
                .update_in(cx, |pane, window, cx| {
                    pane.model.starting = false;
                    match result {
                        Ok(task) => {
                            // The composer clears after a send (store.ts:1395
                            // clearSubmittedComposer).
                            pane.model.draft = ComposerDraft::empty();
                            pane.input.update(cx, |state, cx| {
                                state.set_value("", window, cx);
                            });
                            cx.emit(HomeEvent::TaskCreated { id: task.id.clone() });
                        }
                        Err(e) => pane.model.create_error = Some(e.to_string()),
                    }
                    cx.notify();
                })
                .ok();
        }));
    }

    /// Picks the provider (HomeEditor.tsx:243's onChange: config resets).
    pub fn set_provider(&mut self, id: &str, cx: &mut Context<Self>) {
        self.model.provider = Some(id.to_owned());
        self.model.config.clear();
        self.model.model = None;
        self.model.effort = None;
        self.refresh_models(cx);
        self.probe(cx);
    }

    /// `updateDraft({ provider: id, config: {} })` then `openHome()`
    /// (NewTaskTitleItem.tsx:30-32): the titlebar pick selects and keeps the
    /// menu closed. The pick is the same set_provider; the shell reads the
    /// model's provider afterwards for its draft.
    pub fn choose_agent(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.model.provider.as_deref() != Some(id) {
            self.set_provider(id, cx);
        }
    }

    /// `openHome(prompt)` (store.ts:1615): a string argument pre-fills the
    /// composer (agents.newTask's `arg` prefill).
    pub fn prefill(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.model.draft.text = text.to_owned();
        self.input.update(cx, |state, cx| state.set_value(text, window, cx));
        cx.notify();
    }

    /// The Choose Agent menu (providerOptions.ts / NewTaskTitleItem.tsx:22):
    /// installed agents first, a "Not installed" label, then More agents…
    /// (`agents.addAgent`). A pick closes the menu and selects the provider
    /// (NewTaskTitleItem.tsx:30-32).
    pub fn open_agent_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.agent_menu.is_some() {
            self.agent_menu = None;
            cx.notify();
            return;
        }
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let more_label = tx.tx("More Agents…", &[]).to_string();
        let not_installed_label = tx.tx("Not installed", &[]).to_string();
        let (rows, has_missing) = self.model.provider_options();
        let selected = self.model.provider().map(|p| p.id.clone());
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            let mut after_installed = false;
            for row in rows {
                if has_missing && !row.installed && !after_installed {
                    after_installed = true;
                    menu =
                        menu.item(PopupMenuItem::separator()).item(PopupMenuItem::label(not_installed_label.clone()));
                }
                let label = if let Some(detail) = row.detail.as_deref() {
                    format!("{}  {detail}", row.name)
                } else {
                    row.name.clone()
                };
                let id = row.id.clone();
                let weak_for_row = weak.clone();
                menu = menu.item(
                    PopupMenuItem::new(label)
                        // providerIcon (model.ts:100): the agent's brand
                        // logo, the generic agents sparkle for custom ones.
                        .icon(super::icons::provider_menu_icon(&row.id, row.base.as_deref()))
                        .checked(selected.as_deref() == Some(row.id.as_str()))
                        .on_click(move |_, _window, cx: &mut App| {
                            weak_for_row
                                .update(cx, |pane, cx| {
                                    pane.agent_menu = None;
                                    pane.choose_agent(&id, cx);
                                })
                                .ok();
                        }),
                );
            }
            let weak_for_more = weak.clone();
            menu = menu.item(PopupMenuItem::separator()).item(PopupMenuItem::new(more_label).on_click(
                move |_, _window, cx: &mut App| {
                    weak_for_more
                        .update(cx, |pane, cx| {
                            pane.agent_menu = None;
                            cx.emit(HomeEvent::OpenAgentSettings);
                            cx.notify();
                        })
                        .ok();
                },
            ));
            menu
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.agent_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.agent_menu = Some(menu);
        self.agent_menu_at = position;
        cx.notify();
    }

    /// The session picker's catalog fetch (one flight per open): the family's
    /// rows plus the trigger's counts (McpPicker's `resolved`, SkillsPicker's,
    /// MemoryPicker's).
    fn open_picker(
        &mut self,
        family: PickerFamily,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_some() {
            self.close_picker(cx);
            return;
        }
        self.agent_menu = None;
        self.picker_at = position;
        self.picker_family = Some(family);
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let provider = self.model.provider().map(|p| p.id.clone());
        cx.notify();
        self._pickers = Some(cx.spawn_in(window, async move |this, cx| {
            let result = runtime
                .spawn(load_picker_catalog(host, family, provider))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update_in(cx, |pane, window, cx| {
                pane.build_picker(family, result, window, cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Builds the family's PopupMenu (SessionPicker's popup: one toggle row
    /// per item, Reset when overrides exist, the settings link last).
    fn build_picker(
        &mut self,
        family: PickerFamily,
        catalog: ide_core::IdeResult<PickerCatalog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tx = i18n::text_catalogs(cx);
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let settings_page = match family {
            PickerFamily::Mcp => crate::settings::model::PageId::McpServer,
            PickerFamily::Skills => crate::settings::model::PageId::AgentsSkills,
            PickerFamily::Memory => crate::settings::model::PageId::AgentsMemory,
        };
        let settings_label = tx
            .tx(
                match family {
                    PickerFamily::Mcp => "MCP Connections…",
                    PickerFamily::Skills => "Skills…",
                    PickerFamily::Memory => "Memory…",
                },
                &[],
            )
            .to_string();
        let mut rows = self.picker_menu_rows(family, &catalog, tx, &weak);
        if has_picker_overrides(family, &self.model) {
            let weak_reset = weak.clone();
            rows.push(PopupMenuItem::separator());
            rows.push(PopupMenuItem::new(tx.tx("Reset", &[])).on_click(move |_, _window, cx: &mut App| {
                weak_reset.update(cx, |pane, cx| pane.reset_picker(family, cx)).ok();
            }));
        }
        let weak_settings = weak.clone();
        rows.push(PopupMenuItem::separator());
        rows.push(PopupMenuItem::new(settings_label).on_click(move |_, _window, cx: &mut App| {
            weak_settings
                .update(cx, |pane, cx| {
                    pane.close_picker(cx);
                    cx.emit(HomeEvent::OpenPickerSettings(settings_page));
                })
                .ok();
        }));
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            for row in rows {
                menu = menu.item(row);
            }
            menu
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.close_picker(cx);
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.picker = Some(menu);
        self.picker_family = Some(family);
        cx.notify();
    }

    /// One toggle row per catalog item (PickerToggle, SessionPicker.tsx:228:
    /// a click writes the family's override field and closes; PopupMenu rows
    /// are fixed at build, so the next open shows the new state).
    fn picker_menu_rows(
        &self,
        family: PickerFamily,
        catalog: &ide_core::IdeResult<PickerCatalog>,
        tx: &ide_gpui::platform::i18n::TextCatalogs,
        weak: &std::rc::Rc<gpui_kit::WeakEntity<HomePane>>,
    ) -> Vec<PopupMenuItem> {
        let Ok(catalog) = catalog else {
            return vec![PopupMenuItem::label(tx.tx("Context details unavailable", &[]))];
        };
        let mut rows = Vec::new();
        match family {
            PickerFamily::Mcp => {
                let resolved = resolve_session_mcp(
                    &catalog.mcp_servers,
                    &catalog.mcp_sources,
                    catalog.ide_mcp_enabled,
                    self.model.provider().map(|p| p.id.as_str()).unwrap_or(""),
                    &self.model.mcp_overrides,
                );
                rows.push(PopupMenuItem::label(tx.tx("Session MCP Servers", &[])));
                for item in resolved.rows {
                    if item.locked {
                        rows.push(PopupMenuItem::new(item.name.clone()).disabled(true));
                        continue;
                    }
                    let name = item.name.clone();
                    let default_enabled = item.default_enabled;
                    let weak_row = weak.clone();
                    rows.push(PopupMenuItem::new(item.name.clone()).checked(item.enabled).on_click(
                        move |_, _window, cx: &mut App| {
                            weak_row
                                .update(cx, |pane, cx| {
                                    let enabled =
                                        pane.model.mcp_overrides.get(&name).copied().unwrap_or(default_enabled);
                                    pane.model.mcp_overrides =
                                        next_mcp_overrides(&pane.model.mcp_overrides, &name, default_enabled, !enabled);
                                    pane.close_picker(cx);
                                })
                                .ok();
                        },
                    ));
                }
            }
            PickerFamily::Skills => {
                let items = resolve_session_skills(&catalog.skills, &self.model.skill_overrides);
                rows.push(PopupMenuItem::label(tx.tx("Session Skills", &[])));
                for item in items {
                    if item.locked {
                        rows.push(PopupMenuItem::new(item.name.clone()).disabled(true));
                        continue;
                    }
                    let name = item.name.clone();
                    let default_mode = item.default_mode;
                    let enabled = item.mode != AgentSkillMode::Off;
                    let weak_row = weak.clone();
                    rows.push(PopupMenuItem::new(item.name.clone()).checked(enabled).on_click(
                        move |_, _window, cx: &mut App| {
                            weak_row
                                .update(cx, |pane, cx| {
                                    pane.model.skill_overrides = next_skill_overrides(
                                        &pane.model.skill_overrides,
                                        &name,
                                        default_mode,
                                        !enabled,
                                    );
                                    pane.close_picker(cx);
                                })
                                .ok();
                        },
                    ));
                }
            }
            PickerFamily::Memory => {
                let resolved = resolve_session_memory(
                    &catalog.memory,
                    self.model.provider().map(|p| p.id.as_str()).unwrap_or(""),
                    self.model.memory_overrides.as_ref(),
                );
                rows.push(PopupMenuItem::label(tx.tx("Session Memory", &[])));
                if resolved.supports_session_auto_control {
                    for mode in [
                        &AutoMemoryMode::Inherit,
                        &AutoMemoryMode::ReadWrite,
                        &AutoMemoryMode::ReadOnly,
                        &AutoMemoryMode::Off,
                    ]
                    .into_iter()
                    .filter(|m| resolved.supported_modes.contains(*m) || **m == AutoMemoryMode::Inherit)
                    {
                        let next = *mode;
                        let default = resolved.default_auto_memory;
                        let weak_row = weak.clone();
                        rows.push(
                            PopupMenuItem::new(
                                tx.tx(super::memory::auto_memory_mode_label(next, &resolved.supported_modes), &[]),
                            )
                            .checked(resolved.auto_memory == next)
                            .on_click(move |_, _window, cx: &mut App| {
                                weak_row
                                    .update(cx, |pane, cx| {
                                        pane.model.memory_overrides = Some(next_auto_memory_override(default, next));
                                        pane.close_picker(cx);
                                    })
                                    .ok();
                            }),
                        );
                    }
                } else {
                    // MemoryPicker's footer: the agent loads instruction files
                    // itself (memoryModel.ts:250 nativeConfigOnly).
                    rows.push(PopupMenuItem::label(tx.tx("Instruction files are loaded directly by this agent.", &[])));
                }
            }
        }
        rows
    }

    /// Closes the open picker.
    fn close_picker(&mut self, cx: &mut Context<Self>) {
        self.picker = None;
        self.picker_family = None;
        cx.notify();
    }

    /// `onReset` (SessionPicker.tsx:157): clears the family's overrides.
    fn reset_picker(&mut self, family: PickerFamily, cx: &mut Context<Self>) {
        match family {
            PickerFamily::Mcp => self.model.mcp_overrides.clear(),
            PickerFamily::Skills => self.model.skill_overrides.clear(),
            PickerFamily::Memory => self.model.memory_overrides = None,
        }
        cx.notify();
    }

    /// The composer's openPickerCommands, Composer.tsx:758-787: the three
    /// session commands the slash menu grows when the pickers can open
    /// (always true on the home pane; the same shape SessionComposer uses).
    /// On top of the agent's own commands, not replacing them.
    fn session_commands(&self, tx: &ide_gpui::platform::i18n::TextCatalogs) -> Vec<AgentCommand> {
        let command = |name: &str, description: &str, choices: Vec<AgentCommandChoice>| AgentCommand {
            name: name.to_owned(),
            description: description.to_owned(),
            hint: None,
            source: AgentCommandSource::Command,
            choices,
        };
        vec![
            command("mcp", &tx.tx("Configure MCP servers for this session", &[]), Vec::new()),
            command("skills", &tx.tx("Configure skills for this session", &[]), Vec::new()),
            command("memory", &tx.tx("Configure memory and instructions for this session", &[]), Vec::new()),
        ]
    }

    /// The agent's own commands plus the session commands
    /// (Composer.tsx:789-801's availableCommands: the openPickerCommands ride
    /// the agent list; an agent reporting its own `mcp`/`skills`/`memory`
    /// command wins, Composer.tsx's `commands.some` guard).
    fn available_commands(&self, tx: &ide_gpui::platform::i18n::TextCatalogs) -> Vec<AgentCommand> {
        let agent = self
            .model
            .provider()
            .and_then(|p| self.model.providers.iter().find(|c| c.id == p.id))
            .map(|p| p.commands.clone())
            .unwrap_or_default();
        let mut out = agent;
        for extra in self.session_commands(tx) {
            if !out.iter().any(|c| c.name == extra.name) {
                out.push(extra);
            }
        }
        // HomeEditor.tsx:271-280: the shell never reports a `swarm`
        // command of its own, so the home composer's list carries it
        // (the port has no remote-dev surface, the `!remote` half of
        // the gate is moot, home.rs:2116).
        if !out.iter().any(|c| c.name == "swarm") {
            out.push(AgentCommand {
                name: "swarm".to_owned(),
                description: tx.tx("Plan a team of agents that work on this in parallel", &[]),
                hint: Some("<task>".to_owned()),
                source: AgentCommandSource::Command,
                choices: Vec::new(),
            });
        }
        out
    }

    /// The completion at the caret (Composer.tsx's `completionAt` recheck on
    /// every change): `None` closes the menu.
    fn completion_at_caret(&self, cx: &App) -> Option<Completion> {
        let text = self.input.read(cx).value().to_string();
        completion_at(&text, text.len())
    }

    /// Keeps the completion menu in step with the draft
    /// (Composer.tsx:617-637's completion effect: rebuild while a completion
    /// lives at the caret, close when none does). One menu for the @ file
    /// query's Context group and the / command list.
    fn sync_completion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tx = i18n::text_catalogs(cx);
        let Some(at) = self.completion_at_caret(cx) else {
            self.close_completion(cx);
            return;
        };
        let anchor = self
            .input
            .read(cx)
            .cursor_layout()
            .map(|(bounds, _)| gpui_kit::Point { x: bounds.origin.x, y: bounds.origin.y + bounds.size.height })
            .unwrap_or(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)));
        self.completion_at = anchor;
        let commands = self.available_commands(tx);
        let sources = context_sources();
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let rows = self.completion_menu_rows(&at, &commands, &sources, tx, &weak);
        if rows.is_empty() {
            self.close_completion(cx);
            return;
        }
        let label = match at {
            Completion::File { .. } => tx.tx("Files", &[]),
            _ => tx.tx("Commands", &[]),
        };
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            for row in rows {
                menu = menu.item(row);
            }
            menu.accessibility_label(label)
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.close_completion(cx);
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.completion = Some(menu);
    }

    /// One menu row per item, the Context group first
    /// (Composer.tsx:716-745: sources above the files for `@`, the matched
    /// commands with their Commands/Skills section headers for `/`).
    /// File rows stay out: the shell's home pane has no project-file
    /// search wired into the composer yet, an honest gap the menu's Files
    /// section would otherwise paper over with nothing.
    fn completion_menu_rows(
        &self,
        at: &Completion,
        commands: &[AgentCommand],
        sources: &[super::composer::ContextSource],
        tx: &ide_gpui::platform::i18n::TextCatalogs,
        weak: &std::rc::Rc<gpui_kit::WeakEntity<HomePane>>,
    ) -> Vec<PopupMenuItem> {
        let mut rows = Vec::new();
        match at {
            Completion::File { query, from, to, .. } => {
                let matched = match_context_sources(sources, query);
                if matched.is_empty() {
                    return rows;
                }
                rows.push(PopupMenuItem::label(tx.tx("Context", &[])));
                let from = *from;
                let to = *to;
                for source in matched {
                    let label = format!("@{} - {}", source.id, tx.tx(source.description, &[]));
                    let resolver = source.resolve;
                    let title = source.title;
                    let weak_row = weak.clone();
                    rows.push(PopupMenuItem::new(label).on_click(move |_, window, cx: &mut App| {
                        weak_row
                            .update(cx, |pane, cx| {
                                pane.accept_context(title, resolver, from, to, window, cx);
                            })
                            .ok();
                    }));
                }
            }
            Completion::Command { query, .. } => {
                let mut source = None;
                for command in match_commands(commands, query) {
                    let next = if command.source == AgentCommandSource::Skill { "Skills" } else { "Commands" };
                    if source != Some(next) {
                        source = Some(next);
                        rows.push(PopupMenuItem::label(tx.tx(next, &[])));
                    }
                    let name = command.name.clone();
                    let description = command.description.clone();
                    let label = if description.is_empty() {
                        format!("/{name}")
                    } else {
                        format!("/{name} - {}", tx.tx(&description, &[]))
                    };
                    let weak_row = weak.clone();
                    rows.push(PopupMenuItem::new(label).on_click(move |_, window, cx: &mut App| {
                        weak_row.update(cx, |pane, cx| pane.accept_command(&name, window, cx)).ok();
                    }));
                }
            }
            _ => {}
        }
        rows
    }

    /// Closes the open completion menu.
    fn close_completion(&mut self, cx: &mut Context<Self>) {
        self.completion = None;
        cx.notify();
    }

    /// A context row's accept (Composer.tsx:886-914): resolve now, replace
    /// the `@query` token, insert the block or the file mentions; nothing
    /// to add keeps the token removed and notes the title (the TS posts a
    /// notification, the shell's toast surface lives in main.rs's
    /// notifications module, out of this pane's reach).
    fn accept_context(
        &mut self,
        title: &'static str,
        resolver: fn(&ContextSourceInputs) -> Option<AgentContext>,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_completion(cx);
        let inputs = self.context_inputs(cx);
        let text = self.input.read(cx).value().to_string();
        let (byte_from, byte_to) = (utf16_to_byte(&text, from), utf16_to_byte(&text, to));
        let replacement = match resolver(&inputs) {
            Some(AgentContext::Block { info, text }) => Some(fenced(&text, &info)),
            Some(AgentContext::Files { paths }) => {
                let mut known: std::collections::BTreeSet<String> =
                    self.model.draft.files.iter().map(|f| f.rel.clone()).collect();
                let mut mentions = Vec::new();
                for path in paths {
                    let Some(rel) = self.rel_of(&path) else { continue };
                    if rel != "." && !rel.contains(char::is_whitespace) && known.insert(rel.clone()) {
                        self.model.draft.files.push(super::composer::FileRef {
                            path: path.to_string_lossy().to_string(),
                            rel: rel.clone(),
                            attached: true,
                        });
                        mentions.push(mention_of(&rel, None));
                    }
                }
                (!mentions.is_empty()).then(|| format!("{} ", mentions.join(" ")))
            }
            None => {
                // Composer.tsx:896: the empty resolve notifies with the
                // source title; the token still goes.
                None
            }
        };
        let insert = replacement.unwrap_or_default();
        let mut next = String::new();
        next.push_str(&text[..byte_from]);
        next.push_str(&insert);
        next.push_str(&text[byte_to..]);
        let caret = byte_from + insert.len();
        self.model.draft.text = next.clone();
        self.input.update(cx, |state, cx| {
            state.set_value(next, window, cx);
            state.set_selected_range(caret..caret, cx);
        });
        let _ = title;
        cx.notify();
    }

    /// A command row's accept (Composer.tsx:969-993): the three session
    /// commands clear the token and open their picker; anything else
    /// completes as `/name ` (applyCompletion).
    fn accept_command(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.completion_at_caret(cx) else {
            self.close_completion(cx);
            return;
        };
        let family = match name {
            "mcp" => Some(PickerFamily::Mcp),
            "skills" => Some(PickerFamily::Skills),
            "memory" => Some(PickerFamily::Memory),
            _ => None,
        };
        if let Some(family) = family {
            self.replace_completion_span(&at, "", window, cx);
            self.close_completion(cx);
            let anchor = self.completion_at;
            self.open_picker(family, anchor, window, cx);
            return;
        }
        let insert = format!("/{name} ");
        let (next, caret) = {
            let text = self.input.read(cx).value().to_string();
            apply_completion(&text, &at, &insert)
        };
        self.close_completion(cx);
        self.model.draft.text = next.clone();
        self.input.update(cx, |state, cx| {
            state.set_value(next, window, cx);
            state.set_selected_range(caret..caret, cx);
        });
        cx.notify();
    }

    /// Replaces the completion's UTF-16 span with `insert`
    /// (Composer.tsx's `replace`, without the trailing space glue).
    fn replace_completion_span(&mut self, at: &Completion, insert: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        let (from, to) = at.range();
        let (byte_from, byte_to) = (utf16_to_byte(&text, from), utf16_to_byte(&text, to));
        let mut next = String::new();
        next.push_str(&text[..byte_from]);
        next.push_str(insert);
        next.push_str(&text[byte_to..]);
        let caret = byte_from + insert.len();
        self.model.draft.text = next.clone();
        self.input.update(cx, |state, cx| {
            state.set_value(next, window, cx);
            state.set_selected_range(caret..caret, cx);
        });
        cx.notify();
    }

    /// What the context sources read (each pane owns its state; the home
    /// pane owns none of it, so the live sources stay empty here and the
    /// resolve returns Nothing to add honestly until the panes grow access
    /// to the Problems and Terminal stores).
    fn context_inputs(&self, _cx: &App) -> ContextSourceInputs {
        ContextSourceInputs::default()
    }

    /// A path's project-relative form (`refOf`): the shell has no project
    /// root handle on the home pane yet, so the file mentions ride the
    /// path as typed.
    fn rel_of(&self, path: &std::path::Path) -> Option<String> {
        let rel = path.to_string_lossy();
        (!rel.is_empty()).then(|| rel.to_string())
    }

    /// Sets an explicit config choice (setDraftOption), keeping the model
    /// and effort mirrors in step.
    pub fn set_option(&mut self, id: &str, value: &str, cx: &mut Context<Self>) {
        if let Some(slot) = self.model.config.iter_mut().find(|(k, _)| k == id) {
            slot.1 = value.to_owned();
        } else {
            self.model.config.push((id.to_owned(), value.to_owned()));
        }
        if self.model.model_option().is_some_and(|o| o.id == id) {
            self.model.model = Some(value.to_owned());
        }
        if self.model.effort_option().is_some_and(|o| o.id == id) {
            self.model.effort = Some(value.to_owned());
        }
        cx.notify();
    }

    /// The submit button (SubmitButton.tsx:10-30): real button, the Start /
    /// Starting… label.
    fn render_submit(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let starting = self.model.starting;
        let enabled = self.model.can_start();
        let label = if starting { "Starting…" } else { "Start" };
        div()
            .id("home-submit")
            .role(Role::Button)
            .tab_index(0)
            .flex()
            .items_center()
            .h(px(24.0))
            .px(px(IslandsTheme::SPACING.two))
            .rounded(px(IslandsTheme::RADIUS.control))
            .text_color(if enabled { theme.accent() } else { theme.ink_faint() })
            .when(enabled, |el| {
                el.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| pane.start(cx)))
            })
            .child(Label::new(tx.tx(label, &[])).text_size(px(typography.fs_small)).font_family(typography.font_ui))
            .into_any_element()
    }

    /// The three picker trigger chips (SessionPicker.tsx:128's trigger with
    /// the `countLabel`): MCP / Skills with their active counts, Memory with
    /// its file count (the counts need the catalog, fetched with the first
    /// open; the chip shows the brand until then).
    fn render_picker_chip(&self, family: PickerFamily, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let label = match family {
            PickerFamily::Mcp => "MCP servers",
            PickerFamily::Skills => "Skills",
            PickerFamily::Memory => "Memory",
        };
        let id = match family {
            PickerFamily::Mcp => "home-picker-mcp",
            PickerFamily::Skills => "home-picker-skills",
            PickerFamily::Memory => "home-picker-memory",
        };
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .aria_label(tx.tx(label, &[]))
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.half))
            .h(px(24.0))
            .px(px(IslandsTheme::SPACING.two))
            .rounded(px(IslandsTheme::RADIUS.control))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |pane, e: &ClickEvent, window, cx| {
                pane.open_picker(family, gpui_kit::Point { x: e.position().x, y: e.position().y }, window, cx);
            }))
            .child(
                Label::new(tx.tx(label, &[]))
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink_secondary()),
            )
            .child(
                Label::new("▾")
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink_faint()),
            )
            .into_any_element()
    }

    /// The provider chip (HomeEditor.tsx:236-246): the agent's name with a
    /// chevron, or `Agent` when none renders. Click opens the Choose Agent
    /// menu (NewTaskTitleItem.tsx:52-60's chevron button).
    fn render_provider(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let name = self.model.provider().map(|p| p.name.clone());
        let label = match name {
            Some(name) => name,
            None => tx.tx("Agent", &[]).to_string(),
        };
        div()
            .id("home-provider")
            .role(Role::Button)
            .tab_index(0)
            .aria_label(tx.tx("Choose Agent", &[]).to_string())
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.half))
            .h(px(24.0))
            .px(px(IslandsTheme::SPACING.two))
            .rounded(px(IslandsTheme::RADIUS.control))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(|pane, e: &ClickEvent, window, cx| {
                pane.open_agent_menu(gpui_kit::Point { x: e.position().x, y: e.position().y }, window, cx);
            }))
            .child(
                Label::new(label)
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink_secondary()),
            )
            .child(
                Label::new("▾")
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink_faint()),
            )
            .into_any_element()
    }

    /// The model chip (ModelPicker's primary chip, ConfigPickers.tsx:588:
    /// the picked model's name, or Default) opening the models popup.
    fn render_model_chip(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let name = self.model_name(tx).unwrap_or_else(|| tx.tx("Default", &[]));
        div()
            .id("home-model")
            .role(Role::Button)
            .tab_index(0)
            .aria_label(tx.tx("Model", &[]).to_string())
            .flex()
            .items_center()
            .h(px(24.0))
            .px(px(IslandsTheme::SPACING.two))
            .rounded(px(IslandsTheme::RADIUS.control))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(|pane, e: &ClickEvent, window, cx| {
                pane.open_model_menu(gpui_kit::Point { x: e.position().x, y: e.position().y }, window, cx);
            }))
            .child(
                Label::new(name)
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink_secondary()),
            )
            .into_any_element()
    }

    /// The Swarm chip, SwarmToggle.tsx:41-52 (the non-phone variant; the
    /// phone Select variant, SwarmToggle.tsx:23-39, has no shell surface):
    /// the swarm icon (:50), the "Swarm" label (:51), the availability
    /// tooltip (:20-22) and the `disabled={!available && !on}` gate (:46).
    fn render_swarm_chip(&self, cx: &mut Context<Self>) -> AnyElement {
        use gpui_kit::component::Sizable as _;
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let on = self.model.swarm;
        let available = self.model.swarm_available;
        let tip: std::rc::Rc<str> = if available {
            tx.tx("Swarm: the agent leads a team of agents that work in parallel, each in its own task.", &[]).into()
        } else {
            tx.tx("Swarm is unavailable for this project.", &[]).into()
        };
        let icon = gpui_kit::component::Icon::default()
            .data(super::icons::provider_icon("swarm", None).unwrap_or(super::icons::AGENTS_WINDOW_SVG))
            .with_size(gpui_kit::px(14.0));
        div()
            .id("home-swarm-toggle")
            .role(Role::Button)
            .tab_index(0)
            .aria_label(tx.tx("Swarm", &[]))
            // aria-pressed, SwarmToggle.tsx:45.
            .aria_toggled(gpui_kit::gpui::accesskit::Toggled::from(on))
            .tooltip(move |_, cx| {
                let tip = tip.to_string();
                cx.new(move |_| gpui_kit::component::tooltip::Tooltip::new(tip)).into()
            })
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.half))
            .h(px(24.0))
            .px(px(IslandsTheme::SPACING.two))
            .rounded(px(IslandsTheme::RADIUS.control))
            .when(on, |el| el.bg(theme.accent().opacity(0.12)))
            .text_color(if on {
                theme.accent()
            } else if available {
                theme.ink_secondary()
            } else {
                theme.ink_faint()
            })
            .when(available || on, |el| {
                el.hover(|s| s.bg(theme.palette.bg_tree_hover)).on_click(cx.listener(
                    move |pane, _e: &ClickEvent, _w, cx| {
                        // HomeEditor.tsx:322-323's setSwarm: the switch
                        // flips `draft.swarm` (store.ts:1437 resets it
                        // after a send).
                        pane.model.swarm = !pane.model.swarm;
                        cx.notify();
                    },
                ))
            })
            .child(icon)
            .child(Label::new(tx.tx("Swarm", &[])).text_size(px(typography.fs_small)).font_family(typography.font_ui))
            .into_any_element()
    }

    /// The model / effort chips (ConfigPickers.tsx:430-500): each option's
    /// picked value; clicking cycles (nextValue, composerModel.ts:704 —
    /// registration asks give them action ids later).
    fn render_option_chip(
        &self,
        option: &ide_agent::AgentConfigOption,
        idx: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let picked = self
            .model
            .config
            .iter()
            .find(|(k, _)| k == &option.id)
            .map(|(_, v)| v.clone())
            .or_else(|| option.current.clone());
        let shown = picked
            .as_deref()
            .and_then(|value| option.values.iter().find(|v| v.value == value).map(|v| v.name.clone()))
            .or_else(|| picked.clone())
            .unwrap_or_else(|| tx.tx("Default", &[]));
        let label = format!("{}: {}", tx.tx(&option.name, &[]), shown);
        let id = option.id.clone();
        div()
            .id(("home-option", idx))
            .role(Role::Button)
            .tab_index(0)
            .flex()
            .items_center()
            .h(px(24.0))
            .px(px(IslandsTheme::SPACING.two))
            .rounded(px(IslandsTheme::RADIUS.control))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| pane.cycle_option(&id, cx)))
            .child(
                Label::new(label)
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink_secondary()),
            )
            .into_any_element()
    }

    /// Shift+Tab / click: the value after the current one (nextValue,
    /// composerModel.ts:704).
    fn cycle_option(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(option) = self.model.config_options().into_iter().find(|o| o.id == id) else { return };
        if option.values.is_empty() {
            return;
        }
        let current =
            self.model.config.iter().find(|(k, _)| k == id).map(|(_, v)| v.clone()).or_else(|| option.current.clone());
        let next = match current.as_deref().and_then(|c| option.values.iter().position(|v| v.value == c)) {
            Some(i) => option.values[(i + 1) % option.values.len()].value.clone(),
            None => option.values[0].value.clone(),
        };
        self.set_option(id, &next, cx);
    }

    /// `settingName`, ConfigPickers.tsx:521.
    fn setting_name(option: &ide_agent::AgentConfigOption) -> &str {
        if option.category.as_deref() == Some("thought_level") {
            "Effort Level"
        } else if matches!(option.id.as_str(), "context" | "context_tier" | "contextTier") {
            "Context Size"
        } else {
            option.name.as_str()
        }
    }

    /// `settingsSummary`, ConfigPickers.tsx:533: the settings chip's one-line
    /// digest (`Name: value · Name`), inactive switches skipped when more
    /// than one setting exists.
    fn settings_summary(&self, options: &[ide_agent::AgentConfigOption], tx: &i18n::TextCatalogs) -> Option<String> {
        let mut parts = Vec::new();
        for option in options {
            let current = option
                .current
                .as_deref()
                .and_then(|c| option.values.iter().find(|v| v.value == c))
                .or_else(|| option.values.first());
            let label = current.map(|v| v.name.clone()).unwrap_or_else(|| tx.tx("Default", &[]));
            let on_value = option.values.iter().find(|v| matches!(v.value.as_str(), "on" | "true" | "On" | "True"));
            let off_value =
                option.values.iter().find(|v| matches!(v.value.as_str(), "off" | "false" | "Off" | "False"));
            if let (Some(on), Some(_)) = (on_value, off_value) {
                let is_on = current.is_some_and(|c| std::ptr::eq(c, on));
                if !is_on && options.len() > 1 {
                    continue;
                }
                parts.push(if is_on {
                    tx.tx(&option.name, &[])
                } else {
                    format!("{}: {}", tx.tx(&option.name, &[]), label)
                });
                continue;
            }
            parts.push(match option.category.as_deref() {
                Some("thought_level") | Some("context_tier") => label,
                _ => format!("{}: {}", tx.tx(&option.name, &[]), label),
            });
        }
        if parts.is_empty() {
            return None;
        }
        Some(parts.join(" \u{b7} "))
    }

    /// The model chip's label (ModelPicker's `modelName`, ConfigPickers.tsx
    /// :571): the picked value's name, `{model} (unavailable)` when a
    /// refresh exists but the value is gone, else `Default`.
    fn model_name(&self, tx: &i18n::TextCatalogs) -> Option<String> {
        let option = self.model.model_option()?;
        let picked = self
            .model
            .config
            .iter()
            .find(|(k, _)| k == &option.id)
            .map(|(_, v)| v.clone())
            .or_else(|| option.current.clone());
        let selected = picked.as_deref().and_then(|v| option.values.iter().find(|c| c.value == v));
        match (selected, picked) {
            (Some(v), _) => Some(v.name.clone()),
            (None, Some(picked)) => Some(tx.tx("{model} (unavailable)", &[("model", picked.as_str())])),
            (None, None) => Some(tx.tx("Default", &[])),
        }
    }

    /// The ModelPicker popup (ConfigPickers.tsx:552): the model rows, the
    /// settings digest, the refresh footer. PopupMenu rows are fixed at
    /// build: the settings digest is one row (TS keeps a per-setting
    /// SelectListbox, ModelSettings :703), and the usage-limits footer is
    /// absent because the Limits event rides the Agents pane's subscription
    /// (model.rs's apply comment), not this pane's data.
    pub fn open_model_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model_menu.is_some() {
            self.model_menu = None;
            cx.notify();
            return;
        }
        let Some(option) = self.model.model_option() else { return };
        let tx = i18n::text_catalogs(cx);
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let mut rows: Vec<PopupMenuItem> = Vec::new();
        let picked = self
            .model
            .config
            .iter()
            .find(|(k, _)| k == &option.id)
            .map(|(_, v)| v.clone())
            .or_else(|| option.current.clone());
        let selected = picked.as_deref().and_then(|v| option.values.iter().find(|c| c.value == v));
        if picked.is_some() && selected.is_none() {
            // `unavailable`, ConfigPickers.tsx:570: the catalog no longer
            // names the picked model.
            rows.push(PopupMenuItem::label(tx.tx("Choose another model before starting.", &[])));
        }
        if !option.values.is_empty() {
            for value in &option.values {
                let id = option.id.clone();
                let value_id = value.value.clone();
                let weak_row = weak.clone();
                rows.push(
                    PopupMenuItem::new(value.name.clone())
                        .checked(selected.is_some_and(|s| s.value == value.value))
                        .on_click(move |_, _window, cx: &mut App| {
                            weak_row
                                .update(cx, |pane, cx| {
                                    pane.model_menu = None;
                                    pane.set_option(&id, &value_id, cx);
                                })
                                .ok();
                        }),
                );
            }
        } else if self.model.models_refreshing {
            rows.push(PopupMenuItem::label(tx.tx("Loading models\u{2026}", &[])));
        } else {
            rows.push(PopupMenuItem::label(tx.tx("No models reported by this agent.", &[])));
        }
        // The settings digest row (ModelPicker's settings chip,
        // ConfigPickers.tsx:585: one row here where TS keeps a per-setting
        // SelectListbox, ModelSettings :703; a click cycles the value).
        let settings: Vec<ide_agent::AgentConfigOption> =
            self.model.config_options().into_iter().filter(|o| o.id != option.id && !o.values.is_empty()).collect();
        if let Some(summary) = self.settings_summary(&settings, tx) {
            rows.push(PopupMenuItem::separator());
            rows.push(PopupMenuItem::label(tx.tx("Model settings: {summary}", &[("summary", &summary)])));
            for setting in &settings {
                let label = format!("{}: {}", tx.tx(Self::setting_name(setting), &[]), {
                    let current = setting
                        .current
                        .as_deref()
                        .and_then(|c| setting.values.iter().find(|v| v.value == c))
                        .or_else(|| setting.values.first());
                    current.map(|v| v.name.clone()).unwrap_or_default()
                });
                let id = setting.id.clone();
                let weak_row = weak.clone();
                rows.push(PopupMenuItem::new(label).on_click(move |_, _window, cx: &mut App| {
                    // cycle_option's shape, ModelSettings' onChoose.
                    weak_row
                        .update(cx, |pane, cx| {
                            pane.model_menu = None;
                            pane.cycle_option(&id, cx);
                        })
                        .ok();
                }));
            }
        }
        // The refresh footer (ModelRefreshFooter, ConfigPickers.tsx:798).
        rows.push(PopupMenuItem::separator());
        if let Some(error) = self.model.model_catalog_error.as_deref() {
            rows.push(PopupMenuItem::label(tx.tx("Could not refresh models: {detail}", &[("detail", error)])));
        }
        let refreshing = self.model.models_refreshing;
        let weak_refresh = weak.clone();
        rows.push(
            PopupMenuItem::new(tx.tx(if refreshing { "Refreshing\u{2026}" } else { "Refresh models" }, &[]))
                .disabled(refreshing)
                .on_click(move |_, _window, cx: &mut App| {
                    weak_refresh
                        .update(cx, |pane, cx| {
                            pane.model_menu = None;
                            pane.refresh_models(cx);
                        })
                        .ok();
                }),
        );
        // isLongModelList, ConfigPickers.tsx:25: a long list scrolls
        // (TS's searchable SelectListbox keeps its own filter field).
        let long_list = option.values.len() > 8 || option.values.iter().any(|v| v.value.contains('/'));
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            for row in rows {
                menu = menu.item(row);
            }
            menu.scrollable(long_list).max_h(gpui_kit::px(320.))
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.model_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.model_menu = Some(menu);
        self.model_menu_at = position;
        cx.notify();
    }

    /// The context meter (ContextMeter.tsx:55): the usage share and its
    /// tone. Nothing renders without a usage read (New tasks have none).
    fn render_usage(&self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        let usage = self.usage.as_ref()?;
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let (short, percent) = usage_label(usage.total_tokens, usage.max_tokens);
        let ink = match meter_tone(percent) {
            Some(MeterTone::Danger) => theme.danger(),
            Some(MeterTone::Warning) => theme.warning(),
            None => theme.ink_faint(),
        };
        Some(
            div()
                .id("home-usage")
                .flex()
                .items_center()
                .child(
                    Label::new(short)
                        .text_size(px(typography.fs_small))
                        .font_family(typography.font_ui)
                        .text_color(ink),
                )
                .into_any_element(),
        )
    }

    /// `prefill`'s attach side (openHome's prefill surface, Composer.tsx:990
    /// attachOutside): a file sent without an `@` mention, kept as a chip.
    pub fn attach_file(&mut self, path: &str, rel: &str, cx: &mut Context<Self>) {
        if self.model.draft.files.iter().any(|f| f.path == path) {
            return;
        }
        self.model.draft.files.push(super::composer::FileRef {
            path: path.to_owned(),
            rel: rel.to_owned(),
            attached: true,
        });
        cx.notify();
    }

    /// The chip's remove button (Composer.tsx:2002): the file leaves the
    /// draft by path.
    pub fn remove_attachment(&mut self, path: &str, cx: &mut Context<Self>) {
        self.model.draft.files.retain(|f| f.path != path);
        cx.notify();
    }

    /// attachImages: pasted or dropped images join the draft.
    pub fn attach_images(&mut self, images: Vec<AgentImage>, cx: &mut Context<Self>) {
        if images.is_empty() {
            return;
        }
        self.model.draft.images.extend(images);
        cx.notify();
    }

    /// The strip's remove (ImageStrip.tsx:43 `onRemove`): drop one
    /// attachment by position.
    pub fn remove_image(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.model.draft.images.len() {
            self.model.draft.images.remove(index);
            if self.preview == Some(index) {
                self.preview = None;
            }
            cx.notify();
        }
    }

    /// A paste over the textarea (Composer.tsx:4): the clipboard's image
    /// entry attaches when the payload has no text to insert.
    pub fn handle_paste(&mut self, event: &gpui_kit::gpui::KeyDownEvent, cx: &mut Context<Self>) {
        if !event.keystroke.modifiers.platform || event.keystroke.key != "v" {
            return;
        }
        let Some(clipboard) = cx.read_from_clipboard() else { return };
        if clipboard.text().is_some_and(|t| !t.is_empty()) {
            return;
        }
        let tx_image = ide_gpui::platform::i18n::text_catalogs(cx).tx("Image", &[]).to_owned();
        if let Some(image) = composer_images::image_from_clipboard(&clipboard, &tx_image) {
            self.attach_images(vec![image], cx);
            cx.stop_propagation();
        }
    }

    /// An OS file drop on the textarea (Composer.tsx:1426): image files
    /// attach, any other drop keeps its default behavior.
    pub fn handle_drop(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let images: Vec<AgentImage> =
            composer_images::image_paths_in(paths).iter().filter_map(|p| composer_images::image_from_path(p)).collect();
        self.attach_images(images, cx);
    }

    /// The image strip (ImageStrip.tsx:11): thumbnails with the hover
    /// remove and the click-through preview.
    fn render_image_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.model.draft.images.is_empty() {
            return None;
        }
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let thumbs = composer_images::thumbnails(&self.model.draft.images);
        let mut row = div().id("home-image-strip").flex().flex_wrap().items_center().gap(px(spacing.one));
        for (idx, (image, pixels)) in self.model.draft.images.iter().zip(thumbs).enumerate() {
            let name = image.name.clone().unwrap_or_else(|| tx.tx("Image", &[]).to_string());
            let thumb = match pixels {
                Some(pixels) => img(ImageSource::Render(composer_images::render_of(&pixels)))
                    .id(("home-image-thumb", idx as u64))
                    .w(px(48.0))
                    .h(px(48.0))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .into_any_element(),
                None => div()
                    .id(("home-image-placeholder", idx as u64))
                    .w(px(48.0))
                    .h(px(48.0))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .bg(theme.palette.bg_tree_hover)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Label::new(name.clone())
                            .text_size(px(typography.fs_tiny))
                            .font_family(typography.font_ui)
                            .text_color(theme.ink_faint()),
                    )
                    .into_any_element(),
            };
            row = row.child(
                div()
                    .id(("home-image-item", idx as u64))
                    .relative()
                    .group("home-image-item")
                    .child(
                        div()
                            .id(("home-image-button", idx as u64))
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(name.clone())
                            .overflow_hidden()
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                                pane.preview = Some(idx);
                                cx.notify();
                            }))
                            .child(thumb),
                    )
                    .child(
                        div()
                            .id(("home-image-remove", idx as u64))
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Remove Image", &[]))
                            .absolute()
                            .top(px(0.0))
                            .right(px(0.0))
                            .w(px(14.0))
                            .h(px(14.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(IslandsTheme::RADIUS.selection))
                            .bg(theme.palette.bg_popup)
                            .opacity(0.0)
                            .group_hover("home-image-item", |s| s.opacity(1.0))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                                pane.remove_image(idx, cx);
                            }))
                            .child(Label::new("x").text_size(px(typography.fs_tiny)).text_color(theme.ink_muted())),
                    ),
            );
        }
        Some(row.into_any_element())
    }

    /// The preview overlay (ImagePreview.tsx:10) over the home card.
    fn render_image_preview(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let idx = self.preview?;
        let image = self.model.draft.images.get(idx)?;
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let title = image.name.clone().unwrap_or_else(|| tx.tx("Image", &[]).to_string());
        let pixels = composer_images::pixels_of(image);
        let full = match pixels {
            Some(pixels) => img(ImageSource::Render(composer_images::render_of(&pixels)))
                .id("home-image-preview-full")
                .max_w(px(900.0))
                .max_h(px(560.0))
                .into_any_element(),
            None => div()
                .id("home-image-preview-placeholder")
                .child(
                    Label::new(tx.tx("Couldn't copy the image", &[]))
                        .text_size(px(typography.fs_small))
                        .font_family(typography.font_ui)
                        .text_color(theme.ink_muted()),
                )
                .into_any_element(),
        };
        Some(
            div()
                .id("home-image-preview-backdrop")
                .absolute()
                .size_full()
                .top_0()
                .left_0()
                .bg(gpui_kit::gpui::black().opacity(0.5))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|pane, _e: &gpui_kit::gpui::MouseDownEvent, _w, cx| {
                        pane.preview = None;
                        cx.notify();
                    }),
                )
                .on_key_down(cx.listener(|pane, event: &gpui_kit::gpui::KeyDownEvent, _w, cx| {
                    if event.keystroke.key == "escape" {
                        pane.preview = None;
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .id("home-image-preview-card")
                        .max_w(px(900.0))
                        .flex()
                        .flex_col()
                        .gap(px(spacing.one))
                        .p(px(spacing.two))
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .bg(theme.palette.bg_popup)
                        .child(
                            Label::new(title)
                                .text_size(px(typography.fs_small))
                                .font_family(typography.font_ui)
                                .text_color(theme.ink()),
                        )
                        .child(full),
                )
                .into_any_element(),
        )
    }

    fn render_attachments(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let attached: Vec<&super::composer::FileRef> = self.model.draft.files.iter().filter(|f| f.attached).collect();
        if attached.is_empty() {
            return None;
        }
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut row = div().id("home-attachments").flex().flex_wrap().gap(px(IslandsTheme::SPACING.one));
        for (idx, file) in attached.iter().enumerate() {
            let path = file.path.clone();
            row = row.child(
                div()
                    .id(("home-attachment", idx as u64))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.half))
                    .h(px(22.0))
                    .px(px(IslandsTheme::SPACING.one))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .bg(theme.palette.bg_tree_hover)
                    .child(
                        Label::new(file.rel.clone())
                            .text_size(px(typography.fs_tiny))
                            .font_family(typography.font_ui)
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div()
                            .id(("home-attachment-remove", idx as u64))
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Remove File", &[]))
                            .flex()
                            .items_center()
                            .text_color(theme.ink_faint())
                            .hover(|s| s.text_color(theme.ink()))
                            .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                                pane.remove_attachment(&path, cx);
                            }))
                            .child(Label::new("✕").text_size(px(typography.fs_tiny)).font_family(typography.font_ui)),
                    ),
            );
        }
        Some(row.into_any_element())
    }

    /// The notes row (HomeEditor.tsx:402-425): the model warning, the
    /// probe error, the create error.
    fn render_notes(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut notes = div().id("home-notes").flex().flex_col().gap(px(IslandsTheme::SPACING.half));
        if self.model.unavailable_model() {
            notes = notes.child(
                Label::new(tx.tx("Choose another model before starting.", &[]))
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.danger()),
            );
        }
        if let Some(error) = self.model.probe_error.as_deref() {
            // HomeEditor.tsx:415: `${provider} didn't start: ${error}`.
            let provider = self.model.provider().map(|p| p.name.clone()).unwrap_or_default();
            let text = tx.tx("{provider} didn't start: {error}", &[("provider", provider.as_str()), ("error", error)]);
            notes = notes.child(
                Label::new(text)
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.danger()),
            );
        }
        if let Some(error) = self.model.create_error.as_deref() {
            notes = notes.child(
                Label::new(error.to_owned())
                    .id("home-create-error")
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.danger()),
            );
        }
        if let Some(provider) = self.model.provider().filter(|p| !p.installed) {
            // HomeEditor.tsx:423: `${command} was not found on PATH`.
            let text = tx.tx("{command} was not found on PATH", &[("command", provider.command.as_str())]);
            notes = notes.child(
                Label::new(text)
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.danger()),
            );
        }
        // HomeEditor.tsx:621-625: the note under the composer when the
        // swarm switch is on (the TS's `/swarm` command-menu description
        // rides the chip's tooltip instead, HomeEditor.tsx:278 honest-out:
        // the port home has no command menu).
        if self.model.swarm {
            notes = notes.child(
                Label::new(tx.tx(
                    "The agent adds members as the work needs them, each in its own task. Uses more of your quota.",
                    &[],
                ))
                .text_size(px(typography.fs_small))
                .font_family(typography.font_ui)
                .text_color(theme.ink_faint()),
            );
        }
        notes.into_any_element()
    }
}

/// Whether the family has session overrides (SessionPicker's overrideDot).
fn has_picker_overrides(family: PickerFamily, model: &HomeModel) -> bool {
    match family {
        PickerFamily::Mcp => !model.mcp_overrides.is_empty(),
        PickerFamily::Skills => !model.skill_overrides.is_empty(),
        PickerFamily::Memory => model.memory_overrides.as_ref().is_some_and(|m| !m.is_empty()),
    }
}

/// One picker family's catalog: the three lists the pickers resolve against
/// (McpPicker's servers + sources + the IDE flag, SkillsPicker's skills,
/// MemoryPicker's catalog).
struct PickerCatalog {
    mcp_servers: Vec<McpServer>,
    mcp_sources: Vec<McpExternalSource>,
    /// The IDE's own MCP server switch (project setting `mcpServer.enabled`).
    ide_mcp_enabled: bool,
    skills: Vec<AgentSkillState>,
    memory: ide_agent::AgentMemoryCatalog,
}

/// The family's catalog load (agents/list.rs fetch()'s host-runtime hop:
/// `agent_mcp_list`, `agent_skills_list`, `agent_memory_list`, plus the
/// effective settings for the IDE flag).
async fn load_picker_catalog(
    host: Arc<Host>,
    _family: PickerFamily,
    provider: Option<String>,
) -> ide_core::IdeResult<PickerCatalog> {
    let _ = provider;
    let servers = ide_host::ops::agent::agent_mcp_list(&host, WindowRegistry::MAIN)?;
    let skills = ide_host::ops::agent::agent_skills_list(&host, WindowRegistry::MAIN).await?;
    let memory = ide_host::ops::agent::agent_memory_list(&host, WindowRegistry::MAIN).await?;
    let ide_mcp_enabled = ide_host::ops::project::settings_get(&host, WindowRegistry::MAIN).mcp_server.enabled;
    Ok(PickerCatalog { mcp_servers: servers, mcp_sources: Vec::new(), ide_mcp_enabled, skills, memory })
}

async fn load_providers(host: Arc<Host>) -> ide_core::IdeResult<Vec<AgentProvider>> {
    ide_host::ops::agent::agent_providers(&host, WindowRegistry::MAIN).await
}

async fn refresh_models(host: Arc<Host>, provider: String) -> ide_core::IdeResult<ide_agent::AgentModelCatalog> {
    ide_host::ops::agent::agent_refresh_models(&host, WindowRegistry::MAIN, provider, false, None).await
}

async fn probe(host: Arc<Host>, provider: String) -> ide_core::IdeResult<ide_agent::AgentProbe> {
    ide_host::ops::agent::agent_probe(&host, WindowRegistry::MAIN, provider, true).await
}

async fn load_context_usage(host: Arc<Host>) -> ide_core::IdeResult<AgentContextUsage> {
    ide_host::ops::agent::agent_context_usage(&host, WindowRegistry::MAIN, "new".to_owned()).await
}

async fn create_task(host: Arc<Host>, request: NewAgentTask) -> ide_core::IdeResult<AgentTask> {
    ide_host::ops::agent::agent_create(&host, WindowRegistry::MAIN, request).await
}

/// `swarmAvailable`, swarm.ts:198: whether this project may start swarms
/// (SwarmToggle's `useSwarmAvailable` probe, SwarmToggle.tsx:60).
async fn load_swarm_available(host: Arc<Host>) -> ide_core::IdeResult<bool> {
    ide_host::ops::agent::agent_swarm_available(&host, WindowRegistry::MAIN)
}

impl Render for HomePane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);

        let heading = if self.model.loading {
            Label::new(tx.tx("Loading…", &[]))
                .text_size(px(typography.fs_ui))
                .font_family(typography.font_ui)
                .text_color(theme.ink_muted())
        } else {
            Label::new(tx.tx("What should the agent do?", &[]))
                .text_size(px(typography.fs_ui))
                .font_family(typography.font_ui)
                .text_color(theme.ink())
        };

        let options = self.model.config_options();
        // SwarmToggle rides in the agent picker ahead of the provider chip
        // (HomeEditor.tsx:423); the shell has no remote-dev surface yet, so
        // the `!remote` half of that gate is moot.
        let mut chips = vec![self.render_swarm_chip(cx), self.render_provider(cx)];
        for (idx, option) in options.iter().enumerate() {
            if option.category.as_deref() == Some("model") {
                chips.push(self.render_model_chip(cx));
            } else if matches!(option.category.as_deref(), Some("thought_level") | Some("mode")) {
                chips.push(self.render_option_chip(option, idx, cx));
            }
        }
        // The three session pickers (HomeEditor.tsx:417-427: after the
        // config chips, before the meter).
        if self.model.provider().is_some() {
            chips.push(self.render_picker_chip(PickerFamily::Mcp, cx));
            chips.push(self.render_picker_chip(PickerFamily::Skills, cx));
            chips.push(self.render_picker_chip(PickerFamily::Memory, cx));
        }
        if let Some(usage) = self.render_usage(cx) {
            chips.push(usage);
        }

        div()
            .id("home-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .p(px(spacing.three))
            .gap(px(spacing.two))
            .child(heading)
            .child(
                div()
                    .id("home-composer")
                    .rounded(px(IslandsTheme::RADIUS.island))
                    .bg(theme.palette.bg_island)
                    .p(px(spacing.two))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .when_some(self.render_attachments(cx), |el, chips| el.child(chips))
                    .when_some(self.render_image_strip(cx), |el, strip| el.child(strip))
                    .when_some(self.render_image_preview(cx), |el, overlay| el.child(overlay))
                    .child(
                        div()
                            .id("home-textarea-wrap")
                            .on_key_down(cx.listener(|pane, event: &gpui_kit::gpui::KeyDownEvent, _w, cx| {
                                pane.handle_paste(event, cx)
                            }))
                            .on_drop(cx.listener(|pane, paths: &ExternalPaths, _w, cx| pane.handle_drop(paths, cx)))
                            .child(Textarea::new(&self.input)),
                    )
                    .child(
                        div()
                            .id("home-toolbar")
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .children(chips)
                            .child(div().id("home-toolbar-spacer").flex_1())
                            .child(self.render_submit(cx)),
                    ),
            )
            .child(self.render_notes(cx))
            .when_some(self.agent_menu.clone(), |el, menu| {
                let at = self.agent_menu_at;
                el.child(div().id("home-agent-menu").absolute().top(at.y).left(at.x).child(menu))
            })
            .when_some(self.model_menu.clone(), |el, menu| {
                let at = self.model_menu_at;
                el.child(div().id("home-model-menu").absolute().top(at.y).left(at.x).child(menu))
            })
            .when_some(self.picker.clone(), |el, menu| {
                let at = self.picker_at;
                el.child(div().id("home-picker-menu").absolute().top(at.y).left(at.x).child(menu))
            })
            .when_some(self.completion.clone(), |el, menu| {
                let at = self.completion_at;
                el.child(div().id("home-completion-menu").absolute().top(at.y).left(at.x).child(menu))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_agent::{AgentConfigOption, AgentConfigValue, AgentConfigVia, AgentPrompt};
    use std::collections::BTreeMap;

    fn provider(id: &str, installed: bool, config: Vec<AgentConfigOption>) -> AgentProvider {
        AgentProvider {
            id: id.to_owned(),
            name: id.to_owned(),
            command: "agent".to_owned(),
            program: "agent".to_owned(),
            args: Vec::new(),
            additional_args: None,
            default_program: None,
            default_args: Vec::new(),
            login_hint: None,
            command_overridden: false,
            command_editable: false,
            command_read_only_reason: None,
            installed,
            cli_install_command: None,
            can_sign_in: false,
            can_check_cli_update: false,
            base: None,
            can_duplicate: false,
            env: BTreeMap::new(),
            config,
            thought_levels: BTreeMap::new(),
            commands: Vec::new(),
            source: ide_agent::AgentSource::Builtin,
        }
    }

    fn option(id: &str, category: &str, values: &[&str]) -> AgentConfigOption {
        AgentConfigOption {
            id: id.to_owned(),
            name: id.to_owned(),
            description: None,
            category: Some(category.to_owned()),
            current: Some(values[0].to_owned()),
            default_value: Some(values[0].to_owned()),
            values: values
                .iter()
                .map(|v| AgentConfigValue {
                    value: v.to_string(),
                    name: v.to_string(),
                    description: None,
                    cost_category: None,
                    usage_multiplier: None,
                    pricing: None,
                })
                .collect(),
            via: AgentConfigVia::default(),
            boolean: None,
        }
    }

    fn model_with(config: Vec<AgentConfigOption>) -> HomeModel {
        HomeModel {
            providers: vec![provider("test", true, config)],
            provider: Some("test".to_owned()),
            ..HomeModel::default()
        }
    }

    #[test]
    fn provider_falls_back_to_first() {
        let model = HomeModel { providers: vec![provider("a", true, vec![])], provider: None, ..HomeModel::default() };
        assert_eq!(model.provider().map(|p| p.id.as_str()), Some("a"));
        assert!(HomeModel::default().provider().is_none());
    }

    #[test]
    fn can_start_requires_sendable_draft_and_installed_provider() {
        let mut model = model_with(vec![]);
        assert!(!model.can_start());
        model.draft.text = "fix the bug".to_owned();
        assert!(model.can_start());
        model.providers[0].installed = false;
        assert!(!model.can_start());
    }

    #[test]
    fn unavailable_model_blocks_start() {
        let mut model = model_with(vec![option("model", "model", &["m1", "m2"])]);
        model.config = vec![("model".to_owned(), "gone".to_owned())];
        model.draft.text = "hi".to_owned();
        assert!(model.unavailable_model());
        assert!(!model.can_start());
        model.config = vec![("model".to_owned(), "m2".to_owned())];
        assert!(!model.unavailable_model());
        assert!(model.can_start());
    }

    #[test]
    fn create_request_carries_only_offered_choices() {
        let mut model = model_with(vec![
            option("model", "model", &["m1", "m2"]),
            option("effort", "thought_level", &["low", "high"]),
        ]);
        model.draft.text = "do it".to_owned();
        model.config = vec![
            ("model".to_owned(), "m2".to_owned()),
            ("effort".to_owned(), "low".to_owned()),
            ("ghost".to_owned(), "x".to_owned()),
        ];
        let request = model.create_request().unwrap();
        assert_eq!(request.provider, "test");
        assert_eq!(request.isolation, Isolation::Local);
        assert!(matches!(request.prompt, AgentPrompt { text, .. } if text == "do it"));
        let ids: Vec<&str> = request.config.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["model", "effort"]);
        assert!(!request.idle);
        assert!(request.project_root.is_none());
    }

    #[test]
    fn shell_draft_creates_idle_task() {
        let mut model = model_with(vec![]);
        model.draft.text = "! cargo test".to_owned();
        let request = model.create_request().unwrap();
        assert!(request.idle);
    }

    #[test]
    fn create_request_none_when_gated() {
        let mut model = model_with(vec![]);
        assert!(model.create_request().is_none());
        model.starting = true;
        model.draft.text = "hi".to_owned();
        assert!(model.create_request().is_none());
    }

    // store.ts:1408-1411: a swarm rides `draft.swarm` (the chip) or a
    // leading `/swarm`, and availability gates both.
    #[test]
    fn swarm_request_requires_availability() {
        let mut model = model_with(vec![]);
        model.draft.text = "hi".to_owned();
        model.swarm = true;
        assert!(!model.create_request().unwrap().swarm);
        model.swarm_available = true;
        assert!(model.create_request().unwrap().swarm);
    }

    // store.ts:1410 `typedSwarm` + :1412 `sent`: a leading `/swarm` starts
    // one and is stripped from the sent prompt.
    #[test]
    fn typed_swarm_command_strips_from_prompt() {
        let mut model = model_with(vec![]);
        model.swarm_available = true;
        model.draft.text = "/swarm fix it".to_owned();
        let request = model.create_request().unwrap();
        assert!(request.swarm);
        assert!(matches!(request.prompt, AgentPrompt { text, .. } if text == "fix it"));
        // A `/swarm` inside a `!` shell draft does not count (command takes
        // precedence, store.ts:1408 `command === null`).
        model.draft.text = "!/swarm".to_owned();
        let request = model.create_request().unwrap();
        assert!(!request.swarm);
        assert!(request.idle);
    }

    #[test]
    fn model_and_effort_options_found_by_category() {
        let model = model_with(vec![
            option("model", "model", &["m1"]),
            option("effort", "thought_level", &["low"]),
            option("other", "misc", &["x"]),
        ]);
        assert_eq!(model.model_option().map(|o| o.id), Some("model".to_owned()));
        assert_eq!(model.effort_option().map(|o| o.id), Some("effort".to_owned()));
    }

    #[test]
    fn tokens_scale_matches_ts() {
        assert_eq!(tokens(850), "850");
        assert_eq!(tokens(83_100), "83.1k");
        assert_eq!(tokens(100_000), "100k");
        assert_eq!(tokens(1_000_000), "1M");
        assert_eq!(tokens(1_670_000), "1.7M");
    }

    #[test]
    fn usage_label_and_tone() {
        assert_eq!(usage_label(167_000, 1_000_000), ("167k/1M (17%)".to_owned(), 17));
        assert_eq!(usage_label(0, 0), ("0/0 (0%)".to_owned(), 0));
        assert_eq!(meter_tone(17), None);
        assert_eq!(meter_tone(80), Some(MeterTone::Warning));
        assert_eq!(meter_tone(95), Some(MeterTone::Danger));
    }

    #[test]
    fn home_keys_match_ts() {
        assert_eq!(HOME_KIND, "agent-home");
        assert_eq!(HOME_KEY, "agent:new");
    }

    #[test]
    fn provider_options_installed_first_with_details() {
        // providerOptions.ts: installed first with the registry version,
        // missing agents carry their command, both sections present.
        let mut installed = provider("claude", true, vec![]);
        installed.source = ide_agent::AgentSource::Registry { version: "1.2".to_owned(), update: None };
        let mut stale = provider("codex", true, vec![]);
        stale.source = ide_agent::AgentSource::Registry { version: "1.0".to_owned(), update: Some("1.1".to_owned()) };
        let missing = provider("gemini", false, vec![]);
        let model =
            HomeModel { providers: vec![missing.clone(), stale.clone(), installed.clone()], ..HomeModel::default() };
        let (rows, has_missing) = model.provider_options();
        assert!(has_missing);
        // Installed first, array order preserved within the section.
        assert_eq!(rows[0].id, "codex");
        // An update on offer replaces the version (providerOptions.ts:18).
        assert_eq!(rows[0].detail.as_deref(), Some("1.1"));
        assert_eq!(rows[1].id, "claude");
        assert_eq!(rows[1].detail.as_deref(), Some("1.2"));
        assert_eq!(rows[2].id, "gemini");
        assert!(!rows[2].installed);
        assert_eq!(rows[2].detail.as_deref(), Some("agent"));
        assert!(rows[0].installed);
    }

    #[test]
    fn provider_options_without_missing_have_no_section() {
        let model = HomeModel { providers: vec![provider("a", true, vec![])], ..HomeModel::default() };
        let (rows, has_missing) = model.provider_options();
        assert!(!has_missing);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].detail, None);
    }
}
