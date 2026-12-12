//! File › New Project (wave-3 lane L): the wizard of `src/features/app/NewProject.tsx`
//! over the fully existing backend ops (`ide_host::ops::scaffold`): the generator
//! list with its search and group headings on the left, the chosen generator's
//! form on the right (name, location, git, the generator's fields plus a project
//! service's dynamic ones), then the progress view while `scaffold_create`
//! streams its steps and lines and the created folder opens as the project.
//!
//! Deferred from the TS: the wizard's own native window
//! (`newProjectWindow.tsx`), the Xcode template chooser step (the `platforms`
//! generators render as the one Xcode Project entry that selects the first of
//! them), remembered field values / location, the resizable split, and
//! `scaffold_free_name`'s auto-following name.

use crate::theme::IslandsTheme;
use gpui_kit::component::Icon;
use gpui_kit::component::Sizable;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::searchable_list::SearchableListItem;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::gpui::SharedString;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_scaffold::{Field, FieldKind, GeneratorInfo, Requirement, ScaffoldEvent, Values};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Dialog width (Dialog width={860}), clamped by the window.
const PANEL_WIDTH: f32 = 860.0;
/// The generator list's share (SplitPanel defaultSize 25%).
const SIDEBAR_WIDTH: f32 = 216.0;
const ROW_HEIGHT: f32 = 28.0;
const DRAIN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(60);
const DEFAULT_NAME: &str = "untitled";
const PATTERN_ERR: &str =
    "Use letters, digits, spaces, hyphens and underscores, starting with a letter, digit or underscore";
const TAKEN_ERR: &str = "A folder with this name already exists and is not empty";
const INVALID_VALUE: &str = "Invalid value";
const XCODE_ENTRY: &str = "xcode";
const FOLDER_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#;

/// What the shell does when the wizard is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewProjectEvent {
    /// The project was created; the shell opens its folder.
    Created { dir: String },
    /// A module was created (NewProject.tsx's moduleRoot arm, the values
    /// carry the generator's `jdk` field); the shell registers it
    /// (withNewModule) and keeps the project open.
    ModuleCreated { dir: String, jdk: String },
    /// A create failed: the message stays on the progress view.
    Failed { message: String },
    /// The wizard closed (Cancel / Escape / outside click).
    Closed,
}

impl EventEmitter<NewProjectEvent> for NewProjectOverlay {}

/// One list row: a generator, or the Xcode Project entry standing for the
/// `platforms` generators (groupedEntries' XCODE_ENTRY).
#[derive(Clone, Debug)]
struct GeneratorRow {
    id: String,
    name: String,
    group: String,
    keywords: Vec<String>,
}

impl SearchableListItem for GeneratorRow {
    type Value = String;

    fn title(&self) -> SharedString {
        SharedString::from(self.name.clone())
    }

    fn value(&self) -> &String {
        &self.id
    }

    fn matches(&self, query: &str) -> bool {
        let q = query.to_lowercase();
        self.keywords.iter().any(|k| k.to_lowercase().contains(&q))
    }
}

/// An option of a `choice` field.
#[derive(Clone, Debug)]
struct ChoiceRow {
    value: String,
    label: String,
}

impl SearchableListItem for ChoiceRow {
    type Value = String;

    fn title(&self) -> SharedString {
        SharedString::from(self.label.clone())
    }

    fn value(&self) -> &String {
        &self.value
    }
}

/// An option of an `sdk` field: automatic, or one installed SDK.
#[derive(Clone, Debug)]
struct SdkRow {
    value: String,
    label: String,
}

impl SearchableListItem for SdkRow {
    type Value = String;

    fn title(&self) -> SharedString {
        SharedString::from(self.label.clone())
    }

    fn value(&self) -> &String {
        &self.value
    }
}

/// One dependency of a `dependencies` field, inside its group.
#[derive(Clone, Debug)]
struct DependencyRow {
    id: String,
    name: String,
    description: String,
}

/// What the wizard is showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WizardView {
    /// The generator list + form.
    Form,
    /// The running (or failed) create: steps, lines, error.
    Progress,
}

/// The queued ScaffoldEvents of a running create (remote.rs's OutputQueue
/// shape): the Channel pushes from the host runtime, the drain task folds
/// them on the UI side. Step and line events share the queue, tagged.
#[derive(Default)]
struct EventQueue {
    events: std::sync::Mutex<Vec<(bool, String)>>,
    notify: tokio::sync::Notify,
}

impl EventQueue {
    fn push(&self, step: bool, text: String) {
        self.events.lock().unwrap().push((step, text));
        self.notify.notify_one();
    }

    fn take(&self) -> Vec<(bool, String)> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }

    async fn notified(&self) {
        self.notify.notified().await;
    }
}

/// A text field's live input, so edits persist across renders.
struct FieldInput {
    state: gpui_kit::Entity<InputState>,
    #[allow(dead_code)]
    subscription: gpui_kit::Subscription,
}

/// isModuleLocation (projectModules.ts:4-9): a module belongs to a strict
/// subfolder of the root, never the root itself, a sibling or an ancestor,
/// and no "."/".." segment sneaks past the prefix check.
pub fn is_module_location(root: &Path, path: &Path) -> bool {
    path != root
        && path.starts_with(root)
        && !path.components().any(|c| matches!(c.as_os_str().to_str(), Some(".") | Some("..")))
}

/// moduleBuildFiles (projectModules.ts:31-42): the generated build to
/// link, a POM path for Maven and the build directory for Gradle.
pub fn module_build_files(root: &str, path: &str, files: &[String]) -> (Option<String>, Option<String>) {
    debug_assert!(is_module_location(Path::new(root.trim_end_matches('/')), Path::new(path.trim_end_matches('/'))));
    let dir = path.trim_end_matches('/');
    let maven = files.iter().any(|f| f == "pom.xml").then(|| format!("{dir}/pom.xml"));
    let gradle = files
        .iter()
        .any(|f| ["build.gradle", "build.gradle.kts", "settings.gradle", "settings.gradle.kts"].contains(&f.as_str()))
        .then(|| dir.to_string());
    (maven, gradle)
}

pub struct NewProjectOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    view: WizardView,
    /// New Module mode (NewProject.tsx moduleRoot): the open project's
    /// root; the created folder stays inside it and nothing opens.
    module_root: Option<PathBuf>,
    /// `scaffold_catalog`'s generators, or the load error.
    catalog: Vec<GeneratorInfo>,
    catalog_error: Option<String>,
    /// The selected generator id.
    selected: String,
    /// The generator search (NewProjectDialog's query).
    query: gpui_kit::Entity<InputState>,
    name: gpui_kit::Entity<InputState>,
    location: gpui_kit::Entity<InputState>,
    /// The user's edits, per field id; the rest render defaults.
    edited: BTreeMap<String, String>,
    /// `scaffold_options`' fields for the selected generator, with its id
    /// (a project service's metadata); None until loaded.
    dynamic: Option<(String, Vec<Field>)>,
    dynamic_error: Option<String>,
    /// `scaffold_requirements` for the selected generator's values.
    requirements: Vec<Requirement>,
    /// `sdk_detect` results by kind ("jdk", "dotnet").
    sdks: BTreeMap<String, Vec<ide_sdk::Sdk>>,
    /// The target path `scaffold_target_taken` found taken.
    taken: Option<String>,
    /// The Create Git repository checkbox (shown while generator.git).
    git: bool,
    /// The select states of `choice` fields, by field id.
    selects: BTreeMap<String, gpui_kit::Entity<SelectState<Vec<ChoiceRow>>>>,
    /// The select states of `sdk` fields, by field id.
    sdk_selects: BTreeMap<String, gpui_kit::Entity<SelectState<Vec<SdkRow>>>>,
    /// The live inputs of `text` fields, by field id.
    text_inputs: BTreeMap<String, FieldInput>,
    /// The dependency groups of `dependencies` fields, by field id.
    dep_groups: BTreeMap<String, Vec<(String, Vec<DependencyRow>)>>,
    /// The running create's progress.
    steps: Vec<String>,
    lines: Vec<String>,
    error: Option<String>,
    /// The queued create events, drained while it runs.
    queue: Arc<EventQueue>,
    request: Option<ide_core::RequestId>,
    _load: Option<Task<()>>,
    _options: Option<Task<()>>,
    _check: Option<Task<()>>,
    _sdks: Option<Task<()>>,
    _drain: Option<Task<()>>,
    _op: Option<Task<()>>,
    _browse: Option<Task<()>>,
    focus_handle: FocusHandle,
}

