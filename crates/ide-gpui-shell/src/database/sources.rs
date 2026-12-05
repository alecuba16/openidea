//! Data source model + connect state machine, the store.ts subset B7 owns
//! (sources list :505, connect :944, disconnect :957, transactions
//! :2657/:2698). GPUI-free; the tree pane drives it through `fetch`-shaped
//! bridges on the host runtime. SQLite/Postgres/MySQL subset — JDBC driver
//! dialogs defer to a follow-on (plan B7 ruling).

use ide_db::{DataSource, DbDriver};
use std::collections::HashSet;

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
