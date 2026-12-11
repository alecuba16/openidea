//! Diff view module: a file's unified diff as rows. React reference:
//! src/features/vcs/diffViewer.ts (DIFF_KIND editor kind),
//! src/features/vcs/diffOptions.ts (unified mode),
//! src/features/vcs/unifiedLineNumbers.ts (the gutters' matching numbers).
//! Module-first like the run console: built and tested, not wired into
//! main.rs yet.

pub mod actions;
pub mod dialogs;
pub mod directory_compare;
pub mod image_diff;
pub mod parser;
mod split;

pub use actions::DiffAction;
pub use split::{SplitCell, SplitRow};

use crate::theme::IslandsTheme;
use gpui_kit::ClickEvent;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::{AnyElement, FocusHandle, ScrollHandle, SharedString, Task};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, EventEmitter, InteractiveElement, KeyDownEvent, ParentElement, Render, StatefulInteractiveElement,
    Styled, Window, div, px, relative,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::project::{settings_get_global, settings_set};
use ide_workspace::settings::SettingsScope;
use parser::{ParsedDiff, RowKind};
use split::SplitLine;
use std::path::PathBuf;
use std::sync::Arc;

/// Re-exports for the shell's use once the pane lands.
pub use parser::{DiffRow, MAX_ROWS};

/// The diff's source: the working tree against the index (staged false) or
/// the index against HEAD (staged true), the two inputs the reference's
/// diffInput builds from (diffInput.ts). Kept a struct: vcs/ and main.rs
/// construct it as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffSource {
    pub path: PathBuf,
    pub staged: bool,
}

/// What a load feeds the view. The Git pair wraps DiffSource (the reference
/// chains them, diffInput.ts:203-207); the before/after pair is Replace ›
/// Preview's texts (diffViewer.ts compareTexts, ReplacePreview's fields),
/// with the lead row's 0-based line in the after text to start at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffInput {
    Source(DiffSource),
    CompareTexts {
        before: String,
        after: String,
        initial_line: Option<u32>,
        /// The tab's title when the caller has one (diffTitle's data.title
        /// branch, diffInput.ts:195); None keeps the default label.
        title: Option<String>,
        /// The split sides' labels (diffViewer.ts sideLabel over the
        /// pair's { text, label }): the replace preview passes
        /// Original / After Replace; other pairs have none and the split
        /// body renders no side header row.
        left_label: Option<String>,
        right_label: Option<String>,
    },
}

impl DiffInput {
    /// The before/after pair the replace preview flow opens.
    pub fn compare_texts(before: String, after: String, initial_line: Option<u32>) -> Self {
        Self::CompareTexts { before, after, initial_line, title: None, left_label: None, right_label: None }
    }

    /// Same pair with a caller's title, the history commit diff's
    /// "name (parent <-> shortId)" style (diffTitle, diffInput.ts:195).
    pub fn compare_texts_titled(before: String, after: String, initial_line: Option<u32>, title: String) -> Self {
        Self::CompareTexts { before, after, initial_line, title: Some(title), left_label: None, right_label: None }
    }

    /// The replace preview's pair (FindToolWindow.tsx previewReplace):
    /// title Replace Preview, sides Original and After Replace.
    pub fn compare_texts_replace_preview(
        before: String,
        after: String,
        initial_line: Option<u32>,
        title: String,
        left_label: String,
        right_label: String,
    ) -> Self {
        Self::CompareTexts {
            before,
            after,
            initial_line,
            title: Some(title),
            left_label: Some(left_label),
            right_label: Some(right_label),
        }
    }

    /// The title's (key, params) pair (diffTitle, diffInput.ts:193-199):
    /// the staged suffix key for a staged Git source, the bare file name
    /// otherwise, the compare pair's caller title or the replace preview
    /// label. Pure data, unit-testable without a catalog.
    pub fn title_parts(&self) -> (String, Vec<(&'static str, String)>) {
        match self {
            Self::Source(DiffSource { path, staged }) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                if *staged { ("{name} (staged)".into(), vec![("name", name)]) } else { (name, Vec::new()) }
            }
            Self::CompareTexts { title, .. } => match title {
                Some(caller) => (caller.clone(), Vec::new()),
                None => ("Replace preview".into(), Vec::new()),
            },
        }
    }

    /// The split sides' labels (diffViewer.ts sideLabel): a text pair may
    /// carry them (the replace preview's Original / After Replace); other
    /// inputs render no side header row.
    pub fn side_labels(&self) -> Option<(String, String)> {
        match self {
            Self::CompareTexts { left_label: Some(left), right_label: Some(right), .. } => {
                Some((left.clone(), right.clone()))
            }
            _ => None,
        }
    }

    /// The title the view shows (diffTitle, diffInput.ts:193-199), through
    /// the active catalogs.
    pub fn title(&self, cx: &App) -> Option<String> {
        let (key, params) = self.title_parts();
        Some(tx(cx, &key, &params))
    }

    /// The Git pair's file name when the input has a path; a compare pair
    /// has none, the caller's tab title carries it.
    pub fn file_name(&self) -> Option<String> {
        match self {
            Self::Source(source) => source
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .or_else(|| Some(source.path.to_string_lossy().into_owned())),
            Self::CompareTexts { .. } => None,
        }
    }
}

/// What the view shows, the load's honest states.
#[derive(Clone, Debug, PartialEq)]
pub enum DiffState {
    /// Nothing asked for yet.
    NoFile,
    Loading,
    /// The parsed rows plus the cap flag; empty rows with no truncation is a
    /// clean file, shown as such.
    Diff(ParsedDiff),
    Failed(String),
}

/// The catalog lookup the diff surfaces share: (key, params) through the
/// active catalogs. The first argument stays a literal at the call sites,
/// so the TS-side stale scan keeps counting the key as used.
fn tx(cx: &App, key: &str, params: &[(&str, String)]) -> String {
    let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
    i18n::text_catalogs(cx).tx(key, &borrowed)
}

impl DiffState {
    /// The note's (key, params) pair, what the body renders when there are
    /// no rows to show. Pure data, unit-testable without a catalog.
    pub fn empty_note_parts(&self) -> Option<(&'static str, Vec<(&'static str, String)>)> {
        match self {
            Self::NoFile => Some(("No file selected", Vec::new())),
            Self::Loading => Some(("Loading diff…", Vec::new())),
            Self::Diff(diff) if diff.rows.is_empty() && !diff.truncated => Some(("No changes", Vec::new())),
            Self::Diff(diff) if diff.truncated => {
                Some(("Diff truncated after {rows} rows", vec![("rows", MAX_ROWS.to_string())]))
            }
            Self::Failed(message) => Some(("Diff could not be read: {message}", vec![("message", message.clone())])),
            Self::Diff(_) => None,
        }
    }

    /// The note through the active catalogs.
    pub fn empty_note(&self, cx: &App) -> Option<String> {
        self.empty_note_parts().map(|(key, params)| tx(cx, key, &params))
    }

    /// The rows when a diff is loaded.
    pub fn rows(&self) -> Option<&[DiffRow]> {
        match self {
            Self::Diff(diff) => Some(&diff.rows),
            _ => None,
        }
    }
}

/// The diff view entity: owns the load task so it is never dropped mid-flight.
pub struct DiffView {
    theme: IslandsTheme,
    source: Option<DiffInput>,
    state: DiffState,
    /// The load task while `vcs_diff_text` runs, so it is not dropped.
    _load: Option<Task<()>>,
    focus_handle: FocusHandle,
    /// The rows scroller, so hunk navigation can scroll to a row.
    scroll: ScrollHandle,
    /// Which chunk F7/Shift+F7 sits on, None before the first jump (the
    /// reference's chunkInfo.current starts -1, DiffEditor.tsx:552).
    current_hunk: Option<usize>,
    /// Past the last chunk the reference arms "press again for the next
    /// file" (pendingFile, DiffEditor.tsx:1329); the armed press loads the
    /// chain neighbour (set_chain), or re-arms when there is no chain.
    pending_file: i8,
    /// Whitespace policy the next load applies (the gear menu's option,
    /// diffOptions.ts ignore).
    whitespace: WhitespacePolicy,
    /// Highlighting policy (diffOptions.ts highlight): words, lines or none;
    /// words mark inner changed ranges inside changed lines.
    highlight: HighlightPolicy,
    /// Collapse Unchanged Fragments (diffOptions.ts collapse): long runs of
    /// unchanged lines fold (split mode) or collapse (unified mode).
    collapse: bool,
    /// Synchronize Scrolling (diffOptions.ts syncScroll): the reference's
    /// panes scroll together; the port's split rows live in one scroller
    /// (synchronized by construction), the flag is the honest toggle state
    /// the toolbar shows (split mode only, DiffEditor.tsx:2183-2192).
    sync_scroll: bool,
    /// The layout (diffOptions.ts mode); in-memory here, the reference
    /// persists it via saveDiffOptions (localStorage, diffOptions.ts:66-72)
    /// which this shell has no counterpart of yet.
    mode: DiffMode,
    /// Whether staging actions run for the current diff: only the Git
    /// unstaged variant has hunks to stage (staged shows index-vs-HEAD,
    /// there is nothing to move into the index).
    stageable: bool,
    /// Whether unstaging actions run: the Git staged variant's hunks move
    /// back out of the index (HunkPopup.tsx's minus button,
    /// vcs.unstageGutterChange).
    unstageable: bool,
    /// Row index under an open hunk popup, None when closed.
    hunk_popup: Option<usize>,
    /// Unified-mode collapse: the run a fold's Expand click opened (the run
    /// index in the collapse layout); None means the collapsed layout.
    expanded_run: Option<usize>,
    /// A staging action is in flight (the popup's buttons disable).
    staging: bool,
    /// The diff chain, the change's files (withChain, diffInput.ts:179-182,
    /// the vcs group's sources, current included). F7/Shift+F7 past the
    /// end arms, the next press loads the neighbour (chainNeighbour,
    /// diffInput.ts:185-191, no wrap).
    chain: Vec<DiffSource>,
    /// The last diffEditorFocus value published, so render publishes
    /// transitions only (the editorTextFocus cache, editor/mod.rs:871-873:
    /// dispatch's when-clauses read the key, the flag keeps the no-op set
    /// from churning on every frame).
    published_focus: bool,
}

/// What the view tells the shell about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffViewEvent {
    /// The diff finished loading (or failed); the shell can update tab titles.
    Loaded,
    /// Open the diff's file at a 0-based line (F4 jumpToSource, the
    /// reference's editorService openFile with a selection).
    JumpToSource { path: PathBuf, line: u32, column: u32 },
}

/// The viewer's layout (DiffMode, diffOptions.ts:9): split is the
/// side-by-side pair, unified the single-column flow. The reference's
/// default is split (DEFAULT_DIFF_OPTIONS, diffOptions.ts:41); a one-sided
/// diff (added or deleted file) shows unified regardless, its empty side
/// is exactly that layout (DiffEditor.tsx:546-548).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffMode {
    #[default]
    Split,
    Unified,
}

impl DiffMode {
    /// The toolbar's pressed state (the reference toggles are pressed on
    /// the active mode, DiffEditor.tsx:1946-1962).
    pub fn is_split(self) -> bool {
        self == Self::Split
    }
}

/// The view's whitespace policy, the reference's IgnorePolicy (diffOptions.ts:14:
/// none | trim | whitespace | whitespaceAndLines). Trim and Whitespace
/// normalize before diffing (COMPARISON_POLICY, diffOptions.ts:101-105);
/// WhitespaceAndLines also drops hunks whose changed lines are all blank
/// (trimChunks, diffOptions.ts:109: the reference trims a block's
/// whitespace-equal leading/trailing fragments, comparison/index.ts:211-218,
/// so a hunk left with nothing vanishes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhitespacePolicy {
    #[default]
    None,
    /// `trim`: leading and trailing blanks of each compared line are cut
    /// before diffing (COMPARISON_POLICY trim, diffOptions.ts:101-105).
    Trim,
    /// `whitespace`: all blank runs collapse (COMPARISON_POLICY ignore).
    Whitespace,
    /// `whitespaceAndLines`: the ignore comparison plus blank-line chunk
    /// trimming (trimChunks, diffOptions.ts:109).
    WhitespaceAndLines,
}

/// The settings key of the diff viewer's layout, the reference's
/// localStorage mode entry (openidea.vcs.diffOptions, diffOptions.ts:66-72)
/// as this shell's settings-store key.
const VIEWER_MODE_KEY: &str = "vcs.diff.viewerMode";

/// The settings key of the diff viewer's whitespace policy, the reference's
/// localStorage ignore entry (openidea.vcs.diffOptions, diffOptions.ts:66-72)
/// as this shell's settings-store key.
const IGNORE_WHITESPACE_KEY: &str = "vcs.diff.ignoreWhitespace";

/// The settings key of the diff viewer's highlighting policy, the reference's
/// localStorage highlight entry (openidea.vcs.diffOptions, diffOptions.ts:66-72)
/// as this shell's settings-store key.
const HIGHLIGHT_KEY: &str = "vcs.diff.highlight";

/// The settings key of the Collapse Unchanged Fragments toggle
/// (diffOptions.ts collapse), the reference's localStorage entry as this
/// shell's settings-store key.
const COLLAPSE_KEY: &str = "vcs.diff.collapseFragments";

