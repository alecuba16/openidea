//! The Settings › Editor › Natural Languages and › Spelling pages
//! (spelling.tsx): the bundled-language row the TS shows verbatim, and the
//! Typo inspection's dictionaries — accepted words per scope, custom
//! dictionary files and the default-dictionary choice. All four keys are
//! real backend settings (`spelling.*`, ide-core inspection_settings.rs);
//! commits ride the settings window's `settings_set` route, Global scope
//! for `ideWords`/`customDictionaries`/`defaultDictionary` and Project for
//! `projectWords`, matching spelling.tsx's useSetting scopes.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::settings::Settings;
use ide_gpui::platform::i18n;
use ide_workspace::settings::SettingsScope;

/// What the page asks the settings window to do: persist `key` with `raw`
/// JSON text at `scope` (ScopesPageEvent's contract, one scope per commit).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpellingPageEvent {
    Commit(SettingsScope, String, String),
}

/// The Spelling page: the Default dictionary choice, the custom
/// dictionary list and the accepted-words lists per scope (spelling.tsx
/// SpellingPage + AcceptedWords).
pub struct SpellingPage {
    theme: crate::theme::IslandsTheme,
    settings: Settings,
    /// The accepted-words tab (spelling.tsx's Tabs: project / application).
    scope: SettingsScope,
    /// The active scope's words textarea, the custom dictionaries textarea
    /// and the default dictionary field (rebuilt on commit/scope change).
    fields: Vec<Entity<InputState>>,
    focus_handle: FocusHandle,
}

const FIELD_HEIGHT: f32 = 28.0;

/// A key event that activates a row (enter or space).
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

/// One accepted word per line, trimmed, empties dropped (GlobListEditor's
/// value encoding; spelling.tsx's `words`).
pub fn words(value: &str) -> Vec<String> {
    value.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
}

/// Joins a word list back into the textarea.
pub fn join_words(words: &[String]) -> String {
    words.join("\n")
}

/// A fresh mapping name not taken yet: `Mapping`, `Mapping 2`, …
/// (JsonSchemasBody.tsx freshSchemaName; reused by the schema page.)
pub fn fresh_mapping_name(taken: &[String]) -> String {
    let base = "Mapping";
    for n in 1.. {
        let name = if n == 1 { base.to_string() } else { format!("{base} {n}") };
        if !taken.contains(&name) {
            return name;
        }
    }
    unreachable!()
}

impl SpellingPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            settings: settings.clone(),
            scope: SettingsScope::Project,
            fields: Vec::new(),
            focus_handle: cx.focus_handle(),
        };
        this.rebuild(window, cx);
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = settings;
        self.rebuild(window, cx);
        cx.notify();
    }

    fn active_words(&self) -> &[String] {
        match self.scope {
            SettingsScope::Project => &self.settings.spelling.project_words,
            SettingsScope::Global => &self.settings.spelling.ide_words,
        }
    }

    /// Rebuilds the three field states from the settings snapshot.
    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = join_words(self.active_words());
        let dictionaries = join_words(&self.settings.spelling.custom_dictionaries);
        let default = self.settings.spelling.default_dictionary.clone().unwrap_or_default();
        self.fields = [words, dictionaries, default]
            .into_iter()
            .map(|value| {
                let input = cx.new(|cx| {
                    let mut state = InputState::new(window, cx);
                    state.set_value(value, window, cx);
                    state
                });
                cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                input
            })
            .collect();
    }

    fn select_scope(&mut self, scope: SettingsScope, window: &mut Window, cx: &mut Context<Self>) {
        self.scope = scope;
        self.rebuild(window, cx);
        cx.notify();
    }

    /// Enter on a field: 0 the active scope's words, 1 custom dictionaries,
    /// 2 the default dictionary.
    fn commit_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(input) = self.fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        match idx {
            0 => {
                let (key, scope) = match self.scope {
                    SettingsScope::Project => ("spelling.projectWords", SettingsScope::Project),
                    SettingsScope::Global => ("spelling.ideWords", SettingsScope::Global),
                };
                let raw = serde_json::to_string(&words(&text)).unwrap_or_else(|_| "[]".into());
                cx.emit(SpellingPageEvent::Commit(scope, key.to_string(), raw));
            }
            1 => {
                let raw = serde_json::to_string(&words(&text)).unwrap_or_else(|_| "[]".into());
                cx.emit(SpellingPageEvent::Commit(SettingsScope::Global, "spelling.customDictionaries".into(), raw));
            }
            2 => {
                let raw = serde_json::Value::from(text.trim()).to_string();
                cx.emit(SpellingPageEvent::Commit(SettingsScope::Global, "spelling.defaultDictionary".into(), raw));
            }
            _ => {}
        }
    }
}

