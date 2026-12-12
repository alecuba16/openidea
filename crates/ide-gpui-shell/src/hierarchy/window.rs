//! The Hierarchy tool window (code-insight/index.ts:127-135, anchor right,
//! id "hierarchy"): the docked surface for the same tree the Ctrl+H /
//! Ctrl+Alt+H dialog loads. The reference's HierarchyView renders the
//! shared hierarchy state; without a symbol it shows the hint empty state
//! (HierarchyView.tsx:182). The port's pane mirrors the shared
//! [`HierarchyDialog`] entity: attached by the shell on open, it re-renders
//! the dialog's header and tree docked, no modal chrome.

use super::HierarchyDialog;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{App, Entity};
use gpui_kit::prelude::*;
use gpui_kit::{Context, EventEmitter, FocusHandle, Render, Styled, Window, div, px};
use ide_gpui::platform::i18n;

/// The empty-state hint, the TS literal (HierarchyView.tsx:182): ctrl-alt
/// for Call Hierarchy, ctrl for Type Hierarchy.
pub const HINT: &str =
    "Use Call Hierarchy (\u{2303}\u{2325}H) or Type Hierarchy (\u{2303}H) on a symbol to see its hierarchy here";

/// What the pane tells the shell about: nothing yet (row activation stays
/// inside the shared dialog's OpenType event, which the shell already
/// routes). The event type keeps the pane a proper EventEmitter like its
/// sibling tool windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HierarchyToolWindowEvent {
    /// Kept for wiring symmetry with the other panes; never emitted today.
    Noop,
}

impl EventEmitter<HierarchyToolWindowEvent> for HierarchyToolWindow {}

/// The Hierarchy tool window pane.
pub struct HierarchyToolWindow {
    theme: IslandsTheme,
    /// The shell's shared dialog entity once one has been opened; the pane
    /// mirrors its tree (HierarchyView over the shared hierarchy state).
    dialog: Option<Entity<HierarchyDialog>>,
    focus_handle: FocusHandle,
}

impl HierarchyToolWindow {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this =
            Self { theme: ide_gpui::platform::theme::theme(cx).clone(), dialog: None, focus_handle: cx.focus_handle() };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this
    }

    /// The pane's focus root (the shell's right-slot focus routing).
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The shell attaches the shared dialog when a hierarchy opens
    /// (showHierarchy seeding the window's state).
    pub fn attach(&mut self, dialog: Entity<HierarchyDialog>, cx: &mut Context<Self>) {
        self.dialog = Some(dialog);
        cx.notify();
    }

    /// Whether a hierarchy tree is showing (HierarchyView's `root` check).
    pub fn has_tree(&self, cx: &App) -> bool {
        self.dialog.as_ref().is_some_and(|dialog| dialog.read(cx).has_root())
    }
}

impl Render for HierarchyToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = theme.typography();
        let spacing = IslandsTheme::SPACING;
        let txs = i18n::text_catalogs(cx);
        let hint = txs.tx(HINT, &[]).to_string();
        let has_tree = self.has_tree(cx);
        let mut pane = div()
            .id("hierarchy-tool-window")
            .role(Role::Group)
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island());
        if let Some(dialog) = self.dialog.clone() {
            // Docked mirror of the dialog's header (direction switches) and
            // tree rows; the dialog keeps the load plumbing, the pane only
            // renders. HierarchyView over the same hierarchy state.
            pane = pane.child(dialog.update(cx, |dialog, cx| dialog.docked_header(cx)));
            pane = pane.child(dialog.update(cx, |dialog, cx| dialog.docked_body(cx)));
        }
        if !has_tree {
            // HierarchyView.tsx:181-184: the EmptyState when no root.
            pane = pane.child(
                div().id("hierarchy-empty").flex_1().flex().items_start().p(px(spacing.two)).child(
                    Label::new(hint)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                ),
            );
        }
        pane
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_key_matches_the_reference_text() {
        // The empty-state key is the TS literal (HierarchyView.tsx:182),
        // ctrl and ctrl-alt glyphs included, glyphs in reference order.
        assert_eq!(
            HINT,
            "Use Call Hierarchy (\u{2303}\u{2325}H) or Type Hierarchy (\u{2303}H) on a symbol to see its hierarchy here"
        );
        assert!(HINT.starts_with("Use Call Hierarchy"));
        assert!(HINT.ends_with("hierarchy here"));
    }

    #[test]
    fn root_id_is_the_dialogs_root() {
        assert_eq!(crate::hierarchy::ROOT_ID, "root");
    }
}
