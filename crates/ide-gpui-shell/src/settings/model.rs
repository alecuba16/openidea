//! Plain data logic of the settings window, unit-testable without a window:
//! the page list, the per-page rows (only settings the backend really has),
//! scope choice per page, and the JSON value encoding `settings_set` takes.

use ide_core::settings::Settings;
use ide_workspace::settings::SettingsScope;

// The pages this round ships: every row a key the backend really holds,
// and only those the backend really consumes (the shell reads the theme;
// the host consumes the terminal spawn/output keys, vcs.git.enabled and
// the whole mcpServer group; general/files keys persist and the backend
// reads them back on boot). Rows whose setting nothing reads stay out: a
// settings row that lies is worse than a missing page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageId {
    Appearance,
    Behavior,
    Keymap,
    Editor,
    FileTypes,
    VersionControl,
    Terminal,
    Database,
    McpServer,
    Python,
    Java,
    JavaScriptRuntime,
    Go,
    /// Agents › Memory (MemoryPage, the TS settings surface's page).
    AgentsMemory,
    /// Agents › Skills (SkillsPage).
    AgentsSkills,
    /// Agents › Automations (AutomationsPane).
    AgentsAutomations,
    /// Agents › Registry (RegistryPage, the custom agents list).
    AgentRegistry,
    /// Agents › Plugins (PluginsPage).
    AgentPlugins,
    /// Settings › Version Control › Git (vcs.tsx:1096).
    Git,
    /// Settings › Version Control › Commit (vcs.tsx:910).
    VcsCommit,
    /// Settings › Version Control › Confirmation (vcs.tsx:987).
    VcsConfirmation,
    /// Settings › Version Control › Changelists (vcs.tsx:893).
    VcsChangelists,
    /// Settings › Version Control › Subversion (vcs.tsx:1065).
    VcsSvn,
    /// Settings › Appearance & Behavior › File Colors (scopes.ts:10).
    FileColors,
    /// Settings › Appearance & Behavior › Scopes (scopes.ts:26).
    ScopesPage,
    /// Build, Execution, Deployment › Compiler (execution.tsx:196).
    BuildCompiler,
    /// Build, Execution, Deployment › CMake (execution.tsx:238).
    BuildCmake,
    /// Build, Execution, Deployment › Toolchains (execution.tsx:261).
    BuildToolchains,
    /// Build, Execution, Deployment › Console (execution.tsx:334).
    BuildConsole,
    /// Build, Execution, Deployment › Debugger (execution.tsx:368).
    BuildDebugger,
    /// Build, Execution, Deployment › Debugger › Data Views (execution.tsx:469).
    BuildDebuggerDataViews,
    /// Build, Execution, Deployment › Debugger › Stepping (execution.tsx:507).
    BuildDebuggerStepping,
    /// Build, Execution, Deployment › Python Debugger (execution.tsx:526).
    BuildPythonDebugger,
    /// Build, Execution, Deployment › Run/Debug (execution.tsx:551).
    BuildRun,
    /// Build, Execution, Deployment › Run Targets (runTargets.ts:11).
    BuildRunTargets,
    /// Settings › Version Control › Shelf (vcs.tsx:1326).
    VcsShelf,
    /// Settings › Version Control › Issue Navigation (vcs.tsx:1344).
    VcsIssueNavigation,
    /// Settings › Version Control › Directory Mappings (vcs.tsx:1055).
    VcsMappings,
    /// Settings › Editor › File Encodings (codeStyle.tsx:632).
    EditorFileEncodings,
}

impl PageId {
    pub fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Behavior => "Behavior",
            Self::Keymap => "Keymap",
            Self::Editor => "Editor",
            Self::VersionControl => "Version Control",
            Self::Terminal => "Terminal",
            Self::Database => "Database",
            Self::McpServer => "MCP Server",
            Self::FileTypes => "File Types",
            Self::Python => "Python",
            Self::Java => "Java",
            Self::JavaScriptRuntime => "JavaScript Runtime",
            Self::Go => "Go",
            Self::AgentsMemory => "Agent Memory",
            Self::AgentsSkills => "Agent Skills",
            Self::AgentsAutomations => "Automations",
            Self::AgentRegistry => "Agent Registry",
            Self::AgentPlugins => "Agent Plugins",
            Self::Git => "Git",
            Self::VcsCommit => "Commit",
            Self::VcsConfirmation => "Confirmation",
            Self::VcsChangelists => "Changelists",
            Self::VcsSvn => "Subversion",
            Self::FileColors => "File Colors",
            Self::ScopesPage => "Scopes",
            Self::BuildCompiler => "Compiler",
            Self::BuildCmake => "CMake",
            Self::BuildToolchains => "Toolchains",
            Self::BuildConsole => "Console",
            Self::BuildDebugger => "Debugger",
            Self::BuildDebuggerDataViews => "Data Views",
            Self::BuildDebuggerStepping => "Stepping",
            Self::BuildPythonDebugger => "Python Debugger",
            Self::BuildRun => "Run/Debug",
            Self::BuildRunTargets => "Run Targets",
            Self::VcsShelf => "Shelf",
            Self::VcsIssueNavigation => "Issue Navigation",
            Self::VcsMappings => "Directory Mappings",
            Self::EditorFileEncodings => "File Encodings",
        }
    }

    /// True when a page renders its own surface (like Keymap), so the
    /// settings window mounts its entity instead of row inputs.
    pub fn is_self_rendered(self) -> bool {
        matches!(
            self,
            Self::Keymap
                | Self::FileTypes
                | Self::AgentsMemory
                | Self::AgentsSkills
                | Self::AgentsAutomations
                | Self::AgentRegistry
                | Self::AgentPlugins
                | Self::FileColors
                | Self::ScopesPage
                | Self::BuildCmake
                | Self::BuildToolchains
                | Self::BuildRunTargets
                | Self::VcsIssueNavigation
                | Self::VcsMappings
        )
    }
}

/// The page list the left pane shows: (id, title), in order. Keymap sits
/// after Behavior, the early position of builtins.tsx:150's `order: 10`.
pub fn page_list() -> Vec<(PageId, &'static str)> {
    vec![
        (PageId::Appearance, "Appearance"),
        (PageId::Behavior, "Behavior"),
        (PageId::Keymap, "Keymap"),
        (PageId::Editor, "Editor"),
        (PageId::FileTypes, "File Types"),
        (PageId::VersionControl, "Version Control"),
        (PageId::Terminal, "Terminal"),
        (PageId::Database, "Database"),
        (PageId::McpServer, "MCP Server"),
        (PageId::Python, "Python"),
        (PageId::Java, "Java"),
        (PageId::JavaScriptRuntime, "JavaScript Runtime"),
        (PageId::Go, "Go"),
        (PageId::AgentsMemory, "Agent Memory"),
        (PageId::AgentsSkills, "Agent Skills"),
        (PageId::AgentsAutomations, "Automations"),
        (PageId::AgentRegistry, "Agent Registry"),
        (PageId::AgentPlugins, "Agent Plugins"),
        (PageId::FileColors, "File Colors"),
        (PageId::ScopesPage, "Scopes"),
        // The Build group (execution.tsx:194 orders Compiler before CMake,
        // Toolchains between them) and its sub-pages.
        (PageId::BuildCompiler, "Compiler"),
        (PageId::BuildCmake, "CMake"),
        (PageId::BuildToolchains, "Toolchains"),
        (PageId::BuildConsole, "Console"),
        (PageId::BuildDebugger, "Debugger"),
        (PageId::BuildDebuggerDataViews, "Data Views"),
        (PageId::BuildDebuggerStepping, "Stepping"),
        (PageId::BuildPythonDebugger, "Python Debugger"),
        (PageId::BuildRun, "Run/Debug"),
        (PageId::BuildRunTargets, "Run Targets"),
        (PageId::VcsShelf, "Shelf"),
        (PageId::VcsIssueNavigation, "Issue Navigation"),
        (PageId::VcsMappings, "Directory Mappings"),
        (PageId::EditorFileEncodings, "File Encodings"),
        (PageId::Git, "Git"),
        (PageId::VcsCommit, "Commit"),
        (PageId::VcsConfirmation, "Confirmation"),
        (PageId::VcsChangelists, "Changelists"),
        (PageId::VcsSvn, "Subversion"),
    ]
}

/// Filters the page list by a search query, case-insensitive, substring on
/// the title or any of the page's option labels (spec.ts:77 specLabels:
/// the same match filterPageTree runs, so a query like "tab size" finds a
/// page whose title never says it). Empty query keeps the whole list.
pub fn search_pages(query: &str) -> Vec<(PageId, &'static str)> {
    let q = query.trim().to_ascii_lowercase();
    page_list()
        .into_iter()
        .filter(|(id, title)| {
            q.is_empty()
                || title.to_ascii_lowercase().contains(&q)
                || search_labels(*id).iter().any(|label| {
                    let localized = crate::settings::localized_label(*id, label);
                    localized.to_ascii_lowercase().contains(&q)
                })
        })
        .collect()
}

/// The option labels that index a page for search (spec.ts:77): every row
/// label the page renders. Self-rendered pages contribute their own static
/// labels (the TS `keywords` lists' counterpart); row pages their rows.
pub fn search_labels(page: PageId) -> Vec<&'static str> {
    match page {
        PageId::Keymap => vec!["Actions", "Shortcuts"],
        PageId::FileTypes => vec!["File name patterns", "Ignored files and folders", "Hashbang patterns"],
        PageId::AgentsMemory => vec!["Memory"],
        PageId::AgentsSkills => vec!["Skills"],
        PageId::AgentsAutomations => vec!["Automations"],
        PageId::AgentRegistry => vec!["Agents", "Registry"],
        PageId::AgentPlugins => vec!["Plugins"],
        // scopes.ts:10 fileColors keywords (the File Colors editor's own
        // rows) plus the TS list's search terms.
        PageId::FileColors => vec![
            "Enable file colors",
            "Use in editor tabs",
            "Use in project view",
            "Scope",
            "Color",
            "Custom",
            "Hex value",
            "tab",
            "background",
            "tests",
            "non-project",
        ],
        // scopes.ts:29 scopes keywords.
        PageId::ScopesPage => vec!["Name", "Pattern", "scope", "file set", "pattern"],
        // The custom-body pages' search entries (TS keywords lists).
        PageId::BuildCmake => vec![
            "profile",
            "generator",
            "Ninja",
            "Build type",
            "CMake arguments",
            "Build directory",
            "CMake options",
            "Build options",
            "Enable profile",
            "Toolchain",
            "Presets",
            "Environment",
            "Cache variables",
        ],
        PageId::BuildToolchains => vec![
            "MinGW", "MSYS2", "compiler", "gcc", "clang", "make", "ninja", "gdb", "debugger", "CMake", "C++", "Name",
            "Kind", "System",
        ],
        PageId::BuildRunTargets => vec![
            "ssh",
            "remote",
            "target",
            "run on",
            "interpreter",
            "upload",
            "sync",
            "docker",
            "compose",
            "container",
            "SSH configuration",
            "Project folder on target",
            "Upload changed project files before each run",
            "Python interpreter",
            "Node.js interpreter",
            "Java executable",
            "PHP interpreter",
            "Docker connection",
            "Image",
            "Compose files",
            "Service",
            "Container folder",
            "Published ports",
            "Run options",
            "Default run target",
        ],
        PageId::VcsIssueNavigation => {
            vec!["issue", "tracker", "jira", "youtrack", "link", "Issue ID", "Issue Link", "regex", "Add JIRA Pattern"]
        }
        PageId::VcsMappings => vec!["root", "repository", "vcs root", "Directory", "VCS", "Git"],
        _ => active_page_rows(page).iter().map(|row| row.label).collect(),
    }
}

/// The index of the first row whose label matches `query`, for the label
/// match to highlight (SettingsDialog's selected-page row reveal).
pub fn first_matching_row(page: PageId, query: &str) -> Option<usize> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }
    active_page_rows(page)
        .iter()
        .position(|row| crate::settings::localized_label(page, row.label).to_ascii_lowercase().contains(&q))
}

/// What kind of value a row edits; drives validation and JSON encoding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowKind {
    /// One of a fixed set, e.g. "light" | "dark" | "system".
    Enum(&'static [&'static str]),
    /// Free text.
    Text,
    /// Unsigned integer with inclusive bounds.
    Number(f64, f64),
    /// true / false.
    Boolean,
}

