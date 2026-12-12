//! Settings › Agents › Skills: the `SkillsPage.tsx` port (page id
//! agents.skills, model.ts:28). GPUI-free model groups the discovered list
//! by source (SKILL_SOURCE_GROUPS, skillsModel.ts:45-57) and resolves mode
//! labels; host ops (`agent_skills_*` ops/agent.rs:1459-1567) run on the
//! host runtime. Registration: `SKILLS_SETTINGS_PAGE` + rhino wires the
//! known-settings-page list.

use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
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
    AgentSkillMode, AgentSkillSource, AgentSkillState, InstallRemoteSkillRequest, McpScope, RemoteSkillBrowseResult,
    RemoteSkillPreview, SkillScanWarningKind,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;

/// The Skills settings page id (TS model.ts:28).
pub const SKILLS_SETTINGS_PAGE: &str = "agents.skills";

/// Row height, the MasterRow (AgentMasterDetail.module.css).
const ROW_HEIGHT: f32 = 30.0;

/// The source filter select (SkillsPage.tsx groupsForFilter :64-70).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SkillSourceFilter {
    #[default]
    All,
    Workspace,
    User,
    Plugin,
    Cli,
}

impl SkillSourceFilter {
    pub fn label(self) -> &'static str {
        // SkillsPage.tsx:122-128 option labels.
        match self {
            SkillSourceFilter::All => "All sources",
            SkillSourceFilter::Workspace => "Workspace",
            SkillSourceFilter::User => "User",
            SkillSourceFilter::Plugin => "Agent Plugins",
            SkillSourceFilter::Cli => "Agent Folders",
        }
    }
}

/// The filter's group order (SKILL_SOURCE_GROUPS key order).
const SOURCE_ORDER: [AgentSkillSource; 11] = [
    AgentSkillSource::Workspace,
    AgentSkillSource::User,
    AgentSkillSource::Plugin,
    AgentSkillSource::ClaudeWorkspace,
    AgentSkillSource::ClaudeUser,
    AgentSkillSource::GithubWorkspace,
    AgentSkillSource::CopilotUser,
    AgentSkillSource::CodexWorkspace,
    AgentSkillSource::CodexUser,
    AgentSkillSource::CursorWorkspace,
    AgentSkillSource::CursorUser,
];

/// Group label for a source (SKILL_SOURCE_GROUPS, skillsModel.ts:45-57).
pub fn skill_source_label(source: AgentSkillSource) -> &'static str {
    match source {
        AgentSkillSource::Workspace => "Workspace",
        AgentSkillSource::User => "User",
        AgentSkillSource::Plugin => "Plugins",
        AgentSkillSource::ClaudeWorkspace | AgentSkillSource::ClaudeUser => "Claude Code",
        AgentSkillSource::GithubWorkspace | AgentSkillSource::CopilotUser => "GitHub Copilot",
        AgentSkillSource::CodexWorkspace | AgentSkillSource::CodexUser => "Codex",
        AgentSkillSource::CursorWorkspace | AgentSkillSource::CursorUser => "Cursor",
    }
}

/// The CLI discovers this folder itself (isDiscoveredSource,
/// skillsModel.ts:60-62).
pub fn is_discovered_source(source: AgentSkillSource) -> bool {
    !matches!(source, AgentSkillSource::Workspace | AgentSkillSource::User | AgentSkillSource::Plugin)
}

/// Mode option labels (MODE_OPTIONS, SkillsPage.tsx:56-60).
pub fn skill_mode_label(mode: AgentSkillMode) -> &'static str {
    match mode {
        AgentSkillMode::Auto => "Auto",
        AgentSkillMode::SlashOnly => "Slash only",
        AgentSkillMode::Off => "Off",
    }
}

/// One grouped row for render.
pub struct SkillRow {
    pub source: AgentSkillSource,
    pub name: String,
    pub description: String,
    pub mode: AgentSkillMode,
    pub workspace_override: bool,
    pub untrusted: bool,
    pub invalid: bool,
}

/// GPUI-free model: the skills list, filter, query, selection (SkillsPage's
/// useState + skillsModel's grouping).
#[derive(Default)]
pub struct SkillsModel {
    pub skills: Vec<AgentSkillState>,
    pub loading: bool,
    pub error: Option<String>,
    pub filter: SkillSourceFilter,
    pub query: String,
    pub selected: Option<(AgentSkillSource, String)>,
}

/// `formatBytes` (InstallSkillDialog.tsx:22-24): the file list's sizes.
pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// `WARNING_KIND_LABELS` (InstallSkillDialog.tsx:27-32). The en.json values.
fn skill_scan_warning_label(kind: SkillScanWarningKind) -> &'static str {
    match kind {
        SkillScanWarningKind::HiddenUnicode => "Hidden Unicode",
        SkillScanWarningKind::OutOfRootSymlink => "Out-of-root symlink",
        SkillScanWarningKind::ExecutableScript => "Executable script",
        SkillScanWarningKind::AllowedToolsShell => "Shell tool grant",
    }
}

