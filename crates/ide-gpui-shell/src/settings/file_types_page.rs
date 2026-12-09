//! The Settings › File Types page: `FileTypes.tsx` +
//! `builtins.tsx`'s FILE_TYPE_TABS ported for the GPUI shell. Plain data
//! first (unit-testable without a window), the UI section renders it.
//!
//! Two tabs like the reference: Recognized File Types (per-language file
//! name patterns and hashbangs over `files.fileTypes`, plus builtins.tsx:65's
//! "Files opened in associated applications" over
//! `files.associatedApplications`) and Ignored Files and
//! Folders (`files.ignoredNames`, `files.exclude`). Values persist through
//! the same `settings_set` route the row pages use, Global scope: both
//! lists and the file-type map are user-level settings in this port.

use std::collections::BTreeMap;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::settings::{FileTypeAssociation, Settings};
use ide_gpui::platform::i18n;
use ide_language::{LanguageConfig, LanguageRegistry};

/// The page's two tabs (FILE_TYPE_TABS, builtins.tsx:46-88).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileTypesTab {
    Recognized,
    Ignored,
}

impl FileTypesTab {
    pub fn title(self) -> &'static str {
        match self {
            Self::Recognized => "Recognized File Types",
            Self::Ignored => "Ignored Files and Folders",
        }
    }
}

pub const FILE_TYPES_TABS: &[FileTypesTab] = &[FileTypesTab::Recognized, FileTypesTab::Ignored];

// ---------------------------------------------------------------------------
// Plain data: the pattern merge (fileTypes.ts ported).

/// One language as the list needs it: the definition's own patterns.
#[derive(Clone, Debug, PartialEq)]
pub struct LanguagePatterns {
    pub id: String,
    pub name: String,
    /// The definition's `*.ext` entries.
    pub extensions: Vec<String>,
    /// The definition's exact file names and file-name patterns.
    pub filenames: Vec<String>,
    /// The definition's first-line regex (`<?php`, shebangs).
    pub first_line: Option<String>,
}

impl LanguagePatterns {
    pub fn from_config(config: &LanguageConfig) -> Self {
        Self {
            id: config.id.as_str().to_string(),
            name: config.name.clone(),
            extensions: config.extensions.clone(),
            filenames: config.filenames.clone(),
            first_line: config.first_line.clone(),
        }
    }

    /// `builtinPatterns` (fileTypes.ts:59): the definition's own patterns.
    pub fn builtin_patterns(&self) -> Vec<String> {
        let mut out: Vec<String> = self.extensions.iter().map(|e| format!("*.{e}")).collect();
        out.extend(self.filenames.iter().cloned());
        out
    }
}

/// `effectivePatterns` (fileTypes.ts:71-85): the definition's patterns
/// minus the user's removals, plus the user's additions.
pub fn effective_patterns(
    lang: &LanguagePatterns,
    assoc: &BTreeMap<String, FileTypeAssociation>,
) -> Vec<(String, bool)> {
    let empty = FileTypeAssociation::default();
    let own = assoc.get(&lang.id).unwrap_or(&empty);
    let removed: std::collections::HashSet<String> =
        own.removed_patterns.iter().map(|p| p.trim().to_lowercase()).collect();
    let mut out: Vec<(String, bool)> = lang
        .builtin_patterns()
        .into_iter()
        .filter(|p| !removed.contains(&p.trim().to_lowercase()))
        .map(|pattern| (pattern, true))
        .collect();
    for pattern in &own.patterns {
        if !out.iter().any(|(p, _)| p == pattern) {
            out.push((pattern.clone(), false));
        }
    }
    out
}

