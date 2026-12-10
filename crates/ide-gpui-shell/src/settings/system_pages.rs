//! Settings pages with entity bodies for the System Settings, Notifications,
//! Python interpreters and Inspections groups: HTTP Proxy (httpProxy.tsx),
//! Settings Sync (settingsSync.tsx), Notifications (behavior.tsx:1272),
//! All Interpreters (PythonInterpretersPage.tsx) and the inspection
//! profile rows (InspectionsBody.tsx:114). Row-shaped slices of these
//! pages stay on the row model; each custom page commits whole keys
//! through the same `settings_set` route the row pages use.

use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Hsla, InteractiveElement, KeyDownEvent,
    ParentElement, Render, Stateful, Styled, Window, div, px,
};
use ide_core::inspection_settings::CustomInspectionProfile;
use ide_core::proxy_settings::{ProxyKind, ProxyMode};
use ide_core::settings::{NotificationGroupSettings, ProxySettings, Settings};

use ide_gpui::platform::i18n::{self, TextCatalogs};
use std::collections::BTreeMap;

use ide_workspace::settings::SettingsScope;

// ---------------------------------------------------------------------------
// Plain data (the TS model ported).

/// The notification groups the Notifications page lists
/// (notificationStore.ts:33 NOTIFICATION_GROUPS), in order.
pub const NOTIFICATION_GROUPS: &[(&str, &str)] = &[
    ("system", "System Messages"),
    ("lsp", "Language Servers"),
    ("vcs", "Version Control"),
    ("run", "Run and Debug"),
    ("tools", "External Tools"),
    ("search", "Find in Files"),
    ("plugins", "Plugins"),
    ("terminal", "Terminal"),
    ("updates", "IDE Updates"),
    ("distractionFree", "Distraction Free Mode"),
];

/// The proxy modes as stored (httpProxy.tsx:22 MODES via ProxyMode's tags).
pub const PROXY_MODES: &[&str] = &["none", "auto", "manual"];

/// The proxy kinds as stored (httpProxy.tsx:32 KINDS via ProxyKind's tags).
pub const PROXY_KINDS: &[&str] = &["http", "socks"];

fn mode_text(mode: ProxyMode) -> &'static str {
    match mode {
        ProxyMode::None => "none",
        ProxyMode::Auto => "auto",
        ProxyMode::Manual => "manual",
    }
}

fn kind_text(kind: ProxyKind) -> &'static str {
    match kind {
        ProxyKind::Http => "http",
        ProxyKind::Socks => "socks",
    }
}

/// The two profile levels (inspections.ts ProfileLevel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileLevel {
    Ide,
    Project,
}

/// One profile the Inspections page offers (inspections.ts:170 ProfileEntry).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileEntry {
    /// `default`, `project`, or a copy as `ide:<key>` / `project:<key>`.
    pub id: String,
    pub label: String,
    pub level: ProfileLevel,
}

/// Where a profile id lives: its level, and its key among that level's
/// copies (None for the two defaults) (inspections.ts:113 profileLocation).
pub fn profile_location(id: &str) -> (ProfileLevel, Option<&str>) {
    if id == "project" {
        return (ProfileLevel::Project, None);
    }
    match id.split_once(':') {
        Some(("ide", key)) => (ProfileLevel::Ide, Some(key)),
        Some(("project", key)) => (ProfileLevel::Project, Some(key)),
        _ => (ProfileLevel::Ide, None),
    }
}

/// The label of profile `id` (inspections.ts:140 profileLabel).
pub fn profile_label(settings: &Settings, id: &str) -> String {
    let (level, key) = profile_location(id);
    match key {
        None => match level {
            ProfileLevel::Ide => "Default".into(),
            ProfileLevel::Project => "Project Default".into(),
        },
        Some(key) => {
            let map = if level == ProfileLevel::Ide {
                &settings.inspections.ide_profiles
            } else {
                &settings.inspections.project_profiles
            };
            map.get(key).map(|p| p.name.clone()).unwrap_or_else(|| id.to_string())
        }
    }
}

/// Whether profile `id` exists here (inspections.ts:129 profileExists).
pub fn profile_exists(settings: &Settings, id: &str, has_project: bool) -> bool {
    if id == "default" {
        return true;
    }
    let (level, key) = profile_location(id);
    let Some(key) = key else {
        return id == "project" && has_project;
    };
    let map = if level == ProfileLevel::Ide {
        &settings.inspections.ide_profiles
    } else {
        if !has_project {
            return false;
        }
        &settings.inspections.project_profiles
    };
    map.contains_key(key)
}

/// The profile chosen, if it exists here; else `Default`
/// (inspections.ts:136 effectiveProfileId).
pub fn effective_profile_id(settings: &Settings, has_project: bool) -> String {
    if profile_exists(settings, &settings.inspections.profile, has_project) {
        settings.inspections.profile.clone()
    } else {
        "default".into()
    }
}

/// Profiles to choose from: project level first (with a project), then IDE
/// level; copies by name (inspections.ts:159 listProfiles).
pub fn list_profiles(settings: &Settings, has_project: bool) -> Vec<ProfileEntry> {
    let mut out = Vec::new();
    if has_project {
        out.push(ProfileEntry { id: "project".into(), label: "Project Default".into(), level: ProfileLevel::Project });
        for (key, p) in &settings.inspections.project_profiles {
            out.push(ProfileEntry {
                id: format!("project:{key}"),
                label: p.name.clone(),
                level: ProfileLevel::Project,
            });
        }
    }
    out.push(ProfileEntry { id: "default".into(), label: "Default".into(), level: ProfileLevel::Ide });
    let mut ide: Vec<ProfileEntry> = settings
        .inspections
        .ide_profiles
        .iter()
        .map(|(key, p)| ProfileEntry { id: format!("ide:{key}"), label: p.name.clone(), level: ProfileLevel::Ide })
        .collect();
    ide.sort_by_key(|a| a.label.to_lowercase());
    out.extend(ide);
    out
}

/// A fresh storage key for a copy named `name` (inspections.ts:191 newProfileKey).
fn new_profile_key(name: &str, existing: &BTreeMap<String, CustomInspectionProfile>) -> String {
    let slug: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let slug = slug.trim_matches('-').to_string();
    let slug = if slug.is_empty() { "profile".to_string() } else { slug };
    if !existing.contains_key(&slug) {
        return slug;
    }
    for i in 2.. {
        let key = format!("{slug}-{i}");
        if !existing.contains_key(&key) {
            return key;
        }
    }
    unreachable!()
}

/// A key event that activates a row (enter or space).
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

const FIELD_HEIGHT: f32 = 28.0;

/// One page button (the MappingsPage toolbar_button's shape).
fn page_button(
    cx: &App,
    id: SharedString,
    label: &'static str,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let tx = i18n::text_catalogs(cx);
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(tx.tx(label, &[]))
        .tab_index(0)
        .h(px(IslandsTheme::SPACING.four))
        .px(px(IslandsTheme::SPACING.three))
        .flex()
        .items_center()
        .rounded(px(IslandsTheme::RADIUS.control))
        .text_color(if disabled { theme.ink_faint() } else { theme.ink_secondary() })
        .when(!disabled, |b| {
            b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                .on_click(move |e, window, cx| on_click(e, window, cx))
        })
        .child(
            Label::new(tx.tx(label, &[]))
                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small)),
        )
}

/// Builds a text input state prefilled with `value`.
fn value_input(value: &str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx);
        state.set_value(value.to_string(), window, cx);
        state
    })
}

/// value_input plus a placeholder (the TS fields' placeholder props).
fn value_input_with_placeholder(
    value: &str,
    placeholder: &str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx);
        state.set_value(value.to_string(), window, cx);
        state.set_placeholder(placeholder.to_string(), window, cx);
        state
    })
}

const CHEVRON_DOWN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
const CHEVRON_RIGHT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;

/// The event every page here emits. The window owns the host runtime: it
/// persists `Commit` keys, runs the Sync Now / Check Connection host calls
/// and answers the interpreter queries.
#[derive(Clone, Debug, PartialEq)]
pub enum SystemPageEvent {
    /// Persist `key` (raw JSON) at `scope`.
    Commit(SettingsScope, String, String),
    /// The local-changes query (settings_sync_has_local_changes).
    QueryLocalChanges,
    /// Sync Now (settings_sync.tsx SyncNowRow's file.syncSettings).
    SyncNow,
    /// Check connection with the proxy as edited and the URL
    /// (httpProxy.tsx check).
    CheckConnection(ProxySettings, String),
    /// Refresh the detected interpreters (sdk_detect).
    DetectInterpreters,
    /// The Add Interpreter button (PythonInterpretersPage.tsx:132): the
    /// window opens the AddInterpreterOverlay.
    AddInterpreter,
    /// Duplicate / Copy / Rename on the Inspections page opened its name
    /// dialog at `level` with the suggested name.
    ProfileNameDialog(ProfileNameMode, ProfileLevel),
    /// The name dialog's Cancel.
    ProfileNameCancel,
    /// The name dialog's OK.
    ProfileNameConfirm,
    /// Remove the selected interpreter.
    RemoveInterpreter,
    /// Refresh the Language Servers page's tool list (tools_list), then
    /// ask for updates (tools_updates).
    ToolsList,
    /// Install (or reinstall) the tool (tools_install); `request` is the
    /// streaming id the Cancel button calls cancel_request with.
    ToolsInstall(String),
    /// Cancel the running install `request` (Host::cancel_request).
    ToolsCancel(ide_core::RequestId),
    /// Remove the tool the IDE installed (tools_uninstall).
    ToolsUninstall(String),
    /// Browse for the selected server's executable (chooseExecutable): the
    /// window owns the platform file prompt and commits the picked path.
    BrowseServerExecutable(String),
    /// Refresh the .NET page's SDK status (sdk_dotnet_status).
    DotnetStatus,
    /// Pin the SDK version in the project's global.json (sdk_dotnet_pin).
    DotnetPin(String),
    /// Refresh the Web Server page's status row (webServerStatus).
    WebServerLoad,
    /// The status row's answer (webServer.tsx useStatus's load).
    WebServerStatus(Result<ide_core::settings::WebServerStatus, String>),
    /// Start/Stop Web Server (web_server_start / web_server_stop).
    WebServerToggle,
    /// Open in Browser (web_open of the running server's url).
    WebServerOpenUrl(String),
}

/// One language row of the Language Servers page: the tools that serve it
/// and what is missing (LanguageServersPage.tsx LanguageEntry).
#[derive(Clone, Debug)]
pub struct LanguageEntry {
    pub name: String,
    pub tools: Vec<ide_tools::ToolInfo>,
    /// Tools to install so the language works (a server with no available
    /// one, likewise a debugger).
    pub missing: Vec<ide_tools::ToolInfo>,
    /// ready / partial / none (LanguageServersPage.tsx state).
    pub ready: bool,
    pub partial: bool,
}

/// Which name dialog the Inspections page holds open
/// (InspectionsBody's duplicate/copy/rename).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileNameMode {
    /// Duplicate (a copy of the selected profile at its own level).
    Duplicate,
    /// Copy to the other level.
    CopyOther,
    /// Rename a copied profile.
    Rename,
}

// ---------------------------------------------------------------------------
// HTTP Proxy (httpProxy.tsx).

/// The Check connection flow's outcome (httpProxy.tsx CheckState).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckState {
    Idle,
    Running,
    Ok(String),
    Failed(String),
}

/// The staged proxy fields, one `settings_set` each on commit
/// (httpProxy.tsx:46 useProxy writes `proxy.<field>` per change).
pub struct HttpProxyPage {
    theme: IslandsTheme,
    proxy: ProxySettings,
    host_input: Entity<InputState>,
    no_proxy_input: Entity<InputState>,
    login_input: Entity<InputState>,
    /// The password reads back from the saved passwords, never settings.toml
    /// (proxy.rs take_proxy_password stores writes; reads refill it).
    password_input: Entity<InputState>,
    /// The Check connection URL field (CheckConnection's url state).
    url_input: Entity<InputState>,
    mode_select: Option<Entity<SelectState<Vec<String>>>>,
    kind_select: Option<Entity<SelectState<Vec<String>>>>,
    check_state: Option<CheckState>,
    focus_handle: FocusHandle,
}

impl HttpProxyPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let proxy = settings.proxy.clone();
        let mut this = Self {
            theme,
            host_input: value_input(&proxy.host, window, cx),
            no_proxy_input: value_input(&proxy.no_proxy, window, cx),
            login_input: value_input(&proxy.login, window, cx),
            password_input: value_input(&proxy.password, window, cx),
            url_input: value_input("http://", window, cx),
            mode_select: None,
            kind_select: None,
            check_state: None,
            focus_handle: cx.focus_handle(),
            proxy,
        };
        this.rebuild_selects(window, cx);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.proxy = settings.proxy.clone();
        for (input, value) in [
            (self.host_input.clone(), self.proxy.host.clone()),
            (self.no_proxy_input.clone(), self.proxy.no_proxy.clone()),
            (self.login_input.clone(), self.proxy.login.clone()),
            (self.password_input.clone(), self.proxy.password.clone()),
        ] {
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        }
        self.rebuild_selects(window, cx);
        cx.notify();
    }

    fn rebuild_selects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = mode_text(self.proxy.mode).to_string();
        let kind = kind_text(self.proxy.kind).to_string();
        let mode_select = cx.new(|cx| {
            let options: Vec<String> = PROXY_MODES.iter().map(|s| s.to_string()).collect();
            let selected = PROXY_MODES.iter().position(|c| *c == mode).unwrap_or(0);
            SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(selected)), window, cx)
        });
        cx.subscribe(&mode_select, |_, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(text)) = event {
                cx.emit(SystemPageEvent::Commit(
                    SettingsScope::Global,
                    "proxy.mode".into(),
                    serde_json::json!(text).to_string(),
                ));
            }
        })
        .detach();
        self.mode_select = Some(mode_select);
        let kind_select = cx.new(|cx| {
            let options: Vec<String> = PROXY_KINDS.iter().map(|s| s.to_string()).collect();
            let selected = PROXY_KINDS.iter().position(|c| *c == kind).unwrap_or(0);
            SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(selected)), window, cx)
        });
        cx.subscribe(&kind_select, |_, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(text)) = event {
                cx.emit(SystemPageEvent::Commit(
                    SettingsScope::Global,
                    "proxy.kind".into(),
                    serde_json::json!(text).to_string(),
                ));
            }
        })
        .detach();
        self.kind_select = Some(kind_select);
    }

    /// The Check connection run resolved (the status line).
    pub fn check_updated(&mut self, state: CheckState, cx: &mut Context<Self>) {
        self.check_state = Some(state);
        cx.notify();
    }

    /// The proxy as edited: the committed one with the staged text fields.
    fn staged(&self, cx: &Context<Self>) -> ProxySettings {
        let mut proxy = self.proxy.clone();
        proxy.host = self.host_input.read(cx).value().to_string();
        proxy.no_proxy = self.no_proxy_input.read(cx).value().to_string();
        proxy.login = self.login_input.read(cx).value().to_string();
        proxy.password = self.password_input.read(cx).value().to_string();
        proxy
    }

    /// Commits one text field (Enter): `proxy.<field>`.
    fn commit_text(&mut self, field: &'static str, input: &Entity<InputState>, cx: &mut Context<Self>) {
        let text = input.read(cx).value().to_string();
        cx.emit(SystemPageEvent::Commit(
            SettingsScope::Global,
            format!("proxy.{field}"),
            serde_json::json!(text).to_string(),
        ));
    }
}

impl EventEmitter<SystemPageEvent> for HttpProxyPage {}

