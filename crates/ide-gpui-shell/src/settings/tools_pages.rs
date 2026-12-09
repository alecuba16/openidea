//! Settings › Tools / Build Deployment list-editor pages with entity
//! bodies: External Tools (tools.tsx ExternalToolsEditor), SSH
//! Configurations (SshBody.tsx SshConfigsEditor), Deployment
//! (DeploymentBody.tsx DeploymentServersEditor) and Deployment Options
//! (DeploymentBody.tsx ExcludeNamesRow + the page's three rows). Each
//! commit persists one settings key through the same `settings_set` route
//! the row pages use; SSH / external tools commit Global scope, deployment
//! Project scope (their TS `projectScope`).

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::error::ErrorKind;
use ide_core::remote_settings::{
    AutoUpload, DeploymentGroup, DeploymentMapping, DeploymentServer, DeploymentType, SshAuth, SshConfiguration,
};
use ide_core::settings::{ExternalTool, Settings};
use ide_gpui::platform::i18n;
use ide_workspace::settings::SettingsScope;

use super::build_pages::{FIELD_HEIGHT, field_state, form_row, note, toolbar_button};

// ---------------------------------------------------------------------------
// Plain data (tools.tsx / SshBody.tsx / DeploymentBody.tsx ported).

/// The external tool macros the TS Insert Macro menu offers
/// (workflowSettings.ts EXTERNAL_TOOL_MACROS).
pub const EXTERNAL_TOOL_MACROS: &[(&str, &str)] = &[
    ("$FilePath$", "Absolute path of the current file"),
    ("$FileDir$", "Directory of the current file"),
    ("$FileName$", "Name of the current file"),
    ("$FileNameWithoutExtension$", "File name without extension"),
    ("$FileExt$", "Extension of the current file"),
    ("$FileRelativePath$", "Path of the current file relative to the project"),
    ("$FileDirRelativeToProjectRoot$", "Directory of the current file relative to the project"),
    ("$ProjectFileDir$", "Project root directory"),
    ("$ProjectName$", "Project name"),
    ("$LineNumber$", "Caret line number (1-based)"),
    ("$ColumnNumber$", "Caret column number (1-based)"),
    ("$SelectedText$", "Text selected in the editor"),
    ("$Prompt$", "Asks for a value when the tool runs"),
];

/// A fresh id for a new SSH configuration or deployment server
/// (`newRemoteId`, remoteSettings.ts:283).
pub fn new_remote_id(prefix: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("{prefix}-{stamp:x}-{n:x}")
}

/// The stored string of an auth kind (SshBody.tsx AUTH values).
fn auth_value(auth: SshAuth) -> &'static str {
    match auth {
        SshAuth::Password => "password",
        SshAuth::KeyPair => "keyPair",
        SshAuth::OpenSsh => "openSsh",
    }
}

fn auth_of(value: &str) -> SshAuth {
    match value {
        "password" => SshAuth::Password,
        "keyPair" => SshAuth::KeyPair,
        _ => SshAuth::OpenSsh,
    }
}

/// A port typed in the Port field (sshConnection.ts parseSshPort): None
/// when empty or invalid.
pub fn parse_ssh_port(text: &str) -> Option<u16> {
    let n: u32 = text.trim().parse().ok()?;
    (1..=65535).contains(&n).then_some(n as u16)
}

/// What a failed SSH test asks for (sshConnection.ts sshTestRemedy).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SshRemedy {
    TrustHostKey,
    Secret,
    None,
}

pub fn ssh_test_remedy(kind: Option<ErrorKind>, message: &str, auth: SshAuth) -> SshRemedy {
    if message.starts_with("Unknown SSH host key") {
        return SshRemedy::TrustHostKey;
    }
    if kind != Some(ErrorKind::PermissionDenied) {
        return SshRemedy::None;
    }
    if message.starts_with("SSH host key ") {
        return SshRemedy::None;
    }
    if message.starts_with("SSH password required")
        || message.starts_with("SSH key passphrase required")
        || message.starts_with("cannot decrypt SSH key")
        || message.starts_with("FTP password required")
        || message.starts_with("FTP authentication failed")
    {
        return SshRemedy::Secret;
    }
    if message.starts_with("SSH authentication failed") && auth != SshAuth::OpenSsh {
        return SshRemedy::Secret;
    }
    SshRemedy::None
}

/// The `FsConnection` a deployment server connects with
/// (remoteSettings.ts deploymentConnection).
pub fn deployment_connection(server: &DeploymentServer) -> ide_ssh::FsConnection {
    match server.kind {
        DeploymentType::Local => ide_ssh::FsConnection::Local,
        DeploymentType::Sftp => ide_ssh::FsConnection::Sftp { ssh: server.ssh_config.clone() },
        DeploymentType::Ftp => {
            ide_ssh::FsConnection::Ftp { server: server.id.clone(), secure: false, ftp: server.ftp.clone() }
        }
        DeploymentType::Ftps => {
            ide_ssh::FsConnection::Ftp { server: server.id.clone(), secure: true, ftp: server.ftp.clone() }
        }
    }
}

/// Whether `server` has what it needs to connect (deploymentConnectable).
pub fn deployment_connectable(server: &DeploymentServer) -> bool {
    match server.kind {
        DeploymentType::Sftp => !server.ssh_config.is_empty(),
        DeploymentType::Ftp | DeploymentType::Ftps => !server.ftp.host.trim().is_empty(),
        DeploymentType::Local => true,
    }
}

/// The default server after `servers` changed: kept when still present,
/// else the first one (deploymentModel.ts fixDefaultServer).
pub fn fix_default_server(servers: &[DeploymentServer], default_server: &str, groups: &[DeploymentGroup]) -> String {
    if servers.iter().any(|s| s.id == default_server) || groups.iter().any(|g| g.id == default_server) {
        default_server.to_string()
    } else {
        servers.first().map(|s| s.id.clone()).unwrap_or_default()
    }
}

/// `groups` without members that are no longer in `servers` (pruneGroups).
pub fn prune_groups(groups: &[DeploymentGroup], servers: &[DeploymentServer]) -> Vec<DeploymentGroup> {
    groups
        .iter()
        .map(|g| {
            if g.servers.iter().any(|id| !servers.iter().any(|s| s.id == *id)) {
                DeploymentGroup {
                    servers: g.servers.iter().filter(|id| servers.iter().any(|s| s.id == **id)).cloned().collect(),
                    ..g.clone()
                }
            } else {
                g.clone()
            }
        })
        .collect()
}

/// "Server 3": the first free "Server <n>" name (deploymentModel.ts).
pub fn next_server_name(servers: &[DeploymentServer]) -> String {
    let names: Vec<&str> = servers.iter().map(|s| s.name.as_str()).collect();
    let mut n = servers.len() + 1;
    while names.contains(&format!("Server {n}").as_str()) {
        n += 1;
    }
    format!("Server {n}")
}

/// `.git;.idea; *.pyc` to a trimmed, deduplicated list (deploymentModel.ts
/// parseExcludes / formatExcludes).
pub fn parse_excludes(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in text.split(';') {
        let part = part.trim();
        if !part.is_empty() && !out.iter().any(|s| s == part) {
            out.push(part.to_string());
        }
    }
    out
}

pub fn format_excludes(names: &[String]) -> String {
    names.join(";")
}

/// The event all four pages emit. Commits carry their scope (SSH / external
/// tools Global, deployment Project); the rest ride the host's ssh / deploy
/// ops, which work without a live host too (errors land in the status).
#[derive(Clone, Debug, PartialEq)]
pub enum ToolsPageEvent {
    Commit(SettingsScope, String, String),
    /// Test Connection with the configuration as edited (ssh_test).
    TestSsh(SshConfiguration, Option<String>),
    /// Trust the unknown host key of configuration `id` (ssh_trust_host).
    TrustSsh(String),
    /// Remember (or, with None, forget) a password / passphrase (ssh_set_secret).
    SetSshSecret(String, Option<String>, bool),
    /// Test a deployment server's connection (deploy_test_connection).
    TestDeployment(ide_ssh::FsConnection, String, Option<String>),
}

// ---------------------------------------------------------------------------
// External Tools (tools.tsx ExternalToolsEditor).

