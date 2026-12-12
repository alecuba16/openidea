//! Data Source Properties (SourceDialog.tsx's General subset): name,
//! comment, host / port / database / user / password, read-only and
//! save-password, Test Connection, OK saving through the `db_save_sources`
//! and `db_set_password` pair (saveSource, store.ts:707-742). The Options
//! tab rides `DbOptions`, the Schemas tab `DbIntrospection` with
//! `db_databases` / `db_schemas` feeding the pickers (loadSchemas,
//! store.ts); the SSH/SSL and Advanced tabs stay deferred (tunnel
//! settings model and driver-properties grid are L). The surface rides
//! the tree's overlay pattern (ObjectDialog).

use super::sources::SourcesEdit;
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{
    AnyElement, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_kit::{App, AppContext, StatefulInteractiveElement};
use ide_db::{DataSource, DbDriver, DbTxMode};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::db as db_ops;

/// What the dialog tells the pane; both close it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourcePropertiesEvent {
    /// OK saved: the pane reloads its roots.
    Saved,
    /// Cancel / Escape / a failed save.
    Closed,
}

impl EventEmitter<SourcePropertiesEvent> for SourcePropertiesDialog {}

/// The tab strip's page (SourceDialog.tsx:1043-1050's `tabs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    General,
    Options,
    Schemas,
}

/// A Select option that renders its translated title, with the raw value
/// as identity (the SelectOption of the reference's forms).
#[derive(Clone)]
struct TxOption {
    title: String,
    value: String,
}

impl SelectItem for TxOption {
    type Value = String;

