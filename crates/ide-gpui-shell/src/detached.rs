//! Floating / independent tool windows (DetachedToolWindow.tsx +
//! store.ts's view modes): a tool window can show in its own OS window
//! instead of the dock, with the docked pane surviving re-dock (one
//! entity, the window only borrows it).
//!
//! store.ts's view mode ladder: `dockPinned` (default) and `dockUnpinned`
//! dock; `undock` overlays the editor; `float` and `window` are the
//! detached modes (`isDetachedMode`). Only "window" spawns an OS window
//! here: the TS "float" mode shows an HTML popup over the app, and gpui
//! renders one tree per OS window, so a window-styled overlay of another
//! window's pane is not portable. The declared gap: "float" falls back to
//! "window" (still detached, still its own window).
//!
//! The TS surface moves one live DOM panel between documents and shares
//! styles with the child window (shareStyles). gpui entities render in
//! any window they are drawn in, so no style sharing or panel move is
//! needed: the pane entity is handed to the detached window's host.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyView, Bounds, Context, EventEmitter, FocusHandle, Render, Styled, Window, WindowBounds, div, px, size,
};
use std::fmt;

/// The warning's title, the en.json key (DetachedToolWindow.tsx:93).
pub const COULD_NOT_OPEN: &str = "Could not open tool window";

/// The popup's shape (DetachedToolWindow.tsx:89 window.open's feature
/// string: 560x420).
const DETACHED_SIZE: (f32, f32) = (560.0, 420.0);

/// What the detached host tells the shell: the user closed the window
/// (the OS close button, TS's WINDOW_DESTROYED listener closing the
/// window's `live` flag), so the shell re-docks the pane (the surface
/// survives because the pane entity was only borrowed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetachedToolWindowEvent {
    Closed(String),
}

/// The host of one detached tool window: a title row (the TS child
/// document's title, set from the pane's TS title) over the borrowed
/// pane. The pane stays the shell's entity; this root only renders it,
/// so closing the window cannot destroy feature-local state (the TS
/// surface's one-live-panel guarantee).
pub struct DetachedToolWindow {
    theme: IslandsTheme,
    /// The window's title (the stripe label / contribution title the TS
    /// child document carries, ToolWindows.tsx's windowTitle).
    title: SharedString,
    /// The pane this window shows, borrowed from the dock (AnyView
    /// erases the pane type; the shell keeps the entity itself).
    pane: AnyView,
    focus_handle: FocusHandle,
}

impl DetachedToolWindow {
    pub fn new(title: impl Into<SharedString>, pane: AnyView, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            title: title.into(),
            pane,
            focus_handle: cx.focus_handle(),
        }
    }

    /// The window options for the spawn (the TS popup's shape, the OS
    /// window the native host titled with the tool window's name).
    pub fn window_options(title: &str) -> gpui_kit::WindowOptions {
        let bounds = Bounds { origin: Default::default(), size: size(px(DETACHED_SIZE.0), px(DETACHED_SIZE.1)) };
        gpui_kit::WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui_kit::TitlebarOptions { title: Some(title.to_string().into()), ..Default::default() }),
            ..Default::default()
        }
    }
}

impl EventEmitter<DetachedToolWindowEvent> for DetachedToolWindow {}

impl Render for DetachedToolWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let pane = self.pane.clone();
        div()
            .id("detached-tool-window")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.palette.bg_app)
            .p(px(spacing.one))
            .gap(px(spacing.one))
            .child(
                // The title row: the child document's title the TS sets
                // on navigation (its own `title` effect), here a plain
                // label (the OS titlebar already names the window).
                div()
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .h(px(spacing.three))
                    .rounded(px(radius.island))
                    .bg(theme.palette.bg_elev)
                    .text_color(theme.ink_secondary())
                    .child(
                        Label::new(self.title.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .child(
                // The borrowed pane (the TS surface element the child
                // document hosts): one entity, rendered in this window.
                div().id("detached-pane-host").flex_1().min_h_0().child(pane),
            )
    }
}

/// store.ts's ToolWindowViewMode: every value exists, the detached ones
/// are `Float` / `Window` (`isDetachedMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolWindowViewMode {
    DockPinned,
    DockUnpinned,
    Undock,
    Float,
    Window,
}