/// One editable settings row: key, label, hint, value kind and scope.
#[derive(Clone, Copy, Debug)]
pub struct SettingsRow {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub kind: RowKind,
    pub scope: SettingsScope,
}

impl SettingsRow {
    /// The row's value from the effective settings, as the input's text.
    /// Unknown keys render "Default", never invented data.
    pub fn display_value(&self, settings: &Settings) -> String {
        match self.key {
            "appearance.theme" => settings.appearance.theme.clone(),
            "appearance.accent" => settings.appearance.accent.clone(),
            "appearance.zoom" => settings.appearance.zoom.to_string(),
            "appearance.syncWithOs" => bool_text(settings.appearance.sync_with_os),
            "appearance.useCustomFont" => bool_text(settings.appearance.use_custom_font),
            "appearance.uiFontFamily" => settings.appearance.ui_font_family.clone(),
            "appearance.uiFontFallback" => settings.appearance.ui_font_fallback.clone(),
            "appearance.uiFontSize" => trim_float(settings.appearance.ui_font_size),
            "appearance.preferredLightTheme" => settings.appearance.preferred_light_theme.clone(),
            "appearance.preferredDarkTheme" => settings.appearance.preferred_dark_theme.clone(),
            "appearance.locale" => settings.appearance.locale.clone(),
            "editor.fontFamily" => settings.editor.font_family.clone(),
            "editor.fallbackFont" => settings.editor.fallback_font.clone(),
            "editor.fontWeight" => settings.editor.font_weight.to_string(),
            "editor.boldFontWeight" => settings.editor.bold_font_weight.to_string(),
            "editor.ligatures" => bool_text(settings.editor.ligatures),
            "editor.formatOnSave" => bool_text(settings.editor.format_on_save),
            "editor.rainbowBrackets" => bool_text(settings.editor.rainbow_brackets),
            "editor.rainbowBracketKinds.round" => bool_text(settings.editor.rainbow_bracket_kinds.round),
            "editor.rainbowBracketKinds.square" => bool_text(settings.editor.rainbow_bracket_kinds.square),
            "editor.rainbowBracketKinds.curly" => bool_text(settings.editor.rainbow_bracket_kinds.curly),
            "editor.rainbowBracketKinds.angle" => bool_text(settings.editor.rainbow_bracket_kinds.angle),
            "editor.rainbowBracketColors" => settings.editor.rainbow_bracket_colors.to_string(),
            "editor.fontSize" => trim_float(settings.editor.font_size),
            "editor.lineHeight" => trim_float(settings.editor.line_height),
            "editor.tabSize" => settings.editor.tab_size.to_string(),
            "editor.insertSpaces" => bool_text(settings.editor.insert_spaces),
            "editor.softWrap" => bool_text(settings.editor.soft_wrap),
            "editor.stickyScroll" => bool_text(settings.editor.sticky_scroll),
            "editor.codeEditing.stickyLinesMax" => settings.editor.code_editing.sticky_lines_max.to_string(),
            "general.openProjectIn" => settings.general.open_project_in.clone(),
            "general.defaultProjectDirectory" => settings.general.default_project_directory.clone(),
            "general.confirmExit" => bool_text(settings.general.confirm_exit),
            "general.reopenLastProject" => bool_text(settings.general.reopen_last_project),
            "general.closeWithoutWelcome" => bool_text(settings.general.close_without_welcome),
            "general.closeTabsWithWindow" => bool_text(settings.general.close_tabs_with_window),
            "general.saveOnIdle" => bool_text(settings.general.save_on_idle),
            "general.idleSeconds" => settings.general.idle_seconds.to_string(),
            "general.powerSaveMode" => bool_text(settings.general.power_save_mode),
            "files.autoSave" => bool_text(settings.files.auto_save),
            "files.syncOnFocus" => bool_text(settings.files.sync_on_focus),
            "vcs.git.enabled" => bool_text(settings.vcs.git.enabled),
            "vcs.git.executable" => settings.vcs.git.executable.clone(),
            "vcs.git.cloneSubmodules" => bool_text(settings.vcs.git.clone_submodules),
            "vcs.git.inlineBlame" => bool_text(settings.vcs.git.inline_blame),
            "vcs.git.inlineBlameClickable" => bool_text(settings.vcs.git.inline_blame_clickable),
            "vcs.git.showBranchInProjectView" => bool_text(settings.vcs.git.show_branch_in_project_view),
            "vcs.git.syncBranchOperations" => bool_text(settings.vcs.git.sync_branch_operations),
            "vcs.git.cliStatus" => bool_text(settings.vcs.git.cli_status),
            "vcs.git.stagingArea" => bool_text(settings.vcs.git.staging_area),
            "vcs.git.warnCrlf" => bool_text(settings.vcs.git.warn_crlf),
            "vcs.git.warnDetachedHead" => bool_text(settings.vcs.git.warn_detached_head),
            "vcs.git.warnBadFileNames" => bool_text(settings.vcs.git.warn_bad_file_names),
            "vcs.git.addCherryPickOrigin" => bool_text(settings.vcs.git.add_cherry_pick_origin),
            "vcs.git.emptyCherryPick" => match settings.vcs.git.empty_cherry_pick {
                ide_core::workflow_settings::EmptyCherryPickAction::Skip => "skip".into(),
                ide_core::workflow_settings::EmptyCherryPickAction::CreateEmpty => "createEmpty".into(),
            },
            "vcs.git.signOff" => bool_text(settings.vcs.git.sign_off),
            "vcs.git.autoUpdateOnPushRejected" => bool_text(settings.vcs.git.auto_update_on_push_rejected),
            "vcs.git.showPushDialog" => bool_text(settings.vcs.git.show_push_dialog),
            "vcs.git.protectedBranches" => settings.vcs.git.protected_branches.clone(),
            "vcs.git.updateMethod" => settings.vcs.git.update_method.clone(),
            "vcs.git.saveChangesPolicy" => match settings.vcs.git.save_changes_policy {
                ide_core::workflow_settings::GitSaveChangesPolicy::Shelve => "shelve".into(),
                ide_core::workflow_settings::GitSaveChangesPolicy::Stash => "stash".into(),
            },
            "vcs.git.incomingCheck" => settings.vcs.git.incoming_check.clone(),
            "vcs.git.incomingCheckInterval" => settings.vcs.git.incoming_check_interval.to_string(),
            "vcs.git.fetchTagsMode" => match settings.vcs.git.fetch_tags_mode {
                ide_core::workflow_settings::FetchTagsMode::Auto => "auto".into(),
                ide_core::workflow_settings::FetchTagsMode::Sync => "sync".into(),
                ide_core::workflow_settings::FetchTagsMode::Always => "always".into(),
                ide_core::workflow_settings::FetchTagsMode::Never => "never".into(),
            },
            "vcs.git.combineStashAndShelf" => bool_text(settings.vcs.git.combine_stash_and_shelf),
            "vcs.git.stashDiffTarget" => match settings.vcs.git.stash_diff_target {
                ide_core::workflow_settings::StashDiffTarget::Local => "local".into(),
                ide_core::workflow_settings::StashDiffTarget::Parent => "parent".into(),
            },
            "vcs.commit.nonModal" => bool_text(settings.vcs.commit.non_modal),
            "vcs.commit.includeChangesByDefault" => bool_text(settings.vcs.commit.include_changes_by_default),
            "vcs.commit.clearInitialMessage" => bool_text(settings.vcs.commit.clear_initial_message),
            "vcs.commit.blankLineAfterSubject" => bool_text(settings.vcs.commit.blank_line_after_subject),
            "vcs.commit.agentButton" => bool_text(settings.vcs.commit.agent_button),
            "vcs.confirmation.onCreate" => settings.vcs.confirmation.on_create.clone(),
            "vcs.confirmation.onDelete" => settings.vcs.confirmation.on_delete.clone(),
            "vcs.confirmation.showUpdateOptions" => bool_text(settings.vcs.confirmation.show_update_options),
            "vcs.confirmation.confirmDropCommits" => bool_text(settings.vcs.confirmation.confirm_drop_commits),
            "vcs.showDirtyDirectories" => bool_text(settings.vcs.show_dirty_directories),
            "vcs.diffAsEditorTab" => bool_text(settings.vcs.diff_as_editor_tab),
            "vcs.confirmation.onPatchCreated" => settings.vcs.confirmation.on_patch_created.clone(),
            "vcs.limitHistory" => bool_text(settings.vcs.limit_history),
            "vcs.historyLimit" => settings.vcs.history_limit.to_string(),
            "vcs.createChangelistsAutomatically" => bool_text(settings.vcs.create_changelists_automatically),
            "vcs.svn.executable" => settings.vcs.svn.executable.clone(),
            "vcs.svn.interactive" => bool_text(settings.vcs.svn.interactive),
            "vcs.svn.useCustomConfigDir" => bool_text(settings.vcs.svn.use_custom_config_dir),
            "vcs.svn.configDir" => settings.vcs.svn.config_dir.clone(),
            "terminal.startDirectory" => settings.terminal.start_directory.clone(),
            "terminal.shellPath" => settings.terminal.shell_path.clone(),
            "terminal.audibleBell" => bool_text(settings.terminal.audible_bell),
            "terminal.mouseReporting" => bool_text(settings.terminal.mouse_reporting),
            "terminal.copyOnSelection" => bool_text(settings.terminal.copy_on_selection),
            "terminal.pasteOnMiddleClick" => bool_text(settings.terminal.paste_on_middle_click),
            "terminal.rightClickPaste" => bool_text(settings.terminal.right_click_paste),
            "terminal.cursorShape" => settings.terminal.cursor_shape.clone(),
            "terminal.cursorBlink" => bool_text(settings.terminal.cursor_blink),
            "terminal.maxFps" => settings.terminal.max_fps.clone(),
            "terminal.osc52Clipboard" => bool_text(settings.terminal.osc52_clipboard),
            "mcpServer.enabled" => bool_text(settings.mcp_server.enabled),
            "mcpServer.runWithoutConfirmation" => bool_text(settings.mcp_server.run_without_confirmation),
            "mcpServer.agentTabLimit" => settings.mcp_server.agent_tab_limit.to_string(),
            "mcpServer.agentArchiveLimit" => settings.mcp_server.agent_archive_limit.to_string(),
            "mcpServer.address" => settings.mcp_server.address.clone(),
            "mcpServer.fixedPort" => bool_text(settings.mcp_server.fixed_port),
            "mcpServer.port" => settings.mcp_server.port.to_string(),
            "mcpServer.fixedToken" => bool_text(settings.mcp_server.fixed_token),
            "database.inEditorResults" => bool_text(settings.database.in_editor_results),
            "database.outputDestination" => database_output_text(&settings.database.output_destination),
            "files.localHistoryDays" => settings.files.local_history_days.to_string(),
            "files.localHistoryMaxMb" => settings.files.local_history_max_mb.to_string(),
            "languages.python.interpreter" => settings.languages.python.interpreter.clone(),
            "languages.python.activateVirtualenv" => bool_text(settings.languages.python.activate_virtualenv),
            "languages.python.testRunner" => settings.languages.python.test_runner.clone(),
            "languages.python.profiler" => settings.languages.python.profiler.clone(),
            "languages.java.jdk" => settings.languages.java.jdk.clone(),
            "languages.java.languageLevel" => settings.languages.java.language_level.clone(),
            "languages.java.jdtlsJdk" => settings.languages.java.jdtls_jdk.clone(),
            "languages.java.jdtlsVmArgs" => settings.languages.java.jdtls_vm_args.clone(),
            "languages.java.jdtlsShared" => bool_text(settings.languages.java.jdtls_shared),
            "languages.node.interpreter" => settings.languages.node.interpreter.clone(),
            "languages.node.packageManager" => settings.languages.node.package_manager.clone(),
            "languages.node.runtime" => settings.languages.node.runtime.clone(),
            "languages.go.goroot" => settings.languages.go.goroot.clone(),
            "languages.go.gopath" => settings.languages.go.gopath.clone(),
            "languages.go.gofumpt" => bool_text(settings.languages.go.gofumpt),
            "build.openToolWindow" => settings.build.open_tool_window.clone(),
            "build.focusToolWindow" => settings.build.focus_tool_window.clone(),
            "build.xcodeIndexBuild" => bool_text(settings.build.xcode_index_build),
            "console.softWrap" => bool_text(settings.console.soft_wrap),
            "console.overrideBuffer" => bool_text(settings.console.override_buffer),
            "console.bufferKb" => settings.console.buffer_kb.to_string(),
            "console.encoding" => settings.console.encoding.clone(),
            "console.logColors.enabled" => bool_text(settings.console.log_colors.enabled),
            "debugger.showOnBreakpoint" => bool_text(settings.debugger.show_on_breakpoint),
            "debugger.focusAppOnBreakpoint" => bool_text(settings.debugger.focus_app_on_breakpoint),
            "debugger.hideOnTermination" => bool_text(settings.debugger.hide_on_termination),
            "debugger.variablesOnBreakpoint" => bool_text(settings.debugger.variables_on_breakpoint),
            "debugger.breakpointsAnyFile" => bool_text(settings.debugger.breakpoints_any_file),
            "debugger.runToCursorInlay" => bool_text(settings.debugger.run_to_cursor_inlay),
            "debugger.inlineValues" => bool_text(settings.debugger.inline_values),
            "debugger.sortValues" => bool_text(settings.debugger.sort_values),
            "debugger.liveWatches" => bool_text(settings.debugger.live_watches),
            "debugger.valueTooltip" => bool_text(settings.debugger.value_tooltip),
            "debugger.valueTooltipOnSelection" => bool_text(settings.debugger.value_tooltip_on_selection),
            "debugger.valueTooltipDelay" => settings.debugger.value_tooltip_delay.to_string(),
            "debugger.skipLibraryCode" => bool_text(settings.debugger.skip_library_code),
            "debugger.debugServerPage" => bool_text(settings.debugger.debug_server_page),
            "debugger.flutterHotReloadOnSave" => bool_text(settings.debugger.flutter_hot_reload_on_save),
            "debugger.hotSwapAfterCompile" => match settings.debugger.hot_swap_after_compile {
                ide_core::workflow_settings::HotSwapPolicy::Ask => "ask".into(),
                ide_core::workflow_settings::HotSwapPolicy::Always => "always".into(),
                ide_core::workflow_settings::HotSwapPolicy::Never => "never".into(),
            },
            "debugger.builtInServerPort" => settings.debugger.built_in_server_port.to_string(),
            "debugger.cpp.gdbExecutable" => settings.debugger.cpp.gdb_executable.clone(),
            "debugger.cpp.lldbDapExecutable" => settings.debugger.cpp.lldb_dap_executable.clone(),
            "debugger.python.attachSubprocess" => bool_text(settings.debugger.python.attach_subprocess),
            "debugger.python.gevent" => bool_text(settings.debugger.python.gevent),
            "run.confirmRerun" => bool_text(settings.run.confirm_rerun),
            "run.confirmTerminate" => bool_text(settings.run.confirm_terminate),
            "run.showOnStart" => bool_text(settings.run.show_on_start),
            "run.pinTabs" => bool_text(settings.run.pin_tabs),
            "run.terminationTimeoutMs" => settings.run.termination_timeout_ms.to_string(),
            "vcs.shelf.removeApplied" => bool_text(settings.vcs.shelf.remove_applied),
            "editor.encodings.global" => settings.editor.encodings.global.clone(),
            "editor.encodings.project" => settings.editor.encodings.project.clone(),
            "editor.encodings.properties" => settings.editor.encodings.properties.clone(),
            "editor.encodings.nativeToAscii" => bool_text(settings.editor.encodings.native_to_ascii),
            "editor.encodings.utf8Bom" => settings.editor.encodings.utf8_bom.clone(),
            _ => "Default".to_string(),
        }
    }

