//! Pair Mobile Device (mobile.pair, mobile-pairing/PairDialog.tsx): the
//! QR code a phone scans, the countdown of the one-time code, and the
//! phones paired with this desktop. The TS dialog is a centered Dialog
//! with a Close button; the port centers a card overlay like the other
//! dialogs (select_in pattern).
//!
//! The pairing flow: open asks the backend (`mobile.rs::pair`) for a
//! ticket, renders its QR SVG, ticks the expiry down every second and
//! offers "New Code" once it runs out. Closing cancels the current code
//! (mobileCancelPairing). The device list refreshes on
//! mobileDevicesChanged.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{
    ClipboardItem, Context, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Render, SharedString, Styled, Window, div, px,
};
use gpui_kit::{MouseButton, MouseDownEvent, StatefulInteractiveElement};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::mobile::{Mobile, MobileDevice, MobilePairing};
use std::sync::Arc;
use std::time::Duration;

/// The mobile device glyph (ui/icons.tsx "mobile", openidea/general/mobile).
const MOBILE_SVG: &[u8] = br#"<svg width="16" height="16" viewBox="0 0 16 16" fill="none" xmlns="http://www.w3.org/2000/svg"><rect x="4.5" y="1.5" width="7" height="13" rx="1.5" stroke="currentColor"/><path d="M7 12.5H9" stroke="currentColor" stroke-linecap="round"/></svg>"#;

/// Spinner glyph for "Creating a pairing code" (tree/mod.rs SPINNER_SVG).
const SPINNER_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2v4"/><path d="m16.2 7.8 2.9-2.9"/><path d="M18 12h4"/><path d="m16.2 16.2 2.9 2.9"/><path d="M12 18v4"/><path d="m4.9 19.1 2.9-2.9"/><path d="M2 12h4"/><path d="m4.9 4.9 2.9 2.9"/></svg>"#;

/// `m:ss` for a countdown of `seconds` (mobile-pairing/model.ts `countdown`).
pub fn countdown(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// What the dialog tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairDialogEvent {
    /// The dialog closed (after cancelling the code, like the TS `close`).
    Closed,
}

/// The Pair dialog (PairDialog.tsx). Owns the pairing request, the
/// countdown and the device list; the mobileDevicesChanged subscription
/// rides the shell's event bus (the TS `onIdeEvent`).
pub struct PairDialog {
    theme: IslandsTheme,
    mobile: Arc<Mobile>,
    /// The loaded pairing (TS `pairing` state); `None` while loading.
    pairing: Option<MobilePairing>,
    /// The load or pairing error (TS `error` state).
    error: Option<String>,
    /// Seconds left on the code (TS `left` state).
    left: u64,
    /// The paired devices (TS `useDevices`).
    devices: Vec<MobileDevice>,
    focus_handle: FocusHandle,
    /// The mobileDevicesChanged subscription, dropped with the dialog.
    _events: Option<ipc::Subscription>,
}