impl EventEmitter<SpellingPageEvent> for SpellingPage {}

impl Render for SpellingPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        // The two scope tabs (spelling.tsx's Tabs over wordDictionaries).
        let mut tabs = div().id("spelling-tabs").flex().gap(px(spacing.two)).pb(px(spacing.two));
        for (scope, label) in
            [(SettingsScope::Project, "Project dictionary"), (SettingsScope::Global, "Application dictionary")]
        {
            let selected = self.scope == scope;
            let mut item = div()
                .id(SharedString::from(label))
                .role(Role::Button)
                .aria_label(tx.tx(label, &[]))
                .tab_index(0)
                .h(px(FIELD_HEIGHT))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.select_scope(scope, window, cx)))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if key_activates(event) {
                        this.select_scope(scope, window, cx);
                    }
                }))
                .child(
                    Label::new(tx.tx(label, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
                );
            if selected {
                item = item.bg(theme.palette.bg_tree_selected);
            } else {
                item = item.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            tabs = tabs.child(item);
        }
        // The three fields. The TS's Default dictionary is a select over
        // project / application / the custom dictionary paths; the row kit
        // has no dynamic select, so the port takes the stored value as
        // free text (gap: no SelectState with settings-derived options).
        let scope_hint = match self.scope {
            SettingsScope::Project => "Stored with the project.",
            SettingsScope::Global => "Accepted in every project.",
        };
        let fields: [(&str, &str, f32); 3] = [
            ("Accepted words", scope_hint, 120.0),
            (
                "Dictionary files",
                "Plain-text word lists (one word per line) or Hunspell .dic files; a .dic with its .aff beside it also accepts the inflected forms and compounds its rules allow. Relative paths resolve against the project root, ~/ against the home folder.",
                120.0,
            ),
            (
                "Default dictionary",
                "The dictionary the editor's Save '…' to dictionary quick fix writes to.",
                FIELD_HEIGHT,
            ),
        ];
        let mut list = div().id("spelling-fields").flex().flex_col().gap(px(spacing.one));
        for (idx, (label, hint, height)) in fields.into_iter().enumerate() {
            let Some(input) = self.fields.get(idx) else { continue };
            list = list.child(
                div()
                    .id(SharedString::from(format!("spelling-field-{idx}")))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .child(
                        Label::new(tx.tx(label, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("spelling-field-{idx}-value")))
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "enter" {
                                    this.commit_field(idx, cx);
                                }
                            }))
                            .child(
                                Input::new(input)
                                    .h(px(height))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            )
                            .when(idx == 0, |b| {
                                b.child(
                                    Label::new(tx.tx(hint, &[]))
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary()),
                                )
                            })
                            .when(idx != 0, |b| {
                                b.child(
                                    Label::new(tx.tx(hint, &[]))
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint()),
                                )
                            }),
                    ),
            );
        }
        div()
            .id("spelling-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(tabs)
            .child(list)
            .track_focus(&self.focus_handle)
    }
}

/// The Natural Languages page (spelling.tsx NaturalLanguagesPage): the
/// bundled English row the TS shows, informational only.
pub struct NaturalLanguagesPage {
    theme: crate::theme::IslandsTheme,
    focus_handle: FocusHandle,
}

impl NaturalLanguagesPage {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { theme: ide_gpui::platform::theme::theme(cx).clone(), focus_handle: cx.focus_handle() }
    }
}

impl Render for NaturalLanguagesPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        div()
            .id("natural-languages-page")
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .child(
                Label::new(tx.tx("Languages", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(tx.tx("English (USA, UK)", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(
                    tx.tx("Bundled Hunspell dictionaries (SCOWL en_US and en_GB) and common programming terms.", &[])
                        .to_string(),
                )
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_faint()),
            )
            .child(
                Label::new(tx.tx("Used by Proofreading › Typo", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .track_focus(&self.focus_handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_trim_and_drop_empties() {
        assert_eq!(words(" foo \n\nbar\n"), vec!["foo".to_string(), "bar".to_string()]);
        assert_eq!(join_words(&words("a\nb")), "a\nb");
    }

    #[test]
    fn fresh_mapping_name_counts_up() {
        assert_eq!(fresh_mapping_name(&[]), "Mapping");
        assert_eq!(fresh_mapping_name(&["Mapping".into()]), "Mapping 2");
    }
}
