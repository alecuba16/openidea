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
    Query { filter: SymbolFilter },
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
        }
    }

    fn spawn_query(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let filter = match &self.source {
            PickerSource::Query { filter } => *filter,
            PickerSource::Rows(_) => return,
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
                        .child(
                            div()
                                .id("nav-picker-query")
                                .flex_none()
                                .p(px(spacing.one_half))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(input),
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
}