/// The External Tools page: the list with its toolbar and the selected
/// tool's fields.
pub struct ExternalToolsPage {
    theme: crate::theme::IslandsTheme,
    tools: Vec<ExternalTool>,
    selected: Option<String>,
    /// Name / Group / Description / Program / Arguments / Working directory
    /// input states, rebuilt on selection change and after a commit.
    fields: Vec<Entity<InputState>>,
    focus_handle: FocusHandle,
}

impl ExternalToolsPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let tools = settings.external_tools.clone();
        let selected = tools.first().map(|t| t.id.clone());
        let mut this = Self { theme, tools, selected, fields: Vec::new(), focus_handle: cx.focus_handle() };
        this.rebuild(window, cx);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.tools = settings.external_tools.clone();
        if self.selected.as_ref().is_none_or(|id| !self.tools.iter().any(|t| &t.id == id)) {
            self.selected = self.tools.first().map(|t| t.id.clone());
        }
        self.rebuild(window, cx);
        cx.notify();
    }

    fn current_index(&self) -> Option<usize> {
        let id = self.selected.as_ref()?;
        self.tools.iter().position(|t| &t.id == id)
    }

    fn current(&self) -> Option<&ExternalTool> {
        self.current_index().map(|i| &self.tools[i])
    }

    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tool) = self.current().cloned() else {
            self.fields = Vec::new();
            return;
        };
        self.fields = [
            tool.name.clone(),
            tool.group.clone(),
            tool.description.clone(),
            tool.program.clone(),
            tool.arguments.clone(),
            tool.working_directory.clone(),
        ]
        .into_iter()
        .map(|value| {
            let input = field_state(value, window, cx);
            cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
            input
        })
        .collect();
    }

    /// Sends the next tool list (ExternalToolsEditor setTools).
    fn set_tools(&mut self, list: Vec<ExternalTool>, cx: &mut Context<Self>) {
        let raw = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
        cx.emit(ToolsPageEvent::Commit(SettingsScope::Global, "externalTools".into(), raw));
        self.tools = list;
    }

    fn update_current(&mut self, patch: impl FnOnce(&mut ExternalTool), cx: &mut Context<Self>) {
        let Some(mut tool) = self.current().cloned() else { return };
        patch(&mut tool);
        let mut list = self.tools.clone();
        if let Some(index) = self.current_index() {
            list[index] = tool;
        }
        self.set_tools(list, cx);
    }

    /// Commits one text field by index (Enter). Order mirrors `rebuild`.
    fn commit_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(input) = self.fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        match idx {
            0 => self.update_current(|t| t.name = text, cx),
            1 => self.update_current(|t| t.group = text, cx),
            2 => self.update_current(|t| t.description = text, cx),
            3 => self.update_current(|t| t.program = text, cx),
            4 => self.update_current(|t| t.arguments = text, cx),
            5 => self.update_current(|t| t.working_directory = text, cx),
            _ => {}
        }
    }
}

impl EventEmitter<ToolsPageEvent> for ExternalToolsPage {}

