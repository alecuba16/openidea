//! The ER diagram model (Diagrams > Show Diagram): the selected tables,
//! their keys and indexes, linked by their foreign keys (erDiagram.ts),
//! plus the diagram geometry: table sizes, the automatic layout, link
//! routes and the saved layout (diagramLayout.ts), and the image-viewer
//! zoom the diagram rides (imageZoom.ts, ported locally: no other Rust
//! port of it exists yet).

use std::collections::HashMap;

use ide_db::{IndexInfo, TableDetails};

use serde::{Deserialize, Serialize};

/// erDiagram.ts:4 `DIAGRAM_KIND`.
pub const DIAGRAM_KIND: &str = "db-diagram";
/// erDiagram.ts:100: tables of a schema shown at most; the layout takes
/// too long for a diagram nobody can read beyond that.
pub const DIAGRAM_TABLE_LIMIT: usize = 50;

/// erDiagram.ts:7-11 `DiagramTable`.
#[derive(Clone, Debug, PartialEq)]
pub struct DiagramTable {
    /// Connection target.
    pub id: String,
    pub schema: String,
    pub name: String,
    pub details: TableDetails,
}

/// erDiagram.ts:13-16 `DiagramData`.
#[derive(Clone, Debug, PartialEq)]
pub struct DiagramData {
    pub title: String,
    pub tables: Vec<DiagramTable>,
}

/// erDiagram.ts:20 `tableKey`.
pub fn table_key(t: &DiagramTable) -> String {
    format!("{}\u{0}{}\u{0}{}", t.id, t.schema, t.name)
}

/// erDiagram.ts:23 `diagramKey`: the set of tables, whatever their order -
/// the tab's identity and the key of its saved layout.
pub fn diagram_key(tables: &[DiagramTable]) -> String {
    let mut keys: Vec<String> = tables.iter().map(table_key).collect();
    keys.sort();
    format!("[{}]", keys.join(","))
}

/// erDiagram.ts:104-109 `DiagramColumn`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagramColumn {
    pub name: String,
    pub type_: String,
    pub primary_key: bool,
    pub foreign_key: bool,
    /// Member of a unique key other than the primary key.
    pub unique: bool,
    /// Member of an index that isn't unique.
    pub indexed: bool,
    /// The indexes and unique keys the column belongs to, for its tooltip.
    pub indexes: Vec<String>,
}

/// erDiagram.ts:118-123 `DiagramNode`.
#[derive(Clone, Debug, PartialEq)]
pub struct DiagramNode {
    pub key: String,
    pub label: String,
    pub columns: Vec<DiagramColumn>,
}

/// erDiagram.ts:125-133 `DiagramEdge`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagramEdge {
    /// Index of the referencing table in `nodes`.
    pub from: usize,
    pub from_columns: Vec<String>,
    /// Index of the referenced table.
    pub to: usize,
    pub to_columns: Vec<String>,
    /// A referencing column is nullable: a row may reference nothing.
    pub optional: bool,
}

fn same_columns(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|c| b.contains(c))
}

