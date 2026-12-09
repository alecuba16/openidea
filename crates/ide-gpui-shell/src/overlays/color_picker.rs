//! ui/ColorPicker.tsx + features/color-preview/ColorPicker.tsx: the color
//! picker popup a gutter swatch click opens. The TS picker rides a
//! react-colorful RgbaColorPicker control the port has no equivalent of,
//! so the port's surface is the numeric half only (R/G/B/A% fields, HEX
//! field, the live swatch preview, recent colors, Cancel/Apply); an
//! eyedropper row is omitted the same way TS gates it (`window.EyeDropper`
//! exists only in browsers, macOS has none). Recent colors persist
//! session-local only - the TS stores them in localStorage under
//! `openidea.colorPicker.recent.v1` (ui/ColorPicker.tsx RECENT_KEY), which
//! the port does not reach (the delete_confirm.rs SAFE_DELETE_KEY
//! precedent); `remember_color` keeps the same MAX_RECENT 20 semantics.

use crate::editor::color_preview::{RgbaValue, from_hex, to_hex8};
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::hsla;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, Hsla, InteractiveElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_kit::{MouseButton, MouseDownEvent};
use ide_gpui::platform::i18n;

/// ui/ColorPicker.tsx MAX_RECENT.
const MAX_RECENT: usize = 20;

/// The shell's session-local recent colors (rememberColor writes hex8).
#[derive(Default)]
pub struct RecentColors {
    colors: Vec<String>,
}

impl RecentColors {
    /// rememberColor (ui/ColorPicker.tsx): hex8 at the front, the same
    /// value deduped, capped at MAX_RECENT.
    pub fn remember(&mut self, value: RgbaValue) {
        let hex = to_hex8(value);
        self.colors.retain(|item| item.to_lowercase() != hex);
        self.colors.insert(0, hex);
        self.colors.truncate(MAX_RECENT);
    }

