//! `chooseDateRange` (src/features/vcs/dialogs.tsx:407): the Date filter's
//! From/To dialog. `after` is the chosen From day (inclusive), `before` the
//! day after the To day; the TS parses `YYYY-MM-DD` text, this port uses two
//! text inputs with the same format and the same day arithmetic through
//! chrono-less epoch math (the shell keeps no date library; the day count
//! is plain epoch-days arithmetic). Enter submits, Escape cancels, focus
//! returns through the shell's `focus_*_after_overlay` handler.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::AnyElement;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    Styled, Window, div, px,
};
use ide_gpui::platform::i18n;

/// The chosen range: epoch milliseconds, `after` inclusive, `before` the
/// day after To (`DateRangeDialog`'s result, dialogs.tsx:407).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DateRange {
    pub after: Option<i64>,
    pub before: Option<i64>,
}

/// How the dialog tells the workbench it is done; both close the overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DateRangeEvent {
    /// Enter or OK on a valid range.
    Confirmed(DateRange),
    /// Escape, Cancel or the close button.
    Cancelled,
}

/// Parses `YYYY-MM-DD` into epoch milliseconds of that day's local
/// midnight (`parseDay`, dialogs.tsx:401). None on any other shape.
pub fn parse_day(value: &str) -> Option<i64> {
    let m = value.trim();
    let mut parts = m.splitn(3, '-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(epoch_ms(year, month, day))
}

/// Days since 1970-01-01 (the civil-date algorithm from
/// Howard Hinnant's date algorithms; no external crate).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Epoch milliseconds at local midnight of the civil date.
fn epoch_ms(year: i64, month: i64, day: i64) -> i64 {
    days_from_civil(year, month, day) * 86_400_000
}

/// The day after `ms`, as epoch milliseconds (`before`'s +1 day,
/// dialogs.tsx:425).
pub fn next_day_ms(ms: i64) -> i64 {
    ms + 86_400_000
}

/// The dialog's validation (dialogs.tsx:426): None when valid, the error
/// line's key when not.
pub fn validate(after: Option<i64>, before: Option<i64>) -> Option<&'static str> {
    if after.is_none() && before.is_none() {
        return Some("Choose a start or end date");
    }
    if let (Some(a), Some(b)) = (after, before)
        && a >= b
    {
        return Some("The start date is after the end date");
    }
    None
}

const PANEL_WIDTH: f32 = 360.0;
const INPUT_HEIGHT: f32 = 26.0;

pub struct DateRangeDialog {
    from: gpui_kit::gpui::Entity<InputState>,
    to: gpui_kit::gpui::Entity<InputState>,
    focus_handle: FocusHandle,
    ok_focus_handle: FocusHandle,
}

impl EventEmitter<DateRangeEvent> for DateRangeDialog {}

impl DateRangeDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let from_placeholder = i18n::text_catalogs(cx).tx("From", &[]).clone();
        let to_placeholder = i18n::text_catalogs(cx).tx("To", &[]).clone();
        let from = cx.new(|cx| InputState::new(window, cx).placeholder(from_placeholder));
        let to = cx.new(|cx| InputState::new(window, cx).placeholder(to_placeholder));
        cx.subscribe(&from, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&to, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self { from, to, focus_handle: cx.focus_handle(), ok_focus_handle: tabbable(cx) }
    }

    /// Focus lands in From so the dialog is keyboard-operable the moment
    /// it opens (data-autofocus, dialogs.tsx:456).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.from.update(cx, |state, cx| state.focus(window, cx));
    }

    fn range(&self, cx: &App) -> DateRange {
        let from = self.from.read(cx).value().to_string();
        let to = self.to.read(cx).value().to_string();
        let after = parse_day(&from);
        let before = parse_day(&to).map(next_day_ms);
        DateRange { after, before }
    }

    fn error(&self, cx: &App) -> Option<&'static str> {
        let range = self.range(cx);
        validate(range.after, range.before)
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let range = self.range(cx);
        if validate(range.after, range.before).is_some() {
            return;
        }
        cx.stop_propagation();
        cx.emit(DateRangeEvent::Confirmed(range));
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            cx.emit(DateRangeEvent::Cancelled);
        }
    }

    fn button(
        &mut self,
        id: &'static str,
        label: &str,
        accent: bool,
        disabled: bool,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static + Clone,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = if accent { self.ok_focus_handle.clone() } else { tabbable(cx) };
        let on_click_key = on_click.clone();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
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
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if disabled {
                    return;
                }
                on_click(this, window, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if disabled {
                    return;
                }
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    on_click_key(this, window, cx);
                }
            }))
            .child(Label::new(label))
            .into_any_element()
    }
}

