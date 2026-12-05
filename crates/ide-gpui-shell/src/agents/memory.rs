//! Settings › Agents › Rules & Memory: the `MemoryPage.tsx` port (page id
//! agents.memory, model.ts:30). Two views — Rules & Instructions and
//! Auto-Memory (the header tabs, MemoryPage.tsx:208-222) — over the
//! `agent_memory_*` ops (ops/agent.rs:1786-1961). GPUI-free model; host ops
//! on the host runtime. Registration: `MEMORY_SETTINGS_PAGE` + rhino wires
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
use ide_agent::{
    AgentMemoryCreateTarget, AgentMemoryKind, AgentMemoryMode, AgentMemorySource, AgentMemoryState, AutoMemoryMode,
    CreateAgentMemoryInput, McpScope,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;

/// The Rules & Memory settings page id (TS model.ts:30).
pub const MEMORY_SETTINGS_PAGE: &str = "agents.memory";

/// Row height, the MasterRow (AgentMasterDetail.module.css).
const ROW_HEIGHT: f32 = 30.0;

/// The two header tabs (MainTab, MemoryPage.tsx:60).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum MemoryTab {
    #[default]
    Rules,
    Auto,
}

impl MemoryTab {
    pub fn label(self) -> &'static str {
        // MemoryPage.tsx:214/:221 tab labels.
        match self {
            MemoryTab::Rules => "Rules & Instructions",
            MemoryTab::Auto => "Auto-Memory",
        }
    }
}

/// Entry mode option labels (ENTRY_MODE_OPTIONS, MemoryPage.tsx:62-66).
pub fn memory_mode_label(mode: AgentMemoryMode) -> &'static str {
    match mode {
        AgentMemoryMode::Auto => "Auto",
        AgentMemoryMode::Always => "Always",
        AgentMemoryMode::Off => "Off",
    }
}

/// Auto-memory policy option labels (AUTO_MEMORY_OPTIONS,
/// MemoryPage.tsx:68-73).
pub fn auto_memory_mode_label(mode: AutoMemoryMode) -> &'static str {
    match mode {
        AutoMemoryMode::Inherit => "Inherit",
        AutoMemoryMode::ReadWrite => "Read & Write",
        AutoMemoryMode::ReadOnly => "Read Only",
        AutoMemoryMode::Off => "Off",
    }
}

/// The entry kind pill label (MemoryPage.tsx:347).
pub fn memory_kind_label(kind: AgentMemoryKind) -> &'static str {
    match kind {
        AgentMemoryKind::Instruction => "Instruction",
        AgentMemoryKind::Rule => "Rule",
        AgentMemoryKind::AutoNote => "Auto",
    }
}

/// Group label for a source (MEMORY_SOURCE_GROUPS, memoryModel.ts:53-150).
pub fn memory_source_label(source: AgentMemorySource) -> &'static str {
    match source {
        AgentMemorySource::Workspace => "Workspace",
        AgentMemorySource::ClaudeWorkspace | AgentMemorySource::ClaudeUser | AgentMemorySource::ClaudeAuto => {
            "Claude Code"
        }
        AgentMemorySource::GithubWorkspace | AgentMemorySource::CopilotUser => "GitHub Copilot",
        AgentMemorySource::CodexUser | AgentMemorySource::CodexAuto => "Codex",
        AgentMemorySource::CursorWorkspace => "Cursor",
        AgentMemorySource::GeminiWorkspace | AgentMemorySource::GeminiUser => "Gemini CLI",
        AgentMemorySource::HermesAuto => "Hermes",
    }
}

/// One visible row.
pub struct MemoryRow {
    pub id: String,
    pub title: String,
    pub source: AgentMemorySource,
    pub kind: AgentMemoryKind,
    pub mode: AgentMemoryMode,
    pub workspace_override: bool,
}

/// GPUI-free model: catalog, tab, query, selection, create-form state
/// (MemoryPage's useState + memoryModel.ts helpers).
#[derive(Default)]
pub struct MemoryModel {
    pub catalog: ide_agent::AgentMemoryCatalog,
    pub loading: bool,
    pub error: Option<String>,
    pub tab: MemoryTab,
    pub query: String,
    pub selected: Option<String>,
}

