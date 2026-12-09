//! The Endpoints tool window's GPUI surface: the EndpointsView.tsx slice.
//! Filter menus (Module / Type / Framework), the search input, the grouped
//! rows, and the details pane with HTTP Client / Documentation tabs. The
//! refresh runs the backend's route-source scans and the parsers in
//! `model.rs`; `EndpointsToolWindowEvent` tells the shell what to open.

use super::model::{
    self, EndpointRow, EndpointState, FilterKind, default_host, endpoint_rows, filter_values, group_by_module,
    render_endpoint, visible_endpoints,
};
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Task, WeakEntity, Window, div, px,
};
use ide_core::{IdeEvent, RequestId};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Row height: --h-row (tokens.css:354), the structure window's density.
pub const ROW_HEIGHT: f32 = 24.0;

/// http.rs's refresh glyph (EndpointsHeaderActions' refresh icon).
const REFRESH_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 0 0-9-9 9 9 0 0 0-6.7 3.1L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9 9 0 0 0 6.7-3.1L21 16"/><path d="M16 16h5v5"/></svg>"#;

/// The details pane's tabs, DetailsTab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DetailsTab {
    Http,
    Docs,
}

/// Window events: a row wants the editor at its declaration, the generated
/// block should run, or it should open in the scratch HTTP file. The shell
/// owns the open, run and append paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EndpointsToolWindowEvent {
    GotoEndpoint {
        path: PathBuf,
        line: u32,
        col: u32,
    },
    /// Submit Request on the generated block (HttpClientTab's runRequest):
    /// the block's whole text, index 0, a fresh RequestId each call.
    SubmitRequest {
        text: String,
    },
    /// Open in Editor (appendGeneratedRequests): append the generated block
    /// to the scratch `generated-requests.http` and open it.
    OpenInEditor {
        text: String,
    },
}

pub struct EndpointsToolWindow {
    theme: IslandsTheme,
    state: EndpointState,
    /// Rows derived once per load, ids stable within one refresh.
    rows: Vec<EndpointRow>,
    /// The search query, SearchBar's input value.
    query: String,
    search_input: Entity<InputState>,
    hidden_modules: HashSet<String>,
    hidden_types: HashSet<String>,
    hidden_frameworks: HashSet<String>,
    selected: Option<String>,
    tab: DetailsTab,
    project_name: String,
    project_root: PathBuf,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    _load: Option<Task<()>>,
    _drain: Option<Task<()>>,
    _fs: Option<ipc::Subscription>,
    /// Wakes the drain on a backend file event.
    _notify: Arc<tokio::sync::Notify>,
}

