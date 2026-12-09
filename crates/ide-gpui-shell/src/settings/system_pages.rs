//! Settings pages with entity bodies for the System Settings, Notifications,
//! Python interpreters and Inspections groups: HTTP Proxy (httpProxy.tsx),
//! Settings Sync (settingsSync.tsx), Notifications (behavior.tsx:1272),
//! All Interpreters (PythonInterpretersPage.tsx) and the inspection
//! profile rows (InspectionsBody.tsx:114). Row-shaped slices of these
//! pages stay on the row model; each custom page commits whole keys
//! through the same `settings_set` route the row pages use.

use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Stateful, Styled, Window, div, px,
};
use ide_core::inspection_settings::CustomInspectionProfile;
use ide_core::proxy_settings::{ProxyKind, ProxyMode};
use ide_core::settings::{NotificationGroupSettings, ProxySettings, Settings};
use ide_gpui::platform::i18n;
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

/// The event every page here emits. The window owns the host runtime: it
/// persists `Commit` keys, runs the Sync Now / Check Connection host calls
/// and answers the interpreter queries.
#[derive(Clone, Debug, PartialEq, Eq)]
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
