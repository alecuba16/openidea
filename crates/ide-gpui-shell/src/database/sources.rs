//! Data source model + connect state machine, the store.ts subset B7 owns
//! (sources list :505, connect :944, disconnect :957, transactions
//! :2657/:2698). GPUI-free; the tree pane drives it through `fetch`-shaped
//! bridges on the host runtime. SQLite/Postgres/MySQL subset — JDBC driver
//! dialogs live in [`super::drivers`].

use ide_db::source::{DbDuckLake, DbDuckLakeKind};
use ide_db::{DataSource, DbDriver};
use std::collections::{HashMap, HashSet};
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

/// One `<data-source>` of a JetBrains `options/dataSources.xml` mapped onto a
/// data source, jetbrainsDataSources.ts:11 `JetBrainsDataSourcesImport`.
#[derive(Clone, Debug, Default)]
pub struct JetBrainsDataSourcesImport {
    /// The sources to add, in the file's order.
    pub sources: Vec<DataSource>,
    /// Entries without usable connection details.
    pub skipped: u32,
}

/// The Database tool's data sources of a JetBrains IDE's `options/dataSources.xml`
/// (DataGrip, and every IDE with the Database tool): each `<data-source>` entry
/// becomes one of OpenIDEA's data sources, stored app-wide. Passwords, auth
/// providers and tunnels stay in JetBrains' own stores and are not migrated.
/// The optional `local_xml` (`options/dataSources.local.xml`) carries the user
/// name by entry UUID; `$USER_HOME$` in SQLite paths expands to `home`
/// (jetbrainsDataSources.ts:92 `expandPath`).
pub fn parse_jetbrains_data_sources(
    xml: Option<&str>,
    local_xml: Option<&str>,
    home: Option<&Path>,
) -> JetBrainsDataSourcesImport {
    let mut local_users: HashMap<String, String> = HashMap::new();
    if let Some(doc) = jetbrains::parse_xml(local_xml.unwrap_or(""))
        && let Some(root) = doc.first()
    {
        for el in jetbrains::data_source_elements(root, &["dataSourceStorageLocal"]) {
            if let Some(uuid) = el.attr("uuid").map(str::trim).filter(|u| !u.is_empty())
                && let Some(user) = jetbrains::source_user(el)
            {
                local_users.insert(uuid.to_ascii_lowercase(), user);
            }
        }
    }
    let mut out = JetBrainsDataSourcesImport::default();
    let Some(doc) = xml.and_then(jetbrains::parse_xml) else { return out };
    let Some(root) = doc.first() else { return out };
    for el in jetbrains::data_source_elements(root, &["dataSourceStorage", "DataSourceManagerImpl"]) {
        let Some(name) = el.attr("name").map(str::trim).filter(|n| !n.is_empty()) else {
            out.skipped += 1;
            continue;
        };
        let Some(url) = jetbrains::child_text(el, "jdbc-url") else {
            out.skipped += 1;
            continue;
        };
        let Some(mut source) = jetbrains::source_from_url(&url, el, home) else {
            out.skipped += 1;
            continue;
        };
        let uuid = el.attr("uuid").unwrap_or("").trim().to_ascii_lowercase();
        let user = local_users
            .get(&uuid)
            .cloned()
            .or_else(|| jetbrains::source_user(el))
            .unwrap_or_else(|| source.user.clone());
        source.id = if uuid.is_empty() { String::new() } else { format!("jetbrains-{uuid}") };
        source.name = name.to_owned();
        source.user = user;
        source.comment = jetbrains::child_text(el, "remarks").unwrap_or_default();
        source.global = true;
        out.sources.push(source);
    }
    out
}

/// Hand-parsed XML element: the ide-run import's `El` shape (import/jetbrains.rs:88),
/// with the text between its tags.
#[derive(Debug, Default)]
struct XmlElement {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<XmlElement>,
    text: String,
}

