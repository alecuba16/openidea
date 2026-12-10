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
    /// The `agents.mcp` group and `agents.mcp.servers` (External Servers list,
    /// agents/settingsPages.ts:79-102) stay out because this port only has the
    /// IDE Server page; the external server list is a list editor the row model
    /// cannot express.
    Python,
    Java,
    JavaScriptRuntime,
    Go,
    /// Agents › General (tools.tsx:977's `agents.chat` page, title "General").
    AgentsGeneral,
    /// `agents.swarm` (Swarm, agents/settingsPages.ts:29-37) rides the agents
    /// settings group as a custom SwarmSettingsPage body; see the swarm lane.
    /// `agents.policy` (Permissions, agents/settingsPages.ts:38-57) stays out
    /// because the agent exec policy is not wired in this port yet.
    /// Agents › Memory (MemoryPage, the TS settings surface's page).
    AgentsMemory,
    /// Agents › Skills (SkillsPage).
    AgentsSkills,
    /// Agents › Automations (AutomationsPane).
    AgentsAutomations,
    /// Agents › Swarm (SwarmSettingsPage, settingsPages.ts:35-43's
    /// SWARM_PAGE, title "Swarm").
    AgentsSwarm,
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
    /// The Project Structure dialog (settings.projectStructure,
    /// settings/index.ts:85): the modules list with its facets and the
    /// facet config form (ProjectStructurePage.tsx).
    ProjectStructure,
    /// Settings › Editor › General (general.tsx:109).
    EditorGeneral,
    /// Settings › Editor › General › Auto Import (general.tsx:262).
    EditorGeneralAutoImport,
    /// Settings › Editor › General › Appearance (general.tsx:297).
    EditorGeneralAppearance,
    /// Settings › Editor › General › Breadcrumbs (general.tsx:402).
    EditorGeneralBreadcrumbs,
    /// Settings › Editor › General › Code Completion (general.tsx:472).
    EditorGeneralCodeCompletion,
    /// Settings › Editor › General › Code Folding (general.tsx:538).
    EditorGeneralCodeFolding,
    /// Settings › Editor › General › Editor Tabs (general.tsx:573).
    EditorGeneralEditorTabs,
    /// Settings › Editor › General › Gutter Icons (general.tsx:760).
    EditorGeneralGutterIcons,
    /// Settings › Editor › General › Inline Completion (general.tsx:955).
    EditorGeneralInlineCompletion,
    /// Settings › Editor › General › Postfix Completion
    /// (templates/settingsPages.ts order 7; general.tsx:958 registers
    /// Inline Completion with the same order, first).
    EditorGeneralPostfixCompletion,
    /// Settings › Editor › General › Rich-Text Copy (general.tsx:810).
    EditorGeneralRichTextCopy,
    /// Settings › Editor › General › Smart Keys (general.tsx:828).
    EditorGeneralSmartKeys,
    /// Settings › Editor › General › Sticky Lines (general.tsx:989).
    EditorGeneralStickyLines,
    /// Settings › Editor › Code Editing (general.tsx:1011).
    EditorCodeEditing,
    /// Settings › Editor › Inlay Hints (general.tsx:1069).
    EditorInlayHints,
    /// Settings › Editor › File and Code Templates
    /// (templates/settingsPages.ts order 26).
    EditorFileTemplates,
    /// Settings › Editor › Live Templates (templates/settingsPages.ts
    /// order 28).
    EditorLiveTemplates,
    /// Settings › Editor › TODO (todo/settingsPages.tsx order 40).
    EditorTodo,
    /// Settings › Editor › Vim (vim/settingsPages.ts order 45).
    EditorVim,
    /// Settings › Editor › Color Scheme (colorScheme.tsx order 23; TS's 30+
    /// scheme subpages fold into this one page).
    EditorColorScheme,
    /// Settings › Plugins (PluginsPage.tsx, settingsPages.ts order 250, the
    /// gear after Editor as in IntelliJ IDEA).
    Plugins,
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
    /// Build, Execution, Deployment › Gradle (execution.tsx:269).
    BuildGradle,
    /// Build, Execution, Deployment › Maven (execution.tsx:295).
    BuildMaven,
    /// Build, Execution, Deployment › Deployment (deployment.ts:14).
    BuildDeployment,
    /// Build, Execution, Deployment › Deployment › Options (deployment.ts:65).
    BuildDeploymentOptions,
    /// Tools › Actions on Save (tools.tsx:915).
    ToolsActionsOnSave,
    /// Tools › External Diff Tools (tools.tsx:931).
    ToolsExternalDiff,
    /// Tools › External Tools (tools.tsx:1095).
    ToolsExternalTools,
    /// Tools › Download Mirrors (tools.tsx:1122).
    ToolsDownloadSources,
    /// Tools › Remote Development (remoteDevelopment.tsx:137).
    ToolsRemoteDevelopment,
    /// Tools › SSH Configurations (ssh.ts:9).
    ToolsSshConfigurations,
    /// Tools › Web Server (webServer.tsx:208's `tools.webServer`, order
    /// 606): the embedded web IDE server's status and sign-in/bind
    /// settings. A self-rendered page (the TS page's custom rows).
    ToolsWebServer,
    /// Settings › Version Control › Shelf (vcs.tsx:1326).
    VcsShelf,
    /// Settings › Version Control › Issue Navigation (vcs.tsx:1344).
    VcsIssueNavigation,
    /// Settings › Version Control › Directory Mappings (vcs.tsx:1055).
    VcsMappings,
    /// `vcs.github` (github/settingsPages.ts:6) and `vcs.log`
    /// (vcs/settingsPages.ts:16) stay out because neither the GitHub
    /// diff/review feature nor a log view prefs surface is ported here yet.
    /// Settings › Editor › File Encodings (codeStyle.tsx:632).
    EditorFileEncodings,
    /// Settings › Appearance › Presentation Assistant (behavior.tsx:1092).
    PresentationAssistant,
    /// Settings › System Settings › HTTP Proxy (httpProxy.tsx:248).
    HttpProxy,
    /// Settings › System Settings › Settings Sync (settingsSync.tsx:36).
    SettingsSync,
    /// Settings › Appearance & Behavior › Project Trust (project-trust
    /// index.tsx:316, order 1.7).
    ProjectTrust,
    /// Settings › Appearance and Behavior › Notifications (behavior.tsx:1272).
    Notifications,
    /// Settings › Python › Dependencies (languages.tsx:68, PythonInterpreterPage).
    PythonInterpreter,
    /// Settings › Python › All Interpreters (languages.tsx:96, PythonInterpretersPage).
    PythonInterpreters,
    /// Settings › Languages & Frameworks › .NET (languages.tsx:120, order
    /// 388, DotnetPage): the SDK in use and the global.json pin.
    Dotnet,
    /// Settings › Editor › Inspections profile rows (InspectionsBody.tsx:114).
    EditorInspections,
    /// Settings › Languages & Frameworks › TypeScript (languages.tsx:408).
    TypeScript,
    /// Settings › Languages & Frameworks › Rust (languages.tsx:389).
    Rust,
    /// Settings › Languages & Frameworks › Zig (languages.tsx:428).
    Zig,
    /// Settings › Languages & Frameworks › Swift (languages.tsx:418).
    Swift,
    /// Settings › Languages & Frameworks › PHP (languages.tsx:354).
    Php,
    /// Settings › Languages & Frameworks › Ruby (languages.tsx:379).
    Ruby,
    /// Settings › Languages & Frameworks › Flutter (languages.tsx:128).
    Flutter,
    /// Settings › Languages & Frameworks › Markdown (languages.tsx:206).
    Markdown,
    /// Settings › Languages & Frameworks › Prettier (languages.tsx:248).
    Prettier,
    /// Settings › Languages & Frameworks › Language Servers
    /// (tools/settingsPages.ts order 400).
    LanguagesServers,
    /// Settings › Languages & Frameworks › oxfmt (languages.tsx:258).
    Oxfmt,
    /// Settings › Languages & Frameworks › Biome (languages.tsx:268).
    Biome,
    /// Settings › Languages & Frameworks › dprint (languages.tsx:278).
    Dprint,
    /// Settings › Python › Docstrings (languages.tsx:288).
    PythonDocstrings,
    /// Settings › Python › Testing (languages.tsx:305).
    PythonTesting,
    /// Settings › Python › Ruff (languages.tsx:324).
    PythonRuff,
    /// Settings › Python › Black formatter (languages.tsx:344).
    PythonBlack,
    /// Settings › Editor › Font (font.tsx:257, TS order 22).
    EditorFont,
    /// Settings › Editor › Natural Languages (spelling.tsx:153, order 26).
    EditorNaturalLanguages,
    /// Settings › Editor › Natural Languages › Spelling
    /// (spelling.tsx:165, id editor.naturalLanguages.spelling).
    EditorSpelling,
    /// Settings › System Settings › Language and Region
    /// (behavior.tsx:1238, order 0 in the group).
    LanguageRegion,
    /// Settings › System Settings › Date Formats (behavior.tsx:1257).
    DateFormats,
    /// Settings › Languages & Frameworks › JSON Schema Mappings
    /// (languages.tsx:227, order 400.5, project scope).
    JsonSchemas,
    /// Settings › Editor › Code Style (codeStyle.tsx:79).
    EditorCodeStyle,
    /// Settings › Editor › Code Style › Other File Types (codeStyle.tsx:99).
    EditorCodeStyleOther,
    /// Settings › Editor › Code Style › <Language>: one page per entry of
    /// [`CODE_STYLE_LANGUAGES`] (codeStyle.tsx:591 codeStyleLanguagePages).
    CodeStyleLanguage(usize),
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
            Self::AgentsGeneral => "General",
            Self::AgentsMemory => "Agent Memory",
            Self::AgentsSkills => "Agent Skills",
            Self::AgentsAutomations => "Automations",
            Self::AgentsSwarm => "Swarm",
            Self::AgentRegistry => "Agent Registry",
            Self::AgentPlugins => "Agent Plugins",
            Self::Git => "Git",
            Self::VcsCommit => "Commit",
            Self::VcsConfirmation => "Confirmation",
            Self::VcsChangelists => "Changelists",
            Self::VcsSvn => "Subversion",
            Self::FileColors => "File Colors",
            Self::ScopesPage => "Scopes",
            Self::ProjectStructure => "Project Structure",
            Self::EditorGeneral => "General",
            Self::EditorGeneralAutoImport => "Auto Import",
            Self::EditorGeneralAppearance => "Appearance",
            Self::EditorGeneralBreadcrumbs => "Breadcrumbs",
            Self::EditorGeneralCodeCompletion => "Code Completion",
            Self::EditorGeneralCodeFolding => "Code Folding",
            Self::EditorGeneralEditorTabs => "Editor Tabs",
            Self::EditorGeneralGutterIcons => "Gutter Icons",
            Self::EditorGeneralInlineCompletion => "Inline Completion",
            Self::EditorGeneralPostfixCompletion => "Postfix Completion",
            Self::EditorGeneralRichTextCopy => "Rich-Text Copy",
            Self::EditorGeneralSmartKeys => "Smart Keys",
            Self::EditorGeneralStickyLines => "Sticky Lines",
            Self::EditorCodeEditing => "Code Editing",
            Self::EditorInlayHints => "Inlay Hints",
            Self::EditorFileTemplates => "File and Code Templates",
            Self::EditorLiveTemplates => "Live Templates",
            Self::EditorTodo => "TODO",
            Self::EditorVim => "Vim",
            Self::EditorColorScheme => "Color Scheme",
            Self::Plugins => "Plugins",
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
            Self::BuildGradle => "Gradle",
            Self::BuildMaven => "Maven",
            Self::BuildDeployment => "Deployment",
            Self::BuildDeploymentOptions => "Options",
            Self::ToolsActionsOnSave => "Actions on Save",
            Self::ToolsExternalDiff => "External Diff Tools",
            Self::ToolsExternalTools => "External Tools",
            Self::ToolsDownloadSources => "Download Mirrors",
            Self::ToolsRemoteDevelopment => "Remote Development",
            Self::ToolsSshConfigurations => "SSH Configurations",
            Self::ToolsWebServer => "Web Server",
            Self::VcsShelf => "Shelf",
            Self::VcsIssueNavigation => "Issue Navigation",
            Self::VcsMappings => "Directory Mappings",
            Self::EditorFileEncodings => "File Encodings",
            Self::PresentationAssistant => "Presentation Assistant",
            Self::HttpProxy => "HTTP Proxy",
            Self::SettingsSync => "Settings Sync",
            Self::ProjectTrust => "Project Trust",
            Self::Notifications => "Notifications",
            Self::PythonInterpreter => "Dependencies",
            Self::PythonInterpreters => "All Interpreters",
            Self::Dotnet => ".NET",
            Self::EditorInspections => "Inspections",
            Self::TypeScript => "TypeScript",
            Self::Rust => "Rust",
            Self::Zig => "Zig",
            Self::Swift => "Swift",
            Self::Php => "PHP",
            Self::Ruby => "Ruby",
            Self::Flutter => "Flutter",
            Self::Markdown => "Markdown",
            Self::LanguagesServers => "Language Servers",
            Self::Prettier => "Prettier",
            Self::Oxfmt => "oxfmt",
            Self::Biome => "Biome",
            Self::Dprint => "dprint",
            Self::PythonDocstrings => "Docstrings",
            Self::PythonTesting => "Testing",
            Self::PythonRuff => "Ruff",
            Self::PythonBlack => "Black formatter",
            Self::EditorCodeStyle => "Code Style",
            Self::EditorFont => "Font",
            Self::EditorNaturalLanguages => "Natural Languages",
            Self::EditorSpelling => "Spelling",
            Self::LanguageRegion => "Language and Region",
            Self::DateFormats => "Date Formats",
            Self::JsonSchemas => "JSON Schema Mappings",
            Self::EditorCodeStyleOther => "Other File Types",
            Self::CodeStyleLanguage(idx) => {
                CODE_STYLE_LANGUAGES.get(idx).map(|(_, name, _)| *name).unwrap_or("Code Style")
            }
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
                | Self::AgentsSwarm
                | Self::AgentRegistry
                | Self::AgentPlugins
                | Self::FileColors
                | Self::ScopesPage
                | Self::ProjectStructure
                | Self::BuildCmake
                | Self::BuildToolchains
                | Self::BuildRunTargets
                | Self::BuildDeployment
                | Self::BuildDeploymentOptions
                | Self::ToolsExternalTools
                | Self::ToolsSshConfigurations
                | Self::ToolsWebServer
                | Self::VcsIssueNavigation
                | Self::VcsMappings
                | Self::HttpProxy
                | Self::PythonInterpreters
                | Self::Dotnet
                | Self::EditorInspections
                | Self::EditorTodo
                | Self::EditorVim
                | Self::EditorColorScheme
                | Self::EditorFileTemplates
                | Self::EditorLiveTemplates
                | Self::EditorGeneralPostfixCompletion
                | Self::Plugins
                | Self::ProjectTrust
                | Self::LanguagesServers
                | Self::EditorNaturalLanguages
                | Self::EditorSpelling
                | Self::JsonSchemas
        )
    }
}

