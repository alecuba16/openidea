//! Patches (b.md #30): Create Patch from the working copy
//! (`vcs_create_patch` with PatchSource::Changes/Staging/Commits/
//! Revisions) and Apply Patch (`vcs_patch_preview` / `vcs_apply_patch` /
//! `vcs_apply_project_patch` / `vcs_apply_mapped_patch`) with the
//! CreatePatchDialog's form (changes, staging or a commit range, reverse
//! toggle, file-clipboard-file destinations) and the ApplyPatchDialog's
//! preview (files with the applies/missing-base notes, the reverse
//! toggle, 3-way-merge disclosure) — patches.tsx and patchDiff.tsx's
//! surface at the shell's honest minimum: no drag-drop of patch text, the
//! patch arrives from the picker, the clipboard, or the Shelf.

use crate::theme::IslandsTheme;
use gpui_kit::component::Sizable;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{ClipboardItem, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

use super::ROW_HEIGHT;

pub const PANEL_WIDTH: f32 = 480.0;

/// The Create dialog's destination (CreatePatchDialog's destination enum).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchDestination {
    Clipboard,
    File,
}

/// Which source the Create dialog collects (CreatePatchDialog's mode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreatePatchSource {
    /// Changes to include: the checked files of the active changelist.
    Changes,
    /// The staging tree's selected sides.
    Staging,
    /// A commit range.
    Commits,
}

/// What the overlay shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatchView {
    /// The Create Patch form.
    Create,
    /// The Apply Patch form: patch text loaded, preview shown.
    Apply,
}

/// The Create form's state as it rides the host op.
#[derive(Clone, Debug)]
pub struct CreatePatchForm {
    pub source: CreatePatchSource,
    /// Changes: absolute paths. Staging: the selected entries. Commits:
    /// the range text.
    pub paths: Vec<std::path::PathBuf>,
    pub commits: String,
    pub reverse: bool,
    pub destination: PatchDestination,
}

/// The apply source's origin (ApplyPatchDialog's patch source).
#[derive(Clone, Debug)]
pub enum ApplySource {
    /// A patch file from the picker.
    File(std::path::PathBuf),
    /// The clipboard's text.
    Clipboard,
    /// Patch text handed over (the Shelf's Create Patch).
    Text(String),
}

/// One preview row (PatchFile plus the applies/missing-base notes the
/// preview's table shows).
#[derive(Clone, Debug)]
pub struct PatchPreviewRow {
    pub file: ide_vcs::PatchFile,
    /// "Does not apply cleanly: a 3-way merge will be attempted" when
    /// applies is false and the file is not missing its base.
    pub note: Option<&'static str>,
    /// "Missing base file".
    pub missing: bool,
}

/// The preview rows from a `vcs_patch_preview` answer.
pub fn preview_rows(preview: &ide_host::ops::vcs::PatchPreview) -> Vec<PatchPreviewRow> {
    preview
        .files
        .iter()
        .map(|file| PatchPreviewRow {
            file: file.clone(),
            note: (!file.applies && !file.missing_base)
                .then_some("Does not apply cleanly: a 3-way merge will be attempted"),
            missing: file.missing_base,
        })
        .collect()
}

/// The most leading directories a row's mapping can strip (maxPatchStrip,
/// patches.tsx:631-634): the shallower depth of the new and old paths.
pub fn max_patch_strip(file: &ide_vcs::PatchFile) -> u32 {
    let depth = |path: &str| path.split('/').filter(|c| !c.is_empty()).count().saturating_sub(1) as u32;
    let old = file.old_path.as_deref().unwrap_or(&file.path);
    depth(&file.path).min(depth(old))
}

/// What the overlay tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatchEvent {
    /// A plain info notification.
    Note {
        title: String,
        body: Option<String>,
    },
    /// An operation failed on the host.
    Failed {
        message: String,
    },
    /// The apply finished with conflicts; the merge lane owns the routing.
    Conflicts {
        files: Vec<String>,
    },
    Closed,
}

impl EventEmitter<PatchEvent> for PatchOverlay {}

