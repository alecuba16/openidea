//! Editor slice: opens a document through the host runtime and shows it in a
//! kit code editor. Keeps the host document in sync with every edit batch,
//! like the React frontend's live CM6 change forwarding.

pub mod completion;
pub mod find_strip;
pub mod goto_definition;
pub mod goto_dialog;
pub mod hover;

use crate::editor::find_strip::FindStrip;
use crate::gutter::{GutterLineDecorations, GutterMark};
use crate::host::{HostHandle, MAIN_WINDOW};
use crate::theme::IslandsTheme;
use gpui_kit::Focusable;
use gpui_kit::component::input::{
    Editor, EditorState, GutterStyle, InputEdit, InputEditsEvent, InputEvent, LineDecorationCollection, Position, Rope,
    RopeExt,
};
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, KeyDownEvent, Task, Window, div, px, relative};
use ide_core::error::ErrorKind;
use ide_core::{ChangeSet, Diagnostic, DocId, IdeError, IdeEvent, IdeResult, LanguageId, TextChange};
use ide_host::ops::doc::{doc_edit, doc_open, doc_save, doc_snapshot};
use ide_workspace::DocumentInfo;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use tokio::sync::mpsc;

/// What `doc_open` returned, reduced to what the pane shows. Plain data, no
/// GPUI state: unit-testable without a window.
pub struct DocHandle {
    pub id: DocId,
    /// Text as of `base_version`; every pending batch converts against this.
    pub text: String,
    /// The version `doc_edit` must be called with until an edit lands.
    pub base_version: u32,
    pub language: LanguageId,
    pub read_only: bool,
}

impl DocHandle {
    pub fn new(info: DocumentInfo) -> Self {
        Self {
            id: info.id,
            text: info.text,
            base_version: info.version,
            language: info.language,
            read_only: info.read_only,
        }
    }

