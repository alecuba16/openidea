//! Shelf (IDEA's shelve/unshelve, b.md #28): the StashesOverlay-shaped
//! surface over `vcs_shelves` / `vcs_shelve` / `vcs_unshelve` — the row
//! list, the Shelve dialog (name + revert disclosure), the Unshelve
//! dialog (files, remove checkbox; the changelist target stays the
//! active list, the shell has no changelist picker), delete/rename with
//! the danger confirm and the plain prompt, patch ops (copy, create,
//! import) and the shelved diff into the shell's diff view.

use crate::theme::IslandsTheme;
use gpui_kit::component::Sizable;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{ClipboardItem, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

use super::ROW_HEIGHT;

/// The overlay's geometry, the Stashes overlay's (same centred surface).
pub const PANEL_WIDTH: f32 = 460.0;
pub const PANEL_MAX_HEIGHT: f32 = 460.0;
const MIN_LIST_ROWS: f32 = 4.0;

/// What the overlay shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfView {
    List,
    /// The Shelve Changes dialog.
    Create,
    /// The Unshelve Changes dialog.
    Unshelve,
    /// The rename prompt (Rename Shelved Changes).
    Rename,
}

/// The typed danger confirm (deleteShelf's confirmDialog).
#[derive(Clone, Debug)]
pub struct ShelfQuestion {
    /// "Delete “{name}” from the shelf? This cannot be undone."
    pub question: String,
    /// The entry (and path when a single file's shelf row asked).
    pub id: String,
    pub path: Option<String>,
}

/// One shelf row (ShelfPanel's tree, flat shape: the entry; its files
/// ride the Unshelve dialog's checklist).
#[derive(Clone, Debug)]
pub struct ShelfRow {
    pub entry: ide_vcs::ShelvedChangeList,
}

impl ShelfRow {
    pub fn key(&self) -> String {
        format!("{}:{}:{}", self.entry.id, self.entry.name, self.entry.time_ms as u64)
    }
}

/// The rows from a `vcs_shelves` answer, list order.
pub fn shelf_rows(shelves: &[ide_vcs::ShelvedChangeList]) -> Vec<ShelfRow> {
    shelves.iter().map(|entry| ShelfRow { entry: entry.clone() }).collect()
}

/// The shelf's default name (shelfName, shelf.tsx:143): the list's name
/// once the project has several changelists, "Uncommitted changes"
/// otherwise.
pub fn default_shelf_name(active_list: &str, lists: usize) -> String {
    if lists > 1 { active_list.to_string() } else { "Uncommitted changes".to_string() }
}

/// The shelved file pairs a Show Diff / Compare with Local routes to the
/// diff view (shelfDiffs, shelf.tsx:639-657): the entry's diffable files
/// with both sides present; `local` swaps the pair so the shelved side is
/// the left text.
pub fn shelf_diff_pairs(
    files: &[ide_vcs::shelf::ShelfDiffFile],
    path: Option<&str>,
    local: bool,
) -> Vec<(String, String, String)> {
    files
        .iter()
        .filter(|file| path.map(|p| file.path == p).unwrap_or(true))
        .filter_map(|file| Some((file.path.clone(), file.before.clone()?, file.after.clone()?)))
        .map(|(path, before, after)| if local { (path, after, before) } else { (path, before, after) })
        .collect()
}

/// The delete confirm's parts (deleteShelf, shelf.tsx:560-566): params run
/// through the catalog at the call site.
pub fn delete_question_parts(name: &str) -> (&'static str, Vec<(&'static str, String)>) {
    ("Delete “{name}” from the shelf? This cannot be undone.", vec![("name", name.to_string())])
}

/// The shelve success note's parts (shelveFiles, shelf.tsx:184-190): one
/// key per plural variant.
pub fn shelved_parts(files: usize) -> (&'static str, Vec<(&'static str, String)>) {
    if files == 1 { ("Shelved 1 file", Vec::new()) } else { ("Shelved {n} files", vec![("n", files.to_string())]) }
}

/// The unshelve success note's parts (reportApply, shelf.tsx:449-450).
pub fn unshelved_parts(files: usize) -> (&'static str, Vec<(&'static str, String)>) {
    if files == 1 {
        ("Unshelved: 1 file changed", Vec::new())
    } else {
        ("Unshelved: {n} files changed", vec![("n", files.to_string())])
    }
}

/// The unshelve conflict note's parts (reportApply's conflicts arm,
/// shelf.tsx:436-446); the Resolve routing is the shell's merge lane.
pub fn unshelved_conflict_parts(conflicts: usize) -> (&'static str, Vec<(&'static str, String)>) {
    if conflicts == 1 {
        ("Unshelved: 1 file with conflicts", Vec::new())
    } else {
        ("Unshelved: {n} files with conflicts", vec![("n", conflicts.to_string())])
    }
}

/// What the overlay tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfEvent {
    /// The list changed (shelve/unshelve/delete/import finished).
    Changed,
    /// A plain info notification.
    Note {
        title: String,
    },
    /// An operation failed on the host.
    Failed {
        message: String,
    },
    /// Show a shelved diff in the diff view: every pair of the shelf, in
    /// shelf-file order (TS chains the whole shelf, shelf.tsx:659; the
    /// shell's diff view opens the first pair — declared deviation).
    /// `new_tab` (vcs.shelf.showDiffNewTab, historyActions.tsx:829) mounts
    /// a fresh diff view instead of loading into the live one.
    ShowDiff {
        title: String,
        pairs: Vec<(String, String, String)>,
        new_tab: bool,
    },
    /// Create Patch from Shelved Changes: the shell's patch surface owns
    /// the dialog, the patch text arrives from the host here.
    CreatePatch {
        name: String,
        patch: String,
    },
    Closed,
}

impl EventEmitter<ShelfEvent> for ShelfOverlay {}