/// erDiagram.ts:137-172 `diagramModel`: the diagram of `tables` - their
/// columns with key and index markers, and an edge per foreign key whose
/// referenced table is one of `tables`. Labels are qualified by schema when
/// the tables span several schemas or data sources.
pub fn diagram_model(tables: &[DiagramTable]) -> (Vec<DiagramNode>, Vec<DiagramEdge>) {
    let qualify =
        tables.iter().map(|t| format!("{}\u{0}{}", t.id, t.schema)).collect::<std::collections::HashSet<_>>().len() > 1;
    let index: HashMap<String, usize> = tables.iter().enumerate().map(|(i, t)| (table_key(t), i)).collect();
    // erDiagram.ts:143: SQLite (and MySQL on case-insensitive file systems)
    // keep the referenced name as the DDL spells it.
    let folded: HashMap<String, usize> =
        tables.iter().enumerate().map(|(i, t)| (table_key(t).to_lowercase(), i)).collect();
    let mut edges: Vec<DiagramEdge> = Vec::new();
    let nodes = tables
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let columns = &t.details.columns;
            let primary: Vec<&str> = columns.iter().filter(|c| c.primary_key).map(|c| c.name.as_str()).collect();
            // erDiagram.ts:147: the primary key's own index (`users_pkey`)
            // adds nothing to its PK marker.
            let shown: Vec<&IndexInfo> = t
                .details
                .indexes
                .iter()
                .filter(|x| {
                    !(x.unique
                        && same_columns(
                            &x.columns.iter().map(|c| c.as_str().to_string()).collect::<Vec<_>>(),
                            &primary.iter().map(|c| c.to_string()).collect::<Vec<_>>(),
                        ))
                })
                .collect();
            let fk: std::collections::HashSet<&str> =
                t.details.foreign_keys.iter().flat_map(|k| k.columns.iter().map(|c| c.as_str())).collect();
            for k in &t.details.foreign_keys {
                let r#ref = format!("{}\u{0}{}\u{0}{}", t.id, k.ref_schema, k.ref_table);
                let to = index.get(&r#ref).or_else(|| folded.get(&r#ref.to_lowercase()));
                let Some(to) = to else { continue };
                let optional = k
                    .columns
                    .iter()
                    .any(|name| columns.iter().find(|c| c.name == *name).map(|c| c.nullable).unwrap_or(true));
                edges.push(DiagramEdge {
                    from: i,
                    from_columns: k.columns.clone(),
                    to: *to,
                    to_columns: k.ref_columns.clone(),
                    optional,
                });
            }
            DiagramNode {
                key: table_key(t),
                label: if qualify { format!("{}.{}", t.schema, t.name) } else { t.name.clone() },
                columns: columns
                    .iter()
                    .map(|c| {
                        let own: Vec<&IndexInfo> =
                            shown.iter().filter(|x| x.columns.contains(&c.name)).copied().collect();
                        DiagramColumn {
                            name: c.name.clone(),
                            type_: c.data_type.clone(),
                            primary_key: c.primary_key,
                            foreign_key: fk.contains(c.name.as_str()),
                            unique: own.iter().any(|x| x.unique),
                            indexed: own.iter().any(|x| !x.unique),
                            indexes: own.iter().map(|x| x.name.clone()).collect(),
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    (nodes, edges)
}

// diagramLayout.ts:8-28: geometry of the ER diagram.

/// diagramLayout.ts:6-12 `Point` / `Box`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Box {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub const HEADER_HEIGHT: f64 = 28.0;
pub const ROW_HEIGHT: f64 = 22.0;
pub const PAD: f64 = 8.0;
pub const ICON: f64 = 16.0;
pub const GAP: f64 = 6.0;
/// diagramLayout.ts:23: width of a `UK` / `IX` marker after a column's type.
pub const BADGE: f64 = 22.0;
const MIN_WIDTH: f64 = 140.0;
/// diagramLayout.ts:26: room between a column's name and its type.
const NAME_TYPE_GAP: f64 = 20.0;
/// diagramLayout.ts:28: how far a link leaves a table before it turns.
const STUB: f64 = 24.0;

/// diagramLayout.ts:33 `Measure`: text width in pixels.
pub type Measure<'a> = dyn Fn(&str, bool) -> f64 + 'a;

fn badges(c: &DiagramColumn) -> usize {
    (c.unique as usize) + (c.indexed as usize)
}

/// diagramLayout.ts:37-47 `tableSize`: the table's size, its header alone
/// when collapsed.
pub fn table_size(node: &DiagramNode, collapsed: bool, measure: &Measure) -> (f64, f64) {
    let header = PAD + ICON + GAP + measure(&node.label, true) + GAP + ICON + PAD;
    let rows = node.columns.iter().map(|c| {
        PAD + ICON
            + GAP
            + measure(&c.name, false)
            + NAME_TYPE_GAP
            + measure(&c.type_, false)
            + badges(c) as f64 * BADGE
            + PAD
    });
    let w = rows.fold(header.max(MIN_WIDTH), |m, r| m.max(r)).ceil();
    let h = HEADER_HEIGHT + if collapsed { 0.0 } else { node.columns.len() as f64 * ROW_HEIGHT };
    (w, h)
}

/// diagramLayout.ts:50-54 `rowCenter`: vertical centre of `column`'s row, or
/// of the header when the column isn't shown.
pub fn row_center(node: &DiagramNode, b: &Box, collapsed: bool, column: Option<&str>) -> f64 {
    let i = if collapsed || column.is_none() {
        None
    } else {
        node.columns.iter().position(|c| Some(c.name.as_str()) == column)
    };
    b.y + match i {
        None => HEADER_HEIGHT / 2.0,
        Some(i) => HEADER_HEIGHT + i as f64 * ROW_HEIGHT + ROW_HEIGHT / 2.0,
    }
}

/// diagramLayout.ts:61-73 `linkPath`: an orthogonal link from the row at
/// `from_y` of `from` to the row at `to_y` of `to`: between facing sides when
/// the tables are apart, around the right side when they overlap
/// horizontally or are the same table.
pub fn link_path(from: &Box, from_y: f64, to: &Box, to_y: f64) -> String {
    if from.x + from.w + STUB <= to.x {
        let mid = (from.x + from.w + to.x) / 2.0;
        return format!("M{},{}H{}V{}H{}", from.x + from.w, from_y, mid, to_y, to.x);
    }
    if to.x + to.w + STUB <= from.x {
        let mid = (to.x + to.w + from.x) / 2.0;
        return format!("M{},{}H{}V{}H{}", from.x, from_y, mid, to_y, to.x + to.w);
    }
    let out = (from.x + from.w).max(to.x + to.w) + STUB;
    format!("M{},{}H{}V{}H{}", from.x + from.w, from_y, out, to_y, to.x + to.w)
}

/// diagramLayout.ts:76-81: ELK's layered options the local layout follows.
const NODE_GAP: f64 = 40.0;
const LAYER_GAP: f64 = 80.0;
const COMPONENT_GAP: f64 = 60.0;

/// diagramLayout.ts:84-99 `autoLayout`: positions of `boxes` laid out like
/// ELK's layered algorithm, referenced tables left of their referencing
/// ones. Deterministic, GPUI-free and instant where elkjs is async: a
/// longest-path layering per component, packed top to bottom.
pub fn auto_layout(boxes: &[LayoutBox], links: &[LayoutLink]) -> HashMap<String, Point> {
    let mut by_key: HashMap<&str, usize> = HashMap::new();
    for (i, b) in boxes.iter().enumerate() {
        by_key.insert(&b.key, i);
    }
    // Edges referenced <- referencing (layout direction RIGHT: sources left).
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); boxes.len()];
    let mut succs: Vec<Vec<usize>> = vec![Vec::new(); boxes.len()];
    for l in links.iter().filter(|l| l.from != l.to) {
        let (Some(&f), Some(&t)) = (by_key.get(l.from.as_str()), by_key.get(l.to.as_str())) else { continue };
        succs[t].push(f);
        preds[f].push(t);
    }
    // Weakly connected components (union-find over both directions):
    // tables linked by any edge share a column group.
    let mut parent: Vec<usize> = (0..boxes.len()).collect();
    fn find(parent: &mut [usize], v: usize) -> usize {
        let mut v = v;
        while parent[v] != v {
            parent[v] = parent[parent[v]];
            v = parent[v];
        }
        v
    }
    for l in links.iter().filter(|l| l.from != l.to) {
        if let (Some(&f), Some(&t)) = (by_key.get(l.from.as_str()), by_key.get(l.to.as_str())) {
            let (a, b) = (find(&mut parent, f), find(&mut parent, t));
            if a != b {
                parent[a] = b;
            }
        }
    }
    let comp: Vec<usize> = (0..boxes.len()).map(|v| find(&mut parent, v)).collect();
    let comps: Vec<usize> = {
        let mut seen: Vec<usize> = Vec::new();
        for c in &comp {
            if !seen.contains(c) {
                seen.push(*c);
            }
        }
        seen
    };
    // Longest-path layer per component (referenced left), cycle members
    // kept at their longest acyclic depth.
    let mut layer = vec![0usize; boxes.len()];
    fn depth(v: usize, preds: &[Vec<usize>], comp: &[usize], layer: &mut [usize], seen: &mut [bool]) {
        if seen[v] {
            return;
        }
        seen[v] = true;
        for &p in &preds[v] {
            depth(p, preds, comp, layer, seen);
            if comp[p] == comp[v] {
                layer[v] = layer[v].max(layer[p] + 1);
            }
        }
    }
    for v in 0..boxes.len() {
        let mut seen = vec![false; boxes.len()];
        depth(v, &preds, &comp, &mut layer, &mut seen);
    }
    // Pack each component into columns, components left to right.
    let mut placed: HashMap<String, Point> = HashMap::new();
    let mut used_right = 0.0;
    let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
    for (v, c) in comp.iter().enumerate() {
        members.entry(*c).or_default().push(v);
    }
    // diagramLayout.ts:97: `elk.spacing.componentComponent`: components in
    // their first-seen box order keeps the layout stable for the same input.
    let mut comp_ids: Vec<usize> = comps.clone();
    comp_ids.sort_by_key(|&c| members[&c].iter().copied().min().unwrap_or(usize::MAX));
    for c in comp_ids {
        let m = &members[&c];
        let mut columns: Vec<Vec<usize>> = Vec::new();
        for &v in m {
            let l = layer[v];
            while columns.len() <= l {
                columns.push(Vec::new());
            }
            columns[l].push(v);
        }
        let mut x = used_right;
        for column in &columns {
            let mut y = 0.0f64;
            let mut w_max = 0.0f64;
            for &v in column {
                let b = &boxes[v];
                placed.insert(b.key.clone(), Point { x, y });
                y += b.h + NODE_GAP;
                w_max = w_max.max(b.w);
            }
            x += w_max + LAYER_GAP;
        }
        used_right = x - LAYER_GAP + COMPONENT_GAP;
    }
    placed
}

/// diagramLayout.ts:88-91: the box and link shapes `auto_layout` takes.
#[derive(Clone, Debug)]
pub struct LayoutBox {
    pub key: String,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Debug)]
pub struct LayoutLink {
    pub from: String,
    pub to: String,
}

/// diagramLayout.ts:105-112 `SavedLayout`: what a diagram remembers between
/// openings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedLayout {
    pub positions: HashMap<String, Point>,
    pub hidden: Vec<String>,
    pub collapsed: Vec<String>,
}

/// diagramLayout.ts:114-116: `openidea.database.diagrams` in localStorage;
/// the Rust side takes the storage text, the shell decides where it lives.
pub const LAYOUTS_KEY: &str = "openidea.database.diagrams";
/// diagramLayout.ts:117: diagrams remembered at most; the least recently saved goes first.
pub const SAVED_LAYOUTS: usize = 50;

fn saved_layouts(raw: &str) -> Vec<(String, SavedLayout)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else { return Vec::new() };
    let Some(arr) = v.as_array() else { return Vec::new() };
    arr.iter()
        .filter_map(|e| {
            let pair = e.as_array()?;
            let key = pair.first()?.as_str()?.to_string();
            let obj = pair.get(1)?;
            if !obj.is_object() {
                return None;
            }
            let positions = obj
                .get("positions")?
                .as_object()?
                .iter()
                .filter_map(|(k, p)| {
                    let x = p.get("x")?.as_f64()?;
                    let y = p.get("y")?.as_f64()?;
                    Some((k.clone(), Point { x, y }))
                })
                .collect::<HashMap<String, Point>>();
            let list = |name: &str| -> Vec<String> {
                obj.get(name)
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default()
            };
            Some((key, SavedLayout { positions, hidden: list("hidden"), collapsed: list("collapsed") }))
        })
        .collect()
}

