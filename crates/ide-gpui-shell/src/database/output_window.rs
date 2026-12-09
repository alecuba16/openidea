//! The Database Output tool window (database/index.ts:77-86
//! registerToolWindow, id "databaseOutput" outputDestination.ts:4, anchor
//! bottom, stripe "onUse", sessionContent, order 9): the output half of
//! the database results, the SQL client picker plus the Output tab.
//! The reference's DatabaseOutput picks the client from the active SQL
//! console, the manual selection and the paths with results
//! (DatabaseOutput.tsx:30-55); the port keeps the shell's per-path
//! results models (main.rs's database_results) as the client set, and
//! without any it shows the honest "No SQL client" placeholder
//! (DatabaseOutput.tsx:76). The "Open Client in Editor" button
//! (DatabaseOutput.tsx:84-88) opens the selected console file.

use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::{IconName, Sizable};
use gpui_kit::gpui::ClickEvent;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, EventEmitter, FocusHandle, InteractiveElement, ParentElement, Render, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use std::path::PathBuf;

/// The placeholder, the TS literal (DatabaseOutput.tsx:76).
pub const NO_SQL_CLIENT: &str = "No SQL client";
/// The picker's aria label (DatabaseOutput.tsx:75 `tx("SQL client")`).
pub const SQL_CLIENT: &str = "SQL client";
/// The header tab (ResultsContent's Output tab, store.ts OUTPUT_TAB).
pub const OUTPUT_TAB: &str = "Output";
/// The toolbar button's title (DatabaseOutput.tsx:85).
pub const OPEN_CLIENT_IN_EDITOR: &str = "Open Client in Editor";

/// What the pane tells the shell about: the Open Client in Editor click
/// (the shell owns editor opening, DatabaseOutput.tsx:88
/// editorService().openFile).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DatabaseOutputEvent {
    /// Open the selected console file in the editor (path, focus: true).
    OpenClient(PathBuf),
}

impl EventEmitter<DatabaseOutputEvent> for DatabaseOutputPane {}

/// The Database Output tool window pane.
pub struct DatabaseOutputPane {
    theme: IslandsTheme,
    /// The console paths with results or output, the reference's client
    /// set (DatabaseOutput.tsx:30-39 `clients`); the last one is the
    /// default selection (`.at(-1)`).
    clients: Vec<PathBuf>,
    /// The manual selection (DatabaseOutput.tsx:24 `manual`), None
    /// while the default holds.
    manual: Option<PathBuf>,
    focus_handle: FocusHandle,
}

