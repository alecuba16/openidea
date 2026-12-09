//! The analysis feature's dialog stack (analysis/dialogs.tsx ScopeFields +
//! AnalysisDialogs.tsx): Inspect Code's, Locate Duplicates' and Code
//! Cleanup's "Specify Scope" dialogs, Reformat Code's targets dialog, and
//! Search / Replace Structurally over the host's structural ops. The
//! scope kinds, labels, validation messages and defaults mirror the TS
//! verbatim; scope resolution runs at the shell (dialogs.rs keeps the
//! choice, the shell owns the backend calls like the TS `run*` helpers).
//!
//! Declared gaps against the TS (structural.ts / dialogs.tsx): the
//! directory row's Browse… button (gpui's `prompt_for_paths` cannot feed
//! an open overlay synchronously; the input takes the path), and the
//! custom scope row's Edit Scopes… button (the Scopes settings page has
//! no action route yet; `search.editScopes` stays unregistered).

use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Styled, Window, div, px,
};
use ide_analysis::structural::{StructuralFile, StructuralQuery};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::project::settings_get;

pub const DIALOG_WIDTH: f32 = 440.0;
pub const STRUCTURAL_WIDTH: f32 = 620.0;
const FIELD_HEIGHT: f32 = 26.0;
const BUTTON_HEIGHT: f32 = 26.0;
const AREA_HEIGHT: f32 = 90.0;
/// usages.ts MAX tab symbol cap, showStructuralResults' 60-char label cap.
const SYMBOL_CAP: usize = 60;