/// diagramLayout.ts:134-149 `loadLayout`: restores a remembered layout,
/// dropping non-finite points and unreadable storage.
pub fn load_layout(key: &str, raw: &str) -> Option<SavedLayout> {
    let (_, saved) = saved_layouts(raw).into_iter().find(|(k, _)| k == key)?;
    let positions: HashMap<String, Point> =
        saved.positions.into_iter().filter(|(_, p)| p.x.is_finite() && p.y.is_finite()).collect();
    Some(SavedLayout { positions, hidden: saved.hidden, collapsed: saved.collapsed })
}

/// diagramLayout.ts:151-165 `saveLayout`: serializes `key`'s layout with
/// the others, dropping the least recently saved beyond `SAVED_LAYOUTS`.
/// Returns None when the storage text is damaged (only the arrangement is
/// lost: the next opening lays the tables out again).
pub fn save_layout(key: &str, layout: &SavedLayout, raw: &str) -> Option<String> {
    let mut all: Vec<(String, SavedLayout)> = saved_layouts(raw).into_iter().filter(|(k, _)| k != key).collect();
    all.push((key.to_string(), layout.clone()));
    let start = all.len().saturating_sub(SAVED_LAYOUTS);
    let list: Vec<serde_json::Value> = all[start..].iter().map(|(k, l)| serde_json::json!([k, l])).collect();
    serde_json::to_string(&list).ok()
}