impl EndpointsToolWindow {
    pub fn new(project_name: &str, project_root: &Path, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let notify = Arc::new(tokio::sync::Notify::new());
        let placeholder = i18n::text_catalogs(cx).tx("Search endpoints", &[]);
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe(&search_input, |pane, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                pane.query = state.read(cx).value().to_string();
                cx.notify();
            }
        })
        .detach();
        let mut pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            state: EndpointState::NotLoaded,
            rows: Vec::new(),
            query: String::new(),
            search_input,
            hidden_modules: HashSet::new(),
            hidden_types: HashSet::new(),
            hidden_frameworks: HashSet::new(),
            selected: None,
            tab: DetailsTab::Http,
            project_name: project_name.to_string(),
            project_root: project_root.to_path_buf(),
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            _load: None,
            _drain: None,
            _fs: None,
            _notify: notify.clone(),
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        pane.listen_host(cx, notify);
        pane.refresh(cx);
        pane
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The visible rows: the filter menus drop hidden values, then the
    /// query narrows what is left (useVisibleEndpoints).
    fn visible(&self) -> Vec<EndpointRow> {
        let modules = self.hidden_modules.clone();
        let types = self.hidden_types.clone();
        let frameworks = self.hidden_frameworks.clone();
        visible_endpoints(&self.rows, &self.query, &|v| modules.contains(v), &|v| types.contains(v), &|v| {
            frameworks.contains(v)
        })
    }

    /// `endpoints.refresh` and the show path: reloads every provider.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.state == EndpointState::Loading {
            return;
        }
        self.state = EndpointState::Loading;
        cx.notify();
        let host = ipc::host(cx);
        let root = self.project_root.clone();
        let name = self.project_name.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = load_endpoints(&host, &root, &name).await;
            let _ = this.update(cx, move |pane: &mut Self, cx| {
                match result {
                    Ok(entries) => {
                        pane.state = EndpointState::Loaded(entries.clone());
                        pane.rows = endpoint_rows(&entries);
                        pane.selected = None;
                    }
                    Err(e) => pane.state = EndpointState::Failed(e.message),
                }
                cx.notify();
            });
        }));
    }

    /// A backend file change may move a route: the same wake-and-refresh
    /// shape the structure window keeps on docPatched (a full rescan
    /// here; the per-file update is a later slice).
    fn listen_host(&mut self, cx: &mut Context<Self>, notify: Arc<tokio::sync::Notify>) {
        let notify_fs = notify.clone();
        let bus = cx.global::<ipc::EventBus>();
        self._fs = Some(bus.subscribe(
            WindowRegistry::MAIN,
            "fsChanged",
            Arc::new(move |_event: &IdeEvent| {
                notify_fs.notify_one();
            }),
        ));
        self._drain = Some(cx.spawn(async move |this, cx| {
            loop {
                notify.notified().await;
                let _ = this.update(cx, |pane: &mut Self, cx| pane.refresh(cx));
            }
        }));
    }

    /// The selected row, by id.
    fn current(&self) -> Option<&EndpointRow> {
        self.selected.as_ref().and_then(|id| self.rows.iter().find(|row| &row.id == id))
    }

    /// The filter menus' rows as kit popup items, checked per the hidden
    /// set (MenuItems.tsx: unchecked = filtered out). Each click routes
    /// back through the pane's toggle.
    fn filter_menu(
        weak: WeakEntity<Self>,
        kind: FilterKind,
        menu: PopupMenu,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let Some(pane) = weak.upgrade() else { return menu };
        let tx = i18n::text_catalogs(cx);
        let entries = filter_values(&pane.read(cx).rows, kind);
        let hidden = pane.read(cx).hidden_set(kind).clone();
        let mut menu = menu.accessibility_label(tx.tx(kind.label_key(), &[]));
        for entry in entries {
            let checked = !hidden.contains(&entry);
            let weak = weak.clone();
            menu = menu.item(PopupMenuItem::new(entry.clone()).checked(checked).on_click(move |_, _, cx| {
                weak.update(cx, |pane, cx| pane.toggle_filter(kind, &entry, cx)).ok();
            }));
        }
        menu
    }

    fn hidden_set(&self, kind: FilterKind) -> &HashSet<String> {
        match kind {
            FilterKind::Module => &self.hidden_modules,
            FilterKind::Type => &self.hidden_types,
            FilterKind::Framework => &self.hidden_frameworks,
        }
    }

    /// Toggles one value in a filter's hidden set (FilterBar's menu row).
    fn toggle_filter(&mut self, kind: FilterKind, entry: &str, cx: &mut Context<Self>) {
        let set = match kind {
            FilterKind::Module => &mut self.hidden_modules,
            FilterKind::Type => &mut self.hidden_types,
            FilterKind::Framework => &mut self.hidden_frameworks,
        };
        if !set.remove(entry) {
            set.insert(entry.to_string());
        }
        cx.notify();
    }

    fn submit_selected(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.current() else { return };
        let block = self.http_block(row);
        cx.emit(EndpointsToolWindowEvent::SubmitRequest { text: block });
    }

    fn open_in_editor_selected(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.current() else { return };
        let block = self.http_block(row);
        cx.emit(EndpointsToolWindowEvent::OpenInEditor { text: block });
    }

    /// The selected endpoint's HTTP Client request block (endpoints.ts
    /// renderEndpoint; the `server.port` lookup is a later slice, the dev
    /// host applies).
    fn http_block(&self, row: &EndpointRow) -> String {
        let e = model::EndpointEntry {
            method: row.method.clone(),
            framework: row.framework.clone(),
            handler: Some(row.target.clone()),
            url: row.path.clone(),
            controller: row.target_class.clone(),
            path: row.file.clone(),
            line: row.line,
            col: row.col,
            module: row.module.clone(),
        };
        render_endpoint(&e, default_host(&row.framework))
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_ref() {
            "down" => {
                self.move_selection(1, cx);
                cx.stop_propagation();
            }
            "up" => {
                self.move_selection(-1, cx);
                cx.stop_propagation();
            }
            "enter" => self.goto_selected(cx),
            "escape" if !self.query.is_empty() => {
                self.query.clear();
                cx.notify();
            }
            _ => {}
        }
    }

    fn move_selection(&mut self, step: i32, cx: &mut Context<Self>) {
        let visible = self.visible();
        if visible.is_empty() {
            return;
        }
        let at = self
            .selected
            .as_ref()
            .and_then(|id| visible.iter().position(|row| &row.id == id))
            .map(|at| (at as i32 + step).rem_euclid(visible.len() as i32) as usize)
            .unwrap_or(0);
        self.selected = Some(visible[at].id.clone());
        cx.notify();
    }

    fn goto_selected(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.current() else { return };
        cx.emit(EndpointsToolWindowEvent::GotoEndpoint {
            path: PathBuf::from(&row.file),
            line: row.line,
            col: row.col,
        });
    }

    /// The blank states, EndpointsView's three: loading, load failed, and
    /// loaded-but-nothing-visible (no routes at all vs filters hiding them).
    fn empty_key(&self) -> &'static str {
        match &self.state {
            EndpointState::Failed(_) => "Endpoints unavailable",
            EndpointState::Loading | EndpointState::NotLoaded => "Reading endpoints…",
            EndpointState::Loaded(entries) if entries.is_empty() => "No endpoints found",
            _ => "No endpoints match the filters",
        }
    }

    fn empty_state(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        div().id("endpoints-empty").flex_1().py(px(spacing.two + spacing.half)).px(px(spacing.three)).child(
            Label::new(tx.tx(self.empty_key(), &[]))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink_muted()),
        )
    }

    fn filter_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let mut row = div()
            .id("endpoints-filters")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(ROW_HEIGHT))
            .border_b_1()
            .border_color(theme.hairline());
        for kind in [FilterKind::Module, FilterKind::Type, FilterKind::Framework] {
            let entries = filter_values(&self.rows, kind);
            let active = self.hidden_set(kind).iter().any(|v| entries.contains(v));
            let label = tx.tx(kind.label_key(), &[]);
            let weak = cx.weak_entity();
            row = row.child(
                div()
                    .id(SharedString::from(format!("endpoints-filter-{}", kind.label_key())))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .tab_index(0)
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(20.))
                    .px(px(spacing.one))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .text_color(if active { theme.accent() } else { theme.ink_secondary() })
                    .when(active, |el| el.border_1().border_color(theme.accent()))
                    .when(!active && !entries.is_empty(), |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .when(entries.is_empty(), |el| el.text_color(theme.ink_faint()))
                    .context_menu(move |menu, _window, cx| Self::filter_menu(weak.clone(), kind, menu, cx))
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .whitespace_nowrap(),
                    ),
            );
        }
        row
    }

    fn tree_body(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let visible = self.visible();
        let groups = group_by_module(&visible);
        let mut list = div()
            .id("endpoints-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
            .flex()
            .flex_col();
        for (module, rows) in groups {
            let count_key = if rows.len() == 1 { "{n} endpoint" } else { "{n} endpoints" };
            list = list.child(
                div()
                    .id(SharedString::from(format!("endpoints-group-{module}")))
                    .h(px(ROW_HEIGHT))
                    .pl(px(spacing.two))
                    .pr(px(spacing.two))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .overflow_hidden()
                    .child(
                        Label::new(module.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Label::new(tx.tx(count_key, &[("n", rows.len().to_string().as_str())]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
            );
            for row in rows {
                let selected = self.selected.as_deref() == Some(row.id.as_str());
                let id = row.id.clone();
                list = list.child(
                    div()
                        .id(SharedString::from(format!("endpoints-row-{}", row.id)))
                        .h(px(ROW_HEIGHT))
                        .pl(px(spacing.two + spacing.two))
                        .pr(px(spacing.two))
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .overflow_hidden()
                        .when(selected, |el| {
                            el.bg(theme.palette.bg_tree_selected).border_l_2().border_color(theme.accent())
                        })
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                            pane.selected = Some(id.clone());
                            cx.notify();
                        }))
                        .child(
                            Label::new(row.path.clone())
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_small))
                                .text_color(if selected { theme.accent() } else { theme.ink() }),
                        )
                        .child(
                            Label::new(format!("[{}]", row.method))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                        .child(div().flex_1())
                        .child(
                            Label::new(row.target_class.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        ),
                );
            }
        }
        // The themed scrollbar overlay, the structure window's shape.
        div().id("endpoints-rows-wrap").relative().flex_1().min_h_0().flex().flex_col().child(list).child(
            div().id("endpoints-scrollbar").absolute().top_0().right_0().bottom_0().child(
                Scrollbar::vertical(&self.scroll_handle)
                    .id("endpoints-scrollbar-thumb")
                    .styles(|styles| {
                        styles
                            .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                            .thumb(|thumb| thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb))
                            .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                            .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                    })
                    .viewport_from_layout(),
            ),
        )
    }

    fn details_pane(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let mut tabs = div()
            .id("endpoints-detail-tabs")
            .role(Role::TabList)
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(28.))
            .border_b_1()
            .border_color(theme.hairline());
        for (tab, key) in [(DetailsTab::Http, "HTTP Client"), (DetailsTab::Docs, "Documentation")] {
            let active = self.tab == tab;
            let title = tx.tx(key, &[]);
            tabs = tabs.child(
                div()
                    .id(SharedString::from(format!("endpoints-tab-{key}")))
                    .role(Role::Tab)
                    .aria_label(title.clone())
                    .aria_selected(active)
                    .tab_index(0)
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(20.))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                    .when(active, |el| {
                        el.bg(theme.palette.bg_tab_selected).border_1().border_color(theme.palette.border_tab_selected)
                    })
                    .when(!active, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                        pane.tab = tab;
                        cx.notify();
                    }))
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .whitespace_nowrap(),
                    ),
            );
        }
        let body = match self.current() {
            None => div()
                .id("endpoints-detail-empty")
                .flex_1()
                .py(px(spacing.two + spacing.half))
                .px(px(spacing.three))
                .child(
                    Label::new(tx.tx("Select an endpoint", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                ),
            Some(row) => match self.tab {
                DetailsTab::Http => {
                    let block = self.http_block(row);
                    div()
                        .id("endpoints-detail-http")
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id("endpoints-request")
                                .role(Role::Region)
                                .aria_label(tx.tx("HTTP request", &[]))
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .py(px(spacing.one))
                                .px(px(spacing.two))
                                .children(block.lines().enumerate().map(|(i, line)| {
                                    div().id(SharedString::from(format!("endpoints-request-line-{i}"))).child(
                                        Label::new(line.to_string())
                                            .font_family(typography.font_mono)
                                            .text_size(px(typography.fs_small))
                                            .text_color(if i == 1 { theme.ink() } else { theme.ink_secondary() }),
                                    )
                                })),
                        )
                        .child(
                            div()
                                .id("endpoints-detail-buttons")
                                .flex_none()
                                .flex()
                                .gap(px(spacing.one))
                                .px(px(spacing.two))
                                .py(px(spacing.one))
                                .child(self.detail_button(cx, "Submit Request", DetailsAction::Submit))
                                .child(self.detail_button(cx, "Open in Editor", DetailsAction::OpenInEditor)),
                        )
                }
                DetailsTab::Docs => {
                    let fields = [
                        ("Path", row.path.clone()),
                        ("Method", row.method.clone()),
                        ("Handler", row.target.clone()),
                        ("Framework", row.framework.clone()),
                    ];
                    let mut list = div()
                        .id("endpoints-docs")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .py(px(spacing.one))
                        .px(px(spacing.two))
                        .flex()
                        .flex_col()
                        .gap(px(spacing.one));
                    for (key, value) in fields {
                        list = list.child(
                            div()
                                .id(SharedString::from(format!("endpoints-doc-{key}")))
                                .flex()
                                .items_baseline()
                                .gap(px(spacing.two))
                                .child(
                                    Label::new(tx.tx(key, &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_muted()),
                                )
                                .child(
                                    Label::new(value)
                                        .font_family(typography.font_mono)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink()),
                                ),
                        );
                    }
                    let link = format!(
                        "{}:{}",
                        model::relative_to(&self.project_root.display().to_string(), &row.file),
                        row.line + 1
                    );
                    let target = row.clone();
                    list = list.child(
                        div()
                            .id("endpoints-doc-defined-in")
                            .flex()
                            .items_baseline()
                            .gap(px(spacing.two))
                            .child(
                                Label::new(tx.tx("Defined in", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            )
                            .child(
                                div()
                                    .id("endpoints-doc-defined-link")
                                    .role(Role::Button)
                                    .aria_label(link.clone())
                                    .tab_index(0)
                                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                    .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                                        pane.selected = Some(target.id.clone());
                                        pane.goto_selected(cx);
                                    }))
                                    .child(
                                        Label::new(link)
                                            .font_family(typography.font_mono)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.accent()),
                                    ),
                            ),
                    );
                    list
                }
            },
        };
        div()
            .id("endpoints-details")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(theme.hairline())
            .child(tabs)
            .child(body)
    }

    fn detail_button(&self, cx: &Context<Self>, key: &'static str, action: DetailsAction) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let title = i18n::text_catalogs(cx).tx(key, &[]);
        div()
            .id(SharedString::from(format!("endpoints-detail-button-{key}")))
            .role(Role::Button)
            .aria_label(title.clone())
            .tab_index(0)
            .flex()
            .flex_none()
            .items_center()
            .h(px(22.))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .border_1()
            .border_color(theme.hairline())
            .text_color(theme.ink())
            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| match action {
                DetailsAction::Submit => pane.submit_selected(cx),
                DetailsAction::OpenInEditor => pane.open_in_editor_selected(cx),
            }))
            .child(
                Label::new(title)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .whitespace_nowrap(),
            )
    }

    fn search_bar(&self, _cx: &Context<Self>) -> impl IntoElement {
        let spacing = IslandsTheme::SPACING;
        div().id("endpoints-search").flex_none().px(px(spacing.two)).py(px(spacing.one)).child(
            Input::new(&self.search_input)
                .id("endpoints-search-input")
                .bordered(true)
                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui)),
        )
    }
}

