//! Data source model + connect state machine, the store.ts subset B7 owns
//! (sources list :505, connect :944, disconnect :957, transactions
//! :2657/:2698). GPUI-free; the tree pane drives it through `fetch`-shaped
//! bridges on the host runtime. SQLite/Postgres/MySQL subset — JDBC driver
//! dialogs live in [`super::drivers`].

use ide_db::source::{DbDuckLake, DbDuckLakeKind};
use ide_db::{DataSource, DbDriver};
use std::collections::HashSet;
use std::path::Path;

/// hosts.ts' `windows` flag: Windows paths normalise to `/` separators
/// (SourceDialog.tsx:225-229).
const IS_WINDOWS: bool = cfg!(windows);

/// Connection targets, model.ts:349 `splitTarget` (backend
/// `ide_db::split_target`): a data source id for its configured database, or
/// `<id>:<database>` for another database of the same server.
pub fn split_target(target: &str) -> (&str, Option<&str>) {
    ide_db::split_target(target)
}

/// model.ts:358 `targetOf`: the target of `database` of data source `id`;
/// the connected one is the data source itself.
pub fn target_of(id: &str, database: Option<&str>, current: Option<&str>) -> String {
    match database {
        Some(db) if Some(db) != current && !db.is_empty() => format!("{id}:{db}"),
        _ => id.to_owned(),
    }
}

/// store.ts:1049 `listsDatabases`: PostgreSQL, SQL Server and Snowflake data
/// sources show their server's databases (the tree's extra level).
pub fn lists_databases(source: &DataSource) -> bool {
    matches!(source.driver, DbDriver::Postgres | DbDriver::SqlServer | DbDriver::Snowflake)
        && !source.options.single_database
}

/// store.ts:448 `connectedTargets`: targets of data source `id` that are
/// connected, in the connected set's iteration order (a Vec here).
pub fn connected_targets<'a>(connected: impl IntoIterator<Item = &'a str>, id: &str) -> Vec<String> {
    connected.into_iter().filter(|t| split_target(t).0 == id).map(|t| t.to_owned()).collect()
}

/// store.ts:441 `targetLabel`: `name` or `name: database` for messages.
pub fn target_label(sources: &[DataSource], target: &str) -> String {
    let (id, database) = split_target(target);
    let name = sources.iter().find(|s| s.id == id).map(|s| s.name.as_str()).unwrap_or(target);
    match database {
        Some(db) => format!("{name}: {db}"),
        None => name.to_owned(),
    }
}

/// absoluteDatabaseFile, SourceDialog.tsx:220-231: `file` stands as-is when
/// absolute, otherwise it resolves under `root` (null when it cannot).
/// Windows drive-relative paths stay null: they depend on the working
/// directory.
pub fn absolute_database_file(file: &str, root: Option<&Path>) -> Option<String> {
    let normalized = if IS_WINDOWS { file.replace('\\', "/") } else { file.to_owned() };
    if path_is_absolute(&normalized) {
        return Some(normalized);
    }
    // Windows drive-relative (`C:x`) and current-drive (`/x`) paths depend on
    // the process's working directory (SourceDialog.tsx:228).
    if IS_WINDOWS && (normalized.starts_with('/') || normalized.split_once(':').is_some()) {
        return None;
    }
    let root = root?;
    let directory =
        if IS_WINDOWS { root.to_string_lossy().replace('\\', "/") } else { root.to_string_lossy().into_owned() };
    Some(format!("{}/{}", directory.trim_end_matches('/'), normalized))
}

fn path_is_absolute(path: &str) -> bool {
    if IS_WINDOWS {
        // Drive-absolute `C:/…`; a leading `/` alone is current-drive relative.
        path.len() >= 3
            && path.as_bytes().first().is_some_and(|c| c.is_ascii_alphabetic())
            && path.as_bytes().get(1) == Some(&b':')
            && matches!(path.as_bytes().get(2), Some(b'/'))
    } else {
        path.starts_with('/')
    }
}