// imageZoom.ts:1-48, ported locally (the only other copy is the TS image
// viewer): IDEA-like steps, fit-to-window and wheel zoom.

pub const MIN_ZOOM: f64 = 1.0 / 32.0;
pub const MAX_ZOOM: f64 = 64.0;
const STEP: f64 = 1.25;

/// imageZoom.ts:9 `clampZoom`.
pub fn clamp_zoom(z: f64) -> f64 {
    MAX_ZOOM.min(MIN_ZOOM.max(z))
}

/// imageZoom.ts:12-18 `stepZoom`: next zoom step; snaps to 100% when
/// crossing it so actual size is always reachable.
pub fn step_zoom(zoom: f64, dir: f64) -> f64 {
    let next = if dir > 0.0 { zoom * STEP } else { zoom / STEP };
    if (zoom < 1.0 && next > 1.0) || (zoom > 1.0 && next < 1.0) {
        return 1.0;
    }
    clamp_zoom(next)
}

/// imageZoom.ts:21-26 `fitZoom`: largest zoom showing the whole image
/// inside `avail_w * avail_h`.
pub fn fit_zoom(width: f64, height: f64, avail_w: f64, avail_h: f64) -> f64 {
    if width <= 0.0 || height <= 0.0 || avail_w <= 0.0 || avail_h <= 0.0 {
        return 1.0;
    }
    clamp_zoom((avail_w / width).min(avail_h / height))
}

/// imageZoom.ts:29-31 `initialZoom`: actual size, unless the image does not fit.
pub fn initial_zoom(width: f64, height: f64, avail_w: f64, avail_h: f64) -> f64 {
    1.0f64.min(fit_zoom(width, height, avail_w, avail_h))
}

/// imageZoom.ts:40 `wheelZoomFactor`: zoom multiplier for one Cmd/Ctrl+wheel
/// event, clamped so a large delta cannot jump too far.
pub fn wheel_zoom_factor(delta_y: f64, delta_mode: u32) -> f64 {
    let speed = match delta_mode {
        0 => 0.0015,
        1 => 0.05,
        _ => 0.15,
    };
    1.5f64.min((2.0f64 / 3.0).max((-delta_y * speed).exp()))
}

