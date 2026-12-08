//! The settings surface's sub-dialogs and the tree's file-type override
//! popup, ported from `src/features/settings/`:
//!
//! - `OverrideFileTypePopup` (OverrideFileTypePopup.tsx): the tree context
//!   menu's "Override File Type" picker; choosing writes
//!   `files.fileTypeOverrides` through `settings_set` and the shell reloads
//!   the settings snapshot (fileTypesRuntime.ts writeOverride).
//!
//! SettingsSyncPane stays deferred: the shell's Settings window has no
//! Settings Sync page, and Sync Now needs the frontend's syncable-storage
//! model (templates, macros, ui, the plugin list) the shell does not have.
//! Download JDK, Interpreter Paths and Add Python Interpreter live in the
//! shell's interpreters module (lane J).

use crate::editor::refactor_dialogs::{DialogChrome, chrome, dialog_button};
use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, ParentElement, Render,
    Styled, Window, div, px, relative,
};
use ide_gpui::platform::i18n::text_catalogs;
use ide_gpui::platform::ipc;

const INPUT_HEIGHT: f32 = 30.0;

/// The popup's inline notes (the TS menu's empty state).
fn note_text(id: &'static str, text: String, cx: &App) -> impl IntoElement {
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let typography = IslandsTheme::TYPOGRAPHY;
    div()
        .id(id)
        .font_family(typography.font_ui)
        .text_size(px(typography.fs_ui))
        .text_color(theme.ink_secondary())
        .line_height(relative(1.4))
        .child(text)
}

// ---------------------------------------------------------------------------
// Override File Type popup (OverrideFileTypePopup.tsx).

pub struct OverrideFileTypePopup {
    current: Option<String>,
    options: Vec<LanguageOption>,
    filter: Entity<InputState>,
    selected: usize,
    pub(crate) focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
}

#[derive(Clone)]
struct LanguageOption {
    id: String,
    name: String,
}

pub enum OverrideFileTypeEvent {
    /// The chosen language id, or None to revert (file.revertFileTypeOverride).
    Chosen(Option<String>),
    Cancelled,
}

impl EventEmitter<OverrideFileTypeEvent> for OverrideFileTypePopup {}

impl OverrideFileTypePopup {
    /// fileTypesRuntime.ts overrideMenu: the languages the registry knows,
    /// plus the current override marked selected.
    pub fn new(current: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let registry = ipc::host(cx).languages.clone();
        let mut options: Vec<LanguageOption> =
            registry.all().iter().map(|l| LanguageOption { id: l.id.to_string(), name: l.name.clone() }).collect();
        options.sort_by(|a, b| a.name.cmp(&b.name));
        let filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(text_catalogs(cx).tx("Filter languages", &[])));
        cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self {
            current,
            options,
            filter,
            selected: 0,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
        }
    }

    fn shown(&self, filter: &str, _cx: &App) -> Vec<usize> {
        let needle = filter.trim().to_lowercase();
        (0..self.options.len())
            .filter(|i| {
                let o = &self.options[*i];
                needle.is_empty() || o.name.to_lowercase().contains(&needle) || o.id.to_lowercase().contains(&needle)
            })
            .collect()
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        let language = self.current_language_id(cx);
        cx.emit(OverrideFileTypeEvent::Chosen(language));
    }

    fn current_language_id(&self, _cx: &App) -> Option<String> {
        let value = self.filter.read(_cx).value().clone();
        self.shown(&value, _cx).get(self.selected).map(|i| self.options[*i].id.clone())
    }
}