    /// The raw JSON text `settings_set` takes for `text`, or None when the
    /// text is not a valid value of the row's kind.
    pub fn raw(&self, text: &str) -> Option<String> {
        encode_value(self.kind, text).map(|value| value.to_string())
    }
}

fn bool_text(value: bool) -> String {
    if value { "true".into() } else { "false".into() }
}

fn database_output_text(destination: &ide_core::workflow_settings::DatabaseOutputDestination) -> String {
    use ide_core::workflow_settings::DatabaseOutputDestination::*;
    match destination {
        DatabaseOutput => "databaseOutput".into(),
        Services => "services".into(),
    }
}

/// Renders a float the way a user reads a size: no trailing `.0`.
fn trim_float(value: f32) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded.fract() == 0.0 { format!("{}", rounded as i64) } else { format!("{rounded}") }
}

/// Builds the JSON value `settings_set` takes for `text`, or None when the
/// text is invalid. The op parses this text with serde_json, so the shapes
/// are JSON literals: `14`, `"dark"`, `true`.
pub fn encode_value(kind: RowKind, text: &str) -> Option<serde_json::Value> {
    match kind {
        RowKind::Enum(choices) => {
            let trimmed = text.trim();
            choices.iter().find(|choice| **choice == trimmed)?;
            Some(serde_json::Value::from(trimmed))
        }
        RowKind::Text => Some(serde_json::Value::from(text.trim())),
        RowKind::Number(min, max) => {
            let value: f64 = text.trim().parse().ok().filter(|v| *v >= min && *v <= max)?;
            if value.fract() == 0.0 {
                Some(serde_json::Value::from(value as i64))
            } else {
                Some(serde_json::Value::from((value * 100.0).round() / 100.0))
            }
        }
        RowKind::Boolean => match text.trim() {
            "true" => Some(serde_json::Value::from(true)),
            "false" => Some(serde_json::Value::from(false)),
            _ => None,
        },
    }
}

/// The theme modes the backend's `appearance.theme` really holds: the struct
/// documents "light", "dark" and the legacy "system" id. Only these.
pub const THEME_MODES: &[&str] = &["light", "dark", "system"];

/// Maps a stored theme id to the mode the shell's theme switch understands.
/// Plugin ids and removed themes keep their stored text; the shell decides.
pub fn theme_mode_of(theme: &str) -> String {
    if THEME_MODES.contains(&theme) { theme.to_string() } else { "light".to_string() }
}

/// The `appearance.locale` choices, `SUPPORTED_LOCALES` in i18n.ts:41 (same
/// list as ide-gpui's `i18n::SUPPORTED_LOCALES`; a const so `RowKind::Enum`
/// can hold it).
pub const LOCALES: &[&str] = &["en", "zh", "zh-TW", "ko", "fr", "pl", "pt", "es", "tr", "ru"];

/// The Appearance page rows, Global scope like the React page.
pub fn appearance_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "appearance.theme",
            label: "Theme",
            hint: "light, dark or system",
            kind: RowKind::Enum(THEME_MODES),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.syncWithOs",
            label: "Sync with OS",
            hint: "follow the system light/dark mode",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.preferredLightTheme",
            label: "Preferred theme for light OS mode",
            hint: "theme id used when the OS is light",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.preferredDarkTheme",
            label: "Preferred theme for dark OS mode",
            hint: "theme id used when the OS is dark",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.accent",
            label: "Accent color",
            hint: "hex color, e.g. #3871e1",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.zoom",
            label: "Zoom",
            hint: "IDE zoom in percent (50-300)",
            kind: RowKind::Number(50.0, 300.0),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.useCustomFont",
            label: "Use custom font",
            hint: "apply the UI font below",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.uiFontFamily",
            label: "UI font",
            hint: "font family name",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.uiFontFallback",
            label: "UI fallback font",
            hint: "tried when the UI font lacks a glyph",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.uiFontSize",
            label: "UI font size",
            hint: "size in px",
            kind: RowKind::Number(8.0, 28.0),
            scope: SettingsScope::Global,
        },
    ]
}

/// The Editor page rows, Project scope where the React page uses it.
pub fn editor_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.fontFamily",
            label: "Font",
            hint: "editor font family",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.fallbackFont",
            label: "Fallback font",
            hint: "for symbols not supported by the main font",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.fontSize",
            label: "Size",
            hint: "size in px",
            kind: RowKind::Number(4.0, 64.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.lineHeight",
            hint: "line height in px",
            label: "Line height",
            kind: RowKind::Number(8.0, 64.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.fontWeight",
            label: "Main font weight",
            hint: "CSS weight 100-900",
            kind: RowKind::Number(100.0, 900.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.boldFontWeight",
            label: "Bold font weight",
            hint: "CSS weight 100-900",
            kind: RowKind::Number(100.0, 900.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.ligatures",
            label: "Enable ligatures",
            hint: "render font ligatures in the editor",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabSize",
            label: "Tab size",
            hint: "spaces per tab",
            kind: RowKind::Number(1.0, 16.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.insertSpaces",
            label: "Insert spaces",
            hint: "indent with spaces",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.softWrap",
            label: "Soft wrap",
            hint: "wrap long lines",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.formatOnSave",
            label: "Reformat code on save",
            hint: "runs the language server's formatter before an explicit save",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.stickyScroll",
            label: "Show sticky lines while scrolling",
            hint: "pin the enclosing scope headers above the viewport",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "editor.codeEditing.stickyLinesMax",
            label: "Maximum number of lines",
            hint: "",
            kind: RowKind::Number(1.0, 20.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.rainbowBrackets",
            label: "Rainbow brackets",
            hint: "Color (), [] and {} by nesting depth; unmatched brackets use the error color.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.rainbowBracketKinds.round",
            label: "Round brackets ( )",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.rainbowBracketKinds.square",
            label: "Square brackets [ ]",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.rainbowBracketKinds.curly",
            label: "Curly braces { }",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.rainbowBracketKinds.angle",
            label: "Angle brackets and tags < >",
            hint: "Type arguments and parameters, and HTML, XML and JSX tags, where the syntax tree marks them; comparisons stay uncolored. They count toward the depth of what they enclose: an element's tags take one level, its content the next.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.rainbowBracketColors",
            label: "Number of colors",
            hint: "",
            kind: RowKind::Number(2.0, 5.0),
            scope: SettingsScope::Project,
        },
    ]
}

/// The Version Control › Git page rows (vcs.tsx:1096-1324): the TS page's
/// toggles, selects and number rows over `GitSettings`. The TS custom rows
/// with no backend field stay out (GPG signing, passwords, the git
/// executable Test button rides the plain `vcs.git.executable` row).
pub fn git_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "vcs.git.enabled",
            label: "Enable Git integration",
            hint: "off: no repositories found, no git run at all",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.executable",
            label: "Path to Git executable",
            hint: "path to git; empty = auto-detect",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "vcs.git.cloneSubmodules",
            label: "Recursively clone submodules",
            hint: "clone all submodules along with the root repository",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "vcs.git.inlineBlame",
            label: "Show inline blame for the current line",
            hint: "show blame after the current editor line",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.inlineBlameClickable",
            label: "Open the commit when the inline blame is clicked",
            hint: "off, the label is plain text",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.showBranchInProjectView",
            label: "Show branch and incoming/outgoing commits in the Project view",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.syncBranchOperations",
            label: "Execute branch operations on all repositories",
            hint: "only applies to projects with several Git repositories",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.cliStatus",
            label: "Detect changes with the Git command line",
            hint: "slower, but matches git status where file protection software makes files look modified",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.stagingArea",
            label: "Enable staging area",
            hint: "stage and unstage changes instead of checking them",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.warnCrlf",
            label: "Warn if CRLF line separators are about to be committed",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.warnDetachedHead",
            label: "Warn when committing in detached HEAD or during rebase",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.warnBadFileNames",
            label: "Warn when committing files with names that might cause issues on other systems",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.addCherryPickOrigin",
            label: "Record the source of cherry-picked commits from protected branches",
            hint: "adds the source commit hash to the commit message",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.emptyCherryPick",
            label: "On empty cherry-pick",
            hint: "skip the commit or create an empty one",
            kind: RowKind::Enum(GIT_EMPTY_CHERRY_PICKS),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "vcs.git.signOff",
            label: "Sign-off commit",
            hint: "adds a Signed-off-by trailer by default",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.autoUpdateOnPushRejected",
            label: "Auto-update if push of the current branch was rejected",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.showPushDialog",
            label: "Show Push dialog for Commit and Push",
            hint: "off, Commit and Push pushes right away",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.protectedBranches",
            label: "Protected branches",
            hint: "branch name globs, ; or , separated; force push to them is prohibited",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.updateMethod",
            label: "Update method",
            hint: "default of Update Project",
            kind: RowKind::Enum(GIT_UPDATE_METHODS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.saveChangesPolicy",
            label: "Clean working tree using",
            hint: "where Git operations keep local changes temporarily",
            kind: RowKind::Enum(GIT_SAVE_CHANGES_POLICIES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.incomingCheck",
            label: "Explicitly check for incoming commits on remotes",
            hint: "auto, always, check without fetching, never",
            kind: RowKind::Enum(GIT_INCOMING_CHECKS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.incomingCheckInterval",
            label: "Check for incoming commits every",
            hint: "minutes between background checks",
            kind: RowKind::Number(GIT_INCOMING_CHECK_INTERVAL.0, GIT_INCOMING_CHECK_INTERVAL.1),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.fetchTagsMode",
            label: "Fetch tags",
            hint: "auto, sync, always, never",
            kind: RowKind::Enum(GIT_FETCH_TAGS_MODES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.combineStashAndShelf",
            label: "Combine stashes and shelves in one tab",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.stashDiffTarget",
            label: "Compare stashed changes when showing a diff",
            hint: "with the local version of a file or the parent commit",
            kind: RowKind::Enum(GIT_STASH_DIFF_TARGETS),
            scope: SettingsScope::Global,
        },
    ]
}

/// The Version Control › Commit page rows (vcs.tsx:910-986): the plain
/// keys of `CommitSettings` the row model can edit. The custom rows
/// (message limits, agent config, commit checks) need their own surfaces
/// and stay out.
pub fn vcs_commit_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "vcs.commit.nonModal",
            label: "Use non-modal commit interface",
            hint: "off, Local Changes and Stash are tabs of the Git tool window and Commit opens a dialog",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.includeChangesByDefault",
            label: "Include changes in the commit by default",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.clearInitialMessage",
            label: "Clear initial commit message",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.blankLineAfterSubject",
            label: "Blank line between subject and body",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.agentButton",
            label: "Show the Generate Commit Message with Agent button",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// The Version Control › Confirmation page rows (vcs.tsx:987-1054).
pub fn vcs_confirmation_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "vcs.confirmation.onCreate",
            label: "When files are created",
            hint: "ask, add silently or do not add",
            kind: RowKind::Enum(VCS_CONFIRMATION_ADD_REMOVE),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.confirmation.onDelete",
            label: "When files are deleted",
            hint: "ask, remove silently or do not remove",
            kind: RowKind::Enum(VCS_CONFIRMATION_ADD_REMOVE),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.confirmation.showUpdateOptions",
            label: "Show options before Update",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.confirmation.confirmDropCommits",
            label: "Ask for confirmation to drop commits",
            hint: "applicable to Git",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.showDirtyDirectories",
            label: "Highlight directories that contain modified files in the Project tree",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.diffAsEditorTab",
            label: "Open diff as editor tab",
            hint: "off, diffs you open show in a separate window",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.confirmation.onPatchCreated",
            label: "When patch is created",
            hint: "ask, no or reveal in the file manager",
            kind: RowKind::Enum(VCS_PATCH_CREATED),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.limitHistory",
            label: "Limit history to",
            hint: "stop file history after the row below's commits",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.historyLimit",
            label: "Limit history to",
            hint: "rows",
            kind: RowKind::Number(VCS_HISTORY_LIMIT.0, VCS_HISTORY_LIMIT.1),
            scope: SettingsScope::Project,
        },
    ]
}

/// The Version Control › Changelists page rows (vcs.tsx:893-909).
pub fn vcs_changelists_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "vcs.createChangelistsAutomatically",
        label: "Create changelists for conflicted cherry-picks and reverts",
        hint: "",
        kind: RowKind::Boolean,
        scope: SettingsScope::Project,
    }]
}

