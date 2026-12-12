//! The native `nav_inheritance_of` command: the classes of the asked paths
//! only, as `nav_inheritance` reports them (an open buffer by its live text,
//! any other file from the index), so a save of open files updates their
//! entries in a cached whole-project graph without fetching the whole project
//! again.

use crate::common;

use ide_host::{Host, ops};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const WINDOW: &str = "main";

struct Opened {
    host: Arc<Host>,
    root: PathBuf,
    _tmp: tempfile::TempDir,
}

/// Opens a synthetic project whose Python files carry known class / base shapes, then
/// waits for the index to settle.
async fn open() -> Opened {
    let tmp = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(tmp.path()).unwrap().join("proj");
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("app.py"), "class Base:\n    pass\n\nclass Child(Base):\n    pass\n").unwrap();
    std::fs::write(src.join("extra.pyi"), "class Stub(Base):\n    ...\n").unwrap();
    std::fs::write(root.join("README.md"), "# readme\n").unwrap();

    let app = tmp.path().join("app");
    let host = Arc::new(Host::new(common::host_config(&app)));
    host.trust.decide(&root, true, false).unwrap();
    ops::project::open(&host, WINDOW, &root).await.unwrap();

    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let s = ops::nav::index_status(&host, WINDOW).unwrap();
        if !s.indexing && s.files > 0 {
            break;
        }
        assert!(Instant::now() < deadline, "indexing timed out; status: {s:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Opened { host, root, _tmp: tmp }
}

fn find<'a>(all: &'a [ide_host::ops::nav::ClassInheritance], name: &str) -> &'a ide_host::ops::nav::ClassInheritance {
    all.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no class {name:?} in {all:#?}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn returns_only_the_asked_paths_classes() {
    let p = open().await;
    let extra = p.root.join("src/extra.pyi");

    // One file's classes alone, as a save patches them into a cached graph: nothing of other
    // files, and a path that isn't Python is ignored (upstream nav_inheritance.rs).
    let of =
        ops::nav::nav_inheritance_of(&p.host, WINDOW, vec![extra.clone(), p.root.join("README.md")]).await.unwrap();
    let mut names: Vec<&str> = of.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Stub"]);
    assert!(of.iter().all(|c| c.path.0 == extra), "only extra.pyi: {of:#?}");
    assert_eq!(find(&of, "Stub").bases, vec!["Base".to_string()]);

    // A changed file is picked up once the index re-reads it.
    std::fs::write(&extra, "class Stub(Child): ...\nclass Added(Base): ...\n").unwrap();
    p.host.project(WINDOW).unwrap().index.update(std::slice::from_ref(&extra), &[]);
    assert!(p.host.project(WINDOW).unwrap().index.wait_idle(Duration::from_secs(5)));
    let of = ops::nav::nav_inheritance_of(&p.host, WINDOW, vec![extra.clone()]).await.unwrap();
    let mut names: Vec<&str> = of.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Added", "Stub"]);
    assert_eq!(find(&of, "Stub").bases, vec!["Child".to_string()]);

    // No Python paths at all: an empty answer, not an error.
    let none = ops::nav::nav_inheritance_of(&p.host, WINDOW, vec![p.root.join("README.md")]).await.unwrap();
    assert!(none.is_empty());
}
