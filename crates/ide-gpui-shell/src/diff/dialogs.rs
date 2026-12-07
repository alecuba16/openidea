//! The revision chooser popup (RevisionChooser.tsx's Chooser over
//! `vcs_branches`): one filterable list, Enter picks, Esc closes. The
//! Compare with Branch flow's pick surface (comparePathsWithRevision,
//! comparePaths.ts:20-27).

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{App, Context, EventEmitter, FocusHandle, KeyDownEvent, ScrollHandle};
use gpui_kit::prelude::*;
use gpui_kit::{MouseButton, MouseDownEvent, ParentElement, Render, Styled, Window, div, px};
use ide_gpui::platform::i18n;
use ide_vcs::Branch;

/// The popup width and top anchor, the scratch chooser's geometry.
const PANEL_WIDTH: f32 = 480.0;
const PANEL_MAX_HEIGHT: f32 = 360.0;
const PANEL_TOP: f32 = 72.0;

/// What the shell learns: a picked revision (the branch name as the rev)
/// or the close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevisionChooserEvent {
    Accepted { revision: String },
    Closed,
}

impl EventEmitter<RevisionChooserEvent> for RevisionChooserOverlay {}

/// The branch/revision list popup (RevisionChooser.tsx:118-135's Chooser).
pub struct RevisionChooserOverlay {
    theme: IslandsTheme,
    branches: Vec<Branch>,
    filter_input: gpui_kit::gpui::Entity<InputState>,
    /// The filtered names over the current filter.
    rows: Vec<String>,
    selected: i64,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

impl RevisionChooserOverlay {
    /// `branches` come from `vcs_branches`; local branches first (the TS
    /// chooser's default tab), the current one on top.
    pub fn new(branches: Vec<Branch>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Select a branch or revision", &[]))
        });
        cx.subscribe(&filter_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.selected = -1;
                this.rebuild_rows(cx);
                cx.notify();
            }
        })
        .detach();
        let mut overlay = Self {
            theme,
            branches: {
                let mut sorted = branches;
                sorted.sort_by(|a, b| b.current.cmp(&a.current).then_with(|| a.remote.cmp(&b.remote)));
                sorted
            },
            filter_input,
            rows: Vec::new(),
            selected: -1,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
        };
        overlay.rebuild_rows(cx);
        overlay
    }

    /// Focuses the filter on open, the popup's autofocus input.
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.filter_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn typed(&self, cx: &App) -> String {
        self.filter_input.read(cx).value().to_string()
    }

    fn rebuild_rows(&mut self, cx: &App) {
        let query = self.typed(cx).trim().to_lowercase();
        self.rows = self
            .branches
            .iter()
            .map(|b| b.name.clone())
            .filter(|name| query.is_empty() || name.to_lowercase().contains(&query))
            .collect();
        if self.selected >= self.rows.len() as i64 {
            self.selected = -1;
        }
    }

    fn accept(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let row = self
            .rows
            .get(self.selected.max(0) as usize)
            .filter(|_| self.selected >= 0)
            .cloned()
            .or_else(|| self.rows.first().cloned());
        if let Some(revision) = row {
            cx.emit(RevisionChooserEvent::Accepted { revision });
        } else {
            cx.emit(RevisionChooserEvent::Closed);
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let len = self.rows.len() as i64;
        match event.keystroke.key.as_ref() {
            "escape" => {
                cx.stop_propagation();
                cx.emit(RevisionChooserEvent::Closed);
            }
            "enter" => {
                cx.stop_propagation();
                self.accept(window, cx);
            }
            "up" => {
                cx.stop_propagation();
                if len == 0 {
                    return;
                }
                let current = if self.selected < 0 { 0 } else { self.selected };
                self.selected = (current - 1 + len) % len;
                cx.notify();
            }
            "down" => {
                cx.stop_propagation();
                if len == 0 {
                    return;
                }
                let current = if self.selected < 0 { -1 } else { self.selected };
                self.selected = (current + 1) % len;
                cx.notify();
            }
            _ => {}
        }
    }

    fn panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let selected = self.selected;
        let rows = self.rows.clone();
        div()
            .id("revision-chooser-panel")
            .w(px(PANEL_WIDTH))
            .max_h(px(PANEL_MAX_HEIGHT))
            .flex()
            .flex_col()
            .rounded_md()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .shadow_md()
            .overflow_hidden()
            .child(self.filter_input.clone())
            .child(
                div()
                    .id("revision-chooser-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.list_scroll)
                    .children(rows.iter().enumerate().map(move |(i, name)| {
                        div()
                            .id(("revision-row", i))
                            .px(px(IslandsTheme::SPACING.two))
                            .py(px(IslandsTheme::SPACING.one))
                            .when(i as i64 == selected, |row| row.bg(theme.palette.bg_selected))
                            .child(
                                Label::new(name.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                    this.selected = i as i64;
                                    this.accept(window, cx);
                                }),
                            )
                    })),
            )
    }
}

impl Render for RevisionChooserOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let bounds = window.bounds();
        let vw = bounds.size.width.as_f32();
        let pos = px((vw - PANEL_WIDTH) / 2.0);
        div()
            .id("revision-chooser-overlay")
            .aria_label(i18n::text_catalogs(cx).tx("Compare with Branch or Revision…", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(RevisionChooserEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(div().id("revision-chooser-anchor").absolute().left(pos).top(px(PANEL_TOP)).child(self.panel(cx)))
    }
}