/// The Version Control › Subversion page rows (vcs.tsx:1065-1095). The
/// custom config-dir row rides the plain text key.
pub fn vcs_svn_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "vcs.svn.executable",
            label: "Path to Subversion executable",
            hint: "path to svn; empty = auto-detect",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.svn.interactive",
            label: "Enable interactive mode",
            hint: "password, passphrase and certificate prompts open dialogs instead of failing",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.svn.useCustomConfigDir",
            label: "Use custom configuration directory",
            hint: "pass --config-dir to every svn command",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.svn.configDir",
            label: "Configuration directory",
            hint: "the --config-dir value, e.g. ~/.subversion",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
    ]
}

/// The `build.openToolWindow` / `focusToolWindow` choices
/// (execution.tsx:175 BUILD_WINDOW_WHEN).
pub const BUILD_WINDOW_WHEN: &[&str] = &["always", "onError", "never"];
/// `debugger.hotSwapAfterCompile` (HotSwapPolicy).
pub const DEBUGGER_HOT_SWAP: &[&str] = &["ask", "always", "never"];
/// The output encodings `console.encoding` offers (execution.tsx:59
/// CONSOLE_ENCODINGS).
pub const CONSOLE_ENCODINGS: &[&str] = &[
    "UTF-8",
    "UTF-16LE",
    "UTF-16BE",
    "ISO-8859-1",
    "windows-1250",
    "windows-1251",
    "windows-1252",
    "GBK",
    "GB18030",
    "Big5",
    "Shift_JIS",
    "EUC-JP",
    "EUC-KR",
    "KOI8-R",
];
/// The encodings File Encodings offers (editorSettings.ts:442
/// ENCODING_CHOICES, WHATWG labels).
pub const FILE_ENCODINGS: &[&str] = &[
    "utf-8",
    "utf-16le",
    "utf-16be",
    "gbk",
    "gb18030",
    "big5",
    "shift_jis",
    "euc-kr",
    "windows-1252",
    "iso-8859-1",
    "iso-8859-15",
    "koi8-r",
];
/// `editor.encodings.utf8Bom` (codeStyle.tsx:669).
pub const UTF8_BOM_MODES: &[&str] = &["never", "always", "windows"];
/// The console buffer bounds (workflowSettings.ts:302 bufferKb).
pub const CONSOLE_BUFFER_KB: (f64, f64) = (16.0, 1_048_576.0);
/// The value tooltip delay bounds (workflowSettings.ts:303).
pub const DEBUGGER_TOOLTIP_DELAY: (f64, f64) = (0.0, 10_000.0);
/// The run termination timeout bounds (workflowSettings.ts:304).
pub const RUN_TERMINATION_TIMEOUT_MS: (f64, f64) = (0.0, 600_000.0);
/// The built-in server port bounds (execution.tsx:428).
pub const BUILT_IN_SERVER_PORT: (f64, f64) = (1024.0, 65535.0);

/// Build, Execution, Deployment › Compiler rows (execution.tsx:196-235).
pub fn build_compiler_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "build.openToolWindow",
            label: "Open Build tool window",
            hint: "Automatic and explicit builds. Run/Debug before-launch builds stay hidden until they fail.",
            kind: RowKind::Enum(BUILD_WINDOW_WHEN),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "build.focusToolWindow",
            label: "Focus Build tool window",
            hint: "When Build opens, whether it takes keyboard focus from the editor.",
            kind: RowKind::Enum(BUILD_WINDOW_WHEN),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "build.xcodeIndexBuild",
            label: "Build Xcode projects in the background for code insight",
            hint: "Until an Xcode project's first build, sourcekit-lsp can't resolve types from its other targets. Builds what Run builds, at low priority, once.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// Build, Execution, Deployment › Console rows (execution.tsx:334-365).
/// The fold-patterns list and the per-level log colours are custom bodies
/// in TS and stay out of the row model; the log colour master switch rides
/// the row below.
pub fn build_console_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "console.softWrap",
            label: "Use soft wraps in console",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "console.overrideBuffer",
            label: "Override console cycle buffer size",
            hint: "older output is discarded",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "console.bufferKb",
            label: "Buffer size",
            hint: "in KB",
            kind: RowKind::Number(CONSOLE_BUFFER_KB.0, CONSOLE_BUFFER_KB.1),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "console.encoding",
            label: "Default encoding",
            hint: "Encoding of the output of processes started from Run configurations.",
            kind: RowKind::Enum(CONSOLE_ENCODINGS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "console.logColors.enabled",
            label: "Colour log lines by level",
            hint: "a line whose level is detected (ERROR, WARN...) takes the level's colour; ANSI colours the program prints itself win over it",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// Build, Execution, Deployment › Debugger rows (execution.tsx:368-466).
/// The C/C++ gdb/lldb paths are plain text keys of the same group.
pub fn build_debugger_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "debugger.showOnBreakpoint",
            label: "Show debug window on breakpoint hit",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.focusAppOnBreakpoint",
            label: "Focus application on breakpoint",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.hideOnTermination",
            label: "Hide debug window on process termination",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.variablesOnBreakpoint",
            label: "Show variables on breakpoint",
            hint: "a breakpoint or exception hit brings the Debug tool window's Threads & Variables tab to the front",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.hotSwapAfterCompile",
            label: "Reload classes after compilation",
            hint: "Reload changed classes into running Java debug sessions after a successful build, and after saving a Java file while debugging with java-analyzer.",
            kind: RowKind::Enum(DEBUGGER_HOT_SWAP),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.debugServerPage",
            label: "Debug a dev server's page in the browser",
            hint: "Debugging a script that starts Vite, Next.js or another dev server also opens its page in Chrome or Edge with the debugger attached.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.flutterHotReloadOnSave",
            label: "Hot reload on save",
            hint: "Saving a Dart file of a running Flutter debug session reloads the app, unless the file has errors.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.breakpointsAnyFile",
            label: "Allow placing breakpoints in any file",
            hint: "Otherwise line breakpoints can only be set in files of languages that have a debugger.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.runToCursorInlay",
            label: "Show inlay Run to Cursor popup",
            hint: "While suspended, hovering the start of a line shows a Run to Cursor button.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.builtInServerPort",
            label: "Port",
            hint: "Starting loopback port for the built-in server (falls back to consecutive ports if already in use).",
            kind: RowKind::Number(BUILT_IN_SERVER_PORT.0, BUILT_IN_SERVER_PORT.1),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.cpp.gdbExecutable",
            label: "GDB executable",
            hint: "Requires GDB 14 or newer. Leave empty for automatic discovery.",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.cpp.lldbDapExecutable",
            label: "LLDB DAP executable",
            hint: "Leave empty for automatic discovery.",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
    ]
}

/// Debugger › Data Views rows (execution.tsx:469-504).
pub fn build_debugger_data_views_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "debugger.sortValues",
            label: "Sort values alphabetically",
            hint: "Data Views: list variables by name instead of the adapter's order.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.liveWatches",
            label: "Evaluate watches while the program runs",
            hint: "Where the debugger can do it without suspending (JavaScript). A watch with side effects runs again on each refresh.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.inlineValues",
            label: "Show values inline",
            hint: "Values of local variables are shown after the lines that use them while suspended.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.valueTooltip",
            label: "Show value tooltip on mouse hover",
            hint: "Hovering a variable while suspended evaluates it in the selected frame.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.valueTooltipDelay",
            label: "Value tooltip delay (ms)",
            hint: "",
            kind: RowKind::Number(DEBUGGER_TOOLTIP_DELAY.0, DEBUGGER_TOOLTIP_DELAY.1),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.valueTooltipOnSelection",
            label: "Show value tooltip on code selection",
            hint: "While suspended, selecting an expression shows its value.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// Debugger › Stepping rows (execution.tsx:507-525).
pub fn build_debugger_stepping_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "debugger.skipLibraryCode",
        label: "Do not step into library scripts",
        hint: "Python: only your code (justMyCode). JavaScript: skips node_modules and Node.js internals.",
        kind: RowKind::Boolean,
        scope: SettingsScope::Project,
    }]
}

/// Build, Execution, Deployment › Python Debugger rows
/// (execution.tsx:526-549, debugpy launch options).
pub fn build_python_debugger_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "debugger.python.attachSubprocess",
            label: "Attach to subprocess automatically while debugging",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "debugger.python.gevent",
            label: "Gevent compatible",
            hint: "Enable when debugging code that uses gevent monkey-patching.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// Build, Execution, Deployment › Run/Debug rows (execution.tsx:551-590).
/// `run.defaultTarget` and `run.pinnedConfigs` belong to the Run Targets
/// page's list UI and stay out of the row model.
pub fn build_run_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "run.confirmRerun",
            label: "Confirm rerun with process termination",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "run.confirmTerminate",
            label: "Confirm closing a tab with a running process",
            hint: "Ask before closing a Run tab whose process is still running.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "run.showOnStart",
            label: "Show Run/Debug window when a process is started",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "run.pinTabs",
            label: "Make configurations pinned by default",
            hint: "A finished pinned tab stays open: a later run opens a new tab instead of taking its place.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "run.terminationTimeoutMs",
            label: "Time limit for Run/Debug process termination",
            hint: "After a configuration's stop command, the process gets this long to exit before it is interrupted. Press Stop again to kill a process that doesn't exit.",
            kind: RowKind::Number(RUN_TERMINATION_TIMEOUT_MS.0, RUN_TERMINATION_TIMEOUT_MS.1),
            scope: SettingsScope::Project,
        },
    ]
}

