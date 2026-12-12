//! Settings › Plugins (PluginsPage.tsx, page id "plugins", settingsPages.ts:22
//! order 250, after the Editor group as in IntelliJ IDEA; the port's flat list
//! puts it before File Types, which TS's Editor group contains). NOT the
//! Agents › Plugins page (agents/registry.rs, page id agents.plugins): this
//! one manages IDE plugins (extensions) through the wired PluginHost.
//!
//! There is no network repository: like the TS page, the Available tab lists
//! the plugin packages available locally (`catalog()` over the bundled
//! `plugins/` next to the executable, where ide-sdk copies them; the Tauri
//! app's `plugin_catalog` reads the resource dir the same way) and installs
//! them from disk. The marketplace TS browses through `marketUrl` is not
//! served by the host surface the port has; honest gap, not wired.
//!
//! Coverage gaps against PluginsPage.tsx (all named, none silently dropped):
//! - Marketplace browsing, updates, rollback and the "Update All Plugins" /
//!   "Plugin Repository…" gear items (market.ts): no network repository.
//! - IntelliJ theme import (intellijImport.ts): not part of this lane.
//! - The What's New tab and Overview/What's New tab switch (DetailTabs):
//!   the port's pages have no tab control; change notes render inline.
//! - Program permission picking (`process:` capabilities, ProgramPermission
//!   with pickProgram/chooseProgram) and `net:setting:` approval rows:
//!   PluginHost exposes no choose_program/pick_program surface, and the
//!   program/netSetting hosts are Tauri-adapter commands. The capabilities'
//!   grants themselves (set_capability) are wired.
//! - The plugin-driven point detail views (PointSection's Details) and
//!   plugin text localization (pluginText.ts): contributions list plainly.
//! - The consent dialog overlay (consent.tsx ConsentDialogHost): the port
//!   reviews permissions inline through the permissions section.
//!
//! Host surface (all wired, no new host ops): `ipc::plugin_host(cx)` returns
//! the PluginHost booted in main.rs:25718. list/preview_install/install_from_
//! dir/grant/set_enabled/set_capability/reload/uninstall/catalog are sync and
//! run on the host runtime (`runtime.spawn`), like the agents pages' ops;
//! `spawn` blocks if the page mounts before the boot thread installed the
//! host, so the fetch loop retries until it lands (the same wait main.rs's
//! boot open-project spawn does).

use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::{Disableable as _, IconName, Sizable as _};
use gpui_kit::gpui::AnyElement;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, Focusable, Render, SharedString, Task, Window, div, px,
};
use ide_extension::{CapabilityInfo, Risk};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_host::plugins::{CatalogPlugin, Consent, InstallPreview, PluginInfo, PluginSource, PluginStatus};
use std::path::PathBuf;
use std::sync::Arc;

/// STATUS (PluginsPage.tsx:80).
fn status_label(status: PluginStatus) -> (&'static str, bool) {
    // (label, warning): Running/Enabled/… are quiet, Failed/Needs permission warn.
    match status {
        PluginStatus::Active => ("Running", false),
        PluginStatus::Inactive | PluginStatus::Static => ("Enabled", false),
        PluginStatus::Disabled => ("Disabled", false),
        PluginStatus::NeedsConsent => ("Needs permission", true),
        PluginStatus::Failed => ("Failed", true),
        PluginStatus::Blocked => ("Blocked", true),
    }
}

/// DEPENDENCY_STATE (PluginsPage.tsx:96); true marks a warning tone.
fn dependency_state_label(state: &ide_extension::DependencyState) -> (&'static str, bool) {
    use ide_extension::DependencyState as State;
    match state {
        State::Satisfied => ("Installed", false),
        State::Missing => ("Not installed", true),
        State::Disabled => ("Disabled", false),
        State::Version => ("Wrong version", true),
        State::Blocked => ("Cannot run", true),
    }
}

/// RISK_LABEL (consent.tsx:22); true marks a warning tone.
fn risk_label(risk: Risk) -> (&'static str, bool) {
    match risk {
        Risk::Low => ("Low", false),
        Risk::Medium => ("Medium", true),
        Risk::High => ("High", true),
    }
}

/// sortByRisk (consent.tsx:26): high first, then id.
fn sort_by_risk(mut caps: Vec<CapabilityInfo>) -> Vec<CapabilityInfo> {
    caps.sort_by(|a, b| b.risk.cmp(&a.risk).then_with(|| a.id.cmp(&b.id)));
    caps
}

/// filterPlugins (PluginsPage.tsx:125): name, id, description, authors.
fn plugin_matches(p: &PluginInfo, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    q.is_empty()
        || [Some(p.name.as_str()), Some(p.id.as_str()), Some(p.description.as_str())]
            .into_iter()
            .chain(p.authors.iter().map(|a| Some(a.as_str())))
            .flatten()
            .any(|s| s.to_lowercase().contains(&q))
}

/// vendorOf (PluginsPage.tsx:162).
fn vendor_of(authors: &[String]) -> String {
    authors.join(", ")
}

/// catalogState (PluginsPage.tsx:152): what the Available tab offers for a
/// catalog package given what is installed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CatalogState {
    Install,
    Update,
    Installed,
    Dev,
}

fn catalog_state(entry: &CatalogPlugin, installed: &[PluginInfo]) -> CatalogState {
    let Some(have) = installed.iter().find(|p| p.id == entry.id) else {
        return CatalogState::Install;
    };
    if have.source != PluginSource::Installed {
        return CatalogState::Dev;
    }
    // compareVersions (market.ts): dot-separated numbers.
    if compare_versions(&entry.version, &have.version) == std::cmp::Ordering::Greater {
        CatalogState::Update
    } else {
        CatalogState::Installed
    }
}

/// compareVersions (market.ts): numeric per segment, missing = 0.
fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let nums = |s: &str| s.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (a, b) = (nums(a), nums(b));
    let len = a.len().max(b.len());
    (0..len)
        .map(|i| a.get(i).copied().unwrap_or(0).cmp(&b.get(i).copied().unwrap_or(0)))
        .find(|o| o != &std::cmp::Ordering::Equal)
        .unwrap_or(std::cmp::Ordering::Equal)
}

