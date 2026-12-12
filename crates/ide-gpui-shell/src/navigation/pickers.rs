//! Navigation pickers: navigate.recentLocations, navigate.fileStructure,
//! navigate.gotoClass and navigate.gotoSymbol — one popup list over the
//! search-everywhere row shapes, opened with a pre-filled data set or a
//! live symbol query (RecentLocations.tsx, FileStructurePopup.tsx,
//! SearchEverywhere with a single category).

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{AnyElement, App, Entity, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::OutlineItem;
use ide_core::SymbolKind;
use ide_gpui::platform::i18n;
use ide_index::SymbolFilter;
use std::path::PathBuf;

/// Popup width and top anchor, the SE panel's geometry (SearchEverywhere
/// popup width 640, top position).
const PANEL_WIDTH: f32 = 560.0;
const PANEL_MAX_HEIGHT: f32 = 460.0;
const PANEL_TOP: f32 = 72.0;
const ROW_HEIGHT: f32 = 24.0;

/// What a picker row points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerRow {
    pub name: String,
    /// Location detail right of the name: symbol kind or the file's tail.
    pub detail: String,
    pub path: PathBuf,
    pub line: u32,
    pub col: u32,
}

/// The popup's data source: rows handed over at open (recent locations,
/// file structure) or a live query over the index (goto class/symbol).
pub enum PickerSource {
    Rows(Vec<PickerRow>),
    Query {
        filter: SymbolFilter,
    },
    /// File Structure: the outline tree with the view-filter toggles
    /// (FileStructurePopup.tsx). Rows regenerate from the outline whenever
    /// the query or a checkbox moves.
    Structure {
        items: Vec<OutlineItem>,
        path: PathBuf,
        fields: bool,
        non_public: bool,
        inherited: bool,
        narrow_down: bool,
    },
}

/// What the shell learns: a pick (open at the location) or the close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerEvent {
    Accepted { path: PathBuf, line: u32, col: u32 },
    Closed,
}

impl EventEmitter<PickerEvent> for NavPickerOverlay {}

pub struct NavPickerOverlay {
    theme: IslandsTheme,
    title: &'static str,
    source: PickerSource,
    /// Filtered rows for the current query.
    rows: Vec<PickerRow>,
    /// File Structure only: match flags per shown row (filterOutline's
    /// matches map) and whether the list is narrowed.
    structure_matched: Vec<bool>,
    structure_narrowed: bool,
    query_input: Entity<InputState>,
    selected: usize,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

/// The kinds gotoClass keeps (ide-index SymbolFilter::Types doc: classes,
/// interfaces, structs, enums, traits, type aliases).
fn is_type_kind(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::Class | SymbolKind::Interface | SymbolKind::Struct | SymbolKind::Enum | SymbolKind::Trait
    )
}

/// Prefix filter over rows: case-insensitive substring on name (the SE
/// popup's plain contains).
pub fn filter_rows(rows: &[PickerRow], query: &str) -> Vec<PickerRow> {
    let query = query.trim();
    if query.is_empty() {
        return rows.to_vec();
    }
    rows.iter().filter(|r| r.name.to_lowercase().contains(&query.to_lowercase())).cloned().collect()
}