/// Version Control › Shelf rows (vcs.tsx:1326-1341).
pub fn vcs_shelf_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "vcs.shelf.removeApplied",
        label: "Remove successfully applied files from the shelf",
        hint: "Initial state of Unshelve's checkbox",
        kind: RowKind::Boolean,
        scope: SettingsScope::Project,
    }]
}

/// Editor › File Encodings rows (codeStyle.tsx:632-712). The per-path
/// `editor.encodings.mappings` list is the status bar's surface, not a row.
pub fn editor_file_encodings_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.encodings.global",
            label: "Global Encoding",
            hint: "Decodes files outside the project that are not valid UTF-8.",
            kind: RowKind::Enum(FILE_ENCODINGS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.encodings.project",
            label: "Project Encoding",
            hint: "Encoding of new files; decodes project files that are not valid UTF-8 and have no BOM.",
            kind: RowKind::Enum(FILE_ENCODINGS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.encodings.properties",
            label: "Default encoding for properties files",
            hint: "",
            kind: RowKind::Enum(FILE_ENCODINGS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.encodings.nativeToAscii",
            label: "Transparent native-to-ascii conversion",
            hint: "Display properties Unicode escapes as characters and save non-ASCII as escapes.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.encodings.utf8Bom",
            label: "Create UTF-8 files",
            hint: "never (no BOM), always (with BOM) or windows (with BOM on Windows)",
            kind: RowKind::Enum(UTF8_BOM_MODES),
            scope: SettingsScope::Project,
        },
    ]
}

/// The rows the active page shows. The Keymap page is not row-shaped (no
/// single settings value per row; its tree edits `keymap`, `keymapOverrides`
/// and `customKeymaps` together), so it owns no rows — settings/mod.rs
/// renders its custom body instead.
pub fn active_page_rows(page: PageId) -> Vec<SettingsRow> {
    match page {
        PageId::Appearance => appearance_rows(),
        PageId::Behavior => behavior_rows(),
        PageId::Keymap => vec![],
        PageId::FileTypes => vec![],
        PageId::Editor => editor_rows(),
        PageId::VersionControl => version_control_rows(),
        PageId::Terminal => terminal_rows(),
        PageId::Database => database_rows(),
        PageId::McpServer => mcp_server_rows(),
        PageId::Python => python_rows(),
        PageId::Java => java_rows(),
        PageId::JavaScriptRuntime => node_rows(),
        PageId::Go => go_rows(),
        PageId::Git => git_rows(),
        PageId::VcsCommit => vcs_commit_rows(),
        PageId::VcsConfirmation => vcs_confirmation_rows(),
        PageId::VcsChangelists => vcs_changelists_rows(),
        PageId::VcsSvn => vcs_svn_rows(),
        PageId::VcsShelf => vcs_shelf_rows(),
        PageId::EditorFileEncodings => editor_file_encodings_rows(),
        PageId::BuildCompiler => build_compiler_rows(),
        PageId::BuildConsole => build_console_rows(),
        PageId::BuildDebugger => build_debugger_rows(),
        PageId::BuildDebuggerDataViews => build_debugger_data_views_rows(),
        PageId::BuildDebuggerStepping => build_debugger_stepping_rows(),
        PageId::BuildPythonDebugger => build_python_debugger_rows(),
        PageId::BuildRun => build_run_rows(),
        PageId::FileColors | PageId::ScopesPage => vec![],
        PageId::BuildCmake | PageId::BuildToolchains | PageId::BuildRunTargets => vec![],
        PageId::VcsIssueNavigation | PageId::VcsMappings => vec![],
        PageId::AgentsMemory
        | PageId::AgentsSkills
        | PageId::AgentsAutomations
        | PageId::AgentRegistry
        | PageId::AgentPlugins => vec![],
    }
}

/// The `database.outputDestination` choices (tools.tsx:836-838).
pub const DATABASE_OUTPUT_DESTINATIONS: &[&str] = &["databaseOutput", "services"];

/// The Database page rows (tools.tsx:823-842's `tools.database` page). The
/// Query Output select is the TS page's own row; `database.inEditorResults`
/// rides the same group (the `db.toggleInEditorResults` action's settingsSet,
/// store.ts:130) — the editor toolbar reads it. `resolutionScopes` is a
/// per-path list this row model cannot edit (TS ships it as a custom page,
/// SqlScopesPage.tsx), so it stays out.
pub fn database_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "database.inEditorResults",
            label: "In-Editor Results",
            hint: "show query results in the editor, under the statements that produced them",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "database.outputDestination",
            label: "Show query results in",
            hint: "Database Output or Services",
            kind: RowKind::Enum(DATABASE_OUTPUT_DESTINATIONS),
            scope: SettingsScope::Global,
        },
    ]
}

/// The modes `general.openProjectIn` holds (behavior.tsx:620's enum).
pub const OPEN_PROJECT_IN: &[&str] = &["ask", "new", "same", "attach"];

/// The Local History bounds the TS page enforces (schema.ts:384-385).
pub const LOCAL_HISTORY_DAYS: (f64, f64) = (1.0, 365.0);
pub const LOCAL_HISTORY_MAX_MB: (f64, f64) = (16.0, 16384.0);

/// `languages.python.testRunner` (PythonSettings): auto, pytest or unittest.
pub const PYTHON_TEST_RUNNERS: &[&str] = &["auto", "pytest", "unittest"];
/// `languages.python.profiler` (PythonSettings).
pub const PYTHON_PROFILERS: &[&str] = &["auto", "cprofile", "py-spy", "yappi"];
/// `languages.java.languageLevel` (JavaSettings).
pub const JAVA_LANGUAGE_LEVELS: &[&str] = &["", "8", "11", "17", "21", "25"];
/// `languages.node.packageManager` (NodeSettings).
pub const NODE_PACKAGE_MANAGERS: &[&str] = &["", "npm", "pnpm", "yarn"];
/// `languages.node.runtime` (NodeSettings).
pub const NODE_RUNTIMES: &[&str] = &["", "node", "bun", "deno"];
/// `vcs.git.updateMethod` (GitSettings): merge or rebase.
pub const GIT_UPDATE_METHODS: &[&str] = &["merge", "rebase"];
/// `vcs.git.saveChangesPolicy` (GitSaveChangesPolicy).
pub const GIT_SAVE_CHANGES_POLICIES: &[&str] = &["shelve", "stash"];
/// `vcs.git.emptyCherryPick` (EmptyCherryPickAction).
pub const GIT_EMPTY_CHERRY_PICKS: &[&str] = &["skip", "createEmpty"];
/// `vcs.git.incomingCheck` (vcs.tsx:601 INCOMING).
pub const GIT_INCOMING_CHECKS: &[&str] = &["auto", "always", "check", "never"];
/// `vcs.git.fetchTagsMode` (FetchTagsMode).
pub const GIT_FETCH_TAGS_MODES: &[&str] = &["auto", "sync", "always", "never"];
/// `vcs.git.stashDiffTarget` (StashDiffTarget).
pub const GIT_STASH_DIFF_TARGETS: &[&str] = &["local", "parent"];
/// `vcs.confirmation.onCreate` / `onDelete` (VcsConfirmationSettings).
pub const VCS_CONFIRMATION_ADD_REMOVE: &[&str] = &["ask", "silently", "never"];
/// `vcs.confirmation.onPatchCreated` (vcs.tsx:595 PATCH_CREATED).
pub const VCS_PATCH_CREATED: &[&str] = &["ask", "no", "reveal"];
/// `vcs.svn.interactive`'s bounds live on the booleans; `incomingCheckInterval`'s
/// TS bounds (workflowSettings.ts:303): min 1, max 1440 minutes.
pub const GIT_INCOMING_CHECK_INTERVAL: (f64, f64) = (1.0, 1440.0);
/// `vcs.historyLimit` TS bounds (workflowSettings.ts:298).
pub const VCS_HISTORY_LIMIT: (f64, f64) = (10.0, 100_000.0);

/// The Behavior page rows. Only keys the backend persists and reads back;
/// `general.openProjectIn` and `defaultProjectDirectory` shape the Open…
/// dialog the host still owns, `saveOnIdle`/`autoSave`/`syncOnFocus` are
/// the host's save loops, `powerSaveMode` gates its background features.
/// Reference rows left out because nothing in this port reads them:
/// `general.dateFormat.*`, `general.autoCheckUpdates`, `general.updateSource`,
/// `general.showWhatsNewAfterUpdate`, `files.trimTrailingWhitespace`,
/// `files.ensureFinalNewline`. Local History moved in: the host's project
/// boot prunes by `files.localHistoryDays` / `localHistoryMaxMb`
/// (ide-host project.rs).
pub fn behavior_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "general.reopenLastProject",
            label: "Reopen projects on startup",
            hint: "open the last project when the IDE starts",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.confirmExit",
            label: "Confirm before exiting",
            hint: "ask before the IDE quits",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.openProjectIn",
            label: "Open project in",
            hint: "ask, new window, same window or attach",
            kind: RowKind::Enum(OPEN_PROJECT_IN),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.defaultProjectDirectory",
            label: "Default project directory",
            hint: "initial folder of the Open dialog; empty = OS default",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.locale",
            label: "Language",
            hint: "Language of menus and dialogs; untranslated text stays in English.",
            kind: RowKind::Enum(LOCALES),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "files.autoSave",
            label: "Autosave",
            hint: "save files on focus loss and tab switch",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "files.syncOnFocus",
            label: "Sync files on frame activation",
            hint: "re-check open files against disk when the window gains focus",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.saveOnIdle",
            label: "Save files on idle",
            hint: "autosave after the idle seconds below",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.idleSeconds",
            label: "Idle delay",
            hint: "seconds without input before an idle save",
            kind: RowKind::Number(1.0, 3600.0),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.closeWithoutWelcome",
            label: "Close without Welcome screen",
            hint: "closing the last window quits instead of showing Welcome",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.closeTabsWithWindow",
            label: "Close tabs with window",
            hint: "a closed window's editor tabs are not restored",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.powerSaveMode",
            label: "Power save mode",
            hint: "no automatic popups or background highlighting",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "files.localHistoryDays",
            label: "Keep local history for",
            hint: "working days with changes; older revisions are removed when a project opens",
            kind: RowKind::Number(LOCAL_HISTORY_DAYS.0, LOCAL_HISTORY_DAYS.1),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "files.localHistoryMaxMb",
            label: "Maximum local history size per project",
            hint: "in MB; the oldest revisions go first",
            kind: RowKind::Number(LOCAL_HISTORY_MAX_MB.0, LOCAL_HISTORY_MAX_MB.1),
            scope: SettingsScope::Global,
        },
    ]
}

/// The Version Control page rows. The shell's VCS pane and the host's git
/// hook read `vcs.git.enabled`; `vcs.git.executable` picks the git the host
/// runs (ide-host/src/lib.rs:865). The shelf, issue-navigation and mappings
/// surfaces live on their own sub-pages (VcsShelf, VcsIssueNavigation,
/// VcsMappings) over ShelfSettings, IssueLink and VcsMappings.
pub fn version_control_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "vcs.git.enabled",
            label: "Enable Git integration",
            hint: "off: no repositories found, no git run at all",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.git.executable",
            label: "Git executable",
            hint: "path to git; empty = auto-detect",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
    ]
}

/// The terminal cursor shapes the struct documents.
pub const TERMINAL_CURSOR_SHAPES: &[&str] = &["block", "underline", "bar"];
/// The output rates `terminal.maxFps` accepts (tools.tsx:290's options).
pub const TERMINAL_MAX_FPS: &[&str] = &["unlimited", "60", "30", "15", "10"];