/// duckLakePath, SourceDialog.tsx:233-238: blank, control characters, UNC
/// (`//`) and leading-backslash paths reject; otherwise absolute, or
/// project-relative when `project_relative`.
pub fn duck_lake_path(path: &str, root: Option<&Path>, project_relative: bool) -> Option<String> {
    if path.trim().is_empty() || path.contains(['\0', '\r', '\n']) || path.starts_with("//") || path.starts_with('\\') {
        return None;
    }
    let normalized = if IS_WINDOWS { path.replace('\\', "/") } else { path.to_owned() };
    if path_is_absolute(&normalized) {
        return Some(normalized);
    }
    if project_relative && root.is_some() && !path.contains(':') {
        return absolute_database_file(path, root);
    }
    None
}

/// createLake's catalog path, SourceDialog.tsx:1089: the directory plus
/// `catalog.ducklake`.
pub fn catalog_path(directory: &str) -> String {
    format!("{}/catalog.ducklake", directory.trim_end_matches('/'))
}

/// createLake's result patch, SourceDialog.tsx:1090: a file-kind DuckLake
/// without a data path.
pub fn new_file_lake(directory: &str) -> DbDuckLake {
    DbDuckLake { kind: DbDuckLakeKind::File, value: catalog_path(directory), data_path: None }
}

/// Pure sources + connection state, the `useDatabase` slice B7 reads
/// (store.ts:224 `connected`, :283 `manualCommit`). Host results fold in
/// through `seed_sources`; connect/disconnect outcomes through
/// [`SourceStore::set_connected`] / [`SourceStore::set_disconnected`].
#[derive(Debug, Default)]
pub struct SourceStore {
    sources: Vec<DataSource>,
    /// Connected targets (see `splitTarget`), store.ts:224.
    connected: HashSet<String>,
    /// Data sources in manual-commit mode, store.ts:283.
    manual_commit: HashSet<String>,
    /// Targets with an open transaction (`consolePendingTx` +
    /// `pendingTx` collapsed to one B7-level set).
    pending_tx: HashSet<String>,
    loaded: bool,
    error: Option<String>,
}

