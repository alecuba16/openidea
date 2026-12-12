//! The table Data dialog, the shell port of `DataView.tsx` over
//! `data.rs`'s `TableDataEditor` (B8's surface): one page of rows in the
//! B1 grid with a toolbar (filter, pager, Submit / Revert), the pending
//! edits model drives. The pane owns no host state: fetch and submit hop
//! the host runtime and fold back through `loaded`/`failed`; the shell
//! owns the dialog's lifecycle (the tree's `OpenTableData` event).

use super::data::{self, PendingEdits, TableDataEditor, TableViewState};
use super::grid::GridModel;
use super::model::GridData;
use crate::notifications;
use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::table::TableEvent;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::gpui::{AnyElement, App, Div, KeyDownEvent, Stateful};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, EventEmitter, FocusHandle, ParentElement, Render, Styled, Task, Window, div, px};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_host::Host;
use std::sync::Arc;

/// How the dialog tells the shell it is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataViewEvent {
    /// Escape or the close button; focus returns to the shell.
    Closed,
}

/// DataView.tsx's dialog over one table: the header carries the table
/// name, the toolbar the filter field and pager, the body the grid, and
/// the footer Submit Changes / Revert while edits are pending.
pub struct TableDataView {
    theme: IslandsTheme,
    editor: TableDataEditor,
    grid: Entity<GridModel>,
    grid_id: u64,
    next_grid_id: u64,
    filter_input: Entity<InputState>,
    focus: FocusHandle,
    notice: Option<String>,
    /// The page load in flight (fetch's request id rides `editor`).
    _load: Option<Task<()>>,
    /// The submit in flight.
    _submit: Option<Task<()>>,
    editable: bool,
}

impl EventEmitter<DataViewEvent> for TableDataView {}

