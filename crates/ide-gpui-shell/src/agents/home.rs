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

use super::composer::{ComposerDraft, can_send, shell_command, to_prompt};
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{AnyElement, Role, prelude::FluentBuilder};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_agent::{AgentConfigChoice, AgentContextUsage, AgentProvider, AgentTask, Isolation, NewAgentTask};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::sync::Arc;

/// `HOME_KIND`, model.ts:10.
pub const HOME_KIND: &str = "agent-home";

/// `HOME_KEY`, model.ts:11.
pub const HOME_KEY: &str = "agent:new";

/// What the pane tells the shell about: a task was created (the shell
/// opens B3's session editor, HomeEditor's `openTask(task.id)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeEvent {
    TaskCreated { id: String },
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
    /// The probe's error line (HomeEditor.tsx:415 `probe?.error`).
    pub probe_error: Option<String>,
    /// The create call's state.
    pub starting: bool,
    pub create_error: Option<String>,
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
        Some(NewAgentTask {
            project_root: None,
            prompt: to_prompt(&self.draft),
            provider: provider.id.clone(),
            config,
            isolation: Isolation::Local,
            base: None,
            worktree_path: None,
            mcp_overrides: Default::default(),
            skill_overrides: Default::default(),
            memory_overrides: None,
            idle: shell_command(&self.draft).is_some(),
            ephemeral: false,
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
        cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.model.draft.text = this.input.read(cx).value().to_string();
                cx.notify();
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
    /// the main thread.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model.loading = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(load_providers(host))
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
                if let Err(e) = result {
                    pane.model.error = Some(e.to_string());
                }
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

    /// The provider chip (HomeEditor.tsx:236-246): the agent's name, or
    /// `Agent` when none renders.
    fn render_provider(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let name = self.model.provider().map(|p| p.name.clone());
        let mut next = div().id("home-provider");
        if let Some(name) = name {
            next = next.child(
                Label::new(name)
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink_secondary()),
            );
        } else {
            next = next.child(
                Label::new(tx.tx("Agent", &[]))
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink_faint()),
            );
        }
        next.into_any_element()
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
        notes.into_any_element()
    }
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
        let mut chips = vec![self.render_provider(cx)];
        for (idx, option) in options.iter().enumerate() {
            if matches!(option.category.as_deref(), Some("model") | Some("thought_level") | Some("mode")) {
                chips.push(self.render_option_chip(option, idx, cx));
            }
        }
        if let Some(usage) = self.render_usage(cx) {
            chips.push(usage);
        }

        div()
            .id("home-pane")
            .track_focus(&self.focus_handle)
            .size_full()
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
                    .child(Textarea::new(&self.input))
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
}
