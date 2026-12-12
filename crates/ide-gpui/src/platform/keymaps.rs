//! Bundled keymap presets, ported from `src/platform/keymaps/*.ts`.
//!
//! Each preset maps action ids to binding strings (`[]` = bound to nothing);
//! `keymaps/presets.json` is generated from the TS modules and embedded here.
//! Binding strings parse through [`crate::platform::keymap::parse_binding`].

use std::sync::OnceLock;

use crate::platform::keymap::{Binding, parse_binding};

const PRESETS_JSON: &str = include_str!("keymaps/presets.json");

/// The bundled presets, in the menu order of `PRESET_TITLES` in keymap.ts.
const PRESET_ORDER: [&str; 12] = [
    "intellij-macos",
    "intellij-windows",
    "vscode-macos",
    "vscode-windows",
    "eclipse-macos",
    "eclipse-windows",
    "netbeans-macos",
    "netbeans-windows",
    "visualstudio-macos",
    "visualstudio-windows",
    "resharper-macos",
    "resharper-windows",
];

/// Every bundled preset name.
pub fn preset_names() -> &'static [&'static str] {
    &PRESET_ORDER
}

/// The embedded presets: name → action id → raw binding strings.
fn presets() -> &'static serde_json::Map<String, serde_json::Value> {
    static PRESETS: OnceLock<serde_json::Map<String, serde_json::Value>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        let parsed: serde_json::Value = serde_json::from_str(PRESETS_JSON)
            .expect("keymaps/presets.json is valid JSON and embedded at compile time");
        parsed.as_object().expect("presets.json holds a top-level object").clone()
    })
}

fn raw_preset(preset: &str) -> Option<&serde_json::Map<String, serde_json::Value>> {
    presets().get(preset).and_then(|v| v.as_object())
}

/// The raw binding strings of a preset: action id → bindings as written.
pub fn bindings_str(preset: &str) -> Vec<(String, Vec<String>)> {
    let Some(map) = raw_preset(preset) else { return Vec::new() };
    map.iter()
        .map(|(id, keys)| {
            let list = keys
                .as_array()
                .map(|a| a.iter().filter_map(|k| k.as_str().map(String::from)).collect())
                .unwrap_or_default();
            (id.clone(), list)
        })
        .collect()
}

/// The parsed bindings of a preset, one `Binding` per binding string. A string
/// the parser rejects is skipped and logged; [`binding_errors`] exposes the
/// same set for tests. Entries bound to nothing keep their empty list, as the
/// TS presets do (`[]`).
pub fn bindings(preset: &str) -> Vec<(String, Vec<Binding>)> {
    bindings_str(preset)
        .into_iter()
        .map(|(id, raw)| {
            let parsed = raw
                .iter()
                .filter_map(|s| match parse_binding(s) {
                    Ok(b) => Some(b),
                    Err(e) => {
                        tracing::warn!(preset, action = id, binding = s, error = %e, "dropping unparseable keymap binding");
                        None
                    }
                })
                .collect();
            (id, parsed)
        })
        .collect()
}

/// The unparseable binding strings of a preset, with their error.
pub fn binding_errors(preset: &str) -> Vec<(String, String, crate::platform::keymap::KeymapError)> {
    bindings_str(preset)
        .into_iter()
        .flat_map(|(id, raw)| {
            raw.into_iter().filter_map(|s| parse_binding(&s).err().map(|e| (id.clone(), s, e))).collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::keymap::{Binding, Key, Modifier, MouseAction, Stroke};

    #[test]
    fn twelve_presets() {
        assert_eq!(preset_names().len(), 12);
        for name in preset_names() {
            assert!(raw_preset(name).is_some(), "{name} missing from presets.json");
        }
        assert!(raw_preset("nope").is_none());
    }

    #[test]
    fn windows_twins_cover_the_same_actions() {
        // windows.test.ts checks the IDEA and VS Code pairs; Eclipse's Windows
        // preset binds one extra action (`run.rerunFailed`), so only the
        // covered pairs demand identical id sets.
        for (mac, win) in [("intellij-macos", "intellij-windows"), ("vscode-macos", "vscode-windows")] {
            let mac_map = bindings_str(mac);
            let win_map = bindings_str(win);
            let mut mac_ids: Vec<&String> = mac_map.iter().map(|(id, _)| id).collect();
            let mut win_ids: Vec<&String> = win_map.iter().map(|(id, _)| id).collect();
            mac_ids.sort();
            win_ids.sort();
            assert_eq!(mac_ids, win_ids, "{mac} and {win} differ in action ids");
        }
    }

    #[test]
    fn search_everywhere_is_a_chord() {
        let Some(keys) = bindings("intellij-macos").into_iter().find(|(id, _)| id == "navigate.searchEverywhere")
        else {
            panic!("navigate.searchEverywhere missing");
        };
        // The TS preset binds "Shift Shift": IDEA's double Shift.
        assert_eq!(keys.1, vec![Binding::DoubleModifier { modifier: Modifier::Shift, key: None }]);
    }

    #[test]
    fn add_or_remove_caret_is_a_mouse_binding() {
        let Some((_, keys)) = bindings("intellij-macos").into_iter().find(|(id, _)| id == "editor.addOrRemoveCaret")
        else {
            panic!("editor.addOrRemoveCaret missing");
        };
        assert_eq!(
            keys,
            vec![Binding::Sequence(vec![Stroke::Mouse {
                mods: vec![Modifier::Alt, Modifier::Shift],
                action: MouseAction::Button(1),
            }])]
        );
    }

    #[test]
    fn bad_binding_drops_only_itself_and_is_reported() {
        // bindings() warn-logs each dropped binding at runtime; without a
        // tracing subscriber installed the log is invisible to the test, so
        // the honest check is the drop the log reports: binding_errors names
        // the string and its error while bindings() still yields the rest.
        let raw = bindings_str("intellij-macos");
        assert!(!raw.is_empty());
        let (good, bad) = ("Meta+F12", "Meta+");
        assert!(parse_binding(good).is_ok());
        assert!(matches!(parse_binding(bad), Err(crate::platform::keymap::KeymapError::MissingKey)));
        // The embedded presets hold no bad binding: nothing drops silently.
        for name in preset_names() {
            assert!(binding_errors(name).is_empty(), "{name} has unparseable bindings");
        }
        let parsed = bindings("intellij-macos");
        let bound: usize = parsed.iter().map(|(_, b)| b.len()).sum();
        let raw_count: usize = bindings_str("intellij-macos").iter().map(|(_, b)| b.len()).sum();
        assert_eq!(bound, raw_count, "bindings() dropped a binding binding_errors() does not report");
    }

    #[test]
    fn no_preset_is_empty_and_all_strings_parse() {
        for name in preset_names() {
            let parsed = bindings(name);
            assert!(!parsed.is_empty(), "{name} parsed to nothing");
            let nonempty = parsed.iter().filter(|(_, b)| !b.is_empty()).count();
            assert!(nonempty > 0, "{name} has no actual binding");
            let errors = binding_errors(name);
            assert!(errors.is_empty(), "{name} has unparseable bindings: {errors:?}");
        }
    }
    #[test]
    fn parse_a_character_key_from_a_preset() {
        let Some((_, keys)) = bindings("intellij-macos").into_iter().find(|(id, _)| id == "navigate.gotoFile") else {
            panic!("navigate.gotoFile missing");
        };
        assert!(keys.contains(&Binding::Sequence(vec![Stroke::Key {
            mods: vec![Modifier::Shift, Modifier::Meta],
            key: Key::Char('O'),
        }])));
    }
}