impl TableDataView {
    /// The dialog for `source`/`schema`/`table`; the first page load
    /// starts at once (DataView's mount read).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        host: Arc<Host>,
        source: &ide_db::DataSource,
        schema: &str,
        table: &str,
        catalog: Option<&str>,
        state: TableViewState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let editor = TableDataEditor::new(&source.id, schema, table, catalog, state);
        let filter_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(editor.state.filter_text.clone(), window, cx);
            s
        });
        let focus = cx.focus_handle();
        let editable = data::table_editable(catalog, Some(source));
        let mut view = Self {
            theme,
            grid: cx.new(|_| GridModel::new(GridData::default())),
            grid_id: 0,
            next_grid_id: 1,
            filter_input,
            focus,
            notice: data::read_only_notice(catalog, Some(source), 0).map(str::to_owned),
            editor,
            _load: None,
            _submit: None,
            editable,
        };
        view.request_page(host, window, cx);
        view
    }

    /// The shell remembers view state per table key on close
    /// (TableEditor.tsx:62); the key mirrors `open_table_data`.
    pub fn state_key(&self) -> (String, String, String) {
        (self.editor.source.clone(), self.editor.schema.clone(), self.editor.table.clone())
    }

    pub fn view_state(&self) -> crate::database::data::TableViewState {
        self.editor.state.clone()
    }

    /// One page read (TableEditor.tsx:130): the request id rides the
    /// editor's `loading`, the response folds into `loaded`.
    fn request_page(&mut self, host: Arc<Host>, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(request) = self.editor.fetch() else { return };
        let catalog = self.editor.catalog.clone();
        let id = self.editor.source.clone();
        let schema = self.editor.schema.clone();
        let table = self.editor.table.clone();
        let filter = self.editor.state.filter.clone();
        let sort = self.editor.state.sort.clone();
        let offset = self.editor.state.offset;
        let limit = self.editor.state.limit;
        let runtime = host.runtime.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    data::host::table_page(
                        &host,
                        catalog,
                        id,
                        schema,
                        table,
                        Some(filter).filter(|f| !f.is_empty()),
                        sort,
                        offset,
                        limit,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            let _ = request;
            let _ = this.update_in(cx, |view, _window, cx| match result {
                Ok(page) => {
                    view.editor.loaded(page);
                    view.refresh_grid(_window, cx);
                }
                Err(e) => view.editor.failed(e.to_string()),
            });
        }));
    }

    /// Re-keys the grid entity over the loaded page so the kit table
    /// state never carries stale rows.
    fn refresh_grid(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = &self.editor.page else { return };
        self.grid_id = self.next_grid_id;
        self.next_grid_id += 1;
        let grid = GridData::from_query_result(&page.page.result);
        let editable = self.editable;
        let loaded = page.loaded;
        self.grid = cx.new(|_| GridModel::new(grid));
        // Grid.tsx:414-440: a double-click opens the in-place editor on
        // an editable loaded cell; the input's Enter commits into the
        // pending edits, Escape cancels (the dialog's key handler).
        let table = self.grid.update(cx, |model, cx| model.table(self.grid.clone(), window, cx));
        cx.subscribe_in(&table, window, move |view, _, event: &TableEvent, window, cx| {
            if !editable {
                return;
            }
            if let TableEvent::DoubleClickedCell(row, col) = event
                && *row < loaded
            {
                let grid = view.grid.clone();
                view.grid.update(cx, |model, cx| model.start_editing(*row, *col, window, cx));
                // The new input's Enter commits (Grid.tsx:386-405).
                let Some(editing) = grid.read(cx).editing().map(|e| e.input.clone()) else { return };
                cx.subscribe_in(&editing, window, move |view, _state, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        let committed = view.grid.update(cx, |model, cx| model.commit_editing(cx));
                        if let Some((row, col, value)) = committed {
                            view.editor.edit_cell(row, col, value);
                            cx.notify();
                        }
                    }
                })
                .detach();
            }
        })
        .detach();
        cx.notify();
    }

    /// Submit Changes (TableEditor.tsx:248): the pending edits as DML in
    /// one transaction; a success reloads the page.
    fn submit_edits(&mut self, host: Arc<Host>, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.source_of(cx) else { return };
        let edits = self.editor.row_edits(Some(&source));
        if edits.is_empty() {
            return;
        }
        let id = self.editor.source.clone();
        let schema = self.editor.schema.clone();
        let table = self.editor.table.clone();
        let runtime = host.runtime.clone();
        let reload_host = host.clone();
        self._submit = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { data::host::apply_edits(&reload_host, id, schema, table, edits).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(n) => {
                        let title = view.editor.changed_title(n, cx);
                        notifications::notify(notifications::NotificationLevel::Info, &title, None);
                        view.editor.edits = PendingEdits::default();
                        view.request_page(host.clone(), window, cx);
                    }
                    Err(_e) => {
                        let title = view.editor.not_submitted_title(cx);
                        notifications::notify(notifications::NotificationLevel::Error, &title, None);
                    }
                }
                cx.notify();
            });
        }));
    }

    /// The source row of the editor's id (the shell's seeded store);
    /// read-only tables submit nothing, so `None` only skips the call.
    fn source_of(&self, _cx: &App) -> Option<ide_db::DataSource> {
        None
    }

    /// Revert (TableEditor.tsx's toolbar): the pending edits drop.
    fn revert(&mut self, cx: &mut Context<Self>) {
        self.editor.revert();
        cx.notify();
    }

    fn page_move(&mut self, forward: bool, host: Arc<Host>, window: &mut Window, cx: &mut Context<Self>) {
        let moved = if forward { self.editor.next_page() } else { self.editor.previous_page() };
        if moved {
            self.request_page(host, window, cx);
        }
    }

    /// The toolbar row: the filter field, the pager's moves and count,
    /// then Submit / Revert while edits are pending.
    fn toolbar(&mut self, host: Arc<Host>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let window_text = self.editor.page_window_text(&|key, params| t.tx(key, params));
        let rows = self.editor.page.as_ref().map(|p| p.loaded).unwrap_or(0);
        let dirty = self.editor.dirty();
        let busy = self.editor.loading();
        let pager_prev = !busy && self.editor.state.offset > 0;
        let pager_next = !busy && self.editor.page.as_ref().is_some_and(|p| p.has_more);
        let host_prev = host.clone();
        let host_next = host.clone();
        let host_submit = host.clone();
        let filter_input = self.filter_input.clone();
        div()
            .id("data-view-toolbar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .h(px(30.0))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                div().id("data-view-filter").w(px(180.0)).child(Input::new(&filter_input).h(px(24.0)).bordered(true)),
            )
            .child(
                div().id("data-view-pager").flex().items_center().gap(px(spacing.one)).child(
                    Label::new(window_text)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint()),
                ),
            )
            .child(Button::new("data-view-prev").label(t.tx("Previous", &[])).small().disabled(!pager_prev).on_click(
                cx.listener(move |view, _e, window, cx| {
                    view.page_move(false, host_prev.clone(), window, cx);
                }),
            ))
            .child(Button::new("data-view-next").label(t.tx("Next", &[])).small().disabled(!pager_next).on_click(
                cx.listener(move |view, _e, window, cx| {
                    view.page_move(true, host_next.clone(), window, cx);
                }),
            ))
            // Grid's Copy Rows as CSV over the loaded page (db.copyRowsAsCsv,
            // client-side per the W9-5 slice): the page as CSV onto the
            // clipboard.
            .child(
                Button::new("data-view-copy-csv")
                    .label(t.tx("Copy Rows as CSV", &[]))
                    .small()
                    .disabled(busy || rows == 0)
                    .on_click(cx.listener(|view, _e, _window, cx| {
                        let Some(page) = view.editor.page.clone() else { return };
                        let csv = data::page_as_csv(&page.names, &page.page.result.rows);
                        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(csv));
                    })),
            )
            .child(
                div().id("data-view-count").ml_auto().child(
                    Label::new(format!("{rows}"))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_secondary()),
                ),
            )
            .when(dirty, |row| {
                let row = if self.editable {
                    row.child(
                        Button::new("data-view-submit").label(t.tx("Submit Changes", &[])).small().primary().on_click(
                            cx.listener(move |view, _e, window, cx| {
                                view.submit_edits(host_submit.clone(), window, cx);
                            }),
                        ),
                    )
                } else {
                    row
                };
                row.child(
                    Button::new("data-view-revert")
                        .label(t.tx("Revert", &[]))
                        .small()
                        .on_click(cx.listener(|view, _e, _, cx| view.revert(cx))),
                )
            })
    }
}

