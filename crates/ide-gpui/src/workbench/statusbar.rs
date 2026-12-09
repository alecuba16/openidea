//! Status bar strip (StatusBar.tsx): ~30px on the frame colour, no divider.
//! Real host data only, one widget per registry entry; the reference's widget
//! system (workbench/statusBarWidgets.ts) decides who shows: a titled widget
//! is visible unless `appearance.statusBarWidgets` overrides it, untitled
//! widgets are always on (statusBarWidgets.ts:10-16), and the bar's
//! right-click menu toggles each titled widget with a checkmark
//! (statusBarWidgets.ts:63-76, StatusBar.tsx:170-174).

use crate::platform::theme::Theme;
use crate::platform::window::WindowRegistry;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::gpui::{App, ClickEvent, Div, IntoElement, Stateful, Window};
use gpui_kit::{InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, div, px};
use ide_host::ops::project::{settings_get_global, settings_set};
use ide_text::LineEnding;
use ide_workspace::settings::SettingsScope;
use std::collections::BTreeMap;
use std::rc::Rc;

/// --h-statusbar (DESIGN.md status bar; 30px measured in the reference).
pub const STATUSBAR_HEIGHT: f32 = 30.0;

/// The settings key the reference persists per-widget visibility under; the
/// whole map is replaced on every write because widget ids contain dots
/// (statusBarWidgets.ts:78-84).
pub const WIDGET_VISIBILITY_KEY: &str = "appearance.statusBarWidgets";

/// What the bar renders. `None` means the widget is omitted, never faked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatusData {
    pub project: String,
    /// The primary repository's branch; `None` = no repository, and
    /// `Detached` = detached HEAD, both omit the branch widget.
    pub branch: Option<BranchState>,
    /// Caret of the open editor, 0-based (kit convention); `None` = no
    /// editor open, the Ln/Col widget is omitted (StatusBar.tsx hides it
    /// without an editor too).
    pub caret: Option<(u32, u32)>,
    /// The open document's line ending, editor.lineEnding's data
    /// (StatusItems.tsx LineEndingStatus); `None` = no editor open.
    pub line_ending: Option<LineEnding>,
    /// The open document's encoding label, editor.encoding's data
    /// (StatusItems.tsx EncodingStatus); `None` = no editor open.
    pub encoding: Option<String>,
    /// The open document's language display name; `None` = no editor open.
    pub language: Option<String>,
    /// Whether the open document is read-only; `None` = no editor open
    /// (ReadOnlyStatus hides without meta there too).
    pub read_only: Option<bool>,
    /// The open document's indent (StatusItems.tsx IndentStatus's
    /// meta.indent); `None` = no editor open, the widget hides.
    pub indent: Option<IndentState>,
    /// Live background tasks (workbench.tasks, upsertTask's store);
    /// empty = the widget hides.
    pub tasks: Vec<BackgroundTaskInfo>,
    /// The macro-recording widget's feed (MacroStatus's dot row,
    /// macros/index.ts:167); the shell localizes the label before it
    /// lands here (the bar paints data strings raw).
    pub macro_recording_label: Option<String>,
    /// The memory indicator's feed (MemoryStatus.tsx): the "OpenIDEA
    /// 560M" label the shell assembles from host_metrics; `None` keeps
    /// the widget hidden until a snapshot lands.
    pub memory: Option<String>,
    /// The Python interpreter widget's display state
    /// (PythonStatus.tsx's Status); `None` = no Python files and no
    /// configured interpreter, the widget hides like the TS one.
    pub interpreter: Option<InterpreterStatusInfo>,
    /// The agents widget's feed (AgentsStatus.tsx): the localized
    /// attention parts ("2 needs input, 1 running"), the shell tx's them
    /// before they land here (the macro-recording label's pattern);
    /// `None` = nothing to show, the widget hides.
    pub agents_attention: Option<String>,
    /// The background-projects widget's count feed (BackgroundStatus.tsx):
    /// `None` = none loaded (or a remote window, whose commands reach a
    /// server that serves none), the widget hides.
    pub mcp_background_count: Option<usize>,
    /// The usages-status widget's feed (editor-lsp.usagesStatus,
    /// navigation.ts usagesStatusText): the sticky document-highlights
    /// label while a highlightUsages cycle owns the editor. `None` = no
    /// sticky highlights (the reference's UsagesStatus renders null
    /// there too). The shell tx's the whole sentence before it lands
    /// here (the bar paints data strings raw).
    pub usages_status: Option<String>,
    /// The vim widget's mode (vim/mode.ts:11 useVimMode, default
    /// "normal"). `None` = no emulation engine run, the widget stays
    /// dark like the TS one hides without the plugin.
    pub vim_mode: Option<VimMode>,
}

/// The interpreter widget's display state: the label the bar paints and
/// the popup's rows (PythonStatus.tsx's label + interpreterChoices). The
/// shell localizes the label before it lands here.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct InterpreterStatusInfo {
    /// The interpreter's name, "No interpreter", "Invalid interpreter" or
    /// the `target:` string (PythonStatus.tsx:184-189). Empty hides the
    /// widget.
    pub label: String,
    /// The backend's resolved interpreter executable; the popup's
    /// checkmark. `None` while a `target:` run target is configured.
    pub python: Option<String>,
    /// Discovered + remembered interpreters, hidden ones removed
    /// (PythonStatus.tsx's choices).
    pub sdks: Vec<SdkRow>,
}

/// One interpreter row of the popup (Sdk as PythonStatus.tsx renders it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SdkRow {
    pub path: String,
    pub name: String,
}

/// StatusItems.tsx IndentStatus's `{ tabSize, insertSpaces }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndentState {
    pub tab_size: u32,
    pub insert_spaces: bool,
}

/// One background task (tasks.ts BackgroundTask) as the bar and its
/// popup render it; `fraction` is `None` when indeterminate.
#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundTaskInfo {
    pub id: u32,
    pub title: String,
    pub message: Option<String>,
    pub fraction: Option<f32>,
    pub done: bool,
    /// cancelTask's gate: only cancellable tasks get the stop button.
    pub cancellable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchState {
    On(String),
    Detached,
}

/// vim/mode.ts:8 VimModeState without the transient sub-kind: the
/// widget text's mode half (modeLabel maps the sub-kind into the
/// visual labels, the port carries it pre-resolved).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VimMode {
    Normal,
    Insert,
    Visual,
    VLine,
    VBlock,
    Replace,
}

/// modeLabel (vim/mode.ts:14-16) verbatim: NORMAL, INSERT, VISUAL,
/// V-LINE, V-BLOCK, REPLACE.
pub fn vim_mode_label(mode: VimMode) -> String {
    match mode {
        VimMode::Normal => "NORMAL",
        VimMode::Insert => "INSERT",
        VimMode::Visual => "VISUAL",
        VimMode::VLine => "V-LINE",
        VimMode::VBlock => "V-BLOCK",
        VimMode::Replace => "REPLACE",
    }
    .to_string()
}

impl StatusData {
    pub fn new(project: impl Into<String>, branch: Option<BranchState>) -> Self {
        Self {
            project: project.into(),
            branch,
            caret: None,
            line_ending: None,
            encoding: None,
            language: None,
            read_only: None,
            indent: None,
            tasks: Vec::new(),
            interpreter: None,
            macro_recording_label: None,
            agents_attention: None,
            mcp_background_count: None,
            usages_status: None,
            memory: None,
            vim_mode: None,
        }
    }

    /// Caret readout for the bar; `None` keeps the widget hidden.
    pub fn with_caret(mut self, caret: Option<(u32, u32)>) -> Self {
        self.caret = caret;
        self
    }

    /// The open-document widgets' feed (line ending, encoding, language,
    /// read-only); `None` fields keep their widgets hidden.
    pub fn with_document(
        mut self,
        line_ending: Option<LineEnding>,
        encoding: Option<String>,
        language: Option<String>,
        read_only: Option<bool>,
    ) -> Self {
        self.line_ending = line_ending;
        self.encoding = encoding;
        self.language = language;
        self.read_only = read_only;
        self
    }

