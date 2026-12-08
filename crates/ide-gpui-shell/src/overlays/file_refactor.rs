//! Move / Copy dialogs, the shell port of the reference's
//! `src/features/project-tree/FileRefactorDialogs.tsx` `MoveDialog`
//! (:345, its DestinationField :297) and `CopyDialog` (:464). A
//! destination field with the current directory prefilled, an honest
//! inline error for a bad target (same file, missing parent), Enter
//! runs the op (fs_rename / fs_copy), Escape cancels. The tree owns no
//! dialog state; the shell opens the overlay over the workbench and
//! routes the confirmed op to the host, like goto_dialog's overlay
//! pattern (editor/goto_dialog.rs).

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Styled, Task, Window, div, px,
};
use ide_gpui::platform::ipc;
use ide_gpui::platform::theme::theme;
use ide_gpui::platform::window::WindowRegistry;
use std::path::{Path, PathBuf};

/// Which op the dialog runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefactorKind {
    /// MoveDialog: fs_rename (rename is a move across the same device).
    Move,
    /// CopyDialog: fs_copy.
    Copy,
}

impl RefactorKind {
    fn title_key(self) -> &'static str {
        match self {
            Self::Move => "Move",
            Self::Copy => "Copy",
        }
    }
}

/// How the dialog tells the workbench it is done; the shell closes the
/// overlay on both variants and restores focus.
#[derive(Clone, Debug, PartialEq)]
pub enum RefactorEvent {
    /// The op ran; `message` carries its failure for the shell to show.
    Done { ok: bool, message: Option<String> },
    /// Escape or the close/cancel button.
    Cancelled,
}

/// One candidate row for the changes-review dialog: the repo-relative
/// path with its absolute path and change kind (the shared `FileRow`
/// shape the VCS tool window already carries).
#[derive(Clone, Debug, PartialEq)]
pub struct ChangedFileRow {
    pub rel: String,
    pub path: PathBuf,
}

const PANEL_WIDTH: f32 = 460.0;
const INPUT_HEIGHT: f32 = 26.0;

/// Resolves `typed` against the source's parent (an absolute path wins,
/// a relative name joins the parent - DestinationField's contract,
/// FileRefactorDialogs.tsx:263/:272).
pub fn resolve_target(typed: &str, parent: &Path) -> PathBuf {
    let trimmed = typed.trim();
    let path = Path::new(trimmed);
    if path.is_absolute() { path.to_path_buf() } else { parent.join(path) }
}

/// The honest pre-validation (the TS dialogs' inline errors): a Move to
/// the same file is a no-op error, both need a non-empty target and an
/// existing parent directory.
pub fn validate_target(kind: RefactorKind, source: &Path, target: &Path) -> Option<&'static str> {
    let _ = kind;
    if target.as_os_str().is_empty() {
        return Some("Enter a destination");
    }
    if source == target {
        return Some("The file is already there");
    }
    let Some(parent) = target.parent() else { return Some("Enter a destination") };
    if !parent.exists() {
        return Some("The destination directory does not exist");
    }
    if target.exists() {
        return Some("A file with this name already exists");
    }
    None
}

pub struct FileRefactorDialog {
    kind: RefactorKind,
    source: PathBuf,
    /// The source's name, appended to a typed directory (DestinationField
    /// keeps the name; typing a full path replaces it).
    name: String,
    input: Entity<InputState>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    _op: Option<Task<()>>,
}

impl EventEmitter<RefactorEvent> for FileRefactorDialog {}

impl FileRefactorDialog {
    pub fn new(kind: RefactorKind, source: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let parent = source.parent().map(Path::to_path_buf).unwrap_or_default();
        let initial = parent.display().to_string();
        let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(initial, window, cx);
            state
        });
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self { kind, source, name, input, focus_handle: cx.focus_handle(), close_focus_handle: tabbable(cx), _op: None }
    }

    fn current_value(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// The typed target: a path ending in a separator keeps the source's
    /// name appended (the DestinationField's append rule); a full path is
    /// used as typed.
    fn target(&self, cx: &App) -> PathBuf {
        let typed = self.current_value(cx);
        let parent = self.source.parent().map(Path::to_path_buf).unwrap_or_default();
        let base = resolve_target(&typed, &parent);
        if base.as_os_str().is_empty() {
            return base;
        }
        // A directory (trailing separator or existing dir) takes the name.
        let ends_sep = typed.trim_end().ends_with('/') || typed.trim_end().ends_with('\\');
        if ends_sep || base.is_dir() {
            return base.join(&self.name);
        }
        base
    }

    fn error(&self, cx: &App) -> Option<&'static str> {
        validate_target(self.kind, &self.source, &self.target(cx))
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._op.is_some() {
            return;
        }
        if self.error(cx).is_some() {
            return; // the inline error already says why
        }
        let target = self.target(cx);
        let kind = self.kind;
        let source = self.source.clone();
        let host = ipc::host(cx);
        self._op = Some(cx.spawn_in(window, async move |this, cx| {
            let result = match kind {
                RefactorKind::Move => {
                    ide_host::ops::fs::fs_rename(&host, WindowRegistry::MAIN, source.clone(), target.clone()).await
                }
                RefactorKind::Copy => {
                    ide_host::ops::fs::fs_copy(&host, WindowRegistry::MAIN, source.clone(), target.clone()).await
                }
            };
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._op = None;
                cx.emit(RefactorEvent::Done { ok: result.is_ok(), message: result.err().map(|e| e.to_string()) });
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            cx.emit(RefactorEvent::Cancelled);
        }
    }

    /// Focuses and selects the destination field (data-autofocus,
    /// FileRefactorDialogs.tsx:301's DestinationField).
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| {
            state.focus(window, cx);
            let len = state.value().len();
            state.set_selected_range(0..len, cx);
        });
    }
}

