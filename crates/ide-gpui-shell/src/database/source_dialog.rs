//! Data Source Properties (SourceDialog.tsx's General subset): name,
//! comment, host / port / database / user / password, read-only and
//! save-password, Test Connection, OK saving through the `db_save_sources`
//! and `db_set_password` pair (saveSource, store.ts:707-742). The Options /
//! SSH/SSL / Schemas / Advanced tabs stay honest notices; the surface
//! rides the tree's overlay pattern (ObjectDialog).

use super::sources::SourcesEdit;
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{
    AnyElement, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_kit::{App, AppContext, StatefulInteractiveElement};
use ide_db::DataSource;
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
        Self {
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
            busy: false,
            test: None,
            focus_handle: cx.focus_handle(),
        }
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

        let mut rows = vec![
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
        for (id, label, checked) in [
            ("db-source-readonly", tx.tx("Read-only", &[]), self.draft.read_only),
            ("db-source-save-password", tx.tx("Save password", &[]), self.draft.save_password),
        ] {
            rows.push(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(Checkbox::new(id).checked(checked).tab_index(0).accessibility_label(label.clone()).on_click(
                        cx.listener(move |dialog, checked: &bool, _, cx| {
                            match id {
                                "db-source-readonly" => dialog.draft.read_only = *checked,
                                _ => dialog.draft.save_password = *checked,
                            }
                            cx.notify();
                        }),
                    ))
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_secondary()),
                    )
                    .into_any_element(),
            );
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
                                Label::new(tx.tx("Data Source Properties…", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.palette.fg_strong),
                            ),
                    )
                    .child(
                        div()
                            .id("db-source-form")
                            .p(px(IslandsTheme::SPACING.two))
                            .flex()
                            .flex_col()
                            .gap(px(IslandsTheme::SPACING.one))
                            .children(rows),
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
                                tx.tx("Test Connection", &[]),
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
                                        tx.tx("Cancel", &[]),
                                        false,
                                        false,
                                        cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SourcePropertiesEvent::Closed)),
                                    ))
                                    .child(self.button(
                                        "db-source-ok",
                                        tx.tx("OK", &[]),
                                        true,
                                        ok_disabled,
                                        cx.listener(|dialog, _: &ClickEvent, window, cx| dialog.save(window, cx)),
                                    )),
                            ),
                    ),
            )
    }
}
