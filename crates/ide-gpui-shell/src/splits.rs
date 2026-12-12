//! The editor area's tab-group layout tree, the port of the reference's
//! LayoutNode/TabsState geometry (model/tabs.ts:15-43): groups (the TS
//! "panes") inside row/column splits, one active group tracking focus.
//! The paint layer is the shell's resizable split rendering over
//! gpui_base::dock's machinery; the tab lists stay per-group in the shell's
//! TabsList world, this module owns only the shape (terminal store.ts:23-27
//! GroupSplit is the precedent shape in the reference).

use std::sync::atomic::{AtomicU64, Ordering};

/// A split's direction, TS LayoutNode dir "row" | "column" (model/tabs.ts:31).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SplitDir {
    Row,
    Column,
}

/// A splitter management edge (actions.ts:2046-2226): the focus family's
/// first/last/top/bottom plus moveSplitter's four sides.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SplitEdge {
    First,
    Last,
    Left,
    Right,
    Up,
    Down,
}

/// One editor tab group. Monotonic so ids survive edits.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct GroupId(u64);

impl GroupId {
    pub fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub fn as_u64(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for GroupId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "group{}", self.0)
    }
}

static NEXT_GROUP: AtomicU64 = AtomicU64::new(1);

pub fn next_group_id() -> GroupId {
    GroupId::new(NEXT_GROUP.fetch_add(1, Ordering::Relaxed))
}

/// A layout node: one group, or a split of children (model/tabs.ts:30-32).
#[derive(Clone, PartialEq, Debug)]
pub enum GroupLayoutNode {
    Group { id: GroupId },
    Split { dir: SplitDir, children: Vec<GroupLayoutNode> },
}

/// The layout plus the active group (TabsState minus the per-pane tab
/// lists, model/tabs.ts:41-47). Pure data, unit-testable without an App.
/// The maximized-in-split flag is the reference's per-pane size state
/// (splitSizes.ts:52-57): one group grows to take the space, a second
/// press restores the equal shares.
#[derive(Clone, Debug)]
pub struct GroupLayout {
    layout: GroupLayoutNode,
    active: GroupId,
    maximized: Option<GroupId>,
}

impl GroupLayout {
    /// One group, active (initialTabsState's single-pane layout).
    pub fn single() -> Self {
        let id = next_group_id();
        Self { layout: GroupLayoutNode::Group { id }, active: id, maximized: None }
    }

    pub fn layout(&self) -> &GroupLayoutNode {
        &self.layout
    }

    pub fn active(&self) -> GroupId {
        self.active
    }

    pub fn contains(&self, group: GroupId) -> bool {
        self.group_ids().contains(&group)
    }

    /// Every group in pre-order (paneIds, controller.ts:1238).
    pub fn group_ids(&self) -> Vec<GroupId> {
        let mut ids = Vec::new();
        walk_groups(&self.layout, &mut ids);
        ids
    }

    /// More than one group: the editorSplit context (controller.ts:1238,
    /// paneIds(s).length > 1).
    pub fn is_split(&self) -> bool {
        self.group_ids().len() > 1
    }

    pub fn set_active(&mut self, group: GroupId) -> bool {
        if !self.contains(group) {
            return false;
        }
        self.active = group;
        true
    }

    /// Wraps `at` in a new split with a fresh group as second child, the
    /// new group active (splitPane, model/tabs.ts:469-480). Same-dir splits
    /// flatten so no nested split repeats a direction.
    pub fn split(&mut self, at: GroupId, dir: SplitDir) -> GroupId {
        let id = next_group_id();
        let layout = std::mem::replace(&mut self.layout, GroupLayoutNode::Group { id: at });
        self.layout = map_layout(layout, &mut |node| match node {
            GroupLayoutNode::Group { id: found } if found == at => Some(GroupLayoutNode::Split {
                dir,
                children: vec![GroupLayoutNode::Group { id: at }, GroupLayoutNode::Group { id }],
            }),
            other => Some(other),
        })
        .unwrap_or(GroupLayoutNode::Group { id });
        self.active = id;
        id
    }

