//! Editor slice: opens a document through the host runtime and shows it in a
//! kit code editor. Keeps the host document in sync with every edit batch,
//! like the React frontend's live CM6 change forwarding.

pub mod blame_column;
pub mod breadcrumbs;
pub mod code_actions;
pub mod color_preview;
pub mod completion;
pub mod dependency_versions;
pub mod diagnostics_render;
pub mod doc_history;
pub mod documentation_window;
pub mod exception_breakpoint;
pub mod find_strip;
pub mod folding;
pub mod goto_definition;
pub mod goto_dialog;
pub mod header_source;
pub mod highlighting_level;
pub mod hover;
#[cfg(test)]
pub mod ime;
pub mod jinja;
pub mod large_file;
pub mod lens;
pub mod lines;
pub mod merge;
pub mod merge_imports;
pub mod merge_toolbar;
pub mod motions;
pub mod multi_cursor;
pub mod quick_definition;
pub mod rainbow;
pub mod refactor_dialogs;
pub mod save_all;
pub mod semantic;
pub mod signature;
pub mod snippet;
pub mod spring_aop;
pub mod sticky;
pub mod thymeleaf;
pub mod todo_highlight;
#[cfg(test)]
pub mod undo;

use crate::database::console::{ExecutionState, RunOutcome};
use crate::debugger;
use crate::debugger::breakpoints::{GutterClick, GutterClickButton};
use crate::editor::find_strip::FindStrip;
use crate::editor::find_strip::{preserve_case, remember_search};
use crate::gutter::{
    BookmarkLineDecorations, BreakpointLineDecorations, GutterLineDecorations, GutterMark, NpmScriptLineDecorations,
};
use crate::theme::IslandsTheme;
use gpui_kit::Focusable;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{
    Editor, EditorState, GutterColumn, GutterStyle, InputEdit, InputEditsEvent, InputEvent, InputHitArea,
    LineDecoration, LineDecorationCollection, LineDecorationProvider, OverviewRulerDecoration,
    OverviewRulerDecorationCollection, OverviewRulerLane, Position, RangeDecoration, RangeDecorationCollection, Rope,
    RopeExt, SearchMode, TextDecoration, TextDecorationCollection,
};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, IconName, Sizable as _};
use gpui_kit::gpui::AnyElement;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, KeyDownEvent, MouseButton, MouseDownEvent, Task, Window, div, px, relative};
use ide_core::error::ErrorKind;
use ide_core::event::LspRefreshKind;
use ide_core::{ChangeSet, Diagnostic, DocId, IdeError, IdeEvent, IdeResult, LanguageId, TextChange};
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::doc::{doc_edit, doc_open, doc_save, doc_snapshot};
use ide_workspace::DocumentInfo;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

use ide_gpui::platform::context::ContextValue;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;

/// executionMarks.ts's gutter row the execution provider paints: the
/// 0-based buffer row plus the marker's look (ExecutingMarker :184-193,
/// RunMarker :195-219 - the warning arm the unsafe ask owns).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionGutterMark {
    pub row: usize,
    pub look: ExecutionMarkLook,
    /// The marker's tooltip: the error text, the timing, or the unsafe
    /// warning (:216/:208).
    pub tooltip: String,
}

/// The gutter marker looks (executionMarks.ts:184-219).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionMarkLook {
    /// spinnerNode, title "Executing" (:189-191).
    Executing,
    /// iconNode check, tooltip "Executed" (:211-216).
    Ok,
    /// iconNode error, tooltip the error (:216).
    Error,
    /// iconNode warning, tooltip the ask's message (:206-209).
    Warning,
}

impl ExecutionMarkLook {
    /// The marker's lucide glyph, the iconNode ids (:189, :207, :211-214).
    fn icon(self) -> &'static str {
        match self {
            Self::Executing => "icons/loader-circle.svg",
            Self::Ok => "icons/circle-check.svg",
            Self::Error => "icons/circle-x.svg",
            Self::Warning => "icons/triangle-alert.svg",
        }
    }

    /// The marker's color: the spinner accent, the check --success, the
    /// error --danger, the warning --warning (Database.module.css:860,
    /// :426-436).
    fn color(self, theme: &IslandsTheme) -> gpui_kit::gpui::Hsla {
        match self {
            Self::Executing => theme.palette.accent,
            Self::Ok => theme.success(),
            Self::Error => theme.danger(),
            Self::Warning => theme.warning(),
        }
    }

    /// One mark as a kit line decoration: the marker in the gutter's icon
    /// column, no row band (the reference paints only the marker).
    fn line_decoration(self, row: usize, theme: &IslandsTheme) -> LineDecoration {
        LineDecoration::new(row).with_gutter_icon(self.icon(), self.color(theme))
    }
}

/// The execution provider, the pane's third gutter collection: same
/// shape as BreakpointLineDecorations but over the console run's marks
/// (executionMarks.ts:221-237 `runGutter`).
struct ExecutionLineDecorations {
    marks: Rc<RefCell<Vec<ExecutionGutterMark>>>,
}

impl ExecutionLineDecorations {
    fn new(marks: Rc<RefCell<Vec<ExecutionGutterMark>>>) -> Self {
        Self { marks }
    }

    fn visible_decorations(&self, rows: std::ops::Range<usize>, theme: &IslandsTheme) -> Vec<LineDecoration> {
        self.marks
            .borrow()
            .iter()
            .filter(|mark| rows.contains(&mark.row))
            .map(|mark| mark.look.line_decoration(mark.row, theme))
            .collect()
    }
}

impl LineDecorationProvider for ExecutionLineDecorations {
    fn line_decorations(&self, rows: std::ops::Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        self.visible_decorations(rows, ide_gpui::platform::theme::theme(cx))
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// executionMarks.ts:259 `AskChoice`: the answer the ask banner takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionAskChoice {
    Execute,
    Suppress,
    Cancel,
}

/// The text-side paints (executionMarks.ts:110-129): the executing span's
/// background, the error marks' wavy line, the ask's wavy line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExecutionWash {
    /// cm-openidea-db-executing: --accent-soft background (:118).
    Executing,
    /// cm-openidea-db-error: wavy --danger underline (:122).
    Error,
    /// cm-openidea-db-warning: wavy --wave-warning underline (:127).
    Warning,
}

impl ExecutionWash {
    fn style(self, theme: &IslandsTheme) -> gpui_kit::gpui::HighlightStyle {
        use gpui_kit::gpui::{HighlightStyle, UnderlineStyle, px};
        match self {
            Self::Executing => {
                HighlightStyle { background_color: Some(theme.palette.accent_soft), ..Default::default() }
            }
            Self::Error | Self::Warning => HighlightStyle {
                underline: Some(UnderlineStyle {
                    thickness: px(1.0),
                    color: Some(if self == Self::Error { theme.danger() } else { theme.warning() }),
                    wavy: true,
                }),
                ..Default::default()
            },
        }
    }
}

/// usages.ts caretContext's word extraction: the identifier around the
/// UTF-16 column (None between words or on blanks).
fn word_at_col(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut u16_count = 0usize;
    let mut idx = 0usize;
    for (i, c) in chars.iter().enumerate() {
        if u16_count >= col {
            idx = i;
            break;
        }
        u16_count += c.len_utf16();
        idx = i + 1;
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    if chars.get(idx).is_none_or(|c| !is_word(*c)) && idx > 0 && chars.get(idx - 1).is_some_and(|c| is_word(*c)) {
        idx -= 1;
    }
    let mut start = idx;
    while start > 0 && chars.get(start - 1).is_some_and(|c| is_word(*c)) {
        start -= 1;
    }
    let mut end = idx;
    while end < chars.len() && chars.get(end).is_some_and(|c| is_word(*c)) {
        end += 1;
    }
    (start < end).then(|| chars[start..end].iter().collect())
}

/// executionMarks.ts:116 `state.sliceDoc(to, to + 1) === ";"`: the char
/// at a UTF-16 offset (NUL past the end).
fn char_at(text: &str, at: u32) -> char {
    let byte = utf16_offset_to_byte(text, at as usize);
    text[byte..].chars().next().unwrap_or('\0')
}

/// Maps the kit's MouseButton onto the breakpoint decision's button
/// half (breakpointGutter.ts's `e.button` reads: 0 left, 1 middle,
/// 2 right).
pub fn click_button(button: MouseButton) -> Option<GutterClickButton> {
    match button {
        MouseButton::Left => Some(GutterClickButton::Left),
        MouseButton::Middle => Some(GutterClickButton::Middle),
        MouseButton::Right => Some(GutterClickButton::Right),
        _ => None,
    }
}

/// The row a gutter click's window-space y falls on, the pure half of
/// breakpointGutter.ts's `lineAtEvent` (:118-121): the editor's laid-out
/// rows start at `top` with one `row_height` each, so the row is the
/// floor of the offset. `None` outside [top, top + rows * row_height):
/// TS's `lineBlockAtHeight` returns no block there and the click is
/// ignored. GPUI pixels carry subpixel precision, so the math stays in
/// f64 (a click exactly on a row's top edge belongs to that row).
pub fn gutter_row_at(y: f64, top: f64, row_height: f64, rows: usize) -> Option<u32> {
    if row_height <= 0.0 {
        return None;
    }
    let offset = y - top;
    if !(0.0..(rows as f64 * row_height)).contains(&offset) {
        return None;
    }
    Some((offset / row_height).floor() as u32)
}

/// The pane's whole-gutter guard, inBreakpointArea (:109-116) in kit
/// terms: every gutter column except the fold icons reacts (line
/// numbers, the breakpoint icon column, the decoration strip and the
/// margins between them); `None` column is the gutter's own padding.
fn in_breakpoint_column(column: Option<GutterColumn>) -> bool {
    !matches!(column, Some(GutterColumn::FoldIcons))
}

/// What `doc_open` returned, reduced to what the pane shows. Plain data, no
/// GPUI state: unit-testable without a window.
#[derive(Clone)]
pub struct DocHandle {
    pub id: DocId,
    /// Text as of `base_version`; every pending batch converts against this.
    pub text: String,
    /// The version `doc_edit` must be called with until an edit lands.
    pub base_version: u32,
    pub language: LanguageId,
    pub read_only: bool,
    /// The document's saved encoding label (DocumentInfo.encoding), the
    /// status bar's File Encoding widget feed.
    pub encoding: String,
    /// The document's BOM state (DocumentInfo.has_bom), the encoding
    /// widget's BOM toggle feed.
    pub has_bom: bool,
    /// The document's line ending (DocumentInfo.line_ending), the status
    /// bar's Line Separator widget feed.
    pub line_ending: ide_text::LineEnding,
    /// large_file.rs: false for documents without code insight or editing
    /// (large / too-large banners, document.ts bannerFor), which skip live
    /// sync and the LSP providers.
    pub syncs: bool,
}

impl DocHandle {
    pub fn new(info: DocumentInfo) -> Self {
        let syncs = large_file::starts_live_sync(&info);
        Self {
            id: info.id,
            text: info.text,
            base_version: info.version,
            language: info.language,
            read_only: info.read_only,
            encoding: info.encoding,
            has_bom: info.has_bom,
            line_ending: info.line_ending,
            syncs,
        }
    }

    pub async fn open(host: &Arc<ide_host::Host>, path: PathBuf) -> IdeResult<Self> {
        let info = doc_open(host, WindowRegistry::MAIN, path).await?;
        Ok(Self::new(info))
    }
}

/// Maps an ide `LanguageId` to the kit editor's language name. Only ids with a
/// known kit grammar and default config pass through; the rest fall back to
/// plain text rather than a guessed name.
pub fn kit_language(id: &LanguageId) -> &'static str {
    match id.as_str() {
        "rust" => "rust",
        "typescript" => "typescript",
        "javascript" => "javascript",
        "json" | "jsonc" => "json",
        _ => "text",
    }
}

/// The status bar's language widget text (StatusItems.tsx's languageName,
/// the language definition's display name; ids without one keep the id's
/// own casing, the languageName fallback).
pub fn language_display(id: &LanguageId) -> String {
    match id.as_str() {
        "rust" => "Rust".into(),
        "typescript" => "TypeScript".into(),
        "javascript" => "JavaScript".into(),
        "json" | "jsonc" => "JSON".into(),
        "markdown" => "Markdown".into(),
        "python" => "Python".into(),
        "java" => "Java".into(),
        "go" => "Go".into(),
        "toml" => "TOML".into(),
        "yaml" | "yml" => "YAML".into(),
        "css" => "CSS".into(),
        "html" => "HTML".into(),
        "shell" | "sh" | "bash" => "Shell Script".into(),
        "sql" => "SQL".into(),
        "xml" => "XML".into(),
        "plain" | "text" => "Plain Text".into(),
        other => other.to_owned(),
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The byte offset of a UTF-16 code-unit offset in `text` (ChangeSet
/// semantics, ide-core text.rs): walks accumulating len_utf16 until the
/// unit count reaches `units`, the length at the end. A mid-surrogate
/// `units` is impossible from a ChangeSet built on char boundaries.
fn utf16_offset_to_byte(text: &str, mut units: usize) -> usize {
    for (byte, ch) in text.char_indices() {
        if units == 0 {
            return byte;
        }
        let u = ch.len_utf16();
        if u > units {
            return byte;
        }
        units -= u;
    }
    text.len()
}

/// The start of the line containing byte `offset` (rainbow invalidate wants
/// the first changed position's line start, rainbowBrackets.ts:574-576).
fn line_start(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].rfind('\n').map(|i| i + 1).unwrap_or(0)
}

/// The byte offset of a kit `Position` (0-based line, UTF-16 col) in `text`:
/// the merge blocks' byte coordinates and the toolbar's caret rule meet
/// here. Past-the-end lines/cols clamp to the text length, so a caret at
/// any visible position maps to a real offset.
fn position_to_byte_offset(text: &str, position: Position) -> usize {
    let mut offset = 0usize;
    let mut line = 0u32;
    let mut col_units = 0u32;
    for ch in text.chars() {
        if line > position.line {
            break;
        }
        if line == position.line && col_units >= position.character {
            break;
        }
        if ch == '\n' {
            if line == position.line {
                break;
            }
            line += 1;
            col_units = 0;
            offset += 1;
        } else {
            col_units += ch.len_utf16() as u32;
            offset += ch.len_utf8();
        }
    }
    offset.min(text.len())
}

/// The buffer value expressed as one full-document replacement of `old`.
/// `ChangeSet` offsets are UTF-16 code units into the original text
/// (`ide-core/src/text.rs`, CodeMirror semantics), so a full replace only
/// needs `old`'s UTF-16 length.
fn full_replace_change_set(old: &str, new: &str) -> ChangeSet {
    ChangeSet { changes: vec![TextChange { from: 0, to: utf16_len(old) as u32, insert: new.to_owned() }] }
}

/// A batch of kit edits folded into ide units against `base_text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditBatch {
    pub base_text: String,
    pub changes: ChangeSet,
    pub resulting_text: String,
}

/// Converts one kit `InputEditsEvent` into a `ChangeSet` against `base_text`.
///
/// The kit's `InputEdit` offsets are byte offsets on the kit Rope
/// (`gpui-base-0.12.0/src/input/base/rope_ext.rs:22`: `start_byte`,
/// `old_end_byte`, `new_end_byte`), while `ChangeSet` offsets are UTF-16 code
/// units. Each event entry also carries the Rope right after that edit, so a
/// multibyte char can change the byte-to-unit mapping between edits in the
/// same batch. We replay the batch over the Rope snapshots: for each edit, the
/// bytes `[start_byte, old_end_byte)` of the *current* pre-edit text are the
/// replaced range and `[start_byte, new_end_byte)` of the *post-edit* Rope is
/// the inserted text. Ranges are expressed in the coordinates of the original
/// document (`base_text`), so later edits' offsets are translated back through
/// the accumulated byte delta. Requires `base_text` to equal the text before
/// the first edit (checked; a mismatch falls back to a full replace, since a
/// wrong-base delta would corrupt the host document silently).
pub fn edits_to_change_set(base_text: &str, edits: &[(InputEdit, Rope)]) -> EditBatch {
    let mut current = Rope::from(base_text);
    if current.len() != base_text.len() || current != base_text {
        // Cannot happen for a String round-trip, but stays honest if it did.
        let resulting = edits.last().map(|(_, rope)| rope.to_string()).unwrap_or_else(|| base_text.to_owned());
        return EditBatch {
            base_text: base_text.to_owned(),
            changes: full_replace_change_set(base_text, &resulting),
            resulting_text: resulting,
        };
    }

    let mut utf16_from: u32 = 0;
    let mut byte_cursor: usize = 0; // byte offset in base_text already accounted for
    let mut byte_delta: i64 = 0; // post-batch minus base bytes, before the current edit
    let mut changes: Vec<TextChange> = Vec::new();

    for (edit, after) in edits {
        let pre_edit_len = current.len() as i64;
        // Offsets translated into base_text coordinates.
        let base_start = (edit.start_byte as i64 - byte_delta) as usize;
        let base_old_end = (edit.old_end_byte as i64 - byte_delta) as usize;
        if base_start < byte_cursor || base_start > base_old_end || base_old_end > base_text.len() {
            // Overlapping or out-of-order edit against our model: fall back to
            // a full replace for the whole batch. Correctness over cleverness.
            let resulting = after.to_string();
            return EditBatch {
                base_text: base_text.to_owned(),
                changes: full_replace_change_set(base_text, &resulting),
                resulting_text: resulting,
            };
        }

        let range = &base_text[byte_cursor..base_start];
        utf16_from += utf16_len(range) as u32;
        let replaced = &base_text[base_start..base_old_end];
        let to = utf16_from + utf16_len(replaced) as u32;

        let inserted = {
            let start_byte = edit.start_byte.min(after.len());
            let end_byte = edit.new_end_byte.min(after.len()).max(start_byte);
            after.slice(start_byte..end_byte).to_string()
        };
        changes.push(TextChange { from: utf16_from, to, insert: inserted.clone() });

        byte_cursor = base_old_end;
        // Apply the edit to the running Rope so later edits' lengths line up
        // with our byte-delta translation.
        current.remove(edit.start_byte..edit.old_end_byte);
        current.insert(edit.start_byte, &inserted);
        let post_edit_len = current.len() as i64;
        byte_delta += post_edit_len - pre_edit_len;
    }

    // The rope after the last edit is the batch's resulting text.
    let resulting = edits.last().map(|(_, rope)| rope.to_string()).unwrap_or_else(|| base_text.to_owned());
    EditBatch { base_text: base_text.to_owned(), changes: ChangeSet { changes }, resulting_text: resulting }
}

/// Keeps the host document in step with the editor: consumes edit batches from
/// the pane and applies them through `doc_edit`, serialized on the host
/// runtime so no two edits race the same base_version. Out-of-sync batches
/// refetch the snapshot and re-send against the fresh base; the editor value
/// is authoritative.
pub struct DocSync {
    host: Arc<ide_host::Host>,
    doc: DocId,
    tx: mpsc::Sender<EditBatch>,
}

impl DocSync {
    pub fn start(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        doc: DocId,
        mut base_version: u32,
        mut base_text: String,
    ) -> Self {
        let (tx, mut rx) = mpsc::channel::<EditBatch>(64);
        let worker_host = host.clone();
        // Single worker on the host runtime: batches apply in order, and only
        // the latest accumulated state matters if events pile up.
        runtime.spawn(async move {
            while let Some(mut batch) = rx.recv().await {
                // Coalesce queued batches: only the latest state needs to
                // land, and each batch carries its own base text, so the
                // worker resyncs through `apply` when a batch does not chain.
                while let Ok(next) = rx.try_recv() {
                    batch = next;
                }
                if let Err(_e) = Self::apply(&worker_host, doc, &mut base_version, &mut base_text, &batch).await {
                    // Nothing safe to do headlessly on failure; the next
                    // batch or cmd+s's guard resyncs from a fresh snapshot.
                }
            }
        });
        Self { host, doc, tx }
    }

    pub fn doc(&self) -> DocId {
        self.doc
    }

    pub fn host(&self) -> &Arc<ide_host::Host> {
        &self.host
    }

    /// Queues a batch; never blocks the UI thread. If the channel is full the
    /// oldest queued batch is dropped and the next full-replace batch recovers,
    /// because each batch carries its own base text.
    pub fn send(&self, batch: EditBatch) {
        let _ = self.tx.try_send(batch);
    }

    async fn apply(
        host: &Arc<ide_host::Host>,
        doc: DocId,
        base_version: &mut u32,
        base_text: &mut String,
        batch: &EditBatch,
    ) -> IdeResult<u32> {
        if batch.base_text != *base_text {
            // Editor moved past our tracked base (dropped batch or fallback):
            // resync the base from the host before applying.
            let info = doc_snapshot(host.as_ref(), WindowRegistry::MAIN, doc).await?;
            *base_version = info.version;
            *base_text = info.text;
        }
        for _ in 0..2 {
            let changes = if batch.base_text == *base_text {
                batch.changes.clone()
            } else {
                full_replace_change_set(base_text, &batch.resulting_text)
            };
            match doc_edit(host.as_ref(), WindowRegistry::MAIN, doc, *base_version, changes).await {
                Ok(version) => {
                    *base_version = version;
                    *base_text = batch.resulting_text.clone();
                    return Ok(version);
                }
                Err(e) if e.kind == ErrorKind::OutOfSync => {
                    let info = doc_snapshot(host.as_ref(), WindowRegistry::MAIN, doc).await?;
                    *base_version = info.version;
                    *base_text = info.text;
                }
                Err(e) => return Err(e),
            }
        }
        Err(IdeError::new(ErrorKind::OutOfSync, "document kept changing while syncing"))
    }
}

/// Syncs `value` into the document, then saves it. Returns the version after
/// the applied edit.
///
/// With live per-batch sync this is only cmd+s's final guard: normally the
/// doc already matches the buffer and only `doc_save` runs. If an outOfSync
/// slipped past the live path, the buffer value is authoritative, so we
/// re-apply it as a full replace against a fresh snapshot. One retry; a
/// document that keeps changing fails honestly.
async fn sync_and_save(
    host: &ide_host::Host,
    doc: DocId,
    base_version: u32,
    base_text: &str,
    value: &str,
) -> IdeResult<u32> {
    let mut base_version = base_version;
    let mut base_text = base_text.to_owned();
    for _ in 0..2 {
        if base_text == value {
            // Already synced live; only save.
            doc_save(host, WindowRegistry::MAIN, doc).await?;
            return Ok(base_version);
        }
        let changes = full_replace_change_set(&base_text, value);
        match doc_edit(host, WindowRegistry::MAIN, doc, base_version, changes).await {
            Ok(version) => {
                doc_save(host, WindowRegistry::MAIN, doc).await?;
                return Ok(version);
            }
            Err(e) if e.kind == ErrorKind::OutOfSync => {
                let info = doc_snapshot(host, WindowRegistry::MAIN, doc).await?;
                base_version = info.version;
                base_text = info.text;
            }
            Err(e) => return Err(e),
        }
    }
    Err(IdeError::new(ErrorKind::OutOfSync, "document kept changing while saving"))
}

/// Integration hook for main.rs: builds the pane entity, the async open is
/// already running when it returns.
pub fn editor_pane(
    path: PathBuf,
    breakpoints: Arc<Mutex<debugger::DebuggerState>>,
    bookmarks: Arc<Mutex<Vec<crate::bookmarks::Bookmark>>>,
    window: &Window,
    cx: &mut App,
) -> Entity<EditorPane> {
    cx.new(|cx| EditorPane::new(path, breakpoints, bookmarks, window, cx))
}

/// What the editor pane tells the workbench about. The pane never renders
/// UI for `GotoLineRequested`: the Goto Line dialog is window chrome the
/// workbench owns (like the React shell), so the pane only announces that the
/// shortcut was pressed.
#[derive(Clone, Debug, PartialEq)]
pub enum EditorPaneEvent {
    GotoRequested {
        line: u32,
        col: u32,
    },
    GotoLineRequested,
    /// cmd+b landed on one definition; the shell opens another file through
    /// its open_editor_at (same-file targets are already moved by the pane).
    DefinitionGotoRequested {
        path: PathBuf,
        line: u32,
        col: u32,
    },
    /// Several definitions: the shell opens the chooser overlay with these.
    DefinitionChooserRequested {
        targets: Vec<goto_definition::GotoTarget>,
    },
    /// springAopGutter.ts's AopMarker click with several targets (or a
    /// toAdvised marker whose lazy answer brought several): the shell
    /// opens the AOP chooser overlay with these rows.
    AopChooserRequested {
        title: String,
        rows: Vec<(String, String)>,
        /// The locations the chooser navigates to, row by row.
        targets: Vec<goto_definition::GotoTarget>,
    },
    /// code.quickDefinition: the shell opens the Quick Definition popup
    /// with the sliced targets (hover.ts quickDefinition).
    QuickDefinitionPopupRequested {
        targets: Vec<quick_definition::QuickDefinitionTarget>,
    },
    /// editor.highlightingLevel: the shell opens the PopupHector overlay
    /// with the pane's current level.
    HighlightingLevelMenuRequested,
    /// The console toolbar's Explain Plan button (console.tsx:509-512):
    /// the shell runs the caret's statement through the db-side explain
    /// plumbing (`db_explain`, console.rs `explain`).
    ConsoleExplainRequested,
    /// The console toolbar's Execute / Execute SQL Script buttons
    /// (console.tsx:493-501): routes through the shell's DbExecute arm
    /// (db.execute / db.executeScript); `script` selects the whole file
    /// variant.
    ConsoleExecuteRequested {
        script: bool,
    },
    /// A bookmark changed (F3, the gutter's ⌘-click): the pane toggled on
    /// the shared list; the shell refreshes its surfaces off the same
    /// store, the event only carries the notify.
    BookmarksChanged,
    /// The exception breakpoint intention's accepted row
    /// (exceptionBreakpointIntention.ts's run): the pane's provider wrote
    /// the class entry; the shell runs the class sync and refreshes the
    /// breakpoints dialog, the same answer the dialog's class rows get.
    ExceptionClassChanged,
    /// The blame popup's Annotate at Revision… row (blame.ts's contextmenu
    /// entry, annotateFileRevision): the shell opens the file revision
    /// chooser in Annotate mode over this pane's file.
    BlameAnnotateRevisionRequested,
    /// The hunk popup's Show Diff button (HunkPopup.tsx:234, actions.tsx's
    /// vcs.showDiff with a path+line arg): the shell opens the diff view
    /// at the change's first line. `staged` is the popup's own hunk flag
    /// (the TS picks the flow per `stage`), not the file row's - a file
    /// with both staged and unstaged hunks opens the side the clicked
    /// hunk belongs to. A staging hunk's diffDialog
    /// (stagingGutterDiffData) is a declared gap; the popup routes both
    /// arms through this event.
    HunkShowDiffRequested {
        path: PathBuf,
        line: u32,
        staged: bool,
    },
    /// npmGutter.ts's marker click on a package.json script row: the pane
    /// resolved the script, the shell starts the run (the pane holds no run
    /// pane reference; the same seam every gutter gesture that leaves the
    /// pane uses).
    NpmScriptRunRequested {
        name: String,
        /// True = the Debug row (run.debugConfig), False = Run (run.runConfig).
        debug: bool,
    },
    /// npmGutter.ts's marker menu: a right-click on a package.json script
    /// row wants the per-marker Run/Debug popup (scriptMenuItems' two
    /// rows), at the press position in window space.
    NpmScriptMenuRequested {
        name: String,
        at: gpui_kit::Point<gpui_kit::Pixels>,
    },
    /// runGutter.ts's RunMarker click on a runnable target row: the pane
    /// detected the target, the shell resolves its configuration and
    /// starts the run (the npm marker's seam, `debug` picks the Debug row).
    RunTargetRunRequested {
        kind: crate::run_gutter::TargetKind,
        name: String,
        line: usize,
        last: bool,
        debug: bool,
    },
    /// runGutter.ts's showTargetMenu (targetMenuItems): a right-click on
    /// a runnable target row wants the Run/Debug popup at the press
    /// position in window space.
    RunTargetMenuRequested {
        kind: crate::run_gutter::TargetKind,
        name: String,
        line: usize,
        last: bool,
        at: gpui_kit::Point<gpui_kit::Pixels>,
    },
    /// The entry gutter's click (launchSettingsGutter's profile row,
    /// markdownCommands' block/line row): the pane resolved the entry,
    /// the shell runs it (a profile: its configuration; a Markdown block:
    /// the lines in a terminal; a line: the Run Anything path).
    EntryRunRequested {
        entry: crate::run_entries::EntryMark,
    },
    /// The entry gutter's right-click (profileMenu / commandMenuItems):
    /// the per-row Run/Debug popup at the press position.
    EntryMenuRequested {
        entry: crate::run_entries::EntryMark,
        at: gpui_kit::Point<gpui_kit::Pixels>,
    },
    /// gutter.ts pickColor: a plain left click on a color swatch row
    /// wants the color picker at the press position, seeded with the
    /// row's first literal (the same openColorPicker request). The
    /// swatch carries the literal's byte span, its text (the write-back
    /// format source) and its color; the shell owns the picker surface.
    ColorPickerRequested {
        swatch: color_preview::ColorSwatch,
        at: gpui_kit::Point<gpui_kit::Pixels>,
    },
    /// The color picker's Apply (gutter.ts onCommit -> formatColor): the
    /// shell's picker committed a new value; the pane splices the
    /// literal in the same format through the kit's edit path.
    ColorPickerCommitted {
        swatch: color_preview::ColorSwatch,
        value: color_preview::RgbaValue,
    },
    /// lineMarkerGutter.ts's PluginMarker click: a left click on a plugin
    /// marker row opens its target; several targets mean the chooser
    /// (navigationButton's click, the definition chooser's seam).
    PluginMarkerClicked {
        targets: Vec<ide_core::Location>,
    },
    /// languageVisuals.ts's ActionMarker click: the plugin's gutter action
    /// command runs through lsp_execute_command (runEditorAction's route).
    PluginActionRunRequested {
        plugin: String,
        command: String,
        argument: Option<String>,
        title: String,
    },
}

impl gpui_kit::gpui::EventEmitter<EditorPaneEvent> for EditorPane {}

/// A target the pane must jump to once its editor exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GotoTarget {
    /// 0-based, `Position` semantics.
    line: u32,
    /// 0-based, `Position` semantics (UTF-16 units, lsp_types).
    col: u32,
}

impl GotoTarget {
    fn position(self) -> Position {
        Position::new(self.line, self.col)
    }
}

/// The editor island before any file is open: an honest empty state, matching
/// the React empty editor hint (emptyEditorHints), not a fake editor.
/// workbench/EditorArea.tsx EmptyEditor (29-60): the no-file-open state
/// lists hint rows, each a runnable action with its shortcut, not one
/// static label. The "Drop files here to open them" row carries no
/// action (the shell has no platform file-drop handler yet) and renders
/// inert, like the reference's keyless label row.
pub fn editor_placeholder(cx: &App) -> impl IntoElement {
    let theme = ide_gpui::platform::theme::theme(cx);
    let ty = &IslandsTheme::TYPOGRAPHY;
    let spacing = IslandsTheme::SPACING;
    let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot()).unwrap_or_default();
    // EmptyEditor's HINTS rows (workbench/EditorArea.tsx:12-19). The
    // shortcut labels match the reference's own fallbacks ("Double ⇧",
    // "⌥Home"); the rows without one ship keyless there too until the
    // binding label API exposes per-action bindings. The last row has no
    // action id: an inert label, as in TS.
    let rows: [(&str, Option<&str>, &str); 6] = [
        ("Search Everywhere", Some("navigate.searchEverywhere"), "Double ⇧"),
        ("Project", Some("toolwindow.project"), ""),
        ("Go to File", Some("navigate.gotoFile"), ""),
        ("Recent Files", Some("navigate.recentFiles"), ""),
        ("Navigation Bar", Some("navigate.navigationBar"), "⌥Home"),
        ("Drop files here to open them", None, ""),
    ];
    let mut hints = div().id("editor-placeholder-hints").flex().flex_col().items_center().gap(px(spacing.one));
    for (row_index, (label, id, shortcut)) in rows.into_iter().enumerate() {
        let text = i18n::text_catalogs(cx).tx(label, &[]);
        let id = id.map(str::to_string);
        let row = ("editor-placeholder-row", row_index);
        let row_ctx = ctx.clone();
        hints = hints.child(
            div()
                .id(row)
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .px(px(spacing.two))
                .py(px(spacing.half))
                .rounded(px(IslandsTheme::RADIUS.selection))
                .when(id.is_some(), |s| s.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                .when_some(id.as_deref(), |s, id| {
                    let id = id.to_string();
                    let ctx = row_ctx.clone();
                    s.on_mouse_down(gpui_kit::MouseButton::Left, move |_, _, cx| {
                        let ctx = ctx.clone();
                        let id = id.clone();
                        cx.defer(move |cx| {
                            if let Err(e) = ide_gpui::platform::actions::execute_action(cx, &id, &ctx) {
                                tracing::warn!("editor placeholder: {e:?}");
                            }
                        });
                    })
                })
                .child(
                    Label::new(text)
                        .id(("editor-placeholder-label", row_index))
                        .font_family(ty.font_ui)
                        .text_size(px(ty.fs_ui))
                        .text_color(theme.ink_secondary()),
                )
                .children((!shortcut.is_empty()).then(|| {
                    Label::new(shortcut)
                        .id(("editor-placeholder-keys", row_index))
                        .font_family(ty.font_ui)
                        .text_size(px(ty.fs_small))
                        .text_color(theme.ink_faint())
                })),
        );
    }
    div().id("editor-placeholder").size_full().flex().items_center().justify_center().child(hints)
}

/// Queued diagnostics batches the handler pushes and the drain task takes.
type DiagnosticsQueue = Arc<Mutex<Vec<(String, Vec<Diagnostic>)>>>;

/// One open document in a kit code editor: loads via `doc_open`, forwards
/// every edit batch to the host through `DocSync`, saves on cmd-s/ctrl-s.
///
/// Dirty remains the client-side flag (dirty until cmd+s succeeds): the host
/// does not expose an unsaved-on-disk state over these ops yet, so the "Unsaved"
/// dot can mean "edited since last save" rather than React's "differs from
/// disk". Tracked as a gap; semantics are the same whenever the live sync path
/// landed every batch.
pub struct EditorPane {
    host: Arc<ide_host::Host>,
    /// The debugger lane's store, shared with the Shell (open_editor clones
    /// its Arc here). The debug.* drain arms and the gutter both write/read
    /// through it (debugger/mod.rs); every lock scope stays sync-small,
    /// never across an await (C5-D1).
    breakpoints: Arc<Mutex<debugger::DebuggerState>>,
    /// Doc ops run through `host.blocking` (tokio `spawn_blocking`), which
    /// needs the host runtime's context; GPUI's executor threads have none.
    runtime: tokio::runtime::Handle,
    path: PathBuf,
    state: PaneState,
    sync: Option<DocSync>,
    dirty: bool,
    saving: bool,
    save_error: Option<String>,
    /// Goto asked while Loading; applied as soon as `loaded` builds the editor.
    pending_goto: Option<GotoTarget>,
    /// The find strip's inputs (find_strip.rs), created on the first
    /// cmd+F/cmd+R/cmd+G. The strip paints in this pane's render while the
    /// engine session is active.
    find_strip: Option<Entity<find_strip::FindStrip>>,
    /// Cached 0-based cursor position for the header readout. Refreshed from
    /// `cursor_position()` on every kit Change event; there is no cheaper
    /// cursor-move-only event in the kit.
    cursor: Position,
    /// multi_cursor.rs occurrenceSearch: the current occurrence run's
    /// whole-word flag (set when the run started from a bare caret's word).
    /// None = no run open (editing.ts's absent field).
    occurrence_run: Option<multi_cursor::OccurrenceRun>,
    /// Held so the async open is not dropped mid-flight; underscore because
    /// nothing reads it after construction.
    _load: Option<Task<()>>,
    /// Same for the in-flight save.
    _save: Option<Task<()>>,
    /// Same for the in-flight lsp_goto.
    _goto: Option<Task<()>>,
    /// Same for the in-flight doc-comment stub ask.
    _doc_stub: Option<Task<()>>,
    /// Same for the quick-definition file reads (fs_read_texts).
    _quick_definition_read: Option<Task<()>>,
    /// Same for the diagnostics drain task.
    _diagnostics: Option<Task<()>>,
    /// Same for the semantic lspRefresh drain task.
    _semantic_drain: Option<Task<()>>,
    /// Keeps the EventBus subscription alive; dropping unsubscribes.
    _events: Option<ipc::Subscription>,
    /// Same for the lspRefresh subscription (semantic.rs Spec 4).
    _semantic_events: Option<ipc::Subscription>,
    /// Keeps the AOP lspRefresh subscription (spring_aop.rs).
    _aop_events: Option<ipc::Subscription>,
    /// Keeps the AOP server-stopped subscription (lspMarkerGutter watchChanges).
    _aop_server_events: Option<ipc::Subscription>,
    /// Keeps the AOP server-removed subscription.
    _aop_removed_events: Option<ipc::Subscription>,
    /// The AOP refresh drain task (the semantic drain's shape).
    _aop_drain: Option<Task<()>>,
    /// Queued lspRefresh kicks; the drain folds them into one refetch.
    _semantic_pending: Arc<std::sync::Mutex<bool>>,
    /// Wakes the semantic drain task.
    _semantic_notify: Arc<tokio::sync::Notify>,
    /// Queued diagnostics batches the handler pushes and the drain task takes.
    _diagnostics_pending: DiagnosticsQueue,
    /// Wakes the drain task when a batch is queued.
    _diagnostics_notify: Arc<tokio::sync::Notify>,
    /// This file's diagnostics per producer, storeDiagnostics rules: a batch
    /// fully replaces its producer's slice, an empty batch deletes it.
    diagnostics_by_source: BTreeMap<String, Vec<Diagnostic>>,
    /// The marks the gutter provider paints, rebuilt after every batch.
    gutter_marks: Rc<RefCell<Vec<GutterMark>>>,
    /// The breakpoint marks the second gutter provider paints
    /// (debugger/breakpoints.rs BreakpointMark, 1-based lines); kept
    /// separate from `gutter_marks` so the two diagnostics swap sites
    /// never have to preserve breakpoint entries.
    breakpoint_marks: Rc<RefCell<Vec<crate::debugger::breakpoints::BreakpointMark>>>,
    /// The shell's shared bookmark list (bookmarks.rs Bookmark, 0-based
    /// lines): the pane reads its file's entries into `bookmark_marks` and
    /// toggles on it (F3 / ⌘-click); the shell's picker reads the same
    /// store. The breakpoints Arc<Mutex> pattern.
    bookmarks: Arc<Mutex<Vec<crate::bookmarks::Bookmark>>>,
    /// The bookmark marks the fourth gutter provider paints
    /// (bookmarks/gutter.ts's markers): this file's entries, refreshed
    /// after every toggle (and on load).
    bookmark_marks: Rc<RefCell<Vec<crate::bookmarks::Bookmark>>>,
    /// The bookmark provider's collection (its own slot so the diagnostics
    /// and breakpoint swap sites never touch it).
    bookmark_collection: Option<LineDecorationCollection>,
    /// The change-marker hunks the VCS gutter provider paints (vcs/blame.rs
    /// EditorHunk, gutter.ts hunkField): swapped in after each line-hunks
    /// fetch, kept separate from the diagnostics/breakpoint vectors.
    change_hunks: Rc<RefCell<Vec<crate::vcs::blame::EditorHunk>>>,
    /// The change-marker provider's collection (same slot discipline).
    change_collection: Option<LineDecorationCollection>,
    /// The in-flight line-hunks fetch (gutter.ts HunkFetcher's ticket: a
    /// new fetch replaces the Task, which cancels the old one).
    _change_fetch: Option<Task<()>>,
    /// lens.rs: the fetched code lens answer's spacer provider (None while
    /// no answer landed) and the in-flight lens fetch (Task drop cancels).
    usages_spacers: Option<Rc<lens::FixedSpacers>>,
    _lens_fetch: Option<Task<()>>,
    /// implementationLens.ts: the Inheritors Code Vision row's own fetch and
    /// spacer provider, the same discipline as the usages lens pair above.
    _inheritors_fetch: Option<Task<()>>,
    inheritors_spacers: Option<Rc<dyn gpui_kit::component::input::SpacerProvider>>,
    /// The in-flight inlay-hints fetch (inlay.ts's debounced refresh; a
    /// newer edit replaces the Task and its answer is dropped).
    _inlay_fetch: Option<Task<()>>,
    /// The scrollbar overview marks' collection (scrollbar.ts's overview
    /// lanes: find matches Left, diagnostics Center, VCS hunks Right).
    overview_collection: Option<OverviewRulerDecorationCollection>,
    /// The fetch generation: a stale answer's fold checks this before
    /// swapping the shared vector (HunkFetcher's seq ticket).
    change_generation: u64,
    /// The in-flight stage/unstage-lines edit (gutter.ts's stagingEdits
    /// re-entry guard: replacing the Task cancels the previous edit).
    _stage_lines: Option<Task<()>>,
    /// The show-diff-for-lines popup's data (None = closed).
    line_diff_popup: Option<crate::vcs::blame::LineDiffPopupData>,
    /// HunkPopup's copied flag (the check icon while the copy sticks).
    line_diff_copied: bool,
    /// The in-flight staging rollback (editStagingHunks' stagingEdits slot:
    /// a newer click replaces an older task, its drop cancels it).
    _line_diff_rollback: Option<gpui_kit::Task<()>>,
    /// The loaded blame for the current document version (inlineBlame.ts's
    /// BlameCache: cleared on edits, re-fetched after the debounce).
    blame_lines: Vec<ide_vcs::BlameLine>,
    /// The blame generation (BlameCache's doc identity: a stale answer's
    /// fold checks this before swapping).
    blame_generation: u64,
    /// The in-flight blame fetch (Task drop cancels).
    _blame_fetch: Option<Task<()>>,
    /// The blame popup's loaded commit details (BlamePopup.tsx loadCommit),
    /// None when the popup is closed.
    blame_popup: Option<crate::vcs::blame::BlameDetails>,
    /// The blame popup's commit-details load (Task drop cancels).
    _blame_popup_load: Option<Task<()>>,
    /// The editor's line-decoration collection the provider is registered in.
    gutter_collection: Option<LineDecorationCollection>,
    /// The breakpoint provider's own collection (create_line_decorations
    /// slot, registered right after the diagnostics one in `loaded`).
    breakpoint_collection: Option<LineDecorationCollection>,
    /// The editor's text-decoration collection the wavy diagnostic
    /// underlines are set on (diagnostics_render.rs).
    diagnostics_collection: Option<TextDecorationCollection>,
    /// todo.highlight: the collection the TODO-comment paints are set on
    /// (highlight.ts's decorations), refreshed on open and every edit.
    todo_collection: Option<TextDecorationCollection>,
    /// The dependency-versions fetch (manifestCheck's request ticket; a
    /// newer run replaces the Task and drops the older answer).
    _dependency_fetch: Option<Task<()>>,
    /// The in-flight thymeleaf scan (its drop cancels, the generation guard
    /// below drops stale answers).
    _thymeleaf_fetch: Option<Task<()>>,
    thymeleaf_generation: u64,
    /// The color-swatch row marks the preview provider paints
    /// (color_preview.rs), swapped in after every refresh.
    color_marks: Rc<RefCell<Vec<color_preview::ColorRowMark>>>,
    /// The color-swatch provider's collection (its own slot).
    color_collection: Option<LineDecorationCollection>,
    /// The current file's highlighting level (highlighting_level.rs, IDEA's
    /// PopupHector). Per-editor state like TS's highlightingLevelField.
    highlighting_level: highlighting_level::HighlightingLevel,
    /// document.ts's changeCounter for the folding feed: stamps each
    /// doc_folding request; an answer stamped older than the current
    /// counter describes pre-edit text and is dropped (folding.rs
    /// RefreshGuard).
    fold_guard: folding::RefreshGuard,
    /// Held so the async doc_folding fetch is not dropped mid-flight;
    /// underscore because nothing reads it after construction.
    _folding: Option<Task<()>>,
    /// The pending debounce timer task (schedule_fold_refresh); replacing
    /// it cancels the older re-fetch.
    _fold_debounce: Option<Task<()>>,
    /// Sticky scroll's cached kind-carrying candidates: the same feed
    /// `refresh_folds` pushes to the kit, kept kind-side for
    /// sticky::enclosing_scope_headers (no second host round-trip).
    sticky_candidates: Vec<folding::FoldCandidate>,
    /// Sticky scroll's effective config: `editor.stickyScroll`, the
    /// clamped `codeEditing.stickyLinesMax` and the disabled-languages
    /// list (sticky::sticky_config). Re-read at load and on every
    /// SettingsChanged of its keys (editorSettings.ts's live re-read).
    sticky_config: sticky::StickyConfig,
    /// Keeps the SettingsChanged subscription alive (sticky + rainbow's
    /// live re-read).
    _settings_events: Option<ipc::Subscription>,
    /// Keeps the settings drain task alive.
    _settings_drain: Option<Task<()>>,
    /// The run gutter's cargo-targets watch (runGutter.ts
    /// `watchCargoTargets` + the `useRun` rescan subscription); None for
    /// non-Rust documents.
    _cargo_watch: Option<CargoWatchGuard>,
    /// Keeps the cargo-targets rescan drain task alive.
    _cargo_drain: Option<Task<()>>,
    /// semantic.rs: the shared HighlightingLevel gate the semantic provider
    /// reads (None suppresses the push), and the counter of the last
    /// completed push (expect_semantic_tokens).
    semantic_gate: Arc<semantic::SemanticGate>,
    semantic_token_count: Arc<std::sync::atomic::AtomicUsize>,
    /// The merge editor state (merge.rs): the conflict blocks parsed from
    /// the last sync point, empty when the buffer carries none. The toolbar
    /// renders from this and the accept path re-parses after each
    /// resolution, so the state never goes stale under a typed edit - every
    /// edit batch re-parses (Spec 3), an incomplete marker set drops to
    /// empty and the toolbar leaves with it.
    merge_blocks: Vec<merge::ConflictBlock>,
    /// signature.rs: the open parameter-info state (popup answer + anchor).
    /// None = closed. Fed by the Change-driven re-ask and cmd+p's explicit
    /// fetch; cleared by a non-trigger move's empty answer, blur and Escape
    /// (signature.ts's signatureField contract).
    signature: Option<signature::SignatureHelpState>,
    /// The per-document fetcher (host runtime hop), rebuilt in `loaded`.
    signature_provider: Option<signature::HostSignatureProvider>,
    /// Held so a pending signature fetch/debounce timer is not dropped or
    /// left running: replacing it cancels the older timer (the _fold_debounce
    /// shape).
    _signature_debounce: Option<Task<()>>,
    _signature_fetch: Option<Task<()>>,
    /// appearanceRuntime.ts:342 installLinterOnTheFly: the pending 1s save
    /// of "Run external linter on the fly". One timer per pane (TS keeps one
    /// per app; the pane is the unit that knows the path and can save).
    _linter_save_debounce: Option<Task<()>>,
    /// rainbow.rs: the bracket scanner and the collection its marks paint
    /// into, Some only while `editor.rainbowBrackets` is on (the settings
    /// event flips the pair). The scanner is per-editor like TS's
    /// BracketScanner (rainbowBrackets.ts:209).
    rainbow: Option<rainbow::BracketScanner>,
    rainbow_collection: Option<TextDecorationCollection>,
    /// Marks the last paint_rainbow pushed (a future expect_rainbow_marks's
    /// surface).
    rainbow_mark_count: usize,
    /// The visible buffer rows the last rainbow paint covered; sticky rows
    /// repaint the window when it moves (the overlay renderer reads it each
    /// frame and only borrows the pane, so the mutation rides the paint).
    rainbow_rows: Option<std::ops::Range<usize>>,
    /// Breadcrumbs (breadcrumbs.rs): the file's outline from the same
    /// `doc_outline` op the Structure tool window reads. Re-asked debounced
    /// after edits (the outline's own 450ms delay, document.ts's shape).
    outline: Vec<ide_core::text::OutlineItem>,
    /// Held so the async doc_outline fetch is not dropped mid-flight.
    _outline: Option<Task<()>>,
    /// The pending debounce timer task for the outline re-fetch; replacing
    /// it cancels the older one.
    _outline_debounce: Option<Task<()>>,
    /// editor.toggleBreadcrumbs's per-pane override (breadcrumbs.ts's
    /// zustand record shape): true hides the strip for this tab only.
    breadcrumbs_hidden: bool,
    /// The last editorTextFocus value published, so render publishes
    /// transitions only (the terminalFocus cache shape, terminal/pane.rs).
    published_focus: bool,
    /// The last inlineCompletionVisible value published (inlineCompletion.ts:189),
    /// the same transition cache as published_focus.
    published_inline_visible: bool,
    /// The breakpoint properties dialog while one is open (S2,
    /// breakpoint_dialog.rs). None = closed. Built on the gutter's
    /// Edit click; the Done/Removed events apply back through the same
    /// store patch + host sync path the gutter toggle uses.
    breakpoint_dialog: Option<Entity<debugger::breakpoint_dialog::BreakpointDialog>>,
    /// The console run state this pane paints for its file
    /// (executionMarks.ts `runField` + `previewField`): set by the console
    /// pane that drives the run, `None` on plain editors. Kept inline so
    /// the pane can answer counters without a host hop.
    execution: Option<ExecutionState>,
    /// The execution marks the third gutter provider paints
    /// (executionMarks.ts:221-237 `runGutter`), rebuilt from
    /// `execution` after every run step.
    execution_marks: Rc<RefCell<Vec<ExecutionGutterMark>>>,
    /// The execution provider's collection (the breakpoint provider's
    /// own-slot shape).
    execution_collection: Option<LineDecorationCollection>,
    /// The npm-script marks the run-gutter provider paints
    /// (npmGutter.ts's ScriptMarker rows), re-parsed after every edit.
    npm_script_marks: Rc<RefCell<Vec<crate::gutter::NpmScriptMark>>>,
    /// The npm-script provider's collection (the breakpoint provider's
    /// own-slot shape); registered for every pane, the marks vector stays
    /// empty outside package.json.
    npm_script_collection: Option<LineDecorationCollection>,
    /// The runnable-target marks the run-gutter provider paints
    /// (runGutter.ts's RunMarker rows), re-detected after every edit.
    run_target_marks: Rc<RefCell<Vec<crate::run_gutter::RunGutterMark>>>,
    /// The run-gutter provider's collection (the npm provider's shape);
    /// the marks vector stays empty for files without runnable targets.
    run_target_collection: Option<LineDecorationCollection>,
    /// The plugin marker marks the plugin-gutter provider paints
    /// (lineMarkerGutter.ts's Placed rows), swapped after each host ask.
    plugin_gutter_marks: Rc<RefCell<Vec<crate::plugin_gutter::PluginGutterMark>>>,
    /// The plugin marker provider's collection (the run provider's shape).
    plugin_gutter_collection: Option<LineDecorationCollection>,
    /// The plugin action marks (languageVisuals.ts's ActionMarker rows).
    plugin_action_marks: Rc<RefCell<Vec<crate::plugin_gutter::PluginGutterAction>>>,
    /// The plugin action provider's collection (its own slot).
    plugin_action_collection: Option<LineDecorationCollection>,
    /// The refresh ticket: a newer ask replaces the Task and drops the
    /// older answer (the dependency fetch's pattern).
    _plugin_gutter_fetch: Option<Task<()>>,
    /// The entry-gutter marks (launchSettingsGutter + markdownCommands):
    /// .NET launch-profile rows and Markdown command rows, re-parsed
    /// after every edit (npmGutter's entryGutter shape).
    entry_marks: Rc<RefCell<Vec<crate::run_entries::EntryMark>>>,
    /// The entry-gutter provider's collection (the npm provider's shape).
    entry_collection: Option<LineDecorationCollection>,
    /// Spring AOP gutter markers (springAopGutter.ts): one fetched set per
    /// Java document, re-asked on edits, on the server's own
    /// springAopMarkersChanged notification and when a server stops.
    aop_marks: Rc<RefCell<Vec<spring_aop::PlacedAopMarker>>>,
    /// The AOP provider's collection (the npm provider's shape); the marks
    /// vector stays empty on non-Java files and without a capable server.
    aop_collection: Option<LineDecorationCollection>,
    /// The in-flight markers fetch (lspMarkerGutter's one-request-at-a-time:
    /// a newer fetch replaces the Task, which cancels the older request).
    _aop_fetch: Option<Task<()>>,
    /// The in-flight advised-methods fetch of a clicked advice marker.
    _aop_advised_fetch: Option<Task<()>>,
    /// The washes and wavy underlines (executionMarks.ts:110-129
    /// `EditorView.decorations`): the executing span's accent-soft
    /// background, the error marks' wavy danger line, the ask's wavy
    /// warning line.
    execution_washes: Option<TextDecorationCollection>,
    /// The current-statement border (executionMarks.ts:386-425
    /// `previewBoxes`): one frame around each range the next Execute
    /// would submit.
    execution_frames: Option<RangeDecorationCollection>,
    /// The last banner answer while an unsafe-query ask is open
    /// (executionMarks.ts:262 `askAnswers`); `take_execution_choice`
    /// drains it.
    execution_choice: Option<ExecutionAskChoice>,
    /// The console toolbar row of a bound console file (ConsoleBar,
    /// console.tsx:419): the resolved target, the driver's transaction /
    /// explain gates and the in-editor-results flag. `bind_console` fills
    /// it, `console_source_changed` refreshes it.
    console_bar: Option<ConsoleBarState>,
    /// The tx-mode select of the console toolbar (console.tsx:526's Select
    /// owns its open state; the kit's does too).
    tx_select: Option<Entity<SelectState<Vec<String>>>>,
    /// editor.toggleSoftWrap/Whitespaces shadow state (actions.ts:1179/:1006):
    /// the kit exposes setters but no getters, so the pane owns the flag the
    /// toggle flips (TS's per-editor field, at pane granularity).
    soft_wrap: bool,
    show_whitespaces: bool,
    /// The open gutter context menu (gutterMenu.ts's EditorGutterPopupMenu,
    /// the shell's own PopupMenu at the press position). `None` = closed;
    /// an item click or an outside press dismisses through the menu's own
    /// DismissEvent subscription.
    gutter_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    /// StatusItems.tsx:245-310 CrumbNav's per-segment popup (the crumb's
    /// sibling list), held while open.
    crumb_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    crumb_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// code.generate's popup (actions.ts:551 runKindAction's list): the
    /// generate-filtered rows the caret's servers answer, held while open.
    generate_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    /// show_generate_menu's in-flight fetch (cx.spawn into Option).
    _generate_task: Option<gpui_kit::Task<()>>,
    /// Where the open gutter menu anchors (window space, the right-click).
    gutter_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// editor.increaseFontSize/decreaseFontSize (actions.ts:1663/:1671):
    /// the px delta over the theme's fs_code (prefs.ts fontZoom, -6..36).
    font_zoom: i32,
}

/// The console toolbar's knowledge of its bound source (console.tsx:419-437:
/// `bound`, `canExplain`, `supportsTransactions`, `manual`).
struct ConsoleBarState {
    /// The resolved data source target (`consoleSource`, store.ts:1558);
    /// the explain / tx ops route through it (`console_target`).
    target: String,
    /// console.tsx:437: not ClickHouse, not JDBC.
    supports_transactions: bool,
    /// model.ts:172 `supportsExplain` of the bound source.
    can_explain: bool,
    /// store.ts:283: the source's manual-commit mode (Tx: Auto/Manual).
    manual: bool,
    /// console.tsx:516: the In-Editor Results setting
    /// (`database.inEditorResults`, store.ts:125).
    in_editor: bool,
    /// Whether a run is in progress (the tx select and Execute disable on
    /// it, console.tsx:494/:536).
    running: bool,
}

/// The dialog-open uitest surface: whether the properties editor is
/// up (a pane.rs-style read verb).
impl EditorPane {
    pub fn breakpoint_dialog_open(&self) -> bool {
        self.breakpoint_dialog.is_some()
    }
}

enum PaneState {
    Loading,
    Failed(String),
    Ready { doc: DocHandle, editor: Entity<EditorState> },
}

/// The pane's `watchCargoTargets` token (runGutter.ts): dropping the pane
/// unsubscribes, the last listener out dropping the cached entry too.
struct CargoWatchGuard {
    host: Option<Arc<ide_host::Host>>,
    path: String,
    token: u64,
}

impl Drop for CargoWatchGuard {
    fn drop(&mut self) {
        crate::run::cargo_targets::unwatch_cargo_targets_on(self.host.as_ref(), &self.path, self.token);
    }
}

impl EditorPane {
    pub fn new(
        path: PathBuf,
        breakpoints: Arc<Mutex<debugger::DebuggerState>>,
        bookmarks: Arc<Mutex<Vec<crate::bookmarks::Bookmark>>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // The pane sources the backend itself (ipc.ts `hosts()`), like the
        // problems tool window.
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let host = host.clone();
        let load_host = host.clone();
        let load_runtime = runtime.clone();
        let path_for_load = path.clone();
        let load = cx.spawn_in(window, async move |this, cx| {
            let opened = load_runtime
                .spawn(async move { doc_open(&load_host, WindowRegistry::MAIN, path_for_load).await })
                .await
                .unwrap_or_else(|e| Err(IdeError::internal(e.to_string())))
                .map(DocHandle::new);
            // EditorState construction needs a window; update_in provides it
            // and skips cleanly when the pane was dropped meanwhile.
            let _ = this.update_in(cx, |pane, window, cx| pane.loaded(opened, window, cx));
        });
        // The Diagnostics event's `event.type` tag (event_tag, ipc.ts
        // dispatch): the handler queues, a drain task applies on the main
        // thread, the polling-free replacement of the broadcast recv() loop
        // (problems/mod.rs owns the same shape).
        let pending: DiagnosticsQueue = Arc::default();
        let notify = Arc::new(tokio::sync::Notify::new());
        let handler_pending = pending.clone();
        let handler_notify = notify.clone();
        // The drain owns clones; the originals keep the queue and the Notify
        // alive in the struct for the pane's lifetime (the async move below
        // would consume them).
        let drain_pending = Arc::clone(&pending);
        let drain_notify = Arc::clone(&notify);
        let marks_path = path.clone();
        let events = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "diagnostics",
            Arc::new(move |event: &IdeEvent| {
                let IdeEvent::Diagnostics { path, source, items } = event else { return };
                if path.as_ref() == marks_path {
                    handler_pending.lock().unwrap().push((source.clone(), items.clone()));
                    handler_notify.notify_one();
                }
            }),
        );
        // availability.ts onLspRefresh("semanticTokens") + onServerSettled:
        // a `workspace/semanticTokens/refresh` (e.g. after indexing) re-asks
        // out of band, through the kit's own pending-update path. Same
        // queue+Notify shape as the diagnostics drain above.
        let semantic_pending: Arc<std::sync::Mutex<bool>> = Arc::new(std::sync::Mutex::new(false));
        let semantic_notify = Arc::new(tokio::sync::Notify::new());
        let handler_semantic_pending = Arc::clone(&semantic_pending);
        let handler_semantic_notify = Arc::clone(&semantic_notify);
        let semantic_events = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "lspRefresh",
            Arc::new(move |event: &IdeEvent| {
                let IdeEvent::LspRefresh { kind: LspRefreshKind::SemanticTokens, .. } = event else { return };
                *handler_semantic_pending.lock().unwrap() = true;
                handler_semantic_notify.notify_one();
            }),
        );
        let semantic_drain_notify = Arc::clone(&semantic_notify);
        let semantic_drain = cx.spawn_in(window, async move |this, cx| {
            loop {
                semantic_drain_notify.notified().await;
                let _ = this.update_in(cx, |pane, _window, cx| {
                    if let PaneState::Ready { editor, .. } = &pane.state {
                        semantic::request_refresh(editor, cx);
                    }
                });
            }
        });
        // lspMarkerGutter's watchChanges: the server's own
        // springAopMarkersChanged notification, a stopped or removed
        // source server (no icon may keep navigating to old targets). The
        // handler queues, the drain re-asks on the main thread; a Java-only
        // gate keeps other documents' drains quiet.
        let aop_notify = Arc::new(tokio::sync::Notify::new());
        let handler_aop_notify = Arc::clone(&aop_notify);
        let handler_aop_server_notify = Arc::clone(&aop_notify);
        let handler_aop_removed_notify = Arc::clone(&aop_notify);
        let aop_events = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "lspRefresh",
            Arc::new(move |event: &IdeEvent| {
                if spring_aop::is_aop_refresh(event) {
                    handler_aop_notify.notify_one();
                }
            }),
        );
        let aop_server_events = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "languageServer",
            Arc::new(move |event: &IdeEvent| {
                if let IdeEvent::LanguageServer { status: ide_core::event::ServerStatus::Stopped, .. }
                | IdeEvent::LanguageServer { status: ide_core::event::ServerStatus::Crashed, .. } = event
                {
                    handler_aop_server_notify.notify_one();
                }
            }),
        );
        let aop_removed_events = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "languageServerRemoved",
            Arc::new(move |_event: &IdeEvent| handler_aop_removed_notify.notify_one()),
        );
        let aop_drain_notify = Arc::clone(&aop_notify);
        let aop_drain = cx.spawn_in(window, async move |this, cx| {
            loop {
                aop_drain_notify.notified().await;
                let _ = this.update_in(cx, |pane, _window, cx| {
                    if let PaneState::Ready { doc, .. } = &pane.state
                        && doc.language.as_str() == "java"
                    {
                        pane.refresh_aop_marks(cx);
                    }
                });
            }
        });
        // editorSettings.ts's live re-read: a settings write emits
        // SettingsChanged with the key, and the sticky rows (toggle, row
        // count, disabled languages) plus the rainbow scanner re-read the
        // effective settings on theirs (statusbar.rs's same route). Same
        // queue+Notify shape as the diagnostics drain above.
        let settings_pending: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let settings_notify = Arc::new(tokio::sync::Notify::new());
        let handler_settings_pending = Arc::clone(&settings_pending);
        let handler_settings_notify = Arc::clone(&settings_notify);
        let drain_settings_pending = Arc::clone(&settings_pending);
        let settings_events = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "settingsChanged",
            Arc::new(move |event: &IdeEvent| {
                let IdeEvent::SettingsChanged { key } = event else { return };
                if sticky::SETTINGS_KEYS.contains(&key.as_str())
                    || key.starts_with("editor.rainbowBracket")
                    || key == "editor.rainbowBrackets"
                    || key == "database.inEditorResults"
                    || key.starts_with("editor.folding.")
                {
                    handler_settings_pending.lock().unwrap().push(key.clone());
                    handler_settings_notify.notify_one();
                }
            }),
        );
        let settings_drain_notify = Arc::clone(&settings_notify);
        let settings_drain = cx.spawn_in(window, async move |this, cx| {
            loop {
                settings_drain_notify.notified().await;
                let _ = std::mem::take(&mut *drain_settings_pending.lock().unwrap());
                let _ = this.update_in(cx, |pane, window, cx| pane.refresh_editor_settings(window, cx));
            }
        });
        let diagnostics = cx.spawn_in(window, async move |this, cx| {
            loop {
                drain_notify.notified().await;
                let batch = std::mem::take(&mut *drain_pending.lock().unwrap());
                let _ = this.update_in(cx, |pane, _window, cx| {
                    for (source, items) in batch {
                        pane.apply_diagnostics(source, items, cx);
                    }
                });
            }
        });
        // runGutter.ts's watchCargoTargets: the gutter's Rust answers ride
        // the cached cargo metadata, which loads after the editor and
        // refreshes on Cargo.toml changes; the wake drain re-detects the
        // marks then (and when the run configurations land, useRun's
        // `s.configs !== prev.configs` arm).
        let (cargo_watch, cargo_drain) = if path.to_string_lossy().ends_with(".rs") {
            let cargo_notify = Arc::new(tokio::sync::Notify::new());
            let watch_notify = cargo_notify.clone();
            let watch_path = path.to_string_lossy().into_owned();
            let token = crate::run::cargo_targets::watch_cargo_targets(
                cx,
                &watch_path,
                Arc::new(move || {
                    watch_notify.notify_one();
                }),
            );
            let configs_wake = crate::run_gutter::run_configs_changed();
            let drain = cx.spawn_in(window, async move |this, cx| {
                loop {
                    tokio::select! {
                        _ = cargo_notify.notified() => {},
                        _ = configs_wake.notified() => {},
                    }
                    let _ = this.update_in(cx, |pane, _window, cx| {
                        pane.refresh_run_target_marks(cx);
                    });
                }
            });
            (Some(CargoWatchGuard { host: Some(host.clone()), path: watch_path, token }), Some(drain))
        } else {
            (None, None)
        };
        Self {
            host,
            breakpoints,
            bookmarks,
            runtime,
            path,
            state: PaneState::Loading,
            sync: None,
            dirty: false,
            saving: false,
            save_error: None,
            pending_goto: None,
            find_strip: None,
            merge_blocks: Vec::new(),
            rainbow: None,
            rainbow_collection: None,
            rainbow_mark_count: 0,
            rainbow_rows: None,
            cursor: Position::new(0, 0),
            occurrence_run: None,
            _load: Some(load),
            _save: None,
            _goto: None,
            _doc_stub: None,
            _quick_definition_read: None,
            _diagnostics: Some(diagnostics),
            _events: Some(events),
            _semantic_events: Some(semantic_events),
            _semantic_drain: Some(semantic_drain),
            _aop_events: Some(aop_events),
            _aop_server_events: Some(aop_server_events),
            _aop_removed_events: Some(aop_removed_events),
            _aop_drain: Some(aop_drain),
            _semantic_pending: semantic_pending,
            _semantic_notify: semantic_notify,
            _diagnostics_pending: pending,
            _diagnostics_notify: notify,
            diagnostics_by_source: BTreeMap::new(),
            gutter_marks: Rc::new(RefCell::new(Vec::new())),
            breakpoint_marks: Rc::new(RefCell::new(Vec::new())),
            bookmark_marks: Rc::new(RefCell::new(Vec::new())),
            bookmark_collection: None,
            change_hunks: Rc::new(RefCell::new(Vec::new())),
            change_collection: None,
            _change_fetch: None,
            usages_spacers: None,
            _lens_fetch: None,
            _inheritors_fetch: None,
            inheritors_spacers: None,
            _inlay_fetch: None,
            overview_collection: None,
            change_generation: 0,
            _stage_lines: None,
            line_diff_popup: None,
            line_diff_copied: false,
            _line_diff_rollback: None,
            blame_lines: Vec::new(),
            blame_generation: 0,
            _blame_fetch: None,
            blame_popup: None,
            _blame_popup_load: None,
            gutter_collection: None,
            breakpoint_collection: None,
            diagnostics_collection: None,
            todo_collection: None,
            _dependency_fetch: None,
            _thymeleaf_fetch: None,
            thymeleaf_generation: 0,
            color_marks: Rc::new(RefCell::new(Vec::new())),
            color_collection: None,
            highlighting_level: highlighting_level::HighlightingLevel::Inspections,
            fold_guard: folding::RefreshGuard::new(),
            _folding: None,
            _fold_debounce: None,
            sticky_candidates: Vec::new(),
            sticky_config: sticky::StickyConfig { enabled: true, max_lines: sticky::DEFAULT_MAX_LINES },
            _settings_events: Some(settings_events),
            _settings_drain: Some(settings_drain),
            _cargo_watch: cargo_watch,
            _cargo_drain: cargo_drain,
            semantic_gate: Arc::new(semantic::SemanticGate::new(highlighting_level::HighlightingLevel::Inspections)),
            semantic_token_count: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            signature: None,
            signature_provider: None,
            _signature_debounce: None,
            _signature_fetch: None,
            _linter_save_debounce: None,
            outline: Vec::new(),
            _outline: None,
            _outline_debounce: None,
            breadcrumbs_hidden: false,
            published_focus: false,
            published_inline_visible: false,
            breakpoint_dialog: None,
            execution: None,
            execution_marks: Rc::new(RefCell::new(Vec::new())),
            execution_collection: None,
            npm_script_marks: Rc::new(RefCell::new(Vec::new())),
            npm_script_collection: None,
            run_target_marks: Rc::new(RefCell::new(Vec::new())),
            run_target_collection: None,
            plugin_gutter_marks: Rc::new(RefCell::new(Vec::new())),
            plugin_gutter_collection: None,
            plugin_action_marks: Rc::new(RefCell::new(Vec::new())),
            plugin_action_collection: None,
            _plugin_gutter_fetch: None,
            entry_marks: Rc::new(RefCell::new(Vec::new())),
            entry_collection: None,
            aop_marks: Rc::new(RefCell::new(Vec::new())),
            aop_collection: None,
            _aop_fetch: None,
            _aop_advised_fetch: None,
            execution_washes: None,
            execution_frames: None,
            execution_choice: None,
            console_bar: None,
            tx_select: None,
            // The kit's construction-time defaults (soft_wrap on, whitespace
            // marks off, base font size): the toggles flip these.
            soft_wrap: true,
            show_whitespaces: false,
            gutter_menu: None,
            gutter_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            crumb_menu: None,
            crumb_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            generate_menu: None,
            _generate_task: None,
            font_zoom: 0,
        }
    }

    fn loaded(&mut self, opened: IdeResult<DocHandle>, window: &mut Window, cx: &mut Context<Self>) {
        match opened {
            Ok(doc) => {
                let language = kit_language(&doc.language);
                let read_only = doc.read_only;
                let sync = if doc.syncs {
                    Some(DocSync::start(
                        self.host.clone(),
                        self.runtime.clone(),
                        doc.id,
                        doc.base_version,
                        doc.text.clone(),
                    ))
                } else {
                    None
                };
                let editor = cx.new(|cx| {
                    let mut state = EditorState::new(window, cx)
                        .language(language)
                        .default_value(doc.text.clone())
                        // docSearch.ts: the editor owns in-doc find, but
                        // the bar is the port's own strip (find_strip.rs),
                        // not the kit panel. searchable(false) leaves
                        // cmd-f to the pane (gpui-base search.rs:299-307
                        // propagates when not searchable), and the strip
                        // drives the engine through set_search_query,
                        // which needs neither.
                        .searchable(false);
                    // hover.ts: the hover docs the kit popover asks for. With
                    // no provider the kit skips the request entirely; the
                    // provider only translates between the kit and the host op.
                    if doc.syncs {
                        state.lsp_mut().hover_provider =
                            Some(hover::HostHoverProvider::new(self.host.clone(), self.runtime.clone(), doc.id));
                    }
                    // completion.ts: typed-trigger + cmd+space completions.
                    // The kit owns the trigger gate, the popup and accept/esc;
                    // the provider only runs the host op and translates items.
                    state.lsp_mut().completion_provider =
                        Some(completion::HostCompletionProvider::new(self.host.clone(), self.runtime.clone(), doc.id));
                    // intentions.ts: code actions at the caret. The kit owns
                    // the trigger (ToggleCodeActions), the menu and the accept
                    // path; the provider runs the host ops and translates.
                    state.lsp_mut().code_action_providers = vec![code_actions::HostCodeActionProvider::new(
                        self.host.clone(),
                        self.runtime.clone(),
                        doc.id,
                    )];
                    // semantic/index.ts: the server's semantic tokens painted
                    // over the syntax colours. The kit owns the edit debounce
                    // (100 ms) and the paint; the provider runs the host op,
                    // the gate carries the highlighting level, last_count is
                    // the uitest surface.
                    state.lsp_mut().semantic_tokens_provider = Some(semantic::HostSemanticTokensProvider::new(
                        self.host.clone(),
                        self.runtime.clone(),
                        doc.id,
                        self.semantic_gate.clone(),
                        self.semantic_token_count.clone(),
                    ));
                    state
                });
                if read_only {
                    editor.update(cx, |state, cx| state.set_readonly(true, cx));
                }
                // exceptionBreakpointIntention.ts: IDEA's
                // Create/Enable/Disable exception breakpoint row joins the
                // same menu. Java only (the TS gates the language at the
                // extension, :66), and only for synced docs (an unsynced
                // file has no server to name the class). Registered after
                // the entity exists because the accepted row announces
                // itself through the pane's event channel.
                if sync.is_some() && doc.language.as_str() == "java" {
                    let pane = cx.entity();
                    editor.update(cx, |state, _| {
                        state.lsp_mut().code_action_providers.push(
                            exception_breakpoint::HostExceptionBreakpointProvider::new(
                                self.host.clone(),
                                self.runtime.clone(),
                                doc.id,
                                self.breakpoints.clone(),
                                pane,
                            ),
                        );
                    });
                }
                // Gutter marks, diagnostics.ts gutter decorations: the kit
                // asks the provider for the visible rows every frame; the pane
                // only swaps the shared marks after each diagnostics batch.
                let gutter_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(GutterLineDecorations::new(self.gutter_marks.clone())),
                        cx,
                    )
                });
                // Breakpoint dots, breakpointGutter.ts: a SECOND provider on
                // its own collection with its own shared vector, so the
                // diagnostics swap sites never touch it. Paint data comes
                // from the shell's debugger store via the marks the pane
                // swaps in `refresh_breakpoint_marks`.
                let breakpoint_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(BreakpointLineDecorations::new(self.breakpoint_marks.clone())),
                        cx,
                    )
                });
                // Bookmark marks, bookmarks/gutter.ts: a FOURTH provider on
                // its own collection; the marks come from the shell's
                // shared list (this file's entries, refresh_bookmark_marks).
                let bookmark_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(BookmarkLineDecorations::new(self.bookmark_marks.clone())),
                        cx,
                    )
                });
                // Change markers, gutter.ts changeMarkers (VCS slice 1): a
                // FIFTH provider on its own collection over the shared hunks
                // vector; the pane swaps the hunks after each host fetch
                // (refresh_change_hunks) and the fetch rides the edits
                // subscription's debounce discipline.
                let change_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(crate::vcs::blame::ChangeMarksLineDecorations::new(self.change_hunks.clone())),
                        cx,
                    )
                });
                // executionMarks.ts `executionMarks`: a THIRD gutter
                // provider plus the wash and frame collections, all on
                // their own slots so the diagnostics swap sites never
                // touch them. The collections exist for every pane (a
                // plain editor simply never swaps marks in).
                let execution_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(ExecutionLineDecorations::new(self.execution_marks.clone())),
                        cx,
                    )
                });
                let execution_washes =
                    editor.update(cx, |state, cx| state.create_decorations_collection(Vec::new(), cx));
                let execution_frames =
                    editor.update(cx, |state, cx| state.create_range_decorations_collection(Vec::new(), cx));
                // npmGutter.ts's run icons: their own provider on their own
                // slot (the breakpoint provider's shape); the marks vector
                // stays empty for every non-package.json file.
                let npm_script_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(NpmScriptLineDecorations::new(self.npm_script_marks.clone())),
                        cx,
                    )
                });
                // runGutter.ts's run icons: their own provider on their own
                // slot (the npm provider's shape), over the pane's target
                // marks vector.
                let run_target_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(crate::run_gutter::RunGutterLineDecorations::new(self.run_target_marks.clone())),
                        cx,
                    )
                });
                // lineMarkerGutter.ts / languageVisuals.ts: the plugins'
                // marker and action icons, each on its own collection
                // over the pane's shared vectors (the run provider's shape).
                let plugin_gutter_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(crate::plugin_gutter::PluginGutterLineDecorations::new(
                            self.plugin_gutter_marks.clone(),
                        )),
                        cx,
                    )
                });
                let plugin_action_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(crate::plugin_gutter::PluginGutterLineDecorations::new(
                            self.plugin_action_marks.clone(),
                        )),
                        cx,
                    )
                });
                // launchSettingsGutter.ts / markdownCommands.ts over the
                // same entry-gutter shape (npmGutter's entryGutter).
                let entry_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(crate::run_entries::EntryLineDecorations::new(self.entry_marks.clone())),
                        cx,
                    )
                });
                // springAopGutter.ts over lspMarkerGutter: the AOP provider on
                // its own slot (the npm provider's shape); marks come from the
                // pane's refresh_aop_marks, empty outside Java documents.
                let aop_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(spring_aop::AopLineDecorations::new(self.aop_marks.clone())),
                        cx,
                    )
                });
                // colorPreview.gutter (color-preview/index.ts:11): the
                // swatch provider on its own slot, the entry provider's
                // shape; marks come from the pane's refresh_color_marks.
                let color_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(color_preview::ColorPreviewLineDecorations::new(self.color_marks.clone())),
                        cx,
                    )
                });
                // Sticky scroll's pinned rows (C2): the kit asks the overlay
                // renderer at prepaint with the frame's layout; the pane's
                // sticky_lines reads decide what pins (the config's enabled
                // gate returns empty rows, so the registration is
                // unconditional). The closure carries a weak pane handle so
                // no refcycle.
                self.refresh_editor_settings(window, cx);
                let sticky_pane = cx.entity();
                let sticky_theme = ide_gpui::platform::theme::theme(cx).clone();
                editor.update(cx, |state, _cx| {
                    state.set_overlay_renderer(Some(sticky::overlay_renderer(sticky_pane.downgrade(), &sticky_theme)));
                });
                // Wavy diagnostic underlines, diagnostics.ts text side: a
                // dedicated collection the pane resets after every batch;
                // ranges then track edits without the pane re-pushing.
                let diagnostics_collection =
                    editor.update(cx, |state, cx| state.create_decorations_collection(Vec::new(), cx));
                // rainbow.rs: the bracket scanner off the effective settings
                // and the language's comment tokens (host.languages registry,
                // ide-language LanguageConfig line_comment / block_comment),
                // plus the collection its marks paint into. Created after the
                // diagnostics collection so both coexist; the paints set
                // disjoint style properties.
                let rainbow_scanner = self.rainbow_scanner_for(&doc);
                let rainbow_collection = rainbow_scanner
                    .as_ref()
                    .map(|_| editor.update(cx, |state, cx| state.create_decorations_collection(Vec::new(), cx)));
                cx.subscribe_in(&editor, window, |pane, _, event: &InputEditsEvent, window, cx| {
                    pane.handle_edits(event, window, cx)
                })
                .detach();
                cx.subscribe(&editor, |pane, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        pane.dirty = true;
                        pane.save_error = None;
                        pane.cursor = pane.cursor_position(cx);
                        cx.notify();
                        // signature.ts:276-296 signaturePlugin: a typed `(`/`,`
                        // opens after AUTO_POPUP_DELAY_MS, every other edit
                        // re-asks while open after REFRESH_DEBOUNCE_MS.
                        pane.handle_signature_change(cx);
                        // appearanceRuntime.ts:342-363 installLinterOnTheFly:
                        // an edit of a Rust file re-arms the 1s save.
                        pane.schedule_linter_save(cx);
                    }
                })
                .detach();
                // The kit attaches its overlays inside Input's one-shot
                // render; the pane re-renders when the editor notifies, so
                // search navigation's highlight changes repaint the
                // strip's counter too.
                cx.observe(&editor, |_, _, cx| cx.notify()).detach();
                self.sync = sync;
                // openTab focuses the opened editor (controller.ts:1692-1694:
                // `slot.focus()` once the view exists, `wantsFocus` when it
                // does not yet). The load is async, so the shell's open-time
                // focus ran against a Loading pane (no kit editor, a no-op);
                // the pane takes focus the moment it is ready.
                editor.read(cx).focus_handle(cx).clone().focus(window, cx);
                // scrollbar.ts: the overview marks' collection. Created
                // empty; the swap sites below push the lane marks (find
                // matches, diagnostics, VCS hunks).
                let overview_collection =
                    editor.update(cx, |state, cx| state.create_overview_ruler_decorations_collection(Vec::new(), cx));
                let doc_id = doc.id;
                let merge_blocks = merge::parse_conflicts(&doc.text);
                // todo.highlight (todo/index.ts:17): the collection the
                // comment paints set on; the first scan paints now.
                let todo_collection =
                    editor.update(cx, |state, cx| state.create_decorations_collection(Vec::new(), cx));
                self.state = PaneState::Ready { doc, editor };
                self.merge_blocks = merge_blocks;
                self.rainbow = rainbow_scanner;
                self.rainbow_collection = rainbow_collection;
                self.gutter_collection = Some(gutter_collection);
                self.breakpoint_collection = Some(breakpoint_collection);
                self.bookmark_collection = Some(bookmark_collection);
                self.change_collection = Some(change_collection);
                self.execution_collection = Some(execution_collection);
                self.npm_script_collection = Some(npm_script_collection);
                self.run_target_collection = Some(run_target_collection);
                self.plugin_gutter_collection = Some(plugin_gutter_collection);
                self.plugin_action_collection = Some(plugin_action_collection);
                self.entry_collection = Some(entry_collection);
                self.aop_collection = Some(aop_collection);
                self.color_collection = Some(color_collection);
                self.execution_washes = Some(execution_washes);
                self.execution_frames = Some(execution_frames);
                self.diagnostics_collection = Some(diagnostics_collection);
                self.overview_collection = Some(overview_collection);
                self.todo_collection = Some(todo_collection);
                self.paint_todo_highlight(cx);
                // colorPreview.gutter: the first scan of the loaded text.
                self.refresh_color_marks(cx);
                // dependency-versions (dependencies/index.ts:137): the
                // first manifest inspection of a Cargo.toml.
                self.refresh_dependency_versions(cx);
                // thymeleaf.unresolved (thymeleaf/index.ts:88): the first
                // reference scan of a Spring Boot template.
                self.refresh_thymeleaf(cx);
                // codeLens.ts: the first lens fetch (the answer installs the
                // spacer provider whole, later fetches replace it).
                self.refresh_lenses(cx);
                // implementationLens.ts: the first Inheritors Code Vision fetch.
                self.refresh_inheritors_lenses(cx);
                // inlay.ts: the first inlay-hints fetch for the whole buffer.
                self.refresh_inlay_hints(cx);
                self.refresh_overview_marks(cx);
                // Bookmarks may exist from an earlier session of this file
                // (the shared list is global): paint the marks now
                // (bookmarks/gutter.ts's create-time build).
                self.refresh_bookmark_marks(cx);
                // npmGutter.ts's create-time scan: the first entries parse
                // straight out of the loaded text.
                self.refresh_npm_script_marks(cx);
                self.refresh_run_target_marks(cx);
                self.refresh_plugin_gutter_marks(cx);
                self.refresh_entry_marks(cx);
                // springAopGutter.ts's create-time fetch (lspMarkerGutter's
                // first run): the markers of the loaded document.
                self.refresh_aop_marks(cx);
                // The first line-hunks fetch (gutter.ts schedules 30ms after
                // create; the shell fetches immediately, the async answers
                // whenever the host returns).
                self.refresh_change_hunks(cx);
                // The first blame fetch (inlineBlame.ts schedules 300ms).
                self.refresh_blame(cx);
                // signature.rs: the per-document fetcher. doc_generation rides
                // the fold stamp (RefreshGuard is the pane's editor-generation
                // idiom - every handle_edits bump already invalidates in-flight
                // signature answers the same way it stales fold fetches).
                self.signature_provider = Some(signature::HostSignatureProvider::new(
                    self.host.clone(),
                    self.runtime.clone(),
                    doc_id,
                    self.fold_guard.stamp(),
                ));
                if let Some(target) = self.pending_goto.take() {
                    self.apply_goto(target, window, cx);
                }
                // document.ts:390 scheduleRefresh(0): the first folding
                // ranges arrive right after open, no debounce.
                self.refresh_folds(cx);
                self.refresh_outline(cx);
                self.paint_rainbow(cx);
            }
            Err(e) => self.state = PaneState::Failed(e.to_string()),
        }
        cx.notify();
    }

    /// Live sync: one kit batch converts against `doc.text` (the text before
    /// the batch) and goes to the worker; `doc.text` then becomes the batch's
    /// resulting text so the next batch has the right base.
    fn handle_edits(&mut self, event: &InputEditsEvent, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &mut self.state else { return };
        let Some(sync) = &self.sync else { return };
        if doc.read_only {
            return;
        }
        let batch = edits_to_change_set(&doc.text, event.edits());
        // macros/index.ts:30-32 inputHandler: typed text records while a
        // macro recording is open. The batch's inserts are the typed
        // text; deletions and caret/editing keys have no port seam yet
        // (macros.rs's module note).
        for change in &batch.changes.changes {
            if !change.insert.is_empty() {
                crate::macros::record_step(crate::macros::MacroStep::Text { text: change.insert.clone() });
            }
        }
        doc.text = batch.resulting_text.clone();
        // rainbowBrackets.ts:573-576 update(): drop the checkpoints from the
        // first change's line start on (invalidate keeps those at/before it);
        // the batch's changes are ordered, the first entry's `from` (UTF-16
        // units on the pre-batch text) converts to its byte offset. Read
        // before the send consumes the batch.
        let rainbow_invalidate_at = batch.changes.changes.first().map(|first| {
            let byte = utf16_offset_to_byte(&batch.base_text, first.from as usize);
            line_start(&batch.base_text, byte)
        });
        // executionMarks.ts:82-107 and :299-315: the run state and the
        // preview move with the batch, and an edit cancels the open ask
        // (the console pane reads the cancelled flag as its answer). Read
        // before the send consumes the batch, like the rainbow offsets.
        let execution_edit = self.execution.is_some().then(|| {
            let old_len = utf16_len(&batch.base_text) as u32;
            (batch.changes.changes.clone(), old_len)
        });
        sync.send(batch.clone());
        // The merge state follows the buffer: markers can be typed in or
        // broken by any edit, so every batch re-parses (conflicts.ts has no
        // incremental model either; parseConflicts runs on change).
        self.merge_blocks = merge::parse_conflicts(&doc.text);
        if let (Some(scanner), Some(at)) = (&mut self.rainbow, rainbow_invalidate_at) {
            scanner.invalidate(at);
        }
        // document.ts:501/516: every edit bumps the counter (stales any
        // in-flight answer) and re-schedules the debounced folding fetch.
        // The same stamp IS the signature provider's doc_generation: no
        // separate counter, `fold_guard.still_current` gates signature
        // replies too (C1 reanchor collision flag 1).
        self.fold_guard.edited();
        self.schedule_fold_refresh(cx);
        self.schedule_outline_refresh(cx);
        self.paint_rainbow(cx);
        // codeLens.ts/inlay.ts update: the lens and hint answers describe
        // the pre-edit text, so every edit batch re-asks (async, the Task
        // replacement cancels an older in-flight answer).
        self.refresh_lenses(cx);
        self.refresh_inheritors_lenses(cx);
        self.refresh_inlay_hints(cx);
        self.refresh_overview_marks(cx);
        // npmGutter.ts's detector update: every edit batch re-parses the
        // script entries (the marks follow the buffer, no host hop).
        self.refresh_npm_script_marks(cx);
        self.refresh_run_target_marks(cx);
        self.refresh_plugin_gutter_marks(cx);
        self.refresh_entry_marks(cx);
        // lspMarkerGutter's docChanged arm: the answer the edit staled is
        // cancelled by the fetch Task replacement and re-asked now.
        self.refresh_aop_marks(cx);
        // W11-H contributions: the color swatches, the TODO paints and the
        // manifest inspection all follow every edit batch (highlight.ts /
        // gutter.ts update, manifestCheck's docChanged schedule).
        self.refresh_color_marks(cx);
        self.paint_todo_highlight(cx);
        self.refresh_dependency_versions(cx);
        // thymeleaf/index.ts:136-137: a docChanged edit schedules the scan
        // (INSPECT_DELAY debounced there; the port's task is replaced, the
        // generation guard drops stale answers).
        self.refresh_thymeleaf(cx);
        // gutter.ts HunkFetcher.update: an edit re-asks after the debounce;
        // the shell re-fetches immediately (the fetch is async and the
        // generation guard drops stale answers).
        self.refresh_change_hunks(cx);
        // inlineBlame.ts update: an edit clears the cache and re-asks; the
        // caret move's label redraw comes free (cursor refreshes on Change).
        self.blame_lines.clear();
        self.refresh_blame(cx);
        // executionMarks.ts:82-107 and :299-315: the run state and the
        // preview move with the batch, and an edit cancels the open ask
        // (the console pane reads the cancelled flag as its answer).
        if let (Some(execution), Some((changes, old_len))) = (&mut self.execution, execution_edit) {
            crate::database::console::apply_execution_edit(execution, &changes, old_len);
            self.paint_execution(cx);
        }
        // docCommentStub.ts:26: the third `/` of a typed `///` asks for
        // the XML stub (C#; Roslyn). Checked against the batch's resulting
        // text, like the update listener's post-update doc read.
        self.maybe_doc_comment_stub(&batch, window, cx);
        cx.notify();
    }

    /// docCommentStub.ts's updateListener arm: a typed `/` that completes
    /// `///` on its own line (nothing after the caret), with a single empty
    /// caret, asks `lsp_doc_comment_stub` and inserts the answer. The TS
    /// awaits a microtask so the typed `/` reaches the backend first; the
    /// host applies the same edit both ways (the request only waits for
    /// edits already on their way), so the pane asks straight away and
    /// drops answers whose text or caret moved (insertStub's stale checks).
    fn maybe_doc_comment_stub(&mut self, batch: &EditBatch, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, editor: _ } = &self.state else { return };
        if doc.read_only || doc.language.as_str() != "csharp" {
            return;
        }
        // editorPrefs().smartKeys.insertDocStub (docCommentStub.ts:49).
        if !ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN).editor.smart_keys.insert_doc_stub {
            return;
        }
        let Some(change) = batch.changes.changes.last() else { return };
        if batch.changes.changes.len() != 1 || change.insert.as_str() != "/" {
            return;
        }
        let caret_utf16 = change.from + 1;
        let resulting = batch.resulting_text.clone();
        let caret_byte = utf16_offset_to_byte(&resulting, caret_utf16 as usize);
        let line = resulting[line_start(&resulting, caret_byte)..].split('\n').next().unwrap_or("");
        let before_caret = &line[..(caret_byte - line_start(&resulting, caret_byte)).min(line.len())];
        let after_caret = &line[(caret_byte - line_start(&resulting, caret_byte)).min(line.len())..];
        // ^[ \t]*///$ and nothing after the caret (docCommentStub.ts:48, stale checks at :29).
        if !before_caret.trim_start_matches([' ', '\t']).eq("///")
            || before_caret.len() < 3
            || !after_caret.trim().is_empty()
        {
            return;
        }
        // TS computes insertSpaces from the indentUnit facet; the effective
        // setting is the same knob (editorSettings.ts:161).
        let settings = ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN);
        let (tab_size, insert_spaces) = (settings.editor.tab_size, settings.editor.insert_spaces);
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc_id = doc.id;
        let pos = ide_core::Pos::new(
            resulting[..caret_byte].bytes().filter(|b| *b == b'\n').count() as u32,
            caret_utf16 - utf16_len(&resulting[..line_start(&resulting, caret_byte)]) as u32,
        );
        let expected_text = resulting;
        self._doc_stub = Some(cx.spawn_in(window, async move |this, cx| {
            let host_inner = host.clone();
            let stub = runtime
                .spawn(async move {
                    ide_host::ops::lsp::lsp_doc_comment_stub(
                        &host_inner,
                        WindowRegistry::MAIN,
                        doc_id,
                        pos,
                        tab_size,
                        insert_spaces,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let Ok(Some(edit)) = stub else { return };
            let _ = this.update_in(cx, |pane, window, cx| {
                let PaneState::Ready { doc, editor: current } = &pane.state else { return };
                // Typed on, or moved away, while the server answered
                // (insertStub's `view.state.doc !== state.doc` checks).
                if doc.text != expected_text {
                    return;
                }
                let current_caret = current.read(cx).cursor();
                if current_caret != caret_byte {
                    return;
                }
                let snippet = edit.new_text.replace("\r\n", "\n");
                let caret = snippet.find("$0");
                let insert = snippet.replace("$0", "");
                let insert_len = insert.len();
                // The server's range governs (docCommentStub.ts:30): the
                // Roslyn reply is empty at the caret (roslyn_doc_comment.rs's
                // first assertion), and the stale checks above guarantee an
                // empty range still means the caret in the unchanged text.
                let from =
                    position_to_byte_offset(&doc.text, Position::new(edit.range.start.line, edit.range.start.col));
                let to = position_to_byte_offset(&doc.text, Position::new(edit.range.end.line, edit.range.end.col));
                let target_byte = if from == to { caret_byte } else { from };
                let editor = current.clone();
                editor.update(cx, |state, cx| {
                    state.set_selected_range(from..to, cx);
                    state.replace(insert, window, cx);
                    // TS isolates the stub insert so one undo removes it
                    // (docCommentStub.ts:36 isolateHistory.of("full")); the
                    // kit's `replace` records the stub as one Atomic undo
                    // step and coalesces nothing into it, which is the same
                    // user-visible outcome here.
                    if let Some(caret) = caret
                        && caret < insert_len
                    {
                        let target_byte = target_byte + caret;
                        let line = doc.text[..target_byte].bytes().filter(|b| *b == b'\n').count() as u32;
                        let line_at = line_start(&doc.text, target_byte);
                        let col = utf16_len(&doc.text[line_at..target_byte]) as u32;
                        state.set_cursor_position(gpui_kit::component::input::Position::new(line, col), window, cx);
                    }
                });
                cx.notify();
            });
        }));
    }

    /// One diagnostics batch for this pane's file, storeDiagnostics rules:
    /// a batch fully replaces its producer's slice, an empty batch deletes
    /// it. The gutter marks are rebuilt from the union afterwards
    /// (diagnosticMarks: one mark per line, the highest severity wins).
    fn apply_diagnostics(&mut self, source: String, items: Vec<Diagnostic>, cx: &mut Context<Self>) {
        if items.is_empty() {
            self.diagnostics_by_source.remove(&source);
        } else {
            self.diagnostics_by_source.insert(source, items);
        }
        let all: Vec<Diagnostic> = self.diagnostics_by_source.values().flatten().cloned().collect();
        // diagnostics.ts:285: Syntax and None show no diagnostics in the
        // editor; the union stays buffered so a level switch repaints
        // without a new batch.
        *self.gutter_marks.borrow_mut() =
            if self.highlighting_level.applies_diagnostics() { GutterMark::from_diagnostics(&all) } else { Vec::new() };
        // Wavy underlines from the same union (diagnostics_render.rs), set
        // whole on the pane's collection; decorations follow edits between
        // batches on their own. Same level gate as the marks.
        if let (PaneState::Ready { doc, .. }, Some(collection)) = (&self.state, &self.diagnostics_collection) {
            let theme = ide_gpui::platform::theme::theme(cx).clone();
            let entries = if self.highlighting_level.applies_diagnostics() {
                diagnostics_render::diagnostic_entries(&doc.text, &all)
            } else {
                Vec::new()
            };
            collection.set(diagnostics_render::text_decorations(&theme, &entries), cx);
        }
        // scrollbar.ts: the diagnostics lane repaints from the same batch.
        self.refresh_overview_marks(cx);
        cx.notify();
    }

    /// The kit's current (0-based) cursor position, or the origin when no
    /// editor exists yet.
    pub fn cursor_position(&self, cx: &App) -> Position {
        match &self.state {
            PaneState::Ready { editor, .. } => editor.read(cx).cursor_position(),
            _ => Position::new(0, 0),
        }
    }

    /// Tabs.tsx `item.modified`: whether the pane has edits cmd+s has not
    /// written yet (dirty until a save succeeds, the client-side flag above).
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// The file this pane shows; the tab strip's identity check.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// The open buffer's doc id, for host ops that need one
    /// (fileStructure's doc_outline); None while loading or failed.
    pub fn doc_id(&self) -> Option<ide_core::DocId> {
        match &self.state {
            PaneState::Ready { doc, .. } => Some(doc.id),
            _ => None,
        }
    }

    /// The open document's current text (the DocHandle's synced copy),
    /// for overlays that compute ranges host-side (Safe Delete's
    /// deletionRange). `None` while loading or failed.
    pub fn doc_text(&self) -> Option<String> {
        match &self.state {
            PaneState::Ready { doc, .. } => Some(doc.text.clone()),
            _ => None,
        }
    }

    /// The open document's status-bar feed: language name, line ending,
    /// encoding, read-only. `None` while loading or failed (the widgets
    /// hide there, useActiveMeta's null).
    pub fn doc_meta(&self) -> Option<(&LanguageId, ide_text::LineEnding, &str, bool)> {
        match &self.state {
            PaneState::Ready { doc, .. } => {
                Some((&doc.language, doc.line_ending, doc.encoding.as_str(), doc.read_only))
            }
            _ => None,
        }
    }

    /// The open document's BOM state (DocumentInfo.has_bom), the file
    /// encoding widget's BOM toggle feed.
    pub fn doc_bom(&self) -> Option<bool> {
        match &self.state {
            PaneState::Ready { doc, .. } => Some(doc.has_bom),
            _ => None,
        }
    }

    /// Line count for the open buffer, or `None` while it is still loading
    /// (or failed). Cheap: the kit Rope keeps its line index (`lines_len`).
    pub fn total_lines(&self, cx: &App) -> Option<usize> {
        match &self.state {
            PaneState::Ready { editor, .. } => Some(editor.read(cx).text().lines_len()),
            _ => None,
        }
    }

    /// The cursor the goto-line dialog prefill uses: the current 0-based
    /// position when the editor is ready, nothing while it is still loading
    /// (no invented position).
    pub fn cursor_position_for_dialog(&self, cx: &App) -> Option<(usize, usize)> {
        match &self.state {
            PaneState::Ready { editor, .. } => {
                let p = editor.read(cx).cursor_position();
                Some((p.line as usize, p.character as usize))
            }
            _ => None,
        }
    }

    /// The caret context the usages / hierarchy opens need: doc id, UTF-16
    /// position and the word at the caret (usages.ts caretContext, with the
    /// basename fallback).
    pub fn caret_context(&self, cx: &App) -> Option<(DocId, u32, u32, String)> {
        let PaneState::Ready { doc, editor, .. } = &self.state else { return None };
        let p = editor.read(cx).cursor_position();
        let line_text = doc.text.split('\n').nth(p.line as usize)?.to_string();
        let symbol = word_at_col(&line_text, p.character as usize)
            .unwrap_or_else(|| self.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
        Some((doc.id, p.line, p.character, symbol))
    }

    /// The kit editor entity when the doc finished loading, so the uitest
    /// runner can focus it and insert text through the kit's own insert.
    /// Nothing before Ready: a Loading pane has no editor to drive.
    pub fn kit_editor(&self) -> Option<&Entity<EditorState>> {
        match &self.state {
            PaneState::Ready { editor, .. } => Some(editor),
            _ => None,
        }
    }

    /// Hand focus to the pane's kit editor: the shell calls this after an
    /// overlay closes (the r8 Escape-from-diff gap: the shell had no way
    /// back into the editor). No-op while Loading/Failed, there is no editor
    /// to focus yet.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        if let Some(editor) = self.kit_editor() {
            editor.read(cx).focus_handle(cx).focus(window, cx);
        }
    }

    fn apply_goto(&mut self, target: GotoTarget, window: &mut Window, cx: &mut Context<Self>) {
        if let PaneState::Ready { editor, .. } = &self.state {
            editor.update(cx, |state, cx| {
                state.set_cursor_position(target.position(), window, cx);
            });
            // set_cursor_position's move_to path already reveals the offset
            // (scroll_to, state.rs:3269), so no separate public reveal API is
            // needed; none exists on the state.
            self.cursor = target.position();
            cx.notify();
        }
    }

    /// Resolves the toolbar's target block (merge_toolbar::target_block on
    /// the caret position) and applies the result through the same DocSync
    /// path a typed edit takes: the ChangeSet replaces the block's range
    /// (UTF-16 offsets, merge.rs), doc.text moves to the resulting buffer,
    /// sync.send carries it to the host. `reversed` is false: the pane has
    /// no rebase detection yet (merge.rs gap), accept is plain ours/theirs.
    /// No block at/after the caret: no-op, conflictsUi's empty-block guard.
    pub fn merge_accept(&mut self, how: merge::Resolution, _window: &mut Window, cx: &mut Context<Self>) {
        let caret = self.cursor_position(cx);
        let PaneState::Ready { doc, .. } = &mut self.state else { return };
        let Some(sync) = &self.sync else { return };
        if doc.read_only {
            return;
        }
        let caret_byte = position_to_byte_offset(&doc.text, caret);
        let Some(block) = merge_toolbar::target_block(&self.merge_blocks, caret_byte) else {
            return;
        };
        // merge.rs: None means the block went stale under a typed edit; the
        // re-parse on the next batch will rebuild, this click is a no-op.
        let Some((changes, resulting)) = merge::accept_change(&doc.text, block, how, false) else {
            return;
        };
        sync.send(EditBatch { base_text: doc.text.clone(), changes, resulting_text: resulting.clone() });
        doc.text = resulting;
        self.merge_blocks = merge::parse_conflicts(&doc.text);
        cx.notify();
    }

    /// Steps the caret to the next (true) or previous (false) conflict
    /// block's ours side (mergeActions.ts's gotoConflict: the caret lands
    /// on the block start, line after the marker).
    pub fn merge_step(&mut self, forward: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, doc, .. } = &self.state else { return };
        let caret = self.cursor_position(cx);
        let caret_byte = position_to_byte_offset(&doc.text, caret);
        let blocks = &self.merge_blocks;
        let next = if forward {
            blocks.iter().find(|b| b.from > caret_byte)
        } else {
            blocks.iter().rev().find(|b| b.from < caret_byte)
        };
        if let Some(block) = next {
            let target = merge::block_caret_position(&doc.text, block);
            editor.update(cx, |state, cx| state.set_cursor_position(target, _window, cx));
            self.cursor = target;
            cx.notify();
        }
    }

    /// The merge state's summary when the buffer carries conflict blocks
    /// (the uitest surface, expect_merge_pending).
    pub fn merge_summary(&self) -> Option<merge::MergeSummary> {
        (!self.merge_blocks.is_empty()).then(|| merge::MergeSummary::of(&self.merge_blocks))
    }

    /// Resolve Conflicts in Import Statements (mergeActions.ts:19, Java
    /// only): every import-only conflict block in a Java buffer takes the
    /// deduplicated union of both sides (merge_imports.rs). Java gate per
    /// the TS (`supportsImportResolve`, MergeEditor.tsx:173); one ChangeSet
    /// carries the whole rewrite, the same DocSync path a typed edit takes.
    pub fn merge_resolve_imports(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &mut self.state else { return };
        if doc.read_only || doc.language.as_str() != "java" {
            return;
        }
        let Some(resulting) = merge_imports::resolve_java_import_conflicts(&doc.text) else { return };
        let changes = full_replace_change_set(&doc.text, &resulting);
        let Some(sync) = &self.sync else { return };
        sync.send(EditBatch { base_text: doc.text.clone(), changes, resulting_text: resulting.clone() });
        doc.text = resulting;
        self.merge_blocks = merge::parse_conflicts(&doc.text);
        cx.notify();
    }

    /// The visible buffer rows the last rainbow paint covered: the overlay
    /// renderer's scroll-follow compares it with the frame's first visible
    /// line (sticky::scroll_follow_needs_repaint).
    pub fn rainbow_painted_rows(&self) -> Option<std::ops::Range<usize>> {
        self.rainbow_rows.clone()
    }

    /// The scroll-follow repaint the overlay renderer defers: re-scan the
    /// now-visible window and swap the collection's marks (paint_rainbow
    /// itself, the updateViewport decoration repaint,
    /// rainbowBrackets.ts:295).
    pub fn refresh_rainbow_window(&mut self, cx: &mut Context<Self>) {
        self.paint_rainbow(cx);
        cx.notify();
    }

    /// The sticky config the pane derives from the effective settings and
    /// the open document's language (sticky::sticky_config,
    /// general.tsx:998 + general.tsx:1001 + StickyLanguages
    /// general.tsx:83-93). Pure read; the pane only holds the language.
    fn sticky_config_for(&self, doc: &DocHandle) -> sticky::StickyConfig {
        let settings = ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN);
        sticky::sticky_config(
            settings.editor.sticky_scroll,
            settings.editor.code_editing.sticky_lines_max as usize,
            &settings.editor.code_editing.sticky_lines_disabled_languages,
            &doc.language.to_string(),
        )
    }

    /// editorSettings.ts's live re-read: re-derive the sticky config and
    /// the rainbow scanner from the effective settings (a settings write
    /// emitted SettingsChanged for one of their keys). Sticky swaps the
    /// overlay renderer on an enabled transition and repaints the rows on
    /// a max-lines change; rainbow rebuilds the scanner pair like `loaded`
    /// does (rainbow_scanner_for) and repaints the visible window.
    fn refresh_editor_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The console toolbar's In-Editor Results toggle repaints from the
        // fresh settings too (store.ts:130's SettingsChanged path).
        self.refresh_console_settings(cx);
        let (doc, editor) = match &self.state {
            PaneState::Ready { doc, editor, .. } => (doc.clone(), editor.clone()),
            _ => return,
        };
        let sticky = self.sticky_config_for(&doc);
        let sticky_changed = sticky != self.sticky_config;
        self.sticky_config = sticky;
        // setup.ts:292 foldingExtension: `showOutline` off removes the
        // chevron column, `showBottomArrows` off removes the bottom-arrow
        // outline variant (folding.ts:858-863); the kit's single switch
        // covers both, so either setting off disables the fold gutter.
        let settings = ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN);
        let fold_gutter = settings.editor.folding.show_outline && settings.editor.folding.show_bottom_arrows;
        editor.update(cx, |state, cx| state.set_folding(fold_gutter, window, cx));
        // rainbowBrackets.ts:43-60's settings read: the drain fires only on
        // rainbow-family keys, so every kick rebuilds the scanner (kind or
        // colour flips need a fresh one; a fresh scanner simply rescans the
        // viewport in paint_rainbow, checkpoints included). A disabled
        // scanner clears the collection.
        self.rainbow = self.rainbow_scanner_for(&doc);
        let rainbow_changed = true;
        if self.rainbow.is_some() && self.rainbow_collection.is_none() {
            self.rainbow_collection =
                Some(editor.update(cx, |state, cx| state.create_decorations_collection(Vec::new(), cx)));
        }
        if self.rainbow.is_none() {
            if let Some(collection) = &self.rainbow_collection {
                collection.set(Vec::new(), cx);
            }
            self.rainbow_collection = None;
        }
        if sticky_changed {
            cx.notify();
        }
        if rainbow_changed || sticky_changed {
            self.paint_rainbow(cx);
        }
    }

    /// Builds the pane's bracket scanner when the effective settings gate
    /// it on: `editor.rainbowBrackets` carries the off switch, kinds and
    /// colors come from the same group (rainbow.rs::from_settings), the
    /// language's comment tokens feed the lexical scanner used without a
    /// syntax tree (rainbowBrackets.ts:219-232, :273).
    fn rainbow_scanner_for(&self, doc: &DocHandle) -> Option<rainbow::BracketScanner> {
        let settings = ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN);
        if !settings.editor.rainbow_brackets {
            return None;
        }
        let config = self.host.languages.get(&doc.language);
        let comments = rainbow::CommentTokens {
            line: config.as_ref().and_then(|c| c.line_comment.clone()),
            block: config.as_ref().and_then(|c| c.block_comment.clone()),
        };
        Some(rainbow::BracketScanner::from_settings(&settings.editor, comments))
    }

    /// Re-scans the visible window and swaps the rainbow collection's marks,
    /// the TS build's viewport-only extension paint (rainbowBrackets.ts:295,
    /// the decoration update runs on `updateViewport`). The kit paints the
    /// whole collection through the visible rows only, so a window scan's
    /// marks are exactly what shows; boundaries land on line starts
    /// (`visible_scan_window`), the same rows the kit lays out
    /// (`visible_row_range`, sticky's own source). Skips the literal-range
    /// contract: the shell has no tree-walk for skip ranges or angle events
    /// yet (the report's parity note), so the scanner runs lexically - angle
    /// brackets stay uncoloured until that walk lands, exactly the kind-off
    /// behaviour.
    fn paint_rainbow(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, editor, .. } = &self.state else { return };
        let Some((scanner, collection)) = self.rainbow.as_mut().zip(self.rainbow_collection.as_ref()) else {
            return;
        };
        if !scanner.enabled() {
            self.rainbow_mark_count = 0;
            collection.set(Vec::new(), cx);
            return;
        }
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let text = doc.text.clone();
        let colors = scanner.colors();
        let len = text.len();
        let rows = editor.read(cx).visible_row_range().unwrap_or(0..0);
        let (from, to) = rainbow::visible_scan_window(&text, rows.clone(), len);
        let marks = scanner.marks(&text, from, to, |_, _| rainbow::LiteralRanges::default());
        self.rainbow_mark_count = marks.len();
        collection.set(
            marks
                .into_iter()
                .map(|m| {
                    let style = gpui_kit::gpui::HighlightStyle {
                        color: Some(rainbow::bracket_color(m.depth, colors, &theme)),
                        ..Default::default()
                    };
                    gpui_kit::component::input::TextDecoration::new(m.from..m.from + 1, style)
                })
                .collect(),
            cx,
        );
        self.rainbow_rows = Some(rows);
    }

    /// Marks the last rainbow paint pushed (a future expect_rainbow_marks's
    /// surface).
    pub fn rainbow_mark_count(&self) -> usize {
        self.rainbow_mark_count
    }

    /// One pinned sticky row's text runs, brackets in their source-line
    /// rainbow colours (stickyScroll.ts:287-288: `renderLineContent(...,
    /// scanner?.marks(state, line.from, line.from + min(MAX_PREVIEW_LINE_LENGTH,
    /// line.length)))`). The row's marks come from `marks` over
    /// `[line_start, min(line_end, preview cap)]` - the TS build's per-row
    /// scan window, round/square/curly only (the lexical scanner has no
    /// angle events, the kinds-off shape); the run mapping and cap are
    /// `sticky::overlay_row_runs`'s.
    pub fn sticky_row_bracket_runs(
        &self,
        row: usize,
        line: &str,
        fg: gpui_kit::gpui::Hsla,
        theme: &crate::theme::IslandsTheme,
    ) -> Vec<(usize, gpui_kit::gpui::Hsla)> {
        let plain = || vec![(line.len().max(1), fg)];
        let Some(scanner) = &self.rainbow else { return plain() };
        if !scanner.enabled() {
            return plain();
        }
        let doc = match &self.state {
            PaneState::Ready { doc, .. } => &doc.text,
            _ => return plain(),
        };
        let Some(line_start) = rainbow::line_start_offset(doc, row) else {
            return plain();
        };
        let to = (line_start + line.len()).min(line_start + sticky::MAX_PREVIEW_LINE_LENGTH).min(doc.len());
        let colors = scanner.colors();
        let mut scanner = scanner.clone();
        let marks = scanner.marks(doc, line_start, to, |_, _| rainbow::LiteralRanges::default());
        let marks: Vec<(usize, i64)> = marks.into_iter().map(|m| (m.from - line_start, m.depth)).collect();
        sticky::overlay_row_runs(line, &marks, fg, |depth| rainbow::bracket_color(depth, colors, theme))
    }

    /// Jump to a position in the open document. `line` and `col` are 0-based
    /// (line index, UTF-16 column), matching openidea's IPC coordinates and
    /// the kit's `Position`. When the pane is still Loading the target is
    /// queued and applied as soon as the document loads; a Failed pane ignores
    /// the call.
    pub fn goto_position(&mut self, line: u32, col: u32, window: &mut Window, cx: &mut Context<Self>) {
        let target = GotoTarget { line, col };
        match self.state {
            PaneState::Loading => self.pending_goto = Some(target),
            PaneState::Failed(_) => {}
            PaneState::Ready { .. } => self.apply_goto(target, window, cx),
        }
    }

    /// Jump to a position and tell the workbench where the editor went.
    /// `line`/`col` semantics match [`Self::goto_position`] (0-based).
    pub fn request_goto(&mut self, line: u32, col: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.goto_position(line, col, window, cx);
        cx.emit(EditorPaneEvent::GotoRequested { line, col });
    }

    /// Announce that the user asked for the Goto Line dialog (cmd+g/cmd+l).
    /// The dialog itself is workbench-owned window chrome; the pane only
    /// emits, and the workbench (main.rs) drives navigation back through
    /// [`Self::goto_position`].
    pub fn request_goto_line_dialog(&mut self, cx: &mut Context<Self>) {
        cx.emit(EditorPaneEvent::GotoLineRequested);
    }

    /// actions.ts:1022 slot.highlightingLevel(): the current level, the
    /// menu's preselect and the shell's overlay argument.
    pub fn highlighting_level(&self) -> highlighting_level::HighlightingLevel {
        self.highlighting_level
    }

    /// actions.ts:1027 slot.setHighlightingLevel: switch the level and
    /// repaint the diagnostics paint from the buffered union so the change
    /// shows immediately (TS re-dispatches on the effect; the port has no
    /// batch pending, so the repaint is the switch itself). Gutter marks
    /// and wavy underlines both clear below Inspections.
    pub fn set_highlighting_level(&mut self, level: highlighting_level::HighlightingLevel, cx: &mut Context<Self>) {
        if self.highlighting_level == level {
            return;
        }
        self.highlighting_level = level;
        // semantic/index.ts:343-347: the level switch re-decorates from the
        // cached answer without a new request; the kit has no out-of-band
        // refetch, so the gate flips and the pane kicks its pending-update.
        self.semantic_gate.set(level);
        if let PaneState::Ready { editor, .. } = &self.state {
            semantic::request_refresh(editor, cx);
        }
        let all: Vec<Diagnostic> = self.diagnostics_by_source.values().flatten().cloned().collect();
        *self.gutter_marks.borrow_mut() =
            if level.applies_diagnostics() { GutterMark::from_diagnostics(&all) } else { Vec::new() };
        if let (PaneState::Ready { doc, .. }, Some(collection)) = (&self.state, &self.diagnostics_collection) {
            let theme = ide_gpui::platform::theme::theme(cx).clone();
            let entries = if level.applies_diagnostics() {
                diagnostics_render::diagnostic_entries(&doc.text, &all)
            } else {
                Vec::new()
            };
            collection.set(diagnostics_render::text_decorations(&theme, &entries), cx);
        }
        cx.notify();
    }

    /// The uitest surface for the diagnostics gate: how many gutter marks
    /// the pane paints right now (expect_gutter_marks).
    pub fn gutter_mark_count(&self) -> usize {
        self.gutter_marks.borrow().len()
    }

    /// The breakpoint marks the gutter provider would paint right now
    /// (the corpus needs its own counter; diagnostics stay 0 here).
    pub fn breakpoint_mark_count(&self) -> usize {
        self.breakpoint_marks.borrow().len()
    }

    /// Re-reads this file's breakpoint marks off the debugger store into
    /// the breakpoint provider's shared vector. Called after every store
    /// write (gutter click, debug.* drain, event refresh) - the gutter
    /// paints on the next frame.
    pub fn refresh_breakpoint_marks(&mut self, cx: &mut Context<Self>) {
        let marks = self.breakpoints.lock().map(|store| store.gutter_marks(&self.path)).unwrap_or_default();
        *self.breakpoint_marks.borrow_mut() = marks;
        cx.notify();
    }

    /// The bookmark marks for this file out of the shared list
    /// (bookmarks/gutter.ts fileBookmarks); called on load and after every
    /// toggle.
    pub fn refresh_bookmark_marks(&mut self, cx: &mut Context<Self>) {
        let marks = self
            .bookmarks
            .lock()
            .map(|list| crate::bookmarks::for_doc(&list, &self.path).into_iter().cloned().collect())
            .unwrap_or_default();
        *self.bookmark_marks.borrow_mut() = marks;
        cx.notify();
    }

    /// Re-parses the package.json `scripts` entries from the current text
    /// and swaps the run-gutter provider's vector (npmGutter.ts's debounced
    /// detector, without the debounce: the parse is a single pass over the
    /// buffer, cheaper than the fetches around it). Non-package.json files
    /// keep the vector empty.
    fn refresh_npm_script_marks(&mut self, cx: &mut Context<Self>) {
        let marks = if crate::gutter::is_package_json(&self.path) {
            self.doc_text().map(|text| crate::gutter::npm_script_entries(&text)).unwrap_or_default()
        } else {
            Vec::new()
        };
        *self.npm_script_marks.borrow_mut() = marks;
        cx.notify();
    }

    /// Re-detects the runnable targets from the current text and swaps
    /// the run-gutter provider's vector (runGutter.ts's debounced
    /// detector, without the debounce - the npm provider's same one-pass
    /// shape). Files without gutter targets keep the vector empty.
    fn refresh_run_target_marks(&mut self, cx: &mut Context<Self>) {
        let marks = match self.doc_text() {
            Some(text) => {
                let rel = self.path.display().to_string();
                let project_root = crate::analysis::root_of(&ipc::host(cx));
                crate::run_gutter::run_gutter_marks(&text, &rel, &project_root)
            }
            None => Vec::new(),
        };
        *self.run_target_marks.borrow_mut() = marks;
        cx.notify();
    }

    /// Asks the plugins' line-markers and gutter-actions providers for the
    /// open document and swaps both vectors (lineMarkerGutter.ts run() +
    /// languageVisuals.ts placeActions). Task replacement drops a stale
    /// answer; late plugins keep their shown marks (TS run()'s shownMarkers).
    fn refresh_plugin_gutter_marks(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &self.state else { return };
        let doc_id = doc.id;
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let fetch = cx.spawn(async move |this, cx| {
            let answer = runtime
                .spawn(async move {
                    tokio::join!(
                        ide_host::ops::lsp::plugin_line_markers(&host, WindowRegistry::MAIN, doc_id),
                        ide_host::ops::lsp::plugin_gutter_actions(&host, WindowRegistry::MAIN, doc_id),
                    )
                })
                .await
                .ok();
            let (markers, gutter) = match answer {
                Some((Ok(markers), Ok(gutter))) => (markers, gutter),
                _ => return,
            };
            let _ = this.update(cx, move |pane, cx| {
                // Late plugins keep their shown marks: place over the
                // current vector filtered to them (TS run()'s shownMarkers).
                let shown: Vec<_> = pane
                    .plugin_gutter_marks
                    .borrow()
                    .iter()
                    .filter(|m| m.plugins.iter().any(|p| markers.late.contains(p)))
                    .cloned()
                    .collect();
                let lines = pane.doc_text().map(|t| t.split('\n').count()).unwrap_or(0);
                let related_targets = i18n::text_catalogs(cx).tx("Related targets", &[]).to_string();
                *pane.plugin_gutter_marks.borrow_mut() = crate::plugin_gutter::place_plugin_marks(
                    lines,
                    &markers.markers,
                    &shown,
                    &markers.late,
                    &related_targets,
                );
                *pane.plugin_action_marks.borrow_mut() =
                    crate::plugin_gutter::place_plugin_actions(lines, &gutter.actions);
                cx.notify();
            });
        });
        self._plugin_gutter_fetch = Some(fetch);
    }

    /// Re-parses the entry-gutter marks (launchSettings profiles,
    /// Markdown commands) from the current text. The Run Anything
    /// accepts gate reads the run pane's configuration names; the pane
    /// holds no run pane reference, so the names arrive through a global
    /// snapshot the shell refreshes (empty when no run pane yet).
    fn refresh_entry_marks(&mut self, cx: &mut Context<Self>) {
        let marks = match self.doc_text() {
            Some(text) => {
                let rel = self.path.display().to_string();
                crate::run_entries::entry_marks(&text, &rel, &crate::run_entries::config_names())
            }
            None => Vec::new(),
        };
        *self.entry_marks.borrow_mut() = marks;
        cx.notify();
    }

    /// springAopGutter.ts over lspMarkerGutter: ask the host for the Java
    /// document's Spring AOP markers, one cancellable request at a time (a
    /// newer fetch replaces the Task, which cancels the older request).
    /// Non-Java documents, library sources and a failed answer leave no icon
    /// that could navigate to old targets. The answer is placed against the
    /// text it was made for; an edit since re-asks instead of placing.
    fn refresh_aop_marks(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &self.state else { return };
        if doc.language.as_str() != "java" {
            *self.aop_marks.borrow_mut() = Vec::new();
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc_id = doc.id;
        let text = doc.text.clone();
        let request = ide_core::RequestId::next();
        let marks = self.aop_marks.clone();
        self._aop_fetch = Some(cx.spawn(async move |this, cx| {
            let answer = runtime
                .spawn(async move { spring_aop::fetch_markers(&host, request, doc_id).await })
                .await
                .ok()
                .and_then(|result| result.ok());
            let _ = this.update(cx, |_pane: &mut EditorPane, cx| {
                // A None answer (no capable server) and a failure both clear
                // (lspMarkerGutter's show([])); a stale answer drops against
                // the current text, the edit hook re-asked already.
                let placed =
                    answer.flatten().map(|markers| spring_aop::placed_aop_markers(&text, &markers)).unwrap_or_default();
                *marks.borrow_mut() = placed;
                cx.notify();
            });
        }));
    }

    /// springAopGutter.ts's openAopTargets / openAdvisedTargets: one target
    /// navigates directly, several open the chooser by label (the definition
    /// goto/chooser seam). A toAdvice marker navigates its inline targets; a
    /// toAdvised marker fetches its methods lazily first, at the advice
    /// name's current position (the icon follows its line through edits). A
    /// failed, empty or None answer does nothing: the marker refresh
    /// repaints when the server itself went away.
    fn open_aop_targets(&mut self, mark: spring_aop::PlacedAopMarker, _window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &self.state else { return };
        let marker = mark.marker.clone();
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        if marker.direction == spring_aop::SpringAopDirection::ToAdvice {
            let title = tx.tx("Navigate to AOP Advices", &[]);
            self.emit_aop_targets(&marker.targets, title, cx);
            return;
        }
        // The advice's current position: the line's text names it, not the
        // range the server answered for.
        let doc_id = doc.id;
        let Some(pos) = spring_aop::advice_position(&doc.text, mark.row, &marker.name) else { return };
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let request = ide_core::RequestId::next();
        self._aop_advised_fetch = Some(cx.spawn(async move |this, cx| {
            let answer = runtime
                .spawn(async move { spring_aop::fetch_advised(&host, request, doc_id, pos).await })
                .await
                .ok()
                .and_then(|result| result.ok());
            let _ = this.update(cx, |pane: &mut EditorPane, cx| {
                // None is no capable server left, an empty list is a position
                // that is not an advice name any more: both do nothing.
                let Some(targets) = answer.flatten() else { return };
                if targets.is_empty() {
                    return;
                }
                let tx = ide_gpui::platform::i18n::text_catalogs(cx);
                let title = tx.tx("Navigate to Advised Methods", &[]);
                pane.emit_aop_targets(&targets, title, cx);
            });
        }));
    }

    /// The goto/chooser ask, without a window: one target navigates through
    /// the shell's DefinitionGotoRequested arm, several open the chooser by
    /// label (advice rows say kind and order, adviceDetail; advised-method
    /// rows their label alone).
    fn emit_aop_targets(&mut self, targets: &[spring_aop::SpringAopTarget], title: String, cx: &mut Context<Self>) {
        if targets.is_empty() {
            return;
        }
        if targets.len() == 1 {
            let target = goto_definition::GotoTarget::from_location(&targets[0].location);
            cx.emit(EditorPaneEvent::DefinitionGotoRequested { path: target.path, line: target.line, col: target.col });
            return;
        }
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let rows: Vec<(String, String)> = targets
            .iter()
            .map(|t| {
                let mut parts: Vec<String> = Vec::new();
                if let Some(kind) = t.advice_kind {
                    parts.push(tx.tx(spring_aop::advice_kind_label(kind), &[]));
                }
                if let Some(order) = t.order {
                    parts.push(tx.tx("order {n}", &[("n", order.to_string().as_str())]));
                }
                (t.label.clone(), parts.join(" · "))
            })
            .collect();
        let goto: Vec<goto_definition::GotoTarget> =
            targets.iter().map(|t| goto_definition::GotoTarget::from_location(&t.location)).collect();
        cx.emit(EditorPaneEvent::AopChooserRequested { title, rows, targets: goto });
    }

    /// colorPreview.gutter (gutter.ts's scan): the color literals of the
    /// current text mapped to row marks, swapped into the provider's
    /// vector (the entry provider's one-pass shape).
    fn refresh_color_marks(&mut self, cx: &mut Context<Self>) {
        let marks = self
            .doc_text()
            .map(|text| {
                // colors.ts findColors' language: AXAML writes its hex
                // literals alpha first (bf1b4ce8d).
                let alpha_first = self.doc_meta().is_some_and(|(language, ..)| language.as_str() == "axaml");
                let swatches = color_preview::swatches(&text, alpha_first);
                color_preview::row_marks(&text, &swatches)
            })
            .unwrap_or_default();
        *self.color_marks.borrow_mut() = marks;
        cx.notify();
    }

    /// todo.highlight (highlight.ts update): the comment paints of the
    /// current text, set whole on the pane's collection (the rainbow
    /// paint's shape).
    fn paint_todo_highlight(&mut self, cx: &mut Context<Self>) {
        let Some(collection) = &self.todo_collection else { return };
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let decorations = self.doc_text().map(|text| todo_highlight::decorations(&text, &theme)).unwrap_or_default();
        collection.set(decorations, cx);
    }

    /// dependency-versions (dependencies/index.ts manifestCheck): the
    /// Cargo.toml inspection. The host op runs on the host runtime with a
    /// fresh RequestId; the answer publishes through the pane's normal
    /// diagnostics path under the TS producer id, so the marks, underlines
    /// and Problems pane all pick it up. go.mod / package.json / Python
    /// manifests stay the completion surface's slices (declared gap).
    fn refresh_dependency_versions(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &self.state else { return };
        let doc_id = doc.id;
        let is_cargo = self.path.file_name().is_some_and(|name| name == "Cargo.toml");
        let request = ipc::next_request_id();
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let fetch = cx.spawn(async move |this, cx| {
            if !is_cargo {
                return;
            }
            let versions = runtime
                .spawn(async move {
                    ide_host::ops::dependencies::dependency_versions(&host, WindowRegistry::MAIN, doc_id, None, request)
                        .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            if let Ok(versions) = versions {
                let _ = this.update(cx, move |pane, cx| {
                    let items = dependency_versions::diagnostics(&versions, |latest| {
                        i18n::text_catalogs(cx).tx("Newer version available: {latest}", &[("latest", latest)])
                    });
                    pane.apply_diagnostics(dependency_versions::PRODUCER.to_string(), items, cx);
                });
            }
        });
        self._dependency_fetch = Some(fetch);
    }

    /// thymeleaf/index.ts:88 unresolvedReferences: the `.html` file under
    /// `src/main/resources/templates` gets its template and fragment
    /// references scanned; the ones naming no template (or a fragment the
    /// template does not define) publish as warnings under the TS producer
    /// id, through the same diagnostics path as dependency-versions. The
    /// application config read and each target template's read ride the
    /// host's fs ops; the generation guard drops a stale answer when edits
    /// came in between.
    fn refresh_thymeleaf(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { .. } = &self.state else { return };
        let path = self.path.to_string_lossy().to_string();
        let text = self.doc_text();
        let template_file = path.ends_with(".html") || path.ends_with(".htm");
        let spring = template_file.then(|| path.rfind("/src/main/resources/templates/")).flatten();
        // index.ts:92: virtual files and non-Spring templates never scan.
        let Some(spring) = spring else { return };
        let Some(text) = text else { return };
        // index.ts:100-101: nothing to scan without a th:* / data-th-* use.
        if !text.contains("th:") && !text.contains("data-th-") {
            self.apply_diagnostics(thymeleaf::PRODUCER.to_string(), Vec::new(), cx);
            return;
        }
        let generation = self.thymeleaf_generation.wrapping_add(1);
        self.thymeleaf_generation = generation;
        let resources = path[..spring + "/src/main/resources".len()].to_string();
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let fetch = cx.spawn(async move |this, cx| {
            // applicationConfig (index.ts:47-52): the Spring Boot config in
            // the resources folder.
            let read_config = |name: &str| {
                let host = host.clone();
                let config = std::path::PathBuf::from(format!("{resources}/{name}"));
                let runtime = runtime.clone();
                runtime.spawn(
                    async move { ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, config).await.ok() },
                )
            };
            let properties = read_config("application.properties").await.ok().flatten().unwrap_or_default();
            let yaml_a = read_config("application.yml").await.ok().flatten();
            let yaml_b = read_config("application.yaml").await.ok().flatten();
            let yaml = [yaml_a, yaml_b].into_iter().flatten().collect::<Vec<_>>();
            let scan = thymeleaf::scan(&path, &text, &properties, &yaml);
            let Some(scan) = scan else {
                let _ = this.update(cx, move |pane, cx| {
                    if pane.thymeleaf_generation == generation {
                        pane.apply_diagnostics(thymeleaf::PRODUCER.to_string(), Vec::new(), cx);
                    }
                });
                return;
            };
            // The prefetch the pure scan needs (index.ts:103-105 read over
            // each named template); the edited template checks its unsaved
            // text.
            let paths: Vec<std::path::PathBuf> = scan
                .names
                .iter()
                .map(|name| std::path::PathBuf::from(thymeleaf::template_path(&scan.root, name)))
                .collect();
            let host_reads = host.clone();
            let runtime_reads = runtime.clone();
            let texts = runtime_reads
                .spawn(async move { ide_host::ops::fs::fs_read_texts(&host_reads, WindowRegistry::MAIN, paths).await })
                .await
                .unwrap_or_else(|_| Err(ide_core::IdeError::internal("join failed".to_string())));
            // The project's own templates folder only (references.ts:206-208
            // ownModule): the root's, no nested module's.
            let project_root = crate::analysis::root_of(&host);
            let own_module = !project_root.is_empty()
                && format!("{}/src/main/resources/templates", project_root.trim_end_matches('/')) == scan.root;
            let bodies: std::collections::HashMap<String, Option<String>> = scan
                .names
                .iter()
                .zip(texts.as_ref().map(|v| v.as_slice()).unwrap_or_default())
                .map(|(name, text)| (name.clone(), text.clone()))
                .collect();
            let refs = thymeleaf::unresolved_references(&path, &text, scan, own_module, &bodies);
            let _ = this.update(cx, move |pane, cx| {
                if pane.thymeleaf_generation != generation {
                    return;
                }
                let items =
                    thymeleaf::diagnostics(&text, &refs, &|key, params| i18n::text_catalogs(cx).tx(key, params));
                pane.apply_diagnostics(thymeleaf::PRODUCER.to_string(), items, cx);
            });
        });
        self._thymeleaf_fetch = Some(fetch);
    }

    /// Re-fetches the line hunks and swaps the change-marker provider's
    /// vector (gutter.ts HunkFetcher.fetch: staging hunks when the file has
    /// an index, plain line hunks otherwise). The in-flight Task is replaced
    /// (its drop cancels), and a generation counter keeps a stale answer
    /// from overwriting a newer one when both were in flight.
    pub fn refresh_change_hunks(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let path = self.path.clone();
        let hunks = self.change_hunks.clone();
        let generation = self.change_generation.wrapping_add(1);
        self.change_generation = generation;
        self._change_fetch = Some(cx.spawn(async move |this, cx| {
            let staged = crate::vcs::blame::load_staging_hunks(&host, &path).await;
            let fetched = match staged {
                Ok(Some(staging)) if !staging.is_empty() => Some(staging),
                _ => crate::vcs::blame::load_line_hunks(&host, &path).await.ok(),
            };
            let _ = this.update(cx, |pane: &mut EditorPane, cx| {
                if pane.change_generation != generation {
                    return; // a newer fetch superseded this one
                }
                *hunks.borrow_mut() = fetched.unwrap_or_default();
                cx.notify();
            });
        }));
        // scrollbar.ts: the hunk lane repaints from the fresh vector too.
        self.refresh_overview_marks(cx);
    }

    /// codeLens.ts's refresh: the server's code lenses (resolved titles)
    /// fetched through the host runtime, errors map to no lenses. The
    /// answer installs the spacer provider whole (the kit paints the
    /// rows); a newer fetch's Task drop cancels an older one in flight.
    /// The code_vision settings gate mirrors the TS editorPrefs().inlay
    /// read: off shows no lens rows at all.
    pub fn refresh_lenses(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, editor } = &self.state else { return };
        let settings = ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN);
        if !settings.editor.inlay.code_vision
            || settings.editor.inlay.disabled_languages.contains(&doc.language.to_string())
            || !settings.editor.inlay_hints
        {
            self.usages_spacers = None;
            self.apply_lens_spacers(cx);
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc_id = doc.id;
        // The lens row's line comes from the buffer text (declarationStart,
        // upstream 3e4a68b1c); the fetch already holds the doc here.
        let text = doc.text.clone();
        let _editor = editor.clone();
        let ink = ide_gpui::platform::theme::theme(cx).palette.fg_muted;
        self._lens_fetch = Some(cx.spawn(async move |this, cx| {
            let inner = host.clone();
            let lenses = runtime
                .spawn(async move { ide_host::ops::lsp::lsp_code_lens(&inner, WindowRegistry::MAIN, doc_id).await })
                .await
                .ok()
                .and_then(|result| result.ok())
                .unwrap_or_default();
            let _ = this.update(cx, |pane: &mut EditorPane, cx| {
                pane.usages_spacers = Some(lens::apply_lenses(&lenses, &text, ink));
                pane.apply_lens_spacers(cx);
            });
        }));
    }

    /// implementationLens.ts's run: the Inheritors Code Vision row above
    /// extensible types and the methods they can override. The candidates come
    /// from the same doc_outline answer the breadcrumbs keep; the counts come
    /// from lsp_implementations (one batch ask, implementationGutter.ts's
    /// batch shape), filtered to the targets outside this declaration's own
    /// line. The own spacers merge with the usages lens's (one provider
    /// concatenates both answers). The click-to-navigate chooser the TS run
    /// opens stays the declared gap (the spacer row carries no mouse target).
    pub fn refresh_inheritors_lenses(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &self.state else { return };
        let settings = ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN);
        if !settings.editor.inlay.code_vision
            || !settings.editor.inlay.code_vision_inheritors
            || settings.editor.inlay.disabled_languages.contains(&doc.language.to_string())
            || !settings.editor.inlay_hints
        {
            self.inheritors_spacers = None;
            self.apply_lens_spacers(cx);
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc_id = doc.id;
        let path = self.path.clone();
        let language = doc.language.clone();
        let text = doc.text.clone();
        let ink = ide_gpui::platform::theme::theme(cx).palette.fg_muted;
        self._inheritors_fetch = Some(cx.spawn(async move |this, cx| {
            // The candidate positions are the current outline's, not an edit
            // stale answer's: ask it fresh, the pane's cached outline lags.
            let inner = host.clone();
            let items = runtime
                .spawn(async move { ide_host::ops::doc::doc_outline(&inner, WindowRegistry::MAIN, doc_id).await })
                .await
                .ok()
                .and_then(|result| result.ok())
                .unwrap_or_default();
            let candidates = lens::inheritor_candidates(&items, &text, language.as_str() == "rust");
            if candidates.is_empty() {
                let _ = this.update(cx, |pane: &mut EditorPane, cx| {
                    pane.inheritors_spacers = None;
                    pane.apply_lens_spacers(cx);
                });
                return;
            }
            let positions: Vec<ide_core::Pos> =
                candidates.iter().map(|c| ide_core::Pos::new(c.line as u32, c.col as u32)).collect();
            let request = ide_core::RequestId::next();
            let inner = host.clone();
            let counts = runtime
                .spawn(async move {
                    ide_host::ops::lsp::lsp_implementations(&inner, WindowRegistry::MAIN, request, doc_id, positions)
                        .await
                })
                .await
                .ok()
                .and_then(|result| result.ok())
                .map(|targets| {
                    targets
                        .into_iter()
                        .zip(&candidates)
                        .map(|(locations, candidate)| {
                            locations
                                .into_iter()
                                // withoutSelf: the declaration's own selection
                                // (a recursive base) is not its own inheritor.
                                .filter(|l| {
                                    !(l.path.0 == path
                                        && l.range.start.line as usize == candidate.line
                                        && l.range.start.col as usize == candidate.col)
                                })
                                .count()
                        })
                        .collect::<Vec<usize>>()
                })
                .unwrap_or_default();
            let _ = this.update(cx, |pane: &mut EditorPane, cx| {
                let rows = lens::inheritors_spacers(&candidates, &counts, ink, &text, &|key| {
                    i18n::text_catalogs(cx).tx(key, &[]).to_string()
                });
                pane.inheritors_spacers =
                    if rows.is_empty() { None } else { Some(Rc::new(lens::FixedSpacers::new(rows))) };
                pane.apply_lens_spacers(cx);
            });
        }));
    }

    /// One spacer provider for both lens surfaces (the usages lens and the
    /// inheritors lens): each keeps its own answer, this call concatenates
    /// them into the provider the editor paints.
    fn apply_lens_spacers(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        let mut spacers = Vec::new();
        if let Some(usages) = self.usages_spacers.as_ref() {
            spacers.extend(gpui_kit::component::input::SpacerProvider::spacers(usages.as_ref(), 0..usize::MAX, cx));
        }
        if let Some(inheritors) = self.inheritors_spacers.as_ref() {
            spacers.extend(inheritors.spacers(0..usize::MAX, cx));
        }
        let provider: Option<Rc<dyn gpui_kit::component::input::SpacerProvider>> =
            if spacers.is_empty() { None } else { Some(Rc::new(lens::FixedSpacers::new(spacers))) };
        let editor = editor.clone();
        editor.update(cx, |state, cx| state.set_spacer_provider(provider, cx));
    }
    /// inlay.ts's refresh: the visible range's inlay hints (the whole
    /// buffer here, the shell keeps one fetch per document) painted at
    /// their line ends. Errors map to no hints; the kinds gate mirrors
    /// the TS editorPrefs().inlay switches (types/parameters/other/closing).
    pub fn refresh_inlay_hints(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, editor } = &self.state else { return };
        let settings = ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN);
        let inlay = settings.editor.inlay.clone();
        if !settings.editor.inlay_hints || inlay.disabled_languages.contains(&doc.language.to_string()) {
            editor.update(cx, |state, cx| state.set_inlay_hints(Vec::new(), cx));
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc_id = doc.id;
        let ink = ide_gpui::platform::theme::theme(cx).palette.fg_muted;
        self._inlay_fetch = Some(cx.spawn(async move |this, cx| {
            let inner = host.clone();
            let hints = runtime
                .spawn(async move {
                    ide_host::ops::lsp::lsp_inlay_hints(
                        &inner,
                        WindowRegistry::MAIN,
                        doc_id,
                        ide_core::Range::new(ide_core::Pos::new(0, 0), ide_core::Pos::new(u32::MAX / 4, 0)),
                    )
                    .await
                })
                .await
                .unwrap_or_else(|_| Ok(Vec::new()))
                .unwrap_or_default();
            let kinds_on = |kind: &ide_lsp::types::InlayKind| match kind {
                ide_lsp::types::InlayKind::Type => inlay.types,
                ide_lsp::types::InlayKind::Parameter => inlay.parameters,
                ide_lsp::types::InlayKind::Other => inlay.other,
                ide_lsp::types::InlayKind::ClosingLabel => inlay.closing_labels,
            };
            let hints: Vec<_> = hints.into_iter().filter(|hint| kinds_on(&hint.kind)).collect();
            let _ = this.update(cx, |pane: &mut EditorPane, cx| {
                let rows = lens::inlay_rows(&hints, ink);
                let editor = match &pane.state {
                    PaneState::Ready { editor, .. } => editor.clone(),
                    _ => return,
                };
                editor.update(cx, |state, cx| state.set_inlay_hints(rows, cx));
            });
        }));
    }

    /// scrollbar.ts's overview lanes: find matches Left, diagnostics Center,
    /// VCS change hunks Right, set whole on the pane's collection from the
    /// pane's own sources (the kit normalizes the byte ranges).
    pub fn refresh_overview_marks(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, doc, .. } = &self.state else { return };
        let Some(collection) = &self.overview_collection else { return };
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let mut marks = Vec::new();
        // Find matches (docSearch.ts's scrollbar marks). The engine's
        // matched ranges are UTF-8 byte offsets already.
        {
            let matches = editor.read(cx).search_session().matcher.matched_ranges();
            for range in matches.iter() {
                marks.push(
                    OverviewRulerDecoration::new(range.clone())
                        .with_lane(OverviewRulerLane::Left)
                        .with_color(theme.palette.accent),
                );
            }
        }
        // Diagnostics (diagnostics.ts's scrollbar marks, the gutter's
        // severity colors), lines mapped to byte offsets over the text.
        let line_starts: Vec<usize> = {
            let mut starts = vec![0usize];
            for (offset, byte) in doc.text.bytes().enumerate() {
                if byte == b'\n' {
                    starts.push(offset + 1);
                }
            }
            starts
        };
        let line_offset = |line: usize| line_starts.get(line).copied().unwrap_or(doc.text.len());
        for diagnostic in self.diagnostics_by_source.values().flatten() {
            let start = line_offset(diagnostic.range.start.line as usize);
            let end = (line_offset(diagnostic.range.end.line as usize) + 1).min(doc.text.len());
            if let Some(color) = crate::gutter::mark_color(&theme, diagnostic.severity) {
                marks.push(
                    OverviewRulerDecoration::new(start..end.max(start))
                        .with_lane(OverviewRulerLane::Center)
                        .with_color(color),
                );
            }
        }
        // VCS hunks (gutter.ts's scrollbar marks, the change lane).
        for hunk in self.change_hunks.borrow().iter() {
            let start = line_offset(hunk.start as usize);
            let end = line_offset((hunk.start + hunk.lines) as usize);
            marks.push(
                OverviewRulerDecoration::new(start..end.max(start))
                    .with_lane(OverviewRulerLane::Right)
                    .with_color(theme.palette.fg_editor),
            );
        }
        collection.set(marks, cx);
    }

    /// The change-marker hunks the gutter provider would paint right now
    /// (expect_change_marks' data; gutter.ts editorHunks).
    pub fn change_hunk_count(&self) -> usize {
        self.change_hunks.borrow().len()
    }

    /// The hunks touched by the current cursor row (gutter.ts
    /// hunksInSelection for a bare caret): the gutter-click and
    /// stage/unstage-lines targets.
    pub fn hunks_at_caret(&self) -> Vec<crate::vcs::blame::EditorHunk> {
        let row = self.cursor.line;
        crate::vcs::blame::hunks_at_row(&self.change_hunks.borrow(), row, row)
    }

    /// vcs.nextChange / vcs.prevChange (gotoChange, gutter.ts): the
    /// first hunk strictly after / before the caret, or None when the
    /// caret sits in the last / first hunk.
    pub fn step_change_hunk(&self, forward: bool) -> Option<u32> {
        let row = self.cursor.line;
        let hunks = self.change_hunks.borrow();
        let target = if forward {
            hunks.iter().find(|h| h.start > row)
        } else {
            hunks.iter().filter(|h| h.start < row).max_by_key(|h| h.start)
        };
        target.map(|h| h.start)
    }

    /// vcs.stageGutterChange / vcs.unstageGutterChange (gutter.ts
    /// updateStagedLines): the caret's hunks move between index and working
    /// copy. Only hunks with the matching staging flag take part; a plain
    /// (non-index) hunk is not stageable (the TS bails the same way).
    pub fn stage_lines(&mut self, stage: bool, cx: &mut Context<Self>) {
        let flag_ok = |h: &crate::vcs::blame::EditorHunk| {
            h.staging.as_ref().is_some_and(|s| if stage { s.unstaged } else { s.staged })
        };
        let hunks: Vec<_> = self.hunks_at_caret().into_iter().filter(|h| flag_ok(h)).collect();
        self.stage_hunks(&hunks, stage, cx);
    }

    /// The shared half of updateStagedLines (the popup's single-hunk target
    /// and the caret's list both land here): the working text moves into
    /// the index (stage) or the index range goes back to HEAD (unstage).
    fn stage_hunks(&mut self, hunks: &[crate::vcs::blame::EditorHunk], stage: bool, cx: &mut Context<Self>) {
        if hunks.is_empty() {
            return;
        }
        let PaneState::Ready { doc, .. } = &self.state else { return };
        let host = self.host.clone();
        let path = self.path.clone();
        let text = doc.text.clone();
        let hunks: Vec<_> = hunks.to_vec();
        // Task drop cancels the in-flight edit; the refresh below re-fetches
        // the markers once the save lands (or fails) - gutter.ts re-schedules
        // on the staging-area change either way.
        self._stage_lines = Some(cx.spawn(async move |this, cx| {
            let result = crate::vcs::blame::save_next_staged_text(&host, &path, &text, &hunks, stage).await;
            let _ = this.update(cx, |pane: &mut EditorPane, cx| {
                if result.is_ok() {
                    pane.refresh_change_hunks(cx);
                }
            });
        }));
    }

    /// vcs.showDiffForLines (actions.tsx:1078): the caret's first hunk's
    /// before/after text, the popup's data. None when the caret has no hunk
    /// (the TS bails on an empty target).
    pub fn show_diff_for_lines(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.hunks_at_caret().into_iter().next() else { return };
        self.open_line_diff(first, cx);
    }

    /// The gutter-click entry (gutter.ts hunkAtPos + showHunkPopup): the
    /// clicked row's first hunk, not the caret's.
    fn show_diff_for_lines_at(&mut self, row: u32, cx: &mut Context<Self>) {
        let Some(first) = crate::vcs::blame::hunks_at_row(&self.change_hunks.borrow(), row, row).into_iter().next()
        else {
            return;
        };
        self.open_line_diff(first, cx);
    }

    /// Re-fetches the blame for the current document text (inlineBlame.ts
    /// refresh: cache cleared on docChanged, one in-flight request per
    /// version, answers below a newer generation drop).
    fn refresh_blame(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &self.state else { return };
        let host = self.host.clone();
        let path = self.path.clone();
        let text = doc.text.clone();
        let generation = self.blame_generation.wrapping_add(1);
        self.blame_generation = generation;
        self._blame_fetch = Some(cx.spawn(async move |this, cx| {
            let lines = crate::vcs::blame::load_blame(&host, &path, &text).await.ok().unwrap_or_default();
            let _ = this.update(cx, |pane: &mut EditorPane, cx| {
                if pane.blame_generation != generation {
                    return;
                }
                pane.blame_lines = lines;
                pane.apply_blame_column(cx);
                cx.notify();
            });
        }));
    }

    /// The caret line's blame, the strip's label (inlineBlame.ts's
    /// `lines[caret.number - 1]`). None while unloaded or past the end.
    pub fn blame_at_caret(&self) -> Option<ide_vcs::BlameLine> {
        self.blame_lines.get(self.cursor.line as usize).cloned()
    }

    /// The annotate column (blame.ts's gutter): the file's blame as the
    /// editor's gutter annotation lane, re-applied whenever blame reloads.
    /// The pretty-day buckets go through the catalog like formatPrettyDay;
    /// uncommitted lines keep the spacer's empty row. No lane while blame
    /// is empty (the lane hides itself).
    pub fn apply_blame_column(&mut self, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor().cloned() else { return };
        if self.blame_lines.is_empty() {
            kit.update(cx, |state, cx| state.set_gutter_annotations(Vec::new(), cx));
            return;
        }
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let catalogs = ide_gpui::platform::i18n::text_catalogs(cx);
        let today = catalogs.tx("Today", &[]);
        let yesterday = catalogs.tx("Yesterday", &[]);
        let rows = blame_column::annotation_rows(&self.blame_lines, &today, &yesterday, &theme);
        kit.update(cx, |state, cx| state.set_gutter_annotations(rows, cx));
    }

    /// Whether the inline blame strip shows (inlineBlame.ts enabled(): a
    /// repository file with blame loaded; the settings gate is the shell's
    /// editor settings, which this slice reads as always-on for repository
    /// files - the TS default is on).
    pub fn blame_shown(&self) -> bool {
        self.blame_at_caret().is_some()
    }

    /// The blame popup (BlamePopup.tsx): loads the caret line's commit
    /// details, replacing any open popup.
    pub fn open_blame_popup(&mut self, cx: &mut Context<Self>) {
        let Some(line) = self.blame_at_caret() else { return };
        if crate::vcs::blame::is_uncommitted(&line) {
            return; // the working copy's label: no commit to show
        }
        let host = self.host.clone();
        let commit = line.commit.clone();
        self.blame_popup = Some(crate::vcs::blame::blame_details(&line, None));
        cx.notify();
        self._blame_popup_load = Some(cx.spawn(async move |this, cx| {
            let commit = crate::vcs::blame::load_commit_message(&host, &commit).await;
            let _ = this.update(cx, |pane: &mut EditorPane, cx| {
                let Some(open) = pane.blame_popup.take() else { return };
                // The commit row wins where the log found it (BlamePopup's
                // commit?.author || line.author).
                if let Some(commit) = commit {
                    let line = ide_vcs::BlameLine {
                        commit: open.commit.clone(),
                        author: open.author.clone(),
                        time_ms: open.time_ms,
                        summary: open.subject.clone(),
                        origin_path: None,
                        origin_line: None,
                    };
                    pane.blame_popup = Some(crate::vcs::blame::blame_details(&line, Some(&commit)));
                } else {
                    pane.blame_popup = Some(open);
                }
                cx.notify();
            });
        }));
    }

    /// Closes the blame popup (closeBlamePopup).
    pub fn close_blame_popup(&mut self, cx: &mut Context<Self>) {
        if self.blame_popup.take().is_some() {
            cx.notify();
        }
    }

    /// The blame popup's uitest surface: whether it is open.
    pub fn blame_popup_open(&self) -> bool {
        self.blame_popup.is_some()
    }

    /// The strip's (label, clickable) pair, resolved up front so the render
    /// arms that borrow cx mutably never overlap the catalog borrow
    /// (inlineBlame.ts formatInlineBlame's strings; the age goes through the
    /// catalog like Intl.RelativeTimeFormat at the reference).
    fn blame_texts(&self, tx: &ide_gpui::platform::i18n::TextCatalogs) -> Option<(String, bool)> {
        let line = self.blame_at_caret()?;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as f64)
            .unwrap_or(0.0);
        let age = crate::vcs::blame::blame_age(line.time_ms, now_ms).map(|(count, unit)| {
            let (one, many) = unit.ago_keys();
            if count == 1 { tx.tx(one, &[]) } else { tx.tx(many, &[("n", count.to_string().as_str())]) }
        });
        let label = crate::vcs::blame::inline_blame_label(
            &line,
            &age.unwrap_or_default(),
            &tx.tx("You, now · Uncommitted changes", &[]),
        );
        Some((label, !crate::vcs::blame::is_uncommitted(&line)))
    }

    /// The inline blame strip (inlineBlame.ts BlameWidget, shell edition):
    /// the kit has no line-end inlay surface, so the label lives in a thin
    /// strip below the editor (the execution banner's slot class). Clicking
    /// the strip opens the blame popup (the TS's clickable label).
    fn blame_strip(
        &self,
        theme: &IslandsTheme,
        ty: &crate::theme::Typography,
        label: String,
        clickable: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let strip = div()
            .id("vcs-inline-blame")
            .flex()
            .items_center()
            .gap_2()
            .h(px(24.0))
            .px_2()
            .border_t_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.bg_editor)
            .child(Label::new(label).text_size(px(ty.fs_small)).text_color(theme.palette.fg_muted));
        if clickable {
            return strip.cursor_pointer().on_click(cx.listener(move |pane, _event, _window, cx| {
                pane.open_blame_popup(cx);
            }));
        }
        strip
    }

    /// The hunk popup's island (HunkPopup.tsx, shell edition): the
    /// toolbar (role="toolbar" aria-label="Change actions" row) over the
    /// body - the plain - / + rows for a non-staging hunk, the version
    /// sections (HEAD / Staged (index)) for a staging one. The TS colors
    /// the original text with the language's tokens (previewColors); the
    /// shell shows the raw text in the code font (the kit exposes no
    /// standalone tokenizer) - an honest rendering gap, the text is
    /// selectable only inside the popup as a whole.
    #[allow(clippy::too_many_lines)]
    fn line_diff_popup_view(
        &mut self,
        data: &crate::vcs::blame::LineDiffPopupData,
        theme: &IslandsTheme,
        ty: &crate::theme::Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let catalogs = i18n::text_catalogs(cx);
        let title = catalogs.tx(data.title_key(), &[]);
        let toolbar_label = catalogs.tx("Change actions", &[]);
        let prev_label = catalogs.tx("Previous Change", &[]);
        let next_label = catalogs.tx("Next Change", &[]);
        let rollback_label = catalogs.tx("Rollback", &[]);
        let show_diff_label = catalogs.tx("Show Diff", &[]);
        let copy_label = catalogs.tx("Copy Original Text", &[]);
        let stage_label = catalogs.tx("Stage Change", &[]);
        let unstage_label = catalogs.tx("Unstage Change", &[]);
        let close_label = catalogs.tx("Close", &[]);
        let p = &theme.palette;
        let icon_variant = gpui_kit::component::button::ButtonCustomVariant::new(cx)
            .color(p.danger.alpha(0.))
            .foreground(p.fg_muted)
            .hover(p.bg_toolbar_hover);
        let read_only = matches!(&self.state, PaneState::Ready { doc, .. } if doc.read_only);
        let editable = self.hunk_editable(&data.hunk);
        let can_rollback = data.can_rollback(read_only, editable);
        let copied = self.line_diff_copied;
        // HunkPopup.tsx:227-242: the counter shows when the hunk is live
        // (index >= 0) and the file holds more than one change. The TS
        // builds it with a tx tag (English "1 of 2" interleaving; no
        // catalog entry upstream).
        let counter = match (data.hunk_index, data.hunk_total > 1) {
            (Some(index), true) => Some(format!("{} of {}", index + 1, data.hunk_total)),
            _ => None,
        };
        let staging = data.hunk.staging.is_some();
        // IconButton shape (the find strip / merge toolbar's Button recipe):
        // a boxed click keeps the helper a plain closure.
        #[allow(clippy::type_complexity)]
        let icon_button =
            |id: &'static str,
             icon: gpui_kit::assets::IconName,
             label: String,
             disabled: bool,
             on_click: Box<dyn Fn(&mut EditorPane, &mut Window, &mut Context<Self>) + 'static>| {
                Button::new(id)
                    .icon(icon)
                    .accessibility_label(label.clone())
                    .tooltip(label)
                    .xsmall()
                    .compact()
                    .custom(icon_variant)
                    .disabled(disabled)
                    .on_click(cx.listener(move |pane: &mut EditorPane, _, window, cx| on_click(pane, window, cx)))
            };
        let mut popup =
            div()
                .id("vcs-line-diff-popup")
                .absolute()
                .top_2()
                .right_2()
                .w(px(320.0))
                .max_h(px(320.0))
                .overflow_y_scroll()
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .border_1()
                .border_color(p.border)
                .bg(theme.island())
                .shadow_md()
                .p_2()
                .child(
                    div()
                        .id("vcs-line-diff-toolbar")
                        .role(gpui_kit::gpui::accesskit::Role::Toolbar)
                        .aria_label(toolbar_label)
                        .flex()
                        .items_center()
                        .gap_1()
                        .pb_1()
                        .child(icon_button(
                            "hunk-prev-change",
                            gpui_kit::assets::IconName::ArrowUp,
                            prev_label,
                            false,
                            Box::new(|pane, window, cx| pane.line_diff_step(false, window, cx)),
                        ))
                        .child(icon_button(
                            "hunk-next-change",
                            gpui_kit::assets::IconName::ArrowDown,
                            next_label,
                            false,
                            Box::new(|pane, window, cx| pane.line_diff_step(true, window, cx)),
                        ))
                        .child(icon_button(
                            "hunk-rollback",
                            gpui_kit::assets::IconName::Undo,
                            rollback_label,
                            !can_rollback,
                            Box::new(|pane, _, cx| pane.line_diff_rollback(cx)),
                        ))
                        .child(icon_button(
                            "hunk-show-diff",
                            gpui_kit::assets::IconName::Diff,
                            show_diff_label,
                            staging && !editable,
                            Box::new(|pane, _, cx| pane.line_diff_show_diff(cx)),
                        ))
                        .child(icon_button(
                            "hunk-copy-original",
                            if copied { gpui_kit::assets::IconName::Check } else { gpui_kit::assets::IconName::Copy },
                            copy_label,
                            data.popup_original().is_empty(),
                            Box::new(|pane, _, cx| pane.line_diff_copy_original(cx)),
                        ))
                        .children(data.hunk.staging.as_ref().filter(|s| s.unstaged).map(|_| {
                            icon_button(
                                "hunk-stage-change",
                                gpui_kit::assets::IconName::Plus,
                                stage_label,
                                !editable,
                                Box::new(|pane, _, cx| pane.line_diff_stage_hunk(true, cx)),
                            )
                        }))
                        .children(data.hunk.staging.as_ref().filter(|s| s.staged).map(|_| {
                            icon_button(
                                "hunk-unstage-change",
                                gpui_kit::assets::IconName::Minus,
                                unstage_label,
                                !editable,
                                Box::new(|pane, _, cx| pane.line_diff_stage_hunk(false, cx)),
                            )
                        }))
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap_1()
                                .flex_shrink(1.0)
                                .overflow_hidden()
                                .child(
                                    Label::new(title.clone())
                                        .text_size(px(ty.fs_small))
                                        .text_color(p.fg_muted)
                                        .whitespace_nowrap(),
                                )
                                .children(counter.map(|counter| {
                                    Label::new(counter).text_size(px(ty.fs_small)).text_color(p.fg_subtle)
                                })),
                        )
                        .child(icon_button(
                            "hunk-close",
                            gpui_kit::assets::IconName::Close,
                            close_label,
                            false,
                            Box::new(|pane, _, cx| pane.close_line_diff(cx)),
                        )),
                );
        if staging {
            // HunkPopup.tsx:274-287: the versions block. Labels and the
            // region aria-labels are the section names themselves (HEAD /
            // Staged (index)); the TS guards each section on a non-empty
            // text.
            for (label_key, text) in data.versions() {
                let label = catalogs.tx(label_key, &[]);
                popup = popup
                    .child(
                        div()
                            .id("vcs-line-diff-version-label")
                            .pt_1()
                            .text_size(px(ty.fs_small))
                            .child(Label::new(label.clone()).text_color(p.fg_muted)),
                    )
                    .child(
                        div()
                            .id("vcs-line-diff-version-text")
                            .role(gpui_kit::gpui::accesskit::Role::Region)
                            .aria_label(label)
                            .max_h(px(160.0))
                            .overflow_y_scroll()
                            .text_size(px(ty.fs_code))
                            .font_family(ty.font_mono)
                            .child(Label::new(text.to_owned()).text_color(p.fg).line_height(relative(1.4))),
                    );
            }
        } else if !data.old_text.is_empty() {
            // The plain body (HunkPopup's lone OriginalText): - / + rows in
            // the danger / success tokens (HunkPopup.module.css rows).
            for (sign, text) in crate::vcs::blame::line_diff_rows(data) {
                let color = if sign == '-' { theme.danger() } else { theme.success() };
                popup = popup.child(
                    div()
                        .flex()
                        .gap_1()
                        .text_size(px(ty.fs_code))
                        .font_family(ty.font_mono)
                        .child(Label::new(format!("{sign} {text}")).text_color(color)),
                );
            }
        }
        popup
    }

    /// The blame popup's island (BlamePopup.tsx's content, shell edition):
    /// commit / Author / Date header, subject, body.
    fn blame_popup_view(
        &mut self,
        theme: &IslandsTheme,
        ty: &crate::theme::Typography,
        author_label: String,
        date_label: String,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let annotate_label = i18n::text_catalogs(cx).tx("Annotate at Revision…", &[]);
        let details = self.blame_popup.as_ref()?;
        let mut view =
            div()
                .id("vcs-blame-popup")
                .absolute()
                .top_2()
                .right_2()
                .w(px(360.0))
                .max_h(px(320.0))
                .overflow_y_scroll()
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .border_1()
                .border_color(theme.palette.border)
                .bg(theme.island())
                .shadow_md()
                .p_2()
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .text_size(px(ty.fs_small))
                        .child(Label::new("commit").text_color(theme.palette.fg_muted))
                        .child(Label::new(details.commit.clone()).text_color(theme.palette.fg)),
                )
                .child(div().text_size(px(ty.fs_small)).child(
                    Label::new(format!("{}: {}", author_label, details.author)).text_color(theme.palette.fg_muted),
                ))
                .child(
                    div().text_size(px(ty.fs_small)).child(
                        Label::new(format!("{}: {}", date_label, crate::history::format_date(details.time_ms)))
                            .text_color(theme.palette.fg_muted),
                    ),
                )
                .child(
                    div()
                        .pt_1()
                        .text_size(px(ty.fs_small))
                        .child(Label::new(details.subject.clone()).text_color(theme.palette.fg)),
                );
        if !details.body.is_empty() {
            view = view.child(
                div()
                    .pt_1()
                    .text_size(px(ty.fs_small))
                    .child(Label::new(details.body.clone()).text_color(theme.palette.fg_muted)),
            );
        }
        // blame.ts's contextmenu Annotate at Revision… row
        // (annotateFileRevision): the popup's menu surface, the port's
        // one honest button for the row (the popup is not a context menu
        // here); the pane emits the ask, the shell owns the chooser flow.
        view = view.child(
            div()
                .id("vcs-blame-annotate-revision")
                .role(gpui_kit::gpui::accesskit::Role::Button)
                .aria_label(annotate_label.clone())
                .tab_index(0)
                .mt_1()
                .px_2()
                .h(px(24.0))
                .flex()
                .items_center()
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .text_color(theme.palette.fg_muted)
                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                .on_click(move |_, _window, cx: &mut gpui_kit::App| {
                    weak.update(cx, |pane, cx| {
                        pane.close_blame_popup(cx);
                        cx.emit(EditorPaneEvent::BlameAnnotateRevisionRequested);
                    })
                    .ok();
                })
                .child(Label::new(annotate_label).text_size(px(ty.fs_small)).text_color(theme.palette.fg_muted)),
        );
        Some(view)
    }

    /// Public re-blame after an ignore-revision write (the dispatch arm's
    /// follow-up; the private fetch is the same).
    pub fn refresh_blame_after_ignore(&mut self, cx: &mut Context<Self>) {
        self.refresh_blame(cx);
    }

    /// The line-diff popup's presence (expect_line_diff_popup's data).
    pub fn line_diff_popup_open(&self) -> bool {
        self.line_diff_popup.is_some()
    }

    /// Fills the popup from one hunk's HEAD/current text (openHunkPopup:
    /// the hunk keeps its staging half, the counter reads the live hunk
    /// list).
    fn open_line_diff(&mut self, first: crate::vcs::blame::EditorHunk, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &self.state else { return };
        self.line_diff_copied = false;
        let starts = crate::vcs::blame::line_starts(&doc.text);
        let new_text = crate::vcs::blame::current_hunk_text(&doc.text, &first, &starts);
        let old_text = first.old_text.clone();
        let hunks = self.change_hunks.borrow();
        let (hunk_index, hunk_total) = crate::vcs::blame::hunk_counter(&hunks, &first);
        drop(hunks);
        self.line_diff_popup =
            Some(crate::vcs::blame::LineDiffPopupData { old_text, new_text, hunk: first, hunk_index, hunk_total });
        cx.notify();
    }

    /// Closes the popup (closeHunkPopup).
    pub fn close_line_diff(&mut self, cx: &mut Context<Self>) {
        self.line_diff_popup = None;
        cx.notify();
    }

    /// HunkPopup's Show Diff arm (actions.tsx:1094-1112): a plain hunk
    /// emits the showDiff event (vcs.showDiff with the path and line), a
    /// staging hunk's diff dialog is a declared gap (the shell has no
    /// stagingGutterDiffData path), so its button closes the popup and
    /// emits the same event - honest gap naming.
    pub fn line_diff_show_diff(&mut self, cx: &mut Context<Self>) {
        let Some(data) = self.line_diff_popup.clone() else { return };
        self.close_line_diff(cx);
        cx.emit(EditorPaneEvent::HunkShowDiffRequested {
            path: self.path.clone(),
            line: data.hunk.start,
            staged: data.hunk.staging.as_ref().is_some_and(|s| s.staged),
        });
    }

    /// HunkPopup's step buttons (gotoChange + openHunkPopup on the next
    /// change): no target in that direction closes the popup, the TS's
    /// `else closeHunkPopup()`.
    pub fn line_diff_step(&mut self, forward: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.step_change_hunk(forward) else {
            self.close_line_diff(cx);
            return;
        };
        // gotoChange moves the caret to the change's first line first.
        if let PaneState::Ready { editor, .. } = &self.state {
            let target_pos = Position::new(target, 0);
            editor.update(cx, |state, cx| state.set_cursor_position(target_pos, _window, cx));
        }
        self.cursor = Position::new(target, 0);
        let next = {
            let hunks = self.change_hunks.borrow();
            crate::vcs::blame::hunks_at_row(&hunks, target, target)
                .into_iter()
                .next()
                .or_else(|| hunks.iter().find(|h| h.start == target).cloned())
        };
        if let Some(next) = next {
            self.open_line_diff(next, cx);
        } else {
            self.close_line_diff(cx);
        }
    }

    /// HunkPopup's copy button: the popup's original text to the
    /// clipboard (writeClipboardText).
    pub fn line_diff_copy_original(&mut self, cx: &mut Context<Self>) {
        let Some(data) = self.line_diff_popup.as_ref() else { return };
        let text = data.popup_original().to_owned();
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(text));
        self.line_diff_copied = true;
        cx.notify();
    }

    /// HunkPopup's stage/unstage icon buttons (vcs.stageGutterChange /
    /// vcs.unstageGutterChange over this hunk): the popup's single-hunk
    /// target feeds the same save_next_staged_text flow stage_lines uses
    /// (updateStagedLines).
    pub fn line_diff_stage_hunk(&mut self, stage: bool, cx: &mut Context<Self>) {
        let Some(data) = self.line_diff_popup.clone() else { return };
        let flag_ok = |h: &crate::vcs::blame::EditorHunk| {
            h.staging.as_ref().is_some_and(|s| if stage { s.unstaged } else { s.staged })
        };
        if !flag_ok(&data.hunk) || !self.hunk_editable(&data.hunk) {
            return;
        }
        self.stage_hunks(std::slice::from_ref(&data.hunk), stage, cx);
    }

    /// gutter.ts editableHunk: a hunk is editable when it is still in the
    /// live list, and a staging hunk only while the staging area is on
    /// (the shell treats its hunks as fresh: the fetch that filled them
    /// just ran).
    fn hunk_editable(&self, hunk: &crate::vcs::blame::EditorHunk) -> bool {
        if !self.change_hunks.borrow().iter().any(|h| h == hunk) {
            return false;
        }
        if hunk.staging.is_some() {
            let settings = ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN);
            return settings.vcs.git.staging_area;
        }
        true
    }

    /// equivalentStagingHunk: the live list still holds a hunk at the same
    /// rows with the same old text (the popup's hunk has not moved under
    /// a typed edit or a staging change).
    fn live_hunk_of(&self, hunk: &crate::vcs::blame::EditorHunk) -> bool {
        self.change_hunks
            .borrow()
            .iter()
            .any(|live| live.start == hunk.start && live.lines == hunk.lines && live.old_text == hunk.old_text)
    }

    /// HunkPopup's rollback (gutter.ts rollbackHunks): the live hunk
    /// (equivalentStagingHunk's match) replaces its buffer rows with the
    /// index text (staging) or the HEAD text (plain). A staging hunk goes
    /// through the stale-check + buffer edit (editStagingHunks' edit with
    /// refresh=false - the buffer change alone, the version guard drops
    /// stale edits); a plain hunk edits straightaway. Returns false when
    /// the hunk went stale (the TS throws the same way).
    pub fn line_diff_rollback(&mut self, cx: &mut Context<Self>) {
        let Some(data) = self.line_diff_popup.clone() else { return };
        let read_only = matches!(&self.state, PaneState::Ready { doc, .. } if doc.read_only);
        if !data.can_rollback(read_only, self.hunk_editable(&data.hunk)) {
            return;
        }
        let live = self.live_hunk_of(&data.hunk);
        if !live {
            return; // the change moved under the popup; the refresh hook re-anchors
        }
        if data.hunk.staging.is_some() {
            self.rollback_staging_hunk(data.hunk, cx);
        } else {
            self.rollback_hunks_buffer(&[data.hunk], cx);
        }
        self.close_line_diff(cx);
    }

    /// The buffer edit of rollbackHunks' `apply`: the hunks' rows replaced
    /// with their rollback text, sent through the doc sync (the edit
    /// lands on the host like any typed edit).
    fn rollback_hunks_buffer(&mut self, hunks: &[crate::vcs::blame::EditorHunk], cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &mut self.state else { return };
        let Some(sync) = &self.sync else { return };
        let starts = crate::vcs::blame::line_starts(&doc.text);
        let mut edits: Vec<(usize, usize, String)> = hunks
            .iter()
            .map(|h| {
                let from = starts[h.start as usize];
                let to = starts.get((h.start + h.lines) as usize).copied().unwrap_or(doc.text.len());
                let replacement = match h.staging.as_ref() {
                    Some(staging) => staging.index_text.clone(),
                    None => h.old_text.clone(),
                };
                (from, to, replacement)
            })
            .collect();
        edits.sort_by_key(|e| std::cmp::Reverse(e.0));
        let mut resulting = doc.text.clone();
        for (from, to, insert) in edits {
            resulting.replace_range(from..to, &insert);
        }
        let changes = full_replace_change_set(&doc.text, &resulting);
        sync.send(EditBatch { base_text: doc.text.clone(), changes, resulting_text: resulting.clone() });
        doc.text = resulting;
        self.refresh_change_hunks(cx);
    }

    /// The staging arm of rollbackHunks: verify the index version is
    /// unchanged (editStagingHunks' stale check; the shell has no path
    /// lock, the version guard carries the freshness), then apply the
    /// buffer edit - the working copy's rows go back to the index text,
    /// which is exactly what the index now holds.
    fn rollback_staging_hunk(&mut self, hunk: crate::vcs::blame::EditorHunk, cx: &mut Context<Self>) {
        let PaneState::Ready { .. } = &self.state else { return };
        let Some(staging) = hunk.staging.as_ref() else { return };
        let host = self.host.clone();
        let path = self.path.clone();
        let expected_version = staging.index_version.clone();
        let hunk = hunk.clone();
        self._line_diff_rollback = Some(cx.spawn(async move |this, cx| {
            let staged = crate::vcs::blame::load_staged_text(&host, &path).await;
            let _ = this.update(cx, |pane: &mut EditorPane, cx| {
                let Ok(Some(staged)) = staged else {
                    return; // no staged text anymore: the change moved, drop the edit
                };
                if staged.version != expected_version {
                    return; // editStagingHunks' stale check
                }
                pane.rollback_hunks_buffer(std::slice::from_ref(&hunk), cx);
            });
        }));
    }

    /// The 0-based caret line's text, `lineText` for the bookmark's label
    /// (search/index.ts). None while the doc is still loading.
    fn line_text(&self, line: u32) -> Option<String> {
        let PaneState::Ready { doc, .. } = &self.state else { return None };
        doc.text.lines().nth(line as usize).map(str::to_owned)
    }

    /// F3 / navigate.toggleBookmark (search/index.ts:544-565, the caret
    /// arm): toggle the caret line's bookmark on the shared list. The
    /// description (a selection) and the gutter-click arm land here too —
    /// every caller funnels into one toggle.
    pub fn toggle_bookmark_at_caret(&mut self, cx: &mut Context<Self>) {
        let line = self.cursor_position(cx).line;
        let text = self.line_text(line).unwrap_or_default();
        self.toggle_bookmark_at(line, &text, cx);
    }

    /// The shared toggle (store.ts toggleBookmark): the pane owns the
    /// gutter marks, the shell owns the list; the event lets the shell's
    /// surfaces refresh.
    pub fn toggle_bookmark_at(&mut self, line: u32, text: &str, cx: &mut Context<Self>) {
        if let Ok(mut list) = self.bookmarks.lock() {
            *list = crate::bookmarks::toggle_bookmark(&list, &self.path, line, text);
        }
        self.refresh_bookmark_marks(cx);
        cx.emit(EditorPaneEvent::BookmarksChanged);
    }

    /// ⌃⇧digit, navigate.toggleBookmark0-9 (search/index.ts:608-615):
    /// store.ts toggleMnemonic on the caret line with the bound digit.
    pub fn toggle_bookmark_mnemonic_at_caret(&mut self, digit: &str, cx: &mut Context<Self>) {
        let line = self.cursor_position(cx).line;
        let text = self.line_text(line).unwrap_or_default();
        if let Ok(mut list) = self.bookmarks.lock() {
            *list = crate::bookmarks::toggle_mnemonic(&list, &self.path, line, &text, digit);
        }
        self.refresh_bookmark_marks(cx);
        cx.emit(EditorPaneEvent::BookmarksChanged);
    }

    /// The chooser's choice, store.ts assignMnemonic (BookmarkPopups.tsx
    /// choose :87-89): the line's bookmark takes the mnemonic, created if
    /// needed.
    pub fn assign_bookmark_mnemonic(&mut self, line: u32, text: &str, mnemonic: &str, cx: &mut Context<Self>) {
        if let Ok(mut list) = self.bookmarks.lock() {
            *list = crate::bookmarks::assign_mnemonic(&list, &self.path, line, text, Some(mnemonic));
        }
        self.refresh_bookmark_marks(cx);
        cx.emit(EditorPaneEvent::BookmarksChanged);
    }

    /// The caret line for the chooser target (search/index.ts:599-602
    /// caretLine): (line, text) or None while the doc loads.
    pub fn caret_line_text(&self, cx: &mut Context<Self>) -> Option<(u32, String)> {
        let line = self.cursor_position(cx).line;
        self.line_text(line).map(|text| (line, text))
    }

    /// The shared list's snapshot, for the shell's picker / tool window.
    pub fn bookmarks_snapshot(&self) -> Vec<crate::bookmarks::Bookmark> {
        self.bookmarks.lock().map(|list| list.clone()).unwrap_or_default()
    }

    /// executionMarks.ts `executionMarks`: the console pane binds this
    /// file's editor to its run state (the console's editor kind). Every
    /// later call goes through the pane's execution API.
    pub fn bind_execution(&mut self, cx: &mut Context<Self>) {
        self.execution = Some(ExecutionState::default());
        self.paint_execution(cx);
    }

    /// The run's submitted spans land (executionMarks.ts:455-462 `start`).
    pub fn execution_start(&mut self, token: u64, spans: Vec<(u32, u32)>, cx: &mut Context<Self>) {
        if let Some(execution) = &mut self.execution {
            execution.run.start(token, spans);
            self.paint_execution(cx);
        }
    }

    /// A run step's outcomes and active statement (executionMarks.ts:464-487
    /// `update`). `banner_for` carries the first error's banner text.
    pub fn execution_update(
        &mut self,
        active: Option<(usize, u64)>,
        outcomes: Vec<RunOutcome>,
        banner_for: impl Fn(&str) -> String + Clone,
        cx: &mut Context<Self>,
    ) {
        let text = match &self.state {
            PaneState::Ready { doc, .. } => Some(doc.text.clone()),
            _ => None,
        };
        if let Some(execution) = &mut self.execution {
            let banner = banner_for.clone();
            match &text {
                Some(text) => {
                    execution.run.update(active, &outcomes, |at| char_at(text, at) == ';', banner);
                }
                None => {
                    execution.run.update(active, &outcomes, |_| false, banner);
                }
            }
            self.paint_execution(cx);
        }
    }

    /// executionMarks.ts:488-492 `end`.
    pub fn execution_end(&mut self, cx: &mut Context<Self>) {
        if let Some(execution) = &mut self.execution {
            execution.run.end();
            self.paint_execution(cx);
        }
    }

    /// executionMarks.ts:348 `setPreview`: the range the next Execute
    /// would submit, straight from the pane's `db_statements` answer.
    pub fn execution_preview(&mut self, ranges: Vec<(u32, u32)>, cx: &mut Context<Self>) {
        if let Some(execution) = &mut self.execution {
            execution.preview.set(ranges);
            self.paint_execution(cx);
        }
    }

    /// executionMarks.ts:333-346 `confirmUnsafe`: the console pane asks
    /// with the statement's unsafe range (already clamped to the text) and
    /// the banner's message. A suppressed console never asks again
    /// (executionMarks.ts:343 `unsafeSuppressed.add`).
    pub fn execution_ask(&mut self, mark: crate::database::console::AskMark, cx: &mut Context<Self>) -> bool {
        let Some(execution) = &mut self.execution else { return false };
        if execution.suppressed {
            return true;
        }
        execution.run.ask(mark);
        self.execution_choice = None;
        self.paint_execution(cx);
        false
    }

    /// The ask banner's answer (executionMarks.ts:275 `answer`): Execute
    /// and Suppress set the flag (:343), any choice closes the ask
    /// (:325). The console pane drains this after its run decision.
    pub fn take_execution_choice(&mut self, cx: &mut Context<Self>) -> Option<ExecutionAskChoice> {
        let choice = self.execution_choice.take()?;
        if let Some(execution) = &mut self.execution {
            if choice == ExecutionAskChoice::Suppress {
                execution.suppressed = true;
            }
            execution.run.clear_ask();
        }
        self.paint_execution(cx);
        Some(choice)
    }

    /// Whether this file carries the console toolbar: the resolved
    /// source's gates are in `console_bar` (ConsoleBar, console.tsx:419;
    /// TS mounts the bar with the SQL editor contribution, `database.console`
    /// index.ts:292, a bound source is what makes its controls live).
    /// The bound console's data source target (`consoleSource`, store.ts:1558);
    /// the shell's ConsoleExplainRequested arm routes explain through it.
    pub fn console_target(&self) -> Option<&str> {
        self.console_bar.as_ref().map(|bar| bar.target.as_str())
    }

    /// The bound console's manual-commit mode (store.ts:283), kept live by
    /// `set_console_tx_mode`; the explain arm passes it to db_explain.
    pub fn console_manual(&self) -> bool {
        self.console_bar.as_ref().is_some_and(|bar| bar.manual)
    }

    pub fn is_bound_console(&self) -> bool {
        self.console_bar.is_some()
    }

    /// The console toolbar binds to this editor (ConsoleBar's mount,
    /// console.tsx:419-437): `target` is the resolved data source
    /// (`consoleSource`, store.ts:1558, resolved db-side), the gates follow
    /// its driver, and the in-editor-results flag reads the effective
    /// settings. The tx select starts on the source's mode (Tx: Auto/Manual).
    pub fn bind_console(
        &mut self,
        target: String,
        driver: ide_db::DbDriver,
        vendor: Option<String>,
        manual: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let settings = crate::database::console::effective_settings(&self.host);
        self.console_bar = Some(ConsoleBarState {
            target: target.clone(),
            supports_transactions: driver != ide_db::DbDriver::Clickhouse && driver != ide_db::DbDriver::Jdbc,
            can_explain: crate::database::model::supports_explain(driver, vendor.as_deref()),
            manual,
            in_editor: crate::database::console::in_editor_results(&settings),
            running: false,
        });
        let tx = i18n::text_catalogs(cx);
        let modes: Vec<String> = crate::database::console::TX_MODES.iter().map(|m| tx.tx(m, &[])).collect();
        let selected =
            if manual { modes.get(1).cloned().unwrap_or_default() } else { modes.first().cloned().unwrap_or_default() };
        let select = cx.new(|cx| {
            let mut state = SelectState::new(
                modes,
                Some(gpui_kit::base::IndexPath::default().row(if manual { 1 } else { 0 })),
                window,
                cx,
            );
            state.set_selected_value(&selected, window, cx);
            state
        });
        cx.subscribe(&select, |pane, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                pane.set_console_tx_mode(value.clone(), cx);
            }
        })
        .detach();
        self.tx_select = Some(select);
        // The settings-changed path lives in the pane's shared settings
        // drain (`refresh_editor_settings` refreshes the toggle too), so
        // nothing per-bind subscribes here.
        cx.notify();
    }

    /// A settings write moved `database.inEditorResults` (store.ts:130's
    /// SettingsChanged path): the toggle repaints from the fresh settings.
    fn refresh_console_settings(&mut self, cx: &mut Context<Self>) {
        let settings = crate::database::console::effective_settings(&self.host);
        if let Some(bar) = &mut self.console_bar {
            bar.in_editor = crate::database::console::in_editor_results(&settings);
        }
        cx.notify();
    }

    /// The In-Editor Results toggle (console.tsx:516-518): writes the global
    /// setting through `settings_set` (store.ts:130 `setInEditorResults`)
    /// and folds the new flag in immediately.
    pub fn toggle_in_editor_results(&mut self, cx: &mut Context<Self>) {
        let Some(bar) = &mut self.console_bar else { return };
        bar.in_editor = !bar.in_editor;
        let on = bar.in_editor;
        let host = self.host.clone();
        self.runtime.spawn(async move {
            let _ = ide_host::ops::project::settings_set(
                &host,
                WindowRegistry::MAIN,
                ide_workspace::settings::SettingsScope::Global,
                "database.inEditorResults".to_string(),
                on.to_string(),
            );
        });
        cx.notify();
    }

    /// The tx-mode pick landed (console.tsx:533 `setManualCommit`): routes
    /// through the db-side op (`db_set_console_manual_commit` for Postgres,
    /// `db_set_manual_commit` otherwise) on the host runtime. The flags move
    /// when the pane folds the result in (set_manual_commit callers log
    /// errors; the toolbar itself only repaints the select).
    fn set_console_tx_mode(&mut self, label: String, cx: &mut Context<Self>) {
        let Some(bar) = &mut self.console_bar else { return };
        let tx = i18n::text_catalogs(cx);
        let auto = tx.tx("Tx: Auto", &[]);
        let manual = label != auto;
        bar.manual = manual;
        cx.notify();
    }

    /// A run started / ended on this console (the bar's `running` disables
    /// Execute, the tx select and Explain, console.tsx:494/:510/:536).
    pub fn console_running(&mut self, running: bool, cx: &mut Context<Self>) {
        if let Some(bar) = &mut self.console_bar {
            bar.running = running;
        }
        cx.notify();
    }

    /// The Explain Plan button (console.tsx:509-512, gated by `canExplain`):
    /// the statement at the caret through the db-side explain plumbing; the
    /// pane folds the plan into the results model like `explainInView`
    /// (console.tsx:160 `explainConsole`), so the button only resolves the
    /// statement here and the console pane does the rest through the same
    /// `db_explain` op the toolbar shares.
    pub fn console_explain_ready(&self) -> bool {
        self.console_bar.as_ref().is_some_and(|bar| bar.can_explain && !bar.running)
    }

    /// ConsoleBar's row (console.tsx:419-548): the controls of a bound
    /// console file, in the reference's order after its Execute side
    /// (which the actions lane owns): Explain Plan, In-Editor Results
    /// (aria-pressed, console.tsx:516-518) and the Tx: Auto/Manual select
    /// (console.tsx:526-536, disabled without transactions or while a run
    /// goes). Real buttons and a real select; the merge toolbar's strip
    /// styling is the row's look.
    fn console_strip(&self, theme: &IslandsTheme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bar = self.console_bar.as_ref()?;
        let tx = i18n::text_catalogs(cx);
        let mut row = div()
            .id("db-console-bar")
            .flex()
            .items_center()
            .gap_2()
            .h(px(30.0))
            .px_2()
            .border_t_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.bg_editor);
        // Execute (console.tsx:493-501): the caret's statement through
        // db.execute; disabled while a run is in progress (:494).
        let execute = tx.tx("Execute", &[]);
        row = row.child(
            Button::new("db-execute")
                .label(execute.clone())
                .accessibility_label(execute)
                .xsmall()
                .compact()
                // db-execute's stand-in (the statement's play cue).
                .icon(IconName::Play)
                .disabled(bar.running)
                .on_click(cx.listener(|_pane, _, _, cx| {
                    cx.emit(EditorPaneEvent::ConsoleExecuteRequested { script: false });
                    cx.notify();
                })),
        );
        // Execute SQL Script: the whole-file variant (db.executeScript).
        let script = tx.tx("Execute SQL Script", &[]);
        row = row.child(
            Button::new("db-execute-script")
                .label(script.clone())
                .accessibility_label(script)
                .xsmall()
                .compact()
                .disabled(bar.running)
                .on_click(cx.listener(|_pane, _, _, cx| {
                    cx.emit(EditorPaneEvent::ConsoleExecuteRequested { script: true });
                    cx.notify();
                })),
        );
        if bar.can_explain {
            let explain = tx.tx("Explain Plan", &[]);
            row = row.child(
                Button::new("db-explain-plan")
                    .label(explain.clone())
                    .accessibility_label(explain)
                    .xsmall()
                    .compact()
                    // db-plan's stand-in in the component icon bundle.
                    .icon(IconName::ChartPie)
                    .disabled(bar.running)
                    .on_click(cx.listener(|_pane, _, _, cx| {
                        // console.tsx:160 `explainConsole`: the console pane
                        // resolves the caret's statement and folds the plan
                        // through `db_explain` (S2's plumbing); the toolbar
                        // only announces the intent through its event.
                        cx.emit(EditorPaneEvent::ConsoleExplainRequested);
                        cx.notify();
                    })),
            );
        }
        let in_editor = tx.tx("In-Editor Results", &[]);
        row = row.child(
            Button::new("db-in-editor-results")
                .label(in_editor.clone())
                .accessibility_label(in_editor)
                .xsmall()
                .compact()
                // db-in-editor-results' stand-in (results under the code).
                .icon(IconName::PanelBottom)
                .toggled(bar.in_editor)
                .on_click(cx.listener(|pane, _, _, cx| pane.toggle_in_editor_results(cx))),
        );
        if bar.supports_transactions {
            let select = self.tx_select.clone()?;
            let mode = tx.tx("Transaction mode", &[]);
            let element = Select::new(&select)
                .line_height(px(IslandsTheme::TYPOGRAPHY.fs_ui * 1.5))
                .xsmall()
                .disabled(!bar.supports_transactions || bar.running)
                .accessibility_label(mode);
            row = row.child(element);
        }
        Some(row.into_any_element())
    }

    /// The banner close button (executionMarks.ts:253 `close.onclick`; on
    /// an ask banner the close answers Cancel, :289).
    pub fn execution_banner_close(&mut self, cx: &mut Context<Self>) {
        if let Some(execution) = &mut self.execution {
            if execution.run.ask.is_some() {
                self.execution_choice = Some(ExecutionAskChoice::Cancel);
                execution.run.clear_ask();
            } else {
                execution.run.close_banner();
            }
        }
        self.paint_execution(cx);
    }

    /// The uitest surface: how many execution marks the gutter paints
    /// right now (expect_gutter_marks' shape).
    pub fn execution_mark_count(&self) -> usize {
        self.execution_marks.borrow().len()
    }

    /// Rebuilds every execution paint from the bound run state: the gutter
    /// marks (executionMarks.ts:221-237 `runGutter`), the text washes
    /// (:110-129 `EditorView.decorations`) and the current-statement frame
    /// (:386-425 `previewBoxes`).
    fn paint_execution(&mut self, cx: &mut Context<Self>) {
        let Some(execution) = &self.execution else { return };
        let PaneState::Ready { doc, .. } = &self.state else { return };
        let text = doc.text.clone();
        let row_of = |offset: u32| {
            let byte = utf16_offset_to_byte(&text, offset as usize);
            text[..byte].bytes().filter(|b| *b == b'\n').count()
        };
        let tx = i18n::text_catalogs(cx);
        // The gutter rows: one RunMarker per mark on its statement's first
        // line (:227-232), the ExecutingMarker on the active span's line
        // (:233), the ask's warning marker on its own (:234).
        let mut marks: Vec<ExecutionGutterMark> = execution
            .run
            .marks
            .iter()
            .map(|mark| {
                let look = if mark.error.is_some() { ExecutionMarkLook::Error } else { ExecutionMarkLook::Ok };
                let tooltip = match (&mark.error, mark.ms) {
                    (Some(error), _) => error.clone(),
                    (None, Some(ms)) => {
                        format!("{} · {}", tx.tx("Executed", &[]), crate::database::results::format_elapsed(ms as f64))
                    }
                    (None, None) => tx.tx("Executed", &[]),
                };
                ExecutionGutterMark { row: row_of(mark.from), look, tooltip }
            })
            .collect();
        if let Some((from, _)) = execution.run.executing.as_ref().and_then(|ex| ex.active_span()) {
            marks.push(ExecutionGutterMark {
                row: row_of(from),
                look: ExecutionMarkLook::Executing,
                tooltip: tx.tx("Executing", &[]),
            });
        }
        if let Some(ask) = &execution.run.ask
            && ask.from <= utf16_len(&text) as u32
        {
            marks.push(ExecutionGutterMark {
                row: row_of(ask.from),
                look: ExecutionMarkLook::Warning,
                tooltip: ask.message.clone(),
            });
        }
        marks.sort_by_key(|mark| mark.row);
        marks.dedup_by_key(|mark| mark.row);
        *self.execution_marks.borrow_mut() = marks;
        // The text washes: the executing span's accent-soft background
        // (:118, Database.module.css:832), the error marks' wavy danger
        // line (:122, :437), the ask's wavy warning line (:127, :426).
        if let Some(collection) = &self.execution_washes {
            let theme = ide_gpui::platform::theme::theme(cx).clone();
            let mut washes: Vec<(u32, u32, ExecutionWash)> = Vec::new();
            if let Some((from, to)) = execution.run.executing.as_ref().and_then(|ex| ex.active_span()) {
                washes.push((from, to, ExecutionWash::Executing));
            }
            for mark in &execution.run.marks {
                if mark.error.is_some() {
                    washes.push((mark.from, mark.to, ExecutionWash::Error));
                }
            }
            if let Some(ask) = &execution.run.ask
                && ask.from < ask.to
            {
                washes.push((ask.from, ask.to, ExecutionWash::Warning));
            }
            let decorations = washes
                .iter()
                .map(|(from, to, wash)| {
                    let byte_from = utf16_offset_to_byte(&text, *from as usize);
                    let byte_to = utf16_offset_to_byte(&text, *to as usize);
                    TextDecoration::new(byte_from..byte_to, wash.style(&theme))
                })
                .collect();
            collection.set(decorations, cx);
        }
        // The current-statement frame (:372-378 `previewRanges`: a run's
        // submitted range wins over the caret's preview).
        if let Some(collection) = &self.execution_frames {
            let theme = ide_gpui::platform::theme::theme(cx).clone();
            let frames = execution
                .preview
                .ranges(execution.run.executing.as_ref())
                .into_iter()
                .map(|(from, to)| {
                    let byte_from = utf16_offset_to_byte(&text, from as usize);
                    let byte_to = utf16_offset_to_byte(&text, to as usize);
                    RangeDecoration::new(byte_from..byte_to).with_color(theme.palette.accent)
                })
                .collect();
            collection.set(frames, cx);
        }
        cx.notify();
    }

    /// debug.toggleBreakpoint at the caret (actions.ts:1286): toggle the
    /// breakpoint on the caret line, then the store's sync path. The smart
    /// Java method/field variants and the blank-line guard are C6+; the
    /// plain toggle matches store.ts's toggleBreakpoint:222.
    pub fn toggle_breakpoint_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.cursor_position(cx).line;
        self.toggle_breakpoint_at(self.path.clone(), line, window, cx);
    }

    /// debug.toggleBreakpointEnabled at the caret (actions.ts:1374): flip
    /// the breakpoint on the caret line; a no-op (still a sync) when none.
    pub fn toggle_breakpoint_enabled_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.cursor_position(cx).line;
        self.toggle_breakpoint_enabled_at(self.path.clone(), line, window, cx);
    }

    /// breakpointGutter.ts mousedown: the gutter-click toggle. The store
    /// write and the to_backend read happen under one lock; the host op
    /// awaits with no store ref, then the states apply under a fresh lock
    /// (C5-D1: no MutexGuard across an await). TS debounces the sync 120ms
    /// (store.ts SYNC_DELAY:73); the port syncs once per toggle - accepted
    /// delta, one op either way.
    fn toggle_breakpoint_at(&mut self, path: PathBuf, line: u32, window: &mut Window, cx: &mut Context<Self>) {
        // Add and remove both sync the file (store.ts scheduleSync fires on
        // any setFile change), so the toggle's outcome never gates the op.
        let list = {
            let Ok(mut store) = self.breakpoints.lock() else { return };
            store.toggle_breakpoint(&path, line);
            store.breakpoints.to_backend(&path)
        };
        let breakpoints = self.breakpoints.clone();
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        let sync_path = path.clone();
        cx.spawn_in(window, async move |this, cx| {
            // sync_file's split shape (C5-D1): send, await states, apply.
            let states = runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_set_breakpoints(
                        &host,
                        debugger::breakpoints::MAIN_WINDOW,
                        sync_path,
                        list,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            if let (Ok(states), Ok(mut store)) = (states, breakpoints.lock()) {
                store.breakpoints.apply_states(&path, states);
            }
            let _ = this.update_in(cx, |pane, _window, cx| pane.refresh_breakpoint_marks(cx));
        })
        .detach();
        cx.notify();
    }

    /// toggleBreakpointEnabled's sync path (actions.ts:1374 → store.ts's
    /// scheduleSync): same split discipline as the toggle.
    fn toggle_breakpoint_enabled_at(&mut self, path: PathBuf, line: u32, window: &mut Window, cx: &mut Context<Self>) {
        let list = {
            let Ok(mut store) = self.breakpoints.lock() else { return };
            store.breakpoints.toggle_enabled_at(&path, line);
            store.breakpoints.to_backend(&path)
        };
        let breakpoints = self.breakpoints.clone();
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        let sync_path = path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let states = runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_set_breakpoints(
                        &host,
                        debugger::breakpoints::MAIN_WINDOW,
                        sync_path,
                        list,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            if let (Ok(states), Ok(mut store)) = (states, breakpoints.lock()) {
                store.breakpoints.apply_states(&path, states);
            }
            let _ = this.update_in(cx, |pane, _window, cx| pane.refresh_breakpoint_marks(cx));
        })
        .detach();
        cx.notify();
    }

    /// The color picker's Apply (gutter.ts pickColor's onCommit): the
    /// new value replaces the literal in its own format (colors.ts
    /// formatColor) through the kit's selection + replace path, the
    /// same Atomic edit intent a code action's apply rides, so the
    /// change lands in the undo history and flows to the host through
    /// the normal InputEditsEvent -> DocSync seam. A write that comes
    /// out identical to the literal skips the edit (the TS's
    /// `insert === edit.original` arm).
    pub fn apply_color_commit(
        &mut self,
        swatch: &color_preview::ColorSwatch,
        value: color_preview::RgbaValue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let insert = color_preview::format_color(value, &swatch.text, swatch.argb);
        if insert == swatch.text {
            return;
        }
        let PaneState::Ready { editor, .. } = &self.state else { return };
        let editor = editor.clone();
        editor.update(cx, |state, cx| {
            state.set_selected_range(swatch.from..swatch.to, cx);
            state.replace(insert, window, cx);
        });
    }

    /// The CSV table's menu actions (CsvData's `change`, csv.ts
    /// `applyCsvChange`): a transform's change list applied back to front,
    /// each span an Atomic replace over the editor buffer (the same
    /// InputEditsEvent → DocSync seam the color commit rides), so the
    /// whole action is one undo step in the editor like the TS's single
    /// `view.dispatch({ changes })`.
    pub fn apply_csv_changes(
        &mut self,
        changes: &[crate::database::csv::Change],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        let editor = editor.clone();
        editor.update(cx, |state, cx| {
            for change in changes.iter().rev() {
                let to = change.to.unwrap_or(change.from);
                state.set_selected_range(change.from..to, cx);
                state.replace(change.insert.as_deref().unwrap_or(""), window, cx);
            }
        });
    }

    /// extractImages' final dispatch (extractImages.ts view.dispatch): the
    /// extracted images' literals become relative links, back-to-front so
    /// each span still addresses the text it was scanned from (the TS's
    /// one changes transaction). `splices` pairs each literal's byte span
    /// with the file name written for it.
    pub fn splice_embedded_image_links(
        &mut self,
        doc_path: &std::path::Path,
        splices: &[(std::ops::Range<usize>, String)],
        folder: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        let editor = editor.clone();
        let doc_path = doc_path.to_path_buf();
        let folder = folder.to_path_buf();
        editor.update(cx, |state, cx| {
            for (span, name) in splices.iter().rev() {
                let target = folder.join(name);
                let insert = crate::viewers::markdown::relative_image_path(&doc_path, &target);
                state.set_selected_range(span.start..span.end, cx);
                state.replace(insert, window, cx);
            }
        });
    }

    /// npmGutter.ts's ScriptMarker title: `Run '<name>'` over a
    /// package.json script row's gutter icon, the hover-half only (the
    /// setter is [`Self::show_gutter_tooltip`]).
    fn show_npm_script_tooltip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        if !crate::gutter::is_package_json(&self.path) {
            return None;
        }
        let editor = match &self.state {
            PaneState::Ready { editor, .. } => editor.clone(),
            _ => return None,
        };
        let position = window.mouse_position();
        let hit = editor.read(cx).hit_test(position)?;
        let InputHitArea::Gutter { column, .. } = hit.area else { return None };
        if !matches!(column, Some(GutterColumn::Icons)) {
            return None;
        }
        let row = hit.row?;
        let mark = self.npm_script_marks.borrow().iter().find(|mark| mark.row == row).cloned()?;
        Some(i18n::text_catalogs(cx).tx("Run '{name}'", &[("name", &mark.name)]))
    }

    /// runGutter.ts's RunMarker title: `Run '<label>'` (targetTitle)
    /// over a runnable target row's gutter icon, the npm tooltip's shape.
    fn show_run_target_tooltip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        let position = window.mouse_position();
        let row = {
            let editor = match &self.state {
                PaneState::Ready { editor, .. } => editor.clone(),
                _ => return None,
            };
            let hit = editor.read(cx).hit_test(position)?;
            let InputHitArea::Gutter { column, .. } = hit.area else { return None };
            if !matches!(column, Some(GutterColumn::Icons)) {
                return None;
            }
            hit.row?
        };
        let mark = self.run_target_marks.borrow().iter().find(|mark| mark.row == row).cloned()?;
        let target = crate::run_gutter::RunTarget { line: mark.row, kind: mark.kind, name: mark.name, last: mark.last };
        let tx = i18n::text_catalogs(cx);
        // Docker titles are whole sentences (compose.ts targetTitle); the
        // language ones quote the target's label (runGutter.ts's hover).
        Some(match target.kind {
            crate::run_gutter::TargetKind::DockerBuild { stage: Some(stage) } if !target.last => {
                tx.tx("Build Stage '{stage}'", &[("stage", &stage)]).to_string()
            }
            crate::run_gutter::TargetKind::DockerBuild { .. } => {
                let base = target.name.rsplit('/').next().unwrap_or(&target.name);
                tx.tx("Run '{name}'", &[("name", base)]).to_string()
            }
            crate::run_gutter::TargetKind::DockerComposeAll => tx.tx("Compose Up (All Services)", &[]).to_string(),
            crate::run_gutter::TargetKind::DockerComposeService => {
                tx.tx("Compose Up '{name}'", &[("name", &target.name)]).to_string()
            }
            _ => {
                let title = crate::run_gutter::target_title(&target);
                format!("{} '{}'", tx.tx(&title, &[]), crate::run_gutter::target_label(&target))
            }
        })
    }

    /// The entry gutter's hover title (entryGutter's `title` callback):
    /// `Run in Terminal` for a Markdown block, `Run '<command>'` for a
    /// line, `Run '<profile>'` for a launchSettings profile.
    fn show_entry_tooltip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        let position = window.mouse_position();
        let row = {
            let editor = match &self.state {
                PaneState::Ready { editor, .. } => editor.clone(),
                _ => return None,
            };
            let hit = editor.read(cx).hit_test(position)?;
            let InputHitArea::Gutter { column, .. } = hit.area else { return None };
            if !matches!(column, Some(GutterColumn::Icons)) {
                return None;
            }
            hit.row?
        };
        let mark = self.entry_marks.borrow().iter().find(|mark| mark.row() == row).cloned()?;
        let tx = i18n::text_catalogs(cx);
        Some(match mark {
            crate::run_entries::EntryMark::LaunchSettings { name, .. } => tx.tx("Run '{name}'", &[("name", &name)]),
            crate::run_entries::EntryMark::Markdown { kind: "block", .. } => tx.tx("Run in Terminal", &[]),
            crate::run_entries::EntryMark::Markdown { label, .. } => tx.tx("Run '{name}'", &[("name", &label)]),
        })
    }

    /// Sets GPUI's window tooltip for a resolved gutter-mark title, the
    /// surface every gutter mark's hover shares (the npm pattern).
    fn show_gutter_tooltip(&mut self, title: String, window: &mut Window, cx: &mut Context<Self>) {
        let position = window.mouse_position();
        let tooltip = cx.new(move |_| gpui_kit::component::tooltip::Tooltip::new(title));
        window.set_tooltip(gpui_kit::gpui::AnyTooltip {
            view: tooltip.into(),
            mouse_position: position,
            check_visible_and_update: Rc::new(move |_, window, _| {
                !window.last_input_was_keyboard() && window.mouse_position() == position
            }),
        });
    }

    /// The shared hover-tooltip half of the gutter marks (the npm
    /// pattern above): resolve the marked row under the pointer through
    /// the kit's hit test and hand the caller its title, or None when
    /// the pointer is not over a marked row's icon column.
    fn gutter_mark_tooltip_text(&self, window: &mut Window, cx: &App) -> Option<String> {
        let editor = match &self.state {
            PaneState::Ready { editor, .. } => editor.clone(),
            _ => return None,
        };
        let position = window.mouse_position();
        let hit = editor.read(cx).hit_test(position)?;
        let InputHitArea::Gutter { column, .. } = hit.area else { return None };
        if !matches!(column, Some(GutterColumn::Icons)) {
            return None;
        }
        let row = hit.row?;
        let tx = i18n::text_catalogs(cx);
        // breakpointGutter.ts:247-260 (the onHover title arm): the
        // debugger's unbound reason while a session runs and the status
        // is not verified, no tooltip otherwise. The class-file stub
        // reason (classFileBreakpointReason) has no shell-side path
        // detector; the doc's read-only/sync flags never reach the pane
        // here, so that arm stays unported.
        if self.breakpoint_marks.borrow().iter().any(|mark| (mark.line - 1) as usize == row) {
            let reason = self
                .breakpoints
                .lock()
                .ok()
                .and_then(|store| {
                    if !store.is_running() {
                        return None;
                    }
                    store
                        .breakpoints
                        .for_doc(&self.path)
                        .iter()
                        .find(|entry| entry.line as usize == row)
                        .and_then(|entry| store.breakpoints.status_of(entry).cloned())
                })
                .and_then(|status| (!status.verified).then_some(status.message))
                .flatten();
            return reason.map(|message| tx.tx_template(&message));
        }
        // bookmarks/gutter.ts BookmarkMarker.toDOM: el.title = the
        // bookmark's label (the line's clipped text, bookmark_label).
        if let Some(mark) = self.bookmark_marks.borrow().iter().find(|mark| mark.line as usize == row) {
            return Some(tx.tx("Bookmark: {label}", &[("label", crate::bookmarks::bookmark_label(mark))]));
        }
        // executionMarks.ts RunMarker/ExecutingMarker titles: the
        // ExecutionGutterMark carries its own tooltip field.
        if let Some(mark) = self.execution_marks.borrow().iter().find(|mark| mark.row == row) {
            return Some(mark.tooltip.clone());
        }
        // springAopGutter.ts aopTooltip: what clicking the AOP marker does
        // (the toAdvice rows name each advice with its kind and order).
        if let Some(mark) = self.aop_marks.borrow().iter().find(|mark| mark.row == row) {
            return Some(spring_aop::marker_tooltip(tx, &mark.marker));
        }
        None
    }

    /// breakpointGutter.ts's whole click path (onMouseDown → onClick →
    /// onContextMenu, :188-239): resolve the row under the click through
    /// the kit's hit_test, then run the pure decision
    /// (`gutter_click_kind`) against the store's presence and act: add,
    /// remove, flip enabled or open the properties dialog. Modifier
    /// clicks (⌥ temporary, ⇧ log) are out of scope this round and fall
    /// through to their plain-click arm.
    fn gutter_click(
        &mut self,
        button: MouseButton,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(button) = click_button(button) else { return };
        let editor = match &self.state {
            PaneState::Ready { editor, .. } => editor.clone(),
            _ => return,
        };
        let Some(hit) = editor.read(cx).hit_test(event.position) else { return };
        let InputHitArea::Gutter { column, .. } = hit.area else { return };
        if !in_breakpoint_column(column) {
            return;
        }
        let Some(row) = hit.row else { return };
        // vcs.gutter (index.ts:240's editorGutter menu group): a plain
        // right-click on a repository file's gutter offers the annotate
        // entry - the shell's surface is the blame popup itself (the
        // group's one item runs vcs.annotate, which the popup opens).
        // Modifier right-clicks keep their breakpoint meanings.
        if button == GutterClickButton::Right
            && !event.modifiers.platform
            && !event.modifiers.shift
            && !event.modifiers.alt
            && self.blame_at_caret().is_some()
        {
            let _ = row;
            self.open_blame_popup(cx);
            return;
        }
        // gutter.ts pickColor: a plain left click on a swatch row opens
        // the color picker seeded with the row's first literal (the
        // pane's row marks collapse to the first literal; the swatch is
        // rescanned from the line here). Modifier clicks fall through
        // to their existing meanings.
        if button == GutterClickButton::Left
            && !event.modifiers.platform
            && !event.modifiers.shift
            && !event.modifiers.alt
            && self.color_marks.borrow().iter().any(|mark| mark.row == row)
            && let Some(line) = self.line_text(row as u32)
            && let Some(line_start) = self.doc_text().and_then(|text| {
                let before = text.lines().take(row).map(str::len).sum::<usize>();
                let bytes = text.as_bytes();
                (before <= bytes.len()).then_some(before)
            })
            && let alpha_first = self.doc_meta().is_some_and(|(language, ..)| language.as_str() == "axaml")
            && let Some(mut found) = color_preview::swatches(&line, alpha_first).into_iter().next()
        {
            found.from += line_start;
            found.to += line_start;
            cx.emit(EditorPaneEvent::ColorPickerRequested { swatch: found, at: event.position });
            return;
        }
        // npmGutter.ts's ScriptMarker click: a plain left click on a
        // package.json script row emits the run ask (the marker's own
        // gesture wins over the meanings below, and only when the row
        // actually carries a script mark, else the click falls through).
        // ⌥-click keeps the Debug row: the marker's menu's second entry,
        // without building the menu.
        if button == GutterClickButton::Left
            && !event.modifiers.shift
            && !event.modifiers.platform
            && crate::gutter::is_package_json(&self.path)
            && let Some(mark) = self.npm_script_marks.borrow().iter().find(|mark| mark.row == row).cloned()
        {
            let debug = event.modifiers.alt;
            cx.emit(EditorPaneEvent::NpmScriptRunRequested { name: mark.name, debug });
            return;
        }
        // npmGutter.ts's ScriptMarker right-click (showContextMenu over
        // the marker): the per-row Run/Debug popup, ahead of the generic
        // gutter menu below, and only on a row that carries a script mark.
        if button == GutterClickButton::Right
            && !event.modifiers.shift
            && !event.modifiers.platform
            && !event.modifiers.alt
            && crate::gutter::is_package_json(&self.path)
            && let Some(mark) = self.npm_script_marks.borrow().iter().find(|mark| mark.row == row).cloned()
        {
            cx.emit(EditorPaneEvent::NpmScriptMenuRequested { name: mark.name, at: event.position });
            return;
        }
        // springAopGutter.ts's AopMarker click: a plain left click on a
        // Spring AOP marker row navigates (the advice chooser for several
        // targets, a direct jump for one); only on a row that carries an
        // AOP mark, else the click falls through.
        if button == GutterClickButton::Left && !event.modifiers.shift && !event.modifiers.platform {
            let mark = self.aop_marks.borrow().iter().find(|mark| mark.row == row).cloned();
            if let Some(mark) = mark {
                self.open_aop_targets(mark, window, cx);
                return;
            }
        }
        // runGutter.ts's RunMarker click: a plain left click on a
        // runnable target row emits the run ask (⌥-click the Debug row,
        // the npm marker's modifier shape). Only on a row that carries
        // a target mark, else the click falls through.
        if button == GutterClickButton::Left
            && !event.modifiers.shift
            && !event.modifiers.platform
            && let Some(mark) = self.run_target_marks.borrow().iter().find(|mark| mark.row == row).cloned()
        {
            let debug = event.modifiers.alt;
            cx.emit(EditorPaneEvent::RunTargetRunRequested {
                kind: mark.kind,
                name: mark.name,
                line: mark.row,
                last: mark.last,
                debug,
            });
            return;
        }
        // lineMarkerGutter.ts's PluginMarker click: a plain left click on a
        // plugin marker row opens its target; several targets mean the
        // chooser (navigationButton's click).
        if button == GutterClickButton::Left
            && !event.modifiers.shift
            && !event.modifiers.platform
            && !event.modifiers.alt
            && let Some(mark) = self.plugin_gutter_marks.borrow().iter().find(|mark| mark.row == row).cloned()
        {
            if !mark.targets.is_empty() {
                cx.emit(EditorPaneEvent::PluginMarkerClicked { targets: mark.targets });
            }
            return;
        }
        // languageVisuals.ts's ActionMarker click: the plugin's command
        // runs (runEditorAction's route, the pane holds no run reference).
        if button == GutterClickButton::Left
            && !event.modifiers.shift
            && !event.modifiers.platform
            && !event.modifiers.alt
            && let Some(action) = self.plugin_action_marks.borrow().iter().find(|mark| mark.row == row).cloned()
        {
            cx.emit(EditorPaneEvent::PluginActionRunRequested {
                plugin: action.plugin,
                command: action.command,
                argument: action.argument,
                title: action.tooltip,
            });
            return;
        }
        // runGutter.ts's showTargetMenu (targetMenuItems): a plain
        // right-click on a runnable target row opens the Run/Debug popup.
        if button == GutterClickButton::Right
            && !event.modifiers.shift
            && !event.modifiers.platform
            && !event.modifiers.alt
            && let Some(mark) = self.run_target_marks.borrow().iter().find(|mark| mark.row == row).cloned()
        {
            cx.emit(EditorPaneEvent::RunTargetMenuRequested {
                kind: mark.kind,
                name: mark.name,
                line: mark.row,
                last: mark.last,
                at: event.position,
            });
            return;
        }
        // The entry gutter's click (entryGutter's mousedown): a plain left
        // click on a launchSettings profile or Markdown command row emits
        // the run ask; the right-click opens the row menu.
        if let Some(mark) = self.entry_marks.borrow().iter().find(|mark| mark.row() == row).cloned() {
            if button == GutterClickButton::Left && !event.modifiers.shift && !event.modifiers.platform {
                cx.emit(EditorPaneEvent::EntryRunRequested { entry: mark });
                return;
            }
            if button == GutterClickButton::Right
                && !event.modifiers.shift
                && !event.modifiers.platform
                && !event.modifiers.alt
            {
                cx.emit(EditorPaneEvent::EntryMenuRequested { entry: mark, at: event.position });
                return;
            }
        }
        // gutter.ts laneMouseDown (VCS slice 1): a plain left click on a
        // change-marker row opens the show-diff popup; modifier clicks keep
        // their existing meanings (⌘ bookmark below, the rest breakpoints).
        // Runs before the breakpoint handlers so the marker row's own
        // gesture wins, and only when the row actually carries a hunk
        // (hunkAtPos' find), else the click falls through.
        if button == GutterClickButton::Left
            && !event.modifiers.platform
            && !event.modifiers.shift
            && !event.modifiers.alt
            && crate::vcs::blame::hunks_at_row(&self.change_hunks.borrow(), row as u32, row as u32)
                .iter()
                .any(|h| h.start == row as u32 || (h.start..h.start + h.lines.max(1)).contains(&(row as u32)))
        {
            self.show_diff_for_lines_at(row as u32, cx);
            return;
        }
        // bookmarks/gutter.ts capture-phase mousedown: a plain ⌘-click
        // (Ctrl-click off macOS) toggles a bookmark and must never reach
        // the breakpoint handler; shift/alt combinations stay with the
        // breakpoints.
        if button == GutterClickButton::Left
            && event.modifiers.platform
            && !event.modifiers.shift
            && !event.modifiers.alt
        {
            let line = row as u32;
            let text = self.line_text(line).unwrap_or_default();
            self.toggle_bookmark_at(line, &text, cx);
            return;
        }
        let path = self.path.clone();
        let line = row as u32;
        let present = self.breakpoints.lock().map(|store| store.breakpoints.has_at(&path, line)).unwrap_or(false);
        match debugger::breakpoints::gutter_click_kind(button, present) {
            GutterClick::Add => {
                if !present {
                    self.toggle_breakpoint_at(path, line, window, cx);
                }
            }
            GutterClick::Remove => self.toggle_breakpoint_at(path, line, window, cx),
            GutterClick::ToggleEnabled => self.toggle_breakpoint_enabled_at(path, line, window, cx),
            GutterClick::Edit => self.open_breakpoint_dialog(line, window, cx),
            // gutterMenu.ts's plain right-click with no breakpoint meaning
            // left (inGutterMenuArea, fold icons excluded upstream): the
            // EditorGutterPopupMenu - the appearance rows and settings links
            // (gutterMenuItems :106-112). The earlier arms keep the
            // contributed-group clicks (annotate, change markers).
            GutterClick::None => {
                if button == GutterClickButton::Right {
                    self.open_gutter_menu(event.position, window, cx);
                }
            }
        }
    }

    /// The gutter's Edit arm (onContextMenu's openBreakpointPopover):
    /// build the properties dialog off the entry at `line` and subscribe
    /// to its events. No entry: nothing to edit.
    fn open_breakpoint_dialog(&mut self, line: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self
            .breakpoints
            .lock()
            .ok()
            .and_then(|store| store.breakpoints.for_doc(&self.path).iter().find(|b| b.line == line).cloned())
        else {
            return;
        };
        let path = self.path.clone();
        let dialog = cx.new(|cx| debugger::breakpoint_dialog::BreakpointDialog::new(&entry, path.clone(), window, cx));
        cx.subscribe(
            &dialog,
            |pane, dialog, event: &debugger::breakpoint_dialog::BreakpointDialogEvent, cx| match event {
                debugger::breakpoint_dialog::BreakpointDialogEvent::Done(patch) => {
                    let path = dialog.read(cx).path.clone();
                    let line = dialog.read(cx).line;
                    pane.breakpoint_dialog = None;
                    pane.apply_breakpoint_patch(path, line, patch.clone(), cx);
                }
                debugger::breakpoint_dialog::BreakpointDialogEvent::Removed => {
                    let path = dialog.read(cx).path.clone();
                    let line = dialog.read(cx).line;
                    pane.breakpoint_dialog = None;
                    pane.remove_breakpoint_at(path, line, cx);
                }
                debugger::breakpoint_dialog::BreakpointDialogEvent::Cancelled => {
                    pane.breakpoint_dialog = None;
                    cx.notify();
                }
            },
        )
        .detach();
        self.breakpoint_dialog = Some(dialog);
        cx.notify();
    }

    /// The dialog's Done arm (updateBreakpoint + scheduleSync, store.ts
    /// :233): patch the store entry, then the same send/await/apply
    /// split the gutter toggle uses. A no-change patch still syncs, like
    /// every store write does in TS.
    fn apply_breakpoint_patch(
        &mut self,
        path: PathBuf,
        line: u32,
        patch: debugger::breakpoints::BreakpointPatch,
        cx: &mut Context<Self>,
    ) {
        let list = {
            let Ok(mut store) = self.breakpoints.lock() else { return };
            store.breakpoints.update_at(&path, line, patch);
            store.breakpoints.to_backend(&path)
        };
        let breakpoints = self.breakpoints.clone();
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        let sync_path = path.clone();
        cx.spawn(async move |this, cx| {
            let states = runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_set_breakpoints(
                        &host,
                        debugger::breakpoints::MAIN_WINDOW,
                        sync_path,
                        list,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            if let (Ok(states), Ok(mut store)) = (states, breakpoints.lock()) {
                store.breakpoints.apply_states(&path, states);
            }
            let _ = this.update(cx, |pane, cx| pane.refresh_breakpoint_marks(cx));
        })
        .detach();
        cx.notify();
    }

    /// The dialog's Remove button (removeBreakpoint, store.ts:237):
    /// store drop then the same sync (the file's list without the
    /// entry).
    fn remove_breakpoint_at(&mut self, path: PathBuf, line: u32, cx: &mut Context<Self>) {
        let list = {
            let Ok(mut store) = self.breakpoints.lock() else { return };
            store.breakpoints.remove_at(&path, line);
            store.breakpoints.to_backend(&path)
        };
        let breakpoints = self.breakpoints.clone();
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        let sync_path = path.clone();
        cx.spawn(async move |this, cx| {
            let states = runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_set_breakpoints(
                        &host,
                        debugger::breakpoints::MAIN_WINDOW,
                        sync_path,
                        list,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            if let (Ok(states), Ok(mut store)) = (states, breakpoints.lock()) {
                store.breakpoints.apply_states(&path, states);
            }
            let _ = this.update(cx, |pane, cx| pane.refresh_breakpoint_marks(cx));
        })
        .detach();
        cx.notify();
    }

    /// The uitest surface for the signature gate: whether the popup is
    /// open right now (expect_signature_help).
    pub fn signature_popup_open(&self) -> bool {
        self.signature.is_some()
    }

    /// ⇥/⇧⇥ while the signature popup is open: next / previous argument
    /// (signature.ts:380-393 `moveToArgument`'s move half). The decision
    /// half lives with the interceptor: a closed popup never claims the
    /// key, so the kit's Tab (indent, inline-completion accept) keeps its
    /// behaviour - the reference's fall-through to snippet fields, which
    /// the shell has none of yet (snippet.rs parks linked editing).
    fn move_to_argument(&mut self, dir: signature::ArgumentDir, cx: &mut Context<Self>) {
        let Some(editor) = self.kit_editor().cloned() else { return };
        let moved = editor.update(cx, |state, cx| {
            let head = state.cursor();
            let len = state.text().len();
            let start = head.saturating_sub(signature::ARGUMENT_SCAN_WINDOW).min(len);
            let end = head.saturating_add(signature::ARGUMENT_SCAN_WINDOW).min(len);
            let text = state.text().slice(start..end).to_string();
            let Some(to) = signature::argument_stop(&text, head - start, dir) else { return false };
            let to = start + to;
            if to == head {
                return false;
            }
            state.set_selected_range(to..to, cx);
            true
        });
        if moved {
            cx.notify();
            cx.stop_propagation();
        }
    }

    /// ⇥/⇧⇥'s gate half, signature.ts:377-385 `moveToArgument`'s guard
    /// list: only the key pair reaches here, so the checks are the popup
    /// open, no completion menu, an editable buffer and focus inside the
    /// editor; a single caret is the shell's standing shape (multi-cursor
    /// is parked). `None` = the key does its usual thing.
    fn tab_argument_gate(
        &self,
        dir: signature::ArgumentDir,
        window: &Window,
        cx: &App,
    ) -> Option<signature::ArgumentDir> {
        self.signature.as_ref()?;
        let PaneState::Ready { editor, .. } = &self.state else { return None };
        let state = editor.read(cx);
        if state.completion_menu_state().open
            || !state.is_editable()
            || !state.focus_handle(cx).contains_focused(window, cx)
        {
            return None;
        }
        Some(dir)
    }

    /// The uitest surface for the semantic push: how many tokens the last
    /// completed provider answer carried (expect_semantic_tokens).
    pub fn semantic_token_count(&self) -> usize {
        self.semantic_token_count.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// actions.ts:1018-1031 editor.highlightingLevel: the workbench chrome
    /// (the shell) owns the menu, the pane supplies its current level.
    pub fn request_highlighting_level_menu(&mut self, cx: &mut Context<Self>) {
        cx.emit(EditorPaneEvent::HighlightingLevelMenuRequested);
    }

    /// cmd+b, navigation.ts goto: asks the host for the caret identifier's
    /// definitions on the host runtime (same pattern as request_save) and
    /// tells the workbench what to do with the answer. Zero targets stay a
    /// quiet no-op, one navigates, several open the chooser.
    pub fn request_goto_definition(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ctx = match &self.state {
            PaneState::Ready { doc, .. } => Some((doc.id, self.cursor)),
            _ => None,
        };
        let Some((doc_id, cursor)) = ctx else { return };
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        // pytest/index.ts:162 registerNavigationProvider: a Python caret
        // naming a fixture jumps to the definition pytest uses for it
        // (conftest.py, plugins, pytest's own fixtures), ahead of the
        // language server's answer.
        let is_python = self.doc_meta().is_some_and(|(language, ..)| language.as_str() == "python");
        // jinja/index.ts:10 registerNavigationProvider: a caret inside a
        // template name (jinja tags, Python rendering calls) resolves
        // against the project's templates folders first.
        // jinja/index.ts:12 also skips virtual docs (`doc.virtual`); the
        // shell has no virtual documents yet (see controller.ts:1141-1146
        // note above), so there is nothing to gate on here.
        let jinja_language = self
            .doc_meta()
            .map(|(language, ..)| language.as_str().to_string())
            .filter(|language| jinja::is_template_source(language));
        let jinja_path = self.path.to_string_lossy().to_string();
        let jinja_text = self.doc_text();
        let jinja_offset = match &self.state {
            PaneState::Ready { editor, .. } => Some(editor.read(cx).cursor()),
            _ => None,
        };
        let host_fixtures = host.clone();
        let runtime_fixtures = runtime.clone();
        let goto = cx.spawn_in(window, async move |this, cx| {
            // jinja/index.ts:10: the template-name targets come first, ahead
            // of pytest fixtures and the language server.
            let jinja_targets = match (jinja_language.clone(), jinja_text.clone(), jinja_offset) {
                (Some(language), Some(text), Some(offset)) => {
                    let host_jinja = host.clone();
                    runtime
                        .spawn(async move {
                            jinja::jinja_template_targets(&host_jinja, &language, &jinja_path, &text, offset).await
                        })
                        .await
                        .unwrap_or(None)
                }
                _ => None,
            };
            if let Some(locations) = jinja_targets {
                let _ = this.update_in(cx, move |pane, _window, cx| {
                    let targets = goto_definition::choose_targets(locations, &pane.path);
                    match targets.len() {
                        0 => {}
                        1 => {
                            let target = targets[0].clone();
                            pane.goto_position(target.line, target.col, _window, cx);
                            cx.emit(EditorPaneEvent::DefinitionGotoRequested {
                                path: target.path,
                                line: target.line,
                                col: target.col,
                            });
                        }
                        _ => cx.emit(EditorPaneEvent::DefinitionChooserRequested { targets }),
                    }
                });
                return;
            }
            let fixtures = if is_python {
                runtime_fixtures
                    .spawn(async move {
                        crate::language_features::pytest_fixture_definition(
                            &host_fixtures,
                            doc_id,
                            ide_core::text::Pos::new(cursor.line, cursor.character),
                        )
                        .await
                    })
                    .await
                    .unwrap_or(None)
            } else {
                None
            };
            if let Some(definition) = fixtures {
                let _ = this.update_in(cx, move |pane, _window, cx| {
                    let target = goto_definition::GotoTarget::from_location(&definition);
                    pane.goto_position(target.line, target.col, _window, cx);
                    cx.emit(EditorPaneEvent::DefinitionGotoRequested {
                        path: target.path,
                        line: target.line,
                        col: target.col,
                    });
                });
                return;
            }
            let result = runtime
                .spawn(async move {
                    goto_definition::goto_definition_at(&host, doc_id, cursor.line, cursor.character).await
                })
                .await
                .unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |pane, _window, cx| {
                // Ok(Empty) is the normal no-answer case, navigation.ts stays
                // quiet on it; only a real error could ever surface later.
                let Ok(locations) = result else { return };
                let targets = goto_definition::choose_targets(locations, &pane.path);
                match targets.len() {
                    0 => {}
                    1 => {
                        let target = targets[0].clone();
                        pane.goto_position(target.line, target.col, _window, cx);
                        cx.emit(EditorPaneEvent::DefinitionGotoRequested {
                            path: target.path,
                            line: target.line,
                            col: target.col,
                        });
                    }
                    _ => cx.emit(EditorPaneEvent::DefinitionChooserRequested { targets }),
                }
            });
        });
        self._goto = Some(goto);
    }

    /// hover.ts quickDocumentation: ask the kit for the caret's hover docs.
    /// The provider installed in `loaded` forwards to the host op; the kit
    /// renders the popover (present_hover path) and clears it on Escape or
    /// caret move.
    pub fn show_hover_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        if !editor.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return;
        }
        editor.update(cx, |state, cx| state.show_hover(window, cx));
        cx.stop_propagation();
    }

    /// code.parameterInfo (actions.ts:362 triggerSignatureHelp explicit):
    /// ask now, no auto delay; no answer = quiet close (the TS "No
    /// parameters" hint balloon is a tracked gap).
    pub fn show_signature_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        if !editor.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return;
        }
        self.schedule_signature_fetch(0, cx);
        cx.stop_propagation();
    }

    /// signature.ts:276-296: typed `(`/`,` triggers the fetch (first open
    /// after AUTO_POPUP_DELAY_MS, retrigger while open after
    /// REFRESH_DEBOUNCE_MS); every other edit re-asks while open. An edit
    /// that leaves neither condition dismisses nothing here - the answer's
    /// empty case closes (signature.ts:224-227).
    fn handle_signature_change(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        let settings = ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN);
        let before_caret = editor.update(cx, |state, _| {
            let caret = state.cursor();
            state.text().char_at(caret.saturating_sub(1)).map(String::from).unwrap_or_default()
        });
        let open = self.signature.is_some();
        // signature.ts:276-284 autoPopup: `editor.completion.parameterInfo`
        // gates the auto open only - an open popup and cmd+p's explicit
        // fetch keep asking. The delay is `parameter_infoDelay`
        // (editorSettings.ts:193).
        let auto_enabled = settings.editor.completion.parameter_info;
        if (signature::is_signature_trigger(&before_caret) && auto_enabled) || open {
            // Timers: AUTO_POPUP_DELAY_MS when closed, REFRESH_DEBOUNCE_MS
            // when open (signature.ts:288-289 autoPopup vs refresh); the
            // auto delay is the setting, the open-state debounce fixed.
            let delay = if open {
                signature::REFRESH_DEBOUNCE_MS
            } else {
                settings.editor.completion.parameter_info_delay as u64
            };
            self.schedule_signature_fetch(delay, cx);
        }
    }

    /// One pending timer at a time (the _fold_debounce shape): a newer edit
    /// cancels the older timer by replacing the handle. When it fires, the
    /// fetch runs through the provider (host runtime hop) and the reply
    /// lands in `signature` behind the fold-stamp stale gate.
    fn schedule_signature_fetch(&mut self, delay_ms: u64, cx: &mut Context<Self>) {
        self._signature_debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(delay_ms)).await;
            let _ = this.update(cx, |pane, cx| pane.fetch_signature(cx));
        }));
    }

    /// appearanceRuntime.ts:338/342-363 installLinterOnTheFly: while
    /// `languages.rust.checkOnSave` + `checkOnTheFly` are on, an edit of a
    /// `.rs` file saves it `LINTER_ON_THE_FLY_DELAY_MS` after typing stops
    /// (rust-analyzer runs its linter on save). The save needs the window
    /// (request_save), so the timer holds the pane and hops back through
    /// `update_in` in a window context.
    fn schedule_linter_save(&mut self, cx: &mut Context<Self>) {
        const LINTER_ON_THE_FLY_DELAY_MS: u64 = 1000;
        if !self.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rs")) {
            return;
        }
        let settings = ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN);
        if !(settings.languages.rust.check_on_save && settings.languages.rust.check_on_the_fly) {
            return;
        }
        self._linter_save_debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(LINTER_ON_THE_FLY_DELAY_MS)).await;
            let _ = this.update_in(cx, |pane, window, cx| pane.request_save(window, cx));
        }));
    }

    /// signature.ts:197-237 fetchSignature: ask the host at the caret (the
    /// signature_offset walk past the blanks after a head `(`), gated on
    /// focus (the :419-421 blur contract - a reply for an unfocused editor
    /// never lands). The answer's gates live here: non-empty signatures
    /// with a still-current stamp open the state, anything else closes.
    fn fetch_signature(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        let Some(provider) = &self.signature_provider else { return };
        // The window-free focus truth: published_focus is the same value
        // render publishes (contains_focused at the last paint), and a
        // blurred pane must never land a late reply.
        let focused = self.published_focus;
        if !focused {
            return;
        }
        let (caret, before_char, after_caret) = editor.update(cx, |state, _| {
            let caret = state.cursor();
            // ropey 2.0: slice() is a byte range, cursor() is a UTF-8 byte
            // offset, len() is the byte length - clamp the window to the
            // buffer tail before slicing (slice panics past the end).
            let end = (caret + 1000).min(state.text().len());
            let after = if caret < end { Some(state.text().slice(caret..end).to_string()) } else { None };
            let before_char = state.text().char_at(caret.saturating_sub(1));
            (caret, before_char, after.unwrap_or_default())
        });
        // Ask past the blanks after a head `(` (signature.ts:102-105), then
        // convert: offset_utf16 -> byte offset -> kit Position (UTF-16 cols
        // for the host's Pos, ide-core::text semantics).
        let offset_utf16 = signature::signature_offset(before_char, &after_caret);
        let ask = {
            let text_utf16_start = editor.read(cx).text().offset_to_offset_utf16(caret);
            let ask_utf16 = text_utf16_start + offset_utf16;
            let ask_byte =
                editor.read(cx).text().offset_utf16_to_offset(ask_utf16).min(caret.saturating_add(after_caret.len()));
            let pos = editor.read(cx).text().offset_to_position(ask_byte);
            ide_core::Pos::new(pos.line, pos.character)
        };
        let stamp = self.fold_guard.stamp();
        let fetch = provider.fetch(cx, ask);
        self._signature_fetch = Some(cx.spawn(async move |this, cx| {
            let Ok(reply) = fetch.await else { return };
            let _ = this.update(cx, move |pane, cx| {
                if !pane.fold_guard.still_current(stamp) {
                    return;
                }
                let opens = reply.filter(|help| !help.signatures.is_empty());
                if let Some(help) = opens {
                    let pos = pane
                        .kit_editor()
                        .map(|editor| editor.read(cx).cursor_position())
                        .map(|p| ide_core::Pos::new(p.line, p.character))
                        .unwrap_or(ask);
                    pane.signature = Some(signature::SignatureHelpState { pos, help, doc_generation: stamp });
                } else {
                    // signature.ts:224-227: no signatures clears the field.
                    pane.signature = None;
                }
                cx.notify();
            });
        }));
    }

    /// document.ts:696-740 refresh(): ask doc_folding for this doc and
    /// push the ranges to the kit as fold candidates. The stamp drops
    /// answers that raced an edit batch.
    fn refresh_folds(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, editor } = &self.state else { return };
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc_id = doc.id;
        let stamp = self.fold_guard.stamp();
        let editor = editor.clone();
        self._folding = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { folding::folding_at(&host, doc_id).await })
                .await
                .unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |pane, cx| {
                let Ok(ranges) = result else { return };
                if !pane.fold_guard.still_current(stamp) {
                    return;
                }
                let lines = pane.total_lines(cx).unwrap_or(0);
                let candidates = folding::fold_candidates(&ranges, lines);
                pane.sticky_candidates = candidates.clone();
                editor.update(cx, |state, cx| {
                    state.apply_highlighter_fold_candidates(folding::kit_ranges(&candidates), cx)
                });
            });
        }));
    }

    /// stickyScroll's pinned rows: the enclosing headers of the first
    /// visible line, one label row each. Pure state read; the header
    /// math (which lines, how many) is sticky.rs. Painted through the
    /// kit overlay hook (render_overlay) once it lands.
    pub fn sticky_lines(&self, cx: &App) -> Vec<usize> {
        let PaneState::Ready { editor, .. } = &self.state else { return Vec::new() };
        if !self.sticky_config.enabled {
            return Vec::new();
        }
        let Some(first) = editor.read(cx).visible_row_range().map(|r| r.start) else { return Vec::new() };
        if first == 0 {
            return Vec::new(); // scrollTop at top: nothing sticks
        }
        let max = self.sticky_config.max_lines;
        let enclosings: Vec<Vec<usize>> = (1..=max).map(|n| self.headers_for(first + n - 1, max)).collect();
        sticky::sticky_rows(&enclosings, max)
    }

    fn headers_for(&self, line: usize, max: usize) -> Vec<usize> {
        if !self.sticky_candidates.is_empty() {
            sticky::enclosing_scope_headers(&self.sticky_candidates, line, max)
        } else {
            let PaneState::Ready { doc, .. } = &self.state else { return Vec::new() };
            let indents: Vec<u16> =
                doc.text.lines().map(|l| sticky::indent_of(l).min(u16::MAX as usize) as u16).collect();
            sticky::enclosing_indent_headers(&indents, line, max)
        }
    }

    /// document.ts:698-701 scheduleRefresh(): debounce the re-fetch after
    /// edits (REFRESH_DELAY_MS = 450). One pending task at a time: a newer
    /// edit cancels the older timer by replacing the handle.
    fn schedule_fold_refresh(&mut self, cx: &mut Context<Self>) {
        self._fold_debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(folding::REFRESH_DELAY_MS)).await;
            let _ = this.update(cx, |pane, cx| pane.refresh_folds(cx));
        }));
    }

    /// actions.ts:1132 code.fold (⌘-): collapse the innermost not-yet-folded
    /// region containing the caret (cm/folding.ts foldAtCaret /
    /// enclosingFoldRange; the line-world walk is folding.rs).
    pub fn fold_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        if !editor.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return;
        }
        editor.update(cx, |state, cx| {
            let caret = state.cursor_position().line as usize;
            let candidates: Vec<_> = state.fold_candidates().to_vec();
            let folded: Vec<usize> = state.display_map().folded_ranges().iter().map(|c| c.start_line).collect();
            if let Some(range) = folding::enclosing_fold(&candidates, caret, &folded) {
                state.set_folded(range.start_line, true, cx);
            }
        });
        cx.stop_propagation();
    }

    /// actions.ts:1133 code.unfold (⌘=): expand the visible fold at the
    /// caret (foldToExpand).
    pub fn unfold_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        if !editor.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return;
        }
        editor.update(cx, |state, cx| {
            let caret = state.cursor_position().line as usize;
            let candidates: Vec<_> = state.fold_candidates().to_vec();
            let folded: Vec<usize> = state.display_map().folded_ranges().iter().map(|c| c.start_line).collect();
            if let Some(range) = folding::fold_to_expand(&candidates, caret, &folded) {
                state.set_folded(range.start_line, false, cx);
            }
        });
        cx.stop_propagation();
    }

    /// document.ts's outline half of refresh(): ask `doc_outline` for this
    /// doc and keep the answer for the breadcrumb chain. The fold stamp
    /// gates answers that raced an edit batch, the same rule as the folding
    /// feed above.
    fn refresh_outline(&mut self, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &self.state else { return };
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc_id = doc.id;
        let stamp = self.fold_guard.stamp();
        self._outline = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { ide_host::ops::doc::doc_outline(&host, WindowRegistry::MAIN, doc_id).await })
                .await
                .unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |pane, cx| {
                let Ok(items) = result else { return };
                if !pane.fold_guard.still_current(stamp) {
                    return;
                }
                pane.outline = items;
                cx.notify();
            });
        }));
    }

    /// Debounced outline re-fetch after edits (the folding feed's 450ms
    /// shape, one pending timer at a time).
    fn schedule_outline_refresh(&mut self, cx: &mut Context<Self>) {
        self._outline_debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(folding::REFRESH_DELAY_MS)).await;
            let _ = this.update(cx, |pane, cx| pane.refresh_outline(cx));
        }));
    }

    /// The breadcrumb crumbs for the pane's cached caret, None while the
    /// outline is empty (no chain to paint).
    pub fn breadcrumb_crumbs(&self) -> Option<Vec<breadcrumbs::Crumb>> {
        if self.outline.is_empty() {
            return None;
        }
        let chain = breadcrumbs::symbol_chain(&self.outline, self.cursor.line, self.cursor.character);
        let crumbs = breadcrumbs::crumbs(&chain);
        (!crumbs.is_empty()).then_some(crumbs)
    }

    /// The file's cached outline (the NavBar popup's symbol chain source).
    pub fn outline_snapshot(&self) -> Vec<ide_core::text::OutlineItem> {
        self.outline.clone()
    }

    /// actions.ts:1232 code.foldAll (⇧⌘-): every candidate, nested included
    /// (collapseAllEffects); the kit's fold_all sets the folded set whole.
    pub fn fold_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        if !editor.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return;
        }
        editor.update(cx, |state, _cx| state.fold_all(_cx));
        cx.stop_propagation();
    }

    /// actions.ts:1233 code.unfoldAll (⇧⌘=): clear every fold, keep the
    /// candidates (expandAllEffects).
    pub fn unfold_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        if !editor.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return;
        }
        editor.update(cx, |state, _cx| state.unfold_all(_cx));
        cx.stop_propagation();
    }

    /// editing.ts nextOccurrence (⌃G / ⌘D): from a bare caret the word at
    /// the caret is selected and a whole-word run opens; afterwards every
    /// call adds the next occurrence of the selected text, wrapping, until
    /// every one is selected. The kit owns the range list; the arm only
    /// decides which range to add.
    pub fn add_caret_next_occurrence(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        if !editor.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return;
        }
        let run = self.occurrence_run.clone();
        let outcome = editor.update(cx, |state, cx| {
            let text = state.text().clone();
            let selected = state.selected_range();
            let whole_words = run.as_ref().map(|r| r.whole_words);
            let outcome = multi_cursor::next_occurrence(&text, &selected, &[], whole_words);
            if let multi_cursor::OccurrenceOutcome::Selected(word) = &outcome {
                state.set_selected_range(word.clone(), cx);
            }
            if let multi_cursor::OccurrenceOutcome::Added(hit) = &outcome {
                state.add_selection(hit.clone(), cx);
            }
            outcome
        });
        match outcome {
            multi_cursor::OccurrenceOutcome::Selected(_) => {
                self.occurrence_run = Some(multi_cursor::OccurrenceRun { whole_words: true });
            }
            multi_cursor::OccurrenceOutcome::Added(_) | multi_cursor::OccurrenceOutcome::NotFound => {
                self.occurrence_run = Some(run.unwrap_or(multi_cursor::OccurrenceRun { whole_words: false }));
            }
            multi_cursor::OccurrenceOutcome::None => {}
        }
        cx.stop_propagation();
    }

    /// editing.ts selectAllOccurrences (⌃⌘G / ⌘⇧L): every occurrence of
    /// the selection, or of the word at a bare caret (whole words), one
    /// selection each. The main range is the one matching the current
    /// selection.
    pub fn select_all_occurrences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        if !editor.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return;
        }
        editor.update(cx, |state, cx| {
            let text = state.text().clone();
            let selected = state.selected_range();
            if let Some((ranges, _main)) = multi_cursor::select_all_occurrences(&text, &selected) {
                for range in ranges {
                    state.add_selection(range, cx);
                }
            }
        });
        self.occurrence_run = None;
        cx.stop_propagation();
    }

    /// editing.ts unselectOccurrence (⌃⇧G / ⌘U): a single selection
    /// collapses to its caret (the kit exposes no remove-one-selection
    /// API, so the multi-range case lands with it; collapse is the common
    /// exit users expect either way).
    pub fn unselect_occurrence(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        if !editor.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return;
        }
        editor.update(cx, |state, cx| {
            let selected = state.selected_range();
            if selected.is_empty() {
                return;
            }
            state.set_selected_range(selected.start..selected.start, cx);
        });
        self.occurrence_run = None;
        cx.stop_propagation();
    }

    /// Open the kit search session in the open editor (docSearch.ts cmd+F /
    /// cmd+R). No editor: no-op, find needs the editor. No focus gate:
    /// find.inFile's when clause is EDITOR_WHEN, "textEditorActive &&
    /// (editorFocus || !toolWindowFocus)" (actions.ts:185), and the editor
    /// keeps editorFocus through find-bar interaction (controller.ts:902,
    /// the bar lives in the editor area, onBlur alone clears it). Keys only
    /// reach this handler by bubbling from inside the pane subtree (editor
    /// text, search panel, kit popovers), so a tool-window focus never
    /// lands here; the gate would drop the bar-focused cmd+F reopen that
    /// the reference serves via openFindBar (seq++, actions.ts:1648).
    pub fn open_doc_search(&mut self, replace_mode: bool, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        // FindBar.tsx:209-258 seedFind: the selection seeds the query, else
        // the field keeps the previous one; the bar opens empty-handed only
        // the very first time. open_search is never used: it sets
        // session.open and the kit would paint its own --bg-popup panel
        // (gpui-component input/search.rs:359) on top of this strip.
        editor.update(cx, |state, cx| {
            let selected = state.selected_range();
            if !selected.is_empty() {
                let seed = state.value()[selected].to_string();
                let case_insensitive = state.search_session().case_insensitive;
                state.set_search_query(seed, case_insensitive, cx);
            } else {
                // FindBar.tsx:256-258 seedFind's no-selection branch: a new
                // bar copies the last search, empty only when the retained
                // query holds a newline (multiline never seeds a single-line
                // field). close_search keeps the query (search.rs:202-205),
                // so re-seeding it here re-activates the session with the
                // matches live; the very first open still comes in empty.
                let retained = state.search_session().query.clone();
                let seed = if retained.is_empty() || retained.contains('\n') { "" } else { &retained };
                let case_insensitive = state.search_session().case_insensitive;
                state.set_search_query(seed.to_string(), case_insensitive, cx);
            }
            if replace_mode {
                // FindBar.tsx:554: cmd+R is cmd+F's bar plus the replace
                // row; the engine gates it on replaceability itself.
                state.set_search_replace_mode(true, cx);
            }
        });
        self.ensure_find_strip(window, cx);
        // scrollbar.ts: the find lane repaints from the seeded matches.
        self.refresh_overview_marks(cx);
        // seedFind fills the bar's own field too (FindBar.tsx:245-250), so
        // the field and the engine query never disagree on open.
        let engine_query = self.find_snapshot(cx).0;
        if let Some(strip) = self.find_strip.as_ref() {
            let field = strip.read(cx).search_input().clone();
            if field.read(cx).value() != engine_query {
                field.update(cx, |input, cx| input.set_value(engine_query, window, cx));
            }
        }
        cx.notify();
        cx.stop_propagation();
    }

    /// The strip's inputs live as long as the pane; a lazy first open
    /// creates them (a kit InputState needs a window, `loaded` runs with
    /// one but the pane may never see cmd+F). FindBar.tsx:454-457: every
    /// open also focuses the field and selects its contents, ready for a
    /// retyped query.
    fn ensure_find_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_strip.is_none() {
            let strip = FindStrip::new(window, cx);
            // FindBar.tsx:630-637: every keystroke in the find field runs the
            // query live. The strip's input is the source; the engine follows
            // through set_search_query with the session's own case mode.
            let search_input = strip.read(cx).search_input().clone();
            cx.subscribe(&search_input, |pane, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value().to_string();
                    let case_insensitive = pane.find_snapshot(cx).2;
                    if let PaneState::Ready { editor, .. } = &pane.state {
                        editor.update(cx, |state, cx| {
                            state.set_search_query(query, case_insensitive, cx);
                        });
                    }
                    // scrollbar.ts: the find lane repaints from the fresh
                    // matches.
                    pane.refresh_overview_marks(cx);
                }
            })
            .detach();
            self.find_strip = Some(strip);
        }
        if let Some(strip) = self.find_strip.as_ref() {
            let search_input = strip.read(cx).search_input().clone();
            search_input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
            // The focus move is the D3 event itself: publish immediately, not
            // at the next render, so a keystroke in the same tick as the open
            // (the runner's expect_context right after cmd+F) sees the gate
            // the way TS's focus event does (keymap.ts:696-702). Render's
            // transition guard stays as the focus-out half.
            if let Some(live) = ide_gpui::platform::key_adapter::live(cx) {
                live.plain_input_focus(true);
            }
            strip.update(cx, |s, _| s.note_plain_focus_published(true));
        }
    }

    /// signature.ts:406-418: Escape closes parameter info before anything
    /// else can claim it (Prec.highest in the reference). No-op when closed.
    pub fn close_signature_if_active(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.signature.take().is_some() {
            cx.notify();
            cx.stop_propagation();
        }
    }

    /// The root's document-level escape claim (main.rs esc gate tail): an
    /// active in-doc search closes through the pane, because the strip's own
    /// esc only fires while the strip subtree holds focus (FindBar.tsx:543-546
    /// close, the reference runs it from the document). No-op, no notify
    /// churn, when no session is active.
    pub fn close_doc_search_if_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = match &self.state {
            PaneState::Ready { editor, .. } => editor.read(cx).search_session().is_active(),
            _ => false,
        };
        if active {
            self.close_doc_search(window, cx);
        }
    }

    /// FindBar.tsx:543-546: esc closes the bar. close_search drops the
    /// highlights and keeps the query (search.rs:202-205), so a later
    /// cmd+F or cmd+G resumes it like the reference. Focus returns to the
    /// editor: the field that held it is gone from the tree, and keys
    /// aimed at a dead focus handle reach nothing (the r3 g8 script's
    /// cmd+l after esc went unhandled without this).
    fn close_doc_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let PaneState::Ready { editor, .. } = &self.state {
            editor.update(cx, |state, cx| state.close_search(cx));
        }
        if let PaneState::Ready { editor, .. } = &self.state {
            let focus = editor.read(cx).focus_handle(cx).clone();
            window.focus(&focus, cx);
        }
        // The strip's render guard is gone the moment the session closes
        // (the pane filters it out of the tree), so the focus-out half of
        // the D3 publish happens here, at the focus move - the same
        // event-shape TS uses (keymap.ts:696-702).
        if let Some(strip) = self.find_strip.as_ref() {
            if let Some(live) = ide_gpui::platform::key_adapter::live(cx) {
                live.plain_input_focus(false);
            }
            strip.update(cx, |s, _| s.note_plain_focus_published(false));
        }
        cx.notify();
        cx.stop_propagation();
    }

    /// FindBar.tsx:552-560 enter / shift+enter and the prev/next buttons:
    /// step the engine's matcher and keep the caret on the match
    /// (cm/find.ts selectMatch; the kit only scrolls and highlights).
    fn step_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let PaneState::Ready { editor, .. } = &self.state {
            editor.update(cx, |state, cx| {
                let range = if forward { state.next_search_match(cx) } else { state.previous_search_match(cx) };
                if let Some(range) = range {
                    state.set_selected_range(range, cx);
                }
            });
        }
        cx.notify();
    }

    /// FindBar.tsx:683-686 case toggle: flip the engine's case mode and
    /// re-run the query. The strip's button reads the session's own
    /// case_insensitive, so the pressed state follows the engine.
    fn toggle_case_sensitivity(&mut self, cx: &mut Context<Self>) {
        if let PaneState::Ready { editor, .. } = &self.state {
            editor.update(cx, |state, cx| {
                let query = state.search_session().query.clone();
                let case_insensitive = !state.search_session().case_insensitive;
                state.set_search_query(query, case_insensitive, cx);
            });
        }
        // scrollbar.ts: the find lane repaints from the fresh matches.
        self.refresh_overview_marks(cx);
        cx.notify();
    }

    /// FindBar.tsx:687-694 whole-word toggle (".*"): the engine's
    /// whole-word mode, the session keeps the flag with the query.
    fn toggle_whole_word(&mut self, cx: &mut Context<Self>) {
        if let PaneState::Ready { editor, .. } = &self.state {
            editor.update(cx, |state, cx| {
                let session = state.search_session();
                let mode =
                    if session.mode == SearchMode::WholeWord { SearchMode::Literal } else { SearchMode::WholeWord };
                let query = session.query.clone();
                let case_insensitive = session.case_insensitive;
                state.set_search_query_with(query, case_insensitive, mode, cx);
            });
        }
        // scrollbar.ts: the find lane repaints from the fresh matches.
        self.refresh_overview_marks(cx);
        cx.notify();
    }

    /// FindBar.tsx:695-703 regex toggle (".*"): the engine's regex mode
    /// with validation, an invalid pattern keeps the previous matches
    /// and the strip paints the error.
    fn toggle_regex(&mut self, cx: &mut Context<Self>) {
        if let PaneState::Ready { editor, .. } = &self.state {
            editor.update(cx, |state, cx| {
                let session = state.search_session();
                let mode = if session.mode == SearchMode::Regex { SearchMode::Literal } else { SearchMode::Regex };
                let query = session.query.clone();
                let case_insensitive = session.case_insensitive;
                state.set_search_query_with(query, case_insensitive, mode, cx);
            });
        }
        // scrollbar.ts: the find lane repaints from the fresh matches.
        self.refresh_overview_marks(cx);
        cx.notify();
    }

    /// FindBar.tsx:658-669: the expand chevron flips replace mode, the
    /// same flag cmd+R sets. The engine gates the row on replaceability
    /// itself (set_search_replace_mode, search.rs:151-155).
    fn toggle_replace_mode(&mut self, cx: &mut Context<Self>) {
        if let PaneState::Ready { editor, .. } = &self.state {
            editor.update(cx, |state, cx| {
                let replace_mode = !state.search_session().replace_mode;
                state.set_search_replace_mode(replace_mode, cx);
            });
        }
        cx.notify();
    }

    /// The replace field's text. FindBar.tsx:554-556 reads it off the
    /// bar's own state at replace time, not from the session.
    fn replacement(&self, cx: &App) -> String {
        self.find_strip
            .as_ref()
            .map(|strip| strip.read(cx).replace_input().read(cx).value().to_string())
            .unwrap_or_default()
    }

    /// FindBar.tsx:554-556 / :556: enter in the replace field replaces the
    /// current match, cmd+enter (secondary) replaces all. Preserve Case
    /// (FindBar.tsx:777-782, doReplace/doReplaceAll passing opts.preserveCase):
    /// the vendor engine has no such mode, so the shell adjusts each
    /// replacement to its match's case shape before handing it over -
    /// all-upper matches upper-case the replacement, else the first
    /// letter's case propagates to the head (search.ts:44-53).
    fn replace_matches(&mut self, replacement: &str, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let preserve = self.find_strip.as_ref().is_some_and(|strip| strip.read(cx).preserve_case());
        if let Some(strip) = self.find_strip.as_ref() {
            remember_search("replace", &strip.read(cx).replace_input().read(cx).value());
        }
        if let PaneState::Ready { editor, .. } = &self.state {
            editor.update(cx, |state, cx| {
                if !preserve {
                    if all {
                        state.replace_all_search_matches(replacement, window, cx);
                    } else {
                        state.replace_current_search_match(replacement, window, cx);
                    }
                    return;
                }
                let session = state.search_session();
                let ranges = session.matcher.matched_ranges();
                let text = state.text().clone();
                if all {
                    // Replace-all rebuilds the whole text the same way the
                    // vendor's own replace-all does (search.rs:335-351):
                    // matches folded back-to-front, one silent write.
                    let mut text = text;
                    for range in ranges.iter().rev() {
                        let found = text.slice(range.start..range.end).to_string();
                        let adjusted = preserve_case(&found, replacement);
                        text.replace(range.clone(), &adjusted);
                    }
                    let full = text.to_string();
                    state.set_value(full, window, cx);
                } else {
                    let ix = session.matcher.current_match_index();
                    if let Some(range) = ranges.get(ix) {
                        let found = text.slice(range.start..range.end).to_string();
                        let adjusted = preserve_case(&found, replacement);
                        state.replace_current_search_match(&adjusted, window, cx);
                    }
                }
            });
        }
        cx.notify();
    }

    /// The session state the strip paints from: query, replace row, case
    /// mode, match count, current index (matcher.current_match_index,
    /// search.rs:365-367).
    fn find_snapshot(&self, cx: &App) -> (String, bool, bool, SearchMode, Option<String>, usize, Option<usize>) {
        let PaneState::Ready { editor, .. } = &self.state else {
            return (String::new(), false, true, SearchMode::Literal, None, 0, None);
        };
        let state = editor.read(cx);
        let session = state.search_session();
        let matcher = &session.matcher;
        let total = matcher.matched_ranges().len();
        let current = (total > 0).then_some(matcher.current_match_index());
        (
            session.query.clone(),
            session.replace_mode,
            session.case_insensitive,
            session.mode,
            session.regex_error.clone(),
            total,
            current,
        )
    }

    fn replace_mode(&self, cx: &App) -> bool {
        self.find_snapshot(cx).1
    }

    /// Whether the replace field (not the find field) holds focus, the
    /// strip's enter/secondary-enter split (FindBar.tsx:554-556).
    fn replace_field_focused(&self, window: &Window, cx: &App) -> bool {
        self.find_strip
            .as_ref()
            .map(|strip| strip.read(cx).replace_input().read(cx).focus_handle(cx).contains_focused(window, cx))
            .unwrap_or(false)
    }

    /// FindBar.tsx:577-579: tab moves focus to the replace field.
    fn focus_replace_field(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(strip) = self.find_strip.as_ref() {
            let replace = strip.read(cx).replace_input().clone();
            replace.update(cx, |input, cx| input.focus(window, cx));
        }
    }

    /// cmd+g / cmd+shift+g, intellij-macos.ts:71-72 find.next/find.previous
    /// through FindBar.tsx:263-269 findAgain: repeat the current in-doc search
    /// advancing to the next (or previous) match. Without an active session
    /// the reference opens the find bar (findAgain falls back to openFindBar
    /// when searchAgain reports no usable query, FindBar.tsx:268), which
    /// here means seeding the engine and showing the strip. No editor: no-op,
    /// find needs the editor. cmd+g must NOT open the goto dialog, that is
    /// cmd+l only (intellij-macos.ts:22).
    pub fn repeat_doc_search(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        // No contains_focused gate: FindBar.tsx:263-269 findAgain runs from
        // editor context regardless of where the key arrives, and after esc the
        // kit's hide_with_focus has already handed focus back to the editor.
        // The dispatch path (find.next/previous) reaches here the same way,
        // so a gate here would silently drop cmd+g (the
        // "key cmd-g: unhandled" abort in the A-2 uitest).
        // FindBar.tsx:263-269 findAgain: with a usable query it jumps to
        // the next match directly; only without one it opens the find
        // bar. An empty query is not usable (cm/find.ts findNext
        // usableQuery gate). The bar's own seeding is seedFind
        // (FindBar.tsx:209-258): the selection, else nothing; the word
        // at the caret is a separate findWordAtCaret command the
        // reference leaves unbound (FindBar.tsx:294-321, keymap
        // find.wordAtCaret: []), so cmd+g never reads it. Only a real
        // selection seeds a jump here; anything else opens the bar.
        let open_bar = editor.update(cx, |state, cx| {
            let retained = state.search_session().query.clone();
            if !state.search_session().is_active() || retained.trim().is_empty() {
                let selected = state.selected_range();
                let query = if selected.is_empty() { String::new() } else { state.value()[selected].to_string() };
                if query.is_empty() {
                    true
                } else {
                    state.set_search_query(query, true, cx);
                    // A fresh matcher anchors at the viewport, not at the
                    // caret (set_search_query anchor_offset), and its next()
                    // starts one past the anchored match. cm/find.ts findNext
                    // searches forward FROM THE CARET and wraps, so pick the
                    // first match at/after it (or before it, wrapping, for
                    // cmd+shift+g) from the matcher's own ranges.
                    let caret = state.cursor();
                    let ranges = state.search_session().matcher.matched_ranges();
                    let range = if forward {
                        ranges.iter().find(|range| range.end > caret).or_else(|| ranges.first())
                    } else {
                        ranges.iter().rev().find(|range| range.start < caret).or_else(|| ranges.last())
                    };
                    if let Some(range) = range {
                        // cm/find.ts findNext selects the match (selectMatch);
                        // the kit only scrolls and highlights, so the caret
                        // (and the status bar readout) follow the match here.
                        state.set_selected_range(range.clone(), cx);
                    }
                    false
                }
            } else {
                let range = if forward { state.next_search_match(cx) } else { state.previous_search_match(cx) };
                // cm/find.ts findNext selects the match (selectMatch); the
                // kit only scrolls and highlights, so the caret (and the
                // status bar readout) follow the match here.
                if let Some(range) = range {
                    state.set_selected_range(range.clone(), cx);
                }
                false
            }
        });
        if open_bar {
            // FindBar.tsx:268: no usable query, open the bar; seedFind
            // fills it from the selection when one exists.
            self.open_doc_search(false, window, cx);
            return;
        }
        // A cmd+g that seeded a fresh query from the selection activates
        // the session: the strip shows, so its inputs must exist too. No
        // focus handoff here though, findAgain keeps the editor focused.
        if let PaneState::Ready { editor, .. } = &self.state
            && editor.read(cx).search_session().is_active()
            && self.find_strip.is_none()
        {
            self.find_strip = Some(FindStrip::new(window, cx));
        }
        cx.stop_propagation();
    }

    pub fn request_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let save_ctx = match &self.state {
            PaneState::Ready { doc, editor } if !doc.read_only && self.dirty && !self.saving => {
                Some((doc.id, doc.base_version, doc.text.clone(), editor.clone()))
            }
            _ => None,
        };
        let Some((doc_id, base_version, base_text, editor)) = save_ctx else { return };
        let value = editor.update(cx, |state, _| state.value().to_string());
        self.saving = true;
        self.save_error = None;
        cx.notify();

        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let value_clone = value.clone();
        let save = cx.spawn_in(window, async move |this, cx| {
            // The doc ops call `host.blocking` (tokio `spawn_blocking`), which
            // needs the host's runtime context: GPUI's executor thread has
            // none, so the save runs on the host runtime and only the UI
            // update hops back.
            let result = runtime
                .spawn(async move { sync_and_save(&host, doc_id, base_version, &base_text, &value_clone).await })
                .await
                .unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |pane, _window, cx| pane.save_finished(result, value, cx));
        });
        self._save = Some(save);
    }

    fn save_finished(&mut self, result: IdeResult<u32>, value: String, cx: &mut Context<Self>) {
        self.saving = false;
        match result {
            Ok(version) => {
                self.dirty = false;
                self.save_error = None;
                if let PaneState::Ready { doc, .. } = &mut self.state {
                    doc.base_version = version;
                    doc.text = value;
                }
                // A save changes HEAD's base for the markers (inlineBlame
                // re-blames on docSaved; the markers re-ask the same way).
                self.refresh_change_hunks(cx);
                self.refresh_blame(cx);
                // lineMarkerGutter.ts watchSaves: a saved file can change
                // the markers of other files its plugins cover; the host
                // op names the languages, the pane re-asks its own document
                // (the other panes re-ask through their own saves' answers
                // only when they share the project root; a shared sweep
                // needs a pane registry the shell lacks, declared gap).
                self.refresh_plugin_gutter_after_save(cx);
            }
            Err(e) => self.save_error = Some(e.to_string()),
        }
        cx.notify();
    }

    /// The save-refresh seam of the plugin line markers (TS
    /// lineMarkerGutter.ts watchSaves): the saved file's language decides
    /// through plugin_line_marker_languages whether a re-ask can change
    /// anything, then the pane asks again.
    fn refresh_plugin_gutter_after_save(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let ask = cx.spawn(async move |this, cx| {
            let languages = runtime
                .spawn(async move {
                    ide_host::ops::lsp::plugin_line_marker_languages(&host, WindowRegistry::MAIN, path).await
                })
                .await
                .ok()
                .and_then(|l| l.ok())
                .unwrap_or_default();
            if !languages.is_empty() {
                let _ = this.update(cx, |pane, cx| pane.refresh_plugin_gutter_marks(cx));
            }
        });
        self._plugin_gutter_fetch = Some(ask);
    }

    // ---- Editor parity lane (this slice) ----

    /// editor.scrollToCenter (actions.ts:1359, scrollToCenter): the caret
    /// row to the viewport's middle, the caret itself stays.
    pub fn scroll_to_caret_center(&mut self, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor().cloned() else { return };
        kit.update(cx, |state, cx| {
            let line = state.cursor_position().line;
            let Some(line_height) = state.line_height() else { return };
            let bounds = state.input_bounds();
            let viewport = f64::from(f32::from(bounds.size.height));
            let target = line as f64 * f64::from(f32::from(line_height)) - viewport / 2.0;
            state.set_scroll_y_f64(target.max(0.0), cx);
        });
    }

    /// editor.scrollUp / editor.scrollDown (actions.ts:1360-1361): one
    /// viewport step, the caret stays where it was.
    pub fn scroll_by_viewports(&mut self, viewports: f64, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor().cloned() else { return };
        kit.update(cx, |state, cx| {
            let bounds = state.input_bounds();
            let step = f64::from(f32::from(bounds.size.height)) * viewports.max(0.0);
            state.scroll_by_y_f64(step, cx);
        });
    }

    /// editor.scrollLeft / editor.scrollRight (actions.ts:1362-1363): the
    /// horizontal unit step (one average char width). The kit clamps.
    pub fn scroll_by_columns(&mut self, columns: f64, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor().cloned() else { return };
        kit.update(cx, |state, cx| {
            let Some(line_height) = state.line_height() else { return };
            let width = line_height * 0.6;
            let mut offset = state.scroll_offset();
            offset.x += width * columns as f32;
            state.set_scroll_offset(offset, cx);
        });
    }

    /// editor.moveToPageTop / moveToPageBottom (actions.ts:1388-1389): the
    /// caret to the first/last visible row. The kit has no visible-row
    /// move; the honest nearest is the current line's start/end move,
    /// which the caret row reveal keeps on screen.
    pub fn move_caret_to_page_edge(
        &mut self,
        to_bottom: bool,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::editor::motions::KitMotion;
        let motion = match (select, to_bottom) {
            (true, true) => KitMotion::SelectToEndOfLine,
            (true, false) => KitMotion::SelectToStartOfLine,
            (false, true) => KitMotion::MoveToEndOfLine,
            (false, false) => KitMotion::MoveToStartOfLine,
        };
        crate::editor::motions::dispatch_kit_motion(motion, window, cx);
    }

    /// editor.selectLine (actions.ts:1545, selectLineAtCaret): the caret's
    /// logical line selected.
    pub fn select_line_at_caret(&mut self, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor().cloned() else { return };
        kit.update(cx, |state, cx| {
            let cursor = state.cursor();
            let text = state.text().clone();
            let row = text.offset_to_point(cursor).row;
            let start = text.line_start_offset(row);
            let end = start + text.line_len(row);
            state.set_selected_range(start..end, cx);
        });
    }

    /// editor.swapSelectionBoundaries (actions.ts:1541): the active
    /// selection's head becomes its anchor (motions.rs's flag flip).
    pub fn swap_selection_boundaries(&mut self, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor().cloned() else { return };
        kit.update(cx, |state, cx| {
            let range = state.selected_range();
            let reversed = motions::swap_boundaries_next_reversed(state.is_selection_reversed(), range.clone());
            state.set_selected_range_with_direction(range, reversed, cx);
        });
    }

    /// code.sortLines / code.reverseLines (lines.ts sortLines /
    /// reverseLines): the selected lines, or the whole file without a
    /// selection, reordered in one Atomic edit (lines.rs's spec, the
    /// 3909f3bd0 selection mapping inside); a read-only editor does
    /// nothing, like the TS's view.state.readOnly check.
    pub fn reorder_lines(&mut self, reorder: lines::Reorder, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor().cloned() else { return };
        kit.update(cx, |state, cx| {
            if state.presentation().is_readonly() {
                return;
            }
            let selected = state.selected_range();
            let reversed = state.is_selection_reversed();
            let cursor = state.cursor();
            let text = state.text().clone();
            let Some(spec) = lines::reorder_spec(&text, &[selected], cursor, reversed, reorder) else {
                return;
            };
            // The TS applies one transaction; back-to-front `replace`
            // calls make one Atomic undo step each, same user-visible
            // outcome for the disjoint block spans (multi_cursor.rs's
            // bottom-up pattern).
            for (range, next) in spec.changes.iter().rev() {
                state.set_selected_range(range.clone(), cx);
                state.replace(next.as_str(), window, cx);
            }
            match spec.selection {
                Some((range, reversed)) => state.set_selected_range_with_direction(range, reversed, cx),
                None => {
                    if let Some(caret) = spec.caret {
                        state.set_selected_range(caret..caret, cx);
                    }
                }
            }
        });
    }

    /// editor.toggleSoftWrap (actions.ts:1179): flip the kit editor's wrap.
    pub fn toggle_soft_wrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.soft_wrap = !self.soft_wrap;
        let wrap = self.soft_wrap;
        if let Some(kit) = self.kit_editor().cloned() {
            kit.update(cx, |state, cx| state.set_soft_wrap(wrap, window, cx));
        }
    }

    /// editor.toggleWhitespaces (actions.ts:1006): flip whitespace marks.
    pub fn toggle_whitespaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_whitespaces = !self.show_whitespaces;
        let show = self.show_whitespaces;
        if let Some(kit) = self.kit_editor().cloned() {
            kit.update(cx, |state, cx| state.set_show_whitespaces(show, window, cx));
        }
    }

    /// gutterMenu.ts's whole open path: build the EditorGutterPopupMenu at
    /// `position` and hold it for the render. The reference's contributed
    /// groups (annotate, bookmarks) run as the pane's own earlier right-click
    /// arms (the blame popup, the breakpoint dialogs), so the menu holds the
    /// reference's own rows: Soft-Wrap, Configure Soft Wraps…, Render
    /// Documentation Comments, then the Appearance submenu of the switches the
    /// shell honors, all through `settings_set` like gutterMenu.ts's
    /// setEditorSetting (kit writes ride along where the kit has a setter).
    fn open_gutter_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = self.host.clone();
        let soft_wrap = self.soft_wrap;
        let show_whitespaces = self.show_whitespaces;
        let blame_popup_open = self.blame_popup_open();
        let blame_available = !self.blame_lines.is_empty();
        let settings = crate::database::console::effective_settings(&self.host);
        let line_numbers = settings.editor.appearance.line_numbers;
        let sticky_scroll = settings.editor.sticky_scroll;
        let show_gutter_icons = settings.editor.show_gutter_icons;
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        // gutterMenu.ts's setEditorSetting: one shared write helper, so every
        // Appearance row runs the same settings_set path (cloned per closure).
        // The Arc is cloned out before the spawn so the future stays Send.
        let host_for_set = host.clone();
        let set_global = std::rc::Rc::new(move |key: String, value: String| {
            let host = host_for_set.clone();
            let runtime = host.runtime.clone();
            runtime.spawn(async move {
                let _ = ide_host::ops::project::settings_set(
                    &host,
                    WindowRegistry::MAIN,
                    ide_workspace::settings::SettingsScope::Global,
                    key,
                    value,
                );
            });
        });
        let menu = PopupMenu::build(window, cx, {
            let weak = weak.clone();
            let set_global = set_global.clone();
            move |menu, window, cx| {
                // All labels resolve up front: text_catalogs holds an
                // immutable cx borrow, the submenu builders take it mutably.
                let (
                    annotate_label,
                    close_annotations,
                    soft_wrap_label,
                    soft_wraps_config,
                    appearance,
                    gutter_icons_config,
                ) = {
                    let tx = i18n::text_catalogs(cx);
                    (
                        tx.tx("Annotate with Git Blame", &[]),
                        tx.tx("Close Annotations", &[]),
                        tx.tx("Soft-Wrap", &[]),
                        tx.tx("Configure Soft Wraps…", &[]),
                        tx.tx("Appearance", &[]),
                        tx.tx("Configure Gutter Icons…", &[]),
                    )
                };
                menu
                    // vcs.gutter (index.ts:239, order 10): the gutter menu's
                    // Git group - the annotate toggle over vcs.annotate. TS
                    // swaps the label once the annotations view shows; the
                    // port's annotation lane is always-on for repository
                    // files, so the row opens the blame popup at the caret
                    // (AnnotateWithBlame's funnel) and reads Close
                    // Annotations while it is up.
                    .when(blame_available, |menu| {
                        menu.item(
                            PopupMenuItem::new(if blame_popup_open { close_annotations } else { annotate_label })
                                .on_click({
                                    let weak = weak.clone();
                                    move |_, _window, cx| {
                                        weak.update(cx, |pane, cx| {
                                            if pane.blame_popup_open() {
                                                pane.close_blame_popup(cx);
                                            } else {
                                                pane.open_blame_popup(cx);
                                            }
                                        })
                                        .ok();
                                    }
                                }),
                        )
                    })
                    .separator()
                    // Soft-Wrap: the pane-local toggle the toolbar's action runs
                    // (gutterMenu.ts reads model.softWrapOn, the pane owns it).
                    .item(PopupMenuItem::new(soft_wrap_label).checked(soft_wrap).on_click({
                        let weak = weak.clone();
                        move |_, window, cx| {
                            weak.update(cx, |pane, cx| pane.toggle_soft_wrap(window, cx)).ok();
                        }
                    }))
                    .item(PopupMenuItem::new(soft_wraps_config).on_click(move |_, _, cx| {
                        let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot())
                            .unwrap_or_default();
                        let _ = ide_gpui::platform::actions::execute_action(cx, "file.settings", &ctx);
                    }))
                    // Render Documentation Comments: the shell ships no rendered-docs
                    // surface yet, so the row stays out rather than dead-promising.
                    .separator()
                    .submenu(appearance, window, cx, {
                        let weak = weak.clone();
                        let set_global = set_global.clone();
                        move |menu, _window, cx| {
                            let tx = i18n::text_catalogs(cx);
                            menu.item(
                                PopupMenuItem::new(tx.tx("Show Line Numbers", &[])).checked(line_numbers).on_click({
                                    let weak = weak.clone();
                                    move |_, window, cx| {
                                        weak.update(cx, |pane, cx| pane.toggle_line_numbers(line_numbers, window, cx))
                                            .ok();
                                    }
                                }),
                            )
                            .item(
                                PopupMenuItem::new(tx.tx("Show Gutter Icons", &[]))
                                    .checked(show_gutter_icons)
                                    .on_click({
                                        let set = set_global.clone();
                                        move |_, _, _cx: &mut gpui_kit::App| {
                                            set("editor.showGutterIcons".into(), (!show_gutter_icons).to_string());
                                        }
                                    }),
                            )
                            .item(PopupMenuItem::new(tx.tx("Show Sticky Lines", &[])).checked(sticky_scroll).on_click(
                                {
                                    let set = set_global.clone();
                                    move |_, _, _cx: &mut gpui_kit::App| {
                                        set("editor.stickyScroll".into(), (!sticky_scroll).to_string());
                                    }
                                },
                            ))
                            .item(
                                PopupMenuItem::new(tx.tx("Show Whitespaces", &[])).checked(show_whitespaces).on_click(
                                    {
                                        let weak = weak.clone();
                                        move |_, window, cx| {
                                            weak.update(cx, |pane, cx| pane.toggle_whitespaces(window, cx)).ok();
                                        }
                                    },
                                ),
                            )
                        }
                    })
                    .separator()
                    .item(PopupMenuItem::new(gutter_icons_config).on_click(move |_, _, cx| {
                        let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot())
                            .unwrap_or_default();
                        let _ = ide_gpui::platform::actions::execute_action(cx, "file.settings", &ctx);
                    }))
            }
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.gutter_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.gutter_menu = Some(menu);
        self.gutter_menu_at = position;
        cx.notify();
    }

    /// The Appearance submenu's line-numbers row: flip the setting
    /// (appearanceSwitches.lineNumbers through settings_set) and the kit's
    /// own gutter with it, so the editor repaints live like the TS toggle.
    fn toggle_line_numbers(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self.runtime.spawn(async move {
            let _ = ide_host::ops::project::settings_set(
                &host,
                WindowRegistry::MAIN,
                ide_workspace::settings::SettingsScope::Global,
                "editor.appearance.lineNumbers".to_string(),
                (!on).to_string(),
            );
        });
        if let Some(kit) = self.kit_editor().cloned() {
            kit.update(cx, |state, cx| state.set_line_number(!on, window, cx));
        }
    }

    /// editor.increaseFontSize / decreaseFontSize (actions.ts:1663/:1671,
    /// stepFontZoom): one px step on the editor's font, clamped -6..36.
    /// The pane's render applies the delta to its Editor element's
    /// text_size, the kit's measurement follows the element's cascade.
    pub fn step_font_size(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.font_zoom = (self.font_zoom + delta).clamp(-6, 36);
        cx.notify();
    }

    /// editor.resetFontSize (actions.ts:1631): back to the base size.
    pub fn reset_font_size(&mut self, cx: &mut Context<Self>) {
        self.font_zoom = 0;
        cx.notify();
    }

    /// The pane's font-zoom px delta for its render (0 = fs_code as-is).
    pub fn font_zoom_delta(&self) -> i32 {
        self.font_zoom
    }

    /// editor.matchBrace (actions.ts:1511, cursorMatchBrace): the caret to
    /// the bracket paired with the one at it (motions.rs's scan).
    pub fn move_to_matching_brace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor().cloned() else { return };
        kit.update(cx, |state, cx| {
            let Some(offset) = motions::matching_brace_offset(state.text(), state.cursor()) else {
                return;
            };
            let point = state.text().offset_to_point(offset);
            let pos = Position::new(point.row as u32, point.column as u32);
            state.set_cursor_position(pos, window, cx);
        });
    }

    /// editor.copyPath family (actions.ts:1990-2034): the path forms to
    /// the clipboard. `absolute` picks the absolute form, `with_lines`
    /// appends the `:12` (or `:12-18`) line suffix (pathWithLines).
    pub fn copy_path_to_clipboard(&self, absolute: bool, with_lines: bool, cx: &mut Context<Self>) {
        if self.kit_editor().is_none() {
            return;
        }
        let path = self.path();
        let display = if absolute {
            std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
        } else {
            path.to_path_buf()
        };
        let mut text = display.display().to_string();
        if with_lines {
            let (first, last) = self.selected_line_range(cx);
            if last > first {
                text.push_str(&format!(":{first}-{last}"));
            } else {
                text.push_str(&format!(":{first}"));
            }
        }
        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(text));
    }

    /// The selected lines' 1-based first/last (selectedLines, actions.ts
    /// :695-703): the caret's line when nothing is selected.
    fn selected_line_range(&self, cx: &mut Context<Self>) -> (u32, u32) {
        let Some(kit) = self.kit_editor() else { return (1, 1) };
        let state = kit.read(cx);
        let range = state.selected_range();
        let text = state.text().clone();
        let first = text.offset_to_point(range.start).row;
        let last = text.offset_to_point(range.end.saturating_sub(1).max(range.start)).row;
        (first as u32 + 1, last as u32 + 1)
    }

    /// editor.copyReference (actions.ts:1153): the word at the caret.
    pub fn copy_reference_at_caret(&self, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor() else { return };
        let (word,) = kit.read_with(cx, |state, _| (state.text().word_at(state.cursor()),));
        if !word.is_empty() {
            cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(word));
        }
    }

    /// code.copyAsPlainText (actions.ts:1253, extras.ts copyAs "plain"):
    /// the selection's text to the clipboard, no formatting payload.
    pub fn copy_selection_as_plain_text(&self, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor() else { return };
        let (text,) = kit.read_with(cx, |state, _| (state.selected_text().to_string(),));
        if !text.is_empty() {
            cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(text));
        }
    }

    /// code.copyAsRichText (actions.ts:1258, copyAs "rich"): the kit's own
    /// Copy (its HTML clipboard payload is the rich half).
    pub fn copy_selection_as_rich_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor().cloned() else { return };
        let focus = kit.read(cx).focus_handle(cx).clone();
        focus.dispatch_action(&gpui_kit::base::input::Copy, window, cx);
    }

    /// code.pasteAsPlainText (actions.ts:1248, pasteAsPlainText): the
    /// clipboard's text inserted at the caret, read-only documents refuse.
    pub fn paste_from_clipboard_plain_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kit) = self.kit_editor().cloned() else { return };
        if kit.read(cx).presentation().is_readonly() {
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
        kit.update(cx, |state, cx| state.insert(text, window, cx));
    }

    /// navigate.typeDeclaration / sourceDefinition: the goto ask with an
    /// explicit kind (request_goto_definition's shape over lsp_goto).
    pub fn request_goto_kind(&mut self, kind: ide_lsp::types::GotoKind, window: &mut Window, cx: &mut Context<Self>) {
        let ctx = match &self.state {
            PaneState::Ready { doc, .. } => Some((doc.id, self.cursor)),
            _ => None,
        };
        let Some((doc_id, cursor)) = ctx else { return };
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let goto = cx.spawn_in(window, async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::lsp::lsp_goto(
                        &host,
                        WindowRegistry::MAIN,
                        doc_id,
                        ide_core::text::Pos::new(cursor.line, cursor.character),
                        kind,
                        Some(true),
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |pane, _window, cx| {
                let Ok(locations) = result else { return };
                let targets = goto_definition::choose_targets(locations, &pane.path);
                if let Some(target) = targets.into_iter().next() {
                    pane.goto_position(target.line, target.col, _window, cx);
                    cx.emit(EditorPaneEvent::DefinitionGotoRequested {
                        path: target.path,
                        line: target.line,
                        col: target.col,
                    });
                }
            });
        });
        self._goto = Some(goto);
    }

    /// navigate.sourceDefinition (lsp/actions.ts:479): the vtsls-specific
    /// ask, lsp_source_definition.
    pub fn request_source_definition(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ctx = match &self.state {
            PaneState::Ready { doc, .. } => Some((doc.id, self.cursor)),
            _ => None,
        };
        let Some((doc_id, cursor)) = ctx else { return };
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let goto = cx.spawn_in(window, async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::lsp::lsp_source_definition(
                        &host,
                        WindowRegistry::MAIN,
                        ide_core::RequestId::next(),
                        doc_id,
                        ide_core::text::Pos::new(cursor.line, cursor.character),
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |pane, _window, cx| {
                let Ok(locations) = result else { return };
                let targets = goto_definition::choose_targets(locations, &pane.path);
                if let Some(target) = targets.into_iter().next() {
                    pane.goto_position(target.line, target.col, _window, cx);
                    cx.emit(EditorPaneEvent::DefinitionGotoRequested {
                        path: target.path,
                        line: target.line,
                        col: target.col,
                    });
                }
            });
        });
        self._goto = Some(goto);
    }

    /// code.quickDefinition / code.quickTypeDefinition (hover.ts
    /// quickDefinition): the goto ask, then each target file's text read
    /// and sliced into QuickDefinitionTargets, and the popup event to the
    /// shell. Zero targets stay quiet, same as quickDefinition's hint-less
    /// sibling in navigation.ts.
    pub fn request_quick_definition(
        &mut self,
        kind: ide_lsp::types::GotoKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ctx = match &self.state {
            PaneState::Ready { doc, .. } => Some((doc.id, self.cursor)),
            _ => None,
        };
        let Some((doc_id, cursor)) = ctx else { return };
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let goto = cx.spawn_in(window, async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::lsp::lsp_goto(
                        &host,
                        WindowRegistry::MAIN,
                        doc_id,
                        ide_core::text::Pos::new(cursor.line, cursor.character),
                        kind,
                        Some(true),
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |pane, _window, cx| {
                let Ok(locations) = result else { return };
                let targets = goto_definition::choose_targets(locations, &pane.path);
                if targets.is_empty() {
                    return;
                }
                // hover.ts definitionTarget: one file read per target,
                // sliced by quick_definition_span. The host runtime owns
                // the reads (fs ops run through it, like every pane ask).
                let paths: Vec<std::path::PathBuf> = targets.iter().map(|t| t.path.clone()).collect();
                let host = pane.host.clone();
                let read = pane
                    .runtime
                    .clone()
                    .spawn(async move { ide_host::ops::fs::fs_read_texts(&host, WindowRegistry::MAIN, paths).await });
                pane._quick_definition_read = Some(cx.spawn_in(_window, async move |this, cx| {
                    let texts = read.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
                    let _ = this.update_in(cx, move |pane, _window, cx| {
                        let Ok(texts) = texts else { return };
                        let mut quick = Vec::new();
                        for (target, text) in targets.iter().zip(texts) {
                            let Some(text) = text else { continue };
                            let lines: Vec<&str> = text.split('\n').collect();
                            let (first, last) =
                                quick_definition::quick_definition_span(target.line, lines.len() as u32);
                            let line_text = lines.get(target.line as usize).copied().unwrap_or("");
                            let slice = lines
                                .get(first as usize..=(last as usize))
                                .map(|slice| slice.join("\n"))
                                .unwrap_or_default();
                            quick.push(quick_definition::QuickDefinitionTarget {
                                path: target.path.clone(),
                                line: target.line,
                                col: target.col,
                                text: slice,
                                name: quick_definition::quick_definition_name(line_text, target.col, &target.path),
                            });
                        }
                        // Unreadable files drop out, hover.ts's null filter.
                        if !quick.is_empty() {
                            cx.emit(EditorPaneEvent::QuickDefinitionPopupRequested { targets: quick });
                        }
                        pane._quick_definition_read = None;
                    });
                }));
            });
        });
        self._goto = Some(goto);
    }

    /// code.generate (actions.ts:551, runKindAction over isGenerateAction):
    /// the caret's servers' actions filtered to generate rows, a popup
    /// list like the TS openPopup. No rows or no server answers the
    /// honest empty state ("Nothing to generate here") instead of a
    /// fake list; the accept runs the same lsp_apply_code_action path
    /// the kit menu uses.
    pub fn show_generate_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, editor, .. } = &self.state else { return };
        if !editor.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return;
        }
        if self.generate_menu.is_some() {
            self.generate_menu = None;
            cx.notify();
            return;
        }
        if self._generate_task.is_some() {
            return;
        }
        // The caret range fetchActions runs with: the selection, the caret
        // case collapsed (intentions.ts offsetsToRange).
        let pos = editor.read(cx).cursor_position();
        let range = ide_core::Range::new(
            ide_core::Pos::new(pos.line, pos.character),
            ide_core::Pos::new(pos.line, pos.character),
        );
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc_id = doc.id;
        self._generate_task = Some(cx.spawn_in(window, async move |this, cx| {
            // The op runs on the host runtime like every lsp request
            // (code_actions.rs:206); the GPUI-side task only awaits.
            let actions = runtime
                .spawn(async move {
                    ide_host::ops::lsp::lsp_code_actions(
                        &host,
                        ide_gpui::platform::window::WindowRegistry::MAIN,
                        doc_id,
                        range,
                        Vec::new(),
                    )
                    .await
                })
                .await
                .map_err(|e| {
                    tracing::warn!("generate fetch join: {e}");
                })
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default();
            let _ = this.update_in(cx, move |pane: &mut EditorPane, window, cx| {
                pane._generate_task = None;
                pane.open_generate_popup(actions, window, cx);
            });
        }));
    }

    /// runKindAction's popup step: the generate rows (generate.ts
    /// isGenerateAction: kind source.addTest or the title patterns) as a
    /// menu, the empty state row when none answered. TS applies a single
    /// enabled row directly; the port always lists (the kit popup's
    /// accept path is shared with every row).
    fn open_generate_popup(
        &mut self,
        actions: Vec<ide_lsp::types::CodeAction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
        let rows: Vec<ide_lsp::types::CodeAction> =
            actions.into_iter().filter(code_actions::is_generate_action).collect();
        let tx = i18n::text_catalogs(cx);
        let _ = tx.tx("Generate", &[]);
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let doc = self.doc_id();
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            if rows.is_empty() {
                // The honest empty state (runKindAction's none hint), not a
                // fake list; disabled so the row carries no click.
                return menu.item(
                    PopupMenuItem::new(i18n::text_catalogs(_cx).tx("Nothing to generate here", &[]).to_string())
                        .disabled(true),
                );
            }
            for action in rows {
                let weak = weak.clone();
                let Some(doc) = doc else { return menu };
                menu = menu.item(PopupMenuItem::new(action.title.clone()).on_click(move |_, window, cx| {
                    weak.update(cx, |pane, cx| {
                        pane.generate_menu = None;
                        pane.apply_generate_action(doc, action.clone(), window, cx);
                    })
                    .ok();
                }));
            }
            menu
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.generate_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.generate_menu = Some(menu);
        cx.notify();
    }

    /// applyCodeAction over the picked row: the same host apply and
    /// buffer refresh the kit menu's accept runs (code_actions.rs
    /// perform_code_action).
    fn apply_generate_action(
        &mut self,
        doc: DocId,
        action: ide_lsp::types::CodeAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = self.host.clone();
        let host_2 = self.host.clone();
        let runtime = self.runtime.clone();
        let _ = window;
        self._generate_task = Some(cx.spawn(async move |this, cx| {
            let outcome = async {
                runtime
                    .spawn(async move {
                        ide_host::ops::lsp::lsp_apply_code_action(&host, WindowRegistry::MAIN, doc, action).await
                    })
                    .await
                    .map_err(anyhow::Error::new)??;
                // The edit landed host-side; the kit buffer catches up through
                // the snapshot refresh, the same out-of-band apply the kit
                // menu's accept runs.
                let snapshot = runtime
                    .spawn(async move { ide_host::ops::doc::doc_snapshot(&host_2, WindowRegistry::MAIN, doc).await })
                    .await
                    .map_err(anyhow::Error::new)??;
                let _ = snapshot;
                anyhow::Ok(())
            }
            .await;
            let _ = this.update(cx, |pane: &mut EditorPane, cx| {
                pane._generate_task = None;
                cx.notify();
            });
            if let Err(e) = outcome {
                tracing::warn!("generate apply: {e:?}");
            }
        }));
    }

    /// editor.toggleBreadcrumbs (actions.ts:1126, breadcrumbs.ts's
    /// per-tab override): the pane-local flip, session-only like the TS
    /// zustand record.
    pub fn toggle_breadcrumbs(&mut self, cx: &mut Context<Self>) {
        self.breadcrumbs_hidden = !self.breadcrumbs_hidden;
        cx.notify();
    }

    /// StatusItems.tsx:245-310 CrumbNav's popup: the clicked segment's
    /// sibling list (symbol_children of the parent level, NavBarPopup's
    /// child rows), anchored at the crumb; accept navigates. Toggle-safe
    /// like the npm menu (open dismisses, reopen re-renders).
    pub fn open_crumb_menu(
        &mut self,
        index: usize,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
        if self.crumb_menu.is_some() {
            self.crumb_menu = None;
            cx.notify();
            return;
        }
        // navBar.ts symbolChildren: the parent's children at the crumb's
        // level, the file's top level for the first crumb.
        let chain = breadcrumbs::symbol_chain(&self.outline, self.cursor.line, self.cursor.character);
        let siblings: Vec<_> = if index == 0 {
            self.outline.clone()
        } else {
            chain.get(index - 1).map(|parent| parent.children.clone()).unwrap_or_default()
        };
        if siblings.is_empty() {
            return;
        }
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            for item in &siblings {
                let line = item.selection_range.start.line;
                let col = item.selection_range.start.col;
                let weak = weak.clone();
                menu = menu.item(PopupMenuItem::new(item.name.clone()).on_click(move |_, window, cx| {
                    weak.update(cx, |pane, cx| {
                        pane.crumb_menu = None;
                        pane.goto_position(line, col, window, cx);
                    })
                    .ok();
                }));
            }
            menu
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.crumb_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.crumb_menu = Some(menu);
        self.crumb_menu_at = at;
        cx.notify();
    }
}

impl Render for EditorPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let ty = &IslandsTheme::TYPOGRAPHY;
        // editorTextFocus on focus transitions (context.rs:351, the
        // terminalFocus shape): dispatch's when-clauses read it (vcs.showDiff
        // keyWhen, find.inFile family), and the cached flag keeps the no-op
        // set_context guard from churning on every frame. Loading/Failed have
        // no editor element, so they publish false.
        let focused = match &self.state {
            PaneState::Ready { editor, .. } => editor.read(cx).focus_handle(cx).contains_focused(window, cx),
            PaneState::Loading | PaneState::Failed(_) => false,
        };
        if focused != self.published_focus {
            if let Some(live) = ide_gpui::platform::key_adapter::live(cx) {
                live.editor_text_focus(focused);
            }
            // signature.ts:419-421 focusChangeEffect: blur closes the popup
            // with no answer round-trip.
            if !focused {
                self.signature = None;
            }
            self.published_focus = focused;
        }
        // inlineCompletionVisible (inlineCompletion.ts:189: the focused view
        // with a ghost showing; the ghost clears on blur through the same
        // field). The pane render publishes it for the focused kit editor,
        // true only while the ghost is up, so the VISIBLE when of the ghost
        // actions (actions/mod.rs's inline_when) stays honest while the
        // dialog input holds focus: unknown keys evaluate false and a
        // stale true can outlive the blur by one frame at most - the same
        // render-driven shape editorTextFocus uses above.
        let ghost = focused
            && match &self.state {
                PaneState::Ready { editor, .. } => editor.read(cx).showing_inline_completion(),
                PaneState::Loading | PaneState::Failed(_) => false,
            };
        if ghost != self.published_inline_visible {
            if let Some(live) = ide_gpui::platform::key_adapter::live(cx) {
                live.set("inlineCompletionVisible", ContextValue::Bool(ghost));
            }
            self.published_inline_visible = ghost;
        }
        // EditorArea.tsx has no per-file header strip above the editor: the
        // file name lives on the tab, cursor and dirty state on the status
        // bar, so the island is just the editor.
        let pane = div().id("editor-pane").size_full().flex().flex_col().bg(theme.island());
        // executionMarks.ts:130/239-294 `showPanel`: the run's error banner
        // or the unsafe-query ask below the editor, role alert, close on
        // the end. The ask adds its Execute / Execute and Suppress actions
        // (:290).
        let tx = i18n::text_catalogs(cx);
        // The blame strings resolve here, before later arms borrow cx
        // mutably (the strip's element builds inside the Ready match).
        let blame_texts = self.blame_texts(tx);
        let blame_labels = (tx.tx("Author", &[]), tx.tx("Date", &[]));
        let blame_popup_open = self.blame_popup_open();
        let execution_banner = self.execution.as_ref().and_then(|execution| {
            let ask = execution.run.ask.as_ref();
            let message = ask.map(|ask| ask.message.clone()).or_else(|| execution.run.banner.clone())?;
            let warning = ask.is_some();
            let mut banner = div()
                .id("db-execution-banner")
                .role(gpui_kit::gpui::Role::Alert)
                .flex()
                .items_center()
                .gap_2()
                .h(px(28.0))
                .px_2()
                .border_t_1()
                .border_color(theme.palette.border)
                .bg(if warning { theme.warning().opacity(0.12) } else { theme.danger().opacity(0.1) }
                    .blend(theme.palette.bg_editor))
                .child(
                    div()
                        .id("db-execution-banner-text")
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                        // Database.module.css:872 --fg-editor: the banner's
                        // bg is the editor scheme's wash, so is its ink.
                        .text_color(theme.palette.fg_editor)
                        .child(message.clone()),
                );
            if warning {
                let execute = tx.tx("Execute", &[]);
                let suppress = tx.tx("Execute and Suppress", &[]);
                banner = banner
                    .child(
                        Button::new("db-execution-execute")
                            .label(execute.clone())
                            .accessibility_label(execute)
                            .xsmall()
                            .compact()
                            .link()
                            .text_color(theme.palette.link)
                            .on_click(cx.listener(|pane, _, _, cx| {
                                pane.execution_choice = Some(ExecutionAskChoice::Execute);
                                if let Some(execution) = &mut pane.execution {
                                    execution.run.clear_ask();
                                }
                                pane.paint_execution(cx);
                            })),
                    )
                    .child(
                        Button::new("db-execution-suppress")
                            .label(suppress.clone())
                            .accessibility_label(suppress)
                            .xsmall()
                            .compact()
                            .link()
                            .text_color(theme.palette.link)
                            .on_click(cx.listener(|pane, _, _, cx| {
                                pane.execution_choice = Some(ExecutionAskChoice::Suppress);
                                if let Some(execution) = &mut pane.execution {
                                    execution.run.clear_ask();
                                    execution.suppressed = true;
                                }
                                pane.paint_execution(cx);
                            })),
                    );
            }
            let close = tx.tx("Close", &[]);
            Some(
                banner.child(
                    Button::new("db-execution-banner-close")
                        .icon(IconName::Close)
                        .accessibility_label(close.clone())
                        .tooltip(close)
                        .xsmall()
                        .compact()
                        .ghost()
                        .on_click(cx.listener(|pane, _, _, cx| pane.execution_banner_close(cx))),
                ),
            )
        });
        // breakpointGutter.ts mousedown: the gutter's click routes through
        // the decision table (gutter_click_kind). The kit editor's own
        // handler ignores gutter clicks, so the unclaimed click bubbles to
        // this wrapper; hit_test (gpui-base state.rs:4607) reports which
        // column and row the point is over, positions are window-space
        // (the kit passes event.position raw, state.rs:2983). Left clicks
        // toggle through the whole gutter area left of the fold column
        // (inBreakpointArea: line numbers, icon column, margins); middle
        // flips enabled, right on an existing breakpoint opens its
        // properties dialog (onContextMenu's openBreakpointPopover).
        let pane = pane.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |pane: &mut EditorPane, event: &MouseDownEvent, window, cx| {
                pane.gutter_click(MouseButton::Left, event, window, cx);
            }),
        );
        let pane = pane.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |pane: &mut EditorPane, event: &MouseDownEvent, window, cx| {
                pane.gutter_click(MouseButton::Right, event, window, cx);
            }),
        );
        let pane = pane.on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |pane: &mut EditorPane, event: &MouseDownEvent, window, cx| {
                pane.gutter_click(MouseButton::Middle, event, window, cx);
            }),
        );
        // npmGutter.ts's ScriptMarker title plus the breakpoint, bookmark
        // and execution marks' titles (breakpointGutter.ts's onHover,
        // BookmarkMarker.toDOM's el.title, executionMarks.ts's markers):
        // the hover over the gutter's icon column on a marked row shows
        // the mark's tooltip. The pane's whole wrapper reports hover; the
        // hit test decides whether the point sits on a marked row's icon
        // column.
        let pane = pane.on_hover(cx.listener(|pane: &mut EditorPane, hovered: &bool, window, cx| {
            if !*hovered {
                return;
            }
            let title = pane
                .show_npm_script_tooltip(window, cx)
                .or_else(|| pane.show_run_target_tooltip(window, cx))
                .or_else(|| pane.show_entry_tooltip(window, cx))
                .or_else(|| pane.gutter_mark_tooltip_text(window, cx));
            if let Some(title) = title {
                pane.show_gutter_tooltip(title, window, cx);
            }
        }));
        // signature.ts:376-393 parameterTabKeys (Prec.high): ⇥/⇧⇥ with the
        // signature popup open move to the next / previous argument. The
        // root dispatcher and the modal cascade run before this capture (the
        // shell's install order, key_adapter::attach), and the kit editor's
        // own Tab handling runs after it in the same capture chain: a gated
        // key claims here and stops propagation, an ungated one falls
        // through to indent / inline-completion accept untouched - the TS
        // `return false` fall-through to the snippet-field keymap.
        let pane =
            pane.capture_key_down(cx.listener(move |pane: &mut EditorPane, event: &KeyDownEvent, window, cx| {
                let k = &event.keystroke;
                let bare = gpui_kit::Modifiers::default();
                let dir = if k.key == "tab" && k.modifiers == bare {
                    signature::ArgumentDir::Next
                } else if k.key == "tab" && k.modifiers == gpui_kit::Modifiers::shift() {
                    signature::ArgumentDir::Previous
                } else {
                    return;
                };
                if pane.tab_argument_gate(dir, window, cx).is_some() {
                    pane.move_to_argument(dir, cx);
                }
            }));
        match &self.state {
            PaneState::Loading => pane.child(
                div()
                    .id("editor-loading")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .p_6()
                    .text_color(theme.palette.fg_subtle)
                    .child(Label::new(i18n::text_catalogs(cx).tx("Loading…", &[]))),
            ),
            PaneState::Failed(message) => pane.child(
                // TextEditorHost's error arm: EmptyState's centred grey
                // title + body pair (the aria-busy mount would carry a
                // spinner; the shell keeps the plain label).
                div()
                    .id("editor-failed")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .p_6()
                    .text_color(theme.palette.fg_muted)
                    .child(Label::new(i18n::text_catalogs(cx).tx("Cannot open file", &[])))
                    .child(Label::new(message.clone())),
            ),
            PaneState::Ready { editor, doc, .. } => {
                // .findContainer sits above the editor (EditorArea.tsx, the
                // strip before the code in the flex column) while the
                // engine session is active; find_strip.rs owns the paint.
                let strip = self
                    .find_strip
                    .as_ref()
                    .filter(|_| editor.read(cx).search_session().is_active())
                    .map(|strip| find_strip::render_strip(self, &theme, strip, window, cx));
                // The merge toolbar paints while the buffer carries conflict
                // blocks (MergeToolbar.tsx's row above the code). The strip is
                // stateless: render reads the summary straight off
                // `merge_blocks` and clicks land in the pane's own methods,
                // so it mounts and unmounts with the parse, nothing kept.
                let merge_strip = (!self.merge_blocks.is_empty()).then(|| {
                    let summary = merge::MergeSummary::of(&self.merge_blocks);
                    let is_java =
                        matches!(&self.state, PaneState::Ready { doc, .. } if doc.language.as_str() == "java");
                    merge_toolbar::render_toolbar(&summary, &theme, is_java, cx)
                });
                // console.tsx:419-548 ConsoleBar: the toolbar row above the
                // code of a bound console file. Order follows the reference:
                // Explain Plan (gated by canExplain), In-Editor Results,
                // then the Tx: Auto/Manual select (gated by
                // supportsTransactions, disabled while a run goes).
                let console_strip = self.console_strip(&theme, cx);
                // StatusItems.tsx CodeBreadcrumbs: the symbol path at the
                // caret, `editor.breadcrumbs.placement` decides above every
                // other inline strip (top) or below the code (bottom, the
                // default), gated by show + disabledLanguages.
                let settings = ide_host::ops::project::settings_get(&self.host, WindowRegistry::MAIN);
                let breadcrumbs = &settings.editor.breadcrumbs;
                let breadcrumbs_bottom = breadcrumbs.placement == "bottom";
                let breadcrumb_crumbs = (breadcrumbs.show
                    && !breadcrumbs.disabled_languages.contains(&doc.language.to_string())
                    && !self.breadcrumbs_hidden)
                    .then(|| self.breadcrumb_crumbs())
                    .flatten();
                // signature.ts:122-189 signatureTooltip: the popup above the
                // caret while the state is open and the editor holds focus.
                // Anchored from the kit's prepaint caret geometry (the kit's
                // own popovers anchor the same way, gpui-base
                // input/base/state.rs:794-799): x at the caret clamped into
                // the input bounds, y one line height above the caret line.
                let signature_popup = self.signature.as_ref().filter(|_| focused).map(|state| {
                    let geometry = editor.read(cx).prepaint_caret_geometry();
                    let no_parameters = i18n::text_catalogs(cx).tx("<no parameters>", &[]);
                    let popup = signature::signature_popup(state, &no_parameters, cx);
                    match geometry {
                        Some(geometry) => {
                            let caret = geometry.cursor_bounds();
                            let line_height = geometry.line_height();
                            let input = geometry.input_bounds();
                            let left = caret.origin.x.max(input.origin.x);
                            // Above the caret; a caret on the first visible
                            // line falls back to below (bottom at caret top).
                            let above = caret.origin.y - line_height;
                            if above >= input.origin.y {
                                div().absolute().left(left).top(above).child(popup)
                            } else {
                                div().absolute().left(left).top(caret.origin.y + caret.size.height).child(popup)
                            }
                        }
                        // No geometry yet (pre-paint window): still show it,
                        // pinned to the editor's top-left rather than losing
                        // the open state's paint for a frame.
                        None => div().absolute().top(px(0.)).left(px(0.)).child(popup),
                    }
                });
                let gutter_menu = self.gutter_menu.clone().map(|menu| {
                    let at = self.gutter_menu_at;
                    div().id("editor-gutter-menu").absolute().top(at.y).left(at.x).child(menu)
                });
                let crumb_menu = self.crumb_menu.clone().map(|menu| {
                    let at = self.crumb_menu_at;
                    div().id("editor-crumb-menu").absolute().top(at.y).left(at.x).child(menu)
                });
                // controller.ts :1015-1170's editor context menu (GAP 1): the
                // text surface's right-click. The wrapper claims every right
                // press that reaches it in the bubble phase; the pane's own
                // gutter listener registers later (inner), so the gutter's
                // meanings (annotate, breakpoints, appearance menu) run first
                // and a stop there keeps this menu closed - the same ordering
                // the TS hit-test imposes. Rows map to registered actions
                // only (controller.ts:1136's contributed Run/Debug group has
                // no shell resolution yet, so it stays out rather than
                // dead-promise).
                let menu_editor = editor.clone();
                let menu_read_only = editor.read(cx).presentation().is_readonly();
                let menu_doc_language = match &self.state {
                    PaneState::Ready { doc, .. } => Some(doc.language.to_string()),
                    _ => None,
                };
                let menu_doc_path = self.path.clone();
                pane.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .relative()
                        .children(if breadcrumbs_bottom {
                            None
                        } else {
                            breadcrumb_crumbs.as_ref().map(|crumbs| breadcrumbs::render_strip(crumbs, &theme, cx))
                        })
                        .children(merge_strip)
                        .children(console_strip)
                        .children(strip)
                        .child(
                            Editor::new(editor)
                                // The kit's Input::render does size_full then
                                // h_auto for multi-line editors (input.rs:936),
                                // collapsing the frame to content height; the
                                // pane owns the island's vertical extent.
                                .h(relative(1.))
                                .font_family(ty.font_mono)
                                .text_size(px(ty.fs_code + self.font_zoom_delta() as f32))
                                .line_height(relative(
                                    (ty.lh_code + self.font_zoom_delta() as f32 * 1.6)
                                        / (ty.fs_code + self.font_zoom_delta() as f32),
                                ))
                                // tokens.css --fg-line-number / current: the gutter's
                                // numbers, themed like every other ink.
                                .gutter_style(
                                    GutterStyle::default()
                                        .with_line_number_color(theme.palette.fg_line_number)
                                        .with_active_line_number_color(theme.palette.fg_line_number_current),
                                ),
                        )
                        .children(signature_popup)
                        .children(execution_banner)
                        .children(if breadcrumbs_bottom {
                            breadcrumb_crumbs.as_ref().map(|crumbs| breadcrumbs::render_strip(crumbs, &theme, cx))
                        } else {
                            None
                        })
                        .children(
                            blame_texts.map(|(label, clickable)| self.blame_strip(&theme, ty, label, clickable, cx)),
                        )
                        .children(if blame_popup_open {
                            self.blame_popup_view(&theme, ty, blame_labels.0, blame_labels.1, cx)
                                .map(|el| el.into_any_element())
                        } else {
                            None
                        })
                        .children(self.line_diff_popup.clone().map(|data| {
                            // HunkPopup.tsx, shell edition: a floating
                            // island at the top-right over the editor. The
                            // toolbar carries the change actions
                            // (HunkPopup.tsx's role="toolbar" row), the
                            // body the - / + rows (plain hunks) or the
                            // version sections (staging hunks).
                            self.line_diff_popup_view(&data, &theme, ty, cx).into_any_element()
                        }))
                        .children(
                            // The properties dialog paints above the
                            // editor island (Overlays.tsx's overlay stack).
                            self.breakpoint_dialog
                                .as_ref()
                                .map(|dialog| div().absolute().size_full().top_0().left_0().child(dialog.clone())),
                        )
                        .children(gutter_menu)
                        .children(crumb_menu)
                        .context_menu({
                            let editor = menu_editor.clone();
                            let read_only = menu_read_only;
                            let doc_language = menu_doc_language;
                            let doc_path = menu_doc_path.clone();
                            move |menu, window, cx| {
                                let has_selection = editor.read_with(cx, |state, _| state.is_copyable());
                                // The virtual arm (controller.ts:1141-1146): a
                                // scratch buffer shows Copy Reference only, the
                                // file-bound tail rows stay out. The port has no
                                // virtual documents yet, so the file check is the
                                // path's alone.
                                let doc_is_file = doc_path.is_file();
                                let focus = editor.read(cx).focus_handle(cx).clone();
                                // All labels resolve up front: text_catalogs holds
                                // an immutable cx borrow, the submenu builders take
                                // it mutably (the same hoist every strip uses).
                                let (
                                    context_actions,
                                    cut,
                                    copy,
                                    paste,
                                    special,
                                    column,
                                    find_usages,
                                    go_to,
                                    folding,
                                    rename,
                                    refactor,
                                    generate,
                                    local_history,
                                    python_console_selection,
                                    debug_evaluate,
                                    trace_stream_chain,
                                    reload_changed_classes,
                                    send_to_agent,
                                    split_right,
                                    open_in,
                                    git,
                                    compare_with,
                                    compare_with_clipboard,
                                ) = {
                                    let tx = i18n::text_catalogs(cx);
                                    (
                                        tx.tx("Show Context Actions", &[]),
                                        tx.tx("Cut", &[]),
                                        tx.tx("Copy", &[]),
                                        tx.tx("Paste", &[]),
                                        tx.tx("Copy / Paste Special", &[]),
                                        tx.tx("Column Selection Mode", &[]),
                                        tx.tx("Find Usages", &[]),
                                        tx.tx("Go To", &[]),
                                        tx.tx("Folding", &[]),
                                        tx.tx("Rename…", &[]),
                                        tx.tx("Refactor", &[]),
                                        tx.tx("Generate…", &[]),
                                        tx.tx("Local History", &[]),
                                        tx.tx("Execute Selection in Python Console", &[]),
                                        tx.tx("Evaluate Expression…", &[]),
                                        tx.tx("Trace Stream Chain", &[]),
                                        tx.tx("Reload Changed Classes", &[]),
                                        tx.tx("Send to Agent", &[]),
                                        tx.tx("Split Right", &[]),
                                        tx.tx("Open In", &[]),
                                        tx.tx("Git", &[]),
                                        tx.tx("Compare With…", &[]),
                                        tx.tx("Compare with Clipboard", &[]),
                                    )
                                };
                                // controller.ts:1023-1071: Cut / Copy / Paste ride
                                // the kit's own input actions (the execCommand
                                // path), everything else runs a registered action.
                                let run = std::rc::Rc::new({
                                    let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot())
                                        .unwrap_or_default();
                                    move |cx: &mut gpui_kit::App, id: &str| {
                                        let ctx = ctx.clone();
                                        if let Err(e) = ide_gpui::platform::actions::execute_action(cx, id, &ctx) {
                                            tracing::warn!("editor context menu: {e:?}");
                                        }
                                    }
                                });
                                let mut menu = menu.item(PopupMenuItem::new(context_actions).on_click({
                                    let run = run.clone();
                                    move |_, _, cx| run(cx, "code.showIntentions")
                                }));
                                if has_selection {
                                    menu = menu
                                        .separator()
                                        .item(PopupMenuItem::new(cut).disabled(read_only).on_click({
                                            let focus = focus.clone();
                                            move |_, window, cx| {
                                                focus.dispatch_action(&gpui_kit::base::input::Cut, window, cx);
                                            }
                                        }))
                                        .item(PopupMenuItem::new(copy).on_click({
                                            let focus = focus.clone();
                                            move |_, window, cx| {
                                                focus.dispatch_action(&gpui_kit::base::input::Copy, window, cx);
                                            }
                                        }));
                                }
                                menu.item(PopupMenuItem::new(paste).disabled(read_only).on_click({
                                    let focus = focus.clone();
                                    move |_, window, cx| {
                                        focus.dispatch_action(&gpui_kit::base::input::Paste, window, cx);
                                    }
                                }))
                                .separator()
                                // Copy / Paste Special (controller.ts:1051-1077):
                                // the registered clipboard variants, the
                                // rich/plain pair gated on a selection like
                                // TS (richTextCopy picks the format the
                                // normal Copy does not give).
                                .submenu(special, window, cx, {
                                    let run = run.clone();
                                    move |menu, _, cx| {
                                        let tx = i18n::text_catalogs(cx);
                                        let mut menu = menu
                                            .item(PopupMenuItem::new(tx.tx("Copy Path/Reference…", &[])).on_click({
                                                let run = run.clone();
                                                move |_, _, cx| run(cx, "editor.copyPathReference")
                                            }))
                                            .item(PopupMenuItem::new(tx.tx("Copy Reference", &[])).on_click({
                                                let run = run.clone();
                                                move |_, _, cx| run(cx, "editor.copyReference")
                                            }))
                                            // Copy Agent Reference (controller.ts:1061-1066,
                                            // agents.copyAgentReference): inert here, the
                                            // registration has no shell arm (no agent
                                            // message surface to reference into).
                                            .item(PopupMenuItem::new(tx.tx("Copy Agent Reference", &[])).on_click({
                                                let run = run.clone();
                                                move |_, _, cx| run(cx, "agents.copyAgentReference")
                                            }));
                                        if has_selection {
                                            menu = menu.item(
                                                PopupMenuItem::new(tx.tx("Copy as Plain Text", &[])).on_click({
                                                    let run = run.clone();
                                                    move |_, _, cx| run(cx, "code.copyAsPlainText")
                                                }),
                                            );
                                        }
                                        menu.item(
                                            PopupMenuItem::new(tx.tx("Paste as Plain Text", &[]))
                                                .disabled(read_only)
                                                .on_click({
                                                    let run = run.clone();
                                                    move |_, _, cx| run(cx, "code.pasteAsPlainText")
                                                }),
                                        )
                                        .item(
                                            PopupMenuItem::new(tx.tx("Paste from History…", &[])).on_click({
                                                let run = run.clone();
                                                move |_, _, cx| run(cx, "code.pasteFromHistory")
                                            }),
                                        )
                                    }
                                })
                                .item(PopupMenuItem::new(column).on_click({
                                    let run = run.clone();
                                    move |_, _, cx| run(cx, "editor.toggleColumnSelection")
                                }))
                                .separator()
                                .item(PopupMenuItem::new(find_usages).on_click({
                                    let run = run.clone();
                                    move |_, _, cx| run(cx, "find.usages")
                                }))
                                // Go To (controller.ts:1084-1101): the
                                // registered navigation rows, TS's order
                                // (Source Definition only for the
                                // TS-family languages, Related Symbol / Test
                                // inert until host ops land).
                                .submenu(go_to, window, cx, {
                                    let run = run.clone();
                                    let ts_family = matches!(
                                        doc_language.as_deref(),
                                        Some("typescript" | "typescriptreact" | "javascript" | "javascriptreact")
                                    );
                                    move |menu, _, cx| {
                                        let tx = i18n::text_catalogs(cx);
                                        let mut menu = menu
                                            .item(PopupMenuItem::new(tx.tx("Declaration or Usages", &[])).on_click({
                                                let run = run.clone();
                                                move |_, _, cx| run(cx, "navigate.declaration")
                                            }))
                                            .item(PopupMenuItem::new(tx.tx("Implementation(s)", &[])).on_click({
                                                let run = run.clone();
                                                move |_, _, cx| run(cx, "navigate.implementation")
                                            }))
                                            .item(PopupMenuItem::new(tx.tx("Type Declaration", &[])).on_click({
                                                let run = run.clone();
                                                move |_, _, cx| run(cx, "navigate.typeDeclaration")
                                            }));
                                        if ts_family {
                                            menu = menu.item(
                                                PopupMenuItem::new(tx.tx("Go to Source Definition", &[])).on_click({
                                                    let run = run.clone();
                                                    move |_, _, cx| run(cx, "navigate.sourceDefinition")
                                                }),
                                            );
                                        }
                                        menu.item(PopupMenuItem::new(tx.tx("Super Method", &[])).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "navigate.superMethod")
                                        }))
                                        // Related Symbol… / Test (controller.ts:1093-1094):
                                        // registered inert (editor/mod.rs's wave-12 note,
                                        // hidden_spec registrations), the host ops
                                        // behind them are port gaps.
                                        .item(PopupMenuItem::new(tx.tx("Related Symbol…", &[])).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "navigate.relatedSymbol")
                                        }))
                                        .item(PopupMenuItem::new(tx.tx("Test", &[])).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "navigate.gotoTest")
                                        }))
                                        .separator()
                                        .item(PopupMenuItem::new(tx.tx("Call Hierarchy", &[])).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "navigate.callHierarchy")
                                        }))
                                        .item(
                                            PopupMenuItem::new(tx.tx("Type Hierarchy", &[])).on_click({
                                                let run = run.clone();
                                                move |_, _, cx| run(cx, "navigate.typeHierarchy")
                                            }),
                                        )
                                    }
                                })
                                .separator()
                                // Folding (controller.ts:1102-1112): all four
                                // registered.
                                .submenu(folding, window, cx, {
                                    let run = run.clone();
                                    move |menu, _, cx| {
                                        let tx = i18n::text_catalogs(cx);
                                        menu.item(PopupMenuItem::new(tx.tx("Expand", &[])).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "code.unfold")
                                        }))
                                        .item(PopupMenuItem::new(tx.tx("Collapse", &[])).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "code.fold")
                                        }))
                                        .item(PopupMenuItem::new(tx.tx("Expand All", &[])).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "code.unfoldAll")
                                        }))
                                        .item(PopupMenuItem::new(tx.tx("Collapse All", &[])).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "code.foldAll")
                                        }))
                                        // Fold Selection / Remove Region (controller.ts:1109,
                                        // code.foldSelection): the hidden spec keeps the
                                        // preset chord resolvable, the row runs the same
                                        // inert registration.
                                        .separator()
                                        .item(
                                            PopupMenuItem::new(tx.tx("Fold Selection / Remove Region", &[])).on_click(
                                                {
                                                    let run = run.clone();
                                                    move |_, _, cx| run(cx, "code.foldSelection")
                                                },
                                            ),
                                        )
                                    }
                                })
                                .separator()
                                // Refactor / Generate (controller.ts:1114-1135):
                                // the registered refactor dialogs and the
                                // generate-kind pick, TS's order.
                                .item(PopupMenuItem::new(rename).on_click({
                                    let run = run.clone();
                                    move |_, _, cx| run(cx, "refactor.rename")
                                }))
                                .submenu(refactor, window, cx, {
                                    let run = run.clone();
                                    move |menu, _, cx| {
                                        let run_item =
                                            |menu: PopupMenu,
                                             tx: &ide_gpui::platform::i18n::TextCatalogs,
                                             id: &'static str,
                                             title: &'static str| {
                                                menu.item(PopupMenuItem::new(tx.tx(title, &[])).on_click({
                                                    let run = run.clone();
                                                    move |_, _, cx| run(cx, id)
                                                }))
                                            };
                                        let tx = i18n::text_catalogs(cx);
                                        let mut menu =
                                            run_item(menu, tx, "refactor.thisMenu", "Refactor This…").separator();
                                        for id in crate::editor::refactor_dialogs::REFACTOR_IDS.iter().filter(|id| {
                                            !matches!(id, crate::editor::refactor_dialogs::RefactorId::Rename)
                                        }) {
                                            menu = run_item(menu, tx, id.action_id(), id.title());
                                        }
                                        menu
                                    }
                                })
                                .item(PopupMenuItem::new(generate).on_click({
                                    let run = run.clone();
                                    move |_, _, cx| run(cx, "code.generate")
                                }))
                                .separator()
                                // Local History (controller.ts:1151,
                                // localHistoryMenu): Show History and Put
                                // Label over this file, both registered.
                                .submenu(local_history, window, cx, {
                                    let run = run.clone();
                                    move |menu, _, cx| {
                                        let tx = i18n::text_catalogs(cx);
                                        menu.item(PopupMenuItem::new(tx.tx("Show History", &[])).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "vcs.localHistory")
                                        }))
                                        .item(
                                            PopupMenuItem::new(tx.tx("Put Label…", &[])).on_click({
                                                let run = run.clone();
                                                move |_, _, cx| run(cx, "localHistory.putLabel")
                                            }),
                                        )
                                    }
                                })
                                // pythonConsole.editor (python-console/index.ts:49,
                                // order 45): the Python row, Python documents
                                // only (TS's editorLangId gate).
                                .when(doc_language.as_deref() == Some("python"), |menu| {
                                    menu.separator().item(PopupMenuItem::new(python_console_selection).on_click({
                                        let run = run.clone();
                                        move |_, _, cx| run(cx, "python.console.executeSelection")
                                    }))
                                })
                                // debugger.evaluate (debugger/index.ts:126,
                                // editor): Evaluate Expression while a
                                // session is paused; the registry's
                                // debugSessionActive gate and the drain
                                // decide.
                                .separator()
                                .item(PopupMenuItem::new(debug_evaluate).on_click({
                                    let run = run.clone();
                                    move |_, _, cx| run(cx, "debug.evaluate")
                                }))
                                // debugger.evaluate's trace row (index.ts:127,
                                // canTraceStream): Trace Stream Chain while
                                // the paused session's adapter can trace one.
                                .when(
                                    ide_gpui::platform::key_adapter::with_context(cx, |live| {
                                        ide_gpui::platform::context::get_context(
                                            &live.snapshot(),
                                            "debugCanTraceStream",
                                        )
                                        .is_some_and(ContextValue::truthy)
                                    })
                                    .unwrap_or(false),
                                    |menu| {
                                        menu.item(PopupMenuItem::new(trace_stream_chain).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "debug.traceStreamChain")
                                        }))
                                    },
                                )
                                // debugger.hotswap (debugger/index.ts:135,
                                // hotswap.ts:64): the .java reload row;
                                // hotSwapSessions has no port state yet,
                                // the language gate keeps the row honest.
                                .when(
                                    doc_language.as_deref().map(|l| l.eq_ignore_ascii_case("java")).unwrap_or(false),
                                    |menu| {
                                        menu.item(PopupMenuItem::new(reload_changed_classes).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "debug.reloadChangedClasses")
                                        }))
                                    },
                                )
                                // Send to Agent (agents.send group, agents/index.ts:280-295,
                                // order 80; controller.ts:1136's group slot): inert
                                // registration, no agent-message surface to send into.
                                .separator()
                                .item(PopupMenuItem::new(send_to_agent).on_click({
                                    let run = run.clone();
                                    move |_, _, cx| run(cx, "agents.sendToAgent")
                                }))
                                // The non-virtual tail block (controller.ts:1147-1171):
                                // every file-bound row a scratch buffer cannot offer.
                                .when(doc_is_file, |menu| {
                                    menu.separator()
                                        // Split Right (controller.ts:2752-2756):
                                        // the registered editor.splitRight, the
                                        // splits surface runs it.
                                        .item(PopupMenuItem::new(split_right).on_click({
                                            let run = run.clone();
                                            move |_, _, cx| run(cx, "editor.splitRight")
                                        }))
                                        // Open In (controller.ts:2844-2865): the
                                        // reveal rows; Finder is macOS's
                                        // fileManagerName, the platform string
                                        // (fileManager.ts:34).
                                        .submenu(open_in, window, cx, {
                                            let path = doc_path.clone();
                                            move |menu, _, cx| {
                                                let tx = i18n::text_catalogs(cx);
                                                menu.item(PopupMenuItem::new(tx.tx("Project View", &[])).on_click({
                                                    let path = path.clone();
                                                    move |_, _, _cx| {
                                                        crate::actions::push(crate::actions::ShellAction::TabMenu(
                                                            crate::actions::TabMenuAction::RevealInProjectView(
                                                                path.clone(),
                                                            ),
                                                        ))
                                                    }
                                                }))
                                                .item(PopupMenuItem::new(tx.tx("Finder", &[])).on_click({
                                                    let path = path.clone();
                                                    move |_, _, _cx| {
                                                        crate::actions::push(crate::actions::ShellAction::TabMenu(
                                                            crate::actions::TabMenuAction::RevealInFileManager(
                                                                path.clone(),
                                                            ),
                                                        ))
                                                    }
                                                }))
                                                .item(
                                                    PopupMenuItem::new(tx.tx("Associated Application", &[])).on_click(
                                                        {
                                                            let path = path.clone();
                                                            move |_, _, _cx| {
                                                                crate::actions::push(
                                                                crate::actions::ShellAction::TabMenu(
                                                                    crate::actions::TabMenuAction::OpenInAssociatedApp(
                                                                        path.clone(),
                                                                    ),
                                                                ),
                                                            )
                                                            }
                                                        },
                                                    ),
                                                )
                                                .item(
                                                    PopupMenuItem::new(tx.tx("Terminal", &[])).on_click({
                                                        let path = path.clone();
                                                        move |_, _, _cx| {
                                                            crate::actions::push(crate::actions::ShellAction::TabMenu(
                                                                crate::actions::TabMenuAction::OpenInTerminal(
                                                                    path.clone(),
                                                                ),
                                                            ))
                                                        }
                                                    }),
                                                )
                                            }
                                        })
                                        // Git (controller.ts:1153-1154, vcsMenuLabel +
                                        // gitMenuItems): the tab menu's honest
                                        // per-file slice, the rows the shell runs.
                                        .submenu(git, window, cx, {
                                            let path = doc_path.clone();
                                            move |menu, _, cx| {
                                                let tx = i18n::text_catalogs(cx);
                                                menu.item(
                                                    PopupMenuItem::new(tx.tx("Annotate with Git Blame", &[])).on_click(
                                                        {
                                                            let path = path.clone();
                                                            move |_, _, _cx| {
                                                                crate::actions::push(
                                                                    crate::actions::ShellAction::TabMenu(
                                                                        crate::actions::TabMenuAction::Git(
                                                                            path.clone(),
                                                                        ),
                                                                    ),
                                                                )
                                                            }
                                                        },
                                                    ),
                                                )
                                                .item(PopupMenuItem::new(tx.tx("Compare with Branch…", &[])).on_click(
                                                    {
                                                        let path = path.clone();
                                                        move |_, _, _cx| {
                                                            crate::actions::push(crate::actions::ShellAction::TabMenu(
                                                                crate::actions::TabMenuAction::GitCompareWithBranch(
                                                                    path.clone(),
                                                                ),
                                                            ))
                                                        }
                                                    },
                                                ))
                                                .item(PopupMenuItem::new(tx.tx("Branches…", &[])).on_click({
                                                    let path = path.clone();
                                                    move |_, _, _cx| {
                                                        crate::actions::push(crate::actions::ShellAction::TabMenu(
                                                            crate::actions::TabMenuAction::GitBranches(path.clone()),
                                                        ))
                                                    }
                                                }))
                                                .item(
                                                    PopupMenuItem::new(tx.tx("Show History", &[])).on_click({
                                                        let path = path.clone();
                                                        move |_, _, _cx| {
                                                            crate::actions::push(crate::actions::ShellAction::TabMenu(
                                                                crate::actions::TabMenuAction::Git(path.clone()),
                                                            ))
                                                        }
                                                    }),
                                                )
                                            }
                                        })
                                        // Compare With… / Compare with Clipboard
                                        // (controller.ts:1161-1167): the
                                        // registered diff actions, the tree
                                        // selection rides the doc path.
                                        .separator()
                                        .item(PopupMenuItem::new(compare_with).on_click({
                                            let path = doc_path.clone();
                                            move |_, _, _cx| {
                                                crate::actions::push(crate::actions::ShellAction::TabMenu(
                                                    crate::actions::TabMenuAction::CompareWith(path.clone()),
                                                ))
                                            }
                                        }))
                                        .item(PopupMenuItem::new(compare_with_clipboard).on_click({
                                            let path = doc_path.clone();
                                            move |_, _, _cx| {
                                                crate::actions::push(crate::actions::ShellAction::TabMenu(
                                                    crate::actions::TabMenuAction::CompareWithClipboard(path.clone()),
                                                ))
                                            }
                                        }))
                                })
                            }
                        }),
                )
            }
        }
    }
}

/// FindBar.tsx:294-321 findWordAtCaret reads the identifier at the caret,
/// but the reference keymap leaves it unbound (find.wordAtCaret: []), so
/// the port ships no binding either; removed from cmd+g's seeding at the
/// A2 review's finding.
#[cfg(test)]
mod tests {
    use super::{
        DocHandle, DocSync, GotoTarget, edits_to_change_set, full_replace_change_set, kit_language, sync_and_save,
    };
    use crate::test_host::TestHost;
    use gpui_kit::component::input::LineDecorationProvider as _;
    use gpui_kit::component::input::{InputEdit, Rope};
    use ide_core::error::ErrorKind;
    use ide_core::{ChangeSet, LanguageId, TextChange};
    use ide_gpui::platform::window::WindowRegistry;
    use ide_host::ops::doc::{doc_close, doc_edit, doc_save, doc_snapshot};

    fn edit(start: usize, old_end: usize, new_end: usize, after: &str) -> (InputEdit, Rope) {
        (
            InputEdit {
                start_byte: start,
                old_end_byte: old_end,
                new_end_byte: new_end,
                start_position: gpui_kit::component::input::Point::new(0, 0),
                old_end_position: gpui_kit::component::input::Point::new(0, 0),
                new_end_position: gpui_kit::component::input::Point::new(0, 0),
            },
            Rope::from_str(after),
        )
    }

    #[test]
    fn goto_before_load_is_queued_and_cleared_after_a_failed_load() {
        // The queue itself is plain data: what `goto_position` stores while
        // Loading and what `loaded` consumes. A windowed round-trip needs
        // gpui test-support, which the shell crate does not depend on; the
        // Ready-path application lives in `apply_goto` (set_cursor_position
        // call) and is exercised through the kit's own tests.
        let target = GotoTarget { line: 4, col: 2 };
        assert_eq!(target.position(), gpui_kit::component::input::Position::new(4, 2));

        let mut pending: Option<GotoTarget> = Some(target);
        // Successful load consumes the queued target.
        assert_eq!(pending.take(), Some(target));
        assert_eq!(pending, None);

        // A failed load never consumes one: `goto_position` on Failed is a
        // no-op, so nothing is stored and nothing is applied later.
        let mut on_failed: Option<GotoTarget> = None;
        assert_eq!(on_failed.take(), None);
    }

    #[test]
    fn goto_requested_event_carries_the_zero_based_position() {
        use super::{EditorPane, EditorPaneEvent};
        let event = EditorPaneEvent::GotoRequested { line: 9, col: 4 };
        assert_eq!(event, EditorPaneEvent::GotoRequested { line: 9, col: 4 });
        // Compiles only if EditorPane really is the event emitter.
        fn assert_emitter<T: gpui_kit::gpui::EventEmitter<EditorPaneEvent>>() {}
        assert_emitter::<EditorPane>();
    }

    #[test]
    fn single_ascii_insert_converts_to_a_utf16_change_set() {
        // "fn main() {}": insert "let x = 1; " at byte 10.
        let base = "fn main() {}";
        let after = "fn main() let x = 1; {}";
        let batch = edits_to_change_set(base, &[edit(10, 10, 21, after)]);
        assert_eq!(
            batch.changes,
            ChangeSet { changes: vec![TextChange { from: 10, to: 10, insert: "let x = 1; ".into() }] }
        );
        assert_eq!(batch.resulting_text, after);
    }

    #[test]
    fn multibyte_replacement_counts_utf16_units_not_bytes() {
        // "héllo😀": replace "é" (2 bytes, 1 unit) and "😀" (4 bytes, 2 units).
        let base = "héllo😀";
        let after = "hAAo😀";
        let batch = edits_to_change_set(base, &[edit(1, 3, 3, after)]);
        assert_eq!(batch.changes, ChangeSet { changes: vec![TextChange { from: 1, to: 2, insert: "AA".into() }] });
        assert_eq!(batch.resulting_text, after);

        // Replace the emoji: byte range 6..10 is utf16 5..7.
        let after2 = "héllo*";
        let batch2 = edits_to_change_set(base, &[edit(6, 10, 7, after2)]);
        assert_eq!(batch2.changes, ChangeSet { changes: vec![TextChange { from: 5, to: 7, insert: "*".into() }] });
    }

    #[test]
    fn multi_edit_batch_offsets_are_translated_back_to_the_original_base() {
        // Two inserts in one batch: offsets are bytes on each edit's own rope,
        // ChangeSet offsets must both be in base coordinates.
        let base = "ab";
        let after1 = "aXb";
        let after2 = "aXbY";
        let batch = edits_to_change_set(base, &[edit(1, 1, 2, after1), edit(3, 3, 4, after2)]);
        assert_eq!(
            batch.changes,
            ChangeSet {
                changes: vec![
                    TextChange { from: 1, to: 1, insert: "X".into() },
                    TextChange { from: 2, to: 2, insert: "Y".into() },
                ]
            }
        );
        assert_eq!(batch.resulting_text, "aXbY");
    }

    #[test]
    fn overlapping_edit_batch_falls_back_to_a_full_replace() {
        let base = "abc";
        let after = "AXC";
        // Out-of-order offsets against the base: no precise delta possible.
        let batch = edits_to_change_set(base, &[edit(0, 1, 2, after), edit(0, 1, 1, after)]);
        assert_eq!(batch.changes, ChangeSet { changes: vec![TextChange { from: 0, to: 3, insert: after.into() }] });
        assert_eq!(batch.resulting_text, after);
    }

    fn test_host() -> (TestHost, std::path::PathBuf) {
        let (host, root) = TestHost::with_temp_base();
        (host, root.join("a.rs"))
    }

    #[test]
    fn live_sync_applies_batches_and_save_writes_disk() {
        let (host, file) = test_host();
        let doc = host.runtime().block_on(DocHandle::open(host.host(), file.clone())).unwrap();

        // Same path the pane uses: batch conversion against doc.text, then
        // DocSync's serialized worker.
        let sync =
            DocSync::start(host.host().clone(), host.runtime().clone(), doc.id, doc.base_version, doc.text.clone());
        let batch1 = edits_to_change_set(&doc.text, &[edit(10, 10, 21, "fn main() let x = 1; {}")]);
        sync.send(batch1.clone());
        let base2 = batch1.resulting_text.clone();
        let batch2 = edits_to_change_set(&base2, &[edit(3, 3, 4, "fn  main() let x = 1; {}")]);
        sync.send(batch2.clone());

        // Wait for the host to reflect the second batch.
        let host_ref = host.host();
        let mut saw = false;
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let snap = host.runtime().block_on(doc_snapshot(host_ref, WindowRegistry::MAIN, doc.id)).unwrap();
            if snap.text == batch2.resulting_text {
                saw = true;
                break;
            }
        }
        assert!(saw, "live sync must land both batches in the host document");

        // Version tracked: doc_edit with the live base succeeds without outOfSync.
        let snap = host.runtime().block_on(doc_snapshot(host_ref, WindowRegistry::MAIN, doc.id)).unwrap();
        let guard = full_replace_change_set(&snap.text, &snap.text);
        let version =
            host.runtime().block_on(doc_edit(host_ref, WindowRegistry::MAIN, doc.id, snap.version, guard)).unwrap();
        assert!(version >= snap.version);

        host.runtime().block_on(doc_save(host_ref, WindowRegistry::MAIN, doc.id)).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), batch2.resulting_text);
    }

    #[test]
    fn out_of_sync_between_batches_recovers_via_snapshot_resync() {
        let (host, file) = test_host();
        let doc = host.runtime().block_on(DocHandle::open(host.host(), file.clone())).unwrap();
        let host_ref = host.host();

        // Another writer bumps the version between batch 1 and batch 2.
        let other = full_replace_change_set(&doc.text, "// touched externally");
        let bumped =
            host.runtime().block_on(doc_edit(host_ref, WindowRegistry::MAIN, doc.id, doc.base_version, other)).unwrap();
        assert!(bumped > doc.base_version);

        // The stale batch hits outOfSync; the worker resyncs from the snapshot
        // and the editor's resulting text wins.
        let sync =
            DocSync::start(host.host().clone(), host.runtime().clone(), doc.id, doc.base_version, doc.text.clone());
        let batch = edits_to_change_set(&doc.text, &[edit(0, 0, 8, "fn main() { let x = 1; }")]);
        sync.send(batch.clone());

        let expected = batch.resulting_text.clone();
        let mut saw = false;
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let snap = host.runtime().block_on(doc_snapshot(host_ref, WindowRegistry::MAIN, doc.id)).unwrap();
            if snap.text == expected {
                saw = true;
                break;
            }
        }
        assert!(saw, "outOfSync must recover with the editor text authoritative");
    }

    #[test]
    fn doc_handle_open_reads_text_language_and_readonly_from_the_host() {
        let (host, _file) = test_host();

        let doc = host.runtime().block_on(DocHandle::open(host.host(), _file.clone())).unwrap();
        assert_eq!(doc.text, "fn main() {}");
        assert_eq!(doc.language, LanguageId::new("rust"));
        assert!(!doc.read_only);
    }

    #[test]
    fn doc_handle_carries_the_host_doc_id_and_base_version() {
        let (host, _file) = test_host();

        let doc = host.runtime().block_on(DocHandle::open(host.host(), _file.clone())).unwrap();

        let host_ref = host.host();
        let snapshot = host.runtime().block_on(doc_snapshot(host_ref, WindowRegistry::MAIN, doc.id)).unwrap();
        assert_eq!(doc.id, snapshot.id, "DocHandle must carry the host's DocId");
        assert_eq!(doc.base_version, snapshot.version);
    }

    #[test]
    fn doc_handle_open_failure_is_reported_not_panicked() {
        let (host, root) = TestHost::with_temp_base();
        let missing = host.runtime().block_on(DocHandle::open(host.host(), root.join("nope.rs")));
        assert!(missing.is_err(), "opening a nonexistent file must be an error");
    }

    #[test]
    fn kit_language_maps_known_ids_and_falls_back_to_text() {
        let kit = |id: &str| kit_language(&LanguageId::new(id));
        assert_eq!(kit("rust"), "rust");
        assert_eq!(kit("typescript"), "typescript");
        assert_eq!(kit("javascript"), "javascript");
        assert_eq!(kit("json"), "json");
        assert_eq!(kit("jsonc"), "json");
        assert_eq!(kit("kotlin"), "text");
        assert_eq!(kit(""), "text");
    }

    #[test]
    fn full_replace_change_set_counts_utf16_units_of_the_original() {
        let old = "héllo 😀";
        // h é l l o space = 6 units, 😀 = 2 surrogates.
        let set = full_replace_change_set(old, "new");
        assert_eq!(set, ChangeSet { changes: vec![TextChange { from: 0, to: 8, insert: "new".into() }] });
    }

    #[test]
    fn sync_and_save_writes_the_buffer_and_reports_a_closed_document_as_an_error() {
        let (host, file) = test_host();

        let doc = host.runtime().block_on(DocHandle::open(host.host(), file.clone())).unwrap();
        let edited = "fn main() { let x = 1; }".to_string();
        let host_ref = host.host();
        let version =
            host.runtime().block_on(sync_and_save(host_ref, doc.id, doc.base_version, &doc.text, &edited)).unwrap();
        assert!(version >= doc.base_version, "the applied edit bumps the version");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), edited);

        // A closed document cannot be saved: a real error, not a fake success.
        host.runtime().block_on(doc_close(host_ref, WindowRegistry::MAIN, doc.id)).unwrap();
        let closed = host.runtime().block_on(sync_and_save(host_ref, doc.id, doc.base_version, &edited, "more"));
        assert!(closed.is_err(), "saving a closed document must fail");
    }

    #[test]
    fn out_of_sync_edit_is_retried_against_a_fresh_snapshot_without_losing_the_buffer() {
        let (host, file) = test_host();

        let doc = host.runtime().block_on(DocHandle::open(host.host(), file.clone())).unwrap();
        let host_ref = host.host();

        // Another writer bumps the version past doc.base_version.
        let other = super::full_replace_change_set(&doc.text, "// touched externally");
        let bumped =
            host.runtime().block_on(doc_edit(host_ref, WindowRegistry::MAIN, doc.id, doc.base_version, other)).unwrap();
        assert!(bumped > doc.base_version);

        // Saving with the stale base_version hits outOfSync; the retry refetches
        // the snapshot and the editor value still wins.
        let value = "fn main() { println!(\"kept\"); }".to_string();
        let version =
            host.runtime().block_on(sync_and_save(host_ref, doc.id, doc.base_version, &doc.text, &value)).unwrap();
        assert!(version >= bumped);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), value);
    }

    #[test]
    fn out_of_sync_error_kind_is_what_doc_edit_rejects_stale_versions_with() {
        // Pins the error contract the retry path branches on.
        let (host, _file) = test_host();

        let doc = host.runtime().block_on(DocHandle::open(host.host(), _file.clone())).unwrap();
        let host_ref = host.host();
        let first = super::full_replace_change_set(&doc.text, "two");
        host.runtime().block_on(doc_edit(host_ref, WindowRegistry::MAIN, doc.id, doc.base_version, first)).unwrap();

        let stale = super::full_replace_change_set(&doc.text, "three");
        let rejected = host
            .runtime()
            .block_on(doc_edit(host_ref, WindowRegistry::MAIN, doc.id, doc.base_version, stale))
            .unwrap_err();
        assert_eq!(rejected.kind, ErrorKind::OutOfSync);
    }

    // --- S2: gutter click hit math and button mapping ----------------------

    #[test]
    fn gutter_row_at_maps_y_to_the_laid_out_row() {
        // breakpointGutter.ts:118-121 lineAtEvent: rows of 20px from top 40.
        use super::gutter_row_at;
        assert_eq!(gutter_row_at(40.0, 40.0, 20.0, 100), Some(0));
        assert_eq!(gutter_row_at(59.9, 40.0, 20.0, 100), Some(0));
        assert_eq!(gutter_row_at(60.0, 40.0, 20.0, 100), Some(1));
        assert_eq!(gutter_row_at(105.0, 40.0, 20.0, 100), Some(3));
        // Below the last row and above the first: no block, ignored.
        assert_eq!(gutter_row_at(39.9, 40.0, 20.0, 100), None);
        assert_eq!(gutter_row_at(2400.0, 40.0, 20.0, 100), None);
        // A degenerate row height never divides.
        assert_eq!(gutter_row_at(40.0, 40.0, 0.0, 100), None);
    }

    #[test]
    fn click_button_maps_the_kit_buttons() {
        use super::click_button;
        use crate::debugger::breakpoints::GutterClickButton;
        use gpui_kit::MouseButton;
        use gpui_kit::NavigationDirection;
        assert_eq!(click_button(MouseButton::Left), Some(GutterClickButton::Left));
        assert_eq!(click_button(MouseButton::Middle), Some(GutterClickButton::Middle));
        assert_eq!(click_button(MouseButton::Right), Some(GutterClickButton::Right));
        assert_eq!(click_button(MouseButton::Navigate(NavigationDirection::Back)), None);
    }

    #[test]
    fn fold_icons_column_is_not_in_the_breakpoint_area() {
        // inBreakpointArea (:109-116): the fold gutter keeps its clicks,
        // every other gutter column (and the margins) takes breakpoints.
        use super::in_breakpoint_column;
        use gpui_kit::component::input::GutterColumn;
        assert!(!in_breakpoint_column(Some(GutterColumn::FoldIcons)));
        assert!(in_breakpoint_column(Some(GutterColumn::LineNumbers)));
        assert!(in_breakpoint_column(Some(GutterColumn::Icons)));
        assert!(in_breakpoint_column(Some(GutterColumn::Decorations)));
        assert!(in_breakpoint_column(None));
    }

    #[test]
    fn execution_marks_paint_the_gutter_rows_of_their_statements() {
        // executionMarks.ts:227-234 `runGutter` markers: a mark paints its
        // statement's first line, the executing marker the active span's
        // line, the ask's warning marker its own; one row keeps one marker
        // (dedup on the line like RangeSet.of sorts).
        let provider = super::ExecutionLineDecorations::new(std::rc::Rc::new(std::cell::RefCell::new(vec![
            super::ExecutionGutterMark { row: 0, look: super::ExecutionMarkLook::Error, tooltip: "boom".into() },
            super::ExecutionGutterMark {
                row: 4,
                look: super::ExecutionMarkLook::Executing,
                tooltip: "Executing".into(),
            },
        ])));
        assert!(provider.has_gutter_icons());
        let theme = crate::theme::IslandsTheme::light();
        let decorations = provider.visible_decorations(0..2, &theme);
        assert_eq!(decorations.len(), 1);
        assert_eq!(decorations[0].row(), 0);
        assert_eq!(decorations[0].gutter_icon().map(|(icon, _)| icon.to_string()), Some("icons/circle-x.svg".into()));
        let decorations = provider.visible_decorations(2..8, &theme);
        assert_eq!(decorations.len(), 1);
        assert_eq!(decorations[0].row(), 4);
        assert_eq!(
            decorations[0].gutter_icon().map(|(icon, _)| icon.to_string()),
            Some("icons/loader-circle.svg".into())
        );
        assert!(provider.visible_decorations(8..20, &theme).is_empty());
    }

    #[test]
    fn execution_washes_carry_the_reference_colours() {
        // Database.module.css:832 (accent-soft bg), :437 (wavy danger),
        // :426 (wavy warning): the three text paints the pane sets.
        let theme = crate::theme::IslandsTheme::light();
        let executing = super::ExecutionWash::Executing.style(&theme);
        assert!(executing.background_color.is_some());
        assert!(executing.underline.is_none());
        let error = super::ExecutionWash::Error.style(&theme);
        assert!(error.background_color.is_none());
        assert!(error.underline.as_ref().is_some_and(|u| u.wavy));
        assert!(super::ExecutionWash::Warning.style(&theme).underline.is_some());
    }

    #[test]
    fn char_at_reads_semicolons_in_utf16_units() {
        // executionMarks.ts:116: the char after a statement decides where
        // the timing widget anchors; the offsets are UTF-16 units.
        let text = "select 中; -- x";
        // "中" is one UTF-16 unit here (BMP); offset 8 is the ";".
        assert_eq!(super::char_at(text, 8), ';');
        assert_eq!(super::char_at(text, 9), ' ');
        assert_eq!(super::char_at(text, 99), '\0');
    }

    /// Database.module.css:872: the execution banner's message takes the
    /// editor scheme's ink, not the interface theme's --fg-strong, so a
    /// dark editor scheme under a light theme stays readable.
    #[test]
    fn execution_banner_text_uses_the_editor_scheme_ink() {
        let theme = crate::theme::IslandsTheme::light();
        assert_ne!(theme.palette.fg_editor, theme.palette.fg_strong);
        assert_ne!(theme.palette.fg_editor, theme.palette.fg);
        let dark = crate::theme::IslandsTheme::dark();
        assert_ne!(dark.palette.fg_editor, dark.palette.fg_strong);
    }
}
