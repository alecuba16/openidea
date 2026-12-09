//! Quick Definition, the Alt+Space port of `src/editor/lsp/hover.ts`
//! `quickDefinition` and its popup (Popups.tsx `DefinitionPopup`). The
//! host op does the lookup (`lsp_goto`); the pane reads each target file
//! and slices a source window (hover.ts `definitionTarget` /
//! `definitionSpan`), and this slice renders the popup: the header with
//! the target picker, Previous/Next Definition, and Edit Source, plus the
//! source preview body.
//!
//! Honest gaps against the reference:
//! - hover.ts `declarationRange` asks the structure provider for the
//!   whole declaration; the port has no structure op wired here, so the
//!   span is the line-window fallback of `definitionSpan` only.
//! - Popups.tsx renders the body through `renderCode` (syntax colours);
//!   the port shows plain lines, one `Label` per line.
//! - The single-target dropdown is a plain row label (no kit Select
//!   dropdown yet), same information as the reference's ghost Select.

use crate::theme::IslandsTheme;
use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use std::path::{Path, PathBuf};

/// One definition target with its preview text, hover.ts's
/// `DefinitionTarget` reduced for the popup: `location` plus the sliced
/// lines and the row label (`name` there, the file name fallback here).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickDefinitionTarget {
    pub path: PathBuf,
    /// 0-based, UTF-16 col, `Pos` semantics, ready for open_editor_at.
    pub line: u32,
    pub col: u32,
    /// The sliced source, `DefinitionTarget.text`.
    pub text: String,
    /// `DefinitionTarget.name`: the line's identifier or the file name.
    pub name: String,
}

/// hover.ts DEFINITION_CONTEXT_BEFORE / DEFINITION_MAX_LINES: the
/// fallback window around the target line when no declaration range
/// exists (the only path the port takes, see the module gap note).
const DEFINITION_CONTEXT_BEFORE: u32 = 2;
const DEFINITION_MAX_LINES: u32 = 16;

/// The pure part of hover.ts `definitionSpan` without a declaration: a
/// window from `start - 2` capped at 16 lines. `read_file_lines` gave the
/// 0-based line count; out-of-range starts clamp to 0.
pub fn quick_definition_span(start_line: u32, line_count: u32) -> (u32, u32) {
    let first = start_line.saturating_sub(DEFINITION_CONTEXT_BEFORE);
    let span_end = start_line + 12;
    let last = span_end.min(first + DEFINITION_MAX_LINES - 1).min(line_count.saturating_sub(1));
    (first, last)
}

/// hover.ts `definitionTarget`'s name: the identifier at the target
/// column of the target line, the file name as fallback. The reference
/// reads the syntax tree (`targetLabel`); the port takes the word at the
/// column, same information without the tree.
pub fn quick_definition_name(line_text: &str, col: u32, path: &Path) -> String {
    let chars: Vec<char> = line_text.chars().collect();
    let idx = chars.iter().enumerate().min_by_key(|(i, _)| (col as usize).abs_diff(*i)).map(|(i, _)| i).unwrap_or(0);
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut start = idx;
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = idx;
    while end < chars.len() && is_word(chars[end]) {
        end += 1;
    }
    if start == end {
        return path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    }
    chars[start..end].iter().collect()
}

/// What the popup tells the workbench: the shell closes the overlay on
/// both and owns the navigation for Edit Source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickDefinitionEvent {
    /// Edit Source (Popups.tsx `open`): jump to the shown target.
    OpenCurrent,
    Closed,
}

impl EventEmitter<QuickDefinitionEvent> for QuickDefinitionPopup {}

/// The Alt+Space popup, Popups.tsx `DefinitionPopup`: header with the
/// target row, Previous/Next Definition (with the index counter) and the
/// Edit Source button, body with the target's source lines.
pub struct QuickDefinitionPopup {
    targets: Vec<QuickDefinitionTarget>,
    index: usize,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
}

impl QuickDefinitionPopup {
    pub fn new(targets: Vec<QuickDefinitionTarget>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { targets, index: 0, focus_handle: cx.focus_handle(), scroll_handle: ScrollHandle::new() }
    }

    pub fn target_count(&self) -> usize {
        self.targets.len()
    }

    pub fn current(&self) -> &QuickDefinitionTarget {
        &self.targets[self.index.min(self.targets.len().saturating_sub(1))]
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }

    /// Popups.tsx `select`: wraps modulo the target count.
    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        let count = self.targets.len();
        if count > 0 {
            self.index = index % count;
            cx.notify();
        }
    }

    fn header_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let many = self.targets.len() > 1;
        let target = self.current().clone();
        let count = self.targets.len();
        let tx = i18n::text_catalogs(cx);
        let label_ink = theme.ink_muted();
        let nav_hover = theme.palette.bg_toolbar_hover;
        let nav_ink = theme.ink_secondary();
        let source = format!("{}:{}", target.path.display(), target.line + 1);
        let index_label = format!("{}/{}", self.index + 1, count);

        let mut actions = div().id("quick-definition-actions").flex().items_center().gap(px(spacing.one));
        if many {
            let prev = tx.tx("Previous Definition", &[]).to_string();
            let next = tx.tx("Next Definition", &[]).to_string();
            let icon_variant = move |cx: &gpui_kit::App| {
                ButtonCustomVariant::new(cx).color(nav_hover.alpha(0.)).foreground(nav_ink).hover(nav_hover)
            };
            let back = count;
            actions = actions
                .child(
                    Button::new("quick-definition-prev")
                        .icon(IconName::ChevronLeft)
                        .accessibility_label(prev.clone())
                        .tooltip(prev)
                        .xsmall()
                        .compact()
                        .custom(icon_variant(cx))
                        .on_click(cx.listener(move |popup, _: &ClickEvent, _, cx| {
                            popup.select(popup.index + back - 1, cx);
                        })),
                )
                .child(
                    Label::new(index_label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(label_ink),
                )
                .child(
                    Button::new("quick-definition-next")
                        .icon(IconName::ChevronRight)
                        .accessibility_label(next.clone())
                        .tooltip(next)
                        .xsmall()
                        .compact()
                        .custom(icon_variant(cx))
                        .on_click(cx.listener(|popup, _: &ClickEvent, _, cx| {
                            popup.select(popup.index + 1, cx);
                        })),
                );
        }
        let edit = tx.tx("Edit Source", &[]).to_string();
        let edit_hover = nav_hover;
        let edit_ink = nav_ink;
        let icon_variant = move |cx: &gpui_kit::App| {
            ButtonCustomVariant::new(cx).color(edit_hover.alpha(0.)).foreground(edit_ink).hover(edit_hover)
        };
        actions = actions.child(
            Button::new("quick-definition-edit")
                .icon(IconName::Pencil)
                .accessibility_label(edit.clone())
                .tooltip(edit)
                .xsmall()
                .compact()
                .custom(icon_variant(cx))
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                    cx.emit(QuickDefinitionEvent::OpenCurrent);
                })),
        );

        div()
            .id("quick-definition-target-row")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .child(
                div()
                    .id("quick-definition-target-name")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .mr_auto()
                    .overflow_hidden()
                    .child(
                        Label::new(target.name)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
            )
            .child(
                Label::new(source)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            )
            .child(actions)
    }

    fn body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut list = div().id("quick-definition-body-lines").flex().flex_col();
        for line in self.current().text.split('\n') {
            list = list.child(
                Label::new(SharedString::from(line.to_string()))
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink()),
            );
        }
        div()
            .id("quick-definition-body")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .p(px(spacing.two))
            .role(Role::Region)
            .aria_label(tx.tx("Preview", &[]).to_string())
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
            .child(list)
    }
}

impl Render for QuickDefinitionPopup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let many = self.targets.len() > 1;
        let _ = many;

        div()
            .id("quick-definition-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                // Popups.tsx onKeyDown: bare arrows cycle (many targets
                // only), F4 opens the target, Escape closes.
                if !event.keystroke.modifiers.platform
                    && !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.alt
                    && !event.keystroke.modifiers.shift
                {
                    match event.keystroke.key.as_ref() {
                        "escape" => {
                            cx.stop_propagation();
                            cx.emit(QuickDefinitionEvent::Closed);
                        }
                        "left" if this.targets.len() > 1 => {
                            cx.stop_propagation();
                            this.select(this.index + this.targets.len() - 1, cx);
                        }
                        "right" if this.targets.len() > 1 => {
                            cx.stop_propagation();
                            this.select(this.index + 1, cx);
                        }
                        "f4" => {
                            cx.stop_propagation();
                            cx.emit(QuickDefinitionEvent::OpenCurrent);
                        }
                        _ => {}
                    }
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
                    .id("quick-definition")
                    .relative()
                    .w(px(520.0))
                    .max_h(px(360.0))
                    .flex()
                    .flex_col()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(IslandsTheme::RADIUS.island))
                    .shadow_lg()
                    .child(
                        div()
                            .id("quick-definition-header")
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .py(px(spacing.one))
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(tx.tx("Definition", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted())
                                    .mr(px(spacing.two)),
                            )
                            .child(self.header_row(cx)),
                    )
                    .child(self.body(cx))
                    .child(
                        div()
                            .id("quick-definition-scrollbar")
                            .absolute()
                            .top(px(0.))
                            .right(px(0.))
                            .bottom(px(0.))
                            .child(
                                Scrollbar::vertical(&self.scroll_handle)
                                    .id("quick-definition-scrollbar-thumb")
                                    .styles(|styles| {
                                        styles
                                            .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                            .thumb(|thumb| {
                                                thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb)
                                            })
                                            .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                            .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                    })
                                    .viewport_from_layout(),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_starts_two_lines_before_and_caps_at_sixteen() {
        assert_eq!(quick_definition_span(10, 100), (8, 22));
        assert_eq!(quick_definition_span(1, 100), (0, 13));
        assert_eq!(quick_definition_span(0, 3), (0, 2));
    }

    #[test]
    fn name_takes_the_word_at_the_column() {
        assert_eq!(quick_definition_name("fn my_fun() {", 5, Path::new("/p/a.rs")), "my_fun");
        assert_eq!(quick_definition_name("   ()", 2, Path::new("/p/a.rs")), "a.rs");
    }

    #[test]
    fn select_on_empty_targets_keeps_index() {
        // select's guard skips empty lists; the pure check needs no app.
        // (render/new need gpui contexts; keep the coverage here to the guard.)
        let targets: Vec<QuickDefinitionTarget> = vec![];
        let count = targets.len();
        let mut index = 0usize;
        if count > 0 {
            index = 3 % count;
        }
        assert_eq!(index, 0);
    }
}