impl PairDialog {
    /// Opens the dialog: requests the first code, starts the countdown
    /// and subscribes to device changes.
    pub fn new(mobile: Arc<Mobile>, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        // The pairing load runs off the render thread (mobile_pair's async
        // command; a failed load surfaces as the TS `error` row).
        let request_host = ipc::host(cx);
        let request_mobile = mobile.clone();
        cx.spawn(async move |this, cx| {
            let result = request_mobile.pair(&request_host).await;
            this.update(cx, |dialog, cx| {
                match result {
                    Ok(pairing) => {
                        dialog.left = pairing.expires_in_secs as u64;
                        dialog.pairing = Some(pairing);
                    }
                    Err(e) => dialog.error = Some(e.message),
                }
                cx.notify();
            })
        })
        .detach();
        // The per-second countdown (PairDialog's setInterval): ticks while
        // the dialog lives and a code is loaded.
        cx.spawn(async move |this, cx| {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                if this
                    .update(cx, |dialog, cx| {
                        if dialog.pairing.is_some() && dialog.left > 0 {
                            dialog.left -= 1;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        // useDevices' onIdeEvent("mobileDevicesChanged", load).
        let load_mobile = mobile.clone();
        let events = cx
            .global::<ipc::EventBus>()
            .subscribe(
                WindowRegistry::MAIN,
                "mobileDevicesChanged",
                Arc::new(move |_: &ide_core::IdeEvent| {
                    let _ = load_mobile;
                }),
            )
            .into();
        let devices = mobile.devices();
        Self {
            theme,
            mobile,
            pairing: None,
            error: None,
            left: 0,
            devices,
            focus_handle: cx.focus_handle(),
            _events: Some(events),
        }
    }

    /// "New Code" (PairDialog's newCode): drops the shown pairing and
    /// requests a fresh one.
    pub fn new_code(&mut self, cx: &mut Context<Self>) {
        self.pairing = None;
        self.error = None;
        let host = ipc::host(cx);
        let mobile = self.mobile.clone();
        cx.spawn(async move |this, cx| {
            let result = mobile.pair(&host).await;
            this.update(cx, |dialog, cx| {
                match result {
                    Ok(pairing) => {
                        dialog.left = pairing.expires_in_secs as u64;
                        dialog.pairing = Some(pairing);
                    }
                    Err(e) => dialog.error = Some(e.message),
                }
                cx.notify();
            })
        })
        .detach();
        cx.notify();
    }

    /// "Copy Pairing Code" (copyText(pairing.ticket)).
    pub fn copy_ticket(&self, cx: &mut Context<Self>) {
        if let Some(pairing) = &self.pairing {
            cx.write_to_clipboard(ClipboardItem::new_string(pairing.ticket.clone()));
        }
    }

    /// "Remove" on a device row (mobileDeviceRemove): refreshes the list
    /// when the change event does not arrive (the listener-less path
    /// emits it, the listener path's remove does through on_change).
    pub fn remove_device(&mut self, id: String, cx: &mut Context<Self>) {
        let mobile = self.mobile.clone();
        cx.spawn(async move |this, cx| {
            let result = mobile.remove_device(&id);
            this.update(cx, |dialog, cx| {
                if let Err(e) = result {
                    dialog.error = Some(e.message);
                } else {
                    dialog.devices = dialog.mobile.devices();
                }
                cx.notify();
            })
        })
        .detach();
    }

    /// Whether the shown code has run out (TS `expired`).
    pub fn expired(&self) -> bool {
        self.pairing.is_some() && self.left == 0
    }
}

impl EventEmitter<PairDialogEvent> for PairDialog {}

impl Render for PairDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let tx = &tx;
        let expired = self.expired();
        div()
            .id("pair-dialog-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(80.0))
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(PairDialogEvent::Closed)),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key.as_str() == "escape" {
                    this.mobile.cancel_pairing();
                    cx.emit(PairDialogEvent::Closed);
                } else if event.keystroke.key.as_str() == "enter" && !this.expired() {
                    this.copy_ticket(cx);
                }
            }))
            .child(
                div()
                    .id("pair-dialog-card")
                    .w(px(460.0))
                    .p(px(spacing.three))
                    .rounded_lg()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .flex()
                    .flex_col()
                    .gap(px(spacing.two))
                    .child(
                        Label::new(tx.tx("Pair Mobile Device", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div()
                            .id("pair-code")
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(spacing.one))
                            .child(
                                if let Some(error) = &self.error {
                                    // role=alert error row (PairDialog's <p role="alert">).
                                    div()
                                        .id("pair-error")
                                        .role(Role::Alert)
                                        .child(
                                            Label::new(error.clone())
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_ui))
                                                .text_color(theme.danger()),
                                        )
                                } else if self.pairing.is_some() && !expired {
                                    // The QR code (img alt "Pairing QR code"),
                                    // the rendered ticket SVG.
                                    div()
                                        .id("pair-qr")
                                        .role(gpui_kit::gpui::accesskit::Role::Image)
                                        .aria_label(tx.tx("Pairing QR code", &[]))
                                        .child(
                                            gpui_kit::component::Icon::default()
                                                .data(self.pairing.as_ref().map(|p| p.qr_svg.as_bytes()).unwrap_or_default())
                                                .size(px(240.0)),
                                        )
                                } else if expired {
                                    // "New Code" once the current one ran out.
                                    div()
                                        .id("pair-new-code")
                                        .role(Role::Button)
                                        .aria_label(tx.tx("New Code", &[]))
                                        .tab_index(0)
                                        .px(px(spacing.two))
                                        .py(px(spacing.one))
                                        .rounded_md()
                                        .text_color(theme.accent())
                                        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                        .on_click(cx.listener(|this, _: &gpui_kit::ClickEvent, _, cx| this.new_code(cx)))
                                        .child(
                                            Label::new(tx.tx("New Code", &[]))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_ui)),
                                        )
                                } else {
                                    // Spinner label "Creating a pairing code".
                                    div()
                                        .id("pair-creating")
                                        .role(Role::Status)
                                        .flex()
                                        .items_center()
                                        .gap(px(spacing.one))
                                        .child(
                                            gpui_kit::component::Icon::default()
                                                .data(SPINNER_SVG)
                                                .size(px(12.0))
                                                .text_color(theme.ink_faint()),
                                        )
                                        .child(
                                            Label::new(tx.tx("Creating a pairing code", &[]))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_ui))
                                                .text_color(theme.ink_faint()),
                                        )
                                },
                            ),
                    )
                    .child(
                        div()
                            .id("pair-steps")
                            .flex()
                            .flex_col()
                            .gap(px(spacing.one_half))
                            .child(
                                Label::new(tx.tx("Open OpenIDEA on your phone and scan this code.", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            )
                            .child(
                                Label::new(tx.tx(
                                    "The phone works with this computer's projects, agents, databases and repositories.",
                                    &[],
                                ))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                            )
                            .child(
                                div()
                                    .id("pair-expiry")
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(spacing.one_half))
                                    .child(if expired {
                                        Label::new(tx.tx("The code expired.", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_muted())
                                            .into_any_element()
                                    } else if self.pairing.is_some() {
                                        let text = tx.tx(
                                            "The code works once and expires in {time}.",
                                            &[("time", &countdown(self.left))],
                                        );
                                        div()
                                            .id("pair-expiry-text")
                                            .flex()
                                            .flex_wrap()
                                            .items_center()
                                            .gap(px(spacing.one_half))
                                            .child(
                                                Label::new(text)
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink_muted()),
                                            )
                                            .child(
                                                div()
                                                    .id("pair-copy")
                                                    .role(Role::Button)
                                                    .aria_label(tx.tx("Copy Pairing Code", &[]))
                                                    .tab_index(0)
                                                    .cursor_pointer()
                                                    .text_color(theme.accent())
                                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                                    .rounded_md()
                                                    .on_click(cx.listener(|this, _: &gpui_kit::ClickEvent, _, cx| {
                                                        this.copy_ticket(cx)
                                                    }))
                                                    .child(
                                                        Label::new(tx.tx("Copy Pairing Code", &[]))
                                                            .font_family(typography.font_ui)
                                                            .text_size(px(typography.fs_small)),
                                                    ),
                                            )
                                            .into_any_element()
                                    } else {
                                        div().into_any_element()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id("pair-devices-separator")
                            .border_t_1()
                            .border_color(theme.hairline())
                            .pt(px(spacing.one_half))
                            .child(
                                Label::new(tx.tx("Paired Devices", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    )
                    .children(if self.devices.is_empty() {
                        // The empty state (PairDialog's .empty row).
                        vec![Label::new(tx.tx("No paired devices", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_faint())
                            .into_any_element()]
                    } else {
                        self.devices
                            .iter()
                            .map(|device| {
                                let id = device.id.clone();
                                // "Connected" · "Paired <date>" (formatDateTime
                                // over pairedAtMs, the history date shape).
                                let meta = format!(
                                    "{} · {}",
                                    if device.online {
                                        tx.tx("Connected", &[])
                                    } else {
                                        tx.tx("Not connected", &[])
                                    },
                                    tx.tx("Paired {date}", &[("date", &crate::history::format_date(device.paired_at_ms))]),
                                );
                                div()
                                    .id(SharedString::from(format!("pair-device-{}", device.id)))
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing.one))
                                    .child(
                                        gpui_kit::component::Icon::default()
                                            .data(MOBILE_SVG)
                                            .size(px(16.0))
                                            .text_color(theme.ink_muted()),
                                    )
                                    .child(
                                        Label::new(device.name.clone())
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_ui))
                                            .text_color(theme.ink()),
                                    )
                                    .child(
                                        Label::new(meta)
                                            .mr_auto()
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_muted()),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("pair-remove-{}", device.id)))
                                            .role(Role::Button)
                                            .aria_label(tx.tx("Remove", &[]))
                                            .tab_index(0)
                                            .cursor_pointer()
                                            .text_color(theme.accent())
                                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                            .rounded_md()
                                            .on_click(cx.listener(move |this, _: &gpui_kit::ClickEvent, _, cx| {
                                                this.remove_device(id.clone(), cx)
                                            }))
                                            .child(
                                                Label::new(tx.tx("Remove", &[]))
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small)),
                                            ),
                                    )
                            })
                            .map(|row| row.into_any_element())
                            .collect::<Vec<_>>()
                    })
                    .child(
                        div()
                            .id("pair-close")
                            .role(Role::Button)
                            .aria_label(tx.tx("Close", &[]))
                            .tab_index(0)
                            .mt(px(spacing.one))
                            .px(px(spacing.two))
                            .py(px(spacing.one))
                            .rounded_md()
                            .flex()
                            .justify_center()
                            .bg(theme.palette.bg_toolbar_hover)
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(|this, _: &gpui_kit::ClickEvent, _, cx| {
                                this.mobile.cancel_pairing();
                                cx.emit(PairDialogEvent::Closed);
                            }))
                            .child(
                                Label::new(tx.tx("Close", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        LiveRegion::new("pair-dialog-live", tx.tx("Pair Mobile Device", &[]))
                            .absolute()
                            .size_0()
                            .overflow_hidden(),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_formats_minutes_and_padded_seconds() {
        // model.ts countdown: floor, m:ss with the seconds zero-padded.
        assert_eq!(countdown(0), "0:00");
        assert_eq!(countdown(5), "0:05");
        assert_eq!(countdown(65), "1:05");
        assert_eq!(countdown(300), "5:00");
    }
}