impl Render for HttpProxyPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let manual = self.proxy.mode == ProxyMode::Manual;
        let auth = manual && self.proxy.authenticate;
        let staged = self.staged(cx);
        let problem = staged.problem();
        let mut page = div().id("http-proxy-page").flex().flex_col().gap(px(spacing.one));
        let mode_select = self.mode_select.clone();
        if let Some(select) = &mode_select {
            page = page.child(
                div()
                    .id("proxy-mode-row")
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(
                        div().w(px(220.0)).child(
                            Label::new(tx.tx("Proxy", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        ),
                    )
                    .child(Select::new(select).h(px(FIELD_HEIGHT))),
            );
        }
        let kind_select = self.kind_select.clone();
        if let Some(select) = &kind_select {
            page = page.child(
                div()
                    .id("proxy-kind-row")
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .when(!manual, |b| b.opacity(0.5))
                    .child(
                        div().w(px(220.0)).child(
                            Label::new(tx.tx("Proxy type", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        ),
                    )
                    .child(Select::new(select).h(px(FIELD_HEIGHT))),
            );
        }
        let text_row = |cx: &Context<Self>,
                        id: &'static str,
                        label: &'static str,
                        input: &Entity<InputState>,
                        field: &'static str,
                        disabled: bool|
         -> Stateful<Div> {
            let theme = theme.clone();
            let input = input.clone();
            let input_for_key = input.clone();
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .when(disabled, |b| b.opacity(0.5))
                .child(
                    div().w(px(220.0)).child(
                        Label::new(tx.tx(label, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .max_w(px(260.0))
                        .on_key_down(cx.listener(move |this: &mut HttpProxyPage, event: &KeyDownEvent, _, cx| {
                            if event.keystroke.key == "enter" {
                                this.commit_text(field, &input_for_key, cx);
                            }
                        }))
                        .child(
                            Input::new(&input)
                                .h(px(FIELD_HEIGHT))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui)),
                        ),
                )
        };
        page = page
            .child(text_row(cx, "proxy-host-row", "Host name", &self.host_input, "host", !manual))
            .child(text_row(cx, "proxy-no-proxy-row", "No proxy for", &self.no_proxy_input, "noProxy", !manual))
            .child(
                div()
                    .id("proxy-authenticate-row")
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .when(!manual, |b| b.opacity(0.5))
                    .child(
                        Checkbox::new(SharedString::from("proxy-authenticate"))
                            .label(tx.tx("Proxy authentication", &[]))
                            .checked(self.proxy.authenticate)
                            .on_click(cx.listener(|_, on: &bool, _, cx| {
                                cx.emit(SystemPageEvent::Commit(
                                    SettingsScope::Global,
                                    "proxy.authenticate".into(),
                                    serde_json::json!(on).to_string(),
                                ));
                            })),
                    ),
            )
            .child(text_row(cx, "proxy-login-row", "Login", &self.login_input, "login", !auth))
            .child(text_row(cx, "proxy-password-row", "Password", &self.password_input, "password", !auth));
        if let Some(problem) = &problem {
            page = page.child(
                div().id("proxy-problem").role(Role::Alert).child(
                    Label::new(problem.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                ),
            );
        }
        // Check connection (CheckConnection): URL field, button, status.
        let url_input = self.url_input.clone();
        let url = url_input.read(cx).value().to_string();
        let checking = matches!(self.check_state, Some(CheckState::Running));
        let staged_for_click = staged.clone();
        let mut check = div().id("proxy-check").flex().flex_col().gap(px(spacing.one));
        let check_row = div()
            .id("proxy-check-url-row")
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .child(
                div().flex_1().child(
                    Input::new(&url_input)
                        .h(px(FIELD_HEIGHT))
                        .bordered(true)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui)),
                ),
            )
            .child(page_button(
                cx,
                "proxy-check-button".into(),
                "Check connection",
                problem.is_some() || checking || url.trim().is_empty(),
                cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.emit(SystemPageEvent::CheckConnection(
                        staged_for_click.clone(),
                        url_input.read(cx).value().to_string(),
                    ));
                }),
            ));
        check = check.child(check_row);
        match &self.check_state {
            Some(CheckState::Running) => {
                check = check.child(
                    div().id("proxy-check-status").role(Role::Status).child(
                        Label::new(tx.tx("Connecting…", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
                );
            }
            Some(CheckState::Ok(status)) => {
                check = check.child(
                    div().id("proxy-check-status").role(Role::Status).child(
                        Label::new(tx.tx("Connection successful: {status}", &[("status", status.as_str())]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
                );
            }
            Some(CheckState::Failed(message)) => {
                check = check.child(
                    div().id("proxy-check-status").role(Role::Status).child(
                        Label::new(tx.tx("Problem with connection: {message}", &[("message", message.as_str())]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    ),
                );
            }
            _ => {}
        }
        page = page.child(check);
        page.track_focus(&self.focus_handle)
    }
}

// ---------------------------------------------------------------------------
// Settings Sync (settingsSync.tsx).

/// The Sync Now outcome (app/settingsSync.ts syncSettings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncState {
    Running,
    Done(String),
}

/// The Settings Sync page's Sync Now row and local-changes indicator
/// (settingsSync.tsx SyncNowRow). The repository and category toggles are
/// rows of the row model; this entity owns the button and the indicators.
pub struct SettingsSyncPage {
    theme: IslandsTheme,
    repository: String,
    /// The repository URL as applied (useAppliedSetting): the button stays
    /// disabled while a staged edit has not landed.
    applied_repository: String,
    local_changes: Option<bool>,
    sync_state: Option<SyncState>,
    focus_handle: FocusHandle,
}

impl SettingsSyncPage {
    pub fn new(settings: &Settings, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let repository = settings.settings_sync.repository.clone();
        cx.emit(SystemPageEvent::QueryLocalChanges);
        Self {
            theme,
            repository: repository.clone(),
            applied_repository: repository,
            local_changes: None,
            sync_state: None,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn settings_updated(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.repository = settings.settings_sync.repository.clone();
        cx.notify();
    }

    /// The local-changes query resolved (settings_sync_has_local_changes).
    pub fn local_changes_updated(&mut self, changed: Option<bool>, cx: &mut Context<Self>) {
        self.local_changes = changed;
        cx.notify();
    }

    /// The Sync Now run resolved.
    pub fn sync_updated(&mut self, state: SyncState, cx: &mut Context<Self>) {
        self.sync_state = Some(state);
        cx.notify();
    }
}

impl EventEmitter<SystemPageEvent> for SettingsSyncPage {}

impl Render for SettingsSyncPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let repository_empty = self.repository.trim().is_empty();
        let pending = self.repository.trim() != self.applied_repository.trim();
        let running = matches!(self.sync_state, Some(SyncState::Running));
        let mut page = div().id("settings-sync-page").flex().flex_col().gap(px(spacing.one));
        let mut sync_row = div().id("sync-now-row").flex().items_center().gap(px(spacing.two));
        sync_row = sync_row.child(page_button(
            cx,
            "sync-now-button".into(),
            "Sync Now",
            repository_empty || pending || running,
            cx.listener(|_, _: &ClickEvent, _, cx| {
                cx.emit(SystemPageEvent::SyncNow);
            }),
        ));
        if pending || repository_empty {
            let hint = if pending { "Apply the changes first." } else { "Enter a repository URL first." };
            sync_row = sync_row.child(
                Label::new(tx.tx(hint, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        page = page.child(sync_row);
        // The repository-holds-settings hint (settings_sync_now's needs_choice), like the
        // desktop app's sticky notification (settingsSync.ts's syncSettings).
        if let Some(SyncState::Done(text)) = &self.sync_state {
            page = page.child(
                div().id("sync-result").role(Role::Status).child(
                    Label::new(tx.tx(text, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                ),
            );
        }
        page.track_focus(&self.focus_handle)
    }
}

// ---------------------------------------------------------------------------
// Notifications (behavior.tsx:1272, NotificationGroups).

/// The Notifications page's per-group section (behavior.tsx:894
/// NotificationGroups): the group list left, the selected group's popup
/// type and tool-window log right. The global switches are rows of the row
/// model; this is the settings surface's first dynamic section.
pub struct NotificationsPage {
    theme: IslandsTheme,
    /// Group id → the settings entry; groups not listed use their default.
    groups: BTreeMap<String, NotificationGroupSettings>,
    /// The group whose detail shows (NotificationGroups' selection).
    selected: String,
    focus_handle: FocusHandle,
}

impl NotificationsPage {
    pub fn new(settings: &Settings, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let selected = NOTIFICATION_GROUPS.first().map(|(id, _)| id.to_string()).unwrap_or_default();
        Self { theme, groups: settings.notifications.groups.clone(), selected, focus_handle: cx.focus_handle() }
    }

    pub fn settings_updated(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.groups = settings.notifications.groups.clone();
        cx.notify();
    }

    /// The selected group's effective entry (notificationPrefs's default).
    fn entry(&self) -> NotificationGroupSettings {
        self.groups.get(&self.selected).cloned().unwrap_or_default()
    }

    /// Sends the next groups map (NotificationGroups update: an entry that
    /// matches the defaults is dropped again, the TS delete's convention).
    fn set_entry(&mut self, entry: NotificationGroupSettings, cx: &mut Context<Self>) {
        let mut groups = self.groups.clone();
        if entry.display == "balloon" && entry.log {
            groups.remove(&self.selected);
        } else {
            groups.insert(self.selected.clone(), entry);
        }
        let raw = serde_json::to_string(&groups).unwrap_or_else(|_| "{}".into());
        self.groups = groups;
        cx.emit(SystemPageEvent::Commit(SettingsScope::Global, "notifications.groups".into(), raw));
    }
}

impl EventEmitter<SystemPageEvent> for NotificationsPage {}

impl Render for NotificationsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut page = div().id("notifications-page").flex().flex_col().gap(px(spacing.one));
        let mut list = div()
            .id("notification-group-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Notification groups", &[]))
            .flex()
            .flex_col()
            .gap(px(spacing.half));
        for (id, title) in NOTIFICATION_GROUPS {
            let on = self.selected == *id;
            let id_owned = *id;
            let mut row = div()
                .id(SharedString::from(format!("notification-group-{id}")))
                .role(Role::Button)
                .aria_label(tx.tx(title, &[]))
                .tab_index(0)
                .h(px(24.0))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .rounded(px(IslandsTheme::RADIUS.small))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.selected = id_owned.to_string();
                    cx.notify();
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    if key_activates(event) {
                        this.selected = id_owned.to_string();
                        cx.notify();
                    }
                }))
                .child(
                    Label::new(tx.tx(title, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if on { theme.ink() } else { theme.ink_secondary() }),
                );
            if on {
                row = row.bg(theme.palette.bg_tree_selected);
            } else {
                row = row.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            list = list.child(row);
        }
        page = page.child(list);
        let selected_title = NOTIFICATION_GROUPS
            .iter()
            .find(|(id, _)| *id == self.selected)
            .map(|(_, title)| *title)
            .unwrap_or("System Messages");
        let entry = self.entry();
        let mut detail = div()
            .id(SharedString::from(format!("notification-detail-{}", self.selected)))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .child(
                Label::new(tx.tx(selected_title, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            );
        let mut popup = div().id("notification-popup-type").flex().items_center().gap(px(spacing.two));
        popup = popup.child(
            div().w(px(220.0)).child(
                Label::new(tx.tx("Popup type", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            ),
        );
        for (choice, label) in [("balloon", "Balloon"), ("sticky", "Sticky balloon"), ("none", "No popup")] {
            let on = entry.display == choice;
            let mut radio = div()
                .id(SharedString::from(format!("notification-display-{choice}")))
                .role(Role::RadioButton)
                .aria_selected(on)
                .tab_index(0)
                .px(px(spacing.two))
                .h(px(24.0))
                .flex()
                .items_center()
                .rounded(px(IslandsTheme::RADIUS.control))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let mut entry = this.entry();
                    entry.display = choice.to_string();
                    this.set_entry(entry, cx);
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    if key_activates(event) {
                        let mut entry = this.entry();
                        entry.display = choice.to_string();
                        this.set_entry(entry, cx);
                    }
                }))
                .child(
                    Label::new(tx.tx(label, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if on { theme.ink() } else { theme.ink_secondary() }),
                );
            if on {
                radio = radio.bg(theme.palette.bg_active);
            } else {
                radio = radio.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            popup = popup.child(radio);
        }
        detail = detail.child(popup);
        detail = detail.child(
            Checkbox::new(SharedString::from("notification-log"))
                .label(tx.tx("Show in tool window", &[]))
                .checked(entry.log)
                .on_click(cx.listener(|this, on: &bool, _, cx| {
                    let mut entry = this.entry();
                    entry.log = *on;
                    this.set_entry(entry, cx);
                })),
        );
        page = page.child(detail);
        page.track_focus(&self.focus_handle)
    }
}

// ---------------------------------------------------------------------------
// All Interpreters (PythonInterpretersPage.tsx).

/// One interpreter row the page lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterpreterRow {
    pub path: String,
    pub name: String,
    /// Where it was found (sdk_detect's source) or "added".
    pub source: String,
    /// The row came from languages.python.interpreters, not detection.
    pub added: bool,
}

/// The detected plus the added interpreters, hidden ones removed
/// (interpreters.ts usePythonInterpreters).
pub fn interpreter_rows(detected: &[InterpreterRow], added: &[String], hidden: &[String]) -> Vec<InterpreterRow> {
    let same = |a: &str, b: &str| a.trim_end_matches('/').eq_ignore_ascii_case(b.trim_end_matches('/'));
    let mut rows: Vec<InterpreterRow> = Vec::new();
    for row in detected {
        if hidden.iter().any(|h| same(h, &row.path)) {
            continue;
        }
        rows.push(row.clone());
    }
    for path in added {
        if hidden.iter().any(|h| same(h, path)) || rows.iter().any(|r| same(&r.path, path)) {
            continue;
        }
        let name = std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        rows.push(InterpreterRow { path: path.clone(), name, source: "added".into(), added: true });
    }
    rows
}

/// The All Interpreters page: detected interpreters plus the added ones,
/// selection, add / remove / refresh.
pub struct InterpretersPage {
    theme: IslandsTheme,
    rows: Vec<InterpreterRow>,
    selected: Option<String>,
    current: String,
    hidden: Vec<String>,
    added: Vec<String>,
    loading: bool,
    focus_handle: FocusHandle,
}

impl InterpretersPage {
    pub fn new(settings: &Settings, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        cx.emit(SystemPageEvent::DetectInterpreters);
        Self {
            theme,
            rows: Vec::new(),
            selected: None,
            current: settings.languages.python.interpreter.clone(),
            hidden: settings.languages.python.hidden_interpreters.clone(),
            added: settings.languages.python.interpreters.clone(),
            loading: true,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn settings_updated(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.current = settings.languages.python.interpreter.clone();
        self.hidden = settings.languages.python.hidden_interpreters.clone();
        self.added = settings.languages.python.interpreters.clone();
        cx.notify();
    }

    /// sdk_detect resolved (the refresh): the rows rebuild from the
    /// detected list plus the added settings.
    pub fn detection_updated(&mut self, detected: Vec<InterpreterRow>, cx: &mut Context<Self>) {
        self.rows = interpreter_rows(&detected, &self.added, &self.hidden);
        self.loading = false;
        if self.selected.as_ref().is_some_and(|p| !self.rows.iter().any(|r| &r.path == p)) {
            self.selected = self.rows.first().map(|r| r.path.clone());
        }
        cx.notify();
    }

    fn commit_list(&mut self, key: &'static str, list: Vec<String>, cx: &mut Context<Self>) {
        let raw = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
        cx.emit(SystemPageEvent::Commit(SettingsScope::Global, key.into(), raw));
    }

    /// Remove Interpreter (remove): the path joins hiddenInterpreters and
    /// leaves interpreters; the project interpreter falls back to its
    /// empty auto-detect when it was the one removed.
    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.selected.clone() else { return };
        let mut hidden = self.hidden.clone();
        if !hidden.contains(&path) {
            hidden.push(path.clone());
        }
        let added: Vec<String> = self.added.iter().filter(|p| **p != path).cloned().collect();
        self.commit_list("languages.python.hiddenInterpreters", hidden.clone(), cx);
        self.commit_list("languages.python.interpreters", added.clone(), cx);
        self.hidden = hidden;
        self.added = added;
        if self.current.trim() == path {
            self.commit_list("languages.python.interpreter", Vec::new(), cx);
        }
        self.selected = None;
        cx.notify();
    }
}

impl EventEmitter<SystemPageEvent> for InterpretersPage {}

impl Render for InterpretersPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut page = div().id("interpreters-page").flex().flex_col().gap(px(spacing.one));
        let mut toolbar = div()
            .id("interpreters-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("Interpreters", &[]))
            .flex()
            .gap(px(spacing.half));
        toolbar = toolbar
            .child(page_button(
                cx,
                "interpreters-add".into(),
                "Add Interpreter…",
                false,
                cx.listener(|_, _: &ClickEvent, _, cx| {
                    cx.emit(SystemPageEvent::AddInterpreter);
                }),
            ))
            .child(page_button(
                cx,
                "interpreters-remove".into(),
                "Remove Interpreter",
                self.selected.is_none(),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    cx.emit(SystemPageEvent::RemoveInterpreter);
                    this.remove_selected(cx);
                }),
            ))
            .child(page_button(
                cx,
                "interpreters-refresh".into(),
                "Refresh Interpreters",
                false,
                cx.listener(|_, _: &ClickEvent, _, cx| {
                    cx.emit(SystemPageEvent::DetectInterpreters);
                }),
            ));
        page = page.child(toolbar);
        let mut list = div()
            .id("interpreters-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Interpreters", &[]))
            .flex()
            .flex_col()
            .gap(px(spacing.half));
        if self.loading {
            list = list.child(
                Label::new(tx.tx("Detecting interpreters", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for row in &self.rows {
            let on = self.selected.as_ref() == Some(&row.path);
            let current = self.current.trim() == row.path;
            let path = row.path.clone();
            let path_for_key = path.clone();
            let mut item = div()
                .id(SharedString::from(format!("interpreter-row-{}", row.path)))
                .role(Role::Button)
                .aria_label(SharedString::from(row.path.clone()))
                .tab_index(0)
                .h(px(26.0))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .rounded(px(IslandsTheme::RADIUS.small))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.selected = Some(path.clone());
                    cx.notify();
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    if key_activates(event) {
                        this.selected = Some(path_for_key.clone());
                        cx.notify();
                    }
                }))
                .child(
                    Label::new(SharedString::from(row.name.clone()))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if current { theme.ink() } else { theme.ink_secondary() }),
                )
                .child(
                    div().flex_1().child(
                        Label::new(SharedString::from(row.path.clone()))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
                );
            if current {
                item = item.child(
                    Label::new(tx.tx("Project interpreter", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            }
            if on {
                item = item.bg(theme.palette.bg_tree_selected);
            } else {
                item = item.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            list = list.child(item);
        }
        page = page.child(list);
        page.track_focus(&self.focus_handle)
    }
}

// ---------------------------------------------------------------------------
// Inspections profile rows (InspectionsBody.tsx:114).

/// The Inspections page's profile operations: selection, Duplicate, Copy to
/// the other level and Rename. The per-inspection severity tree stays out
/// (the lane's non-goal).
pub struct InspectionsPage {
    theme: IslandsTheme,
    settings: ide_core::inspection_settings::InspectionSettings,
    has_project: bool,
    /// The name field of the open Duplicate / Rename dialog.
    name_input: Option<Entity<InputState>>,
    name_mode: Option<(ProfileNameMode, ProfileLevel)>,
    focus_handle: FocusHandle,
}

impl InspectionsPage {
    pub fn new(settings: &Settings, has_project: bool, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        Self {
            theme,
            settings: settings.inspections.clone(),
            has_project,
            name_input: None,
            name_mode: None,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn settings_updated(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.settings = settings.inspections.clone();
        cx.notify();
    }

    /// The profile in effect (effectiveProfileId).
    fn profile_id(&self) -> String {
        effective_profile_id(&self.wrap(), self.has_project)
    }

    fn wrap(&self) -> Settings {
        let mut settings = Settings::default();
        settings.inspections = self.settings.clone();
        settings
    }

    fn commit_at(&mut self, scope: SettingsScope, key: &'static str, value: serde_json::Value, cx: &mut Context<Self>) {
        let raw = value.to_string();
        cx.emit(SystemPageEvent::Commit(scope, key.into(), raw));
    }

    fn profiles_field(level: ProfileLevel) -> (&'static str, SettingsScope) {
        match level {
            ProfileLevel::Project => ("inspections.projectProfiles", SettingsScope::Project),
            ProfileLevel::Ide => ("inspections.ideProfiles", SettingsScope::Global),
        }
    }

    /// The dialog's OK: copies or renames (inspectionsModel.ts copyProfile
    /// / renameProfile).
    fn commit_name(&mut self, cx: &mut Context<Self>) {
        let Some((mode, level)) = self.name_mode else { return };
        let Some(input) = self.name_input.clone() else { return };
        let name = input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let profile_id = self.profile_id();
        match mode {
            ProfileNameMode::Duplicate | ProfileNameMode::CopyOther => {
                // copyProfile: the copy's overrides come from the selected
                // profile, and the copy becomes the chosen profile.
                let overrides = self.overrides_of(&profile_id);
                let (field, scope) = Self::profiles_field(level);
                let mut map = match level {
                    ProfileLevel::Project => self.settings.project_profiles.clone(),
                    ProfileLevel::Ide => self.settings.ide_profiles.clone(),
                };
                let key = new_profile_key(&name, &map);
                map.insert(key.clone(), CustomInspectionProfile { name, overrides });
                self.settings.profile = match level {
                    ProfileLevel::Project => format!("project:{key}"),
                    ProfileLevel::Ide => format!("ide:{key}"),
                };
                self.commit_at(scope, field, serde_json::to_value(&map).unwrap_or_default(), cx);
                self.commit_at(scope, "inspections.profile", serde_json::json!(self.settings.profile.clone()), cx);
            }
            ProfileNameMode::Rename => {
                // renameProfile: only a copied profile has its own name.
                let (_, key) = profile_location(&profile_id);
                let Some(key) = key else { return };
                let (field, scope) = Self::profiles_field(level);
                let mut map = match level {
                    ProfileLevel::Project => self.settings.project_profiles.clone(),
                    ProfileLevel::Ide => self.settings.ide_profiles.clone(),
                };
                let Some(existing) = map.get_mut(key) else { return };
                existing.name = name;
                self.commit_at(scope, field, serde_json::to_value(&map).unwrap_or_default(), cx);
            }
        }
        self.name_mode = None;
        self.name_input = None;
        cx.notify();
    }

    /// overridesOf: the selected profile's override map.
    fn overrides_of(&self, id: &str) -> BTreeMap<String, ide_core::inspection_settings::InspectionOverride> {
        let (level, key) = profile_location(id);
        match key {
            None => match level {
                ProfileLevel::Project => self.settings.project.clone(),
                ProfileLevel::Ide => self.settings.default.clone(),
            },
            Some(key) => {
                let map = match level {
                    ProfileLevel::Project => &self.settings.project_profiles,
                    ProfileLevel::Ide => &self.settings.ide_profiles,
                };
                map.get(key).map(|p| p.overrides.clone()).unwrap_or_default()
            }
        }
    }

    /// Opens the Duplicate / Copy / Rename dialog with its suggested name.
    pub fn name_dialog_requested(
        &mut self,
        mode: ProfileNameMode,
        level: ProfileLevel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = profile_label(&self.wrap(), &self.profile_id());
        let initial = match mode {
            ProfileNameMode::Rename => label,
            _ => format!("{label} copy"),
        };
        self.name_mode = Some((mode, level));
        self.name_input = Some(value_input(&initial, window, cx));
        cx.notify();
    }

    /// The dialog's Cancel.
    pub fn name_dialog_cancelled(&mut self, cx: &mut Context<Self>) {
        self.name_mode = None;
        self.name_input = None;
        cx.notify();
    }
}

impl EventEmitter<SystemPageEvent> for InspectionsPage {}

impl Render for InspectionsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let profile_id = self.profile_id();
        let entries = list_profiles(&self.wrap(), self.has_project);
        let (level, is_copy) = {
            let (level, key) = profile_location(&profile_id);
            (level, key.is_some())
        };
        let other_level = if level == ProfileLevel::Ide { ProfileLevel::Project } else { ProfileLevel::Ide };
        let mut page = div().id("inspections-page").flex().flex_col().gap(px(spacing.one));
        // The profile row (InspectionsBody.tsx:243 profileRow).
        let mut profile_row = div().id("inspection-profile-row").flex().items_center().gap(px(spacing.two));
        profile_row = profile_row.child(
            div().w(px(220.0)).child(
                Label::new(tx.tx("Inspection profile", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            ),
        );
        let mut options = div().id("inspection-profile-options").flex().flex_col().gap(px(spacing.half));
        for entry in &entries {
            let on = entry.id == profile_id;
            let id = entry.id.clone();
            let id_for_key = id.clone();
            let mut radio = div()
                .id(SharedString::from(format!("inspection-profile-{id}")))
                .role(Role::RadioButton)
                .aria_selected(on)
                .aria_label(tx.tx(&entry.label, &[]))
                .tab_index(0)
                .h(px(24.0))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .rounded(px(IslandsTheme::RADIUS.control))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.commit_at(SettingsScope::Global, "inspections.profile", serde_json::json!(id.clone()), cx);
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    if key_activates(event) {
                        this.commit_at(
                            SettingsScope::Global,
                            "inspections.profile",
                            serde_json::json!(id_for_key.clone()),
                            cx,
                        );
                    }
                }))
                .child(
                    Label::new(tx.tx(&entry.label, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if on { theme.ink() } else { theme.ink_secondary() }),
                );
            if on {
                radio = radio.bg(theme.palette.bg_active);
            } else {
                radio = radio.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            options = options.child(radio);
        }
        profile_row = profile_row.child(options);
        page = page.child(profile_row);
        // The profile operations as rows (InspectionsBody's gear menu).
        let mut ops = div().id("inspection-profile-ops").flex().gap(px(spacing.two)).py(px(spacing.half));
        ops = ops
            .child(page_button(
                cx,
                "inspection-duplicate".into(),
                "Duplicate…",
                false,
                cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.emit(SystemPageEvent::ProfileNameDialog(ProfileNameMode::Duplicate, level));
                }),
            ))
            .child(page_button(
                cx,
                "inspection-copy-other".into(),
                if other_level == ProfileLevel::Project { "Copy to Project…" } else { "Copy to IDE…" },
                other_level == ProfileLevel::Project && !self.has_project,
                cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.emit(SystemPageEvent::ProfileNameDialog(ProfileNameMode::CopyOther, other_level));
                }),
            ))
            .child(page_button(
                cx,
                "inspection-rename".into(),
                "Rename…",
                !is_copy,
                cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.emit(SystemPageEvent::ProfileNameDialog(ProfileNameMode::Rename, level));
                }),
            ));
        page = page.child(ops);
        // The Duplicate / Rename name dialog (NameDialogState).
        if let Some(input) = &self.name_input {
            let dialog = div()
                .id("inspection-name-dialog")
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    div().w(px(220.0)).child(
                        Label::new(tx.tx("Name:", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .max_w(px(260.0))
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                            if event.keystroke.key == "enter" {
                                this.commit_name(cx);
                            }
                        }))
                        .child(
                            Input::new(input)
                                .h(px(FIELD_HEIGHT))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui)),
                        ),
                )
                .child(page_button(
                    cx,
                    "inspection-name-ok".into(),
                    "OK",
                    false,
                    cx.listener(|this, _: &ClickEvent, _, cx| this.commit_name(cx)),
                ))
                .child(page_button(
                    cx,
                    "inspection-name-cancel".into(),
                    "Cancel",
                    false,
                    cx.listener(|this, _: &ClickEvent, _, cx| this.name_dialog_cancelled(cx)),
                ));
            page = page.child(dialog);
        }
        page.track_focus(&self.focus_handle)
    }
}

// ---------------------------------------------------------------------------
// TODO (TodoSettingsPage.tsx).

/// Settings › Editor › TODO (TodoSettingsPage.tsx): matching options,
/// the pattern rows, the filter rows. Pattern and filter edits write
/// through the todo store (todo.ts updateTodoSettings), the same value the
/// tool window reads, so the page needs no Commit round trip.
pub struct TodoSettingsPage {
    theme: IslandsTheme,
    settings: crate::todo::settings::TodoSettings,
    /// The filter dialog's name field and the filter being edited
    /// (TodoFilterDialog); None = no dialog.
    dialog: Option<(String, Entity<InputState>)>,
    /// The pattern ids picked in the open dialog.
    dialog_patterns: std::collections::BTreeSet<String>,
    focus_handle: FocusHandle,
}

/// The pattern colours, TodoSettingsPage.tsx COLORS: the label stays the
/// catalog colour name, the value is the var(--*) storage form.
const TODO_COLORS: [(&str, &str); 6] = [
    ("Blue", "var(--info)"),
    ("Red", "var(--danger)"),
    ("Yellow", "var(--warning)"),
    ("Green", "var(--success)"),
    ("Violet", "var(--syn-annotation)"),
    ("Grey", "var(--fg-muted)"),
];

impl TodoSettingsPage {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        Self {
            theme,
            settings: crate::todo::settings::store().get(),
            dialog: None,
            dialog_patterns: Default::default(),
            focus_handle: cx.focus_handle(),
        }
    }

    /// Persists a settings patch (updateTodoSettings) and re-reads it.
    fn patch(&mut self, patch: impl FnOnce(&mut crate::todo::settings::TodoSettings), cx: &mut Context<Self>) {
        let next = crate::todo::settings::store().update(patch);
        self.settings = next;
        cx.notify();
    }

    /// Replaces the patterns, dropping deleted ids from every filter
    /// (TodoSettingsPage.tsx replacePatterns).
    fn replace_patterns(&mut self, patterns: Vec<crate::todo::settings::TodoPattern>, cx: &mut Context<Self>) {
        let valid: std::collections::BTreeSet<String> = patterns.iter().map(|p| p.id.clone()).collect();
        let filters = self
            .settings
            .filters
            .iter()
            .map(|filter| {
                let pattern_ids: Vec<String> =
                    filter.pattern_ids.iter().filter(|id| valid.contains(*id)).cloned().collect();
                if pattern_ids.len() == filter.pattern_ids.len() {
                    filter.clone()
                } else {
                    let mut next = filter.clone();
                    next.pattern_ids = pattern_ids;
                    next
                }
            })
            .collect();
        self.patch(
            |s| {
                s.patterns = patterns;
                s.filters = filters;
            },
            cx,
        );
    }

    /// Patches one pattern (TodoSettingsPage.tsx patch).
    fn patch_pattern(
        &mut self,
        id: &str,
        pattern_patch: impl FnMut(&mut crate::todo::settings::TodoPattern),
        cx: &mut Context<Self>,
    ) {
        let mut patterns = self.settings.patterns.clone();
        let mut pattern_patch = pattern_patch;
        for pattern in &mut patterns {
            if pattern.id == id {
                pattern_patch(pattern);
            }
        }
        self.patch(|s| s.patterns = patterns, cx);
    }

    /// Opens the Add / Edit TODO Filter dialog (TodoFilterDialog).
    fn open_filter_dialog(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self.settings.filters.iter().find(|f| Some(&f.id) == id.as_ref());
        let name = existing.map(|f| f.name.clone()).unwrap_or_default();
        let picked: std::collections::BTreeSet<String> =
            existing.map(|f| f.pattern_ids.iter().cloned().collect()).unwrap_or_default();
        let input = value_input(&name, window, cx);
        self.dialog = Some((id.unwrap_or_default(), input));
        self.dialog_patterns = picked;
        cx.notify();
    }

    /// The dialog's OK: a new filter inserts, an edit replaces
    /// (TodoFilterDialog onSave).
    fn confirm_filter_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, input)) = self.dialog.clone() else { return };
        let name = input.read(cx).value().trim().to_string();
        if name.is_empty() || self.dialog_patterns.is_empty() {
            return;
        }
        let duplicate = self.settings.filters.iter().any(|f| f.id != id && f.name == name);
        if duplicate {
            return;
        }
        let filter =
            crate::todo::settings::TodoFilter { id, name, pattern_ids: self.dialog_patterns.iter().cloned().collect() };
        self.patch(
            |s| {
                if let Some(existing) = s.filters.iter_mut().find(|f| f.id == filter.id) {
                    *existing = filter.clone();
                } else {
                    s.filters.push(filter.clone());
                }
            },
            cx,
        );
        self.dialog = None;
        self.dialog_patterns.clear();
        window.prevent_default();
        cx.notify();
    }

    fn cancel_filter_dialog(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.dialog_patterns.clear();
        cx.notify();
    }
}

impl Render for TodoSettingsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut page = div().id("todo-settings-page").flex().flex_col().gap(px(spacing.one));
        // The matching options (TodoSettingsPage.tsx options block).
        page = page.child(
            div()
                .id("todo-options")
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    Checkbox::new(SharedString::from("todo-case-sensitive"))
                        .label(tx.tx("Case sensitive", &[]))
                        .checked(self.settings.case_sensitive)
                        .on_click(cx.listener(|this, on: &bool, _, cx| this.patch(|s| s.case_sensitive = *on, cx))),
                )
                .child(
                    Checkbox::new(SharedString::from("todo-comments-only"))
                        .label(tx.tx("Only in comments", &[]))
                        .checked(self.settings.comments_only)
                        .on_click(cx.listener(|this, on: &bool, _, cx| this.patch(|s| s.comments_only = *on, cx))),
                ),
        );
        // The Patterns header with its Add button (styles.header).
        page = page.child(
            div()
                .id("todo-patterns-header")
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    Label::new(tx.tx("Patterns", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.ink()),
                )
                .child(div().flex_1().child(page_button(
                    cx,
                    "todo-add-pattern".into(),
                    "Add Pattern",
                    false,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        // The TS id is a timestamp; a count works too.
                        let id = format!("p{}", this.settings.patterns.len() + 1);
                        let patterns = this
                            .settings
                            .patterns
                            .iter()
                            .cloned()
                            .chain([crate::todo::settings::TodoPattern {
                                id,
                                keyword: "NOTE".into(),
                                color: "var(--success)".into(),
                                enabled: true,
                            }])
                            .collect();
                        this.replace_patterns(patterns, cx);
                    }),
                ))),
        );
        // The pattern rows: enable, keyword, colour swatch, colour name,
        // remove. The keyword input and colour select of the TS row stay
        // static labels here: the port's row inputs ride the settings Commit
        // round trip, which the todo store does not use.
        let mut rows = Vec::new();
        for pattern in &self.settings.patterns {
            let id = pattern.id.clone();
            let enabled_id = id.clone();
            rows.push(
                div()
                    .id(SharedString::from(format!("todo-pattern-{}", pattern.id)))
                    .role(Role::ListItem)
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .h(px(FIELD_HEIGHT))
                    .child(
                        Checkbox::new(SharedString::from(format!("todo-pattern-enabled-{}", pattern.id)))
                            .label(pattern.keyword.clone())
                            .checked(pattern.enabled)
                            .on_click(cx.listener(move |this, on: &bool, _, cx| {
                                this.patch_pattern(&enabled_id, |p| p.enabled = *on, cx);
                            })),
                    )
                    .child(
                        Label::new(pattern.keyword.clone())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("todo-swatch-{}", pattern.id)))
                            .size(px(12.))
                            .rounded(px(2.))
                            .bg(theme.accent()),
                    )
                    .child(div().flex_1().flex().justify_end().child(page_button(
                        cx,
                        SharedString::from(format!("todo-remove-pattern-{}", pattern.id)),
                        "Remove Pattern",
                        false,
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            let remaining: Vec<_> =
                                this.settings.patterns.iter().filter(|p| p.id != id).cloned().collect();
                            this.replace_patterns(remaining, cx);
                        }),
                    ))),
            );
        }
        page = page
            .child(
                div()
                    .id("todo-pattern-list")
                    .role(Role::List)
                    .aria_label(tx.tx("TODO patterns", &[]))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .children(rows),
            )
            // Restore Defaults (TodoSettingsPage.tsx).
            .child(page_button(
                cx,
                "todo-restore-defaults".into(),
                "Restore Defaults",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let defaults = crate::todo::settings::default_patterns();
                    this.replace_patterns(defaults, cx);
                }),
            ));
        // The Filters header with its Add button.
        page = page.child(
            div()
                .id("todo-filters-header")
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    Label::new(tx.tx("Filters", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.ink()),
                )
                .child(div().flex_1().child(page_button(
                    cx,
                    "todo-add-filter".into(),
                    "Add TODO Filter",
                    false,
                    cx.listener(|this, _: &ClickEvent, window, cx| this.open_filter_dialog(None, window, cx)),
                ))),
        );
        let mut filter_rows = Vec::new();
        if self.settings.filters.is_empty() {
            filter_rows.push(
                div().id("todo-filters-empty").child(
                    Label::new(tx.tx("No TODO filters", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                ),
            );
        }
        for filter in &self.settings.filters {
            let id = filter.id.clone();
            let edit_id = filter.id.clone();
            filter_rows.push(
                div()
                    .id(SharedString::from(format!("todo-filter-{}", filter.id)))
                    .role(Role::ListItem)
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .h(px(FIELD_HEIGHT))
                    .child(
                        Label::new(filter.name.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .justify_end()
                            .gap(px(spacing.one))
                            .child(page_button(
                                cx,
                                SharedString::from(format!("todo-edit-filter-{}", filter.id)),
                                "Edit TODO Filter",
                                false,
                                cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.open_filter_dialog(Some(edit_id.clone()), window, cx)
                                }),
                            ))
                            .child(page_button(
                                cx,
                                SharedString::from(format!("todo-remove-filter-{}", filter.id)),
                                "Remove TODO Filter",
                                false,
                                cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    let id = id.clone();
                                    this.patch(|s| s.filters.retain(|f| f.id != id), cx);
                                }),
                            )),
                    ),
            );
        }
        page = page.child(
            div()
                .id("todo-filter-list")
                .role(Role::List)
                .aria_label(tx.tx("TODO filters", &[]))
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .children(filter_rows),
        );
        // The Add / Edit TODO Filter dialog (TodoFilterDialog).
        if let Some((id, input)) = &self.dialog {
            let editing = self.settings.filters.iter().any(|f| f.id == *id);
            let mut dialog = div()
                .id("todo-filter-dialog")
                .flex()
                .flex_col()
                .gap(px(spacing.one))
                .p(px(spacing.three))
                .rounded(px(IslandsTheme::RADIUS.island))
                .bg(theme.island())
                .border_1()
                .border_color(theme.hairline())
                .child(
                    Label::new(if editing { tx.tx("Edit TODO Filter", &[]) } else { tx.tx("Add TODO Filter", &[]) })
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.ink()),
                )
                .child(
                    div()
                        .id("todo-filter-name-row")
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .child(
                            Label::new(tx.tx("Filter name", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .max_w(px(260.0))
                                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                    if event.keystroke.key == "enter" {
                                        this.confirm_filter_dialog(window, cx);
                                    }
                                }))
                                .child(
                                    Input::new(input)
                                        .h(px(FIELD_HEIGHT))
                                        .bordered(true)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui)),
                                ),
                        ),
                )
                // The pattern checklist (TodoFilterDialog's Patterns fieldset).
                .child(div().id("todo-filter-patterns").flex().flex_col().gap(px(spacing.half)).children(
                    self.settings.patterns.iter().map(|pattern| {
                        let id = pattern.id.clone();
                        let checked = self.dialog_patterns.contains(&pattern.id);
                        Checkbox::new(SharedString::from(format!("todo-dialog-pattern-{}", pattern.id)))
                            .label(pattern.keyword.clone())
                            .checked(checked)
                            .on_click(cx.listener(move |this, _: &bool, _, cx| {
                                if !this.dialog_patterns.remove(&id) {
                                    this.dialog_patterns.insert(id.clone());
                                }
                                cx.notify();
                            }))
                    }),
                ));
            if self.dialog_patterns.is_empty() {
                dialog = dialog.child(
                    Label::new(tx.tx("Select at least one TODO pattern.", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                );
            }
            dialog = dialog.child(
                div()
                    .id("todo-filter-dialog-buttons")
                    .flex()
                    .gap(px(spacing.one))
                    .child(page_button(
                        cx,
                        "todo-filter-ok".into(),
                        "OK",
                        false,
                        cx.listener(|this, _: &ClickEvent, window, cx| this.confirm_filter_dialog(window, cx)),
                    ))
                    .child(page_button(
                        cx,
                        "todo-filter-cancel".into(),
                        "Cancel",
                        false,
                        cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_filter_dialog(cx)),
                    )),
            );
            page = page.child(dialog);
        }
        page.track_focus(&self.focus_handle)
    }
}

