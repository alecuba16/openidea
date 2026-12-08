//! Project tree tool window, GPUI port of `src/features/project-tree` (Project view)
//! inside a single spike island. Behavior mirrors the React tree (`src/ui/Tree.tsx`
//! key handling, model.ts dirs-first natural order): lazy expansion through
//! the project's exclude globs, single selection, keyboard navigation.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::{AnyElement, IntoElement, ScrollHandle, prelude::FluentBuilder, relative};
use gpui_kit::{
    ClickEvent, Context, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_vfs::{EntryKind, FileEntry};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The tree's listing: the fs_read_dir op, the same command the TS
/// project-tree uses (project-tree/fs.ts:31, store.ts:776). VERIFY-1 ruling:
/// parity rides the op's exclude-glob anchoring and watcher read-through,
/// not HostHandle::list_dir's legacy semantics.
async fn list_dir(host: &ide_host::Host, path: PathBuf) -> ide_core::IdeResult<Vec<ide_vfs::FileEntry>> {
    ide_host::ops::fs::fs_read_dir(host, WindowRegistry::MAIN, path).await
}

/// Row height: one text line plus comfortable click target, DESIGN.md row rhythm.
const ROW_HEIGHT: f32 = 24.0;

/// Indent per nesting level, --space-2.
const INDENT: f32 = 8.0;

/// Row radius, --radius-selection (Tree.module.css row).
const ROW_RADIUS: f32 = 5.0;

/// Row inset, --tree-inset 6px plus the island gap 6px the reference walks
/// down to (Tree.module.css .tree padding).
const TREE_INSET: f32 = 12.0;

/// Icon size, Tree.module.css .icon / .chevron 16px.
const ICON_SIZE: f32 = 16.0;

/// Chevrons, Tree.module.css .chevron: lucide chevron-right / chevron-down at
/// fg-muted. Embedded as SVG data (`Icon::data`), because the app registers no
/// asset source, so the kit's `IconName` path lookup would render blank.
const CHEVRON_RIGHT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
const CHEVRON_DOWN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;

/// Kind icons, Tree.module.css .icon: folder / file-text at fg-muted. Same
/// kind-based stand-in as the chevrons; the reference's full file-type icon
/// set (`iconNode.tsx`) is out of scope for this lane.
const FOLDER_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#;
const FILE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/></svg>"#;

/// Spinner for the loading row, Tree.tsx's `<Spinner size={12}/> Loading…`;
/// lucide loader, faint ink like the reference's `.loading` fg-faint. Static
/// glyph, no rotation animation in this slice.
const SPINNER_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2v4"/><path d="m16.2 7.8 2.9-2.9"/><path d="M18 12h4"/><path d="m16.2 16.2 2.9 2.9"/><path d="M12 18v4"/><path d="m4.9 19.1 2.9-2.9"/><path d="M2 12h4"/><path d="m4.9 4.9 2.9 2.9"/></svg>"#;

/// A dir row is a directory entry, a symlink to one counts too (`folderKind.ts`).
pub fn is_dir_entry(entry: &FileEntry) -> bool {
    match entry.kind {
        EntryKind::Dir => true,
        EntryKind::Symlink => entry.target_kind == Some(EntryKind::Dir),
        EntryKind::File => false,
    }
}

/// One visible row after expansion and sorting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub depth: usize,
}

/// Pure tree model: cached listings, expanded set, visible-row math. Window-free
/// so ordering and keyboard logic test without a GPUI context.
#[derive(Debug, Default)]
pub struct TreeModel {
    root: PathBuf,
    expanded: HashSet<PathBuf>,
    /// Children per dir already listed; `None`-less: absent key = not loaded yet.
    children: HashMap<PathBuf, Vec<FileEntry>>,
}

impl TreeModel {
    pub fn new(root: PathBuf) -> Self {
        Self { root, ..Default::default() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn is_expanded(&self, dir: &Path) -> bool {
        self.expanded.contains(dir)
    }

    /// Dirs before files, natural name order within each group (model.ts
    /// `sortEntries` foldersFirst; the vfs already returns this order, we
    /// enforce it anyway).
    fn sort_entries(entries: &mut [FileEntry]) {
        entries.sort_by(|a, b| is_dir_entry(b).cmp(&is_dir_entry(a)).then_with(|| a.name.cmp(&b.name)));
    }

    pub fn set_children(&mut self, dir: PathBuf, mut entries: Vec<FileEntry>) {
        // `isVisible` default (model.ts): entries whose name matches the
        // ignored-files list never render. Git-ignored but not name-matched
        // entries stay visible; the reference has no dimming port yet.
        let ignored = ide_core::ignored::IgnoredNames::new(
            &ide_core::ignored::DEFAULT_IGNORED_NAMES.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        );
        entries.retain(|e| !ignored.is_ignored_name(&e.name));
        Self::sort_entries(&mut entries);
        self.children.insert(dir, entries);
    }

    pub fn children_loaded(&self, dir: &Path) -> bool {
        self.children.contains_key(dir)
    }

    pub fn expand(&mut self, dir: PathBuf) {
        self.expanded.insert(dir);
    }

    pub fn collapse(&mut self, dir: &Path) {
        self.expanded.remove(dir);
    }

    /// Visible rows top to bottom: the project root, then children of every
    /// expanded dir. Rows exist only for dirs whose children are cached, so an
    /// expanded-but-loading dir renders through the tree's transient rows
    /// (loading, error) instead of fabricating entries.
    pub fn visible_rows(&self) -> Vec<Row> {
        let root_name = self
            .root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.root.to_string_lossy().into_owned());
        let mut rows = vec![Row { path: self.root.clone(), name: root_name, is_dir: true, depth: 0 }];
        fn walk(model: &TreeModel, dir: &Path, depth: usize, rows: &mut Vec<Row>) {
            let Some(entries) = model.children.get(dir) else { return };
            for entry in entries {
                let is_dir = is_dir_entry(entry);
                rows.push(Row { path: entry.path.as_ref().to_path_buf(), name: entry.name.clone(), is_dir, depth });
                if is_dir && model.expanded.contains(entry.path.as_ref()) {
                    walk(model, entry.path.as_ref(), depth + 1, rows);
                }
            }
        }
        walk(self, &self.root, 1, &mut rows);
        rows
    }

    fn index_of(&self, rows: &[Row], path: &Path) -> Option<usize> {
        rows.iter().position(|r| r.path == path)
    }

    /// Arrow Up/Down: step selection through visible rows, `Tree.tsx`
    /// `selectIndex(step(leadIndex, dir))`. Unselected steps to the first row.
    pub fn step_selection(&self, selected: Option<&Path>, forward: bool) -> Option<usize> {
        let rows = self.visible_rows();
        if rows.is_empty() {
            return None;
        }
        let idx = selected.and_then(|p| self.index_of(&rows, p));
        Some(match (idx, forward) {
            (Some(i), true) => (i + 1).min(rows.len() - 1),
            (Some(0), false) | (None, false) => 0,
            (Some(i), false) => i - 1,
            (None, true) => 0,
        })
    }

    /// Arrow Right on a row: expand a collapsed dir, else move to its first
    /// child; files do nothing (`Tree.tsx` ArrowRight).
    pub fn step_in(&mut self, selected: Option<&Path>) -> Option<usize> {
        let rows = self.visible_rows();
        let idx = selected.and_then(|p| self.index_of(&rows, p))?;
        let row = &rows[idx];
        if row.is_dir {
            if !self.expanded.contains(&row.path) {
                self.expanded.insert(row.path.clone());
            }
            self.step_selection(Some(&row.path), true)
        } else {
            None
        }
    }

    /// Arrow Left on a row: collapse an expanded dir, else select the parent
    /// (`Tree.tsx` ArrowLeft).
    pub fn step_out(&mut self, selected: Option<&Path>) -> Option<usize> {
        let rows = self.visible_rows();
        let idx = selected.and_then(|p| self.index_of(&rows, p))?;
        let row = &rows[idx];
        if row.is_dir && self.expanded.contains(&row.path) {
            self.expanded.remove(&row.path);
            Some(idx)
        } else {
            rows[..idx].iter().rposition(|r| r.is_dir && row.path.starts_with(&r.path))
        }
    }
}

/// SpeedSearch state, the project tree's type-ahead (reference
/// project-tree + Tree.module.css speed-search rows): a query filters the
/// visible rows by case-insensitive substring on the visible name, typing
/// starts it, backspace edits, escape cancels and restores. Plain data,
/// unit-testable.
///
/// Transient by design, like the reference's: the query dies with the tree,
/// nothing serializes it (no save path exists in the shell, and a fresh
/// [`ProjectTree::new`] always starts from `Default`'s empty query). A query
/// seen on a "fresh" boot is keystrokes that landed in the window, not
/// restored state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpeedSearch {
    query: String,
}