/// `removePattern` (fileTypes.ts:122-130): a built-in removal lands in
/// `removedPatterns`, a user addition just disappears. An all-empty
/// association entry is dropped.
fn remove_pattern(
    mut assoc: BTreeMap<String, FileTypeAssociation>,
    lang: &LanguagePatterns,
    pattern: &str,
) -> BTreeMap<String, FileTypeAssociation> {
    let builtin = lang.builtin_patterns().iter().any(|p| p == pattern);
    let entry = assoc.entry(lang.id.clone()).or_default();
    entry.patterns.retain(|p| p != pattern);
    if builtin && !entry.removed_patterns.iter().any(|r| r == pattern) {
        entry.removed_patterns.push(pattern.to_string());
    }
    tidy(assoc, &lang.id)
}

/// `withAssoc`'s empty-entry cleanup (fileTypes.ts:87-92).
fn tidy(mut assoc: BTreeMap<String, FileTypeAssociation>, id: &str) -> BTreeMap<String, FileTypeAssociation> {
    if let Some(a) = assoc.get(id)
        && a.patterns.is_empty()
        && a.removed_patterns.is_empty()
        && a.hashbangs.is_empty()
    {
        assoc.remove(id);
    }
    assoc
}

/// `addPattern` (fileTypes.ts:97-119): a pattern belongs to one file type,
/// so it is taken away from any other language that has it (built-in or
/// added); re-adding a removed built-in restores it.
pub fn add_pattern(
    assoc: &BTreeMap<String, FileTypeAssociation>,
    langs: &[LanguagePatterns],
    id: &str,
    pattern: &str,
) -> BTreeMap<String, FileTypeAssociation> {
    let p = pattern.trim();
    if p.is_empty() {
        return assoc.clone();
    }
    let mut next = assoc.clone();
    for lang in langs {
        if lang.id == id || !effective_patterns(lang, &next).iter().any(|(e, _)| e == p) {
            continue;
        }
        next = remove_pattern(next, lang, p);
    }
    let lang = langs.iter().find(|l| l.id == id);
    let entry = next.entry(id.to_string()).or_default();
    if lang.is_some_and(|l| l.builtin_patterns().iter().any(|b| b == p)) {
        entry.removed_patterns.retain(|r| r != p);
    } else if !entry.patterns.iter().any(|x| x == p) {
        entry.patterns.push(p.to_string());
    }
    tidy(next, id)
}

/// Applies an edited pattern list as additions / removals — a pattern moves
/// between languages (`applyPatternEdit`, FileTypes.tsx:40-52). A DIFF over
/// the effective list, never a blind overwrite of the stored entry.
pub fn apply_pattern_edit(
    assoc: &BTreeMap<String, FileTypeAssociation>,
    langs: &[LanguagePatterns],
    lang: &LanguagePatterns,
    next: &[String],
) -> BTreeMap<String, FileTypeAssociation> {
    let before: Vec<String> = effective_patterns(lang, assoc).into_iter().map(|(p, _)| p).collect();
    let mut out = assoc.clone();
    for p in &before {
        if !next.contains(p) {
            out = remove_pattern(out, lang, p);
        }
    }
    for p in next {
        if !before.contains(p) {
            out = add_pattern(&out, langs, &lang.id, p);
        }
    }
    out
}

/// `setHashbangs` (fileTypes.ts:131-133).
pub fn set_hashbangs(
    assoc: &BTreeMap<String, FileTypeAssociation>,
    id: &str,
    hashbangs: &[String],
) -> BTreeMap<String, FileTypeAssociation> {
    let mut next = assoc.clone();
    let entry = next.entry(id.to_string()).or_default();
    entry.hashbangs = hashbangs.iter().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).collect();
    tidy(next, id)
}

/// Splits a text field's lines into patterns: one per line, trimmed,
/// empties dropped (GlobListEditor's value encoding).
pub fn lines(value: &str) -> Vec<String> {
    value.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
}

/// Joins patterns back into the text field.
pub fn join(patterns: &[String]) -> String {
    patterns.join("\n")
}

// ---------------------------------------------------------------------------
// UI

/// What the page asks the settings window to do: persist a settings key
/// with raw JSON. The window owns the settings connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileTypesPageEvent {
    /// Commit `key` (Global scope) with `raw` JSON text.
    Commit(String, String),
}