    /// Removes `group` and any split left with one child (removePane's
    /// mapLayout filter, model/tabs.ts:483-496). Returns the group that
    /// takes focus: the previous in pre-order, else the next; None (and no
    /// change) when the layout holds one group (removePane's length guard).
    pub fn remove_group(&mut self, group: GroupId) -> Option<GroupId> {
        let order = self.group_ids();
        if order.len() <= 1 {
            return None;
        }
        let layout = std::mem::replace(&mut self.layout, GroupLayoutNode::Group { id: group });
        self.layout = map_layout(layout, &mut |node| match node {
            GroupLayoutNode::Group { id } if id == group => None,
            other => Some(other),
        })
        .unwrap_or(GroupLayoutNode::Group { id: group });
        // removePane's activePane fallback: order[i - 1] ?? order[i + 1].
        let ix = order.iter().position(|id| *id == group)?;
        let focus =
            order.get(ix.checked_sub(1).unwrap_or(usize::MAX)).copied().or_else(|| order.get(ix + 1).copied())?;
        self.active = focus;
        // A removed maximized group has nothing to hold (splitSizes clears
        // with the pane).
        if self.maximized == Some(group) {
            self.maximized = None;
        }
        Some(focus)
    }

    /// Unsplit: collapse to just `keep`, active (unsplitAll, tabs.ts:527-535).
    /// The maximized flag goes too (no split = nothing to maximize).
    pub fn unsplit_all(&mut self, keep: GroupId) {
        if !self.contains(keep) {
            return;
        }
        self.layout = GroupLayoutNode::Group { id: keep };
        self.active = keep;
        self.maximized = None;
    }

    /// The maximized group, when one is (splitSizes.ts:52-57's maximized
    /// state; the siblings pin at their minimum while it holds).
    pub fn maximized(&self) -> Option<GroupId> {
        self.maximized.filter(|id| self.contains(*id))
    }

    /// editor.maximizeInSplit (actions.ts:2081, toggleMaximizedInSplit
    /// splitSizes.ts:52-57): the active group grows over every split around
    /// it, or, when it already is maximized, the state clears and the layout
    /// shares space equally again. No split: nothing to do.
    pub fn toggle_maximize(&mut self, group: GroupId) -> bool {
        if !self.contains(group) || !self.is_split() {
            return false;
        }
        if self.maximized == Some(group) {
            self.maximized = None;
        } else {
            self.maximized = Some(group);
        }
        true
    }

    /// Flips the innermost split directly holding `group` between row and
    /// column, re-flattening children that now run the split's way
    /// (changeSplitOrientation, tabs.ts:498-512).
    pub fn change_orientation(&mut self, group: GroupId) -> bool {
        let before = self.layout.clone();
        self.layout = map_layout(self.layout.clone(), &mut |node| match node {
            GroupLayoutNode::Split { dir, children }
                if children.iter().any(|c| matches!(c, GroupLayoutNode::Group { id } if *id == group)) =>
            {
                let new_dir = match dir {
                    SplitDir::Row => SplitDir::Column,
                    SplitDir::Column => SplitDir::Row,
                };
                let children = children
                    .into_iter()
                    .flat_map(|c| match c {
                        GroupLayoutNode::Split { dir, children } if dir == new_dir => children,
                        other => vec![other],
                    })
                    .collect();
                Some(GroupLayoutNode::Split { dir: new_dir, children })
            }
            other => Some(other),
        })
        .unwrap_or(before.clone());
        self.layout != before
    }

    /// The group after `group` in pre-order, else the one before
    /// (neighbourPane, tabs.ts:538-542).
    pub fn neighbour(&self, group: GroupId) -> Option<GroupId> {
        let order = self.group_ids();
        let ix = order.iter().position(|id| *id == group)?;
        order.get(ix + 1).copied().or_else(|| order.get(ix.checked_sub(1)?).copied())
    }

    /// focusSplitter(1)/(-1) (controller.ts:1844): the group after/before
    /// `from` in pre-order.
    pub fn next_splitter(&self, from: GroupId) -> Option<GroupId> {
        let order = self.group_ids();
        let ix = order.iter().position(|id| *id == from)?;
        order.get(ix + 1).copied()
    }

    pub fn prev_splitter(&self, from: GroupId) -> Option<GroupId> {
        let order = self.group_ids();
        let ix = order.iter().position(|id| *id == from)?;
        order.get(ix.checked_sub(1)?).copied()
    }

    /// The innermost split holding `group`, if any.
    pub fn orientation(&self, group: GroupId) -> Option<SplitDir> {
        orientation_of(&self.layout, group)
    }

