//! The commit half of the Commit tool window (CommitView.tsx + changeOps.tsx):
//! inclusion checkboxes with the reference's default rules, the commit plan
//! (planCommit, changes.ts) folded into CommitOptions.stage/exclude, the
//! Amend toggle with its HEAD-message preview (setAmend, commitStore.ts),
//! author fields and sign-off (CommitAuthorFields.tsx, CommitOptions.tsx),
//! the commit checks' client-side half (commitChecks.tsx), and the
//! `vcs_commit` host call. Partial hunks are a non-goal this round; the
//! amend-of-older-commits target (amendTarget, AmendTargetMenu.tsx) rides
//! CommitOptions.amend_target and the AmendConflict recovery below.

use super::{ChangeKind, FileRow};
use ide_core::RequestId;
use ide_core::ipc_path::IpcPath;
use ide_gpui::platform::window::WindowRegistry;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// The Git author override (CommitAuthor, CommitAuthorFields.tsx:20-23):
/// `Name <email>` plus an optional ISO-8601 date; blank author keeps the
/// configured user, blank date uses the current time (the input's titles).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitAuthor {
    pub author: String,
    pub author_date: Option<String>,
}

impl CommitAuthor {
    pub fn is_set(&self) -> bool {
        !self.author.trim().is_empty() || self.author_date.as_deref().is_some_and(|d| !d.trim().is_empty())
    }
}

/// What the commit panel's options carry into CommitOptions (CommitOptions.tsx:
/// the Sign-off checkbox :184, CommitAuthorFields' onChange into commitStore).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitSettings {
    /// Amend the last commit instead of creating one (setAmend, commitStore.ts:415).
    pub amend: bool,
    /// `--signoff` (signOff, commitStore.ts:47).
    pub sign_off: bool,
    /// False skips the pre-commit and commit-msg hooks (`--no-verify`).
    pub run_hooks: bool,
    /// The author override, blank = Git's configured user.
    pub author: CommitAuthor,
}

/// A file's inclusion state (CheckState, changes.ts): `All` commits both its
/// sides, `None` keeps it out. The reference's `staged`/`hunks` are staging-area
/// and partial-commit states; without those features every row is all-or-none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    All,
    None,
}

impl Check {
    pub fn is_on(self) -> bool {
        matches!(self, Check::All)
    }
}

/// Whether a row is staged on one side and modified on the other, the reference's
/// isPartiallyStaged (changes.ts): the kinds that count are anything but an
/// untracked or conflicged unstaged side. The reference feeds this into
/// commitsStagedPart to pick the "staged" checkbox; without the staging area
/// every checked row commits whole, so nothing calls it yet. Kept with its test
/// for the next slice (staged/unstaged split rows).
#[allow(dead_code)]
pub fn is_partially_staged(row: &FileRow) -> bool {
    let (staged, unstaged) = (row.staged, row.unstaged);
    staged.is_some()
        && unstaged.is_some()
        && unstaged != Some(ChangeKind::Untracked)
        && unstaged != Some(ChangeKind::Conflicted)
        && staged != Some(ChangeKind::Conflicted)
}

/// A partially staged file whose commit takes only the staged part by default
/// (commitsStagedPart, changes.ts). A file added to the index and then edited
/// commits whole: its staged side is a snapshot, not a selection. Nothing calls
/// it without the staging area yet; kept for the next slice.
#[allow(dead_code)]
pub fn commits_staged_part(row: &FileRow) -> bool {
    is_partially_staged(row) && row.staged != Some(ChangeKind::Added)
}

/// The checkbox a row starts with (initialCheck, changes.ts): rows in Changes
/// are checked, unversioned files and unresolved conflicts are opt-in like
/// IDEA. Rows outside any group are not listed at all.
pub fn initial_check(row: &FileRow) -> Check {
    match row.group() {
        Some(super::Group::Changes) => Check::All,
        _ => Check::None,
    }
}

/// Aggregate checkbox state of a group's rows (aggregateCheck, changes.ts):
/// checked when every row is on, indeterminate when some are.
pub fn aggregate_check(rows: &[Check]) -> (bool, bool) {
    let on = rows.iter().filter(|c| c.is_on()).count();
    let checked = !rows.is_empty() && on == rows.len();
    let indeterminate = on > 0 && on < rows.len();
    (checked, indeterminate)
}

/// What a commit of the checked rows takes beyond the index and what staged
/// changes it leaves out (planCommit, changes.ts). Both lists are UI path
/// strings (stripSlash): repo-root-relative is what the backend expects.
///
/// The reference only fills `stage` when the staging area is on (its default
/// checkboxes commit the index plus working-tree content through `stage`).
/// This port keeps the reference's checkbox model: a checked row with an
/// unstaged side goes to `stage` so its working-tree content commits; an
/// unchecked staged row goes to `exclude` so its staged part stays staged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitPlan {
    /// Files committed with their working-tree content, staged or not.
    pub stage: Vec<String>,
    /// Staged files left out; they stay staged afterwards.
    pub exclude: Vec<String>,
    /// The rows the commit includes, for the success note.
    pub included: usize,
}

/// `path` as the UI and the backend compare them (stripSlash, model.ts): the
/// IpcPath string without a trailing slash.
fn strip_slash(path: &std::path::Path) -> String {
    let s = path.to_string_lossy().into_owned();
    if s.len() > 1 && s.ends_with('/') { s[..s.len() - 1].to_owned() } else { s }
}

/// The staged rename's old path (renamedFromPath, changes.ts): the row's full
/// path is the new file, `rel_path` its repo-relative tail, so the root prefix
/// plus `renamed_from` names the old one. `None` when the tail does not match
/// (a path outside the repository).
pub fn renamed_from_path(row: &FileRow) -> Option<String> {
    let old = row.renamed_from.as_deref()?;
    let path = strip_slash(&row.path);
    let rel = row.rel_path.as_str();
    let root = path.strip_suffix(rel)?;
    Some(format!("{root}{old}"))
}

/// Folds a status snapshot and the checkbox overrides into a plan. Rows with
/// their group's default unless overridden, the plan built like the reference:
/// checked + unstaged -> stage, unchecked + staged (and its rename's old path)
/// -> exclude.
pub fn plan_commit(rows: &[FileRow], checks: &HashMap<PathBuf, Check>) -> CommitPlan {
    let mut plan = CommitPlan::default();
    for row in rows {
        let check = checks.get(&row.path).copied().unwrap_or_else(|| initial_check(row));
        let path = strip_slash(&row.path);
        let listed = row.group().is_some();
        let staged = row.staged.is_some() && row.staged != Some(ChangeKind::Conflicted);
        // Not listed (added then deleted, ignored): a staged part still stays out.
        if !listed {
            if staged && row.unstaged != Some(ChangeKind::Ignored) {
                plan.exclude.push(path);
            }
            continue;
        }
        if !check.is_on() {
            if staged {
                plan.exclude.push(path);
                // A staged rename is a deletion + addition: leaving the deletion
                // in would commit it (planCommit's renamedFromPath push).
                if let Some(old) = renamed_from_path(row) {
                    plan.exclude.push(old);
                }
            }
            continue;
        }
        if row.unstaged.is_some() {
            plan.stage.push(path);
        }
        plan.included += 1;
    }
    plan
}