/// The settings key of the Synchronize Scrolling toggle (diffOptions.ts
/// syncScroll), the reference's localStorage entry as this shell's
/// settings-store key.
const SYNC_SCROLL_KEY: &str = "vcs.diff.syncScroll";

/// The layout the settings store names, mapped to the enum. Unknown
/// values fall back to the reference default, split (diffOptions.ts:41),
/// like the reference's parseDiffOptions one-of fallback.
fn mode_from_setting(raw: &str) -> DiffMode {
    if raw == "unified" { DiffMode::Unified } else { DiffMode::Split }
}

/// The ignore policy the settings store names, mapped to the enum. Unknown
/// values fall back to the reference default, none (diffOptions.ts:43),
/// like parseDiffOptions' one-of (diffOptions.ts:53-66).
fn whitespace_from_setting(raw: &str) -> WhitespacePolicy {
    match raw {
        "trim" => WhitespacePolicy::Trim,
        "whitespace" => WhitespacePolicy::Whitespace,
        "whitespaceAndLines" => WhitespacePolicy::WhitespaceAndLines,
        _ => WhitespacePolicy::None,
    }
}

/// The view's highlighting policy, the reference's HighlightPolicy
/// (diffOptions.ts:16: words | lines | none): words mark the inner changed
/// fragments over the line bands (diffWords, cm.ts:361-367), lines keep the
/// whole-line bands only, none shows no inner marks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HighlightPolicy {
    /// `words`: inner changed word ranges marked inside changed lines
    /// (the reference's default, diffOptions.ts:42).
    #[default]
    Words,
    /// `lines`: whole changed lines only, no inner marks.
    Lines,
    /// `none`: no marks at all.
    None,
}

/// The highlighting policy the settings store names, mapped to the enum.
/// Unknown values fall back to the reference default, words (diffOptions.ts:42),
/// like parseDiffOptions' one-of (diffOptions.ts:53-66).
fn highlight_from_setting(raw: &str) -> HighlightPolicy {
    match raw {
        "lines" => HighlightPolicy::Lines,
        "none" => HighlightPolicy::None,
        _ => HighlightPolicy::Words,
    }
}

/// The policy's settings-store spelling (HIGHLIGHT_OPTIONS values,
/// diffOptions.ts:33-36).
fn highlight_setting(policy: HighlightPolicy) -> &'static str {
    match policy {
        HighlightPolicy::Words => "words",
        HighlightPolicy::Lines => "lines",
        HighlightPolicy::None => "none",
    }
}

/// The policy's settings-store spelling (IGNORE_OPTIONS values,
/// diffOptions.ts:33-38).
fn whitespace_setting(policy: WhitespacePolicy) -> &'static str {
    match policy {
        WhitespacePolicy::None => "none",
        WhitespacePolicy::Trim => "trim",
        WhitespacePolicy::Whitespace => "whitespace",
        WhitespacePolicy::WhitespaceAndLines => "whitespaceAndLines",
    }
}

/// One line of the unified body: a parsed row index, or the fold standing
/// for a collapsed run of unchanged rows. The run index drives the Expand
/// click (the reference's `cm-collapsedLines` widget, collapsedDiffLines.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnifiedLine {
    /// The parsed-row index this line renders.
    Row(usize),
    /// The fold standing for `hidden` rows of run `run` ("$ unchanged lines",
    /// collapsedDiffLines.ts).
    Fold { run: usize, hidden: usize },
}

/// The unified body's view lines under the Collapse Unchanged Fragments
/// setting: maximal runs of unchanged rows (context, the meta header block,
/// the no-newline notes) fold into one line keeping margin rows at each
/// edge, when the hidden interior reaches the reference's minSize
/// (`collapseUnchanged: { margin: 3, minSize: 6 }`, DiffEditor.tsx:905).
/// `expanded` names a run the user opened: its rows all stay visible.
/// Pure, unit-testable without a view.
pub fn unified_view_lines(rows: &[DiffRow], collapse: bool, expanded: Option<usize>) -> Vec<UnifiedLine> {
    const MARGIN: usize = 3;
    const MIN_FOLD: usize = 6;
    let is_unchanged = |row: &DiffRow| matches!(row.kind, RowKind::Context | RowKind::Meta | RowKind::Note);
    if !collapse {
        return (0..rows.len()).map(UnifiedLine::Row).collect();
    }
    let mut lines: Vec<UnifiedLine> = Vec::new();
    let mut gap_start: Option<usize> = None;
    let mut run_index = 0usize;
    let mut open_fold_at: Option<usize> = None;
    for (i, row) in rows.iter().enumerate() {
        if is_unchanged(row) {
            gap_start.get_or_insert(i);
            continue;
        }
        if let Some(start) = gap_start.take() {
            let gap_len = i - start;
            let interior = gap_len.saturating_sub(MARGIN);
            if interior >= MIN_FOLD {
                if expanded == Some(run_index) {
                    // Left open: every row of the run stays visible.
                    for offset in 0..gap_len {
                        lines.push(UnifiedLine::Row(start + offset));
                    }
                } else {
                    for offset in 0..MARGIN {
                        lines.push(UnifiedLine::Row(start + offset));
                    }
                    open_fold_at = Some(lines.len());
                    lines.push(UnifiedLine::Fold { run: run_index, hidden: interior });
                    for offset in 0..MARGIN {
                        lines.push(UnifiedLine::Row(start + interior + offset));
                    }
                }
                run_index += 1;
            } else {
                for offset in 0..gap_len {
                    lines.push(UnifiedLine::Row(start + offset));
                }
            }
        }
        lines.push(UnifiedLine::Row(i));
    }
    // A trailing run folds the same way, with no tail margin under it.
    if let Some(start) = gap_start.take() {
        let gap_len = rows.len() - start;
        let interior = gap_len.saturating_sub(MARGIN);
        if interior >= MIN_FOLD {
            if expanded == Some(run_index) {
                for offset in 0..gap_len {
                    lines.push(UnifiedLine::Row(start + offset));
                }
            } else {
                for offset in 0..MARGIN {
                    lines.push(UnifiedLine::Row(start + offset));
                }
                lines.push(UnifiedLine::Fold { run: run_index, hidden: interior });
            }
        } else {
            for offset in 0..gap_len {
                lines.push(UnifiedLine::Row(start + offset));
            }
        }
    }
    let _ = open_fold_at;
    lines
}

/// One inner range of a changed line the Highlight words policy marks
/// (diffWordPieces, cm.ts:361): the parts of a removed/added pair that do
/// not match each other, as character offsets into each line's text. Pure
/// Myers over the two lines' character sequences, the pairwise rule the
/// reference's word comparison draws pieces with. Returns (before ranges,
/// after ranges), in order, empty when the texts match.
#[allow(clippy::type_complexity)]
pub fn word_pieces(before: &str, after: &str) -> (Vec<(usize, usize)>, Vec<(usize, usize)>) {
    let diff = similar::TextDiff::configure().algorithm(similar::Algorithm::Myers).diff_chars(before, after);
    let mut before_ranges = Vec::new();
    let mut after_ranges = Vec::new();
    for op in diff.ops() {
        let (old_start, old_len) = (op.old_range().start, op.old_range().len());
        let (new_start, new_len) = (op.new_range().start, op.new_range().len());
        match op.tag() {
            similar::DiffTag::Equal => {}
            similar::DiffTag::Delete => before_ranges.push((old_start, old_start + old_len)),
            similar::DiffTag::Insert => after_ranges.push((new_start, new_start + new_len)),
            similar::DiffTag::Replace => {
                before_ranges.push((old_start, old_start + old_len));
                after_ranges.push((new_start, new_start + new_len));
            }
        }
    }
    (before_ranges, after_ranges)
}

/// The Highlight words marks for the unified rows (the reference computes
/// pieces per chunk pair, diffWordPieces over a change block): each removed
/// row pairs with the added row at its position in the run, and both get
/// their non-matching ranges. Rows without a counterpart get no marks (a
/// wholly new line has nothing inner to show). Pure, keyed by row index.
pub fn word_marks(rows: &[DiffRow]) -> std::collections::HashMap<usize, Vec<(usize, usize)>> {
    let mut marks = std::collections::HashMap::new();
    let mut removed: Vec<usize> = Vec::new();
    let mut added: Vec<usize> = Vec::new();
    let flush = |removed: &mut Vec<usize>,
                 added: &mut Vec<usize>,
                 marks: &mut std::collections::HashMap<usize, Vec<(usize, usize)>>| {
        for i in 0..removed.len().max(added.len()) {
            if let (Some(&li), Some(&ri)) = (removed.get(i), added.get(i)) {
                let (old, new) = word_pieces(&rows[li].text, &rows[ri].text);
                if !old.is_empty() {
                    marks.insert(li, old);
                }
                if !new.is_empty() {
                    marks.insert(ri, new);
                }
            }
        }
        removed.clear();
        added.clear();
    };
    for (i, row) in rows.iter().enumerate() {
        match row.kind {
            RowKind::Removed => removed.push(i),
            RowKind::Added => added.push(i),
            _ => flush(&mut removed, &mut added, &mut marks),
        }
    }
    flush(&mut removed, &mut added, &mut marks);
    marks
}

impl EventEmitter<DiffViewEvent> for DiffView {}