impl SourceStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// `db_sources` + `db_connected` folded together (loadSources,
    /// store.ts:513): targets whose data source vanished drop out of the
    /// connected set (:537-539).
    pub fn seed_sources(&mut self, sources: Vec<DataSource>, connected: Vec<String>) {
        self.error = None;
        self.loaded = true;
        let ids: HashSet<&str> = sources.iter().map(|s| s.id.as_str()).collect();
        self.connected.retain(|t| ids.contains(split_target(t).0));
        for target in connected {
            if ids.contains(split_target(&target).0) {
                self.connected.insert(target);
            }
        }
        self.sources = sources;
    }

    /// loadSources' error path (store.ts:548): still loaded, the tree shows
    /// what it had.
    pub fn seed_error(&mut self, message: String) {
        self.loaded = true;
        self.error = Some(message);
    }

    pub fn sources(&self) -> &[DataSource] {
        &self.sources
    }

    pub fn source(&self, id: &str) -> Option<&DataSource> {
        self.sources.iter().find(|s| s.id == id)
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The connected target set, for iteration and uitest asserts.
    pub fn connected(&self) -> &HashSet<String> {
        &self.connected
    }

    /// store.ts:928: a target entering `connected` fresh applies the source's
    /// connect defaults (`applyConnectDefaults`, :899).
    pub fn set_connected(&mut self, target: &str) {
        let fresh = !self.connected.contains(target);
        if fresh {
            self.connected.insert(target.to_owned());
            self.apply_connect_defaults(target);
        }
    }

    /// applyConnectDefaults, store.ts:899: a manual-transaction data source's
    /// targets start in manual commit mode once connected (ClickHouse and
    /// JDBC excluded there; this slice has neither in the driver subset, the
    /// check keeps the parity shape).
    fn apply_connect_defaults(&mut self, target: &str) {
        let id = split_target(target).0.to_owned();
        let manual = self.source(&id).is_some_and(|s| {
            !matches!(s.driver, DbDriver::Clickhouse | DbDriver::Jdbc)
                && s.options.transaction == ide_db::DbTxMode::Manual
        }) && !self.manual_commit.contains(&id);
        if manual {
            self.manual_commit.insert(id);
        }
    }

    /// disconnect, store.ts:957: a data source id drops all its databases'
    /// targets plus itself; a database target drops only itself.
    pub fn set_disconnected(&mut self, target: &str) {
        let (_, database) = split_target(target);
        let drop: Vec<String> = match database {
            Some(_) => vec![target.to_owned()],
            None => {
                let mut targets = connected_targets(self.connected.iter().map(|s| s.as_str()), target);
                targets.push(target.to_owned());
                targets
            }
        };
        for t in drop {
            self.connected.remove(&t);
            self.pending_tx.remove(&t);
        }
        if database.is_none() {
            // A data source's manual flag dies with its last target
            // (setManualCommit's state is per source id, disconnect forgets
            // all its caches, store.ts:975 forget(id)).
            let any = self.connected.iter().any(|t| split_target(t).0 == target);
            if !any {
                self.manual_commit.remove(target);
            }
        }
    }

    pub fn is_connected(&self, target: &str) -> bool {
        self.connected.contains(target)
    }

    /// Whether any target of data source `id` is connected (the tree's live
    /// dot, DatabaseView.tsx:743).
    pub fn source_connected(&self, id: &str) -> bool {
        self.connected.iter().any(|t| split_target(t).0 == id)
    }

    /// setManualCommit, store.ts:2698: toggling a connected target's manual
    /// mode; going manual to auto with a pending transaction asks the
    /// finish-transaction caller first (the dialog is the tree pane's job,
    /// this returns the conflict).
    pub fn set_manual_commit(&mut self, target: &str, manual: bool) -> Result<(), ManualCommitConflict> {
        let id = split_target(target).0.to_owned();
        if manual {
            self.manual_commit.insert(id);
            Ok(())
        } else if self.pending_tx.contains(&id) {
            Err(ManualCommitConflict { target: target.to_owned() })
        } else {
            self.manual_commit.remove(&id);
            Ok(())
        }
    }

    pub fn is_manual_commit(&self, id: &str) -> bool {
        self.manual_commit.contains(id)
    }

    /// finishTransaction, store.ts:2657: commit or roll back, the pending
    /// flag clears only on success (the host op's result drives that call).
    pub fn transaction_finished(&mut self, id: &str, committed: bool) {
        let _ = committed;
        self.pending_tx.remove(id);
    }

    /// Marks `id` as having an open transaction (`setPending`, store.ts:2645).
    pub fn set_pending(&mut self, id: &str, pending: bool) {
        if pending {
            self.pending_tx.insert(id.to_owned());
        } else {
            self.pending_tx.remove(id);
        }
    }

    pub fn is_pending(&self, id: &str) -> bool {
        self.pending_tx.contains(id)
    }
}

/// setManualCommit's auto-with-pending case: the caller must resolve the open
/// transaction (askEndTransaction, store.ts:2672) before the flag clears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManualCommitConflict {
    pub target: String,
}

/// Host-op bridges, GPUI-free async fns the pane spawns on the host runtime
/// (ops/mod.rs:160 ruling: host ops never await on GPUI's executor). All
/// mirror the store.ts call sites cited per fn.
pub mod ops {
    use ide_core::IdeResult;
    use ide_db::DataSource;
    use ide_gpui::platform::window::WindowRegistry;
    use ide_host::Host;
    use ide_host::ops::db as db_ops;
    use std::sync::Arc;

    /// `db_save_sources`, the dialog Save path (store.ts:843's save).
    pub async fn save_sources(host: &Arc<Host>, sources: Vec<DataSource>) -> IdeResult<()> {
        db_ops::db_save_sources(host, WindowRegistry::MAIN, sources).await
    }

    /// `db_test`, Test Connection (SourceDialog's `test`, the server version
    /// string is the dialog's success message).
    pub async fn test(
        host: &Arc<Host>,
        source: DataSource,
        password: Option<String>,
        ssh_secret: Option<String>,
    ) -> IdeResult<String> {
        db_ops::db_test(host, WindowRegistry::MAIN, source, password, ssh_secret).await
    }

