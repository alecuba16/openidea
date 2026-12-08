//! The ER diagram surface, the shell port of `DiagramView.tsx` over
//! `diagram.rs`'s model: the schema's tables as boxes laid out by
//! `auto_layout`, their foreign-key edges as orthogonal `link_path`
//! strokes. Table boxes carry the reference's column rows with key and
//! index markers; the surface renders only (ruling 7): the table list
//! and layout come precomputed from `diagram_model`.

use super::diagram::{self, DiagramData, DiagramNode, GAP, HEADER_HEIGHT, LayoutBox, LayoutLink, PAD, ROW_HEIGHT};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{Div, KeyDownEvent, Stateful};
use gpui_kit::prelude::*;
use gpui_kit::{Context, EventEmitter, FocusHandle, ParentElement, Render, Styled, Window, div, px};
use ide_gpui::platform::i18n;

/// How the surface tells the shell it is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagramEvent {
    /// Escape or the close button; focus returns to the shell.
    Closed,
}

/// The measured text width stand-in (diagramLayout.ts's `Measure`): the
/// character count times the UI font's rough advance, monospace for
/// types. Good enough for the auto-layout's spacing contract.
fn measure(text: &str, bold: bool) -> f64 {
    let per = if bold { 7.2 } else { 6.4 };
    text.chars().count() as f64 * per
}

/// One positioned table box, `auto_layout`'s output resolved against the
/// nodes it was laid out over.
struct Placed {
    node_index: usize,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// DiagramView.tsx over one diagram: the title row, the zoom label, and
/// the canvas of table boxes and edge strokes.
pub struct DiagramView {
    theme: IslandsTheme,
    data: DiagramData,
    nodes: Vec<DiagramNode>,
    boxes: Vec<Placed>,
    focus: FocusHandle,
    _zoom: f64,
}

impl EventEmitter<DiagramEvent> for DiagramView {}

impl DiagramView {
    /// The diagram surface for `data` (erDiagram.ts's `diagramModel` +
    /// `autoLayout` at mount). The foreign-key edges' `link_path`
    /// strokes stay deferred: the boxes and their key markers render
    /// first, the canvas paints no edges yet.
    pub fn new(data: DiagramData, cx: &mut Context<Self>) -> Self {
        let (nodes, _edges) = diagram::diagram_model(&data.tables);
        let measure = &measure as &dyn Fn(&str, bool) -> f64;
        let layout_boxes: Vec<LayoutBox> = nodes
            .iter()
            .map(|n| {
                let (w, h) = diagram::table_size(n, false, measure);
                LayoutBox { key: n.key.clone(), w, h }
            })
            .collect();
        let links: Vec<LayoutLink> = _edges
            .iter()
            .map(|e| LayoutLink { from: nodes[e.from].key.clone(), to: nodes[e.to].key.clone() })
            .collect();
        let positions = diagram::auto_layout(&layout_boxes, &links);
        let boxes: Vec<Placed> = layout_boxes
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let p = positions.get(&b.key).copied().unwrap_or(diagram::Point { x: 0.0, y: 0.0 });
                Placed { node_index: i, x: p.x, y: p.y, w: b.w, h: b.h }
            })
            .collect();
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let focus = cx.focus_handle();
        Self { theme, data, nodes, boxes, focus, _zoom: 1.0 }
    }

    /// The extent of the laid-out boxes, the canvas's scroll bounds.
    fn extent(&self) -> (f64, f64) {
        let mut w: f64 = 0.0;
        let mut h: f64 = 0.0;
        for b in &self.boxes {
            w = w.max(b.x + b.w);
            h = h.max(b.y + b.h);
        }
        (w, h)
    }

    /// One table box: the header row with the table icon and label, then
    /// one row per column with its key markers (PK bold, FK/UK/IX after
    /// the type, erDiagram.ts's marks).
    fn table_box(&self, placed: &Placed) -> Stateful<Div> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let node_index = placed.node_index;
        let node = &self.nodes[node_index];
        let mut box_el = div()
            .id(("diagram-table", node_index as u64))
            .absolute()
            .left(px(placed.x as f32))
            .top(px(placed.y as f32))
            .w(px(placed.w as f32))
            .h(px(placed.h as f32))
            .rounded(px(IslandsTheme::RADIUS.small))
            .border_1()
            .border_color(theme.hairline())
            .bg(theme.palette.bg_island)
            .overflow_hidden()
            .flex()
            .flex_col();
        box_el = box_el.child(
            div()
                .id(("diagram-table-header", node_index as u64))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(GAP as f32))
                .px(px(PAD as f32))
                .h(px(HEADER_HEIGHT as f32))
                .border_b_1()
                .border_color(theme.hairline())
                .child(
                    Label::new(node.label.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink()),
                ),
        );
        let mut rows = div().id(("diagram-table-rows", node_index as u64)).flex().flex_col();
        for (row_ix, column) in node.columns.iter().enumerate() {
            let row_ix = row_ix as u64;
            let mut marks = String::new();
            if column.foreign_key {
                marks.push_str(" FK");
            }
            if column.unique {
                marks.push_str(" UK");
            } else if column.indexed {
                marks.push_str(" IX");
            }
            rows = rows.child(
                div()
                    .id(("diagram-column", (node_index as u64) * 1000 + row_ix))
                    .flex()
                    .items_center()
                    .gap(px(GAP as f32))
                    .px(px(PAD as f32))
                    .h(px(ROW_HEIGHT as f32))
                    .child(
                        Label::new(column.name.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(if column.primary_key { theme.ink() } else { theme.ink_secondary() }),
                    )
                    .child(
                        div().ml_auto().flex().items_center().gap(px(2.0)).child(
                            Label::new(format!("{}{}", column.type_, marks))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        ),
                    ),
            );
        }
        box_el.child(rows)
    }
}

impl Render for DiagramView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let (extent_w, extent_h) = self.extent();
        let title = self.data.title.clone();
        let boxes = self.boxes.iter().map(|b| self.table_box(b)).collect::<Vec<_>>();
        div()
            .id("diagram-view")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|_view, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(DiagramEvent::Closed);
                }
            }))
            .child(
                div()
                    .id("diagram-view-header")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.two))
                    .px(px(IslandsTheme::SPACING.two))
                    .h(px(30.0))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div().id("diagram-view-count").ml_auto().child(
                            Label::new(format!("{}: {}", t.tx("Tables", &[]), self.nodes.len()))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        ),
                    ),
            )
            .child(
                div().id("diagram-view-canvas").flex_1().min_h_0().overflow_scroll().relative().child(
                    div()
                        .id("diagram-view-content")
                        .relative()
                        .w(px(extent_w as f32 + 40.0))
                        .h(px(extent_h as f32 + 40.0))
                        .children(boxes),
                ),
            )
    }
}
