//! TodoSettingsPage's backing store (platform/todo.ts): TODO patterns,
//! filters and matching options, persisted where the TS store keeps them
//! (localStorage `openidea.todo.v1`). The port's stand-in for the browser's
//! local storage is a JSON file in the config dir (`todo.json`), loaded on
//! demand and written through `Mutex` so panes and the settings page share
//! one state.

use gpui_kit::gpui::Global;
use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::OnceLock;

/// todo.ts DEFAULT_PATTERNS: the shipped keywords and their colours, as
/// TodoColors keys (the var(--*) names are the TS storage form).
pub fn default_patterns() -> Vec<TodoPattern> {
    [("todo", "TODO", "blue"), ("fixme", "FIXME", "red"), ("hack", "HACK", "yellow"), ("xxx", "XXX", "yellow")]
        .into_iter()
        .map(|(id, keyword, color)| TodoPattern {
            id: id.into(),
            keyword: keyword.into(),
            color: color.into(),
            enabled: true,
        })
        .collect()
}

/// todo.ts TodoPattern: id, keyword, color, enabled.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TodoPattern {
    pub id: String,
    #[serde(default)]
    pub keyword: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_color() -> String {
    "blue".into()
}

fn default_true() -> bool {
    true
}

/// todo.ts TodoFilter: a name over a set of pattern ids.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TodoFilter {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub pattern_ids: Vec<String>,
}

/// todo.ts TodoSettings.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TodoSettings {
    pub patterns: Vec<TodoPattern>,
    #[serde(default)]
    pub filters: Vec<TodoFilter>,
    #[serde(default = "default_true")]
    pub case_sensitive: bool,
    #[serde(default = "default_true")]
    pub comments_only: bool,
}

impl Default for TodoSettings {
    /// DEFAULT_TODO_SETTINGS.
    fn default() -> Self {
        Self { patterns: default_patterns(), filters: Vec::new(), case_sensitive: true, comments_only: true }
    }
}

impl TodoSettings {
    /// activePatterns: enabled patterns with a non-blank keyword.
    pub fn active_patterns(&self) -> Vec<&TodoPattern> {
        self.patterns.iter().filter(|p| p.enabled && !p.keyword.trim().is_empty()).collect()
    }

    /// todoFilterKeywords: the keywords a filter narrows to, None when the
    /// filter does not exist (the caller then shows every keyword).
    pub fn filter_keywords(&self, id: Option<&str>) -> Option<Vec<String>> {
        let filter = self.filters.iter().find(|f| Some(f.id.as_str()) == id)?;
        let ids: std::collections::HashSet<&str> = filter.pattern_ids.iter().map(String::as_str).collect();
        Some(
            self.active_patterns()
                .into_iter()
                .filter(|p| ids.contains(p.id.as_str()))
                .map(|p| p.keyword.trim().to_string())
                .collect(),
        )
    }
}

/// The shared store: one settings value behind a mutex, one backing file.
/// GPUI panes reach it as a global (set at shell init), tests read it
/// directly.
pub struct TodoSettingsStore {
    file: PathBuf,
    settings: Mutex<TodoSettings>,
}

impl TodoSettingsStore {
    /// Reads `<config_dir>/todo.json` over the defaults, todo.ts load().
    pub fn load(config_dir: &std::path::Path) -> Self {
        let file = config_dir.join("todo.json");
        let settings = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<TodoSettings>(&bytes).ok())
            .unwrap_or_default();
        Self { file, settings: Mutex::new(settings) }
    }

    pub fn get(&self) -> TodoSettings {
        self.settings.lock().clone()
    }

    /// Applies a patch and persists it (updateTodoSettings's setState half).
    /// A write failure keeps the in-memory value; the file is re-read on the
    /// next app start, the same loss localStorage survives.
    pub fn update(&self, patch: impl FnOnce(&mut TodoSettings)) -> TodoSettings {
        let mut guard = self.settings.lock();
        patch(&mut guard);
        let snapshot = guard.clone();
        drop(guard);
        if let Err(e) = write_json(&self.file, &snapshot) {
            tracing::warn!("{} is not saved: {e}", self.file.display());
        }
        snapshot
    }
}

fn write_json(file: &std::path::Path, settings: &TodoSettings) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, serde_json::to_vec(settings).unwrap_or_default())
}

impl Global for TodoSettingsStore {}

/// The shared store's config file, `app_base_dir()/config/todo.json` (the
/// shell's single config dir, like recent.json).
static STORE: OnceLock<TodoSettingsStore> = OnceLock::new();

/// The process-wide store (shell init calls [`init`]; tests that never call
/// it fall back to defaults in a temp-less store).
pub fn store() -> &'static TodoSettingsStore {
    STORE.get_or_init(|| TodoSettingsStore {
        file: std::env::temp_dir().join("openidea_rust").join("todo.json"),
        settings: Mutex::new(TodoSettings::default()),
    })
}

/// Shell init: installs the store reading `config_dir`.
pub fn init(config_dir: &std::path::Path) {
    let _ = STORE.set(TodoSettingsStore::load(config_dir));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_ts_store() {
        let s = TodoSettings::default();
        assert_eq!(s.patterns.len(), 4);
        assert_eq!(s.patterns[0].keyword, "TODO");
        assert!(s.case_sensitive && s.comments_only);
        assert!(s.filters.is_empty());
    }

    #[test]
    fn filter_keywords_narrow_to_enabled_patterns() {
        let mut s = TodoSettings::default();
        s.filters.push(TodoFilter { id: "f".into(), name: "Only todo".into(), pattern_ids: vec!["todo".into()] });
        assert_eq!(s.filter_keywords(Some("f")).unwrap(), vec!["TODO".to_string()]);
        assert_eq!(s.filter_keywords(Some("missing")), None);
        assert_eq!(s.filter_keywords(None), None);
    }

    #[test]
    fn roundtrip_through_json() {
        let dir = std::env::temp_dir().join(format!("todo-store-test-{}", std::process::id()));
        let store = TodoSettingsStore::load(&dir);
        assert_eq!(store.get().patterns.len(), 4);
        let next = store.update(|s| {
            s.case_sensitive = false;
            s.patterns.push(TodoPattern {
                id: "note".into(),
                keyword: "NOTE".into(),
                color: "green".into(),
                enabled: true,
            });
        });
        assert!(!next.case_sensitive);
        let reloaded = TodoSettingsStore::load(&dir);
        assert_eq!(reloaded.get(), next);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
