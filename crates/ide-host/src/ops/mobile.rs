//! Phones paired with this desktop over iroh (`ide_pair`): the port of the
//! TS app's src-tauri/src/mobile.rs. The TS surface is four desktop commands
//! (mobile_pair / mobile_cancel_pairing / mobile_devices /
//! mobile_device_remove), declared there with `#[desktop_command]`; the
//! GPUI shell has no src-tauri, so the same operations are `#[command]`s on
//! the host here, answered in-process and by `openidea-server` alike. A
//! connected phone is a remote development client of this backend: its
//! windows (`mobile-<device>-...`) open projects on the shared
//! [`crate::Host`] through `rpc::serve_scoped`, their events go back over
//! the phone's connection, and it can name no other window.
//!
//! The listener starts when the user pairs a phone, and at start-up once
//! one is paired.

use crate::rpc::{self, Dispatcher};
use crate::{Host, SinkFactory};
use ide_command::command;
use ide_core::{IdeError, IdeEvent, IdeResult};
use ide_pair::{DeviceStore, Listener, Session, SessionHandler, scope_for};
use serde::Serialize;
use specta::Type;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;
use tokio::sync::OnceCell;

/// How long a pairing code stays valid (TS mobile.rs `TICKET_TTL`).
const TICKET_TTL: Duration = Duration::from_secs(300);
/// The desktop's recent projects, which the phone lists as its own (TS `PROJECTS_COMMAND`).
const PROJECTS_COMMAND: &str = "recent_projects";
/// Commands after which a phone's project is recorded in the recent projects (TS `RECORDED_COMMANDS`).
const RECORDED_COMMANDS: [&str; 1] = ["open_project"];
/// Accept phones on the loopback interface only, without relays: for tests on one machine
/// (TS mobile.rs `LOOPBACK_ENV`).
const LOOPBACK_ENV: &str = "OPENIDEA_PAIR_LOOPBACK";

/// A pairing code to show as a QR code (TS mobile.rs `MobilePairing`).
#[derive(Clone, Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MobilePairing {
    /// What the QR code holds (`openidea-pair:...`).
    pub ticket: String,
    /// The QR code as an SVG document.
    pub qr_svg: String,
    pub expires_in_secs: u32,
    /// This desktop's name, as the phone shows it.
    pub desktop: String,
}

/// A paired phone (TS mobile.rs `MobileDevice`).
#[derive(Clone, Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MobileDevice {
    pub id: String,
    pub name: String,
    /// Milliseconds since the Unix epoch.
    pub paired_at_ms: f64,
    pub online: bool,
}

/// The desktop's pairing endpoint and the connected phones: the port of the
/// TS app's `Mobile` (src-tauri state.rs's `mobile` field), living on the
/// host because the GPUI shell runs its backend in-process.
pub struct Mobile {
    key_file: PathBuf,
    devices_file: PathBuf,
    /// The connection of each connected device, by scope (TS `peers`).
    peers: parking_lot::Mutex<std::collections::HashMap<String, Arc<OnceLock<ide_jsonrpc::Peer>>>>,
    listener: OnceCell<Listener>,
    /// The host serving the phones, once [`Mobile::serve`] installed it.
    serving: OnceLock<Weak<Host>>,
    /// The sink the UI reads `MobileDevicesChanged` from.
    sink: OnceLock<ide_core::SharedSink>,
}

impl Mobile {
    /// `Mobile::new(&config_dir, &data_dir)` (TS state.rs).
    pub fn new(config_dir: &Path, data_dir: &Path) -> Arc<Self> {
        Arc::new(Self {
            key_file: data_dir.join("mobile").join("endpoint.key"),
            devices_file: config_dir.join("mobile-devices.json"),
            peers: Default::default(),
            listener: OnceCell::new(),
            serving: OnceLock::new(),
            sink: OnceLock::new(),
        })
    }

    /// Serves phones with `host` from now on, and starts accepting them when one is
    /// paired: the host's `sink_for` chain asks [`Mobile::sink`] first, so a phone window's
    /// events go over its connection instead of the desktop's UI bus (the TS state.rs
    /// sink chain, state.rs:112-114).
    pub fn serve(self: &Arc<Self>, host: &Arc<Host>) {
        let chained: SinkFactory = {
            let mobile = self.clone();
            let inner = host.take_sink_for();
            Box::new(move |window: &str| {
                if let Some(sink) = mobile.sink(window) {
                    return sink;
                }
                inner(window)
            })
        };
        let _ = self.sink.set(host.install_mobile(self.clone(), chained));
        let _ = self.serving.set(Arc::downgrade(host));
        if self.has_devices() {
            let mobile = self.clone();
            host.runtime.spawn({
                let host = host.clone();
                async move {
                    if let Err(e) = mobile.listener(&host).await {
                        tracing::warn!("cannot accept paired phones: {}", e.message);
                    }
                }
            });
        }
    }