impl Render for TableDataView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let host = ipc::host(cx).clone();
        // The filter field commits on Enter (DataView's Reload). The
        // subscription is re-armed each render like the kit's own input
        // wiring; PressEnter dedupes by the value change.
        let filter_input = self.filter_input.clone();
        cx.subscribe_in(&filter_input, window, move |view, _state, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let text = view.filter_input.read(cx).value().to_string();
                view.editor.state.filter_text = text;
                if view.editor.apply_filter() {
                    view.request_page(ipc::host(cx).clone(), window, cx);
                }
            }
        })
        .detach();
        let t = i18n::text_catalogs(cx);
        let title = format!("{} ({})", self.editor.table, self.editor.schema);
        let body: AnyElement = if self.editor.loading() {
            div()
                .id("data-view-loading")
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(t.tx("Loading…", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element()
        } else if let Some(error) = &self.editor.error {
            div()
                .id("data-view-error")
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(error.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                )
                .into_any_element()
        } else {
            self.grid.clone().into_any_element()
        };
        div()
            .id("data-view-dialog")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|_view, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    let editing = _view.grid.read(cx).editing().is_some();
                    if editing {
                        // Grid.tsx:436 `cancel`: Escape closes the cell
                        // editor without committing, the dialog stays.
                        _view.grid.update(cx, |model, cx| model.cancel_editing(cx));
                        return;
                    }
                    cx.stop_propagation();
                    cx.emit(DataViewEvent::Closed);
                }
            }))
            .child(
                div()
                    .id("data-view-header")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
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
                        div().id("data-view-notice").ml_auto().child(
                            Label::new(self.notice.clone().map(|key| t.tx(&key, &[])).unwrap_or_default())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        ),
                    ),
            )
            .child(self.toolbar(host, cx))
            .child(div().id("data-view-body").flex_1().min_h_0().child(body))
    }
}
