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
    VersionControl,
    Terminal,
    Database,
    McpServer,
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
        }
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
        (PageId::VersionControl, "Version Control"),
        (PageId::Terminal, "Terminal"),
        (PageId::Database, "Database"),
        (PageId::McpServer, "MCP Server"),
    ]
}

/// Filters the page list by a search query, case-insensitive, prefix-free
/// (substring on the title). Empty query keeps the whole list.
pub fn search_pages(query: &str) -> Vec<(PageId, &'static str)> {
    let q = query.trim().to_ascii_lowercase();
    page_list().into_iter().filter(|(_, title)| q.is_empty() || title.to_ascii_lowercase().contains(&q)).collect()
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

/// The rows the active page shows. The Keymap page is not row-shaped (no
/// single settings value per row; its tree edits `keymap`, `keymapOverrides`
/// and `customKeymaps` together), so it owns no rows — settings/mod.rs
/// renders its custom body instead.
pub fn active_page_rows(page: PageId) -> Vec<SettingsRow> {
    match page {
        PageId::Appearance => appearance_rows(),
        PageId::Behavior => behavior_rows(),
        PageId::Keymap => vec![],
        PageId::Editor => editor_rows(),
        PageId::VersionControl => version_control_rows(),
        PageId::Terminal => terminal_rows(),
        PageId::Database => database_rows(),
        PageId::McpServer => mcp_server_rows(),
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

/// The Behavior page rows. Only keys the backend persists and reads back;
/// `general.openProjectIn` and `defaultProjectDirectory` shape the Open…
/// dialog the host still owns, `saveOnIdle`/`autoSave`/`syncOnFocus` are
/// the host's save loops, `powerSaveMode` gates its background features.
/// Reference rows left out because nothing in this port reads them:
/// `general.dateFormat.*`, `general.autoCheckUpdates`, `general.updateSource`,
/// `general.showWhatsNewAfterUpdate`, `files.trimTrailingWhitespace`,
/// `files.ensureFinalNewline`, `files.localHistoryDays/MaxMb`.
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
    ]
}

/// The Version Control page rows. The shell's VCS pane and the host's git
/// hook read `vcs.git.enabled`; `vcs.git.executable` picks the git the host
/// runs (ide-host/src/lib.rs:865). The reference's other vcs.* rows map to
/// features this port has no surface for (changelists, shelf, confirmations,
/// history limits, issue navigation, mappings, svn) and would be lies.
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
            8,
            "Appearance, Behavior, Keymap, Editor, Version Control, Terminal, Database, MCP Server"
        );
        assert_eq!(all[0], (PageId::Appearance, "Appearance"));
        assert_eq!(all[1], (PageId::Behavior, "Behavior"));
        assert_eq!(all[2], (PageId::Keymap, "Keymap"));
        assert_eq!(all[3], (PageId::Editor, "Editor"));
        assert_eq!(all[4], (PageId::VersionControl, "Version Control"));
        assert_eq!(all[5], (PageId::Terminal, "Terminal"));
        assert_eq!(all[6], (PageId::Database, "Database"));
        assert_eq!(all[7], (PageId::McpServer, "MCP Server"));

        assert_eq!(search_pages(""), all, "an empty query keeps every page");
        let hits = search_pages("editor");
        assert_eq!(hits, vec![(PageId::Editor, "Editor")]);
        assert_eq!(search_pages("version control"), vec![(PageId::VersionControl, "Version Control")]);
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
            // The Keymap page owns a custom body, not rows.
            if page == PageId::Keymap {
                assert!(active_page_rows(page).is_empty(), "Keymap has no settings rows");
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
}