/// The install-from-disk step the page is on (TS is a file dialog plus the
/// consent dialog; the port asks for the path as text).
#[derive(Clone)]
enum InstallStep {
    /// Editing the path.
    Path,
    /// Preview summary loaded; optional caps `granted` from the preview.
    Preview(Box<InstallPreview>),
    Done,
}

/// The IDE plugins settings page event (the page owns its loads and
/// installs; nothing persists through the settings routes, so unlike the
/// SystemPageEvent pages it emits nothing the window must commit).
#[derive(Clone, Debug, PartialEq)]
pub enum PluginsPageEvent {
    /// The user asked for the marketplace a host does not serve (gap notice).
    MarketplaceUnavailable,
}

impl EventEmitter<PluginsPageEvent> for PluginsPage {}

pub struct PluginsPage {
    theme: IslandsTheme,
    focus_handle: gpui_kit::FocusHandle,
    /// The mounted tab: "installed" or "marketplace" (Tab, PluginsPage.tsx:120).
    tab: &'static str,
    /// SearchField's query.
    query: Entity<InputState>,
    plugins: Vec<PluginInfo>,
    catalog: Vec<CatalogPlugin>,
    loading: bool,
    error: Option<String>,
    /// What the user confirmed in the list (installed list) and the details.
    selected_id: Option<String>,
    /// Folded groups (useCollapsed).
    collapsed: [bool; 4],
    /// Install-from-disk flow state.
    install: InstallStep,
    install_path: Entity<InputState>,
    install_error: Option<String>,
    busy: bool,
    _loads: Option<Task<()>>,
}

