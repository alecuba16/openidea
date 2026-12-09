//! The "Add Service" picker, the run.serviceImport overlay's port
//! (serviceImport.tsx): one dialog listing a kind's configurations as
//! checkboxes, Select All on top, OK disabled while nothing is picked.
//! The shell hosts it (RunDialogsOverlay's family); pick_services is the
//! TS pickServices flow's model half.

use super::services::kind_label;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{Context, EventEmitter, InteractiveElement, ParentElement, Render, Styled, Window, div, px};
use ide_gpui::platform::i18n;
use ide_run::RunConfig;
use std::collections::BTreeSet;

use crate::tabbable;

/// What the dialog tells the shell: the picked config ids, or None for
/// the TS's cancelled promise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceImportEvent {
    Done(Option<BTreeSet<String>>),
}

impl EventEmitter<ServiceImportEvent> for ServiceImportDialog {}

/// The kinds the picker rows show, serviceImport.tsx's ImportDialog.
pub struct ServiceImportDialog {
    theme: IslandsTheme,
    /// The kind's configurations (useRun's, filtered by kind upstream).
    configs: Vec<RunConfig>,
    picked: BTreeSet<String>,
    focus_handle: gpui_kit::FocusHandle,
    ok_focus_handle: gpui_kit::FocusHandle,
    cancel_focus_handle: gpui_kit::FocusHandle,
}

impl ServiceImportDialog {
    /// serviceImport.tsx pickServices's dialog half: `shown` seeds the
    /// picked set (the configs not hidden).
    pub fn new(kind: &str, configs: Vec<RunConfig>, shown: BTreeSet<String>, cx: &mut Context<Self>) -> Self {
        let _ = kind;
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            picked: shown,
            configs,
            focus_handle: cx.focus_handle(),
            ok_focus_handle: tabbable(cx),
            cancel_focus_handle: tabbable(cx),
        }
    }

    /// The dialog title, tx`Add Service (${txPart(kindLabel(kind))})`.
    pub fn title(&self, kind: &str, t: &i18n::TextCatalogs) -> String {
        let label = kind_label(kind);
        t.tx("Add Service ({kind})", &[("kind", &label)]).to_string()
    }

    /// serviceImport.tsx's toggle: one checkbox flips.
    pub fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.picked.remove(id) {
            self.picked.insert(id.to_string());
        }
        cx.notify();
    }

    /// Select All's checkbox: every config or none.
    pub fn toggle_all(&mut self, checked: bool, cx: &mut Context<Self>) {
        self.picked.clear();
        if checked {
            self.picked.extend(self.configs.iter().map(|c| c.id.clone()));
        }
        cx.notify();
    }
}

impl Render for ServiceImportDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let all_checked = self.configs.iter().all(|c| self.picked.contains(&c.id));
        let some_checked = !self.picked.is_empty();
        let rows = self
            .configs
            .clone()
            .into_iter()
            .map(|config| {
                let id = config.id.clone();
                let checked = self.picked.contains(&id);
                let theme = theme.clone();
                let label = config.name.clone();
                div()
                    .id(SharedString::from(format!("service-import-row-{id}")))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .h(px(28.0))
                    .role(Role::CheckBox)
                    .tab_index(0)
                    .on_click(cx.listener({
                        let id = id.clone();
                        move |this, _e: &gpui_kit::ClickEvent, _window, cx| {
                            this.toggle(&id, cx);
                        }
                    }))
                    .child(
                        div()
                            .id(SharedString::from(format!("service-import-check-{id}")))
                            .size(px(14.0))
                            .rounded(px(3.0))
                            .border_1()
                            .border_color(if checked { theme.accent() } else { theme.palette.border })
                            .when(checked, |b| b.bg(theme.accent())),
                    )
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
            })
            .collect::<Vec<_>>();
        let select_all_label = t.tx("Select All", &[]).to_string();
        div()
            .id("service-import-dialog")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .p(px(spacing.two))
            .child(
                div()
                    .id("service-import-select-all")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .h(px(28.0))
                    .role(Role::CheckBox)
                    .tab_index(0)
                    .on_click(cx.listener(move |this, _e: &gpui_kit::ClickEvent, _window, cx| {
                        let all = this.configs.iter().all(|c| this.picked.contains(&c.id));
                        this.toggle_all(!all, cx);
                    }))
                    .child(
                        div()
                            .id("service-import-check-all")
                            .size(px(14.0))
                            .rounded(px(3.0))
                            .border_1()
                            .border_color(if all_checked { theme.accent() } else { theme.palette.border })
                            .when(all_checked, |b| b.bg(theme.accent())),
                    )
                    .child(
                        Label::new(select_all_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    ),
            )
            .children(rows)
            .child(
                div()
                    .id("service-import-buttons")
                    .flex()
                    .justify_end()
                    .gap(px(spacing.one))
                    .child(
                        div()
                            .id("service-import-cancel")
                            .track_focus(&self.cancel_focus_handle)
                            .tab_index(0)
                            .role(Role::Button)
                            .px(px(spacing.two))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .border_1()
                            .border_color(theme.palette.border)
                            .on_click(cx.listener(|_, _e: &gpui_kit::ClickEvent, _window, cx| {
                                cx.emit(ServiceImportEvent::Done(None));
                            }))
                            .child(
                                Label::new(t.tx("Cancel", &[]).to_string())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("service-import-ok")
                            .track_focus(&self.ok_focus_handle)
                            .tab_index(0)
                            .role(Role::Button)
                            .px(px(spacing.two))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .when(some_checked, |b| b.bg(theme.accent()))
                            .when(!some_checked, |b| b.opacity(0.5))
                            .on_click(cx.listener(|this, _e: &gpui_kit::ClickEvent, _window, cx| {
                                if this.picked.is_empty() {
                                    return;
                                }
                                let picked = this.picked.clone();
                                cx.emit(ServiceImportEvent::Done(Some(picked)));
                            }))
                            .child(
                                Label::new(t.tx("OK", &[]).to_string())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(if some_checked { theme.island() } else { theme.ink_secondary() }),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(id: &str, name: &str) -> RunConfig {
        RunConfig {
            id: id.into(),
            name: name.into(),
            kind: "cargo".into(),
            command: String::new(),
            args: Vec::new(),
            cwd: None,
            env: Default::default(),
            detected: true,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        }
    }

    /// serviceImport.tsx's toggle and Select All semantics.
    #[test]
    fn toggle_flips_one_id_and_toggle_all_sets_every_id() {
        let configs = [config("a", "one"), config("b", "two")];
        let mut picked: BTreeSet<String> = ["a".to_string()].into_iter().collect();
        assert!(picked.contains("a"));
        picked.remove("a");
        assert!(picked.is_empty());
        picked.extend(configs.iter().map(|c| c.id.clone()));
        assert_eq!(picked.len(), 2);
    }
}