/// The page list the left pane shows: (id, title), in order. Keymap sits
/// after Behavior, the early position of builtins.tsx:150's `order: 10`.
pub fn page_list() -> Vec<(PageId, &'static str)> {
    let mut pages = vec![
        (PageId::Appearance, "Appearance"),
        (PageId::PresentationAssistant, "Presentation Assistant"),
        (PageId::Behavior, "Behavior"),
        // behavior.tsx's BEHAVIOR_PAGES order after System Settings
        // (1): Language and Region (0), Date Formats (1), then the
        // Notifications page (1272).
        (PageId::LanguageRegion, "Language and Region"),
        (PageId::DateFormats, "Date Formats"),
        (PageId::Notifications, "Notifications"),
        (PageId::Keymap, "Keymap"),
        (PageId::Editor, "Editor"),
        // The TS Editor group's General tree, subpages in general.tsx order
        // (order 0-10), then Code Editing and Inlay Hints (font.tsx:22's Font
        // page is the Editor page above).
        (PageId::EditorGeneral, "General"),
        (PageId::EditorGeneralAutoImport, "Auto Import"),
        (PageId::EditorGeneralAppearance, "Appearance"),
        (PageId::EditorGeneralBreadcrumbs, "Breadcrumbs"),
        (PageId::EditorGeneralCodeCompletion, "Code Completion"),
        (PageId::EditorGeneralCodeFolding, "Code Folding"),
        (PageId::EditorGeneralEditorTabs, "Editor Tabs"),
        (PageId::EditorGeneralGutterIcons, "Gutter Icons"),
        (PageId::EditorGeneralInlineCompletion, "Inline Completion"),
        (PageId::EditorGeneralPostfixCompletion, "Postfix Completion"),
        (PageId::EditorGeneralRichTextCopy, "Rich-Text Copy"),
        (PageId::EditorGeneralSmartKeys, "Smart Keys"),
        (PageId::EditorGeneralStickyLines, "Sticky Lines"),
        (PageId::EditorCodeEditing, "Code Editing"),
        (PageId::EditorInlayHints, "Inlay Hints"),
        (PageId::EditorFileTemplates, "File and Code Templates"),
        (PageId::EditorLiveTemplates, "Live Templates"),
        (PageId::EditorTodo, "TODO"),
        // font.tsx:257 order 22 and colorScheme.tsx order 23 follow the
        // TS Editor group's numbering, so Font sits before Color Scheme.
        (PageId::EditorFont, "Font"),
        // The TS order 23 in the Editor group (colorScheme.tsx:39).
        (PageId::EditorColorScheme, "Color Scheme"),
        // spelling.tsx:153 order 26: Natural Languages with its Spelling
        // subpage (editor.naturalLanguages.spelling, order 1 inside it).
        (PageId::EditorNaturalLanguages, "Natural Languages"),
        (PageId::EditorSpelling, "Spelling"),
        // vim/settingsPages.ts order 45: the Editor group's last page in
        // the TS tree (after TODO's 40), so it sits before File Types.
        (PageId::EditorVim, "Vim"),
        // TS order 250 (settingsPages.ts:29), after the Editor group, as in
        // IntelliJ IDEA.
        (PageId::Plugins, "Plugins"),
        (PageId::FileTypes, "File Types"),
        (PageId::VersionControl, "Version Control"),
        (PageId::Terminal, "Terminal"),
        (PageId::Database, "Database"),
        (PageId::McpServer, "MCP Server"),
        (PageId::Python, "Python"),
        (PageId::PythonInterpreter, "Dependencies"),
        (PageId::PythonInterpreters, "All Interpreters"),
        (PageId::Dotnet, ".NET"),
        (PageId::Java, "Java"),
        (PageId::JavaScriptRuntime, "JavaScript Runtime"),
        (PageId::Go, "Go"),
        (PageId::AgentsGeneral, "General"),
        (PageId::AgentsMemory, "Agent Memory"),
        // agents/settingsPages.ts:35-43: SWARM_PAGE, order 467, after
        // Rules & Memory (465), before Skills (470).
        (PageId::AgentsSwarm, "Swarm"),
        (PageId::AgentsSkills, "Agent Skills"),
        (PageId::AgentsAutomations, "Automations"),
        (PageId::AgentRegistry, "Agent Registry"),
        (PageId::AgentPlugins, "Agent Plugins"),
        (PageId::HttpProxy, "HTTP Proxy"),
        (PageId::SettingsSync, "Settings Sync"),
        (PageId::ProjectTrust, "Project Trust"),
        (PageId::FileColors, "File Colors"),
        (PageId::ScopesPage, "Scopes"),
        // settings/index.ts:85 hosts the Project Structure dialog under the
        // settings overlay id; the port's settings window is that dialog.
        (PageId::ProjectStructure, "Project Structure"),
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
        // The TS Build group's Gradle / Maven (order 356.5 / 358, after
        // Toolchains) and Deployment (order 365) with its Options subpage.
        (PageId::BuildGradle, "Gradle"),
        (PageId::BuildMaven, "Maven"),
        (PageId::BuildDeployment, "Deployment"),
        (PageId::BuildDeploymentOptions, "Options"),
        // The Tools group's pages (tools.tsx orders 590-605).
        (PageId::ToolsActionsOnSave, "Actions on Save"),
        (PageId::ToolsDownloadSources, "Download Mirrors"),
        (PageId::ToolsExternalTools, "External Tools"),
        (PageId::ToolsExternalDiff, "External Diff Tools"),
        (PageId::ToolsRemoteDevelopment, "Remote Development"),
        (PageId::ToolsSshConfigurations, "SSH Configurations"),
        (PageId::ToolsWebServer, "Web Server"),
        (PageId::VcsShelf, "Shelf"),
        (PageId::VcsIssueNavigation, "Issue Navigation"),
        (PageId::VcsMappings, "Directory Mappings"),
        (PageId::EditorFileEncodings, "File Encodings"),
        (PageId::EditorInspections, "Inspections"),
        (PageId::Git, "Git"),
        (PageId::VcsCommit, "Commit"),
        (PageId::VcsConfirmation, "Confirmation"),
        (PageId::VcsChangelists, "Changelists"),
        (PageId::VcsSvn, "Subversion"),
        // The language and formatter pages of languages.tsx, in its `order`
        // sequence (Flutter 389, Markdown 400, Prettier 403.5, oxfmt .6,
        // Biome .7, dprint .8, PHP/Ruby, Docstrings 403.2, Testing .25,
        // Ruff .3, Black .4, Rust 404, Swift 404.5, TypeScript 405,
        // Zig 406) after the four earlier language pages.
        (PageId::Flutter, "Flutter"),
        (PageId::Markdown, "Markdown"),
        // languages.tsx:227 order 400.5: between Markdown (400) and the
        // Language Servers page's order-400 tie (id localeCompare).
        (PageId::JsonSchemas, "JSON Schema Mappings"),
        // tools/settingsPages.ts order 400, Languages & Frameworks: after
        // Markdown (400, id localeCompare wins the tie) and before Prettier.
        (PageId::LanguagesServers, "Language Servers"),
        (PageId::Prettier, "Prettier"),
        (PageId::Oxfmt, "oxfmt"),
        (PageId::Biome, "Biome"),
        (PageId::Dprint, "dprint"),
        (PageId::Php, "PHP"),
        (PageId::Ruby, "Ruby"),
        (PageId::PythonDocstrings, "Docstrings"),
        (PageId::PythonTesting, "Testing"),
        (PageId::PythonRuff, "Ruff"),
        (PageId::PythonBlack, "Black formatter"),
        (PageId::Rust, "Rust"),
        (PageId::Swift, "Swift"),
        (PageId::TypeScript, "TypeScript"),
        (PageId::Zig, "Zig"),
        // Code Style (order 24) and Other File Types (order 1000) next to
        // File Encodings (order 27), codeStyle.tsx's CODE_STYLE_PAGES.
        (PageId::EditorCodeStyle, "Code Style"),
        (PageId::EditorCodeStyleOther, "Other File Types"),
    ];
    // One page per language, right after Other File Types (codeStyle.tsx:589
    // appends them after the static Code Style pages).
    for (idx, (_, name, _)) in CODE_STYLE_LANGUAGES.iter().enumerate() {
        pages.push((PageId::CodeStyleLanguage(idx), name));
    }
    pages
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
        // tools/settingsPages.ts keywords.
        PageId::LanguagesServers => vec![
            "lsp",
            "language server",
            "debugger",
            "adapter",
            "dap",
            "install",
            "initialization options",
            "rust-analyzer",
            "gopls",
            "pyright",
        ],
        PageId::FileTypes => vec!["File name patterns", "Ignored files and folders", "Hashbang patterns"],
        PageId::AgentsGeneral => vec![
            "agent",
            "general",
            "chat",
            "claude",
            "codex",
            "usage",
            "quota",
            "rate limit",
            "cost",
            "tokens",
            "meter",
            "send",
            "reasoning",
            "resume",
            "interrupted",
            "recovery",
            "network",
            "offline",
            "width",
            "font",
            "voice",
            "read aloud",
            "speech",
            "text to speech",
            "tts",
        ],
        PageId::AgentsMemory => vec!["Memory"],
        PageId::AgentsSkills => vec!["Skills"],
        PageId::AgentsAutomations => vec!["Automations"],
        // agents/settingsPages.ts:38 keywords.
        PageId::AgentsSwarm => {
            vec!["swarm", "machines", "ssh", "remote", "members", "parallel", "coordinator", "member models"]
        }
        PageId::AgentRegistry => vec!["Agents", "Registry"],
        PageId::AgentPlugins => vec!["Plugins"],
        // project-trust index.tsx:316's page: the section and row
        // labels search finds it by (its TS spec has no keywords).
        PageId::ProjectTrust => {
            vec!["Trusted projects", "Restricted projects", "Trusted locations", "Revoke Trust", "Add folder"]
        }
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
        // settings/index.ts:101 keywords, plus the Facets section's labels
        // (ProjectStructurePage.tsx:2310-2319).
        PageId::ProjectStructure => vec!["modules", "facets", "framework", "web", "spring", "jpa"],
        // colorScheme.tsx:41 keywords plus the section titles the folded
        // subpages (colorSchemeMeta.ts:22) contribute.
        // vim/settingsPages.ts keywords.
        PageId::EditorVim => vec!["vim", "ideavim", "ideavimrc", "emulation", "shortcut conflicts", "handler"],
        PageId::EditorColorScheme => vec![
            "colors",
            "syntax highlighting",
            "theme",
            "foreground",
            "background",
            "bold",
            "italic",
            "Scheme",
            "General",
            "Language Defaults",
            "Debugger",
            "Console Colors",
            "Git",
            "Diff & Merge",
            "Python",
            "Markdown",
        ],
        // settingsPages.ts:31 keywords (plugin, extension, wasm, install,
        // theme, marketplace).
        PageId::Plugins => {
            vec!["plugin", "extension", "wasm", "install", "theme", "marketplace", "Installed", "Marketplace"]
        }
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
        // languages.tsx:124 keywords.
        PageId::Dotnet => vec!["dotnet", "c#", "csharp", ".net sdk", "global.json", "rollForward"],
        // font.tsx:262 keywords.
        PageId::EditorFont => vec![
            "typeface",
            "monospace",
            "ligatures",
            "font size",
            "line spacing",
            "font weight",
            "bold",
            "Show only monospaced fonts",
            "Fallback font",
        ],
        // spelling.tsx:154/167 keywords.
        PageId::EditorNaturalLanguages => vec!["natural languages", "English", "grammar", "proofreading"],
        PageId::EditorSpelling => vec![
            "spelling",
            "typo",
            "dictionary",
            "accepted words",
            "project dictionary",
            "application dictionary",
            "custom dictionaries",
            "hunspell",
        ],
        // behavior.tsx:1240/1259 keywords.
        PageId::LanguageRegion => vec!["locale", "translation", "Language"],
        PageId::DateFormats => vec!["date", "time", "pretty", "24-hour"],
        // languages.tsx:232 keywords.
        PageId::JsonSchemas => vec![
            "json",
            "yaml",
            "schema",
            "schemastore",
            "validation",
            "completion",
            "file match",
            "dtd",
            "Name",
            "Schema file or URL",
            "Files",
        ],
        // The list-editor pages' own labels (their TS keywords lists).
        PageId::ToolsExternalTools => vec![
            "program",
            "arguments",
            "macro",
            "working directory",
            "command",
            "Name",
            "Group",
            "Description",
            "Synchronize files after execution",
            "Open console for tool output",
            "No external tools. Click + to add one.",
        ],
        PageId::ToolsSshConfigurations => vec![
            "ssh",
            "remote",
            "host",
            "server",
            "key pair",
            "private key",
            "password",
            "known_hosts",
            "agent",
            "Host",
            "Port",
            "User name",
            "Authentication type",
            "Private key file",
            "Save password",
            "Save passphrase",
            "Test Connection",
        ],
        // webServer.tsx:212 keywords plus the status words the TS test
        // checks (start, stop, status, running).
        PageId::ToolsWebServer => vec![
            "web",
            "browser",
            "login",
            "credentials",
            "token",
            "headless",
            "openidea-server",
            "port",
            "host",
            "start",
            "stop",
            "status",
            "running",
            "Username",
            "Password",
            "Access token",
            "Sign-in",
        ],
        PageId::BuildDeployment => vec![
            "local",
            "mounted",
            "sftp",
            "ftp",
            "ftps",
            "ssh",
            "server",
            "upload",
            "remote host",
            "mappings",
            "web server",
            "deploy",
            "Connection",
            "Mappings",
            "Excluded Paths",
            "Root path",
            "Web server URL",
            "SSH configuration",
            "Passive mode",
            "Use as Default",
            "Server Group",
            "Local path",
            "Deployment path",
            "Web path",
        ],
        PageId::BuildDeploymentOptions => {
            vec!["deployment", "upload", "exclude", "timestamps", "automatic upload", "sftp"]
        }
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
            "appearance.fileIconTheme" => settings.appearance.file_icon_theme.clone(),
            "appearance.presentationAssistant.enabled" => bool_text(settings.appearance.presentation_assistant.enabled),
            "appearance.presentationAssistant.size" => settings.appearance.presentation_assistant.size.clone(),
            "appearance.presentationAssistant.durationSeconds" => {
                settings.appearance.presentation_assistant.duration_seconds.to_string()
            }
            "appearance.presentationAssistant.position" => settings.appearance.presentation_assistant.position.clone(),
            "appearance.presentationAssistant.alternateKeymap" => {
                bool_text(settings.appearance.presentation_assistant.alternate_keymap)
            }
            "appearance.backgroundImage.path" => settings.appearance.background_image.path.clone(),
            "appearance.backgroundImage.opacity" => settings.appearance.background_image.opacity.to_string(),
            "appearance.backgroundImage.fill" => settings.appearance.background_image.fill.clone(),
            "appearance.backgroundImage.anchor" => settings.appearance.background_image.anchor.clone(),
            "appearance.ideAntialiasing" => settings.appearance.ide_antialiasing.clone(),
            "appearance.editorAntialiasing" => settings.appearance.editor_antialiasing.clone(),
            "settingsSync.repository" => settings.settings_sync.repository.clone(),
            "settingsSync.auto" => bool_text(settings.settings_sync.auto),
            "settingsSync.appearance" => bool_text(settings.settings_sync.appearance),
            "settingsSync.editor" => bool_text(settings.settings_sync.editor),
            "settingsSync.keymaps" => bool_text(settings.settings_sync.keymaps),
            "settingsSync.templates" => bool_text(settings.settings_sync.templates),
            "settingsSync.macros" => bool_text(settings.settings_sync.macros),
            "settingsSync.ui" => bool_text(settings.settings_sync.ui),
            "settingsSync.plugins" => bool_text(settings.settings_sync.plugins),
            "settingsSync.other" => bool_text(settings.settings_sync.other),
            "notifications.balloons" => bool_text(settings.notifications.balloons),
            "notifications.sound" => bool_text(settings.notifications.sound),
            "notifications.systemNotifications" => bool_text(settings.notifications.system_notifications),
            "notifications.terminalCompletion" => settings.notifications.terminal_completion.clone(),
            "notifications.terminalThresholdSeconds" => settings.notifications.terminal_threshold_seconds.to_string(),
            "editor.fontFamily" => settings.editor.font_family.clone(),
            "editor.onlyMonospacedFonts" => bool_text(settings.editor.only_monospaced_fonts),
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
            "general.dateFormat.overrideSystem" => bool_text(settings.general.date_format.override_system),
            "general.dateFormat.pattern" => settings.general.date_format.pattern.clone(),
            "general.dateFormat.use24Hour" => bool_text(settings.general.date_format.use24_hour),
            "general.dateFormat.pretty" => bool_text(settings.general.date_format.pretty),
            "editor.tabSize" => settings.editor.tab_size.to_string(),
            "editor.insertSpaces" => bool_text(settings.editor.insert_spaces),
            "editor.softWrap" => bool_text(settings.editor.soft_wrap),
            "editor.showWhitespace" => bool_text(settings.editor.show_whitespace),
            "editor.inlayHints" => bool_text(settings.editor.inlay_hints),
            "editor.maxCodeInsightFileSizeMb" => settings.editor.max_code_insight_file_size_mb.to_string(),
            "editor.showGutterIcons" => bool_text(settings.editor.show_gutter_icons),
            "editor.general.markdownImageFolder" => settings.editor.general.markdown_image_folder.clone(),
            "editor.general.markdownImageNamePattern" => settings.editor.general.markdown_image_name_pattern.clone(),
            "editor.general.wheelZoom" => bool_text(settings.editor.general.wheel_zoom),
            "editor.general.wheelZoomScope" => settings.editor.general.wheel_zoom_scope.clone(),
            "editor.general.dragAndDrop" => bool_text(settings.editor.general.drag_and_drop),
            "editor.general.softWrapFiles" => settings.editor.general.soft_wrap_files.clone(),
            "editor.general.softWrapIndent" => bool_text(settings.editor.general.soft_wrap_indent),
            "editor.general.scrollPastEnd" => bool_text(settings.editor.general.scroll_past_end),
            "editor.general.caretScroll" => settings.editor.general.caret_scroll.clone(),
            "editor.general.highlightModifiedLines" => bool_text(settings.editor.general.highlight_modified_lines),
            "editor.general.highlightModifiedLinesInScrollbar" => {
                bool_text(settings.editor.general.highlight_modified_lines_in_scrollbar)
            }
            "editor.general.stripTrailingScope" => settings.editor.general.strip_trailing_scope.clone(),
            "editor.general.keepTrailingOnCaretLine" => bool_text(settings.editor.general.keep_trailing_on_caret_line),
            "editor.general.removeTrailingBlankLines" => bool_text(settings.editor.general.remove_trailing_blank_lines),
            "editor.general.richTextCopy" => bool_text(settings.editor.general.rich_text_copy),
            "editor.autoImport.importsOnPaste" => match settings.editor.auto_import.imports_on_paste {
                ide_core::editor_settings::ImportsOnPaste::Ask => "ask".into(),
                ide_core::editor_settings::ImportsOnPaste::Always => "always".into(),
                ide_core::editor_settings::ImportsOnPaste::Never => "never".into(),
            },
            "editor.autoImport.addUnambiguous" => bool_text(settings.editor.auto_import.add_unambiguous),
            "editor.autoImport.optimizeOnTheFly" => bool_text(settings.editor.auto_import.optimize_on_the_fly),
            "editor.appearance.caretBlinking" => bool_text(settings.editor.appearance.caret_blinking),
            "editor.appearance.caretBlinkPeriod" => settings.editor.appearance.caret_blink_period.to_string(),
            "editor.appearance.smoothCaretBlinking" => bool_text(settings.editor.appearance.smooth_caret_blinking),
            "editor.appearance.blockCaret" => bool_text(settings.editor.appearance.block_caret),
            "editor.appearance.smoothCaretMovement" => bool_text(settings.editor.appearance.smooth_caret_movement),
            "editor.appearance.caretMovementStyle" => settings.editor.appearance.caret_movement_style.clone(),
            "editor.appearance.hardWrapGuides" => bool_text(settings.editor.appearance.hard_wrap_guides),
            "editor.appearance.lineNumbers" => bool_text(settings.editor.appearance.line_numbers),
            "editor.appearance.lineNumberMode" => settings.editor.appearance.line_number_mode.clone(),
            "editor.appearance.methodSeparators" => bool_text(settings.editor.appearance.method_separators),
            "editor.appearance.indentGuides" => bool_text(settings.editor.appearance.indent_guides),
            "editor.appearance.rainbowIndentGuides" => bool_text(settings.editor.appearance.rainbow_indent_guides),
            "editor.appearance.rainbowIndentGuidesFill" => {
                bool_text(settings.editor.appearance.rainbow_indent_guides_fill)
            }
            "editor.appearance.whitespaceLeading" => bool_text(settings.editor.appearance.whitespace_leading),
            "editor.appearance.whitespaceInner" => bool_text(settings.editor.appearance.whitespace_inner),
            "editor.appearance.whitespaceTrailing" => bool_text(settings.editor.appearance.whitespace_trailing),
            "editor.appearance.renderDocComments" => bool_text(settings.editor.appearance.render_doc_comments),
            "editor.appearance.distractionFreeWidth" => settings.editor.appearance.distraction_free_width.to_string(),
            "editor.appearance.intentionBulb" => bool_text(settings.editor.appearance.intention_bulb),
            "editor.breadcrumbs.show" => bool_text(settings.editor.breadcrumbs.show),
            "editor.breadcrumbs.placement" => settings.editor.breadcrumbs.placement.clone(),
            "editor.completion.matchCase" => bool_text(settings.editor.completion.match_case),
            "editor.completion.caseSensitivity" => settings.editor.completion.case_sensitivity.clone(),
            "editor.completion.autoInsertSingle" => bool_text(settings.editor.completion.auto_insert_single),
            "editor.completion.sortAlphabetically" => bool_text(settings.editor.completion.sort_alphabetically),
            "editor.completion.autoPopup" => bool_text(settings.editor.completion.auto_popup),
            "editor.completion.insertOnSpecialKeys" => bool_text(settings.editor.completion.insert_on_special_keys),
            "editor.completion.showDocumentation" => bool_text(settings.editor.completion.show_documentation),
            "editor.completion.documentationDelay" => settings.editor.completion.documentation_delay.to_string(),
            "editor.completion.insertParentheses" => bool_text(settings.editor.completion.insert_parentheses),
            "editor.completion.parameterInfo" => bool_text(settings.editor.completion.parameter_info),
            "editor.completion.parameterInfoDelay" => settings.editor.completion.parameter_info_delay.to_string(),
            "editor.folding.showOutline" => bool_text(settings.editor.folding.show_outline),
            "editor.folding.showBottomArrows" => bool_text(settings.editor.folding.show_bottom_arrows),
            "editor.folding.outlineVisibility" => match settings.editor.folding.outline_visibility {
                ide_core::editor_settings::FoldingOutlineVisibility::Hover => "hover".into(),
                ide_core::editor_settings::FoldingOutlineVisibility::Always => "always".into(),
            },
            "editor.folding.fileHeader" => bool_text(settings.editor.folding.file_header),
            "editor.folding.imports" => bool_text(settings.editor.folding.imports),
            "editor.folding.docComments" => bool_text(settings.editor.folding.doc_comments),
            "editor.folding.goShortBlocks" => bool_text(settings.editor.folding.go_short_blocks),
            "editor.tabs.placement" => settings.editor.tabs.placement.clone(),
            "editor.tabs.multipleRows" => bool_text(settings.editor.tabs.multiple_rows),
            "editor.tabs.oneRowOverflow" => settings.editor.tabs.one_row_overflow.clone(),
            "editor.tabs.pinnedSeparateRow" => bool_text(settings.editor.tabs.pinned_separate_row),
            "editor.tabs.showFileIcon" => bool_text(settings.editor.tabs.show_file_icon),
            "editor.tabs.showExtension" => bool_text(settings.editor.tabs.show_extension),
            "editor.tabs.showDirectoryForNonUnique" => bool_text(settings.editor.tabs.show_directory_for_non_unique),
            "editor.tabs.markModified" => bool_text(settings.editor.tabs.mark_modified),
            "editor.tabs.showFullPathOnHover" => bool_text(settings.editor.tabs.show_full_path_on_hover),
            "editor.tabs.showCloseButton" => bool_text(settings.editor.tabs.show_close_button),
            "editor.tabs.closeButtonPosition" => settings.editor.tabs.close_button_position.clone(),
            "editor.tabs.sortAlphabetically" => bool_text(settings.editor.tabs.sort_alphabetically),
            "editor.tabs.previewTab" => bool_text(settings.editor.tabs.preview_tab),
            "editor.tabs.openAtEnd" => bool_text(settings.editor.tabs.open_at_end),
            "editor.tabs.tabLimit" => settings.editor.tabs.tab_limit.to_string(),
            "editor.tabs.closingPolicy" => settings.editor.tabs.closing_policy.clone(),
            "editor.tabs.activateOnClose" => settings.editor.tabs.activate_on_close.clone(),
            "editor.inlineCompletion.enabled" => bool_text(settings.editor.inline_completion.enabled),
            "editor.inlineCompletion.onlyOnPause" => bool_text(settings.editor.inline_completion.only_on_pause),
            "editor.inlineCompletion.pauseMs" => settings.editor.inline_completion.pause_ms.to_string(),
            "editor.smartKeys.smartHome" => bool_text(settings.editor.smart_keys.smart_home),
            "editor.smartKeys.pairBrackets" => bool_text(settings.editor.smart_keys.pair_brackets),
            "editor.smartKeys.pairQuotes" => bool_text(settings.editor.smart_keys.pair_quotes),
            "editor.smartKeys.camelHumps" => bool_text(settings.editor.smart_keys.camel_humps),
            "editor.smartKeys.surroundSelection" => bool_text(settings.editor.smart_keys.surround_selection),
            "editor.smartKeys.tabOutOfPair" => bool_text(settings.editor.smart_keys.tab_out_of_pair),
            "editor.smartKeys.semicolonAtStatementEnd" => {
                bool_text(settings.editor.smart_keys.semicolon_at_statement_end)
            }
            "editor.smartKeys.simultaneousTagEditing" => bool_text(settings.editor.smart_keys.simultaneous_tag_editing),
            "editor.smartKeys.copyLineWhenNoSelection" => {
                bool_text(settings.editor.smart_keys.copy_line_when_no_selection)
            }
            "editor.smartKeys.selectCopiedLine" => bool_text(settings.editor.smart_keys.select_copied_line),
            "editor.smartKeys.linePasteMode" => settings.editor.smart_keys.line_paste_mode.clone(),
            "editor.smartKeys.smartIndent" => bool_text(settings.editor.smart_keys.smart_indent),
            "editor.smartKeys.insertDocStub" => bool_text(settings.editor.smart_keys.insert_doc_stub),
            "editor.smartKeys.backspaceUnindent" => settings.editor.smart_keys.backspace_unindent.clone(),
            "editor.smartKeys.reformatOnPaste" => settings.editor.smart_keys.reformat_on_paste.clone(),
            "editor.smartKeys.escapeOnPaste" => bool_text(settings.editor.smart_keys.escape_on_paste),
            "editor.smartKeys.cycleCase.snake" => bool_text(settings.editor.smart_keys.cycle_case.snake),
            "editor.smartKeys.cycleCase.screaming" => bool_text(settings.editor.smart_keys.cycle_case.screaming),
            "editor.smartKeys.cycleCase.kebab" => bool_text(settings.editor.smart_keys.cycle_case.kebab),
            "editor.smartKeys.cycleCase.camel" => bool_text(settings.editor.smart_keys.cycle_case.camel),
            "editor.smartKeys.cycleCase.pascal" => bool_text(settings.editor.smart_keys.cycle_case.pascal),
            "editor.codeEditing.highlightUsages" => bool_text(settings.editor.code_editing.highlight_usages),
            "editor.codeEditing.highlightBraces" => bool_text(settings.editor.code_editing.highlight_braces),
            "editor.codeEditing.highlightSelection" => bool_text(settings.editor.code_editing.highlight_selection),
            "editor.codeEditing.quickDocOnHover" => bool_text(settings.editor.code_editing.quick_doc_on_hover),
            "editor.codeEditing.quickDocDelay" => settings.editor.code_editing.quick_doc_delay.to_string(),
            "editor.codeEditing.nextErrorErrorsOnly" => bool_text(settings.editor.code_editing.next_error_errors_only),
            "editor.codeEditing.showDiagnosticSourceOnHover" => {
                bool_text(settings.editor.code_editing.show_diagnostic_source_on_hover)
            }
            "editor.inlay.codeVision" => bool_text(settings.editor.inlay.code_vision),
            "editor.inlay.codeVisionUsages" => bool_text(settings.editor.inlay.code_vision_usages),
            "editor.inlay.codeVisionUsagesPosition" => match settings.editor.inlay.code_vision_usages_position {
                ide_core::editor_settings::CodeVisionPosition::Top => "top".into(),
                ide_core::editor_settings::CodeVisionPosition::Right => "right".into(),
            },
            "editor.inlay.codeVisionNoUsages" => bool_text(settings.editor.inlay.code_vision_no_usages),
            "editor.inlay.codeVisionInheritors" => bool_text(settings.editor.inlay.code_vision_inheritors),
            "editor.inlay.codeVisionAuthor" => bool_text(settings.editor.inlay.code_vision_author),
            "editor.inlay.codeVisionAuthorPosition" => match settings.editor.inlay.code_vision_author_position {
                ide_core::editor_settings::CodeVisionPosition::Top => "top".into(),
                ide_core::editor_settings::CodeVisionPosition::Right => "right".into(),
            },
            "editor.inlay.types" => bool_text(settings.editor.inlay.types),
            "editor.inlay.jsTsTypes" => bool_text(settings.editor.inlay.js_ts_types),
            "editor.inlay.parameters" => bool_text(settings.editor.inlay.parameters),
            "editor.inlay.closingLabels" => bool_text(settings.editor.inlay.closing_labels),
            "editor.inlay.other" => bool_text(settings.editor.inlay.other),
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
            "vcs.commit.commitAllWhenNothingStaged" => bool_text(settings.vcs.commit.commit_all_when_nothing_staged),
            "vcs.commit.analyzeCode" => bool_text(settings.vcs.commit.analyze_code),
            "vcs.commit.checkTodo" => bool_text(settings.vcs.commit.check_todo),
            "vcs.commit.cleanup" => bool_text(settings.vcs.commit.cleanup),
            "vcs.commit.fixOnCommit" => bool_text(settings.vcs.commit.fix_on_commit),
            "vcs.commit.reformat" => bool_text(settings.vcs.commit.reformat),
            "vcs.commit.optimizeImports" => bool_text(settings.vcs.commit.optimize_imports),
            "vcs.commit.postponeSlowChecks" => bool_text(settings.vcs.commit.postpone_slow_checks),
            "vcs.commit.limitSubject" => bool_text(settings.vcs.commit.limit_subject),
            "vcs.commit.subjectLimit" => settings.vcs.commit.subject_limit.to_string(),
            "vcs.commit.limitBody" => bool_text(settings.vcs.commit.limit_body),
            "vcs.commit.bodyLimit" => settings.vcs.commit.body_limit.to_string(),
            "vcs.commit.showRightMargin" => bool_text(settings.vcs.commit.show_right_margin),
            "vcs.commit.wrapAtMargin" => bool_text(settings.vcs.commit.wrap_at_margin),
            "vcs.commit.agent" => settings.vcs.commit.agent.clone(),
            "vcs.commit.agentModel" => settings.vcs.commit.agent_model.clone(),
            "vcs.commit.agentEffort" => settings.vcs.commit.agent_effort.clone(),
            "vcs.commit.agentInstructions" => settings.vcs.commit.agent_instructions.clone(),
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
            "agents.networkRetryWindow" => {
                AGENT_NETWORK_RETRY_WINDOWS[settings.agents.network_retry_window as usize].to_string()
            }
            "agents.resumeInterrupted" => {
                AGENT_RESUME_INTERRUPTED[settings.agents.resume_interrupted as usize].to_string()
            }
            "agents.confirmTerminateOnClose" => bool_text(settings.agents.confirm_terminate_on_close),
            "agents.sendWith" => AGENT_SEND_KEYS[settings.agents.send_with as usize].to_string(),
            "agents.whileRunning" => AGENT_WHILE_RUNNING[settings.agents.while_running as usize].to_string(),
            "agents.toolCalls" => AGENT_TOOL_CALLS[settings.agents.tool_calls as usize].to_string(),
            "agents.thinking" => AGENT_THINKING[settings.agents.thinking as usize].to_string(),
            "agents.expandToolOutput" => bool_text(settings.agents.expand_tool_output),
            "agents.smoothText" => bool_text(settings.agents.smooth_text),
            "agents.fitWindowWidth" => bool_text(settings.agents.fit_window_width),
            "agents.showContextUsage" => bool_text(settings.agents.show_context_usage),
            "agents.showUsageLimits" => bool_text(settings.agents.show_usage_limits),
            "agents.showCost" => bool_text(settings.agents.show_cost),
            "agents.chatUseUiFont" => bool_text(settings.agents.chat_use_ui_font),
            "agents.chatFontFamily" => settings.agents.chat_font_family.clone(),
            "agents.chatFontFallback" => settings.agents.chat_font_fallback.clone(),
            "agents.chatFontSize" => settings.agents.chat_font_size.to_string(),
            "agents.codeUseDefaultFont" => bool_text(settings.agents.code_use_default_font),
            "agents.codeFontFamily" => settings.agents.code_font_family.clone(),
            "agents.codeFontFallback" => settings.agents.code_font_fallback.clone(),
            "agents.codeFontSize" => settings.agents.code_font_size.to_string(),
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
            "languages.java.gradle.userHome" => settings.languages.java.gradle.user_home.clone(),
            "languages.java.gradle.runUsing" => match settings.languages.java.gradle.run_using {
                ide_core::settings::GradleRunUsing::Gradle => "gradle".into(),
                ide_core::settings::GradleRunUsing::Ide => "ide".into(),
            },
            "languages.java.gradle.distribution" => match settings.languages.java.gradle.distribution {
                ide_core::settings::GradleDistribution::Wrapper => "wrapper".into(),
                ide_core::settings::GradleDistribution::Local => "local".into(),
            },
            "languages.java.gradle.home" => settings.languages.java.gradle.home.clone(),
            "languages.java.gradle.jvm" => settings.languages.java.gradle.jvm.clone(),
            "languages.java.maven.updateSnapshots" => bool_text(settings.languages.java.maven.update_snapshots),
            "languages.java.maven.threads" => settings.languages.java.maven.threads.clone(),
            "languages.java.maven.home" => settings.languages.java.maven.home.clone(),
            "languages.java.maven.userSettings" => settings.languages.java.maven.user_settings.clone(),
            "languages.java.maven.localRepository" => settings.languages.java.maven.local_repository.clone(),
            "languages.java.maven.toolchains" => settings.languages.java.maven.toolchains.clone(),
            "languages.java.maven.downloadSources" => bool_text(settings.languages.java.maven.download_sources),
            "languages.java.maven.delegateBuild" => bool_text(settings.languages.java.maven.delegate_build),
            "languages.java.maven.runTestsUsing" => match settings.languages.java.maven.run_tests_using {
                ide_core::settings::MavenRunTestsUsing::Ide => "ide".into(),
                ide_core::settings::MavenRunTestsUsing::Maven => "maven".into(),
            },
            "languages.java.maven.runnerJre" => settings.languages.java.maven.runner_jre.clone(),
            "languages.java.maven.activeProfiles" => settings.languages.java.maven.active_profiles.clone(),
            "languages.java.maven.daemon" => bool_text(settings.languages.java.maven.daemon),
            "languages.java.maven.mvndHome" => settings.languages.java.maven.mvnd_home.clone(),
            "actionsOnSave.optimizeImports" => bool_text(settings.actions_on_save.optimize_imports),
            "actionsOnSave.rearrange" => bool_text(settings.actions_on_save.rearrange),
            "actionsOnSave.cleanup" => bool_text(settings.actions_on_save.cleanup),
            "externalDiff.enabled" => bool_text(settings.external_diff.enabled),
            "externalDiff.path" => settings.external_diff.path.clone(),
            "externalDiff.parameters" => settings.external_diff.parameters.clone(),
            "toolDownloads.githubMirror" => settings.tool_downloads.github_mirror.clone(),
            "toolDownloads.configuredRegistriesOnly" => bool_text(settings.tool_downloads.configured_registries_only),
            "remoteDevelopment.idleTimeoutMinutes" => settings.remote_development.idle_timeout_minutes.to_string(),
            "general.closeRemoteWindow" => settings.general.close_remote_window.clone(),
            "editor.encodings.global" => settings.editor.encodings.global.clone(),
            "editor.encodings.project" => settings.editor.encodings.project.clone(),
            "editor.encodings.properties" => settings.editor.encodings.properties.clone(),
            "editor.encodings.nativeToAscii" => bool_text(settings.editor.encodings.native_to_ascii),
            "editor.encodings.utf8Bom" => settings.editor.encodings.utf8_bom.clone(),
            "languages.typescript.version" => settings.languages.typescript.version.clone(),
            "languages.typescript.tsserverMaxMemory" => settings.languages.typescript.tsserver_max_memory.to_string(),
            "languages.typescript.tsserverLog" => match settings.languages.typescript.tsserver_log {
                ide_core::settings::TsServerLog::Off => "off".into(),
                ide_core::settings::TsServerLog::Terse => "terse".into(),
                ide_core::settings::TsServerLog::Normal => "normal".into(),
                ide_core::settings::TsServerLog::RequestTime => "requestTime".into(),
                ide_core::settings::TsServerLog::Verbose => "verbose".into(),
            },
            "languages.rust.toolchain" => settings.languages.rust.toolchain.clone(),
            "languages.rust.stdlib" => settings.languages.rust.stdlib.clone(),
            "languages.rust.checkOnSave" => bool_text(settings.languages.rust.check_on_save),
            "languages.rust.checkOnTheFly" => bool_text(settings.languages.rust.check_on_the_fly),
            "languages.rust.checkCommand" => settings.languages.rust.check_command.clone(),
            "languages.rust.rustfmtArgs" => settings.languages.rust.rustfmt_args.clone(),
            "languages.zig.zig" => settings.languages.zig.zig.clone(),
            "languages.swift.xcode" => settings.languages.swift.xcode.clone(),
            "languages.php.interpreter" => settings.languages.php.interpreter.clone(),
            "languages.php.languageLevel" => settings.languages.php.language_level.clone(),
            "languages.php.phpstanConfig" => settings.languages.php.phpstan_config.clone(),
            "languages.ruby.interpreter" => settings.languages.ruby.interpreter.clone(),
            "languages.flutter.sdk" => settings.languages.flutter.sdk.clone(),
            "languages.prettier.path" => settings.languages.prettier.path.clone(),
            "languages.prettier.prefer" => bool_text(settings.languages.prettier.prefer),
            "languages.prettier.runOnSave" => bool_text(settings.languages.prettier.run_on_save),
            "languages.oxfmt.path" => settings.languages.oxfmt.path.clone(),
            "languages.oxfmt.prefer" => bool_text(settings.languages.oxfmt.prefer),
            "languages.oxfmt.runOnSave" => bool_text(settings.languages.oxfmt.run_on_save),
            "languages.biome.path" => settings.languages.biome.path.clone(),
            "languages.biome.prefer" => bool_text(settings.languages.biome.prefer),
            "languages.biome.runOnSave" => bool_text(settings.languages.biome.run_on_save),
            "languages.dprint.path" => settings.languages.dprint.path.clone(),
            "languages.dprint.prefer" => bool_text(settings.languages.dprint.prefer),
            "languages.dprint.runOnSave" => bool_text(settings.languages.dprint.run_on_save),
            "languages.ruff.path" => settings.languages.ruff.path.clone(),
            "languages.ruff.configurationDirectory" => settings.languages.ruff.configuration_directory.clone(),
            "languages.ruff.prefer" => bool_text(settings.languages.ruff.prefer),
            "languages.ruff.runOnSave" => bool_text(settings.languages.ruff.run_on_save),
            "languages.ruff.fixOnSave" => bool_text(settings.languages.ruff.fix_on_save),
            "languages.black.path" => settings.languages.black.path.clone(),
            "languages.black.prefer" => bool_text(settings.languages.black.prefer),
            "languages.black.runOnSave" => bool_text(settings.languages.black.run_on_save),
            "languages.markdown.previewLayout" => match settings.languages.markdown.preview_layout {
                ide_core::settings::MarkdownPreviewLayout::SideBySide => "sideBySide".into(),
                ide_core::settings::MarkdownPreviewLayout::Stacked => "stacked".into(),
            },
            "languages.markdown.previewFontSize" => {
                settings.languages.markdown.preview_font_size.map(|size| size.to_string()).unwrap_or_default()
            }
            "languages.markdown.softLineBreaks" => match settings.languages.markdown.soft_line_breaks {
                ide_core::settings::MarkdownSoftLineBreaks::Standard => "standard".into(),
                ide_core::settings::MarkdownSoftLineBreaks::Break => "break".into(),
            },
            "languages.markdown.mdxExecution" => match settings.languages.markdown.mdx_execution {
                ide_core::settings::MdxExecutionPolicy::Ask => "ask".into(),
                ide_core::settings::MdxExecutionPolicy::Trusted => "trusted".into(),
                ide_core::settings::MdxExecutionPolicy::Off => "off".into(),
            },
            "languages.markdown.runCommands" => bool_text(settings.languages.markdown.run_commands),
            "languages.markdown.commandDirectory" => settings
                .languages
                .markdown
                .command_directory
                .map(|dir| match dir {
                    ide_core::settings::MarkdownCommandDirectory::Project => "project".to_string(),
                    ide_core::settings::MarkdownCommandDirectory::File => "file".to_string(),
                })
                .unwrap_or_default(),
            "editor.docstringFormat" => settings.editor.docstring_format.clone(),
            "editor.codeStyle.lineSeparator" => settings.editor.code_style.line_separator.clone(),
            "editor.codeStyle.hardWrapAt" => settings.editor.code_style.hard_wrap_at.to_string(),
            "editor.codeStyle.visualGuides" => {
                settings.editor.code_style.visual_guides.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ")
            }
            "editor.codeStyle.detectIndents" => bool_text(settings.editor.code_style.detect_indents),
            "editor.codeStyle.editorconfig" => bool_text(settings.editor.code_style.editorconfig),
            "editor.codeStyle.doNotFormat" => settings.editor.code_style.do_not_format.join(", "),
            "editor.codeStyle.formatterTagsEnabled" => bool_text(settings.editor.code_style.formatter_tags_enabled),
            "editor.codeStyle.formatterOffTag" => settings.editor.code_style.formatter_off_tag.clone(),
            "editor.codeStyle.formatterOnTag" => settings.editor.code_style.formatter_on_tag.clone(),
            "editor.codeStyle.formatterTagsRegexp" => bool_text(settings.editor.code_style.formatter_tags_regexp),
            key if code_style_language_field(key).is_some() => {
                let (language, field) = code_style_language_field(key).expect("matched above");
                let own = settings.editor.code_style.languages.get(language);
                let base_tab = settings.editor.tab_size;
                let base_use_tab = !settings.editor.insert_spaces;
                let value = own.map(|own| match field {
                    "useTab" => own.use_tab.map(bool_text),
                    "tabSize" => own.tab_size.map(|v| v.to_string()),
                    "indent" => own.indent.or(own.tab_size).map(|v| v.to_string()),
                    "hardWrapAt" => own.hard_wrap_at.map(|v| v.to_string()),
                    "lineCommentAtFirstColumn" => own.line_comment_at_first_column.map(bool_text),
                    "lineCommentAddSpace" => own.line_comment_add_space.map(bool_text),
                    _ => None,
                });
                let (default_at_first_column, default_add_space) = line_comment_defaults(language);
                value.flatten().unwrap_or_else(|| match field {
                    "useTab" => bool_text(base_use_tab),
                    "tabSize" => base_tab.to_string(),
                    "indent" => base_tab.to_string(),
                    "hardWrapAt" => settings.editor.code_style.hard_wrap_at.to_string(),
                    "lineCommentAtFirstColumn" => bool_text(default_at_first_column),
                    "lineCommentAddSpace" => bool_text(default_add_space),
                    _ => String::new(),
                })
            }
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

/// The `appearance.backgroundImage.fill` choices (behavior.tsx:472
/// FILL_OPTIONS).
pub const BACKGROUND_IMAGE_FILLS: &[&str] = &["scale", "plain", "tile"];

/// The `appearance.backgroundImage.anchor` choices (behavior.tsx:478
/// ANCHOR_OPTIONS).
pub const BACKGROUND_IMAGE_ANCHORS: &[&str] =
    &["center", "top-left", "top", "top-right", "left", "right", "bottom-left", "bottom", "bottom-right"];

/// The antialiasing modes both selects offer (behavior.tsx:445 AA_OPTIONS).
pub const ANTIALIASING_MODES: &[&str] = &["subpixel", "greyscale", "none"];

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
        // behavior.tsx:192 FileIconThemeRow: the built-in icons when empty.
        SettingsRow {
            key: "appearance.fileIconTheme",
            label: "File icon theme",
            hint: "plugin icon theme id; empty = the built-in icons",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        // behavior.tsx:492 BackgroundImageRows: the path, opacity, fill and
        // anchor rows of the one appearance.backgroundImage object.
        SettingsRow {
            key: "appearance.backgroundImage.path",
            label: "Image",
            hint: "image file shown behind the IDE; empty = none",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.backgroundImage.opacity",
            label: "Opacity",
            hint: "percent of the image, 0-100",
            kind: RowKind::Number(0.0, 100.0),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.backgroundImage.fill",
            label: "Fill",
            hint: "scale covers the window, plain keeps the size, tile repeats",
            kind: RowKind::Enum(BACKGROUND_IMAGE_FILLS),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.backgroundImage.anchor",
            label: "Anchor",
            hint: "where the image sits when it does not fill the window",
            kind: RowKind::Enum(BACKGROUND_IMAGE_ANCHORS),
            scope: SettingsScope::Global,
        },
        // behavior.tsx:1067-1069 the Antialiasing section's two selects
        // (appearance.ideAntialiasing / appearance.editorAntialiasing).
        SettingsRow {
            key: "appearance.ideAntialiasing",
            label: "IDE",
            hint: "text smoothing of the interface; subpixel is ClearType on Windows",
            kind: RowKind::Enum(ANTIALIASING_MODES),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.editorAntialiasing",
            label: "Editor",
            hint: "text smoothing of editor text; subpixel is ClearType on Windows",
            kind: RowKind::Enum(ANTIALIASING_MODES),
            scope: SettingsScope::Global,
        },
    ]
}

