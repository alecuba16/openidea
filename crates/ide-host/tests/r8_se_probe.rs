//! r8 blocker probe: drive the SE nav + content ops headless against the real
//! audit fixture, exactly as the shell's HostHandle does (isolated runtime
//! thread + Handle), and time each leg. Run:
//!   cargo test -p ide-host --test r8_se_probe -- --nocapture --ignored
use ide_host::{Host, HostConfig};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn host_config(base: &Path) -> HostConfig {
    HostConfig {
        config_dir: base.join("config"),
        data_dir: base.join("data"),
        local_data_dir: base.join("data"),
        languages: Arc::new(ide_language::LanguageRegistry::load(None).unwrap()),
        syntax: Arc::default(),
        sink_for: Box::new(|_| Arc::new(ide_core::NullSink)),
        owner: |w| w,
        runtime: tokio::runtime::Handle::current(),
        project_environment: false,
    }
}

const WINDOW: &str = "main";

enum NavOut {
    Files(usize),
    Symbols(usize),
}
type IdeResultNav = ide_core::IdeResult<NavOut>;
/// The boxed futures must share one type for the array literal, and the
/// alias keeps that boxed-future type under the lint threshold.
type NavFuture = std::pin::Pin<Box<dyn std::future::Future<Output = IdeResultNav> + Send>>;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "audit fixture probe, run explicitly"]
async fn se_ops_against_audit_fixture() {
    let tmp = tempfile::tempdir().unwrap();
    let host = Arc::new(Host::new(host_config(tmp.path())));
    let root = PathBuf::from(
        std::env::var("AUDIT_FIXTURE").expect("AUDIT_FIXTURE=<r8/proj abs path> is required for this probe"),
    );
    host.trust.decide(&root, true, false).unwrap();

    let t = Instant::now();
    ide_host::ops::project::open(&host, WINDOW, &root).await.unwrap();
    println!("open: {:?}", t.elapsed());

    // Wait for the index to finish its initial scan.
    let t = Instant::now();
    loop {
        let status = ide_host::ops::nav::index_status(&host, WINDOW).unwrap();
        if !status.indexing {
            println!("index settled: {:?} ({} files, {} symbols)", t.elapsed(), status.files, status.symbols);
            break;
        }
        if t.elapsed() > Duration::from_secs(120) {
            panic!("indexing did not settle within 120s");
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }

    // Owned clones so each boxed future borrows its own Arc, not the local
    // `host` the elided `+ 'static` of the alias cannot outlive.
    let host_files = host.clone();
    let host_symbols = host.clone();
    let nav_cases: [(&str, NavFuture); 2] = [
        (
            "find_files(m)",
            Box::pin(async move {
                let v = ide_host::ops::nav::find_files(&host_files, WINDOW, "m".into(), 64).await?;
                Ok(NavOut::Files(v.len()))
            }),
        ),
        (
            "find_symbols(m)",
            Box::pin(async move {
                let v = ide_host::ops::nav::find_symbols(
                    &host_symbols,
                    WINDOW,
                    "m".into(),
                    ide_index::SymbolFilter::All,
                    64,
                )
                .await?;
                Ok(NavOut::Symbols(v.len()))
            }),
        ),
    ];
    for (name, fut) in nav_cases {
        let t = Instant::now();
        let out = tokio::time::timeout(Duration::from_secs(30), fut).await;
        match out {
            Ok(Ok(NavOut::Files(n))) => println!("{name}: {:?} ({n} file rows)", t.elapsed()),
            Ok(Ok(NavOut::Symbols(n))) => println!("{name}: {:?} ({n} symbol rows)", t.elapsed()),
            Ok(Err(e)) => println!("{name}: ERR {e}"),
            Err(_) => println!("{name}: TIMEOUT 30s"),
        }
    }

    // search_start, spawn_search shape: Channel into a queue, exactly like find/mod.rs.
    let t = Instant::now();
    let request = ide_core::RequestId::next();
    let query = ide_search::SearchQuery {
        pattern: "helper".into(),
        is_regex: false,
        case_sensitive: false,
        whole_word: false,
        include: Vec::new(),
        exclude: Vec::new(),
        scope: ide_search::SearchScope::Project,
        max_matches: 0,
        context: Default::default(),
        include_excluded: false,
        skip_large_files: false,
    };
    let queue: Arc<std::sync::Mutex<Vec<ide_host::ops::search::SearchEvent>>> = Arc::default();
    let events = queue.clone();
    let channel = ide_host::ops::Channel::new(move |event: ide_host::ops::search::SearchEvent| {
        events.lock().unwrap().push(event);
    });
    let host_for_search = host.clone();
    let rt = tokio::runtime::Handle::current();
    let search = rt.spawn(async move {
        ide_host::ops::search::search_start(&host_for_search, WINDOW, request, query, channel).await
    });
    let out = tokio::time::timeout(Duration::from_secs(60), search).await;
    match out {
        Ok(Ok(Ok(()))) => {
            let events = queue.lock().unwrap();
            let files = events.iter().filter(|e| matches!(e, ide_host::ops::search::SearchEvent::File { .. })).count();
            println!("search_start: {:?} (done, {files} file events)", t.elapsed());
        }
        Ok(Ok(Err(e))) => println!("search_start: ERR {e}"),
        Ok(Err(e)) => println!("search_start: JOIN ERR {e}"),
        Err(_) => println!("search_start: TIMEOUT 60s"),
    }
}