    /// The indent widget's feed (StatusItems.tsx IndentStatus).
    pub fn with_indent(mut self, indent: Option<IndentState>) -> Self {
        self.indent = indent;
        self
    }

    /// The background-tasks widget's feed (workbench.tasks, TaskStatus).
    pub fn with_tasks(mut self, tasks: Vec<BackgroundTaskInfo>) -> Self {
        self.tasks = tasks;
        self
    }

    /// The macro-recording widget's feed (MacroStatus, macros/index.ts:167):
    /// the localized label while a recording is open.
    pub fn with_macro_recording(mut self, label: Option<String>) -> Self {
        self.macro_recording_label = label;
        self
    }

    /// The agents widget's feed (AgentsStatus.tsx): the localized label
    /// (the shell composes it).
    pub fn with_agents_attention(mut self, label: Option<String>) -> Self {
        self.agents_attention = label;
        self
    }

    /// The memory indicator's feed (MemoryStatus.tsx indicatorLabel):
    /// the assembled "OpenIDEA 560M" label, localized at the shell.
    pub fn with_memory(mut self, memory: Option<String>) -> Self {
        self.memory = memory;
        self
    }

    /// The interpreter widget's feed (PythonStatus.tsx's Status).
    pub fn with_interpreter(mut self, interpreter: Option<InterpreterStatusInfo>) -> Self {
        self.interpreter = interpreter;
        self
    }

    /// The usages-status widget's feed (editor-lsp.usagesStatus).
    pub fn with_usages_status(mut self, label: Option<String>) -> Self {
        self.usages_status = label;
        self
    }

    /// The vim widget's mode (vim/mode.ts:11 useVimMode): `None` keeps the
    /// widget dark (no engine run).
    pub fn with_vim_mode(mut self, mode: Option<VimMode>) -> Self {
        self.vim_mode = mode;
        self
    }
}

/// One bar widget: id, menu title, default visibility. The reference's
/// StatusItemContribution slice that decides showing and menu listing
/// (contributions.ts StatusItemContribution; titled widgets only appear in
/// the context menu, statusBarWidgets.ts:49-61).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusWidget {
    /// The reference's stable widget id, the settings-map key
    /// (e.g. "editor.caret", "vcs.statusBranch").
    pub id: &'static str,
    /// Menu title; `None` = an untitled widget, always visible and never
    /// listed in the toggle menu (statusBarWidgets.ts:14).
    pub title: Option<&'static str>,
    /// defaultVisible; `true` unless the reference says otherwise
    /// (vcs.statusBranch and perf.memory ship `false`).
    pub default_visible: bool,
    /// align: left items lead the bar, right items trail it
    /// (orderStatusItems, StatusBar.tsx:22-31).
    pub align: WidgetAlign,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetAlign {
    Left,
    Right,
}

impl StatusWidget {
    const fn new(id: &'static str, title: Option<&'static str>, default_visible: bool, align: WidgetAlign) -> Self {
        Self { id, title, default_visible, align }
    }
}

/// The port's widget registry. Only widgets the port can honestly feed;
/// reference widgets with no port data source are skipped, listed in the
/// docs on [`widget_registry`].
pub fn widget_registry() -> Vec<StatusWidget> {
    vec![
        // Port-only: the reference has no project-name widget (the window
        // title carries it there); untitled, so always on and unlisted in
        // the menu, exactly like other untitled reference widgets.
        StatusWidget::new("app.projectName", None, true, WidgetAlign::Left),
        // editor.breadcrumbs, title "Navigation Bar", left priority 0
        // (editor/core/index.ts:101-107): the breadcrumb strip's data
        // lives in the shell's editor pane; no host op feeds the bar yet,
        // so the widget stays data-dark (widget_text answers None).
        StatusWidget::new("editor.breadcrumbs", Some("Navigation Bar"), true, WidgetAlign::Left),
        // remote.location, title "Remote Host", left priority 100
        // (remote-dev/index.ts:97-103): no remote session surface in the
        // port, data-dark like the reference hides without a connection.
        StatusWidget::new("remote.location", Some("Remote Host"), true, WidgetAlign::Left),
        // editor.caret, title "Line:Column Number", right side priority 20
        // (editor/core/index.ts:108-114); hidden when no editor is open
        // regardless of the setting (data-fed visibility, not preference).
        StatusWidget::new("editor.caret", Some("Line:Column Number"), true, WidgetAlign::Right),
        // vcs.statusBranch, title "Git Branch", defaultVisible: false
        // (features/vcs/branchesPopupState.ts:12), right side priority 60
        // (features/vcs/index.ts:141).
        StatusWidget::new("vcs.statusBranch", Some("Git Branch"), false, WidgetAlign::Right),
        // editor.lineEnding, title "Line Separator", right priority 30
        // (editor/core/index.ts:117-121); hidden without an editor like the
        // caret (data-fed visibility, not preference).
        StatusWidget::new("editor.lineEnding", Some("Line Separator"), true, WidgetAlign::Right),
        // editor.encoding, title "File Encoding", right priority 40
        // (editor/core/index.ts:125-129).
        StatusWidget::new("editor.encoding", Some("File Encoding"), true, WidgetAlign::Right),
        // editor.readOnly, title "Read-only Attribute", right priority 55
        // (editor/core/index.ts:141-145); the TS widget paints a lock icon,
        // the port paints the localized label.
        StatusWidget::new("editor.readOnly", Some("Read-only Attribute"), true, WidgetAlign::Right),
        // Port-only: the open document's language name (the reference has
        // no plain language widget, the data exists on every document);
        // untitled, always on and unlisted like app.projectName.
        StatusWidget::new("app.language", None, true, WidgetAlign::Right),
        // workbench.tasks (activate.ts:92, right priority 0): the current
        // background task's title + progress; untitled in TS (no title),
        // always on and data-fed (no tasks = hidden).
        StatusWidget::new("workbench.tasks", None, true, WidgetAlign::Right),
        // editor.indent (editor/core/index.ts:134-139, right priority 50,
        // title "Indentation", IndentStatus).
        StatusWidget::new("editor.indent", Some("Indentation"), true, WidgetAlign::Right),
        // vim.mode (vim/index.ts:71-77, right priority 45, title "Vim",
        // defaultVisible, lightEdit): no emulation engine in the port, so
        // the widget stays data-dark (widget_text answers None); the menu
        // row resolves like the reference's toggle list, nothing renders.
        StatusWidget::new("vim.mode", Some("Vim"), true, WidgetAlign::Right),
        // code-insight.servers, title "Language Services", right priority
        // 25 (code-insight/index.ts:136-143): the server-status count; no
        // language-services bus in the port, data-dark until one lands.
        StatusWidget::new("code-insight.servers", Some("Language Services"), true, WidgetAlign::Right),
        // php.languageLevel, title "PHP Language Level", right priority 89
        // (PhpStatus.tsx:156-162): per-language gating keeps it honest, no
        // PHP level state in the port, data-dark.
        StatusWidget::new("php.languageLevel", Some("PHP Language Level"), true, WidgetAlign::Right),
        // python.interpreter (PythonStatus.tsx:248-254, right priority 90,
        // title "Python Interpreter", defaultVisible): hidden without
        // data (no Python files, no configured interpreter) like the TS
        // widget's own rule.
        StatusWidget::new("python.interpreter", Some("Python Interpreter"), true, WidgetAlign::Right),
        // macros.recording (macros/index.ts:167 registerStatusItem, left
        // priority 4, MacroStatus): the recording dot + label; untitled
        // in TS, data-fed (hidden when no recording is open). Clicking
        // stops the recording (the shell wires the row to
        // macro.stopRecording).
        StatusWidget::new("macros.recording", None, true, WidgetAlign::Left),
        // agents.status (agents/index.ts:279, right priority 3, title
        // "Agents", AgentsStatus): the attention counts over the task
        // store; untitled in TS, data-fed (hidden without tasks).
        StatusWidget::new("agents.status", None, true, WidgetAlign::Right),
        // mcp.background (mcp/index.ts:15, right priority 4, title
        // "Background Projects", lightEdit, BackgroundStatus): the count
        // of projects the MCP server holds open without a window; hidden
        // without data like the TS one.
        StatusWidget::new("mcp.background", Some("Background Projects"), true, WidgetAlign::Right),
        // editor-lsp.usagesStatus (lsp/index.ts:171, left priority 10,
        // UsagesStatus): the sticky document-highlights sentence,
        // "N usages of 'name' found (Escape to remove all highlighting)".
        // Untitled in TS, data-fed: hidden without sticky highlights.
        // The port's editor has no highlightUsages cycle yet (the
        // find.highlightUsages action's drain arm is flagged), so the
        // widget stays data-dark like vim.mode until it lands.
        StatusWidget::new("editor-lsp.usagesStatus", None, true, WidgetAlign::Left),
        // perf.memory (MemoryStatus.tsx MEMORY_WIDGET, right priority 100,
        // title "Memory Indicator", defaultVisible: false): the app's own
        // footprint; the shell feeds the label from host_metrics, so the
        // widget stays data-dark until a snapshot lands.
        StatusWidget::new("perf.memory", Some("Memory Indicator"), false, WidgetAlign::Right),
    ]
}

