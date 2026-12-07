//! Editor navigation: the caret-jump ring buffer behind navigate.back /
//! navigate.forward and navigate.recentLocations (search/index.ts
//! editorBack / editorForward, RecentLocations.tsx). Plain data, no
//! window: the shell records jumps and rewinds by cursor.

pub mod pickers;

use std::collections::VecDeque;

/// One recorded caret location: absolute path, 0-based UTF-16 line/col.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaretLocation {
    pub path: std::path::PathBuf,
    pub line: u32,
    pub col: u32,
}

/// How many distinct locations back/forward retains, the reference's
/// EDITOR_HISTORY cap (recentLocations keeps the same list).
const HISTORY_CAP: usize = 100;

/// The jump history: a cursor over a ring of distinct locations.
/// Consecutive jumps inside the same file collapse when the line moves by
/// less than JUMP_THRESHOLD lines (recentLocations' "same area" dedupe),
/// a rewind followed by a fresh jump truncates the forward tail, IDE
/// back/forward semantics.
const JUMP_THRESHOLD: u32 = 5;

#[derive(Debug, Default)]
pub struct NavHistory {
    entries: VecDeque<CaretLocation>,
    cursor: usize,
}

impl NavHistory {
    /// Records a caret jump (an explicit goto: declaration, SE accept,
    /// line goto). Same-location repeats are no-ops.
    pub fn record(&mut self, location: CaretLocation) {
        if self.entries.get(self.cursor) == Some(&location) {
            return;
        }
        // Same file, nearby line: amend in place instead of growing the ring.
        if let Some(last) = self.entries.get(self.cursor)
            && last.path == location.path
            && last.line.abs_diff(location.line) <= JUMP_THRESHOLD
        {
            self.entries[self.cursor] = location;
            return;
        }
        self.entries.truncate(self.cursor + 1);
        self.entries.push_back(location);
        if self.entries.len() > HISTORY_CAP {
            self.entries.pop_front();
        }
        self.cursor = self.entries.len().saturating_sub(1);
    }

    /// The location navigate.back rewinds to, or None at the ring's start.
    pub fn back(&mut self) -> Option<CaretLocation> {
        if self.cursor == 0 {
            return None;
        }
        self.cursor -= 1;
        self.entries.get(self.cursor).cloned()
    }

    /// The location navigate.forward advances to, or None at the ring's end.
    pub fn forward(&mut self) -> Option<CaretLocation> {
        if self.cursor + 1 >= self.entries.len() {
            return None;
        }
        self.cursor += 1;
        self.entries.get(self.cursor).cloned()
    }

    /// Recent locations, most recent first, for the recentLocations popup.
    pub fn recent_locations(&self) -> Vec<CaretLocation> {
        self.entries.iter().rev().cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn loc(path: &str, line: u32) -> CaretLocation {
        CaretLocation { path: PathBuf::from(path), line, col: 0 }
    }

    #[test]
    fn back_forward_walk_the_ring() {
        let mut history = NavHistory::default();
        history.record(loc("a.rs", 1));
        history.record(loc("b.rs", 2));
        history.record(loc("c.rs", 3));
        assert_eq!(history.back(), Some(loc("b.rs", 2)));
        assert_eq!(history.back(), Some(loc("a.rs", 1)));
        assert_eq!(history.back(), None, "start of the ring");
        assert_eq!(history.forward(), Some(loc("b.rs", 2)));
        assert_eq!(history.forward(), Some(loc("c.rs", 3)));
        assert_eq!(history.forward(), None, "end of the ring");
    }

    #[test]
    fn fresh_jump_after_back_truncates_forward_tail() {
        let mut history = NavHistory::default();
        history.record(loc("a.rs", 1));
        history.record(loc("b.rs", 2));
        history.record(loc("c.rs", 3));
        history.back();
        history.back();
        history.record(loc("d.rs", 4));
        assert_eq!(history.forward(), None, "the forward tail is gone");
        assert_eq!(history.len(), 2);
        assert_eq!(history.back(), Some(loc("a.rs", 1)));
    }

    #[test]
    fn nearby_lines_amend_instead_of_grow() {
        let mut history = NavHistory::default();
        history.record(loc("a.rs", 10));
        history.record(loc("a.rs", 12));
        history.record(loc("a.rs", 14));
        assert_eq!(history.len(), 1, "all within JUMP_THRESHOLD of each other");
        history.record(loc("a.rs", 40));
        assert_eq!(history.len(), 2);
    }

    #[test]
    fn repeated_location_is_a_noop() {
        let mut history = NavHistory::default();
        history.record(loc("a.rs", 1));
        history.record(loc("a.rs", 1));
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn recent_locations_most_recent_first() {
        let mut history = NavHistory::default();
        history.record(loc("a.rs", 1));
        history.record(loc("b.rs", 2));
        history.record(loc("c.rs", 3));
        let recent = history.recent_locations();
        assert_eq!(recent.len(), 3);
        assert_eq!(recent[0].path, PathBuf::from("c.rs"));
        assert_eq!(recent[2].path, PathBuf::from("a.rs"));
    }

    #[test]
    fn cap_drops_the_oldest() {
        let mut history = NavHistory::default();
        for i in 0..(HISTORY_CAP + 20) {
            history.record(loc("a.rs", i as u32 * 10));
        }
        assert_eq!(history.len(), HISTORY_CAP);
    }
}