impl Render for ExternalToolsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tools = self.tools.clone();
        let index = self.current_index();
        let count = tools.len();
        // The toolbar over the tools list.
        let mut toolbar = div()
            .id("external-tools-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("External tools actions", &[]))
            .flex()
            .gap(px(spacing.half))
            .py(px(spacing.half));
        toolbar = toolbar
            .child(toolbar_button(
                cx,
                "external-tools-add".into(),
                "Add",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let tool = ExternalTool {
                        id: new_remote_id("tool"),
                        name: format!("Tool {}", this.tools.len() + 1),
                        ..ExternalTool::default()
                    };
                    let id = tool.id.clone();
                    let mut next = this.tools.clone();
                    next.push(tool);
                    this.selected = Some(id);
                    this.set_tools(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "external-tools-remove".into(),
                "Remove",
                index.is_none(),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let Some(index) = this.current_index() else { return };
                    let mut next = this.tools.clone();
                    next.remove(index);
                    this.selected = next.get(index.min(next.len().saturating_sub(1))).map(|t| t.id.clone());
                    this.set_tools(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "external-tools-copy".into(),
                "Copy",
                index.is_none(),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let Some(current) = this.current().cloned() else { return };
                    let mut copy = current.clone();
                    copy.id = new_remote_id("tool");
                    copy.name = format!("{} (copy)", current.name);
                    let id = copy.id.clone();
                    let mut next = this.tools.clone();
                    next.push(copy);
                    this.selected = Some(id);
                    this.set_tools(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "external-tools-move-up".into(),
                "Move Up",
                index.is_none_or(|i| i == 0),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(index) = this.current_index()
                        && let Some(next) = super::build_pages::moved(&this.tools, index, -1)
                    {
                        this.set_tools(next, cx);
                    }
                }),
            ))
            .child(toolbar_button(
                cx,
                "external-tools-move-down".into(),
                "Move Down",
                index.is_none_or(|i| i + 1 >= count),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(index) = this.current_index()
                        && let Some(next) = super::build_pages::moved(&this.tools, index, 1)
                    {
                        this.set_tools(next, cx);
                    }
                }),
            ));
        // The tools list, with the enabled checkbox of each row.
        let mut tool_list = div()
            .id("external-tools-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("External tools", &[]))
            .flex()
            .flex_col()
            .gap(px(spacing.half));
        if count == 0 {
            tool_list = tool_list.child(
                Label::new(tx.tx("No external tools. Click + to add one.", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for (i, t) in tools.iter().enumerate() {
            let on = self.selected.as_ref() == Some(&t.id);
            let enabled = t.enabled;
            let id = t.id.clone();
            let mut row = div()
                .id(SharedString::from(format!("external-tool-row-{i}")))
                .role(Role::ListBoxOption)
                .aria_selected(on)
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .px(px(spacing.two))
                .h(px(26.0))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                .child(
                    Checkbox::new(SharedString::from(format!("external-tool-enabled-{i}")))
                        .label(SharedString::default())
                        .checked(enabled)
                        .on_click(cx.listener(move |this, _: &bool, _, cx| {
                            let mut next = this.tools.clone();
                            if let Some(tool) = next.iter_mut().find(|t| t.id == id) {
                                tool.enabled = !tool.enabled;
                            }
                            this.set_tools(next, cx);
                        })),
                )
                .child(
                    Label::new(tx.tx(if t.name.is_empty() { &t.id } else { &t.name }, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .child(
                    Label::new(t.group.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            if on {
                row = row.bg(theme.palette.bg_tree_selected);
            } else {
                row = row.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            let id = t.id.clone();
            row = row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = Some(id.clone());
                cx.notify();
            }));
            tool_list = tool_list.child(row);
        }
        // The selected tool's fields (identity, then Tool Settings).
        let mut detail = div().id("external-tools-detail").flex().flex_col().gap(px(spacing.one));
        if let Some(tool) = self.current().cloned() {
            let labels = ["Name", "Group", "Description", "Program", "Arguments", "Working directory"];
            for (idx, label) in labels.iter().enumerate() {
                if let Some(input) = self.fields.get(idx) {
                    let idx_for_commit = idx;
                    detail = detail.child(form_row(
                        SharedString::from(format!("external-tool-field-{idx}")),
                        label,
                        None,
                        div()
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "enter" {
                                    this.commit_field(idx_for_commit, cx);
                                }
                            }))
                            .child(
                                Input::new(input)
                                    .h(px(FIELD_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                        &theme,
                        tx,
                    ));
                }
            }
            detail = detail.child(
                Checkbox::new(SharedString::from("external-tool-sync"))
                    .label(tx.tx("Synchronize files after execution", &[]))
                    .checked(tool.synchronize_after)
                    .on_click(cx.listener(|this, _: &bool, _, cx| {
                        this.update_current(|t| t.synchronize_after = !t.synchronize_after, cx)
                    })),
            );
            detail = detail.child(
                Checkbox::new(SharedString::from("external-tool-console"))
                    .label(tx.tx("Open console for tool output", &[]))
                    .checked(tool.open_console)
                    .on_click(cx.listener(|this, _: &bool, _, cx| {
                        this.update_current(|t| t.open_console = !t.open_console, cx)
                    })),
            );
            detail = detail.child(note(
                "Enabled tools appear in Find Action under External Tools and can get shortcuts in Keymap. Output is shown in the Run tool window.",
                &theme,
                tx,
            ));
        }
        div()
            .id("external-tools-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(toolbar)
            .child(tool_list)
            .child(detail)
            .track_focus(&self.focus_handle)
    }
}

// ---------------------------------------------------------------------------
// SSH Configurations (SshBody.tsx SshConfigsEditor).

/// What a pending Test Connection shows (SshBody.tsx TestState).
#[derive(Clone, Debug, PartialEq)]
enum SshTestState {
    Idle,
    Running,
    Ok(String),
    Failed(String, SshRemedy),
}

/// The SSH Configurations page: the list with its toolbar and the selected
/// configuration's Connection form, with Test Connection.
pub struct SshConfigsPage {
    theme: crate::theme::IslandsTheme,
    configs: Vec<SshConfiguration>,
    selected: Option<String>,
    /// Name / Host / Port / User name / Private key file states, rebuilt on
    /// selection change and after a commit.
    fields: Vec<Entity<InputState>>,
    /// The password / passphrase typed for the selected configuration
    /// (stageSshSecret): never persisted in the settings file.
    secret: Entity<InputState>,
    auth_select: Option<Entity<SelectState<Vec<String>>>>,
    test: SshTestState,
    focus_handle: FocusHandle,
}

impl SshConfigsPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let configs = settings.ssh.configs.clone();
        let selected = configs.first().map(|c| c.id.clone());
        let secret = field_state(String::new(), window, cx);
        let mut this = Self {
            theme,
            configs,
            selected,
            fields: Vec::new(),
            secret,
            auth_select: None,
            test: SshTestState::Idle,
            focus_handle: cx.focus_handle(),
        };
        this.rebuild(window, cx);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.configs = settings.ssh.configs.clone();
        if self.selected.as_ref().is_none_or(|id| !self.configs.iter().any(|c| &c.id == id)) {
            self.selected = self.configs.first().map(|c| c.id.clone());
        }
        self.rebuild(window, cx);
        cx.notify();
    }

    fn current_index(&self) -> Option<usize> {
        let id = self.selected.as_ref()?;
        self.configs.iter().position(|c| &c.id == id)
    }

    fn current(&self) -> Option<&SshConfiguration> {
        self.current_index().map(|i| &self.configs[i])
    }

    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(config) = self.current().cloned() else {
            self.fields = Vec::new();
            self.auth_select = None;
            return;
        };
        self.fields = [
            config.name.clone(),
            config.host.clone(),
            config.port.map(|p| p.to_string()).unwrap_or_default(),
            config.user.clone(),
            config.key_file.clone(),
        ]
        .into_iter()
        .map(|value| {
            let input = field_state(value, window, cx);
            cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
            input
        })
        .collect();
        // The Authentication type select.
        let options = vec!["password".to_string(), "keyPair".to_string(), "openSsh".to_string()];
        let row = options.iter().position(|v| *v == auth_value(config.auth)).unwrap_or(2);
        let select =
            cx.new(|cx| SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(row)), window, cx));
        cx.subscribe(&select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(auth)) = event {
                this.set_auth(auth.clone(), cx);
            }
        })
        .detach();
        self.auth_select = Some(select);
    }

    /// Sends the next configuration list (SshConfigsEditor setConfigs).
    fn set_configs(&mut self, list: Vec<SshConfiguration>, cx: &mut Context<Self>) {
        let raw = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
        cx.emit(ToolsPageEvent::Commit(SettingsScope::Global, "ssh.configs".into(), raw));
        self.configs = list;
    }

    fn update_current(&mut self, patch: impl FnOnce(&mut SshConfiguration), cx: &mut Context<Self>) {
        let Some(mut config) = self.current().cloned() else { return };
        patch(&mut config);
        let mut list = self.configs.clone();
        if let Some(index) = self.current_index() {
            list[index] = config;
        }
        self.set_configs(list, cx);
    }

    fn set_auth(&mut self, auth: String, cx: &mut Context<Self>) {
        self.update_current(|c| c.auth = auth_of(&auth), cx);
        cx.notify();
    }

    /// Commits one text field by index (Enter). Order mirrors `rebuild`.
    fn commit_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(input) = self.fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        match idx {
            0 => self.update_current(|c| c.name = text, cx),
            1 => self.update_current(|c| c.host = text, cx),
            2 => self.update_current(|c| c.port = parse_ssh_port(&text), cx),
            3 => self.update_current(|c| c.user = text, cx),
            4 => self.update_current(|c| c.key_file = text, cx),
            _ => {}
        }
    }

    /// The Test Connection button: the host's answer lands in `test`.
    fn run_test(&mut self, cx: &mut Context<Self>) {
        let Some(config) = self.current().cloned() else { return };
        if config.host.trim().is_empty() {
            return;
        }
        let secret = self.secret.read(cx).value().to_string();
        let secret = if config.auth == SshAuth::OpenSsh || secret.is_empty() { None } else { Some(secret) };
        self.test = SshTestState::Running;
        cx.emit(ToolsPageEvent::TestSsh(config, secret));
        cx.notify();
    }

    /// What the host's ssh_test answered (SshBody.tsx TestConnection run).
    pub fn ssh_test_finished(&mut self, result: Result<String, (Option<ErrorKind>, String)>, cx: &mut Context<Self>) {
        let auth = self.current().map(|c| c.auth).unwrap_or(SshAuth::OpenSsh);
        self.test = match result {
            Ok(text) => SshTestState::Ok(text),
            Err((kind, message)) => SshTestState::Failed(message.clone(), ssh_test_remedy(kind, &message, auth)),
        };
        cx.notify();
    }

    /// Trust Host and Retry finished; the caller re-runs the test.
    pub fn ssh_trust_finished(&mut self, cx: &mut Context<Self>) {
        self.run_test(cx);
    }
}

impl EventEmitter<ToolsPageEvent> for SshConfigsPage {}

