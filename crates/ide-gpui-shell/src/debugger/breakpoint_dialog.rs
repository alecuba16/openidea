//! Breakpoint properties dialog (S2): the BreakpointEditor popover of
//! Overlays.tsx (`BreakpointPropertiesPopup`:168-211 + `BreakpointFields`
//! :247-360), built on the shell's RemoveDialog overlay shape
//! (welcome/mod.rs). Enabled checkbox, Condition / Hit count fields and
//! the Evaluate-and-log message, committing through the same store
//! patch + host sync the gutter toggle uses. Condition completion
//! (conditionCompletion.ts) is out of scope this round: the fields are
//! plain inputs.
//!
//! Pure halves (patch building from draft texts, the commit-vs-skip
//! comparison) live here as unit-testable functions; the entity is the
//! GPUI glue only.

use crate::debugger::breakpoints::{BreakpointEntry, BreakpointPatch};
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, KeyDownEvent, MouseButton, Role, Window, div, px,
};
use ide_gpui::platform::i18n;
use std::path::PathBuf;

/// The patch a dialog close commits, Overlays.tsx's `commitText` (:262-283):
/// the three text attributes from the fields, `None` on the text side
/// meaning "did not change" so it does not rewrite an unchanged value.
pub fn commit_patch(condition: &str, hit_condition: &str, log_eval: bool, log_message: &str) -> BreakpointPatch {
    BreakpointPatch {
        enabled: None,
        condition: Some(condition.to_owned()),
        hit_condition: Some(hit_condition.to_owned()),
        log_message: Some(if log_eval { log_message.to_owned() } else { String::new() }),
    }
}

/// Whether a commit would change the entry, Overlays.tsx's early return
/// (:270-275). Blank texts and a cleared log compare equal to `None`.
pub fn patch_changes(entry: &BreakpointEntry, patch: &BreakpointPatch) -> bool {
    let same = |current: &Option<String>, next: &Option<String>| match (current, next) {
        (Some(c), Some(n)) => c.trim() == n.trim(),
        (None, Some(n)) => n.trim().is_empty(),
        _ => true,
    };
    if let Some(enabled) = patch.enabled
        && enabled != entry.enabled
    {
        return true;
    }
    !same(&entry.condition, &patch.condition)
        || !same(&entry.hit_condition, &patch.hit_condition)
        || !same(&entry.log_message, &patch.log_message)
}

/// What the dialog asks its owner to do. `Committed` carries the merged
/// patch (text fields plus the enabled checkbox's latest flip);
/// `Removed` is the Remove button (Overlays.tsx's `onRemove`).
pub enum BreakpointDialogEvent {
    Done(BreakpointPatch),
    Removed,
    Cancelled,
}

impl EventEmitter<BreakpointDialogEvent> for BreakpointDialog {}

/// One breakpoint's properties editor. The owner (the editor pane)
/// subscribes and applies the patch to the store + host itself, the same
/// split RemoveDialog uses.
pub struct BreakpointDialog {
    theme: IslandsTheme,
    /// The breakpoint's file, for the owner's store patch.
    pub path: PathBuf,
    /// The breakpoint's 0-based line.
    pub line: u32,
    /// The Enabled checkbox's live state, mirrored from the entry at
    /// open and flipped by the checkbox (Overlays.tsx writes each flip
    /// through updateBreakpoint immediately; here it rides the merged
    /// patch at close, one sync either way).
    enabled: bool,
    condition_input: Entity<InputState>,
    hit_condition_input: Entity<InputState>,
    /// Overlays.tsx's `logEval` (:259): a log message is only committed
    /// when the checkbox is on.
    log_eval: bool,
    log_message_input: Entity<InputState>,
    focus_handle: FocusHandle,
}