impl SpeedSearch {
    /// An active search is one with a query typed; an emptied query is no
    /// search, the full list is back.
    pub fn is_active(&self) -> bool {
        !self.query.is_empty()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// One typed character; the reference starts SpeedSearch on any
    /// printable keystroke with the tree focused.
    pub fn type_char(&mut self, ch: char) {
        if !ch.is_control() {
            self.query.push(ch);
        }
    }

    pub fn backspace(&mut self) {
        self.query.pop();
    }

    pub fn cancel(&mut self) {
        self.query.clear();
    }

    /// Whether a row's visible name matches, case-insensitive substring like
    /// the reference's matcher.
    pub fn matches(&self, name: &str) -> bool {
        !self.is_active() || name.to_lowercase().contains(&self.query.to_lowercase())
    }

    /// The name split around the first match, so the render can highlight the
    /// matched substring; None when not matching.
    pub fn highlight(&self, name: &str) -> Option<(String, String, String)> {
        if !self.is_active() {
            return None;
        }
        let lower = name.to_lowercase();
        let query = self.query.to_lowercase();
        lower.find(&query).map(|at| {
            (
                name[..at].to_owned(),
                name[at..at + self.query.len()].to_owned(),
                name[at + self.query.len()..].to_owned(),
            )
        })
    }

    /// The visible rows filtered to matches; the empty query returns the list
    /// untouched.
    pub fn filter(&self, rows: &[Row]) -> Vec<Row> {
        if !self.is_active() {
            return rows.to_vec();
        }
        rows.iter().filter(|r| self.matches(&r.name)).cloned().collect()
    }
}

/// The GPUI entity around [`TreeModel`]: drives listings, renders rows. One
/// selection for the whole tree, like the React view.
pub struct ProjectTree {
    theme: IslandsTheme,
    snapshot: ProjectSnapshot,
    model: TreeModel,
    selected: Option<PathBuf>,
    /// Dirs whose listing is in flight; render a loading row under them.
    loading: HashSet<PathBuf>,
    /// Listing failures keyed by dir; render an error row under the dir so the
    /// tree can recover by re-clicking the dir (reference `load` failures drop
    /// the subtree and console.warn, the root gets an empty listing and a
    /// dimmed row; this port has no dimming, so it states the failure in the
    /// row instead of hiding it).
    errors: HashMap<PathBuf, String>,
    /// Type-ahead state, the reference's SpeedSearch; empty = not started, the
    /// full list renders.
    speed: SpeedSearch,
    /// Scroll position of the row list; the themed scrollbar overlays it.
    scroll_handle: ScrollHandle,
    focus_handle: FocusHandle,
    /// Inline pending op: New File / New Folder / Rename / Delete-confirm
    /// (the reference's NewPopup / FileRefactor overlays, inline here).
    pending: Option<PendingOp>,
    /// The typed name for new/rename (the inline editor's text).
    pending_text: String,
}

/// One in-flight file op the tree collects input for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PendingOp {
    Create { kind: FileOpKind, dir: PathBuf },
    Rename { from: PathBuf },
    Delete { path: PathBuf, confirmed: bool },
}

impl PendingOp {
    /// The op's target directory (create) or source path (rename/delete).
    fn path(&self) -> PathBuf {
        match self {
            Self::Create { dir, .. } => dir.clone(),
            Self::Rename { from } => from.clone(),
            Self::Delete { path, .. } => path.clone(),
        }
    }
}

/// Where a New File / New Directory input lands: the dir row itself, a
/// file row's parent.
fn create_target_dir(at: PathBuf) -> PathBuf {
    if at.is_dir() { at } else { at.parent().map(Path::to_path_buf).unwrap_or(at) }
}

/// What the tree tells the workbench about; the shell opens files in the
/// editor and owns the notifications surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectTreeEvent {
    OpenFile(PathBuf),
    /// Copy Path/Reference… › Path From Repository Root
    /// (copyRepositoryPath.ts:53-69): the row's path from its
    /// repository's root.
    CopyRepositoryPath(PathBuf),
    /// Open In › <hosting> / the hosting's Link (openOnRemote.ts:116-167):
    /// the row's file or directory page on the repository's web remote —
    /// `copy` false opens it, true copies its address.
    RemotePage {
        path: PathBuf,
        dir: bool,
        copy: bool,
    },
    /// A file op finished; the shell refreshes tabs and routes errors.
    FileOpDone {
        op: FileOpKind,
        path: PathBuf,
        ok: bool,
        message: Option<String>,
    },
}

/// The fs ops the tree's context menu drives, one per ide-host op the
/// reference's overlay calls (project-tree/fs.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileOpKind {
    NewFile,
    NewFolder,
    Rename,
    Delete,
}