    /// readRecent's session-local half: hex8 strings, newest first.
    pub fn hexes(&self) -> &[String] {
        &self.colors
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ColorPickerEvent {
    /// Apply (or a commit close): the value replaces the literal in its
    /// own format (gutter.ts onCommit -> colors.ts formatColor).
    Commit(RgbaValue),
    /// Cancel, Escape or a background click: nothing changes.
    Cancelled,
}

/// The color fields' drafts (ColorPicker.tsx Field: the shown text is the
/// draft until it blurs back to the value).
struct Fields {
    r: Entity<InputState>,
    g: Entity<InputState>,
    b: Entity<InputState>,
    a: Entity<InputState>,
    hex: Entity<InputState>,
}

pub struct ColorPickerPopup {
    value: RgbaValue,
    /// The picked value while fields were being typed; the events below
    /// push here and Apply commits it (TS: `value` state).
    fields: Fields,
    recent: Vec<String>,
    theme: crate::theme::IslandsTheme,
    focus_handle: FocusHandle,
}

/// ColorPicker.tsx numeric(max): `1-3` digits not over `max`.
fn valid_channel(text: &str, max: u16) -> bool {
    let digits_only = text.len() <= 3 && text.chars().all(|c| c.is_ascii_digit()) && !text.is_empty();
    digits_only && text.parse::<u16>().is_ok_and(|v| v <= max)
}

/// ColorPicker.tsx alpha: the A% field carries 0-100.
fn alpha_of(value: RgbaValue) -> u16 {
    (value.a * 100.0).round() as u16
}

impl ColorPickerPopup {
    /// The picker opened over a literal's value (gutter.ts pickColor's
    /// rgbaOf(cssColor(color))); `recent` is the session list at open time
    /// (TS reads it once on mount).
    pub fn new(initial: RgbaValue, recent: Vec<String>, cx: &mut Context<Self>, window: &mut Window) -> Self {
        let make = |value: String, cx: &mut Context<Self>, window: &mut Window| {
            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx);
                state.set_value(value, window, cx);
                state
            });
            cx.subscribe(&input, |this, _, _: &InputEvent, cx| {
                this.apply_field_edits(cx);
                cx.notify();
            })
            .detach();
            input
        };
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let fields = Fields {
            r: make(initial.r.round().to_string(), cx, window),
            g: make(initial.g.round().to_string(), cx, window),
            b: make(initial.b.round().to_string(), cx, window),
            a: make(alpha_of(initial).to_string(), cx, window),
            hex: make(to_hex8(initial)[1..].to_uppercase(), cx, window),
        };
        Self { value: initial, fields, recent, theme, focus_handle: cx.focus_handle() }
    }

    pub fn value(&self) -> RgbaValue {
        self.value
    }

    /// Field onChange (ColorPicker.tsx channel/alpha/hex): each valid edit
    /// updates the working value; invalid drafts leave it alone (the TS
    /// Field only calls onValid on valid text).
    fn apply_field_edits(&mut self, cx: &mut Context<Self>) {
        let read = |input: &Entity<InputState>| input.read(cx).value().to_string();
        let mut next = self.value;
        let r = read(&self.fields.r);
        if valid_channel(&r, 255) {
            next.r = r.parse::<u16>().unwrap() as f32;
        }
        let g = read(&self.fields.g);
        if valid_channel(&g, 255) {
            next.g = g.parse::<u16>().unwrap() as f32;
        }
        let b = read(&self.fields.b);
        if valid_channel(&b, 255) {
            next.b = b.parse::<u16>().unwrap() as f32;
        }
        let a = read(&self.fields.a);
        if valid_channel(&a, 100) {
            next.a = a.parse::<u16>().unwrap() as f32 / 100.0;
        }
        let hex = read(&self.fields.hex);
        if let Some(parsed) = from_hex(&hex) {
            next = parsed;
        }
        self.value = next;
    }

    /// A recent color button's update (ColorPicker.tsx update(next)).
    fn pick_recent(&mut self, hex: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = from_hex(hex) else { return };
        self.value = next;
        self.refresh_fields(window, cx);
    }

    /// Pushes the value back into the fields after a recent pick.
    fn refresh_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.value;
        self.fields.r.update(cx, |state, cx| state.set_value(value.r.round().to_string(), window, cx));
        self.fields.g.update(cx, |state, cx| state.set_value(value.g.round().to_string(), window, cx));
        self.fields.b.update(cx, |state, cx| state.set_value(value.b.round().to_string(), window, cx));
        self.fields.a.update(cx, |state, cx| state.set_value(alpha_of(value).to_string(), window, cx));
        self.fields.hex.update(cx, |state, cx| state.set_value(to_hex8(value)[1..].to_uppercase(), window, cx));
    }

    fn finish(&mut self, commit: bool, cx: &mut Context<Self>) {
        if commit {
            cx.emit(ColorPickerEvent::Commit(self.value));
        } else {
            cx.emit(ColorPickerEvent::Cancelled);
        }
    }

    /// The preview swatch's color (styles.sampleRow span's rgba).
    fn preview_hsla(&self) -> Hsla {
        let (r, g, b) = (self.value.r / 255.0, self.value.g / 255.0, self.value.b / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let l = (max + min) / 2.0;
        let d = max - min;
        if d.abs() < f32::EPSILON {
            return hsla(0.0, 0.0, l, self.value.a);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        hsla((h * 60.0).to_radians(), s, l, self.value.a)
    }
}

impl EventEmitter<ColorPickerEvent> for ColorPickerPopup {}

impl Render for ColorPickerPopup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let value = self.value;
        let preview = self.preview_hsla();
        let recent = self.recent.clone();
        let selected_hex8 = to_hex8(value);

        // The field labels and aria strings resolve before the listener
        // closures take `cx` (the catalog borrow and the listeners can't
        // coexist on the same Context borrow).
        let hex_label = tx.tx("HEX", &[]).to_string();
        let aria = |name: &str| tx.tx(name, &[]).to_string();
        let field_aris = [aria("Red"), aria("Green"), aria("Blue"), aria("Alpha percent"), aria("Hexadecimal")];

        let field = |label: &str, aria: String, input: Entity<InputState>, id: SharedString| {
            div()
                .id(id)
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    div().child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
                )
                .child(
                    Input::new(&input)
                        .h(px(24.0))
                        .bordered(true)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .aria_label(aria),
                )
        };

        let fields_row = div()
            .id("color-picker-fields")
            .flex()
            .gap(px(spacing.two))
            .child(field("R", field_aris[0].clone(), self.fields.r.clone(), "color-field-r".into()))
            .child(field("G", field_aris[1].clone(), self.fields.g.clone(), "color-field-g".into()))
            .child(field("B", field_aris[2].clone(), self.fields.b.clone(), "color-field-b".into()))
            .child(field("A%", field_aris[3].clone(), self.fields.a.clone(), "color-field-a".into()))
            .child(field(&hex_label, field_aris[4].clone(), self.fields.hex.clone(), "color-field-hex".into()));

        let recent_group_label = tx.tx("Recent colors", &[]).to_string();
        let recent_item_prefix = tx.tx("Recent color", &[]).to_string();
        let current_color_label = tx.tx("Current color", &[]).to_string();
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let apply_label = tx.tx("Apply", &[]).to_string();
        // Every string above is owned now; the listeners below can take `cx`.

        let recent_row = (!recent.is_empty()).then(|| {
            div()
                .id("color-picker-recent")
                .role(Role::Group)
                .aria_label(recent_group_label)
                .flex()
                .flex_wrap()
                .gap(px(spacing.half))
                .children(recent.iter().enumerate().map(|(i, hex)| {
                    let hex = hex.clone();
                    let display = hex.to_lowercase();
                    let aria = format!("{} {}", recent_item_prefix, display.to_uppercase());
                    let swatch = from_hex(&display)
                        .map(|v| hsla(v.r, v.g, v.b, v.a))
                        .unwrap_or_else(|| hsla(0.0, 0.0, 0.0, 0.0));
                    div()
                        .id(SharedString::from(format!("color-recent-{i}")))
                        .role(Role::Button)
                        .aria_label(aria)
                        .size(px(18.0))
                        .rounded_md()
                        .border_1()
                        .border_color(theme.hairline())
                        .bg(swatch)
                        .cursor_pointer()
                        .when(display == selected_hex8, |el| el.border_2())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                this.pick_recent(&hex, window, cx);
                            }),
                        )
                }))
        });

        div()
            .id("color-picker-popup")
            .track_focus(&self.focus_handle)
            .w(px(280.0))
            .p(px(spacing.two))
            .rounded_lg()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key.as_str() == "escape" {
                    this.finish(false, cx);
                }
            }))
            .child(
                div().id("color-picker-preview-row").flex().items_center().gap(px(spacing.two)).child(
                    div()
                        .id("color-picker-preview")
                        .role(Role::Image)
                        .aria_label(current_color_label.clone())
                        .w(px(80.0))
                        .h(px(28.0))
                        .rounded_md()
                        .border_1()
                        .border_color(theme.hairline())
                        .bg(preview),
                ),
            )
            .child(fields_row)
            .children(recent_row)
            .child(
                div()
                    .id("color-picker-actions")
                    .flex()
                    .justify_end()
                    .gap(px(spacing.one))
                    .child(
                        div()
                            .id("color-picker-cancel")
                            .role(Role::Button)
                            .aria_label(cancel_label.clone())
                            .tab_index(0)
                            .h(px(24.0))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded_md()
                            .text_color(theme.ink())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.finish(false, cx)))
                            .child(
                                Label::new(cancel_label.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                    )
                    .child(
                        div()
                            .id("color-picker-apply")
                            .role(Role::Button)
                            .aria_label(apply_label.clone())
                            .tab_index(0)
                            .h(px(24.0))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded_md()
                            .bg(theme.accent())
                            .text_color(theme.island())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.finish(true, cx)))
                            .child(
                                Label::new(apply_label.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_colors_dedupe_and_cap() {
        let mut recent = RecentColors::default();
        let c = |r: f32, g: f32, b: f32, a: f32| RgbaValue { r, g, b, a };
        recent.remember(c(1.0, 2.0, 3.0, 1.0));
        recent.remember(c(4.0, 5.0, 6.0, 0.5));
        // Same value again: moves to front, no duplicate.
        recent.remember(c(1.0, 2.0, 3.0, 1.0));
        assert_eq!(recent.hexes(), ["#010203ff", "#04050680"]);
        for i in 0..30 {
            recent.remember(c(i as f32, 0.0, 0.0, 1.0));
        }
        assert!(recent.hexes().len() <= MAX_RECENT);
        // MAX_RECENT cap (ui/ColorPicker.tsx).
        assert_eq!(recent.hexes().len(), MAX_RECENT);
    }

    #[test]
    fn channel_validation_matches_the_ts_numeric() {
        assert!(valid_channel("255", 255));
        assert!(valid_channel("0", 255));
        assert!(valid_channel("100", 100));
        assert!(!valid_channel("256", 255));
        assert!(!valid_channel("101", 100));
        assert!(!valid_channel("", 255));
        assert!(!valid_channel("12a", 255));
        assert!(!valid_channel("1234", 255));
    }
}
