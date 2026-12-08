//! IDEA's "New" popup (NewPopup.tsx:16): the New › items under a
//! "Search for file type" filter field. The shell's tree keeps its
//! inline pending input for plain create/rename; this popup is the
//! typed form: the entry list (New File / New Directory first, then
//! the language file kinds from `languages/`'s extensions), filtered
//! case-insensitively by substring. There is no template backend to
//! verify (the TS rows come from resolveMenuItems' template actions);
//! picking a language kind creates an empty file with that extension,
//! which is the honest limit of the port - noted in the summary.
//!
//! Keyboard: typing filters, up/down move (wrapped, the TS
//! listNavigate), Enter creates, Escape closes; focus lands on the
//! filter field first and returns to the tree on close.

use std::path::PathBuf;

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::AnyElement;
use gpui_kit::gpui::SharedString;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Window, div, px};

const LIST_HEIGHT: f32 = 240.0;

/// One selectable row: label plus what picking it does. `kind`'s
/// extension is appended to the typed name.
#[derive(Clone, Debug, PartialEq)]
pub struct NewPopupRow {
    pub label: String,
    pub extension: Option<String>,
}

/// The fixed head rows (NewPopup.tsx's New File / New Directory).
pub fn base_rows() -> Vec<NewPopupRow> {
    vec![
        NewPopupRow { label: "File".into(), extension: None },
        NewPopupRow { label: "Directory".into(), extension: None },
    ]
}

/// The filtered rows for `query` (newPopupRows): base rows plus the
/// extension list, label substring match, case-insensitive.
pub fn filter_rows(items: &[NewPopupRow], query: &str) -> Vec<NewPopupRow> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return items.to_vec();
    }
    items.iter().filter(|row| row.label.to_lowercase().contains(&q)).cloned().collect()
}

/// The effective name for the picked row (NewPopup's Enter on the
/// tree's inline create contract): the typed name, plus the row's
/// extension unless already typed.
pub fn effective_name(typed: &str, row: &NewPopupRow) -> String {
    let typed = typed.trim();
    match &row.extension {
        Some(ext) if !typed.to_lowercase().ends_with(&format!(".{ext}").to_lowercase()) => {
            format!("{typed}.{ext}")
        }
        _ => typed.to_string(),
    }
}

pub enum NewPopupEvent {
    /// Enter/click on a row: create `path` (dir when the row is the
    /// Directory row, else a file) under `dir`.
    Create { dir: PathBuf, path: PathBuf, is_dir: bool },
    /// Escape or the close path.
    Closed,
}

pub struct NewPopup {
    dir: PathBuf,
    rows: Vec<NewPopupRow>,
    query: String,
    typed: String,
    active: usize,
    focus_handle: FocusHandle,
    input_focus_handle: FocusHandle,
}

impl NewPopup {
    pub fn new(dir: PathBuf, rows: Vec<NewPopupRow>, cx: &mut Context<Self>) -> Self {
        Self {
            dir,
            rows,
            query: String::new(),
            typed: String::new(),
            active: 0,
            focus_handle: cx.focus_handle(),
            input_focus_handle: cx.focus_handle(),
        }
    }

    /// Focuses the filter field (data-autofocus, NewPopup.tsx:59).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.input_focus_handle, cx);
        cx.notify();
    }

    fn shown(&self) -> Vec<NewPopupRow> {
        filter_rows(&self.rows, &self.query)
    }

    fn move_active(&mut self, down: bool, cx: &mut Context<Self>) {
        let len = self.shown().len();
        if len == 0 {
            return;
        }
        self.active = if down { (self.active + 1) % len } else { (self.active + len - 1) % len };
        cx.notify();
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown();
        if shown.is_empty() || self.typed.trim().is_empty() {
            return;
        }
        let row = shown[self.active.min(shown.len() - 1)].clone();
        let name = effective_name(&self.typed, &row);
        if name.is_empty() {
            return;
        }
        let is_dir = row.label == "Directory";
        let path = self.dir.join(&name);
        cx.emit(NewPopupEvent::Create { dir: self.dir.clone(), path, is_dir });
        window.prevent_default();
        cx.emit(NewPopupEvent::Closed);
    }

    fn row(&mut self, row: &NewPopupRow, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let active = index == self.active;
        div()
            .id(SharedString::from(format!("new-row-{index}")))
            .flex()
            .items_center()
            .h(px(24.0))
            .px(px(spacing.two))
            .when(active, |s| s.bg(theme.palette.bg_stripe_hover))
            .when(!active, |s| s.hover(|s| s.bg(theme.palette.bg_tree_hover)))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.active = index;
                this.pick(window, cx);
            }))
            .child(
                Label::new(row.label.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() }),
            )
            .into_any_element()
    }
}