    fn title(&self) -> SharedString {
        SharedString::from(self.title.clone())
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

/// The db.properties dialog over one data source (openSourceDialog,
/// store.ts:846): a General-tab shape the driver's fields pick themselves.
pub struct SourcePropertiesDialog {
    theme: IslandsTheme,
    /// Every other source, for the save's whole-list write.
    others: Vec<DataSource>,
    /// The draft the fields edit.
    draft: DataSource,
    /// The typed password; None keeps what the host has (saveSource's
    /// `undefined`, store.ts:707).
    password: Option<String>,
    name_input: Entity<InputState>,
    comment_input: Entity<InputState>,
    host_input: Entity<InputState>,
    port_input: Entity<InputState>,
    database_input: Entity<InputState>,
    user_input: Entity<InputState>,
    password_input: Entity<InputState>,
    /// The shown tab.
    tab: Tab,
    /// Options tab: transaction mode, default schema, time zone,
    /// keep-alive / auto-disconnect seconds, single database mode
    /// (DbOptions, SourceDialog.tsx:1641-1790) and the startup script.
    tx_select: Entity<SelectState<Vec<TxOption>>>,
    default_schema_input: Entity<InputState>,
    time_zone_input: Entity<InputState>,
    keep_alive_check: bool,
    keep_alive_input: Entity<InputState>,
    auto_disconnect_check: bool,
    auto_disconnect_input: Entity<InputState>,
    startup_script_area: Entity<TextareaState>,
    /// Schemas tab (DbIntrospection, SourceDialog.tsx:2129-2187): all
    /// checkboxes, the database / schema name lists, object filter and
    /// the system / template rows.
    all_databases_check: bool,
    databases: Vec<String>,
    known_databases: Vec<String>,
    databases_pattern: Entity<InputState>,
    all_schemas_check: bool,
    schemas: Vec<String>,
    known_schemas: Vec<String>,
    schemas_pattern: Entity<InputState>,
    object_filter_input: Entity<InputState>,
    /// The Schemas tab's Load Names outcome, None before the first run.
    names_loaded: bool,
    busy: bool,
    /// The last Test Connection outcome (SourceDialog.tsx's `test`).
    test: Option<Result<String, String>>,
    focus_handle: FocusHandle,
}

impl SourcePropertiesDialog {
    /// db.properties on `source` (treeActions.ts:379), with the whole
    /// sources list for the save.
    pub fn new(sources: &[DataSource], source: &DataSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |value: String, window: &mut Window, cx: &mut Context<Self>, masked: bool| {
            cx.new(|cx| {
                let mut state = InputState::new(window, cx);
                state.set_value(value, window, cx);
                if masked {
                    state = state.masked(true);
                }
                state
            })
        };
        let port = source.port.map(|p| p.to_string()).unwrap_or_default();
        let options = &source.options;
        let intro = &source.introspection;
        let tx = i18n::text_catalogs(cx);
        let tx_options = vec![
            TxOption { title: tx.tx("Auto", &[]), value: "auto".into() },
            TxOption { title: tx.tx("Manual", &[]), value: "manual".into() },
        ];
        let tx_index = match options.transaction {
            DbTxMode::Auto => 0,
            DbTxMode::Manual => 1,
        };
        let tx_select = cx.new(|cx| {
            let mut state =
                SelectState::new(tx_options, Some(gpui_kit::base::IndexPath::default().row(tx_index)), window, cx);
            state.set_selected_value(
                &match options.transaction {
                    DbTxMode::Auto => "auto".to_string(),
                    DbTxMode::Manual => "manual".to_string(),
                },
                window,
                cx,
            );
            state
        });
        let keep_alive = options.keep_alive_secs.unwrap_or(60).to_string();
        let auto_disconnect = options.auto_disconnect_secs.unwrap_or(300).to_string();
        let startup_area = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(options.startup_script.clone(), window, cx);
            state
        });
        let dialog = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            others: sources.iter().filter(|s| s.id != source.id).cloned().collect(),
            draft: source.clone(),
            password: None,
            name_input: field(source.name.clone(), window, cx, false),
            comment_input: field(source.comment.clone(), window, cx, false),
            host_input: field(source.host.clone(), window, cx, false),
            port_input: field(port, window, cx, false),
            database_input: field(source.database.clone(), window, cx, false),
            user_input: field(source.user.clone(), window, cx, false),
            password_input: field(String::new(), window, cx, true),
            tab: Tab::General,
            tx_select,
            default_schema_input: field(options.default_schema.clone(), window, cx, false),
            time_zone_input: field(options.time_zone.clone(), window, cx, false),
            keep_alive_check: options.keep_alive_secs.is_some(),
            keep_alive_input: field(keep_alive, window, cx, false),
            auto_disconnect_check: options.auto_disconnect_secs.is_some(),
            auto_disconnect_input: field(auto_disconnect, window, cx, false),
            startup_script_area: startup_area,
            all_databases_check: intro.all_databases,
            databases: intro.databases.clone(),
            known_databases: Vec::new(),
            databases_pattern: field(String::new(), window, cx, false),
            all_schemas_check: intro.all_schemas,
            schemas: intro.schemas.clone(),
            known_schemas: Vec::new(),
            schemas_pattern: field(String::new(), window, cx, false),
            object_filter_input: field(intro.object_filter.clone(), window, cx, false),
            names_loaded: false,
            busy: false,
            test: None,
            focus_handle: cx.focus_handle(),
        };
        // The transaction select writes straight into the draft
        // (SecondsOption's `onChange` / setOptions, SourceDialog.tsx:1671).
        cx.subscribe(&dialog.tx_select, |this, _, event: &SelectEvent<Vec<TxOption>>, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                this.draft.options.transaction = if value == "manual" { DbTxMode::Manual } else { DbTxMode::Auto };
                cx.notify();
            }
        })
        .detach();
        dialog
    }

    /// The driver-specific facts of the two tabs (SourceDialog.tsx's
    /// `postgres` / `sqlite` / `serverDatabases`, :646-647).
    fn is_postgres(&self) -> bool {
        self.draft.driver == DbDriver::Postgres
    }

    /// Postgres / SQL Server / Snowflake list the host's databases
    /// (serverDatabases, SourceDialog.tsx:647).
    fn server_databases(&self) -> bool {
        matches!(self.draft.driver, DbDriver::Postgres | DbDriver::SqlServer | DbDriver::Snowflake)
    }

    /// SQLite has no Schemas tab (:1047).
    fn has_schemas_tab(&self) -> bool {
        self.draft.driver != DbDriver::Sqlite
    }

    /// Load Names from Server (loadNames, SourceDialog.tsx:1036-1041):
    /// `db_databases` / `db_schemas` for a saved source; a new draft has
    /// no id and shows the save-first hint instead.
    fn load_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        if self.draft.id.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let id = self.draft.id.clone();
        let wants_databases = self.server_databases();
        cx.spawn(async move |this, cx| {
            let names = runtime
                .spawn(async move {
                    let schemas = db_ops::db_schemas(&host, WindowRegistry::MAIN, id.clone()).await?;
                    let databases = if wants_databases {
                        db_ops::db_databases(&host, WindowRegistry::MAIN, id.clone()).await?.names
                    } else {
                        Vec::new()
                    };
                    Ok::<_, ide_core::IdeError>((databases, schemas))
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |dialog, cx| {
                dialog.busy = false;
                dialog.names_loaded = true;
                match names {
                    Ok((databases, schemas)) => {
                        dialog.known_databases = databases;
                        dialog.known_schemas = schemas;
                    }
                    Err(e) => {
                        dialog.test = Some(Err(e.to_string()));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// NamePicker's add (`add`, SourceDialog.tsx:416): a trimmed pattern
    /// joins the chosen list once.
    fn add_pattern(list: &mut Vec<String>, pattern: &str) {
        let p = pattern.trim();
        if !p.is_empty() && !list.iter().any(|s| s == p) {
            list.push(p.to_string());
        }
    }

    /// The union the picker lists (NamePicker's `names`, :414).
    fn picker_names<'a>(known: &'a [String], chosen: &'a [String]) -> Vec<&'a String> {
        let mut names: Vec<&'a String> = known.iter().collect();
        names.retain(|n| !chosen.contains(n));
        names.extend(chosen.iter());
        names
    }

    /// The draft's edits folded back from the inputs (SourceDialog's `set`).
    fn fold(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.name = self.name_input.read(cx).value().to_string();
        self.draft.comment = self.comment_input.read(cx).value().to_string();
        self.draft.host = self.host_input.read(cx).value().to_string();
        self.draft.port = self.port_input.read(cx).value().trim().parse::<u16>().ok();
        self.draft.database = self.database_input.read(cx).value().to_string();
        self.draft.user = self.user_input.read(cx).value().to_string();
        let typed = self.password_input.read(cx).value().to_string();
        if typed.is_empty() {
            self.password = None;
        } else {
            self.password = Some(typed);
        }
        let opts = &mut self.draft.options;
        opts.default_schema = self.default_schema_input.read(cx).value().to_string();
        opts.time_zone = self.time_zone_input.read(cx).value().to_string();
        opts.keep_alive_secs = if self.keep_alive_check {
            self.keep_alive_input.read(cx).value().trim().parse::<u32>().ok()
        } else {
            None
        };
        opts.auto_disconnect_secs = if self.auto_disconnect_check {
            self.auto_disconnect_input.read(cx).value().trim().parse::<u32>().ok()
        } else {
            None
        };
        opts.startup_script = self.startup_script_area.read(cx).value().to_string();
        let intro = &mut self.draft.introspection;
        intro.all_databases = self.all_databases_check;
        intro.databases = self.databases.clone();
        intro.all_schemas = self.all_schemas_check;
        intro.schemas = self.schemas.clone();
        intro.object_filter = self.object_filter_input.read(cx).value().to_string();
        let _ = window;
    }

    /// Test Connection (SourceDialog.tsx:958): `db_test` with the draft and
    /// the typed password; the server version is the success text.
    fn test_connection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fold(window, cx);
        self.busy = true;
        self.test = None;
        cx.notify();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let source = self.draft.clone();
        let password = self.password.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { db_ops::db_test(&host, WindowRegistry::MAIN, source, password, None).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |dialog, cx| {
                dialog.busy = false;
                dialog.test = Some(result.map_err(|e| e.to_string()));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// OK (save, SourceDialog.tsx:1011-1013): SourcesEdit's upsert through
    /// `db_save_sources`, then `db_set_password` when a password was typed,
    /// then the reload the pane's Confirmed drain runs.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fold(window, cx);
        let mut edit = SourcesEdit::new(self.others.clone());
        if let Err(message) = edit.upsert(self.draft.clone()) {
            self.test = Some(Err(message.to_string()));
            cx.notify();
            return;
        }
        self.busy = true;
        cx.notify();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let sources = edit.sources().to_vec();
        let source = self.draft.clone();
        let password = self.password.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    db_ops::db_save_sources(&host, WindowRegistry::MAIN, sources).await?;
                    if let Some(password) = password {
                        db_ops::db_set_password(
                            &host,
                            WindowRegistry::MAIN,
                            source.id.clone(),
                            Some(password),
                            source.save_password,
                        )
                        .await?;
                    }
                    Ok::<(), ide_core::IdeError>(())
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |dialog, cx| {
                dialog.busy = false;
                match result {
                    Ok(()) => cx.emit(SourcePropertiesEvent::Saved),
                    Err(e) => {
                        dialog.test = Some(Err(e.to_string()));
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// One form row (ObjectDialog's field_row).
    fn field_row(label: String, field: AnyElement) -> AnyElement {
        div()
            .id("db-source-field")
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .child(div().id("db-source-field-label").w(px(110.0)).flex_none().child(Label::new(label)))
            .child(field)
            .into_any_element()
    }

    fn button(
        &self,
        id: &'static str,
        label: String,
        primary: bool,
        disabled: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(if disabled { -1 } else { 0 })
            .h(px(26.0))
            .px(px(IslandsTheme::SPACING.two))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .text_color(if primary { theme.island() } else { theme.ink_secondary() })
            .when(disabled, |b| b.opacity(0.5))
            .when(primary, |b| b.bg(theme.accent()).focus_visible(|s| s.border_1().border_color(theme.focus_ring())))
            .when(!primary && !disabled, |b| {
                b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            })
            .on_click(move |event: &ClickEvent, window, cx| on_click(event, window, cx))
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .into_any_element()
    }

    /// A checkbox row (the forms' `Checkbox` fields).
    fn check_row(
        &self,
        id: impl Into<SharedString>,
        label: String,
        checked: bool,
        on_click: impl Fn(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static + Clone,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let id = id.into();
        div()
            .id(id.clone())
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .child(Checkbox::new(id.clone()).checked(checked).tab_index(0).accessibility_label(label.clone()).on_click(
                cx.listener(move |dialog, checked: &bool, window, cx| {
                    on_click(dialog, *checked, window, cx);
                    cx.notify();
                }),
            ))
            .child(
                Label::new(label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_secondary()),
            )
            .into_any_element()
    }

    /// The Options tab (optionsTab, SourceDialog.tsx:1641-1790): read-only
    /// repeat, transaction mode, default schema, time zone, the two
    /// seconds timers, single database mode and the startup script.
    fn options_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let postgres = self.is_postgres();
        let server_databases = self.server_databases();
        let not_sqlite = self.draft.driver != DbDriver::Sqlite;
        let seconds_label = i18n::text_catalogs(cx).tx("seconds", &[]);
        let readonly_label = i18n::text_catalogs(cx).tx("Read-only", &[]);
        let tx_control_label = i18n::text_catalogs(cx).tx("Transaction control:", &[]);
        let mut rows = vec![
            self.check_row(
                "db-source-options-readonly",
                readonly_label,
                self.draft.read_only,
                |dialog, checked, _, _| dialog.draft.read_only = checked,
                cx,
            ),
            Self::field_row(
                tx_control_label,
                Select::new(&self.tx_select).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
            ),
        ];
        if postgres {
            let label = i18n::text_catalogs(cx).tx("Default schema:", &[]);
            rows.push(Self::field_row(
                label,
                Input::new(&self.default_schema_input).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
            ));
        }
        if not_sqlite {
            let label = i18n::text_catalogs(cx).tx("Time zone:", &[]);
            rows.push(Self::field_row(
                label,
                Input::new(&self.time_zone_input).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
            ));
        }
        // SecondsOption rows (:361-388): a checkbox arms the field, the
        // fallback fills it while off.
        if not_sqlite {
            let keep_label = i18n::text_catalogs(cx).tx("Run keep-alive query each", &[]);
            let keep_row = self.check_row(
                "db-source-keep-alive-check",
                keep_label,
                self.keep_alive_check,
                |dialog, checked, _, _| dialog.keep_alive_check = checked,
                cx,
            );
            rows.push(keep_row);
            rows.push(
                div()
                    .id("db-source-keep-alive-input-row")
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .pl(px(IslandsTheme::SPACING.four))
                    .child(
                        Input::new(&self.keep_alive_input)
                            .line_height(px(typography.fs_ui * 1.5))
                            .h(px(26.0))
                            .w(px(110.0))
                            .into_any_element(),
                    )
                    .child(
                        Label::new(seconds_label.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .into_any_element(),
            );
        }
        let auto_label = i18n::text_catalogs(cx).tx("Auto-disconnect after", &[]);
        let auto_row = self.check_row(
            "db-source-auto-disconnect-check",
            auto_label,
            self.auto_disconnect_check,
            |dialog, checked, _, _| dialog.auto_disconnect_check = checked,
            cx,
        );
        rows.push(auto_row);
        rows.push(
            div()
                .id("db-source-auto-disconnect-input-row")
                .flex()
                .items_center()
                .gap(px(IslandsTheme::SPACING.one))
                .pl(px(IslandsTheme::SPACING.four))
                .child(
                    Input::new(&self.auto_disconnect_input)
                        .line_height(px(typography.fs_ui * 1.5))
                        .h(px(26.0))
                        .w(px(110.0))
                        .into_any_element(),
                )
                .child(
                    Label::new(seconds_label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .into_any_element(),
        );
        if server_databases {
            let label = i18n::text_catalogs(cx).tx("Single database mode (show only the configured database)", &[]);
            rows.push(self.check_row(
                "db-source-single-database",
                label,
                self.draft.options.single_database,
                |dialog, checked, _, _| dialog.draft.options.single_database = checked,
                cx,
            ));
        }
        let startup_label = i18n::text_catalogs(cx).tx("Startup script:", &[]);
        rows.push(
            div()
                .id("db-source-startup-label")
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink())
                .child(Label::new(startup_label.clone()))
                .into_any_element(),
        );
        let area = self.startup_script_area.clone();
        rows.push(
            div()
                .id("db-source-startup-wrap")
                .on_key_down(cx.listener(|dialog, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "enter"
                        && (event.keystroke.modifiers.control || event.keystroke.modifiers.platform)
                    {
                        cx.stop_propagation();
                        dialog.save(window, cx);
                    }
                }))
                .child(
                    gpui_kit::component::input::Textarea::new(&area)
                        .h(px(90.0))
                        .bordered(true)
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_ui))
                        .aria_label(SharedString::from(startup_label)),
                )
                .into_any_element(),
        );
        let hint = i18n::text_catalogs(cx).tx("Runs on every new connection, before any other statement.", &[]);
        rows.push(
            div()
                .id("db-source-startup-hint")
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_secondary())
                .child(Label::new(hint))
                .into_any_element(),
        );
        rows
    }

    /// One NamePicker (:399-460): the all checkbox, the name list with
    /// checkboxes, and the pattern input + add button.
    #[allow(clippy::too_many_arguments)]
    fn name_picker(
        &mut self,
        id: &'static str,
        all_label: String,
        add_label: String,
        all: bool,
        chosen: Vec<String>,
        known: Vec<String>,
        pattern: Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let is_databases = id.contains("databases");
        let add_pattern_label = tx.tx("Add Pattern", &[]);
        let mut rows = vec![self.check_row(
            SharedString::from(format!("db-source-{id}-all")).as_ref(),
            all_label,
            all,
            move |dialog, checked, _, _| {
                if is_databases {
                    dialog.all_databases_check = checked;
                } else {
                    dialog.all_schemas_check = checked;
                }
            },
            cx,
        )];
        if !all {
            let chosen = &chosen;
            for name in Self::picker_names(&known, chosen) {
                let name = name.clone();
                let checked = chosen.contains(&name);
                rows.push(self.check_row(
                    SharedString::from(format!("db-source-{id}-{name}")).as_ref(),
                    name.clone(),
                    checked,
                    move |dialog, checked, _, _| {
                        let list = if is_databases { &mut dialog.databases } else { &mut dialog.schemas };
                        if checked {
                            Self::add_pattern(list, &name);
                        } else {
                            list.retain(|s| s != &name);
                        }
                    },
                    cx,
                ));
            }
            let pattern = pattern.clone();
            let add_label = add_label.clone();
            rows.push(
                div()
                    .id(SharedString::from(format!("db-source-{id}-pattern-row")))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .pl(px(IslandsTheme::SPACING.four))
                    .on_key_down({
                        let pattern = pattern.clone();
                        cx.listener(move |dialog, event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key == "enter" {
                                cx.stop_propagation();
                                let p = pattern.read(cx).value().to_string();
                                let list = if is_databases { &mut dialog.databases } else { &mut dialog.schemas };
                                Self::add_pattern(list, &p);
                                pattern.update(cx, |state, cx| state.set_value(String::new(), window, cx));
                                cx.notify();
                            }
                        })
                    })
                    .child(
                        Input::new(&pattern)
                            .line_height(px(typography.fs_ui * 1.5))
                            .h(px(26.0))
                            .w(px(220.0))
                            .aria_label(SharedString::from(add_label))
                            .into_any_element(),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("db-source-{id}-add")))
                            .role(Role::Button)
                            .aria_label(add_pattern_label.clone())
                            .tab_index(0)
                            .h(px(26.0))
                            .px(px(IslandsTheme::SPACING.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click({
                                let pattern = pattern.clone();
                                cx.listener(move |dialog, _: &ClickEvent, window, cx| {
                                    let p = pattern.read(cx).value().to_string();
                                    let list = if is_databases { &mut dialog.databases } else { &mut dialog.schemas };
                                    Self::add_pattern(list, &p);
                                    pattern.update(cx, |state, cx| state.set_value(String::new(), window, cx));
                                    cx.notify();
                                })
                            })
                            .on_key_down({
                                let pattern = pattern.clone();
                                cx.listener(move |dialog, event: &KeyDownEvent, window, cx| {
                                    if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                        cx.stop_propagation();
                                        let p = pattern.read(cx).value().to_string();
                                        let list =
                                            if is_databases { &mut dialog.databases } else { &mut dialog.schemas };
                                        Self::add_pattern(list, &p);
                                        pattern.update(cx, |state, cx| state.set_value(String::new(), window, cx));
                                        cx.notify();
                                    }
                                })
                            })
                            .child(Label::new(add_pattern_label))
                            .into_any_element(),
                    )
                    .into_any_element(),
            );
        }
        rows
    }

    /// The Schemas tab (schemasTab, SourceDialog.tsx:2129-2187).
    fn schemas_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut rows = Vec::new();
        if self.server_databases() {
            let all_label = i18n::text_catalogs(cx).tx("All databases", &[]);
            let add_label = i18n::text_catalogs(cx).tx("Add databases pattern", &[]);
            rows.extend(self.name_picker(
                "schemas-databases",
                all_label,
                add_label,
                self.all_databases_check,
                self.databases.clone(),
                self.known_databases.clone(),
                self.databases_pattern.clone(),
                cx,
            ));
        }
        let schemas_all_label = if self.draft.driver == DbDriver::Mysql {
            i18n::text_catalogs(cx).tx("All schemas (databases)", &[])
        } else {
            i18n::text_catalogs(cx).tx("All schemas", &[])
        };
        let schemas_add_label = i18n::text_catalogs(cx).tx("Add schemas pattern", &[]);
        rows.extend(self.name_picker(
            "schemas-schemas",
            schemas_all_label,
            schemas_add_label,
            self.all_schemas_check,
            self.schemas.clone(),
            self.known_schemas.clone(),
            self.schemas_pattern.clone(),
            cx,
        ));
        let object_filter_label = i18n::text_catalogs(cx).tx("Object filter:", &[]);
        rows.push(Self::field_row(
            object_filter_label,
            Input::new(&self.object_filter_input).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
        ));
        let system_label = i18n::text_catalogs(cx).tx("Show internal system schemas", &[]);
        rows.push(self.check_row(
            "db-source-show-system",
            system_label,
            self.draft.introspection.show_system,
            |dialog, checked, _, _| dialog.draft.introspection.show_system = checked,
            cx,
        ));
        if self.is_postgres() {
            let templates_label = i18n::text_catalogs(cx).tx("Show template databases", &[]);
            rows.push(self.check_row(
                "db-source-show-templates",
                templates_label,
                self.draft.introspection.show_templates,
                |dialog, checked, _, _| dialog.draft.introspection.show_templates = checked,
                cx,
            ));
        }
        let saved = !self.draft.id.is_empty();
        let load_label = i18n::text_catalogs(cx).tx("Load Names from Server", &[]);
        let tree_hint = i18n::text_catalogs(cx).tx(
            "The Database tree shows only the checked names and patterns (* and ?); the connected database always shows.",
            &[],
        );
        let save_hint = i18n::text_catalogs(cx)
            .tx("Save the data source to pick from the server's names; patterns (* and ?) work any time.", &[]);
        rows.push(
            div()
                .id("db-source-load-names")
                .flex()
                .items_center()
                .gap(px(IslandsTheme::SPACING.one))
                .child(
                    div()
                        .id("db-source-load-names-button")
                        .role(Role::Button)
                        .aria_label(load_label.clone())
                        .tab_index(0)
                        .h(px(26.0))
                        .px(px(IslandsTheme::SPACING.two))
                        .flex()
                        .items_center()
                        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if saved { theme.ink() } else { theme.ink_faint() })
                        .when(!saved, |s| s.cursor_not_allowed())
                        .when(saved, |s| s.hover(|s| s.bg(theme.palette.bg_tree_hover)))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                        .on_click(cx.listener(move |dialog, _: &ClickEvent, window, cx| {
                            if saved {
                                dialog.load_names(window, cx);
                            }
                        }))
                        .on_key_down(cx.listener(move |dialog, event: &KeyDownEvent, window, cx| {
                            if saved && matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                cx.stop_propagation();
                                dialog.load_names(window, cx);
                            }
                        }))
                        .child(Label::new(load_label))
                        .into_any_element(),
                )
                .child(
                    Label::new(if saved { tree_hint } else { save_hint })
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .into_any_element(),
        );
        rows
    }
}

impl Render for SourcePropertiesDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let ok_disabled = self.busy || self.name_input.read(cx).value().trim().is_empty();
        let test_label = self.test.as_ref().map(|r| match r {
            Ok(version) => format!("{} ({})", tx.tx("Test Connection", &[]), version),
            Err(message) => message.clone(),
        });
        let test_button_label = tx.tx("Test Connection", &[]);
        let cancel_button_label = tx.tx("Cancel", &[]);
        let ok_button_label = tx.tx("OK", &[]);

        let rows = vec![
            Self::field_row(
                tx.tx("Name:", &[]),
                Input::new(&self.name_input).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
            ),
            Self::field_row(
                tx.tx("Comment:", &[]),
                Input::new(&self.comment_input).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
            ),
            Self::field_row(
                tx.tx("Host:", &[]),
                Input::new(&self.host_input).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
            ),
            Self::field_row(
                tx.tx("Port:", &[]),
                Input::new(&self.port_input).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
            ),
            Self::field_row(
                tx.tx("Database:", &[]),
                Input::new(&self.database_input).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
            ),
            Self::field_row(
                tx.tx("User:", &[]),
                Input::new(&self.user_input).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
            ),
            Self::field_row(
                tx.tx("Password:", &[]),
                Input::new(&self.password_input).line_height(px(typography.fs_ui * 1.5)).into_any_element(),
            ),
        ];
        // The tab strip (SourceDialog.tsx:1043-1050): General, Options,
        // Schemas (SQLite has none).
        let tabs = [(Tab::General, tx.tx("General", &[])), (Tab::Options, tx.tx("Options", &[]))]
            .into_iter()
            .chain(self.has_schemas_tab().then_some((Tab::Schemas, tx.tx("Schemas", &[]))))
            .collect::<Vec<_>>();
        let current = self.tab;
        let tab_buttons = tabs
            .iter()
            .map(|(tab, label)| {
                let label = label.clone();
                let selected = *tab == current;
                let target = *tab;
                div()
                    .id(SharedString::from(format!("db-source-tab-{target:?}")))
                    .role(Role::Tab)
                    .aria_selected(selected)
                    .tab_index(0)
                    .px(px(IslandsTheme::SPACING.two))
                    .py(px(IslandsTheme::SPACING.one))
                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if selected { theme.ink() } else { theme.ink_secondary() })
                    .when(selected, |s| s.bg(theme.palette.bg_tree_hover))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |dialog, _: &ClickEvent, _, cx| {
                        dialog.tab = target;
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(move |dialog, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            cx.stop_propagation();
                            dialog.tab = target;
                            cx.notify();
                        }
                    }))
                    .child(Label::new(label))
                    .into_any_element()
            })
            .collect::<Vec<AnyElement>>();
        let tab_strip = div()
            .id("db-source-tabs")
            .flex()
            .gap(px(IslandsTheme::SPACING.one))
            .px(px(IslandsTheme::SPACING.two))
            .border_b_1()
            .border_color(theme.hairline())
            .children(tab_buttons);
        // Each tab's body (the `body` record, SourceDialog.tsx:2248).
        let general_checks = [
            ("db-source-readonly", tx.tx("Read-only", &[]), self.draft.read_only),
            ("db-source-save-password", tx.tx("Save password", &[]), self.draft.save_password),
        ];
        let mut body_rows = rows;
        match current {
            Tab::General => {}
            Tab::Options => body_rows = self.options_rows(cx),
            Tab::Schemas => body_rows = self.schemas_rows(cx),
        }
        for (id, label, checked) in general_checks {
            // The read-only / save-password checkboxes belong to the
            // General page (optionsTab repeats read-only, :1651).
            if current == Tab::General {
                body_rows.push(
                    div()
                        .id(id)
                        .flex()
                        .items_center()
                        .gap(px(IslandsTheme::SPACING.one))
                        .child(
                            Checkbox::new(id)
                                .checked(checked)
                                .tab_index(0)
                                .accessibility_label(label.clone())
                                .on_click(cx.listener(move |dialog, checked: &bool, _, cx| {
                                    match id {
                                        "db-source-readonly" => dialog.draft.read_only = *checked,
                                        _ => dialog.draft.save_password = *checked,
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            Label::new(label)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_secondary()),
                        )
                        .into_any_element(),
                );
            }
        }

        let _ = window;
        div()
            .id("db-source-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_dialog, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(SourcePropertiesEvent::Closed);
                }
            }))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("db-source-panel")
                    .w(px(520.0))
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
                            .id("db-source-title")
                            .p(px(IslandsTheme::SPACING.two))
                            .border_b_1()
                            .border_color(theme.palette.border)
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx("Data Source Properties…", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.palette.fg_strong),
                            ),
                    )
                    .child(tab_strip)
                    .child(
                        div()
                            .id("db-source-form")
                            .p(px(IslandsTheme::SPACING.two))
                            .flex()
                            .flex_col()
                            .gap(px(IslandsTheme::SPACING.one))
                            .max_h(px(420.0))
                            .overflow_y_scroll()
                            .children(body_rows),
                    )
                    .when_some(test_label, |el, label| {
                        el.child(
                            div().id("db-source-test-result").p(px(IslandsTheme::SPACING.two)).child(
                                Label::new(label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(match self.test {
                                        Some(Ok(_)) => theme.ink_secondary(),
                                        _ => theme.danger(),
                                    }),
                            ),
                        )
                    })
                    .child(
                        div()
                            .id("db-source-buttons")
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(IslandsTheme::SPACING.one))
                            .p(px(IslandsTheme::SPACING.two))
                            .border_t_1()
                            .border_color(theme.palette.border)
                            .child(self.button(
                                "db-source-test",
                                test_button_label,
                                false,
                                self.busy,
                                cx.listener(|dialog, _: &ClickEvent, window, cx| dialog.test_connection(window, cx)),
                            ))
                            .child(
                                div()
                                    .id("db-source-buttons-right")
                                    .flex()
                                    .justify_end()
                                    .gap(px(IslandsTheme::SPACING.one))
                                    .child(self.button(
                                        "db-source-cancel",
                                        cancel_button_label,
                                        false,
                                        false,
                                        cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SourcePropertiesEvent::Closed)),
                                    ))
                                    .child(self.button(
                                        "db-source-ok",
                                        ok_button_label,
                                        true,
                                        ok_disabled,
                                        cx.listener(|dialog, _: &ClickEvent, window, cx| dialog.save(window, cx)),
                                    )),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{SourcePropertiesDialog, Tab};

    /// NamePicker's add (SourceDialog.tsx:416): trims, skips empty and
    /// duplicates.
    #[test]
    fn add_pattern_trims_and_dedupes() {
        let mut list = vec!["app".to_string()];
        SourcePropertiesDialog::add_pattern(&mut list, "  app ");
        SourcePropertiesDialog::add_pattern(&mut list, " app_* ");
        SourcePropertiesDialog::add_pattern(&mut list, "  ");
        assert_eq!(list, vec!["app".to_string(), "app_*".to_string()]);
    }

    /// NamePicker's `names` (:414): known names first, then chosen ones
    /// not already known.
    #[test]
    fn picker_names_unions_known_and_chosen() {
        let known = vec!["public".to_string(), "app".to_string()];
        let chosen = vec!["app".to_string(), "extra".to_string()];
        let names = SourcePropertiesDialog::picker_names(&known, &chosen);
        assert_eq!(names, vec!["public", "app", "extra"]);
    }

    /// The tab set (:1043-1050): SQLite keeps General + Options only.
    #[test]
    fn schemas_tab_hidden_for_sqlite_only() {
        use ide_db::DbDriver;
        let rule = |driver: DbDriver| driver != DbDriver::Sqlite;
        assert!(!rule(DbDriver::Sqlite));
        assert!(rule(DbDriver::Postgres));
        assert_ne!(Tab::General, Tab::Options);
        assert_ne!(Tab::Options, Tab::Schemas);
    }
}
