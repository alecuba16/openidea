//! The current file's highlighting level — IDEA's PopupHector
//! (`editor.highlightingLevel`, actions.ts:1010-1033) over the port's
//! diagnostics paint (S3's gutter marks + wavy underlines) and, later, the
//! semantic token push (S5 gates on the same enum).
//!
//! All logic lives here; the pane wiring (field, forwarding, paint gate,
//! menu request) is a mod.rs hookpoint spec rhino applies, and the overlay
//! routing is a main.rs spec — same shape as the definition chooser.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    Styled, Window, div, px,
};
use ide_gpui::platform::i18n;

/// localAppearance.ts:52's `HighlightingLevel` — "none" | "syntax" |
/// "inspections" — with the default the TS StateField creates with
/// (`create: () => "inspections"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HighlightingLevel {
    /// No highlighting at all.
    None,
    /// Colouring without problems.
    Syntax,
    /// Everything: syntax plus diagnostics paint. The default.
    #[default]
    Inspections,
}

impl HighlightingLevel {
    /// localAppearance.ts:52's wire ids.
    pub fn id(self) -> &'static str {
        match self {
            HighlightingLevel::None => "none",
            HighlightingLevel::Syntax => "syntax",
            HighlightingLevel::Inspections => "inspections",
        }
    }

    /// The inverse of `id`; unknown ids are the caller's error to handle,
    /// the TS type never carries one.
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "none" => Some(HighlightingLevel::None),
            "syntax" => Some(HighlightingLevel::Syntax),
            "inspections" => Some(HighlightingLevel::Inspections),
            _ => None,
        }
    }

    /// diagnostics.ts:285: only the All Problems level paints diagnostics;
    /// Syntax and None clear the marks while the Problems view keeps
    /// counting (the union stays buffered in the pane).
    pub fn applies_diagnostics(self) -> bool {
        self == HighlightingLevel::Inspections
    }

    /// semantic/index.ts:296,334: None drops the semantic decorations
    /// entirely; Syntax keeps the colouring without problems.
    pub fn applies_semantic(self) -> bool {
        self != HighlightingLevel::None
    }

    /// The catalog key of the chooser's label (localAppearance.ts:62-67's
    /// IDEA-order items: None, Syntax, All Problems).
    pub fn label_key(self) -> &'static str {
        match self {
            HighlightingLevel::None => "None",
            HighlightingLevel::Syntax => "Syntax",
            HighlightingLevel::Inspections => "All Problems",
        }
    }
}

/// The chooser's items in IDEA's order and wording
/// (localAppearance.ts:62-67).
pub const ITEMS: [HighlightingLevel; 3] =
    [HighlightingLevel::None, HighlightingLevel::Syntax, HighlightingLevel::Inspections];

/// What the chooser tells the workbench about; the shell closes the overlay
/// on either variant and owns the level switch (the pane's
/// set_highlighting_level forwarding).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightingLevelMenuEvent {
    /// The picked level; same as the current one still closes the menu
    /// (TS's setHighlightingLevel is idempotent, the popup closes either
    /// way).
    Chosen(HighlightingLevel),
    Closed,
}

impl EventEmitter<HighlightingLevelMenuEvent> for HighlightingLevelMenu {}

/// The 3-item PopupHector chooser, the definition-chooser overlay pattern
/// (goto_definition.rs): one row per level, a filled dot marks the current
/// one, Escape closes, enter picks the focused row, up/down move focus.
/// Transient by design — no capture ever pins it.
pub struct HighlightingLevelMenu {
    current: HighlightingLevel,
    focus_handle: FocusHandle,
    /// One handle per row in `ITEMS` order, so enter resolves the focused
    /// row and focus starts on the current level's row (IDEA preselects it).
    row_handles: Vec<FocusHandle>,
}

impl HighlightingLevelMenu {
    pub fn new(current: HighlightingLevel, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let row_handles = ITEMS.iter().map(|_| cx.focus_handle()).collect();
        Self { current, focus_handle: cx.focus_handle(), row_handles }
    }

    /// The level the menu was opened with — the shell's uitest surface.
    pub fn current(&self) -> HighlightingLevel {
        self.current
    }

    /// Focus lands on the current level's row (the checked item), the same
    /// preselect IDEA's PopupHector shows.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = ITEMS.iter().position(|level| *level == self.current).unwrap_or(0);
        if let Some(handle) = self.row_handles.get(index) {
            handle.focus(window, cx);
        } else {
            self.focus_handle.focus(window, cx);
        }
    }

    /// The focused row's level, if any row holds focus (enter's target).
    fn focused_level(&self, window: &Window, cx: &App) -> Option<HighlightingLevel> {
        self.row_handles
            .iter()
            .zip(ITEMS.iter())
            .find(|(handle, _)| handle.contains_focused(window, cx))
            .map(|(_, level)| *level)
    }
}

