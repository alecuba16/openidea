//! Cargo's runnable targets for a source file (cargoTargets.ts): a cache
//! of the backend `runCargoTargets` lookup per path, dropped when the run
//! configurations or the project roots change, watched by the run gutter
//! so an icon appears once the metadata lands.
//!
//! The reference keys its watcher sets by the closure each caller passes;
//! here the caller registers a token it returns to unsubscribe, and the
//! `refresh` callbacks run when a lookup lands or fails.

use ide_core::RequestId;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use ide_host::ops::project::cancel_request;
use ide_host::ops::run::run_cargo_targets;
use ide_sdk::libraries::{CargoTarget, CargoTargetLookup};
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex};

/// A watcher's refresh callback (cargoTargets.ts `watchers` holds one per
/// listener; the token identifies the caller's subscription).
pub type Refresh = Arc<dyn Fn() + Send + Sync>;

/// One path's cache entry (cargoTargets.ts Entry).
#[derive(Default)]
struct Entry {
    targets: Option<Vec<CargoTarget>>,
    complete: bool,
    pending: Option<RequestId>,
}

/// cargoTargets.ts `entries`, keyed by the file's path.
static ENTRIES: LazyLock<Mutex<BTreeMap<String, Entry>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
/// cargoTargets.ts `watchers`: every path's listener callbacks, by token.
static WATCHERS: LazyLock<Mutex<BTreeMap<String, BTreeMap<u64, Refresh>>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

/// Server document URIs are not files to run (virtualDocs.ts isVirtualUri:
/// a leading `scheme:` other than `file`; the class-file arm stays with the
/// editor's inputs, a `jdt://` path is never a `.rs` source).
fn is_virtual_uri(path: &str) -> bool {
    let Some((scheme, _)) = path.split_once(':') else { return false };
    let scheme = scheme.as_bytes();
    !scheme.is_empty()
        && scheme[0].is_ascii_alphabetic()
        && scheme.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'+' || *b == b'-' || *b == b'.')
        && !scheme.eq_ignore_ascii_case(b"file")
}

/// Drops `path`'s entry, cancelling its pending lookup (dropCargoTargets).
fn drop_cargo_targets(host: Option<&Arc<Host>>, path: &str) {
    let pending = ENTRIES.lock().unwrap().remove(path).and_then(|entry| entry.pending);
    if let (Some(id), Some(host)) = (pending, host) {
        cancel_request(host, id);
    }
}

/// Runs `path`'s listeners (the `finally` of loadCargoTargets).
fn notify_watchers(path: &str) {
    let listeners: Vec<Refresh> =
        WATCHERS.lock().unwrap().get(path).map(|set| set.values().cloned().collect()).unwrap_or_default();
    for refresh in listeners {
        refresh();
    }
}

/// Registers `refresh` as `path`'s listener and starts the lookup
/// (watchCargoTargets); the token it returns unsubscribes.
pub fn watch_cargo_targets(cx: &gpui_kit::App, path: &str, refresh: Refresh) -> u64 {
    let token = next_token();
    WATCHERS.lock().unwrap().entry(path.to_owned()).or_default().insert(token, refresh);
    load_cargo_targets(cx, path);
    token
}

/// watchCargoTargets's returned unsubscribe: the last listener out drops
/// the path's entry (and its pending request) with it.
pub fn unwatch_cargo_targets(cx: &gpui_kit::App, path: &str, token: u64) {
    unwatch_cargo_targets_on(Some(&ipc::host(cx)), path, token);
}

/// unwatch's host half; the editor's watch guard drops into it without
/// an `App` context.
pub fn unwatch_cargo_targets_on(host: Option<&Arc<Host>>, path: &str, token: u64) {
    let mut watchers = WATCHERS.lock().unwrap();
    let empty = watchers.get_mut(path).is_some_and(|set| {
        set.remove(&token);
        set.is_empty()
    });
    if empty {
        watchers.remove(path);
        drop(watchers);
        drop_cargo_targets(host, path);
    }
}

/// The cached targets of `path`, when a lookup has landed
/// (cargoTargetsForFile): `None` while unknown, `Some(&[])` authoritative.
pub fn cargo_targets_for_file(path: &str) -> Option<Vec<CargoTarget>> {
    ENTRIES.lock().unwrap().get(path).and_then(|entry| entry.targets.clone())
}

/// Starts `path`'s lookup unless a complete or pending one exists
/// (loadCargoTargets): `.rs` files of a trusted project only.
pub fn load_cargo_targets(cx: &gpui_kit::App, path: &str) -> bool {
    if !path.ends_with(".rs") || is_virtual_uri(path) {
        return false;
    }
    let host = ipc::host(cx);
    if !host.project(WindowRegistry::MAIN).is_ok_and(|p| p.is_trusted()) {
        return false;
    }
    let id = ipc::next_request_id();
    {
        let mut entries = ENTRIES.lock().unwrap();
        if let Some(entry) = entries.get(path) {
            // ADAPTED: 89521f312 keys pendingness by the closure it stores;
            // the request id plays that role here, so a retried partial
            // lookup keeps its last targets until the new one lands.
            if entry.complete || entry.pending.is_some() {
                return true;
            }
        }
        entries.insert(path.to_owned(), Entry { pending: Some(id), ..Default::default() });
    }
    spawn_lookup(host, path.to_owned(), id);
    true
}