/// The sizes `appearance.presentationAssistant.size` holds (behavior.tsx:451
/// PRESENTATION_SIZE_OPTIONS).
pub const PRESENTATION_SIZES: &[&str] = &["small", "medium", "large"];

/// The positions `appearance.presentationAssistant.position` holds
/// (behavior.tsx:457 PRESENTATION_POSITION_OPTIONS).
pub const PRESENTATION_POSITIONS: &[&str] = &["top-left", "top", "top-right", "bottom-left", "bottom", "bottom-right"];

/// The Presentation Assistant page rows (behavior.tsx:1092's
/// `appearance.presentationAssistant` page). The backend reads them back in
/// the Settings struct; the popup renderer consumes them next.
pub fn presentation_assistant_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "appearance.presentationAssistant.enabled",
            label: "Show action names and shortcuts",
            hint: "each action you run shows its name and shortcut in a popup, for screencasts and demos",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.presentationAssistant.size",
            label: "Popup size",
            hint: "small, medium or large",
            kind: RowKind::Enum(PRESENTATION_SIZES),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.presentationAssistant.durationSeconds",
            label: "Duration",
            hint: "how long each popup stays, in seconds",
            kind: RowKind::Number(1.0, 30.0),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.presentationAssistant.position",
            label: "Popup position",
            hint: "where in the window the popup shows",
            kind: RowKind::Enum(PRESENTATION_POSITIONS),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "appearance.presentationAssistant.alternateKeymap",
            label: "Also show the other platform's shortcut",
            hint: "macOS shortcuts on Windows and Linux, Windows/Linux shortcuts on macOS",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
    ]
}