impl Render for OverrideFileTypePopup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = text_catalogs(cx).tx("Override File Type", &[]).to_string();
        let filter_text = self.filter.read(cx).value().to_string();
        let shown = self.shown(&filter_text, cx);
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let empty_label = text_catalogs(cx).tx("No languages match.", &[]).to_string();

        let body = if shown.is_empty() {
            note_text("override-empty", empty_label, cx).into_any_element()
        } else {
            let rows: Vec<AnyElement> = shown
                .iter()
                .enumerate()
                .map(|(row, i)| {
                    let option = &self.options[*i];
                    let is_current = self.current.as_deref() == Some(option.id.as_str());
                    let is_selected = row == self.selected;
                    let name = option.name.clone();
                    let id_label = option.id.clone();
                    div()
                        .id(("override-row", row))
                        .role(Role::ListBoxOption)
                        .aria_selected(is_selected)
                        .track_focus(&self.focus_handle)
                        .w_full()
                        .px(px(spacing.two))
                        .h(px(INPUT_HEIGHT))
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .when(is_selected, |s| s.bg(theme.palette.bg_stripe_hover))
                        .when(!is_selected, |s| s.hover(|s| s.bg(theme.palette.bg_tree_hover)))
                        .child(
                            Label::new(name)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(if is_selected { theme.ink() } else { theme.ink_secondary() }),
                        )
                        .child(
                            Label::new(id_label)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_faint()),
                        )
                        .when(is_current, |s| {
                            s.child(div().ml_auto().child(Label::new(text_catalogs(cx).tx("Current", &[]).to_string())))
                        })
                        .into_any_element()
                })
                .collect();
            div()
                .id("override-list")
                .flex()
                .flex_col()
                .children(rows)
                .on_mouse_down(
                    gpui_kit::gpui::MouseButton::Left,
                    cx.listener(|_, _: &gpui_kit::gpui::MouseDownEvent, _, cx| cx.stop_propagation()),
                )
                .into_any_element()
        };

        let filter_entity = self.filter.clone();
        let body_wrapper = div()
            .id("override-body")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(Input::new(&filter_entity))
            .child(body);

        let cancel = dialog_button(
            "override-cancel",
            text_catalogs(cx).tx("Cancel", &[]).to_string(),
            false,
            false,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            cx.emit(OverrideFileTypeEvent::Cancelled);
        }));

        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body: body_wrapper.into_any_element(),
                footer: vec![cancel.into_any_element()],
                width: 360.0,
            },
            cx,
        );

        div()
            .id("override-file-type-wrap")
            .size_full()
            .on_key_down(cx.listener(|this, event: &gpui_kit::gpui::KeyDownEvent, _, cx| {
                match event.keystroke.key.as_ref() {
                    "escape" => {
                        cx.stop_propagation();
                        cx.emit(OverrideFileTypeEvent::Cancelled);
                    }
                    "down" => {
                        cx.stop_propagation();
                        let len = this.shown(&this.filter.read(cx).value().clone(), cx).len();
                        if len > 0 {
                            this.selected = (this.selected + 1).min(len - 1);
                            cx.notify();
                        }
                    }
                    "up" => {
                        cx.stop_propagation();
                        this.selected = this.selected.saturating_sub(1);
                        cx.notify();
                    }
                    "enter" => {
                        cx.stop_propagation();
                        this.choose(cx);
                    }
                    _ => {}
                }
            }))
            .child(frame)
    }
}

// ---------------------------------------------------------------------------
// The settings dialogs' single overlay slot (refactor_dialogs.rs's
// RefactorDialog pattern): the Shell mounts one Option<Entity<SettingsDialog>>.

/// Which settings dialog is up; the shell's drain arms build the inner
/// entities and subscribe per-kind at the open helpers.
pub enum SettingsDialogKind {
    OverrideFileType(Entity<OverrideFileTypePopup>),
}

pub struct SettingsDialog {
    kind: SettingsDialogKind,
}

impl SettingsDialog {
    pub fn new(kind: SettingsDialogKind, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self { kind }
    }

    pub fn kind(&self) -> &SettingsDialogKind {
        &self.kind
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.kind {
            SettingsDialogKind::OverrideFileType(dialog) => {
                dialog.update(cx, |dialog, cx| window.focus(&dialog.focus_handle, cx));
            }
        }
        cx.notify();
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The popup carries the full scrim+panel; the root only mounts it.
        let kind: AnyElement = match &self.kind {
            SettingsDialogKind::OverrideFileType(dialog) => dialog.clone().into_any_element(),
        };
        let _ = cx;
        div().id("settings-dialog-root").size_full().child(kind)
    }
}