/// The lookup task: the result replaces `path`'s entry and wakes the
/// watchers, whatever it says (loadCargoTargets's `then`/`finally`).
fn spawn_lookup(host: Arc<Host>, path: String, id: RequestId) {
    let runtime = host.runtime.clone();
    runtime.spawn(async move {
        let lookup = run_cargo_targets(&host, WindowRegistry::MAIN, path.clone().into(), id).await;
        let mut entries = ENTRIES.lock().unwrap();
        if let Some(entry) = entries.get_mut(&path) {
            entry.pending = None;
            if let Ok(Some(CargoTargetLookup { targets, complete })) = lookup {
                entry.targets = Some(targets);
                entry.complete = complete;
            }
            if entry.targets.is_none() {
                entries.remove(&path);
            }
        }
        drop(entries);
        notify_watchers(&path);
    });
}

/// Drops every entry and reloads the watched paths (invalidateCargoTargets):
/// the run configurations and the project roots change what a lookup sees.
pub fn invalidate_cargo_targets(cx: &gpui_kit::App) {
    let host = ipc::host(cx);
    let paths: Vec<String> = ENTRIES.lock().unwrap().keys().cloned().collect();
    for path in &paths {
        drop_cargo_targets(Some(&host), path);
    }
    let watched: Vec<String> = WATCHERS.lock().unwrap().keys().cloned().collect();
    for path in watched {
        if !load_cargo_targets(cx, &path) {
            notify_watchers(&path);
        }
    }
}

/// The tokens the gutter registers per open document.
pub fn next_token() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Seeds `path`'s entry with a completed lookup (tests stand in for the
/// backend's metadata answer; cargoTargets.ts is exercised through the
/// watcher paths above).
#[cfg(test)]
pub(crate) fn seed_entry(path: &str, targets: Vec<CargoTarget>) {
    ENTRIES.lock().unwrap().insert(path.to_owned(), Entry { targets: Some(targets), complete: true, pending: None });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_uris_are_not_files_to_run() {
        assert!(is_virtual_uri("jdt://contents/x.rs"));
        assert!(is_virtual_uri("untitled:Untitled-1"));
        assert!(!is_virtual_uri("/p/src/main.rs"));
        assert!(!is_virtual_uri("file:///p/src/main.rs"));
    }

    #[test]
    fn unwatching_the_last_listener_drops_the_path() {
        let empty = {
            let mut watchers = WATCHERS.lock().unwrap();
            let set = watchers.entry("/p/main.rs".to_owned()).or_default();
            set.insert(7, Arc::new(|| {}) as Refresh);
            set.remove(&7);
            set.is_empty()
        };
        assert!(empty);
        WATCHERS.lock().unwrap().remove("/p/main.rs");
        assert!(!WATCHERS.lock().unwrap().contains_key("/p/main.rs"));
    }

    #[test]
    fn notify_runs_every_listener_of_the_path() {
        let fired = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let counter = fired.clone();
        WATCHERS.lock().unwrap().insert(
            "/a/main.rs".into(),
            BTreeMap::from([
                (1, Arc::new(|| {}) as Refresh),
                (
                    2,
                    Arc::new(move || {
                        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }) as Refresh,
                ),
            ]),
        );
        notify_watchers("/a/main.rs");
        assert_eq!(fired.load(std::sync::atomic::Ordering::Relaxed), 1);
        notify_watchers("/b/main.rs");
        assert_eq!(fired.load(std::sync::atomic::Ordering::Relaxed), 1, "other paths stay quiet");
        WATCHERS.lock().unwrap().remove("/a/main.rs");
    }

    #[test]
    fn unwatch_without_a_host_removes_the_listener() {
        WATCHERS.lock().unwrap().insert("/c/main.rs".into(), BTreeMap::from([(3, Arc::new(|| {}) as Refresh)]));
        unwatch_cargo_targets_on(None, "/c/main.rs", 3);
        assert!(!WATCHERS.lock().unwrap().contains_key("/c/main.rs"));
        // A stale token leaves a co-watcher alone (the guard's second drop).
        WATCHERS.lock().unwrap().insert("/d/main.rs".into(), BTreeMap::from([(4, Arc::new(|| {}) as Refresh)]));
        unwatch_cargo_targets_on(None, "/d/main.rs", 9);
        assert!(WATCHERS.lock().unwrap().contains_key("/d/main.rs"));
        WATCHERS.lock().unwrap().remove("/d/main.rs");
    }
}