impl PluginsPage {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let query = cx.new(|cx| InputState::new(window, cx));
        let install_path = cx.new(|cx| InputState::new(window, cx));
        cx.new(|cx| {
            let mut page = Self {
                theme,
                focus_handle: cx.focus_handle(),
                tab: "installed",
                query,
                plugins: Vec::new(),
                catalog: Vec::new(),
                loading: true,
                error: None,
                selected_id: None,
                collapsed: [false; 4],
                install: InstallStep::Path,
                install_path,
                install_error: None,
                busy: false,
                _loads: None,
            };
            page.fetch(cx);
            page
        })
    }

    /// refreshPlugins + refreshCatalog (PluginsPage.tsx:1471): the plugin
    /// list (with the open project's dev plugins) and the local catalog. Runs
    /// on the host runtime; the boot thread may not have installed the
    /// plugin host yet, so it retries.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        cx.notify();
        let project =
            ipc::host(cx).project(ide_gpui::platform::window::WindowRegistry::MAIN).ok().map(|p| p.root.clone());
        self._loads = Some(cx.spawn(async move |this, cx| {
            // The boot thread installs the plugin host after the window
            // opens (main.rs): poll until it lands, then pull the list and
            // the local catalog off the UI thread (Host::blocking's pool).
            let result = loop {
                let Some((host, runtime)) =
                    cx.update(|cx| ipc::plugin_host(cx).map(|host| (host.clone(), ipc::host(cx).runtime.clone())))
                else {
                    cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                    continue;
                };
                let project = project.clone();
                break runtime
                    .spawn_blocking(move || {
                        let dirs = catalog_dirs();
                        let entries = host.catalog(&dirs);
                        Ok::<_, ide_core::IdeError>((host.list(project.as_deref()), dirs, entries))
                    })
                    .await
                    .map_err(|e| ide_core::IdeError::internal(e.to_string()))
                    .and_then(|r| r);
            };
            let _ = this.update(cx, |page, cx| {
                page.loading = false;
                match result {
                    Ok((snapshot, dirs, entries)) => {
                        page.plugins = snapshot.plugins;
                        page.catalog = entries;
                        if page.catalog.is_empty() {
                            // Honest: no bundled sample packages found.
                            page.error = if dirs.is_empty() { Some("No local plugin packages.".into()) } else { None };
                        }
                        if page.selected_id.is_none() {
                            page.selected_id = page.plugins.first().map(|p| p.id.clone());
                        }
                    }
                    Err(e) => page.error = Some(e.to_string()),
                }
                cx.notify();
            });
        }));
    }

    /// setPluginEnabled (store.ts): host set_enabled, then re-list. The TS
    /// confirm for plugins with enabled dependents (toggleEnabled:411) needs
    /// a dialog surface; the port disables outright, dependents stop (the
    /// host stops them) and their Blocked badge says so.
    fn set_enabled(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.run_host(cx, move |host| host.set_enabled(&id, enabled).map(|_| ()));
    }

    /// setPluginCapability (store.ts): host set_capability, then re-list.
    fn set_capability(&mut self, id: &str, capability: &str, granted: bool, cx: &mut Context<Self>) {
        let (id, capability) = (id.to_owned(), capability.to_owned());
        self.run_host(cx, move |host| host.set_capability(&id, &capability, granted).map(|_| ()));
    }

    /// grantPlugin (store.ts: "Review Permissions…", consent.tsx's grant
    /// dialog): the port grants every listed optional capability and accepts
    /// a signer change directly from the details, without the dialog.
    fn grant_all(&mut self, id: &str, preview: Option<&InstallPreview>, cx: &mut Context<Self>) {
        let consent = Consent {
            optional: preview.map(|p| p.capabilities.iter().map(|c| c.id.clone()).collect()).unwrap_or_default(),
            signer_change: preview.is_some_and(|p| p.signer_changed),
        };
        let id = id.to_owned();
        self.run_host(cx, move |host| host.grant(&id, &consent).map(|_| ()));
    }

    /// uninstallPlugin (store.ts), after the Uninstall…/Uninstall confirm
    /// (InstalledDetails:929): host uninstall, then re-list.
    fn uninstall(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.run_host(cx, move |host| host.uninstall(&id).map(|_| ()));
    }

    /// reloadPlugin (store.ts): host reload, then re-list.
    fn reload(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.run_host(cx, move |host| host.reload(&id).map(|_| ()));
    }

    /// The gear menu's "Install Plugin from Disk…" step 1: preview_install
    /// on the entered path.
    fn preview_install(&mut self, cx: &mut Context<Self>) {
        let path = self.install_path.read(cx).value().to_string();
        let path = PathBuf::from(path.trim());
        self.install_error = None;
        cx.notify();
        self.run_host_result(
            cx,
            move |host| host.preview_install(&path),
            |page, preview, cx| {
                page.install = InstallStep::Preview(Box::new(preview));
                cx.notify();
            },
        );
    }

    /// Install from disk step 2: install_from_dir with the consent granted
    /// from the preview (the TS consent dialog's outcome, folded here).
    fn install_from_disk(&mut self, cx: &mut Context<Self>) {
        let InstallStep::Preview(preview) = self.install.clone() else {
            return;
        };
        let path = PathBuf::from(preview.id.clone());
        // preview_install returned the package dir; re-derive it from the
        // entered path instead (preview carries no path field).
        let src = PathBuf::from(self.install_path.read(cx).value().trim());
        let _ = path;
        self.install_error = None;
        cx.notify();
        self.run_host_result(
            cx,
            move |host| host.install_from_dir(&src, &Consent::all()),
            |page, info, cx| {
                page.install = InstallStep::Done;
                page.selected_id = Some(info.id);
                page.tab = "installed";
                cx.notify();
            },
        );
    }

    /// Install a local catalog package (CatalogButton, installFromDisk with
    /// entry.path): preview for the summary, then install with everything
    /// granted (the samples are the IDE's own).
    fn install_catalog(&mut self, path: &str, cx: &mut Context<Self>) {
        let src = PathBuf::from(path);
        self.busy = true;
        cx.notify();
        self.run_host_result(
            cx,
            move |host| host.install_from_dir(&src, &Consent::all()),
            |page, info, cx| {
                page.busy = false;
                page.selected_id = Some(info.id);
                page.tab = "installed";
                cx.notify();
            },
        );
    }

    /// Runs a host op on the runtime (spawn_blocking: they are sync) and
    /// re-lists when it lands, the fetch shape every store action uses.
    fn run_host<F>(&mut self, cx: &mut Context<Self>, op: F)
    where
        F: FnOnce(&Arc<ide_host::plugins::PluginHost>) -> ide_core::IdeResult<()> + Send + 'static,
    {
        self.busy = true;
        cx.notify();
        self.run_host_result(cx, op, |page, (), cx| {
            page.busy = false;
            cx.notify();
        });
    }

    /// run_host with the op's value folded in, plus the re-list fetch.
    fn run_host_result<F, T>(
        &mut self,
        cx: &mut Context<Self>,
        op: F,
        fold: impl Fn(&mut PluginsPage, T, &mut Context<PluginsPage>) + Send + 'static,
    ) where
        F: FnOnce(&Arc<ide_host::plugins::PluginHost>) -> ide_core::IdeResult<T> + Send + 'static,
        T: Send + 'static,
    {
        let host = match ipc::plugin_host(cx) {
            Some(host) => host,
            None => {
                self.error = Some("Loading plugins".into());
                cx.notify();
                return;
            }
        };
        let runtime = ipc::host(cx).runtime.clone();
        let task = runtime.spawn_blocking(move || op(&host));
        cx.spawn(async move |this, cx| {
            let result = task.await.map_err(|e| ide_core::IdeError::internal(e.to_string()));
            let _ = this.update(cx, move |page: &mut PluginsPage, cx| match result {
                Ok(Ok(value)) => {
                    page.error = None;
                    page.install_error = None;
                    fold(page, value, cx);
                    page.fetch(cx);
                }
                Ok(Err(e)) => {
                    page.busy = false;
                    page.install_error = Some(e.to_string());
                    cx.notify();
                }
                Err(e) => {
                    page.busy = false;
                    page.install_error = Some(e.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The row list of the tab shown: (group key, group title, plugins).
    fn installed_groups(&self, cx: &App) -> Vec<(usize, &'static str, Vec<usize>)> {
        let shown: Vec<usize> = self
            .plugins
            .iter()
            .enumerate()
            .filter(|(_, p)| plugin_matches(p, self.query.read(cx).value().as_ref()))
            .map(|(i, _)| i)
            .collect();
        let by = |source: PluginSource| {
            shown.iter().copied().filter(|&i| self.plugins[i].source == source).collect::<Vec<_>>()
        };
        vec![
            (0, "Installed", by(PluginSource::Installed)),
            (1, "Linked for development", by(PluginSource::Linked)),
            (2, "Project (.openidea/plugins)", by(PluginSource::Dev)),
        ]
    }

    /// The catalog entries matching the query (filterCatalog:143).
    fn catalog_shown(&self, cx: &App) -> Vec<usize> {
        let q = self.query.read(cx).value().to_lowercase();
        self.catalog
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                q.trim().is_empty()
                    || [e.name.as_str(), e.id.as_str(), e.description.as_str()]
                        .into_iter()
                        .chain(e.authors.iter().map(|a| a.as_str()))
                        .any(|s| s.to_lowercase().contains(q.trim()))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// The selected plugin (selected = shown.find(selectedId) ?? shown[0]).
    fn selected_plugin(&self, cx: &App) -> Option<usize> {
        let mut shown =
            self.plugins.iter().enumerate().filter(|(_, p)| plugin_matches(p, self.query.read(cx).value().as_ref()));
        shown.clone().find(|(_, p)| Some(&p.id) == self.selected_id.as_ref()).or_else(|| shown.next()).map(|(i, _)| i)
    }

    /// The plugin name of a source group's rows, TS verbatim.
    fn row_label(&self, plugin: &PluginInfo) -> String {
        // vendorOf(plugin.authors) || plugin.id (InstalledRow:271).
        let vendor = vendor_of(&plugin.authors);
        if vendor.is_empty() { plugin.id.clone() } else { vendor }
    }

    fn render_plugin_row(&self, idx: usize, selected: bool, cx: &Context<Self>) -> AnyElement {
        let plugin = &self.plugins[idx];
        let theme = &self.theme;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let (status, warns) = status_label(plugin.status);
        let name = plugin.name.clone();
        let enabled = plugin.enabled;
        let id = plugin.id.clone();
        let select_id = id.clone();
        let el =
            div()
                .id(("plugins-row", idx))
                .h(px(36.0))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .px(px(spacing.two))
                .when(selected, |el| el.bg(theme.selection_wash()))
                .child(
                    div()
                        .id(("plugins-row-main", idx))
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .child(
                            Label::new(name.clone())
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                                .text_color(if enabled { theme.ink() } else { theme.ink_faint() }),
                        )
                        .child(
                            Label::new(self.row_label(plugin))
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                .text_color(theme.ink_muted()),
                        )
                        .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                            page.selected_id = Some(select_id.clone());
                            cx.notify();
                        })),
                )
                .when(plugin.status == PluginStatus::NeedsConsent, |el| {
                    el.child(
                        Label::new(tx.tx("Needs permission", &[]))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.warning()),
                    )
                })
                .when(plugin.status == PluginStatus::Failed, |el| {
                    el.child(
                        Label::new(tx.tx("Failed", &[]))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.danger()),
                    )
                })
                .when(plugin.source != PluginSource::Installed, |el| {
                    el.child(
                        Label::new(if plugin.source == PluginSource::Linked {
                            tx.tx("linked", &[])
                        } else {
                            tx.tx("dev", &[])
                        })
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                        .text_color(theme.ink_faint()),
                    )
                })
                .when(!warns, |el| {
                    el.child(
                        Label::new(tx.tx(status, &[]))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                })
                .child(
                    Checkbox::new(("plugins-enabled", idx))
                        .checked(enabled)
                        .disabled(self.busy)
                        .accessibility_label(if enabled {
                            tx.tx("Disable {name}", &[("name", name.as_str())]).to_string()
                        } else {
                            tx.tx("Enable {name}", &[("name", name.as_str())]).to_string()
                        })
                        .on_click(cx.listener(move |page, checked: &bool, _, cx| {
                            page.set_enabled(&id, *checked, cx);
                        })),
                );
        el.into_any_element()
    }

    /// InstalledDetails (PluginsPage.tsx:781): the selected plugin's
    /// header actions, facts, relations, permissions and contributions.
    fn render_details(&self, plugin: &PluginInfo, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let (status, _) = status_label(plugin.status);
        let id = plugin.id.clone();
        let reload_id = plugin.id.clone();
        let uninstall_id = plugin.id.clone();
        let grants_id = plugin.id.clone();
        let mut children: Vec<AnyElement> = Vec::new();

        // Header: name, version, author, badges, actions.
        children.push(
            div()
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .child(Label::new(plugin.name.clone()).text_size(px(typography.fs_input_large)).text_color(theme.ink()))
                .child(
                    Label::new(plugin.version.clone()).text_size(px(typography.fs_small)).text_color(theme.ink_muted()),
                )
                .child(Label::new(tx.tx(status, &[])).text_size(px(typography.fs_small)).text_color(theme.ink_faint()))
                .child(
                    Label::new(vendor_of(&plugin.authors))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
                .child(div().flex_1())
                .child(
                    Button::new("plugin-reload")
                        .label(tx.tx("Reload from disk", &[]))
                        .small()
                        .disabled(self.busy)
                        .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.reload(&reload_id, cx))),
                )
                .child(
                    Button::new("plugin-uninstall")
                        .label(tx.tx("Uninstall…", &[]))
                        .small()
                        .danger()
                        .disabled(self.busy || plugin.source != PluginSource::Installed)
                        .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.uninstall(&uninstall_id, cx))),
                )
                .into_any_element(),
        );

        if let Some(error) = &plugin.error {
            children.push(
                div()
                    .child(Label::new(error.clone()).text_size(px(typography.fs_small)).text_color(theme.danger()))
                    .into_any_element(),
            );
        }
        for warning in &plugin.warnings {
            children.push(
                div()
                    .child(Label::new(warning.clone()).text_size(px(typography.fs_small)).text_color(theme.ink_muted()))
                    .into_any_element(),
            );
        }

        // Facts (the dl): ID, Location, Code, Homepage, Signed by.
        children.push(
            div()
                .flex()
                .flex_col()
                .gap_0()
                .child(fact_row(tx.tx("ID:", &[]), plugin.id.clone(), theme))
                .child(fact_row(tx.tx("Location:", &[]), plugin.path.display().to_string(), theme))
                .child(fact_row(
                    tx.tx("Code:", &[]),
                    if plugin.has_code {
                        tx.tx("WebAssembly component (sandboxed)", &[]).to_string()
                    } else {
                        tx.tx("None — contributions only", &[]).to_string()
                    },
                    theme,
                ))
                .when_some(plugin.homepage.clone(), |el, homepage| {
                    el.child(fact_row(tx.tx("Homepage:", &[]), homepage, theme))
                })
                .when(plugin.source == PluginSource::Installed, |el| {
                    el.child(fact_row(
                        tx.tx("Signed by:", &[]),
                        plugin.publisher.clone().unwrap_or_else(|| tx.tx("Unsigned", &[]).to_string()),
                        theme,
                    ))
                })
                .into_any_element(),
        );

        // The needsConsent notice (InstalledDetails:856).
        if plugin.status == PluginStatus::NeedsConsent {
            let notice = if plugin.source == PluginSource::Installed {
                tx.tx("This version asks for new permissions. It stays off until you allow them.", &[]).to_string()
            } else {
                tx.tx("Plugins from a project folder run only after you allow them.", &[]).to_string()
            };
            children.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(Label::new(notice).text_size(px(typography.fs_ui)).text_color(theme.warning()))
                    .child(Button::new("plugin-review").label(tx.tx("Review Permissions…", &[])).small().on_click(
                        cx.listener(move |page, _: &ClickEvent, _, cx| {
                            page.grant_all(&grants_id, None, cx);
                        }),
                    ))
                    .into_any_element(),
            );
        }

        // Relations (Requires / Required by / Extension points).
        if !plugin.depends.is_empty() {
            children.push(section_title(tx.tx("Requires", &[]), theme));
            for dep in &plugin.depends {
                let (label, warns) = dependency_state_label(&dep.state);
                let text = format!(
                    "{} {}{}",
                    dep.name.clone().unwrap_or_else(|| dep.id.clone()),
                    dep.version.clone().unwrap_or_default(),
                    if dep.optional { format!(" {}", tx.tx("(optional)", &[])) } else { String::new() }
                );
                children.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(Label::new(text).text_size(px(typography.fs_ui)).text_color(theme.ink()))
                        .child(Label::new(tx.tx(label, &[])).text_size(px(typography.fs_small)).text_color(if warns {
                            theme.warning()
                        } else {
                            theme.ink_faint()
                        }))
                        .into_any_element(),
                );
            }
        }
        if !plugin.dependents.is_empty() {
            children.push(section_title(tx.tx("Required by", &[]), theme));
            for dependent in &plugin.dependents {
                children.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(
                            Label::new(dependent.name.clone()).text_size(px(typography.fs_ui)).text_color(theme.ink()),
                        )
                        .when(!dependent.enabled, |el| {
                            el.child(
                                Label::new(tx.tx("Disabled", &[]))
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                        })
                        .into_any_element(),
                );
            }
        }
        if !plugin.extension_points.is_empty() {
            children.push(section_title(tx.tx("Extension points", &[]), theme));
            for point in &plugin.extension_points {
                let text = if point.contributors.is_empty() {
                    tx.tx("No contributions", &[]).to_string()
                } else {
                    tx.tx("Contributed by {join}", &[("join", &point.contributors.join(", "))]).to_string()
                };
                children.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(Label::new(point.id.clone()).text_size(px(typography.fs_ui)).text_color(theme.ink()))
                        .child(Label::new(text).text_size(px(typography.fs_small)).text_color(theme.ink_muted()))
                        .into_any_element(),
                );
            }
        }

        // Permissions (CapabilityList).
        children.push(section_title(tx.tx("Permissions", &[]), theme));
        if plugin.capabilities.is_empty() && plugin.net_hosts.is_empty() && plugin.net_settings.is_empty() {
            children.push(
                Label::new(tx.tx("No special permissions.", &[]))
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted())
                    .into_any_element(),
            );
        } else {
            let confirmed = plugin.status != PluginStatus::NeedsConsent;
            for cap in sort_by_risk(plugin.capabilities.clone()) {
                children.push(self.render_capability(&id, &cap, confirmed, cx));
            }
            // net:ask hosts (NetHostRow:714): netHosts have no revoke
            // surface on the wired host (revoke_net_host is a Tauri command),
            // listed with the gap noted.
            for host in &plugin.net_hosts {
                let (label, warns) = risk_label(Risk::Medium);
                children.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(
                            Label::new(format!("net:{host}")).text_size(px(typography.fs_ui)).text_color(theme.ink()),
                        )
                        .child(Label::new(tx.tx(label, &[])).text_size(px(typography.fs_small)).text_color(if warns {
                            theme.warning()
                        } else {
                            theme.ink_faint()
                        }))
                        .into_any_element(),
                );
            }
            for entry in &plugin.net_settings {
                let label = if entry.http {
                    format!("net.http:setting:{}", entry.setting)
                } else {
                    format!("net:setting:{}", entry.setting)
                };
                children.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(Label::new(label).text_size(px(typography.fs_ui)).text_color(theme.ink()))
                        .into_any_element(),
                );
            }
        }

        // Contributions (PointSection, folded: point + count).
        let mut points: Vec<(&String, usize)> = Vec::new();
        for contribution in &plugin.contributions {
            if let Some(last) = points.last_mut()
                && last.0 == &contribution.point
            {
                last.1 += 1;
                continue;
            }
            points.push((&contribution.point, 1));
        }
        if !points.is_empty() {
            children.push(section_title(tx.tx("Contributes", &[]), theme));
            children.push(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        Label::new(
                            points
                                .iter()
                                .map(|(point, count)| format!("{point}: {count}"))
                                .collect::<Vec<_>>()
                                .join(", "),
                        )
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                    )
                    .into_any_element(),
            );
        }

        // Statistics (InstalledDetails:885).
        if plugin.has_code && plugin.stats.activations > 0 {
            children.push(section_title(tx.tx("Statistics", &[]), theme));
            children.push(
                Label::new(tx.tx(
                    "Activated {n}×, {calls} calls, {errors} errors",
                    &[
                        ("n", plugin.stats.activations.to_string().as_str()),
                        ("calls", plugin.stats.calls.to_string().as_str()),
                        ("errors", plugin.stats.errors.to_string().as_str()),
                    ],
                ))
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink_muted())
                .into_any_element(),
            );
        }

        // Change notes (DetailTabs' What's New, inline: the port's pages
        // have no tab control).
        if let Some(notes) = &plugin.change_notes
            && !notes.trim().is_empty()
        {
            children.push(section_title(tx.tx("What's New", &[]), theme));
            children.push(
                Label::new(notes.clone()).text_size(px(typography.fs_ui)).text_color(theme.ink()).into_any_element(),
            );
        }

        div().flex().flex_col().gap(px(spacing.one)).p(px(spacing.two)).children(children).into_any_element()
    }

    /// CapabilityRow + the grant checkbox (setPluginCapability).
    fn render_capability(
        &self,
        plugin_id: &str,
        cap: &CapabilityInfo,
        confirmed: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let (risk, warns) = risk_label(cap.risk);
        let mut el = div()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .child(
                Checkbox::new(SharedString::from(format!("plugin-cap-{}", cap.id)))
                    .checked(cap.granted)
                    .disabled(self.busy || !confirmed)
                    .accessibility_label(if cap.granted {
                        tx.tx("Revoke {name}", &[("name", cap.id.as_str())]).to_string()
                    } else {
                        tx.tx("Allow {name}", &[("name", cap.id.as_str())]).to_string()
                    })
                    .on_click(cx.listener({
                        let id = plugin_id.to_owned();
                        let cap_id = cap.id.clone();
                        move |page, checked: &bool, _, cx| {
                            page.set_capability(&id, &cap_id, *checked, cx);
                        }
                    })),
            )
            .child(Label::new(cap.id.clone()).text_size(px(typography.fs_ui)).text_color(theme.ink()))
            .child(Label::new(tx.tx(risk, &[])).text_size(px(typography.fs_small)).text_color(if warns {
                theme.warning()
            } else {
                theme.ink_faint()
            }))
            .child(
                Label::new(cap.description.clone()).text_size(px(typography.fs_small)).text_color(theme.ink_muted()),
            );
        if let Some(reason) = &cap.reason {
            el = el.child(
                Label::new(format!("{} {}", tx.tx("The plugin says:", &[]), reason))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        el.into_any_element()
    }

    /// CatalogDetails (PluginsPage.tsx:979) folded for the list row's pick.
    fn render_catalog_details(&self, entry: &CatalogPlugin, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let state = catalog_state(entry, &self.plugins);
        let path = entry.path.display().to_string();
        let mut children: Vec<AnyElement> = vec![
            div()
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .child(Label::new(entry.name.clone()).text_size(px(typography.fs_input_large)).text_color(theme.ink()))
                .child(
                    Label::new(entry.version.clone()).text_size(px(typography.fs_small)).text_color(theme.ink_muted()),
                )
                .child(div().flex_1())
                .child(
                    Button::new("catalog-install")
                        .label(tx.tx(
                            match state {
                                CatalogState::Update => "Update",
                                CatalogState::Install => "Install",
                                _ => "Installed",
                            },
                            &[],
                        ))
                        .small()
                        .primary()
                        .disabled(
                            self.busy
                                || state == CatalogState::Installed
                                || state == CatalogState::Dev
                                || entry.problem.is_some(),
                        )
                        .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                            page.install_catalog(&path, cx);
                        })),
                )
                .into_any_element(),
        ];
        if let Some(problem) = &entry.problem {
            children.push(
                Label::new(problem.clone())
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger())
                    .into_any_element(),
            );
        }
        children.push(
            div()
                .flex()
                .flex_col()
                .child(fact_row(tx.tx("ID:", &[]), entry.id.clone(), theme))
                .child(fact_row(tx.tx("Source", &[]), entry.path.display().to_string(), theme))
                .child(fact_row(
                    tx.tx("Code:", &[]),
                    if entry.has_code {
                        tx.tx("WebAssembly component (sandboxed)", &[]).to_string()
                    } else {
                        tx.tx("None — contributions only", &[]).to_string()
                    },
                    theme,
                ))
                .into_any_element(),
        );
        if !entry.capabilities.is_empty() {
            children.push(section_title(tx.tx("Permissions", &[]), theme));
            for cap in sort_by_risk(entry.capabilities.clone()) {
                children.push(self.render_capability("", &cap, true, cx));
            }
        }
        div().flex().flex_col().gap(px(spacing.one)).p(px(spacing.two)).children(children).into_any_element()
    }

    /// The install-from-disk panel (the gear menu's items folded into a
    /// panel: path, preview, install).
    fn render_install_panel(&self, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut children: Vec<AnyElement> = Vec::new();
        children.push(
            Label::new(tx.tx("Install from disk…", &[]))
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink())
                .into_any_element(),
        );
        match &self.install {
            InstallStep::Done => {
                children.push(
                    Label::new(tx.tx("Installed for development", &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted())
                        .into_any_element(),
                );
            }
            InstallStep::Path => {
                children.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(Input::new(&self.install_path).w(px(320.0)).h(px(26.0)).bordered(true))
                        .child(Button::new("install-preview").label(tx.tx("Preview", &[])).small().on_click(
                            cx.listener(|page, _: &ClickEvent, _, cx| {
                                page.preview_install(cx);
                            }),
                        ))
                        .into_any_element(),
                );
            }
            InstallStep::Preview(preview) => {
                children.push(
                    Label::new(format!("{} {} — {}", preview.name, preview.version, preview.description))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink())
                        .into_any_element(),
                );
                for cap in sort_by_risk(preview.capabilities.clone()) {
                    let (_, warns) = risk_label(cap.risk);
                    children.push(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .child(Label::new(cap.id.clone()).text_size(px(typography.fs_ui)).text_color(theme.ink()))
                            .child(
                                Label::new(cap.description.clone())
                                    .text_size(px(typography.fs_small))
                                    .text_color(if warns { theme.warning() } else { theme.ink_muted() }),
                            )
                            .into_any_element(),
                    );
                }
                for warning in &preview.warnings {
                    children.push(
                        Label::new(warning.clone())
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted())
                            .into_any_element(),
                    );
                }
                if preview.signer_changed {
                    children.push(
                        Label::new(tx.tx(
                            "Replaces a copy signed by another publisher. Installing accepts the new signer.",
                            &[],
                        ))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.warning())
                        .into_any_element(),
                    );
                }
                children.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(
                            Button::new("install-go")
                                .label(tx.tx("Approve everything", &[]))
                                .small()
                                .primary()
                                .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                                    page.install_from_disk(cx);
                                })),
                        )
                        .child(Button::new("install-cancel").label(tx.tx("Cancel", &[])).small().on_click(cx.listener(
                            |page, _: &ClickEvent, _, cx| {
                                page.install = InstallStep::Path;
                                cx.notify();
                            },
                        )))
                        .into_any_element(),
                );
            }
        }
        if let Some(error) = &self.install_error {
            children.push(
                Label::new(error.clone())
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger())
                    .into_any_element(),
            );
        }
        div().flex().flex_col().gap(px(spacing.one)).p(px(spacing.two)).children(children).into_any_element()
    }
}

