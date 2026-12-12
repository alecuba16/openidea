//! Editor-side VCS surfaces the shell lacked: gutter change markers,
//! stage/unstage lines, inline blame and the blame popup.
//!
//! TS references (behavior ports, cited per piece):
//! - change markers + hunk fetch + stage/unstage lines: src/features/vcs/gutter.ts
//! - inline blame: src/features/vcs/inlineBlame.ts
//! - blame popup: src/features/vcs/BlamePopup.tsx
//! - actions: src/features/vcs/actions.tsx (vcs.stageGutterChange :1060,
//!   vcs.unstageGutterChange :1069, vcs.showDiffForLines :1078,
//!   vcs.annotate :1108)

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{LineDecoration, LineDecorationProvider};
use ide_core::IdeResult;
use ide_vcs::{BlameLine, HunkKind, LineHunk};
use std::cell::RefCell;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Change markers (gutter.ts)
// ---------------------------------------------------------------------------

/// One hunk as the editor paints it: the host's LineHunk with the staging
/// state's flags, gutter.ts's TrackedHunk/EditorHunk minus the CM offsets
/// (the shell maps rows directly).
#[derive(Clone, Debug, PartialEq)]
pub struct EditorHunk {
    pub kind: HunkKind,
    /// 0-based first line (IPC convention).
    pub start: u32,
    /// Lines in the current text; 0 for pure deletions.
    pub lines: u32,
    /// Original HEAD text of the hunk (rollback / show-diff).
    pub old_text: String,
    /// Staging state, when the repo's index was used (vcs_staging_line_hunks).
    pub staging: Option<StagingState>,
}

/// The staging half of a tracked hunk, gutter.ts's TrackedHunk.staging.
#[derive(Clone, Debug, PartialEq)]
pub struct StagingState {
    pub index_version: String,
    pub index_start: u32,
    pub index_lines: u32,
    pub index_text: String,
    pub staged: bool,
    pub unstaged: bool,
}

impl EditorHunk {
    /// From the plain (unstaged-only) host hunks, vcs_line_hunks' answer.
    pub fn from_line_hunks(hunks: &[LineHunk]) -> Vec<Self> {
        hunks
            .iter()
            .map(|h| EditorHunk {
                kind: h.kind,
                start: h.start,
                lines: h.lines,
                old_text: h.old_text.clone(),
                staging: None,
            })
            .collect()
    }

    /// From the staging answer, gutter.ts stagingHunks' mapping (index fields
    /// under `staging`, head fields on the hunk).
    pub fn from_staging(index_version: &str, hunks: &[ide_vcs::StagingLineHunk]) -> Vec<Self> {
        hunks
            .iter()
            .map(|h| EditorHunk {
                kind: h.kind,
                start: h.start,
                lines: h.lines,
                old_text: h.head_text.clone(),
                staging: Some(StagingState {
                    index_version: index_version.to_owned(),
                    index_start: h.index_start,
                    index_lines: h.index_lines,
                    index_text: h.index_text.clone(),
                    staged: h.staged,
                    unstaged: h.unstaged,
                }),
            })
            .collect()
    }

    /// The 0-based rows the marker paints: start..start+lines, a deletion
    /// (lines == 0) marks its start line only, gutter.ts buildMarkers.
    pub fn marker_rows(&self) -> Range<u32> {
        if self.lines == 0 { self.start..self.start + 1 } else { self.start..self.start + self.lines }
    }
}

/// The gutter mark color for a hunk kind, gutter.ts COLOR (the reference's
/// --gutter-added/modified/deleted tokens); the shell picks theme tokens.
pub fn mark_color(theme: &IslandsTheme, kind: HunkKind) -> gpui_kit::gpui::Hsla {
    match kind {
        HunkKind::Added => theme.success(),
        HunkKind::Modified => theme.warning(),
        HunkKind::Deleted => theme.danger(),
    }
}

/// The mark's whole-row band, the reference's quiet wash: the kind token at a
/// low alpha, the diagnostics gutter's MARK_BAND_ALPHA precedent.
const MARK_BAND_ALPHA: f32 = 0.25;

/// The provider that paints the change markers: one whole-row band per marked
/// row, same shape as the diagnostics GutterLineDecorations (gutter.rs).
pub struct ChangeMarksLineDecorations {
    hunks: Rc<RefCell<Vec<EditorHunk>>>,
}

impl ChangeMarksLineDecorations {
    pub fn new(hunks: Rc<RefCell<Vec<EditorHunk>>>) -> Self {
        Self { hunks }
    }
}