impl ToolWindowViewMode {
    /// The `toolwindow.viewMode.<mode>` action id suffix (actions.ts:337).
    pub fn action_suffix(self) -> &'static str {
        match self {
            ToolWindowViewMode::DockPinned => "dockPinned",
            ToolWindowViewMode::DockUnpinned => "dockUnpinned",
            ToolWindowViewMode::Undock => "undock",
            ToolWindowViewMode::Float => "float",
            ToolWindowViewMode::Window => "window",
        }
    }

    /// The View Mode submenu label (actions.ts:330-335 titles, the
    /// en.json keys by the same text).
    pub fn label(self) -> &'static str {
        match self {
            ToolWindowViewMode::DockPinned => "Dock Pinned",
            ToolWindowViewMode::DockUnpinned => "Dock Unpinned",
            ToolWindowViewMode::Undock => "Undock",
            ToolWindowViewMode::Float => "Float",
            ToolWindowViewMode::Window => "Window",
        }
    }

    /// `isDetachedMode` (store.ts:61-65): float and window leave the dock.
    pub fn is_detached(self) -> bool {
        matches!(self, ToolWindowViewMode::Float | ToolWindowViewMode::Window)
    }

    /// From the action id suffix; unknown ids keep the docked default.
    pub fn from_action_suffix(mode: &str) -> Self {
        match mode {
            "dockUnpinned" => ToolWindowViewMode::DockUnpinned,
            "undock" => ToolWindowViewMode::Undock,
            "float" => ToolWindowViewMode::Float,
            "window" => ToolWindowViewMode::Window,
            _ => ToolWindowViewMode::DockPinned,
        }
    }
}

impl Default for ToolWindowViewMode {
    /// store.ts:259 `viewModes[id] ?? "dockPinned"`.
    fn default() -> Self {
        ToolWindowViewMode::DockPinned
    }
}

impl fmt::Display for ToolWindowViewMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.action_suffix())
    }
}

/// All five modes in the submenu's order (ToolWindows.tsx:159 VIEW_MODES).
pub const VIEW_MODES: [ToolWindowViewMode; 5] = [
    ToolWindowViewMode::DockPinned,
    ToolWindowViewMode::DockUnpinned,
    ToolWindowViewMode::Undock,
    ToolWindowViewMode::Float,
    ToolWindowViewMode::Window,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_modes_are_float_and_window() {
        // store.ts:61-65 isDetachedMode.
        assert!(ToolWindowViewMode::Float.is_detached());
        assert!(ToolWindowViewMode::Window.is_detached());
        assert!(!ToolWindowViewMode::DockPinned.is_detached());
        assert!(!ToolWindowViewMode::DockUnpinned.is_detached());
        assert!(!ToolWindowViewMode::Undock.is_detached());
    }

    #[test]
    fn action_suffix_round_trips() {
        // toolwindow.viewMode.<mode> ids (actions.ts:337).
        for mode in VIEW_MODES {
            assert_eq!(ToolWindowViewMode::from_action_suffix(mode.action_suffix()), mode);
        }
        assert_eq!(ToolWindowViewMode::from_action_suffix("nope"), ToolWindowViewMode::DockPinned);
    }

    #[test]
    fn labels_are_the_reference_words() {
        // The en.json keys the submenu reads (actions.ts:330-335).
        assert_eq!(ToolWindowViewMode::DockPinned.label(), "Dock Pinned");
        assert_eq!(ToolWindowViewMode::Window.label(), "Window");
    }

    #[test]
    fn default_is_docked_pinned() {
        // store.ts:259.
        assert_eq!(ToolWindowViewMode::default(), ToolWindowViewMode::DockPinned);
    }
}