/// The modes `proxy.mode` holds (httpProxy.tsx:22 MODES).
pub const PROXY_MODES: &[&str] = &["none", "auto", "manual"];
/// The kinds `proxy.kind` holds (httpProxy.tsx:32 KINDS).
pub const PROXY_KINDS: &[&str] = &["http", "socks"];

/// The Settings Sync page rows (settingsSync.tsx:36 SETTINGS_SYNC_PAGE's
/// row-shaped options; the Sync Now row and the local-changes indicator
/// are the page entity's).
pub fn settings_sync_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "settingsSync.repository",
            label: "Repository URL",
            hint: "a Git repository only you can read and write; empty = sync off",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "settingsSync.auto",
            label: "Sync automatically",
            hint: "on startup and 30 seconds after the settings change",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "settingsSync.appearance",
            label: "Appearance and themes",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "settingsSync.editor",
            label: "Editor",
            hint: "fonts, color schemes, code style, inspections and spelling",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "settingsSync.keymaps",
            label: "Keymaps",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "settingsSync.templates",
            label: "Live, file and postfix templates",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "settingsSync.macros",
            label: "Macros",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "settingsSync.ui",
            label: "Tool window layouts and view options",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "settingsSync.plugins",
            label: "Plugins",
            hint: "plugins installed on your other computers are offered here; nothing is installed without asking",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "settingsSync.other",
            label: "Other settings",
            hint: "never synced: passwords and tokens, environment variables, arguments, paths, proxy, SSH, deployment, run targets",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
    ]
}

/// The modes `notifications.terminalCompletion` holds (behavior.tsx:1311).
pub const NOTIFICATION_TERMINAL_COMPLETIONS: &[&str] = &["off", "longRunning", "all"];

/// The Notifications page's row-shaped options (behavior.tsx:1272's
/// `notifications` page). The per-group popup/log section is the page
/// entity's, the settings surface's first dynamic section.
pub fn notifications_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "notifications.balloons",
            label: "Display balloon notifications",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "notifications.sound",
            label: "Play sound",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "notifications.systemNotifications",
            label: "Enable system notifications",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "notifications.terminalCompletion",
            label: "Notify when a terminal command finishes",
            hint: "only while the tab cannot be seen; a non-zero exit always reports its code",
            kind: RowKind::Enum(NOTIFICATION_TERMINAL_COMPLETIONS),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "notifications.terminalThresholdSeconds",
            label: "Minimum run time of a long-running command",
            hint: "seconds a command must run before its completion notifies",
            kind: RowKind::Number(1.0, 86_400.0),
            scope: SettingsScope::Global,
        },
    ]
}

/// The Python › Dependencies page rows (languages.tsx:68's
/// `python.interpreter`, the row-shaped slice of PythonInterpreterPage).
pub fn python_dependencies_rows() -> Vec<SettingsRow> {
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

/// The Editor › Font page rows (font.tsx:209-224 FONT_SECTIONS, order
/// preserved). The TS's FontPicker lists installed fonts and the page has
/// an editable preview pane; this port's row kit has neither, so family
/// is a free-text row (a font name the backend stores verbatim) and the
/// preview is left out (gap: no font enumeration op behind the shell).
pub fn editor_font_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.fontFamily",
            label: "Font",
            hint: "editor font family",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.onlyMonospacedFonts",
            label: "Show only monospaced fonts",
            hint: "font pickers list only monospaced fonts",
            kind: RowKind::Boolean,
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
            label: "Line height",
            hint: "line height in px",
            kind: RowKind::Number(8.0, 64.0),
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
            key: "editor.fontWeight",
            label: "Main font weight",
            hint: "CSS weight 100-900",
            kind: RowKind::Number(100.0, 900.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.boldFontWeight",
            label: "Bold font weight",
            hint: "Used wherever the color scheme shows text in bold",
            kind: RowKind::Number(100.0, 900.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.fallbackFont",
            label: "Fallback font",
            hint: "For symbols not supported by the main font",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
    ]
}

/// The System Settings › Language and Region page rows
/// (behavior.tsx:1238-1254): the one `appearance.locale` select moved
/// off the Behavior page onto its own page, as the TS layout has it.
pub fn language_region_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "appearance.locale",
        label: "Language",
        hint: "Language of menus and dialogs; untranslated text stays in English.",
        kind: RowKind::Enum(LOCALES),
        scope: SettingsScope::Global,
    }]
}

/// The System Settings › Date Formats page rows (behavior.tsx:1257-1272
/// + DateFormatRows 840-885): the four `general.dateFormat` fields the
/// Behavior page previously left out. The TS rows disable the pattern and
/// 24-hour rows while the override is off and show a live preview; this
/// row kit has no inter-row gating or preview (gap), the rows always edit.
pub fn date_formats_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "general.dateFormat.overrideSystem",
            label: "Override system date and time format",
            hint: "use the pattern and 24-hour choice below instead of the system locale's format",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.dateFormat.pattern",
            label: "Date format",
            hint: "Placeholders: yyyy, yy, MMMM, MMM, MM, M, dd, d",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.dateFormat.use24Hour",
            label: "Use 24-hour time format",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.dateFormat.pretty",
            label: "Use pretty formatting",
            hint: "Show \"Today\", \"Yesterday\" and \"N min ago\" for recent dates",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
    ]
}

/// The Editor page rows, Project scope where the React page uses it.
/// Font rows live on the Font page (font.tsx:257) since BL34.
pub fn editor_rows() -> Vec<SettingsRow> {
    vec![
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

/// The general.tsx:109 Editor › General page rows (EditorGeneralSettings,
/// editor_settings.rs:12). `editor.formatOnSave` and `editor.softWrap` ride
/// this page (general.tsx:248/198); the whole editor group is Project scope
/// like the TS page's projectScope, except the Global-only `editor.stickyScroll`.
/// `files.trimTrailingWhitespace`/`files.ensureFinalNewline` are files keys
/// that live on the TS page but belong to the Files settings group here.
pub fn editor_general_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.general.markdownImageFolder",
            label: "Image folder",
            hint: "Relative to the Markdown file.",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.markdownImageNamePattern",
            label: "Image name pattern",
            hint: "For clipboard images: {timestamp} becomes YYYYMMDD-HHmmss. Source file names are preserved.",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.wheelZoom",
            label: "Change font size with Ctrl/Command+Mouse Wheel",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.wheelZoomScope",
            label: "Wheel zoom scope",
            hint: "the active editor or all editors",
            kind: RowKind::Enum(WHEEL_ZOOM_SCOPES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.dragAndDrop",
            label: "Enable drag-and-drop functionality in editor",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.softWrap",
            label: "Soft-wrap files",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.softWrapFiles",
            label: "File patterns",
            hint: "Use ; to separate patterns. * matches every file.",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.softWrapIndent",
            label: "Use original line's indent for wrapped parts",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.scrollPastEnd",
            label: "Show virtual space at file bottom",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.caretScroll",
            label: "When caret is moved",
            hint: "center the caret line or minimize scrolling",
            kind: RowKind::Enum(CARET_SCROLLS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.highlightModifiedLines",
            label: "Highlight modified lines in the gutter",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.highlightModifiedLinesInScrollbar",
            label: "Highlight modified lines in error stripe on the scrollbar",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.maxCodeInsightFileSizeMb",
            label: "Maximum file size for code insight",
            hint: "Reopen files to apply the new limit.",
            kind: RowKind::Number(1.0, 50.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.stripTrailingScope",
            label: "Remove trailing spaces on",
            hint: "",
            kind: RowKind::Enum(STRIP_TRAILING_SCOPES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.keepTrailingOnCaretLine",
            label: "Keep trailing spaces on caret line",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.general.removeTrailingBlankLines",
            label: "Remove trailing blank lines at the end of saved files",
            hint: "",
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
    ]
}

/// general.tsx:224's `active`/`all` options of `editor.general.wheelZoomScope`.
pub const WHEEL_ZOOM_SCOPES: &[&str] = &["active", "all"];

/// general.tsx:191's `center`/`minimize` options of `editor.general.caretScroll`.
pub const CARET_SCROLLS: &[&str] = &["center", "minimize"];

/// general.tsx:215's `modified`/`all` options of `editor.general.stripTrailingScope`.
pub const STRIP_TRAILING_SCOPES: &[&str] = &["modified", "all"];

/// The general.tsx:262 Editor › General › Auto Import page rows
/// (AutoImportSettings, editor_settings.rs:189).
pub fn editor_auto_import_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.autoImport.importsOnPaste",
            label: "Insert imports on paste",
            hint: "",
            kind: RowKind::Enum(IMPORTS_ON_PASTE),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.autoImport.addUnambiguous",
            label: "Add unambiguous imports on the fly",
            hint: "Applies the import quick fix of an unresolved reference when the language server offers exactly one.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.autoImport.optimizeOnTheFly",
            label: "Optimize imports on the fly",
            hint: "Runs Optimize Imports when the file has no errors, unless it would change the caret line.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// The general.tsx:277 `always`/`ask`/`never` options of `importsOnPaste`
/// (ImportsOnPaste, editor_settings.rs:197).
pub const IMPORTS_ON_PASTE: &[&str] = &["always", "ask", "never"];

/// The general.tsx:297 Editor › General › Appearance page rows
/// (EditorAppearanceSettings, editor_settings.rs:67).
pub fn editor_appearance_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.appearance.caretBlinking",
            label: "Caret blinking",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.caretBlinkPeriod",
            label: "Caret blinking period",
            hint: "blink period in ms",
            kind: RowKind::Number(100.0, 2000.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.smoothCaretBlinking",
            label: "Use smooth caret blinking",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.blockCaret",
            label: "Use block caret",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.smoothCaretMovement",
            label: "Use smooth caret movement",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.caretMovementStyle",
            label: "Caret movement style",
            hint: "",
            kind: RowKind::Enum(CARET_MOVEMENT_STYLES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.hardWrapGuides",
            label: "Show hard wrap and visual guides (configured in Code Style options)",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.lineNumbers",
            label: "Show line numbers",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.lineNumberMode",
            label: "Line number mode",
            hint: "",
            kind: RowKind::Enum(LINE_NUMBER_MODES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.methodSeparators",
            label: "Show method separators",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.indentGuides",
            label: "Show indent guides",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.rainbowIndentGuides",
            label: "Rainbow indent guides",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.rainbowIndentGuidesFill",
            label: "Fill indent levels",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.showWhitespace",
            label: "Show whitespaces",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.whitespaceLeading",
            label: "Leading",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.whitespaceInner",
            label: "Inner",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.whitespaceTrailing",
            label: "Trailing",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.renderDocComments",
            label: "Render documentation comments",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.distractionFreeWidth",
            label: "Distraction free mode text width",
            hint: "width of the centred column, in characters",
            kind: RowKind::Number(20.0, 500.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.appearance.intentionBulb",
            label: "Show intention bulb",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// general.tsx:323's `snappy`/`gliding` options of `caretMovementStyle`.
pub const CARET_MOVEMENT_STYLES: &[&str] = &["snappy", "gliding"];

/// general.tsx:343's `absolute`/`relative`/`hybrid` options of `lineNumberMode`.
pub const LINE_NUMBER_MODES: &[&str] = &["absolute", "relative", "hybrid"];

/// The general.tsx:402 Editor › General › Breadcrumbs page rows
/// (BreadcrumbsSettings, editor_settings.rs:131).
pub fn editor_breadcrumbs_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.breadcrumbs.show",
            label: "Show breadcrumbs",
            hint: "The project path is always shown in the status bar navigation bar.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.breadcrumbs.placement",
            label: "Breadcrumbs placement",
            hint: "",
            kind: RowKind::Enum(BREADCRUMB_PLACEMENTS),
            scope: SettingsScope::Project,
        },
    ]
}

/// general.tsx:417's `top`/`bottom` options of `breadcrumbs.placement`.
pub const BREADCRUMB_PLACEMENTS: &[&str] = &["top", "bottom"];

/// The general.tsx:472 Editor › General › Code Completion page rows
/// (CompletionSettings, editor_settings.rs:148).
pub fn editor_completion_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.completion.matchCase",
            label: "Match case",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.completion.caseSensitivity",
            label: "Case sensitivity",
            hint: "first letter only or all letters",
            kind: RowKind::Enum(COMPLETION_CASES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.completion.autoInsertSingle",
            label: "Automatically insert single suggestions",
            hint: "When Basic Completion (⌃Space) finds only one suggestion.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.completion.sortAlphabetically",
            label: "Sort suggestions alphabetically",
            hint: "Also toggled by Sort by name in the completion popup.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.completion.autoPopup",
            label: "Show suggestions as you type",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.completion.insertOnSpecialKeys",
            label: "Insert selected suggestion by pressing space, dot, or other context-dependent keys",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.completion.showDocumentation",
            label: "Show the documentation popup in",
            hint: "milliseconds",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.completion.documentationDelay",
            label: "Documentation popup delay",
            hint: "milliseconds",
            kind: RowKind::Number(0.0, 5000.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.completion.insertParentheses",
            label: "Insert parentheses automatically when applicable",
            hint: "Function and method suggestions get (); the caret goes inside unless there are no parameters.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.completion.parameterInfo",
            label: "Show the parameter info popup in",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.completion.parameterInfoDelay",
            label: "Parameter info popup delay",
            hint: "milliseconds",
            kind: RowKind::Number(0.0, 5000.0),
            scope: SettingsScope::Project,
        },
    ]
}

/// general.tsx:390's `first`/`all` options of `completion.caseSensitivity`.
pub const COMPLETION_CASES: &[&str] = &["first", "all"];

/// The general.tsx:538 Editor › General › Code Folding page rows
/// (FoldingSettings, editor_settings.rs:207).
pub fn editor_folding_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.folding.showOutline",
            label: "Show code folding outline",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.folding.showBottomArrows",
            label: "Show bottom arrows",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.folding.outlineVisibility",
            label: "Outline visibility",
            hint: "",
            kind: RowKind::Enum(FOLDING_OUTLINE_VISIBILITIES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.folding.fileHeader",
            label: "File header",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.folding.imports",
            label: "Imports",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.folding.docComments",
            label: "Documentation comments",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.folding.goShortBlocks",
            label: "Short Go error guards and case clauses",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// general.tsx:549's `hover`/`always` options of `folding.outlineVisibility`
/// (FoldingOutlineVisibility, editor_settings.rs:231).
pub const FOLDING_OUTLINE_VISIBILITIES: &[&str] = &["hover", "always"];

/// The general.tsx:573 Editor › General › Editor Tabs page rows
/// (EditorTabsSettings, editor_settings.rs:240).
pub fn editor_tabs_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.tabs.placement",
            label: "Tab placement",
            hint: "",
            kind: RowKind::Enum(TAB_PLACEMENTS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.multipleRows",
            label: "Multiple rows",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.oneRowOverflow",
            label: "When tabs do not fit in one row",
            hint: "scroll the tabs panel or squeeze the tabs",
            kind: RowKind::Enum(TAB_OVERFLOW_MODES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.pinnedSeparateRow",
            label: "Show pinned tabs in a separate row",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.showFileIcon",
            label: "Show file icon",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.showExtension",
            label: "Show file extension",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.showDirectoryForNonUnique",
            label: "Show directory for non-unique file names",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.markModified",
            label: "Mark modified (*)",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.showFullPathOnHover",
            label: "Show full path on mouse hover",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.showCloseButton",
            label: "Show close button",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.closeButtonPosition",
            label: "Close button position",
            hint: "",
            kind: RowKind::Enum(TAB_CLOSE_POSITIONS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.sortAlphabetically",
            label: "Sort tabs alphabetically",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.previewTab",
            label: "Enable preview tab",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.openAtEnd",
            label: "Open new tabs at the end",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.tabLimit",
            label: "Tab limit",
            hint: "",
            kind: RowKind::Number(1.0, 100.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.closingPolicy",
            label: "When the tab limit is reached",
            hint: "",
            kind: RowKind::Enum(TAB_CLOSING_POLICIES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabs.activateOnClose",
            label: "When the current tab is closed, activate",
            hint: "",
            kind: RowKind::Enum(TAB_ACTIVATE_ON_CLOSE),
            scope: SettingsScope::Project,
        },
    ]
}

/// general.tsx:585's `top`/`bottom`/`left`/`right`/`none` options of
/// `tabs.placement` (settings.rs:1483 documents them).
pub const TAB_PLACEMENTS: &[&str] = &["top", "bottom", "left", "right", "none"];

/// general.tsx:628's `scroll`/`squeeze` options of `oneRowOverflow`.
pub const TAB_OVERFLOW_MODES: &[&str] = &["scroll", "squeeze"];

/// general.tsx:670's `right`/`left` options of `closeButtonPosition` (settings.rs:1496).
pub const TAB_CLOSE_POSITIONS: &[&str] = &["right", "left"];

/// general.tsx:646's `unchanged`/`lru` options of `closingPolicy`.
pub const TAB_CLOSING_POLICIES: &[&str] = &["unchanged", "lru"];

/// general.tsx:654's `left`/`right`/`mru` options of `activateOnClose`.
pub const TAB_ACTIVATE_ON_CLOSE: &[&str] = &["left", "right", "mru"];

/// The general.tsx:760 Editor › General › Gutter Icons page rows
/// (settings.rs:1615-1616: `showGutterIcons` and the `gutterIconsDisabled`
/// groups). The per-group list (run, bookmarks, inheritors, supers, colors;
/// general.tsx:734-747) is a vec of ids this row model cannot edit.
pub fn editor_gutter_icons_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "editor.showGutterIcons",
        label: "Show gutter icons",
        hint: "",
        kind: RowKind::Boolean,
        scope: SettingsScope::Project,
    }]
}

/// The general.tsx:955 Editor › General › Inline Completion page rows
/// (InlineCompletionSettings, editor_settings.rs:466).
pub fn editor_inline_completion_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.inlineCompletion.enabled",
            label: "Enable inline completion",
            hint: "Gray suggestions at the caret from language servers that support inline completion. Tab accepts a suggestion, Escape dismisses it.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlineCompletion.onlyOnPause",
            label: "Show only when typing pauses for",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlineCompletion.pauseMs",
            label: "Typing pause",
            hint: "milliseconds",
            kind: RowKind::Number(0.0, 3000.0),
            scope: SettingsScope::Project,
        },
    ]
}

/// The general.tsx:810 Editor › General › Rich-Text Copy page row
/// (EditorGeneralSettings.rich_text_copy, editor_settings.rs:35).
pub fn editor_rich_text_copy_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "editor.general.richTextCopy",
        label: "Copy as rich text by default",
        hint: "Copied code keeps the editor's syntax colors and font when pasted into documents and mail.",
        kind: RowKind::Boolean,
        scope: SettingsScope::Project,
    }]
}

