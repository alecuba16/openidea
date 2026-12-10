//! Embedded web IDE server: starts/stops `ide_host::web_server` in this
//! process (the port of src-tauri's web_server.rs; the GPUI shell has no
//! src-tauri, so the desktop's server manager lives here).

use crate::web_server::{self, RunningWebServer, WebCredentials, WebServerConfig};
use ide_core::settings::{WebServerSettings, WebServerStatus};
use ide_core::{IdeError, IdeResult};
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Clone, Default)]
pub struct DesktopWebServer {
    running: Arc<Mutex<Option<RunningWebServer>>>,
    error: Arc<Mutex<Option<String>>>,
    /// Guards start against check-then-act races across the launch await.
    starting: Arc<AtomicBool>,
    /// A stop that arrived while `starting` was up; `start_at` applies it before returning.
    stop_requested: Arc<AtomicBool>,
}

/// Delays `launch` in tests so a stop can arrive while a start is observably in flight.
#[cfg(test)]
static TEST_SLOW_START: AtomicBool = AtomicBool::new(false);

impl DesktopWebServer {
    pub fn is_running(&self) -> bool {
        self.running.lock().is_some()
    }

    pub fn status(&self) -> WebServerStatus {
        let running = self.running.lock();
        let addr = running.as_ref().map(|r| r.addr);
        let host = addr.map(|a| display_host(a.ip()).to_owned());
        WebServerStatus {
            running: addr.is_some(),
            port: addr.map(|a| a.port()),
            url: addr.map(|a| format!("http://{}/", display_host(a.ip()))),
            host,
            error: self.error.lock().clone(),
        }
    }

    /// Starts the embedded server from `settings`. Idempotent: starting an already running
    /// server returns its current status without touching it.
    pub async fn start(&self, settings: &WebServerSettings, base: &Path) -> IdeResult<WebServerStatus> {
        self.start_at(settings, base, &web_server::default_web_dir()).await
    }

    /// [`Self::start`] with an explicit web assets directory.
    pub async fn start_at(
        &self,
        settings: &WebServerSettings,
        base: &Path,
        web_dir: &Path,
    ) -> IdeResult<WebServerStatus> {
        if self.is_running() || self.starting.swap(true, Ordering::SeqCst) {
            return Ok(self.status());
        }
        let result = self.launch(settings, base, web_dir).await;
        self.starting.store(false, Ordering::SeqCst);
        if self.apply_pending_stop().await {
            return Ok(self.status());
        }
        result
    }

    /// Applies a stop requested while a start was in flight, so it cannot be lost.
    /// Returns whether a stop had been requested.
    async fn apply_pending_stop(&self) -> bool {
        if !self.stop_requested.swap(false, Ordering::SeqCst) {
            return false;
        }
        let server = self.running.lock().take();
        if let Some(server) = server {
            server.shutdown().await;
            *self.error.lock() = None;
            tracing::info!("embedded web server stopped (stop requested during start)");
        }
        true
    }

    /// The launch itself; the caller clears `starting` on every exit path.
    async fn launch(&self, settings: &WebServerSettings, base: &Path, web_dir: &Path) -> IdeResult<WebServerStatus> {
        #[cfg(test)]
        if TEST_SLOW_START.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        if !web_dir.join("index.html").is_file() {
            let message = format!(
                "built web UI assets not found at {} (build the frontend with `pnpm build` or set OPENIDEA_WEB_DIR)",
                web_dir.display()
            );
            *self.error.lock() = Some(message.clone());
            return Err(IdeError::invalid(message));
        }
        let config = Self::config(settings, web_dir.to_owned());
        match web_server::start(config, base.to_owned()).await {
            Ok(server) => {
                *self.error.lock() = None;
                tracing::info!("embedded web server listening on http://{}", server.addr);
                *self.running.lock() = Some(server);
                Ok(self.status())
            }
            Err(e) => {
                *self.error.lock() = Some(e.to_string());
                Err(e)
            }
        }
    }

