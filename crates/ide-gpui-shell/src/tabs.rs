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

    /// Close `path` wherever it sits, Tabs.module.css's per-tab close X.
    /// An inactive tab closes without touching the active one (only the
    /// active close moves the selection, removeTabs `left ?? right`); the
    /// last tab closing empties the list.
    pub fn close_tab(&mut self, path: &PathBuf) -> Option<Option<PathBuf>> {
        let at = self.entries.iter().position(|e| &e.path == path)?;
        let was_active = self.entries[at].active;
        self.entries.remove(at);
        if !was_active {
            // Some(active) = list still has tabs; None only when it emptied.
            return Some(self.entries.first().map(|e| e.path.clone()));
        }
        let next = if at > 0 { at - 1 } else { 0 };
        match self.entries.get_mut(next) {
            Some(entry) => {
                entry.active = true;
                Some(Some(entry.path.clone()))
            }
            None => Some(None),
        }
    }

    /// The tab cycle's index math, tabs.ts cycleTab: delta steps over the
    /// list wrapping modulo its length; an empty or single-tab list has
    /// nowhere to go (cycleTab's `length < 2` guard).
    pub fn cycle_index(&self, delta: i32) -> Option<usize> {
        let len = self.entries.len();
        if len < 2 {
            return None;
        }
        let idx = self.entries.iter().position(|e| e.active)? as i32;
        Some(((idx + delta).rem_euclid(len as i32)) as usize)
    }

    /// editor.nextTab / editor.prevTab: cycle and activate the neighbour,
    /// wrapping like the reference.
    pub fn cycle(&mut self, delta: i32) -> Option<PathBuf> {
        let idx = self.cycle_index(delta)?;
        for e in &mut self.entries {
            e.active = false;
        }
        self.entries[idx].active = true;
        Some(self.entries[idx].path.clone())
    }
}

/// Whether a tab's close X renders, Tabs.module.css `.close` opacity rule:
/// hidden until the row hovers, always on for the selected tab.
/// Plain data, unit-testable.
pub fn close_x_visible(active: bool, hovered: bool) -> bool {
    active || hovered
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

    #[test]
    fn close_x_visibility_matches_the_reference_css() {
        // Tabs.module.css: .close is opacity 0 until .tab:hover, .selected
        // (active) always shows it.
        assert!(!close_x_visible(false, false), "idle inactive tab hides the X");
        assert!(close_x_visible(false, true), "hover reveals the X");
        assert!(close_x_visible(true, false), "active tab always shows the X");
        assert!(close_x_visible(true, true));
    }

    #[test]
    fn closing_an_inactive_tab_leaves_the_active_one_alone() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        // b is not active; closing it must not move the selection.
        assert_eq!(tabs.close_tab(&p("b.rs")), Some(Some(p("a.rs"))));
        assert!(tabs.entries().iter().all(|e| e.active == (e.path == p("c.rs"))));
    }

    #[test]
    fn closing_the_active_tab_by_path_picks_left_neighbour() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        // c is active (opened last); closing it activates b.
        assert_eq!(tabs.close_tab(&p("c.rs")), Some(Some(p("b.rs"))));
        assert!(tabs.entries()[1].active);
    }

    #[test]
    fn closing_the_last_tab_by_path_empties_the_list() {
        let mut tabs = TabsList::new();
        tabs.open(p("only.rs"));
        assert_eq!(tabs.close_tab(&p("only.rs")), Some(None));
        assert!(tabs.is_empty());
        assert_eq!(tabs.close_tab(&p("gone.rs")), None, "unknown path is a no-op");
    }

    #[test]
    fn cycle_wraps_like_the_reference_cycle_tab() {
        // tabs.ts cycleTab: (idx + delta + len) % len, so cmd+shift+] on the
        // last tab wraps to the first.
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        assert_eq!(tabs.cycle(1), Some(p("a.rs")));
        assert_eq!(tabs.cycle(1), Some(p("b.rs")));
        assert_eq!(tabs.cycle(1), Some(p("c.rs")));
        assert_eq!(tabs.cycle(1), Some(p("a.rs")), "wraps at the end");
        assert_eq!(tabs.cycle(-1), Some(p("c.rs")), "prev wraps back too");
        assert_eq!(tabs.cycle(-3), Some(p("c.rs")), "a full loop is identity");
    }

    #[test]
    fn cycle_on_zero_or_one_tabs_is_a_no_op() {
        // cycleTab's length < 2 guard: nothing to cycle.
        let mut empty = TabsList::new();
        assert_eq!(empty.cycle(1), None);
        let mut single = TabsList::new();
        single.open(p("only.rs"));
        assert_eq!(single.cycle(1), None);
        assert!(single.entries()[0].active, "selection untouched");
    }
}