    /// Whether a phone has been paired, so the listener should run from start-up (TS
    /// `start_if_paired`'s guard).
    pub fn has_devices(&self) -> bool {
        match self.listener.get() {
            Some(listener) => listener.has_devices(),
            None => !DeviceStore::load(&self.devices_file).is_empty(),
        }
    }

    /// The event sink of a phone's window (its device's connection); `None` for a
    /// desktop window (TS `Mobile::sink`).
    pub fn sink(&self, window: &str) -> Option<ide_core::SharedSink> {
        let scope = ide_pair::scope_of(window)?;
        let peer = self.peers.lock().entry(scope.to_owned()).or_default().clone();
        Some(rpc::event_sink(peer, Some(window.to_owned())))
    }

    async fn listener(self: &Arc<Self>, host: &Arc<Host>) -> IdeResult<&Listener> {
        self.listener
            .get_or_try_init(|| async {
                let endpoint = if std::env::var_os(LOOPBACK_ENV).is_some() {
                    ide_pair::bind_desktop_loopback(&self.key_file).await
                } else {
                    let relays = ide_pair::configured_relays(&host.global_settings.effective().mobile.relay_urls);
                    ide_pair::bind_desktop(&self.key_file, &relays).await
                }
                .map_err(|e| IdeError::unavailable(e.to_string()))?;
                let store = DeviceStore::load(&self.devices_file);
                let mobile = self.clone();
                let handler: SessionHandler = Arc::new(move |session| Box::pin(serve(mobile.clone(), session)));
                let notifying = self.clone();
                let on_change = Arc::new(move || {
                    if let Some(sink) = notifying.sink.get() {
                        sink.emit(IdeEvent::MobileDevicesChanged);
                    }
                });
                tracing::info!(id = %endpoint.id(), "accepting paired phones");
                Ok(Listener::start(endpoint, store, desktop_name(), handler, on_change))
            })
            .await
            .map_err(|e: IdeError| e.clone())
    }

    /// Starts accepting phones and gives the pairing code: the current one
    /// while it works, else a new one (the `mobile_pair` body).
    pub async fn pair(self: &Arc<Self>, host: &Arc<Host>) -> IdeResult<MobilePairing> {
        let listener = self.listener(host).await?;
        let (ticket, left) = listener.ticket(TICKET_TTL).await;
        let text = ticket.encode();
        let qr = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::L)
            .map_err(|e| IdeError::internal(e.to_string()))?;
        let qr_svg = qr.render::<qrcode::render::svg::Color>().quiet_zone(true).min_dimensions(240, 240).build();
        Ok(MobilePairing { ticket: text, qr_svg, expires_in_secs: left.as_secs() as u32, desktop: ticket.desktop })
    }

    /// Stops the current pairing code from pairing anything (the
    /// `mobile_cancel_pairing` body).
    pub fn cancel_pairing(&self) {
        if let Some(listener) = self.listener.get() {
            listener.cancel_pairing();
        }
    }

    /// The paired phones, each with whether it is connected now (the
    /// `mobile_devices` body).
    pub fn devices(&self) -> Vec<MobileDevice> {
        match self.listener.get() {
            Some(listener) => listener.devices().into_iter().map(|(d, online)| row(d, online)).collect(),
            None => DeviceStore::load(&self.devices_file).list().into_iter().map(|d| row(d, false)).collect(),
        }
    }
    /// Forgets a paired phone and drops its connection; it has to pair again (the
    /// `mobile_device_remove` body, without the TS `revoke_on_hosts`: the host-side
    /// grants are the shared-project roadmap's).
    pub fn remove_device(&self, id: &str) -> IdeResult<()> {
        let removed = match self.listener.get() {
            Some(listener) => listener.remove(id)?,
            None => DeviceStore::load(&self.devices_file).remove(id)?,
        };
        if removed
            && self.listener.get().is_none()
            && let Some(sink) = self.sink.get()
        {
            sink.emit(IdeEvent::MobileDevicesChanged);
        }
        Ok(())
    }
}

/// The `mobile_devices` row of a paired device (TS mobile.rs's mapping to `MobileDevice`).
fn row(device: ide_pair::Device, online: bool) -> MobileDevice {
    MobileDevice { id: device.id, name: device.name, paired_at_ms: device.paired_at as f64 * 1000.0, online }
}