    /// focusEdgeSplitter / focusAdjacentSplitter (actions.ts:2046-2107):
    /// first/last are the pane order's edges; left/right/up/down pick the
    /// nearest group on that side. The pane order carries no rectangles,
    /// so the split geometry stands in: a Row split's earlier children sit
    /// left, a Column's sit above.
    pub fn focus_edge(&self, from: GroupId, edge: SplitEdge) -> Option<GroupId> {
        let order = self.group_ids();
        match edge {
            SplitEdge::First => order.first().copied(),
            SplitEdge::Last => order.last().copied(),
            SplitEdge::Left => self.neighbour_along(from, SplitDir::Row, false),
            SplitEdge::Right => self.neighbour_along(from, SplitDir::Row, true),
            SplitEdge::Up => self.neighbour_along(from, SplitDir::Column, false),
            SplitEdge::Down => self.neighbour_along(from, SplitDir::Column, true),
        }
    }

    /// The nearest sibling group in a split running `dir`, back or
    /// forward: the innermost `dir` split enclosing `from`, else the
    /// nearest ancestor one, and its previous/next child holding a group.
    /// None when no `dir` split surrounds `from` (nothing lies there).
    fn neighbour_along(&self, from: GroupId, dir: SplitDir, forward: bool) -> Option<GroupId> {
        let mut path: Vec<&GroupLayoutNode> = Vec::new();
        let mut node = &self.layout;
        loop {
            path.push(node);
            node = match node {
                GroupLayoutNode::Group { .. } => break,
                GroupLayoutNode::Split { children, .. } => {
                    match children.iter().find(|child| contains_group(child, from)) {
                        Some(child) => child,
                        None => break,
                    }
                }
            };
        }
        path.iter()
            .rev()
            .filter_map(|n| match n {
                GroupLayoutNode::Split { dir: d, children } if *d == dir => {
                    let ix = children.iter().position(|c| contains_group(c, from))?;
                    if forward {
                        children[ix + 1..].iter().find_map(first_group)
                    } else {
                        children[..ix].iter().rev().find_map(first_group)
                    }
                }
                _ => None,
            })
            .next()
    }

    /// swapSplitter (actions.ts:2166, swapSplit): `group` and its nearest
    /// group sibling trade places in the layout tree. Same-dir flattening
    /// guarantees one map pass sees both, so a second pass is not needed.
    pub fn swap_nearest(&mut self, group: GroupId) -> bool {
        let dir = match self.orientation(group) {
            Some(dir) => dir,
            None => return false,
        };
        let partner = self.neighbour_along(group, dir, true).or_else(|| self.neighbour_along(group, dir, false));
        let Some(partner) = partner else { return false };
        let before = self.layout.clone();
        match map_layout(self.layout.clone(), &mut |node| match node {
            GroupLayoutNode::Split { dir, children } => {
                let a = children.iter().position(|c| contains_group(c, group));
                let b = children.iter().position(|c| contains_group(c, partner));
                let mut children = children;
                if let (Some(a), Some(b)) = (a, b) {
                    children.swap(a, b);
                }
                Some(GroupLayoutNode::Split { dir, children })
            }
            other => Some(other),
        }) {
            Some(swapped) => self.layout = swapped,
            None => self.layout = before.clone(),
        }
        self.layout != before
    }

    /// rotateSplitsForward/Backward (actions.ts:2176-2186, rotateSplit):
    /// every group directly in the innermost split around `group` shifts
    /// forward (last child first) or backward (first child last); the
    /// tree's shape never changes, so a second pass is not needed.
    pub fn rotate(&mut self, group: GroupId, forward: bool) -> bool {
        if self.orientation(group).is_none() {
            return false;
        }
        let before = self.layout.clone();
        match map_layout(self.layout.clone(), &mut |node| match node {
            // Only the split holding `group` directly: an ancestor running
            // the same direction must not shift with it.
            GroupLayoutNode::Split { dir, children }
                if children.iter().any(|c| matches!(c, GroupLayoutNode::Group { id } if *id == group)) =>
            {
                let direct = children.iter().filter(|c| matches!(c, GroupLayoutNode::Group { .. })).count();
                let mut children = children;
                if direct >= 2 {
                    if forward {
                        let last = children.pop().expect("len checked above");
                        children.insert(0, last);
                    } else {
                        let first = children.remove(0);
                        children.push(first);
                    }
                }
                Some(GroupLayoutNode::Split { dir, children })
            }
            other => Some(other),
        }) {
            Some(rotated) => self.layout = rotated,
            None => self.layout = before.clone(),
        }
        self.layout != before
    }

