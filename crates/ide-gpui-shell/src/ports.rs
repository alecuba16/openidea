//! The Ports tool window (remote-dev/index.ts:41 registerToolWindow, id
//! "remote.ports", anchor bottom, order 40; PortsView.tsx): ports of a
//! remote host forwarded to this machine. The reference rides the
//! desktop's remote_dev connections (`remote_forward_port`,
//! `remote_forwarded_ports`, `remote_stop_forwarding`); the shell's host
//! layer has the SSH sessions (the same `ide_ssh::SshManager` the
//! database tunnels use), so a forward is an `ide_ssh::Tunnel` on the
//! first connected session and the pane holds the honest registry.

use crate::notifications;
use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::App;
use gpui_kit::gpui::{ClipboardItem, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_host::Host;
use std::sync::Arc;

/// Row height, Ports.module.css .row.
const ROW_HEIGHT: f32 = 30.0;
/// The row action icon, the module's 16px glyph.
const ICON_SIZE: f32 = 16.0;

/// One forwarded port (the reference's ForwardedPort shape; `host` names
/// another host the SSH host reaches, None for the remote host itself).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardedPort {
    pub remote_port: u16,
    pub local_port: u16,
    pub host: Option<String>,
}

/// PortsView.tsx:44 `address`: what the user opens and copies.
pub fn address(p: &ForwardedPort) -> String {
    format!("localhost:{}", p.local_port)
}

/// PortsView.tsx:45 `remote`: the row's left label.
pub fn remote_label(p: &ForwardedPort) -> String {
    match &p.host {
        Some(host) => format!("{host}:{}", p.remote_port),
        None => p.remote_port.to_string(),
    }
}

/// ports.ts:60 `parsePort`: a port number typed by the user, or None.
pub fn parse_port(text: &str) -> Option<u16> {
    let t = text.trim();
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse::<u16>().ok().filter(|n| (1..=65535).contains(n))
}

/// What the pane tells the shell about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortsPaneEvent {
    /// A forward succeeded or stopped (the count the stripe would read).
    PortsChanged,
}

impl EventEmitter<PortsPaneEvent> for PortsPane {}

/// The Ports tool window pane.
pub struct PortsPane {
    theme: IslandsTheme,
    host: Arc<Host>,
    /// The forward input (PortsView's "Remote port" field).
    input: gpui_kit::gpui::Entity<InputState>,
    ports: Vec<ForwardedPort>,
    /// The live tunnels, keyed by the row's `remote` label; dropping one
    /// stops forwarding (Tunnel's Drop).
    tunnels: Vec<(String, ide_ssh::Tunnel)>,
    focus_handle: FocusHandle,
    forward_focus_handle: FocusHandle,
    /// The in-flight forward or stop (PortsView's void promises).
    pending: Option<Task<()>>,
}