impl Render for SshConfigsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let configs = self.configs.clone();
        let index = self.current_index();
        // The toolbar over the list.
        let mut toolbar = div()
            .id("ssh-configs-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("SSH configurations actions", &[]))
            .flex()
            .gap(px(spacing.half))
            .py(px(spacing.half));
        toolbar = toolbar
            .child(toolbar_button(
                cx,
                "ssh-configs-add".into(),
                "Add",
                false,
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    let config = SshConfiguration {
                        id: new_remote_id("ssh"),
                        name: format!("SSH {}", this.configs.len() + 1),
                        ..SshConfiguration::default()
                    };
                    let id = config.id.clone();
                    let mut next = this.configs.clone();
                    next.push(config);
                    this.selected = Some(id);
                    this.set_configs(next, cx);
                    this.rebuild(window, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "ssh-configs-remove".into(),
                "Remove",
                index.is_none(),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let Some(index) = this.current_index() else { return };
                    let mut next = this.configs.clone();
                    next.remove(index);
                    this.selected = next.get(index.min(next.len().saturating_sub(1))).map(|c| c.id.clone());
                    this.set_configs(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "ssh-configs-copy".into(),
                "Copy",
                index.is_none(),
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    let Some(current) = this.current().cloned() else { return };
                    let mut copy = current.clone();
                    copy.id = new_remote_id("ssh");
                    copy.name = format!("{} (copy)", current.name);
                    let id = copy.id.clone();
                    let mut next = this.configs.clone();
                    next.push(copy);
                    this.selected = Some(id);
                    this.set_configs(next, cx);
                    this.rebuild(window, cx);
                }),
            ));
        // The configurations list.
        let mut config_list = div()
            .id("ssh-configs-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("SSH configurations", &[]))
            .flex()
            .flex_col()
            .gap(px(spacing.half));
        if configs.is_empty() {
            config_list = config_list.child(
                Label::new(tx.tx("No SSH configurations. Click + to add one.", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for (i, c) in configs.iter().enumerate() {
            let on = self.selected.as_ref() == Some(&c.id);
            let label = ide_core::remote_settings::SshConfiguration::label(c);
            let mut row = div()
                .id(SharedString::from(format!("ssh-config-row-{i}")))
                .role(Role::ListBoxOption)
                .aria_selected(on)
                .flex()
                .items_center()
                .justify_between()
                .px(px(spacing.two))
                .h(px(26.0))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                .child(
                    Label::new(tx.tx(if c.name.trim().is_empty() { &label } else { &c.name }, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            if on {
                row = row.bg(theme.palette.bg_tree_selected);
            } else {
                row = row.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            let id = c.id.clone();
            row = row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = Some(id.clone());
                cx.notify();
            }));
            config_list = config_list.child(row);
        }
        // The selected configuration's Connection form.
        let mut detail = div().id("ssh-configs-detail").flex().flex_col().gap(px(spacing.one));
        if let Some(config) = self.current().cloned() {
            let is_key = config.auth == SshAuth::KeyPair;
            let is_open = config.auth == SshAuth::OpenSsh;
            let labels: Vec<&str> =
                vec!["Name", "Host", "Port", "User name", if is_key { "Private key file" } else { "" }];
            for (idx, label) in labels.iter().enumerate() {
                if label.is_empty() {
                    continue;
                }
                if let Some(input) = self.fields.get(idx) {
                    let idx_for_commit = idx;
                    detail = detail.child(form_row(
                        SharedString::from(format!("ssh-config-field-{idx}")),
                        label,
                        None,
                        div()
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "enter" {
                                    this.commit_field(idx_for_commit, cx);
                                }
                            }))
                            .child(
                                Input::new(input)
                                    .h(px(FIELD_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                        &theme,
                        tx,
                    ));
                }
            }
            if let Some(select) = &self.auth_select {
                detail = detail.child(form_row(
                    "ssh-config-auth".into(),
                    "Authentication type",
                    None,
                    Select::new(select).h(px(FIELD_HEIGHT)),
                    &theme,
                    tx,
                ));
            }
            if !is_open {
                let secret_label = if config.auth == SshAuth::Password { "Password" } else { "Passphrase" };
                detail = detail.child(form_row(
                    "ssh-config-secret".into(),
                    secret_label,
                    None,
                    div()
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                            if event.keystroke.key == "enter" {
                                this.run_test(cx);
                            }
                        }))
                        .child(
                            Input::new(&self.secret)
                                .h(px(FIELD_HEIGHT))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui)),
                        ),
                    &theme,
                    tx,
                ));
                detail = detail.child(
                    Checkbox::new(SharedString::from("ssh-config-save-secret"))
                        .label(tx.tx(
                            if config.auth == SshAuth::Password { "Save password" } else { "Save passphrase" },
                            &[],
                        ))
                        .checked(config.save_secret)
                        .on_click(cx.listener(|this, _: &bool, _, cx| {
                            this.update_current(|c| c.save_secret = !c.save_secret, cx)
                        })),
                );
            } else {
                detail = detail.child(note(
                    "Uses HostName, User, Port, IdentityFile and ProxyJump from ~/.ssh/config, and keys of the SSH agent.",
                    &theme,
                    tx,
                ));
            }
            // Test Connection and its status (SshBody.tsx TestConnection).
            let status = match &self.test {
                SshTestState::Idle => String::new(),
                SshTestState::Running => tx.tx("Connecting…", &[]).to_string(),
                SshTestState::Ok(text) => text.clone(),
                SshTestState::Failed(text, _) => text.clone(),
            };
            let running = matches!(self.test, SshTestState::Running);
            detail = detail.child(
                div()
                    .id("ssh-config-test")
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(toolbar_button(
                        cx,
                        "ssh-config-test-button".into(),
                        "Test Connection",
                        running || config.host.trim().is_empty(),
                        cx.listener(|this, _: &ClickEvent, _, cx| this.run_test(cx)),
                    ))
                    .child(
                        Label::new(status)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(match &self.test {
                                SshTestState::Ok(_) => theme.ink(),
                                SshTestState::Failed(_, _) => theme.danger(),
                                _ => theme.ink_faint(),
                            }),
                    ),
            );
            if let SshTestState::Failed(_, remedy) = &self.test {
                match remedy {
                    SshRemedy::TrustHostKey => {
                        detail = detail.child(
                            div()
                                .id("ssh-config-trust")
                                .flex()
                                .items_center()
                                .gap(px(spacing.two))
                                .child(note(
                                    "The authenticity of the host cannot be established. Trust it and add the key to ~/.ssh/known_hosts?",
                                    &theme,
                                    tx,
                                ))
                                .child(toolbar_button(
                                    cx,
                                    "ssh-config-trust-button".into(),
                                    "Trust Host and Retry",
                                    false,
                                    cx.listener(|this, _: &ClickEvent, _, cx| {
                                        let Some(id) = this.selected.clone() else { return };
                                        this.test = SshTestState::Running;
                                        cx.emit(ToolsPageEvent::TrustSsh(id));
                                        cx.notify();
                                    }),
                                )),
                        );
                    }
                    SshRemedy::Secret if config.auth != SshAuth::OpenSsh => {
                        detail = detail.child(toolbar_button(
                            cx,
                            "ssh-config-connect-button".into(),
                            "Connect",
                            false,
                            cx.listener(|this, _: &ClickEvent, _, cx| this.run_test(cx)),
                        ));
                    }
                    _ => {}
                }
            }
            detail = detail.child(note(
                "SSH configurations are shared by all projects: data source tunnels, deployment servers, run targets and Tools, Start SSH Session connect with them.",
                &theme,
                tx,
            ));
        }
        div()
            .id("ssh-configs-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(toolbar)
            .child(config_list)
            .child(detail)
            .track_focus(&self.focus_handle)
    }
}

// ---------------------------------------------------------------------------
// Deployment (DeploymentBody.tsx DeploymentServersEditor).

/// The Deployment page: the server / group list with its toolbar and the
/// selected entry's Connection / Mappings / Excluded Paths sections.
pub struct DeploymentPage {
    theme: crate::theme::IslandsTheme,
    servers: Vec<DeploymentServer>,
    groups: Vec<DeploymentGroup>,
    default_server: String,
    /// Server or group selection (DeploymentBody.tsx Selection).
    selected: Option<(bool, String)>,
    /// Name / Root path / Web server URL (or the group's Name) states.
    fields: Vec<Entity<InputState>>,
    /// FTP Host / Port / User name states, when the server is FTP / FTPS.
    ftp_fields: Vec<Entity<InputState>>,
    kind_select: Option<Entity<SelectState<Vec<String>>>>,
    ssh_select: Option<Entity<SelectState<Vec<String>>>>,
    /// The mappings table's input states: three per mapping row.
    mapping_fields: Vec<[Entity<InputState>; 3]>,
    /// The excluded paths list editor's new-item input (GlobListEditor).
    excluded_input: Entity<InputState>,
    ssh_configs: Vec<SshConfiguration>,
    test_status: Option<Result<(), String>>,
    test_running: bool,
    focus_handle: FocusHandle,
}

impl DeploymentPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let servers = settings.deployment.servers.clone();
        let groups = settings.deployment.groups.clone();
        let default_server = settings.deployment.default_server.clone();
        let ssh_configs = settings.ssh.configs.clone();
        let selected = servers.first().map(|s| (true, s.id.clone()));
        let excluded_input = field_state(String::new(), window, cx);
        let mut this = Self {
            theme,
            servers,
            groups,
            default_server,
            selected,
            fields: Vec::new(),
            ftp_fields: Vec::new(),
            kind_select: None,
            ssh_select: None,
            mapping_fields: Vec::new(),
            excluded_input,
            ssh_configs,
            test_status: None,
            test_running: false,
            focus_handle: cx.focus_handle(),
        };
        this.rebuild(window, cx);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.servers = settings.deployment.servers.clone();
        self.groups = settings.deployment.groups.clone();
        self.default_server = settings.deployment.default_server.clone();
        self.ssh_configs = settings.ssh.configs.clone();
        if self.selected.as_ref().is_none_or(|(is_server, id)| {
            if *is_server {
                !self.servers.iter().any(|s| &s.id == id)
            } else {
                !self.groups.iter().any(|g| &g.id == id)
            }
        }) {
            self.selected = self.servers.first().map(|s| (true, s.id.clone()));
        }
        self.rebuild(window, cx);
        cx.notify();
    }

    fn current_server_index(&self) -> Option<usize> {
        let (true, id) = self.selected.as_ref()? else { return None };
        self.servers.iter().position(|s| &s.id == id)
    }

    fn current_server(&self) -> Option<&DeploymentServer> {
        self.current_server_index().map(|i| &self.servers[i])
    }

    fn current_group_index(&self) -> Option<usize> {
        let (false, id) = self.selected.as_ref()? else { return None };
        self.groups.iter().position(|g| &g.id == id)
    }

    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields = Vec::new();
        self.ftp_fields = Vec::new();
        self.kind_select = None;
        self.ssh_select = None;
        self.mapping_fields = Vec::new();
        if let Some(group) = self.current_group_index().map(|i| self.groups[i].clone()) {
            self.fields.push(field_state(group.name, window, cx));
            return;
        }
        let Some(server) = self.current_server().cloned() else { return };
        self.fields = vec![server.name.clone(), server.root_path.clone(), server.web_url.clone()]
            .into_iter()
            .map(|value| {
                let input = field_state(value, window, cx);
                cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                input
            })
            .collect();
        // FTP fields when the kind needs them.
        let ftp = matches!(server.kind, DeploymentType::Ftp | DeploymentType::Ftps);
        if ftp {
            self.ftp_fields = [
                server.ftp.host.clone(),
                server.ftp.port.map(|p| p.to_string()).unwrap_or_default(),
                server.ftp.user.clone(),
            ]
            .into_iter()
            .map(|value| {
                let input = field_state(value, window, cx);
                cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                input
            })
            .collect();
        }
        // Type select.
        let options = vec!["sftp".to_string(), "ftp".to_string(), "ftps".to_string(), "local".to_string()];
        let kind_value = match server.kind {
            DeploymentType::Sftp => "sftp",
            DeploymentType::Ftp => "ftp",
            DeploymentType::Ftps => "ftps",
            DeploymentType::Local => "local",
        };
        let row = options.iter().position(|v| v == kind_value).unwrap_or(0);
        let select =
            cx.new(|cx| SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(row)), window, cx));
        cx.subscribe(&select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(kind)) = event {
                this.set_kind(kind.clone(), cx);
            }
        })
        .detach();
        self.kind_select = Some(select);
        // SSH configuration select (SFTP only).
        if server.kind == DeploymentType::Sftp {
            let mut options = vec![String::new()];
            options.extend(self.ssh_configs.iter().map(|c| c.id.clone()));
            if !server.ssh_config.is_empty() && !options.contains(&server.ssh_config) {
                options.push(server.ssh_config.clone());
            }
            let row = options.iter().position(|id| *id == server.ssh_config).unwrap_or(0);
            let select =
                cx.new(|cx| SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(row)), window, cx));
            cx.subscribe(&select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
                if let SelectEvent::Confirm(Some(id)) = event {
                    this.update_current(|s| s.ssh_config = id.clone(), cx);
                }
            })
            .detach();
            self.ssh_select = Some(select);
        }
        // The mappings table's cells.
        for mapping in &server.mappings {
            let mut cells = Vec::new();
            for value in [mapping.local.clone(), mapping.deployment.clone(), mapping.web.clone()] {
                let input = field_state(value, window, cx);
                cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                cells.push(input);
            }
            let cells: Vec<Entity<InputState>> = cells;
            self.mapping_fields.push([cells[0].clone(), cells[1].clone(), cells[2].clone()]);
        }
    }

    /// Sends the next server list (DeploymentServersEditor commit): prunes
    /// the groups and keeps the default server valid, TS order.
    fn set_servers(&mut self, list: Vec<DeploymentServer>, cx: &mut Context<Self>) {
        let pruned = prune_groups(&self.groups, &list);
        let default = fix_default_server(&list, &self.default_server, &pruned);
        let raw = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
        cx.emit(ToolsPageEvent::Commit(SettingsScope::Project, "deployment.servers".into(), raw));
        if pruned != self.groups {
            let raw = serde_json::to_string(&pruned).unwrap_or_else(|_| "[]".into());
            cx.emit(ToolsPageEvent::Commit(SettingsScope::Project, "deployment.groups".into(), raw));
        }
        if default != self.default_server {
            let raw = serde_json::Value::from(default.clone()).to_string();
            cx.emit(ToolsPageEvent::Commit(SettingsScope::Project, "deployment.defaultServer".into(), raw));
        }
        self.servers = list;
        self.groups = pruned;
        self.default_server = default;
    }

    fn set_groups(&mut self, list: Vec<DeploymentGroup>, cx: &mut Context<Self>) {
        let default = fix_default_server(&self.servers, &self.default_server, &list);
        let raw = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
        cx.emit(ToolsPageEvent::Commit(SettingsScope::Project, "deployment.groups".into(), raw));
        if default != self.default_server {
            let raw = serde_json::Value::from(default.clone()).to_string();
            cx.emit(ToolsPageEvent::Commit(SettingsScope::Project, "deployment.defaultServer".into(), raw));
        }
        self.groups = list;
        self.default_server = default;
    }

    fn update_current(&mut self, patch: impl FnOnce(&mut DeploymentServer), cx: &mut Context<Self>) {
        let Some(mut server) = self.current_server().cloned() else { return };
        patch(&mut server);
        let mut list = self.servers.clone();
        if let Some(index) = self.current_server_index() {
            list[index] = server;
        }
        self.set_servers(list, cx);
    }

    fn set_kind(&mut self, kind: String, cx: &mut Context<Self>) {
        self.update_current(
            |s| {
                s.kind = match kind.as_str() {
                    "ftp" => DeploymentType::Ftp,
                    "ftps" => DeploymentType::Ftps,
                    "local" => DeploymentType::Local,
                    _ => DeploymentType::Sftp,
                };
            },
            cx,
        );
        cx.notify();
    }

    /// Commits one text field by index (Enter). 0 Name, 1 Root path,
    /// 2 Web server URL; the group's Name reuses 0.
    fn commit_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(input) = self.fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        if self.current_group_index().is_some() {
            if idx == 0 {
                let Some(mut group) = self.current_group_index().map(|i| self.groups[i].clone()) else { return };
                group.name = text;
                let mut list = self.groups.clone();
                if let Some(index) = self.current_group_index() {
                    list[index] = group;
                }
                self.set_groups(list, cx);
            }
            return;
        }
        match idx {
            0 => self.update_current(|s| s.name = text, cx),
            1 => self.update_current(|s| s.root_path = text, cx),
            2 => self.update_current(|s| s.web_url = text, cx),
            _ => {}
        }
    }

    /// Commits one FTP field by index (Enter). 0 Host, 1 Port, 2 User name.
    fn commit_ftp_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(input) = self.ftp_fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        match idx {
            0 => self.update_current(|s| s.ftp.host = text, cx),
            1 => self.update_current(|s| s.ftp.port = parse_ssh_port(&text), cx),
            2 => self.update_current(|s| s.ftp.user = text, cx),
            _ => {}
        }
    }

    /// Commits one mapping cell (Enter): row `row`, column 0 local,
    /// 1 deployment, 2 web.
    fn commit_mapping(&mut self, row: usize, col: usize, cx: &mut Context<Self>) {
        let Some(cells) = self.mapping_fields.get(row) else { return };
        let text = cells[col].read(cx).value().to_string();
        self.update_current(
            |s| {
                if let Some(mapping) = s.mappings.get_mut(row) {
                    match col {
                        0 => mapping.local = text,
                        1 => mapping.deployment = text,
                        _ => mapping.web = text,
                    }
                }
            },
            cx,
        );
    }

    /// Toggles `id` in the selected group, keeping the server list's order.
    fn toggle_group_server(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(mut group) = self.current_group_index().map(|i| self.groups[i].clone()) else { return };
        let mut members: Vec<String> = group.servers.clone();
        if members.contains(&id) {
            members.retain(|m| *m != id);
        } else {
            members.push(id);
        }
        group.servers = self.servers.iter().map(|s| s.id.clone()).filter(|sid| members.contains(sid)).collect();
        let mut list = self.groups.clone();
        if let Some(index) = self.current_group_index() {
            list[index] = group;
        }
        self.set_groups(list, cx);
        cx.notify();
    }

    /// The Test Connection button: the host's answer lands in the status.
    fn run_test(&mut self, cx: &mut Context<Self>) {
        let Some(server) = self.current_server().cloned() else { return };
        let connectable = if server.kind == DeploymentType::Local {
            !server.root_path.trim().is_empty()
        } else {
            deployment_connectable(&server)
        };
        if !connectable || self.test_running {
            return;
        }
        let connection = deployment_connection(&server);
        let path = if server.root_path.trim().is_empty() { "~".into() } else { server.root_path.trim().to_string() };
        self.test_running = true;
        self.test_status = None;
        cx.emit(ToolsPageEvent::TestDeployment(connection, path, None));
        cx.notify();
    }

    /// What the host's deploy_test_connection answered.
    pub fn deploy_test_finished(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        self.test_running = false;
        self.test_status = Some(result);
        cx.notify();
    }
}

