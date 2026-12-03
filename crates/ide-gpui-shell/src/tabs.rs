use std::path::PathBuf;

/// One open file in the tab strip. Plain data, the Rust mirror of the
/// reference's Tab (src/editor/core/model/tabs.ts) minus preview/pin/split:
/// v1 is one flat ordered list with a single active entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabEntry {
    pub path: PathBuf,
    pub active: bool,
}

/// The open-files list. tabs.ts openTab dedupes by input key and activates
/// in place; closeTab's removeTabs picks the left neighbour when the active
/// tab closes (tabOptions.activateOnClose "left", left ?? right fallback).
/// Modelled as plain data (like DoubleShift) so the transitions are
/// unit-testable without a window.
#[derive(Debug, Default, Clone)]
pub struct TabsList {
    entries: Vec<TabEntry>,
}

impl TabsList {
    pub fn new() -> Self {
        Self { entries: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[TabEntry] {
        &self.entries
    }

    /// Open or activate `path`. A path already in the list only activates
    /// (order preserved, tabs.ts openTab existing branch); a new path is
    /// pushed at the end and activated. Returns true when the entry was
    /// pushed, false when it only activated.
    pub fn open(&mut self, path: PathBuf) -> bool {
        let existing = self.entries.iter().position(|e| e.path == path);
        for e in &mut self.entries {
            e.active = false;
        }
        match existing {
            Some(at) => {
                self.entries[at].active = true;
                false
            }
            None => {
                self.entries.push(TabEntry { path, active: true });
                true
            }
        }
    }

    /// Close the active entry and activate its left neighbour, falling back
    /// to the right one (removeTabs `left ?? right`). Returns the newly
    /// active path, or None when the close emptied the list.
    pub fn close_active(&mut self) -> Option<PathBuf> {
        let at = self.entries.iter().position(|e| e.active)?;
        self.entries.remove(at);
        let next = if at > 0 { at - 1 } else { 0 };
        let entry = self.entries.get_mut(next)?;
        entry.active = true;
        Some(entry.path.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str) -> PathBuf {
        PathBuf::from(name)
    }

    #[test]
    fn open_same_path_twice_is_one_entry() {
        let mut tabs = TabsList::new();
        assert!(tabs.open(p("a.rs")));
        assert!(!tabs.open(p("a.rs")));
        assert_eq!(tabs.entries().len(), 1);
        assert_eq!(tabs.entries()[0].path, p("a.rs"));
    }

    #[test]
    fn open_different_paths_preserves_order() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("a.rs"), p("b.rs"), p("c.rs")]);
    }

    #[test]
    fn activate_keeps_order_and_marks_active() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        tabs.open(p("a.rs"));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("a.rs"), p("b.rs"), p("c.rs")]);
        assert!(!tabs.entries()[1].active);
        assert!(tabs.entries()[0].active);
    }

    #[test]
    fn close_active_picks_left_neighbour() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        assert_eq!(tabs.close_active(), Some(p("b.rs")));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("a.rs"), p("b.rs")]);
        assert!(tabs.entries()[1].active);
    }

    #[test]
    fn close_first_active_falls_back_to_right() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("a.rs"));
        assert_eq!(tabs.close_active(), Some(p("b.rs")));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("b.rs")]);
        assert!(tabs.entries()[0].active);
    }

    #[test]
    fn close_last_clears() {
        let mut tabs = TabsList::new();
        tabs.open(p("only.rs"));
        assert_eq!(tabs.close_active(), None);
        assert!(tabs.is_empty());
    }
}