impl NewProjectOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::build(host, None, String::new(), window, cx)
    }

    /// showNewModule (NewModule.tsx:17-29): the wizard over the open
    /// project in module mode. The location starts at the project root
    /// (the `directory` arg when it is inside it, NewModule.tsx:25); the
    /// git checkbox starts off (NewProject.tsx:356's `!moduleRoot`).
    pub fn new_module(
        host: Arc<ide_host::Host>,
        root: PathBuf,
        directory: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let root_str = root.to_string_lossy().into_owned();
        let location = match directory {
            Some(dir) if !dir.trim().is_empty() => {
                // NewModule.tsx:25: isSameOrInside(directory, root) else root.
                if is_module_location(&root, Path::new(dir.trim())) { dir } else { root_str.clone() }
            }
            _ => root_str.clone(),
        };
        Self::build(host, Some(root), location, window, cx)
    }

    fn build(
        host: Arc<ide_host::Host>,
        module_root: Option<PathBuf>,
        location: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search", &[])));
        let name = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(DEFAULT_NAME.to_string(), window, cx);
            state
        });
        let location = cx.new(|cx| {
            let initial = if location.is_empty() {
                std::env::var_os("HOME").map(|h| h.to_string_lossy().into_owned()).unwrap_or_default()
            } else {
                location.clone()
            };
            let mut state = InputState::new(window, cx);
            state.set_value(initial, window, cx);
            state
        });
        let mut this = Self {
            theme,
            host,
            view: WizardView::Form,
            // NewProject.tsx:356: git starts on, module mode starts off.
            git: module_root.is_none(),
            module_root,
            catalog: Vec::new(),
            catalog_error: None,
            selected: String::new(),
            query,
            name,
            location,
            edited: BTreeMap::new(),
            dynamic: None,
            dynamic_error: None,
            requirements: Vec::new(),
            sdks: BTreeMap::new(),
            taken: None,
            selects: BTreeMap::new(),
            sdk_selects: BTreeMap::new(),
            text_inputs: BTreeMap::new(),
            dep_groups: BTreeMap::new(),
            steps: Vec::new(),
            lines: Vec::new(),
            error: None,
            queue: Arc::default(),
            request: None,
            _load: None,
            _options: None,
            _check: None,
            _sdks: None,
            _drain: None,
            _op: None,
            _browse: None,
            focus_handle: cx.focus_handle(),
        };
        this.subscribe_name(window, cx);
        this.subscribe_location(window, cx);
        this.load_catalog(cx);
        this.name.update(cx, |state, cx| state.focus(window, cx));
        this
    }

    /// The catalog load (NewProjectDialog's first effect), then the default
    /// selection of the empty generator.
    fn load_catalog(&mut self, cx: &mut Context<Self>) {
        self._load = Some(cx.spawn(async move |this, cx| {
            let catalog = ide_host::ops::scaffold::scaffold_catalog();
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                this.catalog = catalog;
                this.select("empty".into(), window, cx);
                cx.notify();
            });
        }));
    }

    /// Name edits re-run the checks (the name gates everything below).
    fn subscribe_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.clone();
        let _ = cx.subscribe_in(&name, window, |this, _, event: &gpui_kit::component::input::InputEvent, _, cx| {
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                this.check(cx);
            }
        });
    }

    /// Location edits re-run the checks (the target path moves).
    fn subscribe_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let location = self.location.clone();
        let _ = cx.subscribe_in(&location, window, |this, _, event: &gpui_kit::component::input::InputEvent, _, cx| {
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                this.check(cx);
            }
        });
    }

    /// The selected generator, once the catalog is loaded.
    fn generator(&self) -> Option<&GeneratorInfo> {
        self.catalog.iter().find(|g| g.id == self.selected)
    }

    /// The generator's own fields plus the dynamic service's fields.
    fn fields(&self) -> Vec<&Field> {
        let mut own: Vec<&Field> = self.generator().map(|g| g.fields.iter().collect()).unwrap_or_default();
        if let Some((id, dynamic)) = &self.dynamic
            && id == &self.selected
        {
            own.extend(dynamic.iter());
        }
        own
    }

    /// effectiveValues: the name and `edited` plus every field's rendered
    /// default it lacks (newProjectTemplate.ts).
    fn effective_values(&self, cx: &Context<Self>) -> Values {
        let mut out: Values = BTreeMap::new();
        out.insert("name".into(), self.name.read(cx).value().trim().to_string());
        for (id, v) in &self.edited {
            out.insert(id.clone(), v.clone());
        }
        for f in self.fields() {
            if !out.contains_key(&f.id) {
                let rendered = ide_scaffold::render(&f.default, &out);
                out.insert(f.id.clone(), rendered);
            }
        }
        out
    }

    /// isVisible: each `visible` gate holds for the shown values.
    fn is_visible(field: &Field, values: &Values) -> bool {
        field
            .visible
            .iter()
            .all(|(id, allowed)| values.get(id).map(String::as_str).is_some_and(|v| allowed.iter().any(|a| a == v)))
    }

    /// projectFolder: the generator's `directory` template over the visible
    /// fields' values, else the name (newProjectTemplate.ts).
    fn project_folder(&self, cx: &Context<Self>) -> String {
        let name = self.name.read(cx).value().trim().to_string();
        let Some(directory) = self.generator().and_then(|g| g.directory.clone()) else {
            return name;
        };
        let fields = self.fields();
        let shown = self.effective_values(cx);
        let mut sent: Values = BTreeMap::new();
        sent.insert("name".into(), name.clone());
        for (id, v) in &self.edited {
            let visible = fields.iter().find(|f| &f.id == id).is_none_or(|f| Self::is_visible(f, &shown));
            if visible {
                sent.insert(id.clone(), v.clone());
            }
        }
        for f in fields {
            if !sent.contains_key(&f.id) {
                let rendered = ide_scaffold::render(&f.default, &sent);
                sent.insert(f.id.clone(), rendered);
            }
        }
        let folder = ide_scaffold::render(&directory, &sent);
        let folder = folder.trim();
        if folder.is_empty() { name } else { folder.to_string() }
    }

    /// namePatternError over the generator's `name_pattern`.
    fn name_pattern_error(&self, cx: &Context<Self>) -> Option<String> {
        let pattern = self.generator()?.name_pattern.clone()?;
        match regex::Regex::new(&pattern) {
            Ok(re) => (!re.is_match(self.name.read(cx).value().trim())).then(|| PATTERN_ERR.to_string()),
            Err(_) => None,
        }
    }

    /// Why the name cannot be used, or None (projectNameError + taken).
    fn name_error(&self, cx: &Context<Self>) -> Option<String> {
        let name = self.name.read(cx).value();
        if let Some(err) = ide_scaffold::name_error(&name) {
            return Some(err.to_string());
        }
        if let Some(err) = self.name_pattern_error(cx) {
            return Some(err);
        }
        let location = self.location.read(cx).value();
        if !location.trim().is_empty()
            && self.taken.as_deref() == Some(join_path(location.trim(), &self.project_folder(cx)).as_str())
        {
            return Some(TAKEN_ERR.to_string());
        }
        None
    }

    /// fieldError: a text field's `pattern` (newProjectTemplate.ts).
    fn field_error(field: &Field, value: &str) -> Option<&'static str> {
        if let FieldKind::Text { pattern: Some(pattern), .. } = &field.kind
            && let Ok(re) = regex::Regex::new(pattern)
            && !re.is_match(value.trim())
        {
            return Some(INVALID_VALUE);
        }
        None
    }

    /// The values the create submits: every visible field's shown value
    /// (createProject's submitted map).
    fn submitted(&self, cx: &Context<Self>) -> Values {
        let values = self.effective_values(cx);
        let mut submitted: Values = BTreeMap::new();
        submitted.insert("name".into(), values.get("name").cloned().unwrap_or_default());
        for f in self.fields() {
            if Self::is_visible(f, &values) {
                submitted.insert(f.id.clone(), values.get(&f.id).cloned().unwrap_or_default());
            }
        }
        submitted
    }

    /// Why Create is disabled: no generator, a name error, no location, a
    /// field error, the dynamic fields still loading, an unsatisfied
    /// requirement (the missing list under the form).
    fn blocking(&self, cx: &Context<Self>) -> Vec<String> {
        let tx = i18n::text_catalogs(cx);
        let mut out = Vec::new();
        let values = self.effective_values(cx);
        if self.generator().is_none() {
            out.push(tx.tx("Enter a project name", &[]));
            return out;
        }
        if let Some(err) = self.name_error(cx) {
            out.push(tx.tx_template(&err));
        }
        if self.location.read(cx).value().trim().is_empty() {
            out.push(tx.tx("Location:", &[]));
        } else if let Some(root) = &self.module_root {
            // NewProject.tsx:475-478: module mode replaces the location
            // errors with isModuleLocation's rule (projectModules.ts:4-9):
            // a strict subfolder, no "."/".." segments.
            let value = self.location.read(cx).value().trim().to_string();
            if !is_module_location(root, Path::new(value.trim_end_matches('/'))) {
                out.push(tx.tx("Create the module inside the opened project", &[]));
            }
        }
        for f in self.fields() {
            if Self::is_visible(f, &values) {
                continue;
            }
        }
        for f in self.fields() {
            if !Self::is_visible(f, &values) {
                continue;
            }
            let value = values.get(&f.id).map(String::as_str).unwrap_or("");
            if let Some(err) = Self::field_error(f, value) {
                out.push(format!("{}: {}", tx.tx_template(&f.label), tx.tx(err, &[])));
            }
        }
        if self.generator().is_some_and(|g| g.dynamic) && self.dynamic.is_none() {
            out.push(tx.tx("Loading options…", &[]));
        }
        for r in &self.requirements {
            if !r.satisfied {
                let line = if r.found.is_some() {
                    tx.tx(
                        "{program} {found} is installed, but this project needs {min} or later.",
                        &[
                            ("program", &r.program),
                            ("found", r.found.as_deref().unwrap_or("")),
                            ("min", r.min.as_deref().unwrap_or("")),
                        ],
                    )
                } else {
                    tx.tx("{program} is not installed.", &[("program", &r.program)])
                };
                let hint = if r.hint.is_empty() { String::new() } else { format!(" {}", tx.tx_template(&r.hint)) };
                out.push(format!("{line}{hint}"));
            }
        }
        out
    }

    /// The grouped list entries for the query (groupedEntries): the Xcode
    /// templates collapse into the one Xcode Project entry at the first of
    /// their positions.
    fn rows(&self, cx: &Context<Self>) -> Vec<(String, Vec<GeneratorRow>)> {
        let tx = i18n::text_catalogs(cx);
        let query = self.query.read(cx).value().trim().to_string();
        let xcode_matches = query.is_empty()
            || ["xcode project", "ios", "ipados", "macos", "apple", "iphone", "ipad", "swiftui", "app"]
                .iter()
                .any(|w| w.contains(&query.to_lowercase()));
        let mut groups: Vec<(String, Vec<GeneratorRow>)> = Vec::new();
        let mut xcode_listed = false;
        for g in &self.catalog {
            let mut entry = GeneratorRow {
                id: g.id.clone(),
                name: tx.tx_template(&g.name),
                group: tx.tx_template(&g.group),
                keywords: vec![g.name.clone(), g.group.clone(), g.id.clone()],
            };
            if !g.platforms.is_empty() {
                if xcode_listed || !(xcode_matches || entry.matches(&query)) {
                    continue;
                }
                entry.id = XCODE_ENTRY.into();
                entry.name = tx.tx("Xcode Project", &[]);
                entry.keywords.push("xcode project".into());
                xcode_listed = true;
            } else if !entry.matches(&query) {
                continue;
            }
            match groups.iter_mut().find(|(group, _)| group == &entry.group) {
                Some((_, rows)) => rows.push(entry),
                None => groups.push((entry.group.clone(), vec![entry])),
            }
        }
        groups
    }

    /// A generator (or the Xcode entry, which takes the first of its
    /// templates, like chooseTemplate's fallback) becomes the selection;
    /// the form state resets around it.
    fn select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let target = if id == XCODE_ENTRY {
            self.catalog.iter().find(|g| !g.platforms.is_empty()).map(|g| g.id.clone()).unwrap_or(id)
        } else {
            id
        };
        if target == self.selected && !self.catalog.is_empty() {
            return;
        }
        self.selected = target;
        self.dynamic = None;
        self.dynamic_error = None;
        self.requirements.clear();
        self.taken = None;
        self.selects.clear();
        self.sdk_selects.clear();
        self.text_inputs.clear();
        self.dep_groups.clear();
        self.git_offers(cx);
        self.build_field_widgets(window, cx);
        self.check(cx);
        self.detect_sdks(window, cx);
        cx.notify();
    }

    /// The git checkbox resets to offered (the generator's own git default).
    fn git_offers(&mut self, _cx: &Context<Self>) {
        self.git = self.generator().is_some_and(|g| g.git);
    }

    /// One select / live input / dependency-group set per field, rebuilt on
    /// selection and on dynamic field load (the TS renders them per pass;
    /// entities cannot live in a closure built there).
    fn build_field_widgets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let values = self.effective_values(cx);
        let placeholders: BTreeMap<String, String> = self
            .fields()
            .into_iter()
            .map(|f| {
                let ph = match &f.kind {
                    FieldKind::Text { placeholder, .. } => i18n::text_catalogs(cx).tx_template(placeholder),
                    _ => String::new(),
                };
                (f.id.clone(), ph)
            })
            .collect();
        let fields: Vec<Field> = self.fields().into_iter().cloned().collect();
        for f in &fields {
            if !Self::is_visible(f, &values) {
                continue;
            }
            let value = values.get(&f.id).cloned().unwrap_or_default();
            match &f.kind {
                FieldKind::Choice { options, .. } => {
                    let rows: Vec<ChoiceRow> =
                        options.iter().map(|o| ChoiceRow { value: o.value.clone(), label: o.label.clone() }).collect();
                    let selected = if value.is_empty() {
                        rows.first().map(|r| r.value.clone()).unwrap_or_default()
                    } else {
                        value
                    };
                    let state = cx.new(|cx| SelectState::new(rows, None, window, cx).searchable(true));
                    state.update(cx, |state, cx| state.set_selected_value(&selected, window, cx));
                    let field_id = f.id.clone();
                    let _ =
                        cx.subscribe_in(&state, window, move |this, _, event: &SelectEvent<Vec<ChoiceRow>>, _, cx| {
                            if let SelectEvent::Confirm(Some(v)) = event {
                                this.edited.insert(field_id.clone(), v.clone());
                                this.check(cx);
                                cx.notify();
                            }
                        });
                    self.selects.insert(f.id.clone(), state);
                }
                FieldKind::Dependencies { groups } => {
                    let collected: Vec<(String, Vec<DependencyRow>)> = groups
                        .iter()
                        .map(|g| {
                            (
                                g.name.clone(),
                                g.items
                                    .iter()
                                    .map(|i| DependencyRow {
                                        id: i.id.clone(),
                                        name: i.name.clone(),
                                        description: i.description.clone(),
                                    })
                                    .collect(),
                            )
                        })
                        .collect();
                    self.dep_groups.insert(f.id.clone(), collected);
                }
                FieldKind::Text { .. } => {
                    let placeholder = placeholders.get(&f.id).cloned().unwrap_or_default();
                    let initial = value.clone();
                    let input = cx.new(|cx| {
                        let mut state = InputState::new(window, cx).placeholder(placeholder);
                        state.set_value(initial, window, cx);
                        state
                    });
                    let field_id = f.id.clone();
                    let field_input = input.clone();
                    let subscription = cx.subscribe_in(
                        &input,
                        window,
                        move |this, _, event: &gpui_kit::component::input::InputEvent, _, cx| {
                            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                                let v = field_input.read(cx).value().trim().to_string();
                                this.edited.insert(field_id.clone(), v);
                                this.check(cx);
                                cx.notify();
                            }
                        },
                    );
                    self.text_inputs.insert(f.id.clone(), FieldInput { state: input, subscription });
                }
                _ => {}
            }
        }
    }

    /// `scaffold_options` while the generator has a project service, then
    /// `scaffold_requirements` + `scaffold_target_taken` over the current
    /// values (the TS re-runs them per value change, debounced there).
    fn check(&mut self, cx: &mut Context<Self>) {
        let Some(generator) = self.generator().cloned() else { return };
        let values = self.effective_values(cx);
        let location = self.location.read(cx).value().trim().to_string();
        let folder = self.project_folder(cx);
        let path = (!location.is_empty()).then(|| join_path(&location, &folder));
        let host = self.host.clone();
        let id = generator.id.clone();
        let dynamic = generator.dynamic;
        let request = ipc::next_request_id();
        let values_for_options = values.clone();
        self._options = Some(cx.spawn(async move |this, cx| {
            if !dynamic {
                return;
            }
            let options =
                ide_host::ops::scaffold::scaffold_options(&host, id.clone(), values_for_options, request).await;
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                match options {
                    Ok(fields) => this.dynamic = Some((id.clone(), fields)),
                    Err(e) if e.kind != ide_core::error::ErrorKind::Cancelled => this.dynamic_error = Some(e.message),
                    _ => {}
                }
                this.build_field_widgets(window, cx);
                this.check(cx);
                this.detect_sdks(window, cx);
                cx.notify();
            });
        }));
        let host = self.host.clone();
        let id = generator.id.clone();
        self._check = Some(cx.spawn(async move |this, cx| {
            let requirements = ide_host::ops::scaffold::scaffold_requirements(&host, id, values).await;
            let taken = match path.as_deref() {
                Some(p) => ide_host::ops::scaffold::scaffold_target_taken(std::path::PathBuf::from(location), folder)
                    .await
                    .unwrap_or(false)
                    .then(|| p.to_string()),
                None => None,
            };
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.requirements = requirements.unwrap_or_default();
                this.taken = taken;
                cx.notify();
            });
        }));
    }

    /// `sdk_detect` for every `sdk` field kind the selection uses.
    fn detect_sdks(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let kinds: Vec<String> = self
            .fields()
            .iter()
            .filter_map(|f| match &f.kind {
                FieldKind::Sdk { sdk, .. } => Some(sdk.clone()),
                _ => None,
            })
            .collect();
        let mut missing: Vec<String> = Vec::new();
        for kind in &kinds {
            if !self.sdks.contains_key(kind) {
                missing.push(kind.clone());
            }
        }
        if missing.is_empty() {
            return;
        }
        let host = self.host.clone();
        self._sdks = Some(cx.spawn(async move |this, cx| {
            for kind in missing {
                let parsed = match kind.as_str() {
                    "jdk" => Some(ide_sdk::SdkKind::Jdk),
                    "dotnet" => Some(ide_sdk::SdkKind::Dotnet),
                    _ => None,
                };
                let Some(parsed) = parsed else { continue };
                let found =
                    ide_host::ops::sdk::sdk_detect(&host, ide_gpui::platform::window::WindowRegistry::MAIN, parsed)
                        .await
                        .unwrap_or_default();
                let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                    this.sdks.insert(kind.clone(), found);
                    this.build_sdk_widgets(window, cx);
                    cx.notify();
                });
            }
        }));
    }

    /// The sdk select states are built once detection returns (Detecting…
    /// placeholder first is deferred; they render after detection).
    fn build_sdk_widgets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let detecting = i18n::text_catalogs(cx).tx("Detecting…", &[]);
        let automatic = i18n::text_catalogs(cx).tx("Automatic", &[]);
        let values = self.effective_values(cx);
        let fields: Vec<Field> = self.fields().into_iter().cloned().collect();
        for f in &fields {
            let FieldKind::Sdk { sdk, version, min } = &f.kind else { continue };
            if !Self::is_visible(f, &values) || self.sdk_selects.contains_key(&f.id) {
                continue;
            }
            let installed = self.sdks.get(sdk).cloned().unwrap_or_default();
            let value = values.get(&f.id).cloned().unwrap_or_default();
            let mut rows: Vec<SdkRow> = vec![SdkRow {
                value: String::new(),
                label: if installed.is_empty() { detecting.clone() } else { automatic.clone() },
            }];
            for s in &installed {
                if let Some(m) = min.as_deref()
                    && !version_at_least(s.version.as_deref().unwrap_or(""), m)
                {
                    continue;
                }
                rows.push(SdkRow {
                    value: if *version {
                        s.version.clone().unwrap_or_default()
                    } else {
                        s.home
                            .clone()
                            .map(|h| h.to_string_lossy().into_owned())
                            .unwrap_or_else(|| s.path.to_string_lossy().into_owned())
                    },
                    label: s.name.clone(),
                });
            }
            if !value.is_empty() && !rows.iter().any(|r| r.value == value) && !installed.is_empty() {
                rows.push(SdkRow { value: value.clone(), label: value.clone() });
            }
            let state = cx.new(|cx| SelectState::new(rows, None, window, cx).searchable(true));
            state.update(cx, |state, cx| state.set_selected_value(&value, window, cx));
            let field_id = f.id.clone();
            let _ = cx.subscribe_in(&state, window, move |this, _, event: &SelectEvent<Vec<SdkRow>>, _, cx| {
                if let SelectEvent::Confirm(Some(v)) = event {
                    this.edited.insert(field_id.clone(), v.clone());
                    this.check(cx);
                    cx.notify();
                }
            });
            self.sdk_selects.insert(f.id.clone(), state);
        }
    }

    /// Browse…: the OS folder picker into the location field.
    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        let location = self.location.clone();
        self._browse = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(dir) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                location.update(cx, |state, cx| state.set_value(dir.to_string_lossy().into_owned(), window, cx));
                this.check(cx);
            });
        }));
    }

    /// Create (createProject): the streaming `scaffold_create` with the
    /// request id + Channel; the events queue and the drain task folds them
    /// into the progress view; the created folder emits to the shell.
    fn create(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.request.is_some() || !self.blocking(cx).is_empty() {
            return;
        }
        let Some(generator) = self.generator() else { return };
        let request = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request);
        let queue = self.queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            let Ok(event) = serde_json::from_value::<ide_scaffold::ScaffoldEventDto>(value.clone()) else { return };
            match event {
                ide_scaffold::ScaffoldEventDto::Step { text } => queue.push(true, text),
                ide_scaffold::ScaffoldEventDto::Line { text } => queue.push(false, text),
            }
        }));
        let channel = stream.ops_channel::<ScaffoldEvent>();
        let req = ide_scaffold::CreateRequest {
            generator: generator.id.clone(),
            location: std::path::PathBuf::from(self.location.read(cx).value().trim()).into(),
            name: self.name.read(cx).value().trim().to_string(),
            git: self.git && generator.git,
            values: self.submitted(cx),
        };
        self.request = Some(request);
        self.steps.clear();
        self.lines.clear();
        self.error = None;
        self.view = WizardView::Progress;
        let drain_queue = self.queue.clone();
        self._drain = Some(cx.spawn(async move |this, cx| {
            loop {
                drain_queue.notified().await;
                cx.background_executor().timer(DRAIN_INTERVAL).await;
                let events = drain_queue.take();
                let stopped = this.update(cx, |this: &mut Self, cx| {
                    let live = this.request.is_some();
                    if !events.is_empty() {
                        for (step, text) in events {
                            if step {
                                this.steps.push(text);
                            } else {
                                this.lines.push(text);
                                if this.lines.len() > 200 {
                                    this.lines.remove(0);
                                }
                            }
                        }
                        if live {
                            cx.notify();
                        }
                    }
                    !live
                });
                if stopped.unwrap_or(true) {
                    break;
                }
            }
        }));
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ide_host::ops::scaffold::scaffold_create(&host, req, request, channel).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.request = None;
                let tail = this.queue.take();
                this._drain = None;
                drop(subscription);
                for (step, text) in tail {
                    if step {
                        this.steps.push(text);
                    } else {
                        this.lines.push(text);
                    }
                }
                let cancelled = matches!(&result, Err(e) if e.kind == ide_core::error::ErrorKind::Cancelled);
                if cancelled {
                    // The TS clears the job and returns to the form.
                    this.view = WizardView::Form;
                    this.steps.clear();
                    this.lines.clear();
                    cx.notify();
                    return;
                }
                match result {
                    Ok(dir) => {
                        let dir = dir.to_string_lossy().into_owned();
                        if let Some(_root) = &this.module_root {
                            // NewModule.tsx:48: the jdk field the generator
                            // submitted (empty when it has none).
                            let jdk = this.submitted(cx).get("jdk").cloned().unwrap_or_default();
                            cx.emit(NewProjectEvent::ModuleCreated { dir, jdk });
                        } else {
                            cx.emit(NewProjectEvent::Created { dir });
                        }
                    }
                    Err(e) => {
                        this.error = Some(e.message.clone());
                        cx.emit(NewProjectEvent::Failed { message: e.message });
                        cx.notify();
                    }
                }
            });
        }));
        cx.notify();
    }

    /// Cancel / Escape / outside click: the running create cancels, the
    /// form closes.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.request.take() {
            let host = self.host.clone();
            self._op = Some(cx.spawn(async move |this, cx| {
                ide_host::ops::project::cancel_request(&host, request);
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.view = WizardView::Form;
                    cx.notify();
                });
            }));
        } else {
            cx.emit(NewProjectEvent::Closed);
        }
        cx.notify();
    }

    /// A dependency toggle of a `dependencies` field (DependencyPicker).
    fn toggle_dependency(&mut self, field: &str, dep: &str, cx: &mut Context<Self>) {
        let value = self.edited.get(field).cloned().unwrap_or_default();
        let mut chosen: Vec<String> = value.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect();
        match chosen.iter().position(|d| d == dep) {
            Some(ix) => {
                chosen.remove(ix);
            }
            None => chosen.push(dep.to_string()),
        }
        self.edited.insert(field.to_string(), chosen.join(","));
        self.check(cx);
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_ref() {
            "escape" => {
                cx.stop_propagation();
                self.cancel(cx);
            }
            "enter" if self.view == WizardView::Form => {
                cx.stop_propagation();
                self.create(window, cx);
            }
            _ => {}
        }
    }

    // ---- uitest seams ----

    /// The open view: 1 form, 2 progress.
    pub fn view_kind(&self) -> u8 {
        match self.view {
            WizardView::Form => 1,
            WizardView::Progress => 2,
        }
    }

    pub fn selected_generator(&self) -> &str {
        &self.selected
    }

    pub fn catalog_len(&self) -> usize {
        self.catalog.len()
    }

    pub fn progress_steps(&self) -> &[String] {
        &self.steps
    }

    pub fn progress_lines(&self) -> &[String] {
        &self.lines
    }

    pub fn progress_error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn blocking_labels(&self, cx: &Context<Self>) -> Vec<String> {
        self.blocking(cx)
    }

    pub fn uitest_set_name(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        self.check(cx);
    }

    pub fn uitest_set_location(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.location.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        self.check(cx);
    }

    pub fn uitest_set_query(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        cx.notify();
    }

    pub fn uitest_select(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.select(id.to_string(), window, cx);
    }

    pub fn uitest_set_field(&mut self, id: &str, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.edited.insert(id.to_string(), value.to_string());
        self.build_field_widgets(window, cx);
        self.check(cx);
        cx.notify();
    }

    pub fn uitest_set_git(&mut self, git: bool, cx: &mut Context<Self>) {
        self.git = git;
        cx.notify();
    }

    pub fn uitest_toggle_dependency(&mut self, field: &str, dep: &str, cx: &mut Context<Self>) {
        self.toggle_dependency(field, dep, cx);
    }

    pub fn uitest_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.create(window, cx);
    }

    pub fn uitest_cancel(&mut self, cx: &mut Context<Self>) {
        self.cancel(cx);
    }
}