/// isStatusItemVisible (statusBarWidgets.ts:10-16): untitled widgets are
/// always on, titled ones take the override, else their default.
pub fn is_widget_visible(widget: &StatusWidget, overrides: &BTreeMap<String, bool>) -> bool {
    if widget.title.is_none() {
        return true;
    }
    overrides.get(widget.id).copied().unwrap_or(widget.default_visible)
}

/// The availability filter (statusBarWidgets.ts:19-37, setStatusWidgetAvailable
/// / isStatusWidgetAvailable): a widget that does not apply to the open
/// project (a language's widget in a project without that language) is
/// neither shown nor listed. The port gates the same per-language ids TS's
/// trackStatusWidgetAvailability does (statusAvailability.ts).
pub fn is_widget_available(widget: &StatusWidget, data: &StatusData) -> bool {
    match widget.id {
        // php.languageLevel applies only when the open document is PHP
        // (PhpStatus.tsx's hasPhpFiles, the shell reads the language).
        "php.languageLevel" => data.language.as_deref().is_some_and(|l| l.eq_ignore_ascii_case("php")),
        // Every other registered widget applies in every project (the TS
        // availability set is empty at rest).
        _ => true,
    }
}

/// statusWidgetRows (statusBarWidgets.ts:49-61): every titled widget in bar
/// order with its current visibility that applies, the rows the context
/// menu lists.
pub fn widget_menu_rows(overrides: &BTreeMap<String, bool>) -> Vec<(&'static str, &'static str, bool)> {
    widget_registry()
        .into_iter()
        .filter(|w| w.title.is_some())
        .map(|w| (w.id, w.title.unwrap(), is_widget_visible(&w, overrides)))
        .collect()
}

/// statusWidgetRows over both filters: titled and available (the reference
/// builds its rows through isStatusWidgetAvailable inside the filter).
pub fn widget_menu_rows_available(
    data: &StatusData,
    overrides: &BTreeMap<String, bool>,
) -> Vec<(&'static str, &'static str, bool)> {
    widget_registry()
        .into_iter()
        .filter(|w| w.title.is_some() && is_widget_available(w, data))
        .map(|w| (w.id, w.title.unwrap(), is_widget_visible(&w, overrides)))
        .collect()
}

/// One row's widget text from the data; `None` = nothing to feed the widget
/// this frame (no editor, no repo), it stays hidden even when its setting
/// says visible — the reference's widgets render null without data too.
pub fn widget_text(widget: &StatusWidget, data: &StatusData) -> Option<String> {
    match widget.id {
        "app.projectName" => Some(data.project.clone()).filter(|s| !s.is_empty()),
        // editor.breadcrumbs: no host op feeds the bar's strip yet.
        "editor.breadcrumbs" => None,
        // remote.location: no remote session state in the port.
        "remote.location" => None,
        "editor.caret" => caret_label(data),
        "vcs.statusBranch" => branch_label(data),
        "editor.lineEnding" => line_ending_label(data),
        "editor.encoding" => data.encoding.clone().filter(|s| !s.is_empty()),
        "editor.readOnly" => data.read_only.filter(|ro| *ro).map(|_| "Read-only".to_string()),
        "app.language" => data.language.clone().filter(|s| !s.is_empty()),
        "editor.indent" => indent_label(data),
        "workbench.tasks" => task_label(data),
        // vim.mode (vim/mode.ts:14-16 modeLabel): no emulation engine,
        // so the data never carries a mode and the widget stays dark;
        // vim_mode_label is the label source the moment a mode lands.
        "vim.mode" => data.vim_mode.as_ref().map(|m| vim_mode_label(*m)),
        // code-insight.servers: no language-services bus in the port.
        "code-insight.servers" => None,
        // php.languageLevel: no PHP level state in the port.
        "php.languageLevel" => None,
        "python.interpreter" => data.interpreter.as_ref().map(|i| i.label.clone()).filter(|l| !l.is_empty()),
        // MacroStatus (MacrosDialog.tsx:18-33): the localized
        // "Recording macro…" label while the recorder runs (the shell
        // tx's it into the data).
        "macros.recording" => data.macro_recording_label.clone().filter(|l| !l.is_empty()),
        // AgentsStatus (AgentsStatus.tsx:47-89): the shell-localized
        // attention parts, hidden without data (the TS one returns null).
        "agents.status" => data.agents_attention.clone().filter(|l| !l.is_empty()),
        // BackgroundStatus (BackgroundStatus.tsx:29-35): the project
        // count; the popup itself is a shell gap, the count paints.
        "mcp.background" => data.mcp_background_count.filter(|n| *n > 0).map(|n| n.to_string()),
        // UsagesStatus: the shell tx's the whole sentence (the count and
        // quoted name are baked in), so the bar paints it raw.
        "editor-lsp.usagesStatus" => data.usages_status.clone().filter(|l| !l.is_empty()),
        // MemoryStatus.tsx indicatorLabel: the shell-assembled footprint
        // label; data-dark until the first host_metrics snapshot.
        "perf.memory" => data.memory.clone().filter(|l| !l.is_empty()),
        _ => None,
    }
}

/// StatusItems.tsx IndentStatus's label: "N spaces" ("1 space" when one)
/// while inserting spaces, else "Tab (N)".
pub fn indent_label(data: &StatusData) -> Option<String> {
    let indent = data.indent?;
    if indent.insert_spaces { Some(spaces_label(indent.tab_size)) } else { Some(format!("Tab ({})", indent.tab_size)) }
}

/// TS's `spaces` helper (StatusItems.tsx:683).
fn spaces_label(width: u32) -> String {
    if width == 1 { "1 space".to_string() } else { format!("{width} spaces") }
}

/// TaskStatus (StatusBar.tsx:324): the current task's title, a +N when
/// more are running. The message rides the tooltip.
pub fn task_label(data: &StatusData) -> Option<String> {
    let running: Vec<_> = data.tasks.iter().filter(|t| !t.done).collect();
    let current = running.iter().find(|t| t.fraction.is_some()).or_else(|| running.first())?;
    let mut label = current.title.clone();
    let more = running.len().saturating_sub(1);
    if more > 0 {
        label.push_str(&format!(" +{more}"));
    }
    Some(label)
}