// ---------------------------------------------------------------------------
// Language Servers (LanguageServersPage.tsx, ServerSettings.tsx).

/// The POPULAR list of LanguageServersPage.tsx: widely used languages first.
const POPULAR_LANGUAGES: [&str; 27] = [
    "JavaScript",
    "TypeScript",
    "Python",
    "Java",
    "C#",
    "HTML",
    "CSS",
    "SQL",
    "Shell Script",
    "C++",
    "C",
    "Go",
    "PHP",
    "Rust",
    "Kotlin",
    "Swift",
    "Ruby",
    "Dart",
    "Lua",
    "Scala",
    "PowerShell",
    "Vue",
    "Svelte",
    "Astro",
    "Elixir",
    "Haskell",
    "Zig",
];

/// Tools that serve no language are listed under this name (LanguageServersPage.tsx OTHER).
const OTHER_TOOLS: &str = "Other Tools";

/// A language's place in the list: JSX variants right after their language
/// (LanguageServersPage.tsx popularity).
fn language_popularity(name: &str) -> usize {
    let base = name.strip_suffix(" JSX").unwrap_or(name);
    match POPULAR_LANGUAGES.iter().position(|l| *l == base) {
        Some(i) if base == name => i,
        Some(i) => i + 1,
        None => POPULAR_LANGUAGES.len() + 1,
    }
}