/// The general.tsx:828 Editor › General › Smart Keys page rows
/// (SmartKeysSettings, editor_settings.rs:293).
pub fn editor_smart_keys_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.smartKeys.smartHome",
            label: "Home moves caret to first non-whitespace character",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.pairBrackets",
            label: "Insert paired brackets (), [], {}",
            hint: "Also pairs <> for generics where the syntax says a type starts.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.pairQuotes",
            label: "Insert pair quote",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.camelHumps",
            label: "Use \"CamelHumps\" words",
            hint: "⌥← / ⌥→ and ⌥⌫ stop at humps of camelCase names.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.surroundSelection",
            label: "Surround selection on typing quote or brace",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.tabOutOfPair",
            label: "Jump outside closing bracket/quote with Tab",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.semicolonAtStatementEnd",
            label: "Move ';' typed before ')' to the end of the statement",
            hint: "In foo(bar|), typing ; gives foo(bar);|. Only when nothing but ) follows the caret; not in for headers, strings or comments.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.simultaneousTagEditing",
            label: "Simultaneous <tag></tag> editing",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.copyLineWhenNoSelection",
            label: "Copy or cut the current line with no selection",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.selectCopiedLine",
            label: "Select the copied line after invoking Copy with no selection",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.linePasteMode",
            label: "When pasting a line copied with no selection",
            hint: "",
            kind: RowKind::Enum(LINE_PASTE_MODES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.smartIndent",
            label: "Smart indent",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.insertDocStub",
            label: "Insert documentation comment stub",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.backspaceUnindent",
            label: "Unindent on Backspace",
            hint: "",
            kind: RowKind::Enum(BACKSPACE_UNINDENTS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.reformatOnPaste",
            label: "Reformat on paste",
            hint: "",
            kind: RowKind::Enum(REFORMAT_ON_PASTES),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.escapeOnPaste",
            label: "Escape text on paste in string literals",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.cycleCase.snake",
            label: "snake_case",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.cycleCase.screaming",
            label: "SCREAMING_SNAKE_CASE",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.cycleCase.kebab",
            label: "kebab-case",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.cycleCase.camel",
            label: "camelCase",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.smartKeys.cycleCase.pascal",
            label: "PascalCase",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// general.tsx:918's `above`/`caret`/`trim` options of `linePasteMode`.
pub const LINE_PASTE_MODES: &[&str] = &["above", "caret", "trim"];

/// general.tsx:930's `autoindent`/`nearest`/`none` options of `backspaceUnindent`.
pub const BACKSPACE_UNINDENTS: &[&str] = &["autoindent", "nearest", "none"];

/// general.tsx:942's `none`/`indentBlock`/`indentEachLine` options of
/// `reformatOnPaste`.
pub const REFORMAT_ON_PASTES: &[&str] = &["none", "indentBlock", "indentEachLine"];

/// The general.tsx:989 Editor › General › Sticky Lines page rows
/// (settings.rs:1598 `stickyScroll` + code_editing.sticky_lines_max).
pub fn editor_sticky_lines_rows() -> Vec<SettingsRow> {
    vec![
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
    ]
}

/// The general.tsx:1011 Editor › Code Editing page rows
/// (CodeEditingSettings, editor_settings.rs:373).
pub fn editor_code_editing_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.codeEditing.highlightUsages",
            label: "Usages of element at caret",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeEditing.highlightBraces",
            label: "Matched brace",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeEditing.highlightSelection",
            label: "Occurrences of selected text",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeEditing.quickDocOnHover",
            label: "Show quick documentation on hover",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeEditing.quickDocDelay",
            label: "Tooltip delay",
            hint: "milliseconds",
            kind: RowKind::Number(100.0, 5000.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeEditing.nextErrorErrorsOnly",
            label: "Next error action goes to high priority problems only",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeEditing.showDiagnosticSourceOnHover",
            label: "Show diagnostic source and code on hover",
            hint: "Shows the language server and rule code beneath each problem in editor tooltips. The Problems tool window always shows them.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// The general.tsx:1069 Editor › Inlay Hints page rows: the flat switches of
/// `editor.inlayHints` (settings.rs) and InlayHintsSettings (editor_settings.rs:408).
/// The per-language hint tree and the preview panel (InlayHintsPanel.tsx)
/// are extra surfaces and stay out.
pub fn editor_inlay_hints_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.inlayHints",
            label: "Show inlay hints",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.codeVision",
            label: "Show Code Vision",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.codeVisionUsages",
            label: "Usages",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.codeVisionUsagesPosition",
            label: "Usages position",
            hint: "",
            kind: RowKind::Enum(CODE_VISION_POSITIONS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.codeVisionNoUsages",
            label: "Show “no usages”",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.codeVisionAuthor",
            label: "Code author",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.codeVisionAuthorPosition",
            label: "Code author position",
            hint: "",
            kind: RowKind::Enum(CODE_VISION_POSITIONS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.codeVisionInheritors",
            label: "Inheritors",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.types",
            label: "Type hints",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.jsTsTypes",
            label: "JavaScript and TypeScript types",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.parameters",
            label: "Parameter names",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.closingLabels",
            label: "Closing labels",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.inlay.other",
            label: "Other hints",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// general.tsx:1049's `top`/`right` options of the code vision positions
/// (CodeVisionPosition, editor_settings.rs:435).
pub const CODE_VISION_POSITIONS: &[&str] = &["top", "right"];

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

/// The Version Control › Commit page rows (vcs.tsx:910-986): every plain
/// key of `CommitSettings` the row model can edit. The custom components of
/// the reference (MessageLimits, CommitAgentRows, AgentInstructionsRow,
/// CommitChecks) ride the same keys as plain rows here; the agent model and
/// effort selects' choice catalogs need the agent registry the port lacks,
/// so those two stay free text, the honest inert surface.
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
            key: "vcs.commit.commitAllWhenNothingStaged",
            label: "Commit All when Nothing Is Staged",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "vcs.commit.blankLineAfterSubject",
            label: "Blank line between subject and body",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.limitSubject",
            label: "Limit subject line",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.subjectLimit",
            label: "Limit subject line",
            hint: "characters",
            kind: RowKind::Number(20.0, 500.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.limitBody",
            label: "Limit body line",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.bodyLimit",
            label: "Limit body line",
            hint: "characters",
            kind: RowKind::Number(20.0, 500.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.showRightMargin",
            label: "Show right margin",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.wrapAtMargin",
            label: "Wrap when typing reaches right margin",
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
        SettingsRow {
            key: "vcs.commit.agent",
            label: "Agent",
            hint: "Commit messages are short: a fast model with low effort is usually enough.",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.agentModel",
            label: "Model",
            hint: "the agent's current model",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.agentEffort",
            label: "Effort",
            hint: "the agent's default",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.agentInstructions",
            label: "Instructions for Generate Commit Message with Agent",
            hint: "Added to the agent's prompt, e.g. a commit format, issue key prefixes or the language to write in.",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.analyzeCode",
            label: "Analyze code",
            hint: "Reports errors and warnings from language servers.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.checkTodo",
            label: "Check TODO",
            hint: "Looks for TODO and FIXME in added lines.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.cleanup",
            label: "Cleanup",
            hint: "Applies fix-all code actions.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.fixOnCommit",
            label: "Fix Ruff safe lint issues",
            hint: "Runs ruff check --fix-only on Python files before composing the commit. This does not format code.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.reformat",
            label: "Reformat code",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.optimizeImports",
            label: "Optimize imports",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "vcs.commit.postponeSlowChecks",
            label: "Run advanced checks after commit",
            hint: "Runs code analysis and TODO checks in the background after a local commit. Commit and Push checks them first.",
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
            hint: "Reload changed classes into running Java debug sessions after Build Project, Build Module, or Recompile succeeds, and after saving a Java file while debugging with java-analyzer.",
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
        hint: "Python: only your code (justMyCode). JavaScript: skips node_modules and Node.js internals. .NET: Just My Code; turned off, symbols for NuGet packages and the framework are downloaded from the Microsoft and NuGet symbol servers.",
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
        PageId::PresentationAssistant => presentation_assistant_rows(),
        PageId::HttpProxy => vec![],
        PageId::ToolsWebServer => vec![],
        PageId::SettingsSync => settings_sync_rows(),
        PageId::ProjectTrust => vec![],
        PageId::Notifications => notifications_rows(),
        PageId::PythonInterpreter => python_dependencies_rows(),
        PageId::EditorInspections => vec![],
        PageId::EditorTodo => vec![],
        // The Vim page renders its own body (the toggle, the rc file
        // status and the conflicts table).
        PageId::EditorVim => vec![],
        // The Color Scheme page owns its body (the scheme picker and the
        // attribute sections); its own search labels are below.
        PageId::EditorColorScheme => vec![],
        PageId::EditorGeneralPostfixCompletion => vec![],
        PageId::EditorFileTemplates => vec![],
        PageId::EditorLiveTemplates => vec![],
        PageId::LanguagesServers => vec![],
        PageId::Plugins => vec![],
        PageId::Behavior => behavior_rows(),
        PageId::LanguageRegion => language_region_rows(),
        PageId::DateFormats => date_formats_rows(),
        PageId::Keymap => vec![],
        PageId::FileTypes => vec![],
        PageId::Editor => editor_rows(),
        PageId::EditorFont => editor_font_rows(),
        // The Natural Languages page is informational (the TS row's own
        // text); the Spelling and JSON Schema Mappings pages own their
        // list editors.
        PageId::EditorNaturalLanguages | PageId::EditorSpelling | PageId::JsonSchemas => vec![],
        PageId::EditorGeneral => editor_general_rows(),
        PageId::EditorGeneralAutoImport => editor_auto_import_rows(),
        PageId::EditorGeneralAppearance => editor_appearance_rows(),
        PageId::EditorGeneralBreadcrumbs => editor_breadcrumbs_rows(),
        PageId::EditorGeneralCodeCompletion => editor_completion_rows(),
        PageId::EditorGeneralCodeFolding => editor_folding_rows(),
        PageId::EditorGeneralEditorTabs => editor_tabs_rows(),
        PageId::EditorGeneralGutterIcons => editor_gutter_icons_rows(),
        PageId::EditorGeneralInlineCompletion => editor_inline_completion_rows(),
        PageId::EditorGeneralRichTextCopy => editor_rich_text_copy_rows(),
        PageId::EditorGeneralSmartKeys => editor_smart_keys_rows(),
        PageId::EditorGeneralStickyLines => editor_sticky_lines_rows(),
        PageId::EditorCodeEditing => editor_code_editing_rows(),
        PageId::EditorInlayHints => editor_inlay_hints_rows(),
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
        PageId::BuildGradle => build_gradle_rows(),
        PageId::BuildMaven => build_maven_rows(),
        PageId::ToolsActionsOnSave => tools_actions_on_save_rows(),
        PageId::ToolsExternalDiff => tools_external_diff_rows(),
        PageId::ToolsDownloadSources => tools_download_sources_rows(),
        PageId::ToolsRemoteDevelopment => tools_remote_development_rows(),
        PageId::FileColors | PageId::ScopesPage | PageId::ProjectStructure => vec![],
        PageId::BuildCmake | PageId::BuildToolchains | PageId::BuildRunTargets => vec![],
        PageId::BuildDeployment
        | PageId::BuildDeploymentOptions
        | PageId::ToolsExternalTools
        | PageId::ToolsSshConfigurations => vec![],
        PageId::VcsIssueNavigation | PageId::VcsMappings => vec![],
        PageId::PythonInterpreters => vec![],
        // languages.tsx:120's DotnetPage is an entity page: no rows.
        PageId::Dotnet => vec![],
        PageId::TypeScript => typescript_rows(),
        PageId::Rust => rust_rows(),
        PageId::Zig => zig_rows(),
        PageId::Swift => swift_rows(),
        PageId::Php => php_rows(),
        PageId::Ruby => ruby_rows(),
        PageId::Flutter => flutter_rows(),
        PageId::Markdown => markdown_rows(),
        PageId::Prettier => formatter_rows("prettier"),
        PageId::Oxfmt => formatter_rows("oxfmt"),
        PageId::Biome => formatter_rows("biome"),
        PageId::Dprint => formatter_rows("dprint"),
        PageId::PythonDocstrings => python_docstrings_rows(),
        PageId::PythonTesting => python_testing_rows(),
        PageId::PythonRuff => formatter_rows("ruff"),
        PageId::PythonBlack => formatter_rows("black"),
        PageId::EditorCodeStyle => editor_code_style_rows(),
        PageId::EditorCodeStyleOther => editor_code_style_other_rows(),
        PageId::CodeStyleLanguage(idx) => CODE_STYLE_LANGUAGES
            .get(idx)
            .map(|(id, _, has_line_comment)| code_style_language_rows(id, *has_line_comment))
            .unwrap_or_default(),
        PageId::AgentsGeneral => agents_general_rows(),
        PageId::AgentsMemory
        | PageId::AgentsSkills
        | PageId::AgentsAutomations
        | PageId::AgentsSwarm
        | PageId::AgentRegistry
        | PageId::AgentPlugins => vec![],
    }
}

/// The `database.outputDestination` choices (tools.tsx:836-838).
pub const DATABASE_OUTPUT_DESTINATIONS: &[&str] = &["databaseOutput", "services"];

/// The `agents.networkRetryWindow` choices (tools.tsx:55
/// NETWORK_RETRY_WINDOW_OPTIONS); the order matches the serde enum
/// `NetworkRetryWindow` (ide-core settings.rs:681), so `as usize` indexes it.
pub const AGENT_NETWORK_RETRY_WINDOWS: &[&str] = &["off", "15m", "1h", "4h", "24h"];

/// The `agents.resumeInterrupted` choices (tools.tsx:62
/// RESUME_INTERRUPTED_OPTIONS); matches the serde enum
/// `ResumeInterruptedPolicy` (ide-core settings.rs:710).
pub const AGENT_RESUME_INTERRUPTED: &[&str] = &["ask", "restart", "window", "off"];

/// The `agents.sendWith` choices (tools.tsx:35 SEND_KEY_OPTIONS); matches
/// the serde enum `SendKey` (ide-core settings.rs:654).
pub const AGENT_SEND_KEYS: &[&str] = &["enter", "modEnter"];

/// The `agents.whileRunning` choices (tools.tsx:44 WHILE_RUNNING_OPTIONS);
/// matches the serde enum `WhileRunning` (ide-core settings.rs:662).
pub const AGENT_WHILE_RUNNING: &[&str] = &["queue", "steer"];

/// The `agents.toolCalls` choices (tools.tsx:68 TOOL_CALL_OPTIONS); matches
/// the serde enum `ToolCallDisplay` (ide-core settings.rs:643).
pub const AGENT_TOOL_CALLS: &[&str] = &["grouped", "each"];

/// The `agents.thinking` choices (tools.tsx:72 THINKING_OPTIONS); matches
/// the serde enum `ThinkingDisplay` (ide-core settings.rs:632).
pub const AGENT_THINKING: &[&str] = &["auto", "expanded", "collapsed"];

/// The Agents › General page rows (tools.tsx:977's `agents.chat` page). No
/// `projectScope` on the TS PageSpec, so every row is Global scope. Not
/// ported: the Voice section's dictation button, Read Aloud voice, reading
/// speed and read-replies rows (`agents.dictationButton`, `readAloudVoice`,
/// `agents.readAloudSpeed`, `agents.readRepliesAloud`): ide-core's
/// AgentSettings (settings.rs:96) has no matching fields, so the settings
/// store cannot persist them. The Font rows' "configured in Appearance"
/// note and the chat font's disabled-when-Use-interface-font behaviour are
/// widget state the port's flat row inputs do not carry; the keys persist
/// the same either way.
pub fn agents_general_rows() -> Vec<SettingsRow> {
    vec![
        // Session Recovery (tools.tsx:1015).
        SettingsRow {
            key: "agents.networkRetryWindow",
            label: "Auto-retry window on network drop",
            hint: "While offline, active turns pause and automatically resume once connectivity returns within this window.",
            kind: RowKind::Enum(AGENT_NETWORK_RETRY_WINDOWS),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.resumeInterrupted",
            label: "When reopening a project with interrupted tasks",
            hint: "Tasks waiting for tool permission or sharing a local checkout always ask before resuming.",
            kind: RowKind::Enum(AGENT_RESUME_INTERRUPTED),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.confirmTerminateOnClose",
            label: "Confirm before closing window with running agent tasks",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        // Sending (tools.tsx:1035).
        SettingsRow {
            key: "agents.sendWith",
            label: "Send messages with",
            hint: "",
            kind: RowKind::Enum(AGENT_SEND_KEYS),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.whileRunning",
            label: "While the agent works, sending",
            hint: "For the other choice, press \u{2318}\u{21b5} (or \u{2318}\u{21e7}\u{21b5} when sending with \u{2318}\u{21b5}).",
            kind: RowKind::Enum(AGENT_WHILE_RUNNING),
            scope: SettingsScope::Global,
        },
        // Conversation (tools.tsx:1071).
        SettingsRow {
            key: "agents.toolCalls",
            label: "Tool calls",
            hint: "",
            kind: RowKind::Enum(AGENT_TOOL_CALLS),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.thinking",
            label: "Reasoning",
            hint: "",
            kind: RowKind::Enum(AGENT_THINKING),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.expandToolOutput",
            label: "Show tool output without opening it",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.smoothText",
            label: "Reveal streaming text smoothly",
            hint: "Text appears at a steady pace instead of in bursts.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.fitWindowWidth",
            label: "Fit conversation to the window width",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        // Shown in the Task Header (tools.tsx:1094).
        SettingsRow {
            key: "agents.showContextUsage",
            label: "Context window usage",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.showUsageLimits",
            label: "Usage limits",
            hint: "5-hour and weekly limits, when the agent reports them (Claude Code).",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.showCost",
            label: "Session cost",
            hint: "As the agent reports it, at API pricing.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        // Font: the ChatTextFont component (tools.tsx:399), keys
        // schema.ts:592-595; the size limit is workflowSettings.ts:310
        // (`agentChatFontSize: { min: 6, max: 72 }`).
        SettingsRow {
            key: "agents.chatUseUiFont",
            label: "Use interface font",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.chatFontFamily",
            label: "Font",
            hint: "",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.chatFontFallback",
            label: "Fallback font",
            hint: "Used for characters the main font lacks.",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.chatFontSize",
            label: "Size",
            hint: "",
            kind: RowKind::Number(6.0, 72.0),
            scope: SettingsScope::Global,
        },
        // Code Font: the ChatCodeFont component (tools.tsx:469), keys
        // schema.ts:597-600; size limit workflowSettings.ts:311
        // (`agentCodeFontSize: { min: 6, max: 72 }`).
        SettingsRow {
            key: "agents.codeUseDefaultFont",
            label: "Use default code font",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.codeFontFamily",
            label: "Font",
            hint: "",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.codeFontFallback",
            label: "Fallback font",
            hint: "Used for characters the main font lacks.",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "agents.codeFontSize",
            label: "Size",
            hint: "",
            kind: RowKind::Number(6.0, 72.0),
            scope: SettingsScope::Global,
        },
    ]
}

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
/// `languages.typescript.version` (TypeScriptSettings): bundled, the
/// workspace's own, or any lib directory path typed into the row.
pub const TYPESCRIPT_VERSIONS: &[&str] = &["bundled", "workspace"];
/// `languages.typescript.tsserverMaxMemory` (TypeScriptSettings) in MB,
/// the TS page's select (0 = Auto).
pub const TSSERVER_MEMORY: &[&str] = &["0", "4096", "6144", "8192", "12288", "16384"];
/// `languages.typescript.tsserverLog` (TsServerLog).
pub const TSSERVER_LOG: &[&str] = &["off", "terse", "normal", "requestTime", "verbose"];
/// `languages.rust.checkCommand` (RustSettings).
pub const RUST_CHECK_COMMANDS: &[&str] = &["check", "clippy"];
/// `languages.php.languageLevel` (PhpSettings), PHP_LANGUAGE_LEVELS in
/// languageSettings.ts:81 (empty = Auto from composer.json).
pub const PHP_LANGUAGE_LEVELS: &[&str] =
    &["", "8.5", "8.4", "8.3", "8.2", "8.1", "8.0", "7.4", "7.3", "7.2", "7.1", "7.0", "5.6"];
/// `languages.markdown.previewLayout` (MarkdownPreviewLayout).
pub const MARKDOWN_PREVIEW_LAYOUTS: &[&str] = &["sideBySide", "stacked"];
/// `languages.markdown.softLineBreaks` (MarkdownSoftLineBreaks).
pub const MARKDOWN_SOFT_LINE_BREAKS: &[&str] = &["standard", "break"];
/// `languages.markdown.mdxExecution` (MdxExecutionPolicy).
pub const MDX_EXECUTION: &[&str] = &["ask", "trusted", "off"];
/// `languages.markdown.commandDirectory` (MarkdownCommandDirectory); unset
/// asks when the project and the file's folder differ.
pub const MARKDOWN_COMMAND_DIRECTORY: &[&str] = &["project", "file"];
/// `editor.docstringFormat` (EditorSettings): plain, rest, epytext,
/// google or numpy (DocstringsPage.tsx DOCSTRING_FORMATS).
pub const DOCSTRING_FORMATS: &[&str] = &["plain", "rest", "epytext", "google", "numpy"];
/// `editor.codeStyle.lineSeparator` (CodeStyleSettings).
pub const LINE_SEPARATORS: &[&str] = &["system", "lf", "crlf", "cr"];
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
/// `general.autoCheckUpdates`, `general.updateSource`,
/// `general.showWhatsNewAfterUpdate`, `files.trimTrailingWhitespace`,
/// `files.ensureFinalNewline`. `appearance.locale` moved to the Language
/// and Region page and `general.dateFormat.*` to Date Formats (BL34).
/// Local History moved in: the host's project boot prunes by
/// `files.localHistoryDays` / `localHistoryMaxMb` (ide-host project.rs).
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

/// The Gradle page rows (LanguagePages.tsx GradlePage). The JVM row is
/// `SdkRow` in the TS page; the row model carries the same key as text (a
/// JDK home), which is what the field holds. Project scope per execution.tsx.
pub const GRADLE_DISTRIBUTIONS: &[&str] = &["wrapper", "local"];
pub const GRADLE_RUN_USING: &[&str] = &["gradle", "ide"];

pub fn build_gradle_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "languages.java.gradle.userHome",
            label: "Gradle user home",
            hint: "Sets GRADLE_USER_HOME. Empty uses Gradle's default.",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.gradle.runUsing",
            label: "Build and run using",
            hint: "who builds and launches an Application main class",
            kind: RowKind::Enum(GRADLE_RUN_USING),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.gradle.distribution",
            label: "Distribution",
            hint: "wrapper, else the pinned toolchain and Gradle on PATH",
            kind: RowKind::Enum(GRADLE_DISTRIBUTIONS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.gradle.home",
            label: "Gradle home",
            hint: "used only for the local distribution",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.gradle.jvm",
            label: "Gradle JVM",
            hint: "JDK home; empty = Project JDK",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
    ]
}

/// The Maven page rows (LanguagePages.tsx MavenPage), the row-shaped slice:
/// lists this row model cannot edit (linked / unlinked POMs,
/// ignoredCompileGoals) stay out. Project scope per execution.tsx.
pub const MAVEN_RUN_TESTS_USING: &[&str] = &["ide", "maven"];

pub fn build_maven_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "languages.java.maven.updateSnapshots",
            label: "Always update snapshots",
            hint: "check remote repositories for newer SNAPSHOT dependencies (-U)",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.threads",
            label: "Thread count",
            hint: "passed as -T: a number (4) or a core multiplier (2C, 2.5C)",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.home",
            label: "Maven home path",
            hint: "used instead of the project's mvnw; bypassed while mvnd is on",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.userSettings",
            label: "User settings file",
            hint: "passed as -s (mirrors, servers, proxies)",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.localRepository",
            label: "Local repository",
            hint: "passed as -Dmaven.repo.local",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.toolchains",
            label: "Toolchains file",
            hint: "passed as -t; selects the JDKs Maven compiles with",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.downloadSources",
            label: "Automatically download sources",
            hint: "the Java language server fetches -sources.jar of dependencies on import",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.delegateBuild",
            label: "Delegate IDE build/run actions to Maven",
            hint: "Run and Debug build Maven modules with Maven instead of the language server",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.runTestsUsing",
            label: "Run tests using",
            hint: "OpenIDEA's JUnit runner or Maven Surefire",
            kind: RowKind::Enum(MAVEN_RUN_TESTS_USING),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.runnerJre",
            label: "JRE",
            hint: "JDK home; empty = Project JDK",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.activeProfiles",
            label: "Active profiles",
            hint: "comma-separated profiles (-P); !id excludes one",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.daemon",
            label: "Use Maven Daemon (mvnd)",
            hint: "builds, sync and run configurations run through mvnd for speed",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.java.maven.mvndHome",
            label: "Maven Daemon home path",
            hint: "empty = $MVND_HOME, else mvnd on PATH",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
    ]
}

/// The Actions on Save rows (tools.tsx SAVE_ACTIONS), Project scope per
/// tools.tsx `projectScope: true`. The Activated-on column is constant
/// ("Save or Save All"), so the rows carry the toggles.
pub fn tools_actions_on_save_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.formatOnSave",
            label: "Reformat code",
            hint: "formats the whole file with the language server's formatter",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "actionsOnSave.optimizeImports",
            label: "Optimize imports",
            hint: "uses the language server or a tool such as Ruff to organize imports",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "actionsOnSave.rearrange",
            label: "Rearrange code",
            hint: "moves class members into arrangement order (Python, TypeScript, JavaScript)",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "actionsOnSave.cleanup",
            label: "Run code cleanup",
            hint: "applies the language server's fix-all action (source.fixAll)",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// The External Diff Tools rows (tools.tsx tools.externalDiff), Global scope.
pub fn tools_external_diff_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "externalDiff.enabled",
            label: "Use external diff tool",
            hint: "diff viewers offer Show Diff in External Tool",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "externalDiff.path",
            label: "Path to executable",
            hint: "",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "externalDiff.parameters",
            label: "Parameters",
            hint: "%1 the left file, %2 the right file, %3 the diff's title",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
    ]
}

/// The Download Mirrors rows (tools.tsx tools.downloadSources), Global
/// scope (MirrorPrefixRow stages global explicitly).
pub fn tools_download_sources_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "toolDownloads.githubMirror",
            label: "Mirror prefix for GitHub downloads",
            hint: "prefixes tried in order before the official host; empty keeps official downloads",
            kind: RowKind::Text,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "toolDownloads.configuredRegistriesOnly",
            label: "Use only the configured package registries",
            hint: "never retry against the public npm registry; fetch nothing from Maven Central, npm, PyPI or crates.io",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
    ]
}

/// The Remote Development rows (remoteDevelopment.tsx), Global scope: the
/// idle timeout is the user setting on the remote host the TS IdleTimeout
/// writes, and closeRemoteWindow lives in GeneralSettings.
pub const CLOSE_REMOTE_WINDOW_MODES: &[&str] = &["ask", "keep", "stop"];

pub fn tools_remote_development_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "remoteDevelopment.idleTimeoutMinutes",
            label: "Stop backend when idle",
            hint: "minutes without windows or activity before the backend stops; 0 = never",
            kind: RowKind::Number(0.0, 65535.0),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "general.closeRemoteWindow",
            label: "When closing a remote window",
            hint: "ask, keep the backend running or stop it",
            kind: RowKind::Enum(CLOSE_REMOTE_WINDOW_MODES),
            scope: SettingsScope::Global,
        },
    ]
}