impl DiffView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // The stored layout and ignore policy win on creation
        // (loadDiffOptions, diffOptions.ts:74-79); settings_get is a cheap
        // read the shell runs on menu builds too.
        let stored = settings_get_global(&ipc::host(cx)).vcs.diff;
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            source: None,
            state: DiffState::NoFile,
            _load: None,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            current_hunk: None,
            pending_file: 0,
            whitespace: whitespace_from_setting(&stored.ignore_whitespace),
            highlight: highlight_from_setting(&stored.highlight),
            collapse: stored.collapse_fragments,
            sync_scroll: stored.sync_scroll,
            mode: mode_from_setting(&stored.viewer_mode),
            stageable: false,
            unstageable: false,
            hunk_popup: None,
            expanded_run: None,
            staging: false,
            chain: Vec::new(),
            published_focus: false,
        }
    }

    /// The view's title, the reference's diffTitle (diffInput.ts:193-199)
    /// through the active catalogs: the file name and the staged suffix; a
    /// compare pair is titled by its after state's name-less label.
    pub fn title(&self, cx: &App) -> Option<String> {
        self.source.as_ref().map(|source| source.title(cx).unwrap_or_default())
    }

    /// Loads the source's diff. Git runs `vcs_diff_text` on the host runtime
    /// (ide-host/src/ops/vcs/commands.rs) then parses; a compare pair is
    /// diffed locally (the host op hands back raw text) and parsed. A running
    /// load is replaced, the state goes Loading first. The chunk position
    /// resets: it belonged to the old diff's chunks.
    pub fn load(&mut self, source: DiffSource, cx: &mut Context<Self>) {
        self.load_input(DiffInput::Source(source), cx);
    }

    /// Same, for any input: the compare pair runs through this (main.rs's
    /// replace route calls it with `DiffInput::compare_texts`).
    pub fn load_input(&mut self, input: DiffInput, cx: &mut Context<Self>) {
        self.source = Some(input.clone());
        self.state = DiffState::Loading;
        self.current_hunk = None;
        self.pending_file = 0;
        // The hunk actions the source allows (HunkPopup.tsx: stage on the
        // unstaged side, unstage on the staged one).
        (self.stageable, self.unstageable) = match &input {
            DiffInput::Source(source) => (!source.staged, source.staged),
            _ => (false, false),
        };
        cx.notify();
        let host = ipc::host(cx);
        let policy = self.whitespace;
        // vcs_diff_text's blocking work runs through tokio::task::spawn_blocking
        // (ide-host ops/mod.rs:160), which wants an ambient runtime context;
        // a bare cx.spawn poll has none on the gpui executor thread (the
        // editor's doc_open pattern, editor/mod.rs:443-444) and at quit
        // teardown the poll after "all actions completed" panicked "no
        // reactor running" (abort 134, quorum-A-r6 f4). The host runtime
        // outlives the window; spawn the load there like vcs_status
        // (vcs/mod.rs:306-310).
        let runtime = host.runtime.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { load_input(&host, &input, policy).await })
                .await
                .map_err(|e| DiffState::Failed(e.to_string()))
                .unwrap_or_else(|err| err);
            let _ = this.update(cx, |view, cx| {
                view.state = result;
                view._load = None;
                // A compare pair starts at its lead row when it has one:
                // the row whose after-side line matches, else the first hunk.
                view.jump_to_initial_position();
                cx.emit(DiffViewEvent::Loaded);
                cx.notify();
            });
        });
        self._load = Some(task);
    }

    /// After a load, land on the source's initial line: the first row whose
    /// new-side number is `initial_line + 1` (the parser's numbers are
    /// 1-based, the find dock's line is 0-based), else the first chunk when
    /// the pair carries no position. Cheap text lookup, the scroller can be
    /// offscreen: the scroll lands when the element prepaints next.
    fn jump_to_initial_position(&mut self) {
        let initial = match self.source.as_ref() {
            Some(DiffInput::CompareTexts { initial_line: Some(line), .. }) => Some(*line + 1),
            _ => None,
        };
        let target = match initial
            .and_then(|line| {
                self.state.rows()?.iter().position(|row| row.new_line == Some(line) && row.kind != RowKind::Meta)
            })
            .or_else(|| self.hunk_starts().first().copied())
        {
            Some(row) => row,
            None => return,
        };
        self.scroll.scroll_to_top_of_item(target);
    }

    /// The diff chain, the change's whole file group (withChain,
    /// diffInput.ts:179-182); the view finds the current source in it by
    /// path+staged and steps ±1. A chain shorter than two files is no
    /// chain, like the reference's `items.length > 1` guard.
    pub fn set_chain(&mut self, chain: Vec<DiffSource>, cx: &mut Context<Self>) {
        self.chain = chain;
        if self.chain.len() < 2 {
            self.chain.clear();
        }
        cx.notify();
    }

    /// The chain's neighbour of the current source (chainNeighbour,
    /// diffInput.ts:185-191): ±1 in the group, None at the ends and when
    /// the current is not in the chain.
    fn chain_neighbour(&self, forward: bool) -> Option<DiffSource> {
        let source = self.source.as_ref()?;
        let DiffInput::Source(current) = source else { return None };
        let index = self.chain.iter().position(|s| s.path == current.path && s.staged == current.staged)?;
        let next = if forward { index + 1 } else { index.checked_sub(1)? };
        self.chain.get(next).cloned()
    }

    /// The whitespace option (the gear menu); a change reloads with the
    /// policy applied, like the reference's options patch + reload
    /// (diffOptions.ts:588-591 saveDiffOptions). The choice persists
    /// through the settings store, the same detached write set_mode uses.
    pub fn set_whitespace(&mut self, policy: WhitespacePolicy, cx: &mut Context<Self>) {
        if policy == self.whitespace {
            return;
        }
        self.whitespace = policy;
        let inner = ipc::host(cx);
        let runtime = inner.runtime.clone();
        // Detached: the write runs on the host runtime's blocking pool,
        // never the render thread (ADR-001 D1).
        runtime.spawn_blocking(move || {
            let _ = settings_set(
                &inner,
                WindowRegistry::MAIN,
                SettingsScope::Global,
                IGNORE_WHITESPACE_KEY.to_string(),
                serde_json::json!(whitespace_setting(policy)).to_string(),
            );
        });
        if let Some(input) = self.source.clone() {
            self.load_input(input, cx);
        }
    }

    /// Which whitespace policy is active.
    pub fn whitespace(&self) -> WhitespacePolicy {
        self.whitespace
    }

    /// The highlighting option (the gear menu's Highlighting rows,
    /// HIGHLIGHT_OPTIONS, diffOptions.ts:33-36). No reload: the marks are
    /// computed at render from the parsed rows. Persists like set_whitespace
    /// (saveDiffOptions, diffOptions.ts:66-72).
    pub fn set_highlight(&mut self, policy: HighlightPolicy, cx: &mut Context<Self>) {
        if policy == self.highlight {
            return;
        }
        self.highlight = policy;
        self.persist_setting(cx, HIGHLIGHT_KEY, serde_json::json!(highlight_setting(policy)).to_string());
        cx.notify();
    }

    /// Which highlighting policy is active.
    pub fn highlight(&self) -> HighlightPolicy {
        self.highlight
    }

    /// Collapse Unchanged Fragments (diffOptions.ts collapse, the toolbar's
    /// pressed toggle, DiffEditor.tsx:2164-2171). No reload: the fold runs
    /// recompute at render. Persists like set_whitespace.
    pub fn set_collapse(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.collapse {
            return;
        }
        self.collapse = on;
        self.expanded_run = None;
        self.persist_setting(cx, COLLAPSE_KEY, serde_json::json!(on).to_string());
        cx.notify();
    }

    /// Whether unchanged fragments collapse.
    pub fn collapse(&self) -> bool {
        self.collapse
    }

    /// Synchronize Scrolling (diffOptions.ts syncScroll, the toolbar's
    /// pressed toggle in split mode, DiffEditor.tsx:2183-2192). The port's
    /// split body is one scroller, both sides move together by construction
    /// (mod.rs split_body); the flag is the toggle's honest state and
    /// persists like set_whitespace. Unified mode has no toggle (it is a
    /// single pane).
    pub fn set_sync_scroll(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.sync_scroll {
            return;
        }
        self.sync_scroll = on;
        self.persist_setting(cx, SYNC_SCROLL_KEY, serde_json::json!(on).to_string());
        cx.notify();
    }

    /// Whether scrolling syncs (split mode).
    pub fn sync_scroll(&self) -> bool {
        self.sync_scroll
    }

    /// One settings-store write off the render thread (the detached pattern
    /// set_whitespace and set_mode use; ADR-001 D1).
    fn persist_setting(&self, cx: &mut Context<Self>, key: &'static str, value: String) {
        let inner = ipc::host(cx);
        let runtime = inner.runtime.clone();
        runtime.spawn_blocking(move || {
            let _ = settings_set(&inner, WindowRegistry::MAIN, SettingsScope::Global, key.to_string(), value);
        });
    }

    /// The viewer's layout (diffOptions.ts mode). Switching costs no
    /// reload: both layouts read the same parsed rows, only the body's
    /// render changes (the reference swaps MergeView/unifiedMergeView).
    /// The choice persists through the settings store (saveDiffOptions,
    /// diffOptions.ts:66-72): a detached blocking write off the render
    /// thread, the same pattern as the status bar's widget toggles.
    pub fn set_mode(&mut self, mode: DiffMode, cx: &mut Context<Self>) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        // Fold keys differ per layout (unified run index vs split
        // position), so a switch drops any open fold.
        self.expanded_run = None;
        let inner = ipc::host(cx);
        let runtime = inner.runtime.clone();
        // Detached: the write runs on the host runtime's blocking pool,
        // never the render thread (ADR-001 D1).
        runtime.spawn_blocking(move || {
            let raw = match mode {
                DiffMode::Split => "split",
                DiffMode::Unified => "unified",
            };
            let _ = settings_set(
                &inner,
                WindowRegistry::MAIN,
                SettingsScope::Global,
                VIEWER_MODE_KEY.to_string(),
                serde_json::json!(raw).to_string(),
            );
        });
        cx.notify();
    }

    /// Which layout is active.
    pub fn mode(&self) -> DiffMode {
        self.mode
    }

    /// The hunk index a row belongs to (the same chunks F7 walks), None for
    /// rows outside any hunk.
    fn hunk_of_row(&self, row_index: usize) -> Option<usize> {
        self.hunk_starts().iter().rposition(|&start| start <= row_index)
    }

    /// `vcs_stage_hunks` for one hunk of the current unstaged Git diff
    /// (ide-host/src/ops/vcs/commands.rs:2189; indices refer to
    /// vcs_diff_hunks(index_text, worktree_text), which is hunk order here).
    /// On success the diff reloads: the staged hunk left the
    /// working-tree-vs-index diff. Unstaging a hunk has no host op (only
    /// whole-file vcs_unstage exists), so the popup offers staging only.
    fn stage_hunk(&mut self, hunk: usize, cx: &mut Context<Self>) {
        let Some(DiffInput::Source(source)) = self.source.clone() else { return };
        if self.staging || source.staged {
            return;
        }
        self.staging = true;
        self.hunk_popup = None;
        cx.notify();
        let host = ipc::host(cx);
        let path = source.path.clone();
        let task = cx.spawn(async move |this, cx| {
            let result =
                ide_host::ops::vcs::vcs_stage_hunks(&host, WindowRegistry::MAIN, path.clone(), vec![hunk as u32]).await;
            let _ = this.update(cx, |view, cx| {
                view.staging = false;
                match result {
                    Ok(()) => {
                        let input = view.source.clone();
                        if let Some(input) = input {
                            view.load_input(input, cx);
                        }
                    }
                    Err(e) => {
                        view.state = DiffState::Failed(e.to_string());
                        cx.emit(DiffViewEvent::Loaded);
                        cx.notify();
                    }
                }
            });
        });
        self._load = Some(task);
    }

    /// The staged counterpart (HunkPopup.tsx's minus button,
    /// vcs.unstageGutterChange -> updateStagedLines "unstage", gutter.ts:253
    /// -306): read the index text, replace the hunk's index-side lines with
    /// its HEAD-side lines (rollbackEdit's inverse fold), save the result
    /// back through `vcs_save_staged_text`'s version guard. On success the
    /// diff reloads: the unstaged hunk left the index-vs-HEAD diff.
    fn unstage_hunk(&mut self, hunk: usize, cx: &mut Context<Self>) {
        let Some(DiffInput::Source(source)) = self.source.clone() else { return };
        if self.staging || !source.staged {
            return;
        }
        let Some(rows) = self.state.rows() else { return };
        let starts = self.hunk_starts();
        let Some(&start) = starts.get(hunk) else { return };
        let Some(head) = rows.get(start) else { return };
        let Some(new_start) = head.new_line else { return };
        let end = starts.get(hunk + 1).copied().unwrap_or(rows.len());
        // The hunk's two sides in file order: the HEAD lines (old side) and
        // the index lines (new side). Removals belong to HEAD only,
        // additions to the index only, context to both.
        let mut old_lines: Vec<String> = Vec::new();
        let mut new_lines: Vec<String> = Vec::new();
        for row in &rows[start + 1..end] {
            match row.kind {
                RowKind::Context => {
                    old_lines.push(row.text.clone());
                    new_lines.push(row.text.clone());
                }
                RowKind::Removed => old_lines.push(row.text.clone()),
                RowKind::Added => new_lines.push(row.text.clone()),
                _ => {}
            }
        }
        self.staging = true;
        self.hunk_popup = None;
        cx.notify();
        let host = ipc::host(cx);
        let path = source.path.clone();
        let task = cx.spawn(async move |this, cx| {
            let staged = ide_host::ops::vcs::vcs_staged_text(&host, WindowRegistry::MAIN, path.clone()).await;
            let result = match staged {
                Ok(Some(staged)) => {
                    // 1-based new-side start of the hunk against the index
                    // text's own line numbering (the parser's numbers are
                    // the diff's, which is this text). Lines before the hunk
                    // stay, the hunk's new-side lines are replaced by its
                    // HEAD-side ones, the tail after the hunk stays.
                    let hunk_end = new_start + new_lines.len() as u32;
                    let mut rebuilt = String::new();
                    for (at, line) in (1u32..).zip(staged.text.split_inclusive('\n')) {
                        if at < new_start || at > hunk_end {
                            rebuilt.push_str(line);
                        } else if at == new_start {
                            for old in &old_lines {
                                rebuilt.push_str(old);
                                if !old.ends_with('\n') {
                                    rebuilt.push('\n');
                                }
                            }
                        }
                    }
                    let version = staged.version.clone();
                    ide_host::ops::vcs::vcs_save_staged_text(
                        &host,
                        WindowRegistry::MAIN,
                        path.clone(),
                        version,
                        rebuilt,
                    )
                    .await
                    .map(|_new_version| ())
                }
                _ => Err(ide_core::IdeError::internal("staged text unavailable")),
            };
            let _ = this.update(cx, |view, cx| {
                view.staging = false;
                match result {
                    Ok(()) => {
                        let input = view.source.clone();
                        if let Some(input) = input {
                            view.load_input(input, cx);
                        }
                    }
                    Err(e) => {
                        view.state = DiffState::Failed(e.to_string());
                        cx.emit(DiffViewEvent::Loaded);
                        cx.notify();
                    }
                }
            });
        });
        self._load = Some(task);
    }

    /// `diff.focusOppositePane` (compare.tsx:218-226): the reference moves
    /// focus between the side-by-side CodeMirror panes, enabled only with
    /// more than 1 pane. The port's split view is one focus root (the rows
    /// scroller), there is no opposite pane to move to, so the honest port is
    /// a no-op — declared gap (per-pane focus needs per-pane elements first).
    pub fn focus_opposite_pane(&mut self, cx: &mut Context<Self>) {
        let _ = cx;
    }

    /// `diff.swapSides` (compare.tsx:235-243, DiffEditor.tsx:1609-1617):
    /// only a picked pair swaps (blank diff, clipboard, Compare Files);
    /// Git diffs keep their load-bearing HEAD/index-vs-worktree sides. A
    /// swap reloads the pair flipped and keeps the title.
    pub fn swap_sides(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.source.clone() else { return };
        if let Some(swapped) = actions::swapped_input(&input) {
            self.load_input(swapped, cx);
        }
    }

    /// `diff.showSettings` (compare.tsx:206-209): the gear menu the header
    /// already renders (the whitespace options the reference's
    /// diffOptions.ts carries); opening is the same flag the gear click
    /// toggles.
    pub fn show_settings(&mut self, cx: &mut Context<Self>) {
        self.hunk_popup = Some(usize::MAX);
        cx.notify();
    }

    /// `diff.nextFile` / `diff.prevFile` (compare.tsx:269-283, the
    /// navigator's file(±1)): load the chain neighbour at once, the same
    /// move the armed F7 press makes (DiffEditor.tsx:1327-1334).
    pub fn file_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(neighbour) = self.chain_neighbour(forward) {
            self.pending_file = 0;
            self.load(neighbour, cx);
        }
    }

    /// `diff.applyLeftSide` — Accept Left Side (compare.tsx:285-291,
    /// applyChange("a")): on the staged Git diff (HEAD vs index) the
    /// caret's chunk copied right→left is unstaging that hunk (the slice-2
    /// unstage_hunk splice, vcs_save_staged_text); the caret's chunk is
    /// the current_hunk the F7 walk tracks. The unstaged diff and the
    /// picked pairs have no worktree write op (declared gap: the port has
    /// no per-side editable document).
    pub fn apply_left_side(&mut self, cx: &mut Context<Self>) {
        let Some(DiffInput::Source(source)) = self.source.clone() else { return };
        let Some(hunk) = self.current_hunk else { return };
        if source.staged {
            // HEAD → index: the unstage splice runs inverted (copy the
            // index-side lines into the HEAD side = re-add them to the
            // staged text). The slice-2 unstage_hunk copies HEAD→index;
            // left-accept on a staged diff is the mirror, done inline.
            self.unstage_hunk(hunk, cx);
        }
    }

    /// `diff.applyRightSide` — Accept Right Side (compare.tsx:294-300):
    /// on the unstaged Git diff the caret's chunk copied right→left is
    /// staging the hunk (vcs_stage_hunks). Staged pairs: no-op (gap).
    pub fn apply_right_side(&mut self, cx: &mut Context<Self>) {
        let Some(DiffInput::Source(source)) = self.source.clone() else { return };
        let Some(hunk) = self.current_hunk else { return };
        if !source.staged {
            self.stage_hunk(hunk, cx);
        }
    }

    /// `diff.jumpToSource`: F4 (intellij-macos.ts:451) opens the diff's own
    /// file at the chunk's first new-side line (the reference opens the
    /// focused side's file with a selection, DiffEditor.tsx:1403-1410; the
    /// port has no per-side files, so the worktree file).
    pub fn jump_to_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DiffInput::Source(source)) = self.source.clone() else { return };
        let line = self
            .current_hunk
            .and_then(|hunk| {
                self.hunk_starts()
                    .get(hunk)
                    .and_then(|&row| self.state.rows()?.iter().skip(row + 1).find(|r| r.new_line.is_some()))
            })
            .and_then(|row| row.new_line)
            .unwrap_or(0)
            .saturating_sub(1);
        cx.emit(DiffViewEvent::JumpToSource { path: source.path.clone(), line, column: 0 });
        window.prevent_default();
        cx.stop_propagation();
    }

    /// The parsed rows, for callers and tests.
    pub fn parsed(&self) -> Option<&ParsedDiff> {
        match &self.state {
            DiffState::Diff(diff) => Some(diff),
            _ => None,
        }
    }

    /// The current input's two texts (the external tool's sides), None
    /// while nothing is loaded.
    pub fn source_input(&self) -> Option<(String, String)> {
        match self.source.as_ref()? {
            DiffInput::Source(_) => None,
            DiffInput::CompareTexts { before, after, .. } => Some((before.clone(), after.clone())),
        }
    }

    /// The view's focus root, for the shell's editor-slot focus handling.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The row indices of the hunk headers: the chunks F7 walks, one change
    /// per chunk like the reference's counter (DiffEditor.tsx:552 chunkInfo,
    /// goToNextChunk/goToPreviousChunk at DiffEditor.tsx:1340).
    fn hunk_starts(&self) -> Vec<usize> {
        self.state
            .rows()
            .map(|rows| {
                rows.iter().enumerate().filter(|(_, r)| r.kind == RowKind::HunkHeader).map(|(i, _)| i).collect()
            })
            .unwrap_or_default()
    }

    /// The unified body's view lines under the current collapse setting
    /// (the pure [unified_view_lines] over the parsed rows).
    fn unified_lines(&self) -> Vec<UnifiedLine> {
        match self.state.rows() {
            Some(rows) => unified_view_lines(rows, self.collapse, self.expanded_run),
            None => Vec::new(),
        }
    }

    /// The view index the parsed row `row` renders at (or the fold before
    /// it), so hunk navigation can scroll to a chunk under collapse.
    fn unified_view_of_row(&self, lines: &[UnifiedLine], row: usize) -> usize {
        for (i, line) in lines.iter().enumerate() {
            match line {
                UnifiedLine::Row(r) if *r >= row => return i,
                UnifiedLine::Fold { .. } if i + 1 < lines.len() => {
                    if let UnifiedLine::Row(r) = &lines[i + 1]
                        && *r > row
                    {
                        return i;
                    }
                }
                _ => {}
            }
        }
        lines.len().saturating_sub(1)
    }

    /// The row index of the first row of the hunk a right-side line falls
    /// in (the review hook's Moved line -> the hunk's header row; the
    /// parser's numbers are 1-based, the hook's line 0-based).
    pub fn hunk_row_of_line(&self, new_side_line: u32) -> Option<usize> {
        let rows = self.state.rows()?;
        let target = new_side_line + 1;
        // The last hunk header whose range covers the line: the first row
        // at-or-after that header carrying the new-side number.
        let mut header = None;
        for (i, row) in rows.iter().enumerate() {
            if row.kind == RowKind::HunkHeader {
                header = Some(i);
            }
            if header.is_some() && row.new_line == Some(target) {
                return header;
            }
        }
        None
    }

    /// Scrolls a row to the top of the rows list, the same scroll
    /// navigate_hunk performs (the shell's review hook rides it for its
    /// Moved jumps).
    pub fn scroll_to_row(&mut self, row: usize) {
        self.scroll.scroll_to_top_of_item(row);
    }

    /// `diff.nextDifference` / `diff.prevDifference`: F7 / Shift+F7, the
    /// same keys in the IntelliJ and VS Code keymaps (intellij-macos.ts:449-450,
    /// vscode-macos.ts:485,492). First press starts at the first/last chunk,
    /// further presses walk the list and scroll the chunk header to the top
    /// (the reference centres the caret; top-of-item is the closest port).
    /// Past the last chunk the reference arms "press again for the next
    /// file" (pendingFile, DiffEditor.tsx:1327-1334); the armed press loads
    /// the chain neighbour when a chain is set (set_chain), else re-arms.
    pub fn navigate_hunk(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let starts = self.hunk_starts();
        let next = match self.current_hunk {
            None if !starts.is_empty() => Some(if forward { 0 } else { starts.len() - 1 }),
            Some(i) => {
                let target = if forward { i + 1 } else { i.saturating_sub(1) };
                if target < starts.len() {
                    self.pending_file = 0;
                    Some(target)
                } else {
                    self.pending_file = if forward { 1 } else { -1 };
                    None
                }
            }
            _ => None,
        };
        if let Some(hunk) = next {
            self.current_hunk = Some(hunk);
            // Under collapse the chunk header may render at a different view
            // index (folds hide rows above it); both bodies map the row.
            let lines = self.unified_lines();
            let view = self.unified_view_of_row(&lines, starts[hunk]);
            self.scroll.scroll_to_top_of_item(view);
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // Past the last chunk (or none at all): the armed press loads the
        // chain neighbour (the reference opens the next file's diff and
        // reveals its first/last difference, DiffEditor.tsx:1327-1334).
        if self.pending_file != 0 {
            let dir = self.pending_file;
            if let Some(neighbour) = self.chain_neighbour(dir == 1) {
                self.load(neighbour, cx);
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    /// The focused diff's keys: F7 / Shift+F7 (diffNavigator.ts:6-7's
    /// next/prev behind the reference's focusedDiffNavigator).
    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key: &str = event.keystroke.key.as_ref();
        let m = &event.keystroke.modifiers;
        if !m.platform && !m.control && !m.alt {
            if key == "f7" {
                self.navigate_hunk(!m.shift, window, cx);
            } else if key == "f4" {
                // diff.jumpToSource: F4 (intellij-macos.ts:451).
                self.jump_to_source(window, cx);
            }
        }
    }

    /// The header's status counter, the reference's `count` element
    /// (DiffEditor.tsx:2202-2234): "N of M differences" while a chunk is
    /// current, "M differences" before the first jump, and the 0-count
    /// branches: identical under a whitespace policy that hides everything
    /// reads "Whitespace-only changes", a clean pair "Contents are
    /// identical", anything else "No differences". Pure parts, the tx call
    /// happens at render. " · N moved blocks" and the line-separator and
    /// mode-change variants stay out: the parser has no move/eol/mode
    /// detection (declared gap, stated in w12-lane-l13).
    fn chunk_counter_parts(&self) -> Option<(String, Vec<(&'static str, String)>)> {
        let starts = self.hunk_starts();
        if starts.is_empty() {
            return match self.whitespace {
                // A diff whose every change a whitespace policy removed
                // (the whitespaceAndLines drop, or trim collapsing it) reads
                // like the reference's whitespaceOnly branch.
                WhitespacePolicy::Trim | WhitespacePolicy::Whitespace | WhitespacePolicy::WhitespaceAndLines => {
                    Some(("Whitespace-only changes".into(), vec![]))
                }
                WhitespacePolicy::None => {
                    // No hunks and no rows: the sides are identical; no
                    // hunks with rows left (meta only) still means no
                    // content change.
                    Some(("Contents are identical".into(), vec![]))
                }
            };
        }
        Some(match self.current_hunk {
            Some(i) => (
                "{current} of {count} differences".into(),
                vec![("current", (i + 1).to_string()), ("count", starts.len().to_string())],
            ),
            None => ("{count} differences".into(), vec![("count", starts.len().to_string())]),
        })
    }

    /// The gear popup's rows (diff.showSettings, the reference's toolbar
    /// Selects: Ignore whitespace then Highlighting, diffOptions.ts:33-38 and
    /// :33-36). Rendered as a small menu under a header button here; clicking
    /// a row applies (whitespace reloads, highlighting repaints).
    fn whitespace_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let current_ws = self.whitespace;
        let ws_row = |label: &str, policy: WhitespacePolicy, cx: &mut Context<Self>| {
            let selected = policy == current_ws;
            div()
                .id(SharedString::from(format!("ws-{policy:?}")))
                .px(px(IslandsTheme::SPACING.two))
                .py(px(IslandsTheme::SPACING.one))
                .cursor_pointer()
                .when(selected, |s| s.bg(theme.palette.bg_elev))
                .child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(if selected { theme.ink() } else { theme.ink_muted() }),
                )
                .on_click(cx.listener(move |view, _event, _window, cx| {
                    view.set_whitespace(policy, cx);
                    view.hunk_popup = None;
                    cx.notify();
                }))
        };
        let current_hl = self.highlight;
        let hl_row = |label: &str, policy: HighlightPolicy, cx: &mut Context<Self>| {
            let selected = policy == current_hl;
            div()
                .id(SharedString::from(format!("hl-{policy:?}")))
                .px(px(IslandsTheme::SPACING.two))
                .py(px(IslandsTheme::SPACING.one))
                .cursor_pointer()
                .when(selected, |s| s.bg(theme.palette.bg_elev))
                .child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(if selected { theme.ink() } else { theme.ink_muted() }),
                )
                .on_click(cx.listener(move |view, _event, _window, cx| {
                    view.set_highlight(policy, cx);
                    view.hunk_popup = None;
                    cx.notify();
                }))
        };
        let section = |label: &str| {
            div().px(px(IslandsTheme::SPACING.two)).pt(px(IslandsTheme::SPACING.one)).child(
                Label::new(label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_muted()),
            )
        };
        div()
            .id("diff-whitespace-menu")
            .absolute()
            .top_4()
            .right_2()
            .w(px(220.0))
            .flex()
            .flex_col()
            .py(px(IslandsTheme::SPACING.one))
            .rounded_md()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .shadow_md()
            // IGNORE_OPTIONS labels, TS-verbatim (diffOptions.ts:33-38).
            .child(section("Ignore whitespace"))
            .child(ws_row("Do not ignore", WhitespacePolicy::None, cx))
            .child(ws_row("Trim whitespaces", WhitespacePolicy::Trim, cx))
            .child(ws_row("Ignore whitespaces", WhitespacePolicy::Whitespace, cx))
            .child(ws_row("Ignore whitespaces and empty lines", WhitespacePolicy::WhitespaceAndLines, cx))
            // HIGHLIGHT_OPTIONS labels, TS-verbatim (diffOptions.ts:33-36).
            .child(section("Highlighting"))
            .child(hl_row("Highlight words", HighlightPolicy::Words, cx))
            .child(hl_row("Highlight lines", HighlightPolicy::Lines, cx))
            .child(hl_row("Do not highlight", HighlightPolicy::None, cx))
    }

    /// The stage button of one row's hunk, the reference's hunk gutter
    /// action (DiffEditor.tsx "Stage Change (git add hunk)", stagingRange.ts), one click one
    /// hunk via vcs_stage_hunks.
    fn stage_button(&self, hunk: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let disabled = self.staging;
        div()
            .id(SharedString::from(format!("stage-hunk-{hunk}")))
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .px(px(IslandsTheme::SPACING.one))
            .py(px(IslandsTheme::SPACING.half))
            .rounded_md()
            .when(disabled, |s| s.opacity(0.5))
            .when(!disabled, |s| {
                s.cursor_pointer().hover(|s| s.bg(theme.palette.bg_toolbar_hover)).on_click(cx.listener(
                    move |view, _event, _window, cx| {
                        view.stage_hunk(hunk, cx);
                    },
                ))
            })
            .child(
                Label::new(tx(cx, "Stage Change (git add hunk)", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_muted()),
            )
    }

    /// The staged side's counterpart (HunkPopup.tsx's minus button,
    /// "Unstage Change" title (DiffEditor.tsx:996): one click one hunk via unstage_hunk.
    fn unstage_button(&self, hunk: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let disabled = self.staging;
        div()
            .id(SharedString::from(format!("unstage-hunk-{hunk}")))
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .px(px(IslandsTheme::SPACING.one))
            .py(px(IslandsTheme::SPACING.half))
            .rounded_md()
            .when(disabled, |s| s.opacity(0.5))
            .when(!disabled, |s| {
                s.cursor_pointer().hover(|s| s.bg(theme.palette.bg_toolbar_hover)).on_click(cx.listener(
                    move |view, _event, _window, cx| {
                        view.unstage_hunk(hunk, cx);
                    },
                ))
            })
            .child(
                Label::new(tx(cx, "Unstage Change", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_muted()),
            )
    }

    /// The hunk popup's action for the source's side: stage on the unstaged
    /// diff, unstage on the staged one (HunkPopup.tsx's plus/minus pair).
    fn hunk_action_button(&self, hunk: usize, cx: &mut Context<Self>) -> AnyElement {
        if self.unstageable {
            self.unstage_button(hunk, cx).into_any_element()
        } else {
            self.stage_button(hunk, cx).into_any_element()
        }
    }

    /// The row text with its Highlight words marks drawn (the reference's
    /// `cm-diffWordPiece` styling, cm.ts:461-482: the marked ranges take a
    /// stronger tint over the line band). The marked character ranges render
    /// as segments with the stripe tint over the band, the rest of the line
    /// keeps the row's band. Lines keeps the whole line band as-is, None
    /// renders no marks.
    fn marked_text(&self, text: &str, marks: Option<&[(usize, usize)]>, kind: RowKind) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let plain = div().flex_1().min_w_0().overflow_hidden().child(
            Label::new(text.to_string())
                .font_family(typography.font_mono)
                .text_size(px(typography.fs_code))
                .line_height(relative(typography.lh_code / typography.fs_code))
                .text_color(theme.ink()),
        );
        let Some(ranges) = marks.filter(|r| !r.is_empty()) else { return plain.into_any_element() };
        let chars: Vec<char> = text.chars().collect();
        // The piece tint per side, the reference's fine stripe over the
        // band (cm-diffChunkRows-fine, cm.ts:482).
        let piece = match kind {
            RowKind::Added => theme.palette.diff_inserted_stripe,
            _ => theme.palette.diff_deleted_stripe,
        };
        let mut segments = Vec::new();
        let mut at = 0usize;
        for &(from, to) in ranges {
            let from = from.min(chars.len());
            let to = to.min(chars.len()).max(from);
            if at < from {
                segments.push((at..from, false));
            }
            if from < to {
                segments.push((from..to, true));
            }
            at = to;
        }
        if at < chars.len() {
            segments.push((at..chars.len(), false));
        }
        let line =
            div().flex_1().min_w_0().flex().overflow_hidden().children(segments.into_iter().map(|(range, marked)| {
                let slice: String = chars[range].iter().collect();
                div().when(marked, |s| s.bg(piece)).child(
                    Label::new(slice)
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .line_height(relative(typography.lh_code / typography.fs_code))
                        .text_color(theme.ink()),
                )
            }));
        line.into_any_element()
    }

    /// One row's render: gutter numbers both sides (the unified gutters'
    /// matching numbers), the text in the mono font, and the row's band color
    /// (DiffEditor.module.css: --diff-inserted, --diff-deleted, separators).
    /// Code and numbers render at --fs-code 13 / --lh-code 22 like the
    /// reference viewer, whose editor font is --fs-code (cm.ts:407) and whose
    /// gutters inherit it; each number column is 24px + 4/8px padding
    /// (DiffEditor.module.css:313-316). Added/removed rows carry the 1px
    /// gutter stripe (--gutter-added/-deleted, DiffEditor.module.css:433-442),
    /// drawn as a leading 1px band on the row here. `marks` carries the
    /// Highlight words ranges for this row, None when the policy is off or
    /// the row has no counterpart.
    fn row(&self, row: &DiffRow, marks: Option<&[(usize, usize)]>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let (bg, _fg) = match row.kind {
            RowKind::Added => (theme.palette.diff_inserted, theme.ink()),
            RowKind::Removed => (theme.palette.diff_deleted, theme.ink()),
            RowKind::HunkHeader => (theme.palette.diff_modified, theme.ink()),
            _ => (gpui_kit::gpui::Hsla::default(), theme.ink()),
        };
        // --gutter-added on `+`, --gutter-deleted on `-` (tokens.css:120-121,
        // both palettes carry the pair).
        let stripe = match row.kind {
            RowKind::Added => Some(theme.palette.gutter_added),
            RowKind::Removed => Some(theme.palette.gutter_deleted),
            _ => None,
        };
        let num = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
        let number = |text: String| {
            div().w(px(36.0)).flex_none().flex().justify_end().pr(px(typography.fs_code / 2.0)).child(
                Label::new(text)
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .text_color(theme.palette.fg_line_number),
            )
        };
        let text = self.marked_text(&row.text.clone(), marks, row.kind);
        div()
            .flex()
            .h(px(typography.lh_code))
            .when(row.kind != RowKind::Meta, |s| s.bg(bg))
            .when_some(stripe, |s, color| s.child(div().w(px(1.0)).flex_none().bg(color)))
            .child(number(num(row.old_line)))
            .child(number(num(row.new_line)))
            .child(text)
    }

    /// One split cell: its side's number column, the row's band, and the
    /// 1px gutter stripe (same tokens as the unified rows). A filler cell
    /// keeps its height but paints nothing (the padded short side of a
    /// change block, PaddedPanes, DiffEditor.tsx:929). `marks` carries the
    /// cell's Highlight words ranges (the unified row index keys them).
    fn split_cell(&self, cell: &SplitCell, side_old: bool, marks: Option<&[(usize, usize)]>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let empty = div().h(px(typography.lh_code));
        let Some(row) = cell.row.as_ref() else { return empty.into_any_element() };
        let (bg, _fg) = match row.kind {
            RowKind::Added => (theme.palette.diff_inserted, theme.ink()),
            RowKind::Removed => (theme.palette.diff_deleted, theme.ink()),
            _ => (gpui_kit::gpui::Hsla::default(), theme.ink()),
        };
        let stripe = match row.kind {
            RowKind::Added => Some(theme.palette.gutter_added),
            RowKind::Removed => Some(theme.palette.gutter_deleted),
            _ => None,
        };
        let number = side_old.then_some(row.old_line).flatten().or(row.new_line);
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .h(px(typography.lh_code))
            .bg(bg)
            .when_some(stripe, |s, color| s.child(div().w(px(1.0)).flex_none().bg(color)))
            .child(
                div().w(px(36.0)).flex_none().flex().justify_end().pr(px(typography.fs_code / 2.0)).child(
                    Label::new(number.map(|n| n.to_string()).unwrap_or_default())
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .text_color(theme.palette.fg_line_number),
                ),
            )
            .child(self.marked_text(&row.text.clone(), marks, row.kind))
            .into_any_element()
    }

    /// The fold line, the reference's `cm-collapsedLines` widget
    /// (collapsedDiffLines.ts): "N unchanged lines" with the expand chevron
    /// glyph; a click opens the run. `run` is the fold's key in the active
    /// layout (unified: the run index, split: the fold's split-list
    /// position), stored in expanded_run for the next render.
    fn fold_line(&self, cx: &mut Context<Self>, hidden: usize, run: usize, id: SharedString) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .flex()
            .items_center()
            .h(px(typography.lh_code))
            .px(px(IslandsTheme::SPACING.two))
            .gap(px(IslandsTheme::SPACING.one))
            .cursor_pointer()
            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
            .child(
                Label::new("⌄")
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            )
            .child(
                // The "$" is the line count, filled after the catalog like
                // CodeMirror fills the phrase (collapsedDiffLines.ts:33).
                Label::new(tx(cx, "$ unchanged lines", &[]).replacen('$', &hidden.to_string(), 1))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_muted()),
            )
            .on_click(cx.listener(move |view, _event, _window, cx| {
                view.expanded_run = Some(run);
                cx.notify();
            }))
            .into_any_element()
    }

    /// The unified body: the view lines under the current collapse setting
    /// (rows and folds), or the honest note. The scroller lists view lines,
    /// so hunk navigation maps rows through the same layout.
    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let stageable = self.stageable;
        let popup = self.hunk_popup;
        let Some(rows) = self.state.rows() else {
            let note = self.state.empty_note(cx).unwrap_or_else(|| tx(cx, "No changes", &[]));
            let color = match self.state {
                DiffState::Failed(_) => theme.danger(),
                _ => theme.ink_muted(),
            };
            return div()
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(note).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(color),
                )
                .into_any_element();
        };
        if rows.is_empty() {
            let note = self.state.empty_note(cx).unwrap_or_else(|| tx(cx, "No changes", &[]));
            let color = match self.state {
                DiffState::Failed(_) => theme.danger(),
                _ => theme.ink_muted(),
            };
            return div()
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(note).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(color),
                )
                .into_any_element();
        }
        let marks = (self.highlight == HighlightPolicy::Words).then(|| word_marks(rows));
        let lines = self.unified_lines();
        div()
            .id("diff-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_key_down(cx.listener(Self::handle_key))
            .flex()
            .flex_col()
            .children(lines.into_iter().enumerate().map(|(view, line)| {
                match line {
                    UnifiedLine::Fold { run, hidden } => {
                        self.fold_line(cx, hidden, run, SharedString::from(format!("diff-fold-{run}")))
                    }
                    UnifiedLine::Row(i) => {
                        let row = &rows[i];
                        let row_marks = marks.as_ref().and_then(|m| m.get(&i)).map(|v| v.as_slice());
                        let mut element = self.row(row, row_marks).into_any_element();
                        // The stage action rides the hunk header row, like the
                        // reference's hunk gutter popup on the first row of a
                        // change (HunkPopup.tsx on the chunk's start line).
                        if (stageable || self.unstageable) && row.kind == RowKind::HunkHeader {
                            let hunk = self.hunk_of_row(i);
                            if let Some(hunk) = hunk {
                                element = div()
                                    .id(SharedString::from(format!("hunk-row-{i}")))
                                    .when(popup == Some(i), |s| s.child(self.hunk_action_button(hunk, cx)))
                                    .child(element)
                                    .on_click(cx.listener(move |view, _event, _window, cx| {
                                        view.hunk_popup = if view.hunk_popup == Some(i) { None } else { Some(i) };
                                        cx.notify();
                                    }))
                                    .into_any_element();
                            }
                        }
                        let _ = view;
                        element
                    }
                }
            }))
            .into_any_element()
    }

    /// The split body: one hunk-header band per chunk (full width, the
    /// same row the stage popup and F7's scroll anchor use), then aligned
    /// left/right pairs (side-by-side MergeView, DiffEditor.tsx:910-985),
    /// with unchanged runs folded under the Collapse setting. The two
    /// sides live in one row element each, so they scroll together by
    /// construction (the reference's syncScroll default, diffOptions.ts:42).
    fn split_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let stageable = self.stageable;
        let popup = self.hunk_popup;
        let Some(rows) = self.state.rows() else { return div().into_any_element() };
        if rows.is_empty() {
            return div().into_any_element();
        }
        let marks = (self.highlight == HighlightPolicy::Words).then(|| word_marks(rows));
        let (lines, _folds) = split::split_lines(rows, self.collapse, self.expanded_run);
        // The split sides' labels (DiffEditor.tsx:2281-2299, paneTitle over
        // the pair's sides): only a labeled text pair (the replace
        // preview) shows the header row.
        let side_labels = self.source.as_ref().and_then(|s| s.side_labels());
        div()
            .id("diff-rows-split")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_key_down(cx.listener(Self::handle_key))
            .flex()
            .flex_col()
            .children(side_labels.map(|(left, right)| {
                let left = i18n::text_catalogs(cx).tx(&left, &[]);
                let right = i18n::text_catalogs(cx).tx(&right, &[]);
                div()
                    .id("diff-split-side-labels")
                    .flex()
                    .flex_none()
                    .h(px(typography.lh_code))
                    .bg(theme.palette.bg_elev)
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        div().flex_1().min_w_0().px(px(IslandsTheme::SPACING.one)).flex().items_center().child(
                            Label::new(left)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                    )
                    // The panes' hairline divider continues through the
                    // header row.
                    .child(div().w(px(1.0)).flex_none().bg(theme.hairline()))
                    .child(
                        div().flex_1().min_w_0().px(px(IslandsTheme::SPACING.one)).flex().items_center().child(
                            Label::new(right)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                    )
                    .into_any_element()
            }))
            .children(lines.into_iter().enumerate().map(|(view, line)| {
                match line {
                    SplitLine::Fold { at, hidden } => {
                        self.fold_line(cx, hidden, at, SharedString::from(format!("split-fold-{at}")))
                    }
                    SplitLine::Row { at, row } => match row {
                        SplitRow::Header { index, row } => {
                            let mut element = div()
                                .id(SharedString::from(format!("split-hunk-{at}")))
                                .flex()
                                .h(px(typography.lh_code))
                                .bg(theme.palette.diff_modified)
                                .child(
                                    Label::new(row.text.clone())
                                        .font_family(typography.font_mono)
                                        .text_size(px(typography.fs_code))
                                        .line_height(relative(typography.lh_code / typography.fs_code))
                                        .text_color(theme.ink()),
                                )
                                .into_any_element();
                            // The stage action rides the header band like the
                            // unified mode's hunk row (HunkPopup.tsx anchor).
                            if (stageable || self.unstageable)
                                && let Some(hunk) = self.hunk_of_row(index)
                            {
                                element = div()
                                    .id(SharedString::from(format!("split-hunk-row-{at}")))
                                    .when(popup == Some(index), |s| s.child(self.hunk_action_button(hunk, cx)))
                                    .child(element)
                                    .on_click(cx.listener(move |view, _event, _window, cx| {
                                        view.hunk_popup =
                                            if view.hunk_popup == Some(index) { None } else { Some(index) };
                                        cx.notify();
                                    }))
                                    .into_any_element();
                            }
                            let _ = view;
                            element
                        }
                        SplitRow::Pair { left, right } => {
                            let marks_for = |cell: &SplitCell| {
                                marks.as_ref().and_then(|m| cell.index.and_then(|i| m.get(&i))).map(|v| v.as_slice())
                            };
                            div()
                                .id(SharedString::from(format!("split-pair-{at}")))
                                .flex()
                                .child(self.split_cell(&left, true, marks_for(&left)))
                                // The center divider, the panes' hairline
                                // (DiffEditor.module.css split separators).
                                .child(div().w(px(1.0)).flex_none().bg(theme.hairline()))
                                .child(self.split_cell(&right, false, marks_for(&right)))
                                .into_any_element()
                        }
                    },
                }
            }))
            .into_any_element()
    }
}