/// The Install Skill dialog state (InstallSkillDialog.tsx:34-68).
pub struct SkillInstallModel {
    /// The dialog is open.
    pub open: bool,
    /// `source` (:48), parsed by the backend from `owner/repo`,
    /// `owner/repo@skill`, or a GitHub URL (:213-215).
    pub source: String,
    /// The dialog's install location; user unless a project is open
    /// (`useSettingsMcpScope`, AgentMasterDetail.tsx:38).
    pub scope: McpScope,
    /// The resolved source's candidate skills (repo, :58).
    pub browse: Option<RemoteSkillBrowseResult>,
    /// The selected candidate's subpath (skill, :59).
    pub selected_subpath: Option<String>,
    /// The scanned SKILL.md and its files (preview, :60).
    pub preview: Option<RemoteSkillPreview>,
    pub loading: bool,
    pub installing: bool,
    pub error: Option<String>,
    /// The scan-warnings confirmation checkbox (confirmWarnings, :52).
    pub confirmed_warnings: bool,
    /// The already-installed overwrite checkbox (allowOverwrite, :53).
    pub overwrite: bool,
}

impl Default for SkillInstallModel {
    fn default() -> Self {
        Self {
            open: false,
            source: String::new(),
            scope: McpScope::User,
            browse: None,
            selected_subpath: None,
            preview: None,
            loading: false,
            installing: false,
            error: None,
            confirmed_warnings: false,
            overwrite: false,
        }
    }
}

impl SkillInstallModel {
    /// `canInstall` (InstallSkillDialog.tsx:132-139): a preview loaded,
    /// scan warnings confirmed, and no same-name collision without
    /// overwrite. Loading or installing disables the button.
    pub fn can_install(&self) -> bool {
        if self.loading || self.installing {
            return false;
        }
        let Some(preview) = self.preview.as_ref() else { return false };
        if !preview.scan_warnings.is_empty() && !self.confirmed_warnings {
            return false;
        }
        !self.already_exists() || self.overwrite
    }

    /// `alreadyExists` (InstallSkillDialog.tsx:127-130).
    pub fn already_exists(&self) -> bool {
        match (self.scope, self.preview.as_ref()) {
            (McpScope::User, Some(preview)) => preview.already_installed_user,
            (McpScope::Workspace, Some(preview)) => preview.already_installed_workspace,
            (_, None) => false,
        }
    }

    /// The install input built from the preview (handleInstall, :142-166):
    /// the previewed `tree_sha` pins the exact reviewed tree.
    pub fn install_request(&self) -> Option<InstallRemoteSkillRequest> {
        let preview = self.preview.as_ref()?;
        Some(InstallRemoteSkillRequest {
            owner: preview.owner.clone(),
            repo: preview.repo.clone(),
            git_ref: preview.git_ref.clone(),
            tree_sha: preview.tree_sha.clone(),
            subpath: preview.subpath.clone(),
            scope: self.scope,
            confirm_warnings: !preview.scan_warnings.is_empty() && self.confirmed_warnings,
            overwrite: self.already_exists() && self.overwrite,
        })
    }
}

impl SkillsModel {
    pub fn seed(&mut self, skills: Vec<AgentSkillState>) {
        self.skills = skills;
        self.clamp_selection();
    }

    pub fn seed_error(&mut self, message: String) {
        self.error = Some(message);
    }

    pub fn set_filter(&mut self, filter: SkillSourceFilter) {
        self.filter = filter;
        self.clamp_selection();
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into().to_lowercase();
        self.clamp_selection();
    }

    /// The filter's group order (groupsForFilter, SkillsPage.tsx:64-70).
    fn group_order(&self) -> Vec<AgentSkillSource> {
        match self.filter {
            SkillSourceFilter::All => SOURCE_ORDER.to_vec(),
            SkillSourceFilter::Workspace => SOURCE_ORDER
                .into_iter()
                .filter(|s| {
                    matches!(s, AgentSkillSource::Workspace)
                        || matches!(
                            s,
                            AgentSkillSource::ClaudeWorkspace
                                | AgentSkillSource::CodexWorkspace
                                | AgentSkillSource::CursorWorkspace
                        )
                })
                .collect(),
            SkillSourceFilter::User => SOURCE_ORDER
                .into_iter()
                .filter(|s| {
                    matches!(s, AgentSkillSource::User)
                        || matches!(
                            s,
                            AgentSkillSource::ClaudeUser
                                | AgentSkillSource::CopilotUser
                                | AgentSkillSource::CodexUser
                                | AgentSkillSource::CursorUser
                        )
                })
                .collect(),
            SkillSourceFilter::Plugin => vec![AgentSkillSource::Plugin],
            SkillSourceFilter::Cli => SOURCE_ORDER.into_iter().filter(|s| is_discovered_source(*s)).collect(),
        }
    }

