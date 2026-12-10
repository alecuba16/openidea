//! Spring AOP gutter icons on Java documents (springAopGutter.ts): an
//! advised method navigates to the advices applied to it, an advice method
//! to the methods it advises. One cancellable request per document answers
//! both directions (`lsp_spring_aop_markers`, the request made on settle
//! and on the server's own `springAopMarkersChanged` notification); an
//! advice's advised methods are unbounded, so its marker only carries
//! their count and asks for them on click (`lsp_spring_aop_advised`).
//! A server without the capability answers `None` and means no icons.

use gpui_kit::component::input::{LineDecoration, LineDecorationProvider};
use ide_core::IdeEvent;
use ide_gpui::platform::i18n::{self, TextCatalogs};
use ide_gpui::platform::window::WindowRegistry;
use ide_lsp::types::{SpringAopAdviceKind, SpringAopMarker};
pub use ide_lsp::types::{SpringAopDirection, SpringAopTarget};
use std::sync::Arc;

/// The advice kinds as the tooltip and chooser name them (springAopGutter.ts KIND_LABELS).
pub fn advice_kind_label(kind: SpringAopAdviceKind) -> &'static str {
    match kind {
        SpringAopAdviceKind::Before => "Before advice",
        SpringAopAdviceKind::After => "After advice",
        SpringAopAdviceKind::AfterReturning => "After returning advice",
        SpringAopAdviceKind::AfterThrowing => "After throwing advice",
        SpringAopAdviceKind::Around => "Around advice",
    }
}

/// The chooser rows of a `toAdvice` marker: label plus kind and order detail
/// (springAopGutter.ts adviceDetail, joined with `·`).
fn advice_rows(tx: &TextCatalogs, marker: &SpringAopMarker) -> Vec<(String, String)> {
    marker
        .targets
        .iter()
        .map(|t| {
            let mut parts: Vec<String> = Vec::new();
            if let Some(kind) = t.advice_kind {
                parts.push(tx.tx(advice_kind_label(kind), &[]));
            }
            if let Some(order) = t.order {
                parts.push(tx.tx("order {n}", &[("n", order.to_string().as_str())]));
            }
            (t.label.clone(), parts.join(" · "))
        })
        .collect()
}

/// One marker's tooltip: what clicking does (springAopGutter.ts aopTooltip).
/// A `toAdvised` marker only counts the methods the click will fetch.
pub fn marker_tooltip(tx: &TextCatalogs, marker: &SpringAopMarker) -> String {
    if marker.direction == SpringAopDirection::ToAdvised {
        return tx
            .tx("Navigate to Advised Methods ({count} found)", &[("count", marker.target_count.to_string().as_str())]);
    }
    let head = tx.tx("Navigate to AOP Advices", &[]);
    let rows = advice_rows(tx, marker)
        .into_iter()
        .map(|(label, detail)| if detail.is_empty() { label } else { format!("{label} — {detail}") });
    std::iter::once(head).chain(rows).collect::<Vec<_>>().join("\n")
}

/// springAopGutter.ts placeAopMarkers: markers of a Java document, one per
/// row, in line order. A marker past the text's end, a `toAdvice` marker
/// with no targets and a `toAdvised` marker with no count draw nothing.
pub fn placed_aop_markers(text: &str, markers: &[SpringAopMarker]) -> Vec<PlacedAopMarker> {
    let rows = text.lines().count();
    let mut placed: Vec<PlacedAopMarker> = markers
        .iter()
        .filter(|m| {
            (m.range.start.line as usize) < rows
                && match m.direction {
                    SpringAopDirection::ToAdvice => !m.targets.is_empty(),
                    // Its targets are fetched lazily; the count alone keeps the marker.
                    SpringAopDirection::ToAdvised => m.target_count > 0,
                }
        })
        .map(|m| PlacedAopMarker { row: m.range.start.line as usize, marker: m.clone() })
        .collect();
    // The gutter orders icons by line (placeAopMarkers's sort).
    placed.sort_by_key(|p| p.row);
    placed
}

