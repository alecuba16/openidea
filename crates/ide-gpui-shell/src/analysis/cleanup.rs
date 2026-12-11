//! cleanup.ts: the file sets Code Cleanup and Reformat Code walk, and the
//! background run that cleans and saves each file (runOverFiles) through the
//! shared documents. `changedTextOnly`'s line ranges (vcsChangedRanges) have
//! no shell-side source yet, so a changed-text-only reformat formats the
//! whole file, the honest limit here.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ide_core::text::ChangeSet;
use ide_core::{IdeResult, TaskId};
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use ide_host::ops::doc::{doc_edit, doc_open, doc_save};
use ide_host::ops::fs::fs_read_dir;
use ide_host::ops::lsp::lsp_source_action_text;
use ide_vfs::{EntryKind, FileEntry};

use super::dialogs::{AnalysisScope, ReformatOptions, ReformatTarget};

/// cleanup.ts CONFIRM_ABOVE: runs over more files ask first.
pub const CONFIRM_ABOVE: usize = 100;

/// cleanup.ts walkFiles limit.
const WALK_LIMIT: usize = 5000;

/// cleanup.ts serverExtensions: extensions of languages that have a
/// language server (the only files a cleanup can change).
pub fn server_extensions(host: &Host) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for config in host.languages.all() {
        if !config.language_servers.is_empty() {
            for e in &config.extensions {
                out.insert(e.trim_start_matches('.').to_lowercase());
            }
        }
    }
    out
}