    /// `db_test_tunnel`, Test SSH Tunnel (SourceDialog's SSH/SSL tab).
    pub async fn test_tunnel(host: &Arc<Host>, source: DataSource, ssh_secret: Option<String>) -> IdeResult<String> {
        db_ops::db_test_tunnel(host, WindowRegistry::MAIN, source, ssh_secret).await
    }

    /// `db_connect`, connect (:944 `connect`).
    pub async fn connect(host: &Arc<Host>, target: String) -> IdeResult<()> {
        db_ops::db_connect(host, WindowRegistry::MAIN, target).await
    }

    /// `db_disconnect` with `whole_source: null` (disconnect, store.ts:973 —
    /// the external-tunnel whole-source branch is the JDBC slice's, deferred).
    pub async fn disconnect(host: &Arc<Host>, target: String) -> IdeResult<()> {
        db_ops::db_disconnect(host, WindowRegistry::MAIN, target, None).await
    }

    /// `db_set_manual_commit` (setManualCommit, store.ts:2716).
    pub async fn set_manual_commit(host: &Arc<Host>, target: String, manual: bool) -> IdeResult<()> {
        db_ops::db_set_manual_commit(host, WindowRegistry::MAIN, target, manual).await
    }

    /// `db_finish_transaction` (finishTransaction, store.ts:2673).
    pub async fn finish_transaction(host: &Arc<Host>, target: String, commit: bool) -> IdeResult<()> {
        db_ops::db_finish_transaction(host, WindowRegistry::MAIN, target, commit).await
    }

    /// `db_set_ssh_secret`, the dialog's secret hand-off (store.ts:734, the
    /// SSH prompt's direct path, Dialogs.tsx:92).
    pub async fn set_ssh_secret(host: &Arc<Host>, id: String, secret: Option<String>, save: bool) -> IdeResult<()> {
        db_ops::db_set_ssh_secret(host, WindowRegistry::MAIN, id, secret, save).await
    }

    /// `db_trust_ssh_host` (trustAndRetry, SourceDialog.tsx:999).
    pub async fn trust_ssh_host(host: &Arc<Host>, id: String) -> IdeResult<()> {
        db_ops::db_trust_ssh_host(host, WindowRegistry::MAIN, id).await
    }

    /// `db_set_password` (saveSource, store.ts:733).
    pub async fn set_password(host: &Arc<Host>, id: String, password: Option<String>, save: bool) -> IdeResult<()> {
        db_ops::db_set_password(host, WindowRegistry::MAIN, id, password, save).await
    }

    /// `db_approve_ducklake_source` (save, SourceDialog.tsx:1011).
    pub async fn approve_ducklake_source(host: &Arc<Host>, source: DataSource) -> IdeResult<()> {
        db_ops::db_approve_ducklake_source(host, WindowRegistry::MAIN, source)
    }

    /// `db_approve_jdbc_source` (save, SourceDialog.tsx:1012).
    pub async fn approve_jdbc_source(host: &Arc<Host>, source: DataSource) -> IdeResult<()> {
        db_ops::db_approve_jdbc_source(host, WindowRegistry::MAIN, source)
    }

    /// `db_create_ducklake` (createLake, SourceDialog.tsx:1091).
    pub async fn create_ducklake(host: &Arc<Host>, jdbc_driver: String, directory: String) -> IdeResult<()> {
        db_ops::db_create_ducklake(host, WindowRegistry::MAIN, jdbc_driver, directory).await
    }
}

/// save_sources' edit model (the `db_save_sources` call every source dialog
/// ends with): replace-all with id uniqueness and id+name validation, the
/// backend's own `write` checks (source.rs:769-771) mirrored client-side so
/// an invalid save never round-trips.
#[derive(Debug, Default)]
pub struct SourcesEdit {
    sources: Vec<DataSource>,
}

impl SourcesEdit {
    pub fn new(sources: Vec<DataSource>) -> Self {
        Self { sources }
    }

    pub fn sources(&self) -> &[DataSource] {
        &self.sources
    }