/// Whether the Commit button can run (canCommit, CommitView.tsx): a message,
/// something included, not already committing. Amend is allowed to commit
/// with nothing included only when it reuses HEAD's message (changeOps.tsx:
/// `!message.trim() && !amend` blocks an empty non-amend message; the backend
/// takes `--no-edit` for an empty amend message).
pub fn can_commit(message: &str, plan: &CommitPlan, busy: bool, amend: bool) -> bool {
    if busy {
        return false;
    }
    if amend {
        return true;
    }
    !message.trim().is_empty() && plan.included > 0
}

/// The amend preview (setAmend, commitStore.ts:415-440 + AmendPreview,
/// amendPreview.ts): checking Amend swaps the message for HEAD's and keeps
/// the typed draft; unchecking restores the draft unless the amend message
/// was edited meanwhile (amendData, commitStore.ts:409-411). A single
/// commit's subject stands in for the commit-summary strip the reference
/// builds from its full preview node; files list and committer-differs
/// warning are honest non-goals (they need the file-diff surface).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmendPreview {
    /// HEAD's commit id, what the amend would rewrite.
    pub head: String,
    /// HEAD's full message, shown in the box.
    pub message: String,
    /// The first line of it, the summary label.
    pub summary: String,
}

/// What toggling Amend does to the message state (setAmend on/off,
/// commitStore.ts:425-456): on -> HEAD's message with the draft kept, off ->
/// the draft back unless the amend message was edited (the reference compares
/// against amendData.amend). Pure; the HEAD read is the caller's job.
pub fn amend_message_swap(on: bool, draft: &str, amend_message: &str, edited_amend: &str) -> (String, bool) {
    if on {
        (amend_message.to_string(), true)
    } else if amend_message == edited_amend {
        (draft.to_string(), false)
    } else {
        // Edited while amending: the edit wins, like the reference's
        // `state.message === data.amend` guard on restore.
        (edited_amend.to_string(), false)
    }
}

/// A body line the rewrap leaves alone (isPreservedBodyLine,
/// commitMessageReformat.ts:9-16): blank, indented, a list item, a
/// quote/comment, or a git trailer (`Signed-off-by:`, `Fixes: #12`,
/// `BREAKING CHANGE:`) so the trailer block keeps its place at the end.
fn preserved_body_line(line: &str) -> bool {
    if line.trim().is_empty() || line.starts_with([' ', '\t']) {
        return true;
    }
    let trimmed = line.trim_start();
    if trimmed.starts_with(['>', '#']) {
        return true;
    }
    if trimmed.strip_prefix(['-', '*', '+']).is_some_and(|rest| rest.starts_with(' ')) {
        return true;
    }
    // LIST_ITEM_RE's `\d+[.)]\s` ordered-list arm.
    let digits = trimmed.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 {
        let after = &trimmed[digits..];
        if (after.starts_with(". ") || after.starts_with(") ")) {
            return true;
        }
    }
    is_trailer(trimmed)
}

/// TRAILER_RE (commitMessageReformat.ts:5-7): `Token: value`,
/// `Token #value` (Fixes: #12, Closes #8325) or Conventional Commits'
/// `BREAKING CHANGE:` footer.
fn is_trailer(trimmed: &str) -> bool {
    let (token, rest) = match trimmed.find([':', '#']) {
        Some(at) => (&trimmed[..at], &trimmed[at..]),
        None => return false,
    };
    if token == "BREAKING CHANGE" {
        return rest.starts_with(':');
    }
    let mut chars = token.chars();
    if !matches!(chars.next(), Some(c) if c.is_ascii_alphabetic()) {
        return false;
    }
    token.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && (rest.starts_with(": ") || rest.starts_with('#'))
}

/// wrapParagraph (commitMessageReformat.ts:31-44): re-join the paragraph
/// and re-split at word boundaries under `limit` columns.
fn wrap_paragraph(lines: &[&str], limit: usize) -> Vec<String> {
    let joined = lines.join(" ");
    let words: Vec<&str> = joined.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut wrapped = Vec::new();
    let mut current = String::from(words[0]);
    for word in &words[1..] {
        if current.len() + 1 + word.len() <= limit {
            current.push(' ');
            current.push_str(word);
        } else {
            wrapped.push(std::mem::take(&mut current));
            current = word.to_string();
        }
    }
    wrapped.push(current);
    wrapped
}

/// reformatCommitMessage (commitMessageReformat.ts:54-77): re-wraps prose
/// paragraphs in the commit message body to `limit` columns at word
/// boundaries. The subject line, blank lines, indented blocks, list
/// items, quotes/comments and git trailers stay untouched.
pub fn reformat_commit_message(message: &str, limit: u32) -> String {
    let limit = limit as usize;
    if limit < 1 || !message.contains('\n') {
        return message.to_string();
    }
    let lines: Vec<&str> = message.split('\n').collect();
    let mut out: Vec<String> = vec![lines[0].to_string()];
    let mut paragraph: Vec<&str> = Vec::new();
    for line in &lines[1..] {
        if preserved_body_line(line) {
            out.extend(wrap_paragraph(&paragraph, limit));
            paragraph.clear();
            out.push((*line).to_string());
        } else {
            paragraph.push(line);
        }
    }
    out.extend(wrap_paragraph(&paragraph, limit));
    out.join("\n")
}

/// The built-in checks, the reference's builtinChecks ids (commitChecks.tsx
/// :526-623); the render site turns the id into the catalog title key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckTitle {
    Rebase,
    DetachedHead,
    FileNames,
    LargeFiles,
    LineSeparators,
    /// The reference's advanced checks (commitChecks.tsx:599/608/620):
    /// registered ids whose run needs editor services the panel has no
    /// reach into; carried so their settings rows and titles exist.
    Analysis,
    Todo,
    Tests,
}

/// The check's title key (the builtinChecks titles, commitChecks.tsx:526-623);
/// the render site applies the active catalogs through tx().
pub fn title_key(id: CheckTitle) -> &'static str {
    match id {
        CheckTitle::Rebase => "Commit during rebase",
        CheckTitle::DetachedHead => "Commit in detached HEAD",
        CheckTitle::FileNames => "File names",
        CheckTitle::LargeFiles => "Large files",
        CheckTitle::LineSeparators => "Line separators",
        CheckTitle::Analysis => "Code analysis",
        CheckTitle::Todo => "TODO",
        CheckTitle::Tests => "Run Tests",
    }
}

/// The check's stable registry id, exactly the reference's builtinChecks
/// `id` strings (commitChecks.tsx:523-633): vcs.rebase, vcs.detachedHead,
/// vcs.fileNames, vcs.largeFiles, vcs.analysis, vcs.todo, vcs.tests,
/// vcs.crlf.
pub fn check_id(id: CheckTitle) -> &'static str {
    match id {
        CheckTitle::Rebase => "vcs.rebase",
        CheckTitle::DetachedHead => "vcs.detachedHead",
        CheckTitle::FileNames => "vcs.fileNames",
        CheckTitle::LargeFiles => "vcs.largeFiles",
        CheckTitle::LineSeparators => "vcs.crlf",
        CheckTitle::Analysis => "vcs.analysis",
        CheckTitle::Todo => "vcs.todo",
        CheckTitle::Tests => "vcs.tests",
    }
}

