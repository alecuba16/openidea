//! JDBC driver profiles, the JdbcDriverProfiles.tsx subset S5 owns: the
//! profile list, the add/edit draft with client-side validation, the trust
//! gate before save and the delete confirm. GPUI-free; dialogs render on top.

use ide_db::DbJdbcDriver;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DUCKDB_JDBC_CLASS: &str = "org.duckdb.DuckDBDriver";
pub const DUCKDB_JDBC_PREFIX: &str = "jdbc:duckdb:";

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// newSourceId, model.ts:284: a fresh unique id shaped like a UUID (36
/// chars max, alphanumeric). No `uuid` crate in this shell: time + a
/// process-local counter stay unique within a session, like TS's
/// `crypto.randomUUID` fallback.
pub fn new_profile_id() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let n = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("s{nanos:032x}{n:04x}")[..36].to_owned()
}

/// blankDriver, JdbcDriverProfiles.tsx:37.
pub fn blank_driver(vendor: Option<String>) -> DbJdbcDriver {
    DbJdbcDriver {
        id: new_profile_id(),
        name: String::new(),
        vendor,
        jars: Vec::new(),
        class_name: String::new(),
        url_template: String::new(),
    }
}

/// Add… with `duckdb`: name "DuckDB", the official driver class and
/// `jdbc:duckdb:{file}` template (JdbcDriverProfiles.tsx:291-295).
pub fn blank_duckdb_driver() -> DbJdbcDriver {
    DbJdbcDriver {
        name: "DuckDB".into(),
        class_name: DUCKDB_JDBC_CLASS.into(),
        url_template: format!("{DUCKDB_JDBC_PREFIX}{{file}}"),
        ..blank_driver(Some("duckdb".into()))
    }
}

/// The add/edit draft state of JdbcDriverProfiles.tsx:71/84-88 (edit clones
/// the jars list, :87).
#[derive(Clone, Debug)]
pub struct DriverDraft {
    pub driver: DbJdbcDriver,
    /// The id this edit started from (Add vs Edit title, :159-161); the
    /// vendor the stored profile carried when editing (the :77 comparison).
    pub stored_vendor: Option<String>,
}

impl DriverDraft {
    pub fn edit(driver: &DbJdbcDriver) -> Self {
        Self { driver: driver.clone(), stored_vendor: driver.vendor.clone() }
    }

    pub fn add(driver: DbJdbcDriver) -> Self {
        Self { driver, stored_vendor: None }
    }

    /// Driver class validity, :81: a dotted fully qualified Java name.
    pub fn class_valid(&self) -> bool {
        class_name_valid(self.driver.class_name.trim())
    }

    /// URL template validity, :82: non-empty templates look like `jdbc:x:…`.
    pub fn template_valid(&self) -> bool {
        self.driver.url_template.is_empty() || url_template_valid(&self.driver.url_template)
    }

    /// The Save button's enabled state, :83.
    pub fn valid(&self) -> bool {
        !self.driver.name.trim().is_empty()
            && !self.driver.jars.is_empty()
            && self.class_valid()
            && self.template_valid()
    }

    /// The trust dialog's "previous type" warning, :77: an existing profile
    /// whose stored vendor differs from the draft's.
    pub fn changed_type(&self) -> bool {
        self.stored_vendor.is_some() && self.driver.vendor != self.stored_vendor
    }

    /// What Save sends, :117-122: trimmed name and class, the source's type
    /// forced onto vendor-scoped edits.
    pub fn to_save(self, source_vendor: Option<&str>) -> DbJdbcDriver {
        let vendor = source_vendor.map(|v| v.to_owned()).or(self.driver.vendor);
        DbJdbcDriver {
            id: self.driver.id,
            name: self.driver.name.trim().to_owned(),
            vendor,
            jars: self.driver.jars,
            class_name: self.driver.class_name.trim().to_owned(),
            url_template: self.driver.url_template,
        }
    }
}

/// `^[\p{L}_$][\p{L}\p{N}_$]*(?:\.[\p{L}_$][\p{L}\p{N}_$]*)+$`, :81.
pub fn class_name_valid(class: &str) -> bool {
    let valid_part = |part: &str| {
        let mut chars = part.chars();
        chars.next().is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$'))
            && chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
    };
    let parts: Vec<&str> = class.split('.').collect();
    parts.len() > 1 && parts.iter().all(|p| valid_part(p))
}

/// `^jdbc:[^\s:]+:[^\r\n]*$`, :82.
pub fn url_template_valid(template: &str) -> bool {
    let Some(rest) = template.strip_prefix("jdbc:") else { return false };
    let Some((scheme, tail)) = rest.split_once(':') else { return false };
    !scheme.is_empty() && !scheme.contains(char::is_whitespace) && !tail.contains(['\r', '\n'])
}