/// Serves one connected phone until it disconnects, then closes its projects
/// (TS mobile.rs `serve`, without its remote-project routing: that half rides
/// the desktop's remote-dev surface, which the shell reaches through the
/// host's own ops).
async fn serve(mobile: Arc<Mobile>, session: Session) {
    let Some(host) = mobile.serving.get().and_then(Weak::upgrade) else { return };
    let scope = scope_for(&session.device.id);
    let peer = Arc::new(OnceLock::new());
    mobile.peers.lock().insert(scope.clone(), peer.clone());
    let mut dispatcher = Dispatcher::standard();
    dispatcher.add(PROJECTS_COMMAND, crate::catalogue::TrustClass::Always, move |c| {
        let host = c.host.clone();
        async move {
            let recent =
                tokio::task::spawn_blocking(move || ide_workspace::RecentProjects::load(&host.config_dir).list_live())
                    .await
                    .map_err(|e| IdeError::internal(e.to_string()))?;
            Ok(recent)
        }
    });
    // Projects a phone opens are recent projects of this desktop too, as the desktop's own
    // windows record them (TS `serve`'s `after` chain).
    for command in RECORDED_COMMANDS {
        dispatcher.after(command, move |host, window| {
            if let Ok(project) = host.project(window)
                && !project.light
                && let Err(e) =
                    crate::ops::project::record_recent(&ide_workspace::RecentProjects::load(&host.config_dir), &project)
            {
                tracing::warn!("cannot record {}: {}", project.root.display(), e.message);
            }
        });
    }
    tracing::info!(device = %session.device.name, "phone connected");
    rpc::serve_scoped(host.clone(), dispatcher, peer.clone(), session.recv, session.send, Some(scope.clone())).await;
    tracing::info!(device = %session.device.name, "phone disconnected");
    {
        let mut peers = mobile.peers.lock();
        if peers.get(&scope).is_some_and(|p| Arc::ptr_eq(p, &peer)) {
            peers.remove(&scope);
        }
    }
    for window in host.windows() {
        if window.starts_with(&scope) {
            host.close_project_detached(&window);
        }
    }
}

/// This desktop's name, as the phone shows it (TS `desktop_name`).
fn desktop_name() -> String {
    whoami::devicename().ok().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "OpenIDEA".into())
}

/// Starts accepting phones and gives the pairing code: the current one while it works,
/// else a new one (PairDialog.tsx's `mobilePair`; TS mobile.rs, trust `outside_restricted`).
#[command(trust = outside_restricted)]
pub async fn mobile_pair(host: &Arc<Host>) -> IdeResult<MobilePairing> {
    host.mobile().pair(host).await
}

/// Stops the current pairing code from pairing anything (PairDialog.tsx's
/// `mobileCancelPairing`; TS mobile.rs, trust `always`).
#[command(trust = always)]
pub async fn mobile_cancel_pairing(host: &Arc<Host>) -> IdeResult<()> {
    host.mobile().cancel_pairing();
    Ok(())
}

/// The paired phones, each with whether it is connected now (PairDialog.tsx's
/// `mobileDevices`; TS mobile.rs, trust `always`).
#[command(trust = always)]
pub async fn mobile_devices(host: &Arc<Host>) -> IdeResult<Vec<MobileDevice>> {
    Ok(host.mobile().devices())
}

/// Forgets a paired phone and drops its connection; it has to pair again
/// (PairDialog.tsx's `mobileDeviceRemove`; TS mobile.rs, trust `outside_restricted`).
#[command(trust = outside_restricted)]
pub async fn mobile_device_remove(host: &Arc<Host>, id: String) -> IdeResult<()> {
    host.mobile().remove_device(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_rows_carry_epoch_millis_and_online_state() {
        let online = row(
            ide_pair::Device {
                id: "abc".into(),
                name: "Pixel".into(),
                paired_at: 1_700_000_000,
                role: ide_pair::PeerRole::Mobile,
                pairing_id: "pair".into(),
            },
            true,
        );
        assert_eq!(online.id, "abc");
        assert_eq!(online.name, "Pixel");
        assert_eq!(online.paired_at_ms, 1_700_000_000_000.0);
        assert!(online.online);
        let offline = row(
            ide_pair::Device {
                id: "abc".into(),
                name: "Pixel".into(),
                paired_at: 0,
                role: ide_pair::PeerRole::Mobile,
                pairing_id: "pair".into(),
            },
            false,
        );
        assert!(!offline.online);
    }
}

ide_command::domain!(mobile: mobile_cancel_pairing, mobile_device_remove, mobile_devices, mobile_pair);