/// The Python root page (languages.tsx:61's `python` folder page, no rows
/// of its own; the rows live on Dependencies and All Interpreters). The
/// interpreter list UI stays out: lists this row model cannot edit.
pub fn python_rows() -> Vec<SettingsRow> {
    vec![]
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

/// The TypeScript page rows (LanguagePages.tsx:756 TypeScriptPage). The
/// version feeds vtsls' tsserver, the memory limit its heap cap, the log
/// its verbosity, watchProblems the tsc --watch problem source (not a
/// row: languages.tsx has no row for it on this page).
pub fn typescript_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "languages.typescript.version",
            label: "TypeScript",
            hint: "bundled, workspace (node_modules/typescript) or a lib directory",
            kind: RowKind::Enum(TYPESCRIPT_VERSIONS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.typescript.tsserverMaxMemory",
            label: "tsserver memory limit",
            hint: "heap limit in MB; 0 = auto (8192 in Vue hybrid mode)",
            kind: RowKind::Enum(TSSERVER_MEMORY),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.typescript.tsserverLog",
            label: "tsserver log",
            hint: "off, terse, normal, requestTime or verbose",
            kind: RowKind::Enum(TSSERVER_LOG),
            scope: SettingsScope::Project,
        },
    ]
}

/// The Rust page rows (LanguagePages.tsx:336 RustPage): the toolchain and
/// stdlib (RUST_SRC_PATH) feed rust-analyzer, the check keys its external
/// linter, rustfmtArgs the formatter.
pub fn rust_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "languages.rust.toolchain",
            label: "Toolchain location",
            hint: "directory holding cargo/rustc; empty = PATH / rustup default",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.rust.stdlib",
            label: "Standard library",
            hint: "std sources (RUST_SRC_PATH); empty = from the toolchain",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.rust.checkOnSave",
            label: "Run external linter on save",
            hint: "rust-analyzer runs the tool after each save",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.rust.checkOnTheFly",
            label: "Run external linter on the fly",
            hint: "Saves the files a moment after you stop typing in a Rust file, so the tool checks the code as you edit it.",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.rust.checkCommand",
            label: "External tool",
            hint: "check or clippy",
            kind: RowKind::Enum(RUST_CHECK_COMMANDS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.rust.rustfmtArgs",
            label: "Additional arguments",
            hint: "passed to rustfmt, e.g. --edition 2024",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
    ]
}

/// The Zig page rows (LanguagePages.tsx:899 ZigPage).
pub fn zig_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "languages.zig.zig",
        label: "Zig toolchain",
        hint: "directory holding zig; empty = the one on PATH",
        kind: RowKind::Text,
        scope: SettingsScope::Project,
    }]
}

/// The Swift page rows (LanguagePages.tsx:922 SwiftPage).
pub fn swift_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "languages.swift.xcode",
        label: "Xcode",
        hint: "Xcode or DEVELOPER_DIR; empty = the xcode-select one",
        kind: RowKind::Text,
        scope: SettingsScope::Project,
    }]
}

/// The PHP page rows (LanguagePages.tsx:199 PhpPage). The list-shaped
/// include paths and stubs stay out: lists this row model cannot edit.
pub fn php_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "languages.php.interpreter",
            label: "PHP interpreter",
            hint: "php CLI; empty = the one on PATH",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.php.languageLevel",
            label: "PHP language level",
            hint: "empty = from composer.json",
            kind: RowKind::Enum(PHP_LANGUAGE_LEVELS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "languages.php.phpstanConfig",
            label: "Configuration file",
            hint: "PHPStan config; empty = phpstan.neon in the project root",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
    ]
}

/// The Ruby page rows (LanguagePages.tsx:314 RubyPage).
pub fn ruby_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "languages.ruby.interpreter",
        label: "Ruby interpreter",
        hint: "empty = .ruby-version / mise / asdf, else ruby on PATH",
        kind: RowKind::Text,
        scope: SettingsScope::Project,
    }]
}

/// The Flutter page rows (LanguagePages.tsx:866 FlutterPage).
pub fn flutter_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "languages.flutter.sdk",
        label: "Flutter SDK path",
        hint: "SDK root holding bin/flutter; empty = flutter on PATH",
        kind: RowKind::Text,
        scope: SettingsScope::Project,
    }]
}

/// The Markdown page rows (MarkdownPage.tsx): Global only, like IDEA's
/// application-level Markdown settings, except mdxExecution which the
/// backend keeps user-only.
pub fn markdown_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "languages.markdown.previewLayout",
            label: "Preview layout",
            hint: "sideBySide or stacked",
            kind: RowKind::Enum(MARKDOWN_PREVIEW_LAYOUTS),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "languages.markdown.previewFontSize",
            label: "Preview font size",
            hint: "px; 0 = follow the editor font size",
            kind: RowKind::Number(0.0, 72.0),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "languages.markdown.softLineBreaks",
            label: "Soft line breaks",
            hint: "standard collapses a newline into a space, break renders it",
            kind: RowKind::Enum(MARKDOWN_SOFT_LINE_BREAKS),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "languages.markdown.mdxExecution",
            label: "MDX component execution",
            hint: "ask, trusted or off; user setting only",
            kind: RowKind::Enum(MDX_EXECUTION),
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "languages.markdown.runCommands",
            label: "Detect commands that can be run right from Markdown files",
            hint: "gutter run icons on shell code blocks",
            kind: RowKind::Boolean,
            scope: SettingsScope::Global,
        },
        SettingsRow {
            key: "languages.markdown.commandDirectory",
            label: "Run commands from",
            hint: "project or file; empty asks when they differ",
            kind: RowKind::Enum(MARKDOWN_COMMAND_DIRECTORY),
            scope: SettingsScope::Global,
        },
    ]
}

/// The formatter page rows shared by Prettier, oxfmt, Biome, dprint, Ruff
/// and Black (FormatterPage.tsx). dprint has no languages row by design: it
/// formats every file its configuration covers, so `languages` stays empty.
pub fn formatter_rows(tool: &str) -> Vec<SettingsRow> {
    let mut rows = vec![
        SettingsRow {
            key: Box::leak(format!("languages.{tool}.path").into_boxed_str()),
            label: Box::leak(format!("{} path", tool_name(tool)).into_boxed_str()),
            hint: "empty = auto detection (project node_modules, managed install, PATH)",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: Box::leak(format!("languages.{tool}.prefer").into_boxed_str()),
            label: "Formatting provider",
            hint: "automatic (language server first) or this tool",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: Box::leak(format!("languages.{tool}.runOnSave").into_boxed_str()),
            label: "Run on save",
            hint: "run for enabled languages when it is the selected provider",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ];
    if tool == "ruff" {
        rows.insert(
            1,
            SettingsRow {
                key: "languages.ruff.configurationDirectory",
                label: "Configuration directory",
                hint: "empty = nearest pyproject.toml ([tool.ruff]), ruff.toml or .ruff.toml",
                kind: RowKind::Text,
                scope: SettingsScope::Project,
            },
        );
        rows.push(SettingsRow {
            key: "languages.ruff.fixOnSave",
            label: "Fix safe lint issues on save",
            hint: "ruff check --fix-only on save, separate from formatting",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        });
    }
    rows
}

/// The label of a formatter page's path row (FormatterPage.tsx pathLabel).
fn tool_name(tool: &str) -> &str {
    match tool {
        "prettier" => "Prettier",
        "oxfmt" => "oxfmt",
        "biome" => "Biome",
        "dprint" => "dprint",
        "ruff" => "Ruff",
        "black" => "Black",
        _ => tool,
    }
}

/// The Python › Docstrings page rows (DocstringsPage.tsx).
pub fn python_docstrings_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "editor.docstringFormat",
        label: "Documentation string format",
        hint: "markup of docstring stubs and highlighting",
        kind: RowKind::Enum(DOCSTRING_FORMATS),
        scope: SettingsScope::Global,
    }]
}

/// The Python › Testing page rows (PythonTestingPage.tsx): the same row
/// python_rows already lists (model.rs python_rows), on its own page like
/// the TS settings tree has it.
pub fn python_testing_rows() -> Vec<SettingsRow> {
    vec![SettingsRow {
        key: "languages.python.testRunner",
        label: "Default test runner",
        hint: "auto, pytest or unittest",
        kind: RowKind::Enum(PYTHON_TEST_RUNNERS),
        scope: SettingsScope::Project,
    }]
}