/// One entry per language the tools serve, popular languages first; tools
/// serving none come last (LanguageServersPage.tsx groupByLanguage).
pub fn group_by_language(tools: Vec<ide_tools::ToolInfo>) -> Vec<LanguageEntry> {
    let mut by_name: BTreeMap<String, Vec<ide_tools::ToolInfo>> = BTreeMap::new();
    for tool in tools {
        let langs: Vec<String> =
            if tool.languages.is_empty() { vec![OTHER_TOOLS.into()] } else { tool.languages.clone() };
        for lang in langs {
            by_name.entry(lang).or_default().push(tool.clone());
        }
    }
    let mut entries: Vec<LanguageEntry> = by_name
        .into_iter()
        .map(|(name, tools)| {
            // The servers that can be the primary one: the alternatives
            // chains among this language's servers (state.ts primaryOf);
            // the rest run alongside as additional servers.
            let servers: Vec<&ide_tools::ToolInfo> =
                tools.iter().filter(|t| t.kind == ide_tools::ToolKind::LanguageServer).collect();
            let _names: std::collections::BTreeSet<&str> = servers.iter().map(|t| t.name.as_str()).collect();
            let primary: Vec<ide_tools::ToolInfo> = servers
                .iter()
                .filter(|t| {
                    // A chain member lists the whole chain (>1) or itself
                    // alone; a fallback pointing outside this language
                    // keeps its own row (state.ts primaryOf).
                    t.alternatives.len() > 1 || t.alternatives.iter().all(|a| a == &t.name)
                })
                .map(|t| (*t).clone())
                .collect();
            let debuggers: Vec<&ide_tools::ToolInfo> =
                tools.iter().filter(|t| t.kind == ide_tools::ToolKind::Debugger).collect();
            let available = |t: &ide_tools::ToolInfo| t.status != ide_tools::ToolStatus::Missing;
            let no_server = !primary.is_empty() && !primary.iter().any(available);
            let no_debugger = !debuggers.is_empty() && !debuggers.iter().any(|t| available(t));
            // What Install Missing would install: the first installable
            // candidate, else the first one (state.ts missingTools).
            let first_to_install = |list: &[&ide_tools::ToolInfo]| -> Option<ide_tools::ToolInfo> {
                list.iter().find(|t| t.can_install).copied().or_else(|| list.first().copied()).cloned()
            };
            let mut missing: Vec<ide_tools::ToolInfo> = Vec::new();
            if no_server {
                if let Some(t) = first_to_install(&primary.iter().collect::<Vec<_>>()) {
                    missing.push(t.clone());
                }
            }
            if no_debugger {
                if let Some(t) = first_to_install(&debuggers) {
                    missing.push(t.clone());
                }
            }
            let ready = missing.is_empty();
            // state.ts stateOf: neither is ready, only one of the two is partial.
            let partial = !ready && no_server != no_debugger;
            LanguageEntry { name, tools, missing, ready, partial }
        })
        .collect();
    entries.sort_by(|a, b| {
        let a_other = a.name == OTHER_TOOLS;
        let b_other = b.name == OTHER_TOOLS;
        a_other
            .cmp(&b_other)
            .then_with(|| language_popularity(&a.name).cmp(&language_popularity(&b.name)))
            .then_with(|| a.name.cmp(&b.name))
    });
    entries
}

/// Languages whose name or one of whose tools matches `query`
/// (LanguageServersPage.tsx filterLanguages); `needs_setup` keeps only the
/// ones missing tools.
pub fn filter_languages(langs: Vec<LanguageEntry>, query: &str, needs_setup: bool) -> Vec<LanguageEntry> {
    let q = query.trim().to_ascii_lowercase();
    let rank = |l: &LanguageEntry| -> i32 {
        if q.is_empty() {
            return 0;
        }
        let name = l.name.to_ascii_lowercase();
        if name.starts_with(&q) {
            return if name == q { 0 } else { 1 };
        }
        if name.contains(&q) {
            return 2;
        }
        l.tools
            .iter()
            .any(|t| {
                [t.name.as_str(), t.display_name.as_str(), t.command.as_str()]
                    .iter()
                    .any(|s| s.to_ascii_lowercase().contains(&q))
            })
            .then_some(3)
            .unwrap_or(-1)
    };
    let mut ranked: Vec<(i32, LanguageEntry)> = langs.into_iter().map(|l| (rank(&l), l)).collect();
    ranked.retain(|(r, l)| *r >= 0 && (!needs_setup || !l.missing.is_empty()));
    ranked.sort_by_key(|(r, _)| *r);
    ranked.into_iter().map(|(_, l)| l).collect()
}

/// Shell-like split of a command line (serverConfig.ts parseArgs):
/// whitespace separates, quotes group, backslash escapes; None on an
/// unclosed quote or when nothing is left.
pub(crate) fn parse_args(text: &str) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if c == '\\' && q == '"' && chars.peek().is_some() {
                current.push(chars.next().unwrap());
            } else {
                current.push(c);
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
            started = true;
        } else if c == '\\' && chars.peek().is_some() {
            current.push(chars.next().unwrap());
            started = true;
        } else if c.is_whitespace() {
            if started {
                out.push(std::mem::take(&mut current));
            }
            started = false;
        } else {
            current.push(c);
            started = true;
        }
    }
    if quote.is_some() {
        return None;
    }
    if started {
        out.push(current);
    }
    (!out.is_empty()).then_some(out)
}

/// Formats arguments back into one command line (serverConfig.ts formatArgs).
pub(crate) fn format_args(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if a.is_empty() || a.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'' || c == '\\') {
                format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\""))
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `NAME=value` pairs separated by `;` or new lines (serverConfig.ts parseEnv).
pub(crate) fn parse_env(text: &str) -> Result<Option<BTreeMap<String, String>>, String> {
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    for raw in text.split([';', '\n']) {
        let pair = raw.trim();
        if pair.is_empty() {
            continue;
        }
        let eq = pair.find('=');
        let key = eq.map(|i| pair[..i].trim()).unwrap_or_default();
        let valid = !key.is_empty()
            && key.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        // The error text is internal only: the page skips the commit.
        if !valid {
            return Err(format!("expected NAME=value: {}", pair));
        }
        let value = eq.map(|i| pair[i + 1..].trim().to_string()).unwrap_or_default();
        env.insert(key.to_string(), value);
    }
    Ok((!env.is_empty()).then_some(env))
}

/// Comma / whitespace separated names (serverConfig.ts parseList).
pub(crate) fn parse_list(text: &str) -> Option<Vec<String>> {
    let mut items: Vec<String> =
        text.split(|c: char| c.is_whitespace() || c == ',').filter(|s| !s.is_empty()).map(str::to_string).collect();
    items.sort();
    items.dedup();
    (!items.is_empty()).then_some(items)
}

/// A JSON object without nulls (serverConfig.ts parseJsonObject).
pub(crate) fn parse_json_object(text: &str) -> Result<Option<serde_json::Value>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| if e.is_syntax() { "expected a JSON object".to_string() } else { e.to_string() })?;
    if !value.is_object() {
        return Err("expected a JSON object".to_string());
    }
    // Nested nulls cannot be merged (parseJsonObject's walk).
    fn find_null(v: &serde_json::Value) -> Option<String> {
        if v.is_null() {
            return Some(String::new());
        }
        let obj = v.as_object()?;
        for (k, child) in obj {
            if let Some(mut path) = find_null(child) {
                if !path.is_empty() {
                    path = format!("{}.{}", k, path);
                } else {
                    path = k.clone();
                }
                return Some(path);
            }
        }
        None
    }
    if let Some(at) = find_null(&value) {
        return Err(format!("null is not supported at: {}", at));
    }
    Ok(Some(value))
}
/// The server's name proposed for an executable (serverConfig.ts nameFromCommand).
pub(crate) fn name_from_command(command: &str) -> String {
    let base = command.trim().rsplit(['/', '\\']).next().unwrap_or_default();
    let base = base
        .strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".cmd"))
        .or_else(|| base.strip_suffix(".bat"))
        .unwrap_or(base);
    base.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '+' || c == '-' { c } else { '-' }).collect()
}

/// A valid server name for a settings key (serverConfig.ts SERVER_NAME).
pub(crate) fn valid_server_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '+' || c == '-')
}

/// A Vue Language Server version (VueVersionRow's parse): latest, 3.0.x or
/// an exact semver.
pub(crate) fn valid_vue_version(value: &str) -> bool {
    if value == "latest" || value == "3.0.x" {
        return true;
    }
    let core = value.split(['-', '+']).next().unwrap_or_default();
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// One server entry from settings (serverConfig.ts ServerEntry): the fields
/// the page edits for a language server.
#[derive(Clone, Debug, Default, PartialEq)]
struct ServerEntry {
    enabled: bool,
    command: String,
    args: Option<Vec<String>>,
    env: BTreeMap<String, String>,
    initialization_options: Option<serde_json::Value>,
    settings: Option<serde_json::Value>,
    languages: Vec<String>,
    root_markers: Vec<String>,
}

impl ServerEntry {
    fn from_settings(name: &str, settings: &Settings) -> Self {
        settings
            .language_servers
            .get(name)
            .map(|ls| ServerEntry {
                enabled: ls.enabled,
                command: ls.command.clone(),
                args: ls.args.clone(),
                env: ls.env.clone(),
                initialization_options: ls.initialization_options.clone(),
                settings: ls.settings.clone(),
                languages: ls.languages.clone(),
                root_markers: ls.root_markers.clone(),
            })
            .unwrap_or_default()
    }

    fn is_custom(&self) -> bool {
        !self.languages.is_empty()
    }

    /// The default (no settings entry) shows as an enabled server with
    /// nothing set (serverConfig.ts serverEntry).
    fn is_default(&self) -> bool {
        self.command.is_empty()
            && self.args.is_none()
            && self.env.is_empty()
            && self.initialization_options.is_none()
            && self.settings.is_none()
            && self.languages.is_empty()
            && self.root_markers.is_empty()
            && self.enabled
    }

    fn to_json(&self) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        map.insert("enabled".into(), self.enabled.into());
        if !self.command.is_empty() {
            map.insert("command".into(), self.command.clone().into());
        }
        if let Some(args) = &self.args {
            map.insert("args".into(), serde_json::json!(args));
        }
        if !self.env.is_empty() {
            map.insert("env".into(), serde_json::json!(self.env));
        }
        if let Some(options) = &self.initialization_options {
            map.insert("initializationOptions".into(), options.clone());
        }
        if let Some(settings) = &self.settings {
            map.insert("settings".into(), settings.clone());
        }
        if !self.languages.is_empty() {
            map.insert("languages".into(), serde_json::json!(self.languages));
        }
        if !self.root_markers.is_empty() {
            map.insert("rootMarkers".into(), serde_json::json!(self.root_markers));
        }
        serde_json::Value::Object(map)
    }
}

/// The state of the New Language Server dialog (NewServerDialog).
#[derive(Clone)]
struct NewServerDialog {
    command: Entity<InputState>,
    name_typed: Entity<InputState>,
    languages: std::collections::BTreeSet<String>,
    /// The language picker's filter (LanguagePicker's SearchField).
    filter: Entity<InputState>,
}

/// One install in flight (store.ts jobs): the request Cancel stops. The
/// installer lines drain from the stream's queue at completion, like the
/// JDK download's LogQueue.
#[derive(Clone, Debug)]
struct InstallJob {
    request: ide_core::RequestId,
    message: String,
}

/// The install log collector behind the stream (the JDK download's
/// LogQueue pattern: the handler thread pushes, the completion drains).
#[derive(Default)]
pub struct InstallLogQueue(std::sync::Mutex<Vec<String>>);