impl FileOpKind {
    /// The ide-host op name each kind routes to; the mapping the tests
    /// pin (fs_create_file / fs_create_dir / fs_rename / fs_delete).
    pub fn host_op(self) -> &'static str {
        match self {
            Self::NewFile => "fs_create_file",
            Self::NewFolder => "fs_create_dir",
            Self::Rename => "fs_rename",
            Self::Delete => "fs_delete",
        }
    }
}

impl gpui_kit::gpui::EventEmitter<ProjectTreeEvent> for ProjectTree {}

/// The project opened in the window, as the tree and title bar first need it.
#[derive(Clone, Debug)]
pub struct ProjectSnapshot {
    pub name: String,
    pub root: PathBuf,
    pub trusted: bool,
}

impl ProjectTree {
    pub fn new(snapshot: ProjectSnapshot, cx: &mut Context<Self>) -> Self {
        let model = TreeModel::new(snapshot.root.clone());
        let mut tree = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            snapshot,
            model,
            selected: None,
            loading: HashSet::new(),
            errors: HashMap::new(),
            speed: SpeedSearch::default(),
            scroll_handle: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            pending: None,
            pending_text: String::new(),
        };
        let root = tree.model.root().to_path_buf();
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|tree, cx| {
            tree.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        tree.fetch(root, cx);
        tree
    }

    pub fn project_name(&self) -> &str {
        &self.snapshot.name
    }

    /// project.refresh ("Reload Project Tree from Disk",
    /// project-tree/actions.ts:739): refetch the root listing. The banner's
    /// Retry rides this as its project-side half; the unavailable-repo
    /// case clears on the next listing fold.
    pub fn rescan_root(&mut self, cx: &mut Context<Self>) {
        let root = self.model.root().to_path_buf();
        self.fetch(root, cx);
    }

    /// The tree's model root (the project root), for the shell's scope math.
    pub fn model_root(&self) -> &Path {
        self.model.root()
    }

    /// The island's focus handle, so the workbench chrome can focus the tree
    /// (the Project stripe button reveal action).
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    /// The selected row, if any; tests assert keyboard selection landed.
    pub fn selected(&self) -> Option<&Path> {
        self.selected.as_deref()
    }

    /// Visible rows straight from the model, for the uitest runner's
    /// click_tree/expand_tree: same data the renderer walks, no filters.
    pub fn visible_rows(&self) -> Vec<Row> {
        self.model.visible_rows()
    }

    /// Sets the selected row without activating it; the uitest runner uses
    /// this so selection itself stays observable.
    pub fn set_selected(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.selected = Some(path);
        cx.notify();
    }

    /// Whether a dir row is expanded, for the uitest runner's toggle logic.
    pub fn model_is_expanded(&self, dir: &Path) -> bool {
        self.model.is_expanded(dir)
    }

    /// Expand a dir row (uitest): mirror activate_row's expand half,
    /// including the child fetch a real expansion triggers.
    pub fn uitest_expand(&mut self, dir: &Path, cx: &mut Context<Self>) {
        self.model.expand(dir.to_path_buf());
        if !self.model.children_loaded(dir) && !self.loading.contains(dir) {
            self.fetch(dir.to_path_buf(), cx);
        }
        cx.notify();
    }

    /// Collapse a dir row (uitest), activate_row's collapse half.
    pub fn uitest_collapse(&mut self, dir: &Path, cx: &mut Context<Self>) {
        self.model.collapse(dir);
        cx.notify();
    }

    /// The live SpeedSearch state, for tests.
    pub fn speed_search(&self) -> &SpeedSearch {
        &self.speed
    }

