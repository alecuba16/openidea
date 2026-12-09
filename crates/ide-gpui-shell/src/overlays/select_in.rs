//! Select In… (navigate.selectIn, project-tree/actions.ts:135): the
//! popup of the places that can show the active editor's file. The TS
//! popup nests the view modes under a Project View row; the port's
//! overlays are flat single-card surfaces (no nested popup primitive),
//! so the modes render as one indented section under the Project View
//! header row, Enter on the header revealing in the plain Project mode.
//! The TS `selectIn` menu-group contributions and plugin panes have no
//! port contribution surface; both gaps ride the absent pane registry.
//! The TS anchors to the editor; the shell centers it like the other
//! overlays.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{
    Context, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    SharedString, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_kit::{MouseButton, MouseDownEvent, StatefulInteractiveElement};
use ide_gpui::platform::i18n;
use std::path::{Path, PathBuf};

use crate::tree::ViewMode;

/// What one Select In row does when picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectInTarget {
    /// Project View: the modes that can show the path (mode rows are
    /// disabled when the path is not in the pane, store.ts:1768 modeShows);
    /// `None` is the Project View header, the plain project pane.
    ProjectView(Option<ViewMode>),
    /// Reveal in Finder (fileManager.ts revealInFileManager).
    RevealInFileManager,
    /// The terminal row (terminal.openAt): no per-directory spawn in the
    /// port's terminal pane (sessions spawn at the project root), so the
    /// row activates the terminal instead of opening the parent dir.
    Terminal,
}

/// One Select In row: a label, whether the path can show there, and what
/// picking it runs (selectInTargets, actions.ts:137-169).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectInRow {
    pub label: String,
    pub target: SelectInTarget,
    pub disabled: bool,
    /// The indented view-mode rows (the TS submenu rows).
    pub indented: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectInEvent {
    /// Run the row: the shell owns the tree, editor and reveal surfaces.
    Run(SelectInTarget),
    Closed,
}

/// The Select In popup over the active editor's file (or the tree's
/// selection when the editor is not a file, the `path ?? activePath()`
/// fallback reversed: TS always targets the editor, the port also lets
/// the tree's selected row stand in when no editor file exists).
pub struct SelectInPopup {
    theme: crate::theme::IslandsTheme,
    path: PathBuf,
    rows: Vec<SelectInRow>,
    selected: usize,
    focus_handle: FocusHandle,
}

impl SelectInPopup {
    /// The view-mode rows (actions.ts:141-149): one per mode, disabled when
    /// `mode_shows` says the path is not in the pane. Pure so the engine
    /// gating (the caller's list) is unit-testable.
    pub fn mode_rows(
        modes: Vec<ViewMode>,
        mode_shows: impl Fn(&ViewMode, &Path) -> bool,
        path: &Path,
        tx: &ide_gpui::platform::i18n::TextCatalogs,
    ) -> Vec<SelectInRow> {
        modes
            .into_iter()
            .map(|mode| {
                let disabled = !mode_shows(&mode, path);
                SelectInRow {
                    label: mode.label(tx),
                    target: SelectInTarget::ProjectView(Some(mode)),
                    disabled,
                    indented: true,
                }
            })
            .collect()
    }