impl Render for NewProjectOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let vw = _window.bounds().size.width.as_f32();
        let width = PANEL_WIDTH.min(vw - 24.0);
        let left = ((vw - width) / 2.0).max(0.0);
        let title = if self.module_root.is_some() {
            // NewProject.tsx:584: module mode titles the dialog New Module.
            i18n::text_catalogs(cx).tx("New Module", &[])
        } else {
            i18n::text_catalogs(cx).tx("New Project", &[])
        };
        let running = self.view == WizardView::Progress;
        let invalid = !self.blocking(cx).is_empty();
        let failed = self.error.is_some();
        let create_label = i18n::text_catalogs(cx).tx("Create", &[]);
        let cancel_label = i18n::text_catalogs(cx).tx("Cancel", &[]);
        let close_label = i18n::text_catalogs(cx).tx("Close", &[]);
        let blocking_label = (!running).then(|| self.blocking(cx).first().cloned()).flatten();

        let form = self.render_form(cx).into_any_element();
        let progress = self.render_progress(cx).into_any_element();

        div()
            .id("new-project-overlay")
            .aria_label(title.clone())
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|this, _: &gpui_kit::MouseDownEvent, _, cx| {
                    if this.view == WizardView::Form {
                        cx.stop_propagation();
                        cx.emit(NewProjectEvent::Closed);
                    }
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("new-project-anchor").absolute().left(px(left)).top(px(120.0)).child(
                    div()
                        .id("new-project-panel")
                        .w(px(width))
                        .h(px(if running { 420.0 } else { 520.0 }))
                        .flex()
                        .flex_col()
                        .bg(theme.palette.bg_popup)
                        .border_1()
                        .border_color(theme.hairline())
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .overflow_hidden()
                        .shadow_lg()
                        .child(
                            div()
                                .id("new-project-header")
                                .flex()
                                .flex_none()
                                .items_center()
                                .px(px(spacing.two))
                                .h(px(32.0))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(
                                    Label::new(title)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme.ink()),
                                ),
                        )
                        .child(if running { progress } else { form })
                        .child(
                            div()
                                .id("new-project-footer")
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_between()
                                .px(px(spacing.two))
                                .h(px(44.0))
                                .border_t_1()
                                .border_color(theme.hairline())
                                .child(div().id("np-blocking").flex_1().min_w_0().overflow_hidden().children(
                                    blocking_label.clone().map(|b| {
                                        Label::new(b)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.danger())
                                    }),
                                ))
                                .child(
                                    div()
                                        .id("np-buttons")
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .gap(px(spacing.one))
                                        .when(running, |b| {
                                            b.child(
                                                div()
                                                    .id("np-cancel")
                                                    .role(gpui_kit::gpui::accesskit::Role::Button)
                                                    .tab_index(0)
                                                    .aria_label(cancel_label.clone())
                                                    .h(px(ROW_HEIGHT))
                                                    .flex()
                                                    .items_center()
                                                    .px(px(spacing.one))
                                                    .rounded(px(IslandsTheme::RADIUS.small))
                                                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                        this.cancel(cx);
                                                    }))
                                                    .child(
                                                        Label::new(if failed {
                                                            close_label.clone()
                                                        } else {
                                                            cancel_label.clone()
                                                        })
                                                        .font_family(typography.font_ui)
                                                        .text_size(px(typography.fs_small))
                                                        .text_color(theme.ink()),
                                                    ),
                                            )
                                        })
                                        .when(!running, |b| {
                                            b.child(
                                                div()
                                                    .id("np-create")
                                                    .role(gpui_kit::gpui::accesskit::Role::Button)
                                                    .tab_index(0)
                                                    .aria_label(create_label.clone())
                                                    .h(px(ROW_HEIGHT))
                                                    .flex()
                                                    .items_center()
                                                    .px(px(spacing.one))
                                                    .rounded(px(IslandsTheme::RADIUS.small))
                                                    .when(invalid, |s| s.opacity(0.4))
                                                    .when(!invalid, |s| s.bg(theme.accent()))
                                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                                        if this.blocking(cx).is_empty() {
                                                            this.create(window, cx);
                                                        }
                                                    }))
                                                    .child(
                                                        Label::new(create_label.clone())
                                                            .font_family(typography.font_ui)
                                                            .text_size(px(typography.fs_small))
                                                            .text_color(if invalid {
                                                                theme.ink_faint()
                                                            } else {
                                                                theme.island()
                                                            }),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .id("np-cancel-form")
                                                    .role(gpui_kit::gpui::accesskit::Role::Button)
                                                    .tab_index(0)
                                                    .aria_label(cancel_label.clone())
                                                    .h(px(ROW_HEIGHT))
                                                    .flex()
                                                    .items_center()
                                                    .px(px(spacing.one))
                                                    .rounded(px(IslandsTheme::RADIUS.small))
                                                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                                        cx.emit(NewProjectEvent::Closed);
                                                    }))
                                                    .child(
                                                        Label::new(cancel_label.clone())
                                                            .font_family(typography.font_ui)
                                                            .text_size(px(typography.fs_small))
                                                            .text_color(theme.ink_secondary()),
                                                    ),
                                            )
                                        }),
                                ),
                        ),
                ),
            )
    }
}

