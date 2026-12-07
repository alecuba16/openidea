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
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, KeyDownEvent, MouseButton, Role, ScrollHandle, Window,
    div, px,
};
use ide_gpui::platform::i18n;
use ide_run::RunConfig;

use super::config_types::{self, FieldControl};
use super::edit_dialog::{self, ExtraFolder, TreeRow};

/// What the dialog asks its owner to do (the breakpoint-dialog split).
pub enum EditConfigsEvent {
    /// OK or Apply: save `configs` (the user-only projection is the
    /// owner's call, `user_projection`) plus the removed detected ids.
    Save {
        configs: Vec<RunConfig>,
        removed_detected_ids: Vec<String>,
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
    Folder { kind: String, name: String },
    Group(String),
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
        let config = edit_dialog::new_config_of_type(kind, &self.configs, folder.as_deref());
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

    /// The visible rows, for the uitest count assert.
    pub fn uitest_row_count(&self) -> usize {
        edit_dialog::tree_rows(&self.configs, &self.extra_folders, &self.collapsed).len()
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

    fn sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let row_h = px(super::pane::ROW_HEIGHT);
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

    fn selection_key(&self) -> String {
        match &self.selection.clone() {
            Some(Selection::Config(id)) => format!("c:{id}"),
            Some(Selection::Folder { kind, name }) => format!("f:{kind}:{name}"),
            Some(Selection::Group(kind)) => format!("g:{kind}"),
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
    fn form(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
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
            form = form
                .child(field(
                    "name",
                    tx.tx("Name", &[]),
                    entry.get("name").cloned(),
                    errors.name.map(|e| tx.tx(e, &[])),
                ))
                .child(field("folder", tx.tx("Folder", &[]), entry.get("folder").cloned(), None));
            if let Some(t) = config_types::type_for(&config.kind) {
                // Resolve every visible field's label first: the select
                // renderer needs `cx` mutably, and `tx` borrows it.
                let visible: Vec<(&config_types::TypeField, String, bool)> = t
                    .fields
                    .iter()
                    .filter(|f| f.is_visible(&config.extras.params))
                    .map(|f| {
                        (
                            f,
                            if f.required { format!("{} *", tx.tx(f.label, &[])) } else { tx.tx(f.label, &[]) },
                            errors.missing.contains(&f.key),
                        )
                    })
                    .collect();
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
                    .child(field(
                        "command",
                        command_label,
                        entry.get("command").cloned(),
                        errors.command.map(|e| tx.tx(e, &[])),
                    ))
                    .child(field("arguments", arguments_label, entry.get("arguments").cloned(), None));
            }
            form = form.child(field("cwd", cwd_label, entry.get("cwd").cloned(), None));
        }
        div().id("edit-dialog-form-panel").flex_1().flex().flex_col().overflow_y_scroll().child(form)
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
                tx.tx("Add", &[]),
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
                        _ => "Remove",
                    },
                    &[],
                ),
                false,
                true,
                cx.listener(|this, _e, window, cx| this.remove_selected(window, cx)),
            ))
            .child(self.button(
                "edit-dialog-copy",
                tx.tx("Copy", &[]),
                false,
                has_config,
                cx.listener(|this, _e, window, cx| this.duplicate_selected(window, cx)),
            ))
            .child(self.button(
                "edit-dialog-new-folder",
                tx.tx("Create Folder", &[]),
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
                                div().id("edit-dialog-footer-hint").flex_1().child(
                                    Label::new(if can_save { String::new() } else { fix_hint.clone() })
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.danger()),
                                ),
                            )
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
    }
}
