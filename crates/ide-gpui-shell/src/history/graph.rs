//! The log's commit graph column, GitLog's graph.ts ported: lane layout
//! over the host's `graph_parents`/`graph_dashed` (children before
//! parents), painted as a leading cell per row. Pure model pieces here for
//! unit tests; the painting lives in `graph_paint.rs`.

/// One half-row segment, GraphCell's `path` input. `from`/`to` are lane
/// slots; `from_x`/`to_x` are drawn slot positions when a straightened
/// kink moves them (straightenLaneChanges).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphSegment {
    pub from: usize,
    pub to: usize,
    /// Color index (laneColor cycles the token family).
    pub color: usize,
    pub dashed: bool,
    pub from_x: Option<f32>,
    pub to_x: Option<f32>,
}

/// One row's painted graph, GraphRow. `up` are the lines entering from
/// the previous row, `down` the lines leaving towards the next row.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphRow {
    pub lane: usize,
    pub color: usize,
    pub up: Vec<GraphSegment>,
    pub down: Vec<GraphSegment>,
    /// Lane slots this row spans (the cell's width).
    pub width: usize,
}

/// A lane open at the bottom of the last laid-out row, GraphState.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Lane {
    id: String,
    color: usize,
    dashed: bool,
}

/// The layout state carried across pages (computeGraph's continuation).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphState {
    lanes: Vec<Option<Lane>>,
    next_color: usize,
}

/// One commit the layout runs over, the `Commit` slice the feed folds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphCommit {
    pub id: String,
    pub parents: Vec<String>,
    /// Per parent: the link skips commits (filtered/collapsed).
    pub dashed: Vec<bool>,
}

/// Commit → the graph model, graph.ts's GraphCommit (graph_parents never
/// stand in for revision parents). Pure, unit-testable.
pub fn graph_commit(commit: &ide_vcs::Commit) -> GraphCommit {
    let parents = commit.graph_parents.clone().unwrap_or_else(|| commit.parents.clone());
    let dashed = if commit.graph_dashed.len() == parents.len() {
        commit.graph_dashed.clone()
    } else {
        vec![false; parents.len()]
    };
    GraphCommit { id: commit.id.clone(), parents, dashed }
}

impl GraphState {
    /// The first free slot, one past the last when none vacated.
    fn first_free(&self) -> usize {
        self.lanes.iter().position(|l| l.is_none()).unwrap_or(self.lanes.len())
    }

    fn set(&mut self, slot: usize, lane: Lane) {
        if slot >= self.lanes.len() {
            self.lanes.resize(slot + 1, None);
        }
        self.lanes[slot] = Some(lane);
    }

    fn slots_of(&self, id: &str) -> Vec<usize> {
        self.lanes.iter().enumerate().filter_map(|(i, l)| l.as_ref().filter(|l| l.id == id).map(|_| i)).collect()
    }

    /// Drops vacated tail slots (LaneSlots.trim).
    fn trim(&mut self) {
        while matches!(self.lanes.last(), Some(None)) {
            self.lanes.pop();
        }
    }
}

/// Lays out `commits` (children before parents, the host's log order),
/// continuing from `state` so pages append (computeGraph). Pure, testable.
pub fn compute_graph(commits: &[GraphCommit], state: &mut GraphState) -> Vec<GraphRow> {
    let mut rows = Vec::new();
    for c in commits {
        // The commit keeps a lane a parent edge already leads to; else the
        // first free slot and the next color.
        let matching = state.slots_of(&c.id);
        let (lane, color) = match matching.first() {
            Some(slot) => (*slot, state.lanes[*slot].as_ref().map(|l| l.color).unwrap_or(state.next_color)),
            None => (state.first_free(), {
                let color = state.next_color;
                state.next_color += 1;
                color
            }),
        };
        let width_before = state.lanes.len();
        // Up half: every open lane at its slot; a lane converging into this
        // row's node moves to the node's slot.
        let mut up = Vec::new();
        for (i, l) in state.lanes.iter().enumerate() {
            let Some(l) = l else { continue };
            let to = if l.id == c.id { lane } else { i };
            up.push(GraphSegment { from: i, to, color: l.color, dashed: l.dashed, from_x: None, to_x: None });
        }
        for slot in matching.iter().chain(std::iter::once(&lane)) {
            if *slot < state.lanes.len() {
                state.lanes[*slot] = None;
            }
        }
        // Down half: surviving lanes continue straight; each parent opens
        // or joins a lane (first parent inherits the node's slot).
        let mut down: Vec<GraphSegment> = Vec::new();
        for (i, l) in state.lanes.iter().enumerate() {
            let Some(l) = l else { continue };
            down.push(GraphSegment { from: i, to: i, color: l.color, dashed: l.dashed, from_x: None, to_x: None });
        }
        for (k, parent) in c.parents.iter().enumerate() {
            let dashed = c.dashed.get(k).copied().unwrap_or(false);
            if k == 0 {
                down.push(GraphSegment { from: lane, to: lane, color, dashed, from_x: None, to_x: None });
                state.set(lane, Lane { id: parent.clone(), color, dashed });
                continue;
            }
            // A later parent already reached by another lane merges into it
            // (the kink segment), else opens a new slot.
            if let Some(existing) = state.slots_of(parent).first() {
                let existing_color = state.lanes[*existing].as_ref().map(|l| l.color).unwrap_or(color);
                down.push(GraphSegment {
                    from: lane,
                    to: *existing,
                    color: existing_color,
                    dashed,
                    from_x: None,
                    to_x: None,
                });
                continue;
            }
            let slot = state.first_free();
            let parent_color = state.next_color;
            state.next_color += 1;
            down.push(GraphSegment { from: lane, to: slot, color: parent_color, dashed, from_x: None, to_x: None });
            state.set(slot, Lane { id: parent.clone(), color: parent_color, dashed });
        }
        state.trim();
        let width_after = down.iter().map(|s| s.to + 1).max().unwrap_or(0);
        rows.push(GraphRow { lane, color, up, down, width: width_before.max(width_after).max(lane + 1) });
    }
    rows
}