/// The detail buttons' two behaviours.
#[derive(Clone, Copy)]
enum DetailsAction {
    Submit,
    OpenInEditor,
}

impl EventEmitter<EndpointsToolWindowEvent> for EndpointsToolWindow {}

impl Render for EndpointsToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = !matches!(&self.state, EndpointState::Loaded(_) if !self.visible().is_empty());
        div()
            .id("endpoints")
            .track_focus(&self.focus_handle)
            .key_context("Endpoints")
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                pane.handle_key(event, window, cx);
            }))
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .child(
                div()
                    .id("endpoints-toolbar")
                    .flex_none()
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(IslandsTheme::SPACING.two))
                    .border_b_1()
                    .border_color(self.theme.hairline())
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Endpoints", &[]))
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(self.theme.ink_secondary()),
                    )
                    .child(div().flex_1())
                    // EndpointsHeaderActions (EndpointsView.tsx:147): Refresh.
                    // GAP vs TS: the header menu's view options (Group by
                    // File, Show Details, Autoscroll to Source, persisted
                    // under openidea.endpoints.view.v1) have no shell
                    // equivalent yet; this pane always shows the details.
                    .child({
                        let theme = self.theme.clone();
                        let title = i18n::text_catalogs(cx).tx("Refresh", &[]);
                        let loading = matches!(self.state, EndpointState::Loading);
                        let weak = cx.weak_entity();
                        div()
                            .id("endpoints-refresh")
                            .role(Role::Button)
                            .aria_label(title.to_string())
                            .tab_index(0)
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(20.))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(loading, |el| el.opacity(0.5))
                            .when(!loading, |el| {
                                el.hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                    .on_click(move |_: &ClickEvent, _, cx| {
                                        weak.update(cx, |pane, cx| pane.refresh(cx)).ok();
                                    })
                            })
                            .child(
                                gpui_kit::component::Icon::default()
                                    .data(REFRESH_SVG)
                                    .size(px(16.))
                                    .text_color(theme.ink_muted()),
                            )
                    })
                    .role(Role::Heading),
            )
            .child(self.filter_bar(cx))
            .child(self.search_bar(cx))
            .child(if empty { self.empty_state(cx).into_any_element() } else { self.tree_body(cx).into_any_element() })
            .child(self.details_pane(cx))
    }
}