/// pickJars' jar list update, :100: existing jars keep their order, picked
/// ones append once.
pub fn merge_jars(existing: &[String], picked: &[String]) -> Vec<String> {
    let mut jars = existing.to_vec();
    for jar in picked {
        if !jars.contains(jar) {
            jars.push(jar.clone());
        }
    }
    jars
}

/// The driver list state, useJdbcDrivers' slice (:11) plus what Save and
/// Delete fold back locally (`setDrivers` / `onRemove` call sites :124-150).
#[derive(Debug, Default)]
pub struct DriverStore {
    drivers: Vec<DbJdbcDriver>,
    error: Option<String>,
    loaded: bool,
}

impl DriverStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// db_jdbc_drivers folding in (useJdbcDrivers' success path, :17-20).
    pub fn seed(&mut self, drivers: Vec<DbJdbcDriver>) {
        self.error = None;
        self.loaded = true;
        self.drivers = drivers;
    }

    /// The load's error path (:21-24); retry clears it (:29-33).
    pub fn seed_error(&mut self, message: String) {
        self.loaded = true;
        self.error = Some(message);
    }

    pub fn drivers(&self) -> &[DbJdbcDriver] {
        &self.drivers
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// The vendor filter, :67: a source-scoped dialog only lists its own
    /// vendor's profiles.
    pub fn profiles<'a>(&'a self, source_vendor: Option<&str>) -> impl Iterator<Item = &'a DbJdbcDriver> {
        self.drivers.iter().filter(move |d| source_vendor.is_none_or(|v| d.vendor.as_deref() == Some(v)))
    }

    /// Save folding back into the list (:124-127): upsert by id, selection
    /// moves to it.
    pub fn upsert(&mut self, driver: DbJdbcDriver) {
        match self.drivers.iter_mut().find(|d| d.id == driver.id) {
            Some(existing) => *existing = driver,
            None => self.drivers.push(driver),
        }
    }

    /// Delete folding back (:142-144): the profile drops; the caller picks
    /// the next selection.
    pub fn remove(&mut self, id: &str) {
        self.drivers.retain(|d| d.id != id);
    }

    /// The selection default, :68-70: keep `selected` when it survives the
    /// vendor filter, else the first profile.
    pub fn default_selection(&self, source_vendor: Option<&str>, selected: &str) -> String {
        let profiles: Vec<&DbJdbcDriver> = self.profiles(source_vendor).collect();
        if profiles.iter().any(|d| d.id == selected) {
            selected.to_owned()
        } else {
            profiles.first().map(|d| d.id.clone()).unwrap_or_default()
        }
    }

    /// The "(missing)" option, SourceDialog.tsx:1125-1130: a source whose
    /// profile id is gone.
    pub fn driver_by_id(&self, id: &str) -> Option<&DbJdbcDriver> {
        self.drivers.iter().find(|d| d.id == id)
    }
}

/// Host-op bridges, GPUI-free async fns (same pattern as sources::ops).
pub mod ops {
    use ide_core::IdeResult;
    use ide_db::DbJdbcDriver;
    use ide_gpui::platform::window::WindowRegistry;
    use ide_host::Host;
    use ide_host::ops::db as db_ops;
    use std::sync::Arc;

    /// `db_jdbc_drivers` (useJdbcDrivers' load, JdbcDriverProfiles.tsx:17).
    pub async fn drivers(host: &Arc<Host>) -> IdeResult<Vec<DbJdbcDriver>> {
        db_ops::db_jdbc_drivers(host, WindowRegistry::MAIN)
    }

    /// `db_save_jdbc_driver` (save, :124).
    pub async fn save_driver(host: &Arc<Host>, driver: DbJdbcDriver) -> IdeResult<()> {
        db_ops::db_save_jdbc_driver(host, WindowRegistry::MAIN, driver)
    }

    /// `db_remove_jdbc_driver` (remove, :142).
    pub async fn remove_driver(host: &Arc<Host>, id: String) -> IdeResult<()> {
        db_ops::db_remove_jdbc_driver(host, WindowRegistry::MAIN, id)
    }