impl NewProjectOverlay {
    /// The generator list + the form view (the SplitGroup layout).
    fn render_form(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let search_label = i18n::text_catalogs(cx).tx("Search generators", &[]);
        let name_label = i18n::text_catalogs(cx).tx("Name:", &[]);
        let location_label = i18n::text_catalogs(cx).tx("Location:", &[]);
        let browse_label = i18n::text_catalogs(cx).tx("Browse…", &[]);
        let path_label = if self.module_root.is_some() {
            // NewProject.tsx:697: module mode names the module path.
            i18n::text_catalogs(cx).tx("Module will be created in: {path}", &[("path", "")])
        } else {
            i18n::text_catalogs(cx).tx("Project will be created in: {path}", &[("path", "")])
        };
        let git_label = i18n::text_catalogs(cx).tx("Create Git repository", &[]);
        let loading_label = i18n::text_catalogs(cx).tx("Loading options…", &[]);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let query = self.query.clone();
        let name = self.name.clone();
        let location = self.location.clone();
        let rows = self.rows(cx);
        let selected = self.selected.clone();
        let is_xcode = self.generator().is_some_and(|g| !g.platforms.is_empty());
        let fields: Vec<Field> = self.fields().into_iter().cloned().collect();
        let values = self.effective_values(cx);
        let name_error = self.name_error(cx);
        let git = self.git;
        let catalog_error = self.catalog_error.clone();
        let dynamic_error = self.dynamic_error.clone();
        let loading_dynamic = self.generator().is_some_and(|g| g.dynamic) && self.dynamic.is_none();
        let path = {
            let location = self.location.read(cx).value().trim().to_string();
            let folder = self.project_folder(cx);
            (!location.is_empty()).then(|| join_path(&location, &folder))
        };
        let selects = self.selects.clone();
        let sdk_selects = self.sdk_selects.clone();
        let dep_groups = self.dep_groups.clone();
        let field_rows: Vec<gpui_kit::AnyElement> = fields
            .iter()
            .filter(|f| Self::is_visible(f, &values))
            .map(|f| self.render_field(f, &values, &selects, &sdk_selects, &dep_groups, cx).into_any_element())
            .collect();
        let description =
            self.generator().map(|g| i18n::text_catalogs(cx).tx_template(&g.description)).filter(|d| !d.is_empty());

        div()
            .id("new-project-body")
            .flex_1()
            .min_h_0()
            .flex()
            .child(
                div()
                    .id("new-project-sidebar")
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(SIDEBAR_WIDTH))
                    .border_r_1()
                    .border_color(theme.hairline())
                    .p(px(spacing.one))
                    .gap(px(spacing.one))
                    .child(Input::new(&query).h(px(ROW_HEIGHT)).w_full().aria_label(search_label.clone()))
                    .child(
                        div()
                            .id("new-project-generators")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(spacing.one))
                            .children(catalog_error.map(|e| {
                                div().id("new-project-catalog-error").child(
                                    Label::new(i18n::text_catalogs(cx).tx_template(&e))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.danger()),
                                )
                            }))
                            .children(rows.into_iter().map(|(group, entries)| {
                                div()
                                    .id(SharedString::from(format!("np-group-{}", group)))
                                    .flex()
                                    .flex_col()
                                    .child(
                                        Label::new(group)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_faint()),
                                    )
                                    .children(entries.into_iter().map(|entry| {
                                        let row_selected =
                                            if entry.id == XCODE_ENTRY { is_xcode } else { entry.id == selected };
                                        let id = entry.id.clone();
                                        let display = entry.name.clone();
                                        let theme = theme.clone();
                                        div()
                                            .id(SharedString::from(format!("np-entry-{}", id)))
                                            .role(gpui_kit::gpui::accesskit::Role::Button)
                                            .tab_index(0)
                                            .h(px(ROW_HEIGHT))
                                            .flex()
                                            .items_center()
                                            .gap(px(spacing.one))
                                            .px(px(spacing.one))
                                            .rounded(px(IslandsTheme::RADIUS.small))
                                            .when(row_selected, |b| b.bg(theme.palette.bg_stripe_selected))
                                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                            .child(
                                                Icon::default()
                                                    .data(FOLDER_SVG)
                                                    .with_size(px(14.0))
                                                    .text_color(theme.ink_muted()),
                                            )
                                            .child(
                                                Label::new(display)
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink()),
                                            )
                                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                                this.select(id.clone(), window, cx);
                                            }))
                                    }))
                            })),
                    ),
            )
            .child(
                div()
                    .id("new-project-form")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(spacing.one_half))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .children(description.map(|d| {
                        div().id("np-description").child(
                            Label::new(d)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                    }))
                    .child(
                        div()
                            .id("np-name-row")
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .child(
                                Label::new(name_label.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(Input::new(&name).h(px(ROW_HEIGHT)).w(px(220.0)).aria_label(name_label.clone()))
                            .when_some(name_error, |row, err| {
                                row.child(
                                    Label::new(i18n::text_catalogs(cx).tx_template(&err))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.danger()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("np-location-row")
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .child(
                                Label::new(location_label.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(
                                Input::new(&location).h(px(ROW_HEIGHT)).w(px(320.0)).aria_label(location_label.clone()),
                            )
                            .child(
                                div()
                                    .id("np-browse")
                                    .role(gpui_kit::gpui::accesskit::Role::Button)
                                    .tab_index(0)
                                    .aria_label(browse_label.clone())
                                    .h(px(ROW_HEIGHT))
                                    .flex()
                                    .items_center()
                                    .px(px(spacing.one))
                                    .rounded(px(IslandsTheme::RADIUS.small))
                                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.browse(window, cx);
                                    }))
                                    .child(
                                        Label::new(browse_label.clone())
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            ),
                    )
                    .when_some(path, |form, path| {
                        form.child(
                            Label::new(path_label.replacen("{path}", &path, 1))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                    })
                    // NewProject.tsx:699: module mode never offers git.
                    .when(self.module_root.is_none() && self.generator().is_some_and(|g| g.git), |form| {
                        form.child(Checkbox::new("np-git").label(git_label.clone()).checked(git).on_click(cx.listener(
                            |this, checked: &bool, _, cx| {
                                this.git = *checked;
                                cx.notify();
                            },
                        )))
                    })
                    .children(field_rows)
                    .when(loading_dynamic, |form| {
                        form.child(
                            Label::new(loading_label.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                    })
                    .children(dynamic_error.map(|e| {
                        div().id("np-dynamic-error").child(
                            Label::new(i18n::text_catalogs(cx).tx_template(&e))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.danger()),
                        )
                    })),
            )
    }

    /// One FieldRow (FieldRow's control by kind).
    fn render_field(
        &mut self,
        f: &Field,
        values: &Values,
        selects: &BTreeMap<String, gpui_kit::Entity<SelectState<Vec<ChoiceRow>>>>,
        sdk_selects: &BTreeMap<String, gpui_kit::Entity<SelectState<Vec<SdkRow>>>>,
        dep_groups: &BTreeMap<String, Vec<(String, Vec<DependencyRow>)>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let field_label = i18n::text_catalogs(cx).tx_template(&f.label);
        let value = values.get(&f.id).cloned().unwrap_or_default();
        let hint = (!f.hint.is_empty()).then(|| i18n::text_catalogs(cx).tx_template(&f.hint));
        let field_id = f.id.clone();
        let error = Self::field_error(f, &value);

        let label = Label::new(field_label.clone())
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_small))
            .text_color(theme.ink_secondary());

        match &f.kind {
            FieldKind::Checkbox => div()
                .id(SharedString::from(format!("np-field-{}", f.id)))
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .child(label)
                .child(
                    Checkbox::new(SharedString::from(format!("np-check-{}", f.id)))
                        .label(field_label)
                        .checked(value == "true")
                        .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                            this.edited.insert(field_id.clone(), if *checked { "true".into() } else { "false".into() });
                            this.check(cx);
                            cx.notify();
                        })),
                )
                .into_any_element(),
            FieldKind::Choice { .. } => {
                let Some(state) = selects.get(&f.id) else {
                    return div().into_any_element();
                };
                div()
                    .id(SharedString::from(format!("np-field-{}", f.id)))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(label)
                    .child(
                        Select::new(state)
                            .placeholder(SharedString::from(field_label.clone()))
                            .accessibility_label(SharedString::from(field_label))
                            .w(px(240.0)),
                    )
                    .into_any_element()
            }
            FieldKind::Sdk { .. } => {
                let Some(state) = sdk_selects.get(&f.id) else {
                    return div().into_any_element();
                };
                div()
                    .id(SharedString::from(format!("np-field-{}", f.id)))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(label)
                    .child(
                        Select::new(state)
                            .placeholder(SharedString::from(i18n::text_catalogs(cx).tx("Detecting…", &[])))
                            .accessibility_label(SharedString::from(field_label))
                            .w(px(240.0)),
                    )
                    .into_any_element()
            }
            FieldKind::Dependencies { .. } => {
                let groups = dep_groups.get(&f.id).cloned().unwrap_or_default();
                div()
                    .id(SharedString::from(format!("np-field-{}", f.id)))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .child(label)
                    .children(groups.into_iter().map(|(gname, deps)| {
                        div()
                            .id(SharedString::from(format!("np-dep-group-{}", gname)))
                            .flex()
                            .flex_col()
                            .child(
                                Label::new(gname)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                            .children(deps.into_iter().map(|dep| {
                                let dep_field = f.id.clone();
                                let dep_id = dep.id.clone();
                                let dep_name = dep.name.clone();
                                let checked = value.split(',').any(|c| c == dep_id);
                                div()
                                    .id(SharedString::from(format!("np-dep-{}", dep_id)))
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing.one))
                                    .child(
                                        Checkbox::new(SharedString::from(format!("np-dep-check-{}", dep_id)))
                                            .label(dep_name)
                                            .checked(checked)
                                            .on_click(cx.listener(move |this, _checked: &bool, _, cx| {
                                                this.toggle_dependency(&dep_field, &dep_id, cx);
                                            })),
                                    )
                                    .child(
                                        Label::new(dep.description)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_faint()),
                                    )
                            }))
                    }))
                    .into_any_element()
            }
            FieldKind::Text { readonly, .. } => {
                let Some(input) = self.text_inputs.get(&f.id) else {
                    return div().into_any_element();
                };
                let mut input_el = Input::new(&input.state)
                    .h(px(ROW_HEIGHT))
                    .w(px(240.0))
                    .aria_label(SharedString::from(field_label.clone()));
                if *readonly {
                    input_el = input_el.readonly(true);
                }
                let mut row = div()
                    .id(SharedString::from(format!("np-field-{}", f.id)))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(label)
                    .child(input_el);
                if let Some(err) = error {
                    row = row.child(
                        Label::new(i18n::text_catalogs(cx).tx(err, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    );
                }
                if let Some(hint) = hint {
                    row = row.child(
                        Label::new(hint)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    );
                }
                row.into_any_element()
            }
        }
    }

    /// The progress view (ProgressView): the steps list, the output log,
    /// the error line.
    fn render_progress(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let error = self.error.clone();
        let steps: Vec<SharedString> = self.steps.iter().map(SharedString::from).collect();
        let lines: Vec<SharedString> = self.lines.iter().map(SharedString::from).collect();
        div()
            .id("new-project-progress")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .p(px(spacing.one_half))
            .gap(px(spacing.one))
            .child(div().id("np-steps").flex_none().flex().flex_col().children(steps.into_iter().map(|s| {
                div().id(SharedString::from(format!("np-step-{}", s))).child(
                    Label::new(s)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink()),
                )
            })))
            .child(
                div()
                    .id("np-output")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .bg(theme.palette.bg_stripe_hover)
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .p(px(spacing.one))
                    .children(lines.into_iter().map(|l| {
                        div().id(SharedString::from(format!("np-line-{}", l))).child(
                            Label::new(l)
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                    })),
            )
            .when_some(error, |v, e| {
                v.child(
                    div().id("np-error").child(
                        Label::new(i18n::text_catalogs(cx).tx_template(&e))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    ),
                )
            })
    }
}