    /// moveSplitter* (actions.ts:2196-2226, movePaneToEdge): `group` moves
    /// to the far edge of the whole layout inside a fresh outer split
    /// running the edge's direction, and takes focus.
    pub fn move_to_edge(&mut self, group: GroupId, edge: SplitEdge) -> Option<GroupId> {
        if !self.contains(group) || self.group_ids().len() <= 1 {
            return self.contains(group).then_some(group);
        }
        let (dir, head) = match edge {
            SplitEdge::Left => (SplitDir::Row, true),
            SplitEdge::Right => (SplitDir::Row, false),
            SplitEdge::Up => (SplitDir::Column, true),
            SplitEdge::Down => (SplitDir::Column, false),
            SplitEdge::First | SplitEdge::Last => return None,
        };
        let before = self.layout.clone();
        let rest = map_layout(self.layout.clone(), &mut |node| match node {
            GroupLayoutNode::Group { id } if id == group => None,
            other => Some(other),
        });
        let moved = GroupLayoutNode::Group { id: group };
        let rest = match rest {
            Some(rest) => rest,
            None => {
                self.layout = before;
                return Some(group);
            }
        };
        self.layout = match head {
            true => GroupLayoutNode::Split { dir, children: vec![moved, rest] },
            false => GroupLayoutNode::Split { dir, children: vec![rest, moved] },
        };
        self.active = group;
        Some(group)
    }
}

fn walk_groups(node: &GroupLayoutNode, ids: &mut Vec<GroupId>) {
    match node {
        GroupLayoutNode::Group { id } => ids.push(*id),
        GroupLayoutNode::Split { children, .. } => {
            for child in children {
                walk_groups(child, ids);
            }
        }
    }
}

fn contains_group(node: &GroupLayoutNode, group: GroupId) -> bool {
    let mut ids = Vec::new();
    walk_groups(node, &mut ids);
    ids.contains(&group)
}

fn first_group(node: &GroupLayoutNode) -> Option<GroupId> {
    match node {
        GroupLayoutNode::Group { id } => Some(*id),
        GroupLayoutNode::Split { children, .. } => children.iter().find_map(first_group),
    }
}

fn orientation_of(node: &GroupLayoutNode, group: GroupId) -> Option<SplitDir> {
    match node {
        GroupLayoutNode::Group { .. } => None,
        GroupLayoutNode::Split { dir, children } => {
            for child in children {
                if matches!(child, GroupLayoutNode::Group { id } if *id == group) {
                    return Some(*dir);
                }
            }
            children.iter().find_map(|child| orientation_of(child, group))
        }
    }
}