/// The lane cell's width in px: LANE per slot (shared.ts LANE = 14).
pub const LANE: f32 = 14.0;
/// The node dot's radius (GraphCell's r = 3.8, head 5).
pub const NODE_R: f32 = 3.8;
pub const HEAD_R: f32 = 5.0;
/// Stroke widths (GraphCell: 1.4 plain, 2.8 highlighted; the plain port).
pub const STROKE: f32 = 1.4;
/// The dashed edge pattern, GraphCell's strokeDasharray "2 2".
pub const DASH: [f32; 2] = [2.0, 2.0];
/// The row height the reference graph cell paints at, shared.ts ROW = 26.
pub const ROW: f32 = 26.0;

/// A lane's x center, GraphCell's x(): LANE/2 + lane * LANE. Pure.
pub fn lane_x(lane: usize) -> f32 {
    LANE / 2.0 + lane as f32 * LANE
}

/// The lane color family, graph.ts LANE_COLORS mapped to palette tokens:
/// accent, vcs-added, vcs-modified, syn-annotation, syn-number,
/// syn-string, syn-type, danger. Pure.
pub fn lane_color(palette: &ide_gpui::platform::theme::Palette, index: usize) -> gpui_kit::Hsla {
    match index % 8 {
        0 => palette.accent,
        1 => palette.vcs_added,
        2 => palette.vcs_modified,
        3 => palette.syntax.annotation,
        4 => palette.syntax.number,
        5 => palette.syntax.string,
        6 => palette.syntax.type_,
        _ => palette.danger,
    }
}