impl XmlElement {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    fn child(&self, name: &str) -> Option<&XmlElement> {
        self.children.iter().find(|c| c.name == name)
    }

    /// childText, jetbrainsDataSources.ts:67: the direct child's trimmed text, or None.
    fn child_text(&self, name: &str) -> Option<String> {
        self.child(name).map(|c| c.text.trim().to_owned()).filter(|t| !t.is_empty())
    }

    /// sourceUser, jetbrainsDataSources.ts:71: `user-name`, else a
    /// `<property name="user" value=…>` child.
    fn source_user(&self) -> Option<String> {
        if let Some(name) = self.child_text("user-name") {
            return Some(name);
        }
        self.child("properties")?.children.iter().find_map(|p| {
            (p.name == "property" && p.attr("name") == Some("user"))
                .then(|| p.attr("value").map(|v| v.trim().to_owned()))
                .flatten()
        })
    }
}

/// The hand-parsed XML subset the import reads (quick-xml is not a dependency
/// of the shell crate).
mod jetbrains {
    use super::{DataSource, XmlElement};
    use ide_core::IpcPath;
    use ide_db::source::parse_url;
    use ide_db::source::{DbDriver, DbProperty, DbSnowflake, DbSnowflakeAuth, DbSslMode};
    use std::path::{Path, PathBuf};