/// knownTextFile (cleanup.ts): an extension or file name of a language, or
/// no extension at all (scripts recognised by their shebang).
pub fn known_text_file(host: &Host) -> impl Fn(&str) -> bool + '_ {
    let mut extensions = std::collections::HashSet::new();
    let mut names: Vec<String> = Vec::new();
    for config in host.languages.all() {
        for e in &config.extensions {
            extensions.insert(e.trim_start_matches('.').to_lowercase());
        }
        names.extend(config.filenames.iter().cloned());
    }
    move |path: &str| {
        let name = name_of(path);
        let ext = ext_of(path);
        ext.is_empty() || extensions.contains(&ext) || names.iter().any(|n| n.eq_ignore_ascii_case(name))
    }
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn ext_of(path: &str) -> String {
    let name = name_of(path);
    match name.rfind('.') {
        Some(i) if i > 0 => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// cleanup.ts maskMatcher: comma- or semicolon-separated globs
/// (`*.sh, *.py`, `!*.min.js`), case-insensitive, empty matches everything.
pub fn mask_matches(mask: &str, name: &str) -> bool {
    let glob = |g: &str| -> Option<regex::Regex> {
        let mut escaped = String::with_capacity(g.len() * 2);
        for c in g.chars() {
            match c {
                '*' => escaped.push_str(".*"),
                '?' => escaped.push('.'),
                '.' | '+' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\' => {
                    escaped.push('\\');
                    escaped.push(c);
                }
                _ => escaped.push(c),
            }
        }
        regex::RegexBuilder::new(&format!("(?i)^{escaped}$")).build().ok()
    };
    let mut include = Vec::new();
    let mut exclude = Vec::new();
    for g in mask.split([',', ';']).map(str::trim).filter(|g| !g.is_empty()) {
        match g.strip_prefix('!') {
            Some(negated) => exclude.extend(glob(negated.trim())),
            None => include.extend(glob(g)),
        }
    }
    (include.is_empty() || include.iter().any(|re| re.is_match(name))) && !exclude.iter().any(|re| re.is_match(name))
}

/// cleanup.ts walkFiles: files under `dir` (all depths when `recursive`),
/// skipping ignored, excluded, hidden and symlink entries.
pub async fn walk_files(
    host: &Arc<Host>,
    dir: &str,
    recursive: bool,
    accept: impl Fn(&str) -> bool + Send + Sync,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut queue: Vec<String> = vec![dir.to_string()];
    while let Some(current) = queue.pop() {
        if out.len() >= WALK_LIMIT {
            break;
        }
        let Ok(entries) = fs_read_dir(host, WindowRegistry::MAIN, PathBuf::from(&current)).await else {
            continue;
        };
        for e in entries {
            let FileEntry { ignored, excluded, hidden, kind, path, .. } = e;
            if ignored || excluded || hidden || kind == EntryKind::Symlink {
                continue;
            }
            let path = path.display().to_string();
            if kind == EntryKind::Dir {
                if recursive {
                    queue.push(path);
                }
            } else if accept(&path) && out.len() < WALK_LIMIT {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// scope.ts changedFiles: files with uncommitted changes, deletions skipped.
pub async fn changed_files(host: &Arc<Host>) -> IdeResult<Vec<String>> {
    let status = ide_host::ops::vcs::vcs_status(host, WindowRegistry::MAIN).await?;
    Ok(status
        .into_iter()
        .filter(|s| s.unstaged != Some(ide_vcs::ChangeKind::Deleted) && s.staged != Some(ide_vcs::ChangeKind::Deleted))
        .map(|s| s.path.display().to_string())
        .collect())
}

/// scope.ts resolveScope for the scope-taking ops (inspect, duplicates,
/// structural): the backend SearchScope, or a message why there is none.
/// `changed` reads vcs status; the backend walks the rest itself.
pub async fn resolve_search_scope(host: &Arc<Host>, scope: &AnalysisScope) -> Result<ide_search::SearchScope, String> {
    match scope.kind {
        "project" => Ok(ide_search::SearchScope::Project),
        "directory" => {
            let trimmed = scope.directory.trim();
            if trimmed.is_empty() {
                return Err("Choose a directory".to_string());
            }
            Ok(ide_search::SearchScope::Directory { path: ide_core::IpcPath::from(trimmed) })
        }
        "file" => match scope.file.as_deref().or(scope.current_file.as_deref()) {
            Some(file) => Ok(ide_search::SearchScope::Files { paths: vec![ide_core::IpcPath::from(file)] }),
            None => Err("No file is open".to_string()),
        },
        "changed" => {
            let paths = changed_files(host).await.map_err(|e| e.message)?;
            if paths.is_empty() {
                return Err("There are no uncommitted files".to_string());
            }
            Ok(ide_search::SearchScope::Files { paths: paths.into_iter().map(ide_core::IpcPath::from).collect() })
        }
        "custom" => {
            let name = scope.custom.clone().ok_or("Choose a scope")?;
            let settings = ide_host::ops::project::settings_get(host, WindowRegistry::MAIN);
            settings
                .scopes
                .iter()
                .find(|s| s.name == name)
                .map(|s| ide_search::SearchScope::Pattern { pattern: s.pattern.clone() })
                .ok_or_else(|| "Choose a scope".to_string())
        }
        _ => Err("Choose a directory".to_string()),
    }
}

/// cleanup.ts cleanupFiles: the files of the scope a cleanup walks (the
/// languages with a language server), or a message why there are none.
pub async fn cleanup_files(host: &Arc<Host>, scope: &AnalysisScope) -> Result<Vec<String>, String> {
    let root = root_of(host);
    if root.is_empty() {
        return Err("No project is open".to_string());
    }
    let exts = server_extensions(host);
    let accept = move |p: &str| exts.contains(&ext_of(p));
    let files = match scope.kind {
        "file" => scope.file.as_deref().or(scope.current_file.as_deref()).into_iter().map(str::to_string).collect(),
        "directory" => {
            let trimmed = scope.directory.trim();
            if trimmed.is_empty() { Vec::new() } else { walk_files(host, trimmed, true, &accept).await }
        }
        "changed" => {
            let paths = changed_files(host).await.map_err(|e| e.message)?;
            paths.into_iter().filter(|p| accept(p)).collect()
        }
        _ => walk_files(host, &root, true, &accept).await,
    };
    if files.is_empty() { Err("No files with a language server in this scope".to_string()) } else { Ok(files) }
}

/// The project root, "" without a project (No project is open).
pub fn root_of(host: &Host) -> String {
    host.project(WindowRegistry::MAIN).map(|p| p.root.display().to_string()).unwrap_or_default()
}

/// The files Reformat Code's targets touch (reformatTargets): selected
/// files plus the directories' contents, mask-filtered, changed-only when
/// asked, sorted.
pub async fn reformat_targets(
    host: &Arc<Host>,
    targets: &[ReformatTarget],
    options: &ReformatOptions,
) -> IdeResult<Vec<String>> {
    let is_text = known_text_file(host);
    let mut found = std::collections::BTreeSet::new();
    for t in targets {
        if !t.dir && mask_matches(&options.mask, name_of(&t.path)) {
            found.insert(t.path.clone());
        }
    }
    for t in targets.iter().filter(|t| t.dir) {
        let accept = |p: &str| is_text(p) && mask_matches(&options.mask, name_of(p));
        for path in walk_files(host, &t.path, options.recursive, accept).await {
            found.insert(path);
        }
    }
    if options.changed_text_only {
        let changed: std::collections::HashSet<_> = changed_files(host).await?.into_iter().collect();
        found.retain(|p| changed.contains(p));
    }
    Ok(found.into_iter().collect())
}

/// One file's cleanup result (actions.ts FormatResult's two flags).
#[derive(Default, Clone, Copy)]
pub struct CleanupOutcome {
    pub applied: bool,
    pub no_formatter: bool,
}

/// actions.ts cleanup + cleanupFile: source.fixAll and
/// source.organizeImports over a text snapshot, then a format, each applied
/// as an edit batch against the shared document, and a save at the end.
/// fixAll defaults on, organizeImports and reformat per `options` flags.
pub async fn cleanup_file(
    host: &Arc<Host>,
    path: &str,
    fix_all: bool,
    optimize_imports: bool,
    reformat: bool,
) -> IdeResult<CleanupOutcome> {
    let file = PathBuf::from(path);
    let doc = doc_open(host, WindowRegistry::MAIN, file.clone()).await?;
    let mut version = doc.version;
    let mut text = doc.text.clone();
    let mut applied = false;
    // Each op answers edits over the current text snapshot (UTF-16 line/
    // col ranges); the batch applies against the shared document's version.
    macro_rules! apply {
        ($edits:expr) => {{
            let changes = edits_to_changes(&text, $edits);
            if !changes.is_empty() {
                let new_text = apply_changes(&text, &changes);
                version = doc_edit(host, WindowRegistry::MAIN, doc.id, version, ChangeSet { changes }).await?;
                text = new_text;
                true
            } else {
                false
            }
        }};
    }
    if fix_all && let Ok(edits) = source_action_edits(host, &file, &text, "source.fixAll").await {
        applied |= apply!(edits);
    }
    if optimize_imports && let Ok(edits) = source_action_edits(host, &file, &text, "source.organizeImports").await {
        applied |= apply!(edits);
    }
    let mut outcome_no_formatter = false;
    if reformat {
        match format_edits(host, &file, &text).await {
            Ok(Some(edits)) => {
                let changes = edits_to_changes(&text, edits);
                if !changes.is_empty() {
                    doc_edit(host, WindowRegistry::MAIN, doc.id, version, ChangeSet { changes }).await?;
                    applied = true;
                }
            }
            Ok(None) => outcome_no_formatter = true,
            Err(_) => outcome_no_formatter = true,
        }
    }
    doc_save(host, WindowRegistry::MAIN, doc.id).await?;
    Ok(CleanupOutcome { applied, no_formatter: outcome_no_formatter })
}

/// LSP line/col edits as UTF-16 offset changes against `text`, dropping
/// no-ops (a fix-all may echo the file unchanged).
fn edits_to_changes(text: &str, edits: Vec<ide_core::text::TextEdit>) -> Vec<ide_core::text::TextChange> {
    let offsets = utf16_line_offsets(text);
    let mut changes: Vec<_> = edits
        .into_iter()
        .map(|e| {
            let from = utf16_offset(&offsets, text, e.range.start);
            let to = utf16_offset(&offsets, text, e.range.end).max(from);
            ide_core::text::TextChange { from, to, insert: e.new_text }
        })
        .filter(|c| {
            let slice = utf16_slice(text, c.from as usize, c.to as usize);
            slice != c.insert
        })
        .collect();
    changes.sort_by_key(|c| c.from);
    changes
}

/// UTF-16 offsets of each line start (and the text's length).
fn utf16_line_offsets(text: &str) -> Vec<u32> {
    let mut offsets = Vec::new();
    let mut units = 0u32;
    for line in text.split_inclusive('\n') {
        offsets.push(units);
        units += line.encode_utf16().count() as u32;
    }
    offsets.push(units);
    offsets
}

/// A Pos (0-based line, UTF-16 col) as a UTF-16 offset into `text`.
fn utf16_offset(offsets: &[u32], text: &str, pos: ide_core::text::Pos) -> u32 {
    let line_start = offsets.get(pos.line as usize).copied().unwrap_or_else(|| *offsets.last().unwrap_or(&0));
    let line_len = offsets
        .get(pos.line as usize + 1)
        .copied()
        .unwrap_or_else(|| *offsets.last().unwrap_or(&0))
        .saturating_sub(line_start);
    line_start + pos.col.min(line_len).min(text.encode_utf16().count() as u32)
}

/// `text[from..to]` in UTF-16 units.
fn utf16_slice<'a>(text: &'a str, from: usize, to: usize) -> std::borrow::Cow<'a, str> {
    let mut units = 0usize;
    let mut byte_from = text.len();
    let mut byte_to = text.len();
    for (i, c) in text.char_indices() {
        if units == from {
            byte_from = i;
        }
        if units == to {
            byte_to = i;
        }
        units += c.len_utf16();
    }
    if units == from {
        byte_from = text.len();
    }
    if units == to {
        byte_to = text.len();
    }
    text.get(byte_from..byte_to.max(byte_from)).unwrap_or("").into()
}

/// Applies non-overlapping UTF-16 offset changes (the coordinate system of
/// ChangeSet, all against the original text).
fn apply_changes(text: &str, changes: &[ide_core::text::TextChange]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for c in changes {
        out.push_str(&utf16_slice(text, last, c.from as usize));
        out.push_str(&c.insert);
        last = (c.to as usize).max(last);
    }
    out.push_str(&utf16_slice(text, last, text.encode_utf16().count()));
    out
}

async fn source_action_edits(
    host: &Arc<Host>,
    path: &Path,
    text: &str,
    kind: &str,
) -> IdeResult<Vec<ide_core::text::TextEdit>> {
    lsp_source_action_text(
        host,
        WindowRegistry::MAIN,
        path.to_path_buf(),
        text.to_string(),
        kind.to_string(),
        ide_core::RequestId::next(),
    )
    .await
}

async fn format_edits(host: &Arc<Host>, path: &Path, text: &str) -> IdeResult<Option<Vec<ide_core::text::TextEdit>>> {
    let options = ide_lsp::types::FormatOptions { tab_size: 4, insert_spaces: true, on_save: false, tool: None };
    let edits =
        ide_host::ops::lsp::lsp_format_text(host, WindowRegistry::MAIN, path.to_path_buf(), text.to_string(), options)
            .await?;
    if edits.is_empty() {
        return Ok(None);
    }
    let meaningful = edits.iter().any(|e| {
        let offsets = utf16_line_offsets(text);
        let from = utf16_offset(&offsets, text, e.range.start);
        let to = utf16_offset(&offsets, text, e.range.end).max(from);
        utf16_slice(text, from as usize, to as usize) != e.new_text
    });
    Ok(meaningful.then_some(edits))
}

/// runOverFiles' progress (RunSummary), reported by the caller.
#[derive(Default)]
pub struct RunSummary {
    pub done: usize,
    pub formatted: usize,
    pub no_formatter: Vec<String>,
    pub cancelled: bool,
}

/// One background cleanup run. `cancelled` flips through the task cancel
/// handle; progress reports through the callback.
pub struct CleanupRun {
    pub cancel: Arc<AtomicBool>,
}

impl CleanupRun {
    pub fn new() -> Self {
        Self { cancel: Arc::new(AtomicBool::new(false)) }
    }

    /// The task id (the cancel handle registers under it).
    pub fn task_id(&self) -> TaskId {
        TaskId::next()
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// runOverFiles: each file cleanup + save, progress after each.
    pub async fn run_over_files(
        &self,
        host: &Arc<Host>,
        files: &[String],
        fix_all: bool,
        optimize_imports: bool,
        reformat: bool,
        on_file: impl Fn(usize),
    ) -> RunSummary {
        let mut summary = RunSummary::default();
        for path in files {
            if self.cancelled() {
                summary.cancelled = true;
                break;
            }
            let outcome = cleanup_file(host, path, fix_all, optimize_imports, reformat).await;
            match outcome {
                Ok(o) => {
                    if o.applied {
                        summary.formatted += 1;
                    }
                    if o.no_formatter {
                        summary.no_formatter.push(path.clone());
                    }
                }
                Err(_) => summary.no_formatter.push(path.clone()),
            }
            summary.done += 1;
            on_file(summary.done);
        }
        summary
    }
}

impl Default for CleanupRun {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_matches_the_ts_forms() {
        assert!(mask_matches("", "anything.rs"));
        assert!(mask_matches("*.sh, *.py", "run.py"));
        assert!(mask_matches("*.sh, *.py", "a/b/run.sh"));
        assert!(!mask_matches("*.sh, *.py", "run.js"));
        assert!(mask_matches("!*.min.js", "app.js"));
        assert!(!mask_matches("!*.min.js", "app.min.js"));
        assert!(mask_matches("*.SH", "RUN.sh"), "case-insensitive");
    }

    #[test]
    fn ext_and_name_helpers() {
        assert_eq!(ext_of("a/b/c.RS"), "rs");
        assert_eq!(ext_of("noext"), "");
        assert_eq!(ext_of(".hidden"), "");
        assert_eq!(name_of("a/b/c.txt"), "c.txt");
    }

    #[test]
    fn apply_edits_sorts_and_splices() {
        let text = "one\ntwo\nthree\n".to_string();
        let range = |sl: u32, sc: u32, el: u32, ec: u32| ide_core::text::Range {
            start: ide_core::text::Pos { line: sl, col: sc },
            end: ide_core::text::Pos { line: el, col: ec },
        };
        let edits = vec![
            ide_core::text::TextEdit { range: range(2, 0, 2, 5), new_text: "THREE".into() },
            ide_core::text::TextEdit { range: range(0, 0, 0, 3), new_text: "ONE".into() },
        ];
        let changes = edits_to_changes(&text, edits);
        assert_eq!(apply_changes(&text, &changes), "ONE\ntwo\nTHREE\n");
        let same = vec![ide_core::text::TextEdit { range: range(0, 0, 0, 3), new_text: "one".into() }];
        assert!(edits_to_changes(&text, same).is_empty(), "a no-op edit drops");
    }

    #[test]
    fn utf16_offsets_count_surrogate_pairs_once() {
        let text = "a😀b".to_string();
        let offsets = utf16_line_offsets(&text);
        assert_eq!(utf16_slice(&text, 1, 3), "😀");
        let pos = ide_core::text::Pos { line: 0, col: 3 };
        assert_eq!(utf16_offset(&offsets, &text, pos), 3);
    }
}