impl NavPickerOverlay {
    pub fn new(title: &'static str, source: PickerSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query_input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.selected = 0;
                this.refresh_rows(cx);
            }
        })
        .detach();
        let mut overlay = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            title,
            source,
            rows: Vec::new(),
            structure_matched: Vec::new(),
            structure_narrowed: false,
            query_input,
            selected: 0,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
        };
        overlay.refresh_rows(cx);
        overlay
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.query_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn query(&self, cx: &App) -> String {
        self.query_input.read(cx).value().to_string()
    }

    /// Live symbol query (gotoClass/gotoSymbol); the shell opens the popup
    /// pre-filled through [`PickerSource::Query`].
    fn refresh_rows(&mut self, cx: &mut Context<Self>) {
        match &self.source {
            PickerSource::Rows(rows) => self.rows = filter_rows(rows, &self.query(cx)),
            PickerSource::Query { .. } => self.spawn_query(cx),
            PickerSource::Structure { .. } => self.refresh_structure(cx),
        }
    }

    /// The outline through applyViewFilter (StructureView.tsx:361), then
    /// speed search: without narrowDown every row stays and matches carry
    /// on; with it only matches and their ancestors survive
    /// (filterOutline's walk, outline.ts:159).
    fn refresh_structure(&mut self, cx: &mut Context<Self>) {
        let PickerSource::Structure { items, path, fields, non_public, narrow_down, .. } = &self.source else {
            return;
        };
        let mut filtered = Vec::new();
        crate::structure::apply_view_filter(items, *fields, *non_public, &mut filtered);
        let query = self.query(cx);
        let trimmed = query.trim();
        self.structure_narrowed = *narrow_down && !trimmed.is_empty();
        self.structure_matched.clear();
        self.rows = Vec::new();
        if self.structure_narrowed {
            narrow_outline(&filtered, path, &trimmed.to_lowercase(), &mut self.rows, &mut self.structure_matched);
        } else {
            flatten_nodes(&filtered, path, &mut self.rows);
            if !trimmed.is_empty() {
                let q = trimmed.to_lowercase();
                self.structure_matched = self.rows.iter().map(|r| r.name.to_lowercase().contains(&q)).collect();
            }
        }
        self.selected = 0;
        cx.notify();
    }

    /// The popup toolbar's checkboxes (FileStructurePopup's popupOptions
    /// group); a click keeps the row list in step with the new state.
    fn toggle_structure(&mut self, key: &'static str, _window: &mut Window, cx: &mut Context<Self>) {
        let PickerSource::Structure { fields, non_public, inherited, narrow_down, .. } = &mut self.source else {
            return;
        };
        match key {
            "structure.showFields" => *fields = !*fields,
            "structure.showNonPublic" => *non_public = !*non_public,
            "structure.showInherited" => *inherited = !*inherited,
            "structure.narrowDown" => *narrow_down = !*narrow_down,
            _ => {}
        }
        self.refresh_structure(cx);
    }

    fn spawn_query(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let filter = match &self.source {
            PickerSource::Query { filter } => *filter,
            PickerSource::Rows(_) | PickerSource::Structure { .. } => return,
        };
        let spawn = crate::search_everywhere::spawn_find_symbols_filtered(cx, query.clone(), filter);
        let live = query.clone();
        cx.spawn(async move |this, cx| {
            let result = spawn.await.unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |this: &mut Self, cx| {
                // Stale fold: a newer query owns the list.
                if this.query(cx) != live {
                    return;
                }
                this.rows = result.map(|matches| this.symbol_rows(&matches, filter)).unwrap_or_default();
                this.selected = 0;
                cx.notify();
            });
        })
        .detach();
    }

    fn symbol_rows(&self, matches: &[ide_index::SymbolMatch], filter: SymbolFilter) -> Vec<PickerRow> {
        matches
            .iter()
            .filter(|m| match filter {
                SymbolFilter::All => true,
                SymbolFilter::Types => is_type_kind(m.kind),
            })
            .map(|m| PickerRow {
                name: m.name.clone(),
                detail: crate::search_everywhere::kind_label(m.kind).to_string(),
                path: m.path.as_ref().to_path_buf(),
                line: m.range.start.line,
                col: m.range.start.col,
            })
            .collect()
    }

    fn accept(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(self.selected) else {
            cx.emit(PickerEvent::Closed);
            return;
        };
        cx.emit(PickerEvent::Accepted { path: row.path.clone(), line: row.line, col: row.col });
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let len = self.rows.len();
        match event.keystroke.key.as_ref() {
            "escape" => {
                cx.stop_propagation();
                // The first Esc clears the filter, the next closes
                // (FileStructureDialog onKeyDown, StructureView.tsx:450).
                if matches!(self.source, PickerSource::Structure { .. }) && !self.query(cx).trim().is_empty() {
                    let input = self.query_input.clone();
                    input.update(cx, |state, cx| state.set_value(String::new(), window, cx));
                    return;
                }
                cx.emit(PickerEvent::Closed);
            }
            "enter" => {
                cx.stop_propagation();
                self.accept(window, cx);
            }
            "up" => {
                cx.stop_propagation();
                if len > 0 {
                    self.selected = (self.selected + len - 1) % len;
                    cx.notify();
                }
            }
            "down" => {
                cx.stop_propagation();
                if len > 0 {
                    self.selected = (self.selected + 1) % len;
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// One popup checkbox, the branch form's CheckBox shape
    /// (vcs/branches.rs:2094): a real tab stop with a check glyph.
    fn structure_checkbox(
        &self,
        id: &'static str,
        label: String,
        checked: bool,
        key: &'static str,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        div()
            .id(id)
            .role(Role::CheckBox)
            .tab_index(0)
            .aria_label(label.clone())
            .flex()
            .items_center()
            .gap(px(spacing.half))
            .when(checked, |s| {
                s.child(
                    Label::new("✓")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.accent()),
                )
            })
            .child(
                Label::new(label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.toggle_structure(key, window, cx);
            }))
    }

    fn row(&self, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let active = idx == self.selected;
        let row = self.rows[idx].clone();
        div()
            .id(SharedString::from(format!("picker-row-{idx}")))
            .role(Role::ListItem)
            .aria_label(format!("{} {}", row.name, row.detail))
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .when(active, |s| s.bg(theme.palette.bg_tab_selected))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.selected = idx;
                this.accept(window, cx);
            }))
            .child(
                Label::new(row.name.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() }),
            )
            .child(
                div().flex_1().min_w_0().overflow_hidden().child(
                    Label::new(row.detail.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            )
            .into_any_element()
    }
}