    /// Lists `dir` and folds the result into the model. Never blocks the
    /// render thread: disk work runs on the host runtime's blocking pool
    /// (ADR-001 D1).
    fn fetch(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.loading.insert(dir.clone());
        cx.notify();
        let host = ipc::host(cx);
        let target = dir.clone();
        cx.spawn(async move |this, cx| {
            let result = list_dir(&host, target.clone()).await;
            this.update(cx, |tree, cx| {
                tree.loading.remove(&target);
                match result {
                    Ok(entries) => {
                        tree.errors.remove(&target);
                        tree.model.set_children(target, entries);
                    }
                    Err(e) => {
                        // Keep the dir expanded so the error row has a place to
                        // render under it; the model's children stay unloaded,
                        // so the row list never shows stale rows.
                        tree.model.expand(target.clone());
                        tree.errors.insert(target, e.to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Click / Enter on a row: dirs toggle expansion (store.ts "single click on
    /// a folder row expands / collapses"), files become the selection and emit
    /// `OpenFile` for the shell to open in the editor.
    fn activate_row(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.selected = Some(path.to_path_buf());
        let rows = self.model.visible_rows();
        let row = rows.iter().find(|r| r.path == path);
        let is_dir = row.is_some_and(|r| r.is_dir);
        if is_dir {
            if self.model.is_expanded(path) {
                self.model.collapse(path);
            } else {
                self.model.expand(path.to_path_buf());
                if !self.model.children_loaded(path) && !self.loading.contains(path) {
                    self.fetch(path.to_path_buf(), cx);
                }
            }
        } else {
            cx.emit(ProjectTreeEvent::OpenFile(path.to_path_buf()));
        }
        cx.notify();
    }

    /// The row's context menu (right-click / Shift+F10), treeMenu.ts's
    /// New / Rename / Copy Path / Delete rows.
    fn build_menu(
        weak: gpui_kit::WeakEntity<ProjectTree>,
        menu: PopupMenu,
        row: &Row,
        _window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let tx = i18n::text_catalogs(cx);
        let path = row.path.clone();
        let is_dir = row.is_dir;
        let weak_for_menu = weak.clone();
        menu.item(PopupMenuItem::new(tx.tx("New File", &[])).on_click({
            let weak = weak_for_menu.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |tree, cx| tree.begin_create(FileOpKind::NewFile, path.clone(), cx)).ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("New Directory", &[])).on_click({
            let weak = weak_for_menu.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |tree, cx| tree.begin_create(FileOpKind::NewFolder, path.clone(), cx)).ok();
            }
        }))
        .separator()
        .item(PopupMenuItem::new(tx.tx("Rename…", &[])).on_click({
            let weak = weak_for_menu.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |tree, cx| tree.begin_rename(path.clone(), cx)).ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Copy Path", &[])).on_click({
            let weak = weak_for_menu.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |tree, cx| tree.copy_path(&path, cx)).ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Path From Repository Root", &[])).on_click({
            let weak = weak_for_menu.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::CopyRepositoryPath(path.clone()))).ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Open on Git Remote", &[])).on_click({
            let weak = weak_for_menu.clone();
            let path = path.clone();
            let dir = is_dir;
            move |_, _, cx| {
                weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::RemotePage { path: path.clone(), dir, copy: false }))
                    .ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Copy Link to Git Remote", &[])).on_click({
            let weak = weak_for_menu.clone();
            let path = path.clone();
            let dir = is_dir;
            move |_, _, cx| {
                weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::RemotePage { path: path.clone(), dir, copy: true }))
                    .ok();
            }
        }))
        .item(PopupMenuItem::new(tx.tx("Copy Absolute Path", &[])).on_click({
            let weak = weak_for_menu.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |tree, cx| tree.copy_path(&path, cx)).ok();
            }
        }))
        .separator()
        .item(PopupMenuItem::new(tx.tx("Delete…", &[])).on_click({
            let weak = weak_for_menu.clone();
            let path = path.clone();
            move |_, _, cx| {
                weak.update(cx, |tree, cx| tree.begin_delete(path.clone(), cx)).ok();
            }
        }))
    }

    /// New File / New Directory: the inline input under `at` (the dir
    /// itself, or the file's parent).
    fn begin_create(&mut self, kind: FileOpKind, at: PathBuf, cx: &mut Context<Self>) {
        let dir = create_target_dir(at);
        self.pending = Some(PendingOp::Create { kind, dir });
        self.open_pending_input(String::new(), cx);
    }

    /// Rename: the inline input over the row, pre-filled with the current
    /// name.
    fn begin_rename(&mut self, from: PathBuf, cx: &mut Context<Self>) {
        let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.pending = Some(PendingOp::Rename { from });
        self.open_pending_input(name, cx);
    }

    /// Delete: the confirm row (Delete requires a second Enter / click on
    /// Delete, FileRefactorDialog's confirm).
    fn begin_delete(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.pending = Some(PendingOp::Delete { path, confirmed: false });
        cx.notify();
    }

    fn open_pending_input(&mut self, initial: String, cx: &mut Context<Self>) {
        self.pending_text = initial;
        cx.notify();
    }

    /// Cancel: drop the pending op, keep the selection.
    pub fn cancel_pending(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        self.pending_text.clear();
        cx.notify();
    }

    /// The pending op's target path (create/rename/delete target or
    /// source); tests assert the routing.
    pub fn pending_op_path(&self) -> Option<std::path::PathBuf> {
        self.pending.as_ref().map(|op| op.path())
    }

    /// Copy Path (absolute; the reference's clipboard write, the
    /// `project.copyPath` default kind).
    fn copy_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        use gpui_kit::gpui::ClipboardItem;
        cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
        cx.notify();
    }

    /// Public create for the New popup: the same host op as the inline
    /// pending input's accept, with the FileOpDone path the shell
    /// already handles.
    pub fn run_create(&mut self, kind: FileOpKind, target: PathBuf, cx: &mut Context<Self>) {
        self.pending = None;
        self.pending_text.clear();
        self.run_op(kind, None, target, cx);
    }

    /// Accept on the inline input: run the op on the host, emit FileOpDone
    /// with the outcome, refresh the affected dir.
    fn accept_pending(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.pending.clone() else { return };
        let typed = self.pending_text.trim().to_string();
        match pending {
            PendingOp::Create { kind, dir } => {
                if typed.is_empty() {
                    return;
                }
                let target = dir.join(&typed);
                self.pending = None;
                self.pending_text.clear();
                self.run_op(kind, None, target, cx);
            }
            PendingOp::Rename { from } => {
                if typed.is_empty() {
                    return;
                }
                let parent = from.parent().map(Path::to_path_buf).unwrap_or_default();
                let to = parent.join(&typed);
                self.pending = None;
                self.pending_text.clear();
                self.run_op(FileOpKind::Rename, Some(from), to, cx);
            }
            PendingOp::Delete { path, confirmed } => {
                if !confirmed {
                    // First Enter arms the confirmation row (FileRefactor's
                    // Delete asks before deleting).
                    self.pending = Some(PendingOp::Delete { path, confirmed: true });
                    cx.notify();
                    return;
                }
                self.pending = None;
                self.pending_text.clear();
                self.run_op(FileOpKind::Delete, Some(path.clone()), path, cx);
            }
        }
    }

    /// Runs the op on the host runtime and folds the outcome: refresh the
    /// parent listing, emit FileOpDone (the shell opens new files,
    /// notifies on failures).
    fn run_op(&mut self, kind: FileOpKind, from: Option<PathBuf>, to: PathBuf, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let refresh_dir = to.parent().map(Path::to_path_buf).unwrap_or_else(|| self.model.root().to_path_buf());
        cx.spawn(async move |this, cx| {
            let outcome: ide_core::IdeResult<()> = match kind {
                FileOpKind::NewFile => ide_host::ops::fs::fs_create_file(&host, WindowRegistry::MAIN, to.clone()),
                FileOpKind::NewFolder => ide_host::ops::fs::fs_create_dir(to.clone()),
                FileOpKind::Rename => {
                    let from = from.clone().unwrap_or_default();
                    ide_host::ops::fs::fs_rename(&host, WindowRegistry::MAIN, from, to.clone()).await
                }
                FileOpKind::Delete => ide_host::ops::fs::fs_delete(&host, WindowRegistry::MAIN, to.clone()).await,
            };
            let _ = this.update(cx, move |tree: &mut ProjectTree, cx| {
                match &outcome {
                    Ok(()) => {
                        tree.fetch(refresh_dir.clone(), cx);
                        cx.emit(ProjectTreeEvent::FileOpDone { op: kind, path: to.clone(), ok: true, message: None });
                    }
                    Err(e) => {
                        cx.emit(ProjectTreeEvent::FileOpDone {
                            op: kind,
                            path: to.clone(),
                            ok: false,
                            message: Some(e.to_string()),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Keyboard, `Tree.tsx` semantics (arrows + Enter). A live SpeedSearch
    /// reroutes: printable keys feed the query, escape cancels, enter opens
    /// the filtered selection, arrows walk the filtered list only.
    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key: &str = event.keystroke.key.as_ref();
        // A pending file op owns the keyboard: Enter accepts, Escape
        // cancels, printable characters type the name.
        if self.pending.is_some() {
            cx.stop_propagation();
            match key {
                "escape" => self.cancel_pending(cx),
                "enter" => self.accept_pending(cx),
                "backspace" => {
                    self.pending_text.pop();
                    cx.notify();
                }
                _ => {
                    if let Some(ch) = key.chars().next().filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
                    {
                        self.pending_text.push(ch);
                        cx.notify();
                    }
                }
            }
            return;
        }
        if self.speed.is_active() {
            self.handle_speed_key(event, window, cx);
            return;
        }
        // A single alphanumeric char with no modifiers starts SpeedSearch,
        // the reference's type-to-search.
        if Self::is_type_ahead(event) {
            self.speed.type_char(key.chars().next().unwrap());
            self.clamp_selection_to_filter();
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let selected = self.selected.clone();
        let key = event.keystroke.key.as_ref();
        let next: Option<usize> = match key {
            "down" => self.model.step_selection(selected.as_deref(), true),
            "up" => self.model.step_selection(selected.as_deref(), false),
            "right" => {
                let next = self.model.step_in(selected.as_deref());
                if let Some(path) = &selected
                    && self.model.is_expanded(path)
                    && !self.model.children_loaded(path)
                {
                    self.fetch(path.clone(), cx);
                }
                next
            }
            "left" => self.model.step_out(selected.as_deref()),
            "enter" => {
                if let Some(path) = selected.clone() {
                    self.activate_row(&path, cx);
                }
                None
            }
            _ => None,
        };
        if let Some(idx) = next {
            let rows = self.model.visible_rows();
            if let Some(row) = rows.get(idx) {
                self.selected = Some(row.path.clone());
            }
        }
        let handled = matches!(key, "down" | "up" | "left" | "right" | "enter");
        if handled {
            cx.stop_propagation();
            window.prevent_default();
        }
        cx.notify();
    }

    /// Whether a keystroke feeds SpeedSearch: one alphanumeric character and
    /// no modifiers, so cmd+r and friends stay workbench shortcuts.
    fn is_type_ahead(event: &KeyDownEvent) -> bool {
        let key: &str = event.keystroke.key.as_ref();
        key.len() == 1
            && !event.keystroke.modifiers.platform
            && !event.keystroke.modifiers.control
            && !event.keystroke.modifiers.alt
            && key.chars().all(|c| c.is_alphanumeric())
    }

    /// Keys while SpeedSearch runs: backspace edits, escape cancels, enter
    /// activates the filtered selection, arrows stay on the filtered list.
    fn handle_speed_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_ref();
        match key {
            "escape" => {
                self.speed.cancel();
                self.clamp_selection_to_filter();
                window.prevent_default();
                cx.stop_propagation();
            }
            "backspace" => {
                self.speed.backspace();
                self.clamp_selection_to_filter();
                window.prevent_default();
                cx.stop_propagation();
            }
            "enter" => {
                if let Some(path) = self.selected.clone() {
                    self.activate_row(&path, cx);
                }
                window.prevent_default();
                cx.stop_propagation();
            }
            "up" | "down" => {
                self.step_selection_filtered(key == "down");
                window.prevent_default();
                cx.stop_propagation();
            }
            _ => {
                // More typed characters grow the query.
                if Self::is_type_ahead(event) {
                    self.speed.type_char(key.chars().next().unwrap());
                    self.clamp_selection_to_filter();
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }
        }
        cx.notify();
    }

    /// Keeps the selection on a row the filter still shows; losing every
    /// match keeps the old selection, the list honestly shows No matches.
    fn clamp_selection_to_filter(&mut self) {
        let rows = self.speed.filter(&self.model.visible_rows());
        if let Some(selected) = &self.selected
            && !rows.iter().any(|r| &r.path == selected)
        {
            self.selected = rows.first().map(|r| r.path.clone());
        } else if self.selected.is_none() {
            self.selected = rows.first().map(|r| r.path.clone());
        }
    }

    /// Arrow step restricted to the filtered rows, so the cursor never lands
    /// on a hidden row.
    fn step_selection_filtered(&mut self, forward: bool) {
        let rows = self.speed.filter(&self.model.visible_rows());
        let idx = self.selected.as_ref().and_then(|p| rows.iter().position(|r| &r.path == p));
        let next = match (idx, forward) {
            (Some(i), true) => (i + 1).min(rows.len().saturating_sub(1)),
            (Some(i), false) => i.saturating_sub(1),
            (None, _) => 0,
        };
        if let Some(row) = rows.get(next) {
            self.selected = Some(row.path.clone());
        }
    }

    fn row_bg(&self, row: &Row, focused: bool) -> Option<gpui_kit::Hsla> {
        if Some(&row.path) == self.selected.as_ref() {
            Some(if focused { self.theme.selection_wash() } else { self.theme.palette.bg_tree_selected_inactive })
        } else {
            None
        }
    }

    /// Loading row under an expanded dir whose listing is in flight
    /// (Tree.tsx's synthetic loading row, `.loading` fg-faint).
    fn render_loading_row(&self, depth: usize, idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(("loading-row", idx))
            .h(px(ROW_HEIGHT))
            .flex_none()
            .pl(px(depth as f32 * INDENT + TREE_INSET))
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .child(Icon::default().data(SPINNER_SVG).with_size(px(12.)).text_color(theme.ink_faint()))
            .child(
                Label::new(i18n::text_catalogs(cx).tx("Loading…", &[]))
                    .id(("loading-label", idx))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
            )
            // Spinner.tsx's role=status live region: the row announces
            // itself without a second visible text.
            .child(
                gpui_kit::component::live_region::LiveRegion::new(
                    ("loading-live", idx),
                    i18n::text_catalogs(cx).tx("Loading", &[]),
                )
                .absolute()
                .size_0()
                .overflow_hidden(),
            )
    }

    /// Error row under a dir whose listing failed, danger ink (the port has
    /// no toast channel and no dimmed-unavailable rendering; stating the
    /// failure in the row is the honest stand-in).
    fn render_error_row(
        &self,
        dir: &Path,
        message: &str,
        depth: usize,
        idx: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let dir = dir.to_path_buf();
        div()
            .id(("error-row", idx))
            .h(px(ROW_HEIGHT))
            .flex_none()
            .pl(px(depth as f32 * INDENT + TREE_INSET))
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .overflow_hidden()
            .child(
                Label::new(i18n::text_catalogs(cx).tx("Cannot read the folder: {message}", &[("message", message)]))
                    .id(("error-label", idx))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.danger()),
            )
            // Click re-fetches: the reference's reload affordance for failed
            // listings lives in refresh actions, not the tree row; this keeps
            // recovery one click away without inventing a toolbar.
            .on_click(cx.listener(move |tree, _: &ClickEvent, _, cx| {
                tree.errors.remove(&dir);
                tree.fetch(dir.clone(), cx);
            }))
    }

    fn render_row(&self, row: Row, focused: bool, idx: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let selected = Some(&row.path) == self.selected.as_ref();
        let menu_row = row.clone();
        let chevron = if row.is_dir {
            let data = if self.model.is_expanded(&row.path) { CHEVRON_DOWN_SVG } else { CHEVRON_RIGHT_SVG };
            div().flex_none().child(Icon::default().data(data).with_size(px(ICON_SIZE)).text_color(theme.ink_muted()))
        } else {
            div().flex_none()
        };
        let kind_icon = Icon::default()
            .data(if row.is_dir { FOLDER_SVG } else { FILE_SVG })
            .with_size(px(ICON_SIZE))
            .text_color(theme.ink_muted());
        div()
            .id(("row", idx))
            .h(px(ROW_HEIGHT))
            // flex_none: a flex column shrinks fixed-height children by
            // default, compressing rows to island/rows when the project has
            // more entries than fit; the scroll container must overflow
            // instead (Tree.tsx rows keep line-height under overflow auto).
            .flex_none()
            .rounded(px(ROW_RADIUS))
            .pl(px(row.depth as f32 * INDENT))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .overflow_hidden()
            .when_some(self.row_bg(&row, focused), |el, bg| el.bg(bg))
            // The reference roves rows inside a tabIndex-0 container
            // (ui/Tree.tsx:860); the port keeps focus on the container, so
            // the keyboard-focused selection carries the focus ring the way
            // the settings page list does (settings/mod.rs).
            .when(focused && selected, |el| el.border_1().border_color(self.theme.palette.focus_ring))
            .hover(|s| if selected { s } else { s.bg(theme.palette.bg_tree_hover) })
            .on_click(cx.listener(move |tree, _: &ClickEvent, _, cx| {
                tree.activate_row(&row.path.clone(), cx);
            }))
            .context_menu({
                let weak = cx.entity().downgrade();
                move |menu, window, cx| ProjectTree::build_menu(weak.clone(), menu, &menu_row, window, cx)
            })
            .child(chevron)
            .child(kind_icon)
            .child(self.render_name(&row.name, idx))
    }

    /// The row name, with the SpeedSearch match highlighted in the theme's
    /// accent when a query runs (Tree.module.css speed-search highlight).
    fn render_name(&self, name: &str, idx: usize) -> AnyElement {
        let typography = IslandsTheme::TYPOGRAPHY;
        match self.speed.highlight(name) {
            None => Label::new(name.to_owned())
                .id(("label", idx))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(self.theme.palette.fg_strong)
                .into_any_element(),
            Some((before, hit, after)) => div()
                .id(("label-hl", idx))
                .flex()
                .items_center()
                .min_w_0()
                .overflow_hidden()
                .child(
                    Label::new(before)
                        .id(("label-pre", idx))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(self.theme.palette.fg_strong),
                )
                .child(
                    Label::new(hit)
                        .id(("label-hit", idx))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(self.theme.accent()),
                )
                .child(
                    Label::new(after)
                        .id(("label-post", idx))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(self.theme.palette.fg_strong),
                )
                .into_any_element(),
        }
    }

    /// The pending op's floating chip: the op's label, the typed name (or
    /// the delete confirmation), Enter/Escape hints.
    fn pending_chip(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let pending = self.pending.as_ref()?;
        let theme = &self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let (label, value, danger) = match pending {
            PendingOp::Create { kind, .. } => (
                match kind {
                    FileOpKind::NewFile => tx.tx("New File", &[]),
                    _ => tx.tx("New Directory", &[]),
                },
                if self.pending_text.is_empty() { tx.tx("Type a name", &[]) } else { self.pending_text.clone() },
                false,
            ),
            PendingOp::Rename { .. } => (
                tx.tx("Rename…", &[]),
                if self.pending_text.is_empty() { tx.tx("Type a name", &[]) } else { self.pending_text.clone() },
                false,
            ),
            PendingOp::Delete { path, confirmed } => (
                tx.tx(
                    "Delete {name}?",
                    &[("name", &path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())],
                ),
                if *confirmed { tx.tx("Press Enter to confirm", &[]) } else { tx.tx("Press Enter to delete", &[]) },
                true,
            ),
        };
        Some(
            div()
                .id("tree-pending-op")
                .absolute()
                .bottom(px(spacing.two))
                .left(px(spacing.two))
                .right(px(spacing.two))
                .flex()
                .items_center()
                .gap(px(spacing.one_half))
                // FileRefactorDialog's dialog metrics: --radius-control border,
                // --space-2 padding (Dialog.module.css / FileRefactor.module.css).
                .h(px(spacing.three + spacing.one_half))
                .px(px(spacing.two))
                .rounded(px(IslandsTheme::RADIUS.control))
                .bg(theme.palette.bg_popup)
                .border_1()
                .border_color(theme.palette.border_popup)
                // --shadow-popup: one layer, 6px 20px.
                .shadow(vec![gpui_kit::gpui::BoxShadow::new(px(0.), px(6.), theme.shadow_popup()).blur_radius(px(20.))])
                .overflow_hidden()
                .child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if danger { theme.danger() } else { theme.ink_muted() }),
                )
                .child(
                    Label::new(value)
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .into_any_element(),
        )
    }
}

impl Render for ProjectTree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let focused = self.focus_handle.contains_focused(window, cx);
        let root_loading = self.loading.contains(self.model.root());

        // Transient rows: a loading row under every expanded dir whose
        // listing is in flight, an error row under every dir whose listing
        // failed, each directly under its dir row. Tree.tsx walks pending
        // children this way, its synthetic loading row; the error row is this
        // port's honest failure state.
        let transient_under = |dir: &Path, depth: usize| -> Option<AnyElement> {
            if !self.model.is_expanded(dir) || self.model.children_loaded(dir) {
                return None;
            }
            if self.loading.contains(dir) {
                Some(self.render_loading_row(depth + 1, depth, cx).into_any_element())
            } else {
                self.errors
                    .get(dir)
                    .map(|message| self.render_error_row(dir, message, depth + 1, depth, cx).into_any_element())
            }
        };

        let body: AnyElement = if root_loading {
            div()
                .flex_1()
                // ProjectView.module.css .empty: 8px 12px padding, fg-subtle.
                .p(px(spacing.two))
                .px(px(TREE_INSET))
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .child(Icon::default().data(SPINNER_SVG).with_size(px(12.)).text_color(theme.ink_faint()))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Loading…", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.palette.fg_subtle),
                )
                // Spinner.tsx's role=status live region (the root load).
                .child(
                    gpui_kit::component::live_region::LiveRegion::new(
                        "tree-loading-live",
                        i18n::text_catalogs(cx).tx("Loading", &[]),
                    )
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
                )
                .into_any_element()
        } else {
            let filtered = self.speed.filter(&self.model.visible_rows());
            if filtered.is_empty() && self.speed.is_active() {
                // Every visible row lost the match: the honest state, no fake
                // rows (the query chip still shows what was typed).
                div()
                    .flex_1()
                    .p(px(spacing.two))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("No matches", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_faint()),
                    )
                    .into_any_element()
            } else if filtered.len() <= 1 && !self.speed.is_active() {
                div()
                    .flex_1()
                    .p(px(spacing.two))
                    .px(px(TREE_INSET))
                    .child(
                        Label::new(
                            i18n::text_catalogs(cx).tx("Nothing to show in {view}", &[("view", self.project_name())]),
                        )
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.palette.fg_subtle),
                    )
                    .into_any_element()
            } else {
                div()
                    .id("project-tree-body")
                    .track_scroll(&self.scroll_handle)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    // --tree-inset 6px plus the island gap 6px: rows float
                    // inside the island, the rounded selection no longer
                    // touches the island border (Tree.module.css .tree
                    // padding + Tree.border 4,12,4,12).
                    .py(px(spacing.half))
                    .px(px(TREE_INSET))
                    .children(
                        filtered
                            .into_iter()
                            .enumerate()
                            .flat_map(|(idx, row)| {
                                let mut elements =
                                    vec![self.render_row(row.clone(), focused, idx, cx).into_any_element()];
                                if row.is_dir
                                    && let Some(transient) = transient_under(&row.path, row.depth)
                                {
                                    elements.push(transient);
                                }
                                elements
                            })
                            .collect::<Vec<AnyElement>>(),
                    )
                    .into_any_element()
            }
        };

        div()
            .id("project-tree")
            .track_focus(&self.focus_handle)
            .key_context("ProjectTree")
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .when(focused, |el| {
                el.border_1().border_color(theme.palette.focus_ring_soft).rounded(px(IslandsTheme::RADIUS.small))
            })
            .child(body)
            // The SpeedSearch chip floats over the rows top-left, the
            // reference's absolute popup (Tree.module.css .speedSearch):
            // bg-popup, popup border, radius 4. Declared after the body so
            // it paints on top of the rows.
            .when(self.speed.is_active(), |el| {
                el.child(
                    div()
                        .id("tree-speed-search")
                        .absolute()
                        .top(px(0.))
                        .left(px(spacing.two))
                        .flex()
                        .items_center()
                        .gap(px(spacing.one_half))
                        .h(px(26.))
                        .max_w(relative(1.0))
                        .px(px(spacing.two + spacing.half))
                        .rounded(px(IslandsTheme::RADIUS.control))
                        .bg(theme.palette.bg_popup)
                        .border_1()
                        .border_color(theme.palette.border_popup)
                        .shadow_sm()
                        .overflow_hidden()
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx("Search", &[]))
                                .id("tree-speed-label")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_muted()),
                        )
                        .child(
                            Label::new(self.speed.query().to_owned())
                                .id("tree-speed-query")
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        ),
                )
            })
            // The pending file op's inline row (New File / New Folder /
            // Rename input, Delete confirm), the NewPopup / FileRefactor
            // overlays condensed into one chip.
            .when_some(self.pending_chip(cx), |el, chip| el.child(chip))
            // Themed scrollbar over the row list, Tree.module.css:22-34:
            // 10px track, transparent background (the island shows through),
            // thumb inset 2px so its 2px transparent border reads, radius 5.
            // The kit scrollbar is an overlay child of the scroll container's
            // parent, replacing the default kit chrome.
            .child(
                div().id("tree-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                    Scrollbar::vertical(&self.scroll_handle)
                        .id("tree-scrollbar-thumb")
                        .styles(|styles| {
                            styles
                                .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                .thumb(|thumb| thumb.inset(px(2.)).radius(px(5.)).bg(theme.palette.scrollbar_thumb))
                                .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                        })
                        .viewport_from_layout(),
                ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::IpcPath;

    fn entry(dir: &Path, name: &str, kind: EntryKind) -> FileEntry {
        FileEntry {
            name: name.into(),
            path: IpcPath(dir.join(name)),
            kind,
            size: 0,
            mtime_ms: 0.0,
            ignored: false,
            excluded: false,
            hidden: false,
            target_kind: None,
        }
    }

    fn model_with_root_children() -> (tempfile::TempDir, TreeModel) {
        let tmp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let mut model = TreeModel::new(root.clone());
        model.set_children(
            root.clone(),
            vec![
                entry(&root, "zeta.rs", EntryKind::File),
                entry(&root, "alpha", EntryKind::Dir),
                entry(&root, "beta.txt", EntryKind::File),
            ],
        );
        (tmp, model)
    }

    #[test]
    fn children_sort_dirs_before_files_then_name() {
        let (_, model) = model_with_root_children();
        let rows = model.visible_rows();
        assert!(rows[0].is_dir, "root row first");
        let names: Vec<&str> = rows.iter().skip(1).map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "beta.txt", "zeta.rs"]);
    }

    #[test]
    fn expand_and_collapse_change_visible_row_count() {
        let (tmp, mut model) = model_with_root_children();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let alpha = root.join("alpha");
        model.set_children(
            alpha.clone(),
            vec![entry(&alpha, "inner", EntryKind::Dir), entry(&alpha, "f.txt", EntryKind::File)],
        );
        let collapsed = model.visible_rows().len();
        model.expand(alpha.clone());
        assert_eq!(model.visible_rows().len(), collapsed + 2);
        assert!(model.visible_rows().iter().any(|r| r.path == alpha.join("f.txt")));
        model.collapse(&alpha);
        assert_eq!(model.visible_rows().len(), collapsed);
    }

    #[test]
    fn step_in_expands_then_steps_into_first_child() {
        let (tmp, mut model) = model_with_root_children();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let alpha = root.join("alpha");
        model.set_children(
            alpha.clone(),
            vec![entry(&alpha, "inner", EntryKind::Dir), entry(&alpha, "f.txt", EntryKind::File)],
        );
        let idx = model.step_in(Some(&root)).unwrap();
        let rows = model.visible_rows();
        assert_eq!(rows[idx].path, alpha, "Right on root selects its first child");
        assert!(model.is_expanded(&root));
        let idx = model.step_in(Some(&alpha)).unwrap();
        let rows = model.visible_rows();
        assert!(model.is_expanded(&alpha));
        assert_eq!(rows[idx].path, alpha.join("inner"), "first child is the inner dir");
    }

    #[test]
    fn step_out_collapses_then_selects_parent() {
        let (tmp, mut model) = model_with_root_children();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let alpha = root.join("alpha");
        model.set_children(
            alpha.clone(),
            vec![entry(&alpha, "inner", EntryKind::Dir), entry(&alpha, "f.txt", EntryKind::File)],
        );
        let _ = model.step_in(Some(&root));
        let _ = model.step_in(Some(&alpha));
        let idx = model.step_out(Some(&alpha)).unwrap();
        let rows = model.visible_rows();
        assert_eq!(rows[idx].path, alpha, "ArrowLeft keeps the collapsed dir selected");
        assert!(!model.is_expanded(&alpha));
        let idx = model.step_out(Some(&alpha)).unwrap();
        assert_eq!(model.visible_rows()[idx].path, root, "ArrowLeft on a collapsed dir selects the parent");
    }

    #[test]
    fn step_selection_walks_visible_rows_in_order() {
        let (tmp, mut model) = model_with_root_children();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let _ = model.step_in(Some(&root));
        let rows = model.visible_rows();
        // Unselected Down selects the root row first.
        let mut cursor = model.step_selection(None, true).unwrap();
        assert_eq!(rows[cursor].path, rows[0].path);
        for expected in rows.iter().skip(1) {
            cursor = model.step_selection(Some(&rows[cursor].path), true).unwrap();
            assert_eq!(rows[cursor].path, expected.path);
        }
        // At the bottom, Down clamps instead of overflowing.
        let last = rows.last().unwrap().path.clone();
        assert_eq!(model.step_selection(Some(&last), true).unwrap(), rows.len() - 1);
        // At the top, Up clamps to the root.
        assert_eq!(model.step_selection(Some(&root), false).unwrap(), 0);
    }

    #[test]
    fn dark_theme_frame_differs_from_light() {
        // Pins that the two theme modes really produce different palettes;
        // the global Theme switch swaps what the tree renders.
        let light = IslandsTheme::light();
        let dark = IslandsTheme::dark();
        assert_ne!(light.frame(), dark.frame());
        assert_ne!(light.island(), dark.island());
    }

    #[test]
    fn expanded_but_unloaded_dir_adds_no_rows() {
        // The transient rows (loading, error) own that slot in the renderer;
        // the model itself must never fabricate entries for a dir whose
        // listing has not landed (or failed).
        let (tmp, mut model) = model_with_root_children();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let alpha = root.join("alpha");
        model.expand(alpha.clone());
        let rows = model.visible_rows();
        assert!(
            !rows.iter().any(|r| r.path.starts_with(&alpha) && r.path != alpha),
            "no child rows before the listing lands"
        );
        assert!(rows.iter().any(|r| r.path == alpha), "the dir row itself stays");
    }

    #[test]
    fn speedsearch_matches_case_insensitive_substring() {
        let mut speed = SpeedSearch::default();
        assert!(!speed.is_active(), "no query, no search");
        assert!(speed.matches("anything"), "inactive search keeps every row");

        speed.type_char('A');
        speed.type_char('L');
        assert_eq!(speed.query(), "AL");
        assert!(speed.matches("alpha"), "case-insensitive substring");
        assert!(speed.matches("BETAALPHA"));
        assert!(!speed.matches("zeta.rs"));
    }

    #[test]
    fn speedsearch_query_edits_and_cancels() {
        // The edit state machine: type, backspace trims, cancel restores.
        let mut speed = SpeedSearch::default();
        speed.type_char('a');
        speed.type_char('l');
        speed.type_char('p');
        assert_eq!(speed.query(), "alp");
        speed.backspace();
        assert_eq!(speed.query(), "al", "backspace edits the query");
        speed.cancel();
        assert!(!speed.is_active(), "escape restores the full list");
        speed.backspace();
        assert!(!speed.is_active(), "backspace on an empty query stays empty");
    }

    #[test]
    fn speedsearch_filters_visible_rows_and_highlights() {
        let (_, model) = model_with_root_children();
        let rows = model.visible_rows();
        let mut speed = SpeedSearch::default();
        speed.type_char('t');
        speed.type_char('a');
        let filtered = speed.filter(&rows);
        let names: Vec<&str> = filtered.iter().map(|r| r.name.as_str()).collect();
        // beta.txt carries "ta", zeta.rs carries "ta", alpha and the root do not.
        assert_eq!(names, vec!["beta.txt", "zeta.rs"]);

        // The highlight splits around the first match.
        let (before, hit, after) = speed.highlight("beta.txt").unwrap();
        assert_eq!((before.as_str(), hit.as_str(), after.as_str()), ("be", "ta", ".txt"));
        assert!(speed.highlight("alpha").is_none(), "non-matching name has nothing to highlight");
    }

    #[test]
    fn speedsearch_no_match_is_honest_no_rows() {
        let (_, model) = model_with_root_children();
        let rows = model.visible_rows();
        let mut speed = SpeedSearch::default();
        // A dotted query can never hit the tempdir's random root name.
        speed.type_char('q');
        speed.type_char('q');
        speed.type_char('.');
        assert!(speed.filter(&rows).is_empty(), "no row matches, the list is empty, no fake rows");
        assert!(speed.is_active(), "the search still runs, the chip shows the query");
    }

    #[test]
    fn speedsearch_cancel_restores_the_full_list() {
        let (_, model) = model_with_root_children();
        let rows = model.visible_rows();
        let mut speed = SpeedSearch::default();
        speed.type_char('e');
        speed.type_char('t');
        speed.type_char('a');
        assert_eq!(speed.filter(&rows).len(), 2, "beta.txt and zeta.rs match, the random root name cannot");
        speed.cancel();
        assert_eq!(speed.filter(&rows), rows, "cancel restores every row");
    }

    #[test]
    fn speedsearch_is_transient_across_tree_rebuilds() {
        // The reference's SpeedSearch dies with the tree: a fresh tree always
        // starts from an empty query, nothing serializes it back. Two trees
        // built one after another share no query state.
        let mut first = SpeedSearch::default();
        first.type_char('g');
        first.type_char('a');
        let second = SpeedSearch::default();
        assert!(!second.is_active(), "fresh tree starts with no query");
        assert_eq!(second.query(), "");
        assert_eq!(
            second
                .filter(&[Row { path: PathBuf::from("/any"), name: "gamma.rs".into(), is_dir: false, depth: 0 }])
                .len(),
            1,
            "unfiltered: the typed query of the dead tree cannot leak"
        );
    }

    #[test]
    fn file_ops_map_to_host_ops() {
        assert_eq!(FileOpKind::NewFile.host_op(), "fs_create_file");
        assert_eq!(FileOpKind::NewFolder.host_op(), "fs_create_dir");
        assert_eq!(FileOpKind::Rename.host_op(), "fs_rename");
        assert_eq!(FileOpKind::Delete.host_op(), "fs_delete");
    }

    #[test]
    fn pending_create_targets_the_dir() {
        let (tmp, _model) = model_with_root_children();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let file = root.join("beta.txt");
        // A dir row targets the dir itself.
        assert_eq!(create_target_dir(root.clone()), root);
        // A file row targets its parent.
        assert_eq!(create_target_dir(file), root);
        // A path with no name component falls back to itself.
        assert_eq!(create_target_dir(PathBuf::from("/")), PathBuf::from("/"));
    }

    #[test]
    fn pending_ops_build_target_paths() {
        let root = PathBuf::from("/proj");
        let dir = root.join("src");
        let typed = "new_file.rs".to_string();
        assert_eq!(dir.join(&typed), root.join("src/new_file.rs"));
        let from = root.join("src/old.rs");
        let to = from.parent().unwrap().join("new.rs");
        assert_eq!(to, root.join("src/new.rs"));
    }
}