impl MemoryModel {
    pub fn seed(&mut self, catalog: ide_agent::AgentMemoryCatalog) {
        if self.selected.as_deref().is_none_or(|id| !catalog.entries.iter().any(|e| e.entry.id == id)) {
            self.selected = catalog.entries.first().map(|e| e.entry.id.clone());
        }
        self.catalog = catalog;
        self.clamp_selection();
    }

    pub fn seed_error(&mut self, message: String) {
        self.error = Some(message);
    }

    pub fn set_tab(&mut self, tab: MemoryTab) {
        self.tab = tab;
        self.clamp_selection();
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into().to_lowercase();
        self.clamp_selection();
    }

    /// The tab's entries: rules tab holds instructions+rules, auto tab
    /// holds auto notes (MemoryPage.tsx:189-205's tab filter).
    fn tab_entries(&self) -> Vec<&AgentMemoryState> {
        self.catalog
            .entries
            .iter()
            .filter(|e| match self.tab {
                MemoryTab::Rules => e.entry.kind != AgentMemoryKind::AutoNote,
                MemoryTab::Auto => e.entry.kind == AgentMemoryKind::AutoNote,
            })
            .filter(|e| {
                let q = self.query.trim();
                q.is_empty()
                    || e.entry.title.to_lowercase().contains(q)
                    || e.entry.description.to_lowercase().contains(q)
                    || e.entry.path.display().to_string().to_lowercase().contains(q)
            })
            .collect()
    }

    /// The visible rows grouped by source (grouped, MemoryPage.tsx:186-205).
    pub fn groups(&self) -> Vec<(AgentMemorySource, Vec<MemoryRow>)> {
        let entries = self.tab_entries();
        let mut out: Vec<(AgentMemorySource, Vec<MemoryRow>)> = Vec::new();
        for entry in entries {
            let row = MemoryRow {
                id: entry.entry.id.clone(),
                title: entry.entry.title.clone(),
                source: entry.entry.source,
                kind: entry.entry.kind,
                mode: entry.mode,
                workspace_override: entry.origin == ide_agent::AgentMemoryOrigin::Workspace,
            };
            match out.iter_mut().find(|(source, _)| *source == entry.entry.source) {
                Some((_, rows)) => rows.push(row),
                None => out.push((entry.entry.source, vec![row])),
            }
        }
        out
    }

    fn clamp_selection(&mut self) {
        let visible: Vec<String> = self.groups().into_iter().flat_map(|(_, rows)| rows).map(|r| r.id).collect();
        if let Some(selected) = &self.selected
            && visible.contains(selected)
        {
            return;
        }
        self.selected = visible.first().cloned();
    }

    /// The selected entry state (detail pane's subject).
    pub fn selected_state(&self) -> Option<&AgentMemoryState> {
        self.catalog.entries.iter().find(|e| Some(e.entry.id.as_str()) == self.selected.as_deref())
    }

    /// The create-form's `agent_memory_create` input (the Add Rule dialog,
    /// MemoryPage.tsx:685-786), from its fields.
    pub fn create_input(
        scope: McpScope,
        target: AgentMemoryCreateTarget,
        name: &str,
        description: &str,
        paths: &[String],
        content: &str,
    ) -> CreateAgentMemoryInput {
        CreateAgentMemoryInput {
            scope,
            target,
            name: name.trim().to_owned(),
            description: (!description.trim().is_empty()).then(|| description.trim().to_owned()),
            paths: paths.iter().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect(),
            content: content.to_owned(),
        }
    }

    /// Slug for the create form's name (memoryModel createMemory's file
    /// naming): letters, digits and dashes.
    pub fn slugify(name: &str) -> String {
        let mut out = String::new();
        let mut dash = false;
        for ch in name.trim().chars() {
            if ch.is_ascii_alphanumeric() {
                out.push(ch.to_ascii_lowercase());
                dash = false;
            } else if !out.is_empty() && !dash {
                out.push('-');
                dash = true;
            }
        }
        out.trim_matches('-').to_owned()
    }
}

/// What the page asks the shell to do (openAgentSettingsFile +
/// revealInFileManager, MemoryPage.tsx:608/:611).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryPageEvent {
    OpenFile(String),
}

impl EventEmitter<MemoryPageEvent> for MemoryPage {}

pub struct MemoryPage {
    theme: IslandsTheme,
    pub model: MemoryModel,
    /// Add Rule dialog open (MemoryPage.tsx:685).
    pub add_open: bool,
    add_name: Entity<InputState>,
    add_description: Entity<InputState>,
    add_paths: Entity<InputState>,
    add_content: Entity<InputState>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    _load: Option<Task<()>>,
    _op: Option<Task<()>>,
}