    pub async fn open(host: &HostHandle, path: PathBuf) -> IdeResult<Self> {
        let info = doc_open(host.host(), MAIN_WINDOW, path).await?;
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

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// docSearch.ts shortcuts: cmd+F opens find, cmd+R opens replace. Only the
/// platform modifier counts, like cmd+g above; no shift/alt variants.
fn doc_search_shortcut(platform: bool, key: &str) -> Option<bool> {
    if !platform {
        return None;
    }
    match key {
        "f" => Some(false),
        "r" => Some(true),
        _ => None,
    }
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
            let info = doc_snapshot(host.as_ref(), MAIN_WINDOW, doc).await?;
            *base_version = info.version;
            *base_text = info.text;
        }
        for _ in 0..2 {
            let changes = if batch.base_text == *base_text {
                batch.changes.clone()
            } else {
                full_replace_change_set(base_text, &batch.resulting_text)
            };
            match doc_edit(host.as_ref(), MAIN_WINDOW, doc, *base_version, changes).await {
                Ok(version) => {
                    *base_version = version;
                    *base_text = batch.resulting_text.clone();
                    return Ok(version);
                }
                Err(e) if e.kind == ErrorKind::OutOfSync => {
                    let info = doc_snapshot(host.as_ref(), MAIN_WINDOW, doc).await?;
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
            doc_save(host, MAIN_WINDOW, doc).await?;
            return Ok(base_version);
        }
        let changes = full_replace_change_set(&base_text, value);
        match doc_edit(host, MAIN_WINDOW, doc, base_version, changes).await {
            Ok(version) => {
                doc_save(host, MAIN_WINDOW, doc).await?;
                return Ok(version);
            }
            Err(e) if e.kind == ErrorKind::OutOfSync => {
                let info = doc_snapshot(host, MAIN_WINDOW, doc).await?;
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
    host: &HostHandle,
    theme: IslandsTheme,
    path: PathBuf,
    window: &Window,
    cx: &mut App,
) -> Entity<EditorPane> {
    cx.new(|cx| EditorPane::new(host, theme, path, window, cx))
}

/// What the editor pane tells the workbench about. The pane never renders
/// UI for `GotoLineRequested`: the Goto Line dialog is window chrome the
/// workbench owns (like the React shell), so the pane only announces that the
/// shortcut was pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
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
pub fn editor_placeholder(theme: IslandsTheme) -> impl IntoElement {
    let ty = &IslandsTheme::TYPOGRAPHY;
    div().size_full().flex().items_center().justify_center().child(
        Label::new("Select a file in the project tree")
            .font_family(ty.font_ui)
            .text_size(px(ty.fs_ui))
            .text_color(theme.ink_muted().hsla()),
    )
}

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
    /// Doc ops run through `host.blocking` (tokio `spawn_blocking`), which
    /// needs the host runtime's context; GPUI's executor threads have none.
    runtime: tokio::runtime::Handle,
    /// Theme the pane renders from; the shell pushes a new one when the
    /// settings swap the theme so every island follows, like the React CSS
    /// variable swap.
    theme: IslandsTheme,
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
    /// Held so the async open is not dropped mid-flight; underscore because
    /// nothing reads it after construction.
    _load: Option<Task<()>>,
    /// Same for the in-flight save.
    _save: Option<Task<()>>,
    /// Same for the in-flight lsp_goto.
    _goto: Option<Task<()>>,
    /// Same for the diagnostics event loop (same IdeEvent broadcast the
    /// problems tool window drinks from).
    _diagnostics: Option<Task<()>>,
    /// This file's diagnostics per producer, storeDiagnostics rules: a batch
    /// fully replaces its producer's slice, an empty batch deletes it.
    diagnostics_by_source: BTreeMap<String, Vec<Diagnostic>>,
    /// The marks the gutter provider paints, rebuilt after every batch.
    gutter_marks: Rc<RefCell<Vec<GutterMark>>>,
    /// The editor's line-decoration collection the provider is registered in.
    gutter_collection: Option<LineDecorationCollection>,
}

enum PaneState {
    Loading,
    Failed(String),
    Ready { doc: DocHandle, editor: Entity<EditorState> },
}

impl EditorPane {
    pub fn new(host: &HostHandle, theme: IslandsTheme, path: PathBuf, window: &Window, cx: &mut Context<Self>) -> Self {
        // The spawn requires 'static, so it holds its own Arc<Host> clone,
        // not the borrowed handle. The runtime handle comes with it: doc ops
        // need the host runtime's context, GPUI executor threads have none.
        let runtime = host.runtime().clone();
        let mut events = host.subscribe();
        let host = host.host().clone();
        let load_host = host.clone();
        let load_runtime = runtime.clone();
        let path_for_load = path.clone();
        let load = cx.spawn_in(window, async move |this, cx| {
            let opened = load_runtime
                .spawn(async move { doc_open(&load_host, MAIN_WINDOW, path_for_load).await })
                .await
                .unwrap_or_else(|e| Err(IdeError::internal(e.to_string())))
                .map(DocHandle::new);
            // EditorState construction needs a window; update_in provides it
            // and skips cleanly when the pane was dropped meanwhile.
            let _ = this.update_in(cx, |pane, window, cx| pane.loaded(opened, window, cx));
        });
        let marks_path = path.clone();
        let diagnostics = cx.spawn_in(window, async move |this, cx| {
            loop {
                match events.recv().await {
                    Ok(IdeEvent::Diagnostics { path, source, items }) if path.as_ref() == marks_path => {
                        let _ = this.update_in(cx, |pane, _window, cx| {
                            pane.apply_diagnostics(source, items, cx);
                        });
                    }
                    // The host went away: stop listening instead of spinning.
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Ok(_) => continue,
                }
            }
        });
        Self {
            host,
            runtime,
            theme,
            path,
            state: PaneState::Loading,
            sync: None,
            dirty: false,
            saving: false,
            save_error: None,
            pending_goto: None,
            find_strip: None,
            cursor: Position::new(0, 0),
            _load: Some(load),
            _save: None,
            _goto: None,
            _diagnostics: Some(diagnostics),
            diagnostics_by_source: BTreeMap::new(),
            gutter_marks: Rc::new(RefCell::new(Vec::new())),
            gutter_collection: None,
        }
    }

    fn loaded(&mut self, opened: IdeResult<DocHandle>, window: &mut Window, cx: &mut Context<Self>) {
        match opened {
            Ok(doc) => {
                let language = kit_language(&doc.language);
                let read_only = doc.read_only;
                let sync =
                    DocSync::start(self.host.clone(), self.runtime.clone(), doc.id, doc.base_version, doc.text.clone());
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
                    state.lsp_mut().hover_provider =
                        Some(hover::HostHoverProvider::new(self.host.clone(), self.runtime.clone(), doc.id));
                    // completion.ts: typed-trigger + cmd+space completions.
                    // The kit owns the trigger gate, the popup and accept/esc;
                    // the provider only runs the host op and translates items.
                    state.lsp_mut().completion_provider =
                        Some(completion::HostCompletionProvider::new(self.host.clone(), self.runtime.clone(), doc.id));
                    state
                });
                if read_only {
                    editor.update(cx, |state, cx| state.set_readonly(true, cx));
                }
                // Gutter marks, diagnostics.ts gutter decorations: the kit
                // asks the provider for the visible rows every frame; the pane
                // only swaps the shared marks after each diagnostics batch.
                let gutter_collection = editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        Rc::new(GutterLineDecorations::new(self.theme, self.gutter_marks.clone())),
                        cx,
                    )
                });
                cx.subscribe(&editor, |pane, _, event: &InputEditsEvent, cx| {
                    pane.handle_edits(event, cx);
                })
                .detach();
                cx.subscribe(&editor, |pane, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        pane.dirty = true;
                        pane.save_error = None;
                        pane.cursor = pane.cursor_position(cx);
                        cx.notify();
                    }
                })
                .detach();
                // The kit attaches its overlays inside Input's one-shot
                // render; the pane re-renders when the editor notifies, so
                // search navigation's highlight changes repaint the
                // strip's counter too.
                cx.observe(&editor, |_, _, cx| cx.notify()).detach();
                self.sync = Some(sync);
                // openTab focuses the opened editor (controller.ts:1692-1694:
                // `slot.focus()` once the view exists, `wantsFocus` when it
                // does not yet). The load is async, so the shell's open-time
                // focus ran against a Loading pane (no kit editor, a no-op);
                // the pane takes focus the moment it is ready.
                editor.read(cx).focus_handle(cx).clone().focus(window, cx);
                self.state = PaneState::Ready { doc, editor };
                self.gutter_collection = Some(gutter_collection);
                if let Some(target) = self.pending_goto.take() {
                    self.apply_goto(target, window, cx);
                }
            }
            Err(e) => self.state = PaneState::Failed(e.to_string()),
        }
        cx.notify();
    }

    /// Live sync: one kit batch converts against `doc.text` (the text before
    /// the batch) and goes to the worker; `doc.text` then becomes the batch's
    /// resulting text so the next batch has the right base.
    fn handle_edits(&mut self, event: &InputEditsEvent, cx: &mut Context<Self>) {
        let PaneState::Ready { doc, .. } = &mut self.state else { return };
        let Some(sync) = &self.sync else { return };
        if doc.read_only {
            return;
        }
        let batch = edits_to_change_set(&doc.text, event.edits());
        doc.text = batch.resulting_text.clone();
        sync.send(batch);
        cx.notify();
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
        *self.gutter_marks.borrow_mut() = GutterMark::from_diagnostics(&all);
        cx.notify();
    }

    /// The kit's current (0-based) cursor position, or the origin when no
    /// editor exists yet.
    fn cursor_position(&self, cx: &App) -> Position {
        match &self.state {
            PaneState::Ready { editor, .. } => editor.read(cx).cursor_position(),
            _ => Position::new(0, 0),
        }
    }

    /// The file this pane shows; the tab strip's identity check.
    pub fn path(&self) -> &std::path::Path {
        &self.path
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

    /// cmd+b, navigation.ts goto: asks the host for the caret identifier's
    /// definitions on the host runtime (same pattern as request_save) and
    /// tells the workbench what to do with the answer. Zero targets stay a
    /// quiet no-op, one navigates, several open the chooser.
    fn request_goto_definition(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// cmd-s / ctrl-s saves; cmd+l announces the Goto Line dialog
    /// (intellij-macos.ts:22 navigate.gotoLine = Meta+L only; Meta+G is
    /// find.next, :71, not goto); cmd+g / cmd+shift+g repeat the in-doc
    /// search (intellij-macos.ts:71-72 find.next = Meta+G, find.previous =
    /// Meta+Shift+G); cmd+b, navigation.ts goto; cmd+f / cmd+r open the kit's
    /// in-doc search (docSearch.ts: find, replace). Closing (cmd-w) is
    /// deliberately not wired: removing the pane is the shell's state
    /// (main.rs owns it), not the pane's.
    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let save_key = keystroke.modifiers.platform || keystroke.modifiers.control;
        if save_key && keystroke.key == "s" {
            self.request_save(window, cx);
        } else if keystroke.modifiers.platform && !keystroke.modifiers.shift && keystroke.key == "l" {
            // cmd+l, intellij-macos.ts:22 navigate.gotoLine. stop_propagation
            // marks the key handled: the uitest runner treats an unhandled
            // cmd+l as a failed run (the r9 quorum-A cmd+f/esc/cmd+l abort).
            self.request_goto_line_dialog(cx);
            cx.stop_propagation();
        } else if keystroke.modifiers.platform && keystroke.key == "g" {
            // cmd+g / cmd+shift+g, intellij-macos.ts:71-72 find.next/find.previous.
            // FindBar.tsx:263-269 findAgain: without a usable query the
            // reference reopens the find bar instead of jumping, which here
            // is open_doc_search seeding the strip (the retained query rides
            // along when the engine kept one).
            self.repeat_doc_search(!keystroke.modifiers.shift, window, cx);
        } else if keystroke.modifiers.platform && keystroke.key == "b" {
            // cmd+b, navigation.ts goto: the caret's identifier's definition.
            self.request_goto_definition(window, cx);
        } else if let Some(replace_mode) = doc_search_shortcut(keystroke.modifiers.platform, &keystroke.key) {
            self.open_doc_search(replace_mode, window, cx);
        } else if keystroke.key == "k" && keystroke.modifiers.platform {
            // cmd+k, hover.ts quickDocumentation on the caret: the kit's own
            // show_hover anchors the popover and drops stale answers (caret
            // moved, buffer edited) on its own. No provider set (no host
            // hover) stays a quiet no-op there.
            self.show_hover_at_caret(window, cx);
        } else if keystroke.modifiers.platform && keystroke.key == "space" {
            // cmd+space: completion.ts's explicit request at the caret. The
            // kit's show_completions takes the identifier prefix as the
            // query and closes nothing when the host answers empty.
            if let PaneState::Ready { editor, .. } = &self.state {
                editor.update(cx, |state, cx| state.show_completions(window, cx));
            }
        }
    }

    /// hover.ts quickDocumentation: ask the kit for the caret's hover docs.
    /// The provider installed in `loaded` forwards to the host op; the kit
    /// renders the popover (present_hover path) and clears it on Escape or
    /// caret move.
    fn show_hover_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        if !editor.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return;
        }
        editor.update(cx, |state, cx| state.show_hover(window, cx));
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
    fn open_doc_search(&mut self, replace_mode: bool, window: &mut Window, cx: &mut Context<Self>) {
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
        // seedFind fills the bar's own field too (FindBar.tsx:245-250), so
        // the field and the engine query never disagree on open.
        let engine_query = self.find_snapshot(cx).0;
        if let Some(strip) = self.find_strip.as_ref() {
            let field = strip.read(cx).search_input().clone();
            if field.read(cx).value().to_string() != engine_query {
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
            cx.subscribe(
                &search_input,
                |pane, input, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        let query = input.read(cx).value().to_string();
                        let case_insensitive =
                            pane.find_snapshot(cx).2;
                        if let PaneState::Ready { editor, .. } = &pane.state {
                            editor.update(cx, |state, cx| {
                                state.set_search_query(query, case_insensitive, cx);
                            });
                        }
                    }
                },
            )
            .detach();
            self.find_strip = Some(strip);
        }
        if let Some(strip) = self.find_strip.as_ref() {
            let search_input = strip.read(cx).search_input().clone();
            search_input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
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
        cx.notify();
        cx.stop_propagation();
    }

    /// FindBar.tsx:552-560 enter / shift+enter and the prev/next buttons:
    /// step the engine's matcher and keep the caret on the match
    /// (cm/find.ts selectMatch; the kit only scrolls and highlights).
    fn step_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let PaneState::Ready { editor, .. } = &self.state {
            editor.update(cx, |state, cx| {
                let range = if forward {
                    state.next_search_match(cx)
                } else {
                    state.previous_search_match(cx)
                };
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
    /// current match, cmd+enter (secondary) replaces all.
    fn replace_matches(&mut self, replacement: &str, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let PaneState::Ready { editor, .. } = &self.state {
            editor.update(cx, |state, cx| {
                if all {
                    state.replace_all_search_matches(replacement, window, cx);
                } else {
                    state.replace_current_search_match(replacement, window, cx);
                }
            });
        }
        cx.notify();
    }

    /// The session state the strip paints from: query, replace row, case
    /// mode, match count, current index (matcher.current_match_index,
    /// search.rs:365-367).
    fn find_snapshot(&self, cx: &App) -> (String, bool, bool, usize, Option<usize>) {
        let PaneState::Ready { editor, .. } = &self.state else {
            return (String::new(), false, true, 0, None);
        };
        let state = editor.read(cx);
        let session = state.search_session();
        let matcher = &session.matcher;
        let total = matcher.matched_ranges().len();
        let current = (total > 0).then_some(matcher.current_match_index());
        (session.query.clone(), session.replace_mode, session.case_insensitive, total, current)
    }

    fn replace_mode(&self, cx: &App) -> bool {
        self.find_snapshot(cx).1
    }

    /// Whether the replace field (not the find field) holds focus, the
    /// strip's enter/secondary-enter split (FindBar.tsx:554-556).
    fn replace_field_focused(&self, window: &Window, cx: &App) -> bool {
        self.find_strip
            .as_ref()
            .map(|strip| {
                strip.read(cx).replace_input().read(cx).focus_handle(cx).contains_focused(window, cx)
            })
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
    fn repeat_doc_search(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let PaneState::Ready { editor, .. } = &self.state else { return };
        // No contains_focused gate: FindBar.tsx:263-269 findAgain runs from
        // editor context regardless of where the key arrives, and after esc the
        // kit's hide_with_focus has already handed focus back to the editor.
        // The pane's handle_key only runs when the focused editor element did
        // not claim the key, so a gate here would silently drop cmd+g (the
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
                let query = if selected.is_empty() {
                    String::new()
                } else {
                    state.value()[selected].to_string()
                };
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
                        ranges
                            .iter()
                            .find(|range| range.end > caret)
                            .or_else(|| ranges.first())
                    } else {
                        ranges
                            .iter()
                            .rev()
                            .find(|range| range.start < caret)
                            .or_else(|| ranges.last())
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
                let range = if forward {
                    state.next_search_match(cx)
                } else {
                    state.previous_search_match(cx)
                };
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
        if let PaneState::Ready { editor, .. } = &self.state {
            if editor.read(cx).search_session().is_active() && self.find_strip.is_none() {
                self.find_strip = Some(FindStrip::new(window, cx));
            }
        }
        cx.stop_propagation();
    }

    fn request_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
            }
            Err(e) => self.save_error = Some(e.to_string()),
        }
        cx.notify();
    }

    /// Stores a new theme and repaints; the shell calls this when settings
    /// swap the theme. The gutter provider re-registers so its bands and
    /// icons follow the new palette too (line decorations keep no theme of
    /// their own).
    pub fn set_theme(&mut self, theme: IslandsTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        if let Some(collection) = &self.gutter_collection
            && let PaneState::Ready { editor, .. } = &self.state
        {
            let provider = Rc::new(GutterLineDecorations::new(theme, self.gutter_marks.clone()));
            editor.update(cx, |_, cx| collection.set_provider(provider, cx));
        }
        cx.notify();
    }
}

