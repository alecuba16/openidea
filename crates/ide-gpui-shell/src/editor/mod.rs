//! Editor slice: opens a document through the host runtime and shows it in a
//! kit code editor. Proves the D5 amendment (editor early) inside the same
//! window the tree worker composes.

use crate::host::{HostHandle, MAIN_WINDOW};
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::{App, Context, Entity, KeyDownEvent, Task, Window, div, px, relative};
use gpui_kit::prelude::*;
use gpui_kit::component::label::Label;
use ide_core::error::ErrorKind;
use ide_core::{ChangeSet, DocId, IdeError, IdeResult, LanguageId, TextChange};
use ide_host::ops::doc::{doc_edit, doc_open, doc_save, doc_snapshot};
use ide_workspace::DocumentInfo;
use std::path::PathBuf;
use std::sync::Arc;

/// What `doc_open` returned, reduced to what the pane shows. Plain data, no
/// GPUI state: unit-testable without a window.
pub struct DocHandle {
    pub id: DocId,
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

/// The buffer value expressed as one full-document replacement of `old`.
/// `ChangeSet` offsets are UTF-16 code units into the original text
/// (`ide-core/src/text.rs`, CodeMirror semantics), so a full replace only
/// needs `old`'s UTF-16 length.
fn full_replace_change_set(old: &str, new: &str) -> ChangeSet {
    ChangeSet {
        changes: vec![TextChange { from: 0, to: utf16_len(old) as u32, insert: new.to_owned() }],
    }
}

/// Syncs `value` into the document, then saves it. Returns the version after
/// the applied edit.
///
/// Per the lane brief this piggybacks the sync on save instead of forwarding
/// every `InputEditsEvent` to `doc_edit` (per-keystroke delta forwarding is
/// deferred; the kit's `InputEdit` uses byte offsets, `ChangeSet` UTF-16, and
/// the conversion needs the pre-batch text tracked continuously).
///
/// An `outOfSync` rejection means the host moved on (another writer bumped the
/// version). We refetch `doc_snapshot` and retry the full replace against the
/// fresh text: the editor value is authoritative, so no unsaved buffer text is
/// lost. One retry; a document that keeps changing fails honestly.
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
pub fn editor_pane(host: &HostHandle, path: PathBuf, window: &Window, cx: &mut App) -> Entity<EditorPane> {
    cx.new(|cx| EditorPane::new(host, path, window, cx))
}

/// The editor island before any file is open: an honest empty state, matching
/// the React empty editor hint (emptyEditorHints), not a fake editor.
pub fn editor_placeholder() -> impl IntoElement {
    let theme = IslandsTheme::light();
    let ty = &IslandsTheme::TYPOGRAPHY;
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            Label::new("Select a file in the project tree")
                .font_family(ty.font_ui)
                .text_size(px(ty.fs_ui))
                .text_color(theme.ink_muted().hsla()),
        )
}

/// One open document in a kit code editor: loads via `doc_open`, tracks a
/// dirty flag from editor change events, syncs and saves on cmd-s/ctrl-s.
pub struct EditorPane {
    host: Arc<ide_host::Host>,
    /// Doc ops run through `host.blocking` (tokio `spawn_blocking`), which
    /// needs the host runtime's context; GPUI's executor threads have none.
    runtime: tokio::runtime::Handle,
    path: PathBuf,
    state: PaneState,
    dirty: bool,
    saving: bool,
    save_error: Option<String>,
    /// Held so the async open is not dropped mid-flight; underscore because
    /// nothing reads it after construction.
    _load: Option<Task<()>>,
    /// Same for the in-flight save.
    _save: Option<Task<()>>,
}

enum PaneState {
    Loading,
    Failed(String),
    Ready {
        doc: DocHandle,
        editor: Entity<EditorState>,
    },
}

impl EditorPane {
    pub fn new(host: &HostHandle, path: PathBuf, window: &Window, cx: &mut Context<Self>) -> Self {
        // The spawn requires 'static, so it holds its own Arc<Host> clone,
        // not the borrowed handle. The runtime handle comes with it: doc ops
        // need the host runtime's context, GPUI executor threads have none.
        let runtime = host.runtime().clone();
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
        Self {
            host,
            runtime,
            path,
            state: PaneState::Loading,
            dirty: false,
            saving: false,
            save_error: None,
            _load: Some(load),
            _save: None,
        }
    }

