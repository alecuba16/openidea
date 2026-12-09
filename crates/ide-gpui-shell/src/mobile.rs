//! Phones paired with this desktop over iroh (`ide_pair`), the port of the
//! TS app's src-tauri/src/mobile.rs. The TS surface is four desktop
//! commands (mobile_pair / mobile_cancel_pairing / mobile_devices /
//! mobile_device_remove); the gpui shell runs its backend in-process with
//! no Tauri command path, so the same operations live here as async
//! functions the Pair dialog calls directly, and `Mobile::sink` plugs the
//! phone's windows into the host's `sink_for` chain like the TS
//! `AppState.sink` does.
//!
//! A connected phone is a remote development client of this desktop's
//! backend: its windows (`mobile-<device>-...`) open projects on the
//! shared [`ide_host::Host`] through `ide_host::rpc::serve_scoped`, their
//! events go back over the phone's connection, and it can name no other
//! window. Agent tasks, database connections and repositories are the
//! desktop's own, so the phone sees what the desktop has. When the phone
//! disconnects its projects close.
//!
//! The listener starts when the user pairs a phone, and at start-up once
//! one is paired.

use ide_core::{IdeError, IdeEvent, IdeResult};
use ide_host::catalogue::TrustClass;
use ide_host::rpc::{self, Dispatcher};
use ide_language::LanguageInfo;
use ide_pair::{Device, DeviceStore, Listener, Session, SessionHandler, scope_for, scope_of};
use ide_workspace::RecentProjects;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::OnceCell;

/// How long a pairing code stays valid.
pub const TICKET_TTL: Duration = Duration::from_secs(300);
/// The desktop's recent projects, which the phone lists as its own.
const PROJECTS_COMMAND: &str = "recent_projects";
/// Commands after which a phone's project is recorded in the recent projects.
const RECORDED_COMMANDS: [&str; 1] = ["open_project"];

/// A pairing code to show as a QR code (TS mobile.rs `MobilePairing`).
#[derive(Clone, Debug, serde::Serialize)]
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
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileDevice {
    pub id: String,
    pub name: String,
    /// Milliseconds since the Unix epoch.
    pub paired_at_ms: f64,
    pub online: bool,
}

impl MobileDevice {
    /// The dialog row's shape: `listener.devices()` (or the store with
    /// `online: false`) mapped to the UI type. Pure, unit-testable.
    pub fn of(device: Device, online: bool) -> Self {
        Self { id: device.id, name: device.name, paired_at_ms: device.paired_at as f64 * 1000.0, online }
    }
}

/// The app's single `Mobile`, shared between the boot worker (the host's
/// `sink_for` chain) and the Shell (the Pair dialog); the TS counterpart
/// lives in `AppState.mobile`.
static SHARED: OnceLock<Arc<Mobile>> = OnceLock::new();

/// Installs the app's `Mobile` (the boot worker, before the Host exists).
pub fn set_shared(mobile: Arc<Mobile>) {
    let _ = SHARED.set(mobile);
}

/// The app's `Mobile`, when the boot installed it.
pub fn shared() -> Option<Arc<Mobile>> {
    SHARED.get().cloned()
}

/// The port counterpart of the TS app's `Mobile` (src-tauri/state.rs's
/// `mobile` field): the pairing endpoint and the connected phones.
pub struct Mobile {
    key_file: PathBuf,
    devices_file: PathBuf,
    /// The connection of each connected device, by scope.
    peers: Mutex<HashMap<String, Arc<OnceLock<ide_jsonrpc::Peer>>>>,
    listener: OnceCell<Listener>,
}

impl Mobile {
    pub fn new(config_dir: &Path, data_dir: &Path) -> Self {
        Self {
            key_file: data_dir.join("mobile").join("endpoint.key"),
            devices_file: config_dir.join("mobile-devices.json"),
            peers: Mutex::default(),
            listener: OnceCell::new(),
        }
    }

    /// Whether a phone has been paired, so the listener should run from start-up.
    pub fn has_devices(&self) -> bool {
        !DeviceStore::load(&self.devices_file).is_empty()
    }

    /// The event sink of a phone's window (its device's connection);
    /// `None` for a desktop window.
    pub fn sink(&self, window: &str) -> Option<ide_core::SharedSink> {
        let scope = scope_of(window)?;
        let peer = self.peers.lock().entry(scope.to_owned()).or_default().clone();
        Some(rpc::event_sink(peer, Some(window.to_owned())))
    }

    /// Starts accepting paired phones in the background (the TS
    /// `start_if_paired`); a no-op when none is paired.
    pub fn start_if_paired(self: &Arc<Self>, host: &Arc<ide_host::Host>) {
        if !self.has_devices() {
            return;
        }
        let mobile = self.clone();
        let host = host.clone();
        tokio::spawn(async move {
            if let Err(e) = mobile.listener(&host).await {
                tracing::warn!("cannot accept paired phones: {}", e.message);
            }
        });
    }