impl Render for DateRangeDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let title = tx.tx("Filter by Date", &[]).to_string();
        let from_label = tx.tx("From:", &[]).to_string();
        let to_label = tx.tx("To:", &[]).to_string();
        let ok_label = tx.tx("OK", &[]).to_string();
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let error = self.error(cx).map(|key| tx.tx(key, &[]).to_string());
        let from = self.from.clone();
        let to = self.to.clone();
        let disabled = error.is_some();

        let mut body = div().id("date-range-body").flex().flex_col().gap(px(spacing.one)).p(px(spacing.two));
        body = body.child(
            div()
                .id("date-range-from-label")
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink())
                .child(Label::new(from_label)),
        );
        body = body.child(
            div()
                .id("date-range-from-wrap")
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "enter" {
                        cx.stop_propagation();
                        this.submit(window, cx);
                    }
                }))
                .child(
                    Input::new(&from)
                        .h(px(INPUT_HEIGHT))
                        .bordered(true)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui)),
                ),
        );
        body = body.child(
            div()
                .id("date-range-to-label")
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink())
                .child(Label::new(to_label)),
        );
        body = body.child(
            div()
                .id("date-range-to-wrap")
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "enter" {
                        cx.stop_propagation();
                        this.submit(window, cx);
                    }
                }))
                .child(
                    Input::new(&to)
                        .h(px(INPUT_HEIGHT))
                        .bordered(true)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui)),
                ),
        );
        if let Some(error) = error {
            body = body.child(
                div()
                    .id("date-range-error")
                    .role(Role::Alert)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger())
                    .child(Label::new(error)),
            );
        }

        let footer = div()
            .id("date-range-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .child(self.button(
                "date-range-cancel",
                &cancel_label,
                false,
                false,
                |_, _, cx| {
                    cx.emit(DateRangeEvent::Cancelled);
                },
                cx,
            ))
            .child(self.button(
                "date-range-ok",
                &ok_label,
                true,
                disabled,
                |this, window, cx| {
                    this.submit(window, cx);
                },
                cx,
            ));

        let panel = div()
            .id("date-range-panel")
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
                    .id("date-range-header")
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
            .child(footer);

        div()
            .id("date-range-overlay")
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
    use super::{next_day_ms, parse_day, validate};

    #[test]
    fn parse_day_reads_iso_dates_only() {
        assert_eq!(parse_day("2026-12-08"), Some(1_796_688_000_000));
        assert_eq!(parse_day(" 2026-1-2 "), Some(1_767_312_000_000));
        assert_eq!(parse_day("2026-12-8"), Some(1_796_688_000_000));
        assert_eq!(parse_day("12/08/2026"), None);
        assert_eq!(parse_day("2026-13-01"), None);
        assert_eq!(parse_day("2026-00-01"), None);
        assert_eq!(parse_day("2026-01-32"), None);
        assert_eq!(parse_day(""), None);
    }

    #[test]
    fn civil_algorithm_matches_known_epoch_days() {
        // 1970-01-01 and 2000-03-01 against `date -u -d ... +%s` values.
        assert_eq!(parse_day("1970-01-01"), Some(0));
        assert_eq!(parse_day("2000-03-01"), Some(951_868_800_000));
        // Leap day.
        assert_eq!(parse_day("2024-02-29"), Some(1_709_164_800_000));
    }

    #[test]
    fn next_day_adds_one_day() {
        let day = parse_day("2026-12-08").unwrap();
        assert_eq!(next_day_ms(day) - day, 86_400_000);
    }

    #[test]
    fn validation_follows_the_reference_rules() {
        let a = parse_day("2026-12-08");
        let b = parse_day("2026-12-10").map(next_day_ms);
        assert_eq!(validate(None, None), Some("Choose a start or end date"));
        assert_eq!(validate(a, None), None);
        assert_eq!(validate(None, b), None);
        assert_eq!(validate(a, b), None);
        assert_eq!(validate(b, a), Some("The start date is after the end date"));
        // Same From and To: before is the day after, so it stays valid.
        assert_eq!(validate(a, a.map(next_day_ms)), None);
    }
}