impl InstallLogQueue {
    pub fn push(&self, line: String) {
        self.0.lock().unwrap().push(line);
    }

    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

/// The selected tool's settings fields (ServerSettings' Field rows), rebuilt
/// on every selection or commit.
struct ToolFields {
    executable: Option<Entity<InputState>>,
    vue_version: Option<Entity<InputState>>,
    args: Option<Entity<InputState>>,
    env: Option<Entity<InputState>>,
    initialization_options: Option<Entity<InputState>>,
    workspace_settings: Option<Entity<InputState>>,
    root_markers: Option<Entity<InputState>>,
}

impl Default for ToolFields {
    fn default() -> Self {
        Self {
            executable: None,
            vue_version: None,
            args: None,
            env: None,
            initialization_options: None,
            workspace_settings: None,
            root_markers: None,
        }
    }
}

/// Settings › Languages & Frameworks › Language Servers
/// (LanguageServersPage.tsx): languages on the left, the selected language's
/// tools on the right grouped by kind; the selected tool shows its install
/// actions and settings under its table. Commits ride the settings window's
/// `settings_set` route at Global scope: like InterpretersPage the page
/// writes through instead of staging for an Apply round trip, and
/// setServerEnabled's own project write (on = null there) matches a global
/// commit too. Installs run on the host runtime through the window.
pub struct LanguageServersPage {
    theme: IslandsTheme,
    settings: Settings,
    /// host.languages.all(): the New Server dialog's language picker
    /// (useLanguageChoices).
    known_languages: Vec<(String, String)>,
    entries: Vec<LanguageEntry>,
    /// The flat tools list, kept to answer "{name} already exists." and to
    /// rebuild fields after a commit.
    tools: Vec<ide_tools::ToolInfo>,
    updates: Vec<ide_tools::ToolUpdate>,
    selected_language: Option<String>,
    selected_tool: Option<String>,
    query: Entity<InputState>,
    needs_setup: bool,
    loading: bool,
    checking_updates: bool,
    error: Option<String>,
    /// name -> install job (store.ts jobs).
    jobs: BTreeMap<String, InstallJob>,
    /// name -> the finished install's log and error (store.ts logs).
    logs: BTreeMap<String, (Vec<String>, Option<String>)>,
    /// The tool whose install log is expanded (ToolDetails logOpen).
    log_open: Option<String>,
    dialog: Option<NewServerDialog>,
    fields: ToolFields,
    /// The collapsible sections' open state (Section collapsible): Startup
    /// and Workspace Configuration per selected tool.
    startup_open: bool,
    workspace_open: bool,
    focus_handle: FocusHandle,
}

impl EventEmitter<SystemPageEvent> for LanguageServersPage {}

impl LanguageServersPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let query = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder(i18n::text_catalogs(cx).tx("Language or tool", &[]), window, cx);
            state
        });
        cx.subscribe(&query, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        // The backend's list arrives through the settings window, which owns
        // the host runtime (the DetectInterpreters route).
        cx.emit(SystemPageEvent::ToolsList);
        Self {
            theme,
            settings: settings.clone(),
            known_languages: Vec::new(),
            entries: Vec::new(),
            tools: Vec::new(),
            updates: Vec::new(),
            selected_language: None,
            selected_tool: None,
            query,
            needs_setup: false,
            loading: true,
            checking_updates: true,
            error: None,
            jobs: BTreeMap::new(),
            logs: BTreeMap::new(),
            log_open: None,
            dialog: None,
            fields: ToolFields::default(),
            startup_open: true,
            workspace_open: true,
            focus_handle: cx.focus_handle(),
        }
    }

    /// The language choices arrived (useLanguageChoices resolved).
    pub fn languages_updated(&mut self, known: Vec<(String, String)>, cx: &mut Context<Self>) {
        self.known_languages = known;
        cx.notify();
    }

    /// tools_list resolved (refreshTools): the entries rebuild; selections
    /// that no longer exist drop.
    pub fn tools_updated(
        &mut self,
        tools: Vec<ide_tools::ToolInfo>,
        error: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.loading = false;
        self.error = error;
        if self.error.is_some() {
            cx.notify();
            return;
        }
        self.tools = tools.clone();
        self.entries = group_by_language(tools);
        if let Some(lang) = &self.selected_language
            && !self.entries.iter().any(|e| &e.name == lang)
        {
            self.selected_language = None;
            self.selected_tool = None;
        }
        if let Some(tool) = &self.selected_tool
            && !self.tools.iter().any(|t| &t.name == tool)
        {
            self.selected_tool = None;
        }
        if self.selected_language.is_none() {
            self.selected_language = self.entries.first().map(|e| e.name.clone());
        }
        self.rebuild_fields(window, cx);
        cx.notify();
    }

    /// tools_updates resolved (checkToolUpdates).
    pub fn updates_updated(&mut self, updates: Vec<ide_tools::ToolUpdate>, cx: &mut Context<Self>) {
        self.checking_updates = false;
        self.updates = updates;
        cx.notify();
    }

    /// The effective settings after a commit (settingsChanged).
    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = settings;
        self.rebuild_fields(window, cx);
        cx.notify();
    }

    /// tools_install started for `name` (store.ts installTool).
    pub fn install_started(&mut self, name: &str, request: ide_core::RequestId, cx: &mut Context<Self>) {
        let message = i18n::text_catalogs(cx).tx("Starting…", &[]);
        self.jobs.insert(name.to_string(), InstallJob { request, message });
        cx.notify();
    }

    /// A re-list begins (refresh / uninstall set the loading hint).
    pub fn refresh_started(&mut self) {
        self.loading = true;
    }

    /// tools_install finished (store.ts's job completion): the log stays
    /// for Show install log, the tool's status refreshes through a new list.
    pub fn install_finished(
        &mut self,
        name: &str,
        lines: Vec<String>,
        result: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.jobs.remove(name);
        let error = result.filter(|e| e != "Cancelled");
        self.logs.insert(name.to_string(), (lines, error));
        self.tools_updated(self.tools.clone(), None, window, cx);
        cx.emit(SystemPageEvent::ToolsList);
        cx.notify();
    }

    /// The settings key of one server field (serverConfig.ts serverKey).
    fn server_key(name: &str, field: &str) -> String {
        format!("languageServers.{}.{}", name, field)
    }

    /// The selected language's entry.
    fn current_entry(&self) -> Option<&LanguageEntry> {
        self.entries.iter().find(|e| Some(&e.name) == self.selected_language.as_ref())
    }

    /// The selected tool (the entry's first when nothing is picked).
    fn current_tool(&self) -> Option<&ide_tools::ToolInfo> {
        let entry = self.current_entry()?;
        let selected = self.selected_tool.as_ref().and_then(|name| entry.tools.iter().find(|t| &t.name == name));
        Some(selected.or_else(|| entry.tools.first())?)
    }

    fn commit(&mut self, key: String, value: serde_json::Value, cx: &mut Context<Self>) {
        let raw = serde_json::to_string(&value).unwrap_or_else(|_| "null".into());
        cx.emit(SystemPageEvent::Commit(SettingsScope::Global, key, raw));
    }

    /// Stages a server on or off (ServerSettings.tsx setServerEnabled): on
    /// keeps the entry without `enabled` (a null write makes the default
    /// visible), off writes false.
    fn set_server_enabled(&mut self, name: &str, on: bool, cx: &mut Context<Self>) {
        let entry = ServerEntry::from_settings(name, &self.settings);
        if entry.is_default() {
            if on {
                return;
            }
            self.commit(Self::server_key(name, "enabled"), false.into(), cx);
            return;
        }
        let mut entry = entry;
        entry.enabled = on;
        if on {
            let mut map = entry.to_json();
            if let Some(obj) = map.as_object_mut() {
                obj.remove("enabled");
            }
            self.commit(Self::server_key(name, ""), map, cx);
        } else {
            self.commit(Self::server_key(name, "enabled"), false.into(), cx);
        }
    }

    /// Remove Language Server: the whole entry goes (form.set(serverKey, null)).
    fn remove_server(&mut self, name: &str, cx: &mut Context<Self>) {
        self.commit(Self::server_key(name, ""), serde_json::Value::Null, cx);
        self.selected_tool = None;
        cx.emit(SystemPageEvent::ToolsList);
    }

    /// Rebuilds the selected tool's text fields from the effective settings
    /// (ServerSettings renders its Fields from the staged entry).
    fn rebuild_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut fields = ToolFields::default();
        if let Some(tool) = self.current_tool() {
            let entry = ServerEntry::from_settings(&tool.name, &self.settings);
            let custom = entry.is_custom();
            let executable_placeholder = if custom {
                i18n::text_catalogs(cx).tx("Executable name or path", &[])
            } else {
                i18n::text_catalogs(cx).tx("Auto-detect", &[])
            };
            fields.executable = Some(value_input_with_placeholder(
                &if custom {
                    entry.command.clone()
                } else {
                    self.settings.tools.get(&tool.command).map(|t| t.path.clone()).unwrap_or_default()
                },
                &executable_placeholder,
                window,
                cx,
            ));
            if tool.name == "vue-language-server" {
                fields.vue_version = Some(value_input_with_placeholder(
                    &self.settings.tool_downloads.vue_language_server_version.clone(),
                    "latest",
                    window,
                    cx,
                ));
            }
            if custom {
                fields.root_markers = Some(value_input_with_placeholder(
                    &entry.root_markers.join(", "),
                    "pyproject.toml, .git",
                    window,
                    cx,
                ));
            }
            fields.args = Some(value_input_with_placeholder(
                &format_args(entry.args.as_deref().unwrap_or(&tool.default_args)),
                &format_args(&tool.default_args),
                window,
                cx,
            ));
            fields.env = Some(value_input_with_placeholder(
                &entry.env.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<_>>().join("; "),
                "NAME=value; OTHER=value",
                window,
                cx,
            ));
            fields.initialization_options = Some(value_input(
                &entry
                    .initialization_options
                    .as_ref()
                    .map(serde_json_str)
                    .or_else(|| tool.default_initialization_options.as_ref().map(|s| pretty_json(s)))
                    .unwrap_or_default(),
                window,
                cx,
            ));
            fields.workspace_settings =
                Some(value_input(&entry.settings.as_ref().map(serde_json_str).unwrap_or_default(), window, cx));
            // Collapsible sections open when they hold something (Section
            // defaultOpen).
            self.startup_open = entry.args.is_some() || !entry.env.is_empty() || entry.initialization_options.is_some();
            self.workspace_open = entry.settings.is_some();
        }
        self.fields = fields;
    }

    /// Opens the New Language Server dialog (NewServerDialog).
    fn open_new_server_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let command = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder("pylyzer --server", window, cx);
            state
        });
        let name_typed = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder(i18n::text_catalogs(cx).tx("Name", &[]), window, cx);
            state
        });
        let filter = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder(i18n::text_catalogs(cx).tx("Choose languages…", &[]), window, cx);
            state
        });
        cx.subscribe(&command, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&name_typed, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        self.dialog = Some(NewServerDialog { command, name_typed, languages: Default::default(), filter });
        cx.notify();
    }

    /// The dialog's problem text (NewServerDialog's `problem`), None = valid.
    fn dialog_problem(&self, dialog: &NewServerDialog, cx: &Context<Self>) -> Option<String> {
        let tx = i18n::text_catalogs(cx);
        let command_line = dialog.command.read(cx).value().to_string();
        let Some(words) = parse_args(&command_line) else {
            return Some(tx.tx("Enter the command that starts the server.", &[]));
        };
        let typed = dialog.name_typed.read(cx).value().to_string();
        let name = if typed.trim().is_empty() {
            name_from_command(words.first().map(String::as_str).unwrap_or_default())
        } else {
            typed.trim().to_string()
        };
        if !valid_server_name(&name) {
            return Some(tx.tx("Name: letters, digits, - _ + only.", &[]));
        }
        if self.tools.iter().any(|t| t.name == name) || self.settings.language_servers.contains_key(&name) {
            return Some(tx.tx("{effectiveName} already exists.", &[("effectiveName", &name)]));
        }
        if dialog.languages.is_empty() {
            return Some(tx.tx("Choose the languages it serves.", &[]));
        }
        None
    }

    /// The dialog's OK: stages the new server (NewServerDialog add).
    fn confirm_new_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.clone() else { return };
        if self.dialog_problem(&dialog, cx).is_some() {
            return;
        }
        let command_line = dialog.command.read(cx).value().to_string();
        let Some(words) = parse_args(&command_line) else { return };
        let command = words[0].clone();
        let args = words[1..].to_vec();
        let typed = dialog.name_typed.read(cx).value().trim().to_string();
        let name = if typed.is_empty() { name_from_command(&command) } else { typed.to_string() };
        let mut entry = ServerEntry {
            enabled: true,
            command,
            languages: dialog.languages.iter().cloned().collect(),
            ..Default::default()
        };
        if !args.is_empty() {
            entry.args = Some(args);
        }
        self.commit(Self::server_key(&name, ""), entry.to_json(), cx);
        self.dialog = None;
        self.query.update(cx, |state, cx| state.set_value(String::new(), window, cx));
        self.selected_language = None;
        self.selected_tool = Some(name);
        cx.emit(SystemPageEvent::ToolsList);
        cx.notify();
    }

    /// The Executable field's commit: custom servers write their own command,
    /// the rest the tool's `tools.<command>.path` (ExecutableRow set).
    fn commit_executable(&mut self, cx: &mut Context<Self>) {
        let Some(tool) = self.current_tool().cloned() else { return };
        let Some(input) = self.fields.executable.clone() else { return };
        let text = input.read(cx).value().trim().to_string();
        if ServerEntry::from_settings(&tool.name, &self.settings).is_custom() {
            self.commit(Self::server_key(&tool.name, "command"), text.into(), cx);
        } else if !tool.command.contains('.') {
            self.commit(format!("tools.{}.path", tool.command), text.into(), cx);
        } else {
            // A command with dots cannot be a key segment: replace the map.
            let mut tools = self.settings.tools.clone();
            if text.is_empty() {
                tools.remove(&tool.command);
            } else {
                tools.insert(tool.command.clone(), ide_core::settings::ToolSettings { path: text });
            }
            let map: serde_json::Map<String, serde_json::Value> =
                tools.into_iter().map(|(k, t)| (k, serde_json::json!({ "path": t.path }))).collect();
            self.commit("tools".into(), serde_json::Value::Object(map), cx);
        }
    }

    fn commit_vue_version(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.fields.vue_version.clone() else { return };
        let value = input.read(cx).value().trim().to_string();
        if valid_vue_version(&value) {
            self.commit("toolDownloads.vueLanguageServerVersion".into(), value.into(), cx);
        }
    }

    fn commit_root_markers(&mut self, cx: &mut Context<Self>) {
        let Some(tool) = self.current_tool().cloned() else { return };
        let Some(input) = self.fields.root_markers.clone() else { return };
        let list = parse_list(&input.read(cx).value());
        self.commit(Self::server_key(&tool.name, "rootMarkers"), serde_json::json!(list), cx);
    }

    fn commit_args(&mut self, cx: &mut Context<Self>) {
        let Some(tool) = self.current_tool().cloned() else { return };
        let Some(input) = self.fields.args.clone() else { return };
        let args = parse_args(&input.read(cx).value());
        self.commit(Self::server_key(&tool.name, "args"), serde_json::json!(args), cx);
    }

    fn commit_env(&mut self, cx: &mut Context<Self>) {
        let Some(tool) = self.current_tool().cloned() else { return };
        let Some(input) = self.fields.env.clone() else { return };
        if let Ok(env) = parse_env(&input.read(cx).value()) {
            self.commit(Self::server_key(&tool.name, "env"), serde_json::json!(env), cx);
        }
    }

    fn commit_initialization_options(&mut self, cx: &mut Context<Self>) {
        let Some(tool) = self.current_tool().cloned() else { return };
        let Some(input) = self.fields.initialization_options.clone() else { return };
        if let Ok(value) = parse_json_object(&input.read(cx).value()) {
            self.commit(Self::server_key(&tool.name, "initializationOptions"), value.into(), cx);
        }
    }

    fn commit_workspace_settings(&mut self, cx: &mut Context<Self>) {
        let Some(tool) = self.current_tool().cloned() else { return };
        let Some(input) = self.fields.workspace_settings.clone() else { return };
        if let Ok(value) = parse_json_object(&input.read(cx).value()) {
            self.commit(Self::server_key(&tool.name, "settings"), value.into(), cx);
        }
    }

    /// Restore Defaults: the whole entry goes (form.set(serverKey(name), null)).
    fn restore_defaults(&mut self, cx: &mut Context<Self>) {
        let Some(tool) = self.current_tool().cloned() else { return };
        self.commit(Self::server_key(&tool.name, ""), serde_json::Value::Null, cx);
        cx.emit(SystemPageEvent::ToolsList);
    }

    /// Browse picked `value` for the selected server's executable
    /// (chooseExecutable): the field takes it and the commit goes out at
    /// once, like ExecutableRow's set.
    pub fn executable_picked(&mut self, name: &str, value: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_tool.as_deref() != Some(name) {
            self.selected_tool = Some(name.to_string());
        }
        if let Some(input) = self.fields.executable.clone() {
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        }
        self.commit_executable(cx);
        cx.notify();
    }
}