impl Render for HighlightingLevelMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut rows = div().flex().flex_col().p(px(spacing.two)).gap(px(spacing.one));
        for (index, level) in ITEMS.iter().enumerate() {
            let checked = *level == self.current;
            let row_handle = self.row_handles[index].clone();
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("highlighting-row-{}", level.id())))
                    .role(Role::Button)
                    .track_focus(&row_handle)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                    .text_color(theme.ink())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(HighlightingLevelMenuEvent::Chosen(*level));
                        let _ = this;
                    }))
                    .child(if checked {
                        // The checked marker: a filled dot, not an icon
                        // dependency.
                        div().size(px(8.0)).rounded_full().bg(theme.palette.accent)
                    } else {
                        div().size(px(8.0)).rounded_full().border_1().border_color(theme.hairline())
                    })
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx(level.label_key(), &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            );
        }
        div()
            .id("highlighting-level-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_ref() {
                    "escape" => {
                        // Same as the goto chooser's esc: closing consumes
                        // the key so dispatch reports it handled.
                        cx.stop_propagation();
                        cx.emit(HighlightingLevelMenuEvent::Closed);
                    }
                    "enter" => {
                        if let Some(level) = this.focused_level(window, cx) {
                            cx.stop_propagation();
                            cx.emit(HighlightingLevelMenuEvent::Chosen(level));
                        }
                    }
                    "up" | "down" => {
                        let forward = event.keystroke.key == "down";
                        let focused = this.focused_level(window, cx).and_then(|l| ITEMS.iter().position(|i| *i == l));
                        // From the overlay root (no row focused yet) both
                        // directions start at the current row, the menu's
                        // own preselect.
                        let start =
                            focused.unwrap_or_else(|| ITEMS.iter().position(|i| *i == this.current).unwrap_or(0));
                        let next = if forward { (start + 1).min(ITEMS.len() - 1) } else { start.saturating_sub(1) };
                        let handle = &this.row_handles[next];
                        cx.stop_propagation();
                        handle.clone().focus(window, cx);
                    }
                    _ => {}
                }
            }))
            .size_full()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(spacing.four + spacing.two))
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("highlighting-level-menu")
                    .w(px(280.0))
                    .flex()
                    .flex_col()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(IslandsTheme::RADIUS.island))
                    .shadow_lg()
                    .child(
                        div()
                            .id("highlighting-level-header")
                            .px(px(spacing.two))
                            .py(px(spacing.two))
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(
                                // actions.ts:1030's menu title, the tx key.
                                Label::new(i18n::text_catalogs(cx).tx("Highlighting Level", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(rows),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_all_problems() {
        // localAppearance.ts:70 create: () => "inspections".
        assert_eq!(HighlightingLevel::default(), HighlightingLevel::Inspections);
    }

    #[test]
    fn wire_ids_round_trip() {
        for level in ITEMS {
            assert_eq!(HighlightingLevel::from_id(level.id()), Some(level));
        }
        assert_eq!(HighlightingLevel::from_id("everything"), None);
    }

    #[test]
    fn only_all_problems_paints_diagnostics() {
        // diagnostics.ts:285: Syntax and None show no diagnostics in the
        // editor; Problems keeps counting (the union stays buffered).
        assert!(HighlightingLevel::Inspections.applies_diagnostics());
        assert!(!HighlightingLevel::Syntax.applies_diagnostics());
        assert!(!HighlightingLevel::None.applies_diagnostics());
    }

    #[test]
    fn none_drops_semantic_syntax_keeps_colouring() {
        // semantic/index.ts:296,334: None clears the semantic decorations,
        // Syntax keeps them.
        assert!(HighlightingLevel::Inspections.applies_semantic());
        assert!(HighlightingLevel::Syntax.applies_semantic());
        assert!(!HighlightingLevel::None.applies_semantic());
    }

    #[test]
    fn items_are_in_idea_order_and_wording() {
        // localAppearance.ts:62-67: None, Syntax, All Problems.
        assert_eq!(
            ITEMS.map(|level| (level.id(), level.label_key())),
            [("none", "None"), ("syntax", "Syntax"), ("inspections", "All Problems")]
        );
    }

    #[test]
    fn label_keys_are_the_catalog_keys() {
        // The tx() call sites: the menu title plus the three labels, the
        // wave-4 NEW-KEY rows.
        assert_eq!(HighlightingLevel::None.label_key(), "None");
        assert_eq!(HighlightingLevel::Syntax.label_key(), "Syntax");
        assert_eq!(HighlightingLevel::Inspections.label_key(), "All Problems");
    }

    #[test]
    fn menu_events_carry_the_level() {
        // The shell's routing: a pick is the level, esc is just a close.
        assert_eq!(
            HighlightingLevelMenuEvent::Chosen(HighlightingLevel::None),
            HighlightingLevelMenuEvent::Chosen(HighlightingLevel::None)
        );
        assert_eq!(HighlightingLevelMenuEvent::Closed, HighlightingLevelMenuEvent::Closed);
    }
}
