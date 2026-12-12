//! Switch Header/Source, the port of `src/editor/navigation/headerSource.ts`
//! (navigation/index.ts:301 gotoHeaderSource): clangd's counterpart first
//! (`lsp_switch_source_header`), else the nearest file of the same stem on
//! the other side over `find_files_named`. Unsupported extensions return
//! no counterpart; the action row's when clause gates them out first.

use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::path::{Path, PathBuf};

/// headerSource.ts HEADERS.
const HEADERS: [&str; 6] = ["h", "hh", "hpp", "hxx", "h++", "cuh"];
/// headerSource.ts SOURCES.
const SOURCES: [&str; 8] = ["c", "cc", "cpp", "cxx", "c++", "m", "mm", "cu"];

fn split(path: &Path) -> Option<(PathBuf, String, String)> {
    let name = path.file_name()?.to_str()?.to_string();
    let dot = name.rfind('.').filter(|&at| at > 0)?;
    let dir = path.parent()?.to_path_buf();
    let ext = name[dot + 1..].to_ascii_lowercase();
    Some((dir, name[..dot].to_string(), ext))
}

/// headerSource.ts counterpartNames: the other side's file names for the
/// same stem, or none outside the C family.
pub fn counterpart_names(path: &Path) -> Option<Vec<String>> {
    let (_, stem, ext) = split(path)?;
    let headers = HEADERS.contains(&ext.as_str());
    let sources = SOURCES.contains(&ext.as_str());
    if !headers && !sources {
        return None;
    }
    let others: &[&str] = if headers { &SOURCES } else { &HEADERS };
    Some(others.iter().map(|e| format!("{stem}.{e}")).collect())
}

/// headerSource.ts rankCounterparts: same-folder hits first, else the
/// nearest folder by shared prefix. Pure, unit-tested below.
pub fn rank_counterparts(path: &Path, candidates: Vec<String>) -> Vec<String> {
    let Some((dir, _, _)) = split(path) else { return Vec::new() };
    let mut unique: Vec<String> = candidates;
    unique.sort();
    unique.dedup();
    unique.retain(|c| Path::new(c) != path);
    let local: Vec<String> = unique.iter().filter(|c| Path::new(c).parent() == Some(dir.as_path())).cloned().collect();
    if !local.is_empty() {
        return local;
    }
    let root = path.to_path_buf();
    // No same-folder hit: rank every candidate by shared path prefix
    // with the file, nearest folder first (headerSource.ts sharedPrefix).
    unique.sort_by(|a, b| {
        let shared = |c: &str| Path::new(c).components().zip(root.components()).take_while(|(x, y)| x == y).count();
        shared(b).cmp(&shared(a)).then_with(|| a.cmp(b))
    });
    unique
}

/// headerSource.ts switchHeaderSource: clangd's answer first, else the
/// top-ranked same-name counterpart. `Ok(None)` is the plain no-answer
/// case; the caller shows the "No header or source file found" hint.
pub async fn switch_header_source(
    host: &ide_host::Host,
    request: ide_core::RequestId,
    doc: ide_core::DocId,
    path: &Path,
) -> ide_core::IdeResult<Option<PathBuf>> {
    if let Some(answer) = ide_host::ops::lsp::lsp_switch_source_header(host, WindowRegistry::MAIN, request, doc).await?
    {
        return Ok(Some(PathBuf::from(answer)));
    }
    let Some(names) = counterpart_names(path) else { return Ok(None) };
    let mut found = Vec::new();
    for name in names {
        if let Ok(paths) = ide_host::ops::nav::find_files_named(host, WindowRegistry::MAIN, name).await {
            found.extend(paths.into_iter().map(|p| p.to_string_lossy().into_owned()));
        }
    }
    Ok(rank_counterparts(path, found).into_iter().next().map(PathBuf::from))
}

/// Cancels a stale switch request, tree/mod.rs's libs_request pattern.
pub fn cancel_switch(host: &ide_host::Host, request: ide_core::RequestId) {
    host.cancel_request(request);
}

/// The shell's request id source (ipc::next_request_id is the workbench's).
pub fn next_request_id() -> ide_core::RequestId {
    ipc::next_request_id()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counterpart_names_swap_sides() {
        assert_eq!(
            counterpart_names(Path::new("src/lib.cpp")).unwrap(),
            vec!["lib.h", "lib.hh", "lib.hpp", "lib.hxx", "lib.h++", "lib.cuh"]
        );
        assert_eq!(counterpart_names(Path::new("src/lib.h")).unwrap().first().unwrap(), "lib.c");
        assert_eq!(counterpart_names(Path::new("src/lib.rs")), None);
        assert_eq!(counterpart_names(Path::new("src/.hidden")), None);
    }

    #[test]
    fn rank_prefers_same_folder_then_nearest() {
        let path = Path::new("/p/a/one.cpp");
        let ranked = rank_counterparts(
            path,
            vec![
                "/p/b/two.h".to_string(),
                "/p/a/one.h".to_string(),
                "/p/b/one.h".to_string(),
                "/p/a/one.h".to_string(),
            ],
        );
        assert_eq!(ranked, vec!["/p/a/one.h".to_string()]);
        let ranked = rank_counterparts(path, vec!["/p/b/one.h".to_string(), "/q/one.h".to_string()]);
        assert_eq!(ranked, vec!["/p/b/one.h".to_string(), "/q/one.h".to_string()]);
        assert!(rank_counterparts(path, vec!["/p/a/one.cpp".to_string()]).is_empty());
    }
}