/// serde_json::Value rendered as indented JSON (formatJson).
fn serde_json_str(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// The default initializationOptions string, pretty like formatJson.
fn pretty_json(text: &str) -> String {
    serde_json::from_str::<serde_json::Value>(text).ok().map(|v| serde_json_str(&v)).unwrap_or_else(|| text.to_string())
}

impl Render for LanguageServersPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = filter_languages(self.entries.clone(), &self.query.read(cx).value().to_string(), self.needs_setup);
        // Keep a valid selection over the filtered view.
        let selected = shown
            .iter()
            .find(|e| Some(&e.name) == self.selected_language.as_ref())
            .cloned()
            .or_else(|| {
                self.selected_tool
                    .as_ref()
                    .and_then(|tool| shown.iter().find(|e| e.tools.iter().any(|t| &t.name == tool)))
                    .cloned()
            })
            .or_else(|| shown.first().cloned());
        if selected.as_ref().map(|e| e.name.clone()) != self.selected_language {
            self.selected_language = selected.as_ref().map(|e| e.name.clone());
            self.rebuild_fields(window, cx);
        }

        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;

        let mut page = div()
            .id("language-servers-page")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            // The intro (LanguageServersPage.tsx intro paragraph).
            .child(
                Label::new(tx.tx(
                    "Language servers, formatters and debug adapters for each language. Missing tools can be installed into the IDE's own tools folder; nothing is downloaded until you click Install.",
                    &[],
                ))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_secondary()),
            );
        if let Some(error) = self.error.clone() {
            page = page.child(
                Label::new(error)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger()),
            );
        }

        let mut body = div().id("language-servers-body").flex().gap(px(spacing.two)).flex_1();

        // The left side: toolbar, search, language list.
        let removable = self
            .current_tool()
            .map(|t| ServerEntry::from_settings(&t.name, &self.settings).is_custom())
            .unwrap_or(false);
        let mut toolbar = div()
            .id("language-servers-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("Language Servers", &[]))
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(spacing.half))
            .child(page_button(
                cx,
                "language-servers-add".into(),
                "Add Language Server…",
                false,
                cx.listener(|this, _: &ClickEvent, window, cx| this.open_new_server_dialog(window, cx)),
            ))
            .child(page_button(
                cx,
                "language-servers-remove".into(),
                "Remove Language Server",
                !removable,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(tool) = this.current_tool().map(|t| t.name.clone()) {
                        this.remove_server(&tool, cx);
                    }
                }),
            ))
            .child(div().w(px(spacing.one)).flex_none())
            .child(page_button(
                cx,
                "language-servers-refresh".into(),
                "Re-check installed tools",
                self.loading || self.checking_updates,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.loading = true;
                    this.checking_updates = true;
                    cx.emit(SystemPageEvent::ToolsList);
                }),
            ))
            .child(page_button(
                cx,
                "language-servers-needs-setup".into(),
                "Show Only Languages Missing Tools",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.needs_setup = !this.needs_setup;
                    cx.notify();
                }),
            ));
        if self.checking_updates {
            toolbar = toolbar.child(
                Label::new(tx.tx("Checking tools", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        let mut list = div()
            .id("language-servers-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Languages", &[]))
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .mt(px(spacing.half));
        for entry in &shown {
            let on = Some(&entry.name) == self.selected_language.as_ref();
            let name = entry.name.clone();
            let mut row = div()
                .id(SharedString::from(format!("language-row-{}", entry.name)))
                .role(Role::Button)
                .aria_label(SharedString::from(if entry.name == OTHER_TOOLS {
                    tx.tx(OTHER_TOOLS, &[])
                } else {
                    entry.name.clone()
                }))
                .tab_index(0)
                .h(px(26.0))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .rounded(px(IslandsTheme::RADIUS.small))
                .on_click(cx.listener({
                    let name = name.clone();
                    move |this, _: &ClickEvent, window, cx| {
                        this.selected_language = Some(name.clone());
                        this.selected_tool = None;
                        this.rebuild_fields(window, cx);
                        cx.notify();
                    }
                }))
                .on_key_down(cx.listener({
                    let name = name.clone();
                    move |this, event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            this.selected_language = Some(name.clone());
                            this.selected_tool = None;
                            this.rebuild_fields(window, cx);
                        }
                    }
                }))
                .child(
                    Label::new(SharedString::from(if entry.name == OTHER_TOOLS {
                        tx.tx(OTHER_TOOLS, &[])
                    } else {
                        entry.name.clone()
                    }))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
                )
                .child(div().flex_1());
            if !entry.missing.is_empty() {
                // state.ts stateOf: "Not set up" or "{length} missing".
                let hint = if entry.partial {
                    tx.tx("{length} missing", &[("length", &entry.missing.len().to_string())])
                } else {
                    tx.tx("Not set up", &[])
                };
                row = row.child(
                    Label::new(hint)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.warning()),
                );
            }
            list = list.child(row.bg(if on { theme.palette.bg_tree_selected } else { theme.palette.bg_tree_hover }));
        }
        if self.loading && self.error.is_none() {
            list = list.child(
                Label::new(tx.tx("Checking installed tools…", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        } else if shown.is_empty() {
            list = list.child(
                Label::new(tx.tx("No languages match.", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        let side = div()
            .id("language-servers-side")
            .flex()
            .flex_col()
            .w(px(240.0))
            .flex_none()
            .child(toolbar)
            // The search field (SearchField).
            .child(
                div()
                    .id("language-servers-search")
                    .role(Role::Search)
                    .aria_label(tx.tx("Filter languages", &[]))
                    .child(
                        Input::new(&self.query)
                            .h(px(FIELD_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            )
            .child(list);
        body = body.child(side);

        // The right side: the language's tools (LanguageDetails).
        if let Some(entry) = &selected {
            body = body.child(self.language_details(entry.clone(), &tx, window, cx));
        } else {
            body = body.child(
                div().id("language-servers-empty").flex_1().flex().items_center().justify_center().child(
                    Label::new(if self.loading {
                        tx.tx("Checking installed tools…", &[])
                    } else {
                        tx.tx("No languages match.", &[])
                    })
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
                ),
            );
        }
        page = page.child(body);

        // The New Language Server dialog (NewServerDialog), inline like the
        // TODO filter dialog.
        if let Some(dialog) = self.dialog.clone() {
            page = page.child(self.new_server_dialog(dialog, &tx, window, cx));
        }
        page.track_focus(&self.focus_handle)
    }
}

/// A page button with a runtime label (page_button's shape for a tool name).
fn page_button_dynamic(
    cx: &App,
    id: SharedString,
    label: SharedString,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tab_index(0)
        .h(px(IslandsTheme::SPACING.four))
        .px(px(IslandsTheme::SPACING.three))
        .flex()
        .items_center()
        .rounded(px(IslandsTheme::RADIUS.control))
        .text_color(if disabled { theme.ink_faint() } else { theme.ink_secondary() })
        .when(!disabled, |b| {
            b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                .on_click(move |e, window, cx| on_click(e, window, cx))
        })
        .child(
            Label::new(label)
                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small)),
        )
}

/// The status label of a tool row (store.ts STATUS_LABEL).
fn status_label(tx: &TextCatalogs, status: ide_tools::ToolStatus) -> String {
    match status {
        ide_tools::ToolStatus::Installed => tx.tx("Installed", &[]),
        ide_tools::ToolStatus::OnPath => tx.tx("On PATH", &[]),
        ide_tools::ToolStatus::Custom => tx.tx("Custom", &[]),
        ide_tools::ToolStatus::Missing => tx.tx("Missing", &[]),
    }
}

impl LanguageServersPage {
    /// The right pane (LanguageDetails): header, missing banner, the kind
    /// sections with their tool tables, the selected tool's details.
    fn language_details(
        &mut self,
        entry: LanguageEntry,
        tx: &TextCatalogs,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut pane = div()
            .id(SharedString::from(format!("language-details-{}", entry.name)))
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(spacing.one));

        // The header: language name, state badge, Install Missing.
        let state = if entry.ready {
            (theme.success(), tx.tx("Ready", &[]))
        } else if entry.partial {
            (theme.warning(), tx.tx("Partly set up", &[]))
        } else {
            (theme.warning(), tx.tx("Not set up", &[]))
        };
        let installable: Vec<String> = entry
            .missing
            .iter()
            .filter(|t| t.can_install && !self.jobs.contains_key(&t.name))
            .map(|t| t.name.clone())
            .collect();
        let mut header = div()
            .id("language-details-header")
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .child(
                Label::new(SharedString::from(if entry.name == OTHER_TOOLS {
                    tx.tx(OTHER_TOOLS, &[])
                } else {
                    entry.name.clone()
                }))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink()),
            )
            .child(
                Label::new(state.1)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(state.0),
            )
            .child(div().flex_1());
        if !installable.is_empty() {
            let names = installable.clone();
            header = header.child(page_button(
                cx,
                "language-details-install-missing".into(),
                "Install Missing ({count})",
                false,
                cx.listener(move |_, _: &ClickEvent, _, cx| {
                    for name in names.clone() {
                        cx.emit(SystemPageEvent::ToolsInstall(name));
                    }
                    cx.notify();
                }),
            ));
        }
        pane = pane.child(header);

        // The Not installed banner; each link selects its tool.
        if !entry.missing.is_empty() {
            let mut banner =
                div().id("language-details-missing").flex().items_center().gap(px(spacing.half)).flex_wrap().child(
                    Label::new(tx.tx("Not installed:", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            for tool in &entry.missing {
                let name = tool.name.clone();
                banner = banner.child(page_button_dynamic(
                    cx,
                    SharedString::from(format!("missing-tool-{}", tool.name)),
                    SharedString::from(tool.display_name.clone()),
                    false,
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.selected_tool = Some(name.clone());
                        this.rebuild_fields(window, cx);
                        cx.notify();
                    }),
                ));
            }
            pane = pane.child(banner);
        }

        // The kind sections (KINDS), each with its tables.
        for (kind, title) in [
            (ide_tools::ToolKind::LanguageServer, "Language Servers"),
            (ide_tools::ToolKind::Formatter, "Formatters"),
            (ide_tools::ToolKind::Debugger, "Debuggers"),
            (ide_tools::ToolKind::Plugin, "Plugins"),
            (ide_tools::ToolKind::Cli, "Command-Line Tools"),
        ] {
            let tools: Vec<ide_tools::ToolInfo> = entry.tools.iter().filter(|t| t.kind == kind).cloned().collect();
            if tools.is_empty() {
                continue;
            }
            let mut section = div()
                .id(SharedString::from(format!("language-kind-{:?}", kind)))
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    Label::new(tx.tx(title, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                );
            if kind == ide_tools::ToolKind::LanguageServer {
                // Interchangeable servers as radio groups (ServerChoice).
                let names: std::collections::BTreeSet<&str> = tools.iter().map(|t| t.name.as_str()).collect();
                let mut groups: Vec<Vec<String>> = Vec::new();
                let mut grouped: std::collections::BTreeSet<String> = Default::default();
                for tool in &tools {
                    if tool.alternatives.len() > 1 && tool.alternatives.iter().all(|a| names.contains(a.as_str())) {
                        let key = tool.alternatives.join("\n");
                        if !groups.iter().any(|g| g.join("\n") == key) {
                            groups.push(tool.alternatives.clone());
                            grouped.extend(tool.alternatives.iter().cloned());
                        }
                    }
                }
                for group in &groups {
                    section = section.child(self.server_choice(group, &tools, tx, window, cx));
                }
                let rest: Vec<ide_tools::ToolInfo> =
                    tools.iter().filter(|t| !grouped.contains(&t.name)).cloned().collect();
                if !rest.is_empty() {
                    if !groups.is_empty() {
                        // Additional servers (ServerSettings.tsx 220).
                        section = section.child(
                            div()
                                .id("language-additional-servers")
                                .flex()
                                .items_center()
                                .gap(px(spacing.two))
                                .child(
                                    Label::new(tx.tx("Additional servers", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary()),
                                )
                                .child(
                                    Label::new(tx.tx("Run alongside the one above", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint()),
                                ),
                        );
                    }
                    section = section.child(self.tool_table(rest.clone(), kind, tx, cx));
                }
            } else {
                section = section.child(self.tool_table(tools.clone(), kind, tx, cx));
            }
            // The selected tool's details under its table (ToolDetails).
            let selected_here = self.selected_tool.as_ref().filter(|name| entry.tools.iter().any(|t| &t.name == *name));
            if let Some(name) = selected_here
                && let Some(tool) = entry.tools.iter().find(|t| t.name == name.as_str()).cloned()
            {
                section = section.child(self.tool_details(tool, &entry.name, tx, window, cx));
            }
            pane = pane.child(section);
        }
        pane
    }

    /// One interchangeable-server radio group (ServerChoice): Automatic, the
    /// members, None; the running member tagged "In use".
    fn server_choice(
        &mut self,
        names: &[String],
        tools: &[ide_tools::ToolInfo],
        tx: &TextCatalogs,
        _window: &mut Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let members: Vec<ide_tools::ToolInfo> =
            names.iter().filter_map(|n| tools.iter().find(|t| &t.name == n)).cloned().collect();
        // The languages every member serves label the group
        // (ServerChoice title).
        let common: Vec<String> = members
            .first()
            .map(|first| first.languages.clone())
            .unwrap_or_default()
            .into_iter()
            .filter(|l| members.iter().all(|t| t.languages.contains(l)))
            .collect();
        let label = if common.is_empty() {
            tx.tx("Language server", &[])
        } else {
            tx.tx("Language server for {languages}", &[("languages", &common.join(", "))])
        };
        let enabled: Vec<String> =
            names.iter().filter(|n| ServerEntry::from_settings(n, &self.settings).enabled).cloned().collect();
        // Automatic = all enabled, None = none, else the single enabled one
        // (ServerChoice value).
        let value = if enabled.len() == names.len() {
            "auto".to_string()
        } else if enabled.is_empty() {
            "none".to_string()
        } else if enabled.len() == 1 {
            enabled[0].clone()
        } else {
            String::new()
        };
        let running = members.iter().find(|t| enabled.contains(&t.name) && t.status != ide_tools::ToolStatus::Missing);
        let mut group = div()
            .id(SharedString::from(format!("server-choice-{}", names.join("-"))))
            .role(Role::RadioGroup)
            .aria_label(SharedString::from(label.clone()))
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .child(
                div()
                    .id("server-choice-title")
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(tx.tx("Only one runs at a time", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            );
        // Automatic.
        let order = members.iter().map(|t| short_name(t, &common)).collect::<Vec<_>>().join(", ");
        let auto_names = names.to_vec();
        group = group.child(
            div()
                .id("server-choice-automatic")
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    Radio::new("server-choice-automatic-radio")
                        .label(tx.tx("Automatic", &[]))
                        .checked(value == "auto")
                        .on_click(cx.listener(move |this, _: &bool, _, cx| {
                            for name in auto_names.clone() {
                                this.set_server_enabled(&name, true, cx);
                            }
                            cx.emit(SystemPageEvent::ToolsList);
                        })),
                )
                .child(
                    Label::new(tx.tx("First available: {order}", &[("order", &order)]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
        );
        // The members.
        for tool in &members {
            let name = tool.name.clone();
            let display = tool.display_name.clone();
            let on = value == tool.name;
            let member_names = names.to_vec();
            let mut row = div()
                .id(SharedString::from(format!("server-choice-{}", tool.name)))
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    Radio::new(SharedString::from(format!("server-choice-radio-{}", tool.name)))
                        .accessibility_label(tx.tx("Use only {displayName}", &[("displayName", &display)]))
                        .checked(on)
                        .on_click(cx.listener(move |this, _: &bool, _, cx| {
                            for member in member_names.clone() {
                                this.set_server_enabled(&member, member == name, cx);
                            }
                            cx.emit(SystemPageEvent::ToolsList);
                        })),
                )
                .child(
                    Label::new(status_label(tx, tool.status))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(status_tone(&theme, tool.status)),
                )
                .child(
                    Label::new(SharedString::from(display))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                );
            if running.is_some_and(|r| r.name == tool.name) {
                row = row.child(
                    Label::new(tx.tx("In use", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.success()),
                );
            }
            row = row.child(div().flex_1()).child(
                Label::new(status_text(tx, tool))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
            group = group.child(row);
        }
        // None.
        let none_names = names.to_vec();
        group = group.child(
            div()
                .id("server-choice-none")
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    Radio::new("server-choice-none-radio").label(tx.tx("None", &[])).checked(value == "none").on_click(
                        cx.listener(move |this, _: &bool, _, cx| {
                            for name in none_names.clone() {
                                this.set_server_enabled(&name, false, cx);
                            }
                            cx.emit(SystemPageEvent::ToolsList);
                        }),
                    ),
                )
                .child(
                    Label::new(tx.tx("No language server for these files", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
        );
        group
    }

    /// The kind's table (ToolTable): status badge, name, Disabled / Update
    /// tags, status text; language servers lead with their enable checkbox.
    fn tool_table(
        &mut self,
        tools: Vec<ide_tools::ToolInfo>,
        kind: ide_tools::ToolKind,
        tx: &TextCatalogs,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut table = div()
            .id(SharedString::from(format!("tool-table-{:?}", kind)))
            .role(Role::List)
            .flex()
            .flex_col()
            .gap(px(spacing.half));
        for tool in &tools {
            let entry = ServerEntry::from_settings(&tool.name, &self.settings);
            let disabled = !entry.enabled;
            let update =
                self.updates.iter().find(|u| u.name == tool.name && tool.status == ide_tools::ToolStatus::Installed);
            let selected = self.selected_tool.as_ref() == Some(&tool.name);
            let name = tool.name.clone();
            let key_name = tool.name.clone();
            let mut row = div()
                .id(SharedString::from(format!("tool-row-{}", tool.name)))
                .role(Role::Button)
                .aria_label(SharedString::from(tool.display_name.clone()))
                .tab_index(0)
                .h(px(26.0))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .rounded(px(IslandsTheme::RADIUS.small))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.selected_tool = Some(name.clone());
                    this.rebuild_fields(window, cx);
                    cx.notify();
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if key_activates(event) {
                        this.selected_tool = Some(key_name.clone());
                        this.rebuild_fields(window, cx);
                    }
                }));
            if kind == ide_tools::ToolKind::LanguageServer {
                // Additional servers checkbox (ServerSettings.tsx 229).
                let tool_name = tool.name.clone();
                row = row.child(
                    Checkbox::new(SharedString::from(format!("tool-enabled-{}", tool.name)))
                        .label(SharedString::default())
                        .accessibility_label(SharedString::from(
                            tx.tx("Use {displayName}", &[("displayName", &tool.display_name.clone())]),
                        ))
                        .checked(!disabled)
                        .on_click(cx.listener(move |this, _: &bool, _, cx| {
                            let on = !ServerEntry::from_settings(&tool_name, &this.settings).enabled;
                            this.set_server_enabled(&tool_name, on, cx);
                            cx.emit(SystemPageEvent::ToolsList);
                        })),
                );
            }
            row = row
                .child(
                    Label::new(status_label(tx, tool.status))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(status_tone(&theme, tool.status)),
                )
                .child(
                    Label::new(SharedString::from(tool.display_name.clone()))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if disabled { theme.ink_faint() } else { theme.ink() }),
                );
            if disabled && kind != ide_tools::ToolKind::LanguageServer {
                row = row.child(
                    Label::new(tx.tx("Disabled", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                );
            }
            if let Some(update) = update {
                row = row
                    .child(
                        Label::new(tx.tx("Update", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.accent()),
                    )
                    .child(
                        Label::new(tx.tx("Version {latest} is available.", &[("latest", &update.latest)]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    );
            }
            row = row.child(div().flex_1()).child(
                Label::new(status_text(tx, tool))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
            table = table.child(row.bg(if selected {
                theme.palette.bg_tree_selected
            } else {
                theme.palette.bg_tree_hover
            }));
        }
        table
    }

    /// The selected tool under its table (ToolDetails): install actions,
    /// notices, the install job, the log, then ServerSettings / ToolSettings.
    fn tool_details(
        &mut self,
        tool: ide_tools::ToolInfo,
        language: &str,
        tx: &TextCatalogs,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let job = self.jobs.get(&tool.name).cloned();
        let update = self
            .updates
            .iter()
            .find(|u| u.name == tool.name && tool.status == ide_tools::ToolStatus::Installed)
            .cloned();
        let last = self.logs.get(&tool.name).cloned();
        let shared: Vec<String> = tool.languages.iter().filter(|l| *l != language).cloned().collect();
        let mut details = div()
            .id(SharedString::from(format!("tool-details-{}", tool.name)))
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .p(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline());
        // The header: name, homepage, install actions (ToolDetails).
        let mut header = div().id("tool-details-header").flex().items_center().gap(px(spacing.two)).child(
            Label::new(SharedString::from(tool.display_name.clone()))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink()),
        );
        if let Some(homepage) = tool.homepage.clone() {
            let url = homepage.clone();
            header = header.child(
                div()
                    .id("tool-details-homepage")
                    .role(Role::Link)
                    .aria_label(tx.tx("Homepage", &[]))
                    .tab_index(0)
                    .child(
                        Label::new(tx.tx("Homepage", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.link()),
                    )
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        header = header.child(div().flex_1());
        if tool.can_install {
            let busy = job.is_some();
            let install_name = tool.name.clone();
            header = header.child(page_button(
                cx,
                "tool-details-install".into(),
                if update.is_some() {
                    "Update"
                } else if tool.status == ide_tools::ToolStatus::Installed {
                    "Reinstall"
                } else if tool.status == ide_tools::ToolStatus::OnPath {
                    "Install IDE Copy"
                } else {
                    "Install"
                },
                busy,
                cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.emit(SystemPageEvent::ToolsInstall(install_name.clone()));
                }),
            ));
        }
        if tool.can_uninstall {
            let uninstall_name = tool.name.clone();
            header = header.child(page_button(
                cx,
                "tool-details-uninstall".into(),
                "Uninstall",
                false,
                cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.emit(SystemPageEvent::ToolsUninstall(uninstall_name.clone()));
                }),
            ));
        }
        details = details.child(header);
        if !shared.is_empty() {
            details = details.child(
                Label::new(
                    tx.tx("Also used for {others}; settings apply to all of them.", &[("others", &shared.join(", "))]),
                )
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_secondary()),
            );
        }
        if let Some(update) = &update
            && job.is_none()
        {
            details = details.child(
                Label::new(tx.tx("Version {latest} is available.", &[("latest", &update.latest)]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            );
        }
        // The install job row (JobRow): indeterminate progress while the
        // install runs (per-event fractions would need a main-thread feed
        // the stream API does not give the page).
        if let Some(job) = &job {
            let request = job.request;
            let progress = Progress::new("tool-install-progress").loading(true).h(px(4.0));
            details = details.child(
                div()
                    .id("tool-details-job")
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(progress)
                    .child(
                        Label::new(job.message.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(div().flex_1())
                    .child(page_button(
                        cx,
                        "tool-details-cancel".into(),
                        "Cancel",
                        false,
                        cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.emit(SystemPageEvent::ToolsCancel(request));
                        }),
                    )),
            );
        } else if let Some((_, Some(error))) = &last {
            details = details.child(
                Label::new(error.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger()),
            );
        }
        // The manual hint for tools that cannot be installed here
        // (ToolDetails manualHint).
        if tool.status == ide_tools::ToolStatus::Missing && !tool.can_install {
            let hint = tool
                .unavailable_reason
                .clone()
                .or_else(|| (tool.kind == ide_tools::ToolKind::Plugin).then(|| tool.install_hint.clone()).flatten());
            if let Some(hint) = hint {
                details = details.child(
                    Label::new(hint)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            }
        }
        // The install log (ToolDetails log), available once the install
        // finished and its lines drained.
        let lines = last.map(|(l, _)| l).unwrap_or_default();
        if !lines.is_empty() {
            let open = self.log_open.as_ref() == Some(&tool.name);
            let tool_name = tool.name.clone();
            let log = div()
                .id("tool-details-log-toggle")
                .child(page_button(
                    cx,
                    "tool-details-log".into(),
                    if open { "Hide install log" } else { "Show install log" },
                    false,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.log_open =
                            if this.log_open.as_deref() == Some(&tool_name) { None } else { Some(tool_name.clone()) };
                        cx.notify();
                    }),
                ))
                .when(open, |log| {
                    log.child(
                        Label::new(lines.join("\n"))
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    )
                });
            details = details.child(log);
        }
        // The settings: ServerSettings for servers, the executable for the rest.
        if tool.kind == ide_tools::ToolKind::LanguageServer {
            details = details.child(self.server_settings(tool, tx, window, cx));
        } else {
            details = details.child(self.tool_settings(tool, tx, window, cx));
        }
        details
    }

    /// The Executable section alone (ToolSettings).
    fn tool_settings(
        &mut self,
        tool: ide_tools::ToolInfo,
        tx: &TextCatalogs,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let mut section = section_header("tool-settings-executable", "Executable", &theme, tx);
        if let Some(input) = self.fields.executable.clone() {
            section = section.child(executable_row(self, tool, input, tx, window, cx));
        }
        section
    }

    /// Executable, Startup and Workspace Configuration (ServerSettings).
    fn server_settings(
        &mut self,
        tool: ide_tools::ToolInfo,
        tx: &TextCatalogs,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let entry = ServerEntry::from_settings(&tool.name, &self.settings);
        let custom = entry.is_custom();
        let mut form = div()
            .id(SharedString::from(format!("server-settings-{}", tool.name)))
            .flex()
            .flex_col()
            .gap(px(spacing.one));

        // Executable.
        let mut executable = section_header("server-settings-executable", "Executable", &theme, tx);
        if let Some(input) = self.fields.executable.clone() {
            executable = executable.child(executable_row(self, tool.clone(), input, tx, window, cx));
        }
        if tool.name == "vue-language-server"
            && let Some(input) = self.fields.vue_version.clone()
        {
            executable = executable.child(field_row(
                "server-settings-vue",
                "Vue Language Server version",
                input,
                "latest".to_string(),
                Some(tx.tx("Auto uses 3.0.x for Vue 2 projects and the latest release for Vue 3.", &[])),
                Some(Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.commit_vue_version(cx)))),
                &theme,
                tx,
            ));
        }
        if custom && let Some(input) = self.fields.root_markers.clone() {
            executable = executable.child(field_row(
                "server-settings-root-markers",
                "Root markers",
                input,
                "pyproject.toml, .git".to_string(),
                Some(tx.tx("Files marking the workspace root.", &[])),
                Some(Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.commit_root_markers(cx)))),
                &theme,
                tx,
            ));
        }
        form = form.child(executable);

        // Startup (collapsible).
        let mut startup = div().id("server-settings-startup").flex().flex_col().gap(px(spacing.half));
        startup = startup.child(section_toggle(
            "server-settings-startup-toggle",
            "Startup",
            tx.tx("Changing these restarts the server.", &[]),
            self.startup_open,
            cx.listener(|this, _: &ClickEvent, _, cx| {
                this.startup_open = !this.startup_open;
                cx.notify();
            }),
            &theme,
            tx,
        ));
        if self.startup_open {
            if let Some(input) = self.fields.args.clone() {
                startup = startup.child(field_row(
                    "server-settings-args",
                    "Arguments",
                    input,
                    format_args(&tool.default_args),
                    None,
                    Some(Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.commit_args(cx)))),
                    &theme,
                    tx,
                ));
            }
            if let Some(input) = self.fields.env.clone() {
                startup = startup.child(field_row(
                    "server-settings-env",
                    "Environment variables",
                    input,
                    "NAME=value; OTHER=value".to_string(),
                    None,
                    Some(Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.commit_env(cx)))),
                    &theme,
                    tx,
                ));
            }
            if let Some(input) = self.fields.initialization_options.clone() {
                let hint = tool
                    .default_initialization_options
                    .as_ref()
                    .map(|_| tx.tx("Merged over the defaults shown when empty.", &[]));
                startup = startup.child(field_row(
                    "server-settings-init",
                    "Initialization options",
                    input,
                    tool.default_initialization_options
                        .as_ref()
                        .map(|s| pretty_json(s))
                        .unwrap_or_else(|| "{ \"key\": \"value\" }".into()),
                    hint,
                    Some(Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.commit_initialization_options(cx)))),
                    &theme,
                    tx,
                ));
            }
        }
        form = form.child(startup);

        // Workspace Configuration (collapsible).
        let mut workspace = div().id("server-settings-workspace").flex().flex_col().gap(px(spacing.half));
        workspace = workspace.child(section_toggle(
            "server-settings-workspace-toggle",
            "Workspace Configuration",
            tx.tx("Sent to the running server; no restart needed.", &[]),
            self.workspace_open,
            cx.listener(|this, _: &ClickEvent, _, cx| {
                this.workspace_open = !this.workspace_open;
                cx.notify();
            }),
            &theme,
            tx,
        ));
        if self.workspace_open
            && let Some(input) = self.fields.workspace_settings.clone()
        {
            workspace = workspace.child(field_row(
                "server-settings-settings",
                "Settings",
                input,
                "{ \"section\": { \"key\": \"value\" } }".to_string(),
                None,
                Some(Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.commit_workspace_settings(cx)))),
                &theme,
                tx,
            ));
        }
        form = form.child(workspace);

        // Restore Defaults when the entry holds anything (ServerSettings).
        if !entry.is_default() {
            form = form.child(page_button(
                cx,
                "server-settings-restore".into(),
                "Restore Defaults",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| this.restore_defaults(cx)),
            ));
        }
        form
    }

    /// The New Language Server dialog (NewServerDialog).
    fn new_server_dialog(
        &mut self,
        dialog: NewServerDialog,
        tx: &TextCatalogs,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let problem = self.dialog_problem(&dialog, cx);
        let command_line = dialog.command.read(cx).value().to_string();
        let proposed = parse_args(&command_line)
            .and_then(|words| words.first().cloned())
            .map(|c| name_from_command(&c))
            .unwrap_or_default();
        let typed = dialog.name_typed.read(cx).value().to_string();
        let mut body = div()
            .id("new-server-dialog")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.three))
            .rounded(px(IslandsTheme::RADIUS.island))
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .child(
                Label::new(tx.tx("New Language Server", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(field_row(
                "new-server-command",
                "Command",
                dialog.command.clone(),
                "pylyzer --server".to_string(),
                None,
                None,
                &theme,
                tx,
            ))
            // The Name field's placeholder follows the command until typed
            // (NewServerDialog nameField).
            .child(field_row(
                "new-server-name",
                "Name",
                dialog.name_typed.clone(),
                if typed.trim().is_empty() { proposed } else { String::new() },
                None,
                None,
                &theme,
                tx,
            ));
        // The language picker (LanguagePicker): a filter and checkboxes.
        let filter = dialog.filter.read(cx).value().to_ascii_lowercase();
        let mut picker = div()
            .id("new-server-languages")
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .child(
                Label::new(tx.tx("Languages", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                Input::new(&dialog.filter)
                    .h(px(FIELD_HEIGHT))
                    .bordered(true)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui)),
            );
        let shown: Vec<(String, String)> = self
            .known_languages
            .iter()
            .filter(|(name, id)| {
                filter.trim().is_empty()
                    || name.to_ascii_lowercase().contains(filter.trim())
                    || id.contains(filter.trim())
            })
            .cloned()
            .collect();
        let mut any = false;
        for (name, id) in &shown {
            any = true;
            let id = id.clone();
            let checked = dialog.languages.contains(&id);
            picker = picker.child(
                Checkbox::new(SharedString::from(format!("new-server-language-{}", id)))
                    .label(name.clone())
                    .checked(checked)
                    .on_click(cx.listener(move |this, _: &bool, _, cx| {
                        let Some(dialog) = this.dialog.as_mut() else { return };
                        if !dialog.languages.remove(&id) {
                            dialog.languages.insert(id.clone());
                        }
                        cx.notify();
                    })),
            );
        }
        if !any {
            picker = picker.child(
                Label::new(tx.tx("No languages match.", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        body = body
            .child(picker)
            // The problem or the note (NewServerDialog footer).
            .child(
                Label::new(problem.unwrap_or_else(|| {
                    tx.tx("Any language server that talks LSP over stdio, with its arguments.", &[])
                }))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_faint()),
            );
        let invalid = self.dialog.as_ref().map(|d| self.dialog_problem(d, cx).is_some()).unwrap_or(true);
        body = body.child(
            div()
                .id("new-server-buttons")
                .flex()
                .gap(px(spacing.one))
                .child(page_button(
                    cx,
                    "new-server-ok".into(),
                    "OK",
                    invalid,
                    cx.listener(|this, _: &ClickEvent, window, cx| this.confirm_new_server(window, cx)),
                ))
                .child(page_button(
                    cx,
                    "new-server-cancel".into(),
                    "Cancel",
                    false,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    }),
                )),
        );
        window.prevent_default();
        body
    }
}

/// "ty (Python)" is just "ty" next to "Language server for Python"
/// (LanguageServersPage.tsx shortName).
fn short_name(tool: &ide_tools::ToolInfo, languages: &[String]) -> String {
    let suffix =
        tool.display_name.rfind(" (").and_then(|i| tool.display_name[i + 2..].strip_suffix(')')).map(str::to_string);
    match suffix {
        Some(s) if languages.contains(&s) => tool.display_name[..tool.display_name.len() - s.len() - 3].to_string(),
        _ => tool.display_name.clone(),
    }
}

/// "{version} · {status}" or the status alone (statusText).
fn status_text(tx: &TextCatalogs, tool: &ide_tools::ToolInfo) -> String {
    let status = status_label(tx, tool.status);
    match &tool.version {
        Some(version) if !version.is_empty() => format!("{} · {}", version, status),
        _ => status,
    }
}

/// The status tone (STATUS_TONE: success / accent / warning).
fn status_tone(theme: &IslandsTheme, status: ide_tools::ToolStatus) -> Hsla {
    match status {
        ide_tools::ToolStatus::Installed => theme.success(),
        ide_tools::ToolStatus::OnPath | ide_tools::ToolStatus::Custom => theme.accent(),
        ide_tools::ToolStatus::Missing => theme.warning(),
    }
}

/// A titled section header (Section's title).
fn section_header(id: &'static str, title: &'static str, theme: &IslandsTheme, tx: &TextCatalogs) -> Stateful<Div> {
    let typography = IslandsTheme::TYPOGRAPHY;
    div().id(id).flex().flex_col().gap(px(IslandsTheme::SPACING.half)).child(
        Label::new(tx.tx(title, &[]))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .text_color(theme.ink()),
    )
}

/// A collapsible section's toggle header (Section collapsible).
fn section_toggle(
    id: &'static str,
    title: &'static str,
    note: String,
    open: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    theme: &IslandsTheme,
    tx: &TextCatalogs,
) -> Stateful<Div> {
    let typography = IslandsTheme::TYPOGRAPHY;
    let spacing = IslandsTheme::SPACING;
    let icon = if open { CHEVRON_DOWN_SVG } else { CHEVRON_RIGHT_SVG };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(tx.tx(title, &[]))
        .tab_index(0)
        .flex()
        .items_center()
        .gap(px(spacing.half))
        .on_click(on_click)
        .child(Icon::default().data(icon).with_size(px(14.0)).text_color(theme.ink_faint()))
        .child(
            Label::new(tx.tx(title, &[]))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink()),
        )
        .child(
            Label::new(note)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_faint()),
        )
        .child(div().flex_1().h(px(1.0)).bg(theme.hairline()))
}

/// "Label: [input]" with an optional hint under it (Row + Field). Enter in
/// the field commits it through `on_enter` (the TS page's field set).
fn field_row(
    id: &'static str,
    label: &'static str,
    input: Entity<InputState>,
    _placeholder: String,
    hint: Option<String>,
    on_enter: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
    theme: &IslandsTheme,
    tx: &TextCatalogs,
) -> Stateful<Div> {
    let typography = IslandsTheme::TYPOGRAPHY;
    let spacing = IslandsTheme::SPACING;
    let mut row = div().id(id).flex().items_start().gap(px(spacing.two)).child(
        Label::new(tx.tx(label, &[]))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .text_color(theme.ink_secondary())
            .w(px(150.0))
            .flex_none()
            .mt(px(4.0)),
    );
    let mut wrap = div().flex_1().flex().flex_col().gap(px(spacing.half));
    let field = Input::new(&input).h(px(FIELD_HEIGHT)).bordered(true);
    if let Some(on_enter) = on_enter {
        wrap = wrap
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" {
                    on_enter(&ClickEvent::default(), window, cx);
                }
            })
            .child(field);
    } else {
        wrap = wrap.child(field);
    }
    if let Some(hint) = hint {
        wrap = wrap.child(
            Label::new(hint)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_faint()),
        );
    }
    row = row.child(wrap);
    row
}