impl EventEmitter<ToolsPageEvent> for DeploymentPage {}

impl Render for DeploymentPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let servers = self.servers.clone();
        let groups = self.groups.clone();
        let effective_default = fix_default_server(&servers, &self.default_server, &groups);
        // The toolbar over the server list.
        let mut toolbar = div()
            .id("deployment-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("Deployment servers actions", &[]))
            .flex()
            .gap(px(spacing.half))
            .py(px(spacing.half));
        let no_selection = self.selected.is_none();
        let defaultable = self.selected.as_ref().map(|(_, id)| id != &effective_default).unwrap_or(false);
        toolbar = toolbar
            .child(toolbar_button(
                cx,
                "deployment-add-server".into(),
                "Add Server",
                false,
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    let server = DeploymentServer {
                        id: new_remote_id("server"),
                        name: next_server_name(&this.servers),
                        mappings: vec![DeploymentMapping::default()],
                        ..DeploymentServer::default()
                    };
                    let id = server.id.clone();
                    let mut next = this.servers.clone();
                    next.push(server);
                    this.selected = Some((true, id));
                    this.set_servers(next, cx);
                    this.rebuild(window, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "deployment-add-group".into(),
                "Add Server Group",
                false,
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    let group = DeploymentGroup {
                        id: new_remote_id("group"),
                        name: format!("Group {}", this.groups.len() + 1),
                        servers: Vec::new(),
                    };
                    let id = group.id.clone();
                    let mut next = this.groups.clone();
                    next.push(group);
                    this.selected = Some((false, id));
                    this.set_groups(next, cx);
                    this.rebuild(window, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "deployment-remove".into(),
                "Remove",
                no_selection,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let Some((is_server, id)) = this.selected.clone() else { return };
                    if is_server {
                        let Some(index) = this.servers.iter().position(|s| s.id == id) else { return };
                        let mut next = this.servers.clone();
                        next.remove(index);
                        let fallback = next.get(index.min(next.len().saturating_sub(1))).map(|s| (true, s.id.clone()));
                        this.selected = fallback.or_else(|| this.groups.first().map(|g| (false, g.id.clone())));
                        this.set_servers(next, cx);
                    } else {
                        let Some(index) = this.groups.iter().position(|g| g.id == id) else { return };
                        let mut next = this.groups.clone();
                        next.remove(index);
                        let fallback = next.get(index.min(next.len().saturating_sub(1))).map(|g| (false, g.id.clone()));
                        this.selected = fallback.or_else(|| this.servers.first().map(|s| (true, s.id.clone())));
                        this.set_groups(next, cx);
                    }
                }),
            ))
            .child(toolbar_button(
                cx,
                "deployment-copy".into(),
                "Copy",
                self.current_server().is_none(),
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    let Some(current) = this.current_server().cloned() else { return };
                    let mut copy = current.clone();
                    copy.id = new_remote_id("server");
                    copy.name = format!("{} (copy)", current.name);
                    let id = copy.id.clone();
                    let mut next = this.servers.clone();
                    next.push(copy);
                    this.selected = Some((true, id));
                    this.set_servers(next, cx);
                    this.rebuild(window, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "deployment-default".into(),
                "Use as Default",
                !defaultable,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let Some((_, id)) = this.selected.clone() else { return };
                    this.default_server = id.clone();
                    let raw = serde_json::Value::from(id).to_string();
                    cx.emit(ToolsPageEvent::Commit(SettingsScope::Project, "deployment.defaultServer".into(), raw));
                    cx.notify();
                }),
            ));
        // The server / group list; groups first, like the TS list.
        let mut server_list = div()
            .id("deployment-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Deployment servers", &[]))
            .flex()
            .flex_col()
            .gap(px(spacing.half));
        if servers.is_empty() && groups.is_empty() {
            server_list = server_list.child(
                Label::new(tx.tx("No servers. Click + to add one.", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for (is_group, entry) in groups
            .iter()
            .map(|g| (true, (false, g.id.clone())))
            .chain(servers.iter().map(|s| (false, (true, s.id.clone()))))
        {
            let on = self.selected.as_ref() == Some(&entry);
            let name = if is_group {
                groups.iter().find(|g| g.id == entry.1).map(|g| g.name.clone()).unwrap_or_default()
            } else {
                servers.iter().find(|s| s.id == entry.1).map(|s| s.name.clone()).unwrap_or_default()
            };
            let shown = if name.is_empty() { entry.1.clone() } else { name };
            let is_default = entry.1 == effective_default;
            let label = if is_group {
                format!("{} ({})", shown, groups.iter().find(|g| g.id == entry.1).map(|g| g.servers.len()).unwrap_or(0))
            } else if is_default {
                format!("{} [{}]", shown, tx.tx("default", &[]))
            } else {
                shown
            };
            let mut row = div()
                .id(SharedString::from(format!("deployment-row-{}", entry.1)))
                .role(Role::ListBoxOption)
                .aria_selected(on)
                .flex()
                .items_center()
                .justify_between()
                .px(px(spacing.two))
                .h(px(26.0))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                .child(
                    Label::new(tx.tx(&label, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                );
            if on {
                row = row.bg(theme.palette.bg_tree_selected);
            } else {
                row = row.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            let target = entry.clone();
            row = row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = Some(target.clone());
                cx.notify();
            }));
            server_list = server_list.child(row);
        }
        // The selected entry's detail.
        let mut detail = div().id("deployment-detail").flex().flex_col().gap(px(spacing.one));
        if let Some(group) = self.current_group_index().map(|i| self.groups[i].clone()) {
            if let Some(input) = self.fields.first() {
                detail = detail.child(form_row(
                    "deployment-group-name".into(),
                    "Name",
                    None,
                    div()
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                            if event.keystroke.key == "enter" {
                                this.commit_field(0, cx);
                            }
                        }))
                        .child(
                            Input::new(input)
                                .h(px(FIELD_HEIGHT))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui)),
                        ),
                    &theme,
                    tx,
                ));
            }
            let mut members = div().id("deployment-group-members").flex().flex_col().gap(px(spacing.half)).child(
                Label::new(tx.tx("Servers in group", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
            if self.servers.is_empty() {
                members = members.child(note("No servers. Click + to add one.", &theme, tx));
            }
            for server in &self.servers {
                let id = server.id.clone();
                let checked = group.servers.contains(&server.id);
                members = members.child(
                    Checkbox::new(SharedString::from(format!("deployment-group-member-{}", server.id)))
                        .label(tx.tx(if server.name.is_empty() { &server.id } else { &server.name }, &[]))
                        .checked(checked)
                        .on_click(cx.listener(move |this, _: &bool, _, cx| this.toggle_group_server(id.clone(), cx))),
                );
            }
            detail = detail.child(members).child(note(
                "Upload to… on this group uploads the files to each of its servers in turn.",
                &theme,
                tx,
            ));
        } else if let Some(server) = self.current_server().cloned() {
            let ftp = matches!(server.kind, DeploymentType::Ftp | DeploymentType::Ftps);
            // Connection fields.
            let labels = ["Name", "Root path", "Web server URL"];
            for (idx, label) in labels.iter().enumerate() {
                if let Some(input) = self.fields.get(idx) {
                    let idx_for_commit = idx;
                    detail = detail.child(form_row(
                        SharedString::from(format!("deployment-field-{idx}")),
                        label,
                        None,
                        div()
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "enter" {
                                    this.commit_field(idx_for_commit, cx);
                                }
                            }))
                            .child(
                                Input::new(input)
                                    .h(px(FIELD_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                        &theme,
                        tx,
                    ));
                }
            }
            if let Some(select) = &self.kind_select {
                detail = detail.child(form_row(
                    "deployment-kind".into(),
                    "Type",
                    None,
                    Select::new(select).h(px(FIELD_HEIGHT)),
                    &theme,
                    tx,
                ));
            }
            if server.kind == DeploymentType::Sftp
                && let Some(select) = &self.ssh_select
            {
                detail = detail.child(form_row(
                    "deployment-ssh".into(),
                    "SSH configuration",
                    None,
                    Select::new(select).h(px(FIELD_HEIGHT)),
                    &theme,
                    tx,
                ));
            }
            if ftp {
                let ftp_labels = ["Host", "Port", "User name"];
                for (idx, label) in ftp_labels.iter().enumerate() {
                    if let Some(input) = self.ftp_fields.get(idx) {
                        let idx_for_commit = idx;
                        detail = detail.child(form_row(
                            SharedString::from(format!("deployment-ftp-{idx}")),
                            label,
                            None,
                            div()
                                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                    if event.keystroke.key == "enter" {
                                        this.commit_ftp_field(idx_for_commit, cx);
                                    }
                                }))
                                .child(
                                    Input::new(input)
                                        .h(px(FIELD_HEIGHT))
                                        .bordered(true)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui)),
                                ),
                            &theme,
                            tx,
                        ));
                    }
                }
                detail = detail.child(
                    Checkbox::new(SharedString::from("deployment-ftp-passive"))
                        .label(tx.tx("Passive mode", &[]))
                        .checked(server.ftp.passive)
                        .on_click(cx.listener(|this, _: &bool, _, cx| {
                            this.update_current(|s| s.ftp.passive = !s.ftp.passive, cx)
                        })),
                );
            }
            // The mappings table (MappingsTab): three columns per row.
            let mut mappings = div().id("deployment-mappings").flex().flex_col().gap(px(spacing.half));
            mappings = mappings
                .child(
                    Label::new(tx.tx("Mappings", &[])).text_size(px(typography.fs_small)).text_color(theme.ink_faint()),
                )
                .child(div().id("deployment-mappings-toolbar").flex().gap(px(spacing.half)).child(toolbar_button(
                    cx,
                    "deployment-mapping-add".into(),
                    "Add",
                    false,
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.update_current(|s| s.mappings.push(DeploymentMapping::default()), cx);
                        this.rebuild(window, cx);
                    }),
                )));
            if server.mappings.is_empty() {
                mappings = mappings.child(note("No mappings: nothing is deployed", &theme, tx));
            }
            for (row, _) in server.mappings.iter().enumerate() {
                let mut cells =
                    div().id(SharedString::from(format!("deployment-mapping-row-{row}"))).flex().gap(px(spacing.two));
                for (col, _label) in ["Local path", "Deployment path", "Web path"].iter().enumerate() {
                    if let Some(input) = self.mapping_fields.get(row).and_then(|c| c.get(col)) {
                        let row_for_commit = row;
                        let col_for_commit = col;
                        cells = cells.child(
                            div()
                                .flex_1()
                                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                    if event.keystroke.key == "enter" {
                                        this.commit_mapping(row_for_commit, col_for_commit, cx);
                                    }
                                }))
                                .child(
                                    Input::new(input)
                                        .h(px(FIELD_HEIGHT))
                                        .bordered(true)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui)),
                                ),
                        );
                    }
                }
                mappings = mappings.child(cells);
            }
            mappings = mappings.child(note(
                "Local paths are relative to the project root or absolute inside it (empty: the whole project); deployment paths are relative to the server's root path.",
                &theme,
                tx,
            ));
            detail = detail.child(mappings);
            // The excluded remote paths list (ExcludedPathsTab).
            let mut excluded = div().id("deployment-excluded").flex().flex_col().gap(px(spacing.half));
            excluded = excluded.child(
                Label::new(tx.tx("Excluded Paths", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
            if server.excluded_paths.is_empty() {
                excluded = excluded.child(note("No excluded paths", &theme, tx));
            }
            for path in &server.excluded_paths {
                let path = path.clone();
                excluded = excluded.child(
                    div()
                        .id(SharedString::from(format!("deployment-excluded-{path}")))
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .child(
                            Label::new(tx.tx(&path, &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        )
                        .child(toolbar_button(
                            cx,
                            SharedString::from(format!("deployment-excluded-remove-{path}")),
                            "Remove",
                            false,
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.update_current(|s| s.excluded_paths.retain(|p| *p != path), cx)
                            }),
                        )),
                );
            }
            let excluded_input = self.excluded_input.clone();
            excluded = excluded.child(
                div()
                    .id("deployment-excluded-add")
                    .flex()
                    .max_w(px(320.0))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" {
                            let path = this.excluded_input.read(cx).value().trim().to_string();
                            if !path.is_empty() {
                                this.update_current(
                                    |s| {
                                        if !s.excluded_paths.contains(&path) {
                                            s.excluded_paths.push(path.clone());
                                        }
                                    },
                                    cx,
                                );
                                this.excluded_input.update(cx, |state, cx| state.set_value(String::new(), window, cx));
                            }
                        }
                    }))
                    .child(
                        Input::new(&excluded_input)
                            .h(px(FIELD_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            );
            excluded = excluded.child(note(
                "Remote paths that are never uploaded to, downloaded from or deleted.",
                &theme,
                tx,
            ));
            detail = detail.child(excluded);
            // Test Connection and its status (ConnectionTab).
            let connectable = if server.kind == DeploymentType::Local {
                !server.root_path.trim().is_empty()
            } else {
                deployment_connectable(&server)
            };
            let status = if self.test_running {
                tx.tx("Connecting…", &[]).to_string()
            } else {
                match &self.test_status {
                    Some(Ok(())) => tx.tx("Connected successfully", &[]).to_string(),
                    Some(Err(message)) => message.clone(),
                    None => String::new(),
                }
            };
            detail = detail.child(
                div()
                    .id("deployment-test")
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(toolbar_button(
                        cx,
                        "deployment-test-button".into(),
                        "Test Connection",
                        !connectable || self.test_running,
                        cx.listener(|this, _: &ClickEvent, _, cx| this.run_test(cx)),
                    ))
                    .child(
                        Label::new(status)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(match &self.test_status {
                                Some(Ok(())) => theme.ink(),
                                Some(Err(_)) => theme.danger(),
                                None => theme.ink_faint(),
                            }),
                    ),
            );
        } else {
            detail =
                detail.child(note("Add an SFTP server to upload, download and synchronize project files.", &theme, tx));
        }
        div()
            .id("deployment-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(toolbar)
            .child(server_list)
            .child(detail)
            .track_focus(&self.focus_handle)
    }
}