/// The post-commit tests notification key (postCommitChecks.tsx:42). The
/// post-commit runtime itself is a non-goal of this lane; the key is the
/// stable id the runtime and its settings surface share.
pub const POST_COMMIT_TESTS_NOTIFICATION_KEY: &str = "vcs.postCommitTests";

/// One before-commit problem the panel shows (CommitProblem,
/// commitChecks.tsx:458-465): errors hold the commit back, warnings show
/// without stopping it (the Commit button keeps working for warnings).
#[derive(Clone, Debug, PartialEq)]
pub struct CommitProblem {
    /// The check that found it; title_key renders its name.
    pub title: CheckTitle,
    /// The message's catalog key with its params; the render site applies
    /// the active catalogs (Pure data, unit-testable without a catalog).
    pub text: (&'static str, Vec<(&'static str, String)>),
    /// An error holds the commit back; the panel's Commit turns into the
    /// reference's "Commit Anyway" path on the next press.
    pub severity: CheckSeverity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckSeverity {
    Error,
    Warning,
}

/// The reference's default limits and toggles (workflowSettings.ts:333-344,
/// defaults at :343 largeFileMb 50, warnCrlf/warnDetachedHead/warnLargeFiles/
/// warnBadFileNames all true). The port has no settings page, so these are
/// the fixed defaults, documented instead of faked configurability.
pub const DEFAULTS: CheckDefaults = CheckDefaults { large_file_mb: 50 };

#[derive(Clone, Copy, Debug)]
pub struct CheckDefaults {
    pub large_file_mb: u64,
}

impl CheckDefaults {
    pub fn large_file_limit(self) -> u64 {
        self.large_file_mb.saturating_mul(1024 * 1024)
    }
}

/// IDEA's Windows filename rules (commitChecks.tsx:469-491): the reserved
/// device names plus the characters NTFS rejects, tested per path segment.
const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn windows_invalid(name: &str) -> bool {
    name.bytes().any(|b| b < 0x20) || name.chars().any(|c| matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*'))
}

/// The first path segment below `root` Windows rejects (badFileName,
/// commitChecks.tsx:473-491). Plain data, unit-testable.
pub fn bad_file_name(paths: &[String], root: &str) -> Option<(String, bool)> {
    for path in paths {
        let rel = path.strip_prefix(root).unwrap_or(path);
        for name in rel.trim_start_matches('/').split('/') {
            if name.is_empty() {
                continue;
            }
            let stem = name.split('.').next().unwrap_or(name);
            if WINDOWS_RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)) {
                return Some((name.to_string(), true));
            }
            if windows_invalid(name) {
                return Some((name.to_string(), false));
            }
        }
    }
    None
}

/// A file about to be committed with its working-tree size (the check inputs;
/// the reference asks the backend for the size via vcsCommitLargeFiles).
pub struct CheckFile {
    /// Repo-relative path, the label in problem texts (baseName).
    pub rel_path: String,
    pub size: u64,
    /// Effective change kind: only Added/Untracked/Renamed rows matter for
    /// the filename check (new paths only, commitChecks.tsx:560).
    pub kind: ChangeKind,
    /// True when the file's content carries CRLF endings (vcsCommitCrlfPaths).
    pub crlf: bool,
}

/// The repository state the head checks read (useVcs heads/operations,
/// commitChecks.tsx:502-551): detached HEAD and in-progress rebase.
pub struct CheckRepo {
    /// None = detached HEAD (BranchInfo.head).
    pub head_branch: Option<String>,
    /// Some("rebase"/"merge"/"cherry-pick") = the operation in progress.
    pub operation: Option<String>,
}

/// Runs the built-in client-side checks in the reference's order (builtinChecks,
/// commitChecks.tsx:523-660): rebase, detached HEAD, file names, large files,
/// CRLF. The reformat/import-optimize/LSP-analyze and TODO checks need
/// editor-service surfaces this panel has no reach into; they stay honest
/// non-goals here, not fake passes. Errors block, warnings only show.
pub fn run_commit_checks(
    files: &[CheckFile],
    root: &str,
    repo: &CheckRepo,
    defaults: CheckDefaults,
) -> Vec<CommitProblem> {
    let mut problems = Vec::new();
    if repo.operation.as_deref() == Some("rebase") {
        problems.push(CommitProblem {
            title: CheckTitle::Rebase,
            text: (
                "A rebase is in progress in {repo}. A commit created during this rebase may be lost.",
                vec![("repo", root.to_string())],
            ),
            severity: CheckSeverity::Error,
        });
    }
    if repo.head_branch.is_none() && repo.operation.is_none() {
        problems.push(CommitProblem {
            title: CheckTitle::DetachedHead,
            text: (
                "{repo} is in detached HEAD. Create a branch to keep new commits.",
                vec![("repo", root.to_string())],
            ),
            severity: CheckSeverity::Error,
        });
    }
    let added: Vec<String> = files
        .iter()
        .filter(|f| matches!(f.kind, ChangeKind::Added | ChangeKind::Untracked | ChangeKind::Renamed))
        .map(|f| f.rel_path.clone())
        .collect();
    if let Some((name, reserved)) = bad_file_name(&added, root) {
        let key = if reserved {
            "Some files use reserved names that are not allowed on Windows: '{name}'. If you commit, it will not be possible to check out the Git repository on Windows."
        } else {
            "Some of the file names contain characters that are not allowed on Windows: '{name}'. If you commit, it might not be possible to check out the Git repository on Windows."
        };
        problems.push(CommitProblem {
            title: CheckTitle::FileNames,
            text: (key, vec![("name", name)]),
            severity: CheckSeverity::Error,
        });
    }
    let limit = defaults.large_file_limit();
    let large: Vec<&CheckFile> = files.iter().filter(|f| f.size > limit).collect();
    if !large.is_empty() {
        let mb = large.iter().map(|f| f.size).sum::<u64>() / (1024 * 1024);
        let name = large[0].rel_path.rsplit('/').next().unwrap_or(&large[0].rel_path);
        let (key, params) = if large.len() == 1 {
            (
                "You are about to commit a large file into the repository: {name} ({size} MB). It is not recommended to store large files in a Git repository. Consider using Git LFS.",
                vec![("name", name.to_string()), ("size", mb.to_string())],
            )
        } else {
            (
                "You are about to commit {count} large files into the repository with the total size of {size} MB. It is not recommended to store large files in a Git repository. Consider using Git LFS.",
                vec![("count", large.len().to_string()), ("size", mb.to_string())],
            )
        };
        problems.push(CommitProblem {
            title: CheckTitle::LargeFiles,
            text: (key, params),
            severity: CheckSeverity::Error,
        });
    }
    let crlf: Vec<&CheckFile> = files.iter().filter(|f| f.crlf).collect();
    if !crlf.is_empty() {
        let names: Vec<String> =
            crlf.iter().take(5).map(|f| f.rel_path.rsplit('/').next().unwrap_or(&f.rel_path).to_string()).collect();
        let mut list = names.join(", ");
        if crlf.len() > 5 {
            list.push_str(", …");
        }
        let key = if crlf.len() == 1 {
            "{count} selected file has CRLF ({names})."
        } else {
            "{count} selected files have CRLF ({names})."
        };
        problems.push(CommitProblem {
            title: CheckTitle::LineSeparators,
            text: (key, vec![("count", crlf.len().to_string()), ("names", list)]),
            severity: CheckSeverity::Error,
        });
    }
    problems
}

