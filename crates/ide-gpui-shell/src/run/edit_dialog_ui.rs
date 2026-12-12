//! Run/Debug Configurations dialog entity (slice 1): the modal overlay
//! of `EditConfigsDialog.tsx` (:424-774) — sidebar tree + per-type form +
//! toolbar + OK/Cancel/Apply footer, built on the breakpoint-dialog
//! overlay shape (debugger/breakpoint_dialog.rs). The owner (Shell) owns
//! the host save (`run_save_configs` with the user-only projection,
//! store.ts:699's trap) and reloads the run pane's config list after it.
//!
//! Slice-1 gaps, on the board: templates mode, import links, before
//! launch, modify-options menu, drag-drop into folders (the form's folder
//! field covers assignment), browse buttons and cwd macros.

use std::collections::{BTreeMap, HashSet};

use gpui_kit::SharedString;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, KeyDownEvent, MouseButton, Role, ScrollHandle,
    Window, div, px,
};
use ide_core::remote_settings::RunTargetKind;
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_run::BuildPolicy;
use ide_run::RunConfig;

/// The dialog's stored spelling of the Build policy (ConfigForm.tsx:229-233)
/// as the enum, unknown values keeping the default, automatic.
fn build_policy_from_key(key: &str) -> BuildPolicy {
    match key {
        "make" => BuildPolicy::Make,
        "rebuild" => BuildPolicy::Rebuild,
        "noBuild" => BuildPolicy::NoBuild,
        "makeAndContinueOnErrors" => BuildPolicy::MakeAndContinueOnErrors,
        _ => BuildPolicy::Automatic,
    }
}

use super::config_types::{self, FieldControl};
use super::edit_dialog::{self, ExtraFolder, TreeRow};

/// What the dialog asks its owner to do (the breakpoint-dialog split).
#[derive(Clone, Debug)]
pub enum EditConfigsEvent {
    /// OK or Apply: save `configs` (the user-only projection is the
    /// owner's call, `user_projection`) plus the removed detected ids.
    Save {
        configs: Vec<RunConfig>,
        removed_detected_ids: Vec<String>,
    },
    /// OK/Apply with edited templates: persist them (`run_save_templates`).
    SaveTemplates {
        templates: Vec<RunConfig>,
    },
    /// An import link was clicked: run `run_import_configs` and hand the
    /// result back (the dialog appends the imported configs and notifies).
    Import {
        source: String,
    },
    /// The notification an import produced (skip reasons), shown by the
    /// owner through the notifications surface.
    ImportNotice {
        title: String,
        body: Vec<String>,
        warning: bool,
    },
    /// The footer's Run/Debug after a valid save (`launch`,
    /// EditConfigsDialog.tsx:382): close, then start/debug `config`.
    /// The config rides the event because the pane lists reload
    /// asynchronously after the Save — reading them back would race
    /// the just-saved state; the committed draft is already in hand.
    Launch {
        config: Box<RunConfig>,
        debug: bool,
    },
    /// OK after a valid save: close too, then run/debug nothing.
    Done,
    Cancelled,
}

impl EventEmitter<EditConfigsEvent> for EditConfigsDialog {}

/// Sidebar selection (`Selection`, EditConfigsDialog.tsx:43-46), slice 1:
/// configs, folders and groups (collapse target).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Selection {
    Config(String),
    Folder {
        kind: String,
        name: String,
    },
    Group(String),
    /// Templates mode: the type whose template the form edits.
    Template(String),
}

/// The sidebar's mode (`mode`, EditConfigsDialog.tsx:123).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditMode {
    Configs,
    Templates,
}

pub struct EditConfigsDialog {
    theme: crate::theme::IslandsTheme,
    /// The working draft: a clone of the store's configs at open
    /// (`draft`, EditConfigsDialog.tsx:118).
    pub configs: Vec<RunConfig>,
    selection: Option<Selection>,
    collapsed: HashSet<String>,
    extra_folders: Vec<ExtraFolder>,
    removed_detected_ids: Vec<String>,
    /// Folder rename in flight (`FolderName`, EditConfigsDialog.tsx:778).
    folder_input: Option<Entity<InputState>>,
    /// The Add popup's filter (`AddConfigPopup`).
    add_open: bool,
    add_filter: Entity<InputState>,
    /// The open select field's param key, if any (the form's select
    /// popup, the add-popup precedent).
    select_open: Option<&'static str>,
    /// Configs or templates sidebar (`mode`, EditConfigsDialog.tsx:123).
    mode: EditMode,
    /// Configuration templates (`templates`, :128): `None` until
    /// `run_templates` answers; the blank template covers each type.
    templates: Option<Vec<RunConfig>>,
    templates_dirty: bool,
    /// Import links (`importSources`, :175) — `run_import_sources` ids.
    import_sources: Vec<String>,
    /// The env editor's row drafts (key, value), synced from the config
    /// when opened (EnvDialog's rows).
    env_rows: Option<Vec<(Entity<InputState>, Entity<InputState>)>>,
    /// The before-launch add popup (BeforeLaunchTasks' add dialog), with
    /// the common kinds the shell's editor manages.
    before_open: bool,
    /// The Modify options popup (`modifyOpen`, ConfigForm.tsx:244).
    modify_open: bool,
    /// The cwd macros popup (`CwdMacroButton`'s menu).
    macros_open: bool,
    /// Per-config form input entities, keyed by config id then param key
    /// (plus the fixed fields name/folder/command).
    inputs: BTreeMap<String, BTreeMap<String, Entity<InputState>>>,
    focus_handle: FocusHandle,
    sidebar_scroll: ScrollHandle,
}

impl EditConfigsDialog {
    /// Opens with the merged config list (`EditConfigsDialog` :118-124:
    /// the draft clones the store, the selection follows `editTarget` —
    /// the run pane's current pick).
    pub fn new(configs: Vec<RunConfig>, target: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let selection = target
            .filter(|id| configs.iter().any(|c| c.id == *id))
            .map(|id| Selection::Config(id.to_owned()))
            .or_else(|| configs.first().map(|c| Selection::Config(c.id.clone())));
        let mut dialog = Self {
            theme,
            configs,
            selection,
            collapsed: HashSet::new(),
            extra_folders: Vec::new(),
            removed_detected_ids: Vec::new(),
            folder_input: None,
            add_open: false,
            add_filter: cx.new(|cx| InputState::new(window, cx).placeholder("Filter".to_owned())),
            select_open: None,
            mode: EditMode::Configs,
            templates: None,
            templates_dirty: false,
            import_sources: Vec::new(),
            env_rows: None,
            before_open: false,
            modify_open: false,
            macros_open: false,
            inputs: BTreeMap::new(),
            focus_handle: cx.focus_handle(),
            sidebar_scroll: ScrollHandle::new(),
        };
        dialog.sync_form_inputs(window, cx);
        dialog
    }

    fn selected_config(&self) -> Option<&RunConfig> {
        match &self.selection {
            Some(Selection::Config(id)) => self.configs.iter().find(|c| c.id == *id),
            _ => None,
        }
    }

    /// The uitest surface: the selected config's id.
    pub fn selected_id(&self) -> Option<&str> {
        match &self.selection {
            Some(Selection::Config(id)) => Some(id),
            _ => None,
        }
    }