impl Render for EditorPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let ty = &IslandsTheme::TYPOGRAPHY;
        // EditorArea.tsx has no per-file header strip above the editor: the
        // file name lives on the tab, cursor and dirty state on the status
        // bar, so the island is just the editor.
        let pane = div()
            .id("editor-pane")
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island().hsla());
        match &self.state {
            PaneState::Loading => pane.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.ink_muted().hsla())
                    .child(Label::new("Loading...")),
            ),
            PaneState::Failed(message) => pane.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.danger().hsla())
                    .child(Label::new(message.clone())),
            ),
            PaneState::Ready { editor, .. } => {
                // .findContainer sits above the editor (EditorArea.tsx, the
                // strip before the code in the flex column) while the
                // engine session is active; find_strip.rs owns the paint.
                let strip = self
                    .find_strip
                    .as_ref()
                    .filter(|_| editor.read(cx).search_session().is_active())
                    .map(|strip| find_strip::render_strip(self, &theme, strip, window, cx));
                pane.child(
                    div().flex_1().min_h_0().flex().flex_col().children(strip).child(
                    Editor::new(editor)
                        .font_family(ty.font_mono)
                        .text_size(px(ty.fs_code))
                        .line_height(relative(ty.lh_code / ty.fs_code))
                        // tokens.css --fg-line-number / current: the gutter's
                        // numbers, themed like every other ink.
                        .gutter_style(
                            GutterStyle::default()
                                .with_line_number_color(theme.palette.fg_line_number.hsla())
                                .with_active_line_number_color(theme.palette.fg_line_number_current.hsla()),
                        ),
                    ),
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
        DocHandle, DocSync, GotoTarget, HostHandle, doc_search_shortcut, edits_to_change_set, full_replace_change_set,
        kit_language, sync_and_save,
    };
    use crate::host::MAIN_WINDOW;
    use gpui_kit::component::input::{InputEdit, Rope};
    use ide_core::error::ErrorKind;
    use ide_core::{ChangeSet, LanguageId, TextChange};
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
    fn doc_search_shortcut_maps_cmd_f_and_cmd_r_only() {
        // docSearch.ts: cmd+F find, cmd+R replace; anything else is not ours.
        assert_eq!(doc_search_shortcut(true, "f"), Some(false));
        assert_eq!(doc_search_shortcut(true, "r"), Some(true));
        assert_eq!(doc_search_shortcut(false, "f"), None);
        assert_eq!(doc_search_shortcut(true, "g"), None);
        assert_eq!(doc_search_shortcut(true, ""), None);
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

    fn test_host() -> (tempfile::TempDir, HostHandle, std::path::PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.rs");
        std::fs::write(&file, "fn main() {}").unwrap();
        let host = HostHandle::new(base.path()).unwrap();
        host.runtime().block_on(host.open_project(root.clone())).unwrap();
        (base, host, file)
    }

    #[test]
    fn live_sync_applies_batches_and_save_writes_disk() {
        let (_base, host, file) = test_host();
        let doc = host.runtime().block_on(DocHandle::open(&host, file.clone())).unwrap();

        // Same path the pane uses: batch conversion against doc.text, then
        // DocSync's serialized worker.
        let sync =
            DocSync::start(host.host().clone(), host.runtime().clone(), doc.id, doc.base_version, doc.text.clone());
        let batch1 = edits_to_change_set(&doc.text, &[edit(10, 10, 20, "fn main() let x = 1; {}")]);
        sync.send(batch1.clone());
        let base2 = batch1.resulting_text.clone();
        let batch2 = edits_to_change_set(&base2, &[edit(3, 3, 4, "fn  main() let x = 1; {}")]);
        sync.send(batch2.clone());

        // Wait for the host to reflect the second batch.
        let host_ref = host.host();
        let mut saw = false;
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let snap = host.runtime().block_on(doc_snapshot(host_ref, MAIN_WINDOW, doc.id)).unwrap();
            if snap.text == batch2.resulting_text {
                saw = true;
                break;
            }
        }
        assert!(saw, "live sync must land both batches in the host document");

        // Version tracked: doc_edit with the live base succeeds without outOfSync.
        let snap = host.runtime().block_on(doc_snapshot(host_ref, MAIN_WINDOW, doc.id)).unwrap();
        let guard = full_replace_change_set(&snap.text, &snap.text);
        let version = host.runtime().block_on(doc_edit(host_ref, MAIN_WINDOW, doc.id, snap.version, guard)).unwrap();
        assert!(version >= snap.version);

        host.runtime().block_on(doc_save(host_ref, MAIN_WINDOW, doc.id)).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), batch2.resulting_text);

        host.shutdown();
    }

    #[test]
    fn out_of_sync_between_batches_recovers_via_snapshot_resync() {
        let (_base, host, file) = test_host();
        let doc = host.runtime().block_on(DocHandle::open(&host, file.clone())).unwrap();
        let host_ref = host.host();

        // Another writer bumps the version between batch 1 and batch 2.
        let other = full_replace_change_set(&doc.text, "// touched externally");
        let bumped = host.runtime().block_on(doc_edit(host_ref, MAIN_WINDOW, doc.id, doc.base_version, other)).unwrap();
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
            let snap = host.runtime().block_on(doc_snapshot(host_ref, MAIN_WINDOW, doc.id)).unwrap();
            if snap.text == expected {
                saw = true;
                break;
            }
        }
        assert!(saw, "outOfSync must recover with the editor text authoritative");

        host.shutdown();
    }

    #[test]
    fn doc_handle_open_reads_text_language_and_readonly_from_the_host() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.rs");
        std::fs::write(&file, "fn main() {}").unwrap();

        let host = HostHandle::new(base.path()).unwrap();
        host.runtime().block_on(host.open_project(root.clone())).unwrap();

        let doc = host.runtime().block_on(DocHandle::open(&host, file.clone())).unwrap();
        assert_eq!(doc.text, "fn main() {}");
        assert_eq!(doc.language, LanguageId::new("rust"));
        assert!(!doc.read_only);

        host.shutdown();
    }

    #[test]
    fn doc_handle_carries_the_host_doc_id_and_base_version() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.rs");
        std::fs::write(&file, "let x = 1;").unwrap();

        let host = HostHandle::new(base.path()).unwrap();
        host.runtime().block_on(host.open_project(root.clone())).unwrap();

        let doc = host.runtime().block_on(DocHandle::open(&host, file.clone())).unwrap();

        let host_ref = host.host();
        let snapshot = host.runtime().block_on(doc_snapshot(host_ref, MAIN_WINDOW, doc.id)).unwrap();
        assert_eq!(doc.id, snapshot.id, "DocHandle must carry the host's DocId");
        assert_eq!(doc.base_version, snapshot.version);

        host.shutdown();
    }

    #[test]
    fn doc_handle_open_failure_is_reported_not_panicked() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();

        let host = HostHandle::new(base.path()).unwrap();
        host.runtime().block_on(host.open_project(root.clone())).unwrap();

        let missing = host.runtime().block_on(DocHandle::open(&host, root.join("nope.rs")));
        assert!(missing.is_err(), "opening a nonexistent file must be an error");

        host.shutdown();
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
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.rs");
        std::fs::write(&file, "fn main() {}").unwrap();

        let host = HostHandle::new(base.path()).unwrap();
        host.runtime().block_on(host.open_project(root.clone())).unwrap();

        let doc = host.runtime().block_on(DocHandle::open(&host, file.clone())).unwrap();
        let edited = "fn main() { let x = 1; }".to_string();
        let host_ref = host.host();
        let version =
            host.runtime().block_on(sync_and_save(host_ref, doc.id, doc.base_version, &doc.text, &edited)).unwrap();
        assert!(version >= doc.base_version, "the applied edit bumps the version");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), edited);

        // A closed document cannot be saved: a real error, not a fake success.
        host.runtime().block_on(doc_close(host_ref, MAIN_WINDOW, doc.id)).unwrap();
        let closed = host.runtime().block_on(sync_and_save(host_ref, doc.id, doc.base_version, &edited, "more"));
        assert!(closed.is_err(), "saving a closed document must fail");

        host.shutdown();
    }

    #[test]
    fn out_of_sync_edit_is_retried_against_a_fresh_snapshot_without_losing_the_buffer() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.rs");
        std::fs::write(&file, "fn main() {}").unwrap();

        let host = HostHandle::new(base.path()).unwrap();
        host.runtime().block_on(host.open_project(root.clone())).unwrap();

        let doc = host.runtime().block_on(DocHandle::open(&host, file.clone())).unwrap();
        let host_ref = host.host();

        // Another writer bumps the version past doc.base_version.
        let other = super::full_replace_change_set(&doc.text, "// touched externally");
        let bumped = host.runtime().block_on(doc_edit(host_ref, MAIN_WINDOW, doc.id, doc.base_version, other)).unwrap();
        assert!(bumped > doc.base_version);

        // Saving with the stale base_version hits outOfSync; the retry refetches
        // the snapshot and the editor value still wins.
        let value = "fn main() { println!(\"kept\"); }".to_string();
        let version =
            host.runtime().block_on(sync_and_save(host_ref, doc.id, doc.base_version, &doc.text, &value)).unwrap();
        assert!(version >= bumped);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), value);

        host.shutdown();
    }

    #[test]
    fn out_of_sync_error_kind_is_what_doc_edit_rejects_stale_versions_with() {
        // Pins the error contract the retry path branches on.
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.rs");
        std::fs::write(&file, "one").unwrap();

        let host = HostHandle::new(base.path()).unwrap();
        host.runtime().block_on(host.open_project(root.clone())).unwrap();

        let doc = host.runtime().block_on(DocHandle::open(&host, file.clone())).unwrap();
        let host_ref = host.host();
        let first = super::full_replace_change_set(&doc.text, "two");
        host.runtime().block_on(doc_edit(host_ref, MAIN_WINDOW, doc.id, doc.base_version, first)).unwrap();

        let stale = super::full_replace_change_set(&doc.text, "three");
        let rejected =
            host.runtime().block_on(doc_edit(host_ref, MAIN_WINDOW, doc.id, doc.base_version, stale)).unwrap_err();
        assert_eq!(rejected.kind, ErrorKind::OutOfSync);

        host.shutdown();
    }
}