/// scope.ts SCOPE_LABELS, the "Specify Scope" radio labels.
pub const SCOPE_LABELS: [&'static str; 5] =
    ["Whole project", "Module or directory", "Current file", "Uncommitted files", "Custom scope"];

/// dialogs.tsx KINDS, the kinds the generic scope group offers.
pub const SCOPE_KINDS: [&'static str; 5] = ["project", "directory", "file", "changed", "custom"];

/// cleanup.ts CLEANUP_SCOPES, the kinds Code Cleanup offers.
pub const CLEANUP_SCOPE_KINDS: [&'static str; 4] = ["project", "directory", "file", "changed"];

/// The dialog's scope state, scope.ts ScopeChoice shape (kind + directory
/// + custom name + the file `file` resolved to).
#[derive(Clone, Debug, PartialEq)]
pub struct AnalysisScope {
    pub kind: &'static str,
    pub directory: String,
    pub custom: Option<String>,
    pub file: Option<String>,
    /// The current editor file, for the `file` row's disabled state and
    /// the "File 'name'" label.
    pub current_file: Option<String>,
}

impl AnalysisScope {
    /// scope.ts defaultScope: the current file's directory (or the project
    /// root) offered for `directory`.
    pub fn new(kind: &'static str, current_file: Option<String>, root: &str) -> Self {
        let directory = current_file
            .as_deref()
            .map(|f| match f.rfind('/') {
                Some(i) if i > 0 => f[..i].to_string(),
                _ => "/".to_string(),
            })
            .unwrap_or_else(|| root.to_string());
        Self { kind, directory, custom: None, file: None, current_file }
    }

    fn label(&self, tx: &i18n::TextCatalogs) -> String {
        match self.kind {
            "file" if self.current_file.is_some() => {
                let name = self.current_file.as_deref().and_then(|f| f.rsplit_once('/')).map(|(_, n)| n).unwrap_or("");
                tx.tx("File '{name}'", &[("name", name)]).to_string()
            }
            kind => tx.tx(SCOPE_LABELS[SCOPE_KINDS.iter().position(|k| *k == kind).unwrap_or(4)], &[]).to_string(),
        }
    }
}

/// How the dialog tells the shell what to run once OK was confirmed.
#[derive(Clone, Debug)]
pub enum AnalysisDialogEvent {
    /// InspectCodeDialog's Analyze: the scope.
    Inspect(AnalysisScope),
    /// DuplicatesDialog's OK: the scope and the duplicate options.
    Duplicates(AnalysisScope, ide_analysis::duplicates::DuplicateOptions),
    /// CodeCleanupDialog's OK: the scope and the three profile flags.
    Cleanup(AnalysisScope, bool, bool, bool),
    /// ReformatCodeDialog's Run: the targets and options.
    Reformat(Vec<ReformatTarget>, ReformatOptions),
    /// StructuralDialog's Find: pattern, replacement (empty when replace
    /// without preview flow applies), language and scope. `replace`
    /// distinguishes search from replace.
    Structural { replace: bool, pattern: String, replacement: String, language: String, scope: AnalysisScope },
    /// Escape / Cancel / close: the shell clears the overlay.
    Cancelled,
}

/// cleanup.ts ReformatTarget.
#[derive(Clone, Debug, PartialEq)]
pub struct ReformatTarget {
    pub path: String,
    pub dir: bool,
}

/// cleanup.ts ReformatOptions, the last-choices remembered state.
#[derive(Clone, Debug, PartialEq)]
pub struct ReformatOptions {
    pub recursive: bool,
    pub optimize_imports: bool,
    pub mask: String,
    pub use_mask: bool,
    pub changed_text_only: bool,
}

impl Default for ReformatOptions {
    /// AnalysisDialogs.tsx lastReformat.
    fn default() -> Self {
        Self {
            recursive: true,
            optimize_imports: false,
            mask: String::new(),
            use_mask: false,
            changed_text_only: false,
        }
    }
}

/// Which dialog one entity renders (AnalysisDialogs.tsx's components).
#[derive(Clone, Debug, PartialEq)]
pub enum DialogKind {
    InspectCode,
    Duplicates,
    CodeCleanup,
    Reformat(Vec<ReformatTarget>),
    Structural { replace: bool },
}

/// The one analysis dialog entity; the shell mounts one at a time (the
/// TS dialog stack never shows two of these together in practice).
pub struct AnalysisDialog {
    theme: IslandsTheme,
    kind: DialogKind,
    scope: AnalysisScope,
    /// The scope kinds offered (CLEANUP_SCOPE_KINDS for cleanup).
    kinds: &'static [&'static str],
    /// The directory row's input.
    directory: Entity<InputState>,
    /// The custom scope select, built once settings load.
    custom_select: Option<Entity<SelectState<Vec<String>>>>,
    custom_scopes: Vec<(String, String)>,
    /// DuplicatesDialog's Minimum size text.
    min_size: Entity<InputState>,
    anonymize_identifiers: bool,
    anonymize_literals: bool,
    /// CodeCleanupDialog's three option checkboxes.
    fix_all: bool,
    optimize_imports: bool,
    reformat: bool,
    /// ReformatCodeDialog's options (lastReformat lives here).
    reformat_options: ReformatOptions,
    /// ReformatCodeDialog's mask input.
    mask: Entity<InputState>,
    /// StructuralDialog's template areas.
    pattern: Entity<TextareaState>,
    replacement: Entity<TextareaState>,
    /// StructuralDialog's language select (options = (id, name)).
    language_select: Option<Entity<SelectState<Vec<String>>>>,
    languages: Vec<(String, String)>,
    language: String,
    /// useTemplateError's last validation result (pattern, language, error).
    template_error: Option<(String, String, String)>,
    /// The structural run in flight (footerStart's Spinner state).
    busy: bool,
    focus_handle: FocusHandle,
}

impl EventEmitter<AnalysisDialogEvent> for AnalysisDialog {}

impl AnalysisDialog {
    /// InspectCodeDialog (AnalysisDialogs.tsx:23). The inspection profile
    /// select is a declared gap: the port's inspections have no profile
    /// model, so the dialog runs the pane's default profile.
    pub fn inspect_code(current_file: Option<String>, root: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new(DialogKind::InspectCode, current_file, root, window, cx)
    }

    /// DuplicatesDialog (AnalysisDialogs.tsx:232), duplicates.ts
    /// DEFAULT_DUPLICATE_OPTIONS preloaded (60, both anonymize on).
    pub fn duplicates(current_file: Option<String>, root: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::new(DialogKind::Duplicates, current_file, root, window, cx);
        this.anonymize_identifiers = true;
        this.anonymize_literals = true;
        this.min_size.update(cx, |state, cx| state.set_value("60".to_string(), window, cx));
        this
    }

    /// CodeCleanupDialog (AnalysisDialogs.tsx:120): file scope when a file
    /// is open, else project; all three options on like the TS defaults.
    pub fn code_cleanup(current_file: Option<String>, root: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let kind = if current_file.is_some() { "file" } else { "project" };
        let mut this = Self::new(DialogKind::CodeCleanup, current_file, root, window, cx);
        this.scope.kind = kind;
        this.fix_all = true;
        this.optimize_imports = true;
        this.reformat = true;
        this.kinds = &CLEANUP_SCOPE_KINDS;
        this
    }

    /// ReformatCodeDialog (AnalysisDialogs.tsx:144) over the delegated
    /// targets (project view selection shapes `{ files, directories }`).
    pub fn reformat(targets: Vec<ReformatTarget>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::new(DialogKind::Reformat(targets), None, "", window, cx);
        this.reformat_options = ReformatOptions::default();
        this.mask.update(cx, |state, cx| state.set_placeholder("*.sh, *.py".to_string(), window, cx));
        this
    }

    /// StructuralDialog (AnalysisDialogs.tsx:282): the supported languages
    /// preloaded by the shell (useStructuralLanguages; the select needs a
    /// Window at build time, so the shell awaits the list first), the
    /// editor's language kept when listed, else the first.
    pub fn structural(
        replace: bool,
        language: String,
        current_file: Option<String>,
        root: &str,
        languages: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(DialogKind::Structural { replace }, current_file, root, window, cx);
        this.languages = languages;
        let language = if this.languages.iter().any(|(id, _)| *id == language) {
            language
        } else {
            this.languages.first().map(|(id, _)| id.clone()).unwrap_or_default()
        };
        this.set_language(language, window, cx);
        this
    }

    fn new(
        kind: DialogKind,
        current_file: Option<String>,
        root: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let scope = AnalysisScope::new("project", current_file, root);
        let directory = input(scope.directory.clone(), window, cx);
        let min_size = input(String::new(), window, cx);
        let mask = input(String::new(), window, cx);
        let pattern = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_placeholder("$a$.equals($b$)".to_string(), window, cx);
            state
        });
        let replacement = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_placeholder("Objects.equals($a$, $b$)".to_string(), window, cx);
            state
        });
        let mut this = Self {
            theme,
            kind,
            scope,
            kinds: &SCOPE_KINDS,
            directory,
            custom_select: None,
            custom_scopes: Vec::new(),
            min_size,
            anonymize_identifiers: false,
            anonymize_literals: false,
            fix_all: false,
            optimize_imports: false,
            reformat: false,
            reformat_options: ReformatOptions::default(),
            mask,
            pattern,
            replacement,
            language_select: None,
            languages: Vec::new(),
            language: String::new(),
            template_error: None,
            busy: false,
            focus_handle: cx.focus_handle(),
        };
        this.load_custom_scopes(window, cx);
        this
    }

    /// The project's custom scopes (search.ts customScopes over
    /// settings.scopes), for the `custom` row's select.
    fn load_custom_scopes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        let scopes = settings_get(&host, WindowRegistry::MAIN).scopes;
        self.custom_scopes = scopes.into_iter().map(|s| (s.name, s.pattern)).collect();
        self.build_custom_select(window, cx);
    }

    fn build_custom_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options: Vec<String> = self.custom_scopes.iter().map(|(name, _)| name.clone()).collect();
        let selected = self.scope.custom.clone().or_else(|| options.first().cloned());
        let row = options.iter().position(|name| Some(name) == selected.as_ref()).unwrap_or(0);
        let select =
            cx.new(|cx| SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(row)), window, cx));
        if let Some(name) = selected {
            self.scope.custom = Some(name);
        }
        self.custom_select = Some(select);
        cx.notify();
    }

    fn set_language(&mut self, language: String, window: &mut Window, cx: &mut Context<Self>) {
        self.language = language;
        let options: Vec<String> = self.languages.iter().map(|(id, _)| id.clone()).collect();
        let row = self.languages.iter().position(|(id, _)| *id == self.language).unwrap_or(0);
        let select =
            cx.new(|cx| SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(row)), window, cx));
        self.language_select = Some(select);
        cx.notify();
    }

    /// structural_validate on the current pattern (useTemplateError,
    /// validated at confirm like the TS's debounced check gating `ready`).
    fn validate_template(&mut self, cx: &mut Context<Self>) -> bool {
        let pattern = self.pattern.read(cx).value().to_string();
        let language = self.language.clone();
        if pattern.trim().is_empty() || language.is_empty() {
            self.template_error = None;
            return true;
        }
        let key = (pattern.clone(), language.clone());
        if let Some((p, l, _)) = &self.template_error
            && (p.as_str(), l.as_str()) == (key.0.as_str(), key.1.as_str())
        {
            return false;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let query =
            StructuralQuery { pattern, language: ide_core::LanguageId(language), replacement: None, max_matches: 0 };
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { ide_host::ops::analysis::structural_validate(&host, query).await })
                .await
                .unwrap_or_else(|_| Err(ide_core::IdeError::internal("structural validate join failed")));
            let _ = this.update(cx, |dialog: &mut Self, cx| {
                let error = result.err().map(|e| e.message);
                dialog.template_error = error.map(|e| (key.0.clone(), key.1.clone(), e));
                cx.notify();
            });
        })
        .detach();
        // A pending validation gates OK like the TS's debounced check.
        self.template_error.is_none()
    }

    /// The OK button's enabled state (the TS dialogs' `valid` / `ready` /
    /// `any` flags), so Enter and the click share one gate.
    fn ok_enabled(&self, cx: &Context<Self>) -> bool {
        if self.busy {
            return false;
        }
        match &self.kind {
            DialogKind::InspectCode => true,
            DialogKind::Duplicates => {
                let min: i64 = self.min_size.read(cx).value().trim().parse().unwrap_or(-1);
                (10..=10_000).contains(&min)
            }
            DialogKind::CodeCleanup => self.fix_all || self.optimize_imports || self.reformat,
            DialogKind::Reformat(targets) => !targets.is_empty(),
            DialogKind::Structural { .. } => {
                !self.pattern.read(cx).value().trim().is_empty()
                    && !self.language.is_empty()
                    && self.template_error.is_none()
            }
        }
    }

    /// OK / Analyze / Run / Find: emit the run for the shell to execute.
    fn confirm(&mut self, cx: &mut Context<Self>) {
        if !self.ok_enabled(cx) {
            return;
        }
        let scope = self.scope.clone();
        let event = match &self.kind {
            DialogKind::InspectCode => AnalysisDialogEvent::Inspect(scope),
            DialogKind::Duplicates => {
                let min: u32 = self.min_size.read(cx).value().trim().parse().unwrap_or(60);
                AnalysisDialogEvent::Duplicates(
                    scope,
                    ide_analysis::duplicates::DuplicateOptions {
                        min_tokens: min,
                        anonymize_identifiers: self.anonymize_identifiers,
                        anonymize_literals: self.anonymize_literals,
                    },
                )
            }
            DialogKind::CodeCleanup => {
                AnalysisDialogEvent::Cleanup(scope, self.fix_all, self.optimize_imports, self.reformat)
            }
            DialogKind::Reformat(targets) => {
                let mut options = self.reformat_options.clone();
                options.mask = self.mask.read(cx).value().to_string();
                AnalysisDialogEvent::Reformat(targets.clone(), options)
            }
            DialogKind::Structural { replace } => {
                let pattern = self.pattern.read(cx).value().to_string();
                let replacement = self.replacement.read(cx).value().to_string();
                let language = self.language.clone();
                AnalysisDialogEvent::Structural { replace: *replace, pattern, replacement, language, scope }
            }
        };
        cx.emit(event);
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(AnalysisDialogEvent::Cancelled);
    }

    fn title(&self, tx: &i18n::TextCatalogs) -> String {
        match &self.kind {
            DialogKind::InspectCode => tx.tx("Specify Inspection Scope", &[]).to_string(),
            DialogKind::Duplicates => tx.tx("Locate Duplicates", &[]).to_string(),
            DialogKind::CodeCleanup => tx.tx("Run Code Cleanup", &[]).to_string(),
            DialogKind::Reformat(_) => tx.tx("Reformat Code", &[]).to_string(),
            DialogKind::Structural { replace: true } => tx.tx("Structural Replace", &[]).to_string(),
            DialogKind::Structural { replace: false } => tx.tx("Structural Search", &[]).to_string(),
        }
    }

    fn ok_label(&self, tx: &i18n::TextCatalogs) -> String {
        match &self.kind {
            DialogKind::InspectCode => tx.tx("Analyze", &[]).to_string(),
            DialogKind::Reformat(_) => tx.tx("Run", &[]).to_string(),
            DialogKind::Structural { replace: true } => tx.tx("Find…", &[]).to_string(),
            _ => tx.tx("OK", &[]).to_string(),
        }
    }

    /// The "Specify Scope" radio group (dialogs.tsx ScopeFields): one
    /// radio per kind, the directory input under `directory`, the custom
    /// scope select under `custom`.
    fn scope_group(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut group = div()
            .id("analysis-scope")
            .role(Role::RadioGroup)
            .aria_label(tx.tx("Scope", &[]))
            .flex()
            .flex_col()
            .gap(px(spacing.half));
        for kind in self.kinds {
            let on = self.scope.kind == *kind;
            let disabled = *kind == "file" && self.scope.current_file.is_none();
            let label = if *kind == "file" && !disabled {
                self.scope.label(tx)
            } else {
                tx.tx(SCOPE_LABELS[self.kinds.iter().position(|k| k == kind).unwrap_or(0)], &[]).to_string()
            };
            let kind_for_click = *kind;
            let mut radio = div()
                .id(SharedString::from(format!("analysis-scope-{kind}")))
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_selected(on)
                .tab_index(0)
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .h(px(22.0))
                .text_color(if disabled {
                    theme.ink_faint()
                } else if on {
                    theme.ink()
                } else {
                    theme.ink_secondary()
                })
                .child(
                    div()
                        .w(px(spacing.two))
                        .h(px(spacing.two))
                        .rounded(px(spacing.two))
                        .border_1()
                        .border_color(if on { theme.accent() } else { theme.palette.border })
                        .when(on, |b| b.bg(theme.accent())),
                )
                .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_ui)));
            if !disabled {
                radio = radio
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.scope.kind = kind_for_click;
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            this.scope.kind = kind_for_click;
                            cx.notify();
                        }
                    }));
                radio = if on {
                    radio.bg(theme.palette.bg_tree_selected)
                } else {
                    radio.hover(|s| s.bg(theme.palette.bg_tree_hover))
                };
            }
            group = group.child(radio);
            if on {
                if *kind == "directory" {
                    let directory = self.directory.clone();
                    group = group.child(
                        div()
                            .id("analysis-scope-directory-row")
                            .flex()
                            .items_center()
                            .gap(px(spacing.half))
                            .pl(px(spacing.two))
                            .child(
                                Input::new(&directory)
                                    .h(px(FIELD_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .aria_label(SharedString::from(tx.tx("Directory", &[]))),
                            ),
                    );
                }
                if *kind == "custom" {
                    if let Some(select) = &self.custom_select {
                        group = group.child(
                            div()
                                .id("analysis-scope-custom-row")
                                .flex()
                                .items_center()
                                .gap(px(spacing.half))
                                .pl(px(spacing.two))
                                .child(Select::new(select).h(px(FIELD_HEIGHT))),
                        );
                    }
                }
            }
        }
        group
    }

    /// Focuses the first control (the TS dialogs' data-autofocus).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
    }
}