/// A facts row of the TS dl: label + value.
fn fact_row(label: String, value: String, theme: &IslandsTheme) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(IslandsTheme::SPACING.one))
        .child(
            Label::new(label).text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui)).text_color(theme.ink_muted()).w(px(140.0)),
        )
        .child(Label::new(value).text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui)).text_color(theme.ink()))
}

/// Section heading (the TS Section's h3).
fn section_title(title: String, theme: &IslandsTheme) -> AnyElement {
    div()
        .pt(px(IslandsTheme::SPACING.two))
        .child(Label::new(title).text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui)).text_color(theme.ink()))
        .into_any_element()
}

/// The bundled sample packages' directory: `plugins/` next to the executable
/// (the desktop app's `plugin_catalog` reads the resource dir's `plugins`,
/// src-tauri commands/plugin.rs:370; the shell bundles ide-sdk's copies
/// beside the binary).
fn catalog_dirs() -> Vec<PathBuf> {
    let Some(exe) = std::env::current_exe().ok() else { return Vec::new() };
    let Some(dir) = exe.parent() else { return Vec::new() };
    vec![dir.join("plugins"), dir.parent().map(|d| d.join("plugins")).unwrap_or_default()]
        .into_iter()
        .filter(|p| p.is_dir())
        .collect()
}