// ---------------------------------------------------------------------------
// Deployment Options (deployment.ts build.deployment.options).

/// The Deployment Options page: the exclude-names field and the three
/// transfer options, all Project scope (deployment.ts `projectScope`).
pub struct DeploymentOptionsPage {
    theme: crate::theme::IslandsTheme,
    /// The exclude list as `;`-separated draft text (ExcludeNamesRow).
    exclude_field: Entity<InputState>,
    exclude: Vec<String>,
    auto_upload_select: Option<Entity<SelectState<Vec<String>>>>,
    delete_remote: bool,
    preserve_timestamps: bool,
    focus_handle: FocusHandle,
}

impl DeploymentOptionsPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let exclude = settings.deployment.exclude.clone();
        let exclude_field = field_state(format_excludes(&exclude), window, cx);
        let delete_remote = settings.deployment.delete_remote;
        let preserve_timestamps = settings.deployment.preserve_timestamps;
        let mut this = Self {
            theme,
            exclude_field,
            exclude,
            auto_upload_select: None,
            delete_remote,
            preserve_timestamps,
            focus_handle: cx.focus_handle(),
        };
        this.rebuild_select(settings, window, cx);
        this
    }

    fn rebuild_select(&mut self, settings: &Settings, window: &mut Window, cx: &mut Context<Self>) {
        let options = vec!["never".to_string(), "onExplicitSave".to_string(), "always".to_string()];
        let value = match settings.deployment.auto_upload {
            AutoUpload::Never => "never",
            AutoUpload::OnExplicitSave => "onExplicitSave",
            AutoUpload::Always => "always",
        };
        let row = options.iter().position(|v| v == value).unwrap_or(0);
        let select =
            cx.new(|cx| SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(row)), window, cx));
        cx.subscribe(&select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                this.set_auto_upload(value.clone(), cx);
            }
        })
        .detach();
        self.auto_upload_select = Some(select);
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.exclude = settings.deployment.exclude.clone();
        self.delete_remote = settings.deployment.delete_remote;
        self.preserve_timestamps = settings.deployment.preserve_timestamps;
        self.rebuild_select(&settings, window, cx);
        cx.notify();
    }

    fn commit(&mut self, key: &str, raw: String, cx: &mut Context<Self>) {
        cx.emit(ToolsPageEvent::Commit(SettingsScope::Project, key.to_string(), raw));
        cx.notify();
    }

    /// The exclude field's commit (Enter): parseExcludes.
    fn commit_exclude(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.exclude_field.read(cx).value().to_string();
        let list = parse_excludes(&text);
        let raw = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
        self.exclude = list;
        self.commit("deployment.exclude", raw, cx);
        let value = format_excludes(&self.exclude);
        self.exclude_field.update(cx, |state, cx| state.set_value(value, window, cx));
    }

    fn set_auto_upload(&mut self, value: String, cx: &mut Context<Self>) {
        let raw = serde_json::Value::from(value).to_string();
        self.commit("deployment.autoUpload", raw, cx);
    }

    fn toggle_delete_remote(&mut self, cx: &mut Context<Self>) {
        self.delete_remote = !self.delete_remote;
        let raw = serde_json::Value::from(self.delete_remote).to_string();
        self.commit("deployment.deleteRemote", raw, cx);
    }

    fn toggle_preserve_timestamps(&mut self, cx: &mut Context<Self>) {
        self.preserve_timestamps = !self.preserve_timestamps;
        let raw = serde_json::Value::from(self.preserve_timestamps).to_string();
        self.commit("deployment.preserveTimestamps", raw, cx);
    }
}