    /// Stops the embedded server. Idempotent: stopping when not running is fine. A stop
    /// that arrives while a start is in flight is recorded and applied by the start before
    /// it returns; the wait is bounded so this always returns.
    pub async fn stop(&self) -> IdeResult<()> {
        if self.starting.load(Ordering::SeqCst) {
            self.stop_requested.store(true, Ordering::SeqCst);
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while self.starting.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            // Start finished (or is about to apply the stop itself): the flag must not leak
            // into a future start. A timed-out wait leaves it for `start_at` to apply.
            if !self.starting.load(Ordering::SeqCst) {
                self.stop_requested.store(false, Ordering::SeqCst);
            }
        } else {
            self.stop_requested.store(false, Ordering::SeqCst);
        }
        // Bind first: an `if let` scrutinee temporary would hold the guard across the await.
        let server = self.running.lock().take();
        if let Some(server) = server {
            server.shutdown().await;
            *self.error.lock() = None;
            tracing::info!("embedded web server stopped");
        }
        Ok(())
    }

    /// Synchronous stop for the quit path: the process is exiting, so shutdown is bounded
    /// and a timeout is logged and survived rather than blocking exit.
    pub fn stop_within(&self, runtime: &tokio::runtime::Handle, timeout: Duration) {
        if self.starting.load(Ordering::SeqCst) {
            self.stop_requested.store(true, Ordering::SeqCst);
            let deadline = std::time::Instant::now() + Duration::from_secs(1);
            while self.starting.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if !self.starting.load(Ordering::SeqCst) {
                self.stop_requested.store(false, Ordering::SeqCst);
            }
        } else {
            self.stop_requested.store(false, Ordering::SeqCst);
        }
        if let Some(server) = self.running.lock().take() {
            // Bounded: quit must not hang on a stuck shutdown; the runtime drops with the process.
            if runtime.block_on(async { tokio::time::timeout(timeout, server.shutdown()).await }).is_err() {
                tracing::warn!("embedded web server did not stop within {}s", timeout.as_secs());
            }
        }
    }

    /// The config for the embedded server: sign-in credentials from settings, plus a
    /// token. Both paths (sign-in form and `?token=`/Bearer) authenticate against the
    /// token; a per-run random token is generated when none is configured. `OPENIDEA_HOST` /
    /// `OPENIDEA_PORT` override the settings, matching the standalone server's chain.
    fn config(settings: &WebServerSettings, web_dir: PathBuf) -> WebServerConfig {
        if let Ok(raw) = std::env::var("OPENIDEA_PORT")
            && !raw.trim().is_empty()
            && raw.trim().parse::<u16>().is_err()
        {
            tracing::warn!("invalid OPENIDEA_PORT value {raw:?}; using the configured port");
        }
        WebServerConfig {
            host: settings.host_effective(),
            port: settings.port_effective(),
            base_path: None,
            web_dir,
            project: None,
            trust_project: false,
            auth_token: Some(if settings.token.is_empty() {
                web_server::generate_token()
            } else {
                settings.token.clone()
            }),
            credentials: WebCredentials {
                username: settings.username_or_default().into(),
                password: settings.password_or_default().into(),
            },
        }
    }
}