/// The Shelf overlay: rows + dialogs, one surface the shell mounts.
pub struct ShelfOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    rows: Vec<ShelfRow>,
    selected: usize,
    view: ShelfView,
    question: Option<ShelfQuestion>,
    /// The Shelve dialog's name field.
    name_input: gpui_kit::gpui::Entity<InputState>,
    /// The Shelve dialog's checked files (the ChangeChecklist's set).
    create_checked: std::collections::HashSet<String>,
    /// The files the Shelve dialog lists.
    create_files: Vec<ide_vcs::FileStatus>,
    /// The Unshelve dialog's fields.
    unshelve_entry: Option<ide_vcs::ShelvedChangeList>,
    unshelve_files: Vec<String>,
    unshelve_checked: std::collections::HashSet<String>,
    unshelve_remove: bool,
    /// The rename prompt's value.
    rename_input: gpui_kit::gpui::Entity<InputState>,
    _op: Option<gpui_kit::Task<()>>,
    _load: Option<gpui_kit::Task<()>>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
}

impl ShelfOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let name_input = cx.new(|cx| InputState::new(window, cx));
        let rename_input = cx.new(|cx| InputState::new(window, cx));
        let focus_handle = cx.focus_handle();
        let mut this = Self {
            theme,
            host,
            rows: Vec::new(),
            selected: 0,
            view: ShelfView::List,
            question: None,
            name_input,
            create_checked: Default::default(),
            create_files: Vec::new(),
            unshelve_entry: None,
            unshelve_files: Vec::new(),
            unshelve_checked: Default::default(),
            unshelve_remove: false,
            rename_input,
            _op: None,
            _load: None,
            focus_handle,
            scroll_handle: ScrollHandle::new(),
        };
        this.refresh(cx);
        this
    }

    /// Reloads the rows (`vcs_shelves`, loadShelves).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let shelves = ide_host::ops::vcs::vcs_shelves(&host, WindowRegistry::MAIN).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.rows = shelf_rows(&shelves.unwrap_or_default());
                if this.selected >= this.rows.len() {
                    this.selected = this.rows.len().saturating_sub(1);
                }
                cx.notify();
            });
        }));
    }

    /// Opens the Shelve Changes dialog (shelveChanges, shelf.tsx:149) with
    /// the files to offer and the initial name.
    pub fn open_create(
        &mut self,
        files: Vec<ide_vcs::FileStatus>,
        initial_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.view = ShelfView::Create;
        self.create_files = files;
        self.create_checked = self.create_files.iter().map(|file| file.path.to_string_lossy().into_owned()).collect();
        self.name_input.update(cx, |state, cx| state.set_value(initial_name, window, cx));
        cx.notify();
    }

    /// Opens the Unshelve dialog on the selected entry (unshelve).
    pub fn open_unshelve(&mut self, entry: ide_vcs::ShelvedChangeList, window: &mut Window, cx: &mut Context<Self>) {
        self.view = ShelfView::Unshelve;
        self.unshelve_files = entry.files.iter().map(|file| file.path.clone()).collect();
        self.unshelve_checked = self.unshelve_files.iter().cloned().collect();
        self.unshelve_remove = false;
        self.unshelve_entry = Some(entry);
        let _ = window;
        cx.notify();
    }

    /// The Shelve dialog's submit (ShelveDialog's run): `vcs_shelve` with
    /// the checked paths, then reload and the success note.
    pub fn submit_create(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().trim().to_string();
        let chosen: Vec<std::path::PathBuf> = self
            .create_files
            .iter()
            .filter(|file| self.create_checked.contains(&file.path.to_string_lossy().into_owned()))
            .map(|file| file.path.clone().into_path_buf())
            .collect();
        if name.is_empty() || chosen.is_empty() {
            return;
        }
        self.view = ShelfView::List;
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let shelved = ide_host::ops::vcs::vcs_shelve(&host, WindowRegistry::MAIN, name, chosen).await;
            let _ = this.update(cx, |this: &mut Self, cx| match shelved {
                Ok(entry) => {
                    this.refresh(cx);
                    let (key, params) = shelved_parts(entry.files.len());
                    let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
                    cx.emit(ShelfEvent::Note { title: i18n::text_catalogs(cx).tx(key, &borrowed) });
                    cx.emit(ShelfEvent::Changed);
                }
                Err(e) => cx.emit(ShelfEvent::Failed { message: e.message }),
            });
        }));
        cx.notify();
    }

    /// Shelve Silently (shelveSilently, shelf.tsx:158-178): no dialog, one
    /// shelf per changelist the paths belong to, named after the list
    /// (shelfName: the list's name once the project has several lists,
    /// "Uncommitted changes" otherwise). A note per shelf. TS saves all
    /// editors first; the shell has no save-all surface, so the caller is
    /// responsible for saved state — declared deviation.
    pub fn shelve_silently(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let statuses = ide_host::ops::vcs::vcs_status(&host, WindowRegistry::MAIN).await;
            let lists = ide_host::ops::vcs::vcs_changelists_load(&host, WindowRegistry::MAIN).await;
            let Ok(state) = lists else {
                let _ = this.update(cx, |_this: &mut ShelfOverlay, cx| {
                    cx.emit(ShelfEvent::Failed { message: i18n::text_catalogs(cx).tx("No changes to shelve", &[]) });
                });
                return;
            };
            let statuses = statuses.unwrap_or_default();
            let rows: Vec<crate::vcs::FileRow> = statuses
                .iter()
                .map(|fs| crate::vcs::FileRow {
                    path: fs.path.clone().into_path_buf(),
                    rel_path: fs.rel_path.clone(),
                    staged: fs.staged.map(crate::vcs::ChangeKind::from),
                    unstaged: fs.unstaged.map(crate::vcs::ChangeKind::from),
                    renamed_from: fs.renamed_from.clone(),
                })
                .collect();
            // The chosen paths; empty selection means the active list's
            // changed files (defaultChangeFiles, shelf.tsx:124-138).
            let changes: Vec<&crate::vcs::FileRow> =
                rows.iter().filter(|row| row.group() == Some(crate::vcs::Group::Changes)).collect();
            let chosen: Vec<std::path::PathBuf> = if paths.is_empty() {
                changes
                    .iter()
                    .filter(|row| super::changelists::list_of(&state, &row.rel_path) == state.active)
                    .map(|row| row.path.clone())
                    .collect()
            } else {
                paths
            };
            if chosen.is_empty() {
                let _ = this.update(cx, |_this: &mut ShelfOverlay, cx| {
                    cx.emit(ShelfEvent::Note { title: i18n::text_catalogs(cx).tx("No changes to shelve", &[]) });
                });
                return;
            }
            // Group by changelist (listOf): one shelf per list, shelf-file order.
            let mut by_list: std::collections::BTreeMap<String, Vec<std::path::PathBuf>> = Default::default();
            for path in chosen {
                let rel =
                    changes.iter().find(|row| row.path == path).map(|row| row.rel_path.clone()).unwrap_or_default();
                let list = super::changelists::list_of(&state, &rel);
                by_list.entry(list).or_default().push(path);
            }
            for (list, files) in by_list {
                let name = default_shelf_name(
                    state.lists.iter().find(|l| l.id == list).map(|l| l.name.as_str()).unwrap_or(""),
                    state.lists.len(),
                );
                let shelved = ide_host::ops::vcs::vcs_shelve(&host, WindowRegistry::MAIN, name, files.clone()).await;
                let Ok(entry) = shelved else { continue };
                let _ = this.update(cx, |this: &mut ShelfOverlay, cx| {
                    this.refresh(cx);
                    let (key, params) = shelved_parts(entry.files.len());
                    let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
                    cx.emit(ShelfEvent::Note { title: i18n::text_catalogs(cx).tx(key, &borrowed) });
                    cx.emit(ShelfEvent::Changed);
                });
            }
        }));
        cx.notify();
    }

    /// The Unshelve dialog's submit (applyShelf): one `vcs_unshelve` when
    /// every file is chosen, else file by file.
    fn submit_unshelve(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.unshelve_entry.clone() else { return };
        let chosen: Vec<String> =
            self.unshelve_files.iter().filter(|path| self.unshelve_checked.contains(*path)).cloned().collect();
        if chosen.is_empty() {
            return;
        }
        let remove = self.unshelve_remove;
        self.view = ShelfView::List;
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let all = chosen.len() == entry.files.len();
            let outcome = if all {
                ide_host::ops::vcs::vcs_unshelve(&host, WindowRegistry::MAIN, entry.id.clone(), remove, None).await
            } else {
                let mut applied = Vec::new();
                let mut conflicts = Vec::new();
                for path in &chosen {
                    // Results accumulate in path order; each unshelve mutates
                    // the same shelf and worktree (shelf.tsx:458-468).
                    let one = ide_host::ops::vcs::vcs_unshelve(
                        &host,
                        WindowRegistry::MAIN,
                        entry.id.clone(),
                        remove,
                        Some(path.clone()),
                    )
                    .await;
                    match one {
                        Ok(result) => {
                            applied.extend(result.applied);
                            conflicts.extend(result.conflicts);
                        }
                        Err(e) => {
                            let _ = this.update(cx, |this: &mut Self, cx| {
                                this.refresh(cx);
                                cx.emit(ShelfEvent::Failed { message: e.message });
                            });
                            return;
                        }
                    }
                }
                Ok(ide_vcs::ApplyOutcome { applied, conflicts })
            };
            let _ = this.update(cx, |this: &mut Self, cx| match outcome {
                Ok(result) => {
                    this.refresh(cx);
                    if result.conflicts.is_empty() {
                        let (key, params) = unshelved_parts(result.applied.len());
                        let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
                        cx.emit(ShelfEvent::Note { title: i18n::text_catalogs(cx).tx(key, &borrowed) });
                    } else {
                        let (key, params) = unshelved_conflict_parts(result.conflicts.len());
                        let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
                        cx.emit(ShelfEvent::Note { title: i18n::text_catalogs(cx).tx(key, &borrowed) });
                    }
                    cx.emit(ShelfEvent::Changed);
                }
                Err(e) => cx.emit(ShelfEvent::Failed { message: e.message }),
            });
        }));
        cx.notify();
    }

    /// Unshelve Silently (unshelveSilently, shelf.tsx:488): no dialog, the
    /// entry's files (or one path), the remove flag.
    pub fn unshelve_silently(
        &mut self,
        entry: ide_vcs::ShelvedChangeList,
        path: Option<String>,
        remove: bool,
        cx: &mut Context<Self>,
    ) {
        let paths: Vec<String> = match path.as_deref() {
            Some(path) => vec![path.to_string()],
            None => entry.files.iter().map(|file| file.path.clone()).collect(),
        };
        if paths.is_empty() {
            return;
        }
        let host = self.host.clone();
        let id = entry.id.clone();
        let remove = remove && paths.len() == entry.files.len();
        self._op = Some(cx.spawn(async move |this, cx| {
            let mut applied = Vec::new();
            let mut conflicts = Vec::new();
            for path in &paths {
                let one = ide_host::ops::vcs::vcs_unshelve(
                    &host,
                    WindowRegistry::MAIN,
                    id.clone(),
                    remove,
                    Some(path.clone()),
                )
                .await;
                match one {
                    Ok(result) => {
                        applied.extend(result.applied);
                        conflicts.extend(result.conflicts);
                    }
                    Err(e) => {
                        let _ = this.update(cx, |this: &mut Self, cx| {
                            this.refresh(cx);
                            cx.emit(ShelfEvent::Failed { message: e.message });
                        });
                        return;
                    }
                }
            }
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.refresh(cx);
                if conflicts.is_empty() {
                    let (key, params) = unshelved_parts(applied.len());
                    let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
                    cx.emit(ShelfEvent::Note { title: i18n::text_catalogs(cx).tx(key, &borrowed) });
                } else {
                    let (key, params) = unshelved_conflict_parts(conflicts.len());
                    let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
                    cx.emit(ShelfEvent::Note { title: i18n::text_catalogs(cx).tx(key, &borrowed) });
                }
                cx.emit(ShelfEvent::Changed);
            });
        }));
        cx.notify();
    }

    /// Delete with the danger confirm first (deleteShelf).
    fn ask_delete(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(self.selected) else { return };
        let name = row.entry.name.clone();
        let (key, params) = delete_question_parts(&name);
        let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
        self.question = Some(ShelfQuestion {
            question: i18n::text_catalogs(cx).tx(key, &borrowed),
            id: row.entry.id.clone(),
            path: None,
        });
        cx.notify();
    }

    fn accept_question(&mut self, cx: &mut Context<Self>) {
        let Some(question) = self.question.take() else { return };
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let deleted =
                ide_host::ops::vcs::vcs_shelf_delete(&host, WindowRegistry::MAIN, question.id, question.path).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.refresh(cx);
                match deleted {
                    Ok(()) => cx.emit(ShelfEvent::Changed),
                    Err(e) => cx.emit(ShelfEvent::Failed { message: e.message }),
                }
            });
        }));
        cx.notify();
    }

    fn cancel_question(&mut self, cx: &mut Context<Self>) {
        self.question = None;
        cx.notify();
    }

    /// The rename prompt's submit (renameShelf): `vcs_shelf_rename`, no
    /// host round-trip when the name did not change.
    fn submit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(self.selected) else { return };
        let value = self.rename_input.read(cx).value().trim().to_string();
        self.view = ShelfView::List;
        if value.is_empty() || value == row.entry.name {
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let id = row.entry.id.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let renamed = ide_host::ops::vcs::vcs_shelf_rename(&host, WindowRegistry::MAIN, id, value).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.refresh(cx);
                match renamed {
                    Ok(()) => cx.emit(ShelfEvent::Changed),
                    Err(e) => cx.emit(ShelfEvent::Failed { message: e.message }),
                }
            });
        }));
        cx.notify();
    }

    /// The selected shelf entry (the palette ids act on it; None when the
    /// shelf is empty — they open the list with a note instead).
    pub fn selected_entry(&self) -> Option<ide_vcs::ShelvedChangeList> {
        self.rows.get(self.selected).map(|row| row.entry.clone())
    }

    /// Copy as Patch to Clipboard (copyShelfPatch): `vcs_shelf_patch` into
    /// the system clipboard, the shell's existing clipboard route.
    pub fn copy_patch(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(self.selected) else { return };
        let host = self.host.clone();
        let id = row.entry.id.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let patch = ide_host::ops::vcs::vcs_shelf_patch(&host, WindowRegistry::MAIN, id, None, None).await;
            let _ = this.update(cx, |_this: &mut Self, cx| match patch {
                Ok(patch) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(patch));
                    cx.emit(ShelfEvent::Note {
                        title: i18n::text_catalogs(cx).tx("Patch copied to the clipboard", &[]),
                    });
                }
                Err(e) => cx.emit(ShelfEvent::Failed { message: e.message }),
            });
        }));
        cx.notify();
    }

    /// Create Patch from Shelved Changes (createShelfPatch): hand the patch
    /// text to the shell's patch surface.
    pub fn create_patch(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(self.selected) else { return };
        let host = self.host.clone();
        let id = row.entry.id.clone();
        let name = row.entry.name.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let patch = ide_host::ops::vcs::vcs_shelf_patch(&host, WindowRegistry::MAIN, id, None, None).await;
            let _ = this.update(cx, |_this: &mut Self, cx| match patch {
                Ok(patch) => cx.emit(ShelfEvent::CreatePatch { name, patch }),
                Err(e) => cx.emit(ShelfEvent::Failed { message: e.message }),
            });
        }));
        cx.notify();
    }

    /// Show Shelved Diff / Compare with Local (showShelfDiff,
    /// shelf.tsx:686): the entry's diffable files, the pair texts from
    /// `vcs_shelf_diff`. Compare with local swaps the pair so the shelved
    /// side is the left text (shelfDiffs' local mapping). `new_tab` is the
    /// vcs.shelf.showDiffNewTab variant (newTab: openDiff preview false,
    /// historyActions.tsx:829).
    pub fn show_diff(&mut self, local: bool, new_tab: bool, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(self.selected) else { return };
        let host = self.host.clone();
        let id = row.entry.id.clone();
        let name = row.entry.name.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let files = ide_host::ops::vcs::vcs_shelf_diff(&host, WindowRegistry::MAIN, id).await;
            let _ = this.update(cx, |_this: &mut Self, cx| match files {
                Ok(files) => {
                    let pairs = shelf_diff_pairs(&files, None, local);
                    if !pairs.is_empty() {
                        let title = if local {
                            i18n::text_catalogs(cx).tx("{name} (shelved vs local)", &[("name", name.as_str())])
                        } else {
                            i18n::text_catalogs(cx).tx("{name} (shelved)", &[("name", name.as_str())])
                        };
                        cx.emit(ShelfEvent::ShowDiff { title, pairs, new_tab });
                    }
                }
                Err(e) => cx.emit(ShelfEvent::Failed { message: e.message }),
            });
        }));
        cx.notify();
    }

    /// Import Patches (importShelfPatches): read the picked files and put
    /// each on the shelf (`vcs_shelf_import`). gpui's prompt has no
    /// extension filter, any picked file is read.
    pub fn import_patches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        let host = self.host.clone();
        let spawn = cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            for path in paths {
                let Ok(text) = std::fs::read_to_string(&path) else {
                    let _ = this.update_in(cx, |_this: &mut ShelfOverlay, _window, cx| {
                        cx.emit(ShelfEvent::Failed {
                            message: i18n::text_catalogs(cx).tx("Cannot read the patch", &[]),
                        });
                    });
                    continue;
                };
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "patch".into());
                let imported =
                    ide_host::ops::vcs::vcs_shelf_import(&host, WindowRegistry::MAIN, None, name, text).await;
                let _ = this.update_in(cx, |this: &mut ShelfOverlay, _window, cx| match imported {
                    Ok(()) => {
                        this.refresh(cx);
                        cx.emit(ShelfEvent::Changed);
                    }
                    Err(e) => cx.emit(ShelfEvent::Failed { message: e.message }),
                });
            }
        });
        self._op = Some(spawn);
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            if self.question.is_some() {
                self.cancel_question(cx);
            } else if self.view != ShelfView::List {
                self.view = ShelfView::List;
                cx.notify();
            } else {
                cx.emit(ShelfEvent::Closed);
            }
            return;
        }
        let len = if self.question.is_some() {
            2
        } else if self.view == ShelfView::List {
            self.rows.len()
        } else {
            return;
        };
        match event.keystroke.key.as_ref() {
            "enter" => {
                cx.stop_propagation();
                if self.question.is_some() {
                    self.accept_question(cx);
                } else {
                    match self.view {
                        ShelfView::List => {
                            if let Some(row) = self.rows.get(self.selected).cloned() {
                                self.open_unshelve(row.entry, window, cx);
                            }
                        }
                        ShelfView::Create => self.submit_create(window, cx),
                        ShelfView::Unshelve => self.submit_unshelve(cx),
                        ShelfView::Rename => self.submit_rename(cx),
                    }
                }
            }
            "up" => {
                cx.stop_propagation();
                if len > 0 {
                    self.selected = (self.selected + len - 1) % len;
                    cx.notify();
                }
            }
            "down" => {
                cx.stop_propagation();
                if len > 0 {
                    self.selected = (self.selected + 1) % len;
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    // ---- uitest seams ----

    pub fn visible_rows(&self) -> &[ShelfRow] {
        &self.rows
    }

    pub fn view_kind(&self) -> u8 {
        match self.view {
            ShelfView::List => 1,
            ShelfView::Create => 2,
            ShelfView::Unshelve => 3,
            ShelfView::Rename => 4,
        }
    }

    pub fn question_pending(&self) -> bool {
        self.question.is_some()
    }

    pub fn uitest_select(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.question.is_some() {
            if index == 0 {
                self.accept_question(cx);
            } else {
                self.cancel_question(cx);
            }
            return;
        }
        if index < self.rows.len() {
            self.selected = index;
            cx.notify();
        }
    }

    pub fn uitest_open_create(
        &mut self,
        files: Vec<ide_vcs::FileStatus>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_create(files, name, window, cx);
    }

    pub fn uitest_toggle_create_file(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.create_checked.remove(path) {
            self.create_checked.insert(path.to_string());
        }
        cx.notify();
    }

    pub fn uitest_set_name(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.name_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        cx.notify();
    }

    pub fn uitest_submit_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit_create(window, cx);
    }

    pub fn uitest_open_unshelve(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(index).cloned() {
            self.open_unshelve(row.entry, window, cx);
        }
    }

    pub fn uitest_toggle_unshelve_file(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.unshelve_checked.remove(path) {
            self.unshelve_checked.insert(path.to_string());
        }
        cx.notify();
    }

    pub fn uitest_toggle_remove(&mut self, cx: &mut Context<Self>) {
        self.unshelve_remove = !self.unshelve_remove;
        cx.notify();
    }

    pub fn uitest_submit_unshelve(&mut self, cx: &mut Context<Self>) {
        self.submit_unshelve(cx);
    }

    pub fn uitest_unshelve_silently(&mut self, index: usize, remove: bool, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(index).cloned() {
            self.unshelve_silently(row.entry, None, remove, cx);
        }
    }

    pub fn uitest_ask_delete(&mut self, cx: &mut Context<Self>) {
        self.ask_delete(cx);
    }

    /// vcs.shelf.delete (historyActions.tsx:788, hidden): the selected
    /// row's delete with the danger confirm (deleteShelf).
    pub fn ask_delete_selected(&mut self, cx: &mut Context<Self>) -> bool {
        if self.selected_entry().is_none() {
            return false;
        }
        self.ask_delete(cx);
        true
    }

    /// vcs.shelf.rename (historyActions.tsx:800, hidden): the selected
    /// row's rename prompt (renameShelf) — palette-arm entry point.
    pub fn open_rename_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.selected_entry().is_none() {
            return false;
        }
        self.uitest_open_rename(window, cx);
        true
    }

    pub fn uitest_open_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(self.selected) {
            let name = row.entry.name.clone();
            self.rename_input.update(cx, |state, cx| state.set_value(name, window, cx));
            self.view = ShelfView::Rename;
            cx.notify();
        }
    }

    pub fn uitest_submit_rename(&mut self, cx: &mut Context<Self>) {
        self.submit_rename(cx);
    }

    pub fn uitest_copy_patch(&mut self, cx: &mut Context<Self>) {
        self.copy_patch(cx);
    }

    pub fn uitest_show_diff(&mut self, local: bool, cx: &mut Context<Self>) {
        self.show_diff(local, false, cx);
    }

    /// vcs.shelf.showDiffNewTab (historyActions.tsx:829, residue tail):
    /// the palette arm — the selected shelf row's shelved diff in a fresh
    /// diff view.
    pub fn show_diff_new_tab(&mut self, cx: &mut Context<Self>) {
        self.show_diff(false, true, cx);
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let active = index == self.selected;
        let row = &self.rows[index];
        let files = row.entry.files.len();
        div()
            .id(SharedString::from(format!("shelf-row-{index}")))
            .role(Role::ListItem)
            .aria_label(row.entry.name.clone())
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .when(active, |s| s.bg(theme.palette.bg_tab_selected))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.selected = index;
                cx.notify();
            }))
            .child(
                Label::new(row.entry.name.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() }),
            )
            .child(
                div().flex_1().min_w_0().overflow_hidden().flex().justify_end().gap(px(spacing.one)).child(
                    Label::new(
                        i18n::text_catalogs(cx)
                            .tx(if files == 1 { "1 file" } else { "{count} files" }, &[("count", &files.to_string())]),
                    )
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
                ),
            )
            .into_any_element()
    }

    fn question_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let question = self.question.as_ref().map(|q| q.question.clone()).unwrap_or_default();
        div()
            .id("shelf-question")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.two))
            .child(
                Label::new(tx.tx("Delete Shelved Changes", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(question)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(
                div()
                    .id("shelf-question-rows")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .pt(px(spacing.one))
                    .child(
                        div()
                            .id("shelf-question-primary")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Delete", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(self.selected == 0, |s| s.bg(theme.palette.bg_tab_selected))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.selected = 0;
                                this.accept_question(cx);
                            }))
                            .child(
                                Label::new(tx.tx("Delete", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.danger()),
                            ),
                    )
                    .child(
                        div()
                            .id("shelf-question-cancel")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Cancel", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(self.selected == 1, |s| s.bg(theme.palette.bg_tab_selected))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.cancel_question(cx)))
                            .child(
                                Label::new(tx.tx("Cancel", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    ),
            )
    }

    /// The Shelve dialog body (ShelveDialog's form, file rows flat).
    fn create_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let name = self.name_input.clone();
        let total = self.create_files.len();
        let chosen = self
            .create_files
            .iter()
            .filter(|f| self.create_checked.contains(&f.path.to_string_lossy().into_owned()))
            .count();
        let mut files =
            div().id("shelf-create-files").flex().flex_col().gap(px(spacing.half)).max_h(px(140.0)).overflow_y_scroll();
        for file in &self.create_files {
            let path = file.path.to_string_lossy().into_owned();
            let checked = self.create_checked.contains(&path);
            files = files.child(
                div()
                    .id(SharedString::from(format!("shelf-create-file-{}", path)))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(
                        Checkbox::new(SharedString::from(format!("shelf-create-check-{}", path)))
                            .checked(checked)
                            .accessibility_label(path.clone())
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener({
                                let path = path.clone();
                                move |this, _: &bool, _, cx| {
                                    this.uitest_toggle_create_file(&path, cx);
                                }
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
        let disclosure = if total == 1 {
            tx.tx("{n} of 1 file will be shelved and reverted in the working tree.", &[("n", &chosen.to_string())])
        } else {
            tx.tx(
                "{selected} of {total} files will be shelved and reverted in the working tree.",
                &[("selected", &chosen.to_string()), ("total", &total.to_string())],
            )
        };
        div()
            .id("shelf-create-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                Label::new(tx.tx("Shelve Changes", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(disclosure)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(files)
            .child(
                Label::new(tx.tx("Name:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&name).h(px(28.)).w_full().aria_label(tx.tx("Name", &[])))
            .child(
                div()
                    .id("shelf-create-buttons")
                    .flex()
                    .gap(px(spacing.one))
                    .pt(px(spacing.half))
                    .child(
                        div()
                            .id("shelf-create-submit")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Shelve Changes", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.submit_create(window, cx)))
                            .child(
                                Label::new(tx.tx("Shelve Changes", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("shelf-create-cancel")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Cancel", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.view = ShelfView::List;
                                cx.notify();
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

    /// The Unshelve dialog body (UnshelveDialog's form; the changelist
    /// target drops, files land in the active list).
    fn unshelve_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let entry_name = self.unshelve_entry.as_ref().map(|e| e.name.clone()).unwrap_or_default();
        let remove = self.unshelve_remove;
        let mut files = div()
            .id("shelf-unshelve-files")
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .max_h(px(140.0))
            .overflow_y_scroll();
        for path in &self.unshelve_files {
            let checked = self.unshelve_checked.contains(path);
            files = files.child(
                div()
                    .id(SharedString::from(format!("shelf-unshelve-file-{path}")))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(
                        Checkbox::new(SharedString::from(format!("shelf-unshelve-check-{path}")))
                            .checked(checked)
                            .accessibility_label(path.clone())
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener({
                                let path = path.clone();
                                move |this, _: &bool, _, cx| this.uitest_toggle_unshelve_file(&path, cx)
                            })),
                    )
                    .child(
                        Label::new(path.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            );
        }
        div()
            .id("shelf-unshelve-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                Label::new(tx.tx("Unshelve Changes", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(entry_name)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(files)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing.one_half))
                    .child(
                        Checkbox::new(SharedString::from("shelf-unshelve-remove"))
                            .checked(remove)
                            .accessibility_label(tx.tx("Remove successfully applied files from the shelf", &[]))
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.unshelve_remove = *on;
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(tx.tx("Remove successfully applied files from the shelf", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            .child(
                div()
                    .id("shelf-unshelve-buttons")
                    .flex()
                    .gap(px(spacing.one))
                    .pt(px(spacing.half))
                    .child(
                        div()
                            .id("shelf-unshelve-submit")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Unshelve", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit_unshelve(cx)))
                            .child(
                                Label::new(tx.tx("Unshelve", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("shelf-unshelve-cancel")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Cancel", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.view = ShelfView::List;
                                cx.notify();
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

    /// The rename prompt body (promptText's dialog).
    fn rename_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let input = self.rename_input.clone();
        div()
            .id("shelf-rename-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                Label::new(tx.tx("Rename Shelved Changes", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(tx.tx("Name:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&input).h(px(28.)).w_full().aria_label(tx.tx("Name", &[])))
            .child(
                div()
                    .flex()
                    .gap(px(spacing.one))
                    .pt(px(spacing.half))
                    .child(
                        div()
                            .id("shelf-rename-submit")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Rename", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit_rename(cx)))
                            .child(
                                Label::new(tx.tx("Rename", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("shelf-rename-cancel")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Cancel", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.view = ShelfView::List;
                                cx.notify();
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

    /// The list body: the toolbar (ShelfPanel's) and the rows.
    fn list_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let has_rows = !self.rows.is_empty();
        let rows: Vec<_> = self.rows.iter().enumerate().map(|(i, _)| self.row(i, cx)).collect();
        let empty = if has_rows { String::new() } else { tx.tx("No shelved changes", &[]) };
        let toolbar_button = |id: &'static str, label: String, disabled: bool| {
            let theme = theme.clone();
            let typography = IslandsTheme::TYPOGRAPHY;
            div()
                .id(id)
                .role(Role::Button)
                .tab_index(0)
                .aria_label(label.clone())
                .h(px(ROW_HEIGHT))
                .flex()
                .items_center()
                .px(px(spacing.one))
                .rounded(px(IslandsTheme::RADIUS.small))
                .when(disabled, |s| s.opacity(0.4))
                .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                .child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
        };
        div()
            .id("shelf-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(spacing.one_half))
            .gap(px(spacing.one))
            .child(
                div()
                    .id("shelf-toolbar")
                    .role(Role::Toolbar)
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child({
                        let theme = theme.clone();
                        let typography = IslandsTheme::TYPOGRAPHY;
                        div().id("shelf-toolbar-title").flex_1().child(
                            Label::new(tx.tx("Shelf", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.ink()),
                        )
                    })
                    .child(
                        toolbar_button("shelf-toolbar-refresh", tx.tx("Refresh", &[]), false)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx))),
                    )
                    .child(toolbar_button("shelf-toolbar-unshelve", tx.tx("Unshelve…", &[]), !has_rows).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            if let Some(row) = this.rows.get(this.selected).cloned() {
                                this.open_unshelve(row.entry, window, cx);
                            }
                        }),
                    ))
                    .child(
                        toolbar_button("shelf-toolbar-diff", tx.tx("Show Diff", &[]), !has_rows)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_diff(false, false, cx))),
                    )
                    .child(
                        toolbar_button("shelf-toolbar-compare", tx.tx("Compare with Local", &[]), !has_rows)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_diff(true, false, cx))),
                    )
                    .child(
                        toolbar_button("shelf-toolbar-patch", tx.tx("Create Patch…", &[]), !has_rows)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.create_patch(cx))),
                    )
                    .child(
                        toolbar_button("shelf-toolbar-copy", tx.tx("Copy as Patch to Clipboard", &[]), !has_rows)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_patch(cx))),
                    )
                    .child(
                        toolbar_button("shelf-toolbar-import", tx.tx("Import Patches…", &[]), false)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.import_patches(window, cx))),
                    )
                    .child(
                        toolbar_button("shelf-toolbar-rename", tx.tx("Rename…", &[]), !has_rows).on_click(
                            cx.listener(|this, _: &ClickEvent, window, cx| this.uitest_open_rename(window, cx)),
                        ),
                    )
                    .child(
                        toolbar_button("shelf-toolbar-delete", tx.tx("Delete…", &[]), !has_rows)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask_delete(cx))),
                    ),
            )
            .child(
                div()
                    .id("shelf-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .when(!has_rows, |list| {
                        list.child(
                            div().id("shelf-rows-empty").px(px(spacing.two)).py(px(spacing.one)).child(
                                Label::new(empty)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            ),
                        )
                    })
                    .children(rows)
                    .child(
                        div().id("shelf-rows-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll_handle)
                                .id("shelf-scrollbar-thumb")
                                .styles(|styles| {
                                    styles
                                        .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                        .thumb(|thumb| {
                                            thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb)
                                        })
                                        .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                })
                                .viewport_from_layout(),
                        ),
                    ),
            )
    }
}

impl Render for ShelfOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - PANEL_WIDTH) / 2.0).max(0.0);
        let list_h =
            (self.rows.len() as f32 * ROW_HEIGHT + 64.0).clamp(MIN_LIST_ROWS * ROW_HEIGHT + 64.0, PANEL_MAX_HEIGHT);
        let view = self.view.clone();
        let question = self.question.is_some();
        let height = if question {
            160.0
        } else {
            match view {
                ShelfView::List => list_h,
                ShelfView::Create => 340.0,
                ShelfView::Unshelve => 320.0,
                ShelfView::Rename => 180.0,
            }
        };
        let body = if question {
            self.question_view(cx).into_any_element()
        } else {
            match view {
                ShelfView::List => self.list_view(cx).into_any_element(),
                ShelfView::Create => self.create_view(cx).into_any_element(),
                ShelfView::Unshelve => self.unshelve_view(cx).into_any_element(),
                ShelfView::Rename => self.rename_view(cx).into_any_element(),
            }
        };
        let tx = i18n::text_catalogs(cx);
        let title = if question {
            String::new()
        } else {
            match view {
                ShelfView::List => tx.tx("Shelf", &[]),
                ShelfView::Create => tx.tx("Shelve Changes…", &[]),
                ShelfView::Unshelve => tx.tx("Unshelve…", &[]),
                ShelfView::Rename => tx.tx("Rename Shelved Changes…", &[]),
            }
        };
        div()
            .id("shelf-overlay")
            .aria_label(tx.tx("Shelved changes", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ShelfEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("shelf-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("shelf-panel")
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
                                .id("shelf-header")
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
                        .child(div().id("shelf-body").flex_1().min_h_0().flex().flex_col().child(body)),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, name: &str, files: usize) -> ide_vcs::ShelvedChangeList {
        ide_vcs::ShelvedChangeList {
            id: id.to_string(),
            name: name.to_string(),
            time_ms: 1000.0,
            branch: None,
            repo: None,
            files: (0..files)
                .map(|i| ide_vcs::ChangedFile {
                    path: format!("file{i}.txt"),
                    kind: ide_vcs::ChangeKind::Modified,
                    old_path: None,
                    link: None,
                })
                .collect(),
        }
    }

    #[test]
    fn shelf_default_name_follows_the_lists_count() {
        // shelfName (shelf.tsx:143): the list's name once there are several.
        assert_eq!(default_shelf_name("my list", 1), "Uncommitted changes");
        assert_eq!(default_shelf_name("my list", 2), "my list");
    }

    #[test]
    fn shelf_diff_pairs_filter_by_path_and_swap_for_local() {
        let files = vec![
            ide_vcs::shelf::ShelfDiffFile {
                path: "a.txt".into(),
                patch: String::new(),
                before: Some("old a".into()),
                after: Some("new a".into()),
            },
            ide_vcs::shelf::ShelfDiffFile {
                path: "b.txt".into(),
                patch: String::new(),
                before: None,
                after: Some("x".into()),
            },
        ];
        let all = shelf_diff_pairs(&files, None, false);
        assert_eq!(all.len(), 1, "a file without a before side carries no diff");
        assert_eq!(all[0], ("a.txt".to_string(), "old a".to_string(), "new a".to_string()));
        // Compare with local: the after (shelved) side is the left text.
        let local = shelf_diff_pairs(&files, Some("a.txt"), true);
        assert_eq!(local[0], ("a.txt".to_string(), "new a".to_string(), "old a".to_string()));
        assert!(shelf_diff_pairs(&files, Some("missing.txt"), false).is_empty());
    }

    #[test]
    fn shelf_note_parts_match_the_reference_plurals() {
        assert_eq!(shelved_parts(1).0, "Shelved 1 file");
        assert_eq!(shelved_parts(3).0, "Shelved {n} files");
        assert_eq!(unshelved_parts(1).0, "Unshelved: 1 file changed");
        assert_eq!(unshelved_parts(3).0, "Unshelved: {n} files changed");
        assert_eq!(unshelved_conflict_parts(1).0, "Unshelved: 1 file with conflicts");
        assert_eq!(unshelved_conflict_parts(3).0, "Unshelved: {n} files with conflicts");
    }

    #[test]
    fn shelf_rows_keep_the_list_order() {
        let rows = shelf_rows(&[entry("b", "second", 1), entry("a", "first", 2)]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].entry.id, "b");
        assert_eq!(rows[0].key(), "b:second:1000");
    }

    /// The shelve/unshelve cycle through the real host: shelve reverts the
    /// file, the list carries the entry, an unshelve applies it back.
    #[test]
    fn shelve_unshelve_cycle_through_the_host() {
        let (base, root) = crate::vcs::tests::temp_repo();
        let host = crate::vcs::tests::open_host(&root);
        std::fs::write(root.join("committed.txt"), "one\nshelved\n").unwrap();

        let shelved = host.runtime().block_on(ide_host::ops::vcs::vcs_shelve(
            host.host(),
            WindowRegistry::MAIN,
            "my shelf".into(),
            vec![root.join("committed.txt")],
        ));
        let entry = shelved.unwrap();
        assert_eq!(entry.name, "my shelf");
        assert_eq!(entry.files.len(), 1);
        // The shelved change left the working tree (shelveFiles' revert).
        assert_eq!(std::fs::read_to_string(root.join("committed.txt")).unwrap(), "one\n");

        let shelves =
            host.runtime().block_on(ide_host::ops::vcs::vcs_shelves(host.host(), WindowRegistry::MAIN)).unwrap();
        assert_eq!(shelves.len(), 1);
        assert_eq!(shelves[0].id, entry.id);

        let outcome = host.runtime().block_on(ide_host::ops::vcs::vcs_unshelve(
            host.host(),
            WindowRegistry::MAIN,
            entry.id.clone(),
            true,
            None,
        ));
        let outcome = outcome.unwrap();
        assert!(outcome.conflicts.is_empty());
        assert_eq!(outcome.applied, ["committed.txt"]);
        assert_eq!(std::fs::read_to_string(root.join("committed.txt")).unwrap(), "one\nshelved\n");

        // remove=true on a clean apply drops the entry (vcs_unshelve).
        let after =
            host.runtime().block_on(ide_host::ops::vcs::vcs_shelves(host.host(), WindowRegistry::MAIN)).unwrap();
        assert!(after.is_empty());
        drop(base);
    }

    /// Rename and delete through the host, the two row actions' ops.
    #[test]
    fn rename_and_delete_shelf_through_the_host() {
        let (base, root) = crate::vcs::tests::temp_repo();
        let host = crate::vcs::tests::open_host(&root);
        std::fs::write(root.join("committed.txt"), "one\nx\n").unwrap();
        let entry = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_shelve(
                host.host(),
                WindowRegistry::MAIN,
                "first".into(),
                vec![root.join("committed.txt")],
            ))
            .unwrap();

        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_shelf_rename(
                host.host(),
                WindowRegistry::MAIN,
                entry.id.clone(),
                "renamed".into(),
            ))
            .unwrap();
        let shelves =
            host.runtime().block_on(ide_host::ops::vcs::vcs_shelves(host.host(), WindowRegistry::MAIN)).unwrap();
        assert_eq!(shelves[0].name, "renamed");

        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_shelf_delete(host.host(), WindowRegistry::MAIN, entry.id.clone(), None))
            .unwrap();
        let after =
            host.runtime().block_on(ide_host::ops::vcs::vcs_shelves(host.host(), WindowRegistry::MAIN)).unwrap();
        assert!(after.is_empty());
        drop(base);
    }

    /// The shelved patch round-trip: shelve, then `vcs_shelf_patch` carries
    /// the same change back, and import puts a patch on the shelf.
    #[test]
    fn shelf_patch_and_import_round_trip() {
        let (base, root) = crate::vcs::tests::temp_repo();
        let host = crate::vcs::tests::open_host(&root);
        std::fs::write(root.join("committed.txt"), "one\ntwo\n").unwrap();
        let entry = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_shelve(
                host.host(),
                WindowRegistry::MAIN,
                "mine".into(),
                vec![root.join("committed.txt")],
            ))
            .unwrap();

        // The shelved diff has both sides.
        let files = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_shelf_diff(host.host(), WindowRegistry::MAIN, entry.id.clone()))
            .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "committed.txt");
        assert_eq!(files[0].before.as_deref(), Some("one\n"));
        assert_eq!(files[0].after.as_deref(), Some("one\ntwo\n"));

        // Copy as Patch's text.
        let patch = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_shelf_patch(
                host.host(),
                WindowRegistry::MAIN,
                entry.id.clone(),
                None,
                None,
            ))
            .unwrap();
        assert!(patch.contains("committed.txt"));

        // Delete, then Import Patches brings the same change back.
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_shelf_delete(host.host(), WindowRegistry::MAIN, entry.id.clone(), None))
            .unwrap();
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_shelf_import(
                host.host(),
                WindowRegistry::MAIN,
                None,
                "imported".into(),
                patch,
            ))
            .unwrap();
        let shelves =
            host.runtime().block_on(ide_host::ops::vcs::vcs_shelves(host.host(), WindowRegistry::MAIN)).unwrap();
        assert!(shelves.iter().any(|entry| entry.name == "imported"));
        drop(base);
    }
}
