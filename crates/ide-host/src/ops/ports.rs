//! Port forwarding of a remote host (`Tools › SSH Configurations`) to the machine the
//! project runs on: a served client cannot reach the SSH host directly, so it asks the
//! host to forward the port and serve it through the web server (`/api/port/...`).

use crate::Host;
use ide_command::command;
use ide_core::{IdeError, IdeResult};
use ide_ssh::Tunnel;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;
use tokio::sync::Mutex;

/// A remote port forwarded to `local_port` on the project host, by SSH configuration.
/// Distinct from `remote_dev`'s `ForwardedPort`: that one carries the dev container host and
/// is the desktop's, this one is what the host serves a remote client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HostForwardedPort {
    /// The SSH configuration the port belongs to.
    pub config: String,
    pub remote_port: u16,
    pub local_port: u16,
}

/// One open forward: its tunnel and the port the `/api/port/<n>` proxy serves from.
struct Forward {
    port: HostForwardedPort,
    tunnel: Tunnel,
}

/// The ports this host forwards, keyed by `(configuration, remote_port)`: a second forward
/// of the same pair returns the first one's port instead of opening another tunnel.
#[derive(Default)]
pub struct PortForwards(Mutex<BTreeMap<(String, u16), Forward>>);

impl PortForwards {
    /// The local port a forwarded remote port's traffic goes to.
    pub(crate) async fn local_port(&self, remote_port: u16) -> Option<u16> {
        self.0
            .lock()
            .await
            .values()
            .find(|f| f.port.remote_port == remote_port && !f.tunnel.is_closed())
            .map(|f| f.port.local_port)
    }

    /// Test seam: registers a forward through an in-process SSH tunnel (ide-ssh's
    /// `testing` feature), like [`ports_forward`] does through the configured host.
    #[cfg(test)]
    pub(crate) async fn insert_for_test(&self, config: &str, remote_port: u16, target_port: u16) -> HostForwardedPort {
        let tunnel = tunnel_to(target_port).await;
        let port = HostForwardedPort { config: config.to_owned(), remote_port, local_port: tunnel.port() };
        self.0.lock().await.insert((config.to_owned(), remote_port), Forward { port: port.clone(), tunnel });
        port
    }
}

/// What is forwarded for this window's project, ordered by configuration then port.
#[command(trust = trusted)]
pub async fn ports_forwarded(host: &Host, window: &str) -> IdeResult<Vec<HostForwardedPort>> {
    host.require_trust(window)?;
    let mut ports: Vec<HostForwardedPort> =
        host.port_forwards.0.lock().await.values().map(|f| f.port.clone()).collect();
    ports.sort_by(|a, b| (&a.config, a.remote_port).cmp(&(&b.config, b.remote_port)));
    Ok(ports)
}

/// Forwards `localhost:<remote_port>` of the SSH host of configuration `config` to a local
/// port of this machine, keeping the remote port number when it is free locally. Nothing
/// needs to listen on the remote port yet: connections are opened per use, so a service
/// may start after the forward.
#[command(trust = trusted)]
pub async fn ports_forward(
    host: &Host,
    window: &str,
    config: String,
    remote_port: u16,
) -> IdeResult<HostForwardedPort> {
    host.require_trust(window)?;
    if remote_port == 0 {
        return Err(IdeError::invalid("port must be between 1 and 65535"));
    }
    let mut forwards = host.port_forwards.0.lock().await;
    if let Some(existing) = forwards.get(&(config.clone(), remote_port)).filter(|f| !f.tunnel.is_closed()) {
        return Ok(existing.port.clone());
    }
    let session = host.ssh.session(&config).await?;
    let tunnel = Tunnel::listen_on(session, Some(remote_port), "localhost", remote_port).await?;
    let port = HostForwardedPort { config, remote_port, local_port: tunnel.port() };
    forwards.insert((port.config.clone(), remote_port), Forward { port: port.clone(), tunnel });
    Ok(port)
}