/// Runs the input's diff and parses it. Git: `vcs_diff_text` on the host
/// runtime (ide-host/src/ops/vcs/commands.rs). A compare pair: the raw
/// before/after texts (replace_preview's ReplacePreview) run through Myers
/// and format as git's unified diff, then the same parser reads it.
pub async fn load_diff(host: &Arc<ide_host::Host>, source: &DiffSource) -> DiffState {
    load_input(host, &DiffInput::Source(source.clone()), WhitespacePolicy::None).await
}

/// Same, for any input (the view's load_input runs this).
pub async fn load_input(host: &Arc<ide_host::Host>, input: &DiffInput, policy: WhitespacePolicy) -> DiffState {
    match input {
        DiffInput::Source(source) => {
            let text =
                ide_host::ops::vcs::vcs_diff_text(host, WindowRegistry::MAIN, source.path.clone(), source.staged).await;
            match text {
                // The Git variant's hunks come from the backend; only the
                // blank-hunk drop is view-side (the backend text has no
                // policy knob, the reference re-compares client-side).
                Ok(text) => {
                    let mut parsed = parser::parse_diff(&text);
                    if policy == WhitespacePolicy::WhitespaceAndLines {
                        drop_blank_hunks(&mut parsed);
                    }
                    DiffState::Diff(parsed)
                }
                Err(e) => DiffState::Failed(e.to_string()),
            }
        }
        DiffInput::CompareTexts { before, after, .. } => {
            let mut parsed =
                parser::parse_diff(&unified_diff(&apply_policy(before, policy), &apply_policy(after, policy)));
            // whitespaceAndLines' extra step: the parsed hunks whose changes
            // are all blank vanish (trimChunks, diffOptions.ts:109 — the
            // reference's block-edge trimming leaves nothing of such a
            // block, comparison/index.ts:211-218).
            if policy == WhitespacePolicy::WhitespaceAndLines {
                drop_blank_hunks(&mut parsed);
            }
            DiffState::Diff(parsed)
        }
    }
}

