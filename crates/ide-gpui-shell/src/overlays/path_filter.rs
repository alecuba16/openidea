//! The log path filter, the shell port of the reference's
//! `PathFilterDialog` (src/features/vcs/PathFilterDialog.tsx:143) in its
//! `LogPathsEditor` (:45) shape: a textarea of one path per line, the
//! paths resolved against the repositories' common root and validated to
//! stay inside one of them (the `apply` rules, :63), Ctrl+Enter (Meta+Enter
//! on macOS) accepts, Escape cancels, focus returns through the shell's
//! `focus_*_after_overlay` handler. The tree-picker form stays for a
//! later round; the shell's history filter bar has no anchor popup yet.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Window, div, px,
};
use ide_gpui::platform::i18n;
use std::path::{Path, PathBuf};

/// How the dialog tells the workbench it is done; both close.
#[derive(Clone, Debug, PartialEq)]
pub enum PathFilterEvent {
    /// Ctrl+Enter or OK on lines that all sit inside a root.
    Confirmed(Vec<PathBuf>),
    /// Escape or Cancel.
    Cancelled,
}

/// The initial text: each initial path relative to `base` when it sits
/// inside it (`LogPathsEditor`'s join, PathFilterDialog.tsx:57). Absolute
/// paths and "." stay as written.
pub fn initial_text(base: Option<&Path>, initial: &[PathBuf]) -> String {
    initial
        .iter()
        .map(|path| match base {
            Some(base) if base != path.as_path() => rel_to(base, path),
            _ => path.to_string_lossy().into_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `relTo` (model.ts): the path relative to `base` with forward slashes,
/// or the absolute path when it does not sit inside `base`.
fn rel_to(base: &Path, path: &Path) -> String {
    path.strip_prefix(base)
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_string_lossy().into_owned())
}

/// Resolves the textarea's lines against `base` (`apply`, :68): "." is
/// the base itself, relative lines join it, absolute lines stay. Trailing
/// slashes drop. None when a line climbs out (a ".." component) or sits
/// inside none of `roots` (the editor's error, :77).
pub fn apply_lines(base: Option<&Path>, roots: &[PathBuf], text: &str) -> Option<Vec<PathBuf>> {
    let mut seen = std::collections::BTreeSet::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let path = resolve_line(base, line);
        if path.components().any(|c| c.as_os_str() == "..") {
            return None;
        }
        if !roots.iter().any(|root| path.starts_with(root)) {
            return None;
        }
        seen.insert(path);
    }
    Some(seen.into_iter().collect())
}

/// One line's resolution (`apply`'s map, :68-76).
fn resolve_line(base: Option<&Path>, line: &str) -> PathBuf {
    let line = line.trim_end_matches('/');
    let absolute = line.starts_with('/') || (line.len() >= 3 && line.as_bytes()[1] == b':');
    if absolute {
        return PathBuf::from(line);
    }
    match base {
        Some(base) if line == "." => base.to_path_buf(),
        Some(base) => base.join(line.strip_prefix("./").unwrap_or(line)),
        None => PathBuf::from(line),
    }
}

const PANEL_WIDTH: f32 = 432.0;
const AREA_HEIGHT: f32 = 140.0;
const INPUT_HEIGHT: f32 = 26.0;

pub struct PathFilterDialog {
    base: Option<PathBuf>,
    roots: Vec<PathBuf>,
    area: gpui_kit::gpui::Entity<TextareaState>,
    error: bool,
    focus_handle: FocusHandle,
    ok_focus_handle: FocusHandle,
}

impl EventEmitter<PathFilterEvent> for PathFilterDialog {}

impl PathFilterDialog {
    pub fn new(
        base: Option<PathBuf>,
        roots: Vec<PathBuf>,
        initial: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = initial_text(base.as_deref(), &initial);
        let area = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(text, window, cx);
            state
        });
        cx.subscribe(&area, |this, _, _: &InputEvent, cx| {
            this.error = false;
            cx.notify();
        })
        .detach();
        Self { base, roots, area, error: false, focus_handle: cx.focus_handle(), ok_focus_handle: tabbable(cx) }
    }

    /// Focus lands in the textarea (data-autofocus, :97).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.area.update(cx, |state, cx| state.focus(window, cx));
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let text = self.area.read(cx).value().to_string();
        match apply_lines(self.base.as_deref(), &self.roots, &text) {
            Some(paths) => {
                cx.stop_propagation();
                cx.emit(PathFilterEvent::Confirmed(paths));
            }
            None => {
                self.error = true;
                cx.notify();
            }
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            cx.emit(PathFilterEvent::Cancelled);
        }
    }
}