/// The Editor › Code Style page rows (codeStyle.tsx GENERAL_SECTIONS and
/// codeStyleScheme.tsx FORMATTER_SECTIONS). `visualGuides`, `doNotFormat`
/// and `languages.pluginFormatters` are lists this row model cannot edit;
/// the scheme copy stays out until the port has scheme staging.
pub fn editor_code_style_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.codeStyle.lineSeparator",
            label: "Line separator",
            hint: "system, lf, crlf or cr; used for new files",
            kind: RowKind::Enum(LINE_SEPARATORS),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeStyle.hardWrapAt",
            label: "Hard wrap at",
            hint: "right margin in columns",
            kind: RowKind::Number(1.0, 999.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeStyle.visualGuides",
            label: "Visual guides",
            hint: "column numbers, comma or space separated",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeStyle.detectIndents",
            label: "Detect and use existing file indents for editing",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeStyle.editorconfig",
            label: "Enable EditorConfig support",
            hint: ".editorconfig files override indentation and line separators",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeStyle.doNotFormat",
            label: "Do not format",
            hint: "file name patterns, comma separated, e.g. *.min.js, generated/**",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeStyle.formatterTagsEnabled",
            label: "Turn formatter on/off with markers in code comments",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeStyle.formatterOffTag",
            label: "Off",
            hint: "the marker that turns formatting off",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeStyle.formatterOnTag",
            label: "On",
            hint: "the marker that turns formatting back on",
            kind: RowKind::Text,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.codeStyle.formatterTagsRegexp",
            label: "Enable regular expressions in formatter markers",
            hint: "",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
    ]
}

/// The Code Style family table: every language the registry ships (the
/// SKIP set of codeStyle.tsx:589 excluded), in registry order, with its
/// display name and whether it has a line comment (the Comment Code tab).
/// The TS pages come from `commands.languages()` at runtime; the shell's
/// registry is compile-time built-in, so the table mirrors it. A language
/// added to `languages/*.toml` needs a row here too.
pub const CODE_STYLE_LANGUAGES: &[(&str, &str, bool)] = &[
    ("arduino", "Arduino", true),
    ("asciidoc", "AsciiDoc", true),
    ("astro", "Astro", false),
    ("axaml", "Avalonia XAML", false),
    ("bat", "Batch", true),
    ("blade", "Blade", false),
    ("c", "C", true),
    ("clojure", "Clojure", true),
    ("cmake", "CMake", true),
    ("cpp", "C++", true),
    ("csharp", "C#", true),
    ("css", "CSS", false),
    ("d", "D", true),
    ("dart", "Dart", true),
    ("django-html", "Django Template", false),
    ("dockerfile", "Dockerfile", true),
    ("dotenv", ".env", true),
    ("elixir", "Elixir", true),
    ("erb", "ERB", false),
    ("erlang", "Erlang", true),
    ("freemarker", "FreeMarker", false),
    ("fsharp.signature", "F# Signature", true),
    ("fsharp", "F#", true),
    ("gdscript", "GDScript", true),
    ("gdshader", "Godot Shader", true),
    ("gherkin", "Gherkin", true),
    ("go", "Go", true),
    ("godot-resource", "Godot Resource", true),
    ("go.mod", "Go Module", true),
    ("gotmpl", "Go Template", false),
    ("go.work", "Go Workspace", true),
    ("graphql", "GraphQL", true),
    ("groovy", "Groovy", true),
    ("haskell", "Haskell", true),
    ("hcl", "HCL", true),
    ("helm-template", "Helm Template", true),
    ("html", "HTML", false),
    ("http", "HTTP Request", true),
    ("ini", "INI", true),
    ("java", "Java", true),
    ("javascript", "JavaScript", true),
    ("javascriptreact", "JavaScript JSX", true),
    ("jinja-html", "Jinja2 HTML", false),
    ("jinja", "Jinja2 Template", false),
    ("json", "JSON", false),
    ("jsonc", "JSON with Comments", true),
    ("jsp", "JSP", false),
    ("julia", "Julia", true),
    ("kotlin", "Kotlin", true),
    ("latex", "LaTeX", true),
    ("less", "Less", true),
    ("lua", "Lua", true),
    ("makefile", "Makefile", true),
    ("markdown", "Markdown", false),
    ("mdx", "MDX", false),
    ("nix", "Nix", true),
    ("objective-c", "Objective-C", true),
    ("objective-cpp", "Objective-C++", true),
    ("ocaml.interface", "OCaml Interface", false),
    ("ocaml", "OCaml", false),
    ("odin", "Odin", true),
    ("perl", "Perl", true),
    ("php", "PHP", true),
    ("powershell", "PowerShell", true),
    ("prisma", "Prisma", true),
    ("properties", "Properties", true),
    ("proto", "Protocol Buffers", true),
    ("python", "Python", true),
    ("r", "R", true),
    ("razor", "Razor", false),
    ("restructuredtext", "reStructuredText", true),
    ("ruby", "Ruby", true),
    ("rust", "Rust", true),
    ("sass", "Sass", true),
    ("scala", "Scala", true),
    ("scss", "SCSS", true),
    ("shellscript", "Shell Script", true),
    ("slint", "Slint", true),
    ("sql", "SQL", true),
    ("strings", "Strings", true),
    ("svelte", "Svelte", false),
    ("swift", "Swift", true),
    ("terraform-vars", "Terraform Variables", true),
    ("terraform", "Terraform", true),
    ("toml", "TOML", true),
    ("twig", "Twig", false),
    ("typescript", "TypeScript", true),
    ("typescriptreact", "TypeScript JSX", true),
    ("typst", "Typst", true),
    ("vue", "Vue", false),
    ("xcconfig", "Xcode Config", true),
    ("xml", "XML", false),
    ("yaml", "YAML", true),
    ("zig", "Zig", true),
];

/// The field suffixes the per-language Code Style rows write.
const CODE_STYLE_LANGUAGE_FIELDS: &[&str] =
    &["useTab", "tabSize", "indent", "hardWrapAt", "lineCommentAtFirstColumn", "lineCommentAddSpace"];

/// Splits an `editor.codeStyle.languages.<id>.<field>` key the family's
/// rows use; None for every other key.
fn code_style_language_field(key: &str) -> Option<(&str, &str)> {
    let rest = key.strip_prefix("editor.codeStyle.languages.")?;
    let (language, field) = rest.rsplit_once('.')?;
    if language.is_empty() || !CODE_STYLE_LANGUAGE_FIELDS.contains(&field) {
        return None;
    }
    Some((language, field))
}

/// The Comment Code tab's language defaults (editorSettings.ts:96
/// LINE_COMMENT_DEFAULTS): python, go and rust indent their line comment
/// and add a space; every other language puts it at the first column
/// without a space.
fn line_comment_defaults(language: &str) -> (bool, bool) {
    match language {
        "python" | "go" | "rust" => (false, true),
        _ => (true, false),
    }
}