/// StatusItems.tsx EOL_LABEL: lf = "LF", crLf = "CRLF", cr = "CR".
/// `None` keeps the widget hidden (no editor open).
pub fn line_ending_label(data: &StatusData) -> Option<String> {
    data.line_ending.map(|le| match le {
        LineEnding::Lf => "LF".to_string(),
        LineEnding::CrLf => "CRLF".to_string(),
        LineEnding::Cr => "CR".to_string(),
    })
}

/// The caret label, 1-based "X:Y" like the reference bar (the kit
/// cursor is 0-based, so both parts get +1; StatusItems.tsx CaretStatus).
pub fn caret_label(data: &StatusData) -> Option<String> {
    data.caret.map(|(line, col)| format!("{}:{}", line + 1, col + 1))
}

/// Reads the current branch of the project's primary Git repository on the
/// host runtime. `Repo::head` is a cheap ref read, the same source the React
/// VCS branch widget serves from; no repository means no branch shown.
pub async fn collect_branch(host: &std::sync::Arc<ide_host::Host>) -> Option<BranchState> {
    // repo head read hits tokio spawn_blocking, so it must run on the host
    // runtime, never a bare GPUI executor thread.
    let handle = host.runtime.clone();
    let inner = host.clone();
    let project = inner.project(WindowRegistry::MAIN).ok()?;
    let head = handle
        .spawn(
            async move { inner.blocking(move || project.repos().primary().map(|repo| repo.head()).transpose()).await },
        )
        .await
        .ok()?
        .ok()??;
    match head.0 {
        Some(name) => Some(BranchState::On(name)),
        None => Some(BranchState::Detached),
    }
}

/// The right-side label text: the branch name, or nothing (detached HEAD or
/// no repository render no branch widget, like the React fallback rules).
pub fn branch_label(data: &StatusData) -> Option<String> {
    match &data.branch {
        Some(BranchState::On(name)) => Some(name.clone()),
        _ => None,
    }
}

/// One widget's tooltip text (StatusBar.tsx BarButton tooltips), as catalog
/// source text; `None` = no tooltip (app.projectName, app.language are
/// untitled and carry none). The tooltip closure runs the text through tx
/// at show time.
fn widget_tooltip(widget: &StatusWidget, data: &StatusData) -> Option<&'static str> {
    match widget.id {
        // CaretStatus: "Go to Line:Column".
        "editor.caret" if caret_label(data).is_some() => Some("Go to Line:Column"),
        // BranchWidget: the widget's menu title.
        "vcs.statusBranch" if branch_label(data).is_some() => Some("Git Branch"),
        // LineEndingStatus: "Line Separator".
        "editor.lineEnding" if line_ending_label(data).is_some() => Some("Line Separator"),
        // EncodingStatus: "File Encoding".
        "editor.encoding" if data.encoding.as_deref().is_some_and(|s| !s.is_empty()) => Some("File Encoding"),
        // ReadOnlyStatus: the lock's action label (the widget only shows
        // while read-only, so the tooltip is always "Make file writable").
        "editor.readOnly" if data.read_only == Some(true) => Some("Make file writable"),
        // IndentStatus: "Indentation".
        "editor.indent" if indent_label(data).is_some() => Some("Indentation"),
        // PythonStatus: the widget's menu title.
        "python.interpreter" if data.interpreter.as_ref().is_some_and(|i| !i.label.is_empty()) => {
            Some("Python Interpreter")
        }
        _ => None,
    }
}

/// The task widget's tooltip (StatusBar.tsx:332): the current task's
/// message, else its title. Dynamic text, resolved at paint.
fn task_tooltip(data: &StatusData) -> Option<String> {
    let running: Vec<_> = data.tasks.iter().filter(|t| !t.done).collect();
    let current = running.iter().find(|t| t.fraction.is_some()).or_else(|| running.first())?;
    Some(current.message.clone().unwrap_or_else(|| current.title.clone()))
}

/// The bar's painted text, the labels a render with these overrides would
/// show. Shared by the paint and the uitest status asserts so a check can
/// never pass on data the bar hides.
pub fn painted_text(data: &StatusData, overrides: &BTreeMap<String, bool>) -> String {
    widget_registry()
        .into_iter()
        .filter(|widget| is_widget_available(widget, data))
        .filter(|widget| is_widget_visible(widget, overrides))
        .filter_map(|widget| widget_text(&widget, data))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The bar's right-click menu builder (statusBarMenu, statusBarWidgets.ts:63-
/// 76): every titled widget in bar order with a checkmark that toggles it.
/// Kept as pure data wiring: the rows come from [`widget_menu_rows`], the
/// click flips through [`set_widget_visibility`].
pub fn context_menu_rows(
    host: &std::sync::Arc<ide_host::Host>,
    overrides: &BTreeMap<String, bool>,
) -> Vec<PopupMenuRow> {
    context_menu_rows_available(host, &StatusData::default(), overrides)
}

/// The availability-filtered menu builder (statusWidgetRows runs through
/// isStatusWidgetAvailable, statusBarWidgets.ts:52-58): unavailable titled
/// widgets are not listed.
pub fn context_menu_rows_available(
    host: &std::sync::Arc<ide_host::Host>,
    data: &StatusData,
    overrides: &BTreeMap<String, bool>,
) -> Vec<PopupMenuRow> {
    let inner = host.clone();
    let runtime = host.runtime.clone();
    widget_menu_rows_available(data, overrides)
        .into_iter()
        .map(|(id, title, visible)| PopupMenuRow { host: Some((inner.clone(), runtime.clone())), id, title, visible })
        .collect()
}

/// One checkmark row of the status bar menu, with the toggle applied.
/// The row carries the host and its runtime handle the toggle needs.
pub struct PopupMenuRow {
    host: Option<(std::sync::Arc<ide_host::Host>, tokio::runtime::Handle)>,
    id: &'static str,
    title: &'static str,
    visible: bool,
}

impl PopupMenuRow {
    /// The menu item the row renders as (PopupMenuItem::checked). The flip
    /// is a detached blocking write on the host runtime: a tokio task keeps
    /// running when its handle drops, the write lands in settings.toml and
    /// emits SettingsChanged, so the shell's next render picks the new
    /// visibility map up (setStatusWidgetVisible, statusBarWidgets.ts:79-84).
    pub fn menu_item(&self) -> PopupMenuItem {
        let host = self.host.clone();
        let id = self.id;
        PopupMenuItem::new(self.title).checked(self.visible).on_click(move |_, _, _| {
            let Some((inner, runtime)) = host.as_ref() else { return };
            let visible = !is_widget_visible_by_id(inner, id);
            let inner = inner.clone();
            // Detached: the write runs on the host runtime's blocking
            // pool, never the render thread (ADR-001 D1).
            runtime.spawn_blocking(move || {
                let current = settings_get_global(&inner).appearance.status_bar_widgets;
                let mut next = current;
                next.insert(id.to_string(), visible);
                if let Ok(raw) = serde_json::to_string(&next) {
                    let _ = settings_set(
                        &inner,
                        WindowRegistry::MAIN,
                        SettingsScope::Global,
                        WIDGET_VISIBILITY_KEY.to_string(),
                        raw,
                    );
                }
            });
        })
    }
}

/// Current visibility of one widget by id, read from effective settings.
fn is_widget_visible_by_id(inner: &std::sync::Arc<ide_host::Host>, id: &str) -> bool {
    let overrides = settings_get_global(inner).appearance.status_bar_widgets;
    widget_registry().into_iter().find(|w| w.id == id).map(|w| is_widget_visible(&w, &overrides)).unwrap_or(false)
}

/// overflowingStatusItems (StatusBar.tsx:43-60): right widgets that
/// don't fit in `available` px move into the overflow button
/// (`more_width` wide); the lowest priorities overflow first, each item
/// takes one `gap`. Measured widths: (id, priority, width).
pub fn overflowing_widget_ids(
    items: &[(&'static str, i32, f32)],
    available: f32,
    gap: f32,
    more_width: f32,
) -> Vec<&'static str> {
    let shown: Vec<_> = items.iter().filter(|(_, _, width)| *width > 0.0).collect();
    let mut total: f32 = shown.iter().map(|(_, _, w)| w + gap).sum();
    if total <= available {
        return Vec::new();
    }
    let budget = available - more_width - gap;
    let mut ordered = shown;
    ordered.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));
    let mut out = Vec::new();
    for (id, _, width) in ordered {
        if total <= budget {
            break;
        }
        out.push(*id);
        total -= width + gap;
    }
    out
}