impl Render for PathFilterDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let title = tx.tx("Filter by Paths", &[]).to_string();
        let ok_label = tx.tx("OK", &[]).to_string();
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let hint = tx.tx("One path per line", &[]).to_string();
        let error_label = tx.tx("Choose a path inside a repository.", &[]).to_string();
        let area_label = tx.tx("Paths", &[]).to_string();
        let error = self.error;
        let ok_focus = self.ok_focus_handle.clone();
        let area = self.area.clone();

        let ok_button = div()
            .id("path-filter-ok")
            .role(Role::Button)
            .aria_label(ok_label.clone())
            .track_focus(&ok_focus)
            .tab_index(0)
            .h(px(INPUT_HEIGHT))
            .px(px(spacing.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .bg(theme.accent())
            .text_color(theme.palette.fg_on_accent)
            .hover(|s| s.opacity(0.9))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.submit(window, cx);
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    this.submit(window, cx);
                }
            }))
            .child(Label::new(ok_label));

        let cancel_button = div()
            .id("path-filter-cancel")
            .role(Role::Button)
            .aria_label(cancel_label.clone())
            .tab_index(0)
            .h(px(INPUT_HEIGHT))
            .px(px(spacing.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .bg(theme.palette.bg_tree_hover)
            .text_color(theme.ink())
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                cx.emit(PathFilterEvent::Cancelled);
            }))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(PathFilterEvent::Cancelled);
                }
            }))
            .child(Label::new(cancel_label));

        let mut body = div().id("path-filter-body").flex().flex_col().p(px(spacing.two));
        body = body.child(
            div()
                .id("path-filter-area-wrap")
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    // Ctrl+Enter / Meta+Enter accepts (hasPrimaryModifier, :106);
                    // plain Enter keeps editing the multiline text.
                    if event.keystroke.key == "enter"
                        && (event.keystroke.modifiers.control || event.keystroke.modifiers.platform)
                    {
                        cx.stop_propagation();
                        this.submit(window, cx);
                    }
                }))
                .child(
                    gpui_kit::component::input::Textarea::new(&area)
                        .h(px(AREA_HEIGHT))
                        .bordered(true)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .aria_label(SharedString::from(area_label)),
                ),
        );
        if error {
            body = body.child(
                div()
                    .id("path-filter-error")
                    .role(Role::Alert)
                    .pt(px(spacing.one))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger())
                    .child(Label::new(error_label)),
            );
        }
        body = body.child(
            div()
                .id("path-filter-hint")
                .pt(px(spacing.one))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_secondary())
                .child(Label::new(hint)),
        );

        let panel = div()
            .id("path-filter-panel")
            .w(px(PANEL_WIDTH))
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
                    .id("path-filter-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
            )
            .child(body)
            .child(
                div()
                    .id("path-filter-footer")
                    .flex()
                    .justify_end()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .py(px(spacing.two))
                    .border_t_1()
                    .border_color(theme.hairline())
                    .child(cancel_button)
                    .child(ok_button),
            );

        div()
            .id("path-filter-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_lines, initial_text, rel_to};
    use std::path::{Path, PathBuf};

    #[test]
    fn rel_to_strips_base_with_forward_slashes() {
        assert_eq!(rel_to(Path::new("/ws/app"), Path::new("/ws/app/src/main.rs")), "src/main.rs");
        assert_eq!(rel_to(Path::new("/ws/app"), Path::new("/other/x.rs")), "/other/x.rs");
    }

    #[test]
    fn initial_text_relativizes_inside_base() {
        let base = PathBuf::from("/ws/app");
        let text = initial_text(Some(&base), &[PathBuf::from("/ws/app/src/a.rs"), base.clone()]);
        assert_eq!(text, "src/a.rs\n/ws/app");
        // No base: absolute text.
        assert_eq!(initial_text(None, &[PathBuf::from("/ws/app")]), "/ws/app");
    }

    #[test]
    fn apply_lines_resolves_dot_relative_and_absolute() {
        let base = PathBuf::from("/ws/app");
        let roots = vec![base.clone()];
        let out = apply_lines(Some(&base), &roots, ".\nsrc\n./lib\n\n").unwrap();
        assert_eq!(out, vec![PathBuf::from("/ws/app"), PathBuf::from("/ws/app/lib"), PathBuf::from("/ws/app/src")]);
    }

    #[test]
    fn apply_lines_rejects_escape_and_outside_paths() {
        let base = PathBuf::from("/ws/app");
        let roots = vec![base.clone()];
        assert!(apply_lines(Some(&base), &roots, "../escape").is_none());
        assert!(apply_lines(Some(&base), &roots, "/other/x.rs").is_none());
        // Empty text is the empty selection, not an error.
        assert_eq!(apply_lines(Some(&base), &roots, "  \n"), Some(Vec::new()));
    }

    #[test]
    fn apply_lines_dedupes_and_sorts() {
        let base = PathBuf::from("/ws/app");
        let roots = vec![base.clone()];
        let out = apply_lines(Some(&base), &roots, "b\na\nb").unwrap();
        assert_eq!(out, vec![PathBuf::from("/ws/app/a"), PathBuf::from("/ws/app/b")]);
    }
}