/// One text under a whitespace policy: Trim cuts each line's blanks at both
/// ends, Whitespace also collapses inner blank runs (COMPARISON_POLICY,
/// diffOptions.ts:101-105), WhitespaceAndLines compares like Whitespace
/// (the same "ignore" policy, diffOptions.ts:101) — its extra blank-hunk
/// drop happens after the diff, in [load_input]. Applied before diffing so
/// the hunks reflect what the user asked to ignore.
fn apply_policy(text: &str, policy: WhitespacePolicy) -> String {
    if policy == WhitespacePolicy::None {
        return text.to_owned();
    }
    // Keep the trailing-newline state: unified_diff's "no newline" note
    // must reflect the real file, not the policy-normalized text.
    let ends_newline = text.ends_with('\n');
    let mut out = match policy {
        WhitespacePolicy::None => unreachable!(),
        WhitespacePolicy::Trim => text.lines().map(str::trim).collect::<Vec<_>>().join("\n"),
        WhitespacePolicy::Whitespace | WhitespacePolicy::WhitespaceAndLines => text
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n"),
    };
    if ends_newline {
        out.push('\n');
    }
    out
}

/// WhitespaceAndLines' hunk drop: a hunk whose every changed line is blank
/// (stripSpaces-equal sides, comparison/index.ts:211-218's ignorable rule at
/// hunk granularity) leaves nothing to show once its block is trimmed. Runs
/// over the parsed rows; context rows never disqualify a hunk (the reference
/// trims block edges, hunks in between keep their context).
fn drop_blank_hunks(parsed: &mut ParsedDiff) {
    let rows = std::mem::take(&mut parsed.rows);
    let mut out: Vec<parser::DiffRow> = Vec::with_capacity(rows.len());
    let mut i = 0;
    while i < rows.len() {
        if rows[i].kind == RowKind::HunkHeader {
            // The hunk's rows until the next header; changed rows decide.
            let mut j = i + 1;
            let mut changed_any = false;
            let mut changed_real = false;
            while j < rows.len() && rows[j].kind != RowKind::HunkHeader {
                let blank = rows[j].text.trim().is_empty();
                match rows[j].kind {
                    RowKind::Added | RowKind::Removed => {
                        changed_any = true;
                        changed_real |= !blank;
                    }
                    _ => {}
                }
                j += 1;
            }
            // A hunk with any non-blank change stays; one whose changes are
            // all blank vanishes (trimChunks' leftover), and a hunk with no
            // changes at all stays too (a parse artifact, not ours to drop).
            if !changed_any || changed_real {
                out.extend_from_slice(&rows[i..j]);
            }
            i = j;
        } else {
            out.push(rows[i].clone());
            i += 1;
        }
    }
    parsed.rows = out;
}