    /// Upserts one source by id (a dialog's Save).
    pub fn upsert(&mut self, source: DataSource) -> Result<(), &'static str> {
        if source.id.is_empty() || source.name.trim().is_empty() {
            return Err("every data source needs an id and a name");
        }
        match self.sources.iter_mut().find(|s| s.id == source.id) {
            Some(existing) => *existing = source,
            None => self.sources.push(source),
        }
        Ok(())
    }

    /// Drops `id`; its connected targets die with it (a deleted source is
    /// not in the next `seed_sources` round either).
    pub fn remove(&mut self, id: &str) {
        self.sources.retain(|s| s.id != id);
    }
}

/// What the dialog's Save sends per secret, saveSource's
/// `undefined`/`null`/string convention (store.ts:707-708).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Secret {
    /// `undefined`: keep what the host has.
    Keep,
    /// `null`: forget it.
    Forget,
    /// Store this one.
    Set(String),
}

impl Secret {
    /// The `db_set_password`/`db_set_ssh_secret` argument: `None` means "no
    /// op" only for Keep; Forget and Set both round-trip.
    fn as_call(&self) -> Option<Option<String>> {
        match self {
            Secret::Keep => None,
            Secret::Forget => Some(None),
            Secret::Set(s) => Some(Some(s.clone())),
        }
    }
}

/// The save path saveSource runs, store.ts:707-742: approvals first
/// (SourceDialog.tsx:1011-1012), then `db_save_sources`, then the secrets,
/// then a reload. Each step is an op call the pane spawns; the model orders
/// them and gates the second secret on the save flags.
#[derive(Debug, Default)]
pub struct SaveFlow {
    /// The DuckLake source needing `db_approve_ducklake_source`
    /// (SourceDialog.tsx:1011).
    pub ducklake: bool,
    /// A non-global JDBC source needing `db_approve_jdbc_source`
    /// (SourceDialog.tsx:1012).
    pub jdbc: bool,
}

impl SaveFlow {
    /// SourceDialog.tsx:1011-1012: which approvals `source` needs (DuckLake
    /// wins over JDBC; global JDBC sources skip theirs).
    pub fn for_source(source: &DataSource) -> Self {
        Self {
            ducklake: source.duck_lake.is_some(),
            jdbc: source.duck_lake.is_none() && source.driver == DbDriver::Jdbc && !source.global,
        }
    }

    /// The host calls in saveSource's order (store.ts:727-735): approvals,
    /// save, password, ssh secret. `None` entries mean "no call".
    pub fn calls(&self, source: &DataSource, password: &Secret, ssh_secret: &Secret, ssh_used: bool) -> Vec<SaveCall> {
        let mut calls = Vec::new();
        if self.ducklake {
            calls.push(SaveCall::ApproveDucklake);
        } else if self.jdbc {
            calls.push(SaveCall::ApproveJdbc);
        }
        calls.push(SaveCall::SaveSources);
        if let Some(p) = password.as_call() {
            calls.push(SaveCall::SetPassword(p, source.save_password));
        }
        // store.ts:734: the ssh secret rides on `ssh.saveSecret`; the dialog
        // passes no secret when the tunnel is off (SourceDialog.tsx:1002).
        if ssh_used && let Some(s) = ssh_secret.as_call() {
            calls.push(SaveCall::SetSshSecret(s, source.ssh.as_ref().is_some_and(|ssh| ssh.save_secret)));
        }
        calls.push(SaveCall::Reload);
        calls
    }
}

/// One host call of [`SaveFlow::calls`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveCall {
    ApproveDucklake,
    ApproveJdbc,
    SaveSources,
    SetPassword(Option<String>, bool),
    SetSshSecret(Option<String>, bool),
    /// loadSources, store.ts:739.
    Reload,
}

/// The trust prompt's error classification, connectRemedy (model.ts): what
/// a failed connect/test offers besides the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectRemedy {
    /// "Unknown SSH host key": offer `db_trust_ssh_host` then retry
    /// (trustAndRetry, SourceDialog.tsx:998-1001).
    TrustHostKey,
    /// The SSH password / key passphrase prompt.
    SshSecret,
    /// The database password prompt.
    Password,
}