impl PortsPane {
    pub fn new(host: Arc<Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = i18n::text_catalogs(cx).tx("Remote port, e.g. 3000", &[]).to_string();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe(&input, |pane, _state, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => pane.forward(cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            host,
            input,
            ports: Vec::new(),
            tunnels: Vec::new(),
            focus_handle: cx.focus_handle(),
            forward_focus_handle: tabbable(cx),
            pending: None,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// The forwarded count the stripe's badge would read (the TS Ports
    /// window has no badge; the count is the pane's own state).
    pub fn forwarded_count(&self) -> usize {
        self.ports.len()
    }

    /// ports.ts:52 `refreshPorts`: re-reads the live registry (the pane is
    /// the registry's source, so this only prunes dead tunnels).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.tunnels.retain(|(_, t)| !t.is_closed());
        self.ports = self
            .tunnels
            .iter()
            .map(|(label, t)| {
                let (host, remote) = parse_remote(label);
                ForwardedPort { remote_port: remote, local_port: t.port(), host }
            })
            .collect();
        cx.emit(PortsPaneEvent::PortsChanged);
        cx.notify();
    }

    /// ports.ts:69 `forwardPort`: opens a tunnel on the first connected
    /// SSH session (remoteForwardPort's session), keeps its number
    /// locally when free (Tunnel::listen_on).
    fn forward(&mut self, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        let Some(port) = parse_port(&self.input.read(cx).value()) else { return };
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        cx.stop_propagation();
        self.pending = Some(cx.spawn(async move |this, cx| {
            let inner = host.clone();
            let forwarded = runtime
                .spawn(async move {
                    let id = inner.ssh.connected().into_iter().next();
                    let Some(id) = id else {
                        return Err(ide_core::IdeError::unavailable("no SSH session"));
                    };
                    let session = inner.ssh.session(&id).await?;
                    ide_ssh::Tunnel::listen_on(session, Some(port), "localhost", port).await
                })
                .await
                .unwrap_or_else(|_| Err(ide_core::IdeError::unavailable("no SSH session")));
            let _ = this.update_in(cx, |pane: &mut PortsPane, window, cx| {
                pane.pending = None;
                match forwarded {
                    Ok(tunnel) => {
                        let label = port.to_string();
                        pane.tunnels.retain(|(l, _)| l != &label);
                        pane.tunnels.push((label, tunnel));
                        pane.refresh(cx);
                        // PortsView's submit clears the field on success.
                        let value = pane.input.read(cx).value().to_string();
                        if parse_port(&value) == Some(port) {
                            pane.input.update(cx, |state, cx| state.set_value("", window, cx));
                        }
                    }
                    Err(e) => {
                        // ports.ts:74's notification balloon.
                        let tx = i18n::text_catalogs(cx);
                        notifications::notify(
                            notifications::NotificationLevel::Error,
                            &tx.tx("Could not forward port {port}", &[("port", &port.to_string())]),
                            Some(e.message.clone()),
                        );
                        cx.notify();
                    }
                }
            });
        }));
    }

    /// ports.ts:82 `stopForwarding`: drops the tunnel (Tunnel's Drop stops
    /// the listener and every forwarded connection).
    fn stop_forwarding(&mut self, label: String, cx: &mut Context<Self>) {
        self.tunnels.retain(|(l, _)| l != &label);
        self.refresh(cx);
    }

    /// One row action button (IconButton size="small", the database tree's
    /// tool_icon_button shape).
    fn action_button(
        id: &'static str,
        glyph: &'static [u8],
        aria: String,
        focus: &FocusHandle,
        theme: &IslandsTheme,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = theme.clone();
        let focus = focus.clone();
        let key_handler = std::rc::Rc::new(handler);
        div()
            .id(id)
            .role(gpui_kit::gpui::Role::Button)
            .tab_index(0)
            .track_focus(&focus)
            .aria_label(aria)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(20.0))
            .rounded(px(IslandsTheme::RADIUS.small))
            .hover(|s| s.bg(theme.palette.bg_toolbar_hover).text_color(theme.palette.fg_strong))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click({
                let key_handler = key_handler.clone();
                move |event: &ClickEvent, window, cx| key_handler(event, window, cx)
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    key_handler(&ClickEvent::default(), window, cx);
                }
            })
            .child(
                gpui_kit::component::Icon::default().data(glyph).with_size(px(ICON_SIZE)).text_color(theme.ink_muted()),
            )
    }
}

/// The row label back into its host/port pair (the tunnel registry key).
fn parse_remote(label: &str) -> (Option<String>, u16) {
    match label.rsplit_once(':') {
        Some((host, port)) => (Some(host.to_string()), port.parse().unwrap_or(0)),
        None => (None, label.parse().unwrap_or(0)),
    }
}

const GLOBE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>"#;
const COPY_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>"#;
const CLOSE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;