impl Focusable for NewPopup {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<NewPopupEvent> for NewPopup {}

impl Render for NewPopup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let search_label = tx.tx("Search for file type", &[]).to_string();
        let empty_label = tx.tx("Nothing found", &[]).to_string();
        let name_label = tx.tx("Name", &[]).to_string();
        let input_focus = self.input_focus_handle.clone();
        let shown: Vec<NewPopupRow> = self.shown();
        let typed = self.typed.clone();
        let mut items: Vec<AnyElement> = Vec::new();
        for (index, row) in shown.iter().enumerate() {
            items.push(self.row(row, index, cx));
        }

        let list = div()
            .id("new-list")
            .flex()
            .flex_col()
            .h(px(LIST_HEIGHT))
            .overflow_y_scroll()
            .px(px(spacing.one))
            .when(items.is_empty(), |s| {
                s.child(
                    div().id("new-empty").flex().items_center().h(px(24.0)).px(px(spacing.two)).child(
                        Label::new(empty_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_faint()),
                    ),
                )
            })
            .children(items);

        let panel = div()
            .id("new-panel")
            .w(px(320.0))
            .flex()
            .flex_col()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .overflow_hidden()
            .shadow_lg()
            .child(
                div()
                    .id("new-name-field")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .p(px(spacing.two))
                    .child(
                        Label::new(name_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        div()
                            .id("new-name-input")
                            .track_focus(&input_focus)
                            .h(px(26.0))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .border_1()
                            .border_color(theme.hairline())
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                match event.keystroke.key.as_ref() {
                                    "escape" => {
                                        cx.stop_propagation();
                                        cx.emit(NewPopupEvent::Closed);
                                    }
                                    "enter" => {
                                        cx.stop_propagation();
                                        this.pick(window, cx);
                                    }
                                    "down" => {
                                        cx.stop_propagation();
                                        this.move_active(true, cx);
                                    }
                                    "up" => {
                                        cx.stop_propagation();
                                        this.move_active(false, cx);
                                    }
                                    k if k.len() == 1
                                        && !event.keystroke.modifiers.control
                                        && !event.keystroke.modifiers.platform =>
                                    {
                                        this.typed.push_str(k);
                                        cx.notify();
                                    }
                                    "backspace" => {
                                        this.typed.pop();
                                        cx.notify();
                                    }
                                    _ => {}
                                }
                            }))
                            .child(
                                Label::new(if typed.is_empty() {
                                    SharedString::from(search_label.clone())
                                } else {
                                    SharedString::from(typed.clone())
                                })
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(if typed.is_empty() {
                                    theme.ink_faint()
                                } else {
                                    theme.ink()
                                }),
                            ),
                    ),
            )
            .child(list);

        let overlay_focus = self.focus_handle.clone();
        div()
            .id("new-overlay")
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .bg(theme.frame().opacity(0.5))
            .track_focus(&overlay_focus)
            .child(
                div().id("new-anchor").absolute().top(px(spacing.four * 4.0)).left(px(spacing.four * 8.0)).child(panel),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_rows_substring_case_insensitive() {
        let rows = vec![
            NewPopupRow { label: "File".into(), extension: None },
            NewPopupRow { label: "Rust File".into(), extension: Some("rs".into()) },
        ];
        assert_eq!(filter_rows(&rows, "").len(), 2);
        assert_eq!(filter_rows(&rows, "rus").len(), 1);
        assert_eq!(filter_rows(&rows, "rus")[0].label, "Rust File");
        assert!(filter_rows(&rows, "zzz").is_empty());
    }

    #[test]
    fn effective_name_appends_extension_once() {
        let row = NewPopupRow { label: "Rust File".into(), extension: Some("rs".into()) };
        assert_eq!(effective_name("main", &row), "main.rs");
        assert_eq!(effective_name("main.rs", &row), "main.rs");
        assert_eq!(effective_name("Main.RS", &row), "Main.RS");
    }

    #[test]
    fn base_rows_head_the_list() {
        let rows = base_rows();
        assert_eq!(rows[0].label, "File");
        assert_eq!(rows[1].label, "Directory");
    }
}