/// The File Types page's editing state: the active tab, the selected
/// language (Recognized tab), and the text-field states for the current
/// selection / the two ignored-lists fields.
pub struct FileTypesPage {
    theme: crate::theme::IslandsTheme,
    tab: FileTypesTab,
    /// Languages from the host registry, name-sorted (useLanguages).
    languages: Vec<LanguagePatterns>,
    /// The selected language id on the Recognized tab.
    selected: Option<String>,
    /// The filter box of the Recognized list.
    filter: Entity<InputState>,
    /// Per-field input states: `files.fileTypes.<lang>.patterns` etc. on
    /// the Recognized tab, `files.ignoredNames` / `files.exclude` on the
    /// Ignored tab. Rebuilt on selection/tab/commit (rebuild()).
    fields: Vec<(String, Entity<InputState>)>,
    /// The settings snapshot the field values come from.
    settings: Settings,
    focus_handle: FocusHandle,
}

const FIELD_HEIGHT: f32 = 28.0;

impl FileTypesPage {
    pub fn new(
        settings: &Settings,
        registry: &std::sync::Arc<LanguageRegistry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut languages: Vec<LanguagePatterns> = registry.all().iter().map(LanguagePatterns::from_config).collect();
        languages.sort_by(|a, b| a.name.cmp(&b.name));
        let filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Filter file types", &[])));
        cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            tab: FileTypesTab::Recognized,
            languages,
            selected: None,
            filter,
            fields: Vec::new(),
            settings: settings.clone(),
            focus_handle: cx.focus_handle(),
        };
        this.selected = this.languages.first().map(|l| l.id.clone());
        this.rebuild(window, cx);
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this
    }

    /// Rebuilds the input fields from the settings snapshot: the Recognized
    /// tab shows the selected language's patterns and hashbangs, the
    /// Ignored tab the two stored lists.
    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let snapshot = self.settings.clone();
        let mut fields: Vec<(String, Entity<InputState>)> = Vec::new();
        let mut make = |label: String, value: String, window: &mut Window, cx: &mut Context<Self>| {
            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx);
                state.set_value(value, window, cx);
                state
            });
            cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
            fields.push((label, input));
        };
        match self.tab {
            FileTypesTab::Recognized => {
                if let Some(lang) = self.selected_language() {
                    let patterns = effective_patterns(lang, &snapshot.files.file_types)
                        .into_iter()
                        .map(|(p, _)| p)
                        .collect::<Vec<_>>();
                    let hashbangs =
                        snapshot.files.file_types.get(&lang.id).map(|a| a.hashbangs.clone()).unwrap_or_default();
                    make(lang.id.clone(), join(&patterns), window, cx);
                    make(format!("{}-hashbangs", lang.id), join(&hashbangs), window, cx);
                }
                // builtins.tsx:65 "Files opened in associated applications":
                // the second section of the Recognized tab.
                make("files.associatedApplications".into(), join(&snapshot.files.associated_applications), window, cx);
            }
            FileTypesTab::Ignored => {
                make("files.ignoredNames".into(), join(&snapshot.files.ignored_names), window, cx);
                make("files.exclude".into(), join(&snapshot.files.exclude), window, cx);
            }
        }
        self.fields = fields;
    }

    fn selected_language(&self) -> Option<&LanguagePatterns> {
        let id = self.selected.as_ref()?;
        self.languages.iter().find(|l| &l.id == id)
    }

    /// The languages matching the filter box (name or pattern substring).
    fn shown_languages(&self, filter: &str) -> Vec<&LanguagePatterns> {
        let q = filter.trim().to_lowercase();
        if q.is_empty() {
            return self.languages.iter().collect();
        }
        self.languages
            .iter()
            .filter(|l| {
                l.name.to_lowercase().contains(&q)
                    || effective_patterns(l, &self.settings.files.file_types)
                        .iter()
                        .any(|(p, _)| p.to_lowercase().contains(&q))
            })
            .collect()
    }

    pub fn select_tab(&mut self, tab: FileTypesTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
            self.rebuild(window, cx);
            cx.notify();
        }
    }

    pub fn select_language(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.as_deref() != Some(id) {
            self.selected = Some(id.to_string());
            self.rebuild(window, cx);
            cx.notify();
        }
    }

    /// The effective settings after a commit (the window feeds it back).
    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = settings;
        self.rebuild(window, cx);
        cx.notify();
    }

    /// The uitest filter verb types into the same field the user does.
    pub fn set_filter(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.filter.update(cx, |state, cx| state.set_value(text.to_string(), window, cx));
        cx.notify();
    }

    /// Commits one field (Enter, like the row pages): the Recognized tab
    /// diffs the pattern list or replaces hashbangs, the Ignored tab sends
    /// the list straight through.
    fn commit_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some((label, input)) = self.fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        match self.tab {
            FileTypesTab::Recognized => {
                if label == "files.associatedApplications" {
                    let raw = serde_json::Value::from(lines(&text));
                    cx.emit(FileTypesPageEvent::Commit("files.associatedApplications".into(), raw.to_string()));
                    return;
                }
                let Some(lang) = self.selected_language() else { return };
                let raw = if label.ends_with("-hashbangs") {
                    let assoc = set_hashbangs(&self.settings.files.file_types, &lang.id, &lines(&text));
                    serde_json::to_value(&assoc).unwrap_or_else(|_| serde_json::json!({}))
                } else {
                    let next = lines(&text);
                    let assoc = apply_pattern_edit(&self.settings.files.file_types, &self.languages, lang, &next);
                    serde_json::to_value(&assoc).unwrap_or_else(|_| serde_json::json!({}))
                };
                cx.emit(FileTypesPageEvent::Commit("files.fileTypes".into(), raw.to_string()));
            }
            FileTypesTab::Ignored => {
                let key = label.as_str();
                if key != "files.ignoredNames" && key != "files.exclude" {
                    return;
                }
                let raw = serde_json::Value::from(lines(&text));
                cx.emit(FileTypesPageEvent::Commit(key.to_string(), raw.to_string()));
            }
        }
    }

    /// One labeled multi-line field: label, textarea, Enter commits.
    fn field(&self, idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let (label, input) = &self.fields[idx];
        let (title, hint) = match self.tab {
            FileTypesTab::Recognized if label == "files.associatedApplications" => (
                "File name patterns",
                "Files matching these patterns open in their system application instead of an editor.",
            ),
            FileTypesTab::Recognized if label.ends_with("-hashbangs") => {
                ("Hashbang patterns", "Interpreters run by a #! first line, e.g. node for #!/usr/bin/env node.")
            }
            FileTypesTab::Recognized => {
                ("File name patterns", "* matches any characters, ? one (e.g. *.foo, Jenkinsfile).")
            }
            _ if label == "files.ignoredNames" => (
                "Ignore files and folders",
                "Names (e.g. .DS_Store, *.pyc) hidden from the project tree, navigation bar, search, indexing and Git changes.",
            ),
            _ => (
                "Exclude patterns",
                "Glob patterns (e.g. **/dist, *.log) hidden from the project tree and skipped by search and indexing.",
            ),
        };
        div()
            .id(SharedString::from(format!("file-types-field-{idx}")))
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .child(
                Label::new(tx.tx(title, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("file-types-value-{idx}")))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                        if event.keystroke.key == "enter" {
                            this.commit_field(idx, cx);
                        }
                    }))
                    .child(
                        Input::new(input)
                            .h(px(FIELD_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            )
            .child(
                Label::new(tx.tx(hint, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
    }

    fn tabs(&self, cx: &Context<Self>) -> impl IntoElement {
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let mut strip = div().id("file-types-tabs").flex().gap(px(spacing.two)).pb(px(spacing.two));
        for tab in FILE_TYPES_TABS {
            let selected = self.tab == *tab;
            let title = tab.title();
            let mut item = div()
                .id(SharedString::from(title))
                .role(Role::Button)
                .aria_label(tx.tx(title, &[]))
                .tab_index(0)
                .h(px(FIELD_HEIGHT))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.select_tab(*tab, window, cx)))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                        this.select_tab(*tab, window, cx);
                    }
                }))
                .child(
                    Label::new(tx.tx(title, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
                );
            item = if selected {
                item.bg(theme.palette.bg_tree_selected).focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            } else {
                item.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            };
            strip = strip.child(item);
        }
        strip
    }

    /// The Recognized tab: filter input, the language list, the selected
    /// language's two fields.
    fn recognized(&self, cx: &Context<Self>) -> impl IntoElement {
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let filter_text = self.filter.read(cx).value().to_string();
        let shown = self.shown_languages(&filter_text);
        let mut list = div()
            .id("file-types-language-list")
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .max_h(px(180.0))
            .overflow_y_scroll()
            .pb(px(spacing.one));
        for lang in &shown {
            let id = lang.id.clone();
            let selected = self.selected.as_deref() == Some(lang.id.as_str());
            let modified = self.settings.files.file_types.contains_key(&lang.id);
            let mut item = div()
                .id(SharedString::from(format!("file-type-{}", lang.id)))
                .role(Role::Button)
                .aria_label(lang.name.clone())
                .tab_index(0)
                .h(px(FIELD_HEIGHT))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select_language(&id, window, cx);
                }))
                .child(
                    Label::new(lang.name.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
                );
            if modified {
                item = item.child(
                    Label::new(tx.tx("modified", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                );
            }
            item = if selected {
                item.bg(theme.palette.bg_tree_selected).focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            } else {
                item.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            };
            list = list.child(item);
        }
        div()
            .id("file-types-recognized")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .child(
                Input::new(&self.filter)
                    .h(px(FIELD_HEIGHT))
                    .bordered(true)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui)),
            )
            .child(list)
            .children((0..self.fields.len()).map(|idx| self.field(idx, cx)))
    }
}