/// filterOutline's walk with narrow (outline.ts:159): a node survives when
/// it or any descendant matches; rows and their match flags come out in
/// tree order. Plain data, unit-testable.
fn narrow_outline(
    items: &[OutlineItem],
    path: &std::path::Path,
    q: &str,
    rows: &mut Vec<PickerRow>,
    matched: &mut Vec<bool>,
) -> bool {
    let mut any = false;
    for item in items {
        let hit = item.name.to_lowercase().contains(q);
        let before = rows.len();
        let child_any = narrow_outline(&item.children, path, q, rows, matched);
        if hit || child_any {
            rows.insert(
                before,
                PickerRow {
                    name: item.name.clone(),
                    detail: crate::search_everywhere::kind_label(item.kind).to_string(),
                    path: path.to_path_buf(),
                    line: item.selection_range.start.line,
                    col: item.selection_range.start.col,
                },
            );
            matched.insert(before, hit);
            any = true;
        }
    }
    any
}

/// flatten_outline's PickerRow shape (structure/mod.rs:214): depth-first,
/// kind label as the row detail. Plain data, unit-testable.
fn flatten_nodes(items: &[OutlineItem], path: &std::path::Path, out: &mut Vec<PickerRow>) {
    for item in items {
        out.push(PickerRow {
            name: item.name.clone(),
            detail: crate::search_everywhere::kind_label(item.kind).to_string(),
            path: path.to_path_buf(),
            line: item.selection_range.start.line,
            col: item.selection_range.start.col,
        });
        flatten_nodes(&item.children, path, out);
    }
}