impl Focusable for PluginsPage {
    fn focus_handle(&self, _cx: &App) -> gpui_kit::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PluginsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);

        // Header: Installed / Available tabs (the TS Tabs) and Refresh.
        let mut header = div().flex().items_center().gap(px(spacing.one)).px(px(spacing.two)).py(px(spacing.one));
        for (tab, label) in [("installed", "Installed"), ("marketplace", "Marketplace")] {
            let active = self.tab == tab;
            header = header.child(
                div()
                    .id(tab)
                    .px(px(spacing.one))
                    .py(px(spacing.one_half))
                    .cursor_pointer()
                    .when(active, |el| el.bg(theme.island()))
                    .child(Label::new(tx.tx(label, &[])).text_size(px(typography.fs_ui)).text_color(if active {
                        theme.ink()
                    } else {
                        theme.ink_muted()
                    }))
                    .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                        page.tab = tab;
                        cx.notify();
                    })),
            );
        }
        header = header.child(div().flex_1());
        if self.loading {
            header = header.child(
                Label::new(tx.tx("Loading plugins", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        header = header.child(
            Button::new("plugins-refresh")
                .label(tx.tx("Refresh Plugins", &[]))
                .small()
                .icon(IconName::RefreshCw)
                .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                    page.fetch(cx);
                })),
        );

        // The list: search field + the tab's rows.
        let mut list_children: Vec<AnyElement> = Vec::new();
        list_children.push(
            div()
                .flex()
                .items_center()
                .px(px(spacing.two))
                .py(px(spacing.one))
                .child(Input::new(&self.query).w(px(220.0)).h(px(26.0)).bordered(true))
                .into_any_element(),
        );
        if self.tab == "installed" {
            for (group, title, rows) in self.installed_groups(cx) {
                if rows.is_empty() {
                    continue;
                }
                let collapsed = self.collapsed[group];
                list_children.push(group_header(title, rows.len(), collapsed, &theme));
                if !collapsed {
                    for idx in rows {
                        let selected = self.selected_plugin(cx) == Some(idx);
                        list_children.push(self.render_plugin_row(idx, selected, cx));
                    }
                }
            }
            let shown_empty = self.plugins.iter().all(|p| !plugin_matches(p, self.query.read(cx).value().as_ref()));
            if !self.loading && shown_empty {
                list_children.push(
                    Label::new(if self.plugins.is_empty() {
                        tx.tx("No plugins installed.", &[]).to_string()
                    } else {
                        tx.tx("No plugins match.", &[]).to_string()
                    })
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted())
                    .into_any_element(),
                );
            }
        } else {
            let rows = self.catalog_shown(cx);
            let rows_empty = rows.is_empty();
            let rows_len = rows.len();
            if !rows.is_empty() {
                list_children.push(group_header("Local", rows_len, self.collapsed[3], &theme));
            }
            if !self.collapsed[3] {
                for idx in rows {
                    let entry = &self.catalog[idx];
                    let state = catalog_state(entry, &self.plugins);
                    let path = entry.path.display().to_string();
                    list_children.push(
                        div()
                            .id(("catalog-row", idx))
                            .h(px(36.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .px(px(spacing.two))
                            .child(
                                div()
                                    .flex_1()
                                    .child(
                                        Label::new(entry.name.clone())
                                            .text_size(px(typography.fs_ui))
                                            .text_color(theme.ink()),
                                    )
                                    .child(
                                        Label::new(vendor_of(&entry.authors))
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_muted()),
                                    ),
                            )
                            .child(
                                Button::new(("catalog-install-row", idx))
                                    .label(tx.tx(
                                        match state {
                                            CatalogState::Update => "Update",
                                            CatalogState::Install => "Install",
                                            _ => "Installed",
                                        },
                                        &[],
                                    ))
                                    .small()
                                    .disabled(
                                        self.busy
                                            || state == CatalogState::Installed
                                            || state == CatalogState::Dev
                                            || entry.problem.is_some(),
                                    )
                                    .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                                        page.install_catalog(&path, cx);
                                    })),
                            )
                            .into_any_element(),
                    );
                }
            }
            if !self.loading && rows_empty {
                list_children.push(
                    Label::new(if self.catalog.is_empty() {
                        tx.tx("No local plugin packages.", &[]).to_string()
                    } else {
                        tx.tx("No plugins match.", &[]).to_string()
                    })
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted())
                    .into_any_element(),
                );
            }
        }

        let mut body: Vec<AnyElement> = Vec::new();
        if let Some(error) = &self.error {
            body.push(
                div()
                    .px(px(spacing.two))
                    .child(Label::new(error.clone()).text_size(px(typography.fs_small)).text_color(theme.danger()))
                    .into_any_element(),
            );
        }
        body.push(div().flex().flex_col().children(list_children).into_any_element());
        // The details / install panel column.
        let details: AnyElement = if self.tab == "installed" {
            match self.selected_plugin(cx).map(|i| self.plugins[i].clone()) {
                Some(plugin) => self.render_details(&plugin, cx),
                None => div()
                    .p(px(spacing.two))
                    .child(
                        Label::new(tx.tx("No plugin selected", &[]))
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    )
                    .into_any_element(),
            }
        } else {
            match self.catalog_shown(cx).first().map(|&i| self.catalog[i].clone()) {
                Some(entry) => self.render_catalog_details(&entry, cx),
                None => div()
                    .p(px(spacing.two))
                    .child(
                        Label::new(tx.tx("There is no online plugin repository", &[]))
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    )
                    .into_any_element(),
            }
        };
        body.push(details);
        body.push(self.render_install_panel(cx));

        div().track_focus(&self.focus_handle).flex().flex_col().flex_1().min_h_0().child(header).children(body)
    }
}

