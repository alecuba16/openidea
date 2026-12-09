//! The Documentation tool window (editor/lsp/index.ts:172-182, id
//! "documentation" docs.ts:23, anchor right, secondary, order 90): the
//! docked host of the same DocView F1's popup shows (Popups.tsx:581-591
//! DocumentationWindow over useDocWindow). The TS window keeps its own
//! DocHistory state (useDocWindow); the port shares the shell's F1
//! history so the popup and the window step the same pages, and without
//! entries it shows the "No documentation" empty state (Popups.tsx:584).

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{Context, EventEmitter, FocusHandle, Render, Styled, Window, div, px};
use ide_gpui::platform::i18n;
use std::rc::Rc;

use super::doc_history::{DocEntry, DocHistory};

/// The empty-state key, the TS literal (Popups.tsx:585).
pub const NO_DOCS: &str = "No documentation";

/// What the pane tells the shell about: nothing yet (back/forward and
/// Edit Source stay inside the DocView toolbar, whose events the shell
/// already routes from the overlay). The event type keeps the pane a
/// proper EventEmitter like its sibling tool windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentationToolWindowEvent {
    /// Kept for wiring symmetry with the other panes; never emitted today.
    Noop,
}

impl EventEmitter<DocumentationToolWindowEvent> for DocumentationToolWindow {}

/// The Documentation tool window pane.
pub struct DocumentationToolWindow {
    theme: IslandsTheme,
    /// The shell's shared quick-doc history (useDocWindow's state): F1
    /// pushes the first entry, link clicks the next (docs.ts:60
    /// showInDocWindow's pushHistory).
    pub history: Rc<DocHistory>,
    focus_handle: FocusHandle,
}

impl DocumentationToolWindow {
    pub fn new(history: Rc<DocHistory>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this =
            Self { theme: ide_gpui::platform::theme::theme(cx).clone(), history, focus_handle: cx.focus_handle() };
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

    /// Whether the shared history has pages (useDocWindow's
    /// `entries.length` check, Popups.tsx:583).
    pub fn has_docs(&self) -> bool {
        !self.history.entries.is_empty()
    }

    /// The current page, or None for the empty state (DocView host
    /// "window" renders the same DocHistory the popup hosts).
    pub fn current(&self) -> Option<&DocEntry> {
        self.history.current()
    }

    /// A new page for the docked history (docs.ts:60 showInDocWindow's
    /// pushHistory): the shell pushes the F1 entry here while the
    /// overlay keeps its own copy, the two step independently.
    pub fn push(&mut self, entry: DocEntry, cx: &mut Context<Self>) {
        Rc::make_mut(&mut self.history).push(entry);
        cx.notify();
    }
}

impl Render for DocumentationToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = theme.typography();
        let spacing = IslandsTheme::SPACING;
        let empty = i18n::text_catalogs(cx).tx(NO_DOCS, &[]).to_string();
        let mut pane = div()
            .id("documentation-tool-window")
            .role(Role::Group)
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island());
        if let Some(entry) = self.history.current().cloned() {
            // The docked DocView body (DocView host="window"): the same
            // markdown the overlay renders, no toolbar here, the window's
            // back/forward ride the overlay's toolbar while it is open.
            let value: gpui_kit::SharedString = entry.markup.value.clone().into();
            pane = pane.child(
                div().id("documentation-body-scroll").flex_1().overflow_y_scroll().p(px(spacing.two)).child(
                    gpui_kit::component::text::TextView::markdown("documentation-body", value)
                        .style(gpui_kit::component::text::TextViewStyle::default()),
                ),
            );
        } else {
            // Popups.tsx:584-588: the empty state when no entry exists.
            pane = pane.child(
                div().id("documentation-empty").flex_1().flex().items_start().p(px(spacing.two)).child(
                    Label::new(empty)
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

    fn entry(file: &str) -> DocEntry {
        DocEntry {
            markup: ide_lsp::types::Markup { kind: "markdown".into(), value: file.into() },
            file: std::path::PathBuf::from(file),
            source: None,
        }
    }

    #[test]
    fn empty_state_key_matches_the_reference_text() {
        assert_eq!(NO_DOCS, "No documentation");
    }

    #[test]
    fn empty_history_is_no_docs() {
        // Popups.tsx:583 `entries.length` check: no entries means the
        // empty state.
        let empty = Rc::new(DocHistory::default());
        assert!(empty.entries.is_empty());
        assert!(empty.current().is_none());

        let mut full = DocHistory::default();
        full.push(entry("a"));
        assert!(!full.entries.is_empty());
        assert!(full.current().is_some());
    }
}