impl Render for FileRefactorDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let title = tx.tx(self.kind.title_key(), &[]).to_string();
        let error = self.error(cx);
        let ok_disabled = error.is_some() || self._op.is_some();
        let close_focus = self.close_focus_handle.clone();
        let ok_label = tx.tx("OK", &[]).to_string();
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let close_label = tx.tx("Close", &[]).to_string();
        let target_label = tx.tx("Target directory", &[]).to_string();

        let input_wrap = div()
            .id("refactor-input-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" {
                    cx.stop_propagation();
                    this.submit(window, cx);
                }
            }))
            .child(
                Input::new(&self.input)
                    .h(px(INPUT_HEIGHT))
                    .bordered(true)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui)),
            );

        let body = div()
            .id("refactor-body")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.two))
            .child(
                div()
                    .id("refactor-field-label")
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink())
                    .child(Label::new(target_label)),
            )
            .child(input_wrap)
            .children(error.map(|text| {
                div().id("refactor-error").child(
                    Label::new(text)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                )
            }));

        let button = |id: &'static str, label: String, accent: bool, disabled: bool, focus: FocusHandle| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .track_focus(&focus)
                .tab_index(0)
                .h(px(INPUT_HEIGHT))
                .px(px(IslandsTheme::SPACING.three))
                .flex()
                .items_center()
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .when(accent, |s| {
                    s.bg(if disabled { theme.palette.bg_stripe } else { theme.accent() }).text_color(if disabled {
                        theme.ink_faint()
                    } else {
                        theme.palette.fg_on_accent
                    })
                })
                .when(!accent, |s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                .when(disabled, |s| s.cursor_not_allowed())
                .hover(|s| {
                    if disabled {
                        s
                    } else if accent {
                        s.opacity(0.9)
                    } else {
                        s.bg(theme.palette.bg_stripe_hover)
                    }
                })
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                .child(Label::new(label))
        };

        let cancel_button = button("refactor-cancel", cancel_label, false, false, tabbable(cx))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RefactorEvent::Cancelled)));
        let ok_enabled = !ok_disabled;
        let ok_button = button("refactor-ok", ok_label, true, ok_disabled, tabbable(cx)).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| {
                if ok_enabled {
                    this.submit(window, cx);
                }
            },
        ));
        let footer = div()
            .id("refactor-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .child(cancel_button)
            .child(ok_button);

        let panel = div()
            .id("refactor-panel")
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
                    .id("refactor-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title)
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id("refactor-close")
                            .role(Role::Button)
                            .aria_label(close_label.clone())
                            .track_focus(&close_focus)
                            .tab_index(0)
                            .h(px(INPUT_HEIGHT))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| {
                                s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring())
                            })
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RefactorEvent::Cancelled)))
                            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                    cx.emit(RefactorEvent::Cancelled);
                                }
                            }))
                            .child(
                                Label::new(close_label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            )
            .child(body)
            .child(footer);

        div()
            .id("refactor-overlay")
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
    use super::{RefactorKind, resolve_target, validate_target};
    use std::path::Path;

    #[test]
    fn relative_target_joins_parent() {
        let out = resolve_target("sub/dir", Path::new("/root/nested"));
        assert_eq!(out, Path::new("/root/nested/sub/dir"));
    }

    #[test]
    fn absolute_target_wins() {
        let out = resolve_target("/other/x.txt", Path::new("/root"));
        assert_eq!(out, Path::new("/other/x.txt"));
    }

    #[test]
    fn same_source_and_target_is_error() {
        let source = Path::new("/r/a.txt");
        assert_eq!(validate_target(RefactorKind::Move, source, source), Some("The file is already there"));
    }

    #[test]
    fn missing_parent_is_error() {
        let err = validate_target(RefactorKind::Copy, Path::new("/r/a.txt"), Path::new("/no/such/dir/a.txt"));
        assert!(err.is_some());
    }
}
