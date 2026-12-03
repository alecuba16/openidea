//! Editor slice: opens a document through the host runtime and shows it in a
//! kit code editor. Proves the D5 amendment (editor early) inside the same
//! window the tree worker composes.

use crate::host::{HostHandle, MAIN_WINDOW};
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::{App, Context, Entity, Task, Window, div, px, relative};
use gpui_kit::prelude::*;
use gpui_kit::component::label::Label;
use ide_core::{IdeResult, LanguageId};
use ide_host::ops::doc::doc_open;
use ide_workspace::DocumentInfo;
use std::path::PathBuf;

/// What `doc_open` returned, reduced to what the pane shows. Plain data, no
/// GPUI state: unit-testable without a window.
pub struct DocHandle {
    pub text: String,
    pub language: LanguageId,
    pub read_only: bool,
}

impl DocHandle {
    pub fn new(info: DocumentInfo) -> Self {
        Self {
            text: info.text,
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
/// dirty flag from editor change events, shows the language id and path.
pub struct EditorPane {
    path: PathBuf,
    state: PaneState,
    dirty: bool,
    /// Held so the async open is not dropped mid-flight; underscore because
    /// nothing reads it after construction.
    _load: Option<Task<()>>,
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
        // not the borrowed handle.
        let host = host.host().clone();
        let path_for_load = path.clone();
        let load = cx.spawn_in(window, async move |this, cx| {
            let opened = doc_open(&host, MAIN_WINDOW, path_for_load).await.map(DocHandle::new);
            // EditorState construction needs a window; update_in provides it
            // and skips cleanly when the pane was dropped meanwhile.
            let _ = this.update_in(cx, |pane, window, cx| pane.loaded(opened, window, cx));
        });
        Self { path, state: PaneState::Loading, dirty: false, _load: Some(load) }
    }

    fn loaded(
        &mut self,
        opened: IdeResult<DocHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                if self.dirty {
                    header = header.text_color(theme.accent().hsla()).child(Label::new("Unsaved"));
                } else if doc.read_only {
                    header = header.child(Label::new("Read only"));
                }
                // TODO(spike): wire doc_save; edits stay in the kit editor only.
                header = header.child(Label::new("Saving not wired in this spike"));
            }
        }
        header
    }
}

impl Render for EditorPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = IslandsTheme::light();
        let ty = &IslandsTheme::TYPOGRAPHY;
        let pane = div().size_full().flex().flex_col().bg(theme.island().hsla());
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
    use super::{DocHandle, HostHandle, kit_language};
    use ide_core::LanguageId;
    use std::time::Duration;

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
}