    async fn listener(self: &Arc<Self>, host: &Arc<ide_host::Host>) -> IdeResult<&Listener> {
        let init_host = host.clone();
        let result = self
            .listener
            .get_or_try_init(|| async {
                let endpoint =
                    ide_pair::bind_desktop(&self.key_file).await.map_err(|e| IdeError::internal(e.to_string()))?;
                let store = DeviceStore::load(&self.devices_file);
                let mobile = self.clone();
                let handler: SessionHandler =
                    Arc::new(move |session| Box::pin(serve(mobile.clone(), init_host.clone(), session)));
                let on_change: Arc<dyn Fn() + Send + Sync> =
                    Arc::new(|| ide_gpui::platform::ipc::emit_to_main(IdeEvent::MobileDevicesChanged));
                tracing::info!(id = %endpoint.id(), "accepting paired phones");
                Ok::<_, IdeError>(Listener::start(endpoint, store, desktop_name(), handler, on_change))
            })
            .await;
        match result {
            Ok(listener) => Ok(listener),
            Err(e) => Err(e.clone()),
        }
    }

    /// Starts accepting phones and gives the pairing code: the current one
    /// while it works, else a new one (TS `mobile_pair`).
    pub async fn pair(self: &Arc<Self>, host: &Arc<ide_host::Host>) -> IdeResult<MobilePairing> {
        let listener = self.listener(host).await?;
        let (ticket, left) = listener.ticket(TICKET_TTL).await;
        let text = ticket.encode();
        let qr = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::L)
            .map_err(|e| IdeError::internal(e.to_string()))?;
        let qr_svg = qr.render::<qrcode::render::svg::Color>().quiet_zone(true).min_dimensions(240, 240).build();
        Ok(MobilePairing { ticket: text, qr_svg, expires_in_secs: left.as_secs() as u32, desktop: ticket.desktop })
    }

    /// Stops the current pairing code from pairing anything (TS
    /// `mobile_cancel_pairing`).
    pub fn cancel_pairing(&self) {
        if let Some(listener) = self.listener.get() {
            listener.cancel_pairing();
        }
    }

    /// The paired phones, each with whether it is connected now (TS
    /// `mobile_devices`).
    pub fn devices(&self) -> Vec<MobileDevice> {
        match self.listener.get() {
            Some(listener) => listener.devices().into_iter().map(|(d, online)| MobileDevice::of(d, online)).collect(),
            None => {
                DeviceStore::load(&self.devices_file).list().into_iter().map(|d| MobileDevice::of(d, false)).collect()
            }
        }
    }

    /// Forgets a paired phone and drops its connection; it has to pair
    /// again (TS `mobile_device_remove`).
    pub fn remove_device(&self, id: &str) -> IdeResult<()> {
        let removed = match self.listener.get() {
            Some(listener) => listener.remove(id)?,
            None => DeviceStore::load(&self.devices_file).remove(id)?,
        };
        if removed && self.listener.get().is_none() {
            ide_gpui::platform::ipc::emit_to_main(IdeEvent::MobileDevicesChanged);
        }
        Ok(())
    }
}

/// This desktop's name, as the phone shows it (TS `desktop_name`).
pub fn desktop_name() -> String {
    whoami::devicename().ok().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "OpenIDEA".into())
}

/// Serves one connected phone until it disconnects, then closes its
/// projects (TS mobile.rs `serve`).
async fn serve(mobile: Arc<Mobile>, host: Arc<ide_host::Host>, session: Session) {
    let scope = scope_for(&session.device.id);
    let peer = Arc::new(OnceLock::new());
    mobile.peers.lock().insert(scope.clone(), peer.clone());
    let mut dispatcher = Dispatcher::standard();
    dispatcher.add("languages", TrustClass::Always, |c| async move {
        Ok(c.host.languages.all().iter().map(LanguageInfo::from).collect::<Vec<_>>())
    });
    let recording_host = host.clone();
    dispatcher.add(PROJECTS_COMMAND, TrustClass::Always, move |_| {
        let host = recording_host.clone();
        async move {
            let recent = tokio::task::spawn_blocking(move || RecentProjects::load(&host.config_dir).list_live())
                .await
                .map_err(|e| IdeError::internal(e.to_string()))?;
            Ok(recent)
        }
    });
    // Projects a phone opens are recent projects of this desktop too, as
    // the desktop's own windows record them (TS `serve`'s `after` chain;
    // the shell's own record_recent_open covers its windows, the phone's
    // projects ride this hook when the command runs).
    for command in RECORDED_COMMANDS {
        dispatcher.after(command, move |host, window| {
            if let Ok(project) = host.project(window)
                && !project.light
                && let Err(e) = ide_host::ops::project::record_recent(&RecentProjects::load(&host.config_dir), &project)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_rows_carry_epoch_millis_and_online_state() {
        let device = Device { id: "abc".into(), name: "Pixel".into(), paired_at: 1_700_000_000 };
        let row = MobileDevice::of(device, true);
        assert_eq!(row.id, "abc");
        assert_eq!(row.name, "Pixel");
        assert_eq!(row.paired_at_ms, 1_700_000_000_000.0);
        assert!(row.online);
        assert!(!MobileDevice::of(Device { id: "abc".into(), name: "Pixel".into(), paired_at: 0 }, false).online);
    }

    #[test]
    fn scopes_name_only_their_own_windows() {
        assert_eq!(scope_for("1234567890abcdef"), "mobile-1234567890ab-");
        assert_eq!(scope_of("mobile-1234567890ab-main"), Some("mobile-1234567890ab-"));
        assert_eq!(scope_of("main"), None);
    }
}