/// The host a browser should open: unspecified interfaces (`0.0.0.0`) are reached via
/// `localhost`, like `web_server::run` displays them.
fn display_host(ip: std::net::IpAddr) -> String {
    if ip.is_unspecified() { "localhost".into() } else { ip.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> WebServerSettings {
        WebServerSettings::default()
    }

    #[test]
    fn config_uses_defaults_when_settings_are_empty() {
        // env is process-global: only one env-touching test runs at a time
        unsafe {
            std::env::remove_var("OPENIDEA_HOST");
            std::env::remove_var("OPENIDEA_PORT");
        }
        let config = DesktopWebServer::config(&settings(), PathBuf::from("dist"));
        assert_eq!(config.host, "127.0.0.1");
        assert_eq!(config.port, 8787);
        assert!(config.auth_token.is_some());
        assert_eq!(config.credentials.username, "user");
        assert_eq!(config.credentials.password, "user");
        assert_eq!(config.project, None);
        assert!(!config.trust_project);
        assert_eq!(config.web_dir, PathBuf::from("dist"));
    }

    #[test]
    fn config_honors_custom_settings() {
        unsafe {
            std::env::remove_var("OPENIDEA_HOST");
            std::env::remove_var("OPENIDEA_PORT");
        }
        let mut s = settings();
        s.username = "alice".into();
        s.password = "secret".into();
        s.token = "tok-1".into();
        s.port = Some(9999);
        s.host = Some("0.0.0.0".into());
        let config = DesktopWebServer::config(&s, PathBuf::from("web"));
        assert_eq!(config.host, "0.0.0.0");
        assert_eq!(config.port, 9999);
        assert_eq!(config.auth_token.as_deref(), Some("tok-1"));
        assert_eq!(config.credentials.username, "alice");
        assert_eq!(config.credentials.password, "secret");
    }

    #[test]
    fn config_honors_env_host_and_port() {
        // env is process-global: only one env-touching test runs at a time
        unsafe {
            std::env::set_var("OPENIDEA_HOST", "0.0.0.1");
            std::env::set_var("OPENIDEA_PORT", "9998");
        }
        let config = DesktopWebServer::config(&settings(), PathBuf::from("dist"));
        unsafe {
            std::env::remove_var("OPENIDEA_HOST");
            std::env::remove_var("OPENIDEA_PORT");
        }
        assert_eq!(config.host, "0.0.0.1");
        assert_eq!(config.port, 9998);
    }

    #[test]
    fn display_host_maps_unspecified_to_localhost() {
        assert_eq!(display_host(std::net::IpAddr::from([0, 0, 0, 0])), "localhost");
        assert_eq!(display_host(std::net::IpAddr::from([127, 0, 0, 1])), "127.0.0.1");
    }

    #[tokio::test]
    async fn stop_when_not_running_is_ok() {
        let server = DesktopWebServer::default();
        server.stop().await.unwrap();
        assert!(!server.is_running());
        assert_eq!(server.status(), WebServerStatus::default());
    }

    #[tokio::test]
    async fn stop_during_start_stops_the_server() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("home");
        let web_dir = tmp.path().join("dist");
        std::fs::create_dir_all(&web_dir).unwrap();
        std::fs::write(web_dir.join("index.html"), "<!doctype html><html><head></head><body></body></html>").unwrap();
        let server = DesktopWebServer::default();
        let mut s = settings();
        s.port = Some(0);

        TEST_SLOW_START.store(true, Ordering::SeqCst);
        let starter = tokio::spawn({
            let server = server.clone();
            let s = s.clone();
            let base = base.clone();
            let web_dir = web_dir.to_owned();
            async move { server.start_at(&s, &base, &web_dir).await }
        });
        // The slow launch keeps `starting` up long enough for the stop to land inside it.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !server.starting.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(server.starting.load(Ordering::SeqCst), "start must still be in flight");
        server.stop().await.unwrap();
        TEST_SLOW_START.store(false, Ordering::SeqCst);

        let status = starter.await.unwrap().unwrap();
        assert!(!status.running, "a stop during start must not leave the server running");
        assert!(!server.is_running());
        assert!(server.running.lock().is_none());
        assert!(!server.stop_requested.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn embedded_path_with_empty_settings_token_requires_auth() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("home");
        let web_dir = tmp.path().join("dist");
        std::fs::create_dir_all(&web_dir).unwrap();
        std::fs::write(web_dir.join("index.html"), "<!doctype html><html><head></head><body></body></html>").unwrap();

        let mut s = settings();
        s.token = String::new();
        s.username = "alice".into();
        s.password = "secret".into();
        s.port = Some(0);
        let config = DesktopWebServer::config(&s, web_dir.clone());
        // An empty settings token still yields a generated per-run token.
        assert!(config.auth_token.is_some());
        assert_ne!(config.auth_token.as_deref(), Some(""));

        let server = web_server::start(config, base).await.unwrap();
        server.shutdown().await;
    }
}