    /// `db_jdbc_driver_classes` (pickJars' discovery, :102).
    pub async fn driver_classes(host: &Arc<Host>, jars: Vec<String>) -> IdeResult<Vec<String>> {
        db_ops::db_jdbc_driver_classes(host, WindowRegistry::MAIN, jars).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn driver(id: &str, name: &str, vendor: Option<&str>) -> DbJdbcDriver {
        DbJdbcDriver {
            id: id.into(),
            name: name.into(),
            vendor: vendor.map(str::to_owned),
            jars: vec!["/abs/driver.jar".into()],
            class_name: "org.example.Driver".into(),
            url_template: "jdbc:example:{host}".into(),
        }
    }

    #[test]
    fn blank_driver_ids_differ() {
        let a = blank_driver(None);
        let b = blank_driver(None);
        assert_ne!(a.id, b.id);
        assert!(a.name.is_empty() && a.jars.is_empty() && a.class_name.is_empty());
    }

    #[test]
    fn blank_duckdb_profile_matches_ts() {
        let d = blank_duckdb_driver();
        assert_eq!(d.name, "DuckDB");
        assert_eq!(d.class_name, DUCKDB_JDBC_CLASS);
        assert_eq!(d.url_template, "jdbc:duckdb:{file}");
        assert_eq!(d.vendor.as_deref(), Some("duckdb"));
    }

    #[test]
    fn class_name_validation() {
        assert!(class_name_valid("org.duckdb.DuckDBDriver"));
        assert!(class_name_valid("a$b.C_d$"));
        assert!(!class_name_valid("Driver"), "no package");
        assert!(!class_name_valid("org.1bad.Driver"));
        assert!(!class_name_valid("org..Driver"));
        assert!(!class_name_valid(""));
    }

    #[test]
    fn url_template_validation() {
        assert!(url_template_valid("jdbc:duckdb:{file}"));
        assert!(url_template_valid("jdbc:example:"));
        assert!(!url_template_valid("duckdb:x"));
        assert!(!url_template_valid("jdbc::x"), "empty scheme");
        assert!(!url_template_valid("jdbc:a b:x"));
        assert!(!url_template_valid("jdbc:x:y\n"));
    }

    #[test]
    fn draft_valid_mirrors_save_button() {
        let mut draft = DriverDraft::add(blank_driver(None));
        assert!(!draft.valid(), "empty name and no jars (:83)");
        draft.driver.name = "  Example  ".into();
        assert!(!draft.valid());
        draft.driver.jars.push("/abs/d.jar".into());
        assert!(!draft.valid(), "class missing");
        draft.driver.class_name = "org.example.Driver".into();
        assert!(draft.valid());
        assert!(!draft.changed_type(), "a new profile has nothing to retype (:77)");
        draft.driver.url_template = "example:{host}".into();
        assert!(!draft.valid());
    }

    #[test]
    fn to_save_trims_and_forces_source_vendor() {
        let mut draft = DriverDraft::add(blank_driver(None));
        draft.driver.name = "  Postgres  ".into();
        draft.driver.class_name = " org.postgresql.Driver ".into();
        draft.driver.url_template = "jdbc:postgresql:{host}".into();
        let saved = draft.to_save(Some("postgresql"));
        assert_eq!(saved.name, "Postgres");
        assert_eq!(saved.class_name, "org.postgresql.Driver");
        assert_eq!(saved.vendor.as_deref(), Some("postgresql"), "vendor-scoped edit forces the source's type (:119)");
    }

    #[test]
    fn changed_type_only_for_existing_vendor_profiles() {
        let mut draft = DriverDraft::edit(&driver("d1", "Old", Some("postgresql")));
        assert!(!draft.changed_type());
        draft.driver.vendor = Some("mysql".into());
        assert!(draft.changed_type(), "retyping an existing profile warns (:77)");
        let mut generic = DriverDraft::edit(&driver("d2", "Generic", None));
        generic.driver.vendor = Some("mysql".into());
        assert!(!generic.changed_type(), "a profile typed only in the draft never warned in TS");
    }

    #[test]
    fn merge_jars_appends_unique() {
        let jars = merge_jars(&["/a.jar".into()], &["/b.jar".into(), "/a.jar".into(), "/c.jar".into()]);
        assert_eq!(jars, ["/a.jar", "/b.jar", "/c.jar"]);
    }

    #[test]
    fn store_profiles_filter_by_vendor() {
        let mut store = DriverStore::new();
        store.seed(vec![driver("pg", "Postgres", Some("postgresql")), driver("gen", "Generic", None)]);
        assert_eq!(store.profiles(None).count(), 2);
        assert_eq!(store.profiles(Some("postgresql")).count(), 1);
        assert!(store.loaded(), "seed sets loaded");
    }

    #[test]
    fn store_default_selection_and_missing() {
        let mut store = DriverStore::new();
        store.seed(vec![driver("pg", "Postgres", Some("postgresql")), driver("gen", "Generic", None)]);
        assert_eq!(
            store.default_selection(Some("postgresql"), "gen"),
            "pg",
            "selected outside the filter falls to the first (:68)"
        );
        assert_eq!(store.default_selection(None, "gen"), "gen");
        assert_eq!(store.default_selection(None, "gone"), "pg");
        assert!(store.driver_by_id("gone").is_none(), "the (missing) option case, SourceDialog.tsx:1125");
        store.remove("pg");
        assert!(store.driver_by_id("pg").is_none());
        store.upsert(driver("pg", "Postgres2", Some("postgresql")));
        assert_eq!(store.driver_by_id("pg").unwrap().name, "Postgres2");
    }

    #[test]
    fn store_error_and_retry_state() {
        let mut store = DriverStore::new();
        store.seed_error("boom".into());
        assert_eq!(store.error(), Some("boom"));
        assert!(store.loaded());
        store.seed(Vec::new());
        assert_eq!(store.error(), None, "a successful load clears the error");
    }
}
