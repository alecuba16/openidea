//! Run/Debug Configuration chooser, ConfigChooser.tsx's first cut: the
//! configuration rows the run pane holds, a fuzzy filter, keyboard
//! navigation, the Current File row and the Edit Configurations row.
//! Pinned/recent folding is deferred (the pane tracks neither pins nor
//! recents).

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;

type App = gpui_kit::gpui::App;

/// ConfigChooser.tsx's CURRENT_FILE pseudo-configuration id (store.ts:104).
pub const CURRENT_FILE_ID: &str = "current-file";
/// ConfigChooser.tsx:54 CURRENT_FILE_LABEL, the row's fixed label.
pub const CURRENT_FILE_LABEL: &str = "Current File";

/// One selectable row: a configuration, the Current File entry, or the
/// Edit Configurations entry (ConfigChooser.tsx buildRows' trailing rows).
#[derive(Clone, Debug, PartialEq)]
pub enum ChooserRow {
    Config(Box<ide_run::RunConfig>),
    CurrentFile,
    EditConfigs,
}

/// What the chooser tells the shell about.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigChooserEvent {
    /// A row was picked: select the configuration (mode "select") and
    /// close; `run` asks the shell to start it after selecting.
    Picked {
        id: String,
        run: bool,
    },
    /// The Current File row (buildRows:101): select the pseudo-config,
    /// then run or debug the active file's context (index.ts:364
    /// runCurrentFile re-selects CURRENT_FILE after the run).
    CurrentFile,
    /// The Edit Configurations row.
    EditConfigs,
    /// A config row's Debug (ConfigChooser.tsx menuItems :372): select
    /// the config, then hand the shell the debug start.
    Debug {
        id: String,
    },
    /// A config row's Pin/Unpin (ConfigChooser.tsx :377): the toggle asks
    /// the shell to pin; `pinned` is the row's current state.
    PinToggled {
        id: String,
        pinned: bool,
    },
    Closed,
}

impl EventEmitter<ConfigChooserEvent> for ConfigChooserOverlay {}

/// ConfigChooser.tsx's popup: search field on top, rows under, Enter
/// accepts, Escape closes.
pub struct ConfigChooserOverlay {
    theme: IslandsTheme,
    rows: Vec<ChooserRow>,
    filtered: Vec<ChooserRow>,
    selected: usize,
    query_input: gpui_kit::gpui::Entity<InputState>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    /// The selected config's id at open time, so the list can mark it.
    selected_id: Option<String>,
    /// The pinned config ids (ConfigChooser.tsx pins persist in the run
    /// settings' pinnedConfigs; the overlay holds the ids so rows can mark
    /// and menu-toggle). `pub(crate)` for the shell's PinToggled drain.
    pub(crate) pinned: Vec<String>,
}

/// ConfigChooser.tsx:38-40: fuzzy containment, case-insensitive, every
/// query character appears in order in the label.
pub fn row_matches(query: &str, label: &str) -> bool {
    let hay = label.to_lowercase();
    let mut chars = hay.chars();
    query.to_lowercase().chars().all(|q| chars.any(|c| c == q))
}

impl ConfigChooserOverlay {
    /// The popup's width (ConfigChooser.tsx:40's 310-500 band; the port
    /// picks the Run widget's neighborhood, the pane picker's 260 plus
    /// breathing room).
    const PANEL_WIDTH: f32 = 320.0;
    /// Max list height before the scrollbar takes over.
    const LIST_MAX_HEIGHT: f32 = 300.0;