/// One Code Style › <Language> page (codeStyle.tsx:236 LanguageStyle):
/// Tabs and Indents, Wrapping and, when the language has a line comment,
/// Comment Code. Every row writes into the language's entry of the
/// `editor.codeStyle.languages` map as a dotted key
/// (`editor.codeStyle.languages.<id>.<field>`); settings_set splits it and
/// deep-merges, so only the touched field changes and clearing a row back
/// to its default leaves the rest of the entry intact.
///
/// Java's Formatting profile and Imports tabs, PHP's Alignment, SQL's Case
/// and the TS style extras (Punctuation, Spaces, Imports) stay out for now:
/// they need select/checkbox groups the row model does not carry yet.
pub fn code_style_language_rows(language: &str, has_line_comment: bool) -> Vec<SettingsRow> {
    let mut rows = vec![
        SettingsRow {
            key: Box::leak(format!("editor.codeStyle.languages.{language}.useTab").into_boxed_str()),
            label: "Use tab character",
            hint: "unset = the language's indent or the editor default",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: Box::leak(format!("editor.codeStyle.languages.{language}.tabSize").into_boxed_str()),
            label: "Tab size",
            hint: "columns per tab",
            kind: RowKind::Number(1.0, 16.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: Box::leak(format!("editor.codeStyle.languages.{language}.indent").into_boxed_str()),
            label: "Indent",
            hint: "columns per indent level",
            kind: RowKind::Number(1.0, 16.0),
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: Box::leak(format!("editor.codeStyle.languages.{language}.hardWrapAt").into_boxed_str()),
            label: "Hard wrap at",
            hint: "shown as the right margin guide in the editor",
            kind: RowKind::Number(1.0, 999.0),
            scope: SettingsScope::Project,
        },
    ];
    if has_line_comment {
        let (at_first_column, add_space) = line_comment_defaults(language);
        rows.push(SettingsRow {
            key: Box::leak(format!("editor.codeStyle.languages.{language}.lineCommentAtFirstColumn").into_boxed_str()),
            label: "Line comment at first column",
            hint: if at_first_column { "default: on" } else { "default: off" },
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        });
        rows.push(SettingsRow {
            key: Box::leak(format!("editor.codeStyle.languages.{language}.lineCommentAddSpace").into_boxed_str()),
            label: "Add a space at line comment start",
            hint: if add_space { "default: on" } else { "default: off" },
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        });
    }
    rows
}

/// The page-list entries of the Code Style language family
/// (codeStyle.tsx:591 codeStyleLanguagePages): the language's display name
/// as the title, after the Editor › Code Style pages like the TS tree.
pub fn code_style_language_page_entries() -> Vec<(&'static str, &'static str)> {
    CODE_STYLE_LANGUAGES.iter().map(|(id, name, _)| (*id, *name)).collect()
}

/// The rows of one Code Style language page by id.
pub fn code_style_language_page_rows(language: &str) -> Vec<SettingsRow> {
    let Some((_, _, has_line_comment)) = CODE_STYLE_LANGUAGES.iter().find(|(id, _, _)| *id == language) else {
        return Vec::new();
    };
    code_style_language_rows(language, *has_line_comment)
}

/// The Editor › Code Style › Other File Types page rows (codeStyle.tsx
/// OTHER): the fallback tab size and indent every language without its
/// own Code Style page uses.
pub fn editor_code_style_other_rows() -> Vec<SettingsRow> {
    vec![
        SettingsRow {
            key: "editor.insertSpaces",
            label: "Use tab character",
            hint: "on = indent with tabs, off = spaces",
            kind: RowKind::Boolean,
            scope: SettingsScope::Project,
        },
        SettingsRow {
            key: "editor.tabSize",
            label: "Tab size",
            hint: "columns per tab",
            kind: RowKind::Number(1.0, 16.0),
            scope: SettingsScope::Project,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_row_on_the_language_and_region_page_with_supported_locales() {
        // behavior.tsx:1234-1250: the `general.language` section's select,
        // key `appearance.locale`, options = SUPPORTED_LOCALES; the page is
        // Language and Region (order 0 in BEHAVIOR_PAGES).
        let rows = active_page_rows(PageId::LanguageRegion);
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
            202,
            "Appearance, Presentation Assistant, Behavior, Notifications, Keymap, Editor with its depth pages, Postfix Completion, File and Code Templates, Live Templates and TODO, Vim, Plugins, File Types, Version Control, Terminal, Database, MCP Server, the Python pages, the .NET page, the four language pages, the six agents pages, HTTP Proxy, Settings Sync, Project Structure, the build pages with Gradle, Maven and Deployment, the six Tools pages plus Web Server, the VCS subpages, File Encodings, Inspections, the sixteen language/formatter pages plus Language Servers, Code Style, Other File Types and the 94 Code Style language pages, plus Project Trust, plus Color Scheme, plus Plugins"
        );
        assert_eq!(all[0], (PageId::Appearance, "Appearance"));
        assert_eq!(all[1], (PageId::PresentationAssistant, "Presentation Assistant"));
        assert_eq!(all[2], (PageId::Behavior, "Behavior"));
        assert_eq!(all[3], (PageId::LanguageRegion, "Language and Region"));
        assert_eq!(all[4], (PageId::DateFormats, "Date Formats"));
        assert_eq!(all[5], (PageId::Notifications, "Notifications"));
        assert_eq!(all[6], (PageId::Keymap, "Keymap"));
        assert_eq!(all[7], (PageId::Editor, "Editor"));
        // general.tsx's GENERAL_PAGES order: General, then its subpages by
        // order 0-10 (Postfix Completion shares order 7 with Inline
        // Completion, registered first), then Code Editing (order 21),
        // Inlay Hints (33), File and Code Templates (26) and Live Templates
        // (28) after it, and TODO (40).
        assert_eq!(all[8], (PageId::EditorGeneral, "General"));
        assert_eq!(all[9], (PageId::EditorGeneralAutoImport, "Auto Import"));
        assert_eq!(all[10], (PageId::EditorGeneralAppearance, "Appearance"));
        assert_eq!(all[11], (PageId::EditorGeneralBreadcrumbs, "Breadcrumbs"));
        assert_eq!(all[12], (PageId::EditorGeneralCodeCompletion, "Code Completion"));
        assert_eq!(all[13], (PageId::EditorGeneralCodeFolding, "Code Folding"));
        assert_eq!(all[14], (PageId::EditorGeneralEditorTabs, "Editor Tabs"));
        assert_eq!(all[15], (PageId::EditorGeneralGutterIcons, "Gutter Icons"));
        assert_eq!(all[16], (PageId::EditorGeneralInlineCompletion, "Inline Completion"));
        assert_eq!(all[17], (PageId::EditorGeneralPostfixCompletion, "Postfix Completion"));
        assert_eq!(all[18], (PageId::EditorGeneralRichTextCopy, "Rich-Text Copy"));
        assert_eq!(all[19], (PageId::EditorGeneralSmartKeys, "Smart Keys"));
        assert_eq!(all[20], (PageId::EditorGeneralStickyLines, "Sticky Lines"));
        assert_eq!(all[21], (PageId::EditorCodeEditing, "Code Editing"));
        assert_eq!(all[22], (PageId::EditorInlayHints, "Inlay Hints"));
        assert_eq!(all[23], (PageId::EditorFileTemplates, "File and Code Templates"));
        assert_eq!(all[24], (PageId::EditorLiveTemplates, "Live Templates"));
        assert_eq!(all[25], (PageId::EditorTodo, "TODO"));
        assert_eq!(all[27], (PageId::EditorColorScheme, "Color Scheme"));
        assert_eq!(all[26], (PageId::EditorFont, "Font"));
        assert_eq!(all[28], (PageId::EditorNaturalLanguages, "Natural Languages"));
        assert_eq!(all[29], (PageId::EditorSpelling, "Spelling"));
        assert_eq!(all[30], (PageId::EditorVim, "Vim"));
        assert_eq!(all[31], (PageId::Plugins, "Plugins"));
        assert_eq!(all[32], (PageId::FileTypes, "File Types"));
        assert_eq!(all[37], (PageId::Python, "Python"));
        assert_eq!(all[38], (PageId::PythonInterpreter, "Dependencies"));
        assert_eq!(all[39], (PageId::PythonInterpreters, "All Interpreters"));
        assert_eq!(all[40], (PageId::Dotnet, ".NET"));
        assert_eq!(all[41], (PageId::Java, "Java"));
        assert_eq!(all[42], (PageId::JavaScriptRuntime, "JavaScript Runtime"));
        assert_eq!(all[43], (PageId::Go, "Go"));
        assert_eq!(all[44], (PageId::AgentsGeneral, "General"));
        assert_eq!(all[45], (PageId::AgentsMemory, "Agent Memory"));
        assert_eq!(all[46], (PageId::AgentsSwarm, "Swarm"));
        assert_eq!(all[47], (PageId::AgentsSkills, "Agent Skills"));
        assert_eq!(all[48], (PageId::AgentsAutomations, "Automations"));
        assert_eq!(all[49], (PageId::AgentRegistry, "Agent Registry"));
        assert_eq!(all[50], (PageId::AgentPlugins, "Agent Plugins"));
        assert_eq!(all[51], (PageId::HttpProxy, "HTTP Proxy"));
        assert_eq!(all[52], (PageId::SettingsSync, "Settings Sync"));
        assert_eq!(all[53], (PageId::ProjectTrust, "Project Trust"));
        assert_eq!(all[54], (PageId::FileColors, "File Colors"));
        assert_eq!(all[55], (PageId::ScopesPage, "Scopes"));
        assert_eq!(all[56], (PageId::ProjectStructure, "Project Structure"));
        assert_eq!(all[57], (PageId::BuildCompiler, "Compiler"));
        assert_eq!(all[58], (PageId::BuildCmake, "CMake"));
        assert_eq!(all[59], (PageId::BuildToolchains, "Toolchains"));
        assert_eq!(all[66], (PageId::BuildRunTargets, "Run Targets"));
        assert_eq!(all[67], (PageId::BuildGradle, "Gradle"));
        assert_eq!(all[68], (PageId::BuildMaven, "Maven"));
        assert_eq!(all[69], (PageId::BuildDeployment, "Deployment"));
        assert_eq!(all[70], (PageId::BuildDeploymentOptions, "Options"));
        assert_eq!(all[71], (PageId::ToolsActionsOnSave, "Actions on Save"));
        assert_eq!(all[72], (PageId::ToolsDownloadSources, "Download Mirrors"));
        assert_eq!(all[73], (PageId::ToolsExternalTools, "External Tools"));
        assert_eq!(all[74], (PageId::ToolsExternalDiff, "External Diff Tools"));
        assert_eq!(all[75], (PageId::ToolsRemoteDevelopment, "Remote Development"));
        assert_eq!(all[76], (PageId::ToolsSshConfigurations, "SSH Configurations"));
        assert_eq!(all[77], (PageId::ToolsWebServer, "Web Server"));
        assert_eq!(all[78], (PageId::VcsShelf, "Shelf"));
        assert_eq!(all[81], (PageId::EditorFileEncodings, "File Encodings"));
        assert_eq!(all[82], (PageId::EditorInspections, "Inspections"));
        assert_eq!(all[87], (PageId::VcsSvn, "Subversion"));
        // then Code Style, Other File Types and the 94 language pages.
        assert_eq!(all[88], (PageId::Flutter, "Flutter"));
        assert_eq!(all[89], (PageId::Markdown, "Markdown"));
        assert_eq!(all[90], (PageId::JsonSchemas, "JSON Schema Mappings"));
        assert_eq!(all[91], (PageId::LanguagesServers, "Language Servers"));
        assert_eq!(all[92], (PageId::Prettier, "Prettier"));
        assert_eq!(all[104], (PageId::TypeScript, "TypeScript"));
        assert_eq!(all[105], (PageId::Zig, "Zig"));
        assert_eq!(all[106], (PageId::EditorCodeStyle, "Code Style"));
        assert_eq!(all[107], (PageId::EditorCodeStyleOther, "Other File Types"));
        assert_eq!(all[108], (PageId::CodeStyleLanguage(0), "Arduino"));
        assert_eq!(all[201], (PageId::CodeStyleLanguage(93), "Zig"));
        assert_eq!(search_pages(""), all, "an empty query keeps every page");
        let hits = search_pages("editor");
        // Title match plus row-label matches (spec.ts:77 the label filter):
        // the Editor and Editor Tabs titles, General's "Enable drag-and-drop
        // functionality in editor", Database's and VcsConfirmation's
        // "Open diff as editor tab", File Colors' "Use in editor tabs",
        // Code Style's "Enable EditorConfig support", Settings Sync's
        // "Editor" sync row and Appearance's "Editor" antialiasing row.
        assert_eq!(
            hits.len(),
            9,
            "editor finds the editor-titled pages, the pages with an editor-label row and File Colors"
        );
        assert!(hits.contains(&(PageId::Editor, "Editor")));
        assert!(hits.contains(&(PageId::EditorGeneral, "General")));
        assert!(hits.contains(&(PageId::EditorGeneralEditorTabs, "Editor Tabs")));
        assert!(hits.contains(&(PageId::Database, "Database")));
        assert!(hits.contains(&(PageId::VcsConfirmation, "Confirmation")));
        assert!(hits.contains(&(PageId::FileColors, "File Colors")));
        assert!(hits.contains(&(PageId::SettingsSync, "Settings Sync")));
        assert!(hits.contains(&(PageId::Appearance, "Appearance")));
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
        assert_eq!(
            search_pages("  appearance "),
            vec![
                (PageId::Appearance, "Appearance"),
                (PageId::EditorGeneralAppearance, "Appearance"),
                (PageId::SettingsSync, "Settings Sync"),
            ],
            "trimmed, case-insensitive, both appearance-titled pages plus Settings Sync's appearance row"
        );
        // A per-option search hit (spec.ts:77): a tab-limit query finds the
        // Editor Tabs page (tab limit row) and MCP Server (agent tab limit row)
        // whose titles never say it.
        assert_eq!(
            search_pages("tab limit"),
            vec![(PageId::EditorGeneralEditorTabs, "Editor Tabs"), (PageId::McpServer, "MCP Server")]
        );
        assert_eq!(search_pages("snake_case"), vec![(PageId::EditorGeneralSmartKeys, "Smart Keys")]);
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
            // languages.tsx's "python" id is a pure container page: it only
            // nests python.interpreter and python.interpreters, no rows of its own.
            if page == PageId::Python {
                assert!(active_page_rows(page).is_empty(), "the Python folder only nests");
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
    fn agents_general_page_rows_match_tools_tsx_and_round_trip() {
        // tools.tsx:977's `agents.chat` page, TS title "General", Global
        // scope (the PageSpec has no `projectScope`). Every key lives in
        // ide-core's AgentSettings, so `settings_set` persists it.
        let rows = active_page_rows(PageId::AgentsGeneral);
        assert_eq!(rows.len(), 21);
        let keys: Vec<&str> = rows.iter().map(|r| r.key).collect();
        assert_eq!(
            keys,
            [
                "agents.networkRetryWindow",
                "agents.resumeInterrupted",
                "agents.confirmTerminateOnClose",
                "agents.sendWith",
                "agents.whileRunning",
                "agents.toolCalls",
                "agents.thinking",
                "agents.expandToolOutput",
                "agents.smoothText",
                "agents.fitWindowWidth",
                "agents.showContextUsage",
                "agents.showUsageLimits",
                "agents.showCost",
                "agents.chatUseUiFont",
                "agents.chatFontFamily",
                "agents.chatFontFallback",
                "agents.chatFontSize",
                "agents.codeUseDefaultFont",
                "agents.codeFontFamily",
                "agents.codeFontFallback",
                "agents.codeFontSize",
            ]
        );
        assert!(rows.iter().all(|r| r.scope == SettingsScope::Global));
        let retry = rows.iter().find(|r| r.key == "agents.networkRetryWindow").unwrap();
        assert_eq!(retry.label, "Auto-retry window on network drop");
        assert!(matches!(retry.kind, RowKind::Enum(AGENT_NETWORK_RETRY_WINDOWS)));
        assert_eq!(retry.display_value(&Settings::default()), "1h", "the enum's default");
        assert_eq!(retry.raw("15m").as_deref(), Some("\"15m\""));
        let size = rows.iter().find(|r| r.key == "agents.chatFontSize").unwrap();
        assert!(matches!(size.kind, RowKind::Number(6.0, 72.0)));
        assert_eq!(size.display_value(&Settings::default()), "13", "agentSettings.ts:22's default");
        assert_eq!(size.raw("80"), None, "outside workflowSettings.ts:310's limit");
        let family = rows.iter().find(|r| r.key == "agents.chatFontFamily").unwrap();
        assert_eq!(family.display_value(&Settings::default()), "Inter", "agentSettings.ts:20's default");
        let mut settings = Settings::default();
        settings.agents.chat_use_ui_font = false;
        settings.agents.chat_font_size = 16;
        let use_ui = rows.iter().find(|r| r.key == "agents.chatUseUiFont").unwrap();
        assert_eq!(use_ui.display_value(&settings), "false");
        assert_eq!(size.display_value(&settings), "16");
    }

    #[test]
    fn six_new_pages_match_the_ts_rows_and_round_trip() {
        // font.tsx:257's Font page: the eight rows that lived on the Editor
        // page plus `editor.onlyMonospacedFonts` (font.tsx:73's switch).
        let font = active_page_rows(PageId::EditorFont);
        assert_eq!(font.len(), 8, "the eight rows moved from the Editor page");
        assert_eq!(font[0].key, "editor.fontFamily");
        assert_eq!(font[1].key, "editor.onlyMonospacedFonts");
        assert!(font.iter().all(|r| r.scope == SettingsScope::Project));
        let mut settings = Settings::default();
        settings.editor.only_monospaced_fonts = true;
        let row = font.iter().find(|r| r.key == "editor.onlyMonospacedFonts").unwrap();
        assert_eq!(row.display_value(&settings), "true");
        assert_eq!(row.raw("false").as_deref(), Some("false"));

        // behavior.tsx:1240-1259: Language and Region holds the locale row;
        // Date Formats (840-885) the four general.dateFormat.* rows.
        let language = active_page_rows(PageId::LanguageRegion);
        assert_eq!(language.len(), 1);
        assert_eq!(language[0].key, "appearance.locale");
        assert_eq!(language[0].scope, SettingsScope::Global);
        let dates = active_page_rows(PageId::DateFormats);
        assert_eq!(
            dates.iter().map(|r| r.key.clone()).collect::<Vec<_>>(),
            vec![
                "general.dateFormat.overrideSystem",
                "general.dateFormat.pattern",
                "general.dateFormat.use24Hour",
                "general.dateFormat.pretty",
            ]
        );
        assert!(dates.iter().all(|r| r.scope == SettingsScope::Global));
        settings.general.date_format.override_system = true;
        settings.general.date_format.use24_hour = true;
        assert_eq!(dates[0].display_value(&settings), "true", "the override switch reads the struct");
        assert_eq!(dates[2].display_value(&settings), "true");

        // spelling.tsx and languages.tsx:227 own their bodies (list
        // editors and the informational row); their row lists stay empty.
        assert!(PageId::EditorNaturalLanguages.is_self_rendered());
        assert!(PageId::EditorSpelling.is_self_rendered());
        assert!(PageId::JsonSchemas.is_self_rendered());
        assert!(active_page_rows(PageId::EditorSpelling).is_empty());
        assert!(active_page_rows(PageId::JsonSchemas).is_empty());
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

        let editor = editor_font_rows();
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
        assert_eq!(value_of("editor.tabSize"), "8");
        assert_eq!(value_of("editor.insertSpaces"), "true");
        assert_eq!(value_of("editor.formatOnSave"), "false");
        assert_eq!(value_of("editor.rainbowBrackets"), "false");
        assert_eq!(value_of("editor.rainbowBracketKinds.round"), "true");
        assert_eq!(value_of("editor.rainbowBracketKinds.square"), "true");
        assert_eq!(value_of("editor.rainbowBracketKinds.curly"), "true");
        assert_eq!(value_of("editor.rainbowBracketKinds.angle"), "false");
        assert_eq!(value_of("editor.rainbowBracketColors"), "3", "struct default 3");

        // The font rows moved to the Font page (font.tsx:257).
        let font_rows = active_page_rows(PageId::EditorFont);
        let font_value_of = |key: &str| font_rows.iter().find(|r| r.key == key).unwrap().display_value(&settings);
        assert_eq!(font_value_of("editor.fontSize"), "15.5");
        assert_eq!(font_value_of("editor.fallbackFont"), settings.editor.fallback_font);
        assert_eq!(font_value_of("editor.fontWeight"), "400");
        assert_eq!(font_value_of("editor.boldFontWeight"), "700");
        assert_eq!(font_value_of("editor.ligatures"), "false");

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
            active_page_rows(PageId::PythonInterpreter),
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
    fn editor_depth_pages_have_rows_and_round_trip_the_struct_values() {
        // The 14 general.tsx editor pages: every row reads its own struct
        // field back, and the struct the host persists round-trips the same
        // nested keys settings_set writes.
        let mut settings = Settings::default();
        settings.editor.general.wheel_zoom = true;
        settings.editor.general.wheel_zoom_scope = "all".into();
        settings.editor.general.caret_scroll = "center".into();
        settings.editor.general.strip_trailing_scope = "all".into();
        settings.editor.general.soft_wrap_files = "*.md".into();
        settings.editor.general.rich_text_copy = false;
        settings.editor.max_code_insight_file_size_mb = 20;
        settings.editor.appearance.caret_blink_period = 300;
        settings.editor.appearance.caret_movement_style = "gliding".into();
        settings.editor.appearance.line_number_mode = "relative".into();
        settings.editor.appearance.rainbow_indent_guides_fill = true;
        settings.editor.show_whitespace = true;
        settings.editor.appearance.distraction_free_width = 120;
        settings.editor.breadcrumbs.placement = "top".into();
        settings.editor.completion.case_sensitivity = "all".into();
        settings.editor.completion.insert_on_special_keys = true;
        settings.editor.completion.documentation_delay = 250;
        settings.editor.completion.parameter_info_delay = 500;
        settings.editor.auto_import.imports_on_paste = ide_core::editor_settings::ImportsOnPaste::Never;
        settings.editor.folding.outline_visibility = ide_core::editor_settings::FoldingOutlineVisibility::Always;
        settings.editor.folding.doc_comments = true;
        settings.editor.tabs.placement = "bottom".into();
        settings.editor.tabs.one_row_overflow = "squeeze".into();
        settings.editor.tabs.tab_limit = 10;
        settings.editor.tabs.closing_policy = "unchanged".into();
        settings.editor.tabs.activate_on_close = "mru".into();
        settings.editor.inline_completion.only_on_pause = true;
        settings.editor.inline_completion.pause_ms = 300;
        settings.editor.smart_keys.camel_humps = true;
        settings.editor.smart_keys.line_paste_mode = "trim".into();
        settings.editor.smart_keys.backspace_unindent = "nearest".into();
        settings.editor.smart_keys.reformat_on_paste = "indentBlock".into();
        settings.editor.smart_keys.cycle_case.kebab = false;
        settings.editor.code_editing.quick_doc_delay = 300;
        settings.editor.code_editing.sticky_lines_max = 3;
        settings.editor.inlay.code_vision_usages_position = ide_core::editor_settings::CodeVisionPosition::Right;
        settings.editor.inlay.other = false;
        settings.editor.show_gutter_icons = false;

        let check = |page: PageId, expect: &[(&str, &str)]| {
            let rows = active_page_rows(page);
            assert!(!rows.is_empty(), "{} has rows", page.title());
            for (key, wanted) in expect {
                let row = rows.iter().find(|r| r.key == *key).unwrap_or_else(|| panic!("missing {key}"));
                assert_eq!(row.display_value(&settings), *wanted, "{}", key);
            }
        };
        check(
            PageId::EditorGeneral,
            &[
                ("editor.general.wheelZoom", "true"),
                ("editor.general.wheelZoomScope", "all"),
                ("editor.general.caretScroll", "center"),
                ("editor.general.stripTrailingScope", "all"),
                ("editor.general.softWrapFiles", "*.md"),
                ("editor.maxCodeInsightFileSizeMb", "20"),
            ],
        );
        check(
            PageId::EditorGeneralAutoImport,
            &[("editor.autoImport.importsOnPaste", "never"), ("editor.autoImport.addUnambiguous", "false")],
        );
        check(
            PageId::EditorGeneralAppearance,
            &[
                ("editor.appearance.caretBlinkPeriod", "300"),
                ("editor.appearance.caretMovementStyle", "gliding"),
                ("editor.appearance.lineNumberMode", "relative"),
                ("editor.appearance.rainbowIndentGuidesFill", "true"),
                ("editor.showWhitespace", "true"),
                ("editor.appearance.distractionFreeWidth", "120"),
            ],
        );
        check(
            PageId::EditorGeneralBreadcrumbs,
            &[("editor.breadcrumbs.show", "true"), ("editor.breadcrumbs.placement", "top")],
        );
        check(
            PageId::EditorGeneralCodeCompletion,
            &[
                ("editor.completion.caseSensitivity", "all"),
                ("editor.completion.insertOnSpecialKeys", "true"),
                ("editor.completion.documentationDelay", "250"),
                ("editor.completion.parameterInfoDelay", "500"),
            ],
        );
        check(
            PageId::EditorGeneralCodeFolding,
            &[("editor.folding.outlineVisibility", "always"), ("editor.folding.docComments", "true")],
        );
        check(
            PageId::EditorGeneralEditorTabs,
            &[
                ("editor.tabs.placement", "bottom"),
                ("editor.tabs.oneRowOverflow", "squeeze"),
                ("editor.tabs.tabLimit", "10"),
                ("editor.tabs.closingPolicy", "unchanged"),
                ("editor.tabs.activateOnClose", "mru"),
            ],
        );
        check(PageId::EditorGeneralGutterIcons, &[("editor.showGutterIcons", "false")]);
        check(
            PageId::EditorGeneralInlineCompletion,
            &[("editor.inlineCompletion.onlyOnPause", "true"), ("editor.inlineCompletion.pauseMs", "300")],
        );
        check(PageId::EditorGeneralRichTextCopy, &[("editor.general.richTextCopy", "false")]);
        check(
            PageId::EditorGeneralSmartKeys,
            &[
                ("editor.smartKeys.camelHumps", "true"),
                ("editor.smartKeys.linePasteMode", "trim"),
                ("editor.smartKeys.backspaceUnindent", "nearest"),
                ("editor.smartKeys.reformatOnPaste", "indentBlock"),
                ("editor.smartKeys.cycleCase.kebab", "false"),
            ],
        );
        check(
            PageId::EditorGeneralStickyLines,
            &[("editor.stickyScroll", "true"), ("editor.codeEditing.stickyLinesMax", "3")],
        );
        check(
            PageId::EditorCodeEditing,
            &[
                ("editor.codeEditing.highlightUsages", "true"),
                ("editor.codeEditing.quickDocDelay", "300"),
                ("editor.codeEditing.showDiagnosticSourceOnHover", "true"),
            ],
        );
        check(
            PageId::EditorInlayHints,
            &[
                ("editor.inlayHints", "true"),
                ("editor.inlay.codeVisionUsagesPosition", "right"),
                ("editor.inlay.other", "false"),
                ("editor.inlay.jsTsTypes", "true"),
            ],
        );

        // The struct the host persists round-trips the nested keys
        // settings_set writes through its dotted-key split.
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["editor"]["general"]["wheelZoomScope"], "all");
        assert_eq!(saved["editor"]["general"]["richTextCopy"], false);
        assert_eq!(saved["editor"]["appearance"]["lineNumberMode"], "relative");
        assert_eq!(saved["editor"]["tabs"]["tabLimit"], 10);
        assert_eq!(saved["editor"]["autoImport"]["importsOnPaste"], "never");
        assert_eq!(saved["editor"]["inlay"]["other"], false);
    }

    #[test]
    fn editor_depth_enum_rows_take_only_documented_values_and_scopes_match() {
        // Every enum row encodes only the modes its struct documents.
        let imports = active_page_rows(PageId::EditorGeneralAutoImport);
        let paste = imports.iter().find(|r| r.key == "editor.autoImport.importsOnPaste").unwrap();
        assert_eq!(paste.raw("always").as_deref(), Some("\"always\""));
        assert_eq!(paste.raw("sometimes"), None);

        let folding = active_page_rows(PageId::EditorGeneralCodeFolding);
        let outline = folding.iter().find(|r| r.key == "editor.folding.outlineVisibility").unwrap();
        assert_eq!(outline.raw("hover").as_deref(), Some("\"hover\""));
        assert_eq!(outline.raw("never"), None);

        let tabs = active_page_rows(PageId::EditorGeneralEditorTabs);
        let placement = tabs.iter().find(|r| r.key == "editor.tabs.placement").unwrap();
        assert_eq!(placement.raw("left").as_deref(), Some("\"left\""));
        assert_eq!(placement.raw("middle"), None);
        let activate = tabs.iter().find(|r| r.key == "editor.tabs.activateOnClose").unwrap();
        assert_eq!(activate.raw("mru").as_deref(), Some("\"mru\""));
        assert_eq!(activate.raw("top"), None);

        let smart = active_page_rows(PageId::EditorGeneralSmartKeys);
        let unindent = smart.iter().find(|r| r.key == "editor.smartKeys.backspaceUnindent").unwrap();
        assert_eq!(unindent.raw("autoindent").as_deref(), Some("\"autoindent\""));
        assert_eq!(unindent.raw("smart"), None);

        let inlay = active_page_rows(PageId::EditorInlayHints);
        let position = inlay.iter().find(|r| r.key == "editor.inlay.codeVisionUsagesPosition").unwrap();
        assert_eq!(position.raw("right").as_deref(), Some("\"right\""));
        assert_eq!(position.raw("bottom"), None);

        // The whole editor depth group is Project scope (the TS pages'
        // projectScope), except the Global `editor.stickyScroll` row.
        for page in [
            PageId::EditorGeneral,
            PageId::EditorGeneralAutoImport,
            PageId::EditorGeneralAppearance,
            PageId::EditorGeneralBreadcrumbs,
            PageId::EditorGeneralCodeCompletion,
            PageId::EditorGeneralCodeFolding,
            PageId::EditorGeneralEditorTabs,
            PageId::EditorGeneralGutterIcons,
            PageId::EditorGeneralInlineCompletion,
            PageId::EditorGeneralRichTextCopy,
            PageId::EditorGeneralSmartKeys,
            PageId::EditorGeneralStickyLines,
            PageId::EditorCodeEditing,
            PageId::EditorInlayHints,
        ] {
            assert!(
                active_page_rows(page)
                    .iter()
                    .all(|row| row.key == "editor.stickyScroll" || row.scope == SettingsScope::Project),
                "{} rows are Project scoped",
                page.title()
            );
        }
    }

    #[test]
    fn language_enum_rows_take_only_documented_values_and_scopes_match() {
        let rows = active_page_rows(PageId::PythonInterpreter);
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
        assert!(python_rows().is_empty());
        assert!(python_dependencies_rows().iter().all(|row| row.scope == SettingsScope::Project));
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

    #[test]
    fn vcs_commit_rows_cover_every_commit_settings_key() {
        // vcs.tsx:910-986: the Commit page's plain rows and the custom
        // components' keys (MessageLimits, CommitAgentRows,
        // AgentInstructionsRow, CommitChecks) ride the same ids.
        let rows = vcs_commit_rows();
        let keys: Vec<&str> = rows.iter().map(|r| r.key).collect();
        assert_eq!(
            keys,
            vec![
                "vcs.commit.nonModal",
                "vcs.commit.includeChangesByDefault",
                "vcs.commit.clearInitialMessage",
                "vcs.commit.commitAllWhenNothingStaged",
                "vcs.commit.blankLineAfterSubject",
                "vcs.commit.limitSubject",
                "vcs.commit.subjectLimit",
                "vcs.commit.limitBody",
                "vcs.commit.bodyLimit",
                "vcs.commit.showRightMargin",
                "vcs.commit.wrapAtMargin",
                "vcs.commit.agentButton",
                "vcs.commit.agent",
                "vcs.commit.agentModel",
                "vcs.commit.agentEffort",
                "vcs.commit.agentInstructions",
                "vcs.commit.analyzeCode",
                "vcs.commit.checkTodo",
                "vcs.commit.cleanup",
                "vcs.commit.fixOnCommit",
                "vcs.commit.reformat",
                "vcs.commit.optimizeImports",
                "vcs.commit.postponeSlowChecks",
            ]
        );
        // Every row reads a real value, never the "Default" fallback.
        let settings = Settings::default();
        for row in &rows {
            assert_ne!(row.display_value(&settings), "Default", "{}", row.key);
        }
        // The message limits carry the reference's bounds
        // (workflowSettings.ts:299 messageLimit min 20 max 500).
        let subject_limit = rows.iter().find(|r| r.key == "vcs.commit.subjectLimit").unwrap();
        assert_eq!(subject_limit.kind, RowKind::Number(20.0, 500.0));
    }
}