impl Render for NavPickerOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let height = PANEL_MAX_HEIGHT.min(window.bounds().size.height.as_f32() * 0.7);
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - PANEL_WIDTH) / 2.0).max(0.0);
        let input = self.query_input.clone();
        div()
            .id("nav-picker-overlay")
            .aria_label(tx.tx(self.title, &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PickerEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("nav-picker-anchor").absolute().left(px(left)).top(px(PANEL_TOP)).child(
                    div()
                        .id("nav-picker-panel")
                        .w(px(PANEL_WIDTH))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .bg(theme.palette.bg_popup)
                        .border_1()
                        .border_color(theme.hairline())
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .overflow_hidden()
                        .shadow_lg()
                        .child(
                            div()
                                .id("nav-picker-header")
                                .flex()
                                .flex_none()
                                .items_center()
                                .px(px(spacing.one_half))
                                .h(px(28.0))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(
                                    Label::new(tx.tx(self.title, &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme.ink()),
                                ),
                        )
                        .when(matches!(self.source, PickerSource::Structure { .. }), |panel| {
                            // FileStructureDialog's popupToolbar: the checkbox
                            // group, then the View Options menu
                            // (StructureView.tsx:520-560). A click re-derives the
                            // rows from the toggled state.
                            let PickerSource::Structure { fields, non_public, inherited, narrow_down, .. } =
                                &self.source
                            else {
                                unreachable!()
                            };
                            let (show_fields, show_non_public, show_inherited) = (fields, non_public, inherited);
                            panel.child(
                                div()
                                    .id("nav-picker-structure-toolbar")
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_between()
                                    .px(px(spacing.two))
                                    .h(px(30.0))
                                    .border_b_1()
                                    .border_color(theme.hairline())
                                    .child(
                                        div()
                                            .id("nav-picker-structure-options")
                                            .role(Role::Group)
                                            .aria_label(tx.tx("Structure actions", &[]))
                                            .flex()
                                            .items_center()
                                            .gap(px(spacing.three))
                                            .child(self.structure_checkbox(
                                                "nav-picker-show-fields",
                                                tx.tx("Show fields", &[]),
                                                *show_fields,
                                                "structure.showFields",
                                                cx,
                                            ))
                                            .child(self.structure_checkbox(
                                                "nav-picker-show-non-public",
                                                tx.tx("Show non-public", &[]),
                                                *show_non_public,
                                                "structure.showNonPublic",
                                                cx,
                                            ))
                                            .child(self.structure_checkbox(
                                                "nav-picker-show-inherited",
                                                tx.tx("Show inherited members", &[]),
                                                *show_inherited,
                                                "structure.showInherited",
                                                cx,
                                            )),
                                    )
                                    .child(self.structure_checkbox(
                                        "nav-picker-narrow-down",
                                        tx.tx("Narrow down on typing", &[]),
                                        *narrow_down,
                                        "structure.narrowDown",
                                        cx,
                                    )),
                            )
                        })
                        .child(
                            div()
                                .id("nav-picker-query")
                                .flex()
                                .flex_none()
                                .items_center()
                                .p(px(spacing.one_half))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(input)
                                // Highlight mode keeps every row; the status
                                // flags a query with no hit
                                // (filterStatus, StructureView.tsx:577).
                                .when(
                                    matches!(self.source, PickerSource::Structure { .. })
                                        && !self.structure_narrowed
                                        && !self.structure_matched.is_empty()
                                        && !self.structure_matched.iter().any(|m| *m),
                                    |row| {
                                        row.child(
                                            Label::new(tx.tx("No matches", &[]))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small))
                                                .text_color(theme.ink_faint()),
                                        )
                                    },
                                ),
                        )
                        .child(
                            div()
                                .id("nav-picker-list")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(&self.list_scroll)
                                .py(px(spacing.one))
                                .when(self.rows.is_empty(), |list| {
                                    list.child(
                                        div().id("nav-picker-empty").px(px(spacing.two)).child(
                                            Label::new(tx.tx("No matches", &[]))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_ui))
                                                .text_color(theme.ink_faint()),
                                        ),
                                    )
                                })
                                .children(
                                    self.rows.iter().enumerate().map(|(idx, _)| self.row(idx, cx)).collect::<Vec<_>>(),
                                ),
                        ),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, path: &str) -> PickerRow {
        PickerRow { name: name.into(), detail: "class".into(), path: PathBuf::from(path), line: 3, col: 0 }
    }

    #[test]
    fn filter_rows_empty_query_passes_all() {
        let rows = vec![row("alpha", "a.rs"), row("beta", "b.rs")];
        assert_eq!(filter_rows(&rows, "").len(), 2);
        assert_eq!(filter_rows(&rows, "   ").len(), 2);
    }

    #[test]
    fn filter_rows_case_insensitive_substring() {
        let rows = vec![row("alphaFunc", "a.rs"), row("beta", "b.rs")];
        let filtered = filter_rows(&rows, "ALPH");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "alphaFunc");
        assert!(filter_rows(&rows, "zeta").is_empty());
    }

    #[test]
    fn type_kinds_cover_the_class_family() {
        assert!(is_type_kind(SymbolKind::Class));
        assert!(is_type_kind(SymbolKind::Interface));
        assert!(is_type_kind(SymbolKind::Struct));
        assert!(is_type_kind(SymbolKind::Enum));
        assert!(is_type_kind(SymbolKind::Trait));
        assert!(!is_type_kind(SymbolKind::Function));
        assert!(!is_type_kind(SymbolKind::Method));
        assert!(!is_type_kind(SymbolKind::Field));
    }

    use ide_core::{Pos, Range};

    fn outline(name: &str, kind: SymbolKind, line: u32, children: Vec<OutlineItem>) -> OutlineItem {
        OutlineItem {
            name: name.to_owned(),
            detail: None,
            kind,
            range: Range::new(Pos::new(line, 0), Pos::new(line + 10, 0)),
            selection_range: Range::new(Pos::new(line, 0), Pos::new(line, name.len() as u32)),
            children,
            visibility: None,
            implements: None,
            self_type: None,
            flavor: None,
        }
    }

    #[test]
    fn structure_filter_and_narrow_match_filteroutline() {
        let items = vec![
            outline(
                "Shell",
                SymbolKind::Struct,
                0,
                vec![
                    outline("open_menu", SymbolKind::Method, 2, vec![]),
                    outline("size", SymbolKind::Field, 8, vec![]),
                ],
            ),
            outline("main", SymbolKind::Function, 20, vec![]),
        ];
        let path = PathBuf::from("/p/shell.rs");

        // No query: the whole tree, depth-first.
        let mut rows = Vec::new();
        flatten_nodes(&items, &path, &mut rows);
        assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Shell", "open_menu", "size", "main"]);
        assert!(rows.iter().all(|r| r.path == path && r.detail == "method" || r.name != "open_menu"));

        // narrowDown: matches keep their ancestors, in tree order
        // (filterOutline's walk, outline.ts:159).
        let mut rows = Vec::new();
        let mut matched = Vec::new();
        assert!(narrow_outline(&items, &path, "open", &mut rows, &mut matched));
        assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Shell", "open_menu"]);
        assert_eq!(matched, [false, true]);

        // A parent hit keeps its children.
        let mut rows = Vec::new();
        let mut matched = Vec::new();
        assert!(narrow_outline(&items, &path, "sh", &mut rows, &mut matched));
        assert_eq!(rows[0].name, "Shell");
        assert!(matched[0]);

        // No hit at all: nothing kept, no match flags.
        let mut rows = Vec::new();
        let mut matched = Vec::new();
        assert!(!narrow_outline(&items, &path, "zzz", &mut rows, &mut matched));
        assert!(rows.is_empty());
        assert!(matched.is_empty());
    }

    #[test]
    fn structure_checkboxes_drive_the_view_filter() {
        let items = vec![outline(
            "Shell",
            SymbolKind::Struct,
            0,
            vec![outline("size", SymbolKind::Field, 2, vec![]), outline("hidden", SymbolKind::Method, 8, vec![])],
        )];
        let mut filtered = Vec::new();
        // Show fields off: applyViewFilter drops the field (outline.ts:121).
        crate::structure::apply_view_filter(&items, false, true, &mut filtered);
        let mut rows = Vec::new();
        flatten_nodes(&filtered, &PathBuf::from("/p/a.rs"), &mut rows);
        assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Shell", "hidden"]);
    }
}