impl Render for PortsPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let port = parse_port(&self.input.read(cx).value());
        let disabled = self.pending.is_some() || port.is_none();
        let input = self.input.clone();
        let forward_label = tx.tx("Forward Port", &[]).to_string();
        let forward_focus = self.forward_focus_handle.clone();
        let forward_aria = forward_label.clone();
        let weak = cx.weak_entity();
        let weak_rows = weak.clone();

        let form = div()
            .id("ports-add")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(ROW_HEIGHT))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                div().flex_1().child(
                    Input::new(&input)
                        .h(px(24.0))
                        .bordered(true)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui)),
                ),
            )
            .child(
                div()
                    .id("ports-forward")
                    .role(gpui_kit::gpui::Role::Button)
                    .tab_index(0)
                    .track_focus(&forward_focus)
                    .aria_label(forward_aria)
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(24.0))
                    .px(px(spacing.one + spacing.half))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .text_size(px(typography.fs_ui))
                    .border_1()
                    .border_color(theme.hairline())
                    .when(disabled, |s| s.opacity(0.5))
                    .when(!disabled, |s| s.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .focus_visible(|s| s.border_color(theme.focus_ring()))
                    .text_color(theme.ink())
                    .on_click(move |_: &ClickEvent, _window, cx| {
                        let _ = weak.update(cx, |pane, cx| pane.forward(cx));
                    })
                    .child(Label::new(forward_label).text_size(px(typography.fs_ui))),
            );

        let body: gpui_kit::gpui::AnyElement = if self.ports.is_empty() {
            // PortsView's EmptyState title + body.
            div()
                .id("ports-empty")
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(spacing.one))
                .child(
                    Label::new(tx.tx("No forwarded ports", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .child(
                    Label::new(
                        tx.tx(
                            "Forward a port of the remote host to reach it from this machine, e.g. a web server in a browser.",
                            &[],
                        ),
                    )
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
                )
                .into_any_element()
        } else {
            let theme2 = theme.clone();
            let rows = self.ports.clone().into_iter().map(|p| {
                let weak2 = weak_rows.clone();
                let from = remote_label(&p);
                let addr = address(&p);
                let open_aria = tx.tx("Open {address} in Browser", &[("address", &addr)]).to_string();
                let copy_aria = tx.tx("Copy {address}", &[("address", &addr)]).to_string();
                let stop_aria = tx.tx("Stop Forwarding Port {from}", &[("from", &from)]).to_string();
                let label = from.clone();
                let open_addr = addr.clone();
                let copy_addr = addr.clone();
                let theme = theme2.clone();
                div()
                    .id(SharedString::from(format!("ports-row-{from}")))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .h(px(ROW_HEIGHT))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .child(
                        Label::new(from)
                            .flex_none()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new("→")
                            .flex_none()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        Label::new(addr)
                            .flex_1()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(spacing.one))
                            .child(Self::action_button(
                                "ports-open",
                                GLOBE_SVG,
                                open_aria,
                                &self.focus_handle,
                                &theme,
                                move |_, _, _| {
                                    open_in_browser(&open_addr);
                                },
                            ))
                            .child(Self::action_button(
                                "ports-copy",
                                COPY_SVG,
                                copy_aria,
                                &self.focus_handle,
                                &theme,
                                move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(copy_addr.clone()));
                                },
                            ))
                            .child(Self::action_button(
                                "ports-stop",
                                CLOSE_SVG,
                                stop_aria,
                                &self.focus_handle,
                                &theme,
                                move |_, _, cx| {
                                    let _ = weak2.update(cx, |pane, cx| pane.stop_forwarding(label.clone(), cx));
                                },
                            )),
                    )
            });
            div().id("ports-list").flex_1().flex_col().overflow_y_scroll().children(rows).into_any_element()
        };

        let focus = self.focus_handle.clone();
        div().id("ports-view").track_focus(&focus).flex_1().flex_col().min_h_0().child(form).child(body)
    }
}

/// The Open in Browser action (openExternalUrl, PortsView.tsx:70): the OS
/// opener on `http://<addr>/`, reveal_in_file_manager's spawn shape.
fn open_in_browser(addr: &str) {
    let url = format!("http://{addr}/");
    let spawned = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(&url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(&url).spawn()
    };
    if let Err(e) = spawned {
        tracing::warn!("could not open {url}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_port_accepts_only_real_ports() {
        assert_eq!(parse_port("3000"), Some(3000));
        assert_eq!(parse_port(" 80 "), Some(80));
        assert_eq!(parse_port("0"), None);
        assert_eq!(parse_port("65536"), None);
        assert_eq!(parse_port(""), None);
        assert_eq!(parse_port("abc"), None);
        assert_eq!(parse_port("-1"), None);
    }

    #[test]
    fn labels_round_trip_the_registry_key() {
        let p = ForwardedPort { remote_port: 4444, local_port: 5000, host: Some("selenium".into()) };
        assert_eq!(remote_label(&p), "selenium:4444");
        assert_eq!(address(&p), "localhost:5000");
        assert_eq!(parse_remote("selenium:4444"), (Some("selenium".into()), 4444));
        assert_eq!(parse_remote("3000"), (None, 3000));
    }
}