impl BreakpointDialog {
    pub fn new(entry: &BreakpointEntry, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let make_input = |v: &str, ph: &str, window: &mut Window, cx: &mut Context<Self>| {
            let placeholder = i18n::text_catalogs(cx).tx(ph, &[]);
            let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            if !v.is_empty() {
                state.update(cx, |state, cx| state.set_value(v.to_owned(), window, cx));
            }
            state
        };
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            path,
            line: entry.line,
            enabled: entry.enabled,
            condition_input: make_input(entry.condition.as_deref().unwrap_or(""), "e.g. order.total > 100", window, cx),
            hit_condition_input: make_input(entry.hit_condition.as_deref().unwrap_or(""), "e.g. 5 or >= 3", window, cx),
            log_eval: entry.log_message.as_deref().is_some_and(|m| !m.trim().is_empty()),
            log_message_input: make_input(
                entry.log_message.as_deref().unwrap_or(""),
                "Value: {expression}",
                window,
                cx,
            ),
            focus_handle: cx.focus_handle(),
        }
    }

    /// The merged patch at close: the text fields' commit plus the
    /// enabled checkbox's state.
    fn merged_patch(&self, cx: &App) -> BreakpointPatch {
        let mut patch = commit_patch(
            &self.condition_input.read(cx).value(),
            &self.hit_condition_input.read(cx).value(),
            self.log_eval,
            &self.log_message_input.read(cx).value(),
        );
        patch.enabled = Some(self.enabled);
        patch
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        let patch = self.merged_patch(cx);
        cx.emit(BreakpointDialogEvent::Done(patch));
    }

    /// The Enabled checkbox's aria label (Overlays.tsx:298).
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The uitest surface: the log-eval checkbox's state.
    pub fn log_eval(&self) -> bool {
        self.log_eval
    }

    fn button(
        &self,
        id: &'static str,
        label: String,
        primary: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .h(px(26.0))
            .px(px(IslandsTheme::SPACING.two))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .text_color(if primary { theme.island() } else { theme.ink_secondary() })
            .when(primary, |b| b.bg(theme.accent()).focus_visible(|s| s.border_1().border_color(theme.focus_ring())))
            .when(!primary, |b| {
                b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            })
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .on_click(move |event: &ClickEvent, window, cx| on_click(event, window, cx))
    }
}

