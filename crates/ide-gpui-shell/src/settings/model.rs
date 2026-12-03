//! Plain data logic of the settings window, unit-testable without a window:
//! the page list, the per-page rows (only settings the backend really has),
//! scope choice per page, and the JSON value encoding `settings_set` takes.

use ide_core::settings::Settings;
use ide_workspace::settings::SettingsScope;

/// The two pages of this round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageId {
    Appearance,
    Editor,
}

impl PageId {
    pub fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Editor => "Editor",
        }
    }
}

/// The page list the left pane shows: (id, title), in order.
pub fn page_list() -> Vec<(PageId, &'static str)> {
    vec![(PageId::Appearance, "Appearance"), (PageId::Editor, "Editor")]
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
            "editor.fontFamily" => settings.editor.font_family.clone(),
            "editor.fallbackFont" => settings.editor.fallback_font.clone(),
            "editor.fontWeight" => settings.editor.font_weight.to_string(),
            "editor.boldFontWeight" => settings.editor.bold_font_weight.to_string(),
            "editor.ligatures" => bool_text(settings.editor.ligatures),
            "editor.formatOnSave" => bool_text(settings.editor.format_on_save),
            "editor.fontSize" => trim_float(settings.editor.font_size),
            "editor.lineHeight" => trim_float(settings.editor.line_height),
            "editor.tabSize" => settings.editor.tab_size.to_string(),
            "editor.insertSpaces" => bool_text(settings.editor.insert_spaces),
            "editor.softWrap" => bool_text(settings.editor.soft_wrap),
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
    ]
}

/// The rows the active page shows.
pub fn active_page_rows(page: PageId) -> Vec<SettingsRow> {
    match page {
        PageId::Appearance => appearance_rows(),
        PageId::Editor => editor_rows(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_list_builds_both_pages_in_order_and_search_filters_by_title() {
        let all = page_list();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0], (PageId::Appearance, "Appearance"));
        assert_eq!(all[1], (PageId::Editor, "Editor"));

        assert_eq!(search_pages(""), all, "an empty query keeps every page");
        let hits = search_pages("editor");
        assert_eq!(hits, vec![(PageId::Editor, "Editor")]);
        assert_eq!(search_pages("zzz"), Vec::<(PageId, &str)>::new(), "no fake pages on no match");
        assert_eq!(search_pages("  appearance "), all[..1].to_vec(), "trimmed, case-insensitive");
    }

    #[test]
    fn scope_choice_per_page_matches_the_react_pages() {
        assert!(appearance_rows().iter().all(|row| row.scope == SettingsScope::Global));
        assert!(editor_rows().iter().all(|row| row.scope == SettingsScope::Project));
        for page in [PageId::Appearance, PageId::Editor] {
            assert!(!active_page_rows(page).is_empty());
            assert!(active_page_rows(page).iter().all(|row| !row.key.is_empty()), "every row names a settings key");
        }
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
    fn theme_mode_maps_known_ids_and_defaults_removed_or_plugin_themes() {
        assert_eq!(theme_mode_of("light"), "light");
        assert_eq!(theme_mode_of("dark"), "dark");
        assert_eq!(theme_mode_of("system"), "system");
        assert_eq!(theme_mode_of("plugin:acme/night"), "light", "the shell decides plugin themes");
    }
}