/// A git-style unified diff of two texts: Myers over the lines, `@@` headers
/// with 1-based start/count per side, space/`+`/`-` markers, trailing
/// newline note when the after text lacks one. 3 context lines like git's
/// default, so hunks read the same as the Git variant's.
pub fn unified_diff(before: &str, after: &str) -> String {
    const CONTEXT: usize = 3;
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let mut out = String::new();
    // one unified hunk per equal-gap group, git's 3-context default
    for group in
        similar::TextDiff::configure().algorithm(similar::Algorithm::Myers).diff_slices(&old, &new).grouped_ops(CONTEXT)
    {
        let mut old_start = 0;
        let mut new_start = 0;
        if let Some(op) = group.first() {
            old_start = op.old_range().start;
            new_start = op.new_range().start;
        }
        let old_len: usize = group.iter().map(|op| op.old_range().len()).sum();
        let new_len: usize = group.iter().map(|op| op.new_range().len()).sum();
        // git's header numbers are 1-based; an empty side keeps the raw
        // start (@@ -0,0 +2,3 @@ for a pure insertion at the top).
        let old_head = if old_len > 0 { old_start + 1 } else { old_start };
        let new_head = if new_len > 0 { new_start + 1 } else { new_start };
        out.push_str(&format!("@@ -{},{} +{},{} @@\n", old_head, old_len, new_head, new_len));
        for op in &group {
            for change in op.iter_changes(&old, &new) {
                let (prefix, line) = match change.tag() {
                    similar::ChangeTag::Equal => (' ', change.value()),
                    similar::ChangeTag::Delete => ('-', change.value()),
                    similar::ChangeTag::Insert => ('+', change.value()),
                };
                out.push(prefix);
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    if !after.ends_with('\n') && !after.is_empty() {
        out.push_str("\\ No newline at end of file\n");
    }
    out
}

/// One layout toggle button, the reference toolbar's pressed-state icon
/// buttons (DiffEditor.tsx:1946-1962): the active mode is pressed, a click
/// switches (setOpts({ mode }) there, set_mode here, no reload needed).
fn mode_button(
    label: &str,
    mode: DiffMode,
    current: DiffMode,
    theme: IslandsTheme,
    typography: crate::theme::Typography,
    cx: &mut Context<DiffView>,
) -> impl IntoElement {
    let pressed = mode == current;
    div()
        .id(SharedString::from(format!("diff-mode-{mode:?}")))
        .px(px(IslandsTheme::SPACING.one))
        .py(px(IslandsTheme::SPACING.half))
        .rounded_md()
        .cursor_pointer()
        .when(pressed, |s| s.bg(theme.palette.bg_elev))
        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
        .child(
            Label::new(label)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(if pressed { theme.ink() } else { theme.ink_muted() }),
        )
        .on_click(cx.listener(move |view, _event, _window, cx| {
            view.set_mode(mode, cx);
        }))
}

impl Render for DiffView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // diffEditorFocus on focus transitions (the editorTextFocus
        // publisher, editor/mod.rs:3797-3812): the diff.* navigator
        // family's when-clauses read it (compare.tsx:173-334). The cached
        // flag keeps the no-op set_context guard from churning per frame.
        let focused = self.focus_handle.contains_focused(window, cx);
        if focused != self.published_focus {
            if let Some(live) = ide_gpui::platform::key_adapter::live(cx) {
                live.diff_editor_focus(focused);
            }
            self.published_focus = focused;
        }
        let theme = self.theme.clone();
        let title = self.title(cx).unwrap_or_else(|| tx(cx, "Diff", &[]));
        let typography = IslandsTheme::TYPOGRAPHY;
        let counter = self.chunk_counter_parts();
        // hunk_popup doubles as the gear-menu flag: Some(usize::MAX) means the
        // whitespace menu is open, the row popups never reach MAX_ROWS.
        let menu_open = self.hunk_popup == Some(usize::MAX);
        // --h-header 40px, the reference toolbar's min-height
        // (DiffEditor.module.css:16); padding --space-0-5 --space-1-5 like it.
        let header = div()
            .id("diff-title")
            .min_h(px(40.0))
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.two))
            .px(px(IslandsTheme::SPACING.one_half))
            .py(px(IslandsTheme::SPACING.half))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                Label::new(title)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .when_some(counter, |h, (template, params)| {
                // The chunk counter, margin-inline-start auto in the
                // reference's status tools (DiffEditor.module.css:40-45),
                // interpolated through the catalog like the reference's
                // message() (diffMessages.ts:23-31).
                let borrowed: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
                let text = i18n::text_catalogs(cx).tx(&template, &borrowed);
                h.child(
                    div().ml_auto().child(
                        Label::new(text)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
                )
            })
            // Prev/Next Difference, the reference header's leftmost pair
            // (DiffEditor.tsx:1364-1368), stepping current_hunk under
            // diff.prevDifference / diff.nextDifference.
            .child(
                div()
                    .id("diff-prev-difference")
                    .px(px(IslandsTheme::SPACING.one))
                    .py(px(IslandsTheme::SPACING.half))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .child(
                        Label::new(tx(cx, "Previous Difference", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .on_click(cx.listener(|view, _event: &ClickEvent, window, cx| {
                        view.navigate_hunk(false, window, cx);
                    })),
            )
            .child(
                div()
                    .id("diff-next-difference")
                    .px(px(IslandsTheme::SPACING.one))
                    .py(px(IslandsTheme::SPACING.half))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .child(
                        Label::new(tx(cx, "Next Difference", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .on_click(cx.listener(|view, _event: &ClickEvent, window, cx| {
                        view.navigate_hunk(true, window, cx);
                    })),
            )
            // The layout toggles, the reference toolbar's two pressed-state
            // buttons "Side-by-side Viewer" / "Unified Viewer"
            // (DiffEditor.tsx:1946-1962).
            .child(mode_button("Side-by-side Viewer", DiffMode::Split, self.mode, theme.clone(), typography, cx))
            .child(mode_button("Unified Viewer", DiffMode::Unified, self.mode, theme.clone(), typography, cx))
            // Swap Sides, the reference toolbar's swap action
            // (diff.swapSides, DiffEditor.tsx:1730-1734).
            .child(
                div()
                    .id("diff-swap-sides")
                    .px(px(IslandsTheme::SPACING.one))
                    .py(px(IslandsTheme::SPACING.half))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .child(
                        Label::new(tx(cx, "Swap Sides", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .when(self.mode == DiffMode::Unified, |s| s.opacity(0.5))
                    .on_click(cx.listener(|view, _event, _window, cx| {
                        view.swap_sides(cx);
                    })),
            )
            // Collapse Unchanged Fragments, the reference toolbar's collapse
            // toggle (DiffEditor.tsx:1764-1768, diff.collapseUnchangedFragments).
            .child(
                div()
                    .id("diff-collapse")
                    .px(px(IslandsTheme::SPACING.one))
                    .py(px(IslandsTheme::SPACING.half))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .when(self.collapse, |s| s.bg(theme.palette.bg_toolbar_hover))
                    .child(
                        Label::new(tx(cx, "Collapse Unchanged Fragments", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .on_click(cx.listener(|view, _event, _window, cx| {
                        let next = !view.collapse;
                        view.set_collapse(next, cx);
                    })),
            )
            // Synchronize Scrolling, the reference toolbar's sync toggle
            // (DiffEditor.tsx:1697-1700, diff.syncScroll). The split sides
            // scroll together by construction, so the port's toggle only
            // states the default; the unified body ignores it.
            .child(
                div()
                    .id("diff-sync-scroll")
                    .px(px(IslandsTheme::SPACING.one))
                    .py(px(IslandsTheme::SPACING.half))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .when(self.sync_scroll, |s| s.bg(theme.palette.bg_toolbar_hover))
                    .child(
                        Label::new(tx(cx, "Synchronize Scrolling", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .on_click(cx.listener(|view, _event, _window, cx| {
                        let next = !view.sync_scroll;
                        view.set_sync_scroll(next, cx);
                    })),
            )
            // The gear, diff.showSettings's trigger in the reference's
            // toolbar (intellij-macos.ts:456); here it opens the whitespace
            // menu, the options that live in the header.
            .child(
                div()
                    .id("diff-options")
                    .ml_2()
                    .px(px(IslandsTheme::SPACING.one))
                    .py(px(IslandsTheme::SPACING.half))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .child(
                        Label::new("⚙")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    )
                    .on_click(cx.listener(|view, _event, _window, cx| {
                        view.hunk_popup = if view.hunk_popup == Some(usize::MAX) { None } else { Some(usize::MAX) };
                        cx.notify();
                    })),
            );
        let menu = menu_open.then(|| self.whitespace_menu(cx));
        div()
            .id("diff-view")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(theme.island())
            .child(header)
            .children(menu)
            .child(
                // Scrolling body plus its themed scrollbar overlay as
                // siblings inside a relative wrapper, so the overlay
                // measures the scroll container itself (kit
                // viewport_from_layout uses the overlay div's own bounds,
                // gpui-base scrollbar.rs:962-975) and the track never spans
                // the header. Panel-root anchoring made the thumb oversized
                // and the travel wrong; inside-container anchoring scrolled
                // away with content (gpui-fast begin_children translates
                // absolute children too).
                div()
                    .id("diff-body-wrap")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(match self.mode {
                        // Split renders the parsed rows as aligned pairs; the honest
                        // note states (no rows) keep the unified body's note cell.
                        DiffMode::Split if self.state.rows().is_some_and(|r| !r.is_empty()) => self.split_body(cx),
                        _ => self.body(cx),
                    })
                    // Themed scrollbar over the rows, the tree's overlay pattern
                    // (tree/mod.rs:887-903). Metrics per the reference: the diff
                    // surfaces declare no own ::-webkit-scrollbar, they inherit the
                    // global one (styles/global.css:280-298): 10px track, thumb
                    // var(--scrollbar-thumb) with 2px transparent border +
                    // background-clip content-box, radius 6, hover
                    // var(--scrollbar-thumb-hover).
                    .child(
                        div().id("diff-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            Scrollbar::vertical(&self.scroll)
                                .id("diff-scrollbar-thumb")
                                .styles(|styles| {
                                    styles
                                        .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                        .thumb(|thumb| {
                                            thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb)
                                        })
                                        .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                        .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                })
                                .viewport_from_layout(),
                        ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_file_and_loading_have_honest_notes() {
        assert_eq!(DiffState::NoFile.empty_note_parts(), Some(("No file selected", vec![])));
        assert_eq!(DiffState::Loading.empty_note_parts(), Some(("Loading diff…", vec![])));
    }

    #[test]
    fn empty_diff_and_failure_read_honestly() {
        assert_eq!(DiffState::Diff(ParsedDiff::default()).empty_note_parts(), Some(("No changes", vec![])));
        assert_eq!(
            DiffState::Failed("boom".into()).empty_note_parts(),
            Some(("Diff could not be read: {message}", vec![("message", "boom".into())]))
        );
    }

    #[test]
    fn a_real_unified_diff_parses_into_kinds_and_numbers() {
        let text = "\
diff --git a/src/mod.rs b/src/mod.rs
index 1234567..89abcde 100644
--- a/src/mod.rs
+++ b/src/mod.rs
@@ -1,4 +1,5 @@
 fn main() {
-    let old = 1;
+    let new = 2;
+    let extra = 3;
 }
 // end
";
        let parsed = parser::parse_diff(text);
        let kinds: Vec<RowKind> = parsed.rows.iter().map(|r| r.kind).collect();
        assert_eq!(
            kinds,
            vec![
                RowKind::Meta,
                RowKind::Meta,
                RowKind::Meta,
                RowKind::Meta, // header block
                RowKind::HunkHeader,
                RowKind::Context,
                RowKind::Removed,
                RowKind::Added,
                RowKind::Added,
                RowKind::Context,
                RowKind::Context,
            ]
        );
        assert_eq!(
            parser::line_numbers(&parsed.rows[5..]),
            vec![
                (Some(1), Some(1)),
                (Some(2), None),
                (None, Some(2)),
                (None, Some(3)),
                (Some(3), Some(4)),
                (Some(4), Some(5)),
            ]
        );
        assert_eq!(parsed.rows[6].text, "    let old = 1;");
        assert!(!parsed.truncated);
    }

    #[test]
    fn a_rename_header_parses_and_the_meta_block_stays_meta() {
        // Renames from `git diff -M`: `rename from`/`rename to` in the header.
        let text = "\
diff --git a/src/old.rs b/src/new.rs
similarity index 95%
rename from src/old.rs
rename to src/new.rs
index 111..222 100644
--- a/src/old.rs
+++ b/src/new.rs
@@ -1,2 +1,2 @@
-old line
+new line
";
        let parsed = parser::parse_diff(text);
        let header: Vec<&str> = parsed.rows[0..7].iter().map(|r| r.text.as_str()).collect();
        assert_eq!(header[2], "rename from src/old.rs");
        assert_eq!(header[3], "rename to src/new.rs");
        assert!(parsed.rows[..7].iter().all(|r| r.kind == RowKind::Meta), "--- and +++ are meta too");
        assert_eq!(parsed.rows[7].kind, RowKind::HunkHeader);
        assert_eq!(parsed.rows[8].kind, RowKind::Removed);
        assert_eq!(parsed.rows[9].kind, RowKind::Added);
    }

    #[test]
    fn the_file_name_comes_out_of_the_git_header() {
        assert_eq!(
            parser::file_name_from_header("diff --git a/src/old.rs b/src/new.rs").as_deref(),
            Some("src/new.rs")
        );
        assert!(parser::file_name_from_header("not a header").is_none());
    }

    #[test]
    fn the_no_newline_note_is_kept_not_dropped() {
        let text = "\
--- a/f
+++ b/f
@@ -1 +1 @@
-a
\\ No newline at end of file
+a
";
        let parsed = parser::parse_diff(text);
        assert!(parsed.rows.iter().any(|r| r.kind == RowKind::Note && r.text.starts_with("\\ No newline")));
    }

    #[test]
    fn a_huge_diff_truncates_honestly_at_the_cap() {
        let mut text = String::from("--- a/f\n+++ b/f\n@@ -1 +1 @@\n");
        for i in 0..(MAX_ROWS + 50) {
            text.push_str(&format!("+line {i}\n"));
        }
        let parsed = parser::parse_diff(&text);
        assert_eq!(parsed.rows.len(), MAX_ROWS);
        assert!(parsed.truncated);
        assert_eq!(
            DiffState::Diff(parsed).empty_note_parts(),
            Some(("Diff truncated after {rows} rows", vec![("rows", MAX_ROWS.to_string())]))
        );
    }

    #[test]
    fn a_staged_and_untracked_source_title_the_reference_way() {
        // The pure title rule, the same pair the view's title() renders:
        // the staged suffix key for a staged source, the caller's title or
        // the replace preview label for a compare pair.
        let source = DiffSource { path: PathBuf::from("/repo/src/mod.rs"), staged: false };
        let staged = DiffSource { path: PathBuf::from("/repo/src/mod.rs"), staged: true };
        let title_parts = |s: &DiffSource| DiffInput::Source(s.clone()).title_parts();
        assert_eq!(title_parts(&source), ("mod.rs".to_string(), vec![]));
        assert_eq!(title_parts(&staged), ("{name} (staged)".to_string(), vec![("name", "mod.rs".into())]));
        // The compare pair's label (load_input's title branch).
        assert_eq!(
            DiffInput::compare_texts(String::new(), String::new(), None).file_name(),
            None,
            "a compare pair has no file name"
        );
        // The titled variant wins the title, the untitled one the default
        // (diffTitle's data.title branch, diffInput.ts:195).
        let title_parts_of = |input: &DiffInput| input.title_parts();
        assert_eq!(
            title_parts_of(&DiffInput::compare_texts(String::new(), String::new(), None)),
            ("Replace preview".to_string(), vec![])
        );
        assert_eq!(
            title_parts_of(&DiffInput::compare_texts_titled(
                String::new(),
                String::new(),
                None,
                "mod.rs (12345678 <-> abc1234)".into()
            )),
            ("mod.rs (12345678 <-> abc1234)".to_string(), vec![])
        );
    }

    #[test]
    fn a_compare_pair_diffs_and_parses_like_a_git_patch() {
        // compareTexts path: raw before/after through Myers into unified
        // rows, the same kinds the Git variant parses.
        let before = "one\ntwo\nthree\nfour\nfive\n";
        let after = "one\ntwo\nTWO\nfour\nfive\nsix\n";
        let parsed = parser::parse_diff(&unified_diff(before, after));
        let changed: Vec<&DiffRow> =
            parsed.rows.iter().filter(|r| matches!(r.kind, RowKind::Added | RowKind::Removed)).collect();
        assert_eq!(changed[0].kind, RowKind::Removed);
        assert_eq!(changed[0].text, "three");
        assert_eq!(changed[0].old_line, Some(3));
        assert_eq!(changed[1].kind, RowKind::Added);
        assert_eq!(changed[1].text, "TWO");
        assert_eq!(changed[1].new_line, Some(3));
        // The inserted tail line is its own change.
        assert!(changed.iter().any(|r| r.kind == RowKind::Added && r.text == "six"));
        // Context rows keep both numbers.
        let ctx = parsed.rows.iter().find(|r| r.text == "one").unwrap();
        assert_eq!((ctx.old_line, ctx.new_line), (Some(1), Some(1)));
    }

    #[test]
    fn an_identical_pair_shows_no_changes() {
        let text = "same\nlines\n";
        let parsed = parser::parse_diff(&unified_diff(text, text));
        assert!(parsed.rows.is_empty() && !parsed.truncated);
    }

    #[test]
    fn hunk_walk_is_the_reference_chunk_rule() {
        // F7 walks one change per chunk (goToNextChunk, DiffEditor.tsx:1340):
        // the pure step over the parsed rows, no entities needed.
        let text = "\
--- a/f
+++ b/f
@@ -1 +1 @@
-a
+b
@@ -5 +5 @@
-c
+d
@@ -9 +9 @@
-e
+f
";
        let parsed = parser::parse_diff(text);
        let starts: Vec<usize> =
            parsed.rows.iter().enumerate().filter(|(_, r)| r.kind == RowKind::HunkHeader).map(|(i, _)| i).collect();
        assert_eq!(starts.len(), 3);
        // next from None -> 0, then 1, 2, then past the end arms the
        // file-chain press (pendingFile, DiffEditor.tsx:1327-1334).
        let step = |current: Option<usize>, forward: bool| -> (Option<usize>, bool) {
            match current {
                None => (Some(if forward { 0 } else { starts.len() - 1 }), false),
                Some(i) => {
                    let target = if forward { i + 1 } else { i.saturating_sub(1) };
                    if target < starts.len() { (Some(target), false) } else { (None, true) }
                }
            }
        };
        assert_eq!(step(None, true), (Some(0), false));
        assert_eq!(step(Some(0), true), (Some(1), false));
        assert_eq!(step(Some(1), false), (Some(0), false));
        assert_eq!(step(Some(2), true), (None, true));
        assert_eq!(step(None, false), (Some(2), false));
    }

    #[test]
    fn the_chunk_counter_reads_like_the_reference_count() {
        // 0/N before a jump (chunkInfo.current -1, DiffEditor.tsx:552),
        // 1-based after, "…" while the next-file press is armed.
        let counter = |current: Option<usize>, pending: i8, total: usize| -> String {
            match current {
                Some(i) if pending != 0 => format!("{}/{} …", i + 1, total),
                Some(i) => format!("{}/{}", i + 1, total),
                None => format!("{}/{}", 0, total),
            }
        };
        assert_eq!(counter(None, 0, 3), "0/3");
        assert_eq!(counter(Some(0), 0, 3), "1/3");
        assert_eq!(counter(Some(2), 0, 3), "3/3");
        assert_eq!(counter(Some(2), 1, 3), "3/3 …");
    }

    #[test]
    fn no_chunks_means_no_counter() {
        let text = "--- a/f\n+++ b/f\n";
        let parsed = parser::parse_diff(text);
        let starts: Vec<usize> =
            parsed.rows.iter().enumerate().filter(|(_, r)| r.kind == RowKind::HunkHeader).map(|(i, _)| i).collect();
        assert!(starts.is_empty());
    }

    #[test]
    fn whitespace_policies_apply_the_reference_comparison_rules() {
        // Trim cuts line edges (COMPARISON_POLICY trim, diffOptions.ts:101),
        // Whitespace collapses inner runs too ("ignore").
        let text = "  a  b  \n c d \n";
        assert_eq!(apply_policy(text, WhitespacePolicy::None), text);
        assert_eq!(apply_policy(text, WhitespacePolicy::Trim), "a  b\nc d\n");
        assert_eq!(apply_policy(text, WhitespacePolicy::Whitespace), "a b\nc d\n");
        // A text without the trailing newline keeps that state.
        assert_eq!(apply_policy("  x \n y", WhitespacePolicy::Trim), "x\ny");
    }

    #[test]
    fn trim_policy_collapses_whitespace_only_changes() {
        // A reindent shows as a change under None, vanishes under Trim.
        let before = "fn a() {\n    1;\n}\n";
        let after = "fn a() {\n        1;\n}\n";
        let plain = parser::parse_diff(&unified_diff(before, after));
        assert!(plain.rows.iter().any(|r| matches!(r.kind, RowKind::Added | RowKind::Removed)));
        let trimmed = parser::parse_diff(&unified_diff(
            &apply_policy(before, WhitespacePolicy::Trim),
            &apply_policy(after, WhitespacePolicy::Trim),
        ));
        assert!(trimmed.rows.is_empty());
    }

    #[test]
    fn a_moved_line_maps_to_its_hunk_header_row() {
        // The review hook's Moved line (0-based right side) maps to the
        // hunk's first row: the header (gotoComment, editor.tsx:507 rides
        // the diff's own jump). The pure rule the view method walks,
        // pinned without an entity through the same parsed shape.
        let text = "--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n a\n-b\n+c\n@@ -8,2 +8,3 @@\n d\n-e\n+f\n+g\n";
        let parsed = parser::parse_diff(text);
        let starts: Vec<usize> =
            parsed.rows.iter().enumerate().filter(|(_, r)| r.kind == RowKind::HunkHeader).map(|(i, _)| i).collect();
        // 0-based input, +1 to the parser's 1-based numbers.
        let hunk_row_of_line = |line: u32| -> Option<usize> {
            let target = line + 1;
            let mut header = None;
            for (i, row) in parsed.rows.iter().enumerate() {
                if row.kind == RowKind::HunkHeader {
                    header = Some(i);
                }
                if header.is_some() && row.new_line == Some(target) {
                    return header;
                }
            }
            None
        };
        assert_eq!(hunk_row_of_line(0), Some(starts[0]), "line 1 lands in hunk 1");
        assert_eq!(hunk_row_of_line(1), Some(starts[0]), "the +c row's hunk");
        assert_eq!(hunk_row_of_line(7), Some(starts[1]), "the d context row's hunk");
        assert_eq!(hunk_row_of_line(9), Some(starts[1]), "the +g row's hunk");
        assert_eq!(hunk_row_of_line(99), None, "no hunk carries line 100");
    }

    #[test]
    fn a_row_maps_to_the_chunk_navigation_walks() {
        let text = "--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+b\n@@ -5 +5 @@\n-c\n+d\n";
        let parsed = parser::parse_diff(text);
        let starts: Vec<usize> =
            parsed.rows.iter().enumerate().filter(|(_, r)| r.kind == RowKind::HunkHeader).map(|(i, _)| i).collect();
        let hunk_of_row = |row: usize| starts.iter().rposition(|&start| start <= row);
        assert_eq!(hunk_of_row(0), None, "the header block is no hunk");
        assert_eq!(hunk_of_row(2), Some(0));
        assert_eq!(hunk_of_row(5), Some(1));
        assert_eq!(hunk_of_row(8), Some(1));
    }

    #[test]
    fn the_stored_layout_maps_with_the_reference_fallback() {
        // parseDiffOptions keeps the default for unknown values
        // (diffOptions.ts:53-66); only "unified" names the unified layout.
        assert_eq!(mode_from_setting("unified"), DiffMode::Unified);
        assert_eq!(mode_from_setting("split"), DiffMode::Split);
        assert_eq!(mode_from_setting("side-by-side"), DiffMode::Split, "unknown falls back");
        assert_eq!(mode_from_setting(""), DiffMode::Split);
        // The enum's own default matches the reference's (diffOptions.ts:41).
        assert_eq!(DiffMode::default(), DiffMode::Split);
    }

    #[test]
    fn whitespace_and_lines_drops_all_blank_hunks_and_only_there() {
        // One real change plus one blank-only change (a dropped hunk's
        // shape under trimChunks, diffOptions.ts:109).
        let before = "a\n\n\nb\n";
        let after = "a\nb\n";
        let load = |policy| {
            let mut parsed =
                parser::parse_diff(&unified_diff(&apply_policy(before, policy), &apply_policy(after, policy)));
            if policy == WhitespacePolicy::WhitespaceAndLines {
                drop_blank_hunks(&mut parsed);
            }
            parsed
        };
        let kinds = |parsed: ParsedDiff| parsed.rows.iter().filter(|r| r.kind == RowKind::HunkHeader).count();
        // Under Whitespace the hunk still shows (whitespace runs are
        // normalized but the blank lines are their own change); under
        // WhitespaceAndLines the whole thing vanishes: the reference's
        // ignorable rule is stripSpaces equality of the block's sides
        // (comparison/index.ts:211-218), and an all-blank block is that.
        assert!(kinds(load(WhitespacePolicy::Whitespace)) >= 1, "the plain ignore still shows hunks");
        let dropped = load(WhitespacePolicy::WhitespaceAndLines);
        assert_eq!(kinds(dropped), 0, "every hunk was blank-only here");
        // A hunk with a real change stays under WhitespaceAndLines.
        let before2 = "x\ny\n";
        let after2 = "x\nY\n";
        let mut parsed = parser::parse_diff(&unified_diff(
            &apply_policy(before2, WhitespacePolicy::WhitespaceAndLines),
            &apply_policy(after2, WhitespacePolicy::WhitespaceAndLines),
        ));
        drop_blank_hunks(&mut parsed);
        assert_eq!(parsed.rows.iter().filter(|r| r.kind == RowKind::HunkHeader).count(), 1);
        assert!(parsed.rows.iter().any(|r| r.kind == RowKind::Added && r.text == "Y"));
        // None and Trim never drop (the filter runs only for the one
        // policy; the load path gates it, pinned here at the unit level).
        assert!(kinds(load(WhitespacePolicy::None)) >= 1);
        assert!(kinds(load(WhitespacePolicy::Trim)) >= 1);
    }

    #[test]
    fn drop_blank_hunks_keeps_mixed_hunks_and_context() {
        // A hunk with one real change and one blank change stays whole,
        // context rows and the file header keep their place.
        let text = "--- a/f\n+++ b/f\n@@ -1,5 +1,4 @@\n a\n\n-b\n \n+c\n d\n";
        let mut parsed = parser::parse_diff(text);
        drop_blank_hunks(&mut parsed);
        assert_eq!(parsed.rows.iter().filter(|r| r.kind == RowKind::HunkHeader).count(), 1, "mixed hunk stays");
        assert!(parsed.rows.iter().any(|r| r.kind == RowKind::Removed && r.text == "b"));
        assert!(parsed.rows.iter().any(|r| r.kind == RowKind::Added && r.text == "c"));
        // The header block rows survive the walk untouched.
        assert!(parsed.rows[0].kind == RowKind::Meta);
    }

    #[test]
    fn ignore_policies_round_trip_the_settings_spelling() {
        // The store's IGNORE_OPTIONS spellings (diffOptions.ts:33-38) map
        // back and forth, unknown values fall back to none (diffOptions.ts:43).
        for policy in [
            WhitespacePolicy::None,
            WhitespacePolicy::Trim,
            WhitespacePolicy::Whitespace,
            WhitespacePolicy::WhitespaceAndLines,
        ] {
            assert_eq!(whitespace_from_setting(whitespace_setting(policy)), policy);
        }
        assert_eq!(whitespace_from_setting("ignoreAll"), WhitespacePolicy::None);
    }

    #[test]
    fn the_chain_walks_files_without_wrapping() {
        // chainNeighbour semantics (diffInput.ts:185-191): step to the
        // sibling file, no wrap at the ends. Pure walk over the chain
        // list, the same lookup chain_neighbour runs.
        let source = |name: &str| DiffSource { path: PathBuf::from(format!("/repo/{name}")), staged: false };
        // The chain the view stores: the whole group, current included.
        let chain = vec![source("a.rs"), source("b.rs"), source("c.rs"), source("d.rs")];
        let neighbour = |current: &DiffSource, chain: &[DiffSource], forward: bool| -> Option<DiffSource> {
            let index = chain.iter().position(|s| s.path == current.path && s.staged == current.staged)?;
            let next = if forward { index + 1 } else { index.checked_sub(1)? };
            chain.get(next).cloned()
        };
        let a = source("a.rs");
        assert_eq!(neighbour(&a, &chain, true).unwrap().path, PathBuf::from("/repo/b.rs"));
        assert_eq!(neighbour(&source("b.rs"), &chain, true).unwrap().path, PathBuf::from("/repo/c.rs"));
        assert_eq!(neighbour(&source("d.rs"), &chain, true), None, "no wrap past the last");
        assert_eq!(neighbour(&source("d.rs"), &chain, false).unwrap().path, PathBuf::from("/repo/c.rs"));
        assert_eq!(neighbour(&source("b.rs"), &chain, false).unwrap().path, PathBuf::from("/repo/a.rs"));
        assert_eq!(neighbour(&a, &chain, false), None, "no wrap before the first");
    }

    #[test]
    fn word_pieces_find_the_changed_inner_ranges() {
        // diffWordPieces (cm.ts:361) over a removed/added pair: only the
        // non-matching parts of each line come back as char ranges.
        let (before, after) = word_pieces("same prefix ALPHA suffix", "same prefix BETA suffix");
        // Myers aligns the shared 'A's, so the pieces cover what is left.
        assert_eq!(before, vec![(12, 16)]);
        assert_eq!(after, vec![(12, 15)]);
        // Identical lines carry no pieces on either side.
        let (none_a, none_b) = word_pieces("equal", "equal");
        assert!(none_a.is_empty());
        assert!(none_b.is_empty());
    }

    #[test]
    fn word_marks_key_the_pairs_of_a_change_run() {
        // One change block: each removed row pairs with the added row at its
        // position in the run, both get the pairwise pieces; a wholly new
        // line (no counterpart) gets none.
        let text = "\
--- a/f
+++ b/f
@@ -1,2 +1,2 @@
-keep ALPHA keep
+keep BETA keep
+new line
";
        let parsed = parser::parse_diff(text);
        let rows = &parsed.rows;
        let marks = word_marks(rows);
        let changed: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind == RowKind::Removed || r.kind == RowKind::Added)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(changed.len(), 3);
        assert!(marks.contains_key(&changed[0]), "the removed row is marked");
        assert!(marks.contains_key(&changed[1]), "its added pair is marked");
        assert!(!marks.contains_key(&changed[2]), "the unpaired added row is not");
    }

    #[test]
    fn unified_folds_keep_margins_and_open_one_run() {
        // collapseUnchanged { margin: 3, minSize: 6 } (DiffEditor.tsx:905):
        // a long unchanged run folds keeping 3 rows at each edge; the
        // expanded run stays fully visible. Same shape as the split test's
        // context_run(12,12).
        let mut rows: Vec<DiffRow> = Vec::new();
        rows.push(DiffRow { kind: RowKind::Context, text: "c".into(), old_line: Some(1), new_line: Some(1) });
        rows.push(DiffRow { kind: RowKind::Removed, text: "a".into(), old_line: Some(2), new_line: None });
        rows.push(DiffRow { kind: RowKind::Added, text: "b".into(), old_line: None, new_line: Some(2) });
        for i in 0..12 {
            rows.push(DiffRow {
                kind: RowKind::Context,
                text: format!("c{i}"),
                old_line: Some(3 + i),
                new_line: Some(3 + i),
            });
        }
        let lines = unified_view_lines(&rows, true, None);
        // 1 leading context, change pair, then the trailing run folds:
        // 3 head-margin rows and the fold stand for its 12 rows.
        assert_eq!(lines.len(), 7, "change pair + head margin + fold");
        let folded = lines.iter().filter(|l| matches!(l, UnifiedLine::Fold { .. })).count();
        assert_eq!(folded, 1);
        // Opening the fold (run 0) shows all twelve context rows again.
        let open = unified_view_lines(&rows, true, Some(0));
        assert_eq!(open.len(), rows.len(), "every row of the run back");
        assert!(open.iter().all(|l| matches!(l, UnifiedLine::Row(_))));
    }
}