    /// A parsed document's root elements; a malformed file yields None
    /// (DOMParser's parsererror, jetbrainsDataSources.ts:86).
    pub fn parse_xml(xml: &str) -> Option<Vec<XmlElement>> {
        let mut out: Vec<XmlElement> = Vec::new();
        let mut stack: Vec<XmlElement> = Vec::new();
        let mut rest = xml;
        while !rest.is_empty() {
            let Some(open) = rest.find('<') else { break };
            if let Some(parent) = stack.last_mut() {
                parent.text.push_str(&unescape(&rest[..open]));
            }
            let after = &rest[open + 1..];
            if let Some(body) = after.strip_prefix("![CDATA[") {
                let end = body.find("]]>")?;
                if let Some(parent) = stack.last_mut() {
                    parent.text.push_str(&body[..end]);
                }
                rest = &body[end + 3..];
                continue;
            }
            if after.starts_with("!--") {
                let end = after.find("-->")?;
                rest = &after[end + 3..];
                continue;
            }
            if after.starts_with('?') || after.starts_with('!') {
                // `<?xml …?>` and `<!DOCTYPE …>`: nothing the import reads.
                let end = after.find('>')?;
                rest = &after[end + 1..];
                continue;
            }
            let end = after.find('>')?;
            let mut inner = &after[..end];
            rest = &after[end + 1..];
            let self_closing = inner.ends_with('/');
            if self_closing {
                inner = inner[..inner.len() - 1].trim_end();
            }
            if let Some(name) = inner.strip_prefix('/') {
                // A closing tag; unbalanced XML rejects the whole file.
                if stack.last()?.name != name.trim() {
                    return None;
                }
                let el = stack.pop()?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(el);
                } else {
                    out.push(el);
                }
                continue;
            }
            let (name, attrs) = parse_attrs(inner)?;
            let el = XmlElement { name, attrs, children: Vec::new(), text: String::new() };
            if self_closing {
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(el);
                } else {
                    out.push(el);
                }
            } else {
                stack.push(el);
            }
        }
        if !stack.is_empty() {
            return None;
        }
        Some(out)
    }

    /// Element attributes, values unescaped; quoted values may contain spaces.
    fn parse_attrs(inner: &str) -> Option<(String, Vec<(String, String)>)> {
        let mut attrs = Vec::new();
        let mut rest = inner.trim();
        let name_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let name = rest[..name_end].to_owned();
        rest = rest[name_end..].trim_start();
        while !rest.is_empty() {
            let eq = rest.find('=')?;
            let key = rest[..eq].trim_end();
            rest = rest[eq + 1..].trim_start();
            let quote = rest.chars().next()?;
            if quote != '"' && quote != '\'' {
                return None;
            }
            rest = &rest[1..];
            let vend = rest.find(quote)?;
            attrs.push((key.to_owned(), unescape(&rest[..vend])));
            rest = rest[vend + 1..].trim_start();
        }
        Some((name, attrs))
    }

    /// Decodes the entities DOMParser would (`&amp;`, `&lt;`, `&gt;`, `&quot;`,
    /// `&apos;` and the numeric forms); anything else is left as written.
    fn unescape(text: &str) -> String {
        if !text.contains('&') {
            return text.to_owned();
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(open) = rest.find('&') {
            out.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            let Some(end) = after.find(';') else {
                out.push('&');
                rest = after;
                continue;
            };
            let entity = &after[..end];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            match decoded {
                Some(decoded) => out.push(decoded),
                None => {
                    out.push('&');
                    out.push_str(entity);
                    out.push(';');
                }
            }
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        out
    }

    /// dataSourceElements (jetbrainsDataSources.ts:83): the `<data-source>`
    /// children of the named `<component>` elements.
    pub fn data_source_elements<'a>(root: &'a XmlElement, components: &[&str]) -> impl Iterator<Item = &'a XmlElement> {
        root.children
            .iter()
            .filter(|c| c.name == "component" && c.attr("name").is_some_and(|n| components.contains(&n)))
            .flat_map(|c| c.children.iter())
            .filter(|c| c.name == "data-source")
    }

    pub fn child_text(el: &XmlElement, tag: &str) -> Option<String> {
        el.child_text(tag)
    }

    pub fn source_user(el: &XmlElement) -> Option<String> {
        el.source_user()
    }

    /// One mapped `<data-source>` (jetbrainsDataSources.ts:147): SQLite keeps
    /// its file, other URLs map through `parsed_source` (model.ts:463
    /// `parseSourceUrl`), and what neither can parse keeps its URL for manual
    /// configuration (:150). `None` skips the entry.
    pub fn source_from_url(url: &str, el: &XmlElement, home: Option<&Path>) -> Option<DataSource> {
        let url = url.trim();
        let lowered = url.to_ascii_lowercase();
        let sqlite_path = ["jdbc:sqlite3:", "jdbc:sqlite:", "sqlite3:", "sqlite:"]
            .into_iter()
            .find_map(|prefix| lowered.strip_prefix(prefix).map(|_| &url[prefix.len()..]));
        if let Some(path) = sqlite_path {
            let (file, read_only) = sqlite_source(path, child_text(el, "working-dir").as_deref(), home)?;
            let mut source = blank();
            source.driver = DbDriver::Sqlite;
            source.file = Some(IpcPath::from(PathBuf::from(file)));
            source.read_only = read_only;
            return Some(source);
        }
        if url.starts_with("jdbc:duckdb:") {
            // parseSourceUrl's DuckDB prefix; a URL with line breaks is not
            // accepted there either and stays URL-only without the vendor.
            let mut source = url_only(url);
            if !url.contains(['\r', '\n']) {
                source.vendor = "duckdb".into();
            }
            return Some(source);
        }
        parsed_source(url).or_else(|| Some(url_only(url)))
    }

    /// parseSourceUrl (model.ts:463) for the non-SQLite schemes: a URL without
    /// a vendor OpenIDEA knows returns None, so the entry keeps its URL.
    fn parsed_source(url: &str) -> Option<DataSource> {
        let parsed = parse_url(url).ok()?;
        let driver = parsed.driver?;
        if driver == DbDriver::Sqlite || parsed.port == Some(0) {
            return None;
        }
        let lowered = url.to_ascii_lowercase();
        let scheme = lowered.strip_prefix("jdbc:").unwrap_or(&lowered).split(':').next().unwrap_or("");
        // vendorOfScheme (vendors.ts:183): a URL without a vendor OpenIDEA
        // knows is not parsed either (model.ts:482).
        let id = SCHEMES.iter().find(|(s, _)| *s == scheme).map(|(_, id)| *id)?;
        let mut source = blank();
        source.driver = driver;
        if id != driver_id(driver) {
            source.vendor = id.to_owned();
        }
        source.host = parsed.host;
        source.port = parsed.port;
        source.database = parsed.database;
        source.user = parsed.user;
        for (k, v) in parsed.params {
            match k.to_ascii_lowercase().as_str() {
                "sslmode" | "ssl-mode" => source.ssl = ssl_mode(&v).unwrap_or(source.ssl),
                "sslrootcert" | "ssl-ca" => source.ssl_ca_file = v,
                "sslcert" | "ssl-cert" => source.ssl_cert_file = v,
                "sslkey" | "ssl-key" => source.ssl_key_file = v,
                key => {
                    if driver == DbDriver::Snowflake && snowflake_parameter(&mut source, key, &v) {
                        continue;
                    }
                    source.properties.push(DbProperty { name: k, value: v });
                }
            }
        }
        // ClickHouse URL schemes carry the transport's TLS (model.ts:536-539).
        if driver == DbDriver::Clickhouse {
            if scheme == "https" {
                source.ssl = DbSslMode::VerifyFull;
            } else if scheme == "http" {
                source.ssl = DbSslMode::Disable;
            }
        }
        Some(source)
    }

    /// blankSource (jetbrainsDataSources.ts:19): the fields every imported
    /// data source starts from; the dialog default's `localhost` host is not
    /// one of them.
    fn blank() -> DataSource {
        DataSource { host: String::new(), ..DataSource::default() }
    }

    /// The fallback of jetbrainsDataSources.ts:150: keep the URL, connect
    /// through it only once the driver is configured by hand.
    fn url_only(url: &str) -> DataSource {
        let mut source = blank();
        source.driver = DbDriver::Jdbc;
        source.url_only = true;
        source.url = url.to_owned();
        source
    }

    /// The id the vendor table's own entry names its driver (vendors.ts:
    /// `driver` per id); a wire-compatible product (`id != driver`, model.ts:502)
    /// keeps its preset id.
    fn driver_id(driver: DbDriver) -> &'static str {
        match driver {
            DbDriver::Postgres => "postgres",
            DbDriver::Mysql => "mysql",
            DbDriver::SqlServer => "sqlServer",
            DbDriver::Oracle => "oracle",
            DbDriver::Clickhouse => "clickhouse",
            DbDriver::Snowflake => "snowflake",
            DbDriver::Sqlite | DbDriver::Jdbc => "",
        }
    }

    /// SCHEMES (vendors.ts:156): URL scheme to vendor id.
    const SCHEMES: [(&str, &str); 24] = [
        ("clickhouse", "clickhouse"),
        ("http", "clickhouse"),
        ("https", "clickhouse"),
        ("postgres", "postgres"),
        ("postgresql", "postgres"),
        ("pgsql", "postgres"),
        ("redshift", "redshift"),
        ("cockroachdb", "cockroachdb"),
        ("cockroach", "cockroachdb"),
        ("yugabytedb", "yugabytedb"),
        ("timescaledb", "timescaledb"),
        ("greenplum", "greenplum"),
        ("mysql", "mysql"),
        ("mariadb", "mariadb"),
        ("tidb", "tidb"),
        ("singlestore", "singlestore"),
        ("memsql", "singlestore"),
        ("oceanbase", "oceanbase"),
        ("starrocks", "starrocks"),
        ("oracle", "oracle"),
        ("oracledb", "oracle"),
        ("sqlserver", "sqlServer"),
        ("mssql", "sqlServer"),
        ("snowflake", "snowflake"),
    ];

    /// SSL_MODES (model.ts:404).
    fn ssl_mode(value: &str) -> Option<DbSslMode> {
        Some(match value.to_ascii_lowercase().as_str() {
            "disable" | "disabled" => DbSslMode::Disable,
            "prefer" | "preferred" => DbSslMode::Prefer,
            "require" | "required" => DbSslMode::Require,
            "verify-ca" | "verify_ca" => DbSslMode::VerifyCa,
            "verify-full" | "verify_identity" | "verify-identity" => DbSslMode::VerifyFull,
            _ => return None,
        })
    }

    /// snowflakeParameter (model.ts:427): whether the parameter named one of
    /// the connection settings instead of staying a property.
    fn snowflake_parameter(source: &mut DataSource, name: &str, value: &str) -> bool {
        let settings = source.snowflake.get_or_insert_with(DbSnowflake::default);
        match name {
            "db" | "database" => source.database = value.to_owned(),
            "schema" => source.options.default_schema = value.to_owned(),
            "warehouse" => settings.warehouse = value.to_owned(),
            "role" => settings.role = value.to_owned(),
            "private_key_file" => settings.private_key_file = value.to_owned(),
            "authenticator" => {
                let Some(auth) = authenticator(value) else { return false };
                settings.auth = auth;
            }
            _ => return false,
        }
        true
    }

    /// SNOWFLAKE_AUTHENTICATORS (model.ts:418).
    fn authenticator(value: &str) -> Option<DbSnowflakeAuth> {
        Some(match value.to_ascii_lowercase().as_str() {
            "snowflake_jwt" => DbSnowflakeAuth::KeyPair,
            "snowflake" => DbSnowflakeAuth::Password,
            "programmatic_access_token" => DbSnowflakeAuth::Token,
            "oauth" => DbSnowflakeAuth::OAuth,
            "externalbrowser" => DbSnowflakeAuth::Browser,
            _ => return None,
        })
    }

    /// sqliteSource (jetbrainsDataSources.ts:97): the SQLite file of the URL,
    /// with the `file:` URI's query parameters (only `mode=ro|rw|rwc`) and
    /// the `$USER_HOME$` macro resolved. `None` skips the entry.
    fn sqlite_source(url_path: &str, working_dir: Option<&str>, home: Option<&Path>) -> Option<(String, bool)> {
        let mut file = url_path.to_owned();
        let mut read_only = false;
        if file.get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("file:")) {
            let rest = &file[5..];
            let (uri_path, query) = rest.split_once('?').unwrap_or((rest, ""));
            let mut mode: Option<&str> = None;
            for pair in query.split('&').filter(|p| !p.is_empty()) {
                let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
                if key != "mode" || !matches!(value, "ro" | "rw" | "rwc") {
                    return None;
                }
                mode = mode.or(Some(value));
            }
            read_only = mode == Some("ro");
            let uri_path = uri_path.strip_prefix("//").unwrap_or(uri_path);
            let uri_path = uri_path
                .strip_prefix("localhost")
                .filter(|rest| rest.starts_with('/'))
                .map(|rest| format!("/{rest}"))
                .unwrap_or_else(|| uri_path.to_owned());
            file = percent_decode(&uri_path)?;
        }
        let file = expand_path(&file, home)?;
        if file.is_empty() || file == ":memory:" || file.contains('\0') {
            return None;
        }
        let file = strip_drive_slash(&file);
        if absolute(&file) {
            return Some((file, read_only));
        }
        let directory = working_dir.and_then(|dir| expand_path(dir, home))?;
        if !absolute(&directory) || drive_letter(&file) {
            return None;
        }
        Some((format!("{}/{}", directory.trim_end_matches(['/', '\\']), file), read_only))
    }

    /// `replace(/^\/([A-Za-z]:[/\\])/, "$1")` (jetbrainsDataSources.ts:115):
    /// a `file:` URI's `/C:/…` is a Windows drive path.
    fn strip_drive_slash(file: &str) -> String {
        let bytes = file.as_bytes();
        if bytes.first() == Some(&b'/')
            && bytes.get(1).is_some_and(u8::is_ascii_alphabetic)
            && bytes.get(2) == Some(&b':')
            && matches!(bytes.get(3), Some(b'/') | Some(b'\\'))
        {
            file[1..].to_owned()
        } else {
            file.to_owned()
        }
    }

    /// The `absolute` regex (jetbrainsDataSources.ts:117): `/…`, `\…` or `C:/…`.
    fn absolute(path: &str) -> bool {
        path.starts_with('/') || path.starts_with('\\') || drive_absolute(path)
    }

    fn drive_absolute(path: &str) -> bool {
        path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && path.as_bytes().get(1) == Some(&b':')
            && matches!(path.as_bytes().get(2), Some(b'/') | Some(b'\\'))
    }

    /// /^[A-Za-z]:/ (jetbrainsDataSources.ts:120).
    fn drive_letter(path: &str) -> bool {
        path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && path.as_bytes().get(1) == Some(&b':')
    }

    /// expandPath (jetbrainsDataSources.ts:92): `$USER_HOME$` expands to
    /// `home` (trailing separators dropped); a path with any macro left
    /// rejects the entry.
    fn expand_path(value: &str, home: Option<&Path>) -> Option<String> {
        let expanded = match home {
            Some(home) => value.replace("$USER_HOME$", home.to_string_lossy().trim_end_matches(['/', '\\'])),
            None => value.to_owned(),
        };
        (!expanded.contains('$')).then_some(expanded)
    }

    /// decodeURIComponent (jetbrainsDataSources.ts:109): `None` on an invalid
    /// escape, which rejects the entry.
    fn percent_decode(value: &str) -> Option<String> {
        let b = value.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' {
                let high = hex(b.get(i + 1))?;
                let low = hex(b.get(i + 2))?;
                out.push(high * 16 + low);
                i += 3;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        String::from_utf8(out).ok()
    }

    fn hex(byte: Option<&u8>) -> Option<u8> {
        byte.and_then(|b| (*b as char).to_digit(16).map(|d| d as u8))
    }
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
    use ide_db::source::{DbProperty, DbSslMode};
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

    fn storage(body: &str) -> String {
        format!(r#"<component name="dataSourceStorage">{body}</component>"#)
    }

    fn data_sources_xml(body: &str) -> String {
        format!("<application>{}</application>", storage(body))
    }

    /// parseJetbrainsDataSources' fixture body (jetbrainsDataSources.test.ts).
    #[test]
    fn jetbrains_import_maps_each_url_onto_the_fields() {
        let import = parse_jetbrains_data_sources(
            Some(&data_sources_xml(
                r#"
      <data-source source="LOCAL" name="prod" uuid="uuid-1">
        <driver-ref>postgresql</driver-ref>
        <jdbc-url>jdbc:postgresql://db.example.com:5433/app</jdbc-url>
        <user-name>admin</user-name>
        <remarks>the production database</remarks>
      </data-source>"#,
            )),
            None,
            None,
        );
        assert_eq!(import.skipped, 0);
        assert_eq!(import.sources.len(), 1);
        let source = &import.sources[0];
        assert_eq!(source.id, "jetbrains-uuid-1");
        assert_eq!(source.name, "prod");
        assert_eq!(source.driver, DbDriver::Postgres);
        assert_eq!(source.host, "db.example.com");
        assert_eq!(source.port, Some(5433));
        assert_eq!(source.database, "app");
        assert_eq!(source.user, "admin");
        assert_eq!(source.comment, "the production database");
        assert!(source.global);
    }

    #[test]
    fn jetbrains_import_reads_sqlite_paths_and_wire_compatible_vendors() {
        let import = parse_jetbrains_data_sources(
            Some(&data_sources_xml(
                r#"
      <data-source source="LOCAL" name="local file" uuid="uuid-2">
        <driver-ref>sqlite.xerial</driver-ref>
        <jdbc-url>jdbc:sqlite:/home/me/data/app.db</jdbc-url>
        <properties>
          <property name="user" value="me" />
        </properties>
      </data-source>
      <data-source source="LOCAL" name="analytics" uuid="uuid-3">
        <driver-ref>redshift</driver-ref>
        <jdbc-url>jdbc:redshift://analytics.example.com:5439/dev?ssl=true</jdbc-url>
      </data-source>"#,
            )),
            None,
            None,
        );
        assert_eq!(import.sources.len(), 2);
        assert_eq!(import.sources[0].name, "local file");
        assert_eq!(import.sources[0].driver, DbDriver::Sqlite);
        assert_eq!(import.sources[0].file.as_ref().map(|f| f.to_string_lossy()), Some("/home/me/data/app.db".into()));
        assert_eq!(import.sources[0].user, "me");
        assert_eq!(import.sources[1].name, "analytics");
        assert_eq!(import.sources[1].driver, DbDriver::Postgres);
        assert_eq!(import.sources[1].vendor, "redshift");
        assert_eq!(import.sources[1].host, "analytics.example.com");
        assert_eq!(import.sources[1].database, "dev");
    }

    #[test]
    fn jetbrains_import_keeps_an_unparsable_url_url_only() {
        let import = parse_jetbrains_data_sources(
            Some(&data_sources_xml(
                r#"
      <data-source source="LOCAL" name="exotic" uuid="uuid-4">
        <driver-ref>presto</driver-ref>
        <jdbc-url>jdbc:presto://coordinator.example.com:8080/catalog</jdbc-url>
      </data-source>"#,
            )),
            None,
            None,
        );
        assert_eq!(import.sources.len(), 1);
        assert_eq!(import.sources[0].name, "exotic");
        assert_eq!(import.sources[0].driver, DbDriver::Jdbc);
        assert!(import.sources[0].url_only);
        assert_eq!(import.sources[0].url, "jdbc:presto://coordinator.example.com:8080/catalog");
    }

    #[test]
    fn jetbrains_import_joins_local_usernames_by_uuid_and_decodes_entities() {
        let import = parse_jetbrains_data_sources(
            Some(&data_sources_xml(
                r#"<data-source uuid="one" name="Team &amp; Ops" source="LOCAL">
        <jdbc-url>jdbc:postgresql://url%2Duser@db.example.com/app?sslmode=require&amp;applicationName=Ops</jdbc-url>
        <user-name>shared</user-name>
      </data-source>
      <data-source name="Team &amp; Ops" uuid="two" source="LOCAL">
        <jdbc-url>jdbc:postgresql://url%2Duser@db.example.com/other</jdbc-url>
      </data-source>"#,
            )),
            Some(
                r#"<application><component created-in="DB-1" name="dataSourceStorageLocal">
        <data-source name="Old name" uuid="one"><auth-provider>user-pass</auth-provider><user-name>A &amp; B</user-name></data-source>
        <data-source name="Team &amp; Ops" uuid="unrelated"><user-name>wrong</user-name></data-source>
      </component></application>"#,
            ),
            None,
        );
        assert_eq!(import.sources.len(), 2);
        assert_eq!(import.sources[0].name, "Team & Ops");
        assert_eq!(import.sources[0].user, "A & B");
        assert_eq!(import.sources[0].ssl, DbSslMode::Require);
        assert_eq!(
            import.sources[0].properties,
            vec![DbProperty { name: "applicationName".into(), value: "Ops".into() }]
        );
        assert_eq!(import.sources[1].name, "Team & Ops");
        assert_eq!(import.sources[1].user, "url-user");
    }

    #[test]
    fn jetbrains_import_ignores_unrelated_components_and_recovers_from_bad_local_xml() {
        let import = parse_jetbrains_data_sources(
            Some(
                r#"<application>
        <component name="unrelated"><data-source name="other"><jdbc-url>jdbc:postgresql://wrong</jdbc-url></data-source></component>
        <component name="dataSourceStorage"><data-source name="right"><jdbc-url>jdbc:postgresql://db</jdbc-url></data-source></component>
      </application>"#,
            ),
            Some(r#"<component name="dataSourceStorageLocal"><data-source"#),
            None,
        );
        assert_eq!(import.sources.len(), 1);
        assert_eq!(import.sources[0].name, "right");
        assert_eq!(import.sources[0].host, "db");
    }

    #[test]
    fn jetbrains_import_resolves_sqlite_paths_working_directories_and_file_urls() {
        let entry = |name: &str, url: &str, extra: &str| {
            format!(r#"<data-source name="{name}"><jdbc-url>{url}</jdbc-url>{extra}</data-source>"#)
        };
        let import = parse_jetbrains_data_sources(
            Some(&data_sources_xml(
                &[
                    entry("home", "jdbc:sqlite:$USER_HOME$/a&amp;b.sqlite", ""),
                    entry("uri", "jdbc:sqlite:file:$USER_HOME$/a%20b.sqlite?mode=ro", ""),
                    entry("Windows", "jdbc:sqlite:file:///C:/Data/a%20b.sqlite", ""),
                    entry("relative", "jdbc:sqlite:relative.sqlite", "<working-dir>$USER_HOME$/db</working-dir>"),
                    entry("unresolved", "jdbc:sqlite:$PROJECT_DIR$/a.sqlite", ""),
                    entry("unknown working directory", "jdbc:sqlite:a.sqlite", ""),
                    entry("memory", "jdbc:sqlite:file:shared?mode=memory", ""),
                ]
                .concat(),
            )),
            None,
            Some(Path::new("/home/A & B/")),
        );
        assert_eq!(import.skipped, 3);
        let file = |i: usize| import.sources[i].file.as_ref().map(|f| f.to_string_lossy()).unwrap();
        assert_eq!(import.sources.len(), 4);
        assert_eq!(import.sources[0].driver, DbDriver::Sqlite);
        assert_eq!(file(0), "/home/A & B/a&b.sqlite");
        assert_eq!(import.sources[1].driver, DbDriver::Sqlite);
        assert_eq!(file(1), "/home/A & B/a b.sqlite");
        assert!(import.sources[1].read_only);
        assert_eq!(import.sources[2].driver, DbDriver::Sqlite);
        assert_eq!(file(2), "C:/Data/a b.sqlite");
        assert_eq!(import.sources[3].driver, DbDriver::Sqlite);
        assert_eq!(file(3), "/home/A & B/db/relative.sqlite");
    }

    #[test]
    fn jetbrains_import_skips_urlless_entries_and_reports_malformed_xml_as_nothing() {
        assert_eq!(parse_jetbrains_data_sources(None, None, None).sources.len(), 0);
        assert_eq!(parse_jetbrains_data_sources(None, None, None).skipped, 0);
        let template = parse_jetbrains_data_sources(
            Some(&data_sources_xml(r#"<data-source name="template" source="TEMPLATE" />"#)),
            None,
            None,
        );
        assert_eq!(template.sources.len(), 0);
        assert_eq!(template.skipped, 1);
        let malformed = parse_jetbrains_data_sources(Some("<component><unclosed>"), None, None);
        assert_eq!(malformed.sources.len(), 0);
        assert_eq!(malformed.skipped, 0);
        let no_url = parse_jetbrains_data_sources(
            Some(&data_sources_xml(r#"<data-source source="LOCAL" name="no url" uuid="u" />"#)),
            None,
            None,
        );
        assert_eq!(no_url.sources.len(), 0);
    }
}