    fn matches_query(&self, state: &AgentSkillState) -> bool {
        let q = self.query.trim();
        q.is_empty()
            || state.skill.name.to_lowercase().contains(q)
            || state.skill.description.to_lowercase().contains(q)
            || state.skill.path.display().to_string().to_lowercase().contains(q)
    }

    /// The grouped visible rows in group order (grouped, SkillsPage.tsx:
    /// 113-130): groups with no members are skipped.
    pub fn groups(&self) -> Vec<(AgentSkillSource, Vec<SkillRow>)> {
        let order = self.group_order();
        let mut out = Vec::new();
        for source in order {
            let items: Vec<SkillRow> = self
                .skills
                .iter()
                .filter(|s| s.skill.source == source && self.matches_query(s))
                .map(|s| SkillRow {
                    source: s.skill.source,
                    name: s.skill.name.clone(),
                    description: s.skill.description.clone(),
                    mode: s.mode,
                    workspace_override: s.origin == ide_agent::AgentSkillOrigin::Workspace,
                    untrusted: s.origin == ide_agent::AgentSkillOrigin::Trust,
                    invalid: !s.skill.valid,
                })
                .collect();
            if !items.is_empty() {
                out.push((source, items));
            }
        }
        out
    }

    fn clamp_selection(&mut self) {
        let visible: Vec<(AgentSkillSource, String)> = self
            .groups()
            .into_iter()
            .flat_map(|(source, items)| items.into_iter().map(move |r| (source, r.name)))
            .collect();
        if let Some(selected) = &self.selected
            && visible.contains(selected)
        {
            return;
        }
        self.selected = visible.first().cloned();
    }

    /// The selected skill state (detail pane's subject).
    pub fn selected_state(&self) -> Option<&AgentSkillState> {
        let (source, name) = self.selected.as_ref()?;
        self.skills.iter().find(|s| s.skill.source == *source && s.skill.name == *name)
    }
}

/// What the page asks the shell to do (openAgentSettingsFile +
/// revealInFileManager, SkillsPage.tsx:217/:611).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkillsPageEvent {
    OpenFile(String),
}

impl EventEmitter<SkillsPageEvent> for SkillsPage {}

pub struct SkillsPage {
    theme: IslandsTheme,
    pub model: SkillsModel,
    /// The Install Skill dialog (InstallSkillDialog.tsx:34-68).
    pub install: SkillInstallModel,
    install_source: Entity<InputState>,
    /// The install dialog's in-flight request (activeReq, :63).
    active_install_request: Option<ide_core::RequestId>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    _load: Option<Task<()>>,
    _op: Option<Task<()>>,
}

/// Convenience constructor; the settings-surface registration is rhino's
/// hunk.
pub fn skills_page(window: &mut Window, cx: &mut App) -> Entity<SkillsPage> {
    cx.new(|cx| SkillsPage::new(window, cx))
}