    /// Ensures the selected config has input entities for every visible
    /// field (name, folder, the type's params; command/args for the
    /// generic kinds — unlisted kinds show the "Command" + "Arguments"
    /// pair, ConfigForm:770).
    fn sync_form_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(config) = self.selected_config().cloned() else { return };
        let entry = self.inputs.entry(config.id.clone()).or_default();
        let make = |v: &str, cx: &mut Context<Self>, window: &mut Window| {
            let state = cx.new(|cx| InputState::new(window, cx));
            if !v.is_empty() {
                state.update(cx, |state, cx| state.set_value(v.to_owned(), window, cx));
            }
            state
        };
        for key in ["name", "folder", "command", "arguments", "cwd"] {
            entry.entry(key.to_owned()).or_insert_with(|| {
                let v: String = match key {
                    "name" => config.name.clone(),
                    "folder" => config.extras.folder.clone().unwrap_or_default(),
                    "command" => config.command.clone(),
                    "arguments" => config_types::format_args(&config.args),
                    "cwd" => config.cwd.as_ref().map(|p| p.0.display().to_string()).unwrap_or_default(),
                    "env_files" => config.extras.env_files.join(";"),
                    "stdin_file" => config.extras.stdin_file.clone().unwrap_or_default(),
                    "output_file" => config.extras.output_file.clone().unwrap_or_default(),
                    "debug_adapter" => config.debug_adapter.clone().unwrap_or_default(),
                    "build_policy" => config.extras.build_policy.map(|p| p.key().to_owned()).unwrap_or_default(),
                    "store_project" => (!config.extras.local).to_string(),
                    "run_on" => "__default".to_owned(),
                    _ => String::new(),
                };
                make(&v, cx, window)
            });
        }
        if let Some(t) = config_types::type_for(&config.kind) {
            for field in t.fields {
                let v = config.extras.params.get(field.key).cloned().unwrap_or_default();
                entry.entry(field.key.to_owned()).or_insert_with(|| make(&v, cx, window));
            }
        }
    }

    /// The template form's inputs, synced like a config's but under the
    /// `template:<kind>` id, with the template's own values (the form
    /// edits the blank when no template is stored).
    fn sync_template_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Selection::Template(kind)) = self.selection.clone() else { return };
        let Some(template) = edit_dialog::template_for(&kind, self.templates.as_deref().unwrap_or(&[])) else { return };
        let id = template.id.clone();
        let env_text = edit_dialog::format_env(&template.env);
        let entry = self.inputs.entry(id.clone()).or_default();
        let make = |v: &str, cx: &mut Context<Self>, window: &mut Window| {
            let state = cx.new(|cx| InputState::new(window, cx));
            if !v.is_empty() {
                state.update(cx, |state, cx| state.set_value(v.to_owned(), window, cx));
            }
            state
        };
        let values: Vec<(&'static str, String)> = vec![
            ("name", template.name.clone()),
            ("cwd", template.cwd.as_ref().map(|p| p.0.display().to_string()).unwrap_or_default()),
            ("target", template.extras.target.clone().unwrap_or_default()),
            ("debug_adapter", template.debug_adapter.clone().unwrap_or_default()),
            ("env_files", template.extras.env_files.join(";")),
            ("stdin_file", template.extras.stdin_file.clone().unwrap_or_default()),
            ("output_file", template.extras.output_file.clone().unwrap_or_default()),
            ("is_test", if template.is_test { "true".to_owned() } else { String::new() }),
            ("allow_parallel", if template.allow_parallel { "true".to_owned() } else { String::new() }),
            ("include_system_env", if template.extras.include_system_env { "true".to_owned() } else { String::new() }),
            ("emulate_terminal", if template.extras.emulate_terminal { "true".to_owned() } else { String::new() }),
            ("show_on_stdout", if template.extras.show_on_stdout { "true".to_owned() } else { String::new() }),
            ("show_on_stderr", if template.extras.show_on_stderr { "true".to_owned() } else { String::new() }),
            ("focus_tool_window", if template.extras.focus_tool_window { "true".to_owned() } else { String::new() }),
            ("env", env_text),
        ];
        for (key, v) in values {
            entry.entry(key.to_owned()).or_insert_with(|| make(&v, cx, window));
        }
        if let Some(t) = config_types::type_for(&kind) {
            for field in t.fields {
                let v = template.extras.params.get(field.key).cloned().unwrap_or_default();
                entry.entry(field.key.to_owned()).or_insert_with(|| make(&v, cx, window));
            }
        }
    }

    /// Writes the form's current values back onto the draft config
    /// (`replace`, EditConfigsDialog.tsx:255): name, folder, then the
    /// params + derived command line (`withParams`).
    fn commit_selected_form(&mut self, cx: &mut Context<Self>) {
        let Some(config) = self.selected_config().cloned() else { return };
        let Some(entry) = self.inputs.get(&config.id) else { return };
        let value = |key: &str, cx: &App| entry.get(key).map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        let mut config = config;
        config.name = value("name", cx);
        let folder = value("folder", cx);
        config.extras.folder = (!folder.trim().is_empty()).then(|| folder.trim().to_owned());
        if let Some(t) = config_types::type_for(&config.kind) {
            let mut params = t.default_params();
            for field in t.fields {
                params.insert(field.key.to_owned(), value(field.key, cx));
            }
            let kind = config.kind.clone();
            config_types::with_params(&mut config, params, &kind);
        } else {
            // Generic kind: the plain Command/Arguments pair is the line.
            config.command = value("command", cx);
            config.args = config_types::parse_args(&value("arguments", cx));
        }
        // The common extras the form owns (`Modify options` rows,
        // ConfigForm.tsx:725-780): cwd, env files, stdin, output, debug
        // adapter and the project/workspace storage checkbox.
        let cwd = value("cwd", cx);
        config.cwd = (!cwd.trim().is_empty()).then(|| ide_core::IpcPath::from(cwd.trim().to_owned()));
        let env_files = value("env_files", cx);
        config.extras.env_files =
            env_files.split(';').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
        let stdin_file = value("stdin_file", cx);
        config.extras.stdin_file = (!stdin_file.trim().is_empty()).then(|| stdin_file.trim().to_owned());
        let output_file = value("output_file", cx);
        config.extras.output_file = (!output_file.trim().is_empty()).then(|| output_file.trim().to_owned());
        let debug_adapter = value("debug_adapter", cx);
        config.debug_adapter = (!debug_adapter.trim().is_empty()).then(|| debug_adapter.trim().to_owned());
        let build_policy = value("build_policy", cx);
        config.extras.build_policy = Some(build_policy_from_key(&build_policy));
        // The Storage checkbox (`Store as project file`, ConfigForm
        // .tsx:511): checked stores the shared `run.toml`, unchecked the
        // workspace-local `run.local.toml`.
        let store_project = value("store_project", cx);
        config.extras.local = store_project != "true";
        if let Some(at) = self.configs.iter().position(|c| c.id == config.id) {
            self.configs[at] = config;
        }
    }

    /// Adds a new configuration of `kind` (`add`, EditConfigsDialog.tsx:263).
    pub fn add_config_of_kind(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_selected_form(cx);
        let folder = match self.selection.clone() {
            Some(Selection::Folder { kind: k, name }) if k == kind => Some(name),
            _ => None,
        };
        let mut config = edit_dialog::new_config_of_type(kind, &self.configs, folder.as_deref());
        // The type's template is applied over the defaults (add,
        // EditConfigsDialog.tsx:263 `newConfigOfType(type, draft,
        // templateFor(type.id), folder)`).
        if let Some(template) = edit_dialog::template_for(kind, self.templates.as_deref().unwrap_or(&[])) {
            edit_dialog::apply_template(&mut config, &template);
            let mut params = config.extras.params.clone();
            for (k, v) in template.extras.params.clone() {
                params.insert(k, v);
            }
            let kind_owned = config.kind.clone();
            super::config_types::with_params(&mut config, params.clone(), &kind_owned);
            config.extras.params = params;
        }
        let id = config.id.clone();
        self.configs.push(config);
        self.selection = Some(Selection::Config(id.clone()));
        self.add_open = false;
        self.sync_form_inputs(window, cx);
        cx.notify();
    }

    /// `duplicate` (:277-283).
    pub fn duplicate_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_selected_form(cx);
        let Some(config) = self.selected_config().cloned() else { return };
        let copy = edit_dialog::duplicate_config(&config, &self.configs);
        let id = copy.id.clone();
        self.configs.push(copy);
        self.selection = Some(Selection::Config(id));
        self.sync_form_inputs(window, cx);
        cx.notify();
    }

    /// `remove` (:285-309): a folder keeps its children (they move up a
    /// level); a detected config accumulates into `removedDetectedIds`
    /// (its override removal restores detection on save); the neighbour
    /// keeps the selection.
    pub fn remove_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.selection.clone() {
            Some(Selection::Folder { kind, name }) => {
                for c in &mut self.configs {
                    if c.kind == kind && c.extras.folder.as_deref() == Some(name.as_str()) {
                        c.extras.folder = None;
                        c.detected = false;
                    }
                }
                self.extra_folders.retain(|f| !(f.kind == kind && f.name == name));
                self.selection = None;
                self.commit_ui(window, cx);
            }
            Some(Selection::Config(id)) => {
                self.commit_selected_form(cx);
                let index = self.configs.iter().position(|c| c.id == id);
                if let Some(c) = self.configs.iter().find(|c| c.id == id)
                    && c.detected
                    && !self.removed_detected_ids.contains(&id)
                {
                    self.removed_detected_ids.push(id.clone());
                }
                self.configs.retain(|c| c.id != id);
                self.inputs.remove(&id);
                let neighbour = index
                    .and_then(|i| self.configs.get(i.min(self.configs.len().saturating_sub(1))))
                    .map(|c| c.id.clone());
                self.selection = neighbour.map(Selection::Config);
                self.commit_ui(window, cx);
            }
            _ => {}
        }
    }

    /// `newFolder` (:311-328): IDEA moves the selected config into it.
    pub fn new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_selected_form(cx);
        let Some(config) = self.selected_config().cloned() else { return };
        let name = edit_dialog::unique_folder(&config.kind, &self.configs, &self.extra_folders);
        if let Some(at) = self.configs.iter().position(|c| c.id == config.id) {
            self.configs[at].extras.folder = Some(name.clone());
            self.configs[at].detected = false;
        }
        let kind = config.kind;
        self.selection = Some(Selection::Folder { kind: kind.clone(), name: name.clone() });
        self.folder_input =
            Some(cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Folder name", &[]))));
        if let Some(state) = &self.folder_input
            && let Some(at) = self.configs.iter().position(|c| c.id == config.id)
        {
            let current = self.configs[at].extras.folder.clone().unwrap_or_default();
            state.update(cx, |state, cx| state.set_value(current, window, cx));
        }
        self.sync_form_inputs(window, cx);
        cx.notify();
    }

    /// `move` (:330-334).
    pub fn move_selected(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_selected_form(cx);
        let Some(Selection::Config(id)) = self.selection.clone() else { return };
        self.configs = edit_dialog::move_config(&self.configs, &id, delta);
        self.commit_ui(window, cx);
    }

    /// Toggles a group/folder row's collapse.
    pub fn toggle_collapse(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_owned());
        }
        self.commit_ui(window, cx);
    }

    fn select_row(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_selected_form(cx);
        self.selection = match key {
            k if k.starts_with("c:") => Some(Selection::Config(k[2..].to_owned())),
            k if k.starts_with("f:") => {
                // f:<kind>:<name> — name may contain ':' so split from the end.
                let rest = &key[2..];
                let (kind, name) = rest.rsplit_once(':').unwrap_or((rest, ""));
                Some(Selection::Folder { kind: kind.to_owned(), name: name.to_owned() })
            }
            k if k.starts_with("g:") => Some(Selection::Group(k[2..].to_owned())),
            _ => None,
        };
        self.add_open = false;
        self.sync_form_inputs(window, cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// The uitest surface: set a form field of the selected config
    /// (`edit_dialog_set`). Fixed keys: name, folder, command, arguments.
    pub fn uitest_set_field(&mut self, key: &str, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_form_inputs(window, cx);
        if let Some(config) = self.selected_config() {
            let id = config.id.clone();
            if let Some(state) = self.inputs.get(&id).and_then(|m| m.get(key)) {
                state.update(cx, |state, cx| state.set_value(value.to_owned(), window, cx));
            }
        }
        // The input is the source of truth; validate/save read the
        // config, so write the value back like select_row/save do.
        self.commit_selected_form(cx);
        cx.notify();
    }

    /// Toggles a checkbox param ("true" / ""), then commits so the
    /// derived command line follows (`set`, ConfigForm's checkbox).
    fn toggle_checkbox(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_form_inputs(window, cx);
        if let Some(config) = self.selected_config() {
            let id = config.id.clone();
            let next =
                self.inputs.get(&id).and_then(|m| m.get(key)).map(|s| s.read(cx).value() != "true").unwrap_or(true);
            if let Some(state) = self.inputs.get(&id).and_then(|m| m.get(key)) {
                let value = if next { "true".to_owned() } else { String::new() };
                state.update(cx, |state, cx| state.set_value(value, window, cx));
            }
        }
        self.commit_selected_form(cx);
        cx.notify();
    }

    /// Toggles a template checkbox: flips the input, then commits the
    /// template (`updateTemplate` follows the form edit).
    fn toggle_template_checkbox(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Selection::Template(_)) = self.selection.clone()
            && let Some(template) = self.template_for_selection()
        {
            let id = template.id.clone();
            let next =
                self.inputs.get(&id).and_then(|m| m.get(key)).map(|s| s.read(cx).value() != "true").unwrap_or(true);
            if let Some(state) = self.inputs.get(&id).and_then(|m| m.get(key)) {
                let value = if next { "true".to_owned() } else { String::new() };
                state.update(cx, |state, cx| state.set_value(value, window, cx));
            }
            self.commit_template_form(cx);
        }
        cx.notify();
    }

    /// Picks a select option (`option` row click): sets the param and
    /// closes the popup.
    fn pick_option(&mut self, key: &'static str, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.uitest_set_field(key, value, window, cx);
        self.select_open = None;
        cx.notify();
    }

    /// The select control: a trigger row showing the chosen option's
    /// label, opening an option popup (the add-popup's shape and ids).
    fn select_field(
        &mut self,
        key: &'static str,
        label: String,
        options: &'static [(&'static str, &'static str)],
        open: bool,
        state: Option<Entity<InputState>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let current = state.as_ref().map(|s| s.read(cx).value().to_string()).unwrap_or_default();
        let shown = options
            .iter()
            .find(|(value, _)| *value == current)
            .map(|(_, text)| (*text).to_string())
            .unwrap_or_else(|| current.clone());
        let mut col = div()
            .id(SharedString::from(format!("edit-dialog-field-{key}")))
            .relative()
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .child(
                Label::new(label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            );
        let trigger = div()
            .id(SharedString::from(format!("edit-dialog-select-{key}")))
            .role(Role::Button)
            .tab_index(0)
            .flex()
            .items_center()
            .justify_between()
            .h(px(28.0))
            .w_full()
            .px(px(spacing.one))
            .border_1()
            .border_color(if open { theme.accent() } else { theme.palette.border })
            .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, _window, cx| {
                this.select_open = if this.select_open == Some(key) { None } else { Some(key) };
                cx.notify();
            }))
            .child(
                Label::new(shown)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary())
                    .truncate(),
            )
            .child(
                Label::new(if open { "▾" } else { "▸" })
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );
        col = col.child(trigger);
        if open {
            let mut list = div()
                .id(SharedString::from(format!("edit-dialog-select-{key}-options")))
                .absolute()
                .top(px(28.0 + spacing.half))
                .left(px(0.0))
                .w_full()
                .flex()
                .flex_col()
                .max_h(px(200.0))
                .overflow_y_scroll()
                .bg(theme.palette.bg_popup)
                .border_1()
                .border_color(theme.palette.border_popup)
                .rounded(px(crate::theme::IslandsTheme::RADIUS.popup))
                .shadow_lg();
            for (value, text) in options {
                let value = value.to_owned();
                let selected = *value == current;
                let text = text.to_owned();
                list = list.child(
                    div()
                        .id(SharedString::from(format!("edit-dialog-select-{key}-option-{value}")))
                        .role(Role::Button)
                        .tab_index(0)
                        .flex()
                        .items_center()
                        .h(px(super::pane::ROW_HEIGHT))
                        .px(px(spacing.one))
                        .when(selected, |b| b.bg(theme.palette.bg_tree_hover))
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, window, cx| {
                            this.pick_option(key, value, window, cx);
                        }))
                        .child(
                            Label::new(text)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                );
            }
            col = col.child(list);
        }
        col
    }

    /// The uitest surface: current error count of the selected config.
    pub fn uitest_errors(&self, _cx: &App) -> usize {
        self.selected_config()
            .map(|c| {
                let errors = edit_dialog::validate_config(c, &self.configs);
                usize::from(!errors.name.is_none())
                    + usize::from(!errors.command.is_none())
                    + usize::from(!errors.env.is_none())
                    + errors.missing.len()
            })
            .unwrap_or(0)
    }

    /// The visible rows, counting the templates sidebar in templates mode.
    pub fn uitest_row_count(&self) -> usize {
        if self.mode == EditMode::Templates {
            return config_types::TYPES.iter().filter(|t| t.id != "compound").count();
        }
        edit_dialog::tree_rows(&self.configs, &self.extra_folders, &self.collapsed).len()
    }

    /// The stored template count (rows marked Modified).
    pub fn uitest_template_count(&self) -> usize {
        self.templates.as_ref().map(|t| t.len()).unwrap_or(0)
    }

    /// The selected config's before-launch task count.
    pub fn uitest_before_count(&self) -> usize {
        self.selected_config().map(|c| c.extras.before_launch.len()).unwrap_or(0)
    }

    /// The env editor's row count.
    pub fn uitest_env_row_count(&self) -> usize {
        self.env_rows.as_ref().map(|r| r.len()).unwrap_or(0)
    }

    /// Whether Run/Debug can go (a selected config with a valid draft).
    pub fn launch_ready(&self) -> bool {
        self.selected_id().is_some() && self.draft_valid()
    }

    /// The uitest surface: open the env editor.
    pub fn uitest_env_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_env_editor(window, cx);
    }

    /// The uitest surface: set env row `index`'s key/value, adding a row
    /// when out of range.
    pub fn uitest_env_set(
        &mut self,
        index: usize,
        key: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        while self.env_rows.as_ref().map(|r| r.len()).unwrap_or(0) <= index {
            self.env_add_row(window, cx);
        }
        if let Some((key_state, value_state)) = self.env_rows.as_ref().and_then(|r| r.get(index)) {
            key_state.update(cx, |state, cx| state.set_value(key.to_owned(), window, cx));
            value_state.update(cx, |state, cx| state.set_value(value.to_owned(), window, cx));
        }
        cx.notify();
    }

    /// The uitest surface: the row key whose label (config name, group
    /// label or folder name) matches, exact first then substring.
    pub fn uitest_row_key(&self, label: &str) -> Option<String> {
        let rows = edit_dialog::tree_rows(&self.configs, &self.extra_folders, &self.collapsed);
        let text = |row: &TreeRow| match row {
            TreeRow::Group { label, .. } => label.clone(),
            TreeRow::Folder { name, .. } => name.clone(),
            TreeRow::Config { name, .. } => name.clone(),
        };
        rows.iter()
            .find(|r| text(r) == label)
            .or_else(|| rows.iter().find(|r| text(r).contains(label)))
            .map(|r| r.key().to_owned())
    }

    /// The uitest surface: select a row by its key (the click path).
    pub fn uitest_select_row(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.select_row(key, window, cx);
    }

    /// The validation gate of OK/Apply (`hasErrors` across the draft):
    /// "Fix the highlighted fields" blocks the save (:449-453).
    fn draft_valid(&self) -> bool {
        self.configs.iter().all(|c| edit_dialog::validate_config(c, &self.configs).is_empty())
    }

    /// Whether a bad draft blocks the save right now (the disabled-OK
    /// surface; the footer hint carries the message).
    pub fn can_save(&self) -> bool {
        self.draft_valid()
    }

    fn commit_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_form_inputs(window, cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn emit_save(&mut self, cx: &mut Context<Self>) {
        self.commit_selected_form(cx);
        let configs = edit_dialog::user_projection(&self.configs);
        let removed = self.removed_detected_ids.clone();
        cx.emit(EditConfigsEvent::Save { configs, removed_detected_ids: removed });
        if self.templates_dirty
            && let Some(templates) = self.templates.clone()
        {
            self.templates_dirty = false;
            cx.emit(EditConfigsEvent::SaveTemplates { templates });
        }
    }

    /// OK: save + close (:372-379).
    pub fn apply_and_close(&mut self, cx: &mut Context<Self>) {
        if !self.draft_valid() {
            return;
        }
        self.emit_save(cx);
        cx.emit(EditConfigsEvent::Done);
    }

    /// Apply: save, stay open.
    pub fn apply(&mut self, cx: &mut Context<Self>) {
        if !self.draft_valid() {
            return;
        }
        self.emit_save(cx);
    }

    fn button(
        &self,
        id: &'static str,
        label: String,
        primary: bool,
        enabled: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .h(px(26.0))
            .px(px(crate::theme::IslandsTheme::SPACING.two))
            .flex()
            .items_center()
            .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
            .text_color(if primary { theme.island() } else { theme.ink_secondary() })
            .when(!enabled, |b| b.opacity(0.5))
            .when(primary && enabled, |b| {
                b.bg(theme.accent()).focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            })
            .when(!primary, |b| {
                b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            })
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .on_click(move |event: &ClickEvent, window, cx| on_click(event, window, cx))
    }

    fn sidebar(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let row_h = px(super::pane::ROW_HEIGHT);
        if self.mode == EditMode::Templates {
            return self.templates_sidebar(cx);
        }
        let rows = edit_dialog::tree_rows(&self.configs, &self.extra_folders, &self.collapsed);
        let mut list = div().id("edit-dialog-rows").flex().flex_col().py(px(crate::theme::IslandsTheme::SPACING.half));
        for row in rows {
            let key = row.key().to_owned();
            let (label, depth, selected, chevron) = match &row {
                TreeRow::Group { key, label, .. } => {
                    let selected = self.selection == Some(Selection::Group(key[2..].to_owned()));
                    (label.clone(), 0, selected, Some(self.collapsed.contains(key)))
                }
                TreeRow::Folder { key, kind, name } => {
                    let selected = self.selection == Some(Selection::Folder { kind: kind.clone(), name: name.clone() });
                    (name.clone(), 1, selected, Some(self.collapsed.contains(key)))
                }
                TreeRow::Config { id, name, depth, .. } => {
                    let selected = self.selection == Some(Selection::Config(id.clone()));
                    (name.clone(), *depth, selected, None)
                }
            };
            let indent = px(6.0 + depth as f32 * 16.0);
            list = list.child(
                div()
                    .id(SharedString::from(format!("edit-dialog-row-{key}")))
                    .role(Role::Button)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(row_h)
                    .pl(indent)
                    .pr(px(crate::theme::IslandsTheme::SPACING.one))
                    .text_color(if selected { theme.ink() } else { theme.ink_secondary() })
                    .when(selected, |b| b.bg(theme.palette.bg_tree_hover))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .child(
                        Label::new(match chevron {
                            Some(true) => "▸".to_owned(),
                            Some(false) => "▾".to_owned(),
                            None => String::new(),
                        })
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small)),
                    )
                    .child(
                        Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)).truncate(),
                    )
                    .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, window, cx| {
                        match chevron {
                            Some(_) if key.starts_with("g:") || key.starts_with("f:") => {
                                // Group/folder rows toggle on the label click too
                                // when already selected; first click selects.
                                let already = this.selection_key() == key;
                                this.select_row(&key, window, cx);
                                if already {
                                    this.toggle_collapse(&key, window, cx);
                                }
                            }
                            _ => this.select_row(&key, window, cx),
                        }
                    })),
            );
        }
        div()
            .id("edit-dialog-sidebar")
            .w(px(240.0))
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.bg_elev)
            .child(
                div()
                    .id("edit-dialog-rows-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_scroll)
                    .child(list),
            )
            .child(Scrollbar::vertical(&self.sidebar_scroll).id("edit-dialog-sidebar-scrollbar").styles(|styles| {
                styles
                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(5.)).bg(theme.palette.scrollbar_thumb))
                    .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
            }))
            .when(self.configs.is_empty(), |b| {
                b.child(
                    div().id("edit-dialog-empty").p(px(crate::theme::IslandsTheme::SPACING.two)).child(
                        Label::new(tx.tx("No configurations", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
                )
            })
    }

    /// The templates sidebar (`mode === 'templates'`, :680-697): one row
    /// per type that has a template form, plus the back link.
    fn templates_sidebar(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let row_h = px(super::pane::ROW_HEIGHT);
        let mut list =
            div().id("edit-dialog-template-rows").flex().flex_col().py(px(crate::theme::IslandsTheme::SPACING.half));
        for t in config_types::TYPES.iter().filter(|t| t.id != "compound") {
            let kind = t.id;
            let key = format!("t:{kind}");
            let selected = self.selection == Some(Selection::Template(kind.to_owned()));
            let label = config_types::kind_label(kind);
            let stored = self.templates.as_deref().unwrap_or(&[]).iter().any(|tpl| tpl.kind == kind);
            list = list.child(
                div()
                    .id(SharedString::from(format!("edit-dialog-row-{key}")))
                    .role(Role::Button)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(row_h)
                    .pl(px(6.0))
                    .pr(px(crate::theme::IslandsTheme::SPACING.one))
                    .text_color(if selected { theme.ink() } else { theme.ink_secondary() })
                    .when(selected, |b| b.bg(theme.palette.bg_tree_hover))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .child(
                        Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)).truncate(),
                    )
                    .when(stored, |b| {
                        b.child(
                            div()
                                .id(SharedString::from(format!("edit-dialog-template-stored-{kind}")))
                                .ml_auto()
                                .child(
                                    Label::new(tx.tx("Modified", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_muted()),
                                ),
                        )
                    })
                    .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, window, cx| {
                        this.select_template_row(&key, window, cx);
                    })),
            );
        }
        div()
            .id("edit-dialog-sidebar")
            .w(px(240.0))
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.bg_elev)
            .child(
                div()
                    .id("edit-dialog-template-rows-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_scroll)
                    .child(list),
            )
            .child(
                div()
                    .id("edit-dialog-back-link")
                    .p(px(crate::theme::IslandsTheme::SPACING.two))
                    .border_t_1()
                    .border_color(theme.palette.border)
                    .child(
                        div()
                            .id("edit-dialog-back-link-row")
                            .role(Role::Button)
                            .tab_index(0)
                            .on_click(cx.listener(|this, _e: &gpui_kit::ClickEvent, _window, cx| {
                                this.back_to_configs(cx);
                            }))
                            .child(
                                Label::new(tx.tx("Back to configurations", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
    }

    /// `run_templates` answered (the dialog's effect, :163-172).
    pub fn set_templates(&mut self, templates: Vec<RunConfig>, cx: &mut Context<Self>) {
        self.templates = Some(templates);
        cx.notify();
    }

    /// `run_import_sources` answered (:201-207).
    pub fn set_import_sources(&mut self, sources: Vec<String>, cx: &mut Context<Self>) {
        self.import_sources = sources;
        cx.notify();
    }

    /// The selected template (templates mode), or its blank when none is
    /// stored (`templateFor`, EditConfigsDialog.tsx:215).
    fn template_for_selection(&self) -> Option<RunConfig> {
        match &self.selection {
            Some(Selection::Template(kind)) => {
                edit_dialog::template_for(kind, self.templates.as_deref().unwrap_or(&[]))
            }
            _ => None,
        }
    }

    /// Enters templates mode (`mode` footer link, :650-660): the compound
    /// type has no template row (templateTypes, :420).
    pub fn open_templates(&mut self, cx: &mut Context<Self>) {
        self.mode = EditMode::Templates;
        let first = config_types::TYPES.iter().find(|t| t.id != "compound").map(|t| t.id.to_owned());
        self.selection = first.map(Selection::Template);
        cx.notify();
    }

    /// Back to configurations (the templates sidebar's link, :685-690).
    pub fn back_to_configs(&mut self, cx: &mut Context<Self>) {
        self.mode = EditMode::Configs;
        self.selection = self.configs.first().map(|c| Selection::Config(c.id.clone()));
        cx.notify();
    }

    /// Entering/leaving templates mode, or moving within it, syncs the
    /// template form's inputs.
    fn select_template_row(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(kind) = key.strip_prefix("t:") {
            self.commit_template_form(cx);
            self.selection = Some(Selection::Template(kind.to_owned()));
            self.sync_template_inputs(window, cx);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// `updateTemplate` (EditConfigsDialog.tsx:336-344): the form's edit
    /// replaces the stored template of its kind, id normalized to
    /// `template:<kind>`.
    fn commit_template_form(&mut self, cx: &mut Context<Self>) {
        let Some(Selection::Template(kind)) = self.selection.clone() else { return };
        let Some(template) = self.template_for_selection() else { return };
        let id = template.id.clone();
        let Some(entry) = self.inputs.get(&id) else { return };
        let value = |key: &str, cx: &App| entry.get(key).map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        let mut template = template;
        template.name = value("name", cx);
        if let Some(t) = config_types::type_for(&kind) {
            let mut params = t.default_params();
            for field in t.fields {
                params.insert(field.key.to_owned(), value(field.key, cx));
            }
            super::config_types::with_params(&mut template, params, &kind);
        } else {
            template.command = value("command", cx);
            template.args = config_types::parse_args(&value("arguments", cx));
        }
        let cwd = value("cwd", cx);
        template.cwd = (!cwd.trim().is_empty()).then(|| ide_core::IpcPath::from(cwd.trim().to_owned()));
        // env rows, when the editor is open, are the source of truth.
        if let Some(rows) = self.env_rows.as_ref() {
            let env: BTreeMap<String, String> = rows
                .iter()
                .filter_map(|(k, v)| {
                    let key = k.read(cx).value().trim().to_string();
                    let value = v.read(cx).value().to_string();
                    (!key.is_empty()).then_some((key, value))
                })
                .collect();
            template.env = env;
        }
        template.id = edit_dialog::template_id(&kind);
        template.detected = false;
        let templates = self.templates.get_or_insert_with(Vec::new);
        templates.retain(|t| t.kind != kind);
        templates.push(template);
        self.templates_dirty = true;
    }

    /// The import link (`runImport`, EditConfigsDialog.tsx:174-190): the
    /// host op is the owner's; the result lands through
    /// `import_finished`.
    pub fn run_import(&mut self, source: &str, cx: &mut Context<Self>) {
        cx.emit(EditConfigsEvent::Import { source: source.to_owned() });
    }

    /// `run_import_configs` answered (`importConfigs`, importConfigs.tsx:121):
    /// the imported configs join the draft, the first becomes the
    /// selection, the skip reasons notify.
    pub fn import_finished(&mut self, result: ide_run::import::RunImport, window: &mut Window, cx: &mut Context<Self>) {
        let (title, lines) = edit_dialog::import_summary_lines(&result);
        let n = result.imported.len();
        let mut first_id = None;
        for imported in result.imported {
            let config = imported.config;
            let id = config.id.clone();
            self.configs.push(config);
            if first_id.is_none() {
                first_id = Some(id);
            }
        }
        if let Some(id) = first_id {
            self.mode = EditMode::Configs;
            self.selection = Some(Selection::Config(id));
            self.sync_form_inputs(window, cx);
        }
        cx.emit(EditConfigsEvent::ImportNotice { title, body: lines, warning: n == 0 });
        cx.notify();
    }

    /// Opens the env editor's rows from the selected config's env
    /// (`setEnvOpen(true)`, ConfigForm.tsx:704).
    fn open_env_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(config) = self.selected_config().cloned() else { return };
        let rows: Vec<(Entity<InputState>, Entity<InputState>)> = config
            .env
            .iter()
            .map(|(k, v)| {
                let key = cx.new(|cx| InputState::new(window, cx));
                key.update(cx, |state, cx| state.set_value(k.clone(), window, cx));
                let value = cx.new(|cx| InputState::new(window, cx));
                value.update(cx, |state, cx| state.set_value(v.clone(), window, cx));
                (key, value)
            })
            .collect();
        self.env_rows = Some(rows);
        cx.notify();
    }

    /// Adds an empty row to the env editor (EnvDialog's add).
    fn env_add_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = cx.new(|cx| InputState::new(window, cx));
        let value = cx.new(|cx| InputState::new(window, cx));
        self.env_rows.get_or_insert_with(Vec::new).push((key, value));
        cx.notify();
    }

    /// Drops env row `index`.
    fn env_remove_row(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(rows) = self.env_rows.as_mut()
            && index < rows.len()
        {
            rows.remove(index);
        }
        cx.notify();
    }

    /// Env editor OK: the rows become the config's env (`onOk`,
    /// ConfigForm.tsx:851-856).
    pub fn env_apply(&mut self, cx: &mut Context<Self>) {
        self.commit_selected_form(cx);
        let Some(config) = self.selected_config().cloned() else { return };
        let Some(rows) = self.env_rows.as_ref() else { return };
        let env: BTreeMap<String, String> = rows
            .iter()
            .filter_map(|(k, v)| {
                let key = k.read(cx).value().trim().to_string();
                let value = v.read(cx).value().to_string();
                (!key.is_empty()).then_some((key, value))
            })
            .collect();
        let mut config = config;
        config.env = env;
        if let Some(at) = self.configs.iter().position(|c| c.id == config.id) {
            self.configs[at] = config;
        }
        self.env_rows = None;
        cx.notify();
    }

    /// The footer's Run/Debug (`launch`, EditConfigsDialog.tsx:382-385):
    /// save, close, then start/debug the selected configuration. The
    /// committed draft rides the event: `commit_selected_form` already
    /// wrote the form back, so the launched config is exactly what the
    /// form showed (the pane lists reload async; reading them back
    /// would miss a just-added config or run stale params).
    pub fn launch_selected(&mut self, debug: bool, cx: &mut Context<Self>) {
        if !self.draft_valid() {
            return;
        }
        self.commit_selected_form(cx);
        let Some(config) = self.selected_config().cloned() else { return };
        self.emit_save(cx);
        cx.emit(EditConfigsEvent::Launch { config: Box::new(config), debug });
    }

    /// Adds a before-launch task of `kind` (the add popup's row,
    /// BeforeLaunchTasks.tsx:34): `run` targets the picked configuration,
    /// `command`/`maven`/`gradle` take a command line, `build` runs the
    /// project build.
    pub fn add_before_launch(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_selected_form(cx);
        let Some(config) = self.selected_config().cloned() else { return };
        let mut config = config;
        let target = match kind {
            "run" => self.configs.iter().find(|c| c.id != config.id).map(|c| c.id.clone()).unwrap_or_default(),
            // The other kinds' target is edited through the row's fields
            // later (the add dialog's input); an empty target is valid for
            // `build` and starts empty for the line kinds.
            _ => String::new(),
        };
        config.extras.before_launch.push(ide_run::BeforeLaunchTask {
            kind: kind.to_owned(),
            target,
            project_dir: None,
        });
        if let Some(at) = self.configs.iter().position(|c| c.id == config.id) {
            self.configs[at] = config;
        }
        self.before_open = false;
        self.sync_form_inputs(window, cx);
        cx.notify();
    }

    /// Drops the before-launch task `index`.
    pub fn remove_before_launch(&mut self, index: usize, cx: &mut Context<Self>) {
        self.commit_selected_form(cx);
        let Some(config) = self.selected_config().cloned() else { return };
        let mut config = config;
        if index < config.extras.before_launch.len() {
            config.extras.before_launch.remove(index);
        }
        if let Some(at) = self.configs.iter().position(|c| c.id == config.id) {
            self.configs[at] = config;
        }
        cx.notify();
    }

    fn selection_key(&self) -> String {
        match &self.selection.clone() {
            Some(Selection::Config(id)) => format!("c:{id}"),
            Some(Selection::Folder { kind, name }) => format!("f:{kind}:{name}"),
            Some(Selection::Group(kind)) => format!("g:{kind}"),
            Some(Selection::Template(kind)) => format!("t:{kind}"),
            None => String::new(),
        }
    }

    /// The Add popup's type rows (`typeRows`, AddConfigPopup.tsx): the
    /// slice-1 types, filtered case-insensitively.
    fn add_popup(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let filter = self.add_filter.read(cx).value().to_lowercase();
        let types: Vec<&'static str> =
            config_types::TYPES.iter().filter(|t| t.label.to_lowercase().contains(&filter)).map(|t| t.id).collect();
        let mut list = div().id("edit-dialog-add-rows").flex().flex_col().max_h(px(240.0)).overflow_y_scroll();
        for kind in types {
            let label = config_types::kind_label(kind);
            list = list.child(
                div()
                    .id(SharedString::from(format!("edit-dialog-add-row-{kind}")))
                    .role(Role::Button)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(px(super::pane::ROW_HEIGHT))
                    .px(px(crate::theme::IslandsTheme::SPACING.two))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, window, cx| {
                        this.add_config_of_kind(kind, window, cx);
                    }))
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            );
        }
        div()
            .id("edit-dialog-add")
            .absolute()
            .top(px(34.0))
            .left(px(crate::theme::IslandsTheme::SPACING.two))
            .w(px(220.0))
            .flex()
            .flex_col()
            .bg(theme.palette.bg_popup)
            .border_1()
            .border_color(theme.palette.border_popup)
            .rounded(px(crate::theme::IslandsTheme::RADIUS.popup))
            .shadow_lg()
            .p(px(crate::theme::IslandsTheme::SPACING.one))
            .child(
                div()
                    .id("edit-dialog-add-filter")
                    .p(px(crate::theme::IslandsTheme::SPACING.half))
                    .child(Input::new(&self.add_filter).h(px(26.)).w_full().aria_label("Filter")),
            )
            .child(list)
    }

    /// The form panel (`ConfigForm`, slice 1: name + folder + the type's
    /// fields + working directory + env as text).
    fn form(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        if self.mode == EditMode::Templates {
            return self.template_form(cx);
        }
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let Some(config) = self.selected_config().cloned() else {
            return div().id("edit-dialog-form-empty").flex_1().flex().items_center().justify_center().child(
                Label::new(tx.tx("No configuration selected", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );
        };
        let id = config.id.clone();
        let errors = edit_dialog::validate_config(&config, &self.configs);
        let detected = config.detected;
        let entry = self.inputs.get(&id).cloned();
        let required_text = tx.tx("This field is required", &[]);
        let field = |key: &str, label: String, state: Option<Entity<InputState>>, error: Option<String>| {
            let theme = theme.clone();
            let mut col = div()
                .id(SharedString::from(format!("edit-dialog-field-{key}")))
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            if let Some(state) = state {
                col = col.child(Input::new(&state).h(px(28.)).w_full().aria_label(key));
            }
            if let Some(error) = error {
                col = col.child(
                    Label::new(error)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                );
            }
            col
        };
        let mut form = div().id("edit-dialog-form").flex_1().flex().flex_col().p(px(spacing.two));
        if detected {
            form = form.child(
                div().id("edit-dialog-detected").pb(px(spacing.one)).child(
                    Label::new(tx.tx(
                        "Detected from the project. Changes are saved as a user configuration that overrides it.",
                        &[],
                    ))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
                ),
            );
        }
        if let Some(entry) = entry {
            // Resolve every label first: the select renderer needs `cx`
            // mutably, and `tx` borrows it, so `tx` cannot outlive the loop.
            let command_label = tx.tx("Command", &[]);
            let arguments_label = tx.tx("Arguments", &[]);
            let cwd_label = tx.tx("Working directory", &[]);
            let name_label = tx.tx("Name", &[]);
            let folder_label = tx.tx("Folder", &[]);
            let name_error = errors.name.map(|e| tx.tx(e, &[]));
            let command_error = errors.command.map(|e| tx.tx(e, &[]));
            let env_files_label = tx.tx("Paths to \".env\" files", &[]);
            let stdin_label = tx.tx("Redirect input from", &[]);
            let output_label = tx.tx("Save console output to file", &[]);
            let visible: Option<Vec<(&config_types::TypeField, String, bool)>> = config_types::type_for(&config.kind)
                .map(|t| {
                    t.fields
                        .iter()
                        .filter(|f| f.is_visible(&config.extras.params))
                        .map(|f| {
                            (
                                f,
                                if f.required { format!("{} *", tx.tx(f.label, &[])) } else { tx.tx(f.label, &[]) },
                                errors.missing.contains(&f.key),
                            )
                        })
                        .collect()
                });
            form = form
                .child(field("name", name_label, entry.get("name").cloned(), name_error))
                .child(self.store_project_field(cx))
                .child(self.modify_options_field(cx))
                .child(field("folder", folder_label, entry.get("folder").cloned(), None));
            if let Some(visible) = visible {
                for (f, label, missing) in visible {
                    match f.control {
                        FieldControl::Select => {
                            // The select control: a trigger row (add-popup
                            // shape) opening an option popup, one row per
                            // option; picking sets the param and closes.
                            let key = f.key;
                            let options = f.options;
                            let open = self.select_open == Some(key);
                            let state = entry.get(key).cloned();
                            form = form.child(self.select_field(key, label, options, open, state, cx));
                        }
                        FieldControl::Env => {
                            form = form.child(self.env_field(cx));
                        }
                        FieldControl::BeforeLaunch => {
                            form = form.child(self.before_launch_section(cx));
                        }
                        FieldControl::Output => {
                            // The read-only value row (`control: "output"`):
                            // the computed hint line (jdwp args, dlv command)
                            // plus the field's hint below it.
                            let value = f.value_fn.map(|vf| vf(&config.extras.params)).unwrap_or_default();
                            let hint = f.hint;
                            let mut col = div()
                                .id(SharedString::from(format!("edit-dialog-field-{}", f.key)))
                                .flex()
                                .flex_col()
                                .gap(px(spacing.half))
                                .child(
                                    Label::new(label)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary()),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("edit-dialog-output-{}", f.key)))
                                        .flex()
                                        .items_center()
                                        .h(px(28.0))
                                        .w_full()
                                        .px(px(spacing.one))
                                        .border_1()
                                        .border_color(theme.palette.border)
                                        .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
                                        .child(
                                            Label::new(value)
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small))
                                                .text_color(theme.ink_muted())
                                                .truncate(),
                                        ),
                                );
                            if !hint.is_empty() {
                                col = col.child(
                                    Label::new(hint)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_muted()),
                                );
                            }
                            form = form.child(col);
                        }
                        FieldControl::Checkbox => {
                            // The checkbox control: a row whose value is
                            // "true"; clicking toggles it (set + commit).
                            let key = f.key;
                            let checked = entry.get(key).map(|s| s.read(cx).value() == "true").unwrap_or(false);
                            let theme = theme.clone();
                            form = form.child(
                                div()
                                    .id(SharedString::from(format!("edit-dialog-field-{key}")))
                                    .relative()
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing.one))
                                    .h(px(28.0))
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, window, cx| {
                                        this.toggle_checkbox(key, window, cx);
                                    }))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("edit-dialog-check-{key}")))
                                            .size(px(14.0))
                                            .rounded(px(3.0))
                                            .border_1()
                                            .border_color(if checked { theme.accent() } else { theme.palette.border })
                                            .when(checked, |b| b.bg(theme.accent())),
                                    )
                                    .child(
                                        Label::new(label)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_secondary()),
                                    ),
                            );
                        }
                        FieldControl::Textarea | FieldControl::Arguments | FieldControl::Text => {
                            let control = entry.get(f.key).cloned();
                            let error = missing.then(|| required_text.clone());
                            form = form.child(field(f.key, label, control, error));
                        }
                    }
                }
            } else {
                // Unlisted kinds keep their explicit command line.
                form = form
                    .child(field("command", command_label, entry.get("command").cloned(), command_error))
                    .child(field("arguments", arguments_label, entry.get("arguments").cloned(), None));
            }
            // The labels below were resolved before the `self.*` renderers
            // above took `cx` mutably.
            form = form.child(field("cwd", cwd_label, entry.get("cwd").cloned(), None));
            // The cwd macros button (`CwdMacroButton`, ConfigForm
            // .tsx:298-345): inserts `$PROJECT_DIR$`-style macros at the
            // caret. The port's launch path does not expand them yet
            // (`withExpandedCwd` runs on the TS side), so this inserts
            // the stored form only; the backend gap is tracked
            // separately.
            form = form.child(self.cwd_macro_button(cx));
            form = form.child(self.run_on_field(cx));
            // ConfigForm.tsx:1197-1213 ComposeRunFields' checkbox: shown
            // when the config's target is a Compose run target; unchecked it
            // stores an override seeded from the target, checked it clears it.
            // The published-ports/run-options inputs ride a later slice; the
            // checkbox alone is what the port's dialog can honestly show.
            if self.compose_target_of_selected(cx).is_some() {
                form = form.child(self.inherit_compose_field(cx));
            }
            form = form
                .child(field("env_files", env_files_label, entry.get("env_files").cloned(), None))
                .child(field("stdin_file", stdin_label, entry.get("stdin_file").cloned(), None))
                .child(field("output_file", output_label, entry.get("output_file").cloned(), None))
                .child(self.build_policy_field(cx));
            form = form.child(self.debug_adapter_field(cx));
            form = form.child(self.env_field(cx));
            form = form.child(self.before_launch_section(cx));
        }
        div().id("edit-dialog-form-panel").flex_1().flex().flex_col().overflow_y_scroll().child(form)
    }

    /// The Storage checkbox (`Store as project file`, ConfigForm
    /// .tsx:511-512): checked stores the config in the shared
    /// `.openidea/run.toml`, unchecked in the workspace-local
    /// `.openidea/run.local.toml` (`extras.local`).
    fn store_project_field(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let checked = self.selected_config().map(|c| !c.extras.local).unwrap_or(true);
        div()
            .id("edit-dialog-store-project")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .h(px(28.0))
            .role(Role::Button)
            .tab_index(0)
            .on_click(cx.listener(|this, _e: &gpui_kit::ClickEvent, window, cx| {
                this.toggle_checkbox("store_project", window, cx);
            }))
            .child(
                div()
                    .id("edit-dialog-store-project-check")
                    .size(px(14.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(if checked { theme.accent() } else { theme.palette.border })
                    .when(checked, |b| b.bg(theme.accent())),
            )
            .child(
                Label::new(tx.tx("Store as project file", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
    }

    /// The `Run on` select (`targetOptions`, ConfigForm.tsx:466-467,
    /// 534): only the default target and the local machine are listed;
    /// the Settings run targets (SSH hosts) are not queried in this
    /// shell yet, so an SSH-configured target cannot be chosen.
    fn run_on_field(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        static RUN_TARGETS: &[(&str, &str)] = &[("__default", "Default run target"), ("", "Local machine")];
        let label = tx.tx("Run on", &[]);
        let state = self.input_for("run_on");
        let open = self.select_open == Some("run_on");
        self.select_field("run_on", label, RUN_TARGETS, open, state, cx)
    }

    /// The Compose run target the selected config runs on, when its `target`
    /// names one (`compose`, ConfigForm.tsx:363); `None` otherwise.
    fn compose_target_of_selected(&self, cx: &App) -> Option<ide_core::remote_settings::RunTarget> {
        let config = self.selected_config()?;
        let target_id = config.extras.target.as_deref()?.trim().to_owned();
        if target_id.is_empty() {
            return None;
        }
        let settings = ide_host::ops::project::settings_get(&ide_gpui::platform::ipc::host(cx), WindowRegistry::MAIN);
        settings.run_targets.into_iter().find(|t| t.id == target_id && t.kind == RunTargetKind::Compose)
    }

    /// The `Inherit ports and run options from target` checkbox
    /// (ConfigForm.tsx:1203): checked means no override; unchecking seeds one
    /// from the target's ports and run options so the ports line has
    /// something to edit (the :1222-1239 inputs ride a later slice).
    fn inherit_compose_field(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let checked = self.selected_config().map(|c| c.extras.compose_override.is_none()).unwrap_or(true);
        div()
            .id("edit-dialog-inherit-compose")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .h(px(28.0))
            .role(Role::Button)
            .tab_index(0)
            .on_click(cx.listener(|this, _e: &ClickEvent, _window, cx| {
                this.toggle_inherit_compose(cx);
                cx.notify();
            }))
            .child(
                div()
                    .id("edit-dialog-inherit-compose-check")
                    .size(px(14.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(if checked { theme.accent() } else { theme.palette.border })
                    .when(checked, |b| b.bg(theme.accent())),
            )
            .child(
                Label::new(tx.tx("Inherit ports and run options from target", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
    }

    /// Flips the selected config's Compose override pair (`toggleInherit`,
    /// ConfigForm.tsx:1203-1213): on (checked) drops it, off seeds it from the
    /// target's current ports and run options.
    fn toggle_inherit_compose(&mut self, cx: &App) {
        let Some(at) = self.selected_config().and_then(|c| self.configs.iter().position(|x| x.id == c.id)) else {
            return;
        };
        let Some(target) = self.compose_target_of_selected(cx) else { return };
        let config = &mut self.configs[at];
        config.extras.compose_override = match config.extras.compose_override.take() {
            Some(_) => None,
            None => {
                Some(ide_run::ComposeOverride { ports: target.ports.clone(), run_options: target.run_options.clone() })
            }
        };
    }

    /// The Java `Build` select (`BUILD_POLICY_OPTIONS`, ConfigForm.tsx
    /// :227-231): how a JVM launch builds the project before starting.
    fn build_policy_field(&mut self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        static BUILD_POLICIES: &[(&str, &str)] = &[
            ("automatic", "Automatic (incremental)"),
            ("make", "Build (Make)"),
            ("rebuild", "Rebuild"),
            ("noBuild", "No build"),
            ("makeAndContinueOnErrors", "Build, no error check"),
        ];
        let applies = self.selected_config().map(|c| c.kind == "maven" || c.kind == "gradle").unwrap_or(false);
        if !applies {
            return div().id("edit-dialog-build-policy-hidden").into_any_element();
        }
        let tx = i18n::text_catalogs(cx);
        let label = tx.tx("Build", &[]);
        let state = self.input_for("build_policy");
        let open = self.select_open == Some("build_policy");
        self.select_field("build_policy", label, BUILD_POLICIES, open, state, cx).into_any_element()
    }

    /// The `Debug adapter` select (`adapterOptions`, ConfigForm.tsx
    /// :451-458): None plus the bundled adapters.
    fn debug_adapter_field(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        static DEBUG_ADAPTERS: &[(&str, &str)] = &[
            ("", "None"),
            ("netcoredbg", "netcoredbg (.NET)"),
            ("java-debug", "java-debug (Java)"),
            ("kotlin-debug-adapter", "kotlin-lsp or kotlin-debug-adapter (Kotlin)"),
            ("debugpy", "debugpy (Python)"),
            ("js-debug", "js-debug (Node.js / TypeScript)"),
            ("delve", "Delve (Go)"),
            ("codelldb", "CodeLLDB (Rust, C, C++)"),
            ("lldb-dap", "lldb-dap (C, C++, Swift)"),
            ("gdb", "GDB (C, C++)"),
            ("php-debug", "php-debug (PHP)"),
            ("rdbg", "rdbg (Ruby)"),
            ("bun-dap", "bun-dap (Bun)"),
        ];
        let tx = i18n::text_catalogs(cx);
        let label = tx.tx("Debug adapter", &[]);
        let state = self.input_for("debug_adapter");
        let open = self.select_open == Some("debug_adapter");
        self.select_field("debug_adapter", label, DEBUG_ADAPTERS, open, state, cx)
    }

    /// The input entity for `key` of the selected config, if it exists
    /// (`sync_form_inputs` fills it).
    fn input_for(&self, key: &str) -> Option<Entity<InputState>> {
        self.selected_config().and_then(|c| self.inputs.get(&c.id)).and_then(|m| m.get(key)).cloned()
    }

    /// The Modify options row (`Modify options` trigger, ConfigForm
    /// .tsx:557-571): opens the flag checklist. The value options TS
    /// adds through this menu (env files, stdin, output, before launch,
    /// build policy) are already rendered by the form in the port.
    fn modify_options_field(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut row = div().id("edit-dialog-modify-options").relative().flex().justify_end().gap(px(spacing.half));
        if self.modify_open {
            // Resolve every option label first: the rows' click
            // listeners need `cx` mutably, and `tx` borrows it.
            let options: Vec<(&'static str, String)> = [
                ("allow_parallel", "Allow multiple instances"),
                ("emulate_terminal", "Emulate terminal in output console"),
                ("include_system_env", "System environment variables are not passed"),
                ("output_file", "Save console output to file"),
                ("show_on_stdout", "Show console when a message is printed to stdout"),
                ("show_on_stderr", "Show console when a message is printed to stderr"),
                ("open_tool_window", "Open run/debug tool window when started"),
                ("focus_tool_window", "Focus run/debug tool window when started"),
            ]
            .into_iter()
            .map(|(key, label)| (key, tx.tx(label, &[])))
            .collect();
            let mut list = div()
                .id("edit-dialog-modify-options-list")
                .absolute()
                .top(px(20.0))
                .right(px(0.0))
                .w(px(280.0))
                .flex()
                .flex_col()
                .bg(theme.palette.bg_popup)
                .border_1()
                .border_color(theme.palette.border_popup)
                .rounded(px(crate::theme::IslandsTheme::RADIUS.popup))
                .shadow_lg();
            for (key, label) in options {
                let checked = self.run_extra_flag(key);
                list = list.child(
                    div()
                        .id(SharedString::from(format!("edit-dialog-modify-{key}")))
                        .role(Role::Button)
                        .tab_index(0)
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .h(px(super::pane::ROW_HEIGHT))
                        .px(px(spacing.one))
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, window, cx| {
                            this.toggle_run_extra(key, window, cx);
                        }))
                        .child(
                            div()
                                .id(SharedString::from(format!("edit-dialog-modify-check-{key}")))
                                .size(px(12.0))
                                .rounded(px(3.0))
                                .border_1()
                                .border_color(if checked { theme.accent() } else { theme.palette.border })
                                .when(checked, |b| b.bg(theme.accent())),
                        )
                        .child(
                            Label::new(label)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                );
            }
            row = row.child(list);
        }
        row.child(
            div()
                .id("edit-dialog-modify-options-trigger")
                .role(Role::Button)
                .tab_index(0)
                .h(px(22.0))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .gap(px(spacing.half))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                .on_click(cx.listener(|this, _e: &gpui_kit::ClickEvent, _window, cx| {
                    this.modify_open = !this.modify_open;
                    cx.notify();
                }))
                .child(
                    Label::new(tx.tx("Modify options", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
                .child(
                    Label::new(if self.modify_open { "▾" } else { "▸" })
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                ),
        )
    }

    /// The flag's current value on the selected config.
    fn run_extra_flag(&self, key: &str) -> bool {
        self.selected_config()
            .map(|c| match key {
                "allow_parallel" => c.allow_parallel,
                "emulate_terminal" => c.extras.emulate_terminal,
                "include_system_env" => c.extras.include_system_env,
                "output_file" => c.extras.output_file.is_some(),
                "show_on_stdout" => c.extras.show_on_stdout,
                "show_on_stderr" => c.extras.show_on_stderr,
                "open_tool_window" => c.extras.open_tool_window.unwrap_or(true),
                "focus_tool_window" => c.extras.focus_tool_window,
                _ => false,
            })
            .unwrap_or(false)
    }

    /// Flips one of the Modify options' flags on the selected config
    /// (`toggleOption`, ConfigForm.tsx:417-428).
    fn toggle_run_extra(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = self.selected_config().and_then(|c| self.configs.iter().position(|x| x.id == c.id)) {
            let config = &mut self.configs[at];
            match key {
                "allow_parallel" => config.allow_parallel = !config.allow_parallel,
                "emulate_terminal" => config.extras.emulate_terminal = !config.extras.emulate_terminal,
                "include_system_env" => config.extras.include_system_env = !config.extras.include_system_env,
                "show_on_stdout" => config.extras.show_on_stdout = !config.extras.show_on_stdout,
                "show_on_stderr" => config.extras.show_on_stderr = !config.extras.show_on_stderr,
                "open_tool_window" => {
                    let on = !(config.extras.open_tool_window.unwrap_or(true));
                    config.extras.open_tool_window = Some(on);
                }
                "focus_tool_window" => config.extras.focus_tool_window = !config.extras.focus_tool_window,
                _ => {}
            }
            // Keep the form's inputs in step with the flipped flag.
            self.sync_form_inputs(window, cx);
        }
        cx.notify();
    }

    /// The cwd macros row (`CwdMacroButton`, ConfigForm.tsx:298-345):
    /// a small button opening the macro list; picking appends the macro
    /// to the working directory input. The stored macros are expanded
    /// on the TS side at launch (`withExpandedCwd`); the port's backend
    /// launch path does not expand them yet.
    fn cwd_macro_button(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut col = div().id("edit-dialog-cwd-macros").relative().flex().justify_end().gap(px(spacing.half));
        if self.macros_open {
            let mut list = div()
                .id("edit-dialog-cwd-macros-list")
                .absolute()
                .top(px(20.0))
                .right(px(0.0))
                .w(px(220.0))
                .flex()
                .flex_col()
                .bg(theme.palette.bg_popup)
                .border_1()
                .border_color(theme.palette.border_popup)
                .rounded(px(crate::theme::IslandsTheme::RADIUS.popup))
                .shadow_lg();
            // Resolve every hint label first: the row's click listener
            // needs `cx` mutably, and `tx` borrows it.
            let macros: Vec<(String, String, String)> = [
                ("PROJECT_DIR", "Project root"),
                ("ContentRoot", "Content root"),
                ("MODULE_DIR", "Module directory"),
                ("MODULE_WORKING_DIR", "Module working directory"),
                ("USER_HOME", "User home directory"),
            ]
            .into_iter()
            .map(|(name, hint)| {
                let shown = format!("${name}$");
                let hint = tx.tx(hint, &[]);
                (name.to_owned(), shown, hint)
            })
            .collect();
            for (name, insert, hint) in macros {
                let insert_label = insert.clone();
                list = list.child(
                    div()
                        .id(SharedString::from(format!("edit-dialog-cwd-macro-{name}")))
                        .role(Role::Button)
                        .tab_index(0)
                        .flex()
                        .items_center()
                        .justify_between()
                        .h(px(super::pane::ROW_HEIGHT))
                        .px(px(spacing.one))
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, window, cx| {
                            this.insert_cwd_macro(insert.clone(), window, cx);
                        }))
                        .child(
                            Label::new(insert_label)
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                        .child(
                            Label::new(hint)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        ),
                );
            }
            col = col.child(list);
        }
        col.child(
            div()
                .id("edit-dialog-cwd-macros-trigger")
                .role(Role::Button)
                .tab_index(0)
                .h(px(22.0))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                .on_click(cx.listener(|this, _e: &gpui_kit::ClickEvent, _window, cx| {
                    this.macros_open = !this.macros_open;
                    cx.notify();
                }))
                .child(
                    Label::new(tx.tx("Insert Macro…", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                ),
        )
    }

    /// Appends `$NAME$` to the working directory input (the stored
    /// form; `CwdMacroButton`'s caret insertion keeps the port's
    /// append-only simplicity).
    fn insert_cwd_macro(&mut self, macro_text: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.input_for("cwd") {
            let current = state.read(cx).value().to_string();
            let next = format!("{current}{macro_text}");
            state.update(cx, |state, cx| state.set_value(next, window, cx));
        }
        self.macros_open = false;
        self.commit_selected_form(cx);
        cx.notify();
    }

    /// The env field: a button opening the env editor
    /// (ConfigForm.tsx:680-856); the parsed one-line text rides the
    /// config, the rows edit it.
    fn env_field(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let summary = self.selected_config().map(|c| edit_dialog::format_env(&c.env)).unwrap_or_default();
        div()
            .id("edit-dialog-field-env")
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .child(
                Label::new(tx.tx("Environment variables", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .when(!summary.is_empty(), |b| {
                b.child(
                    Label::new(summary)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
            })
            .child(
                div()
                    .id("edit-dialog-env-open")
                    .role(Role::Button)
                    .tab_index(0)
                    .h(px(26.0))
                    .px(px(spacing.one))
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                    .border_1()
                    .border_color(theme.palette.border)
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(|this, _e: &gpui_kit::ClickEvent, window, cx| {
                        this.open_env_editor(window, cx);
                    }))
                    .child(
                        Label::new(tx.tx("Edit environment variables", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
    }

    /// The before-launch rows + add button with its kind popup
    /// (BeforeLaunchTasks.tsx:23-78).
    fn before_launch_section(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let tasks = self.selected_config().map(|c| c.extras.before_launch.clone()).unwrap_or_default();
        let mut rows = div().id("edit-dialog-before-rows").flex().flex_col().gap(px(spacing.half));
        for (index, task) in tasks.iter().enumerate() {
            let label = edit_dialog::before_launch_label(task, &self.configs);
            let theme_row = theme.clone();
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("edit-dialog-before-row-{index}")))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .h(px(26.0))
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme_row.ink_secondary()),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("edit-dialog-before-remove-{index}")))
                            .role(Role::Button)
                            .tab_index(0)
                            .ml_auto()
                            .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, _window, cx| {
                                this.remove_before_launch(index, cx);
                            }))
                            .child(
                                Label::new(tx.tx("Remove", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme_row.ink_muted()),
                            ),
                    ),
            );
        }
        let mut section = div()
            .id("edit-dialog-field-before_launch")
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .child(
                Label::new(tx.tx("Before launch", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(rows)
            .child(
                div()
                    .id("edit-dialog-before-add")
                    .role(Role::Button)
                    .tab_index(0)
                    .h(px(26.0))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(|this, _e: &gpui_kit::ClickEvent, _window, cx| {
                        this.before_open = !this.before_open;
                        cx.notify();
                    }))
                    .child(
                        Label::new(tx.tx("Add before-launch task", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            .relative();
        if self.before_open {
            let kinds = [
                ("run", "Run another configuration"),
                ("build", "Build Project"),
                ("maven", "Run Maven goal"),
                ("gradle", "Run Gradle task"),
                ("tool", "Run external tool"),
                ("command", "Run shell command"),
                ("toolWindow", "Activate tool window"),
            ];
            let mut list = div().id("edit-dialog-before-popup-rows").flex().flex_col();
            for (kind, label) in kinds {
                let label = tx.tx(label, &[]);
                let theme_popup = theme.clone();
                list = list.child(
                    div()
                        .id(SharedString::from(format!("edit-dialog-before-popup-{kind}")))
                        .role(Role::Button)
                        .tab_index(0)
                        .flex()
                        .items_center()
                        .h(px(super::pane::ROW_HEIGHT))
                        .px(px(spacing.two))
                        .hover(|s| s.bg(theme_popup.palette.bg_tree_hover))
                        .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, window, cx| {
                            this.add_before_launch(kind, window, cx);
                        }))
                        .child(
                            Label::new(label)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme_popup.ink_secondary()),
                        ),
                );
            }
            section = section.child(
                div()
                    .id("edit-dialog-before-popup")
                    .absolute()
                    .top(px(0.0))
                    .left(px(spacing.two))
                    .w(px(240.0))
                    .flex()
                    .flex_col()
                    .bg(theme.palette.bg_popup)
                    .border_1()
                    .border_color(theme.palette.border_popup)
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.popup))
                    .shadow_lg()
                    .p(px(spacing.one))
                    .child(list),
            );
        }
        section
    }

    /// The templates form (`templateFor`'s ConfigForm, :713-735): name +
    /// the type's own fields + the TEMPLATE_KEYS extras.
    fn template_form(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let Some(Selection::Template(kind)) = self.selection.clone() else {
            return div().id("edit-dialog-template-form-empty").flex_1();
        };
        let Some(template) = self.template_for_selection() else {
            return div().id("edit-dialog-template-form-empty").flex_1();
        };
        let id = template.id.clone();
        let entry = self.inputs.get(&id).cloned();
        let mut form =
            div().id("edit-dialog-template-form").flex_1().flex().flex_col().p(px(spacing.two)).gap(px(spacing.one));
        if let Some(entry) = entry {
            // Resolve every field label first: the select control needs
            // `cx` mutably, and `tx` borrows it (form's precedent).
            let mut fields: Vec<(&'static crate::run::config_types::TypeField, String)> = Vec::new();
            if let Some(t) = config_types::type_for(&kind) {
                fields.extend(
                    t.fields.iter().filter(|f| f.is_visible(&template.extras.params)).map(|f| (f, tx.tx(f.label, &[]))),
                );
            }
            fields.extend(super::template_types::template_fields().into_iter().map(|f| (f, tx.tx(f.label, &[]))));
            if let Some(state) = entry.get("name").cloned() {
                form = form.child(
                    div()
                        .id("edit-dialog-field-name")
                        .flex()
                        .flex_col()
                        .gap(px(spacing.half))
                        .child(
                            Label::new(tx.tx("Name", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                        .child(Input::new(&state).h(px(28.)).w_full().aria_label("name")),
                );
            }
            for (f, label) in fields {
                let key = f.key;
                match f.control {
                    FieldControl::Checkbox => {
                        let checked = entry.get(key).map(|s| s.read(cx).value() == "true").unwrap_or(false);
                        let theme = theme.clone();
                        form = form.child(
                            div()
                                .id(SharedString::from(format!("edit-dialog-field-{key}")))
                                .flex()
                                .items_center()
                                .gap(px(spacing.one))
                                .h(px(28.0))
                                .role(Role::Button)
                                .tab_index(0)
                                .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, window, cx| {
                                    this.toggle_template_checkbox(key, window, cx);
                                }))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("edit-dialog-check-{key}")))
                                        .size(px(14.0))
                                        .rounded(px(3.0))
                                        .border_1()
                                        .border_color(if checked { theme.accent() } else { theme.palette.border })
                                        .when(checked, |b| b.bg(theme.accent())),
                                )
                                .child(
                                    Label::new(label)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary()),
                                ),
                        );
                    }
                    FieldControl::Select => {
                        let open = self.select_open == Some(key);
                        let state = entry.get(key).cloned();
                        let options = f.options;
                        form = form.child(self.select_field(key, label, options, open, state, cx));
                    }
                    _ => {
                        if let Some(state) = entry.get(key).cloned() {
                            form = form.child(
                                div()
                                    .id(SharedString::from(format!("edit-dialog-field-{key}")))
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing.half))
                                    .child(
                                        Label::new(label)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_secondary()),
                                    )
                                    .child(Input::new(&state).h(px(28.)).w_full().aria_label(key)),
                            );
                        }
                    }
                }
            }
        }
        div().id("edit-dialog-template-form-panel").flex_1().flex().flex_col().overflow_y_scroll().child(form)
    }

    fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let has_config = self.selected_config().is_some();
        div()
            .id("edit-dialog-toolbar")
            .relative()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .h(px(34.0))
            .px(px(spacing.two))
            .border_b_1()
            .border_color(theme.palette.border)
            .child(self.button(
                "edit-dialog-add",
                tx.tx("Add New Configuration", &[]),
                false,
                true,
                cx.listener(|this, _e, window, cx| {
                    this.add_open = !this.add_open;
                    let filter = this.add_filter.clone();
                    filter.update(cx, |state, cx| state.focus(window, cx));
                    cx.notify();
                }),
            ))
            .child(self.button(
                "edit-dialog-remove",
                tx.tx(
                    match &self.selection {
                        Some(Selection::Folder { .. }) => "Remove Folder",
                        _ => "Remove Configuration",
                    },
                    &[],
                ),
                false,
                true,
                cx.listener(|this, _e, window, cx| this.remove_selected(window, cx)),
            ))
            .child(self.button(
                "edit-dialog-copy",
                tx.tx("Copy Configuration", &[]),
                false,
                has_config,
                cx.listener(|this, _e, window, cx| this.duplicate_selected(window, cx)),
            ))
            .child(self.button(
                "edit-dialog-new-folder",
                tx.tx("Create New Folder", &[]),
                false,
                has_config,
                cx.listener(|this, _e, window, cx| this.new_folder(window, cx)),
            ))
            .child(self.button(
                "edit-dialog-move-up",
                tx.tx("Move Up", &[]),
                false,
                has_config,
                cx.listener(|this, _e, window, cx| this.move_selected(-1, window, cx)),
            ))
            .child(self.button(
                "edit-dialog-move-down",
                tx.tx("Move Down", &[]),
                false,
                has_config,
                cx.listener(|this, _e, window, cx| this.move_selected(1, window, cx)),
            ))
            .when(self.add_open, |b| b.child(self.add_popup(cx)))
    }

    /// The env editor overlay (EnvDialog, ConfigForm.tsx:704-856): a
    /// centered panel of key/value rows with add/remove and OK.
    fn env_editor(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let Some(rows) = self.env_rows.clone() else { return div().id("edit-dialog-env-editor-empty") };
        let mut list = div().id("edit-dialog-env-editor-rows").flex().flex_col().gap(px(spacing.one));
        for (index, (key_state, value_state)) in rows.iter().enumerate() {
            let theme_row = theme.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("edit-dialog-env-row-{index}")))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(
                        div()
                            .id(SharedString::from(format!("edit-dialog-env-key-{index}")))
                            .w(px(160.0))
                            .child(Input::new(key_state).h(px(26.)).w_full().aria_label("env key")),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("edit-dialog-env-value-{index}")))
                            .flex_1()
                            .child(Input::new(value_state).h(px(26.)).w_full().aria_label("env value")),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("edit-dialog-env-remove-{index}")))
                            .role(Role::Button)
                            .tab_index(0)
                            .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, _window, cx| {
                                this.env_remove_row(index, cx);
                            }))
                            .child(
                                Label::new(tx.tx("Remove", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme_row.ink_muted()),
                            ),
                    ),
            );
        }
        div()
            .id("edit-dialog-env-editor-overlay")
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _: &gpui_kit::MouseDownEvent, _window, _cx| {
                    // The panel stops propagation; the editor has no
                    // cancel (the TS dialog's only exit is OK).
                }),
            )
            .child(
                div()
                    .id("edit-dialog-env-editor-panel")
                    .w(px(520.0))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .p(px(spacing.two))
                    .bg(theme.palette.bg_popup)
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.popup))
                    .shadow_lg()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this, _: &gpui_kit::MouseDownEvent, _window, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .child(
                        Label::new(tx.tx("Environment variables", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(list)
                    .child(
                        div()
                            .id("edit-dialog-env-add")
                            .role(Role::Button)
                            .tab_index(0)
                            .h(px(26.0))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(|this, _e: &gpui_kit::ClickEvent, window, cx| {
                                this.env_add_row(window, cx);
                            }))
                            .child(
                                Label::new(tx.tx("Add", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    )
                    .child(div().id("edit-dialog-env-footer").flex().justify_end().child(self.button(
                        "edit-dialog-env-ok",
                        tx.tx("OK", &[]),
                        true,
                        true,
                        cx.listener(|this, _e: &ClickEvent, _window, cx| {
                            this.env_apply(cx);
                        }),
                    ))),
            )
    }
}

impl Render for EditConfigsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let can_save = self.can_save();
        let add_open = self.add_open;
        let title = i18n::text_catalogs(cx).tx("Run/Debug Configurations", &[]);
        let fix_hint = i18n::text_catalogs(cx).tx("Fix the highlighted fields", &[]);
        let cancel = i18n::text_catalogs(cx).tx("Cancel", &[]);
        let apply = i18n::text_catalogs(cx).tx("Apply", &[]);
        let ok = i18n::text_catalogs(cx).tx("OK", &[]);
        div()
            .id("edit-dialog-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    if this.add_open {
                        this.add_open = false;
                        cx.notify();
                    } else {
                        cx.stop_propagation();
                        cx.emit(EditConfigsEvent::Cancelled);
                    }
                } else if event.keystroke.key == "enter" && this.can_save() {
                    cx.stop_propagation();
                    this.apply_and_close(cx);
                } else if event.keystroke.key == "delete" {
                    this.remove_selected(window, cx);
                }
            }))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _: &gpui_kit::MouseDownEvent, _window, _cx| {
                    // The panel's own mousedown stops propagation, so a
                    // backdrop click never lands inside the panel.
                }),
            )
            .child(
                div()
                    .id("edit-dialog-panel")
                    .w(px(720.0))
                    .max_w(px(860.0))
                    .h(px(480.0))
                    .flex()
                    .flex_col()
                    .bg(theme.palette.bg_popup)
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.popup))
                    .overflow_hidden()
                    .shadow_lg()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this, _: &gpui_kit::MouseDownEvent, _window, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .child(
                        div()
                            .id("edit-dialog-title")
                            .p(px(spacing.two))
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(title)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(self.toolbar(cx))
                    .child(
                        div()
                            .id("edit-dialog-body")
                            .flex_1()
                            .flex()
                            .min_h_0()
                            .child(self.sidebar(cx))
                            .child(self.form(cx)),
                    )
                    .child(
                        div()
                            .id("edit-dialog-footer")
                            .p(px(spacing.two))
                            .border_t_1()
                            .border_color(theme.hairline())
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .child(
                                div()
                                    .id("edit-dialog-footer-hint")
                                    .flex_1()
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing.one))
                                    .child(
                                        Label::new(if can_save { String::new() } else { fix_hint.clone() })
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.danger()),
                                    )
                                    .when(self.mode == EditMode::Configs, |b| {
                                        b.child(
                                            div()
                                                .id("edit-dialog-templates-link")
                                                .role(Role::Button)
                                                .tab_index(0)
                                                .on_click(cx.listener(|this, _e: &ClickEvent, _window, cx| {
                                                    this.open_templates(cx);
                                                }))
                                                .child(
                                                    Label::new(
                                                        i18n::text_catalogs(cx).tx("Edit configuration templates", &[]),
                                                    )
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink_secondary()),
                                                ),
                                        )
                                    })
                                    .when(self.mode == EditMode::Configs && !self.import_sources.is_empty(), |b| {
                                        let sources = self.import_sources.clone();
                                        let theme = theme.clone();
                                        let mut row = div()
                                            .id("edit-dialog-import-links")
                                            .flex()
                                            .items_center()
                                            .gap(px(spacing.one));
                                        for source in sources {
                                            let theme = theme.clone();
                                            row = row.child(
                                                div()
                                                    .id(SharedString::from(format!("edit-dialog-import-{source}")))
                                                    .role(Role::Button)
                                                    .tab_index(0)
                                                    .on_click({
                                                        let source = source.clone();
                                                        cx.listener(move |this, _e: &ClickEvent, _window, cx| {
                                                            this.run_import(&source, cx);
                                                        })
                                                    })
                                                    .child(
                                                        Label::new(i18n::text_catalogs(cx).tx(
                                                            match source.as_str() {
                                                                "vscode" => "Import from VS Code",
                                                                "jetbrains" => "Import from JetBrains",
                                                                _ => "Import",
                                                            },
                                                            &[],
                                                        ))
                                                        .font_family(typography.font_ui)
                                                        .text_size(px(typography.fs_small))
                                                        .text_color(theme.ink_secondary()),
                                                    ),
                                            );
                                        }
                                        b.child(row)
                                    }),
                            )
                            .when(self.mode == EditMode::Configs, |b| {
                                b.child(self.button(
                                    "edit-dialog-run",
                                    i18n::text_catalogs(cx).tx("Run", &[]),
                                    false,
                                    can_save && self.selected_id().is_some(),
                                    cx.listener(|this, _e: &ClickEvent, _window, cx| {
                                        this.launch_selected(false, cx);
                                    }),
                                ))
                                .child(self.button(
                                    "edit-dialog-debug",
                                    i18n::text_catalogs(cx).tx("Debug", &[]),
                                    false,
                                    can_save && self.selected_id().is_some(),
                                    cx.listener(|this, _e: &ClickEvent, _window, cx| {
                                        this.launch_selected(true, cx);
                                    }),
                                ))
                            })
                            .child(self.button(
                                "edit-dialog-cancel",
                                cancel,
                                false,
                                true,
                                cx.listener(|_, _: &ClickEvent, _, cx| {
                                    cx.emit(EditConfigsEvent::Cancelled);
                                }),
                            ))
                            .child(self.button(
                                "edit-dialog-apply",
                                apply,
                                false,
                                can_save,
                                cx.listener(|this, _: &ClickEvent, _, cx| this.apply(cx)),
                            ))
                            .child(self.button(
                                "edit-dialog-ok",
                                ok,
                                true,
                                can_save,
                                cx.listener(|this, _: &ClickEvent, _, cx| this.apply_and_close(cx)),
                            )),
                    ),
            )
            .when(add_open, |b| b)
            .when(self.env_rows.is_some(), |b| b.child(self.env_editor(cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Bounds, TestAppContext, WindowBounds, WindowOptions, size};

    /// `launch_selected` must emit `Launch` carrying the committed form
    /// config, not an id looked up later (the pane lists reload async
    /// after the Save; an id read-back would miss a just-added config).
    #[gpui_kit::test]
    fn launch_emits_the_committed_config(cx: &mut TestAppContext) {
        let events: std::sync::Arc<std::sync::Mutex<Vec<EditConfigsEvent>>> = Default::default();
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.background_executor().allow_parking();
            ide_gpui::platform::theme::init(
                cx,
                ide_gpui::platform::theme::Theme::new(ide_gpui::platform::theme::ThemeMode::Light),
            );
            let _ = ide_gpui::platform::i18n::init(
                cx,
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
                None,
                "en",
            );
            let bounds = Bounds { origin: Default::default(), size: size(gpui_kit::px(900.), gpui_kit::px(700.)) };
            let for_subscription = events.clone();
            let (_window, dialog) = gpui_kit::open_window(
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                cx,
                |window, cx| {
                    let configs: Vec<RunConfig> = Vec::new();
                    let dialog = cx.new(|cx| EditConfigsDialog::new(configs, None, window, cx));
                    cx.subscribe(&dialog, move |_, event: &EditConfigsEvent, _| {
                        for_subscription.lock().unwrap().push(event.clone());
                    })
                    .detach();
                    dialog
                },
            )
            .unwrap();

            let window_handle = _window;
            let _ = cx.update_window(window_handle, |_, window, cx| {
                // A fresh config added in the dialog: the exact case that
                // raced — its id is not in any pre-save pane list.
                dialog.update(cx, |dialog, cx| {
                    dialog.add_config_of_kind("shell", window, cx);
                    dialog.uitest_set_field("name", "From the form", window, cx);
                    // The shell type derives its command from `path`.
                    dialog.uitest_set_field("path", "script.sh", window, cx);
                });
                dialog.update(cx, |dialog, cx| dialog.launch_selected(false, cx));
            });
        });
        cx.run_until_parked();
        let events = events.lock().unwrap();
        let Some(EditConfigsEvent::Launch { config, .. }) =
            events.iter().rev().find(|e| matches!(e, EditConfigsEvent::Launch { .. }))
        else {
            panic!("launch_selected emitted no Launch event");
        };
        assert_eq!(config.name, "From the form", "Launch carries the committed form value");
        assert_eq!(config.command, "script.sh", "the type's derived command line rides along");
    }
}