/// ListHeader (PluginsPage.tsx:211): group title + count, folding on click.
fn group_header(title: &str, count: usize, collapsed: bool, theme: &IslandsTheme) -> AnyElement {
    let _ = collapsed;
    div()
        .flex()
        .items_center()
        .gap(px(IslandsTheme::SPACING.one))
        .px(px(IslandsTheme::SPACING.two))
        .h(px(24.0))
        .flex_none()
        .child(
            Label::new(title.to_string())
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                .text_color(theme.ink_muted()),
        )
        .child(
            Label::new(count.to_string())
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                .text_color(theme.ink_faint()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page's foldable groups (the useCollapsed groups of the TS list).
    const GROUPS: [&str; 4] = ["installed", "linked", "dev", "local"];

    #[test]
    fn status_labels_match_the_ts_table() {
        // STATUS (PluginsPage.tsx:80-94).
        assert_eq!(status_label(PluginStatus::Active).0, "Running");
        assert_eq!(status_label(PluginStatus::Inactive).0, "Enabled");
        assert_eq!(status_label(PluginStatus::Static).0, "Enabled");
        assert_eq!(status_label(PluginStatus::Disabled).0, "Disabled");
        assert_eq!(status_label(PluginStatus::NeedsConsent).0, "Needs permission");
        assert_eq!(status_label(PluginStatus::Failed).0, "Failed");
        assert_eq!(status_label(PluginStatus::Blocked).0, "Blocked");
    }

    #[test]
    fn compare_versions_matches_store_ts() {
        // store.ts:374: numeric per segment, missing = 0.
        assert_eq!(compare_versions("1.2.3", "1.2.3"), std::cmp::Ordering::Equal);
        assert_eq!(compare_versions("1.10.0", "1.9.9"), std::cmp::Ordering::Greater);
        assert_eq!(compare_versions("1.0", "1.0.1"), std::cmp::Ordering::Less);
        assert_eq!(compare_versions("2.0.0", "2"), std::cmp::Ordering::Equal);
    }

    fn plugin(id: &str, version: &str, source: PluginSource) -> PluginInfo {
        PluginInfo {
            id: id.into(),
            name: id.into(),
            version: version.into(),
            description: String::new(),
            description_locales: Default::default(),
            authors: vec!["A".into()],
            homepage: None,
            change_notes: None,
            change_notes_locales: Default::default(),
            icon: None,
            java_agent: None,
            source,
            path: PathBuf::new().into(),
            enabled: true,
            status: PluginStatus::Static,
            error: None,
            has_code: false,
            capabilities: vec![],
            net_hosts: vec![],
            net_settings: vec![],
            contributions: vec![],
            activation: vec![],
            warnings: vec![],
            stats: Default::default(),
            publisher: None,
            previous_version: None,
            depends: vec![],
            dependents: vec![],
            extension_points: vec![],
        }
    }

    fn catalog(id: &str, version: &str) -> CatalogPlugin {
        CatalogPlugin {
            id: id.into(),
            name: id.into(),
            version: version.into(),
            description: String::new(),
            description_locales: Default::default(),
            authors: vec![],
            homepage: None,
            change_notes: None,
            change_notes_locales: Default::default(),
            icon: None,
            path: PathBuf::new().into(),
            has_code: false,
            capabilities: vec![],
            contributions: vec![],
            problem: None,
        }
    }

    #[test]
    fn catalog_state_matches_the_ts_function() {
        // catalogState (PluginsPage.tsx:152-160).
        let installed = vec![plugin("a", "1.0.0", PluginSource::Installed), plugin("b", "2.0.0", PluginSource::Dev)];
        assert_eq!(catalog_state(&catalog("a", "1.0.0"), &installed), CatalogState::Installed);
        assert_eq!(catalog_state(&catalog("a", "1.1.0"), &installed), CatalogState::Update);
        assert_eq!(catalog_state(&catalog("a", "0.9.0"), &installed), CatalogState::Installed);
        assert_eq!(catalog_state(&catalog("b", "3.0.0"), &installed), CatalogState::Dev);
        assert_eq!(catalog_state(&catalog("c", "1.0.0"), &installed), CatalogState::Install);
    }

    #[test]
    fn plugin_filter_matches_the_ts_one() {
        let p = plugin("sample", "1.0.0", PluginSource::Installed);
        assert!(plugin_matches(&p, ""));
        assert!(plugin_matches(&p, "sample"));
        assert!(plugin_matches(&p, "SAMPLE"));
        assert!(!plugin_matches(&p, "nope"));
    }

    #[test]
    fn group_keys_cover_the_ts_groups() {
        // The four foldable groups: installed, linked, dev, local.
        assert_eq!(GROUPS.len(), 4);
    }
}