/// The Terminal page rows: the keys the host's terminal spawn and output
/// pump really read (ops/term.rs). Rows the PTY-side settings struct holds
/// but this port's terminal pane does not apply stay out: fonts, cell
/// metrics, `terminal.env`, `terminal.appTitleAsTabName`, `terminal.closeOnExit`,
/// `terminal.optionAsMeta`, `terminal.escapeToEditor`, `terminal.shellIntegration`,
/// `terminal.overrideIdeShortcuts`, `terminal.highlightHyperlinks`,
/// `terminal.runCommandsUsingIde`.
/// `terminal.osc52Clipboard` is here: the terminal pane reads it live at
/// OSC 52 payload time (terminal/pane.rs:258, tools.tsx:256-261).
pub fn terminal_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "terminal.startDirectory",
            label: "Start directory",
            hint: "empty = project root; relative paths resolve against it",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "terminal.shellPath",
            label: "Shell path",
            hint: "shell command line; empty = the login shell",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "terminal.cursorShape",
            label: "Cursor shape",
            hint: "block, underline or bar",
            kind: RowKind::Enum(TERMINAL_CURSOR_SHAPES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "terminal.cursorBlink",
            label: "Cursor blink",
            hint: "blink the cursor while the terminal is idle",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "terminal.maxFps",
            label: "Maximum refresh rate",
            hint: "caps fast output paint in terminal and Run consoles",
            kind: RowKind::Enum(TERMINAL_MAX_FPS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "terminal.audibleBell",
            label: "Audible bell",
            hint: "ring the system bell on BEL",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "terminal.mouseReporting",
            label: "Mouse reporting",
            hint: "let programs track the mouse instead of the IDE",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "terminal.osc52Clipboard",
            label: "Let programs copy to the clipboard (OSC 52)",
            hint: "for tmux, Neovim and other programs, also over SSH; programs can't read the clipboard",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "terminal.copyOnSelection",
            label: "Copy on selection",
            hint: "selecting text copies it to the clipboard",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "terminal.pasteOnMiddleClick",
            label: "Paste on middle click",
            hint: "middle-click pastes the primary selection",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "terminal.rightClickPaste",
            label: "Right click pastes",
            hint: "right-click pastes instead of the context menu",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// The MCP Server page rows, Global only (`USER_ONLY` rejects a project
/// file holding mcpServer keys). Every key here is consumed by the host's
/// live apply (ide-host/src/mcp/service.rs). Background-project rows stay
/// out until the port has a surface for them.
pub fn mcp_server_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "mcpServer.enabled",
            label: "Enable MCP server",
            hint: "serve the IDE's built-in tools to agents while it runs",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "mcpServer.runWithoutConfirmation",
            label: "Run without confirmation",
            hint: "brave mode: changing tools no longer ask first",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "mcpServer.address",
            label: "Listen address",
            hint: "127.0.0.1 = this computer only; 0.0.0.0 = every address",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "mcpServer.fixedPort",
            label: "Use fixed port",
            hint: "keep the port across runs instead of a free one",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "mcpServer.port",
            label: "Port",
            hint: "the fixed port's number",
            kind: RowKind::Number(1.0, 65535.0),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "mcpServer.fixedToken",
            label: "Keep bearer token",
            hint: "token stays on disk instead of a new one each run",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "mcpServer.agentTabLimit",
            label: "Agent tab limit",
            hint: "finished agent tabs the Run window shows",
            kind: RowKind::Number(1.0, 999.0),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "mcpServer.agentArchiveLimit",
            label: "Agent archive limit",
            hint: "archived agent tabs kept before closing",
            kind: RowKind::Number(0.0, 9999.0),
            scope: SettingsScope::Global,
        },
    ]
}

/// The Python page rows (languages.tsx:68-94's `python.interpreter`, the
/// row-shaped slice of PythonInterpreterPage). Every key is consumed by
/// the host: the interpreter by ops/sdk.rs and run, testRunner by run,
/// profiler by the profiler ops, activateVirtualenv by ide-sdk apply
/// (terminal env). The interpreter-list UI (interpreters, hidden lists,
/// sys.path folders) stays out: lists this row model cannot edit.
pub fn python_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "languages.python.interpreter",
            label: "Project interpreter",
            hint: "executable or virtualenv folder; empty = auto-detect",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.python.activateVirtualenv",
            label: "Activate virtualenv in terminals",
            hint: "new terminal sessions get the interpreter's environment",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.python.testRunner",
            label: "Default test runner",
            hint: "auto, pytest or unittest",
            kind: RowKind::Enum(PYTHON_TEST_RUNNERS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.python.profiler",
            label: "Profiler",
            hint: "what Profile runs Python under",
            kind: RowKind::Enum(PYTHON_PROFILERS),
            scope: SettingsScope::Project,
        },
    ]
}

/// The Java page rows (languages.tsx:170-193's `languages.java`). The JDK
/// and language level feed the build and run ops; jdtlsJdk/jdtlsVmArgs/
/// jdtlsShared shape the language server launch (ide-host java_runtime.rs).
/// Maven/Gradle sub-structs are A4 (run/build wave) and stay out; so does
/// addedJdks, a list this row model cannot edit.
pub fn java_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "languages.java.jdk",
            label: "Project JDK",
            hint: "JDK home; empty = the installed JDK matching the module's target",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.languageLevel",
            label: "Language level",
            hint: "empty = SDK default",
            kind: RowKind::Enum(JAVA_LANGUAGE_LEVELS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.jdtlsJdk",
            label: "JDK for the language server",
            hint: "JDK home jdtls runs on; empty = the project JDK when new enough",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "languages.java.jdtlsVmArgs",
            label: "Language server JVM options",
            hint: "space-separated, e.g. -Xmx2g",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "languages.java.jdtlsShared",
            label: "Share the language server between builds",
            hint: "one JDT LS across builds in an ordinary project window",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
    ]
}

/// The JavaScript Runtime page rows (languages.tsx:195-203's
/// `languages.node`). `runTarget` is skipped: its consumers are the A6
/// remote-dev run-target machinery, out of this wave.
pub fn node_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "languages.node.interpreter",
            label: "Node executable",
            hint: "path to node; empty = the one on PATH",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.node.packageManager",
            label: "Package manager",
            hint: "empty = detect from the lock file / packageManager",
            kind: RowKind::Enum(NODE_PACKAGE_MANAGERS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.node.runtime",
            label: "Runtime",
            hint: "node, bun or deno; empty = from the project",
            kind: RowKind::Enum(NODE_RUNTIMES),
            scope: SettingsScope::Project,
        },
    ]
}

