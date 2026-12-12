//! Editor breadcrumbs, the code-structure strip above the editor
//! (StatusItems.tsx CodeBreadcrumbs): the symbol path at the caret
//! (class › method …), one button per segment, click navigates to the
//! symbol's selection range. The chain math is outline.ts symbolChain
//! (pure, unit-tested the same way); the feed is the pane's own
//! `doc_outline` ask on load and after edits, the same route the
//! Structure tool window and TS's document.ts outline refresh use.
//!
//! Paint follows the inline strips (find_strip.rs / merge_toolbar.rs):
//! --bg-editor with a --border-editor-tabs bottom edge, --fg-muted ink,
//! mono font at the code size. The last crumb carries the inactive
//! selection wash, EditorArea.module.css .crumbButton[aria-current].

use ide_core::text::{OutlineItem, Pos, Range};

/// outline.ts `before`: start at-or-before pos, end after it. Half-open
/// start comparisons: `start <= pos` and `pos < end` on (line, col) pairs.
fn before(a: &Pos, b: &Pos) -> bool {
    a.line < b.line || (a.line == b.line && a.col <= b.col)
}

fn encloses(range: &Range, pos: &Pos) -> bool {
    before(&range.start, pos) && !before(&range.end, pos)
}

/// outline.ts symbolChain: the items enclosing (line, col), outermost
/// first. Pure data in, plain Vec out.
pub fn symbol_chain(items: &[OutlineItem], line: u32, col: u32) -> Vec<&OutlineItem> {
    let pos = Pos::new(line, col);
    let mut out = Vec::new();
    let mut level: &[OutlineItem] = items;
    while let Some(hit) = level.iter().find(|item| encloses(&item.range, &pos)) {
        out.push(hit);
        level = &hit.children;
    }
    out
}

/// One crumb: the symbol's name plus where a click lands (its selection
/// range's start). Owned copy, the render paints it without borrowing
/// the outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crumb {
    pub name: String,
    pub detail: Option<String>,
    /// 0-based, `Position` semantics.
    pub line: u32,
    pub col: u32,
    pub last: bool,
    /// The segment's child count (StatusItems.tsx's `nav` test): a
    /// segment with siblings opens the children popup instead of
    /// navigating.
    pub children: usize,
}

/// The chain as paint-ready crumbs.
pub fn crumbs(chain: &[&OutlineItem]) -> Vec<Crumb> {
    let last = chain.len().saturating_sub(1);
    chain
        .iter()
        .enumerate()
        .map(|(i, item)| Crumb {
            name: item.name.clone(),
            detail: item.detail.clone(),
            line: item.selection_range.start.line,
            col: item.selection_range.start.col,
            last: i == last,
            children: item.children.len(),
        })
        .collect()
}

/// The strip's paint, called from the pane's render while the outline
/// holds a chain (the `find_strip::render_strip` shape). Clicks land in the
/// pane's goto through `cx.listener`; StatusItems.tsx:245-310's CrumbNav
/// opens a children popup per crumb instead when the segment has siblings
/// (`has_children`), so the click asks the pane for it first.
pub fn render_strip(
    crumbs: &[Crumb],
    theme: &crate::theme::IslandsTheme,
    cx: &mut gpui_kit::Context<crate::editor::EditorPane>,
) -> gpui_kit::AnyElement {
    use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
    use gpui_kit::component::{Selectable as _, Sizable};
    use gpui_kit::gpui::accesskit::Role;
    use gpui_kit::prelude::*;
    use gpui_kit::{SharedString, div, px};

    let p = &theme.palette;
    let s = crate::theme::IslandsTheme::SPACING;
    let ty = &crate::theme::IslandsTheme::TYPOGRAPHY;

    let buttons = crumbs.iter().enumerate().map(|(i, crumb)| {
        let line = crumb.line;
        let col = crumb.col;
        let has_children = crumb.children > 0;
        let mut button = Button::new(SharedString::from(format!("breadcrumb-{i}")))
            .label(crumb.name.clone())
            .xsmall()
            .compact()
            .custom(ButtonCustomVariant::new(cx).color(p.bg_editor.alpha(0.)).foreground(p.fg_muted))
            .on_click(cx.listener(
                move |pane: &mut crate::editor::EditorPane, event: &gpui_kit::gpui::ClickEvent, window, cx| {
                    if has_children {
                        pane.open_crumb_menu(i, event.position(), window, cx);
                    } else {
                        pane.goto_position(line, col, window, cx);
                    }
                    cx.stop_propagation();
                },
            ));
        if let Some(detail) = &crumb.detail {
            button = button.tooltip(detail.clone());
        }
        if crumb.last {
            button = button.selected(true);
        }
        if has_children {
            // StatusItems.tsx's aria-haspopup="listbox" equivalent the kit
            // exposes: the disclosure's expanded state, false until opened.
            button = button.aria_expanded(false);
        }
        button
    });

    div()
        .id("breadcrumbs")
        .role(Role::Toolbar)
        .aria_label(ide_gpui::platform::i18n::text_catalogs(cx).tx("Code breadcrumbs", &[]))
        .w_full()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(s.half))
        .px(px(s.two))
        .bg(p.bg_editor)
        .border_b_1()
        .border_color(p.border_editor_tabs)
        .font_family(ty.font_mono)
        .text_size(px(ty.fs_code))
        .children(buttons)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{crumbs, symbol_chain};
    use ide_core::text::{OutlineItem, Pos, Range, SymbolKind};

    fn item(name: &str, start: (u32, u32), end: (u32, u32), children: Vec<OutlineItem>) -> OutlineItem {
        OutlineItem {
            name: name.into(),
            detail: None,
            kind: SymbolKind::Method,
            range: Range { start: Pos::new(start.0, start.1), end: Pos::new(end.0, end.1) },
            selection_range: Range { start: Pos::new(start.0, start.1), end: Pos::new(end.0, end.1) },
            children,
            visibility: None,
            implements: None,
            self_type: None,
            flavor: None,
        }
    }

    #[test]
    fn chain_is_outermost_first_down_to_the_caret() {
        let items = vec![
            item("outer", (0, 0), (10, 0), vec![item("inner", (2, 4), (8, 4), vec![])]),
            item("free", (20, 0), (22, 0), vec![]),
        ];
        let names: Vec<&str> = symbol_chain(&items, 5, 0).iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["outer", "inner"]);
        let names: Vec<&str> = symbol_chain(&items, 21, 0).iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["free"]);
    }

    #[test]
    fn chain_is_empty_outside_every_symbol() {
        let items = vec![item("a", (0, 0), (2, 0), vec![])];
        assert!(symbol_chain(&items, 5, 0).is_empty());
    }

    #[test]
    fn crumbs_carry_the_selection_range_start_and_the_last_flag() {
        let items = vec![item("outer", (0, 0), (10, 0), vec![item("inner", (2, 4), (8, 4), vec![])])];
        let chain = symbol_chain(&items, 5, 0);
        let crumbs = crumbs(&chain);
        assert_eq!(crumbs.len(), 2);
        assert_eq!(crumbs[0].line, 0);
        assert!(!crumbs[0].last);
        assert_eq!((crumbs[1].line, crumbs[1].col), (2, 4));
        assert!(crumbs[1].last);
    }
}