impl DatabaseOutputPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            clients: Vec::new(),
            manual: None,
            focus_handle: cx.focus_handle(),
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this
    }

    /// The pane's focus root (the shell's bottom-slot focus routing).
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Sets the client set (the shell's results paths, recency order):
    /// keeps the manual selection when it survives, otherwise the last
    /// path is the default (DatabaseOutput.tsx:52 `path = manual ??
    /// editor ?? clients.at(-1)`).
    pub fn set_clients(&mut self, clients: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.clients = clients;
        if let Some(manual) = self.manual.clone()
            && !self.clients.contains(&manual)
        {
            self.manual = None;
        }
        cx.notify();
    }

    /// The selected client path, or None without clients (the disabled
    /// placeholder state).
    pub fn selected(&self) -> Option<&PathBuf> {
        resolve_selected(&self.manual, &self.clients)
    }

    /// The Output header: the tab strip the ResultsContent shows
    /// (store.ts OUTPUT_TAB, ResultsView.tsx:663 output row).
    fn header(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = theme.typography();
        let spacing = IslandsTheme::SPACING;
        let label = i18n::text_catalogs(cx).tx(OUTPUT_TAB, &[]).to_string();
        div().id("database-output-header").flex().flex_none().items_center().h(px(26.0)).px(px(spacing.two)).child(
            Label::new(label)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_secondary()),
        )
    }

    /// The client picker row: the SQL client select plus the Open Client
    /// in Editor button (DatabaseOutput.tsx:72-91). The kit Select needs
    /// a window-scoped state entity, so the row is the select's disabled
    /// placeholder form until a client exists; with clients it renders
    /// the current client's name and the button opens it.
    fn client_row(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = theme.typography();
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let selected = self.selected().cloned();
        // DatabaseOutput.tsx:76: the placeholder when no client is bound,
        // the select disabled (`disabled={!choices.length}`).
        let placeholder = tx.tx(NO_SQL_CLIENT, &[]).to_string();
        let aria = tx.tx(SQL_CLIENT, &[]).to_string();
        let button_title = tx.tx(OPEN_CLIENT_IN_EDITOR, &[]).to_string();
        let p = &theme.palette;
        let icon_variant =
            ButtonCustomVariant::new(cx).color(p.danger.alpha(0.)).foreground(p.fg_muted).hover(p.bg_toolbar_hover);
        let mut row = div()
            .id("database-output-clients")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(26.0));
        match selected {
            Some(path) => {
                // The bound client's name (DatabaseOutput.tsx:51-59's
                // label: the basename, the target suffix is deferred
                // until the pane sees sources).
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                row = row
                    .child(
                        Label::new(name)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Button::new("db-output-open-client")
                            .icon(IconName::FileText)
                            .accessibility_label(button_title.clone())
                            .tooltip(button_title)
                            .xsmall()
                            .compact()
                            .custom(icon_variant)
                            .on_click(cx.listener(move |pane, _: &ClickEvent, _window, cx| {
                                cx.emit(DatabaseOutputEvent::OpenClient(path.clone()));
                                let _ = pane;
                            })),
                    );
            }
            None => {
                row = row.child(
                    div()
                        .id("db-output-client-select")
                        .role(Role::ComboBox)
                        .aria_label(aria)
                        .flex()
                        .items_center()
                        .opacity(0.5)
                        .child(
                            Label::new(placeholder)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        ),
                );
            }
        }
        row.into_any_element()
    }

    /// The output body: the latest output lines of the selected client
    /// are the shell's to render (the pane only frames the surface);
    /// without a client the area stays empty, matching the reference's
    /// empty ResultsContent.
    fn body(&self) -> impl IntoElement {
        let theme = self.theme.clone();
        div().id("database-output-body").flex_1().min_h_0().overflow_y_scroll().bg(theme.island())
    }
}

/// DatabaseOutput.tsx:52: `path = manual ?? editor ?? clients.at(-1)`:
/// the manual selection when it still exists in the client set, the
/// latest client otherwise.
fn resolve_selected<'a>(manual: &'a Option<PathBuf>, clients: &'a [PathBuf]) -> Option<&'a PathBuf> {
    manual.as_ref().filter(|m| clients.contains(*m)).or_else(|| clients.last())
}

impl Render for DatabaseOutputPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut pane = div()
            .id("database-output-window")
            .role(Role::Group)
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(self.theme.island());
        pane = pane.child(self.header(cx));
        pane = pane.child(self.client_row(cx));
        pane = pane.child(self.body());
        pane
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_match_the_reference_text() {
        assert_eq!(NO_SQL_CLIENT, "No SQL client");
        assert_eq!(SQL_CLIENT, "SQL client");
        assert_eq!(OUTPUT_TAB, "Output");
        assert_eq!(OPEN_CLIENT_IN_EDITOR, "Open Client in Editor");
    }

    #[test]
    fn selected_defaults_to_the_latest_client() {
        // DatabaseOutput.tsx:52: `manual ?? editor ?? clients.at(-1)`.
        let clients = vec![PathBuf::from("/p/a.sql"), PathBuf::from("/p/b.sql")];
        assert_eq!(resolve_selected(&None, &clients), Some(&PathBuf::from("/p/b.sql")));
        assert_eq!(resolve_selected(&Some(PathBuf::from("/p/a.sql")), &clients), Some(&PathBuf::from("/p/a.sql")));
    }

    #[test]
    fn no_clients_is_none() {
        assert_eq!(resolve_selected(&None, &[]), None);
        assert_eq!(resolve_selected(&Some(PathBuf::from("/p/gone.sql")), &[]), None);
    }

    #[test]
    fn manual_selection_drops_when_the_client_set_lacks_it() {
        // DatabaseOutput.tsx:44-47 keeps the manual selection per path;
        // a set without it falls back to the latest client.
        let clients = vec![PathBuf::from("/p/b.sql")];
        assert_eq!(resolve_selected(&Some(PathBuf::from("/p/a.sql")), &clients), Some(&PathBuf::from("/p/b.sql")));
    }
}