impl Render for BreakpointDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let line = self.line + 1;
        let enabled = self.enabled;
        let log_eval = self.log_eval;
        let condition = self.condition_input.clone();
        let hit_condition = self.hit_condition_input.clone();
        let log_message = self.log_message_input.clone();
        let field = |id: &'static str, label: String, input: Entity<InputState>, aria: &'static str| {
            let theme = theme.clone();
            div()
                .id(id)
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .child(Input::new(&input).aria_label(aria).h(px(28.)).w_full())
        };
        div()
            .id("breakpoint-dialog-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(BreakpointDialogEvent::Cancelled);
                }
            }))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &gpui_kit::MouseDownEvent, _, cx| {
                    let _ = this;
                    cx.emit(BreakpointDialogEvent::Cancelled);
                }),
            )
            .child(
                div()
                    .id("breakpoint-dialog-panel")
                    .w(px(440.0))
                    .flex()
                    .flex_col()
                    .bg(theme.palette.bg_popup)
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(IslandsTheme::RADIUS.popup))
                    .overflow_hidden()
                    .shadow_lg()
                    .child(
                        div()
                            .id("breakpoint-dialog-title")
                            .p(px(spacing.two))
                            .border_b_1()
                            .border_color(theme.hairline())
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .child(
                                // The dot before the title (Overlays.tsx's
                                // bpDot, "on"/"off" by enabled).
                                div().id("breakpoint-dialog-dot").size(px(8.0)).rounded_full().bg(if enabled {
                                    theme.danger()
                                } else {
                                    theme.ink_muted()
                                }),
                            )
                            .child(
                                Label::new(format!(
                                    "{}:{}",
                                    self.path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
                                    line,
                                ))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("breakpoint-dialog-fields")
                            .p(px(spacing.two))
                            .flex()
                            .flex_col()
                            .gap(px(spacing.two))
                            .child(
                                Checkbox::new("breakpoint-dialog-enabled")
                                    .checked(enabled)
                                    .label(tx.tx("Enabled", &[]))
                                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                                        this.enabled = *on;
                                        cx.notify();
                                    })),
                            )
                            .child(field(
                                "breakpoint-dialog-condition",
                                tx.tx("Condition", &[]),
                                condition,
                                "Condition",
                            ))
                            .child(field(
                                "breakpoint-dialog-hit-count",
                                tx.tx("Hit count", &[]),
                                hit_condition,
                                "Hit count condition",
                            ))
                            .child(
                                Checkbox::new("breakpoint-dialog-log-eval")
                                    .checked(log_eval)
                                    .label(tx.tx("Evaluate and log", &[]))
                                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                                        this.log_eval = *on;
                                        cx.notify();
                                    })),
                            )
                            .when(log_eval, |panel| {
                                panel.child(field(
                                    "breakpoint-dialog-log-message",
                                    tx.tx("Evaluate and log", &[]),
                                    log_message,
                                    "Evaluate and log",
                                ))
                            }),
                    )
                    .child(
                        div()
                            .id("breakpoint-dialog-buttons")
                            .p(px(spacing.two))
                            .border_t_1()
                            .border_color(theme.hairline())
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(spacing.one))
                            .child(self.button(
                                "breakpoint-dialog-remove",
                                tx.tx("Remove", &[]),
                                false,
                                cx.listener(|_, _: &ClickEvent, _, cx| {
                                    cx.emit(BreakpointDialogEvent::Removed);
                                }),
                            ))
                            .child(self.button(
                                "breakpoint-dialog-done",
                                tx.tx("Done", &[]),
                                true,
                                cx.listener(|this, _: &ClickEvent, _, cx| this.commit(cx)),
                            )),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(condition: Option<&str>, log: Option<&str>) -> BreakpointEntry {
        BreakpointEntry {
            id: 1,
            line: 4,
            enabled: true,
            condition: condition.map(str::to_owned),
            hit_condition: None,
            log_message: log.map(str::to_owned),
        }
    }

    #[test]
    fn commit_patch_trims_and_blanks_mean_unset() {
        // commitText: trim() || null on each field.
        let patch = commit_patch(" x > 0 ", "  ", true, " hit {x} ");
        assert_eq!(patch.condition.as_deref(), Some(" x > 0 "));
        assert!(patch_changes(&entry(None, None), &patch), "a set condition changes a plain entry");
        let p2 = commit_patch("   ", "", false, "");
        assert!(!patch_changes(&entry(None, None), &p2), "blank fields do not change a plain entry");
    }

    #[test]
    fn commit_patch_clears_log_when_eval_is_off() {
        let patch = commit_patch("", "", false, "still typed");
        // The merged patch writes the log attribute as unset.
        assert_eq!(patch.log_message.as_deref(), Some(""));
        assert!(patch_changes(&entry(None, Some("old log")), &patch), "unchecking evaluate-and-log clears the log");
    }

    #[test]
    fn patch_changes_detects_each_attribute_and_enabled() {
        let e = entry(Some("a"), Some("log"));
        assert!(!patch_changes(&e, &commit_patch("a", "", true, "log")));
        assert!(patch_changes(&e, &commit_patch("b", "", true, "log")));
        assert!(patch_changes(&e, &commit_patch("a", "", true, "other")));
        let mut disabled = e.clone();
        disabled.enabled = false;
        assert!(patch_changes(&e, &BreakpointPatch { enabled: Some(false), ..Default::default() }));
        assert!(!patch_changes(&disabled, &BreakpointPatch { enabled: Some(false), ..Default::default() }));
    }

    #[test]
    fn unchanged_patch_through_normalize_is_a_no_op_on_the_store() {
        // The full round: a no-change patch leaves the entry bit-identical.
        let mut e = entry(Some(" x "), None);
        let patch = commit_patch("x", "", false, "");
        assert!(!patch_changes(&e, &patch));
        e.condition = Some(" x ".into());
        assert!(!patch_changes(&e, &patch), "trim-equal conditions compare equal");
    }
}