/// Convenience constructor; the settings-surface registration is rhino's
/// hunk.
pub fn memory_page(window: &mut Window, cx: &mut App) -> Entity<MemoryPage> {
    cx.new(|cx| MemoryPage::new(window, cx))
}

impl MemoryPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: MemoryModel::default(),
            add_open: false,
            add_name: cx.new(|cx| InputState::new(window, cx)),
            add_description: cx.new(|cx| InputState::new(window, cx)),
            add_paths: cx.new(|cx| InputState::new(window, cx)),
            add_content: cx.new(|cx| InputState::new(window, cx)),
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

    /// `agent_memory_list` (memoryModel.ts list) on the host runtime.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model.loading = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { ide_host::ops::agent::agent_memory_list(&host, WindowRegistry::MAIN).await })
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

    /// Any catalog-returning `agent_memory_*` op on the host runtime; the
    /// result seeds the model (every TS backend resolves to a catalog
    /// refresh).
    fn run_catalog_op<F>(&mut self, cx: &mut Context<Self>, op: F)
    where
        F: std::future::Future<Output = ide_core::IdeResult<ide_agent::AgentMemoryCatalog>> + Send + 'static,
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

    /// `agent_memory_set_mode` (MemoryPage.tsx:518's Select).
    pub fn set_mode(&mut self, id: &str, scope: McpScope, mode: AgentMemoryMode, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let id = id.to_owned();
        self.run_catalog_op(cx, async move {
            ide_host::ops::agent::agent_memory_set_mode(&host, WindowRegistry::MAIN, id, scope, mode, Vec::new()).await
        });
    }

    /// Cycles the selected entry's mode Auto -> Always -> Off -> Auto
    /// (ENTRY_MODE_OPTIONS order, MemoryPage.tsx:62-66).
    pub fn cycle_selected_mode(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.model.selected_state().cloned() else { return };
        let next = match state.mode {
            AgentMemoryMode::Auto => AgentMemoryMode::Always,
            AgentMemoryMode::Always => AgentMemoryMode::Off,
            AgentMemoryMode::Off => AgentMemoryMode::Auto,
        };
        self.set_mode(&state.entry.id, McpScope::User, next, cx);
    }

    /// `agent_memory_set_auto`: the cross-session policy Select
    /// (MemoryPage.tsx:243-246), global (no provider).
    pub fn set_auto_mode(&mut self, mode: AutoMemoryMode, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        self.run_catalog_op(cx, async move {
            ide_host::ops::agent::agent_memory_set_auto(&host, WindowRegistry::MAIN, McpScope::User, None, mode).await
        });
    }

    /// Cycles the global auto-memory policy in AUTO_MEMORY_OPTIONS order
    /// (MemoryPage.tsx:68-73).
    pub fn cycle_auto_mode(&mut self, cx: &mut Context<Self>) {
        let next = match self.model.catalog.auto_memory {
            AutoMemoryMode::Inherit => AutoMemoryMode::ReadWrite,
            AutoMemoryMode::ReadWrite => AutoMemoryMode::ReadOnly,
            AutoMemoryMode::ReadOnly => AutoMemoryMode::Off,
            AutoMemoryMode::Off => AutoMemoryMode::Inherit,
        };
        self.set_auto_mode(next, cx);
    }

    /// `agent_memory_reset_provider` for one provider (the provider row's
    /// Reset, MemoryPage.tsx:266).
    pub fn reset_provider(&mut self, provider: &str, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let provider = provider.to_owned();
        self.run_catalog_op(cx, async move {
            ide_host::ops::agent::agent_memory_reset_provider(&host, WindowRegistry::MAIN, provider).await
        });
    }

    /// The Add form's Create: `agent_memory_create` (MemoryPage.tsx:685-786),
    /// a Claude Rule in User scope by default (the dialog's Format default).
    pub fn create_added(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let name = self.add_name.read(cx).value().to_string();
        let description = self.add_description.read(cx).value().to_string();
        let paths = self.add_paths.read(cx).value().split(',').map(str::to_owned).collect::<Vec<_>>();
        let content = self.add_content.read(cx).value().to_string();
        let input = MemoryModel::create_input(
            McpScope::User,
            AgentMemoryCreateTarget::ClaudeRule,
            &name,
            &description,
            &paths,
            &content,
        );
        self.add_open = false;
        self.run_catalog_op(cx, async move {
            ide_host::ops::agent::agent_memory_create(&host, WindowRegistry::MAIN, input).await
        });
    }

    /// `agent_memory_promote` (Promote to AGENTS.md…, MemoryPage.tsx:618):
    /// auto notes move into AGENTS.md and the source is removed.
    pub fn promote_selected(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.model.selected_state().cloned() else { return };
        let host = ipc::host(cx);
        let input = ide_agent::PromoteAgentMemoryInput {
            source_id: state.entry.id.clone(),
            heading: None,
            remove_source: true,
        };
        self.run_catalog_op(cx, async move {
            ide_host::ops::agent::agent_memory_promote(&host, WindowRegistry::MAIN, input).await
        });
    }

    /// `agent_memory_delete` (Delete, MemoryPage.tsx:623).
    pub fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.model.selected_state().cloned() else { return };
        let host = ipc::host(cx);
        let id = state.entry.id.clone();
        self.run_catalog_op(cx, async move {
            ide_host::ops::agent::agent_memory_delete(&host, WindowRegistry::MAIN, id).await
        });
    }

    fn render_row(&self, row: &MemoryRow, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let selected = self.model.selected.as_deref() == Some(row.id.as_str());
        let id = row.id.clone();
        let off = row.mode == AgentMemoryMode::Off;
        div()
            .id(("memory-row", idx))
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
                    .child(Label::new(row.title.clone()).text_size(px(typography.fs_ui)).text_color(if off {
                        theme.ink_faint()
                    } else {
                        theme.palette.fg_strong
                    }))
                    .child(
                        Label::new(row.source_path_subtitle(row_source_path))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            )
            .child(
                Label::new(tx.tx(memory_kind_label(row.kind), &[]))
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_muted()),
            )
            .when(row.workspace_override, |el| {
                el.child(
                    Label::new(tx.tx("Project override", &[]))
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.accent()),
                )
            })
            .child(
                Label::new(tx.tx(memory_mode_label(row.mode), &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            )
            .into_any_element()
    }

    /// The detail pane (MemoryDetail, MemoryPage.tsx:475-626, read-only
    /// labels + actions).
    fn render_detail(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut detail =
            div().id("memory-detail").flex_1().min_w_0().p(px(spacing.two)).flex().flex_col().gap(px(spacing.one));
        if let Some(state) = self.model.selected_state() {
            let entry = &state.entry;
            detail = detail
                .child(
                    Label::new(entry.title.clone()).text_size(px(typography.fs_ui)).text_color(theme.palette.fg_strong),
                )
                .child(
                    Label::new(format!("{}: {}", tx.tx("Kind", &[]), tx.tx(memory_kind_label(entry.kind), &[])))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
                .child(
                    Label::new(format!("{}: {}", tx.tx("Location", &[]), entry.path.display()))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .child(
                    Label::new(format!("{}: {}", tx.tx("Editing scope", &[]), tx.tx("Global", &[])))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            if !entry.paths.is_empty() {
                detail = detail.child(
                    Label::new(format!("{}: {}", tx.tx("Applies to", &[]), entry.paths.join(", ")))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            }
            if state.origin == ide_agent::AgentMemoryOrigin::Trust {
                // The trust callout, MemoryPage.tsx:528.
                detail = detail.child(
                    Label::new(tx.tx(
                        "Untrusted workspace: trust this project before changing workspace instruction modes.",
                        &[],
                    ))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger()),
                );
            }
            // Actions, MemoryPage.tsx:606-624.
            detail = detail.child(
                div()
                    .id("memory-detail-actions")
                    .flex()
                    .gap(px(spacing.one))
                    .child(
                        Button::new("memory-mode")
                            .label(tx.tx(memory_mode_label(state.mode), &[]))
                            .small()
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.cycle_selected_mode(cx))),
                    )
                    .child(Button::new("memory-open").label(tx.tx("Open in Editor", &[])).small().primary().on_click(
                        cx.listener(move |page, _: &ClickEvent, _, cx| {
                            let path = page.model.selected_state().map(|s| s.entry.path.display().to_string());
                            if let Some(path) = path {
                                cx.emit(MemoryPageEvent::OpenFile(path));
                            }
                        }),
                    ))
                    .when(entry.kind == AgentMemoryKind::AutoNote, |el| {
                        el.child(
                            Button::new("memory-promote")
                                .label(tx.tx("Promote to AGENTS.md…", &[]))
                                .small()
                                .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.promote_selected(cx))),
                        )
                    })
                    .child(
                        Button::new("memory-delete")
                            .label(tx.tx("Delete", &[]))
                            .small()
                            .danger()
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.delete_selected(cx))),
                    ),
            );
        } else {
            // Empty detail, MemoryPage.tsx:410-415.
            detail = detail
                .child(
                    Label::new(tx.tx(
                        if self.model.tab == MemoryTab::Rules {
                            "No rule or instruction selected"
                        } else {
                            "No auto-memory note selected"
                        },
                        &[],
                    ))
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.palette.fg_strong),
                )
                .child(Button::new("memory-add-empty").label(tx.tx("Add Rule…", &[])).small().primary().on_click(
                    cx.listener(|page, _: &ClickEvent, _, cx| {
                        page.add_open = true;
                        cx.notify();
                    }),
                ));
        }
        detail.into_any_element()
    }

    /// The Add Rule inline form (the dialog's fields, MemoryPage.tsx:
    /// 700-786, reduced: name/description/paths/content).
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
            .id("memory-add")
            .w(px(380.0))
            .p(px(spacing.two))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .bg(theme.palette.bg_dialog)
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .child(
                Label::new(tx.tx("Add Rule or Instruction", &[]))
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(field(tx.tx("Name", &[]), &self.add_name))
            .child(field(tx.tx("Description", &[]), &self.add_description))
            .child(field(tx.tx("Paths", &[]), &self.add_paths))
            .child(field(tx.tx("Content", &[]), &self.add_content))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(spacing.one))
                    .child(Button::new("memory-add-cancel").label(tx.tx("Cancel", &[])).small().on_click(cx.listener(
                        |page, _: &ClickEvent, _, cx| {
                            page.add_open = false;
                            cx.notify();
                        },
                    )))
                    .child(
                        Button::new("memory-add-create")
                            .label(tx.tx("Create", &[]))
                            .small()
                            .primary()
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.create_added(cx))),
                    ),
            )
            .into_any_element()
    }
}