/// joinPath (NewProject.tsx).
fn join_path(dir: &str, name: &str) -> String {
    let sep = if dir.contains('\\') && !dir.contains('/') { "\\" } else { "/" };
    if dir.ends_with('/') || dir.ends_with('\\') {
        format!("{}{}", dir, name.trim())
    } else {
        format!("{}{}{}", dir, sep, name.trim())
    }
}

/// versionAtLeast (newProjectTemplate.ts): dotted numeric comparison.
fn version_at_least(a: &str, b: &str) -> bool {
    let parts = |s: &str| -> Vec<u64> {
        s.split(['.', '-', '+'])
            .map_while(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok())
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_module_location_covers_the_ts_rules() {
        // projectModules.ts:4-9 / projectModules.test.ts: inside, boundary,
        // root itself, sibling, ancestor, dot segments.
        assert!(is_module_location(Path::new("/p"), Path::new("/p/mod")));
        assert!(is_module_location(Path::new("/p"), Path::new("/p/a/b")));
        assert!(!is_module_location(Path::new("/p"), Path::new("/p")));
        assert!(!is_module_location(Path::new("/p"), Path::new("/p2")));
        assert!(!is_module_location(Path::new("/p"), Path::new("/")));
        assert!(!is_module_location(Path::new("/p"), Path::new("/p/../q")));
    }

    #[test]
    fn module_build_files_matches_the_ts_shapes() {
        // projectModules.ts:31-42: pom.xml links the POM path, any Gradle
        // build file links the directory, neither for a plain folder.
        let f = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let (maven, gradle) = module_build_files("/p", "/p/mod", &f(&["pom.xml", "src"]));
        assert_eq!(maven.as_deref(), Some("/p/mod/pom.xml"));
        assert_eq!(gradle, None);
        let (maven, gradle) = module_build_files("/p", "/p/mod", &f(&["settings.gradle.kts"]));
        assert_eq!(maven, None);
        assert_eq!(gradle.as_deref(), Some("/p/mod"));
        let (maven, gradle) = module_build_files("/p", "/p/mod", &f(&["src"]));
        assert_eq!(maven, None);
        assert_eq!(gradle, None);
    }

    fn values(pairs: &[(&str, &str)]) -> Values {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn join_path_follows_the_ts_rules() {
        assert_eq!(join_path("/home/user", "app"), "/home/user/app");
        assert_eq!(join_path("/home/user/", "app"), "/home/user/app");
        assert_eq!(join_path("C:\\Users\\a", "app"), "C:\\Users\\a\\app");
    }

    #[test]
    fn version_at_least_compares_dotted_numbers() {
        assert!(version_at_least("21.0.1", "21"));
        assert!(!version_at_least("17.9", "21"));
        assert!(version_at_least("8.0.400", "8.0"));
        assert!(version_at_least("16.2", "16.0"));
    }

    #[test]
    fn is_visible_reads_the_visible_gates() {
        let field = Field {
            id: "lang".into(),
            label: "Language:".into(),
            kind: FieldKind::Choice { options: vec![], segmented: false },
            default: "C#".into(),
            visible: BTreeMap::from([("template".to_string(), vec!["console".to_string()])]),
            hint: String::new(),
            remember: false,
        };
        assert!(NewProjectOverlay::is_visible(&field, &values(&[("template", "console")])));
        assert!(!NewProjectOverlay::is_visible(&field, &values(&[("template", "webapi")])));
        assert!(!NewProjectOverlay::is_visible(&field, &values(&[])));
    }

    #[test]
    fn field_error_checks_text_patterns() {
        let field = Field {
            id: "group".into(),
            label: "Group:".into(),
            kind: FieldKind::Text {
                pattern: Some("^[A-Za-z_][A-Za-z0-9_]*(\\.[A-Za-z_][A-Za-z0-9_]*)*$".into()),
                placeholder: String::new(),
                readonly: false,
            },
            default: "com.example".into(),
            visible: BTreeMap::new(),
            hint: String::new(),
            remember: false,
        };
        assert!(NewProjectOverlay::field_error(&field, "com.example").is_none());
        assert!(NewProjectOverlay::field_error(&field, "com..example").is_some());
    }

    #[test]
    fn catalog_loads_and_lists_generators() {
        let catalog = ide_scaffold::catalog();
        assert!(catalog.iter().any(|g| g.id == "empty"));
        assert!(catalog.iter().any(|g| !g.platforms.is_empty()));
    }

    #[test]
    fn name_error_covers_the_ts_rules() {
        assert_eq!(ide_scaffold::name_error(""), Some("Enter a project name"));
        assert_eq!(ide_scaffold::name_error("a/b"), Some("The name contains characters a folder name cannot have"));
        assert_eq!(ide_scaffold::name_error(".hidden"), Some("The name contains characters a folder name cannot have"));
        assert_eq!(ide_scaffold::name_error("app"), None);
    }
}