/// Whether the problems hold the commit back (CommitCheckRun.blocked,
/// commitChecks.tsx:690: any error blocks).
pub fn checks_block(problems: &[CommitProblem]) -> bool {
    problems.iter().any(|p| p.severity == CheckSeverity::Error)
}

/// Paths to unstage and to discard for Rollback (rollbackPlan, changeOps.tsx
/// :547-563): a staged rename rolls back both sides, added files become
/// unversioned after unstaging and are only deleted when asked. Pure data
/// over the panel's rows, unit-testable.
pub fn rollback_plan(files: &[FileRow], delete_added: bool) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut unstage: Vec<PathBuf> = Vec::new();
    let mut discard: Vec<PathBuf> = Vec::new();
    for row in files {
        if row.staged.is_some() {
            unstage.push(row.path.clone());
            if row.staged == Some(ChangeKind::Renamed)
                && let Some(from) = renamed_from_path(row).map(PathBuf::from)
            {
                unstage.push(from.clone());
                discard.push(row.path.clone());
                discard.push(from);
                continue;
            }
        }
        match row.effective_kind() {
            Some(ChangeKind::Added) if !delete_added => {
                // Added without an index entry to take it out of stays on disk
                // as unversioned (rollbackPlan's else-branch).
                if row.staged.is_none() {
                    unstage.push(row.path.clone());
                }
            }
            _ => discard.push(row.path.clone()),
        }
    }
    (unstage, discard)
}

/// The backend's CRLF and large-file answers for the plan's included rows
/// (commitChecks.tsx :561-604: vcsCommitLargeFiles / vcsCommitCrlfPaths over
/// commitRepoFiles). Runs on the host like every VCS op; per-repo failures
/// degrade to the reference's `.catch(() => [])`, an empty answer. The
/// staged side of a partially staged row is the file the commit would carry
/// (commit_file_sources), so rel paths of fully-included rows suffice.
pub async fn run_backend_commit_checks(
    host: &Arc<ide_host::Host>,
    repo: Option<PathBuf>,
    paths: Vec<PathBuf>,
    options: &ide_vcs::CommitOptions,
    large_file_limit: u64,
) -> (Vec<String>, Vec<(String, u64)>) {
    let repo = repo.unwrap_or_default();
    let crlf = ide_host::ops::vcs::vcs_commit_crlf_paths(
        host,
        WindowRegistry::MAIN,
        repo.clone(),
        paths.clone(),
        options.clone(),
        RequestId::next(),
    )
    .await
    .unwrap_or_default();
    let large = ide_host::ops::vcs::vcs_commit_large_files(
        host,
        WindowRegistry::MAIN,
        repo.clone(),
        paths,
        options.clone(),
        large_file_limit,
        RequestId::next(),
    )
    .await
    .unwrap_or_default();
    // The ops answer with absolute paths; the check rows are keyed by repo
    // rel path, so fold both to rel.
    let rel = |p: &ide_core::IpcPath| {
        let raw = p.to_string_lossy();
        raw.strip_prefix(repo.to_string_lossy().as_ref()).unwrap_or(raw.as_ref()).trim_start_matches('/').to_string()
    };
    (crlf.iter().map(&rel).collect(), large.iter().map(|f| (rel(&f.path), f.size)).collect())
}

/// Folds the backend's answers into the check inputs the client-side rules
/// consume (commitChecks.tsx :572-604): CRLF flags the listed paths, large
/// files carry their sizes. Disk sizes and a local CRLF scan remain the
/// fallback for rows the backend did not answer (out-of-repo paths).
pub fn fold_backend_check_answers(files: &mut [CheckFile], crlf: &[String], large: &[(String, u64)]) {
    let crlf_paths: std::collections::HashSet<&str> = crlf.iter().map(String::as_str).collect();
    let large_sizes: HashMap<&str, u64> = large.iter().map(|(path, size)| (path.as_str(), *size)).collect();
    for file in files.iter_mut() {
        if crlf_paths.contains(file.rel_path.as_str()) {
            file.crlf = true;
        }
        if let Some(size) = large_sizes.get(file.rel_path.as_str()) {
            file.size = *size;
        }
    }
}

/// One commit's honest result for the panel to show (runOp, ops.ts: the error
/// notification body, the success note with the file count).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommitResult {
    /// The new HEAD id and how many files went in.
    Committed { head: String, files: usize },
    /// The backend's message, shown as-is; nothing was committed.
    Failed(String),
    /// A conflicted history replay left a prepared amend commit (ErrorData
    /// ::AmendConflict, commit_rewrite.rs:340); the id is what
    /// vcs_keep_amend_commit takes.
    AmendConflict { commit: String },
}

/// The CommitOptions a plan + settings pair carries (changeOps.tsx:250-262,
/// the same fold run_commit sends).
pub fn commit_options(
    plan: &CommitPlan,
    settings: &CommitSettings,
    amend_target: Option<&ide_vcs::AmendTarget>,
) -> ide_vcs::CommitOptions {
    let author = &settings.author;
    ide_vcs::CommitOptions {
        stage: plan.stage.iter().map(|p| IpcPath::from(p.as_str())).collect(),
        exclude: plan.exclude.iter().map(|p| IpcPath::from(p.as_str())).collect(),
        amend: settings.amend,
        sign_off: settings.sign_off,
        run_hooks: settings.run_hooks,
        author: author.is_set().then(|| author.author.clone()).filter(|a| !a.trim().is_empty()),
        author_date: author.author_date.clone().filter(|d| !d.trim().is_empty()),
        amend_target: amend_target.cloned(),
        ..Default::default()
    }
}

/// The primary repository's root (the port opens one project), read off
/// the host thread like run_commit does.
pub async fn primary_repo(host: &Arc<ide_host::Host>) -> Option<PathBuf> {
    let captured = host.clone();
    host.blocking(move || {
        let project = captured.project(WindowRegistry::MAIN)?;
        Ok(project.repos().primary().map(|r| r.root().to_path_buf()))
    })
    .await
    .unwrap_or(None)
}

/// The trailer completion context (commitTrailers.ts TrailerQuery):
/// the caret sits after a supported trailer key at the start of the
/// current line. Offsets are character counts, like the kit's positions
/// are for these ASCII keys and addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrailerQuery {
    /// Offset right after the `:` where `" Name <email>"` is inserted.
    pub replace_from: usize,
    /// End of the current line (exclusive of `\n`).
    pub replace_to: usize,
    /// Text typed after the trailer prefix and optional spaces, to the caret.
    pub query: String,
}