/// mapLayout (tabs.ts:455-465): recurse into the children first, drop the
/// None-mapped, splice single-child splits, flatten same-dir splits, then
/// apply f once to the rebuilt node. Post-order, like the reference: f
/// never sees the nodes it just created, so no recursion loop.
fn map_layout(
    node: GroupLayoutNode,
    f: &mut impl FnMut(GroupLayoutNode) -> Option<GroupLayoutNode>,
) -> Option<GroupLayoutNode> {
    match node {
        GroupLayoutNode::Group { .. } => f(node),
        GroupLayoutNode::Split { dir, children } => {
            let children: Vec<GroupLayoutNode> =
                children.into_iter().filter_map(|child| map_layout(child, f)).collect();
            match children.len() {
                0 => None,
                // A one-child split is gone; its child was already mapped.
                1 => children.into_iter().next(),
                _ => {
                    let flat = children
                        .into_iter()
                        .flat_map(|c| match c {
                            GroupLayoutNode::Split { dir: cdir, children } if cdir == dir => children,
                            other => vec![other],
                        })
                        .collect();
                    f(GroupLayoutNode::Split { dir, children: flat })
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout_with(n: usize) -> GroupLayout {
        let mut layout = GroupLayout::single();
        for _ in 1..n {
            let active = layout.active();
            layout.split(active, SplitDir::Row);
        }
        layout
    }

    fn groups_directly_in_split(node: &GroupLayoutNode, dir: SplitDir) -> bool {
        match node {
            GroupLayoutNode::Split { dir: d, children } if *d == dir => {
                children.iter().all(|c| matches!(c, GroupLayoutNode::Group { .. }))
            }
            _ => false,
        }
    }

    #[test]
    fn split_creates_sibling_and_activates() {
        let mut layout = GroupLayout::single();
        let first = layout.active();
        let second = layout.split(first, SplitDir::Column);
        assert_eq!(layout.active(), second);
        assert_eq!(layout.group_ids(), vec![first, second]);
        assert!(layout.is_split());
    }

    #[test]
    fn split_same_dir_flattens() {
        let mut layout = GroupLayout::single();
        let first = layout.active();
        let second = layout.split(first, SplitDir::Row);
        let third = layout.split(second, SplitDir::Row);
        assert_eq!(layout.group_ids(), vec![first, second, third]);
        // One flat row, no nested split repeating the direction.
        assert!(groups_directly_in_split(layout.layout(), SplitDir::Row));
    }

    #[test]
    fn split_different_dir_nests() {
        let mut layout = GroupLayout::single();
        let first = layout.active();
        let second = layout.split(first, SplitDir::Row);
        layout.split(second, SplitDir::Column);
        assert_eq!(layout.group_ids().len(), 3);
        assert!(layout.orientation(second) == Some(SplitDir::Column));
        assert!(layout.orientation(first) == Some(SplitDir::Row));
    }

    #[test]
    fn remove_group_collapses_one_child_split() {
        let mut layout = layout_with(3);
        let order = layout.group_ids();
        let focus = layout.remove_group(order[0]);
        assert_eq!(focus, Some(order[1]));
        assert_eq!(layout.group_ids(), vec![order[1], order[2]]);
        assert!(matches!(layout.layout(), GroupLayoutNode::Split { .. }));
        layout.remove_group(order[2]);
        assert!(matches!(layout.layout(), GroupLayoutNode::Group { .. }));
        assert_eq!(layout.group_ids().len(), 1);
    }

    #[test]
    fn remove_group_active_falls_back_to_previous() {
        let mut layout = layout_with(3);
        let order = layout.group_ids();
        let focus = layout.remove_group(order[2]);
        // Previous in pre-order (removePane's order[i - 1] ?? order[i + 1]).
        assert_eq!(focus, Some(order[1]));
        assert_eq!(layout.active(), order[1]);
        // Removing the first picks the next one.
        let mut layout = layout_with(3);
        let order = layout.group_ids();
        assert_eq!(layout.remove_group(order[0]), Some(order[1]));
    }

    #[test]
    fn remove_last_group_is_noop() {
        let mut layout = GroupLayout::single();
        let only = layout.active();
        assert_eq!(layout.remove_group(only), None);
        assert_eq!(layout.group_ids(), vec![only]);
    }

    #[test]
    fn change_orientation_flips_and_flattens() {
        let mut layout = GroupLayout::single();
        let first = layout.active();
        let second = layout.split(first, SplitDir::Row);
        let third = layout.split(second, SplitDir::Row);
        // Flip the split directly holding `second`: the row holding
        // first/second becomes a column, then `third` flattens in.
        assert!(layout.change_orientation(second));
        assert_eq!(layout.group_ids(), vec![first, second, third]);
        assert_eq!(layout.orientation(second), Some(SplitDir::Column));
        // Flipping again restores the row.
        assert!(layout.change_orientation(second));
        assert_eq!(layout.orientation(second), Some(SplitDir::Row));
    }

    #[test]
    fn unsplit_all_keeps_one() {
        let mut layout = layout_with(4);
        let order = layout.group_ids();
        layout.unsplit_all(order[1]);
        assert_eq!(layout.group_ids(), vec![order[1]]);
        assert_eq!(layout.active(), order[1]);
        assert!(!layout.is_split());
    }

    #[test]
    fn neighbour_wraps_to_previous() {
        let layout = layout_with(3);
        let order = layout.group_ids();
        assert_eq!(layout.neighbour(order[0]), Some(order[1]));
        assert_eq!(layout.neighbour(order[2]), Some(order[1]));
        assert_eq!(layout.neighbour(order[1]), Some(order[2]));
        assert_eq!(layout.neighbour(GroupId::new(999)), None);
    }

    #[test]
    fn splitter_navigation() {
        let layout = layout_with(3);
        let order = layout.group_ids();
        assert_eq!(layout.next_splitter(order[0]), Some(order[1]));
        assert_eq!(layout.next_splitter(order[2]), None);
        assert_eq!(layout.prev_splitter(order[0]), None);
        assert_eq!(layout.prev_splitter(order[2]), Some(order[1]));
    }

    #[test]
    fn splitter_navigation_nested_tree() {
        // A row of [first, column(second, third)]: pre-order navigation
        // crosses the nested split like focusSplitter's traversal
        // (controller.ts:1844's pane order).
        let mut layout = GroupLayout::single();
        let first = layout.active();
        let second = layout.split(first, SplitDir::Row);
        let third = layout.split(second, SplitDir::Column);
        let order = layout.group_ids();
        assert_eq!(order, vec![first, second, third]);
        assert_eq!(layout.next_splitter(first), Some(second));
        assert_eq!(layout.next_splitter(second), Some(third));
        assert_eq!(layout.next_splitter(third), None);
        assert_eq!(layout.prev_splitter(third), Some(second));
        assert_eq!(layout.prev_splitter(first), None);
    }

    #[test]
    fn publication_flip_follows_is_split() {
        // editorSplit (controller.ts:1238) reads paneIds > 1: the same
        // GroupLayout state the shell publishes from.
        let mut layout = GroupLayout::single();
        assert!(!layout.is_split());
        let active = layout.active();
        layout.split(active, SplitDir::Row);
        assert!(layout.is_split());
        layout.unsplit_all(layout.active());
        assert!(!layout.is_split());
    }

    #[test]
    fn set_active_and_contains() {
        let mut layout = layout_with(2);
        let order = layout.group_ids();
        assert!(layout.set_active(order[0]));
        assert_eq!(layout.active(), order[0]);
        assert!(!layout.set_active(GroupId::new(999)));
        assert!(layout.contains(order[1]));
        assert!(!layout.contains(GroupId::new(999)));
    }

    #[test]
    fn ids_are_monotonic() {
        let a = GroupId::new(next_group_id().as_u64());
        let b = GroupId::new(next_group_id().as_u64());
        assert!(b.as_u64() > a.as_u64());
        assert_eq!(a.to_string(), format!("group{}", a.as_u64()));
    }

    #[test]
    fn maximize_toggles_per_group_and_restores() {
        // toggleMaximizedInSplit (splitSizes.ts:52-57): the active group
        // maximizes, a second press clears it; the siblings keep their tabs
        // and the layout tree never changes (size-only state).
        let mut layout = layout_with(3);
        let order = layout.group_ids();
        assert_eq!(layout.maximized(), None);
        assert!(layout.toggle_maximize(order[1]));
        assert_eq!(layout.maximized(), Some(order[1]));
        assert_eq!(layout.group_ids(), order, "sizes only, the tree is untouched");
        // A different group switches the flag.
        assert!(layout.toggle_maximize(order[2]));
        assert_eq!(layout.maximized(), Some(order[2]));
        assert!(layout.toggle_maximize(order[2]));
        assert_eq!(layout.maximized(), None, "second press restores");
    }

    #[test]
    fn maximize_without_a_split_is_a_no_op() {
        let mut layout = GroupLayout::single();
        let only = layout.active();
        assert!(!layout.toggle_maximize(only));
        assert_eq!(layout.maximized(), None);
        let mut layout = layout_with(2);
        assert!(!layout.toggle_maximize(GroupId::new(999)), "unknown group rejected");
    }

    #[test]
    fn focus_edge_first_last_follow_the_pane_order() {
        // focusEdgeSplitter (actions.ts:2104-2107): first/last are the
        // pane order's edges.
        let layout = layout_with(3);
        let order = layout.group_ids();
        assert_eq!(layout.focus_edge(order[1], SplitEdge::First), Some(order[0]));
        assert_eq!(layout.focus_edge(order[0], SplitEdge::Last), Some(order[2]));
        // The edges do not depend on the caller (focusEdgeSplitter reads
        // the pane order alone).
        assert_eq!(layout.focus_edge(GroupId::new(999), SplitEdge::First), Some(order[0]));
    }

    #[test]
    fn focus_edge_left_right_row_split() {
        // focusAdjacentSplitter (actions.ts:2049-2101): a row's earlier
        // children sit left, later ones right.
        let layout = layout_with(3);
        let order = layout.group_ids();
        assert_eq!(layout.focus_edge(order[0], SplitEdge::Right), Some(order[1]));
        assert_eq!(layout.focus_edge(order[2], SplitEdge::Left), Some(order[1]));
        assert_eq!(layout.focus_edge(order[0], SplitEdge::Left), None);
        assert_eq!(layout.focus_edge(order[2], SplitEdge::Right), None);
        // A row holds nothing above or below.
        assert_eq!(layout.focus_edge(order[0], SplitEdge::Down), None);
    }

    #[test]
    fn focus_edge_crosses_a_nested_column() {
        // A row of [first, column(second, third)]: from inside the column
        // the row's neighbour lies left; from the row the column's first
        // group lies right.
        let mut layout = GroupLayout::single();
        let first = layout.active();
        let second = layout.split(first, SplitDir::Row);
        let third = layout.split(second, SplitDir::Column);
        assert_eq!(layout.focus_edge(third, SplitEdge::Left), Some(first));
        assert_eq!(layout.focus_edge(first, SplitEdge::Right), Some(second));
        assert_eq!(layout.focus_edge(third, SplitEdge::Up), Some(second));
        assert_eq!(layout.focus_edge(second, SplitEdge::Down), Some(third));
    }

    #[test]
    fn swap_nearest_trades_sibling_positions() {
        // swapSplit (actions.ts:2166): the active group and its nearest
        // sibling trade places, the tree shape holds.
        let mut layout = layout_with(3);
        let order = layout.group_ids();
        assert!(layout.swap_nearest(order[1]));
        assert_eq!(layout.group_ids(), vec![order[0], order[2], order[1]]);
        assert!(layout.swap_nearest(order[1]));
        assert_eq!(layout.group_ids(), order);
        let mut layout = GroupLayout::single();
        assert!(!layout.swap_nearest(layout.active()), "no sibling, no swap");
    }

    #[test]
    fn rotate_shifts_only_the_innermost_split() {
        // rotateSplit (actions.ts:2176-2186): forward sends the last child
        // first, backward the reverse; an ancestor running the same
        // direction keeps its order.
        let mut layout = GroupLayout::single();
        let first = layout.active();
        let second = layout.split(first, SplitDir::Row);
        let third = layout.split(second, SplitDir::Row);
        assert!(layout.rotate(second, true));
        assert_eq!(layout.group_ids(), vec![third, first, second]);
        assert!(layout.rotate(second, false));
        assert_eq!(layout.group_ids(), vec![first, second, third]);
        // A nested column under a row: rotating inside the column leaves
        // the row untouched.
        let mut layout = GroupLayout::single();
        let first = layout.active();
        let second = layout.split(first, SplitDir::Row);
        let third = layout.split(second, SplitDir::Column);
        assert!(layout.rotate(third, true));
        assert_eq!(layout.group_ids(), vec![first, third, second]);
        let mut single = GroupLayout::single();
        assert!(!single.rotate(single.active(), true), "no split, no rotate");
    }

    #[test]
    fn move_to_edge_wraps_the_layout_in_a_fresh_split() {
        // movePaneToEdge (actions.ts:2196-2226): the group lands at the far
        // edge of the whole layout and takes focus.
        let mut layout = layout_with(3);
        let order = layout.group_ids();
        assert_eq!(layout.move_to_edge(order[1], SplitEdge::Left), Some(order[1]));
        assert_eq!(layout.group_ids(), vec![order[1], order[0], order[2]]);
        assert_eq!(layout.active(), order[1]);
        assert_eq!(layout.orientation(order[1]), Some(SplitDir::Row));
        assert_eq!(layout.move_to_edge(order[1], SplitEdge::Down), Some(order[1]));
        // Down lands at the layout's bottom edge: the rest keeps its row.
        assert_eq!(layout.group_ids(), vec![order[0], order[2], order[1]]);
        assert_eq!(layout.orientation(order[1]), Some(SplitDir::Column));
        // One group: nothing to move, the group keeps focus.
        let mut single = GroupLayout::single();
        assert_eq!(single.move_to_edge(single.active(), SplitEdge::Left), Some(single.active()));
    }

    #[test]
    fn unsplit_and_remove_clear_the_maximized_flag() {
        let mut layout = layout_with(3);
        let order = layout.group_ids();
        assert!(layout.toggle_maximize(order[1]));
        layout.unsplit_all(order[1]);
        assert_eq!(layout.maximized(), None, "no split = nothing to maximize");

        let mut layout = layout_with(3);
        let order = layout.group_ids();
        assert!(layout.toggle_maximize(order[0]));
        layout.remove_group(order[0]);
        assert_eq!(layout.maximized(), None, "the removed group's flag goes with it");
    }
}