/// Row subtitle helper: the group path hint is dropped (paths live in
/// MEMORY_SOURCE_GROUPS), the source label carries it.
fn row_source_path() -> &'static str {
    ""
}

impl MemoryRow {
    fn source_path_subtitle(&self, _hint: fn() -> &'static str) -> String {
        memory_source_label(self.source).to_owned()
    }
}

impl Render for MemoryPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let groups = self.model.groups();

        let body: AnyElement = if self.model.loading {
            div()
                .flex_1()
                .p(px(spacing.two))
                .child(Label::new(tx.tx("Loading…", &[])).text_size(px(typography.fs_ui)).text_color(theme.ink_muted()))
                .into_any_element()
        } else if groups.is_empty() {
            div()
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(
                        // Raw <T> strings, MemoryPage.tsx:326/:328.
                        match self.model.tab {
                            MemoryTab::Rules => "No instruction files or rules found.".to_owned(),
                            MemoryTab::Auto => "No cross-session auto-memories recorded yet.".to_owned(),
                        },
                    )
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
                )
                .into_any_element()
        } else {
            let mut children: Vec<AnyElement> = Vec::new();
            for (source, rows) in &groups {
                children.push(
                    div()
                        .id(gpui_kit::gpui::SharedString::from(format!("memory-group-{:?}", source)))
                        .h(px(24.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(spacing.half))
                        .px(px(spacing.two))
                        .child(
                            Label::new(tx.tx(memory_source_label(*source), &[]))
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        )
                        .child(
                            Label::new(rows.len().to_string())
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                        .into_any_element(),
                );
                for row in rows {
                    children.push(self.render_row(row, children.len(), cx));
                }
            }
            div()
                .id("memory-list")
                .track_scroll(&self.scroll)
                .flex_1()
                .min_w_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(children)
                .into_any_element()
        };

        // Auto-memory policy strip, only on the Auto tab
        // (MemoryPage.tsx:230-270).
        let auto_strip = (self.model.tab == MemoryTab::Auto).then(|| {
            let mut strip =
                div().id("memory-auto").p(px(spacing.one)).flex().items_center().gap(px(spacing.one)).child(
                    Label::new(tx.tx("Cross-Session Auto-Memory", &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                );
            for status in &self.model.catalog.providers {
                let provider = status.provider.clone();
                strip = strip
                    .child(
                        Label::new(format!(
                            "{} · {} ({} notes)",
                            status.label,
                            tx.tx(auto_memory_mode_label(status.mode), &[]),
                            status.note_count
                        ))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Button::new(gpui_kit::gpui::SharedString::from(format!("memory-reset-{}", status.provider)))
                            .label(tx.tx("Reset", &[]))
                            .xsmall()
                            .compact()
                            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                                page.reset_provider(&provider.clone(), cx)
                            })),
                    );
            }
            strip
        });

        let toolbar = div()
            .id("memory-toolbar")
            .p(px(spacing.one))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .child(Button::new("memory-tab").label(tx.tx(self.model.tab.label(), &[])).small().on_click(cx.listener(
                |page, _: &ClickEvent, _, cx| {
                    page.model.set_tab(match page.model.tab {
                        MemoryTab::Rules => MemoryTab::Auto,
                        MemoryTab::Auto => MemoryTab::Rules,
                    });
                    cx.notify();
                },
            )))
            .child(
                Button::new("memory-auto-mode")
                    .label(tx.tx(auto_memory_mode_label(self.model.catalog.auto_memory), &[]))
                    .small()
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.cycle_auto_mode(cx))),
            )
            .child(
                Button::new("memory-add")
                    .icon(IconName::Plus)
                    .accessibility_label(tx.tx("Add Rule or Instruction…", &[]))
                    .tooltip(tx.tx("Add Rule or Instruction…", &[]))
                    .xsmall()
                    .compact()
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                        page.add_open = true;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("memory-refresh")
                    .icon(IconName::RefreshCw)
                    .accessibility_label(tx.tx("Rescan", &[]))
                    .tooltip(tx.tx("Rescan", &[]))
                    .xsmall()
                    .compact()
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.fetch(cx))),
            );

        div()
            .id("memory-page")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .children(auto_strip)
            .when_some(self.model.error.clone(), |el, err| {
                el.child(
                    Label::new(err).id("memory-error").text_size(px(typography.fs_small)).text_color(theme.danger()),
                )
            })
            .child(
                div()
                    .id("memory-split")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("memory-list-wrap")
                            .relative()
                            .w(px(320.0))
                            .h_full()
                            .border_r_1()
                            .border_color(theme.hairline())
                            .child(body)
                            .child(
                                div().id("memory-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                                    Scrollbar::vertical(&self.scroll)
                                        .id("memory-scrollbar-thumb")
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
                    // The footer note, MemoryPage.tsx:283.
                    .child(
                        Label::new(
                            tx.tx("Mode changes apply immediately without modifying tracked repository files.", &[]),
                        )
                        .id("memory-footer")
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint()),
                    )
                    .when(self.add_open, |el| el.child(self.render_add(cx))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_agent::{AgentMemoryEntry, AgentMemoryOrigin, AgentMemoryState};

    fn entry(id: &str, title: &str, kind: AgentMemoryKind, source: AgentMemorySource) -> AgentMemoryState {
        AgentMemoryState {
            entry: AgentMemoryEntry {
                id: id.to_owned(),
                title: title.to_owned(),
                description: String::new(),
                kind,
                source,
                also_in: Vec::new(),
                path: Default::default(),
                paths: Vec::new(),
                category: None,
                approx_tokens: 100,
                line_count: 10,
                byte_len: 400,
                modified_ms: None,
                writable: true,
                valid: true,
                warnings: Vec::new(),
                plugin_id: None,
                plugin_name: None,
            },
            mode: AgentMemoryMode::Auto,
            agents: Vec::new(),
            origin: AgentMemoryOrigin::None,
        }
    }

    fn catalog(entries: Vec<AgentMemoryState>) -> ide_agent::AgentMemoryCatalog {
        ide_agent::AgentMemoryCatalog {
            entries,
            providers: Vec::new(),
            auto_memory: AutoMemoryMode::Inherit,
            auto_memory_origin: ide_agent::AgentMemoryOrigin::None,
        }
    }

    #[test]
    fn tabs_split_entries() {
        let mut model = MemoryModel::default();
        model.seed(catalog(vec![
            entry("a", "AGENTS.md", AgentMemoryKind::Instruction, AgentMemorySource::Workspace),
            entry("b", "note", AgentMemoryKind::AutoNote, AgentMemorySource::ClaudeAuto),
        ]));
        assert_eq!(model.groups().iter().map(|(_, r)| r.len()).sum::<usize>(), 1, "rules tab: instructions only");
        assert_eq!(model.groups()[0].1[0].id, "a");
        model.set_tab(MemoryTab::Auto);
        assert_eq!(model.groups().iter().map(|(_, r)| r.len()).sum::<usize>(), 1);
        assert_eq!(model.groups()[0].1[0].id, "b");
    }

    #[test]
    fn grouping_by_source_preserves_order() {
        let mut model = MemoryModel::default();
        model.seed(catalog(vec![
            entry("a", "one", AgentMemoryKind::Instruction, AgentMemorySource::ClaudeWorkspace),
            entry("b", "two", AgentMemoryKind::Instruction, AgentMemorySource::ClaudeWorkspace),
            entry("c", "three", AgentMemoryKind::Instruction, AgentMemorySource::Workspace),
        ]));
        let groups = model.groups();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, AgentMemorySource::ClaudeWorkspace);
        assert_eq!(groups[0].1.len(), 2);
        assert_eq!(groups[1].0, AgentMemorySource::Workspace);
    }

    #[test]
    fn query_filters_entries() {
        let mut model = MemoryModel::default();
        model.seed(catalog(vec![
            entry("a", "Conventions", AgentMemoryKind::Instruction, AgentMemorySource::Workspace),
            entry("b", "Style", AgentMemoryKind::Instruction, AgentMemorySource::Workspace),
        ]));
        model.set_query("conv");
        let groups = model.groups();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].1[0].title, "Conventions");
    }

    #[test]
    fn selection_clamps_to_tab() {
        let mut model = MemoryModel::default();
        model.seed(catalog(vec![
            entry("a", "AGENTS.md", AgentMemoryKind::Instruction, AgentMemorySource::Workspace),
            entry("b", "note", AgentMemoryKind::AutoNote, AgentMemorySource::ClaudeAuto),
        ]));
        model.selected = Some("a".into());
        model.set_tab(MemoryTab::Auto);
        assert_eq!(model.selected.as_deref(), Some("b"), "clamped to the auto tab's first row");
    }

    #[test]
    fn create_input_round_trip() {
        let input = MemoryModel::create_input(
            McpScope::User,
            AgentMemoryCreateTarget::ClaudeRule,
            " No Spaces ",
            "  desc  ",
            &["src/**".into(), " ".into()],
            "body",
        );
        assert_eq!(input.name, "No Spaces");
        assert_eq!(input.description.as_deref(), Some("desc"));
        assert_eq!(input.paths, vec!["src/**".to_owned()]);
        assert_eq!(input.content, "body");

        let bare = MemoryModel::create_input(McpScope::User, AgentMemoryCreateTarget::AgentsMd, "x", "", &[], "");
        assert!(bare.description.is_none());
    }

    #[test]
    fn slugify_ts_shape() {
        assert_eq!(MemoryModel::slugify("My Cool Rule!"), "my-cool-rule");
        assert_eq!(MemoryModel::slugify("  --spaces--  "), "spaces");
        assert_eq!(MemoryModel::slugify(""), "");
        assert_eq!(MemoryModel::slugify("UPPER"), "upper");
    }

    #[test]
    fn mode_labels_ts_exact() {
        assert_eq!(memory_mode_label(AgentMemoryMode::Auto), "Auto");
        assert_eq!(memory_mode_label(AgentMemoryMode::Always), "Always");
        assert_eq!(memory_mode_label(AgentMemoryMode::Off), "Off");
        assert_eq!(auto_memory_mode_label(AutoMemoryMode::Inherit), "Inherit");
        assert_eq!(auto_memory_mode_label(AutoMemoryMode::ReadWrite), "Read & Write");
        assert_eq!(auto_memory_mode_label(AutoMemoryMode::ReadOnly), "Read Only");
        assert_eq!(memory_kind_label(AgentMemoryKind::AutoNote), "Auto");
        assert_eq!(memory_kind_label(AgentMemoryKind::Rule), "Rule");
        assert_eq!(memory_source_label(AgentMemorySource::CodexAuto), "Codex");
    }
}