/// The trailer keys TRAILER_PREFIX_RE matches (commitTrailers.ts:1): each
/// case-insensitively, a colon and optional spaces after it.
const TRAILER_PREFIXES: [&str; 5] = ["co-authored-by:", "signed-off-by:", "reviewed-by:", "acked-by:", "tested-by:"];

/// trailerAuthorQuery (commitTrailers.ts:24): the completion context when
/// the caret sits after a supported trailer key at the start of the current
/// line, else None.
pub fn trailer_author_query(text: &str, caret: usize) -> Option<TrailerQuery> {
    let units: Vec<char> = text.chars().collect();
    let safe_caret = caret.min(units.len());
    let line_start = units[..safe_caret].iter().rposition(|&c| c == '\n').map_or(0, |at| at + 1);
    let line_end = units[safe_caret..].iter().position(|&c| c == '\n').map_or(units.len(), |at| safe_caret + at);
    let before: String = units[line_start..safe_caret].iter().collect();
    let lower = before.to_lowercase();
    for key in TRAILER_PREFIXES {
        let Some(after) = lower.strip_prefix(key) else { continue };
        let prefix_len = key.len() + after.len() - after.trim_start().len();
        return Some(TrailerQuery {
            replace_from: line_start + key.len(),
            replace_to: line_end,
            query: before.chars().skip(prefix_len).collect(),
        });
    }
    None
}

/// applyTrailerAuthor (commitTrailers.ts:51): inserts `" author"` right
/// after the trailer's colon, replacing the rest of that line. Offsets in
/// character counts, like the query they come from.
pub fn apply_trailer_author(text: &str, target: &TrailerQuery, author: &str) -> (String, usize) {
    let units: Vec<char> = text.chars().collect();
    let from = target.replace_from.min(units.len());
    let to = target.replace_to.max(from).min(units.len());
    let insert: Vec<char> = format!(" {author}").chars().collect();
    let next: String = units[..from].iter().chain(insert.iter()).chain(units[to..].iter()).collect();
    let caret = from + insert.len();
    (next, caret)
}

/// One ranked suggestion (TrailerAuthorSuggestion): the author and the
/// matched character indices for the highlight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrailerAuthorSuggestion {
    pub author: String,
    pub matched: Vec<usize>,
}

/// wordMatch (match.ts:33): substring, else word/camel-hump starts, no
/// subsequence fallback. Char indices, like the shell's fuzzy_match.
fn word_match(text: &str, query: &str) -> Option<Vec<usize>> {
    if query.is_empty() {
        return Some(Vec::new());
    }
    let t = text.to_lowercase();
    let q = query.to_lowercase();
    if let Some(at) = t.find(&q) {
        let start = t[..at].chars().count();
        return Some((0..q.chars().count()).map(|i| start + i).collect());
    }
    let mut out: Vec<usize> = Vec::new();
    let wanted: Vec<char> = q.chars().collect();
    let mut last: Option<char> = None;
    for (ci, c) in text.chars().enumerate() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        let idx = out.len();
        let adjacent = out.last() == Some(&(ci.saturating_sub(1)));
        let word_start = last.is_none_or(|p| [' ', '_', '-', '.', '/', '\\', ':'].contains(&p))
            || (c.is_uppercase() && !last.unwrap_or(' ').is_uppercase());
        if lower == wanted[idx] && (idx == 0 && (ci == 0 || word_start) || idx > 0 && (adjacent || word_start)) {
            out.push(ci);
            if out.len() == wanted.len() {
                return Some(out);
            }
        }
        last = Some(c);
    }
    None
}

/// matchTrailerAuthors (commitTrailers.ts:61): deduplicates and sorts the
/// history's authors, filters and ranks them for the query. A query typed
/// out in full keeps its single exact match (the caller hides the list).
pub fn match_trailer_authors(authors: &[String], query: &str) -> Vec<TrailerAuthorSuggestion> {
    let q = query.trim();
    let mut unique: Vec<&str> = authors.iter().map(|a| a.trim()).filter(|a| !a.is_empty()).collect();
    unique.sort_unstable();
    unique.dedup();
    if q.is_empty() {
        return unique
            .into_iter()
            .map(|a| TrailerAuthorSuggestion { author: a.to_string(), matched: Vec::new() })
            .collect();
    }
    let mut ranked: Vec<(TrailerAuthorSuggestion, u8)> = Vec::new();
    for author in unique {
        let Some(matched) = word_match(author, q) else { continue };
        let lower_author = author.to_lowercase();
        let lower_query = q.to_lowercase();
        let rank = if lower_author.starts_with(&lower_query) {
            0
        } else if lower_author.contains(&lower_query) {
            1
        } else if matched.first() == Some(&0) {
            2
        } else {
            3
        };
        ranked.push((TrailerAuthorSuggestion { author: author.to_string(), matched }, rank));
    }
    ranked.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.author.cmp(&b.0.author)));
    ranked.into_iter().map(|(s, _)| s).collect()
}