/// The Command / Path field with its hint and Browse button (ExecutableRow).
fn executable_row(
    page: &LanguageServersPage,
    tool: ide_tools::ToolInfo,
    input: Entity<InputState>,
    tx: &TextCatalogs,
    _window: &mut Window,
    cx: &Context<LanguageServersPage>,
) -> Stateful<Div> {
    let theme = page.theme.clone();
    let spacing = IslandsTheme::SPACING;
    let typography = IslandsTheme::TYPOGRAPHY;
    let entry = ServerEntry::from_settings(&tool.name, &page.settings);
    let custom = entry.is_custom();
    let label = if custom { "Command" } else { "Path" };
    // Where the executable was found, or what is wrong with it
    // (executableHint).
    let hint = if let Some(error) = tool.custom_error.clone() {
        error
    } else if let Some(path) = tool.path.as_ref() {
        let text = path.to_string_lossy().to_string();
        match &tool.version {
            Some(version) if !version.is_empty() => format!("{} {} ({})", tx.tx("Using", &[]), text, version),
            _ => format!("{} {}", tx.tx("Using", &[]), text),
        }
    } else {
        tool.install_hint.clone().unwrap_or_else(|| tx.tx("Not found on PATH.", &[]))
    };
    let mut wrap = div()
        .id("executable-field")
        .flex()
        .items_center()
        .gap(px(spacing.half))
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "enter" {
                this.commit_executable(cx);
            }
        }))
        .child(Input::new(&input).bordered(true).font_family(typography.font_ui).text_size(px(typography.fs_ui)));
    // Browse: the platform file prompt (chooseExecutable). The window owns
    // the prompt (no App-level window in the page callback), so the page
    // emits an event and settings/mod.rs picks the path and commits it.
    let browse_tool = tool.name.clone();
    wrap = wrap.child(page_button(
        cx,
        "executable-browse".into(),
        "Browse…",
        false,
        cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.emit(SystemPageEvent::BrowseServerExecutable(browse_tool.clone()));
        }),
    ));
    div()
        .id("executable-row")
        .flex()
        .items_start()
        .gap(px(spacing.two))
        .child(
            Label::new(tx.tx(label, &[]))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink_secondary())
                .w(px(150.0))
                .flex_none()
                .mt(px(4.0)),
        )
        .child(
            div().flex_1().flex().flex_col().gap(px(spacing.half)).child(wrap).child(
                Label::new(hint)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(if tool.custom_error.is_some() { theme.danger() } else { theme.ink_faint() }),
            ),
        )
}
/// Settings › Languages & Frameworks › .NET (DotnetPage.tsx): the SDK
/// `dotnet` uses for the project and the `sdk.version` pin in its
/// `global.json`. Nothing is kept in the IDE's settings; the page only
/// reads `sdk_dotnet_status` and writes through `sdk_dotnet_pin`.
pub struct DotnetPage {
    theme: IslandsTheme,
    /// The last status answer (status and the load's error, if any).
    answer: Option<Result<ide_sdk::dotnet::DotnetStatus, String>>,
    /// The SDK version Select (installed SDKs plus the pinned version
    /// when it is missing).
    version_select: Option<Entity<SelectState<Vec<String>>>>,
    loading: bool,
}