/// connectRemedy (model.ts:12, imported at SourceDialog.tsx:37): `None`
/// when the error has no remedy.
pub fn connect_remedy(kind: ide_core::error::ErrorKind, message: &str, ssh_open_ssh: bool) -> Option<ConnectRemedy> {
    if message.starts_with("Unknown SSH host key") {
        return Some(ConnectRemedy::TrustHostKey);
    }
    if kind != ide_core::error::ErrorKind::PermissionDenied {
        return None;
    }
    if message.starts_with("SSH host key ") && message.contains(" has changed") {
        return None;
    }
    if message.starts_with("SSH password required")
        || message.starts_with("SSH key passphrase required")
        || message.starts_with("cannot decrypt SSH key")
    {
        return Some(ConnectRemedy::SshSecret);
    }
    if message.starts_with("SSH authentication failed") {
        // With OpenSSH config + agent there is nothing to type unless a key
        // is encrypted.
        return (!ssh_open_ssh).then_some(ConnectRemedy::SshSecret);
    }
    Some(ConnectRemedy::Password)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::IpcPath;
    use std::path::PathBuf;

    fn sqlite(id: &str, name: &str, file: &str) -> DataSource {
        DataSource {
            id: id.into(),
            name: name.into(),
            driver: DbDriver::Sqlite,
            file: Some(IpcPath::from(PathBuf::from(file))),
            ..Default::default()
        }
    }

    fn postgres(id: &str, name: &str) -> DataSource {
        DataSource {
            id: id.into(),
            name: name.into(),
            driver: DbDriver::Postgres,
            host: "localhost".into(),
            ..Default::default()
        }
    }

    #[test]
    fn split_target_matches_backend() {
        assert_eq!(split_target("pg"), ("pg", None));
        assert_eq!(split_target("pg:app"), ("pg", Some("app")));
        assert_eq!(split_target("pg:"), ("pg", None));
        assert_eq!(target_of("pg", Some("app"), Some("app")), "pg");
        assert_eq!(target_of("pg", Some("app"), None), "pg:app");
        assert_eq!(target_of("pg", None, None), "pg");
    }

    #[test]
    fn seed_sources_keeps_live_targets_only() {
        let mut store = SourceStore::new();
        store.seed_sources(vec![sqlite("s1", "One", "one.db"), postgres("pg", "Pg")], vec!["pg".into(), "s1".into()]);
        assert!(store.loaded());
        assert_eq!(store.sources().len(), 2);
        assert!(store.is_connected("pg"));
        assert!(store.is_connected("s1"));
        // A target whose source vanished drops out (:537-539); a live source
        // keeps its connected target across the reseed.
        store.seed_sources(vec![sqlite("s1", "One", "one.db")], vec!["s1".into(), "pg:gone".into()]);
        assert!(store.is_connected("s1"));
        assert!(!store.is_connected("pg"));
        assert!(!store.is_connected("pg:gone"), "a dropped source's target dies with it");
    }

    #[test]
    fn connect_marks_fresh_and_applies_manual_default() {
        let mut store = SourceStore::new();
        let mut pg = postgres("pg", "Pg");
        pg.options.transaction = ide_db::DbTxMode::Manual;
        store.seed_sources(vec![pg], vec![]);
        store.set_connected("pg");
        assert!(store.is_connected("pg"));
        assert!(store.is_manual_commit("pg"), "manual data source starts in manual commit (:899)");
        // Re-connect is not fresh: defaults do not run again, but the flag
        // stays.
        store.set_connected("pg");
        assert!(store.is_manual_commit("pg"));
    }

    #[test]
    fn auto_source_connects_without_manual_flag() {
        let mut store = SourceStore::new();
        store.seed_sources(vec![postgres("pg", "Pg")], vec![]);
        store.set_connected("pg");
        assert!(!store.is_manual_commit("pg"));
    }

    #[test]
    fn disconnect_source_drops_database_targets() {
        let mut store = SourceStore::new();
        store.seed_sources(vec![postgres("pg", "Pg")], vec![]);
        store.set_connected("pg");
        store.set_connected("pg:other");
        assert!(store.is_connected("pg:other"));
        store.set_disconnected("pg");
        assert!(!store.is_connected("pg"));
        assert!(!store.is_connected("pg:other"), "a source id disconnects all its databases (:957)");
    }

    #[test]
    fn disconnect_database_target_keeps_source() {
        let mut store = SourceStore::new();
        store.seed_sources(vec![postgres("pg", "Pg")], vec![]);
        store.set_connected("pg");
        store.set_connected("pg:other");
        store.set_disconnected("pg:other");
        assert!(store.is_connected("pg"), "the source's own target stays");
        assert!(!store.is_connected("pg:other"));
    }

    #[test]
    fn source_connected_any_target() {
        let mut store = SourceStore::new();
        store.seed_sources(vec![postgres("pg", "Pg")], vec![]);
        assert!(!store.source_connected("pg"));
        store.set_connected("pg:other");
        assert!(store.source_connected("pg"), "the tree's live dot is any-target (:743)");
    }

    #[test]
    fn manual_commit_conflict_on_auto_with_pending() {
        let mut store = SourceStore::new();
        store.seed_sources(vec![postgres("pg", "Pg")], vec![]);
        store.set_connected("pg");
        store.set_manual_commit("pg", true).unwrap();
        store.set_pending("pg", true);
        let err = store.set_manual_commit("pg", false).unwrap_err();
        assert_eq!(err.target, "pg");
        // finishTransaction clears the pending flag, then auto passes.
        store.transaction_finished("pg", true);
        store.set_manual_commit("pg", false).unwrap();
        assert!(!store.is_manual_commit("pg"));
    }

    #[test]
    fn target_label_composes_name_and_database() {
        let store = SourceStore::new();
        let sources = store.sources().to_vec();
        assert_eq!(target_label(&sources, "unknown"), "unknown");
        let sources = vec![postgres("pg", "Production")];
        assert_eq!(target_label(&sources, "pg"), "Production");
        assert_eq!(target_label(&sources, "pg:app"), "Production: app");
    }

    #[test]
    fn lists_databases_drivers() {
        assert!(lists_databases(&postgres("pg", "Pg")));
        let mut single = postgres("pg", "Pg");
        single.options.single_database = true;
        assert!(!lists_databases(&single));
        assert!(!lists_databases(&sqlite("s", "S", "s.db")));
    }

    #[test]
    fn edit_upsert_validates_and_replaces() {
        let mut edit = SourcesEdit::new(vec![sqlite("s1", "One", "one.db")]);
        let bad = sqlite("", "NoId", "x.db");
        assert!(edit.upsert(bad).is_err(), "empty id rejected (source.rs:770)");
        let renamed = sqlite("s1", "Renamed", "one.db");
        edit.upsert(renamed.clone()).unwrap();
        assert_eq!(edit.sources(), &[renamed]);
        edit.upsert(sqlite("s2", "Two", "two.db")).unwrap();
        assert_eq!(edit.sources().len(), 2);
        edit.remove("s1");
        assert_eq!(edit.sources().len(), 1);
        assert_eq!(edit.sources()[0].id, "s2");
    }

    #[test]
    fn absolute_database_file_resolves_under_root() {
        let root = Path::new("/proj");
        assert_eq!(absolute_database_file("/abs/x.db", Some(root)), Some("/abs/x.db".into()));
        assert_eq!(absolute_database_file("x.db", Some(root)), Some("/proj/x.db".into()));
        assert_eq!(
            absolute_database_file("", Some(root)),
            Some("/proj/".into()),
            "blank path joins like TS (:224 trims only in duckLakePath)"
        );
        assert_eq!(absolute_database_file("x.db", None), None);
    }

    #[test]
    fn duck_lake_path_rejects_and_resolves() {
        let root = Path::new("/proj");
        assert_eq!(duck_lake_path("  ", Some(root), false), None);
        assert_eq!(duck_lake_path("a\nb", Some(root), false), None);
        assert_eq!(duck_lake_path("//unc", Some(root), false), None);
        assert_eq!(duck_lake_path("\\\\srv", Some(root), false), None);
        assert_eq!(duck_lake_path("/abs/lake", Some(root), false), Some("/abs/lake".into()));
        assert_eq!(duck_lake_path("lake", Some(root), true), Some("/proj/lake".into()));
        assert_eq!(duck_lake_path("lake", Some(root), false), None, "relative only with projectRelative");
        assert_eq!(duck_lake_path("lake", None, true), None, "no root, no resolution");
    }

    #[test]
    fn catalog_path_and_lake_patch() {
        assert_eq!(catalog_path("/proj/lakes/one"), "/proj/lakes/one/catalog.ducklake");
        assert_eq!(catalog_path("/x/"), "/x/catalog.ducklake", "trailing slashes fold (:1089)");
        let lake = new_file_lake("/proj/lakes/one");
        assert_eq!(lake.kind, ide_db::DbDuckLakeKind::File);
        assert_eq!(lake.value, "/proj/lakes/one/catalog.ducklake");
        assert_eq!(lake.data_path, None);
    }

    #[test]
    fn save_flow_approvals_and_secrets() {
        let mut lake = postgres("lake", "Lake");
        lake.duck_lake = Some(new_file_lake("/proj/lakes/one"));
        let flow = SaveFlow::for_source(&lake);
        assert!(flow.ducklake && !flow.jdbc, "DuckLake wins over JDBC (:1011-1012)");
        assert_eq!(
            flow.calls(&lake, &Secret::Keep, &Secret::Keep, false),
            vec![SaveCall::ApproveDucklake, SaveCall::SaveSources, SaveCall::Reload]
        );

        let mut jdbc = postgres("j", "J");
        jdbc.driver = DbDriver::Jdbc;
        let flow = SaveFlow::for_source(&jdbc);
        assert!(flow.jdbc, "non-global JDBC approves (:1012)");
        jdbc.global = true;
        assert!(!SaveFlow::for_source(&jdbc).jdbc, "global skips (:1012)");

        let mut pg = postgres("pg", "Pg");
        pg.save_password = true;
        pg.ssh = Some(ide_db::source::DbSsh { enabled: true, save_secret: false, ..Default::default() });
        let flow = SaveFlow::for_source(&pg);
        let calls = flow.calls(&pg, &Secret::Set("pw".into()), &Secret::Set("sec".into()), true);
        assert_eq!(
            calls,
            vec![
                SaveCall::SaveSources,
                SaveCall::SetPassword(Some("pw".into()), true),
                SaveCall::SetSshSecret(Some("sec".into()), false),
                SaveCall::Reload,
            ]
        );
        let calls = flow.calls(&pg, &Secret::Set("pw".into()), &Secret::Set("sec".into()), false);
        assert!(
            !calls.contains(&SaveCall::SetSshSecret(Some("sec".into()), false)),
            "tunnel off passes no ssh secret (:1002)"
        );
    }

    #[test]
    fn connect_remedy_classification() {
        use ide_core::error::ErrorKind as K;
        assert_eq!(
            connect_remedy(K::InvalidInput, "Unknown SSH host key AA:BB", false),
            Some(ConnectRemedy::TrustHostKey)
        );
        assert_eq!(connect_remedy(K::PermissionDenied, "SSH host key AA has changed", false), None);
        assert_eq!(connect_remedy(K::PermissionDenied, "SSH password required", false), Some(ConnectRemedy::SshSecret));
        assert_eq!(
            connect_remedy(K::PermissionDenied, "cannot decrypt SSH key", false),
            Some(ConnectRemedy::SshSecret)
        );
        assert_eq!(
            connect_remedy(K::PermissionDenied, "SSH authentication failed", false),
            Some(ConnectRemedy::SshSecret)
        );
        assert_eq!(
            connect_remedy(K::PermissionDenied, "SSH authentication failed", true),
            None,
            "openSsh has nothing to type"
        );
        assert_eq!(
            connect_remedy(K::PermissionDenied, "password authentication failed", false),
            Some(ConnectRemedy::Password)
        );
        assert_eq!(connect_remedy(K::TimedOut, "password authentication failed", false), None);
    }

    #[test]
    fn save_round_trip_through_toml() {
        // The gate fixture's round trip: what db_save_sources writes,
        // db_sources reads back (ide_db::source::save/load over
        // `.openidea/data-sources.toml`).
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let source = sqlite("fx", "Fixture", "sample.db");
        ide_db::source::save(&root, std::slice::from_ref(&source)).unwrap();
        assert_eq!(ide_db::source::load(&root).unwrap(), vec![source]);
    }
}