/// Runs the commit on the host runtime like the other VCS ops: `vcs_commit`
/// with the plan folded into the options (selectionOf, commitSelection.ts),
/// the primary repository's root as the repo (the port opens one project),
/// and the panel's Amend/sign-off/author settings (changeOps.tsx:250-262
/// options.author/authorDate/signOff/runHooks).
/// Partial hunks and amend-of-older-commits are reference features this
/// slice leaves out.
pub async fn run_commit(
    host: &Arc<ide_host::Host>,
    message: String,
    plan: &CommitPlan,
    settings: &CommitSettings,
    amend_target: Option<&ide_vcs::AmendTarget>,
) -> ide_core::IdeResult<CommitResult> {
    let message = message.trim().to_owned();
    // changeOps.tsx:272: an empty message is an amend reusing HEAD's; the
    // backend applies `--no-edit` for that case (ide-vcs write.rs).
    if message.is_empty() && !settings.amend {
        return Err(ide_core::IdeError::invalid("commit message is empty"));
    }
    let repo = primary_repo(host).await;
    let options = commit_options(plan, settings, amend_target);
    let files = plan.included;
    match ide_host::ops::vcs::vcs_commit(host, WindowRegistry::MAIN, repo, message, options).await {
        Ok(head) => Ok(CommitResult::Committed { head, files }),
        // The amend-conflict branch (changeOps.tsx:265-295): the recovery
        // offer gets the prepared commit's id, the panel's message stays.
        Err(e) => {
            if let Some(ide_core::error::ErrorData::AmendConflict { commit }) = e.data {
                return Ok(CommitResult::AmendConflict { commit });
            }
            Ok(CommitResult::Failed(e.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn row(rel: &str, staged: Option<ChangeKind>, unstaged: Option<ChangeKind>) -> FileRow {
        FileRow { path: PathBuf::from("/p").join(rel), rel_path: rel.to_string(), staged, unstaged, renamed_from: None }
    }

    fn checks(pairs: &[(&str, Check)]) -> HashMap<PathBuf, Check> {
        pairs.iter().map(|(rel, c)| (PathBuf::from("/p").join(rel), *c)).collect()
    }

    #[test]
    fn changes_rows_start_checked_others_opt_in() {
        assert_eq!(initial_check(&row("a", Some(ChangeKind::Modified), None)), Check::All);
        assert_eq!(initial_check(&row("a", None, Some(ChangeKind::Deleted))), Check::All);
        assert_eq!(initial_check(&row("a", None, Some(ChangeKind::Untracked))), Check::None, "unversioned is opt-in");
        assert_eq!(initial_check(&row("a", None, Some(ChangeKind::Conflicted))), Check::None, "conflicts are opt-in");
    }

    #[test]
    fn aggregate_check_matches_the_reference_rules() {
        assert_eq!(aggregate_check(&[]), (false, false), "an empty group is neither");
        assert_eq!(aggregate_check(&[Check::All, Check::All]), (true, false));
        assert_eq!(aggregate_check(&[Check::All, Check::None]), (false, true));
        assert_eq!(aggregate_check(&[Check::None, Check::None]), (false, false));
    }

    #[test]
    fn plan_matches_plancommit_of_the_reference() {
        let rows = vec![
            row("mod.rs", Some(ChangeKind::Modified), None), // checked, staged only
            row("edit.rs", Some(ChangeKind::Modified), Some(ChangeKind::Modified)), // checked, both sides -> stage
            row("fresh.txt", None, Some(ChangeKind::Untracked)), // opt-in, unchecked
            row("clash.rs", None, Some(ChangeKind::Conflicted)), // opt-in, unchecked
        ];
        let plan = plan_commit(&rows, &HashMap::new());
        assert_eq!(plan.stage, ["/p/edit.rs".to_string()]);
        assert!(plan.exclude.is_empty(), "nothing staged was left out: {:?}", plan.exclude);
        assert_eq!(plan.included, 2);

        // Unchecking a staged row moves it to exclude (and keeps the message count honest).
        let off = checks(&[("mod.rs", Check::None)]);
        let plan = plan_commit(&rows, &off);
        assert_eq!(plan.exclude, ["/p/mod.rs".to_string()]);
        assert_eq!(plan.included, 1);
    }

    #[test]
    fn unchecked_staged_rename_excludes_the_old_path_too() {
        let mut moved = row("new.rs", Some(ChangeKind::Renamed), None);
        moved.path = PathBuf::from("/repo/src/new.rs");
        moved.rel_path = "src/new.rs".into();
        moved.renamed_from = Some("src/old.rs".into());
        assert_eq!(renamed_from_path(&moved).as_deref(), Some("/repo/src/old.rs"));
        let plan = plan_commit(&[moved.clone()], &[(moved.path.clone(), Check::None)].into_iter().collect());
        assert_eq!(plan.exclude, ["/repo/src/new.rs".to_string(), "/repo/src/old.rs".to_string()]);
        assert_eq!(plan.included, 0);
    }

    #[test]
    fn added_then_deleted_row_only_excludes_its_staged_part() {
        // Added to the index, deleted from disk: not listed, no include, but
        // the staged addition must not sneak into the commit.
        let rows = vec![row("a", Some(ChangeKind::Added), Some(ChangeKind::Deleted))];
        let plan = plan_commit(&rows, &HashMap::new());
        assert_eq!(plan.exclude, ["/p/a".to_string()]);
        assert_eq!(plan.included, 0);
    }

    #[test]
    fn can_commit_needs_message_and_inclusion() {
        let plan = CommitPlan { included: 2, ..Default::default() };
        assert!(can_commit("fix: thing", &plan, false, false));
        assert!(!can_commit("fix: thing", &plan, true, false), "busy disables");
        assert!(!can_commit("   ", &plan, false, false), "blank message disables");
        assert!(!can_commit("fix", &CommitPlan::default(), false, false), "nothing included disables");
    }

    #[test]
    fn amend_commits_even_with_an_empty_plan() {
        // setAmend + the backend's `--no-edit`: amend rewrites HEAD without
        // needing a fresh message or new files.
        assert!(can_commit("", &CommitPlan::default(), false, true));
        assert!(can_commit("   ", &CommitPlan::default(), false, true));
        assert!(!can_commit("x", &CommitPlan::default(), true, true), "busy still disables amend");
    }

    #[test]
    fn amend_message_swap_keeps_the_draft_and_restores_it() {
        // setAmend on: HEAD's message replaces the typed draft (commitStore.ts:425-432).
        let (shown, amending) = amend_message_swap(true, "my draft", "head message", "");
        assert!(amending);
        assert_eq!(shown, "head message");
        // Off again: the draft comes back (amendData guard, :447-452).
        let (shown, amending) = amend_message_swap(false, "my draft", "head message", "head message");
        assert!(!amending);
        assert_eq!(shown, "my draft");
        // Edited while amending: the edit survives unchecking (state.message
        // !== data.amend in the reference).
        let (shown, _) = amend_message_swap(false, "my draft", "head message", "edited");
        assert_eq!(shown, "edited");
    }

    #[test]
    fn reformat_rewraps_body_at_word_boundaries() {
        // commitMessageReformat.test.tsx:39-67.
        let input = [
            "Subject line that is deliberately longer than thirty characters",
            "",
            "This is a long first paragraph that should be wrapped cleanly at word boundaries.",
            "",
            "Short start",
            "continues on the next line and should be reflowed together into lines under the limit.",
        ]
        .join("\n");
        let out = reformat_commit_message(&input, 30);
        assert_eq!(
            out,
            [
                "Subject line that is deliberately longer than thirty characters",
                "",
                "This is a long first paragraph",
                "that should be wrapped cleanly",
                "at word boundaries.",
                "",
                "Short start continues on the",
                "next line and should be",
                "reflowed together into lines",
                "under the limit.",
            ]
            .join("\n")
        );
    }

    #[test]
    fn reformat_keeps_subject_trailers_and_list_items() {
        let input = "Subject stays\n\nbody prose that goes past the wrap limit here\n\n- list item one\n> quoted\nSigned-off-by: A <a@b>\nCloses #12";
        let out = reformat_commit_message(input, 20);
        let lines: Vec<&str> = out.split('\n').collect();
        assert_eq!(lines[0], "Subject stays");
        assert_eq!(lines[1], "");
        assert!(lines[2..].iter().all(|l| l.len() <= 20
            || l.starts_with("- ")
            || l.starts_with('>')
            || l.contains(": ")
            || l.contains(" #")));
        assert!(out.contains("- list item one"));
        assert!(out.contains("> quoted"));
        assert!(out.contains("Signed-off-by: A <a@b>"));
        assert!(out.contains("Closes #12"));
    }

    #[test]
    fn reformat_without_newline_or_limit_returns_input() {
        // limit < 1 or no newline: unchanged (commitMessageReformat.ts:55).
        assert_eq!(reformat_commit_message("one line", 30), "one line");
        let multi = "a\nb";
        assert_eq!(reformat_commit_message(multi, 0), multi);
    }

    #[test]
    fn bad_file_names_follow_ideas_windows_rules() {
        // badFileName, commitChecks.tsx:473-491: reserved stems with or without
        // an extension, invalid characters, per path segment below the root.
        assert_eq!(bad_file_name(&["/repo/src/con.rs".into()], "/repo"), Some(("con.rs".into(), true)));
        assert_eq!(bad_file_name(&["/repo/src/LPT5.txt".into()], "/repo"), Some(("LPT5.txt".into(), true)));
        assert_eq!(bad_file_name(&["/repo/a<b.rs".into()], "/repo"), Some(("a<b.rs".into(), false)));
        assert_eq!(bad_file_name(&["/repo/src/ok.rs".into()], "/repo"), None, "a fine name passes");
        // Already-tracked names are not the commit's problem: the caller
        // filters to Added/Untracked/Renamed before asking.
    }

    fn check_file(rel: &str, size: u64, kind: ChangeKind, crlf: bool) -> CheckFile {
        CheckFile { rel_path: rel.into(), size, kind, crlf }
    }

    #[test]
    fn commit_checks_report_each_problem_in_the_reference_order() {
        let repo = CheckRepo { head_branch: None, operation: Some("rebase".into()) };
        let files = vec![
            check_file("src/huge.bin", DEFAULTS.large_file_limit() + 1, ChangeKind::Added, false),
            check_file("src/crlf.txt", 10, ChangeKind::Modified, true),
        ];
        let problems = run_commit_checks(&files, "/repo", &repo, DEFAULTS);
        let titles: Vec<CheckTitle> = problems.iter().map(|p| p.title).collect();
        // builtinChecks order (commitChecks.tsx:523): rebase first, detached
        // HEAD is suppressed while a rebase runs (commitHeadProblem :505-516).
        assert_eq!(titles, [CheckTitle::Rebase, CheckTitle::LargeFiles, CheckTitle::LineSeparators]);
    }

    #[test]
    fn commit_checks_flag_windows_names_large_files_and_crlf() {
        let repo = CheckRepo { head_branch: Some("main".into()), operation: None };
        let files = vec![
            check_file("src/con.rs", 10, ChangeKind::Added, false),
            check_file("big.bin", 51 * 1024 * 1024, ChangeKind::Added, false),
            check_file("crlf.txt", 10, ChangeKind::Modified, true),
            check_file("fine.rs", 10, ChangeKind::Modified, false),
        ];
        let problems = run_commit_checks(&files, "/repo", &repo, DEFAULTS);
        let titles: Vec<CheckTitle> = problems.iter().map(|p| p.title).collect();
        assert_eq!(titles, [CheckTitle::FileNames, CheckTitle::LargeFiles, CheckTitle::LineSeparators]);
        assert!(checks_block(&problems), "all built-ins are errors");
        let large = problems.iter().find(|p| p.title == CheckTitle::LargeFiles).unwrap();
        assert_eq!(
            large.text.0,
            "You are about to commit a large file into the repository: {name} ({size} MB). It is not recommended to store large files in a Git repository. Consider using Git LFS."
        );
        assert_eq!(
            render(large),
            "You are about to commit a large file into the repository: big.bin (51 MB). It is not recommended to store large files in a Git repository. Consider using Git LFS."
        );
        let crlf = problems.iter().find(|p| p.title == CheckTitle::LineSeparators).unwrap();
        assert_eq!(render(crlf), "1 selected file has CRLF (crlf.txt).");
    }

    #[test]
    fn detached_head_reports_when_no_rebase_runs() {
        let repo = CheckRepo { head_branch: None, operation: None };
        let problems = run_commit_checks(&[], "/repo", &repo, DEFAULTS);
        let titles: Vec<CheckTitle> = problems.iter().map(|p| p.title).collect();
        assert_eq!(titles, [CheckTitle::DetachedHead]);
        assert_eq!(render(&problems[0]), "/repo is in detached HEAD. Create a branch to keep new commits.");
    }

    /// The problem body through the English catalog, the render the panel
    /// paints (i18n.rs's own test pattern).
    fn render(problem: &CommitProblem) -> String {
        let catalog = ide_gpui::platform::i18n::TextCatalog::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
            "en",
        )
        .expect("English catalog loads");
        let params: Vec<(&str, &str)> = problem.text.1.iter().map(|(name, value)| (*name, value.as_str())).collect();
        catalog.tx(problem.text.0, &params)
    }

    #[test]
    fn a_clean_commit_has_no_problems() {
        let repo = CheckRepo { head_branch: Some("main".into()), operation: None };
        let files = vec![check_file("src/ok.rs", 100, ChangeKind::Modified, false)];
        assert!(run_commit_checks(&files, "/repo", &repo, DEFAULTS).is_empty());
    }

    #[test]
    fn a_real_commit_of_a_checked_change_lands_in_git() {
        let (_base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        // One modified tracked file, checked by default.
        std::fs::write(root.join("committed.txt"), "one\ntwo\n").unwrap();
        let state = host.runtime().block_on(super::super::load_changes(host.host())).unwrap();
        let rows = match state {
            super::super::VcsState::Loaded(groups) => {
                groups.groups.iter().flat_map(|(_, files)| files.iter().cloned()).collect::<Vec<_>>()
            }
            other => panic!("expected a loaded status, got {other:?}"),
        };
        assert_eq!(rows.len(), 1, "the modified file is the only change");
        let plan = plan_commit(&rows, &HashMap::new());
        assert_eq!(plan.included, 1);
        assert_eq!(plan.stage, [root.join("committed.txt").to_string_lossy().to_string()]);

        let result = host
            .runtime()
            .block_on(run_commit(host.host(), "second commit".into(), &plan, &CommitSettings::default(), None))
            .unwrap();
        let CommitResult::Committed { files, .. } = result else { panic!("expected a commit, got {result:?}") };
        assert_eq!(files, 1);
        // The commit is real: the log's subject is the message.
        let out =
            std::process::Command::new("git").args(["log", "-1", "--pretty=%s"]).current_dir(&root).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "second commit");
        // The status after it has nothing left.
        let state = host.runtime().block_on(super::super::load_changes(host.host())).unwrap();
        assert!(matches!(state, super::super::VcsState::Loaded(ref g) if g.is_empty()));
    }

    #[test]
    fn an_empty_message_is_rejected_before_the_backend_sees_it() {
        let (_base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        std::fs::write(root.join("committed.txt"), "one\ntwo\n").unwrap();
        let plan = CommitPlan { included: 1, ..Default::default() };
        assert!(
            host.runtime()
                .block_on(run_commit(host.host(), "   ".into(), &plan, &CommitSettings::default(), None))
                .is_err()
        );
    }

    #[test]
    fn rollback_plan_splits_unstage_and_discard_like_the_reference() {
        // A staged modified file: unstaged, then discarded.
        let (unstage, discard) = rollback_plan(&[row("a", Some(ChangeKind::Modified), None)], false);
        assert_eq!(unstage, [PathBuf::from("/p").join("a")]);
        assert_eq!(discard, [PathBuf::from("/p").join("a")]);
        // An unstaged-only modified file: discarded only.
        let (unstage, discard) = rollback_plan(&[row("b", None, Some(ChangeKind::Modified))], false);
        assert!(unstage.is_empty());
        assert_eq!(discard, [PathBuf::from("/p").join("b")]);
        // An added staged file without delete-added: unstaged only.
        let (unstage, discard) = rollback_plan(&[row("c", Some(ChangeKind::Added), None)], false);
        assert_eq!(unstage, [PathBuf::from("/p").join("c")]);
        assert!(discard.is_empty());
        // With delete-added it is discarded too.
        let (unstage, discard) = rollback_plan(&[row("c", Some(ChangeKind::Added), None)], true);
        assert_eq!(unstage, [PathBuf::from("/p").join("c")]);
        assert_eq!(discard, [PathBuf::from("/p").join("c")]);
    }

    #[test]
    fn rollback_plan_covers_both_sides_of_a_staged_rename() {
        let mut renamed = row("to.rs", Some(ChangeKind::Renamed), None);
        renamed.renamed_from = Some("from.rs".into());
        let (unstage, discard) = rollback_plan(&[renamed], false);
        assert_eq!(unstage, [PathBuf::from("/p").join("to.rs"), PathBuf::from("/p").join("from.rs")]);
        assert_eq!(discard, [PathBuf::from("/p").join("to.rs"), PathBuf::from("/p").join("from.rs")]);
    }

    #[test]
    fn backend_answers_flag_crlf_and_resize_large_files() {
        let mut files = vec![
            check_file("crlf.txt", 10, ChangeKind::Modified, false),
            check_file("big.bin", 10, ChangeKind::Modified, false),
            check_file("plain.rs", 10, ChangeKind::Modified, false),
        ];
        let crlf = vec!["crlf.txt".to_string()];
        let large = vec![("big.bin".to_string(), 60_000_000u64)];
        fold_backend_check_answers(&mut files, &crlf, &large);
        assert!(files[0].crlf, "the backend's CRLF answer wins over the disk scan");
        assert_eq!(files[1].size, 60_000_000, "the backend's size wins");
        assert!(!files[2].crlf);
        assert_eq!(files[2].size, 10, "unanswered rows keep the disk read");
    }

    #[test]
    fn the_backend_crlf_check_finds_windows_line_endings_in_a_real_repo() {
        let (_base, root) = super::super::tests::temp_repo();
        // The check honours core.autocrlf (a converting config silences the
        // warning); pin it off so the machine's global setting cannot mask
        // the CRLF the file really carries.
        let ok = std::process::Command::new("git")
            .args(["config", "core.autocrlf", "false"])
            .current_dir(&root)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git config core.autocrlf false failed");
        let host = super::super::tests::open_host(&root);
        std::fs::write(root.join("win.txt"), "one\r\ntwo\r\n").unwrap();
        let plan = CommitPlan {
            included: 1,
            stage: vec![root.join("win.txt").to_string_lossy().to_string()],
            ..Default::default()
        };
        let repo = host.runtime().block_on(primary_repo(host.host())).unwrap();
        let options = commit_options(&plan, &CommitSettings::default(), None);
        let (crlf, large) = host.runtime().block_on(run_backend_commit_checks(
            host.host(),
            Some(repo),
            vec![root.join("win.txt")],
            &options,
            DEFAULTS.large_file_limit(),
        ));
        assert_eq!(crlf, vec!["win.txt".to_string()], "the answer is the repo-relative path");
        assert!(large.is_empty());
    }

    #[test]
    fn check_ids_match_the_reference_registry_exactly() {
        // The builtinChecks id strings, commitChecks.tsx:523-633.
        assert_eq!(check_id(CheckTitle::Rebase), "vcs.rebase");
        assert_eq!(check_id(CheckTitle::DetachedHead), "vcs.detachedHead");
        assert_eq!(check_id(CheckTitle::FileNames), "vcs.fileNames");
        assert_eq!(check_id(CheckTitle::LargeFiles), "vcs.largeFiles");
        assert_eq!(check_id(CheckTitle::Analysis), "vcs.analysis");
        assert_eq!(check_id(CheckTitle::Todo), "vcs.todo");
        assert_eq!(check_id(CheckTitle::Tests), "vcs.tests");
        assert_eq!(check_id(CheckTitle::LineSeparators), "vcs.crlf");
    }

    #[test]
    fn post_commit_tests_key_matches_the_reference() {
        assert_eq!(POST_COMMIT_TESTS_NOTIFICATION_KEY, "vcs.postCommitTests");
    }

    #[test]
    fn trailer_query_matches_after_supported_keys() {
        // commitTrailers.ts: the five keys, case-insensitive, spaces after
        // the colon fold into nothing, other lines give no query.
        let text = "Subject\n\nCo-Authored-By: al";
        let q = trailer_author_query(text, text.len()).unwrap();
        assert_eq!(q.replace_from, "Subject\n\nCo-Authored-By:".len());
        assert_eq!(q.replace_to, text.len());
        assert_eq!(q.query, "al");
        assert!(trailer_author_query("x Co-Authored-By: al", 17).is_none());
        assert!(trailer_author_query("Note: al", 8).is_none());
        let spaced = "Signed-off-by:   al";
        let q = trailer_author_query(spaced, spaced.len()).unwrap();
        assert_eq!(q.query, "al");
    }

    #[test]
    fn apply_trailer_author_replaces_the_rest_of_the_line() {
        let text = "Subject\n\nCo-Authored-By: partial";
        let q = trailer_author_query(text, text.len()).unwrap();
        let (next, caret) = apply_trailer_author(text, &q, "Al <al@example.com>");
        assert_eq!(next, "Subject\n\nCo-Authored-By: Al <al@example.com>");
        assert_eq!(caret, next.len());
    }

    #[test]
    fn trailer_authors_dedupe_rank_and_hide_the_full_match() {
        let authors = vec![
            "Bob <b@x>".to_string(),
            " Alice <a@x> ".to_string(),
            "Alice <a@x>".to_string(),
            "Ada Lovelace".to_string(),
            String::new(),
        ];
        // Empty query: the sorted deduped list, no highlight.
        let all = match_trailer_authors(&authors, "");
        assert_eq!(
            all.iter().map(|s| s.author.as_str()).collect::<Vec<_>>(),
            ["Ada Lovelace", "Alice <a@x>", "Bob <b@x>"]
        );
        assert!(all.iter().all(|s| s.matched.is_empty()));
        // Prefix beats substring, both ahead of word-start humps.
        let ranked = match_trailer_authors(&authors, "ali");
        assert_eq!(ranked[0].author, "Alice <a@x>");
        assert_eq!(ranked[0].matched, vec![0, 1, 2]);
        // Hump initials match word starts (Ada's L); email separators like
        // `<` and `@` are not word starts, matching match.ts isWordStart.
        let hump = match_trailer_authors(&authors, "al");
        assert_eq!(hump[0].author, "Alice <a@x>");
        assert_eq!(hump[1].author, "Ada Lovelace");
        assert_eq!(hump[1].matched, vec![0, 4]);
        assert!(match_trailer_authors(&authors, "bx").is_empty());
        // No match: nothing to show.
        assert!(match_trailer_authors(&authors, "zz").is_empty());
    }
}
