//! Settings › Agents › Swarm (BL65): the Swarm machines page, ported from
//! SwarmSettingsPage.tsx (the page block :30-99, localFallback :101-103,
//! MachineRow :105-205, MemberModel :207-227; registered as TS
//! settingsPages.ts:35-43's SWARM_PAGE, order 467 after Rules & Memory,
//! title "Swarm"). React reference for the row chrome: Form.tsx
//! (Section :48, Row :99) and the machine settings model of
//! ide-core settings.rs (`machineSettings`, SwarmSettingsPage.tsx:24-28).
//!
//! The page writes the user-scope `agents.swarm.machines` and
//! `agents.swarm.memberModels` keys through `settings_set` (the
//! commit_scopes_page shape in settings/mod.rs) and reads the live
//! machines and their agents through the BL57 ops (ide-host ops/agent.rs:
//! `agent_swarm_machines` :3025, `agent_swarm_machine_agents` :3031) and
//! `agent_providers` :105 on `ipc::host(cx).runtime`.

use crate::theme::IslandsTheme;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{AnyElement, prelude::FluentBuilder};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Task, Window, div, px,
};
use ide_agent::AgentProvider;
use ide_agent::swarm::SwarmMachineInfo;
use ide_core::settings::{SWARM_LOCAL_MACHINE, SwarmMachineSettings};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::collections::BTreeMap;
use std::sync::Arc;

/// `LOCAL`, SwarmSettingsPage.tsx:18.
const LOCAL: &str = SWARM_LOCAL_MACHINE;

/// `DEFAULT_PARALLEL`, SwarmSettingsPage.tsx:19.
const DEFAULT_PARALLEL: u32 = 4;

/// The machine page's settings write, one key at a time (the page's
/// `setMachines`/`setModels` writes ride the same `settings_set`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwarmPageEvent {
    /// `setMachines` (SwarmSettingsPage.tsx:31): the `agents.swarm.machines`
    /// object, serialized.
    SetMachines(String),
    /// `setModels` (:32): the `agents.swarm.memberModels` object.
    SetMemberModels(String),
    /// The hint's PageLink (SwarmSettingsPage.tsx:75-77) to
    /// tools.sshConfigurations.
    OpenSshConfigurations,
}

impl EventEmitter<SwarmPageEvent> for SwarmPage {}

/// The page's live data: the host's machine list (null while loading,
/// the list section renders nothing yet, :60) and the agent providers
/// (:34, the Member Models rows come from the installed ones :49).
#[derive(Clone, Debug, Default)]
struct SwarmPageModel {
    machines: Option<Vec<SwarmMachineInfo>>,
    providers: Vec<AgentProvider>,
    /// Per machine: the SSH-checked agent ids (MachineRow's `checked`,
    /// :119), the in-flight check (:121) and its error (:122).
    checked: BTreeMap<String, Vec<String>>,
    checking: BTreeMap<String, bool>,
    errors: BTreeMap<String, String>,
    error: Option<String>,
}

impl SwarmPageModel {
    /// `machineSettings`, SwarmSettingsPage.tsx:24-28: what a machine not
    /// set yet uses.
    fn machine_settings(all: &BTreeMap<String, SwarmMachineSettings>, id: &str) -> SwarmMachineSettings {
        all.get(id).cloned().unwrap_or_else(|| SwarmMachineSettings {
            enabled: id == LOCAL,
            parallel: DEFAULT_PARALLEL,
            excluded_agents: Vec::new(),
            remote_repo_path: None,
        })
    }
}

/// The page entity: reads the machines and providers, the settings rides
/// the window's settings snapshot through `settings_updated`.
pub struct SwarmPage {
    theme: IslandsTheme,
    settings: BTreeMap<String, SwarmMachineSettings>,
    member_models: BTreeMap<String, String>,
    model: SwarmPageModel,
    /// The provider model Select menus (one open at a time), its anchor.
    model_menu: Option<Entity<PopupMenu>>,
    model_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    focus_handle: FocusHandle,
    _load: Option<Task<()>>,
    _check: Option<Task<()>>,
}