    /// The rows for `path` (selectInTargets): the Project View section
    /// with a row per mode gated by `mode_shows`, then Reveal in Finder
    /// and Terminal. Navigation Bar exists as an action in the port but
    /// is the breadcrumbs popup, not a file target; TS shows it only for
    /// the active editor's own path and the popup already is over that
    /// path, so the row is a gap comment only.
    pub fn new(
        path: PathBuf,
        modes: Vec<ViewMode>,
        mode_shows: impl Fn(&ViewMode, &Path) -> bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let tx = i18n::text_catalogs(cx);
        let mut rows = vec![SelectInRow {
            label: tx.tx("Project View", &[]),
            target: SelectInTarget::ProjectView(None),
            disabled: false,
            indented: false,
        }];
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        // VIEW_MODES rows (actions.ts:141-149): the caller filters the
        // engine panes by availability (`mode !== "unity" || unity`).
        rows.extend(Self::mode_rows(modes, mode_shows, &path, &tx));
        // No menuGroupItems("selectIn") contributions: no port
        // contribution surface. No Navigation Bar row: the port's
        // navigate.navigationBar is the breadcrumbs popup (NavBarPopup),
        // the TS row targets the same popup over the already-open file.
        rows.push(SelectInRow {
            label: tx.tx("Reveal in Finder", &[]),
            target: SelectInTarget::RevealInFileManager,
            disabled: false,
            indented: false,
        });
        rows.push(SelectInRow {
            label: tx.tx("Terminal", &[]),
            target: SelectInTarget::Terminal,
            disabled: false,
            indented: false,
        });
        Self { theme, path, rows, selected: 0, focus_handle: cx.focus_handle() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn first_enabled(&self) -> usize {
        self.rows.iter().position(|row| !row.disabled).unwrap_or(0)
    }

    fn move_selection(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let len = self.rows.len() as i32;
        let mut next = self.selected as i32 + delta;
        // Skip the disabled mode rows, the reference's disabled items.
        while next >= 0 && next < len && self.rows[next as usize].disabled {
            next += delta;
        }
        if next < 0 || next >= len {
            return;
        }
        self.selected = next as usize;
        cx.notify();
        window.prevent_default();
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(self.selected).cloned() else { return };
        if row.disabled {
            return;
        }
        cx.emit(SelectInEvent::Run(row.target));
        window.prevent_default();
    }
}

impl EventEmitter<SelectInEvent> for SelectInPopup {}

impl Render for SelectInPopup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let tx = &tx;
        let selected = self.selected;
        let first_enabled = self.first_enabled();
        div()
            .id("select-in-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(80.0))
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(SelectInEvent::Closed)),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| match event.keystroke.key.as_ref() {
                "escape" => cx.emit(SelectInEvent::Closed),
                "down" => this.move_selection(1, window, cx),
                "up" => this.move_selection(-1, window, cx),
                "enter" => this.choose(window, cx),
                _ => {}
            }))
            .child(
                div()
                    .id("select-in-card")
                    .w(px(320.0))
                    .p(px(spacing.two))
                    .rounded_lg()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one_half))
                    .child(
                        Label::new(tx.tx("Select In", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .children(self.rows.iter().enumerate().map(|(i, row)| {
                        let is_selected = i == selected || (selected == 0 && row.disabled && i == first_enabled);
                        div()
                            .id(SharedString::from(format!("select-in-row-{i}")))
                            .role(Role::ListBoxOption)
                            .aria_label(row.label.clone())
                            .aria_selected(is_selected)
                            .cursor_pointer()
                            .px(px(spacing.one))
                            .py(px(spacing.half))
                            .rounded_md()
                            .when(row.indented, |el| el.pl(px(spacing.three)))
                            .when(is_selected && !row.disabled, |s| s.bg(theme.palette.bg_tab_selected))
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    this.selected = i;
                                    cx.notify();
                                }),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.selected = i;
                                this.choose(window, cx);
                            }))
                            .child(
                                Label::new(row.label.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(if row.disabled { theme.ink_muted() } else { theme.ink() }),
                            )
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_modes_render_rows_only_when_passed() {
        // actions.ts:141: the caller filters engine panes by availability;
        // mode_rows renders whatever it is given, one row per mode.
        let tx = ide_gpui::platform::i18n::TextCatalogs::for_tests();
        let path = PathBuf::from("/proj/src/main.rs");
        let plain = SelectInPopup::mode_rows(
            vec![ViewMode::Project, ViewMode::Scratches],
            |mode, p| !matches!(mode, ViewMode::Scratches) && p.starts_with("/proj"),
            &path,
            &tx,
        );
        assert_eq!(plain.len(), 2);
        assert!(!plain[0].disabled);
        assert!(plain[1].disabled);

        let unity = SelectInPopup::mode_rows(vec![ViewMode::Unity, ViewMode::Project], |_, _| true, &path, &tx);
        assert_eq!(unity[0].label, "Unity");
        assert!(!unity[0].disabled);
        assert!(unity[0].indented);
        assert_eq!(unity[1].label, "Project");

        // Without the engine mode passed, no engine row exists.
        assert!(!plain.iter().any(|row| row.label == "Unity" || row.label == "Unreal"));
    }
}