/// A marker pinned to its line's row: the icon follows the line through
/// edits (lspMarkerGutter.ts mapLineStart), the marker keeps the range the
/// server answered for.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedAopMarker {
    pub row: usize,
    pub marker: SpringAopMarker,
}

/// The gutter asset of one marker (icons.tsx gutter-spring-aop-to-advice /
/// -to-advised, served by `aop_icon_assets`).
pub fn aop_icon_path(marker: &SpringAopMarker) -> &'static str {
    match marker.direction {
        SpringAopDirection::ToAdvice => "icons/spring-aop-to-advice.svg",
        SpringAopDirection::ToAdvised => "icons/spring-aop-to-advised.svg",
    }
}

/// The AOP SVGs (src/ui/openidea/gutter/springAopTo*.svg, TS byte-for-byte)
/// under the kit icon path the gutter paints from. The icons carry their own
/// colours, so the tint passed to `with_gutter_icon` is a no-op mask white.
pub fn aop_icon_bytes(path: &str) -> Option<&'static [u8]> {
    let name = path.strip_prefix("icons/spring-aop-")?;
    match name.strip_suffix(".svg")? {
        "to-advice" => Some(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../src/ui/openidea/gutter/springAopToAdvice.svg"
        ))),
        "to-advised" => Some(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../src/ui/openidea/gutter/springAopToAdvised.svg"
        ))),
        _ => None,
    }
}

/// The advice name's position now (springAopGutter.ts advicePosition): the
/// icon follows its line through edits, so the line's current text names
/// the advice; `None` when the line no longer does (renamed advice).
pub fn advice_position(text: &str, row: usize, name: &str) -> Option<ide_core::Pos> {
    let line = text.lines().nth(row)?;
    let col = line.find(name)?;
    Some(ide_core::Pos::new(row as u32, col as u32))
}

/// Ask the host for the document's markers (one cancellable request,
/// lspMarkerGutter's run half: a late answer is dropped by the caller
/// comparing the doc version it was made against).
pub fn fetch_markers(
    host: &Arc<ide_host::Host>,
    request: ide_core::RequestId,
    doc: ide_core::DocId,
) -> impl std::future::Future<Output = ide_core::IdeResult<Option<Vec<SpringAopMarker>>>> + Send {
    let host = Arc::clone(host);
    async move { ide_host::ops::lsp::lsp_spring_aop_markers(&host, WindowRegistry::MAIN, request, doc).await }
}

/// The lazy half of an advice marker's click: the methods it advises
/// (springAopGutter.ts openAdvisedTargets).
pub fn fetch_advised(
    host: &Arc<ide_host::Host>,
    request: ide_core::RequestId,
    doc: ide_core::DocId,
    pos: ide_core::Pos,
) -> impl std::future::Future<Output = ide_core::IdeResult<Option<Vec<SpringAopTarget>>>> + Send {
    let host = Arc::clone(host);
    async move { ide_host::ops::lsp::lsp_spring_aop_advised(&host, WindowRegistry::MAIN, request, doc, pos).await }
}

/// The event the server's `java-analyzer/springAopMarkersChanged` notification
/// arrives as (the handler emits it with this kind).
pub fn is_aop_refresh(event: &IdeEvent) -> bool {
    matches!(event, IdeEvent::LspRefresh { kind: ide_core::event::LspRefreshKind::SpringAopMarkers, .. })
}

/// The AOP gutter provider (the npm provider's shape): one icon per placed
/// marker's row, the SVG by direction. The icons carry their own colours, so
/// the tint is a no-op mask white.
pub struct AopLineDecorations {
    marks: std::rc::Rc<std::cell::RefCell<Vec<PlacedAopMarker>>>,
}

impl AopLineDecorations {
    pub fn new(marks: std::rc::Rc<std::cell::RefCell<Vec<PlacedAopMarker>>>) -> Self {
        Self { marks }
    }
}