    fn loaded(&mut self, opened: IdeResult<DocHandle>, window: &mut Window, cx: &mut Context<Self>) {
        match opened {
            Ok(doc) => {
                let language = kit_language(&doc.language);
                let editor = cx.new(|cx| {
                    EditorState::new(window, cx)
                        .language(language)
                        .default_value(doc.text.clone())
                });
                if doc.read_only {
                    editor.update(cx, |state, cx| state.set_readonly(true, cx));
                }
                cx.subscribe(&editor, |pane, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        pane.dirty = true;
                        pane.save_error = None;
                        cx.notify();
                    }
                })
                .detach();
                self.state = PaneState::Ready { doc, editor };
            }
            Err(e) => self.state = PaneState::Failed(e.to_string()),
        }
        cx.notify();
    }

    /// cmd-s / ctrl-s. Closing (cmd-w) is deliberately not wired: removing the
    /// pane is the shell's state (main.rs owns it), not the pane's.
    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let save_key = keystroke.modifiers.platform || keystroke.modifiers.control;
        if save_key && keystroke.key == "s" {
            self.request_save(window, cx);
        }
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

    fn header(&self) -> impl IntoElement {
        let theme = IslandsTheme::light();
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.to_string_lossy().into_owned());
        let ty = &IslandsTheme::TYPOGRAPHY;
        let mut header = div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_2()
            .text_color(theme.ink_secondary().hsla())
            .font_family(ty.font_ui)
            .text_size(px(ty.fs_small))
            .child(Label::new(name));
        match &self.state {
            PaneState::Loading => {
                header = header.child(Label::new("Opening document..."));
            }
            PaneState::Failed(_) => {
                header = header
                    .text_color(theme.danger().hsla())
                    .child(Label::new("Open failed"));
            }
            PaneState::Ready { doc, .. } => {
                header = header.child(Label::new(doc.language.as_str().to_string()));
                if let Some(message) = &self.save_error {
                    header = header
                        .text_color(theme.danger().hsla())
                        .child(Label::new(format!("Save failed: {message}")));
                } else if self.saving {
                    header = header.child(Label::new("Saving..."));
                } else if self.dirty {
                    header = header.text_color(theme.accent().hsla()).child(Label::new("Unsaved"));
                } else if doc.read_only {
                    header = header.child(Label::new("Read only"));
                }
            }
        }
        header
    }
}

impl Render for EditorPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = IslandsTheme::light();
        let ty = &IslandsTheme::TYPOGRAPHY;
        let pane = div()
            .id("editor-pane")
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island().hsla());
        let pane = match &self.state {
            PaneState::Loading => pane.child(self.header()).child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.ink_muted().hsla())
                    .child(Label::new("Loading...")),
            ),
            PaneState::Failed(message) => pane.child(self.header()).child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.danger().hsla())
                    .child(Label::new(message.clone())),
            ),
            PaneState::Ready { editor, .. } => pane
                .child(self.header())
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(
                            Editor::new(editor)
                                .font_family(ty.font_mono)
                                .text_size(px(ty.fs_code))
                                .line_height(relative(ty.lh_code / ty.fs_code)),
                        ),
                ),
        };
        pane
    }
}

#[cfg(test)]
mod tests {
    use super::{DocHandle, HostHandle, full_replace_change_set, kit_language, sync_and_save};
    use crate::host::MAIN_WINDOW;
    use ide_core::error::ErrorKind;
    use ide_core::{ChangeSet, LanguageId, TextChange};
    use ide_host::ops::doc::{doc_close, doc_edit, doc_snapshot};

    #[test]
    fn doc_handle_open_reads_text_language_and_readonly_from_the_host() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.rs");
        std::fs::write(&file, "fn main() {}").unwrap();

        let host = HostHandle::new(base.path()).unwrap();
        host.runtime()
            .block_on(host.open_project(root.clone()))
            .unwrap();

        let doc = host
            .runtime()
            .block_on(DocHandle::open(&host, file.clone()))
            .unwrap();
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

        let doc = host
            .runtime()
            .block_on(DocHandle::open(&host, file.clone()))
            .unwrap();

        let host_ref = host.host();
        let snapshot = host
            .runtime()
            .block_on(doc_snapshot(host_ref, MAIN_WINDOW, doc.id))
            .unwrap();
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

        let missing = host
            .runtime()
            .block_on(DocHandle::open(&host, root.join("nope.rs")));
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
        assert_eq!(
            set,
            ChangeSet { changes: vec![TextChange { from: 0, to: 8, insert: "new".into() }] }
        );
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

        let doc = host
            .runtime()
            .block_on(DocHandle::open(&host, file.clone()))
            .unwrap();
        let edited = "fn main() { let x = 1; }".to_string();
        let host_ref = host.host();
        let version = host
            .runtime()
            .block_on(sync_and_save(host_ref, doc.id, doc.base_version, &doc.text, &edited))
            .unwrap();
        assert!(version >= doc.base_version, "the applied edit bumps the version");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), edited);

        // A closed document cannot be saved: a real error, not a fake success.
        host.runtime().block_on(doc_close(host_ref, MAIN_WINDOW, doc.id)).unwrap();
        let closed = host
            .runtime()
            .block_on(sync_and_save(host_ref, doc.id, doc.base_version, &edited, "more"));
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

        let doc = host
            .runtime()
            .block_on(DocHandle::open(&host, file.clone()))
            .unwrap();
        let host_ref = host.host();

        // Another writer bumps the version past doc.base_version.
        let other = super::full_replace_change_set(&doc.text, "// touched externally");
        let bumped = host
            .runtime()
            .block_on(doc_edit(host_ref, MAIN_WINDOW, doc.id, doc.base_version, other))
            .unwrap();
        assert!(bumped > doc.base_version);

        // Saving with the stale base_version hits outOfSync; the retry refetches
        // the snapshot and the editor value still wins.
        let value = "fn main() { println!(\"kept\"); }".to_string();
        let version = host
            .runtime()
            .block_on(sync_and_save(host_ref, doc.id, doc.base_version, &doc.text, &value))
            .unwrap();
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
        let rejected = host
            .runtime()
            .block_on(doc_edit(host_ref, MAIN_WINDOW, doc.id, doc.base_version, stale))
            .unwrap_err();
        assert_eq!(rejected.kind, ErrorKind::OutOfSync);

        host.shutdown();
    }
}