impl LineDecorationProvider for ChangeMarksLineDecorations {
    fn line_decorations(&self, rows: Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        let theme = ide_gpui::platform::theme::theme(cx);
        let hunks = self.hunks.borrow();
        let mut decorations = Vec::new();
        for hunk in hunks.iter() {
            let color = mark_color(theme, hunk.kind);
            let mut band = color;
            band.a *= MARK_BAND_ALPHA;
            for row in hunk.marker_rows() {
                let row = row as usize;
                if rows.contains(&row) {
                    decorations.push(LineDecoration::new(row).with_background(band));
                }
            }
        }
        decorations
    }
}

// ---------------------------------------------------------------------------
// Stage / unstage lines (gutter.ts updateStagedLines, rollbackEdit)
// ---------------------------------------------------------------------------

/// Line starts of a text (offset of each line's first byte), hunks.ts lineStarts.
pub fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

/// The rollback edit for one hunk applied to the staged text: replace the
/// index range with the chosen text, hunks.ts rollbackEdit. Returns the
/// (from, to, insert) byte edit against `index_text`.
///
/// `replacement` is the hunk's current text when staging (the working copy's
/// version moves into the index) or the hunk's HEAD text when unstaging (the
/// index range goes back to HEAD), gutter.ts updateStagedLines' edit map.
pub fn rollback_edit(
    index_text: &str,
    index_start: u32,
    index_lines: u32,
    index_starts: &[usize],
    replacement: &str,
) -> (usize, usize, String) {
    let from = index_starts[index_start as usize];
    let to = index_starts.get(index_start as usize + index_lines as usize).copied().unwrap_or(index_text.len());
    (from, to, replacement.to_owned())
}

/// The current text of a hunk's rows in `text`, hunks.ts currentHunkText.
pub fn current_hunk_text(text: &str, hunk: &EditorHunk, starts: &[usize]) -> String {
    let from = starts[hunk.start as usize];
    let end_row = hunk.start as usize + hunk.lines as usize;
    let to = starts.get(end_row).copied().unwrap_or(text.len());
    text[from..to].to_owned()
}

/// The next staged text for stage/unstage: the index text with each hunk's
/// index range replaced, edits applied bottom-up (gutter.ts sorts
/// from-descending so earlier splices keep their offsets). None when a
/// hunk's index version is stale (the TS throws; the shell drops the edit).
pub fn next_staged_text(
    index_text: &str,
    index_version: &str,
    working_text: &str,
    hunks: &[EditorHunk],
    stage: bool,
) -> Option<String> {
    let index_starts = line_starts(index_text);
    let working_starts = line_starts(working_text);
    let mut edits = Vec::new();
    for hunk in hunks {
        let staging = hunk.staging.as_ref()?;
        // All hunks of one edit share the index version (gutter.ts takes
        // hunks[0]'s); a mismatch means the index moved under us.
        if staging.index_version != index_version {
            return None;
        }
        let replacement =
            if stage { current_hunk_text(working_text, hunk, &working_starts) } else { hunk.old_text.clone() };
        edits.push(rollback_edit(index_text, staging.index_start, staging.index_lines, &index_starts, &replacement));
    }
    edits.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut next = index_text.to_owned();
    for (from, to, insert) in edits {
        next.replace_range(from..to, &insert);
    }
    Some(next)
}

// ---------------------------------------------------------------------------
// Host calls (the history/mod.rs spawn pattern: ops run on the host runtime,
// never a bare GPUI executor thread)
// ---------------------------------------------------------------------------

/// vcs_line_hunks on the host runtime, gutter.ts HunkFetcher's fetch: the
/// markers for a file computed against its current (unsaved) text.
pub async fn load_line_hunks(host: &Arc<ide_host::Host>, path: &Path) -> IdeResult<Vec<EditorHunk>> {
    let inner = host.clone();
    let path = path.to_owned();
    let hunks = host
        .runtime
        .spawn(async move {
            ide_host::ops::vcs::vcs_line_hunks(&inner, ide_gpui::platform::window::WindowRegistry::MAIN, path).await
        })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))??;
    Ok(EditorHunk::from_line_hunks(&hunks))
}

/// vcs_staging_line_hunks, gutter.ts stagingHunks: the staged/unstaged
/// split. None when the file has no index hunks (the op's Option).
pub async fn load_staging_hunks(host: &Arc<ide_host::Host>, path: &Path) -> IdeResult<Option<Vec<EditorHunk>>> {
    let inner = host.clone();
    let path = path.to_owned();
    let result = host
        .runtime
        .spawn(async move {
            ide_host::ops::vcs::vcs_staging_line_hunks(
                &inner,
                ide_gpui::platform::window::WindowRegistry::MAIN,
                path,
                None,
            )
            .await
        })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))??;
    Ok(result.map(|staging| EditorHunk::from_staging(&staging.index_version, &staging.hunks)))
}