impl SkillsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = i18n::text_catalogs(cx).tx("owner/repo, owner/repo@skill, or GitHub URL", &[]);
        let install_source = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder(placeholder, window, cx);
            state
        });
        let page = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: SkillsModel::default(),
            install: SkillInstallModel::default(),
            install_source,
            active_install_request: None,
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
        // The source box feeds the dialog's source state (setState, :214).
        cx.subscribe(&page.install_source, |page, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                page.install.source = page.install_source.read(cx).value().to_string();
                cx.notify();
            }
        })
        .detach();
        page
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// `agent_skills_list` (skillsModel.ts list) on the host runtime.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.model.loading = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { ide_host::ops::agent::agent_skills_list(&host, WindowRegistry::MAIN).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                page.model.loading = false;
                match result {
                    Ok(skills) => page.model.seed(skills),
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `agent_skills_set_mode` (SkillsPage.tsx setMode:101-108) with the
    /// Settings scope; the result seeds the model.
    pub fn set_mode(&mut self, name: &str, scope: McpScope, mode: AgentSkillMode, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let name = name.to_owned();
        let runtime = host.runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn_blocking(move || {
                    ide_host::ops::agent::agent_skills_set_mode(&host, WindowRegistry::MAIN, name, scope, mode)
                })
                .await
                .map_err(|e| ide_core::IdeError::internal(e.to_string()))
                .and_then(|r| r);
            this.update(cx, |page, cx| {
                match result {
                    Ok(skills) => page.model.seed(skills),
                    Err(e) => page.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Cycles the selected skill's mode Auto -> Slash only -> Off -> Auto
    /// (the detail Select reduced to the row's trailing pill action; the
    /// label stays MODE_OPTIONS', SkillsPage.tsx:56-60).
    pub fn cycle_selected_mode(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.model.selected_state().cloned() else { return };
        let next = match state.mode {
            AgentSkillMode::Auto => AgentSkillMode::SlashOnly,
            AgentSkillMode::SlashOnly => AgentSkillMode::Off,
            AgentSkillMode::Off => AgentSkillMode::Auto,
        };
        // The Settings dialog's native scope switch (useSettingsMcpScope,
        // AgentMasterDetail.tsx:38): user unless a project is open.
        let scope = McpScope::User;
        self.set_mode(&state.skill.name, scope, next, cx);
    }

    /// `agent_skills_browse` (`fetchRepository`, InstallSkillDialog.tsx:
    /// 101-125): resolves the source and lists its skills, then previews
    /// the first (loadPreview, :77-99). Cancels the in-flight request first
    /// (cancelInFlight, :66-68).
    pub fn install_fetch(&mut self, cx: &mut Context<Self>) {
        let source = self.install.source.trim().to_owned();
        if source.is_empty() {
            return;
        }
        if let Some(previous) = self.active_install_request.take() {
            ipc::host(cx).cancel_request(previous);
        }
        let request = ipc::next_request_id();
        self.active_install_request = Some(request);
        self.install.loading = true;
        self.install.error = None;
        self.install.browse = None;
        self.install.preview = None;
        self.install.selected_subpath = None;
        self.install.confirmed_warnings = false;
        self.install.overwrite = false;
        cx.notify();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { ide_host::ops::agent::agent_skills_browse(&host, source, request).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                page.active_install_request = None;
                page.install.loading = false;
                match result {
                    Ok(browse) => {
                        let first = browse.skills.first().map(|skill| {
                            (browse.owner.clone(), browse.repo.clone(), browse.git_ref.clone(), skill.subpath.clone())
                        });
                        page.install.browse = Some(browse);
                        if let Some((owner, repo, git_ref, subpath)) = first {
                            page.install.selected_subpath = Some(subpath.clone());
                            page.install_preview(owner, repo, git_ref, subpath, cx);
                        }
                    }
                    Err(e) => page.install.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `agent_skills_preview` (`loadPreview`, InstallSkillDialog.tsx:77-99).
    fn install_preview(
        &mut self,
        owner: String,
        repo: String,
        git_ref: String,
        subpath: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(previous) = self.active_install_request.take() {
            ipc::host(cx).cancel_request(previous);
        }
        let request = ipc::next_request_id();
        self.active_install_request = Some(request);
        self.install.selected_subpath = Some(subpath.clone());
        self.install.preview = None;
        self.install.confirmed_warnings = false;
        self.install.overwrite = false;
        self.install.error = None;
        self.install.loading = true;
        cx.notify();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::agent::agent_skills_preview(
                        &host,
                        WindowRegistry::MAIN,
                        owner,
                        repo,
                        git_ref,
                        subpath,
                        request,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                page.active_install_request = None;
                page.install.loading = false;
                match result {
                    Ok(preview) => page.install.preview = Some(preview),
                    Err(e) => page.install.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Selects a candidate row from the browse list and previews it
    /// (the candidate list's click, InstallSkillDialog.tsx:263-286).
    pub fn install_select(&mut self, subpath: &str, cx: &mut Context<Self>) {
        let Some(browse) = self.install.browse.clone() else { return };
        self.install_preview(browse.owner, browse.repo, browse.git_ref, subpath.to_owned(), cx);
    }

    /// `agent_skills_install` (`handleInstall`, InstallSkillDialog.tsx:
    /// 142-166): the previewed tree installs and the result seeds the list.
    pub fn install_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.install.install_request() else { return };
        if !self.install.can_install() {
            return;
        }
        if let Some(previous) = self.active_install_request.take() {
            ipc::host(cx).cancel_request(previous);
        }
        let request = ipc::next_request_id();
        self.active_install_request = Some(request);
        self.install.installing = true;
        self.install.error = None;
        cx.notify();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::agent::agent_skills_install(&host, WindowRegistry::MAIN, input, request).await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            this.update(cx, |page, cx| {
                page.active_install_request = None;
                page.install.installing = false;
                match result {
                    Ok(skills) => {
                        page.install = SkillInstallModel::default();
                        page.model.seed(skills);
                    }
                    Err(e) => page.install.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn render_row(&self, source: AgentSkillSource, row: &SkillRow, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let selected = self.model.selected.as_ref().is_some_and(|(s, n)| *s == source && *n == row.name);
        let (sel_source, sel_name) = (source, row.name.clone());
        let off = row.mode == AgentSkillMode::Off;
        div()
            .id(("skill-row", idx))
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
                page.model.selected = Some((sel_source, sel_name.clone()));
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(Label::new(row.name.clone()).text_size(px(typography.fs_ui)).text_color(if off {
                        theme.ink_faint()
                    } else {
                        theme.palette.fg_strong
                    }))
                    .when(!row.description.is_empty(), |el| {
                        el.child(
                            Label::new(row.description.clone())
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                    }),
            )
            .when(row.untrusted, |el| {
                // The trust warning dot's title, SkillsPage.tsx:187.
                el.child(
                    Label::new(tx.tx("Untrusted workspace", &[]))
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.danger()),
                )
            })
            .when(row.invalid, |el| {
                el.child(
                    Label::new(tx.tx("Invalid SKILL.md", &[]))
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.danger()),
                )
            })
            .when(row.workspace_override, |el| {
                // The accent pill origin mark, SkillsPage.tsx:181.
                el.child(
                    Label::new(tx.tx("Project override", &[]))
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.accent()),
                )
            })
            .child(
                Label::new(tx.tx(skill_mode_label(row.mode), &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            )
            .into_any_element()
    }

    /// The detail pane (SkillDetail, SkillsPage.tsx:351-475, fields shown
    /// as read-only labels; the mode Select is a cycle button).
    fn render_detail(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut detail =
            div().id("skill-detail").flex_1().min_w_0().p(px(spacing.two)).flex().flex_col().gap(px(spacing.one));
        if let Some(state) = self.model.selected_state() {
            let skill = &state.skill;
            detail = detail
                .child(
                    Label::new(skill.name.clone()).text_size(px(typography.fs_ui)).text_color(theme.palette.fg_strong),
                )
                .child(
                    Label::new(tx.tx(skill_source_label(skill.source), &[]))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                );
            if state.origin == ide_agent::AgentSkillOrigin::Trust {
                // The trust callout, SkillsPage.tsx:391-396.
                detail = detail.child(
                    Label::new(tx.tx("Untrusted workspace: trust this project before enabling workspace skills.", &[]))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                );
            }
            if !skill.valid {
                detail = detail.child(
                    Label::new(
                        skill.warnings.first().cloned().unwrap_or_else(|| tx.tx("SKILL.md failed validation", &[])),
                    )
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger()),
                );
            }
            if !skill.description.is_empty() {
                detail = detail.child(
                    Label::new(skill.description.clone())
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            }
            // Details grid, SkillsPage.tsx:421-464.
            detail = detail
                .child(Label::new(tx.tx("Details", &[])).text_size(px(typography.fs_ui)).text_color(theme.ink()))
                .child(
                    Label::new(format!("{}: {}", tx.tx("Editing scope", &[]), tx.tx("Global", &[])))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .child(
                    Label::new(format!("{}: {}", tx.tx("Location", &[]), skill.path.display()))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .child(
                    Label::new(format!(
                        "{}: {}",
                        tx.tx("Validation", &[]),
                        if skill.valid {
                            tx.tx("SKILL.md is valid", &[])
                        } else {
                            tx.tx("SKILL.md failed validation", &[])
                        }
                    ))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
                );
            // Actions, SkillsPage.tsx:466-471 (Open SKILL.md + Copy Path;
            // reveal is a shell event, deferred to rhino's wiring).
            let path = skill.path.display().to_string();
            detail = detail.child(
                div()
                    .id("skill-detail-actions")
                    .flex()
                    .gap(px(spacing.one))
                    .child(Button::new("skill-open").label(tx.tx("Open SKILL.md", &[])).small().primary().on_click(
                        cx.listener(move |page, _: &ClickEvent, _, cx| {
                            cx.emit(SkillsPageEvent::OpenFile(path.clone()));
                            let _ = page;
                        }),
                    ))
                    .child(
                        Button::new("skill-mode")
                            .label(tx.tx(skill_mode_label(state.mode), &[]))
                            .small()
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.cycle_selected_mode(cx))),
                    ),
            );
        } else {
            // Empty detail, SkillsPage.tsx:332-341.
            detail = detail
                .child(
                    Label::new(tx.tx("No skill selected", &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.palette.fg_strong),
                )
                .child(Button::new("skill-install").label(tx.tx("Install Skill…", &[])).small().primary().on_click(
                    cx.listener(|page, _: &ClickEvent, _, cx| {
                        page.install.open = true;
                        cx.notify();
                    }),
                ));
        }
        detail.into_any_element()
    }

    /// The Install Skill dialog (InstallSkillDialog.tsx:178-393): source
    /// plus Fetch, install location, candidate list, preview with scan
    /// warnings, then Install or Cancel.
    fn render_install_dialog(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut el = div()
            .id("skill-install-dialog")
            .absolute()
            .top(px(40.0))
            .left(px(spacing.two))
            .w(px(560.0))
            .p(px(spacing.two))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .bg(theme.palette.bg_dialog)
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .shadow_sm()
            .child(
                Label::new(tx.tx("Install Agent Skill", &[])).text_size(px(typography.fs_ui)).text_color(theme.ink()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(Input::new(&self.install_source).flex_1().bordered(true))
                    .child(
                        Button::new("skill-install-fetch")
                            .label(if self.install.loading { tx.tx("Fetching…", &[]) } else { tx.tx("Fetch", &[]) })
                            .small()
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.install_fetch(cx))),
                    ),
            )
            .child(
                Button::new("skill-install-scope")
                    .label(format!(
                        "{}: {}",
                        tx.tx("Install location", &[]),
                        if self.install.scope == McpScope::Workspace {
                            tx.tx("Workspace (.agents/skills)", &[])
                        } else {
                            tx.tx("User (~/.agents/skills)", &[])
                        }
                    ))
                    .small()
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                        page.install.scope = if page.install.scope == McpScope::Workspace {
                            McpScope::User
                        } else {
                            McpScope::Workspace
                        };
                        cx.notify();
                    })),
            );
        if let Some(browse) = self.install.browse.as_ref() {
            el = el.child(
                Label::new(tx.tx("{count} skills found", &[("count", &browse.skills.len().to_string())]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );
            for (idx, skill) in browse.skills.iter().enumerate() {
                let selected = self.install.selected_subpath.as_deref() == Some(skill.subpath.as_str());
                let subpath = skill.subpath.clone();
                el = el.child(
                    div()
                        .id(("skill-candidate", idx))
                        .h(px(26.0))
                        .flex()
                        .items_center()
                        .px(px(spacing.one))
                        .rounded(px(5.0))
                        .when(selected, |el| el.bg(theme.selection_wash()))
                        .hover(|s| if selected { s } else { s.bg(theme.palette.bg_tree_hover) })
                        .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                            page.install_select(&subpath.clone(), cx);
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    Label::new(skill.folder_name.clone())
                                        .text_size(px(typography.fs_ui))
                                        .text_color(theme.palette.fg_strong),
                                )
                                .when(!skill.subpath.is_empty(), |el| {
                                    el.child(
                                        Label::new(skill.subpath.clone())
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_faint()),
                                    )
                                }),
                        )
                        .child(
                            Label::new(format!("{} · {}", skill.file_count, format_bytes(skill.total_bytes)))
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        ),
                );
            }
        }
        if self.install.loading && self.install.browse.is_some() {
            el = el.child(
                Label::new(tx.tx("Scanning SKILL.md and bundled files…", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );
        }
        if let Some(preview) = self.install.preview.as_ref() {
            el = el.child(
                div()
                    .id("skill-preview-header")
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        Label::new(preview.skill_name.clone())
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.palette.fg_strong),
                    )
                    .child(
                        Label::new(preview.description.clone())
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            );
            if !preview.scan_warnings.is_empty() {
                el = el.child(
                    Label::new(tx.tx(
                        "Static security scan found {count} warnings",
                        &[("count", &preview.scan_warnings.len().to_string())],
                    ))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger()),
                );
                for warning in &preview.scan_warnings {
                    el = el.child(
                        Label::new(format!(
                            "{} — {} ({})",
                            skill_scan_warning_label(warning.kind),
                            warning.message,
                            warning.file
                        ))
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.danger()),
                    );
                }
                let confirmed = self.install.confirmed_warnings;
                el = el.child(
                    Button::new("skill-warning-confirm")
                        .label(tx.tx("I reviewed these warnings and want to install this skill", &[]))
                        .small()
                        .when(confirmed, |el| el.primary())
                        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                            page.install.confirmed_warnings = !page.install.confirmed_warnings;
                            cx.notify();
                        })),
                );
            }
            let already = self.install.already_exists();
            if already {
                let overwrite = self.install.overwrite;
                el = el.child(
                    Button::new("skill-overwrite")
                        .label(tx.tx(
                            "Replace existing {name} folder in the selected location",
                            &[("name", preview.skill_name.as_str())],
                        ))
                        .small()
                        .when(overwrite, |el| el.primary())
                        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                            page.install.overwrite = !page.install.overwrite;
                            cx.notify();
                        })),
                );
            }
            // The Files tab's summary (Files ({count}), :358-359).
            el = el.child(
                Label::new(tx.tx("Files ({count})", &[("count", &preview.files.len().to_string())]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );
            for file in preview.files.iter().take(12) {
                let mut file_label = format!("{} ({})", file.path, format_bytes(file.size));
                if file.executable {
                    file_label = format!("{file_label} — {}", tx.tx("Executable", &[]));
                }
                if file.symlink {
                    file_label = format!("{file_label} — {}", tx.tx("Symlink", &[]));
                }
                el = el.child(Label::new(file_label).text_size(px(typography.fs_tiny)).text_color(theme.ink_faint()));
            }
        }
        if let Some(error) = self.install.error.clone() {
            el = el.child(
                Label::new(error)
                    .id("skill-install-error")
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger()),
            );
        }
        el = el.child(
            div()
                .id("skill-install-actions")
                .flex()
                .justify_end()
                .gap(px(spacing.one))
                .child(Button::new("skill-install-cancel").label(tx.tx("Cancel", &[])).small().on_click(cx.listener(
                    |page, _: &ClickEvent, _, cx| {
                        if let Some(previous) = page.active_install_request.take() {
                            ide_gpui::platform::ipc::host(cx).cancel_request(previous);
                        }
                        page.install = SkillInstallModel::default();
                        cx.notify();
                    },
                )))
                .child(
                    Button::new("skill-install-confirm")
                        .label(if self.install.installing {
                            tx.tx("Installing…", &[])
                        } else {
                            tx.tx("Install", &[])
                        })
                        .small()
                        .primary()
                        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.install_confirm(cx))),
                ),
        );
        el.into_any_element()
    }
}