/// The Go page rows (languages.tsx:138-146's `languages.go`). goRoot and
/// goPath feed the toolchain resolution (ide-sdk), gofumpt the formatter.
/// Build Tags and Go Modules are custom bodies and stay out.
pub fn go_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "languages.go.goroot",
            label: "GOROOT",
            hint: "directory holding the Go toolchain; empty = the go on PATH",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.go.gopath",
            label: "GOPATH",
            hint: "empty = go env GOPATH",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.go.gofumpt",
            label: "Format with gofumpt",
            hint: "a stricter gofmt",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_row_on_behavior_page_with_supported_locales() {
        // behavior.tsx:1234-1250: the `general.language` section's select,
        // key `appearance.locale`, options = SUPPORTED_LOCALES.
        let rows = active_page_rows(PageId::Behavior);
        let row = rows.iter().find(|r| r.key == "appearance.locale").expect("locale row");
        assert_eq!(row.label, "Language");
        assert_eq!(row.hint, "Language of menus and dialogs; untranslated text stays in English.");
        assert_eq!(row.scope, SettingsScope::Global);
        assert!(matches!(row.kind, RowKind::Enum(LOCALES)));
        assert_eq!(LOCALES, ide_gpui::platform::i18n::SUPPORTED_LOCALES);
        let mut settings = Settings::default();
        settings.appearance.locale = "ko".into();
        assert_eq!(row.display_value(&settings), "ko");
    }

    #[test]
    fn page_list_builds_every_page_in_order_and_search_filters_by_title() {
        let all = page_list();
        assert_eq!(
            all.len(),
            39,
            "Appearance, Behavior, Keymap, Editor, File Types, Version Control, Terminal, Database, MCP Server, Python, Java, JavaScript Runtime, Go, the five agents pages, File Colors, Scopes, the nine build pages, the four VCS sub-pages and File Encodings"
        );
        assert_eq!(all[0], (PageId::Appearance, "Appearance"));
        assert_eq!(all[1], (PageId::Behavior, "Behavior"));
        assert_eq!(all[2], (PageId::Keymap, "Keymap"));
        assert_eq!(all[3], (PageId::Editor, "Editor"));
        assert_eq!(all[4], (PageId::FileTypes, "File Types"));
        assert_eq!(all[9], (PageId::Python, "Python"));
        assert_eq!(all[10], (PageId::Java, "Java"));
        assert_eq!(all[11], (PageId::JavaScriptRuntime, "JavaScript Runtime"));
        assert_eq!(all[12], (PageId::Go, "Go"));
        assert_eq!(all[13], (PageId::AgentsMemory, "Agent Memory"));
        assert_eq!(all[14], (PageId::AgentsSkills, "Agent Skills"));
        assert_eq!(all[15], (PageId::AgentsAutomations, "Automations"));
        assert_eq!(all[16], (PageId::AgentRegistry, "Agent Registry"));
        assert_eq!(all[17], (PageId::AgentPlugins, "Agent Plugins"));

        assert_eq!(search_pages(""), all, "an empty query keeps every page");
        let hits = search_pages("editor");
        // Title match plus row-label matches (spec.ts:77 the label filter):
        // Database's "Open diff as editor tab", VcsConfirmation's "Open diff as editor tab".
        assert_eq!(
            hits.len(),
            4,
            "editor finds Editor, the pages with an editor-label row and File Colors' 'Use in editor tabs'"
        );
        assert!(hits.contains(&(PageId::Editor, "Editor")));
        assert!(hits.contains(&(PageId::Database, "Database")));
        assert!(hits.contains(&(PageId::VcsConfirmation, "Confirmation")));
        assert!(hits.contains(&(PageId::FileColors, "File Colors")));
        assert_eq!(search_pages("version control"), vec![(PageId::VersionControl, "Version Control")]);
        // scopes.ts:29: the Scopes page's inner labels index it.
        assert!(search_pages("pattern").contains(&(PageId::ScopesPage, "Scopes")));
        // scopes.ts:10: the File Colors editor's own rows.
        assert!(search_pages("hex value").contains(&(PageId::FileColors, "File Colors")));
        assert!(
            search_pages("toolchain").contains(&(PageId::BuildToolchains, "Toolchains")),
            "toolchains keyword index"
        );
        assert!(
            search_pages("docker").contains(&(PageId::BuildRunTargets, "Run Targets")),
            "run targets keyword index"
        );
        assert_eq!(search_pages("zzz"), Vec::<(PageId, &str)>::new(), "no fake pages on no match");
        assert_eq!(search_pages("  appearance "), all[..1].to_vec(), "trimmed, case-insensitive");
    }

    #[test]
    fn scope_choice_per_page_matches_the_pages_they_come_from() {
        assert!(appearance_rows().iter().all(|row| row.scope == SettingsScope::Global));
        // `editor.stickyScroll` is Global (the TS appearance switch's row);
        // every other editor row is Project.
        assert!(
            editor_rows().iter().all(|row| row.key == "editor.stickyScroll" || row.scope == SettingsScope::Project)
        );
        assert!(behavior_rows().iter().all(|row| row.scope == SettingsScope::Global));
        assert!(mcp_server_rows().iter().all(|row| row.scope == SettingsScope::Global));
        assert!(terminal_rows().iter().all(|row| row.scope == SettingsScope::Project));
        assert!(database_rows().iter().all(|row| row.scope == SettingsScope::Global));
        for page in page_list().into_iter().map(|(id, _)| id) {
            // The Keymap, File Types and agents pages own a custom body,
            // not rows.
            if page.is_self_rendered() {
                assert!(active_page_rows(page).is_empty(), "{} has no settings rows", page.title());
                continue;
            }
            assert!(!active_page_rows(page).is_empty(), "{} has rows", page.title());
            assert!(active_page_rows(page).iter().all(|row| !row.key.is_empty()), "every row names a settings key");
        }
    }

    #[test]
    fn every_new_row_maps_to_a_real_settings_key() {
        // A row whose key nothing reads back is a lie; every new key must
        // produce its own value, not the unknown-key "Default".
        let mut settings = Settings::default();
        settings.terminal.start_directory = "/tmp".into();
        settings.terminal.max_fps = "30".into();
        settings.mcp_server.port = 26371;
        settings.vcs.git.enabled = false;
        settings.general.idle_seconds = 20;
        settings.files.auto_save = false;
        settings.editor.rainbow_brackets = true;
        settings.editor.rainbow_bracket_kinds.round = false;
        settings.editor.rainbow_bracket_kinds.angle = true;
        settings.editor.rainbow_bracket_colors = 5;
        let check = |rows: Vec<SettingsRow>, expect: &[(&str, &str)]| {
            for (key, wanted) in expect {
                let row = rows.iter().find(|r| r.key == *key).unwrap_or_else(|| panic!("missing {key}"));
                assert_eq!(row.display_value(&settings), *wanted, "{}", key);
            }
        };
        check(
            behavior_rows(),
            &[
                ("general.reopenLastProject", "true"),
                ("files.autoSave", "false"),
                ("general.idleSeconds", "20"),
                ("general.openProjectIn", "ask"),
            ],
        );
        check(version_control_rows(), &[("vcs.git.enabled", "false"), ("vcs.git.executable", "")]);
        check(
            terminal_rows(),
            &[
                ("terminal.startDirectory", "/tmp"),
                ("terminal.maxFps", "30"),
                ("terminal.cursorShape", "block"),
                ("terminal.copyOnSelection", "false"),
            ],
        );
        check(
            mcp_server_rows(),
            &[
                ("mcpServer.enabled", "false"),
                ("mcpServer.address", "127.0.0.1"),
                ("mcpServer.port", "26371"),
                ("mcpServer.fixedToken", "false"),
            ],
        );
        check(
            editor_rows(),
            &[
                ("editor.rainbowBrackets", "true"),
                ("editor.rainbowBracketKinds.round", "false"),
                ("editor.rainbowBracketKinds.square", "true"),
                ("editor.rainbowBracketKinds.curly", "true"),
                ("editor.rainbowBracketKinds.angle", "true"),
                ("editor.rainbowBracketColors", "5"),
            ],
        );
    }

    #[test]
    fn osc52_row_sits_on_the_terminal_page_with_the_default_on() {
        // tools.tsx:256-261's row; the pane reads the key live (pane.rs:258),
        // so the row is honest only if it shows the struct's own value.
        let rows = terminal_rows();
        let row = rows.iter().find(|r| r.key == "terminal.osc52Clipboard").unwrap();
        assert_eq!(row.label, "Let programs copy to the clipboard (OSC 52)");
        assert_eq!(row.kind, RowKind::Boolean);
        assert_eq!(row.scope, SettingsScope::Project);
        assert_eq!(row.display_value(&Settings::default()), "true", "the struct defaults to true");
        assert_eq!(row.raw("true").as_deref(), Some("true"));
        assert!(active_page_rows(PageId::Terminal).iter().any(|r| r.key == "terminal.osc52Clipboard"));
    }

    #[test]
    fn enum_rows_take_only_documented_values() {
        let rows = active_page_rows(PageId::Behavior);
        let open_in = rows.iter().find(|r| r.key == "general.openProjectIn").unwrap();
        assert_eq!(open_in.raw("attach").as_deref(), Some("\"attach\""));
        assert_eq!(open_in.raw("elsewhere"), None);

        let rows = active_page_rows(PageId::Terminal);
        let shape = rows.iter().find(|r| r.key == "terminal.cursorShape").unwrap();
        assert_eq!(shape.raw("bar").as_deref(), Some("\"bar\""));
        assert_eq!(shape.raw("dotted"), None);
        let fps = rows.iter().find(|r| r.key == "terminal.maxFps").unwrap();
        assert_eq!(fps.raw("unlimited").as_deref(), Some("\"unlimited\""));
        assert_eq!(fps.raw("120"), None, "only the documented rates");

        let rows = active_page_rows(PageId::McpServer);
        let port = rows.iter().find(|r| r.key == "mcpServer.port").unwrap();
        assert_eq!(port.raw("0"), None, "a port below the range");
        assert_eq!(port.raw("70000"), None, "above u16");
    }

    #[test]
    fn rows_send_the_json_text_settings_set_expects() {
        let appearance = appearance_rows();
        let theme = appearance[0];
        assert_eq!(theme.raw("dark").as_deref(), Some("\"dark\""), "a string value is quoted JSON");
        assert_eq!(theme.raw(" light ").as_deref(), Some("\"light\""), "whitespace is trimmed");
        assert_eq!(theme.raw("blue"), None, "only ids the struct documents");

        let size = appearance.iter().find(|r| r.key == "appearance.uiFontSize").unwrap();
        assert_eq!(size.key, "appearance.uiFontSize");
        assert_eq!(size.raw("14").as_deref(), Some("14"), "a whole number is a bare literal");
        assert_eq!(size.raw("13.5").as_deref(), Some("13.5"));
        assert_eq!(size.raw("2"), None, "below the row's bound");
        assert_eq!(size.raw("abc"), None);

        let zoom = appearance.iter().find(|r| r.key == "appearance.zoom").unwrap();
        assert_eq!(zoom.raw("120").as_deref(), Some("120"));
        assert_eq!(zoom.raw("400"), None, "above the struct's 50-300 bound");

        let editor = editor_rows();
        let weight = editor.iter().find(|r| r.key == "editor.fontWeight").unwrap();
        assert_eq!(weight.raw("700").as_deref(), Some("700"));
        assert_eq!(weight.raw("50"), None);

        let flag = appearance.iter().find(|r| r.key == "appearance.useCustomFont").unwrap();
        assert_eq!(flag.raw("true").as_deref(), Some("true"));
        assert_eq!(flag.raw("false").as_deref(), Some("false"));
        assert_eq!(flag.raw("yes"), None);

        let text = editor[0];
        assert_eq!(text.raw("JetBrains Mono").as_deref(), Some("\"JetBrains Mono\""));
        assert_eq!(
            text.raw("say \"hi\"\\").as_deref(),
            Some("\"say \\\"hi\\\"\\\\\""),
            "serde_json escapes quotes and backslashes"
        );
    }

    #[test]
    fn display_values_come_from_the_settings_struct_and_unknown_keys_say_default() {
        let mut settings = Settings::default();
        settings.appearance.theme = "dark".into();
        settings.editor.tab_size = 8;
        settings.editor.font_size = 15.5;
        settings.appearance.ui_font_size = 13.0;
        settings.editor.insert_spaces = true;

        let rows = active_page_rows(PageId::Appearance);
        let value_of = |key: &str| rows.iter().find(|r| r.key == key).unwrap().display_value(&settings);
        assert_eq!(value_of("appearance.theme"), "dark");
        assert_eq!(value_of("appearance.syncWithOs"), "false");
        assert_eq!(value_of("appearance.uiFontFamily"), settings.appearance.ui_font_family);
        assert_eq!(value_of("appearance.uiFontSize"), "13", "whole floats drop the .0");
        assert_eq!(value_of("appearance.zoom"), "100", "u32 renders whole");
        assert_eq!(value_of("appearance.preferredLightTheme"), settings.appearance.preferred_light_theme);
        assert_eq!(value_of("appearance.accent"), settings.appearance.accent);

        let rows = active_page_rows(PageId::Editor);
        let value_of = |key: &str| rows.iter().find(|r| r.key == key).unwrap().display_value(&settings);
        assert_eq!(value_of("editor.fontSize"), "15.5");
        assert_eq!(value_of("editor.tabSize"), "8");
        assert_eq!(value_of("editor.insertSpaces"), "true");
        assert_eq!(value_of("editor.fallbackFont"), settings.editor.fallback_font);
        assert_eq!(value_of("editor.fontWeight"), "400");
        assert_eq!(value_of("editor.boldFontWeight"), "700");
        assert_eq!(value_of("editor.ligatures"), "false");
        assert_eq!(value_of("editor.formatOnSave"), "false");
        assert_eq!(value_of("editor.rainbowBrackets"), "false");
        assert_eq!(value_of("editor.rainbowBracketKinds.round"), "true");
        assert_eq!(value_of("editor.rainbowBracketKinds.square"), "true");
        assert_eq!(value_of("editor.rainbowBracketKinds.curly"), "true");
        assert_eq!(value_of("editor.rainbowBracketKinds.angle"), "false");
        assert_eq!(value_of("editor.rainbowBracketColors"), "3", "struct default 3");

        let unknown = SettingsRow {
            key: "editor.doesNotExist",
            label: "Ghost",
            hint: "",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        };
        assert_eq!(unknown.display_value(&settings), "Default", "no invented data");
    }

    #[test]
    fn sticky_lines_max_row_reads_the_code_editing_struct() {
        // general.tsx:1001's row: `editor.codeEditing.stickyLinesMax`, 1-20,
        // default 5 (CodeEditingSettings::default).
        let rows = active_page_rows(PageId::Editor);
        let row = rows.iter().find(|r| r.key == "editor.codeEditing.stickyLinesMax").unwrap();
        assert_eq!(row.label, "Maximum number of lines");
        assert_eq!(row.kind, RowKind::Number(1.0, 20.0));
        assert_eq!(row.scope, SettingsScope::Project);
        assert_eq!(row.display_value(&Settings::default()), "5");
        assert_eq!(row.raw("12").as_deref(), Some("12"));
        assert_eq!(row.raw("1").as_deref(), Some("1"));
        assert_eq!(row.raw("0"), None, "below the setting's bound");
        assert_eq!(row.raw("21"), None, "above the setting's bound");
        assert_eq!(row.raw("abc"), None);
        let mut settings = Settings::default();
        settings.editor.code_editing.sticky_lines_max = 20;
        assert_eq!(row.display_value(&settings), "20");
    }

    #[test]
    fn rainbow_rows_round_trip_the_same_key_the_setter_writes() {
        // The rows' raw() is the JSON settings_set takes; the dotted key is
        // what Settings::set splits into nested TOML tables, so the leaf
        // kinds keep one row each and still land in rainbow_bracket_kinds.
        let rows = active_page_rows(PageId::Editor);
        let master = rows.iter().find(|r| r.key == "editor.rainbowBrackets").unwrap();
        assert_eq!(master.kind, RowKind::Boolean);
        assert_eq!(master.raw("true").as_deref(), Some("true"));
        assert_eq!(master.raw("yes"), None);
        let angle = rows.iter().find(|r| r.key == "editor.rainbowBracketKinds.angle").unwrap();
        assert_eq!(angle.raw("true").as_deref(), Some("true"));
        let colors = rows.iter().find(|r| r.key == "editor.rainbowBracketColors").unwrap();
        assert_eq!(colors.raw("4").as_deref(), Some("4"));
        assert_eq!(colors.raw("1"), None, "below the 2-5 clamp range");
        assert_eq!(colors.raw("6"), None, "above the 2-5 clamp range");
    }

    #[test]
    fn theme_mode_maps_known_ids_and_defaults_removed_or_plugin_themes() {
        assert_eq!(theme_mode_of("light"), "light");
        assert_eq!(theme_mode_of("dark"), "dark");
        assert_eq!(theme_mode_of("system"), "system");
        assert_eq!(theme_mode_of("plugin:acme/night"), "light", "the shell decides plugin themes");
    }

    #[test]
    fn database_page_rows_match_the_ts_page_and_round_trip() {
        // tools.tsx:823-842: the `tools.database` page, Query Output section.
        // store.ts:130: `db.toggleInEditorResults` writes the boolean global.
        let rows = active_page_rows(PageId::Database);
        assert_eq!(rows.len(), 2);
        let in_editor = rows.iter().find(|r| r.key == "database.inEditorResults").unwrap();
        assert_eq!(in_editor.label, "In-Editor Results");
        assert_eq!(in_editor.kind, RowKind::Boolean);
        assert_eq!(in_editor.scope, SettingsScope::Global);
        assert_eq!(in_editor.display_value(&Settings::default()), "false", "schema.ts:242 defaults false");
        assert_eq!(in_editor.raw("true").as_deref(), Some("true"));
        assert_eq!(in_editor.raw("false").as_deref(), Some("false"));
        assert_eq!(in_editor.raw("on"), None);

        let destination = rows.iter().find(|r| r.key == "database.outputDestination").unwrap();
        assert_eq!(destination.label, "Show query results in");
        assert_eq!(destination.kind, RowKind::Enum(DATABASE_OUTPUT_DESTINATIONS));
        assert_eq!(destination.display_value(&Settings::default()), "databaseOutput");
        assert_eq!(destination.raw("services").as_deref(), Some("\"services\""));
        assert_eq!(destination.raw("output"), None, "only the two documented destinations");
    }

    #[test]
    fn database_rows_read_both_struct_values() {
        let mut settings = Settings::default();
        settings.database.in_editor_results = true;
        settings.database.output_destination = ide_core::workflow_settings::DatabaseOutputDestination::Services;
        let rows = active_page_rows(PageId::Database);
        let value_of = |key: &str| rows.iter().find(|r| r.key == key).unwrap().display_value(&settings);
        assert_eq!(value_of("database.inEditorResults"), "true");
        assert_eq!(value_of("database.outputDestination"), "services");
        // The whole group round-trips through the struct the host persists.
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["database"]["inEditorResults"], serde_json::json!(true));
        assert_eq!(saved["database"]["outputDestination"], "services");
    }

    #[test]
    fn local_history_rows_read_the_file_settings_and_clamp_the_ts_bounds() {
        // behavior.tsx:1192-1213's rows; LIMITS.localHistoryDays/MaxMb
        // (schema.ts:384-385) are the bounds.
        let rows = behavior_rows();
        let days = rows.iter().find(|r| r.key == "files.localHistoryDays").unwrap();
        assert_eq!(days.kind, RowKind::Number(1.0, 365.0));
        assert_eq!(days.scope, SettingsScope::Global);
        assert_eq!(days.display_value(&Settings::default()), "5", "schema.ts:273 default");
        assert_eq!(days.raw("30").as_deref(), Some("30"));
        assert_eq!(days.raw("0"), None, "below the bound");
        let max = rows.iter().find(|r| r.key == "files.localHistoryMaxMb").unwrap();
        assert_eq!(max.kind, RowKind::Number(16.0, 16384.0));
        assert_eq!(max.display_value(&Settings::default()), "512", "schema.ts:274 default");
        assert_eq!(max.raw("8").as_deref(), None, "below the bound");
        assert_eq!(max.raw("16385").as_deref(), None, "above the bound");
        let mut settings = Settings::default();
        settings.files.local_history_days = 30;
        settings.files.local_history_max_mb = 1024;
        assert_eq!(days.display_value(&settings), "30");
        assert_eq!(max.display_value(&settings), "1024");
    }

    #[test]
    fn language_pages_have_rows_and_round_trip_the_struct_values() {
        let mut settings = Settings::default();
        settings.languages.python.interpreter = ".venv/bin/python".into();
        settings.languages.python.activate_virtualenv = false;
        settings.languages.python.test_runner = "pytest".into();
        settings.languages.python.profiler = "py-spy".into();
        settings.languages.java.jdk = "/jdk".into();
        settings.languages.java.language_level = "21".into();
        settings.languages.java.jdtls_vm_args = "-Xmx2g".into();
        settings.languages.java.jdtls_shared = true;
        settings.languages.node.interpreter = "/node".into();
        settings.languages.node.package_manager = "pnpm".into();
        settings.languages.go.goroot = "/goroot".into();
        settings.languages.go.gofumpt = true;

        let check = |rows: Vec<SettingsRow>, expect: &[(&str, &str)]| {
            for (key, wanted) in expect {
                let row = rows.iter().find(|r| r.key == *key).unwrap_or_else(|| panic!("missing {key}"));
                assert_eq!(row.display_value(&settings), *wanted, "{}", key);
            }
        };
        check(
            active_page_rows(PageId::Python),
            &[
                ("languages.python.interpreter", ".venv/bin/python"),
                ("languages.python.activateVirtualenv", "false"),
                ("languages.python.testRunner", "pytest"),
                ("languages.python.profiler", "py-spy"),
            ],
        );
        check(
            active_page_rows(PageId::Java),
            &[
                ("languages.java.jdk", "/jdk"),
                ("languages.java.languageLevel", "21"),
                ("languages.java.jdtlsVmArgs", "-Xmx2g"),
                ("languages.java.jdtlsShared", "true"),
            ],
        );
        check(
            active_page_rows(PageId::JavaScriptRuntime),
            &[
                ("languages.node.interpreter", "/node"),
                ("languages.node.packageManager", "pnpm"),
                ("languages.node.runtime", ""),
            ],
        );
        check(active_page_rows(PageId::Go), &[("languages.go.goroot", "/goroot"), ("languages.go.gofumpt", "true")]);
        // The struct the host persists round-trips the same nested key.
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["languages"]["python"]["interpreter"], ".venv/bin/python");
        assert_eq!(saved["languages"]["go"]["gofumpt"], true);
    }

    #[test]
    fn language_enum_rows_take_only_documented_values_and_scopes_match() {
        let rows = active_page_rows(PageId::Python);
        let runner = rows.iter().find(|r| r.key == "languages.python.testRunner").unwrap();
        assert_eq!(runner.raw("pytest").as_deref(), Some("\"pytest\""));
        assert_eq!(runner.raw("nose"), None);
        let profiler = rows.iter().find(|r| r.key == "languages.python.profiler").unwrap();
        assert_eq!(profiler.raw("yappi").as_deref(), Some("\"yappi\""));
        assert_eq!(profiler.raw("pyinstrument"), None);

        let rows = active_page_rows(PageId::Java);
        let level = rows.iter().find(|r| r.key == "languages.java.languageLevel").unwrap();
        assert_eq!(level.raw("21").as_deref(), Some("\"21\""));
        assert_eq!(level.raw("7"), None, "only documented levels");
        // The jdtls rows are Global (user-level server config); the project
        // rows (jdk, languageLevel) Project.
        assert!(java_rows().iter().all(|row| matches!(row.key, "languages.java.jdk" | "languages.java.languageLevel")
            == (row.scope == SettingsScope::Project)));
        assert!(python_rows().iter().all(|row| row.scope == SettingsScope::Project));
        assert!(node_rows().iter().all(|row| row.scope == SettingsScope::Project));
        assert!(go_rows().iter().all(|row| row.scope == SettingsScope::Project));
    }

    #[test]
    fn build_pages_have_rows_and_round_trip_the_struct_values() {
        // execution.tsx:196/:334/:368/:469/:507/:526/:551: every build row
        // reads and writes the same key the host persists.
        let mut settings = Settings::default();
        settings.build.open_tool_window = "onError".into();
        settings.build.focus_tool_window = "always".into();
        settings.build.xcode_index_build = false;
        settings.console.soft_wrap = true;
        settings.console.buffer_kb = 2048;
        settings.console.encoding = "GBK".into();
        settings.console.log_colors.enabled = true;
        settings.debugger.show_on_breakpoint = false;
        settings.debugger.hot_swap_after_compile = ide_core::workflow_settings::HotSwapPolicy::Never;
        settings.debugger.built_in_server_port = 63343;
        settings.debugger.value_tooltip_delay = 300;
        settings.debugger.sort_values = true;
        settings.debugger.skip_library_code = false;
        settings.debugger.python.gevent = true;
        settings.debugger.cpp.gdb_executable = "/usr/bin/gdb".into();
        settings.run.confirm_rerun = false;
        settings.run.termination_timeout_ms = 5000;

        let check = |rows: Vec<SettingsRow>, expect: &[(&str, &str)]| {
            for (key, wanted) in expect {
                let row = rows.iter().find(|r| r.key == *key).unwrap_or_else(|| panic!("missing {key}"));
                assert_eq!(row.display_value(&settings), *wanted, "{}", key);
            }
        };
        check(
            active_page_rows(PageId::BuildCompiler),
            &[
                ("build.openToolWindow", "onError"),
                ("build.focusToolWindow", "always"),
                ("build.xcodeIndexBuild", "false"),
            ],
        );
        check(
            active_page_rows(PageId::BuildConsole),
            &[
                ("console.softWrap", "true"),
                ("console.overrideBuffer", "true"),
                ("console.bufferKb", "2048"),
                ("console.encoding", "GBK"),
                ("console.logColors.enabled", "true"),
            ],
        );
        check(
            active_page_rows(PageId::BuildDebugger),
            &[
                ("debugger.showOnBreakpoint", "false"),
                ("debugger.hotSwapAfterCompile", "never"),
                ("debugger.builtInServerPort", "63343"),
                ("debugger.cpp.gdbExecutable", "/usr/bin/gdb"),
            ],
        );
        check(
            active_page_rows(PageId::BuildDebuggerDataViews),
            &[
                ("debugger.sortValues", "true"),
                ("debugger.valueTooltipDelay", "300"),
                ("debugger.inlineValues", "true"),
            ],
        );
        check(active_page_rows(PageId::BuildDebuggerStepping), &[("debugger.skipLibraryCode", "false")]);
        check(active_page_rows(PageId::BuildPythonDebugger), &[("debugger.python.gevent", "true")]);
        check(
            active_page_rows(PageId::BuildRun),
            &[("run.confirmRerun", "false"), ("run.confirmTerminate", "true"), ("run.terminationTimeoutMs", "5000")],
        );
        // The struct the host persists round-trips the same nested keys.
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["build"]["openToolWindow"], "onError");
        assert_eq!(saved["debugger"]["cpp"]["gdbExecutable"], "/usr/bin/gdb");
        assert_eq!(saved["console"]["bufferKb"], 2048);
    }

    #[test]
    fn build_enum_rows_take_only_documented_values() {
        let rows = active_page_rows(PageId::BuildCompiler);
        let open = rows.iter().find(|r| r.key == "build.openToolWindow").unwrap();
        assert_eq!(open.raw("onError").as_deref(), Some("\"onError\""));
        assert_eq!(open.raw("sometimes"), None);

        let rows = active_page_rows(PageId::BuildConsole);
        let encoding = rows.iter().find(|r| r.key == "console.encoding").unwrap();
        assert_eq!(encoding.raw("KOI8-R").as_deref(), Some("\"KOI8-R\""));
        assert_eq!(encoding.raw("utf-8"), None, "the console list is case-sensitive labels");
        let buffer = rows.iter().find(|r| r.key == "console.bufferKb").unwrap();
        assert_eq!(buffer.raw("8").as_deref(), None, "below the TS bound");
        assert_eq!(buffer.raw("2097152").as_deref(), None, "above the TS bound");

        let rows = active_page_rows(PageId::BuildDebugger);
        let port = rows.iter().find(|r| r.key == "debugger.builtInServerPort").unwrap();
        assert_eq!(port.raw("80").as_deref(), None, "below the TS bound");
        assert_eq!(port.raw("65536").as_deref(), None, "above u16");
        let hot_swap = rows.iter().find(|r| r.key == "debugger.hotSwapAfterCompile").unwrap();
        assert_eq!(hot_swap.raw("ask").as_deref(), Some("\"ask\""));
        assert_eq!(hot_swap.raw("maybe"), None);
    }

    #[test]
    fn shelf_and_file_encodings_round_trip_the_struct_values() {
        let mut settings = Settings::default();
        settings.vcs.shelf.remove_applied = true;
        settings.editor.encodings.global = "iso-8859-1".into();
        settings.editor.encodings.project = "gbk".into();
        settings.editor.encodings.native_to_ascii = true;
        settings.editor.encodings.utf8_bom = "windows".into();

        let rows = active_page_rows(PageId::VcsShelf);
        let row = rows.iter().find(|r| r.key == "vcs.shelf.removeApplied").unwrap();
        assert_eq!(row.label, "Remove successfully applied files from the shelf");
        assert_eq!(row.kind, RowKind::Boolean);
        assert_eq!(row.scope, SettingsScope::Project);
        assert_eq!(row.display_value(&settings), "true");

        let rows = active_page_rows(PageId::EditorFileEncodings);
        let check = |key: &str, wanted: &str| {
            let row = rows.iter().find(|r| r.key == key).unwrap();
            assert_eq!(row.display_value(&settings), wanted, "{}", key);
        };
        check("editor.encodings.global", "iso-8859-1");
        check("editor.encodings.project", "gbk");
        check("editor.encodings.nativeToAscii", "true");
        check("editor.encodings.utf8Bom", "windows");
        let bom = rows.iter().find(|r| r.key == "editor.encodings.utf8Bom").unwrap();
        assert_eq!(bom.raw("never").as_deref(), Some("\"never\""));
        assert_eq!(bom.raw("always").as_deref(), Some("\"always\""));
        assert_eq!(bom.raw("mac"), None, "only the three documented modes");
        let global = rows.iter().find(|r| r.key == "editor.encodings.global").unwrap();
        assert_eq!(global.raw("utf-8").as_deref(), Some("\"utf-8\""));
        assert_eq!(global.raw("UTF-32"), None, "only the listed labels");
        // The struct the host persists round-trips the same nested keys.
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["vcs"]["shelf"]["removeApplied"], true);
        assert_eq!(saved["editor"]["encodings"]["utf8Bom"], "windows");
    }
}
