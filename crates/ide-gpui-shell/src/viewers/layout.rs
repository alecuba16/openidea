//! The per-tab layout modes of a text editor with a preview, the port of
//! `src/features/viewers/layoutModes.ts` (createLayoutModes): Editor Only /
//! Editor and Preview / Preview Only, one mode per editor tab with the
//! last-chosen mode as the fallback a new tab starts in. The TS keeps one
//! zustand store per createLayoutModes call (markdown, svg, rst each their
//! own); the port keeps one [`LayoutModes`] instance per kind, held by the
//! shell next to its pane.
//!
//! The buttons ride the EXISTING markdown.editorOnly / editorAndPreview /
//! previewOnly action ids (LayoutActions.tsx:14-33 dispatches them with the
//! tabId arg; no svg.* or rst.* action ids exist in the TS). The shell's
//! ActionContext carries no arg (a wave-1 placeholder), so the handler
//! routes by the active tab's file kind instead, the shape
//! viewers/index.ts:100-107 (layoutTarget) takes when no arg arrives.

use std::collections::HashMap;

/// The layout one tab shows (layoutModes.ts:6 `LayoutMode`, default
/// "split" from createLayoutModes' stored fallback).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutMode {
    Editor,
    #[default]
    Split,
    Preview,
}

impl LayoutMode {
    /// The mode an action id selects (markdownActions' `m` column,
    /// viewers/index.ts:106-107).
    pub fn of_action(id: &str) -> Option<Self> {
        match id {
            "markdown.editorOnly" => Some(Self::Editor),
            "markdown.editorAndPreview" => Some(Self::Split),
            "markdown.previewOnly" => Some(Self::Preview),
            _ => None,
        }
    }

    /// stored()'s parse of localStorage: one of the three modes, else
    /// "split" (createLayoutModes, layoutModes.ts:30-37).
    pub fn parse(stored: Option<&str>) -> Self {
        match stored {
            Some("editor") => Self::Editor,
            Some("preview") => Self::Preview,
            _ => Self::Split,
        }
    }

    /// What the value back into storage looks like (localStorage.setItem
    /// of the mode string).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::Split => "split",
            Self::Preview => "preview",
        }
    }
}

/// The layouts of one kind of file (layoutModes.ts LayoutModes): the
/// per-tab modes, the last-chosen fallback and the storage key the TS
/// keeps the fallback under.
pub struct LayoutModes {
    /// byTab: the mode fixed for each open tab (pin, layoutModes.ts).
    by_tab: HashMap<String, LayoutMode>,
    /// The mode tabs opened since start in (the last one chosen).
    fallback: LayoutMode,
    /// The TS localStorage key (e.g. openidea.rst.defaultMode); the
    /// port names its settings-store key after it.
    pub storage_key: &'static str,
}

impl LayoutModes {
    /// createLayoutModes(storageKey): the stored fallback decides the
    /// first mode; a missing or unknown value is "split".
    pub fn new(storage_key: &'static str, stored: Option<&str>) -> Self {
        Self { by_tab: HashMap::new(), fallback: LayoutMode::parse(stored), storage_key }
    }

    /// modeOf: the tab's pinned mode, else the fallback.
    pub fn mode_of(&self, tab_id: &str) -> LayoutMode {
        self.by_tab.get(tab_id).copied().unwrap_or(self.fallback)
    }

    /// The fallback a new tab takes (useSourceHidden/modeOf's other arm).
    pub fn fallback(&self) -> LayoutMode {
        self.fallback
    }

    /// set (layoutModes.ts): the tab's mode moves and becomes the
    /// fallback the next opened tab starts in.
    pub fn set(&mut self, tab_id: &str, mode: LayoutMode) -> LayoutMode {
        self.by_tab.insert(tab_id.to_string(), mode);
        self.fallback = mode;
        mode
    }

    /// pin (layoutModes.ts:39-41): a tab shown for the first time takes
    /// the fallback, so choosing a mode in another tab does not move it.
    /// Returns the mode the tab shows now.
    pub fn pin(&mut self, tab_id: &str) -> LayoutMode {
        *self.by_tab.entry(tab_id.to_string()).or_insert(self.fallback)
    }

    /// useSourceHidden: Preview Only hides the source editor of the tab
    /// (the wrapper's editor pane keeps the document open).
    pub fn source_hidden(&self, tab_id: &str) -> bool {
        self.mode_of(tab_id) == LayoutMode::Preview
    }

    /// The fallback's persisted form, for the settings write the TS
    /// performs on every set.
    pub fn fallback_stored(&self) -> &'static str {
        self.fallback.as_str()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_stored_values_fall_back_to_split() {
        // createLayoutModes' stored(): MODES.includes guard.
        assert_eq!(LayoutMode::parse(None), LayoutMode::Split);
        assert_eq!(LayoutMode::parse(Some("bogus")), LayoutMode::Split);
        assert_eq!(LayoutMode::parse(Some("editor")), LayoutMode::Editor);
        assert_eq!(LayoutMode::parse(Some("preview")), LayoutMode::Preview);
    }

    #[test]
    fn set_moves_the_tab_and_the_fallback() {
        let mut modes = LayoutModes::new("openidea.rst.defaultMode", None);
        assert_eq!(modes.mode_of("t1"), LayoutMode::Split);
        // set: byTab records the tab, fallback takes the same value.
        modes.set("t1", LayoutMode::Preview);
        assert_eq!(modes.mode_of("t1"), LayoutMode::Preview);
        assert_eq!(modes.fallback(), LayoutMode::Preview);
        // A new tab (modeOf's fallback arm) starts in the last chosen.
        assert_eq!(modes.mode_of("t2"), LayoutMode::Preview);
    }

    #[test]
    fn pin_fixes_a_shown_tab_against_later_choices() {
        let mut modes = LayoutModes::new("openidea.svg.defaultMode", Some("editor"));
        assert_eq!(modes.pin("t1"), LayoutMode::Editor);
        // Another tab's choice moves only the fallback.
        modes.set("t2", LayoutMode::Split);
        assert_eq!(modes.mode_of("t1"), LayoutMode::Editor);
        assert_eq!(modes.mode_of("t3"), LayoutMode::Split);
    }

    #[test]
    fn preview_only_hides_the_source() {
        let mut modes = LayoutModes::new("openidea.svg.defaultMode", None);
        // pin t2 first: a shown tab keeps its own mode while t1 moves.
        modes.pin("t2");
        modes.set("t1", LayoutMode::Preview);
        assert!(modes.source_hidden("t1"));
        assert!(!modes.source_hidden("t2"));
        // A tab never shown yet follows the fallback (the last chosen).
        assert!(modes.source_hidden("t3"));
    }

    #[test]
    fn action_ids_resolve_to_modes_like_the_ts_table() {
        assert_eq!(LayoutMode::of_action("markdown.editorOnly"), Some(LayoutMode::Editor));
        assert_eq!(LayoutMode::of_action("markdown.editorAndPreview"), Some(LayoutMode::Split));
        assert_eq!(LayoutMode::of_action("markdown.previewOnly"), Some(LayoutMode::Preview));
        assert_eq!(LayoutMode::of_action("markdown.extractEmbeddedImages"), None);
    }

    #[test]
    fn the_fallback_round_trips_through_its_stored_form() {
        let mut modes = LayoutModes::new("openidea.rst.defaultMode", None);
        assert_eq!(modes.fallback_stored(), "split");
        modes.set("t1", LayoutMode::Editor);
        assert_eq!(LayoutMode::parse(Some(modes.fallback_stored())), LayoutMode::Editor);
    }
}
