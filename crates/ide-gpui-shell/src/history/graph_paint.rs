//! The graph column's painting, GraphCell.tsx as a gpui canvas: each
//! half-row segment is a stroked path (up enters from the previous row,
//! down leaves towards the next), dashed segments use the reference's
//! 2-2 pattern, the node is a filled dot (hollow for HEAD, GraphCell's
//! head treatment). One canvas spans the whole list so segments join
//! across row boundaries.

use super::graph::{DASH, GraphRow, HEAD_R, LANE, NODE_R, STROKE, lane_color, lane_x};
use crate::theme::IslandsTheme;
use gpui_kit::gpui::{App, Bounds, Hsla, LineCap, PathBuilder, Pixels, Point, StrokeOptions, Window, px};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, canvas, div};

/// One stroked sub-path under construction: segments of the same color,
/// cap and dash group into one `PathBuilder` so the dash pattern applies
/// per group (GraphCell paints one `path` per segment; grouping only
/// batches the paint).
struct StrokeGroup {
    builder: PathBuilder,
    color: Hsla,
    dashed: bool,
}

fn stroke_group(color: Hsla, dashed: bool) -> StrokeGroup {
    // GraphCell: solid edges cap Square, dashed Butt.
    let cap = if dashed { LineCap::Butt } else { LineCap::Square };
    let mut builder = PathBuilder::stroke(px(STROKE));
    builder =
        builder.with_style(gpui_kit::gpui::PathStyle::Stroke(StrokeOptions { line_cap: cap, ..Default::default() }));
    if dashed {
        builder = builder.dash_array(&[px(DASH[0]), px(DASH[1])]);
    }
    StrokeGroup { builder, color, dashed }
}

/// The canvas paint: vertical rails, kinks and dashed segments per the
/// layout, then the node dots (GraphCell's paint order: lines, then the
/// circle).
pub fn paint_graph(
    rows: &[GraphRow],
    height_per_row: f32,
    bounds: Bounds<Pixels>,
    head_row: Option<usize>,
    palette: &ide_gpui::platform::theme::Palette,
    window: &mut Window,
) {
    let mut groups: Vec<StrokeGroup> = Vec::new();
    // The last group absorbs same-color same-dash segments (batching only;
    // GraphCell paints one path per segment).
    macro_rules! push_group {
        ($color:expr, $dashed:expr) => {{
            let color: Hsla = $color;
            let dashed: bool = $dashed;
            if !(groups.last().is_some_and(|g| g.color == color && g.dashed == dashed)) {
                groups.push(stroke_group(color, dashed));
            }
            &mut groups.last_mut().unwrap().builder
        }};
    }
    for (r, row) in rows.iter().enumerate() {
        let cy = r as f32 * height_per_row + height_per_row / 2.0;
        let top = r as f32 * height_per_row;
        let bottom = (r + 1) as f32 * height_per_row;
        for (up, segs) in [(true, &row.up), (false, &row.down)] {
            for seg in segs {
                let from_x = seg.from_x.unwrap_or_else(|| lane_x(seg.from));
                let to_x = seg.to_x.unwrap_or_else(|| lane_x(seg.to));
                let (y0, y1) = if up { (top, cy) } else { (cy, bottom) };
                let color = lane_color(palette, seg.color);
                let builder = push_group!(color, seg.dashed);
                builder.move_to(Point::new(px(from_x), px(y0)));
                builder.line_to(Point::new(px(to_x), px(y1)));
            }
        }
        // Node dot: a stroked circle, filled look via the same accent-width
        // ring for plain nodes; HEAD keeps the hollow circle (GraphCell:
        // fill laneColor, head bg + 1.5 stroke).
        let node_color = lane_color(palette, row.color);
        let radius = if Some(r) == head_row { HEAD_R } else { NODE_R };
        let cx = lane_x(row.lane);
        let builder = push_group!(node_color, false);
        // Full circle: two half arcs from (cx - r) to (cx + r) and back.
        builder.move_to(Point::new(px(cx - radius), px(cy)));
        builder.arc_to(Point::new(px(radius), px(radius)), px(0.0), false, true, Point::new(px(cx + radius), px(cy)));
        builder.arc_to(Point::new(px(radius), px(radius)), px(0.0), false, true, Point::new(px(cx - radius), px(cy)));
        builder.close();
    }
    let origin = bounds.origin;
    for group in groups {
        let mut builder = group.builder;
        builder.translate(Point::new(origin.x, origin.y));
        if let Ok(path) = builder.build() {
            window.paint_path(path, group.color);
        }
    }
}

/// The graph column element: one full-height canvas beside the packed row
/// column (the reference's leading cell, CommitRow's graph slot). `rows`
/// is the whole page so vertical rails join across rows.
pub fn graph_cell(
    rows: Vec<GraphRow>,
    height_per_row: f32,
    head_row: Option<usize>,
    theme: &IslandsTheme,
) -> AnyElement {
    let palette = theme.palette;
    let width = (rows.iter().map(|r| r.width).max().unwrap_or(1).max(1) as f32) * LANE + LANE;
    div()
        .id("history-graph-cell")
        .flex_none()
        .w(px(width))
        .overflow_hidden()
        .child(
            canvas(
                move |bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut App| bounds,
                move |bounds: Bounds<Pixels>, _geo: Bounds<Pixels>, window: &mut Window, _cx: &mut App| {
                    paint_graph(&rows, height_per_row, bounds, head_row, &palette, window);
                },
            )
            .size_full(),
        )
        .into_any_element()
}