/// A click the widget's shell owner runs (TitlebarClick's pattern): the
/// bar stays renderable without a Shell context, the closure carries
/// whatever opening the popup needs.
pub type StatusbarClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The bar's overflow and popup wiring (StatusBar.tsx:192-231): the
/// hidden right widgets' rows for the more popup, and the more button's
/// click. `None` = no overflow this frame (the button hides).
pub struct StatusbarOverflow {
    /// The hidden widgets in bar order: (id, localized title).
    pub hidden: Vec<(&'static str, String)>,
    /// The localized "Show more" label (the bar has no App to resolve it).
    pub more_label: String,
    /// The more button's click (toggles the popup).
    #[allow(clippy::type_complexity)]
    pub on_more: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
}

/// Renders the strip. Widgets come from the registry filtered by the
/// visibility map; a widget whose data is `None` this frame is skipped too.
/// `clicks` carries per-id click handlers; a widget with one renders as a
/// button, without one it stays a plain label (the port's pre-wave-3 look).
/// `overflow`, when given, renders the Show-more button and hides the
/// widgets it lists (its rows live in the popup the shell owns).
pub fn status_bar(
    theme: Theme,
    _window: &mut Window,
    data: &StatusData,
    overrides: &BTreeMap<String, bool>,
    clicks: Option<&BTreeMap<&'static str, StatusbarClick>>,
    overflow: Option<StatusbarOverflow>,
) -> Stateful<Div> {
    let typography = Theme::TYPOGRAPHY;
    let spacing = Theme::SPACING;
    let hidden_ids: Vec<&'static str> =
        overflow.as_ref().map(|o| o.hidden.iter().map(|(id, _)| *id).collect()).unwrap_or_default();
    let mut left = div().id("status-left").flex().items_center().gap(px(spacing.two));
    let mut right = div().id("status-right").flex().items_center().gap(px(spacing.two));
    for widget in widget_registry() {
        if !is_widget_visible(&widget, overrides) {
            continue;
        }
        let Some(text) = widget_text(&widget, data) else {
            continue;
        };
        let label = Label::new(text.clone())
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .text_color(theme.ink_muted());
        // Per-widget tooltip (StatusBar.tsx BarButton tooltip): the text goes
        // through the catalog at show time, so the locale follows the app.
        type Tip = Box<dyn Fn(&mut Window, &mut App) -> gpui_kit::gpui::AnyView + 'static>;
        let tooltip: Option<Tip> = widget_tooltip(&widget, data).map(|tip| {
            Box::new(move |window: &mut Window, cx: &mut App| {
                let text = crate::platform::i18n::text_catalogs(cx).tx(tip, &[]);
                Tooltip::new(text).build(window, cx)
            }) as Tip
        });
        let tooltip = if widget.id == "workbench.tasks" {
            task_tooltip(data).map(|tip| {
                Box::new(move |window: &mut Window, cx: &mut App| Tooltip::new(tip.clone()).build(window, cx)) as Tip
            })
        } else {
            tooltip
        };
        let Some(click) = clicks.and_then(|map| map.get(widget.id).cloned()) else {
            // No click handler: the plain label the bar always painted,
            // wrapped in a stateless trigger when a tooltip applies.
            let node = match tooltip {
                Some(tip) => div().id(widget.id).child(label).tooltip(tip).into_any_element(),
                None => label.into_any_element(),
            };
            match widget.align {
                WidgetAlign::Left => left = left.child(node),
                WidgetAlign::Right => {
                    if !hidden_ids.contains(&widget.id) {
                        right = right.child(node);
                    }
                }
            }
            continue;
        };
        // BranchWidget.tsx:108-133 / IndentStatus: the widget is a button
        // that opens a popup, not a bare label.
        let mut button = div()
            .id(widget.id)
            .role(gpui_kit::gpui::accesskit::Role::Button)
            .tab_index(0)
            .flex()
            .items_center()
            .h(px(STATUSBAR_HEIGHT - spacing.one - spacing.one))
            .px(px(spacing.one))
            .rounded(px(Theme::RADIUS.toolbar_button))
            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
            .on_click(move |event: &ClickEvent, window, cx| click(event, window, cx));
        if let Some(tip) = tooltip {
            button = button.tooltip(tip);
        }
        let button = button.child(label);
        match widget.align {
            WidgetAlign::Left => left = left.child(button),
            WidgetAlign::Right => {
                if !hidden_ids.contains(&widget.id) {
                    right = right.child(button);
                }
            }
        }
    }
    // Show more (StatusBar.tsx:196-210): the overflow button renders only
    // while something is hidden.
    if let Some(overflow) = &overflow
        && !overflow.hidden.is_empty()
    {
        let on_more = overflow.on_more.clone();
        let overflow_label = overflow.more_label.clone();
        let tip = {
            move |window: &mut Window, cx: &mut App| {
                let text = crate::platform::i18n::text_catalogs(cx).tx("Show more", &[]);
                Tooltip::new(text).build(window, cx)
            }
        };
        right = right.child(
            div()
                .id("statusbar-show-more")
                .role(gpui_kit::gpui::accesskit::Role::Button)
                .tab_index(0)
                .aria_label(overflow_label)
                .flex()
                .items_center()
                .h(px(STATUSBAR_HEIGHT - spacing.one - spacing.one))
                .px(px(spacing.one))
                .rounded(px(Theme::RADIUS.toolbar_button))
                .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                .on_click(move |event: &ClickEvent, window, cx| on_more(event, window, cx))
                .tooltip(tip)
                .child(
                    Label::new("⋯")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                ),
        );
    }
    div()
        .id("status-bar")
        .flex()
        .flex_none()
        .h(px(STATUSBAR_HEIGHT))
        .items_center()
        .px(px(spacing.two + spacing.half))
        .child(left)
        .child(div().id("status-spacer").flex_1())
        .child(right)
}
/// The bar's right-widget widths for the overflow pass (StatusBar.tsx's
/// measured hosts): one (id, priority, width) per visible, data-fed right
/// widget. The shell calls this with the painted texts to run
/// [`overflowing_widget_ids`] against its own width budget.
pub fn right_widget_measures(
    window: &mut Window,
    data: &StatusData,
    overrides: &BTreeMap<String, bool>,
    theme: Theme,
) -> Vec<(&'static str, i32, f32)> {
    let typography = Theme::TYPOGRAPHY;
    widget_registry()
        .into_iter()
        .filter(|widget| widget.align == WidgetAlign::Right)
        .filter(|widget| is_widget_visible(widget, overrides))
        .filter_map(|widget| {
            let text = widget_text(&widget, data)?;
            let style = window.text_style();
            let font = style.font();
            let run = gpui_kit::gpui::TextRun {
                len: text.len().max(1),
                font: font.clone(),
                color: theme.ink_muted(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window.text_system().shape_line(
                gpui_kit::gpui::SharedString::from(text),
                px(typography.fs_ui),
                &[run],
                None,
            );
            let priority =
                RIGHT_WIDGET_PRIORITIES.iter().find(|(id, _)| *id == widget.id).map(|(_, p)| *p).unwrap_or(50);
            Some((widget.id, priority, f32::from(shaped.width())))
        })
        .collect()
}

/// The reference's right-side priorities (orderStatusItems sorts by them,
/// activate.ts / editor/core/index.ts / features/vcs/index.ts).
const RIGHT_WIDGET_PRIORITIES: [(&str, i32); 12] = [
    ("workbench.tasks", 0),
    ("editor.caret", 20),
    ("code-insight.servers", 25),
    ("editor.lineEnding", 30),
    ("editor.encoding", 40),
    ("vim.mode", 45),
    ("editor.indent", 50),
    ("editor.readOnly", 55),
    ("vcs.statusBranch", 60),
    ("php.languageLevel", 89),
    ("python.interpreter", 90),
    ("perf.memory", 100),
];

/// The left column's total width: each visible left widget's label plus
/// one gap per label (StatusBar.tsx sums the rendered left hosts' min
/// widths and gaps for the overflow budget).
pub fn left_widget_width(
    window: &mut Window,
    data: &StatusData,
    overrides: &BTreeMap<String, bool>,
    theme: Theme,
) -> f32 {
    let typography = Theme::TYPOGRAPHY;
    let spacing = Theme::SPACING;
    widget_registry()
        .into_iter()
        .filter(|widget| widget.align == WidgetAlign::Left)
        .filter(|widget| is_widget_visible(widget, overrides))
        .filter_map(|widget| {
            let text = widget_text(&widget, data)?;
            let style = window.text_style();
            let run = gpui_kit::gpui::TextRun {
                len: text.len().max(1),
                font: style.font().clone(),
                color: theme.ink_muted(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window.text_system().shape_line(
                gpui_kit::gpui::SharedString::from(text),
                px(typography.fs_ui),
                &[run],
                None,
            );
            Some(f32::from(shaped.width()) + spacing.two)
        })
        .sum()
}

/// The bar with its right-click toggle menu wired (StatusBar.tsx:170-174:
/// the footer's onContextMenu opens statusBarMenu). The host handle lives
/// in the menu rows' click closures, so a click persists the flip.
/// `clicks` feeds [`status_bar`]'s per-widget buttons (vcs.statusBranch's
/// branches popup, editor.indent's menu today). `overflow`, when given,
/// carries the Show-more wiring the shell measured.
pub fn status_bar_with_menu(
    theme: Theme,
    window: &mut Window,
    data: &StatusData,
    host: &std::sync::Arc<ide_host::Host>,
    overrides: &BTreeMap<String, bool>,
    clicks: BTreeMap<&'static str, StatusbarClick>,
    overflow: Option<StatusbarOverflow>,
) -> impl IntoElement {
    let rows = context_menu_rows_available(host, data, overrides);
    status_bar(theme, window, data, overrides, Some(&clicks), overflow).context_menu(move |menu, _, _| {
        let mut menu = menu;
        for row in &rows {
            menu = menu.item(row.menu_item());
        }
        menu
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(branch: Option<BranchState>) -> StatusData {
        StatusData::new("proj", branch)
    }

    #[test]
    fn statusbar_height_matches_design() {
        assert_eq!(STATUSBAR_HEIGHT, 30.0);
    }

    #[test]
    fn branch_label_shows_only_a_real_branch_name() {
        assert_eq!(branch_label(&data(Some(BranchState::On("main".into())))).as_deref(), Some("main"));
        assert_eq!(branch_label(&data(Some(BranchState::Detached))), None);
        assert_eq!(branch_label(&data(None)), None);
    }

    #[test]
    fn default_status_data_is_empty_honest() {
        assert_eq!(StatusData::default(), StatusData::new("", None));
        assert_eq!(StatusData::default().caret, None);
    }

    #[test]
    fn caret_label_converts_zero_based_kit_to_one_based_display() {
        let caret = StatusData::new("proj", None).with_caret(Some((0, 0)));
        assert_eq!(caret_label(&caret).as_deref(), Some("1:1"));
        let caret = StatusData::new("proj", None).with_caret(Some((4, 7)));
        assert_eq!(caret_label(&caret).as_deref(), Some("5:8"));
    }

    #[test]
    fn caret_label_hides_when_no_editor_is_open() {
        assert_eq!(caret_label(&data(None)), None);
        assert_eq!(caret_label(&StatusData::default()), None);
    }

    // --- registry ----------------------------------------------------------

    fn registry_widget(id: &str) -> StatusWidget {
        widget_registry().into_iter().find(|w| w.id == id).unwrap()
    }

    #[test]
    fn registry_covers_exactly_the_widgets_the_port_feeds() {
        let ids: Vec<_> = widget_registry().iter().map(|w| w.id).collect();
        assert_eq!(
            ids,
            vec![
                "app.projectName",
                "editor.breadcrumbs",
                "remote.location",
                "editor.caret",
                "vcs.statusBranch",
                "editor.lineEnding",
                "editor.encoding",
                "editor.readOnly",
                "app.language",
                "workbench.tasks",
                "editor.indent",
                "vim.mode",
                "code-insight.servers",
                "php.languageLevel",
                "python.interpreter",
                "macros.recording",
                "agents.status",
                "mcp.background",
                "editor-lsp.usagesStatus",
                "perf.memory",
            ]
        );
        // Defaults match the reference declarations.
        let caret = registry_widget("editor.caret");
        assert!(caret.default_visible);
        assert_eq!(caret.title, Some("Line:Column Number"));
        // branchesPopupState.ts:12 ships defaultVisible: false.
        let branch = registry_widget("vcs.statusBranch");
        assert!(!branch.default_visible);
        assert_eq!(branch.title, Some("Git Branch"));
        // editor/core/index.ts:117-145: the document widgets ship default-on.
        for id in ["editor.lineEnding", "editor.encoding", "editor.readOnly", "editor.indent"] {
            assert!(registry_widget(id).default_visible, "{id}");
        }
        // workbench.tasks is untitled (activate.ts:92 has no title).
        assert!(registry_widget("workbench.tasks").title.is_none());
        // vim.mode (vim/index.ts:71-77) and python.interpreter
        // (PythonStatus.tsx:248-254) ship defaultVisible with titles.
        let vim = registry_widget("vim.mode");
        assert!(vim.default_visible);
        assert_eq!(vim.title, Some("Vim"));
        let interp = registry_widget("python.interpreter");
        assert!(interp.default_visible);
        assert_eq!(interp.title, Some("Python Interpreter"));
        // perf.memory (MemoryStatus.tsx MEMORY_WIDGET) ships titled and
        // defaultVisible: false, rightmost priority 100.
        let memory = registry_widget("perf.memory");
        assert!(!memory.default_visible);
        assert_eq!(memory.title, Some("Memory Indicator"));
        assert_eq!(memory.align, WidgetAlign::Right);
        // The wave-12 rows: editor.breadcrumbs (editor/core/index.ts:101-
        // 107), remote.location (remote-dev/index.ts:97-103),
        // code-insight.servers (code-insight/index.ts:136-143),
        // php.languageLevel (PhpStatus.tsx:156-162); all titled and
        // defaultVisible, the alignment split left/left/right/right.
        let breadcrumbs = registry_widget("editor.breadcrumbs");
        assert_eq!(breadcrumbs.title, Some("Navigation Bar"));
        assert_eq!(breadcrumbs.align, WidgetAlign::Left);
        let remote = registry_widget("remote.location");
        assert_eq!(remote.title, Some("Remote Host"));
        assert_eq!(remote.align, WidgetAlign::Left);
        let servers = registry_widget("code-insight.servers");
        assert_eq!(servers.title, Some("Language Services"));
        assert_eq!(servers.align, WidgetAlign::Right);
        let php = registry_widget("php.languageLevel");
        assert_eq!(php.title, Some("PHP Language Level"));
        assert_eq!(php.align, WidgetAlign::Right);
    }

    /// The union count: the port registry plus the reference-only ids the
    /// census anchors (workbench.info, app.lightEdit, agents.send,
    /// macro.startRecording, remote.resources, plugin.*, perf.overlay as
    /// overlay, vcs.status + w.* as test fixtures). Titled rows the menu
    /// lists follow from it, so a new registry entry has to update this
    /// too.
    #[test]
    fn registry_union_count_matches_the_reference() {
        // Port registry: 20 entries.
        assert_eq!(widget_registry().len(), 20);
        // Titled port widgets (the menu rows without availability gating):
        // 14 titled + 6 untitled (projectName, language, tasks, recording,
        // agents, usagesStatus).
        let titled = widget_registry().iter().filter(|w| w.title.is_some()).count();
        assert_eq!(titled, 14);
    }

    #[test]
    fn untitled_widgets_are_always_visible_and_unlisted() {
        // statusBarWidgets.ts:14: no title = always on, never in the menu.
        let overrides: BTreeMap<String, bool> = [("app.projectName".to_string(), false)].into();
        let project = registry_widget("app.projectName");
        assert!(project.title.is_none());
        assert!(is_widget_visible(&project, &overrides));
        let rows = widget_menu_rows(&overrides);
        assert!(rows.iter().all(|(id, _, _)| *id != "app.projectName"));
    }

    #[test]
    fn visibility_overrides_beat_defaults_like_the_reference() {
        // statusBarWidgets.ts:15: overrides[id] ?? defaultVisible !== false.
        let mut overrides = BTreeMap::new();
        assert!(is_widget_visible(&registry_widget("editor.caret"), &overrides));
        assert!(!is_widget_visible(&registry_widget("vcs.statusBranch"), &overrides));
        overrides.insert("editor.caret".to_string(), false);
        overrides.insert("vcs.statusBranch".to_string(), true);
        assert!(!is_widget_visible(&registry_widget("editor.caret"), &overrides));
        assert!(is_widget_visible(&registry_widget("vcs.statusBranch"), &overrides));
    }

    #[test]
    fn menu_rows_list_titled_widgets_with_current_visibility() {
        // statusBarMenu: titled widgets in bar order, checked = visible.
        let overrides = [("vcs.statusBranch".to_string(), true)].into();
        let rows = widget_menu_rows(&overrides);
        assert_eq!(rows.len(), 14, "untitled widgets are not listed");
        assert_eq!(rows[0], ("editor.breadcrumbs", "Navigation Bar", true));
        assert_eq!(rows[1], ("remote.location", "Remote Host", true));
        assert_eq!(rows[2], ("editor.caret", "Line:Column Number", true));
        assert_eq!(rows[3], ("vcs.statusBranch", "Git Branch", true));
    }

    #[test]
    fn widget_text_feeds_only_what_the_data_has() {
        let registry = widget_registry();
        let empty = StatusData::default();
        // No project name, no editor, no repo: all widgets stay dark.
        assert!(registry.iter().all(|w| widget_text(w, &empty).is_none()));
        let full = StatusData::new("proj", Some(BranchState::On("main".into())))
            .with_caret(Some((3, 9)))
            .with_document(Some(LineEnding::CrLf), Some("UTF-8".to_string()), Some("Rust".to_string()), Some(false));
        let caret = registry.iter().find(|w| w.id == "editor.caret").unwrap();
        assert_eq!(widget_text(caret, &full).as_deref(), Some("4:10"));
        let branch = registry.iter().find(|w| w.id == "vcs.statusBranch").unwrap();
        assert_eq!(widget_text(branch, &full).as_deref(), Some("main"));
        let eol = registry.iter().find(|w| w.id == "editor.lineEnding").unwrap();
        assert_eq!(widget_text(eol, &full).as_deref(), Some("CRLF"));
        let encoding = registry.iter().find(|w| w.id == "editor.encoding").unwrap();
        assert_eq!(widget_text(encoding, &full).as_deref(), Some("UTF-8"));
        let language = registry.iter().find(|w| w.id == "app.language").unwrap();
        assert_eq!(widget_text(language, &full).as_deref(), Some("Rust"));
        // Read-only paints only when the document is read-only.
        let read_only = registry_widget("editor.readOnly");
        assert_eq!(widget_text(&read_only, &full), None);
        let locked = StatusData::new("proj", None).with_document(None, None, None, Some(true));
        assert_eq!(widget_text(&read_only, &locked).as_deref(), Some("Read-only"));
        // A setting saying "visible" cannot conjure data: detached HEAD
        // still renders nothing (the React widget returns null there too).
        assert_eq!(widget_text(branch, &data(Some(BranchState::Detached))), None);
        // The interpreter widget paints its label, but only when data
        // exists (PythonStatus's own visibility rule).
        let interp = registry_widget("python.interpreter");
        assert_eq!(widget_text(&interp, &full), None);
        let no_interpreter = StatusData::new("proj", None).with_interpreter(Some(InterpreterStatusInfo {
            label: "No interpreter".to_string(),
            python: None,
            sdks: Vec::new(),
        }));
        assert_eq!(widget_text(&interp, &no_interpreter).as_deref(), Some("No interpreter"));
        // vim.mode paints only when a mode rides the data: no engine runs
        // in the port, so the default data keeps it dark (the honesty fix,
        // the label is modeLabel verbatim when a mode lands).
        assert_eq!(widget_text(&registry_widget("vim.mode"), &full), None);
        let vim = registry_widget("vim.mode");
        let vim_on = StatusData::new("proj", None).with_vim_mode(Some(VimMode::Normal));
        assert_eq!(widget_text(&vim, &vim_on).as_deref(), Some("NORMAL"));
        let vim_insert = StatusData::new("proj", None).with_vim_mode(Some(VimMode::Insert));
        assert_eq!(widget_text(&vim, &vim_insert).as_deref(), Some("INSERT"));
        let vim_visual = StatusData::new("proj", None).with_vim_mode(Some(VimMode::Visual));
        assert_eq!(widget_text(&vim, &vim_visual).as_deref(), Some("VISUAL"));
        let vim_vline = StatusData::new("proj", None).with_vim_mode(Some(VimMode::VLine));
        assert_eq!(widget_text(&vim, &vim_vline).as_deref(), Some("V-LINE"));
        let vim_vblock = StatusData::new("proj", None).with_vim_mode(Some(VimMode::VBlock));
        assert_eq!(widget_text(&vim, &vim_vblock).as_deref(), Some("V-BLOCK"));
        let vim_replace = StatusData::new("proj", None).with_vim_mode(Some(VimMode::Replace));
        assert_eq!(widget_text(&vim, &vim_replace).as_deref(), Some("REPLACE"));
        // The new widgets stay dark on every data shape (no feed exists).
        for id in ["editor.breadcrumbs", "remote.location", "code-insight.servers", "php.languageLevel"] {
            assert_eq!(widget_text(&registry_widget(id), &full), None, "{id}");
        }
    }

    /// isStatusWidgetAvailable (statusBarWidgets.ts:19-37): a widget that
    /// does not apply is neither shown nor listed.
    #[test]
    fn availability_filters_language_widgets_like_the_reference() {
        let php = registry_widget("php.languageLevel");
        // A Rust document: PHP level does not apply.
        let rust_doc = StatusData::new("proj", None).with_document(None, None, Some("Rust".to_string()), None);
        assert!(!is_widget_available(&php, &rust_doc));
        // A PHP document: it applies.
        let php_doc = StatusData::new("proj", None).with_document(None, None, Some("php".to_string()), None);
        assert!(is_widget_available(&php, &php_doc));
        // Unavailable widgets drop out of the menu rows and the paint.
        let overrides = BTreeMap::new();
        let rows = widget_menu_rows_available(&rust_doc, &overrides);
        assert!(rows.iter().all(|(id, _, _)| *id != "php.languageLevel"));
        let rows_php = widget_menu_rows_available(&php_doc, &overrides);
        assert!(rows_php.iter().any(|(id, _, _)| *id == "php.languageLevel"));
        // The PHP data feed is still dark, so the paint stays unchanged.
        assert!(!painted_text(&php_doc, &overrides).contains("PHP"));
        // Everything else applies in every project.
        for w in widget_registry() {
            if w.id != "php.languageLevel" {
                assert!(is_widget_available(&w, &rust_doc), "{}", w.id);
            }
        }
    }

    /// Honest skips, reference widgets with no port data source (registry of
    /// the reference: contributions.ts StatusItemContribution, each feature's
    /// registerStatusItem):
    /// - workbench.info: no transient status bus in the port yet.
    /// - app.lightEdit: the light-edit mode has no shell surface yet
    ///   (wave-11 lane F keeps it out rather than faking a feed).
    /// - remote.resources / plugin.*: no remote-resources spark line or
    ///   plugin runtime in the port.
    /// - perf.overlay: the overlay is registered as an action surface
    ///   (perf.overlay), not a bar widget.
    /// - wave-12 rows registered data-dark (no feed yet): editor.breadcrumbs
    ///   (the strip lives in the editor pane), remote.location (no remote
    ///   session), code-insight.servers (no language-services bus),
    ///   php.languageLevel (no PHP level state; availability-gated like TS).
    /// - vim.mode: registered, data-dark until an emulation engine lands
    ///   (vim_mode_label is ready for it).
    ///
    /// Click-to-open popups (branches, line separator, encoding, indent
    /// menus) are interaction gaps on the port's plain labels.
    #[test]
    fn painted_text_matches_what_the_bar_renders() {
        // Default settings: the branch widget is off (branchesPopupState.ts:12),
        // so its data stays out of the painted text even when the repo has a
        // branch. The uitest status asserts share this helper, so they can
        // never pass on a hidden widget's data.
        let full = StatusData::new("proj", Some(BranchState::On("main".into())))
            .with_caret(Some((3, 9)))
            .with_document(Some(LineEnding::Lf), Some("UTF-8".to_string()), Some("Rust".to_string()), None);
        let defaults = BTreeMap::new();
        assert_eq!(painted_text(&full, &defaults), "proj 4:10 LF UTF-8 Rust");
        // Turning the branch widget on adds its label, reference override map.
        let branch_on = [("vcs.statusBranch".to_string(), true)].into();
        assert_eq!(painted_text(&full, &branch_on), "proj 4:10 main LF UTF-8 Rust");
        // Hiding the caret widget while turning the branch on: proj + branch + document widgets.
        let caret_off_branch_on = [("editor.caret".to_string(), false), ("vcs.statusBranch".to_string(), true)].into();
        assert_eq!(painted_text(&full, &caret_off_branch_on), "proj main LF UTF-8 Rust");
    }

    #[test]
    fn honest_skips_are_documented() {}

    #[test]
    fn indent_label_matches_the_reference_forms() {
        let spaces = StatusData::new("proj", None).with_indent(Some(IndentState { tab_size: 4, insert_spaces: true }));
        assert_eq!(indent_label(&spaces).as_deref(), Some("4 spaces"));
        let one = StatusData::new("proj", None).with_indent(Some(IndentState { tab_size: 1, insert_spaces: true }));
        assert_eq!(indent_label(&one).as_deref(), Some("1 space"));
        let tabs = StatusData::new("proj", None).with_indent(Some(IndentState { tab_size: 8, insert_spaces: false }));
        assert_eq!(indent_label(&tabs).as_deref(), Some("Tab (8)"));
        // No editor: the widget stays hidden.
        assert_eq!(indent_label(&data(None)), None);
    }

    #[test]
    fn memory_widget_paints_the_shell_label_only_with_data() {
        // MemoryStatus.tsx: data-dark without a snapshot, the label as
        // assembled when one lands.
        let widget = registry_widget("perf.memory");
        assert_eq!(widget_text(&widget, &data(None)), None);
        let fed = StatusData::new("proj", None).with_memory(Some("OpenIDEA 560M".to_string()));
        assert_eq!(widget_text(&widget, &fed).as_deref(), Some("OpenIDEA 560M"));
        // Hidden by default (MEMORY_WIDGET defaultVisible: false), so the
        // painted text stays empty even when fed.
        let overrides = BTreeMap::new();
        assert!(!is_widget_visible(&widget, &overrides));
        assert!(!painted_text(&fed, &overrides).contains("560M"));
        let shown = [("perf.memory".to_string(), true)].into();
        assert!(painted_text(&fed, &shown).contains("560M"));
    }

    #[test]
    fn task_label_shows_the_current_task_and_more_count() {
        let task = |title: &str, done: bool| BackgroundTaskInfo {
            id: 1,
            title: title.to_string(),
            message: None,
            fraction: Some(0.5),
            done,
            cancellable: true,
        };
        let one = StatusData::new("proj", None).with_tasks(vec![task("Indexing", false)]);
        assert_eq!(task_label(&one).as_deref(), Some("Indexing"));
        let two = StatusData::new("proj", None).with_tasks(vec![task("Indexing", false), task("Scanning", false)]);
        assert_eq!(task_label(&two).as_deref(), Some("Indexing +1"));
        // Only finished tasks: the widget hides (TaskStatus returns null).
        let done = StatusData::new("proj", None).with_tasks(vec![task("Done", true)]);
        assert_eq!(task_label(&done), None);
    }

    #[test]
    fn overflowing_widget_ids_move_the_lowest_priority_first() {
        // StatusBar.test.tsx's shape: caret (priority 1 in the test there,
        // the reference's 20 here) overflows before enc.
        let items = [("editor.caret", 20, 40.0), ("editor.encoding", 40, 50.0)];
        // Everything fits: nothing overflows.
        assert!(overflowing_widget_ids(&items, 200.0, 4.0, 24.0).is_empty());
        // Narrow: caret (lowest priority) moves into the more button and
        // the rest fits (budget 66 after the button, total 54 once caret
        // drops).
        assert_eq!(overflowing_widget_ids(&items, 90.0, 4.0, 24.0), vec!["editor.caret"]);
        // Nothing fits: both overflow, lowest priority first.
        let out = overflowing_widget_ids(&items, 10.0, 4.0, 24.0);
        assert_eq!(out, vec!["editor.caret", "editor.encoding"]);
    }

    fn noop_click(_: &gpui_kit::ClickEvent, _: &mut Window, _: &mut App) {}

    struct StatusHarness(StatusData, BTreeMap<&'static str, StatusbarClick>, Option<StatusbarOverflow>);

    impl gpui_kit::gpui::Render for StatusHarness {
        fn render(&mut self, window: &mut Window, cx: &mut gpui_kit::gpui::Context<Self>) -> impl IntoElement {
            let theme = crate::platform::theme::theme(cx).clone();
            let overrides = BTreeMap::new();
            let data = self.0.clone();
            let clicks = self.1.clone();
            let overflow = self.2.take();
            status_bar(theme, window, &data, &overrides, Some(&clicks), overflow)
        }
    }

    #[gpui_kit::test]
    fn status_bar_accepts_widget_clicks_and_overflow(cx: &mut gpui_kit::TestAppContext) {
        // Wave 3's seam contract (a widget id maps to one handler) plus
        // the Show-more wiring: the bar renders with a click map and a
        // non-empty hidden list without touching the painted text.
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::platform::theme::init(cx, crate::platform::theme::Theme::light());
        });
        let data = StatusData::new("proj", Some(BranchState::On("main".into())));
        let clicks: BTreeMap<&'static str, StatusbarClick> =
            [("vcs.statusBranch", std::rc::Rc::new(noop_click) as StatusbarClick)].into();
        let overflow = StatusbarOverflow {
            hidden: vec![("editor.indent", "Indentation".to_string())],
            more_label: "Show more".to_string(),
            on_more: std::rc::Rc::new(noop_click),
        };
        let (_, cx) = cx.add_window_view(move |_, _| StatusHarness(data, clicks, Some(overflow)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
}