    pub fn new(
        configs: Vec<ide_run::RunConfig>,
        selected_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query_input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.on_query_change(cx);
            }
        })
        .detach();
        let rows: Vec<ChooserRow> = configs
            .into_iter()
            .map(|c| ChooserRow::Config(Box::new(c)))
            // buildRows: the permanent Current File entry follows the
            // configurations, before the trailing Edit Configurations row.
            .chain([ChooserRow::CurrentFile, ChooserRow::EditConfigs])
            .collect();
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            filtered: rows.clone(),
            rows,
            selected: 0,
            query_input,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            selected_id,
            pinned: Vec::new(),
        };
        this.focus_input(window, cx);
        this
    }

    /// The pinned config ids to mark rows and drive the menu's Pin row
    /// (ConfigChooser.tsx pins, chooserPinned.test's persisted set).
    /// `pinned_ids()` exposes the current set to the shell's persist drain.
    pub fn pinned_ids(&self) -> &Vec<String> {
        &self.pinned
    }

    pub fn set_pinned(&mut self, pinned: Vec<String>, cx: &mut Context<Self>) {
        self.pinned = pinned;
        cx.notify();
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.query_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn query(&self, cx: &App) -> String {
        self.query_input.read(cx).value().to_string()
    }

    fn on_query_change(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        self.filtered = self
            .rows
            .clone()
            .into_iter()
            .filter(|row| match row {
                ChooserRow::Config(c) => row_matches(&query, &c.name),
                ChooserRow::CurrentFile => {
                    // buildRows:98: the query fuzzy-matches CURRENT_FILE_LABEL.
                    row_matches(&query, CURRENT_FILE_LABEL)
                }
                ChooserRow::EditConfigs => row_matches(&query, "Edit Configurations"),
            })
            .collect();
        self.selected = 0;
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_ref() {
            "escape" => {
                cx.emit(ConfigChooserEvent::Closed);
                cx.stop_propagation();
            }
            "down" => {
                if !self.filtered.is_empty() {
                    self.selected = (self.selected + 1).min(self.filtered.len() - 1);
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "up" => {
                if !self.filtered.is_empty() {
                    self.selected = self.selected.saturating_sub(1);
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "enter" => {
                if let Some(row) = self.filtered.get(self.selected).cloned() {
                    match row {
                        ChooserRow::Config(config) => {
                            cx.emit(ConfigChooserEvent::Picked { id: config.id, run: true });
                        }
                        ChooserRow::CurrentFile => {
                            cx.emit(ConfigChooserEvent::CurrentFile);
                        }
                        ChooserRow::EditConfigs => {
                            cx.emit(ConfigChooserEvent::EditConfigs);
                        }
                    }
                    cx.stop_propagation();
                }
            }
            _ => {}
        }
    }

    /// Toggles a config's pin in the overlay's set (the row marker the
    /// menu's Pin row flips; persistence is the shell's side of the event).
    fn toggle_pin(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(pos) = self.pinned.iter().position(|p| *p == id) {
            self.pinned.remove(pos);
        } else {
            self.pinned.push(id);
        }
        cx.notify();
    }

    fn accept(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.filtered.get(index).cloned() {
            match row {
                ChooserRow::Config(config) => {
                    cx.emit(ConfigChooserEvent::Picked { id: config.id, run: true });
                }
                ChooserRow::CurrentFile => {
                    cx.emit(ConfigChooserEvent::CurrentFile);
                }
                ChooserRow::EditConfigs => {
                    cx.emit(ConfigChooserEvent::EditConfigs);
                }
            }
        }
    }

    fn row(&self, index: usize, row: &ChooserRow, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let selected = index == self.selected;
        let (label, detail) = match row {
            ChooserRow::Config(c) => {
                let marked = self.selected_id.as_deref() == Some(c.id.as_str());
                let pinned = self.pinned.iter().any(|id| id == &c.id);
                (
                    format!(
                        "{}{}{}",
                        if pinned { "\u{25cf} " } else { "" },
                        if marked { "\u{25cf} " } else { "" },
                        c.name
                    ),
                    Some(c.kind.clone()),
                )
            }
            ChooserRow::CurrentFile => {
                // ConfigChooser.tsx:407-419: the file icon row, marked when
                // CURRENT_FILE is the selected configuration (:417).
                let marked = self.selected_id.as_deref() == Some(CURRENT_FILE_ID);
                (format!("{}{}", if marked { "\u{25cf} " } else { "" }, CURRENT_FILE_LABEL), None)
            }
            ChooserRow::EditConfigs => (tx.tx("Edit Configurations…", &[]), None),
        };
        let weak = cx.entity().downgrade();
        div()
            .id(("run-chooser-row", index))
            .role(Role::ListItem)
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .h(px(26.0))
            .when(selected, |s| s.bg(theme.palette.bg_stripe_selected))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.accept(index, cx);
            }))
            // The row's More Actions menu (ConfigChooser.tsx menuItems
            // :369-378): executors first, then Configuration's Edit and
            // Pin; Delete needs a delete op the shell has not.
            .context_menu(move |menu, _window, cx| {
                let Some(ChooserRow::Config(config)) = weak
                    .read_with(cx, |chooser: &ConfigChooserOverlay, _| chooser.filtered.get(index).cloned())
                    .ok()
                    .flatten()
                else {
                    return menu;
                };
                let tx = i18n::text_catalogs(cx);
                let run = tx.tx("Run", &[]);
                let debug = tx.tx("Debug", &[]);
                let configuration = tx.tx("Configuration", &[]);
                let edit = tx.tx("Edit…", &[]);
                let pinned = weak
                    .read_with(cx, |chooser: &ConfigChooserOverlay, _| chooser.pinned.iter().any(|id| id == &config.id))
                    .ok()
                    .unwrap_or(false);
                let pin_label = if pinned { tx.tx("Unpin", &[]) } else { tx.tx("Pin", &[]) };
                let id = config.id.clone();
                let has_debug = config.debug_adapter.is_some();
                let mut menu = menu.item(PopupMenuItem::new(run).on_click({
                    let weak = weak.clone();
                    let id = id.clone();
                    move |_, _, cx| {
                        weak.update(cx, |_, cx| cx.emit(ConfigChooserEvent::Picked { id: id.clone(), run: true })).ok();
                    }
                }));
                if has_debug {
                    menu = menu.item(PopupMenuItem::new(debug).on_click({
                        let weak = weak.clone();
                        let id = id.clone();
                        move |_, _, cx| {
                            weak.update(cx, |_, cx| cx.emit(ConfigChooserEvent::Debug { id: id.clone() })).ok();
                        }
                    }));
                }
                menu.item(PopupMenuItem::label(configuration))
                    .item(PopupMenuItem::new(edit).on_click({
                        let weak = weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |_, cx| cx.emit(ConfigChooserEvent::EditConfigs)).ok();
                        }
                    }))
                    .item(PopupMenuItem::new(pin_label).on_click({
                        let weak = weak.clone();
                        let id = id.clone();
                        let was_pinned = pinned;
                        move |_, _, cx| {
                            weak.update(cx, |chooser, cx| {
                                chooser.toggle_pin(id.clone(), cx);
                                cx.emit(ConfigChooserEvent::PinToggled { id: id.clone(), pinned: !was_pinned });
                            })
                            .ok();
                        }
                    }))
                    // Delete needs a run.deleteConfig op the shell has not.
                    .item(PopupMenuItem::new(tx.tx("Delete", &[])).disabled(true))
            })
            .child(
                Label::new(label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
            )
            .when_some(detail, |row, kind| {
                row.child(
                    Label::new(kind)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
            })
            .into_any_element()
    }
}

impl Render for ConfigChooserOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let tx = i18n::text_catalogs(cx);
        let empty = tx.tx("No configurations", &[]);
        let input = Input::new(&self.query_input)
            .h(px(28.0))
            .flex_1()
            .min_w_0()
            .bordered(true)
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .aria_label(tx.tx("Select Configuration", &[]));
        let rows: Vec<_> = self.filtered.iter().enumerate().map(|(i, row)| self.row(i, row, cx)).collect();
        div()
            .id("run-config-chooser")
            .role(Role::Dialog)
            .w(px(Self::PANEL_WIDTH))
            .flex()
            .flex_col()
            .bg(theme.palette.bg_popup)
            .border_1()
            .border_color(theme.palette.border_popup)
            .rounded(px(radius.popup))
            .shadow_lg()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .child(
                div()
                    .id("run-chooser-input")
                    .flex()
                    .flex_none()
                    .items_center()
                    .p(px(spacing.one_half))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(input),
            )
            .child(
                div()
                    .id("run-chooser-list")
                    .max_h(px(Self::LIST_MAX_HEIGHT))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .py(px(spacing.half))
                    .children(rows)
                    .when(self.filtered.is_empty(), |list| {
                        list.child(
                            div().id("run-chooser-empty").px(px(spacing.two)).py(px(spacing.one)).child(
                                Label::new(empty)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            ),
                        )
                    }),
            )
            .child(
                div().id("run-chooser-scrollbar").relative().child(
                    Scrollbar::vertical(&self.scroll)
                        .id("run-chooser-scrollbar-thumb")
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(id: &str, name: &str) -> ide_run::RunConfig {
        ide_run::RunConfig {
            id: id.to_string(),
            name: name.to_string(),
            kind: "cargo".to_string(),
            command: "cargo".to_string(),
            args: vec![],
            cwd: None,
            env: Default::default(),
            detected: true,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        }
    }

    #[test]
    fn row_matches_fuzzy_in_order() {
        assert!(row_matches("cr", "cargo run app"));
        assert!(row_matches("CRA", "cargo run app"));
        assert!(!row_matches("acr", "cargo run app"));
        assert!(!row_matches("z", "cargo run app"));
        assert!(row_matches("", "anything"));
    }

    #[test]
    fn edit_row_filters_on_its_label() {
        let query = "edit";
        let edit = ChooserRow::EditConfigs;
        let matches = match &edit {
            ChooserRow::Config(c) => row_matches(query, &c.name),
            ChooserRow::CurrentFile => row_matches(query, CURRENT_FILE_LABEL),
            ChooserRow::EditConfigs => row_matches(query, "Edit Configurations"),
        };
        assert!(matches);
    }

    #[test]
    fn config_row_carries_kind_and_id() {
        let c = config("cargo:run:app", "Run app");
        let ChooserRow::Config(inner) = ChooserRow::Config(Box::new(c.clone())) else {
            panic!();
        };
        assert_eq!(inner.id, "cargo:run:app");
        assert_eq!(inner.kind, "cargo");
    }

    #[test]
    fn current_file_row_matches_its_label() {
        // buildRows:98: the query fuzzy-matches CURRENT_FILE_LABEL, the
        // permanent row stays findable like every configuration.
        let row = ChooserRow::CurrentFile;
        let label = match &row {
            ChooserRow::Config(c) => c.name.clone(),
            ChooserRow::CurrentFile => CURRENT_FILE_LABEL.to_string(),
            ChooserRow::EditConfigs => "Edit Configurations".to_string(),
        };
        assert_eq!(label, "Current File");
        assert!(row_matches("cf", &label));
        assert!(row_matches("cur", &label));
        assert!(!row_matches("zz", &label));
        assert_eq!(CURRENT_FILE_ID, "current-file");
    }
}