/// vcs_staged_text + vcs_save_staged_text around the pure core: the
/// stage/unstage-lines edit, gutter.ts updateStagedLines. The TS throws on
/// a version mismatch; the shell returns an error the caller surfaces.
pub async fn save_next_staged_text(
    host: &Arc<ide_host::Host>,
    path: &Path,
    working_text: &str,
    hunks: &[EditorHunk],
    stage: bool,
) -> IdeResult<()> {
    let path = path.to_owned();
    let staged = load_staged_text(host, &path).await?;
    let Some(staged) = staged else {
        return Err(ide_core::IdeError::internal("no staged text"));
    };
    let next = next_staged_text(&staged.text, &staged.version, working_text, hunks, stage)
        .ok_or_else(|| ide_core::IdeError::internal("the staged version changed; retry"))?;
    let inner = host.clone();
    host.runtime
        .spawn(async move {
            ide_host::ops::vcs::vcs_save_staged_text(
                &inner,
                ide_gpui::platform::window::WindowRegistry::MAIN,
                path,
                staged.version,
                next,
            )
            .await
        })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))??;
    Ok(())
}

pub async fn load_staged_text(host: &Arc<ide_host::Host>, path: &Path) -> IdeResult<Option<ide_vcs::StagedText>> {
    let inner = host.clone();
    let path = path.to_owned();
    host.runtime
        .spawn(async move {
            ide_host::ops::vcs::vcs_staged_text(&inner, ide_gpui::platform::window::WindowRegistry::MAIN, path).await
        })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

/// vcs_blame with the live document text (inlineBlame.ts passes
/// doc.toString(); the op prefers an explicit text over the saved file).
pub async fn load_blame(host: &Arc<ide_host::Host>, path: &Path, text: &str) -> IdeResult<Vec<BlameLine>> {
    let inner = host.clone();
    let path = path.to_owned();
    let text = text.to_owned();
    host.runtime
        .spawn(async move {
            ide_host::ops::vcs::vcs_blame(
                &inner,
                ide_gpui::platform::window::WindowRegistry::MAIN,
                path,
                Some(text),
                None,
            )
            .await
        })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

/// vcs_log for one commit's full message, BlamePopup.tsx loadCommit: limit 1
/// at the commit id, then the matching row (the log may answer another id).
pub async fn load_commit_message(host: &Arc<ide_host::Host>, commit: &str) -> Option<ide_vcs::Commit> {
    let query = ide_vcs::LogQuery { branch: Some(commit.to_owned()), limit: 1, ..Default::default() };
    let inner = host.clone();
    let commits = host
        .runtime
        .spawn(async move {
            ide_host::ops::vcs::vcs_log(&inner, ide_gpui::platform::window::WindowRegistry::MAIN, None, query).await
        })
        .await
        .ok()
        .and_then(|result| result.ok())?;
    commits.into_iter().find(|c| c.id == commit)
}

/// vcs_ignore_blame_revision, actions.tsx's ignore-revision flow: adds the
/// commit to the repo's ignore file and re-blames.
pub async fn ignore_blame_revision(host: &Arc<ide_host::Host>, path: &Path, commit: &str) -> IdeResult<()> {
    let inner = host.clone();
    let path = path.to_owned();
    let commit = commit.to_owned();
    host.runtime
        .spawn(async move {
            ide_host::ops::vcs::vcs_ignore_blame_revision(
                &inner,
                ide_gpui::platform::window::WindowRegistry::MAIN,
                path,
                commit,
            )
            .await
        })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

// ---------------------------------------------------------------------------
// Blame (inlineBlame.ts, BlamePopup.tsx, blame.ts isUncommitted)
// ---------------------------------------------------------------------------

/// blame.ts ZERO: a commit of all zeros is the working copy's uncommitted
/// state, rendered as the fixed "You, now" label instead of a commit.
pub fn is_uncommitted(line: &BlameLine) -> bool {
    !line.commit.is_empty() && line.commit.bytes().all(|b| b == b'0')
}

/// The age unit the blame strip names, inlineBlame.ts relativeBlameDate's
/// units table. `(one, many)` are the catalog keys Intl.RelativeTimeFormat's
/// numeric-"always" output maps to ("1 hour ago", "{n} hours ago").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlameAgeUnit {
    Year,
    Month,
    Day,
    Hour,
    Minute,
}

impl BlameAgeUnit {
    /// The (singular, plural) catalog keys for this unit.
    pub fn ago_keys(self) -> (&'static str, &'static str) {
        match self {
            Self::Year => ("1 year ago", "{n} years ago"),
            Self::Month => ("1 month ago", "{n} months ago"),
            Self::Day => ("1 day ago", "{n} days ago"),
            Self::Hour => ("1 hour ago", "{n} hours ago"),
            Self::Minute => ("1 minute ago", "{n} minutes ago"),
        }
    }
}

/// The largest unit the age fills, inlineBlame.ts relativeBlameDate: the
/// count to format, None under a minute (the "now" bucket). The caller
/// formats the unit through the catalog (the TS goes through
/// Intl.RelativeTimeFormat, so the strip never embeds English unit words).
pub fn blame_age(time_ms: f64, now_ms: f64) -> Option<(u64, BlameAgeUnit)> {
    let seconds = ((now_ms - time_ms) / 1000.0).max(0.0) as u64;
    let (count, unit) = if seconds >= 365 * 86400 {
        (seconds / (365 * 86400), BlameAgeUnit::Year)
    } else if seconds >= 30 * 86400 {
        (seconds / (30 * 86400), BlameAgeUnit::Month)
    } else if seconds >= 86400 {
        (seconds / 86400, BlameAgeUnit::Day)
    } else if seconds >= 3600 {
        (seconds / 3600, BlameAgeUnit::Hour)
    } else if seconds >= 60 {
        (seconds / 60, BlameAgeUnit::Minute)
    } else {
        return None;
    };
    Some((count, unit))
}

/// inlineBlame.ts formatInlineBlame, the popup-free single-line label. The
/// age arrives pre-localized (`blame_age` + the catalog at the caller; empty
/// for the under-a-minute bucket). The uncommitted line keeps the reference's
/// fixed literal (its own locale key).
pub fn inline_blame_label(line: &BlameLine, age: &str, uncommitted_label: &str) -> String {
    if is_uncommitted(line) {
        return uncommitted_label.to_owned();
    }
    let summary = line.summary.split_whitespace().collect::<Vec<_>>().join(" ");
    if age.is_empty() {
        format!("{} · {}", line.author, summary)
    } else {
        format!("{}, {} · {}", line.author, age, summary)
    }
}

/// BlamePopup.tsx's header, the raw facts the popup lists: commit, author,
/// date, subject. Plain data; the caller localizes the labels.
pub struct BlameDetails {
    pub commit: String,
    pub author: String,
    pub email: String,
    pub time_ms: f64,
    pub subject: String,
    pub body: String,
}

/// BlamePopup.tsx: the commit's full message split into subject and body
/// (leading blank lines of the body dropped).
pub fn blame_details(line: &BlameLine, commit: Option<&ide_vcs::Commit>) -> BlameDetails {
    let (author, email, time_ms, message) = match commit {
        Some(c) => (c.author.clone(), c.email.clone(), c.time_ms, c.message.clone()),
        None => (line.author.clone(), String::new(), line.time_ms, line.summary.clone()),
    };
    let message = message.trim_end();
    let (subject, body) = match message.split_once('\n') {
        Some((subject, rest)) => (subject.to_owned(), rest.trim_start_matches('\n').to_owned()),
        None => (message.to_owned(), String::new()),
    };
    BlameDetails { commit: line.commit.clone(), author, email, time_ms, subject, body }
}

/// The hunks touched by the caret row or selection (gutter.ts
/// hunksInSelection, single-cursor edition): a deletion counts on the
/// line its marker is on.
pub fn hunks_at_row(hunks: &[EditorHunk], row: u32, to_row: u32) -> Vec<EditorHunk> {
    hunks
        .iter()
        .filter(|h| {
            if h.lines == 0 {
                (h.start..h.start + 1).any(|r| row <= r && r <= to_row)
            } else {
                h.start <= to_row && row < h.start + h.lines
            }
        })
        .cloned()
        .collect()
}

// ---------------------------------------------------------------------------
// The show-diff-for-lines popup (HunkPopup.tsx's diff body, shell edition)
// ---------------------------------------------------------------------------

/// The popup's data: the hunk's HEAD text against its current text, plus
/// the HunkPopup's own frame (HunkPopup.tsx): the hunk the popup hangs on
/// (its staging half decides which versions show and what rollback and
/// copy target) and its position in the file's hunk list (the counter).
#[derive(Clone, Debug, PartialEq)]
pub struct LineDiffPopupData {
    pub old_text: String,
    pub new_text: String,
    /// The popup's hunk, gutter.ts's EditorHunk with its optional staging
    /// state (HunkPopup's `stage`).
    pub hunk: EditorHunk,
    /// The hunk's 0-based index in the file's hunk list and the list's
    /// length (HunkPopup's `index` over `editorHunks(view.state)`); the
    /// counter shows only when the hunk is live and the list holds more
    /// than one.
    pub hunk_index: Option<usize>,
    pub hunk_total: usize,
}

impl LineDiffPopupData {
    /// HunkPopup.tsx:172: the text the Copy Original Text button copies.
    /// An unstaged hunk's original is the INDEX text (editing an unstaged
    /// hunk edits the staged version); a staged or plain hunk's original
    /// is the HEAD text.
    pub fn popup_original(&self) -> &str {
        match self.hunk.staging.as_ref() {
            Some(staging) if staging.unstaged => &staging.index_text,
            _ => &self.old_text,
        }
    }

    /// HunkPopup.tsx:174: `!view.state.readOnly && (!stage || (stage.unstaged
    /// && canStageEdit))` - the pane's read-only gate is the caller's
    /// (the shell passes `read_only`); the pure part here is the staging
    /// rule: a plain hunk always rolls back, a staged-only hunk never
    /// (rollback would lose the staged state), an unstaged hunk rolls
    /// back when it is still editable (`editable`, the shell's fresh +
    /// staging-area gate).
    pub fn can_rollback(&self, read_only: bool, editable: bool) -> bool {
        if read_only {
            return false;
        }
        match self.hunk.staging.as_ref() {
            None => true,
            Some(staging) => staging.unstaged && editable,
        }
    }

    /// gutter.ts rollbackHunks: the text a rollback splices over the
    /// hunk's current rows (`staging?.indexText ?? oldText`, the working
    /// copy's range replaced with it).
    pub fn rollback_text(&self) -> &str {
        match self.hunk.staging.as_ref() {
            Some(staging) => &staging.index_text,
            None => &self.old_text,
        }
    }

    /// HunkPopup.tsx:274: which version sections show. A staged hunk
    /// shows its HEAD text (the `versions` block's HEAD arm), an unstaged
    /// hunk shows the staged (index) text (the Staged (index) arm); a
    /// hunk with neither flag shows nothing here (the plain body
    /// already carries the HEAD text).
    pub fn versions(&self) -> Vec<(&'static str, &str)> {
        let Some(staging) = self.hunk.staging.as_ref() else { return Vec::new() };
        let mut versions = Vec::new();
        if staging.staged && !self.old_text.is_empty() {
            versions.push(("HEAD", self.old_text.as_str()));
        }
        if staging.unstaged && !staging.index_text.is_empty() {
            versions.push(("Staged (index)", staging.index_text.as_str()));
        }
        versions
    }

    /// stagingTitle (gutter.ts:90) when the hunk carries staging state,
    /// else HunkPopup's KIND_TITLE keys (HunkPopup.tsx:124).
    pub fn title_key(&self) -> &'static str {
        match self.hunk.staging.as_ref() {
            Some(staging) if staging.staged && staging.unstaged => "Staged and unstaged changes",
            Some(staging) if staging.staged => "Staged changes",
            Some(_) => "Unstaged changes",
            None => match self.hunk.kind {
                ide_vcs::HunkKind::Added => "Added lines",
                ide_vcs::HunkKind::Modified => "Modified lines",
                ide_vcs::HunkKind::Deleted => "Deleted lines",
            },
        }
    }
}

/// HunkPopup's counter source: the hunk's 0-based index over the live
/// list (the TS matches `start` and `oldStart`, which the shell's
/// EditorHunk expresses as start + old_text) and the list's length.
/// -1 when the hunk is no longer live (the TS's findIndex miss).
pub fn hunk_counter(hunks: &[EditorHunk], hunk: &EditorHunk) -> (Option<usize>, usize) {
    let index =
        hunks.iter().position(|h| h.start == hunk.start && h.lines == hunk.lines && h.old_text == hunk.old_text);
    (index, hunks.len())
}

/// The popup's rows (old then new, +/- prefixes), HunkPopup's diff body.
/// Plain data; the pane renders it with locale labels.
pub fn line_diff_rows(data: &LineDiffPopupData) -> Vec<(char, String)> {
    let mut rows = Vec::new();
    for line in data.old_text.lines() {
        rows.push(('-', line.to_owned()));
    }
    for line in data.new_text.lines() {
        rows.push(('+', line.to_owned()));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_vcs::HunkKind;

    fn hunk(kind: HunkKind, start: u32, lines: u32, old_text: &str) -> EditorHunk {
        EditorHunk { kind, start, lines, old_text: old_text.to_owned(), staging: None }
    }

    #[test]
    fn line_diff_rows_prefix_old_and_new() {
        let data = LineDiffPopupData {
            old_text: "a\nb\n".to_owned(),
            new_text: "a\nc\n".to_owned(),
            hunk: hunk(HunkKind::Added, 2, 3, ""),
            hunk_index: None,
            hunk_total: 1,
        };
        let rows = line_diff_rows(&data);
        let rendered: Vec<String> = rows.into_iter().map(|(sign, text)| format!("{sign}{text}")).collect();
        assert_eq!(rendered, ["-a", "-b", "+a", "+c"]);
    }

    fn staged_hunk(staged: bool, unstaged: bool, old_text: &str, index_text: &str) -> EditorHunk {
        EditorHunk {
            kind: HunkKind::Modified,
            start: 1,
            lines: 2,
            old_text: old_text.to_owned(),
            staging: Some(StagingState {
                index_version: "v1".to_owned(),
                index_start: 1,
                index_lines: 2,
                index_text: index_text.to_owned(),
                staged,
                unstaged,
            }),
        }
    }

    fn popup_with(hunk: EditorHunk) -> LineDiffPopupData {
        LineDiffPopupData {
            old_text: hunk.old_text.clone(),
            new_text: String::new(),
            hunk,
            hunk_index: None,
            hunk_total: 1,
        }
    }

    #[test]
    fn popup_original_targets_index_for_unstaged_and_head_otherwise() {
        // HunkPopup.tsx:172: stage?.unstaged ? stage.indexText : hunk.oldText.
        let unstaged = popup_with(staged_hunk(false, true, "head text", "index text"));
        assert_eq!(unstaged.popup_original(), "index text");
        let staged = popup_with(staged_hunk(true, false, "head text", "index text"));
        assert_eq!(staged.popup_original(), "head text");
        let plain = popup_with(hunk(HunkKind::Modified, 1, 2, "head text"));
        assert_eq!(plain.popup_original(), "head text");
    }

    #[test]
    fn rollback_eligibility_follows_readonly_and_staging() {
        // HunkPopup.tsx:174: canRollback = !readOnly && (!stage || (stage.unstaged && canStageEdit)).
        let plain = popup_with(hunk(HunkKind::Added, 1, 1, ""));
        assert!(plain.can_rollback(false, false));
        assert!(!plain.can_rollback(true, false));
        let staged_only = popup_with(staged_hunk(true, false, "", ""));
        assert!(!staged_only.can_rollback(false, true));
        let unstaged = popup_with(staged_hunk(false, true, "", ""));
        assert!(unstaged.can_rollback(false, true));
        assert!(!unstaged.can_rollback(false, false));
        assert!(!unstaged.can_rollback(true, true));
    }

    #[test]
    fn rollback_text_takes_index_text_for_staging_hunks() {
        // gutter.ts rollbackHunks: staging?.indexText ?? oldText.
        let unstaged = popup_with(staged_hunk(false, true, "head", "index"));
        assert_eq!(unstaged.rollback_text(), "index");
        let plain = popup_with(hunk(HunkKind::Deleted, 1, 0, "head"));
        assert_eq!(plain.rollback_text(), "head");
    }

    #[test]
    fn versions_show_head_for_staged_and_index_for_unstaged() {
        // HunkPopup.tsx:274-287: the versions block's two arms.
        let staged = popup_with(staged_hunk(true, false, "head text", "index text"));
        assert_eq!(staged.versions(), vec![("HEAD", "head text")]);
        let unstaged = popup_with(staged_hunk(false, true, "head text", "index text"));
        assert_eq!(unstaged.versions(), vec![("Staged (index)", "index text")]);
        let both = popup_with(staged_hunk(true, true, "head text", "index text"));
        assert_eq!(both.versions(), vec![("HEAD", "head text"), ("Staged (index)", "index text")]);
        let plain = popup_with(hunk(HunkKind::Added, 1, 1, "head text"));
        assert!(plain.versions().is_empty());
        // Empty texts hide their section (the TS's && guards).
        let empty = popup_with(staged_hunk(true, false, "", "index text"));
        assert!(empty.versions().is_empty());
    }

    #[test]
    fn title_key_picks_staging_title_or_kind_title() {
        assert_eq!(popup_with(staged_hunk(true, true, "", "")).title_key(), "Staged and unstaged changes");
        assert_eq!(popup_with(staged_hunk(true, false, "", "")).title_key(), "Staged changes");
        assert_eq!(popup_with(staged_hunk(false, true, "", "")).title_key(), "Unstaged changes");
        assert_eq!(popup_with(hunk(HunkKind::Added, 1, 1, "")).title_key(), "Added lines");
        assert_eq!(popup_with(hunk(HunkKind::Modified, 1, 1, "")).title_key(), "Modified lines");
        assert_eq!(popup_with(hunk(HunkKind::Deleted, 1, 0, "")).title_key(), "Deleted lines");
    }

    #[test]
    fn hunk_counter_finds_position_and_misses_stale_hunks() {
        let hunks = vec![
            hunk(HunkKind::Added, 1, 1, "a"),
            hunk(HunkKind::Modified, 4, 2, "b"),
            hunk(HunkKind::Deleted, 8, 0, "c"),
        ];
        let (index, total) = hunk_counter(&hunks, &hunks[1]);
        assert_eq!((index, total), (Some(1), 3));
        // A hunk that moved under the popup: findIndex's -1.
        let stale = hunk(HunkKind::Modified, 4, 2, "moved");
        assert_eq!(hunk_counter(&hunks, &stale), (None, 3));
    }

    #[test]
    fn hunks_at_row_matches_the_marker_and_range() {
        let added = hunk(HunkKind::Added, 2, 3, "");
        let deleted = hunk(HunkKind::Deleted, 4, 0, "gone\n");
        let hunks = vec![added.clone(), deleted.clone()];
        // Row inside the added hunk.
        assert_eq!(hunks_at_row(&hunks, 3, 3), vec![added.clone()]);
        // The deletion's marker row is also the added hunk's last row
        // (start 2, 3 lines): both intersect, both return.
        assert_eq!(hunks_at_row(&hunks, 4, 4), vec![added, deleted]);
        // A selection spanning both.
        assert_eq!(hunks_at_row(&hunks, 0, 9), hunks);
        // Nothing on a clean row.
        assert!(hunks_at_row(&hunks, 9, 9).is_empty());
    }

    #[test]
    fn marker_rows_cover_the_hunk_and_pin_deletions() {
        assert_eq!(hunk(HunkKind::Added, 2, 3, "").marker_rows(), 2..5);
        // A pure deletion marks its start line only (gutter.ts buildMarkers).
        assert_eq!(hunk(HunkKind::Deleted, 4, 0, "gone\n").marker_rows(), 4..5);
    }

    #[test]
    fn staging_mapping_keeps_head_text_and_index_state() {
        let host = ide_vcs::StagingLineHunk {
            kind: HunkKind::Modified,
            start: 1,
            lines: 2,
            head_start: 1,
            head_lines: 1,
            head_text: "old\n".to_owned(),
            index_start: 1,
            index_lines: 1,
            index_text: "mid\n".to_owned(),
            staged: true,
            unstaged: true,
        };
        let hunks = EditorHunk::from_staging("100644:abc", &[host]);
        assert_eq!(hunks.len(), 1);
        assert_eq!(hunks[0].old_text, "old\n");
        let staging = hunks[0].staging.as_ref().unwrap();
        assert_eq!(staging.index_version, "100644:abc");
        assert!(staging.staged && staging.unstaged);
    }

    #[test]
    fn stage_lines_moves_working_text_into_the_index() {
        // HEAD: "one\ntwo\n"; index: "one\nTWO\n"; working adds a third line.
        let index = "one\nTWO\n";
        let working = "one\nTWO\nthree\n";
        let hunk = EditorHunk {
            kind: HunkKind::Added,
            start: 2,
            lines: 1,
            old_text: String::new(),
            staging: Some(StagingState {
                index_version: "v1".to_owned(),
                index_start: 2,
                index_lines: 0,
                index_text: String::new(),
                staged: false,
                unstaged: true,
            }),
        };
        let next = next_staged_text(index, "v1", working, &[hunk], true).unwrap();
        assert_eq!(next, "one\nTWO\nthree\n");
    }

    #[test]
    fn unstage_lines_restores_head_text() {
        let index = "one\nTWO\n";
        let hunk = EditorHunk {
            kind: HunkKind::Modified,
            start: 1,
            lines: 1,
            old_text: "two\n".to_owned(),
            staging: Some(StagingState {
                index_version: "v1".to_owned(),
                index_start: 1,
                index_lines: 1,
                index_text: "TWO\n".to_owned(),
                staged: true,
                unstaged: false,
            }),
        };
        let next = next_staged_text(index, "v1", index, &[hunk], false).unwrap();
        assert_eq!(next, "one\ntwo\n");
    }

    #[test]
    fn a_stale_index_version_drops_the_edit() {
        let hunk = EditorHunk {
            kind: HunkKind::Modified,
            start: 1,
            lines: 1,
            old_text: "two\n".to_owned(),
            staging: Some(StagingState {
                index_version: "old".to_owned(),
                index_start: 1,
                index_lines: 1,
                index_text: String::new(),
                staged: true,
                unstaged: false,
            }),
        };
        assert!(next_staged_text("one\n", "new", "one\n", &[hunk], false).is_none());
    }

    #[test]
    fn multiple_edits_apply_bottom_up() {
        let index = "a\nb\nc\n";
        let mk = |start: u32| EditorHunk {
            kind: HunkKind::Modified,
            start,
            lines: 1,
            old_text: "x\n".to_owned(),
            staging: Some(StagingState {
                index_version: "v".to_owned(),
                index_start: start,
                index_lines: 1,
                index_text: String::new(),
                staged: true,
                unstaged: false,
            }),
        };
        let next = next_staged_text(index, "v", index, &[mk(0), mk(2)], false).unwrap();
        assert_eq!(next, "x\nb\nx\n");
    }

    #[test]
    fn zero_commit_is_uncommitted() {
        let line = |commit: &str| BlameLine {
            commit: commit.to_owned(),
            author: "A".to_owned(),
            time_ms: 0.0,
            summary: "s".to_owned(),
            origin_path: None,
            origin_line: None,
        };
        assert!(is_uncommitted(&line("0000000000000000000000000000000000000000")));
        assert!(!is_uncommitted(&line("abc123")));
    }

    #[test]
    fn blame_age_buckets_the_reference_units() {
        let minute = 60_000.0;
        let hour = 60.0 * minute;
        let day = 24.0 * hour;
        // Under a minute: the "now" bucket.
        assert_eq!(blame_age(0.0, 59_000.0), None);
        assert_eq!(blame_age(0.0, 2.0 * minute), Some((2, BlameAgeUnit::Minute)));
        assert_eq!(blame_age(0.0, 90.0 * minute), Some((1, BlameAgeUnit::Hour)));
        assert_eq!(blame_age(0.0, 2.5 * day), Some((2, BlameAgeUnit::Day)));
        assert_eq!(blame_age(0.0, 40.0 * day), Some((1, BlameAgeUnit::Month)));
        assert_eq!(blame_age(0.0, 400.0 * day), Some((1, BlameAgeUnit::Year)));
        // The future clamps to now (the TS Math.max(0, ...)).
        assert_eq!(blame_age(10_000.0, 0.0), None);
    }

    #[test]
    fn age_keys_cover_singular_and_plural() {
        assert_eq!(BlameAgeUnit::Hour.ago_keys(), ("1 hour ago", "{n} hours ago"));
        assert_eq!(BlameAgeUnit::Day.ago_keys(), ("1 day ago", "{n} days ago"));
        assert_eq!(BlameAgeUnit::Year.ago_keys(), ("1 year ago", "{n} years ago"));
    }

    #[test]
    fn inline_label_cites_author_age_and_summary() {
        let line = BlameLine {
            commit: "abc".to_owned(),
            author: "Ada".to_owned(),
            time_ms: 0.0,
            summary: "fix\tthe  thing".to_owned(),
            origin_path: None,
            origin_line: None,
        };
        // Whitespace collapses (inlineBlame.ts's replace), the age arrives
        // localized (Intl.RelativeTimeFormat's "2 minutes ago").
        assert_eq!(
            inline_blame_label(&line, "2 minutes ago", "You, now · Uncommitted changes"),
            "Ada, 2 minutes ago · fix the thing"
        );
        let fresh = inline_blame_label(&line, "", "You, now · Uncommitted changes");
        assert_eq!(fresh, "Ada · fix the thing");
    }

    #[test]
    fn blame_details_split_subject_and_body() {
        let commit = ide_vcs::Commit {
            id: "abc".to_owned(),
            short_id: "abc".to_owned(),
            parents: vec![],
            graph_parents: None,
            graph_dashed: vec![],
            history_path: None,
            log_position: None,
            log_total: None,
            log_merge_time_ms: None,
            graph_boundary_parents: vec![],
            on_current_branch: None,
            author: "Ada".to_owned(),
            email: "ada@x".to_owned(),
            committer: String::new(),
            committer_email: String::new(),
            time_ms: 1000.0,
            summary: "subject".to_owned(),
            message: "subject\n\nbody line".to_owned(),
            message_truncated: false,
            refs: vec![],
            commit_time_ms: 0.0,
            dashed: vec![],
        };
        let line = BlameLine {
            commit: "abc".to_owned(),
            author: "fallback".to_owned(),
            time_ms: 0.0,
            summary: "sum".to_owned(),
            origin_path: None,
            origin_line: None,
        };
        let details = blame_details(&line, Some(&commit));
        assert_eq!(details.author, "Ada");
        assert_eq!(details.subject, "subject");
        assert_eq!(details.body, "body line");
    }
}
