// GPUI shell entry point; implementation starts this round.
pub mod actions;
pub mod agents;
pub mod analysis;
pub mod bookmarks;
pub mod build_tools;
pub mod build_window;
pub mod console_find;
pub mod coverage;
pub mod database;
pub mod debugger;
pub mod deployment;
pub mod detached;
pub mod diff;
pub mod dotnet_ef;
pub mod editor;
pub mod endpoints;
pub mod find;
pub mod github;
pub mod graphql;
pub mod gutter;
pub mod hierarchy;
pub mod history;
pub mod http;
pub mod idea_actions;
pub mod interpreters;
pub mod jupyter;
pub mod language_features;
pub mod libraries;
pub mod logcat;
pub mod macros;
pub mod menubar;
pub mod mobile;
pub mod navigation;
pub mod new_project;
pub mod notifications;
pub mod nuget;
pub mod overlays;
pub mod package_actions;
pub mod perf;
pub mod plots_pane;
pub mod plugin_gutter;
pub mod ports;
pub mod problems;
pub mod profiler;
pub mod project_trust;
pub mod python_console;
pub mod python_packages;
pub mod run;
pub mod run_anything;
pub mod run_entries;
pub mod run_gutter;
pub mod scratch;
pub mod search_everywhere;
pub mod settings;
pub mod splits;
pub mod ssh;
pub mod structure;
pub mod tab_strip;
pub mod tabs;
pub mod terminal;
#[cfg(test)]
pub mod test_host;
pub mod todo;
pub mod tree;
pub mod uitest;
pub mod unit_tests;
pub mod usages;
pub mod vcs;
pub mod viewers;
pub mod web;
pub mod welcome;
pub mod workbench;
pub mod zoom;

/// The one theme definition, `ide_gpui::platform::theme::Theme`. The old
/// shell-side `IslandsTheme` name stays as an alias so call sites read the
/// same. `Palette`/`ThemeMode`/`Density` re-export from the same module;
/// colors are `Hsla` now, not the deleted `theme::Color` wrapper.
pub mod theme {
    pub use ide_gpui::platform::theme::{Density, Palette, Spacing, Theme, ThemeMode, Typography};

    /// The Islands workbench theme, `ide_gpui::platform::theme::Theme`.
    pub type IslandsTheme = Theme;
}

use gpui_kit::gpui::FocusHandle;

/// A toolbar control's focus handle: a DOM-button-equivalent tab stop.
///
/// The reference's toolbar controls are real DOM `<button>`/`<IconButton>`
/// elements, so the browser's tab walk visits them in DOM order (e.g.
/// RunWidget.tsx:81-84's BarButton, ProblemsView.tsx:250-266's IconButtons,
/// TerminalView.tsx:521-528's IconButtons). The port's `.tab_index(0)` on a
/// div only reaches a handle the div itself creates: gpui-fast div.rs:2369-2387
/// stores the flags on an implicit handle, gated on
/// `tracked_focus_handle.is_none()`, and every shell control supplies its own
/// handle via `.track_focus(&handle)` — so the div's tab flags never land on
/// it and `cx.focus_handle()` (FocusHandle::new, tab_stop=false, gpui-fast
/// window.rs:557-565) stays invisible to the tab walk (fast/tab_stop.rs).
/// Setting the flags on the handle at creation closes that gap.
///
/// Pane roots and list rows stay plain `cx.focus_handle()`: the reference's
/// pane bodies are tabIndex -1 (ConsoleView.tsx:821) and its Tree rows rove
/// inside a tabIndex-0 container (ui/Tree.tsx:860), neither is a tab stop
/// itself.
pub fn tabbable(cx: &mut gpui_kit::App) -> FocusHandle {
    cx.focus_handle().tab_stop(true).tab_index(0)
}