/// Convenience constructor, the memory_page shape.
pub fn swarm_page(window: &mut Window, cx: &mut App) -> Entity<SwarmPage> {
    cx.new(|cx| SwarmPage::new(window, cx))
}

impl SwarmPage {
    pub(crate) fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            settings: BTreeMap::new(),
            member_models: BTreeMap::new(),
            model: SwarmPageModel::default(),
            model_menu: None,
            model_menu_at: gpui_kit::Point { x: px(0.0), y: px(0.0) },
            focus_handle: cx.focus_handle(),
            _load: None,
            _check: None,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|page, cx| {
            page.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        pane
    }

    /// `settings_updated`: the window folded a settings write.
    pub fn settings_updated(&mut self, settings: &ide_core::settings::Settings) {
        self.settings = settings.agents.swarm.machines.clone();
        self.member_models = settings.agents.swarm.member_models.clone();
    }

    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(load_machines(host.clone()))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            let providers = runtime
                .spawn(load_providers(host))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |page, cx| {
                match result {
                    Ok(machines) => page.model.machines = Some(machines),
                    Err(e) => page.model.error = Some(e.to_string()),
                }
                // agentProviders' failure keeps the models section empty
                // (the TS .catch(() => undefined), :40-41).
                if let Ok(providers) = providers {
                    page.model.providers = providers;
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `check`, MachineRow :123-130: `swarmMachineAgents` over SSH for a
    /// machine not local.
    fn check_agents(&mut self, machine: String, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let target = machine.clone();
        self.model.checking.insert(machine.clone(), true);
        self.model.errors.remove(&machine);
        cx.notify();
        self._check = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(load_machine_agents(host, target.clone()))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |page, cx| {
                page.model.checking.remove(&target);
                match result {
                    Ok(ids) => {
                        page.model.checked.insert(target.clone(), ids);
                    }
                    Err(e) => {
                        page.model.errors.insert(target.clone(), e.to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `update`, SwarmSettingsPage.tsx:47-48: one machine's patch into the
    /// `agents.swarm.machines` map.
    fn update_machine(&mut self, id: &str, patch: SwarmMachineSettings, cx: &mut Context<Self>) {
        let mut all = self.settings.clone();
        all.insert(id.to_owned(), patch);
        let raw = serde_json::to_string(&all).unwrap_or_default();
        cx.emit(SwarmPageEvent::SetMachines(raw));
    }

    /// `setModels`, :87-93: one provider's member model.
    fn set_member_model(&mut self, provider: String, value: String, cx: &mut Context<Self>) {
        let mut all = self.member_models.clone();
        if value.is_empty() {
            all.remove(&provider);
        } else {
            all.insert(provider, value);
        }
        let raw = serde_json::to_string(&all).unwrap_or_default();
        cx.emit(SwarmPageEvent::SetMemberModels(raw));
    }

    /// `localFallback`, SwarmSettingsPage.tsx:101-103: this computer when
    /// the op lists nothing (the TS list stays live; the fallback covers
    /// the empty host state).
    fn local_fallback() -> SwarmMachineInfo {
        SwarmMachineInfo {
            id: LOCAL.to_owned(),
            label: "This Computer".to_owned(),
            handle: "this-computer".to_owned(),
            enabled: true,
            parallel: 4,
            working: 0,
        }
    }

    /// The page lead (:52-57), Machines section (:59-80) and Member
    /// Models section (:81-95).
    fn render_body(&self, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let machines =
            self.model.machines.clone().map(|list| if list.is_empty() { vec![Self::local_fallback()] } else { list });
        let installed: Vec<&AgentProvider> = self.model.providers.iter().filter(|p| p.installed).collect();
        div()
            .id("swarm-settings-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(
                Label::new(tx.tx(
                    "Where a swarm's members run and which agents they can be. How many members a task needs and who reviews is up to the coordinator: say it in your request.",
                    &[],
                ))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_muted()),
            )
            .child(
                Label::new(tx.tx("Machines", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            .when_some(machines, |el, list| {
                el.children(list.iter().map(|m| self.render_machine_row(m, &installed, cx)))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(spacing.two))
                    .child(
                        Label::new(tx.tx("Other machines are the hosts of", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        // PageLink (SwarmSettingsPage.tsx:75-77): the accent
                        // label opens Tools › SSH Configurations.
                        div()
                            .id("swarm-ssh-configurations-link")
                            .role(gpui_kit::gpui::accesskit::Role::Button)
                            .aria_label(tx.tx("SSH Configurations", &[]))
                            .cursor_pointer()
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(SwarmPageEvent::OpenSshConfigurations);
                            }))
                            .child(
                                Label::new(tx.tx("SSH Configurations", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.accent()),
                            ),
                    )
                    .child(
                        Label::new(tx.tx(". A member there works in a copy of its branch; its commits come back here.", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            )
            .child(
                // The empty Section stays (SwarmSettingsPage.tsx:81-95).
                Label::new(tx.tx("Member Models", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            .children(installed.iter().map(|p| self.render_member_model(p, cx)))
            .into_any_element()
    }

    /// `MachineRow`, SwarmSettingsPage.tsx:105-205: the enabled checkbox
    /// (:141-150), the working count (:152-154), the members-at-once
    /// stepper (:158-166), the agents checklist (:167-198) and the
    /// error line (:200). The NumberInput rides a stepper row of
    /// buttons (no kit NumberInput yet).
    fn render_machine_row(
        &self,
        machine: &SwarmMachineInfo,
        _installed: &[&AgentProvider],
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let local = machine.id == LOCAL;
        let settings = SwarmPageModel::machine_settings(&self.settings, &machine.id);
        let checked = self.model.checked.get(&machine.id).cloned();
        let checking = self.model.checking.get(&machine.id).copied().unwrap_or(false);
        let error = self.model.errors.get(&machine.id).cloned();
        // :120: local rows list the installed providers directly; other
        // machines only after a check.
        let found: Option<Vec<String>> =
            if local { Some(self.model.providers.iter().map(|p| p.id.clone()).collect()) } else { checked };
        let agents: Vec<&AgentProvider> =
            self.model.providers.iter().filter(|p| found.as_ref().is_some_and(|f| f.contains(&p.id))).collect();
        let machine_id = machine.id.clone();
        let machine_label = machine.label.clone();
        let machine_handle = format!("@{}", machine.handle);
        let working = machine.working;
        let machine_id_parallel = machine.id.clone();
        let machine_id_parallel_minus = machine_id_parallel.clone();
        let machine_id_check = machine.id.clone();
        let machine_id_check_first = machine_id_check.clone();
        let mut body = div().id(gpui_kit::gpui::SharedString::from(format!("swarm-machine-{}", machine.id)));
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .child(
                    Checkbox::new(gpui_kit::gpui::SharedString::from(format!("swarm-machine-enabled-{}", machine.id)))
                        .checked(settings.enabled)
                        .accessibility_label(if local {
                            tx.tx("This Computer", &[]).to_string()
                        } else {
                            machine_label.clone()
                        })
                        .on_click(cx.listener(move |page, enabled: &bool, _, cx| {
                            let mut next = SwarmPageModel::machine_settings(&page.settings, &machine_id);
                            next.enabled = *enabled;
                            page.update_machine(&machine_id, next, cx);
                        })),
                )
                .child(
                    Label::new(if local { tx.tx("This Computer", &[]) } else { machine_label.clone() })
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .child(
                    Label::new(machine_handle)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .when(working > 0, |el| {
                    el.child(
                        div().flex_1().child(
                            Label::new(tx.tx("{count} working", &[("count", &working.to_string())]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        ),
                    )
                }),
        );
        if settings.enabled {
            body = body
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .py(px(spacing.half))
                        .pl(px(spacing.three))
                        .child(
                            Label::new(tx.tx("Members at once", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                        .child(
                            Button::new(gpui_kit::gpui::SharedString::from(format!(
                                "swarm-machine-parallel-minus-{}",
                                machine_id_parallel
                            )))
                            .label("-")
                            .xsmall()
                            .ghost()
                            .disabled(settings.parallel <= 1)
                            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                                let mut next =
                                    SwarmPageModel::machine_settings(&page.settings, &machine_id_parallel_minus);
                                next.parallel = next.parallel.saturating_sub(1).max(1);
                                page.update_machine(&machine_id_parallel_minus, next, cx);
                            })),
                        )
                        .child(
                            Label::new(settings.parallel.to_string())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink()),
                        )
                        .child(
                            Button::new(gpui_kit::gpui::SharedString::from(format!(
                                "swarm-machine-parallel-plus-{}",
                                machine_id_parallel
                            )))
                            .label("+")
                            .xsmall()
                            .ghost()
                            .disabled(settings.parallel >= 32)
                            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                                let mut next = SwarmPageModel::machine_settings(&page.settings, &machine_id_parallel);
                                next.parallel = (next.parallel + 1).min(32);
                                page.update_machine(&machine_id_parallel, next, cx);
                            })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(spacing.half))
                        .pl(px(spacing.three))
                        .child(
                            Label::new(tx.tx("Agents", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                        .when(found.is_none() && !checking, |el| {
                            // :171-175 Check Agents.
                            el.child(
                                Button::new(gpui_kit::gpui::SharedString::from(format!(
                                    "swarm-machine-check-{}",
                                    machine_id_check
                                )))
                                .label(tx.tx("Check Agents", &[]))
                                .small()
                                .on_click(cx.listener(
                                    move |page, _: &ClickEvent, _, cx| {
                                        page.check_agents(machine_id_check_first.clone(), cx);
                                    },
                                )),
                            )
                        })
                        .when(found.is_some() && !checking && !local, |el| {
                            // :194-198 Check Again: the remote row's
                            // re-check button.
                            el.child(
                                Button::new(gpui_kit::gpui::SharedString::from(format!(
                                    "swarm-machine-check-again-{}",
                                    machine_id_check
                                )))
                                .label(tx.tx("Check Again", &[]))
                                .small()
                                .ghost()
                                .on_click(cx.listener(
                                    move |page, _: &ClickEvent, _, cx| {
                                        page.check_agents(machine_id_check.clone(), cx);
                                    },
                                )),
                            )
                        })
                        .when(checking, |el| {
                            el.child(
                                Label::new(tx.tx("Checking…", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                        })
                        .when(found.is_some() && agents.is_empty(), |el| {
                            el.child(
                                Label::new(tx.tx("No agent found", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                        })
                        .children(agents.iter().map(|p| {
                            let machine_id_agent = machine.id.clone();
                            let agent_id = p.id.clone();
                            let allowed = !settings.excluded_agents.contains(&p.id);
                            div()
                                .flex()
                                .items_center()
                                .gap(px(spacing.one))
                                .child(
                                    Checkbox::new(gpui_kit::gpui::SharedString::from(format!(
                                        "swarm-machine-agent-{}-{}",
                                        machine.id, p.id
                                    )))
                                    .checked(allowed)
                                    .accessibility_label(p.name.clone())
                                    .on_click(cx.listener(
                                        move |page, allow: &bool, _, cx| {
                                            // `toggleAgent`, :132-137.
                                            let mut next =
                                                SwarmPageModel::machine_settings(&page.settings, &machine_id_agent);
                                            next.excluded_agents.retain(|a| a != &agent_id);
                                            if !*allow {
                                                next.excluded_agents.push(agent_id.clone());
                                            }
                                            page.update_machine(&machine_id_agent, next, cx);
                                        },
                                    )),
                                )
                                .child(
                                    Label::new(p.name.clone())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary()),
                                )
                                .into_any_element()
                        })),
                )
                .when_some(error, |el, e| {
                    el.child(
                        Label::new(e)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    )
                });
        }
        body.into_any_element()
    }

    /// `MemberModel`, SwarmSettingsPage.tsx:207-227: the provider's model
    /// Select; the option list is the provider's model config values plus
    /// the "Coordinator's or Agent's Default" first option (:218). The
    /// kit has no inline Select on a row, so the value chip opens a
    /// PopupMenu (the pickers.rs popup shape).
    fn render_member_model(&self, provider: &AgentProvider, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let value = self.member_models.get(&provider.id).cloned().unwrap_or_default();
        let provider_id = provider.id.clone();
        let models = provider.config.iter().find(|o| o.category.as_deref() == Some("model"));
        let shown = if value.is_empty() {
            tx.tx("Coordinator's or Agent's Default", &[])
        } else {
            models
                .and_then(|o| o.values.iter().find(|v| v.value == value))
                .map(|v| v.name.clone())
                .unwrap_or_else(|| value.clone())
        };
        div()
            .id(gpui_kit::gpui::SharedString::from(format!("swarm-member-model-{}", provider_id)))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .child(
                Label::new(provider.name.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(
                div()
                    .id(gpui_kit::gpui::SharedString::from(format!("swarm-member-model-select-{}", provider_id)))
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(provider.name.clone())
                    .flex()
                    .items_center()
                    .gap(px(spacing.half))
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |page, e: &ClickEvent, window, cx| {
                        page.open_member_model_menu(
                            provider_id.clone(),
                            gpui_kit::Point { x: e.position().x, y: e.position().y },
                            window,
                            cx,
                        );
                    }))
                    .child(
                        Label::new(shown)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Label::new("▾")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            )
            .into_any_element()
    }

    /// The member-model Select's PopupMenu (SwarmSettingsPage.tsx:217-221:
    /// the default option, then the provider's model values, then the
    /// current value verbatim when it is gone from the list).
    fn open_member_model_menu(
        &mut self,
        provider: String,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tx = i18n::text_catalogs(cx);
        let Some(provider_row) = self.model.providers.iter().find(|p| p.id == provider) else { return };
        let models = provider_row.config.iter().find(|o| o.category.as_deref() == Some("model"));
        let mut options: Vec<(String, String)> =
            vec![(String::new(), tx.tx("Coordinator's or Agent's Default", &[]).to_string())];
        if let Some(models) = models {
            for v in &models.values {
                options.push((v.value.clone(), v.name.clone()));
            }
        }
        let current = self.member_models.get(&provider).cloned().unwrap_or_default();
        let current_for_menu = current.clone();
        if !current.is_empty() && !options.iter().any(|(value, _)| *value == current) {
            options.push((current.clone(), current));
        }
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            for (value, label) in options {
                let weak_row = weak.clone();
                let provider_clone = provider.clone();
                let value_clone = value.clone();
                let selected = value == current_for_menu;
                menu =
                    menu.item(PopupMenuItem::new(label).checked(selected).on_click(move |_, _window, cx: &mut App| {
                        weak_row
                            .update(cx, |page, cx| {
                                page.model_menu = None;
                                page.set_member_model(provider_clone.clone(), value_clone.clone(), cx);
                                cx.notify();
                            })
                            .ok();
                    }));
            }
            menu
        });
        cx.subscribe(&menu, |page, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            page.model_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.model_menu = Some(menu);
        self.model_menu_at = position;
        cx.notify();
    }
}

impl Render for SwarmPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let body = self.render_body(cx);
        let error = self.model.error.clone();
        div()
            .id("swarm-settings-body")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .when_some(error, |el, e| {
                el.child(
                    Label::new(e)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                )
            })
            .child(body)
            .when_some(self.model_menu.clone(), |el, menu| {
                let at = self.model_menu_at;
                el.child(div().id("swarm-model-menu").absolute().top(at.y).left(at.x).child(menu))
            })
    }
}

async fn load_machines(host: Arc<Host>) -> ide_core::IdeResult<Vec<SwarmMachineInfo>> {
    ide_host::ops::agent::agent_swarm_machines(&host, WindowRegistry::MAIN)
}

async fn load_providers(host: Arc<Host>) -> ide_core::IdeResult<Vec<AgentProvider>> {
    ide_host::ops::agent::agent_providers(&host, WindowRegistry::MAIN).await
}

async fn load_machine_agents(host: Arc<Host>, machine: String) -> ide_core::IdeResult<Vec<String>> {
    ide_host::ops::agent::agent_swarm_machine_agents(&host, WindowRegistry::MAIN, machine).await
}