/// imageZoom.ts:42 `zoomLabel`.
pub fn zoom_label(zoom: f64) -> String {
    format!("{}%", (zoom * 100.0).round() as i64)
}

/// imageZoom.ts:47 `View`: pan/zoom state - image top-left offset (px,
/// relative to the canvas) and scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub z: f64,
    pub x: f64,
    pub y: f64,
}

/// imageZoom.ts:51-54 `zoomAt`: zoom to `z` keeping the image point under
/// canvas position (px, py) fixed.
pub fn zoom_at(v: View, z: f64, px: f64, py: f64) -> View {
    let k = z / v.z;
    View { z, x: px - (px - v.x) * k, y: py - (py - v.y) * k }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_db::{ColumnInfo, ForeignKey};

    fn col(name: &str, data_type: &str, nullable: bool, primary_key: bool) -> ColumnInfo {
        ColumnInfo {
            name: name.into(),
            data_type: data_type.into(),
            nullable,
            default: None,
            primary_key,
            comment: None,
        }
    }

    fn table(
        name: &str,
        columns: Vec<ColumnInfo>,
        foreign_keys: Vec<ForeignKey>,
        indexes: Vec<IndexInfo>,
    ) -> DiagramTable {
        DiagramTable {
            id: "pg".into(),
            schema: "public".into(),
            name: name.into(),
            details: TableDetails {
                comment: None,
                columns,
                indexes,
                foreign_keys,
                triggers: Vec::new(),
                owner: None,
                tablespace: None,
                access_method: None,
                storage_options: None,
                partitioning: None,
                persistence: None,
            },
        }
    }

    fn fk(table: &str, columns: &[&str], ref_table: &str, ref_schema: &str, ref_columns: &[&str]) -> ForeignKey {
        ForeignKey {
            schema: "public".into(),
            table: table.into(),
            columns: columns.iter().map(|c| c.to_string()).collect(),
            ref_schema: ref_schema.into(),
            ref_table: ref_table.into(),
            ref_columns: ref_columns.iter().map(|c| c.to_string()).collect(),
        }
    }

    fn idx(name: &str, columns: &[&str], unique: bool) -> IndexInfo {
        IndexInfo { name: name.into(), unique, columns: columns.iter().map(|c| c.to_string()).collect(), key: None }
    }

    /// diagramLayout.test.ts:36: one unit per character.
    fn measure(text: &str, _bold: bool) -> f64 {
        text.chars().count() as f64
    }

    fn users() -> DiagramTable {
        table(
            "users",
            vec![col("id", "integer", false, true), col("name", "text", false, false)],
            Vec::new(),
            Vec::new(),
        )
    }

    fn orders() -> DiagramTable {
        table(
            "orders",
            vec![
                col("id", "integer", false, true),
                col("user_id", "int", false, false),
                col("coupon_id", "integer", true, false),
            ],
            vec![
                fk("orders", &["user_id"], "users", "public", &["id"]),
                fk("orders", &["coupon_id"], "coupons", "public", &["id"]),
            ],
            Vec::new(),
        )
    }

    #[test]
    fn model_marks_keys_and_links_tables() {
        // erDiagram.test.ts:23-36.
        let (nodes, edges) = diagram_model(&[users(), orders()]);
        assert_eq!(nodes.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(), ["users", "orders"]);
        let cols: Vec<(&str, &str, bool, bool)> = nodes[1]
            .columns
            .iter()
            .map(|c| (c.name.as_str(), c.type_.as_str(), c.primary_key, c.foreign_key))
            .collect();
        assert_eq!(
            cols,
            [("id", "integer", true, false), ("user_id", "int", false, true), ("coupon_id", "integer", false, true)]
        );
        assert_eq!(
            edges,
            [DiagramEdge {
                from: 1,
                from_columns: vec!["user_id".into()],
                to: 0,
                to_columns: vec!["id".into()],
                optional: false
            }]
        );
    }

    #[test]
    fn model_no_link_to_unshown_table() {
        // erDiagram.test.ts:50.
        let (_, edges) = diagram_model(&[orders()]);
        assert!(edges.is_empty());
    }

    #[test]
    fn model_optional_link_on_nullable() {
        // erDiagram.test.ts:54-58.
        let coupons = table("coupons", vec![col("id", "integer", false, true)], Vec::new(), Vec::new());
        let (_, edges) = diagram_model(&[coupons, orders()]);
        assert!(edges.iter().any(|e| e.from == 1 && e.from_columns == ["coupon_id"] && e.to == 0 && e.optional));
    }

    #[test]
    fn model_composite_fk_and_self_link() {
        // erDiagram.test.ts:61-68.
        let lines = table(
            "lines",
            vec![col("order_id", "int", false, false), col("n", "int", false, false)],
            vec![fk("lines", &["order_id", "n"], "lines", "public", &["order_id", "n"])],
            Vec::new(),
        );
        let (_, edges) = diagram_model(&[lines]);
        assert_eq!(
            edges,
            [DiagramEdge {
                from: 0,
                from_columns: vec!["order_id".into(), "n".into()],
                to: 0,
                to_columns: vec!["order_id".into(), "n".into()],
                optional: false
            }]
        );
    }

    #[test]
    fn model_matches_other_case_reference() {
        // erDiagram.test.ts:72-74: SQLite keeps the DDL's spelling.
        let child = table(
            "child",
            vec![col("p", "int", false, false)],
            vec![fk("child", &["p"], "USERS", "public", &["id"])],
            Vec::new(),
        );
        let (_, edges) = diagram_model(&[users(), child]);
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].from, 1);
        assert_eq!(edges[0].to, 0);
    }

    #[test]
    fn model_qualifies_across_schemas_and_sources() {
        // erDiagram.test.ts:78-89.
        let mut archived = users();
        archived.schema = "archive".into();
        let mut other = users();
        other.id = "mysql".into();
        let (nodes, _) = diagram_model(&[users(), archived.clone(), other]);
        assert_eq!(
            nodes.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(),
            ["public.users", "archive.users", "public.users"]
        );
        let child = table(
            "child",
            vec![col("u", "int", false, false)],
            vec![fk("child", &["u"], "users", "archive", &["id"])],
            Vec::new(),
        );
        let (_, edges2) = diagram_model(&[users(), archived, child]);
        assert_eq!(edges2[0].from, 2);
        assert_eq!(edges2[0].to, 1);
        let (nodes1, _) = diagram_model(&[users()]);
        assert_eq!(nodes1[0].label, "users");
    }

    #[test]
    fn model_index_markers() {
        // erDiagram.test.ts:93-121.
        let people = |indexes: Vec<IndexInfo>| {
            table(
                "people",
                vec![
                    col("id", "integer", false, true),
                    col("email", "text", false, false),
                    col("org", "int", false, false),
                    col("team", "int", false, false),
                    col("note", "int", false, false),
                ],
                Vec::new(),
                indexes,
            )
        };
        let marks = |t: &DiagramTable| -> Vec<String> {
            let (nodes, _) = diagram_model(std::slice::from_ref(t));
            nodes[0]
                .columns
                .iter()
                .map(|c| {
                    let mut parts: Vec<String> = Vec::new();
                    if c.primary_key {
                        parts.push("PK".into());
                    }
                    if c.unique {
                        parts.push("UK".into());
                    }
                    if c.indexed {
                        parts.push("IX".into());
                    }
                    parts.extend(c.indexes.clone());
                    parts.join(" ")
                })
                .collect()
        };
        assert_eq!(
            marks(&people(vec![
                idx("people_email_key", &["email"], true),
                idx("people_org_team_key", &["org", "team"], true),
                idx("people_team_idx", &["team"], false),
            ])),
            ["", "UK people_email_key", "UK people_org_team_key", "UK IX people_org_team_key people_team_idx", ""]
                .iter()
                .enumerate()
                .map(|(i, m)| if i == 0 { "PK".to_string() } else { m.to_string() })
                .collect::<Vec<_>>()
        );
        assert_eq!(marks(&people(vec![idx("people_pkey", &["id"], true)]))[0], "PK");
        assert_eq!(marks(&people(vec![idx("people_id_idx", &["id"], false)]))[0], "PK IX people_id_idx");
    }

    #[test]
    fn key_is_table_set() {
        // erDiagram.test.ts:126-133.
        assert_eq!(diagram_key(&[users(), orders()]), diagram_key(&[orders(), users()]));
        let mut mysql = users();
        mysql.id = "mysql".into();
        assert_ne!(diagram_key(&[users()]), diagram_key(&[mysql]));
        let mut archived = users();
        archived.schema = "archive".into();
        assert_ne!(diagram_key(&[users()]), diagram_key(&[archived]));
        assert_ne!(diagram_key(&[users()]), diagram_key(&[users(), orders()]));
    }

    #[test]
    fn size_fits_widest_row() {
        // diagramLayout.test.ts:41-47.
        let name = "a".repeat(200);
        let t = table(
            "t",
            vec![col(&name, &"b".repeat(100), false, false)],
            Vec::new(),
            vec![idx("a_key", &[&name], true)],
        );
        let (nodes, _) = diagram_model(&[t]);
        let (w, h) = table_size(&nodes[0], false, &measure);
        assert_eq!((w, h), (8.0 + 16.0 + 6.0 + 200.0 + 20.0 + 100.0 + BADGE + 8.0, HEADER_HEIGHT + ROW_HEIGHT));
        let (cw, ch) = table_size(&nodes[0], true, &measure);
        assert_eq!((cw, ch), (w, HEADER_HEIGHT));
    }

    #[test]
    fn size_never_below_minimum() {
        // diagramLayout.test.ts:49-51.
        let t = table("t", vec![col("a", "int", false, false)], Vec::new(), Vec::new());
        let (nodes, _) = diagram_model(&[t]);
        let (w, _) = table_size(&nodes[0], false, &measure);
        assert_eq!(w, 140.0);
    }

    #[test]
    fn row_center_picks_the_column_row() {
        // diagramLayout.test.ts:56-64.
        let t = table("t", vec![col("a", "int", false, false), col("b", "int", false, false)], Vec::new(), Vec::new());
        let (nodes, _) = diagram_model(&[t]);
        let b = Box { x: 0.0, y: 100.0, w: 140.0, h: 72.0 };
        assert_eq!(row_center(&nodes[0], &b, false, Some("b")), 100.0 + HEADER_HEIGHT + ROW_HEIGHT * 1.5);
        assert_eq!(row_center(&nodes[0], &b, true, Some("b")), 100.0 + HEADER_HEIGHT / 2.0);
        assert_eq!(row_center(&nodes[0], &b, false, Some("missing")), 100.0 + HEADER_HEIGHT / 2.0);
    }

    #[test]
    fn link_joins_facing_sides() {
        // diagramLayout.test.ts:69-72.
        let left = Box { x: 0.0, y: 0.0, w: 100.0, h: 50.0 };
        let right = Box { x: 300.0, y: 200.0, w: 100.0, h: 50.0 };
        assert_eq!(link_path(&left, 10.0, &right, 220.0), "M100,10H200V220H300");
        assert_eq!(link_path(&right, 220.0, &left, 10.0), "M300,220H200V10H100");
    }

    #[test]
    fn link_around_right_side() {
        // diagramLayout.test.ts:74-78.
        let left = Box { x: 0.0, y: 0.0, w: 100.0, h: 50.0 };
        let below = Box { x: 50.0, y: 200.0, w: 100.0, h: 50.0 };
        assert_eq!(link_path(&left, 10.0, &below, 220.0), "M100,10H174V220H150");
        assert_eq!(link_path(&left, 10.0, &left, 30.0), "M100,10H124V30H100");
    }

    #[test]
    fn layout_references_left_of_referencing() {
        // diagramLayout.test.ts:82-99.
        let boxes = vec![
            LayoutBox { key: "orders".into(), w: 160.0, h: 100.0 },
            LayoutBox { key: "users".into(), w: 140.0, h: 60.0 },
            LayoutBox { key: "lines".into(), w: 150.0, h: 80.0 },
            LayoutBox { key: "alone".into(), w: 140.0, h: 40.0 },
        ];
        let links = vec![
            LayoutLink { from: "orders".into(), to: "users".into() },
            LayoutLink { from: "lines".into(), to: "orders".into() },
            LayoutLink { from: "lines".into(), to: "lines".into() },
        ];
        let placed = auto_layout(&boxes, &links);
        assert_eq!(placed.len(), 4);
        let at = |k: &str| placed[k];
        assert!(at("users").x + 140.0 < at("orders").x);
        assert!(at("orders").x + 160.0 < at("lines").x);
        for a in &boxes {
            for b in &boxes {
                if a.key == b.key {
                    continue;
                }
                let (p, q) = (placed[&a.key], placed[&b.key]);
                let apart = p.x + a.w <= q.x || q.x + b.w <= p.x || p.y + a.h <= q.y || q.y + b.h <= p.y;
                assert!(apart, "{} / {}", a.key, b.key);
            }
        }
    }

    #[test]
    fn layout_places_cycles_and_unlinked() {
        // A cycle gets one column; unlinked tables still get positions.
        let boxes = vec![
            LayoutBox { key: "a".into(), w: 100.0, h: 40.0 },
            LayoutBox { key: "b".into(), w: 100.0, h: 40.0 },
            LayoutBox { key: "c".into(), w: 100.0, h: 40.0 },
        ];
        let links =
            vec![LayoutLink { from: "a".into(), to: "b".into() }, LayoutLink { from: "b".into(), to: "a".into() }];
        let placed = auto_layout(&boxes, &links);
        assert_eq!(placed.len(), 3);
        assert!(placed.contains_key("c"));
        // The cycle members stack without overlap.
        let (pa, pb) = (placed["a"], placed["b"]);
        assert!(pa.x + 100.0 <= pb.x || pb.x + 100.0 <= pa.x || pa.y + 40.0 <= pb.y || pb.y + 40.0 <= pa.y);
    }

    #[test]
    fn saved_layouts_round_trip() {
        // diagramLayout.test.ts:108-112.
        let layout = |x: f64| SavedLayout {
            positions: [("t".to_string(), Point { x, y: 0.0 })].into_iter().collect(),
            hidden: vec!["h".into()],
            collapsed: vec!["c".into()],
        };
        let raw = save_layout("a", &layout(1.0), "[]").unwrap();
        let raw = save_layout("b", &layout(2.0), &raw).unwrap();
        let raw = save_layout("a", &layout(3.0), &raw).unwrap();
        assert_eq!(load_layout("a", &raw), Some(layout(3.0)));
        assert_eq!(load_layout("b", &raw), Some(layout(2.0)));
        assert_eq!(load_layout("c", &raw), None);
    }

    #[test]
    fn saved_layouts_drop_least_recent() {
        // diagramLayout.test.ts:115-123.
        let layout = |x: f64| SavedLayout {
            positions: [("t".to_string(), Point { x, y: 0.0 })].into_iter().collect(),
            hidden: vec!["h".into()],
            collapsed: vec!["c".into()],
        };
        let mut raw = "[]".to_string();
        for i in 0..51 {
            raw = save_layout(&format!("k{i}"), &layout(i as f64), &raw).unwrap();
        }
        raw = save_layout("k1", &layout(100.0), &raw).unwrap();
        raw = save_layout("new", &layout(101.0), &raw).unwrap();
        assert_eq!(load_layout("k0", &raw), None);
        assert_eq!(load_layout("k2", &raw), None);
        assert_eq!(load_layout("k1", &raw), Some(layout(100.0)));
        assert_eq!(load_layout("k3", &raw), Some(layout(3.0)));
    }

    #[test]
    fn damaged_storage_reads_as_nothing() {
        // diagramLayout.test.ts:126-140.
        for raw in ["{", "{\"a\":1}", "[null]", "[1]", "[[\"a\",null]]", "[[\"a\",{\"positions\":null}]]"] {
            assert_eq!(load_layout("a", raw), None, "{raw}");
        }
        let raw = "[null,[\"a\",{\"positions\":{\"t\":{\"x\":\"a\",\"y\":0},\"u\":{\"x\":1,\"y\":2}},\"hidden\":null,\"collapsed\":null}]]";
        let loaded = load_layout("a", raw).unwrap();
        assert_eq!(
            loaded,
            SavedLayout {
                positions: [("u".to_string(), Point { x: 1.0, y: 2.0 })].into_iter().collect(),
                hidden: vec![],
                collapsed: vec![]
            }
        );
        let raw2 = save_layout("b", &SavedLayout::default(), raw).unwrap();
        assert!(load_layout("b", &raw2).is_some());
    }

    #[test]
    fn zoom_steps_snap_to_actual_size() {
        // viewers.test.ts:225-229.
        assert_eq!(step_zoom(1.0, 1.0), 1.25);
        assert_eq!(step_zoom(0.9, 1.0), 1.0);
        assert_eq!(step_zoom(1.1, -1.0), 1.0);
        assert_eq!(step_zoom(64.0, 1.0), 64.0);
    }

    #[test]
    fn zoom_fits_and_labels() {
        // viewers.test.ts:231-235.
        assert_eq!(fit_zoom(200.0, 100.0, 100.0, 100.0), 0.5);
        assert_eq!(initial_zoom(50.0, 50.0, 100.0, 100.0), 1.0);
        assert_eq!(initial_zoom(400.0, 100.0, 100.0, 100.0), 0.25);
        assert_eq!(zoom_label(0.333), "33%");
    }

    #[test]
    fn zoom_keeps_point_fixed() {
        // viewers.test.ts:237-245.
        let v = View { z: 1.0, x: 10.0, y: 20.0 };
        let next = zoom_at(v, 2.0, 110.0, 70.0);
        assert_eq!(next, View { z: 2.0, x: -90.0, y: -30.0 });
        assert_eq!(next.x + 100.0 * next.z, 110.0);
        assert_eq!(next.y + 50.0 * next.z, 70.0);
    }

    #[test]
    fn wheel_zooms_a_little() {
        // viewers.test.ts:247-260.
        let pixel = 0;
        assert!((wheel_zoom_factor(-200.0, pixel) - (0.3f64).exp()).abs() < 1e-9);
        assert_eq!(wheel_zoom_factor(-2000.0, pixel), 1.5);
        assert_eq!(wheel_zoom_factor(2000.0, pixel), 2.0 / 3.0);
        assert!((wheel_zoom_factor(-3.0, 1) - (0.15f64).exp()).abs() < 1e-9);
        assert!((wheel_zoom_factor(-1.0, 2) - (0.15f64).exp()).abs() < 1e-9);
        assert!((wheel_zoom_factor(-4.0, pixel) - (0.006f64).exp()).abs() < 1e-9);
        assert_eq!(wheel_zoom_factor(0.0, pixel), 1.0);
    }
}