impl EventEmitter<ToolsPageEvent> for DeploymentOptionsPage {}

impl Render for DeploymentOptionsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let exclude_field = self.exclude_field.clone();
        let mut page = div().id("deployment-options-page").flex().flex_col().gap(px(spacing.one)).child(form_row(
            "deployment-options-exclude".into(),
            "Exclude items by name",
            Some(
                "Names or wildcards separated by ;, e.g. .git;*.pyc. Matching files and folders are never transferred.",
            ),
            div()
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "enter" {
                        this.commit_exclude(window, cx);
                    }
                }))
                .child(
                    Input::new(&exclude_field)
                        .h(px(FIELD_HEIGHT))
                        .bordered(true)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui)),
                ),
            &theme,
            tx,
        ));
        if let Some(select) = &self.auto_upload_select {
            page = page.child(form_row(
                "deployment-options-auto-upload".into(),
                "Upload changed files automatically to the default server",
                None,
                Select::new(select).h(px(FIELD_HEIGHT)),
                &theme,
                tx,
            ));
        }
        page = page
            .child(
                Checkbox::new(SharedString::from("deployment-options-delete-remote"))
                    .label(tx.tx("Delete remote files when local are deleted", &[]))
                    .checked(self.delete_remote)
                    .on_click(cx.listener(|this, _: &bool, _, cx| this.toggle_delete_remote(cx))),
            )
            .child(
                Checkbox::new(SharedString::from("deployment-options-preserve-timestamps"))
                    .label(tx.tx("Preserve files timestamps", &[]))
                    .checked(self.preserve_timestamps)
                    .on_click(cx.listener(|this, _: &bool, _, cx| this.toggle_preserve_timestamps(cx))),
            );
        page.track_focus(&self.focus_handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format_excludes_round_trip() {
        let parsed = parse_excludes(".git; .idea ;*.pyc;; .git ");
        assert_eq!(parsed, vec![".git", ".idea", "*.pyc"]);
        assert_eq!(format_excludes(&parsed), ".git;.idea;*.pyc");
    }

    #[test]
    fn parse_ssh_port_follows_the_reference() {
        assert_eq!(parse_ssh_port("22"), Some(22));
        assert_eq!(parse_ssh_port(" 8080 "), Some(8080));
        assert_eq!(parse_ssh_port(""), None);
        assert_eq!(parse_ssh_port("0"), None);
        assert_eq!(parse_ssh_port("65536"), None);
        assert_eq!(parse_ssh_port("abc"), None);
    }

    #[test]
    fn ssh_remedy_matches_the_reference_rules() {
        assert_eq!(
            ssh_test_remedy(None, "Unknown SSH host key for a:22 (ff)", SshAuth::OpenSsh),
            SshRemedy::TrustHostKey
        );
        assert_eq!(
            ssh_test_remedy(Some(ErrorKind::PermissionDenied), "SSH password required for a", SshAuth::Password),
            SshRemedy::Secret
        );
        assert_eq!(
            ssh_test_remedy(Some(ErrorKind::PermissionDenied), "SSH authentication failed for a", SshAuth::KeyPair),
            SshRemedy::Secret
        );
        // OpenSSH config has nothing to type for a plain auth failure.
        assert_eq!(
            ssh_test_remedy(Some(ErrorKind::PermissionDenied), "SSH authentication failed for a", SshAuth::OpenSsh),
            SshRemedy::None
        );
        // A changed host key is never trusted away.
        assert_eq!(
            ssh_test_remedy(Some(ErrorKind::PermissionDenied), "SSH host key of a:22 has changed", SshAuth::Password),
            SshRemedy::None
        );
    }

    #[test]
    fn default_server_stays_valid() {
        let servers = vec![DeploymentServer { id: "a".into(), ..Default::default() }];
        let groups = vec![DeploymentGroup { id: "g".into(), ..Default::default() }];
        assert_eq!(fix_default_server(&servers, "a", &groups), "a");
        assert_eq!(fix_default_server(&servers, "gone", &groups), "a");
        assert_eq!(fix_default_server(&servers, "g", &groups), "g");
        // deploymentModel.ts:109-110: a group id stays (groups count as
        // valid defaults), an unknown id falls back to the first server.
        assert_eq!(fix_default_server(&[], "g", &groups), "g");
        assert_eq!(fix_default_server(&[], "gone", &groups), "");
    }

    #[test]
    fn pruned_groups_lose_removed_servers() {
        let servers = vec![DeploymentServer { id: "a".into(), ..Default::default() }];
        let groups =
            vec![DeploymentGroup { id: "g".into(), servers: vec!["a".into(), "gone".into()], ..Default::default() }];
        let pruned = prune_groups(&groups, &servers);
        assert_eq!(pruned[0].servers, vec!["a".to_string()]);
    }

    #[test]
    fn next_server_name_takes_the_first_free_number() {
        let servers = vec![
            DeploymentServer { id: "1".into(), name: "Server 1".into(), ..Default::default() },
            DeploymentServer { id: "2".into(), name: "Server 3".into(), ..Default::default() },
        ];
        // deploymentModel.ts:43-48 starts at len+1 and only skips numbers
        // that are taken, so ["Server 1", "Server 3"] yields "Server 4".
        assert_eq!(next_server_name(&servers), "Server 4");
        assert_eq!(next_server_name(&[]), "Server 1");
    }

    #[test]
    fn deployment_connection_matches_the_reference() {
        use ide_ssh::FsConnection;
        let server = DeploymentServer { id: "s".into(), ssh_config: "cfg".into(), ..DeploymentServer::default() };
        assert_eq!(deployment_connection(&server), FsConnection::Sftp { ssh: "cfg".into() });
        let server = DeploymentServer {
            kind: DeploymentType::Ftp,
            id: "s".into(),
            ftp: ide_core::remote_settings::FtpConnection { host: "h".into(), ..Default::default() },
            ..Default::default()
        };
        assert_eq!(
            deployment_connection(&server),
            FsConnection::Ftp { server: "s".into(), secure: false, ftp: server.ftp.clone() }
        );
        let server = DeploymentServer { kind: DeploymentType::Local, ..Default::default() };
        assert_eq!(deployment_connection(&server), FsConnection::Local);
    }

    #[test]
    fn fresh_ids_never_repeat() {
        assert_ne!(new_remote_id("ssh"), new_remote_id("ssh"));
        assert!(new_remote_id("ssh").starts_with("ssh-"));
    }
}