fn input(value: String, window: &mut Window, cx: &mut Context<AnalysisDialog>) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx);
        state.set_value(value, window, cx);
        state
    })
}

fn checkbox_row(
    id: &str,
    label: String,
    checked: bool,
    on_click: impl Fn(&mut AnalysisDialog, bool, &mut Context<AnalysisDialog>) + 'static,
    cx: &mut Context<AnalysisDialog>,
) -> Checkbox {
    Checkbox::new(SharedString::from(id))
        .checked(checked)
        .accessibility_label(label)
        .on_click(cx.listener(move |this, checked: &bool, _, cx| on_click(this, *checked, cx)))
}

impl Render for AnalysisDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let title = self.title(i18n::text_catalogs(cx));
        let ok_label = self.ok_label(i18n::text_catalogs(cx));
        let ok_enabled = self.ok_enabled(cx);
        let width = match self.kind {
            DialogKind::Structural { .. } => STRUCTURAL_WIDTH,
            _ => DIALOG_WIDTH,
        };
        let mut body = div().id("analysis-dialog-body").flex().flex_col().gap(px(spacing.one)).p(px(spacing.two));
        body = body.child(self.scope_group(cx));
        match &self.kind {
            DialogKind::InspectCode => {
                body = body.child(hint(
                    "Files are checked by their language servers; files without one are skipped.",
                    &theme,
                    i18n::text_catalogs(cx),
                ));
            }
            DialogKind::Duplicates => {
                let min_size = self.min_size.clone();
                body = body.child(
                    div()
                        .id("analysis-min-size-row")
                        .flex()
                        .items_center()
                        .gap(px(spacing.half))
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx("Minimum size", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui)),
                        )
                        .child(
                            Input::new(&min_size)
                                .h(px(FIELD_HEIGHT))
                                .w(px(80.0))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .aria_label(SharedString::from(
                                    i18n::text_catalogs(cx).tx("Minimum duplicate size in tokens", &[]),
                                )),
                        )
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx("tokens", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                );
                body = body.child(checkbox_row(
                    "analysis-anonymize-identifiers",
                    i18n::text_catalogs(cx).tx("Anonymize variables, fields, methods and types", &[]),
                    self.anonymize_identifiers,
                    |this, v, cx| {
                        this.anonymize_identifiers = v;
                        cx.notify();
                    },
                    cx,
                ));
                body = body.child(checkbox_row(
                    "analysis-anonymize-literals",
                    i18n::text_catalogs(cx).tx("Anonymize literals", &[]),
                    self.anonymize_literals,
                    |this, v, cx| {
                        this.anonymize_literals = v;
                        cx.notify();
                    },
                    cx,
                ));
            }
            DialogKind::CodeCleanup => {
                body = body.child(checkbox_row(
                    "analysis-cleanup-fix-all",
                    i18n::text_catalogs(cx).tx("Apply the language servers' automatic fixes", &[]),
                    self.fix_all,
                    |this, v, cx| {
                        this.fix_all = v;
                        cx.notify();
                    },
                    cx,
                ));
                body = body.child(checkbox_row(
                    "analysis-cleanup-imports",
                    i18n::text_catalogs(cx).tx("Optimize imports", &[]),
                    self.optimize_imports,
                    |this, v, cx| {
                        this.optimize_imports = v;
                        cx.notify();
                    },
                    cx,
                ));
                body = body.child(checkbox_row(
                    "analysis-cleanup-reformat",
                    i18n::text_catalogs(cx).tx("Reformat code", &[]),
                    self.reformat,
                    |this, v, cx| {
                        this.reformat = v;
                        cx.notify();
                    },
                    cx,
                ));
                body = body.child(hint(
                    "Files are cleaned up by their language servers and saved; files without one are skipped.",
                    &theme,
                    i18n::text_catalogs(cx),
                ));
            }
            DialogKind::Reformat(targets) => {
                let host = ide_gpui::platform::ipc::host(cx);
                let root = host.project(WindowRegistry::MAIN).map(|p| p.root.display().to_string()).unwrap_or_default();
                let subject = if let [only] = targets.as_slice() {
                    only.path
                        .strip_prefix(&format!("{root}/"))
                        .unwrap_or(&only.path)
                        .rsplit_once('/')
                        .map(|(_, n)| n.to_string())
                        .unwrap_or_else(|| only.path.clone())
                } else {
                    i18n::text_catalogs(cx)
                        .tx("{count} selected items", &[("count", &targets.len().to_string())])
                        .to_string()
                };
                body = body.child(
                    Label::new(subject)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                );
                body = body.child(checkbox_row(
                    "analysis-reformat-imports",
                    i18n::text_catalogs(cx).tx("Optimize imports", &[]),
                    self.reformat_options.optimize_imports,
                    |this, v, cx| {
                        this.reformat_options.optimize_imports = v;
                        cx.notify();
                    },
                    cx,
                ));
                body = body.child(checkbox_row(
                    "analysis-reformat-changed-only",
                    i18n::text_catalogs(cx).tx("Only VCS changed text", &[]),
                    self.reformat_options.changed_text_only,
                    |this, v, cx| {
                        this.reformat_options.changed_text_only = v;
                        cx.notify();
                    },
                    cx,
                ));
                if targets.iter().any(|t| t.dir) {
                    body = body.child(checkbox_row(
                        "analysis-reformat-recursive",
                        i18n::text_catalogs(cx).tx("Include subdirectories", &[]),
                        self.reformat_options.recursive,
                        |this, v, cx| {
                            this.reformat_options.recursive = v;
                            cx.notify();
                        },
                        cx,
                    ));
                }
                let mask = self.mask.clone();
                let mask_enabled = self.reformat_options.use_mask;
                body = body.child(
                    div()
                        .id("analysis-reformat-mask-row")
                        .flex()
                        .items_center()
                        .gap(px(spacing.half))
                        .child(checkbox_row(
                            "analysis-reformat-use-mask",
                            i18n::text_catalogs(cx).tx("File mask:", &[]),
                            self.reformat_options.use_mask,
                            |this, v, cx| {
                                this.reformat_options.use_mask = v;
                                cx.notify();
                            },
                            cx,
                        ))
                        .child(
                            Input::new(&mask)
                                .h(px(FIELD_HEIGHT))
                                .bordered(true)
                                .disabled(!mask_enabled)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .aria_label(SharedString::from(i18n::text_catalogs(cx).tx("File mask", &[]))),
                        ),
                );
                body = body.child(hint(
                    "Files are reformatted by their language's formatter and saved; files without one are skipped.",
                    &theme,
                    i18n::text_catalogs(cx),
                ));
            }
            DialogKind::Structural { replace } => {
                let pattern = self.pattern.clone();
                body = body.child(
                    div().id("analysis-template-header").flex().items_center().justify_between().child(
                        Label::new(i18n::text_catalogs(cx).tx("Search template", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
                );
                body = body.child(
                    Textarea::new(&pattern)
                        .h(px(AREA_HEIGHT))
                        .bordered(true)
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_ui))
                        .aria_label(SharedString::from(i18n::text_catalogs(cx).tx("Search template", &[]))),
                );
                if let Some((pattern, _, error)) = &self.template_error {
                    body = body.child(
                        Label::new(error.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger())
                            .id(SharedString::from(format!("analysis-template-error-{}", pattern.len().to_string()))),
                    );
                }
                if *replace {
                    let replacement = self.replacement.clone();
                    body = body.child(
                        Label::new(i18n::text_catalogs(cx).tx("Replace template", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    );
                    body = body.child(
                        Textarea::new(&replacement)
                            .h(px(AREA_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_ui))
                            .aria_label(SharedString::from(i18n::text_catalogs(cx).tx("Replace template", &[]))),
                    );
                }
                if let Some(select) = &self.language_select {
                    body = body.child(
                        div()
                            .id("analysis-language-row")
                            .flex()
                            .items_center()
                            .gap(px(spacing.half))
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx("Language", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            )
                            .child(Select::new(select).h(px(FIELD_HEIGHT))),
                    );
                }
                body = body.child(hint(
                    "Placeholders: $name$ or $NAME match one node, $$$NAME any number of nodes (arguments, statements). A placeholder used twice must match equal code.",
                    &theme,
                    i18n::text_catalogs(cx),
                ));
            }
        }
        let cancel_focus = crate::tabbable(cx);
        let ok_focus = crate::tabbable(cx);
        let panel = div()
            .id("analysis-dialog-panel")
            .w(px(width))
            .flex()
            .flex_col()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.dialog))
            .child(
                div().id("analysis-dialog-header").flex().items_center().px(px(spacing.two)).py(px(spacing.one)).child(
                    Label::new(title)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                ),
            )
            .child(body)
            .child(
                div()
                    .id("analysis-dialog-footer")
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(spacing.half))
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .child(button(
                        "analysis-dialog-cancel",
                        i18n::text_catalogs(cx).tx("Cancel", &[]).to_string(),
                        false,
                        cancel_focus,
                        cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx)),
                        cx.listener(|this, event: &KeyDownEvent, _, cx| {
                            if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                this.cancel(cx);
                            }
                        }),
                        true,
                        cx,
                    ))
                    .child(button(
                        "analysis-dialog-ok",
                        ok_label,
                        true,
                        ok_focus,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.validate_template(cx);
                            this.confirm(cx);
                        }),
                        cx.listener(|this, event: &KeyDownEvent, _, cx| {
                            if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                this.validate_template(cx);
                                this.confirm(cx);
                            }
                        }),
                        ok_enabled,
                        cx,
                    )),
            );
        div()
            .id("analysis-dialog-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.cancel(cx);
                }
            }))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(panel)
    }
}