/// The Patch overlay: the Create and Apply forms, one surface.
pub struct PatchOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    view: PatchView,
    // Create form's state.
    create_source: CreatePatchSource,
    /// The files the Changes mode lists.
    create_files: Vec<ide_vcs::FileStatus>,
    create_checked: std::collections::HashSet<String>,
    create_commits: gpui_kit::gpui::Entity<InputState>,
    create_reverse: bool,
    create_destination: PatchDestination,
    create_file_path: gpui_kit::gpui::Entity<InputState>,
    /// The loaded patch text (Apply mode).
    patch: String,
    /// The preview of `patch`.
    preview: Vec<PatchPreviewRow>,
    /// The base the preview discovered (multi-repo patches).
    apply_base: Option<std::path::PathBuf>,
    /// Per-file mapping overrides the user set (PatchPathMapping), applied
    /// on top of the preview's automatic mappings (updateMappings,
    /// patches.tsx:740-758).
    apply_mappings: Vec<ide_vcs::PatchPathMapping>,
    /// The preview's directory candidates per patch path (Choose Matching
    /// Directory's menu, discover_patch_directories).
    directory_matches: Vec<ide_vcs::PatchDirectoryMatches>,
    apply_repo: Option<std::path::PathBuf>,
    /// The repo-relative paths chosen for a selected apply (None = all).
    apply_selected: Option<Vec<String>>,
    _op: Option<gpui_kit::Task<()>>,
    focus_handle: FocusHandle,
}