/// Runs the backend's three route-source scans and the model's parsers on
/// the host runtime (never the render thread), returning the entries.
/// Plugin endpoint providers are not wired in this slice; the scans cover
/// the built-in frameworks, which is what the reference's own providers
/// read.
pub async fn load_endpoints(
    host: &Arc<ide_host::Host>,
    root: &Path,
    project_name: &str,
) -> ide_core::IdeResult<Vec<model::EndpointEntry>> {
    // The scans read the file system; the parsers are pure text. Run inside
    // the host runtime so nothing blocks a GPUI executor thread.
    let host = host.clone();
    let handle = host.runtime.clone();
    let root = root.to_path_buf();
    let name = project_name.to_string();
    handle
        .spawn(async move {
            let spring = ide_host::ops::routes::spring_route_sources(&host, WindowRegistry::MAIN).await?;
            let python = ide_host::ops::routes::python_route_sources(&host, WindowRegistry::MAIN).await?;
            let php = ide_host::ops::routes::php_route_sources(&host, WindowRegistry::MAIN).await?;
            let aspnet = ide_host::ops::routes::aspnet_route_sources(&host, WindowRegistry::MAIN).await?;
            let pair = |sources: Vec<ide_host::ops::routes::RouteSource>| -> Vec<(String, String)> {
                sources.into_iter().map(|s| (s.path.display().to_string(), s.text)).collect()
            };
            Ok(model::scan_endpoints(&root, &name, &pair(spring), &pair(python), &pair(php), &pair(aspnet)))
        })
        .await
        .map_err(|e| ide_core::error::IdeError::internal(e.to_string()))?
}

/// The shell's Submit Request arm: `http_execute` on the host runtime with
/// a fresh RequestId, index 0 (the block carries exactly one request). The
/// response exchange comes back for the shell to notify on.
pub async fn submit_request(
    host: &Arc<ide_host::Host>,
    request: RequestId,
    text: &str,
) -> ide_core::IdeResult<ide_http::HttpExchange> {
    let host = host.clone();
    let text = text.to_string();
    host.runtime
        .clone()
        .spawn(async move {
            ide_host::ops::http::http_execute(&host, WindowRegistry::MAIN, request, None, text, 0, None).await
        })
        .await
        .map_err(|e| ide_core::error::IdeError::internal(e.to_string()))?
}