fn hint(text: &str, theme: &IslandsTheme, tx: &i18n::TextCatalogs) -> gpui_kit::Stateful<Div> {
    let typography = IslandsTheme::TYPOGRAPHY;
    div().id(SharedString::from(format!("analysis-hint-{}", text.len()))).child(
        Label::new(tx.tx(text, &[]))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_small))
            .text_color(theme.ink_secondary()),
    )
}

fn button(
    id: &'static str,
    label: String,
    accent: bool,
    focus: FocusHandle,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
    on_key: impl Fn(&KeyDownEvent, &mut Window, &mut gpui_kit::App) + 'static,
    enabled: bool,
    cx: &gpui_kit::App,
) -> gpui_kit::gpui::AnyElement {
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let typography = IslandsTheme::TYPOGRAPHY;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .track_focus(&focus)
        .tab_index(0)
        .h(px(BUTTON_HEIGHT))
        .px(px(IslandsTheme::SPACING.three))
        .flex()
        .items_center()
        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
        .font_family(typography.font_ui)
        .text_size(px(typography.fs_ui))
        .when(accent, |s| s.bg(theme.accent()).text_color(theme.palette.fg_on_accent))
        .when(!accent, |s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
        .when(!enabled, |s| s.opacity(0.5))
        .when(enabled, |s| s.hover(|h| if accent { h.opacity(0.9) } else { h.bg(theme.palette.bg_stripe_hover) }))
        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
        .on_click(on_click)
        .on_key_down(on_key)
        .child(Label::new(label))
        .into_any_element()
}

/// structural.ts matchLocations: the locations of all matches, for the
/// Usages window's showUsageResults.
pub fn match_locations(files: &[StructuralFile]) -> Vec<ide_core::Location> {
    files
        .iter()
        .flat_map(|f| {
            f.matches.iter().map(|m| ide_core::Location { path: f.path.clone(), range: m.range.clone(), uri: None })
        })
        .collect()
}

/// structural.ts buildReplaceEdit: one text edit per match with a
/// replacement, `excluded` keys dropped.
pub fn build_replace_edit(
    files: &[StructuralFile],
    excluded: &std::collections::BTreeSet<String>,
) -> ide_core::text::WorkspaceEdit {
    let mut edit = ide_core::text::WorkspaceEdit::default();
    for f in files {
        let edits: Vec<ide_core::text::TextEdit> = f
            .matches
            .iter()
            .enumerate()
            .filter(|(i, m)| m.replacement.is_some() && !excluded.contains(&match_key(f, *i)))
            .map(|(_, m)| ide_core::text::TextEdit { range: m.range.clone(), new_text: m.replacement.clone().unwrap() })
            .collect();
        if !edits.is_empty() {
            edit.files.push(ide_core::text::FileEdit::Edit { path: f.path.clone(), edits, version: None });
        }
    }
    edit
}

/// structural.ts matchKey, one key per match for the preview's include /
/// exclude checkboxes.
pub fn match_key(f: &StructuralFile, i: usize) -> String {
    format!("{}\u{0}{i}", f.path.display())
}

/// showStructuralResults' symbol label: whitespace-squeezed pattern,
/// capped at 60 chars with an ellipsis.
pub fn structural_symbol(pattern: &str) -> String {
    let label: String = pattern.split_whitespace().collect::<Vec<_>>().join(" ");
    if label.chars().count() > SYMBOL_CAP {
        let mut out: String = label.chars().take(SYMBOL_CAP - 1).collect();
        out.push('…');
        out
    } else {
        label
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_labels_follow_the_reference() {
        assert_eq!(SCOPE_KINDS, ["project", "directory", "file", "changed", "custom"]);
        assert_eq!(CLEANUP_SCOPE_KINDS, ["project", "directory", "file", "changed"]);
    }

    #[test]
    fn default_scope_takes_the_files_directory() {
        let scope = AnalysisScope::new("project", Some("/repo/src/main.rs".into()), "/repo");
        assert_eq!(scope.directory, "/repo/src");
        let no_file = AnalysisScope::new("project", None, "/repo");
        assert_eq!(no_file.directory, "/repo");
    }

    #[test]
    fn reformat_defaults_match_last_reformat() {
        let o = ReformatOptions::default();
        assert!(o.recursive);
        assert!(!o.optimize_imports);
        assert!(!o.changed_text_only);
        assert!(!o.use_mask);
        assert!(o.mask.is_empty());
    }

    #[test]
    fn structural_symbol_squeezes_and_caps() {
        assert_eq!(structural_symbol("  $a$   .equals( $b$ )  "), "$a$ .equals( $b$ )");
        let long = "x ".repeat(50);
        let out = structural_symbol(&long);
        assert_eq!(out.chars().count(), SYMBOL_CAP);
        assert!(out.ends_with('…'));
    }

    #[test]
    fn match_key_pairs_path_and_index() {
        let file =
            StructuralFile { path: ide_core::IpcPath::from("/a.rs"), rel_path: "a.rs".into(), matches: Vec::new() };
        assert_eq!(match_key(&file, 2), "/a.rs\u{0}2");
    }

    #[test]
    fn build_replace_edit_skips_excluded_and_unreplaced() {
        let m = |text: &str, replacement: Option<&str>| ide_analysis::structural::StructuralMatch {
            range: ide_core::Range { start: ide_core::Pos::new(0, 0), end: ide_core::Pos::new(0, 1) },
            text: text.into(),
            line_text: text.into(),
            replacement: replacement.map(str::to_string),
        };
        let file = StructuralFile {
            path: ide_core::IpcPath::from("/a.rs"),
            rel_path: "a.rs".into(),
            matches: vec![m("old", Some("new")), m("x", None)],
        };
        let mut excluded = std::collections::BTreeSet::new();
        excluded.insert(match_key(&file, 1));
        let edit = build_replace_edit(&[file], &excluded);
        // Only match 0 has a replacement and is not excluded.
        assert_eq!(edit.files.len(), 1);
        let ide_core::text::FileEdit::Edit { edits, .. } = &edit.files[0] else {
            panic!("not an edit");
        };
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].new_text, "new");
    }
}