impl Render for SkillsPage {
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
                    // Raw <T> string, SkillsPage.tsx:141.
                    Label::new(
                        "No skills found in .agents/skills, ~/.agents/skills or the agents' own folders.".to_owned(),
                    )
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
                )
                .into_any_element()
        } else {
            let mut children: Vec<AnyElement> = Vec::new();
            for (source, items) in &groups {
                children.push(
                    div()
                        .id(gpui_kit::gpui::SharedString::from(format!("skill-group-{:?}", source)))
                        .h(px(24.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(spacing.half))
                        .px(px(spacing.two))
                        .child(
                            Label::new(tx.tx(skill_source_label(*source), &[]))
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        )
                        .child(
                            Label::new(items.len().to_string())
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                        .into_any_element(),
                );
                for row in items {
                    children.push(self.render_row(*source, row, children.len(), cx));
                }
            }
            div()
                .id("skill-list")
                .track_scroll(&self.scroll)
                .flex_1()
                .min_w_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(children)
                .into_any_element()
        };

        let toolbar = div()
            .id("skill-toolbar")
            .p(px(spacing.one))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .child(
                Button::new("skill-refresh")
                    .icon(IconName::RefreshCw)
                    .accessibility_label(tx.tx("Rescan", &[]))
                    .tooltip(tx.tx("Rescan", &[]))
                    .xsmall()
                    .compact()
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.fetch(cx))),
            )
            .child(Button::new("skill-filter").label(tx.tx(self.model.filter.label(), &[])).small().on_click(
                cx.listener(|page, _: &ClickEvent, _, cx| {
                    // Cycles the five filter values (the TS Select).
                    page.model.filter = match page.model.filter {
                        SkillSourceFilter::All => SkillSourceFilter::Workspace,
                        SkillSourceFilter::Workspace => SkillSourceFilter::User,
                        SkillSourceFilter::User => SkillSourceFilter::Plugin,
                        SkillSourceFilter::Plugin => SkillSourceFilter::Cli,
                        SkillSourceFilter::Cli => SkillSourceFilter::All,
                    };
                    page.model.clamp_selection();
                    cx.notify();
                }),
            ));

        div()
            .id("skills-page")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .when_some(self.model.error.clone(), |el, err| {
                el.child(
                    Label::new(err).id("skill-error").text_size(px(typography.fs_small)).text_color(theme.danger()),
                )
            })
            .child(
                div()
                    .id("skill-split")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("skill-list-wrap")
                            .relative()
                            .w(px(320.0))
                            .h_full()
                            .border_r_1()
                            .border_color(theme.hairline())
                            .child(body)
                            .child(
                                div().id("skill-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                                    Scrollbar::vertical(&self.scroll)
                                        .id("skill-scrollbar-thumb")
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
                    .when(self.install.open, |el| el.child(self.render_install_dialog(cx)))
                    // The footer note, SkillsPage.tsx:105.
                    .child(
                        Label::new(
                            tx.tx("Skill mode changes apply immediately without modifying SKILL.md files.", &[]),
                        )
                        .id("skill-footer")
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint()),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_agent::{AgentSkill, AgentSkillOrigin, AgentSkillState};

    fn skill(name: &str, source: AgentSkillSource, valid: bool) -> AgentSkillState {
        AgentSkillState {
            skill: AgentSkill {
                name: name.to_owned(),
                description: format!("{name} does things"),
                hint: None,
                path: Default::default(),
                source,
                also_in: Vec::new(),
                user_invocable: true,
                disable_model_invocation: false,
                context_fork: false,
                paths: Vec::new(),
                valid,
                warnings: if valid { Vec::new() } else { vec!["bad frontmatter".into()] },
                plugin_id: None,
                plugin_name: None,
            },
            mode: AgentSkillMode::Auto,
            origin: AgentSkillOrigin::None,
        }
    }

    #[test]
    fn grouping_skips_empty_groups_in_order() {
        let mut model = SkillsModel::default();
        model.seed(vec![
            skill("cli", AgentSkillSource::ClaudeWorkspace, true),
            skill("own", AgentSkillSource::User, true),
        ]);
        let groups = model.groups();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, AgentSkillSource::User, "User precedes Claude Code");
        assert_eq!(groups[1].0, AgentSkillSource::ClaudeWorkspace);
    }

    #[test]
    fn filter_plugin_keeps_only_plugin() {
        let mut model = SkillsModel::default();
        model.seed(vec![
            skill("cli", AgentSkillSource::ClaudeWorkspace, true),
            skill("plug", AgentSkillSource::Plugin, true),
        ]);
        model.set_filter(SkillSourceFilter::Plugin);
        let groups = model.groups();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].0, AgentSkillSource::Plugin);
    }

    #[test]
    fn query_matches_name_and_description() {
        let mut model = SkillsModel::default();
        model.seed(vec![skill("alpha", AgentSkillSource::User, true), skill("beta", AgentSkillSource::User, true)]);
        model.set_query("does things");
        assert_eq!(model.groups().len(), 1, "both descriptions match");
        model.set_query("beta");
        let groups = model.groups();
        assert_eq!(groups[0].1.len(), 1);
        assert_eq!(groups[0].1[0].name, "beta");
    }

    #[test]
    fn selection_clamps_to_visible() {
        let mut model = SkillsModel::default();
        model.seed(vec![skill("alpha", AgentSkillSource::User, true), skill("beta", AgentSkillSource::User, true)]);
        model.selected = Some((AgentSkillSource::User, "alpha".into()));
        model.set_filter(SkillSourceFilter::Cli);
        assert_eq!(model.selected, None, "nothing visible under the cli filter");
        model.set_filter(SkillSourceFilter::All);
        assert!(model.selected.is_some(), "clamped back to the first row");
    }

    #[test]
    fn selected_state_round_trip() {
        let mut model = SkillsModel::default();
        model.seed(vec![skill("alpha", AgentSkillSource::User, true)]);
        assert_eq!(model.selected_state().map(|s| s.skill.name.as_str()), Some("alpha"));
    }

    #[test]
    fn mode_labels_ts_exact() {
        assert_eq!(skill_mode_label(AgentSkillMode::Auto), "Auto");
        assert_eq!(skill_mode_label(AgentSkillMode::SlashOnly), "Slash only");
        assert_eq!(skill_mode_label(AgentSkillMode::Off), "Off");
    }

    #[test]
    fn source_labels_ts_exact() {
        assert_eq!(skill_source_label(AgentSkillSource::Plugin), "Plugins");
        assert_eq!(skill_source_label(AgentSkillSource::CopilotUser), "GitHub Copilot");
        assert_eq!(skill_source_label(AgentSkillSource::CursorWorkspace), "Cursor");
    }

    #[test]
    fn discovered_sources() {
        assert!(!is_discovered_source(AgentSkillSource::Workspace));
        assert!(!is_discovered_source(AgentSkillSource::User));
        assert!(!is_discovered_source(AgentSkillSource::Plugin));
        assert!(is_discovered_source(AgentSkillSource::ClaudeWorkspace));
        assert!(is_discovered_source(AgentSkillSource::CursorUser));
    }

    fn remote_preview(warnings: u32, installed_user: bool) -> RemoteSkillPreview {
        RemoteSkillPreview {
            owner: "o".into(),
            repo: "r".into(),
            git_ref: "main".into(),
            tree_sha: "sha".into(),
            subpath: "skills/x".into(),
            skill_name: "x".into(),
            description: String::new(),
            skill_markdown: String::new(),
            files: Vec::new(),
            scan_warnings: (0..warnings)
                .map(|i| ide_agent::SkillScanWarning {
                    kind: SkillScanWarningKind::ExecutableScript,
                    file: format!("run{i}.sh"),
                    message: "executable script".into(),
                })
                .collect(),
            already_installed_user: installed_user,
            already_installed_workspace: false,
        }
    }

    #[test]
    fn install_needs_preview_and_not_loading() {
        let mut model = SkillInstallModel::default();
        assert!(!model.can_install(), "no preview yet");
        model.preview = Some(remote_preview(0, false));
        assert!(model.can_install());
        model.loading = true;
        assert!(!model.can_install());
    }

    #[test]
    fn install_gates_warnings_and_overwrite() {
        let mut model = SkillInstallModel { preview: Some(remote_preview(2, false)), ..Default::default() };
        assert!(!model.can_install(), "unconfirmed scan warnings");
        model.confirmed_warnings = true;
        assert!(model.can_install());
        model.preview = Some(remote_preview(0, true));
        assert!(!model.can_install(), "already installed without overwrite");
        model.overwrite = true;
        assert!(model.can_install());
    }

    #[test]
    fn install_request_carries_preview_tree() {
        let model = SkillInstallModel { preview: Some(remote_preview(0, false)), ..Default::default() };
        let request = model.install_request().expect("request");
        assert_eq!(request.tree_sha, "sha");
        assert_eq!(request.subpath, "skills/x");
        assert_eq!(request.scope, McpScope::User);
        assert!(!request.confirm_warnings);
    }

    #[test]
    fn scan_warning_labels_ts_exact() {
        assert_eq!(skill_scan_warning_label(SkillScanWarningKind::HiddenUnicode), "Hidden Unicode");
        assert_eq!(skill_scan_warning_label(SkillScanWarningKind::OutOfRootSymlink), "Out-of-root symlink");
        assert_eq!(skill_scan_warning_label(SkillScanWarningKind::ExecutableScript), "Executable script");
        assert_eq!(skill_scan_warning_label(SkillScanWarningKind::AllowedToolsShell), "Shell tool grant");
    }

    #[test]
    fn byte_formatting_ts_exact() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KiB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MiB");
    }
}