impl LineDecorationProvider for AopLineDecorations {
    fn line_decorations(&self, rows: std::ops::Range<usize>, _cx: &gpui_kit::App) -> Vec<LineDecoration> {
        self.marks
            .borrow()
            .iter()
            .filter(|mark| rows.contains(&mark.row))
            .map(|mark| {
                let white = gpui_kit::gpui::Hsla { h: 0., s: 0., l: 1., a: 1. };
                LineDecoration::new(mark.row).with_gutter_icon(aop_icon_path(&mark.marker), white)
            })
            .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::{Pos, Range};

    // springAopGutter.test.ts's SOURCE: an aspect whose before() advises two
    // methods, a service whose place() has two advices and cancel() one.
    const SOURCE: &str = "@Aspect\nclass AuditAspect {\n  @Before(\"execution(* Service.place(..))\")\n  void before() {}\n}\nclass Service {\n  void place() {}\n  void cancel() {}\n}\n";

    fn target(
        path: &str,
        line: u32,
        label: &str,
        kind: Option<SpringAopAdviceKind>,
        order: Option<i32>,
    ) -> SpringAopTarget {
        SpringAopTarget {
            location: ide_core::Location::file(path.into(), Range::new(Pos::new(line, 6), Pos::new(line, 10))),
            label: label.to_string(),
            advice_kind: kind,
            order,
        }
    }

    fn marker(
        line: u32,
        col: u32,
        name: &str,
        direction: SpringAopDirection,
        targets: Vec<SpringAopTarget>,
        count: u32,
    ) -> SpringAopMarker {
        SpringAopMarker {
            range: Range::new(Pos::new(line, col), Pos::new(line, col + name.len() as u32)),
            name: name.to_string(),
            direction,
            target_count: count,
            targets,
        }
    }

    #[test]
    fn places_one_marker_per_kept_row() {
        // placeAopMarkers: unsorted in, line order out; a toAdvice marker
        // with no targets, a toAdvised one with no count and a row past the
        // text's end draw nothing (the TS test's three dropped markers).
        let before = target("/p/AuditAspect.java", 3, "before", Some(SpringAopAdviceKind::Before), Some(1));
        let around = target("/p/TimingAspect.java", 4, "timed", Some(SpringAopAdviceKind::Around), None);
        let markers = vec![
            marker(6, 7, "place", SpringAopDirection::ToAdvice, vec![around.clone(), before], 2),
            marker(3, 7, "before", SpringAopDirection::ToAdvised, vec![], 2),
            marker(2, 20, "unmatched", SpringAopDirection::ToAdvice, vec![], 0),
            marker(4, 4, "muted", SpringAopDirection::ToAdvised, vec![], 0),
            marker(99, 0, "gone", SpringAopDirection::ToAdvised, vec![], 1),
        ];
        let placed = placed_aop_markers(SOURCE, &markers);
        // The TS gutter orders icons by line; the placement keeps document
        // order of the server's answer only where lines allow.
        let rows: Vec<usize> = placed.iter().map(|p| p.row).collect();
        assert_eq!(rows, vec![3, 6]);
        assert_eq!(placed[0].marker.direction, SpringAopDirection::ToAdvised);
        assert_eq!(placed[1].marker.direction, SpringAopDirection::ToAdvice);
        assert_eq!(aop_icon_path(&placed[0].marker), "icons/spring-aop-to-advised.svg");
        assert_eq!(aop_icon_path(&placed[1].marker), "icons/spring-aop-to-advice.svg");
    }

    #[test]
    fn advice_position_follows_the_line_not_the_answered_range() {
        // advicePosition: the icon's line names the advice, not the range
        // the server answered for; a renamed advice answers None.
        assert_eq!(advice_position(SOURCE, 3, "before"), Some(Pos::new(3, 7)));
        assert_eq!(advice_position(SOURCE, 6, "place"), Some(Pos::new(6, 7)));
        assert_eq!(advice_position(SOURCE, 3, "later"), None);
        assert_eq!(advice_position(SOURCE, 99, "before"), None);
    }

    #[test]
    fn icon_assets_serve_both_directions() {
        assert!(aop_icon_bytes("icons/spring-aop-to-advice.svg").is_some());
        assert!(aop_icon_bytes("icons/spring-aop-to-advised.svg").is_some());
        assert!(aop_icon_bytes("icons/circle-play.svg").is_none());
    }
}