/// Stops forwarding `remote_port`; stopping one that is not forwarded is a no-op (a
/// closed window or a tunnel that died on its own can be stopped again).
#[command(trust = trusted)]
pub async fn ports_stop(host: &Host, window: &str, remote_port: u16) -> IdeResult<()> {
    host.require_trust(window)?;
    let mut forwards = host.port_forwards.0.lock().await;
    let keys: Vec<(String, u16)> =
        forwards.iter().filter(|(_, f)| f.port.remote_port == remote_port).map(|(k, _)| k.clone()).collect();
    for key in keys {
        let Some(forward) = forwards.remove(&key) else { continue };
        // Closing also drops the SSH session when nothing else holds it (a terminal, a transfer).
        forward.tunnel.close().await;
        host.ssh.release(&key.0);
    }
    Ok(())
}

ide_command::domain!(
    ports:
    ports_forward,
    ports_forwarded,
    ports_stop,
);

/// A tunnel to `127.0.0.1:<target_port>` over an in-process SSH server: enough for tests
/// that exercise the bookkeeping or the `/api/port` proxy without a configured host.
#[cfg(test)]
pub(crate) async fn tunnel_to(target_port: u16) -> Tunnel {
    use ide_core::remote_settings::{SshAuth, SshConfiguration};
    use std::sync::Arc;

    let base = tempfile::tempdir().unwrap();
    let ssh = ide_ssh::SshManager::with_files(
        base.path().join("secrets.json"),
        ide_ssh::SshFiles { known_hosts: base.path().join("known_hosts"), config: None },
    );
    let server_port = ide_ssh::testing::sshd(base.path().join("server"), Arc::new(|_| (String::new(), 0))).await;
    ssh.set_configs(vec![SshConfiguration {
        id: "box".into(),
        host: "127.0.0.1".into(),
        port: Some(server_port),
        user: "dev".into(),
        auth: SshAuth::Password,
        save_secret: true,
        ..Default::default()
    }]);
    ide_ssh::secrets::testing::use_memory_store();
    ssh.set_secret("box", Some("secret".into()), true).unwrap();
    assert!(ssh.session("box").await.is_err(), "the host key is unknown first");
    ssh.trust_host("box").await.unwrap();
    let session = ssh.session("box").await.unwrap();
    Tunnel::listen(session, "127.0.0.1", target_port).await.unwrap()
}

#[cfg(test)]
mod tests {
    use crate::{Host, HostConfig};
    use ide_core::error::ErrorKind;
    use std::path::Path;

    fn trusted_host(base: &Path) -> Host {
        let host = Host::new(HostConfig { local_data_dir: base.join("local"), ..HostConfig::for_test(base) });
        let root = base.join("project");
        std::fs::create_dir(&root).unwrap();
        host.open_project("main", &root).unwrap();
        host
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn forwarded_starts_empty_and_stopping_an_unknown_port_is_a_no_op() {
        let temp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(temp.path()).unwrap();
        let host = trusted_host(&base);
        host.set_project_trust(&base.join("project"), true, false).await.unwrap();

        assert!(super::ports_forwarded(&host, "main").await.unwrap().is_empty());
        super::ports_stop(&host, "main", 9999).await.unwrap();
        assert!(super::ports_forwarded(&host, "main").await.unwrap().is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn forwarding_without_an_ssh_configuration_fails_with_not_found() {
        let temp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(temp.path()).unwrap();
        let host = trusted_host(&base);
        host.set_project_trust(&base.join("project"), true, false).await.unwrap();

        let error = super::ports_forward(&host, "main", "missing".into(), 8080).await.unwrap_err();
        assert_eq!((error.kind, error.message.as_str()), (ErrorKind::NotFound, "no SSH configuration missing"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn forwarded_lists_a_registered_port_and_stop_removes_it() {
        let temp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(temp.path()).unwrap();
        let host = trusted_host(&base);
        host.set_project_trust(&base.join("project"), true, false).await.unwrap();

        let port = host.port_forwards.insert_for_test("box", 8080, 1).await;
        assert_eq!(super::ports_forwarded(&host, "main").await.unwrap(), vec![port.clone()]);
        assert_eq!(host.port_forwards.local_port(8080).await, Some(port.local_port));

        super::ports_stop(&host, "main", 8080).await.unwrap();
        assert!(super::ports_forwarded(&host, "main").await.unwrap().is_empty());
        assert_eq!(host.port_forwards.local_port(8080).await, None);
    }
}