/// The authors of a page's rows, deduplicated in row order; the Users
/// pane's list. Pure, unit-testable.
pub fn page_authors(rows: &[super::CommitRow]) -> Vec<String> {
    let mut authors = Vec::new();
    for row in rows {
        if !authors.contains(&row.author) {
            authors.push(row.author.clone());
        }
    }
    authors
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::CommitRow;

    fn gcommit(id: &str, parents: &[&str]) -> GraphCommit {
        GraphCommit {
            id: id.to_string(),
            parents: parents.iter().map(|p| p.to_string()).collect(),
            dashed: vec![false; parents.len()],
        }
    }

    #[test]
    fn linear_chain_stays_in_lane_zero() {
        // c2 -> c1 -> c0: one lane, the first parent inherits the slot.
        let commits = [gcommit("c2", &["c1"]), gcommit("c1", &["c0"]), gcommit("c0", &[])];
        let mut state = GraphState::default();
        let rows = compute_graph(&commits, &mut state);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.lane == 0), "a linear chain never opens a second lane");
        assert_eq!(rows[2].down, Vec::new(), "the root's row leaves no lanes open");
        assert!(state.lanes.is_empty(), "the layout closes every lane");
    }

    #[test]
    fn a_merge_opens_a_second_lane_and_kinks_into_it() {
        // c2 has parents c1 and c0; c1 also leads to c0, so c0's node takes
        // the lane the c2->c0 edge opened (both converge at c0).
        let commits = [gcommit("c2", &["c1", "c0"]), gcommit("c1", &["c0"]), gcommit("c0", &[])];
        let mut state = GraphState::default();
        let rows = compute_graph(&commits, &mut state);
        // The merge row: the second parent's kink segment starts at the
        // node's lane and opens slot 1.
        assert_eq!(rows[0].down.len(), 2, "first parent continues plus the second parent's kink");
        assert_eq!(rows[0].down[1].from, 0);
        assert_eq!(rows[0].down[1].to, 1, "the second parent opens slot 1");
        // c1's row: the c0 lane passes straight at slot 1 (segment order is
        // layout-internal, so assert the pass-through exists).
        assert_eq!(rows[1].down.len(), 2);
        assert!(
            rows[1].down.iter().any(|s| s.from == 1 && s.to == 1),
            "the slot-1 lane passes straight through c1's row"
        );
        // c0's row: the up half converges both lanes into its node.
        assert!(rows[2].up.iter().any(|s| s.from == 1 && s.to == 0), "the slot-1 lane kinks into c0's node");
        assert_eq!(rows[2].down.len(), 0);
    }

    #[test]
    fn a_dashed_edge_marks_its_segment() {
        let commits = [GraphCommit { id: "c2".into(), parents: vec!["c1".into()], dashed: vec![true] }];
        let mut state = GraphState::default();
        let rows = compute_graph(&commits, &mut state);
        assert!(rows[0].down[0].dashed, "graph_dashed threads into the segment");
    }

    #[test]
    fn lanes_reuse_vacated_slots() {
        // Two side branches: c2->c0 opens slot 1, c3->c0 reopens it after
        // c1's lane closed (LaneSlots.firstFree reuses vacated slots).
        let commits =
            [gcommit("c4", &["c2", "c3"]), gcommit("c2", &["c0"]), gcommit("c3", &["c0"]), gcommit("c0", &[])];
        let mut state = GraphState::default();
        let rows = compute_graph(&commits, &mut state);
        assert!(
            rows.iter().all(|r| r.width <= 3),
            "slot reuse keeps the row narrow: {:?}",
            rows.iter().map(|r| r.width).collect::<Vec<_>>()
        );
    }

    #[test]
    fn state_carries_open_lanes_to_the_next_page() {
        // Page 1 ends with c0's lane still open (c0 on the next page).
        let commits = [gcommit("c2", &["c1"]), gcommit("c1", &["c0"])];
        let mut state = GraphState::default();
        let first = compute_graph(&commits, &mut state);
        assert_eq!(first.len(), 2);
        assert_eq!(state.lanes.len(), 1, "c0's lane stays open for the next page");
        let second = compute_graph(&[gcommit("c0", &[])], &mut state);
        assert_eq!(second[0].up.len(), 1, "the open lane enters the next page's first row");
    }

    #[test]
    fn graph_commit_takes_graph_parents_and_dashed() {
        let mut commit = ide_vcs::Commit {
            id: "abc".into(),
            short_id: "abc".into(),
            parents: vec!["real-parent".into()],
            graph_parents: Some(vec!["graph-parent".into()]),
            graph_dashed: vec![true],
            history_path: None,
            log_position: None,
            log_total: None,
            log_merge_time_ms: None,
            graph_boundary_parents: Vec::new(),
            on_current_branch: None,
            author: String::new(),
            email: String::new(),
            committer: String::new(),
            committer_email: String::new(),
            time_ms: 0.0,
            summary: String::new(),
            message: String::new(),
            message_truncated: false,
            refs: Vec::new(),
            commit_time_ms: 0.0,
            dashed: Vec::new(),
        };
        assert_eq!(graph_commit(&commit).parents, vec!["graph-parent".to_string()]);
        assert!(graph_commit(&commit).dashed == vec![true]);
        // The host sometimes omits graph fields: the revision parents stand
        // in and dashes default to solid.
        commit.graph_parents = None;
        commit.graph_dashed = Vec::new();
        assert_eq!(graph_commit(&commit).parents, vec!["real-parent".to_string()]);
        assert!(graph_commit(&commit).dashed == vec![false]);
    }

    #[test]
    fn lane_x_follows_the_reference_painter() {
        assert_eq!(lane_x(0), 7.0);
        assert_eq!(lane_x(1), 21.0);
    }

    #[test]
    fn lane_colors_cycle_the_token_family() {
        let theme = crate::theme::IslandsTheme::new(crate::theme::ThemeMode::Light);
        let palette = theme.palette;
        assert_eq!(lane_color(&palette, 0), palette.accent);
        assert_eq!(lane_color(&palette, 1), palette.vcs_added);
        assert_eq!(lane_color(&palette, 2), palette.vcs_modified);
        assert_eq!(lane_color(&palette, 8), palette.accent, "the family cycles");
    }

    #[test]
    fn page_authors_dedupes_in_row_order() {
        let rows = vec![
            CommitRow {
                id: "a".into(),
                short_id: "a".into(),
                parents: Vec::new(),
                summary: String::new(),
                author: "Ada".into(),
                time_ms: 0.0,
                files: None,
            },
            CommitRow {
                id: "b".into(),
                short_id: "b".into(),
                parents: Vec::new(),
                summary: String::new(),
                author: "Grace".into(),
                time_ms: 0.0,
                files: None,
            },
            CommitRow {
                author: "Ada".into(),
                id: "c".into(),
                short_id: "c".into(),
                parents: Vec::new(),
                summary: String::new(),
                time_ms: 0.0,
                files: None,
            },
        ];
        assert_eq!(page_authors(&rows), vec!["Ada".to_string(), "Grace".to_string()]);
    }
}