impl EventEmitter<FileTypesPageEvent> for FileTypesPage {}

impl Render for FileTypesPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        div()
            .id("file-types-page")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .child(self.tabs(cx))
            .child(match self.tab {
                FileTypesTab::Recognized => self.recognized(cx).into_any_element(),
                FileTypesTab::Ignored => div()
                    .id("file-types-ignored")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .children((0..self.fields.len()).map(|idx| self.field(idx, cx)))
                    .into_any_element(),
            })
            .bg(theme.palette.bg_island)
            .rounded(px(crate::theme::IslandsTheme::RADIUS.island))
            .p(px(spacing.two))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lang(id: &str, extensions: &[&str], filenames: &[&str]) -> LanguagePatterns {
        LanguagePatterns {
            id: id.into(),
            name: id.into(),
            extensions: extensions.iter().map(|s| (*s).into()).collect(),
            filenames: filenames.iter().map(|s| (*s).into()).collect(),
            first_line: None,
        }
    }

    fn assoc(patterns: &[&str], removed: &[&str], hashbangs: &[&str]) -> FileTypeAssociation {
        FileTypeAssociation {
            patterns: patterns.iter().map(|s| (*s).into()).collect(),
            removed_patterns: removed.iter().map(|s| (*s).into()).collect(),
            hashbangs: hashbangs.iter().map(|s| (*s).into()).collect(),
        }
    }

    #[test]
    fn effective_patterns_are_builtin_minus_removed_plus_added() {
        let l = lang("rust", &["rs", "toml"], &["Cargo.lock"]);
        let mut map = BTreeMap::new();
        map.insert("rust".into(), assoc(&["*.rustbook"], &["*.toml"], &[]));
        let out = effective_patterns(&l, &map);
        assert_eq!(
            out,
            vec![("*.rs".to_string(), true), ("Cargo.lock".to_string(), true), ("*.rustbook".to_string(), false)]
        );
        assert!(effective_patterns(&l, &BTreeMap::new()).iter().all(|(_, b)| *b), "no association: all builtin");
    }

    #[test]
    fn removing_a_builtin_marks_it_removed_a_user_pattern_just_drops() {
        let l = lang("go", &["go"], &[]);
        let mut map = BTreeMap::new();
        map.insert("go".into(), assoc(&["*.gopher"], &[], &[]));
        let out = remove_pattern(map.clone(), &l, "*.go");
        assert_eq!(out["go"].removed_patterns, vec!["*.go"]);
        let out = remove_pattern(map, &l, "*.gopher");
        assert!(
            !out.contains_key("go"),
            "a user pattern removal empties the entry, which is dropped (withAssoc cleanup)"
        );
    }

    #[test]
    fn add_pattern_takes_the_pattern_away_from_its_previous_owner() {
        let rust = lang("rust", &["rs"], &[]);
        let python = lang("python", &[], &[]);
        let mut map = BTreeMap::new();
        map.insert("python".into(), assoc(&["*.foo"], &[], &[]));
        let out = add_pattern(&map, &[rust.clone(), python.clone()], "rust", "*.foo");
        assert!(out["rust"].patterns.contains(&"*.foo".to_string()));
        assert!(!out.contains_key("python"), "the pattern moved, not copied");
        // Re-adding a removed builtin restores it: the removed marker goes
        // and the (still builtin) pattern is not duplicated into `patterns`,
        // so the emptied entry is dropped again.
        let mut map2 = BTreeMap::new();
        map2.insert("rust".into(), assoc(&[], &["*.rs"], &[]));
        let out2 = add_pattern(&map2, &[rust.clone(), python], "rust", "*.rs");
        assert!(!out2.contains_key("rust"));
        assert!(
            effective_patterns(&rust, &out2).iter().any(|(p, b)| p == "*.rs" && *b),
            "the builtin is effective again"
        );
    }

    #[test]
    fn apply_pattern_edit_diffs_the_effective_list() {
        let l = lang("rust", &["rs"], &["Cargo.lock"]);
        let langs = vec![l.clone()];
        let mut map = BTreeMap::new();
        map.insert("rust".into(), assoc(&[], &["Cargo.lock"], &[]));
        // Keep *.rs, restore Cargo.lock, add *.rslib: one edit, three moves.
        let out = apply_pattern_edit(
            &map,
            &langs,
            &l,
            &["*.rs".to_string(), "Cargo.lock".to_string(), "*.rslib".to_string()],
        );
        assert_eq!(out["rust"].patterns, vec!["*.rslib"]);
        assert!(out["rust"].removed_patterns.is_empty(), "the removed builtin is restored");
        // Removing everything user-added leaves no entry at all.
        let out2 = apply_pattern_edit(&out, &langs, &l, &["*.rs".to_string(), "Cargo.lock".to_string()]);
        assert!(!out2.contains_key("rust"));
    }

    #[test]
    fn hashbangs_replace_and_cleanup() {
        let mut map = BTreeMap::new();
        map.insert("shell".into(), assoc(&[], &[], &["bash"]));
        let out = set_hashbangs(&map, "shell", &["  zsh ".to_string(), String::new(), "fish".to_string()]);
        assert_eq!(out["shell"].hashbangs, vec!["zsh", "fish"]);
        let out = set_hashbangs(&map, "shell", &[String::new(), " ".to_string()]);
        assert!(!out.contains_key("shell"), "empty list drops the entry");
    }

    #[test]
    fn lines_and_join_round_trip_the_field_encoding() {
        assert_eq!(lines("  a \n\n b \n"), vec!["a", "b"]);
        assert_eq!(join(&lines("a\nb")), "a\nb");
    }
}