impl DotnetPage {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        cx.emit(SystemPageEvent::DotnetStatus);
        Self { theme, answer: None, version_select: None, loading: true }
    }

    /// sdk_dotnet_status resolved (the page's load): the rows and the
    /// version Select rebuild from the answer; a pin refreshes it.
    pub fn status_updated(
        &mut self,
        status: Result<ide_sdk::dotnet::DotnetStatus, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut select = None;
        if let Ok(status) = &status {
            let options: Vec<String> = status
                .sdks
                .iter()
                .filter_map(|sdk| sdk.version.clone())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            let pinned = status.global_json.as_ref().and_then(|file| file.version.clone());
            let options = match pinned.as_ref() {
                // global.json asks for a version that is not installed
                // (DotnetPage.tsx's " (not installed)" option): pin keeps
                // the value selectable.
                Some(version) if !options.contains(version) => {
                    let mut all = options;
                    all.push(version.clone());
                    all
                }
                _ => options,
            };
            let selected =
                pinned.as_ref().and_then(|version| options.iter().position(|option| option == version)).unwrap_or(0);
            let state = cx.new(|cx| {
                SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(selected)), window, cx)
            });
            cx.subscribe(&state, |_, _, event: &SelectEvent<Vec<String>>, cx| {
                if let SelectEvent::Confirm(Some(text)) = event {
                    cx.emit(SystemPageEvent::DotnetPin(text.clone()));
                }
            })
            .detach();
            select = Some(state);
        }
        self.answer = Some(status);
        self.version_select = select;
        self.loading = false;
        cx.notify();
    }

    /// A pin (or its error) landed: the whole status reloads, like
    /// DotnetPage.tsx's `load(change)`.
    pub fn pin_finished(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        cx.emit(SystemPageEvent::DotnetStatus);
    }
}

impl EventEmitter<SystemPageEvent> for DotnetPage {}

impl Render for DotnetPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut page = div().id("dotnet-page").flex().flex_col().gap(px(spacing.one));
        let answer = match &self.answer {
            Some(answer) => answer.clone(),
            // The first `dotnet` run can take a while (first-run setup):
            // the page keeps Detecting until the answer lands.
            None => {
                return page
                    .child(
                        Label::new(tx.tx("Detecting installations", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    )
                    .into_any_element();
            }
        };
        let status = match answer {
            Ok(status) => status,
            Err(error) => {
                return page
                    .child(
                        Label::new(error)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    )
                    .into_any_element();
            }
        };
        // DotnetPage.tsx's problems row: what is wrong with the SDK setup.
        let pinned = status.global_json.as_ref().and_then(|file| file.version.clone());
        let missing = pinned.as_ref().is_some_and(|pinned| {
            !status.sdks.is_empty() && !status.sdks.iter().any(|sdk| sdk.version.as_deref() == Some(pinned.as_str()))
        });
        if !status.found {
            page = page.child(
                Label::new(tx.tx("dotnet was not found on PATH.", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger()),
            );
        }
        if let Some(file) = &status.global_json
            && let Some(error) = &file.error
        {
            page = page.child(
                Label::new(tx.tx(
                    "global.json is not valid JSON, so dotnet ignores it or fails to start: {error}",
                    &[("error", error.as_str())],
                ))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.danger()),
            );
        }
        if missing {
            let pinned = pinned.unwrap_or_default();
            page = page.child(
                Label::new(
                    tx.tx("global.json asks for {pinned}, which is not installed.", &[("pinned", pinned.as_str())]),
                )
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.danger()),
            );
        }
        // SDK in use / global.json file (the two read-only rows).
        let effective = status.effective.clone().unwrap_or_else(|| "—".into());
        page = page.child(
            div()
                .id("dotnet-effective-row")
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    div().w(px(220.0)).child(
                        Label::new(tx.tx("SDK in use", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
                )
                .child(
                    Label::new(effective)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                ),
        );
        let file_text =
            status.global_json.as_ref().map(|file| file.path.display().to_string()).unwrap_or_else(|| "—".into());
        page = page.child(
            div()
                .id("dotnet-global-json-row")
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    div().w(px(220.0)).child(
                        Label::new(tx.tx("global.json file", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
                )
                .child(
                    Label::new(file_text)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                ),
        );
        // SDK version: the Select plus Detect again (DotnetPage.tsx's
        // refresh IconButton).
        let select = self.version_select.clone();
        let version_row = div().id("dotnet-version-row").flex().items_center().gap(px(spacing.two)).child(
            div().w(px(220.0)).child(
                Label::new(tx.tx("SDK version", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            ),
        );
        let version_row = match select {
            Some(select) => version_row.child(Select::new(&select).h(px(FIELD_HEIGHT))),
            None => version_row.child(
                Label::new(tx.tx("Not pinned", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            ),
        };
        page = page.child(version_row);
        if self.loading {
            page = page.child(
                Label::new(tx.tx("Detecting installations", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );
        }
        // Installed SDKs (the list row).
        page = page.child(
            div()
                .id("dotnet-installed-row")
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    div().w(px(220.0)).child(
                        Label::new(tx.tx("Installed SDKs", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
                )
                .child(
                    Label::new(
                        status
                            .sdks
                            .iter()
                            .map(|sdk| format!("{} · {}", sdk.version.clone().unwrap_or_default(), sdk.path.display()))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
                ),
        );
        page.into_any_element()
    }
}

/// webServer.tsx's parsePort: 1-65535 or None.
fn parse_web_port(text: &str) -> Option<u16> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) || trimmed.len() > 5 {
        return None;
    }
    let value: u32 = trimmed.parse().ok()?;
    (1..=65535).contains(&value).then_some(value as u16)
}

/// The Web Server page (webServer.tsx): the embedded server's Status row
/// with Start/Stop and Open in Browser, then the Sign-in section
/// (Username, Password, Access token) and the Listener section (Port,
/// Host). Global only; every field commits one `settings_set` on Enter or
/// blur-equivalent (the TS `useSetting` writers).
pub struct WebServerPage {
    theme: IslandsTheme,
    username_input: Entity<InputState>,
    password_input: Entity<InputState>,
    token_input: Entity<InputState>,
    port_input: Entity<InputState>,
    host_input: Entity<InputState>,
    /// The running server's status (useStatus); None before the first
    /// `web_server_status` answer.
    status: Option<ide_core::settings::WebServerStatus>,
    /// A Start/Stop in flight (ServerControl's pending).
    pending: bool,
    /// The Start/Stop failure line (ServerControl's error).
    error: Option<String>,
    /// The URL row's read-only input state, created on first render while
    /// the server runs.
    url_input: Option<Entity<InputState>>,
    focus_handle: FocusHandle,
}

impl EventEmitter<SystemPageEvent> for WebServerPage {}

impl WebServerPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let web = &settings.web_server;
        let this = Self {
            theme,
            username_input: value_input(&web.username, window, cx),
            password_input: value_input(&web.password, window, cx),
            token_input: value_input(&web.token, window, cx),
            port_input: value_input(&web.port.map(|p| p.to_string()).unwrap_or_default(), window, cx),
            host_input: value_input(web.host.as_deref().unwrap_or_default(), window, cx),
            status: None,
            pending: false,
            error: None,
            url_input: None,
            focus_handle: cx.focus_handle(),
        };
        // The status row loads on mount (webServer.tsx useStatus).
        cx.emit(SystemPageEvent::WebServerLoad);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        let web = settings.web_server;
        for (input, value) in [
            (&self.username_input, web.username.clone()),
            (&self.password_input, web.password.clone()),
            (&self.token_input, web.token.clone()),
            (&self.port_input, web.port.map(|p| p.to_string()).unwrap_or_default()),
            (&self.host_input, web.host.clone().unwrap_or_default()),
        ] {
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        }
        cx.notify();
    }

    /// The status row's answer (useStatus's load).
    pub fn status_updated(
        &mut self,
        status: Result<ide_core::settings::WebServerStatus, String>,
        cx: &mut Context<Self>,
    ) {
        match status {
            Ok(status) => self.status = Some(status),
            Err(message) => self.error = Some(message),
        }
        cx.notify();
    }

    /// Start/Stop resolved: reload the status row (ServerControl's done).
    pub fn toggle_done(&mut self, cx: &mut Context<Self>) {
        self.pending = false;
        cx.emit(SystemPageEvent::WebServerLoad);
        cx.notify();
    }

    /// Start/Stop failed (ServerControl's catch).
    pub fn toggle_failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.pending = false;
        self.error = Some(message);
        cx.notify();
    }

    /// Whether the server runs (ServerControl's `running`).
    pub fn running(&self) -> Option<bool> {
        self.status.as_ref().map(|s| s.running)
    }

    fn commit_field(&mut self, key: &'static str, text: String, cx: &mut Context<Self>) {
        let raw = match key {
            // PortRow: empty clears the setting (setPort(null)); invalid
            // text never commits (parsePort gate).
            "webServer.port" => match parse_web_port(&text) {
                Some(port) => serde_json::json!(port).to_string(),
                None if text.trim().is_empty() => "null".into(),
                None => return,
            },
            // HostRow: empty clears the setting (setHost(null)).
            "webServer.host" if text.trim().is_empty() => "null".into(),
            _ => serde_json::json!(text).to_string(),
        };
        cx.emit(SystemPageEvent::Commit(SettingsScope::Global, key.to_string(), raw));
    }
}

impl Render for WebServerPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status.clone();
        let running = status.as_ref().is_some_and(|s| s.running);
        let url_input = running.then(|| self.url_display(window, cx));
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut page = div().id("web-server-page").flex().flex_col().gap(px(spacing.two));

        // The page's section label (webServer.tsx:230 "Web UI server").
        page = page.child(
            Label::new(tx.tx("Web UI server", &[]))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink()),
        );

        // ServerControl (webServer.tsx:44-110, section label "Web UI server"):
        // Status, the toggle button, the URL row and the two running notes.
        if let Some(status) = &status {
            let line = if running {
                match &status.error {
                    Some(error) => tx.tx("Failed to start: {error}", &[("error", error)]),
                    None => tx.tx("Running on {url}", &[("url", status.url.as_deref().unwrap_or(""))]),
                }
            } else {
                tx.tx("Stopped", &[])
            };
            page = page
                .child(
                    div()
                        .id("web-server-status-row")
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .child(
                            div().w(px(220.0)).child(
                                Label::new(tx.tx("Status", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                        )
                        .child(
                            Label::new(line)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(if status.error.is_some() {
                                    theme.danger()
                                } else {
                                    theme.ink_secondary()
                                }),
                        ),
                )
                .child(
                    div()
                        .id("web-server-toggle-row")
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .child(page_button(
                            cx,
                            "web-server-toggle".into(),
                            if running { "Stop Web Server" } else { "Start Web Server" },
                            self.pending,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.error = None;
                                this.pending = true;
                                cx.emit(SystemPageEvent::WebServerToggle);
                            }),
                        ))
                        .when_some(self.error.clone(), |row, error| {
                            row.child(
                                Label::new(error)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.danger()),
                            )
                        }),
                );
            if running && let Some(url) = status.url.clone() {
                page = page.child(
                    div()
                        .id("web-server-url-row")
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .child(
                            div().w(px(220.0)).child(
                                Label::new(tx.tx("URL", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                        )
                        .child(
                            div().flex_1().max_w(px(320.0)).child(
                                Input::new(&url_input.expect("running"))
                                    .h(px(FIELD_HEIGHT))
                                    .bordered(true)
                                    .readonly(true)
                                    .font_family(typography.font_mono)
                                    .text_size(px(typography.fs_ui)),
                            ),
                        )
                        .child(page_button(cx, "web-server-open".into(), "Open in Browser", false, {
                            let url = url.clone();
                            cx.listener(move |_, _: &ClickEvent, _, cx| {
                                cx.emit(SystemPageEvent::WebServerOpenUrl(url.clone()))
                            })
                        })),
                );
            }
            if running {
                for (id, text) in [
                    ("web-server-note-apply", "Settings changes take effect the next time the server starts."),
                    (
                        "web-server-note-background",
                        "While the server runs, the app keeps running in the background with a tray icon, even with all windows closed",
                    ),
                ] {
                    page = page.child(
                        div().id(id).child(
                            Label::new(tx.tx(text, &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        ),
                    );
                }
            }
        }

        // Sign-in section (webServer.tsx:230-256).
        page = page
            .child(
                Label::new(tx.tx("Sign-in", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(self.field_row(cx, "web-server-username", "Username", &self.username_input, "webServer.username", Some("Sign-in username for the web IDE. Default: user")))
            .child(self.field_row(cx, "web-server-password", "Password", &self.password_input, "webServer.password", Some("Sign-in password for the web IDE. Default: user")))
            .child(self.field_row(cx, "web-server-token", "Access token", &self.token_input, "webServer.token", Some("Optional fixed token that also authenticates (?token= links and the Bearer header). Empty means the sign-in form is the only way in.")));

        // Listener section (webServer.tsx:258-262).
        page = page
            .child(
                Label::new(tx.tx("Listener", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(self.field_row(
                cx,
                "web-server-port",
                "Port",
                &self.port_input,
                "webServer.port",
                Some("Used when --port and OPENIDEA_PORT are absent."),
            ))
            .child(self.field_row(
                cx,
                "web-server-host",
                "Host",
                &self.host_input,
                "webServer.host",
                Some("Used when --host and OPENIDEA_HOST are absent."),
            ));
        page
    }
}

impl WebServerPage {
    /// The URL row's read-only input state (created on first render while
    /// the server runs, refreshed with each status).
    fn url_display(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let url = self.status.as_ref().and_then(|s| s.url.clone()).unwrap_or_default();
        if let Some(state) = self.url_input.clone() {
            state.update(cx, |state, cx| state.set_value(url, window, cx));
            return state;
        }
        let state = value_input(&url, window, cx);
        self.url_input = Some(state.clone());
        state
    }

    /// One label + input row with an optional hint (Form Row). Enter
    /// commits the field (the TS writers run on change/blur; the port also
    /// shows the invalid hint while the draft parses to nothing).
    fn field_row(
        &self,
        cx: &Context<Self>,
        id: &'static str,
        label: &'static str,
        input: &Entity<InputState>,
        key: &'static str,
        hint: Option<&'static str>,
    ) -> Stateful<Div> {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let input = input.clone();
        let input_for_key = input.clone();
        let mut hint_text = hint.map(|h| tx.tx(h, &[]));
        if key == "webServer.port" {
            let draft = input.read(cx).value().to_string();
            if !draft.trim().is_empty() && parse_web_port(&draft).is_none() {
                hint_text = Some(tx.tx("Enter a port between 1 and 65535.", &[]));
            }
        }
        let mut row = div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.two))
            .child(
                div().w(px(220.0)).child(
                    Label::new(tx.tx(label, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .max_w(px(260.0))
                    .on_key_down(cx.listener(move |this: &mut WebServerPage, event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "enter" {
                            let text = input_for_key.read(cx).value().to_string();
                            this.commit_field(key, text, cx);
                        }
                    }))
                    .child(
                        Input::new(&input)
                            .h(px(FIELD_HEIGHT))
                            .bordered(true)
                            .when(key == "webServer.password", |i| i.mask_toggle())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            );
        if let Some(hint) = hint_text {
            row = row.child(
                div().flex_1().child(
                    Label::new(hint)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint()),
                ),
            );
        }
        row
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_groups_match_the_reference() {
        assert_eq!(NOTIFICATION_GROUPS.len(), 10);
        assert_eq!(NOTIFICATION_GROUPS[0], ("system", "System Messages"));
        assert_eq!(NOTIFICATION_GROUPS[9], ("distractionFree", "Distraction Free Mode"));
    }

    #[test]
    fn proxy_problem_mirrors_the_ts_validation() {
        let proxy = |host: &str, port: u16, authenticate: bool, login: &str| ProxySettings {
            mode: ProxyMode::Manual,
            host: host.into(),
            port,
            authenticate,
            login: login.into(),
            ..ProxySettings::default()
        };
        assert!(proxy("", 80, false, "").problem().is_some());
        assert!(proxy("a/b", 80, false, "").problem().is_some());
        assert!(proxy("ok", 0, false, "").problem().is_some());
        assert!(proxy("ok", 80, true, " ").problem().is_some());
        assert!(proxy("ok", 80, false, "").problem().is_none());
        let auto = ProxySettings { mode: ProxyMode::Auto, ..ProxySettings::default() };
        assert!(auto.problem().is_none());
    }

    #[test]
    fn profile_helpers_match_the_ts_model() {
        let mut settings = Settings::default();
        settings.inspections.profile = "ide:mine".into();
        settings
            .inspections
            .ide_profiles
            .insert("mine".into(), CustomInspectionProfile { name: "Mine".into(), overrides: BTreeMap::new() });
        assert_eq!(profile_location("project"), (ProfileLevel::Project, None));
        assert_eq!(profile_location("ide:mine"), (ProfileLevel::Ide, Some("mine")));
        assert_eq!(profile_label(&settings, "ide:mine"), "Mine");
        assert_eq!(profile_label(&settings, "default"), "Default");
        assert_eq!(profile_label(&settings, "project"), "Project Default");
        assert_eq!(effective_profile_id(&settings, false), "ide:mine");
        settings.inspections.profile = "project:gone".into();
        assert_eq!(effective_profile_id(&settings, true), "default");
        let entries = list_profiles(&settings, true);
        assert!(entries.iter().any(|e| e.id == "project"));
        assert!(entries.iter().any(|e| e.id == "ide:mine"));
        assert!(!list_profiles(&settings, false).iter().any(|e| e.id == "project"));
    }

    #[test]
    fn new_profile_key_slugs_and_dedupes() {
        let mut map = BTreeMap::new();
        assert_eq!(new_profile_key("My Profile", &map), "my-profile");
        map.insert("my-profile".into(), CustomInspectionProfile::default());
        assert_eq!(new_profile_key("My Profile", &map), "my-profile-2");
        assert_eq!(new_profile_key("???", &map), "profile");
    }

    #[test]
    fn interpreter_rows_merge_detection_and_added_minus_hidden() {
        let detected = vec![InterpreterRow {
            path: "/usr/bin/python3".into(),
            name: "Python 3.13".into(),
            source: "system".into(),
            added: false,
        }];
        let added = vec!["/envs/a/bin/python".to_string(), "/usr/bin/python3".to_string()];
        let hidden = vec!["/envs/a/bin/python".to_string()];
        let rows = interpreter_rows(&detected, &added, &hidden);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, "/usr/bin/python3");
        assert!(!rows[0].added);
    }
}