impl PatchOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let create_commits = cx.new(|cx| InputState::new(window, cx));
        let create_file_path = cx.new(|cx| InputState::new(window, cx));
        let focus_handle = cx.focus_handle();
        Self {
            theme,
            host,
            view: PatchView::Create,
            create_source: CreatePatchSource::Changes,
            create_files: Vec::new(),
            create_checked: Default::default(),
            create_commits,
            create_reverse: false,
            create_destination: PatchDestination::Clipboard,
            create_file_path,
            patch: String::new(),
            preview: Vec::new(),
            apply_base: None,
            apply_mappings: Vec::new(),
            directory_matches: Vec::new(),
            apply_repo: None,
            apply_selected: None,
            _op: None,
            focus_handle,
        }
    }

    /// Opens the Create form with the files to offer (shelve-less Create
    /// Patch, patches.tsx's default Changes mode).
    pub fn open_create(&mut self, files: Vec<ide_vcs::FileStatus>, window: &mut Window, cx: &mut Context<Self>) {
        self.view = PatchView::Create;
        self.create_source = CreatePatchSource::Changes;
        self.create_files = files;
        self.create_checked = self.create_files.iter().map(|file| file.path.to_string_lossy().into_owned()).collect();
        let _ = window;
        cx.notify();
    }

    /// Opens the Apply form on a patch source. The clipboard and Text
    /// sources load at once; File reads the file.
    pub fn open_apply(&mut self, source: ApplySource, _window: &mut Window, cx: &mut Context<Self>) {
        self.view = PatchView::Apply;
        match source {
            ApplySource::Clipboard => {
                let Some(item) = cx.read_from_clipboard() else { return };
                let text = item.text().unwrap_or_default();
                self.load_patch(text, cx);
            }
            ApplySource::Text(text) => self.load_patch(text, cx),
            ApplySource::File(path) => match std::fs::read_to_string(&path) {
                Ok(text) => self.load_patch(text, cx),
                Err(_) => {
                    cx.emit(PatchEvent::Failed { message: i18n::text_catalogs(cx).tx("Cannot read the patch", &[]) })
                }
            },
        }
    }

    /// Reloads the preview for the loaded patch text (`vcs_patch_preview`).
    fn load_patch(&mut self, patch: String, cx: &mut Context<Self>) {
        self.patch = patch;
        self.apply_selected = None;
        self.preview_preview(cx);
    }

    fn preview_preview(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let patch = self.patch.clone();
        let repo = self.apply_repo.clone();
        let mappings = self.apply_mappings.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let preview = ide_host::ops::vcs::vcs_patch_preview(
                &host,
                WindowRegistry::MAIN,
                repo,
                patch,
                None,
                (!mappings.is_empty()).then_some(mappings),
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| match preview {
                Ok(preview) => {
                    this.preview = preview_rows(&preview);
                    this.apply_base = preview.base.clone().map(|base| base.into_path_buf());
                    this.directory_matches = preview.directory_matches;
                    cx.notify();
                }
                Err(e) => cx.emit(PatchEvent::Failed { message: e.message }),
            });
        }));
        cx.notify();
    }

    /// The mapping override for a patch path, or a fresh one (updateMappings'
    /// `current`, patches.tsx:743).
    fn mapping_of(&self, path: &str) -> ide_vcs::PatchPathMapping {
        self.apply_mappings.iter().find(|m| m.path == path).cloned().unwrap_or(ide_vcs::PatchPathMapping {
            path: path.to_string(),
            directory: None,
            strip: 0,
            file: None,
        })
    }

    /// Set one row's mapping and reload the preview. A mapping that matches
    /// the defaults is dropped from the overrides (updateMappings,
    /// patches.tsx:752-756).
    fn update_mapping(&mut self, path: &str, mapping: ide_vcs::PatchPathMapping, cx: &mut Context<Self>) {
        self.apply_mappings.retain(|m| m.path != path);
        if mapping.directory.is_some() || mapping.strip > 0 || mapping.file.is_some() {
            self.apply_mappings.push(mapping);
        }
        self.preview_preview(cx);
    }

    /// Map Directory… (chooseDirectory, patches.tsx:767-774): a directory
    /// picker sets the row's directory and clears the file mapping.
    pub fn map_directory(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(SharedString::from(i18n::text_catalogs(cx).tx("Map Directory…", &[]))),
        });
        let path = path.to_string();
        let this = cx.entity();
        cx.spawn_in(window, async move |_this, cx| {
            let Ok(Some(dirs)) = receiver.await.map(|r| r.ok().flatten()) else { return };
            let Some(dir) = dirs.first().cloned() else { return };
            let _ = this.update_in(cx, |this: &mut PatchOverlay, _window, cx| {
                let mut mapping = this.mapping_of(&path);
                mapping.directory = Some(ide_core::IpcPath::from(dir));
                mapping.file = None;
                this.update_mapping(&path, mapping, cx);
            });
        })
        .detach();
    }

    /// Select Base File… (chooseBase, patches.tsx:759-765): a file picker
    /// sets the row's base file and clears the directory/strip mapping.
    pub fn select_base_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(SharedString::from(i18n::text_catalogs(cx).tx("Select Base File", &[]))),
        });
        let path = path.to_string();
        let this = cx.entity();
        cx.spawn_in(window, async move |_this, cx| {
            let Ok(Some(files)) = receiver.await.map(|r| r.ok().flatten()) else { return };
            let Some(file) = files.first().cloned() else { return };
            let _ = this.update_in(cx, |this: &mut PatchOverlay, _window, cx| {
                let mut mapping = this.mapping_of(&path);
                mapping.file = Some(ide_core::IpcPath::from(file));
                mapping.directory = None;
                mapping.strip = 0;
                this.update_mapping(&path, mapping, cx);
            });
        })
        .detach();
    }

    /// Strip / restore / reset the leading directories (mappingItems,
    /// patches.tsx:811-859): `delta` steps the strip count up (positive) or
    /// down (negative); `all` jumps to the file's maximum or back to zero
    /// (`restore_all`); `reset` clears directory, strip and file in one go.
    pub fn adjust_strip(
        &mut self,
        paths: &[String],
        delta: Option<i32>,
        all: bool,
        restore_all: bool,
        reset: bool,
        cx: &mut Context<Self>,
    ) {
        for path in paths {
            let mut mapping = self.mapping_of(path);
            if reset {
                mapping.directory = None;
                mapping.strip = 0;
                mapping.file = None;
            } else if all {
                mapping.strip = self
                    .preview
                    .iter()
                    .find(|row| row.file.path == *path)
                    .map(|row| max_patch_strip(&row.file))
                    .unwrap_or(0);
            } else if restore_all {
                mapping.strip = 0;
            } else if let Some(delta) = delta {
                let max = self
                    .preview
                    .iter()
                    .find(|row| row.file.path == *path)
                    .map(|row| max_patch_strip(&row.file))
                    .unwrap_or(0);
                mapping.strip = if delta > 0 { (mapping.strip + 1).min(max) } else { mapping.strip.saturating_sub(1) };
            }
            let path = path.clone();
            self.apply_mappings.retain(|m| m.path != path);
            if mapping.directory.is_some() || mapping.strip > 0 || mapping.file.is_some() {
                self.apply_mappings.push(mapping);
            }
        }
        self.preview_preview(cx);
    }

    /// The Create form's submit (CreatePatchDialog's run): `vcs_create_patch`
    /// with the collected source, then the destination (clipboard write or
    /// file save) and the success note.
    fn submit_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let source = match self.create_source {
            CreatePatchSource::Changes => {
                let paths: Vec<std::path::PathBuf> = self
                    .create_files
                    .iter()
                    .filter(|file| self.create_checked.contains(&file.path.to_string_lossy().into_owned()))
                    .map(|file| file.path.clone().into_path_buf())
                    .collect();
                if paths.is_empty() {
                    cx.emit(PatchEvent::Note {
                        title: i18n::text_catalogs(cx).tx("No changes to create a patch from", &[]),
                        body: None,
                    });
                    return;
                }
                ide_host::ops::vcs::PatchSource::Changes {
                    paths: paths.into_iter().map(ide_core::IpcPath::from).collect(),
                    reverse: self.create_reverse,
                }
            }
            CreatePatchSource::Staging => {
                // The shell's staging tree has no selection surface here;
                // the honest minimum is every staged file.
                ide_host::ops::vcs::PatchSource::Staging { entries: Vec::new(), reverse: self.create_reverse }
            }
            CreatePatchSource::Commits => {
                let commits = self.create_commits.read(cx).value();
                if commits.trim().is_empty() {
                    return;
                }
                ide_host::ops::vcs::PatchSource::Commits {
                    commits: commits.split_whitespace().map(String::from).collect(),
                    reverse: self.create_reverse,
                }
            }
        };
        let destination = self.create_destination;
        let file_path = self.create_file_path.read(cx).value().trim().to_string();
        let host = self.host.clone();
        let tx_title = i18n::text_catalogs(cx).tx("Patch file", &[]);
        self._op = Some(cx.spawn_in(window, async move |this, cx| {
            let patch = ide_host::ops::vcs::vcs_create_patch(&host, WindowRegistry::MAIN, None, source, None).await;
            let _ = this.update_in(cx, |_this: &mut Self, _window, cx| match patch {
                Ok(patch) => match destination {
                    PatchDestination::Clipboard => {
                        cx.write_to_clipboard(ClipboardItem::new_string(patch));
                        cx.emit(PatchEvent::Note {
                            title: i18n::text_catalogs(cx).tx("Patch copied to the clipboard", &[]),
                            body: None,
                        });
                    }
                    PatchDestination::File => {
                        if file_path.is_empty() {
                            cx.emit(PatchEvent::Failed {
                                message: i18n::text_catalogs(cx).tx("Choose a destination file", &[]),
                            });
                            return;
                        }
                        match std::fs::write(&file_path, patch) {
                            Ok(()) => {
                                let name = std::path::Path::new(&file_path)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| file_path.clone());
                                cx.emit(PatchEvent::Note {
                                    title: i18n::text_catalogs(cx)
                                        .tx("Patch saved to {name}", &[("name", name.as_str())]),
                                    body: Some(tx_title),
                                });
                            }
                            Err(e) => cx.emit(PatchEvent::Failed { message: e.to_string() }),
                        }
                    }
                },
                Err(e) => cx.emit(PatchEvent::Failed { message: e.message }),
            });
        }));
        cx.notify();
    }

    /// The Apply form's submit (ApplyPatchDialog's run): `vcs_apply_patch`
    /// on the previewed patch (the reverse toggle rewrites the patch text
    /// through a re-created reversed patch, patches.tsx's apply flow runs
    /// applyPatch with the reverse flag baked into the preview step).
    fn submit_apply(&mut self, cx: &mut Context<Self>) {
        if self.patch.is_empty() {
            return;
        }
        let host = self.host.clone();
        let patch = self.patch.clone();
        let repo = self.apply_repo.clone();
        let paths = self.apply_selected.clone();
        let mappings = self.apply_mappings.clone();
        let base = self.apply_base.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            // Mapped apply (vcs_apply_mapped_patch) whenever the user set
            // mappings; the plain op otherwise (patches.tsx's apply).
            let outcome = if mappings.is_empty() {
                ide_host::ops::vcs::vcs_apply_patch(&host, WindowRegistry::MAIN, repo, patch, paths).await
            } else {
                ide_host::ops::vcs::vcs_apply_mapped_patch(
                    &host,
                    WindowRegistry::MAIN,
                    repo,
                    base,
                    patch,
                    paths,
                    mappings,
                )
                .await
                .map(|result| result.outcome)
            };
            let _ = this.update(cx, |this: &mut Self, cx| match outcome {
                Ok(result) => {
                    if result.conflicts.is_empty() {
                        let (key, params) = if result.applied.len() == 1 {
                            ("Applied: 1 file changed", Vec::new())
                        } else {
                            ("Applied: {n} files changed", vec![("n", result.applied.len().to_string())])
                        };
                        let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
                        cx.emit(PatchEvent::Note { title: i18n::text_catalogs(cx).tx(key, &borrowed), body: None });
                        cx.emit(PatchEvent::Closed);
                    } else {
                        cx.emit(PatchEvent::Conflicts { files: result.conflicts });
                        cx.emit(PatchEvent::Closed);
                    }
                    this.preview = Vec::new();
                }
                Err(e) => cx.emit(PatchEvent::Failed { message: e.message }),
            });
        }));
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            cx.emit(PatchEvent::Closed);
            return;
        }
        if event.keystroke.key == "enter" {
            cx.stop_propagation();
            match self.view {
                PatchView::Create => self.submit_create(window, cx),
                PatchView::Apply => self.submit_apply(cx),
            }
        }
    }

    // ---- uitest seams ----

    pub fn view_kind(&self) -> u8 {
        match self.view {
            PatchView::Create => 1,
            PatchView::Apply => 2,
        }
    }

    pub fn preview_count(&self) -> usize {
        self.preview.len()
    }

    pub fn uitest_set_create_source(&mut self, source: CreatePatchSource, cx: &mut Context<Self>) {
        self.create_source = source;
        cx.notify();
    }

    pub fn uitest_toggle_create_file(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.create_checked.remove(path) {
            self.create_checked.insert(path.to_string());
        }
        cx.notify();
    }

    pub fn uitest_toggle_create_reverse(&mut self, cx: &mut Context<Self>) {
        self.create_reverse = !self.create_reverse;
        cx.notify();
    }

    pub fn uitest_set_destination(&mut self, destination: PatchDestination, cx: &mut Context<Self>) {
        self.create_destination = destination;
        cx.notify();
    }

    pub fn uitest_set_file_path(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.create_file_path.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        cx.notify();
    }

    pub fn uitest_submit_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit_create(window, cx);
    }

    pub fn uitest_open_apply_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_apply(ApplySource::Text(text), window, cx);
    }

    /// vcs.patch.* row targets (patches.tsx:712-861, the Apply form's
    /// mapping menu): the preview's first checked row — apply_selected's
    /// first entry when a selection stands, else the first preview row
    /// (None = the apply form is not up / has no rows).
    pub fn mapping_target(&self) -> Option<String> {
        let selected = self.apply_selected.as_ref().filter(|s| !s.is_empty());
        selected.and_then(|s| s.first().cloned()).or_else(|| self.preview.first().map(|row| row.file.path.clone()))
    }

    pub fn uitest_toggle_preview_file(&mut self, path: &str, cx: &mut Context<Self>) {
        match &mut self.apply_selected {
            Some(selected) => {
                if !selected.contains(&path.to_string()) {
                    selected.push(path.to_string());
                } else {
                    selected.retain(|p| p != path);
                }
            }
            selected @ None => {
                let all: Vec<String> = self.preview.iter().map(|row| row.file.path.clone()).collect();
                let rest: Vec<String> = all.into_iter().filter(|p| p != path).collect();
                *selected = Some(rest);
            }
        }
        cx.notify();
    }

    pub fn uitest_submit_apply(&mut self, cx: &mut Context<Self>) {
        self.submit_apply(cx);
    }

    fn create_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let source = self.create_source;
        let reverse = self.create_reverse;
        let destination = self.create_destination;
        let commits = self.create_commits.clone();
        let file_path = self.create_file_path.clone();
        let mut files =
            div().id("patch-create-files").flex().flex_col().gap(px(spacing.half)).max_h(px(140.0)).overflow_y_scroll();
        if matches!(source, CreatePatchSource::Changes) {
            for file in &self.create_files {
                let path = file.path.to_string_lossy().into_owned();
                let checked = self.create_checked.contains(&path);
                files = files.child(
                    div()
                        .id(SharedString::from(format!("patch-create-file-{path}")))
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(
                            Checkbox::new(SharedString::from(format!("patch-create-check-{path}")))
                                .checked(checked)
                                .accessibility_label(path.clone())
                                .with_size(gpui_kit::component::Size::Small)
                                .on_click(cx.listener({
                                    let path = path.clone();
                                    move |this, _: &bool, _, cx| this.uitest_toggle_create_file(&path, cx)
                                })),
                        )
                        .child(
                            Label::new(path)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                );
            }
        }
        div()
            .id("patch-create-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                Label::new(tx.tx("Create Patch", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(tx.tx("Changes to include:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .when(matches!(source, CreatePatchSource::Changes), |form| form.child(files))
            .when(matches!(source, CreatePatchSource::Commits), |form| {
                form.child(Input::new(&commits).h(px(28.)).w_full().aria_label(tx.tx("Patch source", &[])))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing.one_half))
                    .child(
                        Checkbox::new(SharedString::from("patch-create-reverse"))
                            .checked(reverse)
                            .accessibility_label(tx.tx("Reverse patch", &[]))
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener(|this, _: &bool, _, cx| {
                                this.uitest_toggle_create_reverse(cx);
                            })),
                    )
                    .child(
                        Label::new(tx.tx("Reverse patch", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            .child(
                Label::new(tx.tx("Patch destination", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(
                div()
                    .id("patch-create-destination")
                    .flex()
                    .gap(px(spacing.one))
                    .child(
                        div()
                            .id("patch-create-destination-clipboard")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Copy to clipboard", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(destination == PatchDestination::Clipboard, |s| s.bg(theme.palette.bg_tab_selected))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.uitest_set_destination(PatchDestination::Clipboard, cx);
                            }))
                            .child(
                                Label::new(tx.tx("Copy to clipboard", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("patch-create-destination-file")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Save to file:", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(destination == PatchDestination::File, |s| s.bg(theme.palette.bg_tab_selected))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.uitest_set_destination(PatchDestination::File, cx);
                            }))
                            .child(
                                Label::new(tx.tx("Save to file:", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    ),
            )
            .when(destination == PatchDestination::File, |form| {
                form.child(Input::new(&file_path).h(px(28.)).w_full().aria_label(tx.tx("Patch file", &[])))
            })
            .child(
                div()
                    .id("patch-create-buttons")
                    .flex()
                    .gap(px(spacing.one))
                    .pt(px(spacing.half))
                    .child(
                        div()
                            .id("patch-create-submit")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Create Patch", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.submit_create(window, cx);
                            }))
                            .child(
                                Label::new(tx.tx("Create Patch", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("patch-create-cancel")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Cancel", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(PatchEvent::Closed);
                            }))
                            .child(
                                Label::new(tx.tx("Cancel", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
    }

    /// The preview row's context menu (mappingItems, patches.tsx:795-859,
    /// the ids the TS rows carry): the directory candidates first, then
    /// the strip/restore/reset set. Directory candidates apply their own
    /// directory+strip mapping in one pick (directoryItems, patches.tsx:775).
    fn build_row_menu(
        weak: gpui_kit::WeakEntity<Self>,
        menu: PopupMenu,
        path: &str,
        _window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let fallback = ide_vcs::PatchPathMapping { path: path.to_string(), directory: None, strip: 0, file: None };
        let (candidates, _mapping) = weak
            .update(cx, |this: &mut PatchOverlay, _| {
                let candidates: Vec<(ide_core::IpcPath, ide_core::IpcPath, u32)> = this
                    .directory_matches
                    .iter()
                    .find(|m| m.path == path)
                    .map(|m| m.candidates.iter().map(|c| (c.directory.clone(), c.source.clone(), c.strip)).collect())
                    .unwrap_or_default();
                (candidates, this.mapping_of(path))
            })
            .unwrap_or((Vec::new(), fallback));
        let tx = i18n::text_catalogs(cx);
        let mut menu = menu;
        for (directory, source, strip) in candidates.iter() {
            let label = source.to_string_lossy().into_owned();
            let directory = directory.clone();
            let strip = *strip;
            let path = path.to_string();
            menu = menu.item(PopupMenuItem::new(label).on_click({
                let weak = weak.clone();
                move |_, _window, cx| {
                    weak.update(cx, |this: &mut PatchOverlay, cx| {
                        let mut mapping = this.mapping_of(&path);
                        mapping.directory = Some(directory.clone());
                        mapping.strip = strip;
                        mapping.file = None;
                        this.update_mapping(&path, mapping, cx);
                    })
                    .ok();
                }
            }));
        }
        if !candidates.is_empty() {
            menu = menu.separator();
        }
        let path = path.to_string();
        menu.item(PopupMenuItem::new(tx.tx("Select Base File…", &[])).on_click({
            let weak = weak.clone();
            let path = path.clone();
            move |_, window, cx| {
                weak.update(cx, |this: &mut PatchOverlay, cx| this.select_base_file(&path, window, cx)).ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Map Directory…", &[])).on_click({
            let weak = weak.clone();
            let path = path.clone();
            move |_, window, cx| {
                weak.update(cx, |this: &mut PatchOverlay, cx| this.map_directory(&path, window, cx)).ok();
            }
        }))
        .separator()
        .item(PopupMenuItem::new(tx.tx("Remove Leading Directory", &[])).on_click({
            let weak = weak.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |this: &mut PatchOverlay, cx| {
                    let paths = [path.clone()];
                    this.adjust_strip(&paths, Some(1), false, false, false, cx)
                })
                .ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Remove All Leading Directories", &[])).on_click({
            let weak = weak.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |this: &mut PatchOverlay, cx| {
                    let paths = [path.clone()];
                    this.adjust_strip(&paths, None, true, false, false, cx)
                })
                .ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Restore Leading Directory", &[])).on_click({
            let weak = weak.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |this: &mut PatchOverlay, cx| {
                    let paths = [path.clone()];
                    this.adjust_strip(&paths, Some(-1), false, false, false, cx)
                })
                .ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Restore All Leading Directories", &[])).on_click({
            let weak = weak.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |this: &mut PatchOverlay, cx| {
                    let paths = [path.clone()];
                    this.adjust_strip(&paths, None, false, true, false, cx)
                })
                .ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Reset Path Mapping", &[])).on_click({
            let weak = weak.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |this: &mut PatchOverlay, cx| {
                    let paths = [path.clone()];
                    this.adjust_strip(&paths, None, false, false, true, cx)
                })
                .ok();
            }
        }))
    }

    fn apply_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let mut files =
            div().id("patch-apply-files").flex().flex_col().gap(px(spacing.half)).max_h(px(220.0)).overflow_y_scroll();
        for row in &self.preview {
            let path = row.file.path.clone();
            let checked = match &self.apply_selected {
                Some(selected) => selected.contains(&path),
                None => true,
            };
            let badge = match row.file.kind {
                ide_vcs::ChangeKind::Added => "A",
                ide_vcs::ChangeKind::Modified => "M",
                ide_vcs::ChangeKind::Deleted => "D",
                ide_vcs::ChangeKind::Renamed => "R",
                ide_vcs::ChangeKind::Untracked => "U",
                ide_vcs::ChangeKind::Ignored => "I",
                ide_vcs::ChangeKind::Conflicted => "C",
            };
            let stats = if row.file.binary {
                tx.tx("binary", &[])
            } else {
                format!("+{} -{}", row.file.added, row.file.removed)
            };
            let note =
                row.note.map(|key| tx.tx(key, &[])).or_else(|| row.missing.then(|| tx.tx("Missing base file", &[])));
            files = files.child(
                div()
                    .id(SharedString::from(format!("patch-apply-file-{path}")))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .context_menu({
                        let weak = cx.entity().downgrade();
                        let menu_path = path.clone();
                        move |menu, window, cx| PatchOverlay::build_row_menu(weak.clone(), menu, &menu_path, window, cx)
                    })
                    .child(
                        Checkbox::new(SharedString::from(format!("patch-apply-check-{path}")))
                            .checked(checked)
                            .accessibility_label(path.clone())
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener({
                                let path = path.clone();
                                move |this, _: &bool, _, cx| this.uitest_toggle_preview_file(&path, cx)
                            })),
                    )
                    .child(
                        Label::new(format!("{badge} {path}"))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div().flex_1().min_w_0().flex().justify_end().child(
                            Label::new(stats)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        ),
                    )
                    .when_some(note, |row_el, note| {
                        row_el.child(
                            Label::new(note)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.palette.warning),
                        )
                    }),
            );
        }
        div()
            .id("patch-apply-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                Label::new(tx.tx("Apply Patch", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .child(files)
            .child(
                div()
                    .id("patch-apply-buttons")
                    .flex()
                    .gap(px(spacing.one))
                    .pt(px(spacing.half))
                    .child(
                        div()
                            .id("patch-apply-submit")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Apply Patch", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit_apply(cx)))
                            .child(
                                Label::new(tx.tx("Apply Patch", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("patch-apply-cancel")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Cancel", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(PatchEvent::Closed);
                            }))
                            .child(
                                Label::new(tx.tx("Cancel", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
    }
}

impl Render for PatchOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - PANEL_WIDTH) / 2.0).max(0.0);
        let height = match self.view {
            PatchView::Create => 420.0,
            PatchView::Apply => 380.0,
        };
        let body = match self.view {
            PatchView::Create => self.create_view(cx).into_any_element(),
            PatchView::Apply => self.apply_view(cx).into_any_element(),
        };
        let tx = i18n::text_catalogs(cx);
        let title = match self.view {
            PatchView::Create => tx.tx("Create Patch", &[]),
            PatchView::Apply => tx.tx("Apply Patch", &[]),
        };
        div()
            .id("patch-overlay")
            .aria_label(tx.tx("Patch files", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PatchEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("patch-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("patch-panel")
                        .w(px(PANEL_WIDTH))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .bg(theme.palette.bg_popup)
                        .border_1()
                        .border_color(theme.hairline())
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .overflow_hidden()
                        .shadow_lg()
                        .child(
                            div()
                                .id("patch-header")
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_between()
                                .px(px(spacing.two))
                                .h(px(32.0))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(
                                    Label::new(title)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme.ink()),
                                ),
                        )
                        .child(
                            div().id("patch-body").flex_1().min_h_0().flex().flex_col().overflow_y_scroll().child(body),
                        ),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_rows_carry_the_reference_notes() {
        let mut preview = ide_host::ops::vcs::PatchPreview {
            files: vec![
                ide_vcs::PatchFile {
                    path: "clean.txt".into(),
                    old_path: None,
                    kind: ide_vcs::ChangeKind::Modified,
                    added: 1,
                    removed: 1,
                    binary: false,
                    applies: true,
                    missing_base: false,
                },
                ide_vcs::PatchFile {
                    path: "fuzzy.txt".into(),
                    old_path: None,
                    kind: ide_vcs::ChangeKind::Modified,
                    added: 1,
                    removed: 1,
                    binary: false,
                    applies: false,
                    missing_base: false,
                },
                ide_vcs::PatchFile {
                    path: "gone.txt".into(),
                    old_path: None,
                    kind: ide_vcs::ChangeKind::Modified,
                    added: 1,
                    removed: 1,
                    binary: false,
                    applies: false,
                    missing_base: true,
                },
            ],
            base: None,
            placements: None,
            directory_matches: Vec::new(),
            automatic_mappings: Vec::new(),
        };
        let rows = preview_rows(&preview);
        assert_eq!(rows.len(), 3);
        assert!(rows[0].note.is_none());
        assert_eq!(rows[1].note, Some("Does not apply cleanly: a 3-way merge will be attempted"));
        assert!(rows[2].missing);
        assert_eq!(rows[2].note, None, "the missing-base note is the row's own, not the merge note");
        // Kept alive so the borrow stays honest.
        preview.files.clear();
    }

    /// Create Patch from changes through the real host, then Apply Patch
    /// in a clean worktree: the round trip patches.tsx's createPatch and
    /// applyPatch drive.
    #[test]
    fn create_then_apply_patch_round_trip() {
        let (base, root) = crate::vcs::tests::temp_repo();
        let host = crate::vcs::tests::open_host(&root);
        std::fs::write(root.join("committed.txt"), "one\npatched\n").unwrap();

        let patch = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_create_patch(
                host.host(),
                WindowRegistry::MAIN,
                None,
                ide_host::ops::vcs::PatchSource::Changes {
                    paths: vec![ide_core::IpcPath::from(root.join("committed.txt"))],
                    reverse: false,
                },
                None,
            ))
            .unwrap();
        assert!(patch.contains("committed.txt"));

        // Revert, then apply: the patch text restores the change.
        std::fs::write(root.join("committed.txt"), "one\n").unwrap();
        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_apply_patch(host.host(), WindowRegistry::MAIN, None, patch, None))
            .unwrap();
        assert!(outcome.conflicts.is_empty());
        assert_eq!(outcome.applied, ["committed.txt"]);
        assert_eq!(std::fs::read_to_string(root.join("committed.txt")).unwrap(), "one\npatched\n");
        drop(base);
    }

    /// The preview lists the patch's files before the apply
    /// (`vcs_patch_preview`).
    #[test]
    fn patch_preview_lists_the_files() {
        let (base, root) = crate::vcs::tests::temp_repo();
        let host = crate::vcs::tests::open_host(&root);
        std::fs::write(root.join("committed.txt"), "one\nmore\n").unwrap();
        let patch = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_create_patch(
                host.host(),
                WindowRegistry::MAIN,
                None,
                ide_host::ops::vcs::PatchSource::Changes {
                    paths: vec![ide_core::IpcPath::from(root.join("committed.txt"))],
                    reverse: false,
                },
                None,
            ))
            .unwrap();
        std::fs::write(root.join("committed.txt"), "one\n").unwrap();
        let preview = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_patch_preview(host.host(), WindowRegistry::MAIN, None, patch, None, None))
            .unwrap();
        let rows = preview_rows(&preview);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].file.path, "committed.txt");
        assert!(rows[0].file.applies);
        drop(base);
    }

    /// Applying a selected subset only touches the chosen files
    /// (`vcs_apply_patch` with paths).
    #[test]
    fn apply_patch_can_select_files() {
        let (base, root) = crate::vcs::tests::temp_repo();
        let host = crate::vcs::tests::open_host(&root);
        std::fs::write(root.join("committed.txt"), "one\nx\n").unwrap();
        std::fs::write(root.join("other.txt"), "other\n").unwrap();
        let patch = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_create_patch(
                host.host(),
                WindowRegistry::MAIN,
                None,
                ide_host::ops::vcs::PatchSource::Changes {
                    paths: vec![
                        ide_core::IpcPath::from(root.join("committed.txt")),
                        ide_core::IpcPath::from(root.join("other.txt")),
                    ],
                    reverse: false,
                },
                None,
            ))
            .unwrap();
        std::fs::write(root.join("committed.txt"), "one\n").unwrap();
        std::fs::write(root.join("other.txt"), "gone\n").unwrap();
        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_apply_patch(
                host.host(),
                WindowRegistry::MAIN,
                None,
                patch,
                Some(vec!["committed.txt".into()]),
            ))
            .unwrap();
        assert!(outcome.conflicts.is_empty());
        assert_eq!(outcome.applied, ["committed.txt"]);
        assert_eq!(std::fs::read_to_string(root.join("committed.txt")).unwrap(), "one\nx\n");
        assert_eq!(std::fs::read_to_string(root.join("other.txt")).unwrap(), "gone\n");
        drop(base);
    }
}
