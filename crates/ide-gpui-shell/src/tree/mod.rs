//! Project tree tool window, GPUI port of `src/features/project-tree` (Project view)
//! inside a single spike island. Behavior mirrors the React tree (`src/ui/Tree.tsx`
//! key handling, model.ts dirs-first natural order): lazy expansion through
//! the project's exclude globs, single selection, keyboard navigation.

use crate::theme::IslandsTheme;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::Anchor;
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
use std::sync::Arc;

/// The tree's listing: the fs_read_dir op, the same command the TS
/// project-tree uses (project-tree/fs.ts:31, store.ts:776). VERIFY-1 ruling:
/// parity rides the op's exclude-glob anchoring and watcher read-through,
/// not HostHandle::list_dir's legacy semantics.
async fn list_dir(host: &ide_host::Host, path: PathBuf) -> ide_core::IdeResult<Vec<ide_vfs::FileEntry>> {
    ide_host::ops::fs::fs_read_dir(host, WindowRegistry::MAIN, path).await
}

/// The pane switcher's modes (store.ts:126-134 BuiltinViewMode). Unity and
/// Unreal panes exist only in projects of that engine; "scope" shows a
/// named user scope (Settings › Scopes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Unity,
    Unreal,
    Project,
    ProjectFiles,
    OpenFiles,
    ChangedFiles,
    Scratches,
    Scope(String),
}

impl ViewMode {
    /// The title's label (useProjectTitleMenu's label): the active mode's
    /// VIEW_MODES label, the scope's name, or the "Project" fallback.
    pub(crate) fn label(&self, tx: &ide_gpui::platform::i18n::TextCatalogs) -> String {
        match self {
            ViewMode::Scope(name) => name.clone(),
            ViewMode::Unity => tx.tx("Unity", &[]),
            ViewMode::Unreal => tx.tx("Unreal", &[]),
            ViewMode::Project => tx.tx("Project", &[]),
            ViewMode::ProjectFiles => tx.tx("Project Files", &[]),
            ViewMode::OpenFiles => tx.tx("Open Files", &[]),
            ViewMode::ChangedFiles => tx.tx("All Changed Files", &[]),
            ViewMode::Scratches => tx.tx("Scratches and Consoles", &[]),
        }
    }

    /// VIEW_MODES (store.ts:139-146): the builtin rows in menu order, with
    /// the engine panes filtered by availability (HeaderActions.tsx:31).
    fn builtin_rows(unity: bool, unreal: bool) -> Vec<(Self, &'static str)> {
        let mut rows = Vec::new();
        if unity {
            rows.push((Self::Unity, "Unity"));
        }
        if unreal {
            rows.push((Self::Unreal, "Unreal"));
        }
        rows.extend([
            (Self::Project, "Project"),
            (Self::ProjectFiles, "Project Files"),
            (Self::OpenFiles, "Open Files"),
            (Self::ChangedFiles, "All Changed Files"),
            (Self::Scratches, "Scratches and Consoles"),
        ]);
        rows
    }

    /// isFilteredMode (store.ts:148): the mode lists just some files,
    /// expanded as they appear.
    pub fn is_filtered(&self) -> bool {
        matches!(self, Self::OpenFiles | Self::ChangedFiles | Self::Scope(_))
    }
}

/// The flat file list of a filtered pane (buildPathsModel roots=the project
/// root): every ancestor dir between root and file, expanded by default.
fn paths_rows(root: &Path, root_name: &str, paths: &[PathBuf]) -> Vec<Row> {
    let mut rows = vec![Row {
        path: root.to_path_buf(),
        name: root_name.to_string(),
        is_dir: true,
        depth: 0,
        size: 0,
        mtime_ms: 0.,
    }];
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    for path in paths {
        if path == root {
            continue;
        }
        let mut cur = path.parent().map(Path::to_path_buf);
        while let Some(dir) = cur.filter(|d| *d != root && d.starts_with(root)) {
            if !dirs.contains(&dir) {
                dirs.push(dir.clone());
            }
            cur = dir.parent().map(Path::to_path_buf);
        }
        files.push(path.clone());
    }
    dirs.sort();
    files.sort();
    let depth_of = |p: &Path| p.strip_prefix(root).map(|rel| rel.components().count()).unwrap_or(1);
    for dir in dirs {
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let depth = depth_of(&dir);
        rows.push(Row { path: dir, name, is_dir: true, depth, size: 0, mtime_ms: 0. });
    }
    for file in files {
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let depth = depth_of(&file);
        rows.push(Row { path: file, name, is_dir: false, depth, size: 0, mtime_ms: 0. });
    }
    rows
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

/// ProjectView.tsx FILE_SIZE_UNITS: one decimal above B, values that round
/// to 1024 promoted so the next unit starts cleanly.
const FILE_SIZE_UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

fn format_file_size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = 0;
    while unit < FILE_SIZE_UNITS.len() - 1 && (value * 10.0).round() / 10.0 >= 1024.0 {
        value /= 1024.0;
        unit += 1;
    }
    let shown = if unit == 0 { format!("{value}") } else { format!("{:.1}", value) };
    format!("{shown} {}", FILE_SIZE_UNITS[unit])
}

/// ProjectView.tsx formatFileDetails: "<modified>, <size>" for a file the
/// listing carries a modification time for, else just the size. The date is
/// the ISO day of dateFormat.ts's numeric shape (the locale month names are
/// out of scope here, as in welcome's format_day).
fn format_file_details(size: u64, mtime_ms: f64) -> String {
    let text = format_file_size(size);
    if mtime_ms <= 0.0 {
        return text;
    }
    let days = (mtime_ms / 86_400_000.0) as i64;
    let date = format_day(days);
    format!("{date}, {text}")
}

fn format_day(days: i64) -> String {
    // Days since epoch to Y-M-D, the civil-from-days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y}-{m:02}-{d:02}")
}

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

/// Locate (HeaderActions.tsx icon "locate"), lucide crosshair: the Select
/// Opened File button.
const LOCATE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="22" x2="18" y1="12" y2="12"/><line x1="6" x2="2" y1="12" y2="12"/><line x1="12" x2="12" y1="6" y2="2"/><line x1="12" x2="12" y1="22" y2="18"/></svg>"#;

/// lucide chevrons-down-up: Expand Selected (expand-all).
const EXPAND_ALL_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m7 20 5-5 5 5"/><path d="m7 4 5 5 5-5"/></svg>"#;

/// lucide chevrons-up-up: Collapse All (collapse-all).
const COLLAPSE_ALL_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m17 20-5-5-5 5"/><path d="m17 4-5 5-5-5"/></svg>"#;

/// lucide library: the External Libraries section node (index.ts icon
/// "library"), like every tree glyph embedded as SVG data.
const LIBRARY_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m16 6 4 14"/><path d="M12 6v14"/><path d="M8 8v12"/><path d="M4 4v16"/></svg>"#;

/// A dir row is a directory entry, a symlink to one counts too (`folderKind.ts`).
pub fn is_dir_entry(entry: &FileEntry) -> bool {
    match entry.kind {
        EntryKind::Dir => true,
        EntryKind::Symlink => entry.target_kind == Some(EntryKind::Dir),
        EntryKind::File => false,
    }
}

/// One visible row after expansion and sorting. `size` / `mtime_ms` come
/// from the listing (FileEntry); the File Details option only gates their
/// display, so the data rides along whether the option is on or not.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub depth: usize,
    pub size: u64,
    pub mtime_ms: f64,
}

/// Pure tree model: cached listings, expanded set, visible-row math. Window-free
/// so ordering and keyboard logic test without a GPUI context.
///
/// Marker path of the External Libraries section (librariesRoot's
/// `externalLibraries` id, index.ts:192; pseudo-path so it never collides
/// with a real file).
pub const LIBRARIES_SECTION: &str = "/!externalLibraries";

/// The section's pseudo-path for one group.
fn library_group_path(index: usize) -> PathBuf {
    PathBuf::from(format!("{LIBRARIES_SECTION}/{index}"))
}

#[derive(Debug, Default)]
pub struct TreeModel {
    root: PathBuf,
    expanded: HashSet<PathBuf>,
    /// Children per dir already listed; `None`-less: absent key = not loaded yet.
    children: HashMap<PathBuf, Vec<FileEntry>>,
    /// External Libraries (libraries/index.ts): the shown groups; when
    /// non-empty the rows gain the section below the project root.
    libraries: crate::libraries::LibraryState,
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

    /// The entry name's extension, model.ts extensionOf: the text after
    /// the last dot, but a leading dot (index 0) means no extension.
    fn extension_of(name: &str) -> &str {
        match name.rfind('.') {
            Some(dot) if dot > 0 => &name[dot + 1..],
            _ => "",
        }
    }

    /// model.ts sortEntries: dirs first under foldersFirst, then the
    /// SortKey rule, ties by name. Type compares extensions (Intl.Collator
    /// in the TS; the port's name ordering is byte-ord today, so the
    /// extension compare is too - a locale-aware collator would change
    /// both, that lands as one switch). Modified sorts mtime descending
    /// (0.0 for missing), ties by name.
    fn sort_entries(entries: &mut [FileEntry], folders_first: bool, sort_by: SortKey) {
        entries.sort_by(|a, b| {
            if folders_first {
                let d = is_dir_entry(b).cmp(&is_dir_entry(a));
                if d != std::cmp::Ordering::Equal {
                    return d;
                }
            }
            match sort_by {
                SortKey::Type => {
                    Self::extension_of(&a.name).cmp(Self::extension_of(&b.name)).then_with(|| a.name.cmp(&b.name))
                }
                SortKey::Modified => {
                    let m = b.mtime_ms.partial_cmp(&a.mtime_ms).unwrap_or(std::cmp::Ordering::Equal);
                    m.then_with(|| a.name.cmp(&b.name))
                }
                SortKey::Name => a.name.cmp(&b.name),
            }
        });
    }

    pub fn set_children(&mut self, dir: PathBuf, mut entries: Vec<FileEntry>) {
        // `isVisible` default (model.ts): entries whose name matches the
        // ignored-files list never render. Git-ignored but not name-matched
        // entries stay visible; the reference has no dimming port yet.
        let ignored = ide_core::ignored::IgnoredNames::new(
            &ide_core::ignored::DEFAULT_IGNORED_NAMES.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        );
        entries.retain(|e| !ignored.is_ignored_name(&e.name));
        // The vfs listing order is dirs first + name; the model enforces it
        // so the default view needs no re-sort (model.ts visibleEntries'
        // foldersFirst+name fast path).
        Self::sort_entries(&mut entries, true, SortKey::Name);
        self.children.insert(dir, entries);
    }

    /// set_children with the caller's options (model.ts visibleEntries):
    /// any non-default sort key re-sorts the cached listing.
    pub fn set_children_sorted(
        &mut self,
        dir: PathBuf,
        entries: Vec<FileEntry>,
        folders_first: bool,
        sort_by: SortKey,
    ) {
        self.set_children(dir.clone(), entries);
        self.resort_children(&dir, folders_first, sort_by);
    }

    /// The cached dirs (set_sort_by's re-sort scope).
    pub fn children_paths(&self) -> Vec<PathBuf> {
        self.children.keys().cloned().collect()
    }

    /// Re-sort one dir's cached children under the current options.
    pub fn resort_children(&mut self, dir: &Path, folders_first: bool, sort_by: SortKey) {
        if let Some(entries) = self.children.get_mut(dir) {
            Self::sort_entries(entries, folders_first, sort_by);
        }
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

    /// Collapse All (store.ts collapseAll): empty expansion set.
    pub fn collapse_all(&mut self) {
        self.expanded.clear();
    }

    /// Whether `path` belongs to the External Libraries section (a group
    /// pseudo-path or one of its roots / entries).
    pub fn in_libraries(&self, path: &Path) -> bool {
        path.starts_with(LIBRARIES_SECTION)
    }

    /// revealPath's expandParents (selectIn.ts / actions.ts): every ancestor
    /// of `path` below the root, deepest last, so the walk can expand them
    /// down to the row itself.
    pub fn ancestors_of(&self, path: &Path) -> Vec<PathBuf> {
        let mut chain = Vec::new();
        let mut cur = path.parent().map(Path::to_path_buf);
        while let Some(dir) = cur
            && dir.starts_with(&self.root)
            && dir != self.root
        {
            chain.push(dir.clone());
            cur = dir.parent().map(Path::to_path_buf);
        }
        chain.reverse();
        chain
    }

    /// The dirs to expand for Expand Selected (store.ts expandSelected's BFS
    /// roots): the selected row when it is a dir, else nothing.
    pub fn expansion_roots(&self, selected: Option<&Path>) -> Vec<PathBuf> {
        selected
            .filter(|p| self.children.contains_key(*p) || p == &self.root)
            .map(|p| vec![p.to_path_buf()])
            .unwrap_or_default()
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
        let mut rows =
            vec![Row { path: self.root.clone(), name: root_name, is_dir: true, depth: 0, size: 0, mtime_ms: 0. }];
        fn walk(model: &TreeModel, dir: &Path, depth: usize, rows: &mut Vec<Row>) {
            let Some(entries) = model.children.get(dir) else { return };
            for entry in entries {
                let is_dir = is_dir_entry(entry);
                rows.push(Row {
                    path: entry.path.as_ref().to_path_buf(),
                    name: entry.name.clone(),
                    is_dir,
                    depth,
                    size: entry.size,
                    mtime_ms: entry.mtime_ms,
                });
                if is_dir && model.expanded.contains(entry.path.as_ref()) {
                    walk(model, entry.path.as_ref(), depth + 1, rows);
                }
            }
        }
        walk(self, &self.root, 1, &mut rows);
        self.push_library_rows(&mut rows);
        rows
    }

    /// The External Libraries rows below the project rows (index.ts:189
    /// librariesRoot: the section node, its groups, each group's roots).
    /// Group and root paths come back out later by index / prefix.
    fn push_library_rows(&self, rows: &mut Vec<Row>) {
        if self.libraries.is_empty() {
            return;
        }
        rows.push(Row {
            path: PathBuf::from(LIBRARIES_SECTION),
            name: "External Libraries".to_string(),
            is_dir: true,
            depth: 0,
            size: 0,
            mtime_ms: 0.,
        });
        if !self.expanded.contains(Path::new(LIBRARIES_SECTION)) {
            return;
        }
        for (index, group) in crate::libraries::sorted_groups(self.libraries.groups()).iter().enumerate() {
            let group_path = library_group_path(index);
            rows.push(Row {
                path: group_path.clone(),
                name: crate::libraries::LibraryState::group_label(group),
                is_dir: true,
                depth: 1,
                size: 0,
                mtime_ms: 0.,
            });
            if !self.expanded.contains(&group_path) {
                continue;
            }
            for root in &group.roots {
                rows.push(Row {
                    path: root.path.as_ref().to_path_buf(),
                    name: root.name.clone(),
                    is_dir: true,
                    depth: 2,
                    size: 0,
                    mtime_ms: 0.,
                });
                if self.expanded.contains(root.path.as_ref()) {
                    self.walk_library_children(root.path.as_ref(), 3, rows);
                }
            }
        }
    }

    /// A library root's listed children (the same children cache the
    /// project rows use; archive roots list through the vfs's
    /// `<archive>!/<entry>` paths).
    fn walk_library_children(&self, dir: &Path, depth: usize, rows: &mut Vec<Row>) {
        let Some(entries) = self.children.get(dir) else { return };
        for entry in entries {
            let is_dir = is_dir_entry(entry);
            rows.push(Row {
                path: entry.path.as_ref().to_path_buf(),
                name: entry.name.clone(),
                is_dir,
                depth,
                size: entry.size,
                mtime_ms: entry.mtime_ms,
            });
            if is_dir && self.expanded.contains(entry.path.as_ref()) {
                self.walk_library_children(entry.path.as_ref(), depth + 1, rows);
            }
        }
    }

    /// The library state, for the pane's refresh folding.
    pub fn libraries_mut(&mut self) -> &mut crate::libraries::LibraryState {
        &mut self.libraries
    }

    pub fn libraries(&self) -> &crate::libraries::LibraryState {
        &self.libraries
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

/// The project view's on/off options (HeaderActions.tsx's Option labels,
/// store.ts ViewOptions). Only the rows the tree can honor carry state here;
/// the rest render checked-off and inert with the port notice, matching the
/// inert-with-notice lane rule for absent ops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeOptions {
    pub show_hidden: bool,
    pub show_excluded: bool,
    pub show_root_paths: bool,
    pub show_file_details: bool,
    pub horizontal_scroll: bool,
    pub folders_first: bool,
    pub autoscroll_from_source: bool,
    pub autoscroll_to_source: bool,
    pub single_click_open: bool,
    pub single_click_expand: bool,
    pub preview_tab: bool,
    pub sort_by: SortKey,
}

/// store.ts SortKey (SORT_LABELS).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    #[default]
    Name,
    Type,
    Modified,
}

impl Default for TreeOptions {
    fn default() -> Self {
        // store.ts ViewOptions defaults, plus the reference's preview tab
        // default (editorSettings previewTab true).
        Self {
            show_hidden: false,
            show_excluded: false,
            show_root_paths: false,
            show_file_details: false,
            horizontal_scroll: false,
            folders_first: true,
            autoscroll_from_source: false,
            autoscroll_to_source: true,
            single_click_open: false,
            single_click_expand: true,
            preview_tab: true,
            sort_by: SortKey::Name,
        }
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
    /// The view options the header's ⋮ menu toggles (store.ts options).
    pub options: TreeOptions,
    /// The libraries refresh subscriptions (libraries/index.ts activate).
    _libs_fs: Option<ipc::Subscription>,
    _libs_roots: Option<ipc::Subscription>,
    /// The refresh wake task: debounce + refresh.
    _libs_wake: Option<gpui_kit::gpui::Task<()>>,
    /// The refresh sequence (index.ts `seq`); stale callbacks drop.
    libs_seq: u64,
    /// The in-flight refresh's request id, for cancel_request.
    libs_request: Option<ide_core::RequestId>,
    /// The refresh drain task folding batches and the final result.
    libs_drain: Option<gpui_kit::gpui::Task<()>>,
    /// The pane switcher's active mode (store.ts mode); the engine panes
    /// stay available only in engine projects (HeaderActions.tsx:31).
    pub mode: ViewMode,
    /// Whether the project is a Unity / Unreal project (ProjectInfo.unity /
    /// .unreal), for the pane menu's availability filter.
    pub unity: bool,
    pub unreal: bool,
    /// The files of the filtered panes (store.ts openFiles / changedFiles /
    /// scopeFiles), fed by the shell; Scratches lists the host's scratch dir.
    open_files: Vec<PathBuf>,
    changed_files: Vec<PathBuf>,
    /// The scope pane's files, from the scope pattern match.
    scope_files: Vec<PathBuf>,
    /// The user scopes (Settings › Scopes, scopes.ts userScopes): name and
    /// pattern, appended to the pane menu after a separator. The shell feeds
    /// them (a settings read is not free at menu build).
    user_scopes: Vec<(String, String)>,
    /// The project's `projectStructure` settings (markDirectory.ts
    /// currentRoots' data): None until the shell loads them.
    project_structure: Option<ide_core::settings::ProjectStructureSettings>,
    scratch_rows: Vec<Row>,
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
    /// ContextMenu.ts's reveal label (fileManager.ts revealInFileManagerLabel,
    /// "Reveal" on macOS): open the OS file manager at the path. The shell
    /// owns the process spawn and the platform wording.
    RevealInFileManager(PathBuf),
    /// Find Usages of File (contextMenu.ts:372, actions.ts:621): the row's
    /// file symbol search into the Usages tool window.
    FindUsagesOfFile(PathBuf),
    /// An inert row was picked: the shell shows the port notice
    /// (absent op = inert + notice).
    NotImplemented(&'static str),
    /// File Color submenu pick (fileColor.ts setFileColor): the row's
    /// own scope colour, None clearing it. The shell owns the settings
    /// write; `dir` carries the row kind like TS's `dir` argument.
    FileColorPick {
        path: PathBuf,
        dir: bool,
        color: Option<String>,
    },
    /// Delete's confirm modal request (operations.ts deleteSelection's
    /// confirmChecked): the shell opens the dialog over the pending
    /// Delete; the answer comes back through [`ProjectTree::`]
    /// delete_answered.
    DeleteConfirmRequested(PathBuf, bool),
    /// An action ran through the registry (execute_action); the shell owns
    /// the live context.
    RunAction(String),
    /// Find in Folder… (contextMenu.ts:373, actions.ts:599): the Find
    /// tool window scoped to the row's folder.
    FindInFolder(PathBuf),
    /// Local History: Show History (contextMenu.ts:437, actions.ts:610):
    /// the row's path in the Local History tab.
    ShowHistory(PathBuf),
    /// Open in Terminal (contextMenu.ts:402, actions.ts:588): the
    /// terminal tool window on the row's folder.
    OpenInTerminal(PathBuf),
    /// Open in Associated Application (contextMenu.ts:396,
    /// actions.ts:579): the OS opener on the row's file.
    OpenWithAssociatedApp(PathBuf),
    /// Mark File as › Excluded / Cancel Exclusion pick (markDirectory.ts
    /// markFileMenu over markDirectories): `excluded` true marks the file,
    /// false unmarks it. The shell owns the `projectStructure.excluded`
    /// settings write.
    MarkFileExclusion {
        path: PathBuf,
        excluded: bool,
    },
    /// Select Opened File (HeaderActions.tsx:116, selectInProjectView): the
    /// active editor's file revealed in the tree. The header button drains
    /// through RunAction (project.selectOpenedFile); the shell supplies the
    /// active tab path there and calls [`ProjectTree::select_opened`].
    OptionChanged,
    /// Expand Selected finished (the tree expanded and listed everything
    /// reachable); the shell may steal focus per autoscrollToSource.
    ExpandSelectedDone,
}

/// markDirectory.ts markFileMenu's decision over one in-project file:
/// None when no structure is loaded or a containing folder is already
/// excluded (rootFor's kind excluded), Some(true) when the file itself is
/// excluded (Cancel Exclusion), Some(false) when not (Excluded). Reads the
/// user marks only (effectiveRoots minus detected roots); detected roots
/// are unknown tree-side, and the user-driven flows decide on marks.
pub fn file_exclusion_state_of(ps: Option<&ide_core::settings::ProjectStructureSettings>, rel: &str) -> Option<bool> {
    let ps = ps?;
    let rel = ide_workspace::roots::normalize(rel);
    if ps.excluded.iter().any(|p| ide_workspace::roots::normalize(p) == rel) {
        return Some(true);
    }
    // The file's innermost containing root (languageSettings.ts rootFor):
    // only excluded folders hide the menu; other roles stay markable.
    let excluded_parent = ps.excluded.iter().map(|p| ide_workspace::roots::normalize(p)).any(|root| {
        root.is_empty() || (rel != root && (rel.starts_with(&root) && rel.as_bytes().get(root.len()) == Some(&b'/')))
    });
    if excluded_parent {
        return None;
    }
    Some(false)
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
    /// ProjectInfo.unity/unreal: the engine panes exist only when set
    /// (useProjectTitleMenu's filter).
    pub unity: bool,
    pub unreal: bool,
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
            options: TreeOptions::default(),
            _libs_fs: None,
            _libs_roots: None,
            _libs_wake: None,
            libs_seq: 0,
            libs_request: None,
            libs_drain: None,
            mode: ViewMode::Project,
            unity: false,
            unreal: false,
            open_files: Vec::new(),
            changed_files: Vec::new(),
            scope_files: Vec::new(),
            user_scopes: Vec::new(),
            project_structure: None,
            scratch_rows: Vec::new(),
        };
        let root = tree.model.root().to_path_buf();
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|tree, cx| {
            tree.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        tree.fetch(root, cx);
        tree.listen_libraries(cx);
        tree.refresh_libraries(cx);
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

    /// fsChanged / projectRootsChanged drive the libraries refresh with a
    /// 500ms debounce (libraries/index.ts:381-391 MANIFEST_REFRESH_DELAY).
    fn listen_libraries(&mut self, cx: &mut Context<Self>) {
        // The uitest harness constructs the tree without the IPC globals;
        // without a host there are no events to hear either.
        if !cx.has_global::<ipc::EventBus>() {
            return;
        }
        let notify = Arc::new(tokio::sync::Notify::new());
        let fs_notify = notify.clone();
        let bus = cx.global::<ipc::EventBus>();
        self._libs_fs = Some(bus.subscribe(
            WindowRegistry::MAIN,
            "fsChanged",
            Arc::new(move |event: &ide_core::IdeEvent| {
                if let ide_core::IdeEvent::FsChanged { created, removed, .. } = event {
                    let mut changed: Vec<String> =
                        created.iter().chain(removed).map(|p| p.to_string_lossy().into_owned()).collect();
                    changed.dedup();
                    if crate::libraries::touches_manifest(&changed) {
                        fs_notify.notify_one();
                    }
                }
            }),
        ));
        let roots_notify = notify.clone();
        self._libs_roots = Some(bus.subscribe(
            WindowRegistry::MAIN,
            "projectRootsChanged",
            Arc::new(move |_: &ide_core::IdeEvent| roots_notify.notify_one()),
        ));
        self._libs_wake = Some(cx.spawn(async move |this, cx| {
            loop {
                notify.notified().await;
                // The reference's 500ms debounce before refresh.
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                let _ = this.update(cx, |tree, cx| tree.refresh_libraries(cx));
            }
        }));
    }

    /// refresh (libraries/index.ts:306): a new sequence, the previous
    /// request cancelled, the streamed batches and the final list folding
    /// into the library state. Runs on the host runtime like every listing.
    pub fn refresh_libraries(&mut self, cx: &mut Context<Self>) {
        self.libs_seq += 1;
        let seq = self.libs_seq;
        if let Some(prev) = self.libs_request.take() {
            ipc::host(cx).cancel_request(prev);
        }
        let request = ipc::next_request_id();
        self.libs_request = Some(request);
        enum LibMsg {
            Batch(Vec<ide_sdk::libraries::LibraryGroup>),
            Done(ide_core::IdeResult<Vec<ide_sdk::libraries::LibraryGroup>>),
        }
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<LibMsg>();
        let batch_tx = tx.clone();
        let channel = ide_host::ops::Channel::new(move |groups: Vec<ide_sdk::libraries::LibraryGroup>| {
            let _ = batch_tx.send(LibMsg::Batch(groups));
        });
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        runtime.spawn(async move {
            let result = ide_host::ops::sdk::sdk_project_libraries(&host, WindowRegistry::MAIN, request, channel).await;
            let _ = tx.send(LibMsg::Done(result));
        });
        self.libs_drain = Some(cx.spawn(async move |this, cx| {
            while let Some(msg) = rx.recv().await {
                let _ = this.update(cx, |tree, cx| {
                    if tree.libs_seq != seq {
                        return;
                    }
                    match msg {
                        LibMsg::Batch(groups) => tree.model.libraries_mut().on_batch(groups),
                        LibMsg::Done(Ok(groups)) => {
                            tree.model.libraries_mut().on_result(groups);
                            tree.libs_request = None;
                        }
                        LibMsg::Done(Err(_)) => tree.model.libraries_mut().on_error(),
                    }
                    cx.notify();
                });
            }
        }));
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

    /// The active view options, for tests and the header menu.
    pub fn options(&self) -> &TreeOptions {
        &self.options
    }

    /// One view option toggle (HeaderActions.tsx flipToggle): the honored
    /// rows flip live state, the rest stay inert and notify instead.
    /// Show Members / Show Scratches and Consoles / Compact Middle Packages
    /// have no backend in the port (no symbol outline rows, no scratches
    /// roots, no package-chain compaction in TreeModel), so they stay inert.
    pub fn toggle_option(&mut self, key: &str, cx: &mut Context<Self>) {
        match key {
            "foldersFirst" => self.options.folders_first = !self.options.folders_first,
            "autoscrollFromSource" => self.options.autoscroll_from_source = !self.options.autoscroll_from_source,
            "autoscrollToSource" => self.options.autoscroll_to_source = !self.options.autoscroll_to_source,
            "singleClickOpen" => self.options.single_click_open = !self.options.single_click_open,
            "singleClickExpand" => self.options.single_click_expand = !self.options.single_click_expand,
            "previewTab" => self.options.preview_tab = !self.options.preview_tab,
            "showHidden" => self.options.show_hidden = !self.options.show_hidden,
            "showExcluded" => self.options.show_excluded = !self.options.show_excluded,
            "showRootPaths" => self.options.show_root_paths = !self.options.show_root_paths,
            "showFileDetails" => self.options.show_file_details = !self.options.show_file_details,
            "horizontalScroll" => self.options.horizontal_scroll = !self.options.horizontal_scroll,
            _ => {
                cx.emit(ProjectTreeEvent::NotImplemented("view option"));
                return;
            }
        }
        cx.emit(ProjectTreeEvent::OptionChanged);
        cx.notify();
    }

    /// Sort By pick (HeaderActions.tsx SORT_LABELS run, model.ts
    /// visibleEntries): the cached children re-sort under the new key; the
    /// foldersFirst+name case keeps the listing order the vfs already
    /// returned, which is what the cached children hold.
    pub fn set_sort_by(&mut self, key: SortKey, cx: &mut Context<Self>) {
        self.options.sort_by = key;
        let (folders_first, sort_by) = (self.options.folders_first, self.options.sort_by);
        for dir in self.model.children_paths() {
            self.model.resort_children(&dir, folders_first, sort_by);
        }
        cx.emit(ProjectTreeEvent::OptionChanged);
        cx.notify();
    }

    /// The pane switcher rows (useProjectTitleMenu items): the builtin modes
    /// the project qualifies for, then the user scopes (HeaderActions.tsx
    /// :33-55). Plugin panes (projectViewPanes) have no contribution surface
    /// in the port, so none append; the gap rides the absent pane registry.
    pub fn pane_menu_rows(&self) -> Vec<(ViewMode, String)> {
        ViewMode::builtin_rows(self.unity, self.unreal)
            .into_iter()
            .map(|(mode, label)| (mode, label.to_string()))
            .collect()
    }

    /// A pane menu pick (setViewMode / setScopeView, store.ts:634/:885): the
    /// engine panes guard again here, the expansion set resets (setViewMode
    /// clears selected), and a scope mode fetches the scope's files.
    pub fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        if mode == self.mode {
            return;
        }
        if matches!(mode, ViewMode::Unity) && !self.unity {
            return;
        }
        if matches!(mode, ViewMode::Unreal) && !self.unreal {
            return;
        }
        self.mode = mode.clone();
        self.selected = None;
        self.model.collapse_all();
        if let ViewMode::Scope(name) = &mode {
            self.fetch_scope_files(name.clone(), cx);
        }
        if matches!(mode, ViewMode::Scratches) {
            self.fetch_scratch_rows(cx);
        }
        cx.emit(ProjectTreeEvent::OptionChanged);
        cx.notify();
    }

    /// The engine availability the pane menu filters by (ProjectInfo.unity /
    /// .unreal); the shell seeds it from project open.
    pub fn set_engine_project(&mut self, unity: bool, unreal: bool, cx: &mut Context<Self>) {
        self.unity = unity;
        self.unreal = unreal;
        cx.notify();
    }

    /// setOpenFiles (store.ts:869): the editor tabs' file paths. Previews and
    /// kind tabs are not files (openEditorPaths keeps editor documents).
    pub fn set_open_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.open_files = paths;
        cx.notify();
    }

    /// setChangedFiles (index.ts:244 localChangedPaths): VCS change-list
    /// files still on disk; the shell feeds the VCS rows' paths.
    pub fn set_changed_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.changed_files = paths;
        cx.notify();
    }

    /// The project structure the tree's row-level Mark File as menu
    /// decides on (markDirectory.ts directoryGroups/currentRoots): the
    /// effective `projectStructure` lists, host-loaded once at open and
    /// refreshed on the shell's settings refresh.
    pub fn set_project_structure(&mut self, ps: ide_core::settings::ProjectStructureSettings, cx: &mut Context<Self>) {
        self.project_structure = Some(ps);
        cx.notify();
    }

    /// markDirectory.ts markFileMenu's decision over one in-project file
    /// (see [`file_exclusion_state_of`]).
    pub fn file_exclusion_state(&self, rel: &str) -> Option<bool> {
        file_exclusion_state_of(self.project_structure.as_ref(), rel)
    }

    /// The user scopes (scopes.ts userScopes): (name, pattern), in settings
    /// order; the pane menu appends them after the built-in modes.
    pub fn set_user_scopes(&mut self, scopes: Vec<(String, String)>, cx: &mut Context<Self>) {
        self.user_scopes = scopes;
        cx.notify();
    }

    /// modeShows (store.ts:1768) for the Select In popup's mode rows: the
    /// path's pane membership. Project/ProjectFiles match under the root,
    /// Open Files and Changed Files against their feeds, Scratches is the
    /// scratches dir (fetched, not yet held as a path set), Unity/Unreal
    /// gate on availability plus the root like the tree model. The
    /// reference's exclude-glob and member subtleties ride the tree's
    /// visible-row math where a model answer is cheap.
    pub fn mode_shows(&self, mode: &ViewMode, path: &Path) -> bool {
        let root = self.model.root();
        match mode {
            ViewMode::Unity => self.unity && path.starts_with(root),
            ViewMode::Unreal => self.unreal && path.starts_with(root),
            ViewMode::Project => path.starts_with(root),
            ViewMode::ProjectFiles => path.starts_with(root),
            ViewMode::OpenFiles => self.open_files.iter().any(|p| p == path),
            ViewMode::ChangedFiles => self.changed_files.iter().any(|p| p == path),
            ViewMode::Scratches => self.scratch_rows.iter().any(|row| row.path == path),
            ViewMode::Scope(_) => self.scope_files.iter().any(|p| p == path),
        }
    }

    /// scopeFiles (index.ts:261): the scope's pattern match, host-side. The
    /// limit mirrors TS's SCOPE_FILES_LIMIT.
    fn fetch_scope_files(&mut self, pattern: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let result = ide_host::ops::nav::scope_files(&host, WindowRegistry::MAIN, pattern, 500).await;
            this.update(cx, |tree, cx| {
                if let Ok(found) = result {
                    tree.scope_files = found.paths.into_iter().map(Into::into).collect();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Scratches lists the host's scratch dir (fs_scratches_dir), the
    /// contributed root the TS tree mounts for the mode.
    fn fetch_scratch_rows(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let result = ide_host::ops::fs::fs_scratches_dir(&host).map(PathBuf::from);
            let rows = match result {
                Ok(dir) => list_dir(&host, dir.clone()).await.map(|entries| {
                    entries
                        .iter()
                        .map(|e| Row {
                            path: e.path.as_ref().to_path_buf(),
                            name: e.name.clone(),
                            is_dir: false,
                            depth: 1,
                            size: e.size,
                            mtime_ms: e.mtime_ms,
                        })
                        .collect::<Vec<_>>()
                }),
                Err(e) => Err(e),
            };
            this.update(cx, |tree, cx| {
                match rows {
                    Ok(rows) => tree.scratch_rows = rows,
                    Err(_) => tree.scratch_rows.clear(),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Collapse All (store.ts collapseAll): empty the expansion set.
    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.model.collapse_all();
        cx.notify();
    }

    /// Expand Selected (store.ts expandSelected): breadth-first expansion of
    /// the selected dir, one listing at a time (the reference's BFS). A
    /// file selection does nothing, like the reference's expandable-folder
    /// filter.
    pub fn expand_selected(&mut self, cx: &mut Context<Self>) {
        let roots = self.model.expansion_roots(self.selected.as_deref());
        if roots.is_empty() {
            return;
        }
        for root in roots {
            self.expand_breadth_first(root, cx);
        }
        cx.emit(ProjectTreeEvent::ExpandSelectedDone);
        cx.notify();
    }

    /// The BFS walk: expand `dir`, then its child dirs as their listings
    /// land. Expansion state is immediate; listings fetch as needed.
    fn expand_breadth_first(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.model.expand(dir.clone());
        if !self.model.children_loaded(&dir) && !self.loading.contains(&dir) {
            self.fetch(dir.clone(), cx);
        }
        if let Some(entries) = self.model_children_snapshot(&dir) {
            for entry in entries {
                if is_dir_entry(&entry) {
                    self.expand_breadth_first(entry.path.as_ref().to_path_buf(), cx);
                }
            }
        }
    }

    fn model_children_snapshot(&self, dir: &Path) -> Option<Vec<FileEntry>> {
        self.model.children.get(dir).cloned()
    }

    /// Select Opened File (selectInProjectView): select `path`, expanding
    /// every ancestor so the row is visible. Missing listings fetch as the
    /// walk goes; the selection lands even while a listing is in flight.
    pub fn select_opened(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !path.starts_with(self.model.root()) {
            return;
        }
        for ancestor in self.model.ancestors_of(&path) {
            if !self.model.is_expanded(&ancestor) {
                self.model.expand(ancestor.clone());
            }
            if !self.model.children_loaded(&ancestor) && !self.loading.contains(&ancestor) {
                self.fetch(ancestor, cx);
            }
        }
        self.selected = Some(path);
        cx.notify();
    }

    /// tree.scrollToCenter (toolwindows/actions.ts:282, Tree.tsx
    /// centerSelection): put the selected row in the middle of the
    /// viewport. A row above the fold scrolls down so selection and
    /// viewport centers meet; a short list clamps at the top, like the
    /// TS centerIfPossible branch.
    pub fn scroll_selection_to_center(&mut self, cx: &mut Context<Self>) {
        let rows = self.model.visible_rows();
        let Some(path) = self.selected.clone() else { return };
        let Some(index) = self.model.index_of(&rows, &path) else { return };
        let viewport = self.scroll_handle.bounds();
        if viewport.size.height <= px(0.) {
            return;
        }
        let half_row = px(ROW_HEIGHT) / 2.;
        let row_top = viewport.origin.y + px(ROW_HEIGHT * index as f32);
        let target = row_top - viewport.size.height / 2. + half_row;
        let top = viewport.origin.y;
        self.scroll_handle
            .set_offset(gpui_kit::gpui::point(px(0.), target.min(top).max(top - self.scroll_handle.max_offset().y)));
        cx.notify();
    }

    /// The copied text of one copy-path kind (actions.ts copyPaths):
    /// "absolute", "relative" (from content root), "name".
    pub fn copy_paths_text(&self, kind: &str, path: &Path) -> Option<String> {
        match kind {
            "absolute" => Some(path.display().to_string()),
            "relative" => {
                let root = self.model.root();
                path.strip_prefix(root).ok().map(|p| p.display().to_string())
            }
            "name" => path.file_name().map(|n| n.to_string_lossy().into_owned()),
            _ => None,
        }
    }

    /// Writes text to the clipboard (copyPaths' write).
    pub fn write_clipboard(&mut self, text: &str, cx: &mut Context<Self>) {
        use gpui_kit::gpui::ClipboardItem;
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        cx.notify();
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
                        let (folders_first, sort_by) = (tree.options.folders_first, tree.options.sort_by);
                        tree.model.set_children_sorted(target, entries, folders_first, sort_by);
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
        // The section and group pseudo-paths (libraries/index.ts): toggle
        // expansion only; real root dirs below them run the normal flow.
        if self.model.in_libraries(path) {
            if let Some(row) = row
                && row.depth <= 1
            {
                if self.model.is_expanded(path) {
                    self.model.collapse(path);
                } else {
                    self.model.expand(path.to_path_buf());
                }
                cx.notify();
            }
            return;
        }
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

    /// The row's context menu (right-click / Shift+F10), contextMenu.ts's
    /// item list: the New family, Cut/Copy/Paste, Jump to Source, Find
    /// Usages, Rename/Move/Copy/Safe Delete/Delete, Reformat/Optimize,
    /// Reload from Disk, Reveal, the Copy Path family, the Git remote rows.
    /// Wired rows run existing ops (inline pending input, registry actions,
    /// shell events); rows with no op in the port stay present and notify
    /// the gap on click (inert + notice, never a missing row).
    fn build_menu(
        weak: gpui_kit::WeakEntity<ProjectTree>,
        menu: PopupMenu,
        row: &Row,
        _window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let labels = {
            let tx = i18n::text_catalogs(cx);
            let keys = [
                "Cut",
                "Copy",
                "Paste",
                "Jump to Source",
                "Find Usages of File",
                "Rename…",
                "Move File…",
                "Copy…",
                "Safe Delete…",
                "Delete…",
                "Reformat Code",
                "Optimize Imports in File",
                "Reload from Disk",
                "Copy Path",
                "Path From Content Root",
                "Copy File Name",
                "Path From Repository Root",
                "Copy Reference",
                "Open on Git Remote",
                "Copy Link to Git Remote",
                "Copy Absolute Path",
                "New",
                "Undo Move / Rename",
                "Find in Folder…",
                "Replace in Files…",
                "Open In",
                "Local History: Show History",
                "Reload Project Tree from Disk",
                "Build Module",
                "Recompile",
                "Add as Maven Project",
                "Build .NET Project",
                "Clean .NET Project",
                "Run dotnet format",
                "Publish .NET Project…",
                "Entity Framework Core",
                "Add Migration…",
                "Remove Last Migration…",
                "List Migrations",
                "Update Database…",
                "Manage User Secrets",
                "Upload to Default Server",
                "Download from Default Server",
                "Sync with Deployed…",
                "Sync with Deployed to Default Server",
                "Compare with Deployed Version",
                "Delete from Server",
                "Browse Remote Host",
                "Compare File with Editor",
                "Mark File as",
                "Excluded",
                "Cancel Exclusion",
                "File Color",
            ];
            keys.iter().map(|k| (*k, tx.tx(k, &[]).to_string())).collect::<std::collections::BTreeMap<_, _>>()
        };
        let cut = labels["Cut"].clone();
        let copy = labels["Copy"].clone();
        let paste = labels["Paste"].clone();
        let jump_to_source = labels["Jump to Source"].clone();
        let find_usages = labels["Find Usages of File"].clone();
        let rename = labels["Rename…"].clone();
        let move_file = labels["Move File…"].clone();
        let copy_element = labels["Copy…"].clone();
        let safe_delete = labels["Safe Delete…"].clone();
        let delete = labels["Delete…"].clone();
        let reformat = labels["Reformat Code"].clone();
        let optimize = labels["Optimize Imports in File"].clone();
        let reload = labels["Reload from Disk"].clone();
        let copy_path = labels["Copy Path"].clone();
        let copy_relative = labels["Path From Content Root"].clone();
        let copy_name = labels["Copy File Name"].clone();
        let copy_repo = labels["Path From Repository Root"].clone();
        let copy_ref = labels["Copy Reference"].clone();
        let open_remote = labels["Open on Git Remote"].clone();
        let copy_link = labels["Copy Link to Git Remote"].clone();
        let copy_absolute = labels["Copy Absolute Path"].clone();
        let new_label = labels["New"].clone();
        let tx = |k: &'static str| labels[k].clone();
        let path = row.path.clone();
        let mark_path = row.path.clone();
        let is_dir = row.is_dir;
        let row_path_lower = row.path.to_string_lossy().to_ascii_lowercase();
        let is_dotnet_project_row = row_path_lower.ends_with(".csproj")
            || row_path_lower.ends_with(".fsproj")
            || row_path_lower.ends_with(".vbproj");
        // fcdddb1b9: a folder holding an unlinked `pom.xml` offers the same
        // Add as Maven Project row a `pom.xml` file's menu has (one action,
        // file and folder). The TS probe resolves the folder's pom and its
        // aliases per menu (unlinkedPom.ts prepare); the port builds the
        // menu synchronously, so the candidate is the row's pom on disk and
        // the known-pom check runs in the handler (maven_add_file_as_project's
        // unlinked guard, main.rs).
        let maven_row_pom = {
            let weak = weak.clone();
            let pom = if is_dir { row.path.join("pom.xml") } else { row.path.clone() };
            let in_project = weak.upgrade().map(|tree| pom.starts_with(tree.read(cx).model.root())).unwrap_or(false);
            (in_project && pom.is_file()).then_some(pom)
        };
        // Registered actions run through the shell (RunAction), so the live
        // context and the drain's inert handling decide what really happens.
        let run_id = {
            let weak = weak.clone();
            move |id: &'static str| {
                let weak = weak.clone();
                move |_: &gpui_kit::ClickEvent, _: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                    weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::RunAction(id.to_string()))).ok();
                }
            }
        };
        let inert = {
            let weak = weak.clone();
            move |label: String| {
                PopupMenuItem::new(label).on_click({
                    let weak = weak.clone();
                    move |_: &gpui_kit::ClickEvent, _: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                        weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::NotImplemented("menu action"))).ok();
                    }
                })
            }
        };
        let weak_menu = weak;
        // markDirectory.ts markFileMenu: only files inside the project carry
        // it; None also when the structure is not loaded or a containing
        // folder is excluded.
        let mark_file_state = if is_dir {
            None
        } else {
            weak_menu.upgrade().and_then(|tree| {
                let root = tree.read(cx).model.root().to_path_buf();
                mark_path
                    .strip_prefix(root)
                    .ok()
                    .and_then(|rel| tree.read(cx).file_exclusion_state(&rel.to_string_lossy().replace('\\', "/")))
            })
        };
        // contextMenu.ts:266: the New submenu over the row's folder.
        let menu = menu.submenu_with_icon(None, new_label, _window, cx, {
            let weak = weak_menu.clone();
            let path = path.clone();
            move |mut menu: PopupMenu, _window: &mut Window, cx: &mut gpui_kit::Context<PopupMenu>| {
                let tx = i18n::text_catalogs(cx);
                let new_file = tx.tx("New File", &[]);
                let new_directory = tx.tx("New Directory", &[]);
                // app/index.ts:39-46 contributes project.newModule to the
                // New group at order -100, labeled just "Module…" (the
                // action keeps its full title elsewhere, #9322).
                let module = tx.tx("Module…", &[]);
                menu = menu
                    .item(PopupMenuItem::new(module).on_click({
                        let weak = weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |_, cx| {
                                cx.emit(ProjectTreeEvent::RunAction("project.newModule".to_string()))
                            })
                            .ok();
                        }
                    }))
                    .item(PopupMenuItem::new(new_file).on_click({
                        let weak = weak.clone();
                        let path = path.clone();
                        move |_, _, cx| {
                            weak.update(cx, |tree, cx| tree.begin_create(FileOpKind::NewFile, path.clone(), cx)).ok();
                        }
                    }))
                    .item(PopupMenuItem::new(new_directory).on_click({
                        let weak = weak.clone();
                        let path = path.clone();
                        move |_, _, cx| {
                            weak.update(cx, |tree, cx| tree.begin_create(FileOpKind::NewFolder, path.clone(), cx)).ok();
                        }
                    }));
                menu
            }
        });

        menu.item(PopupMenuItem::new(tx("Undo Move / Rename")).on_click(run_id("project.undoMove")))
            .separator()
            // contextMenu.ts :531-533: the clipboard rows ride registered actions
            // (project.cut/copy/paste), which carry the port's honest state.
            .item(PopupMenuItem::new(cut).on_click(run_id("project.cut")))
            .item(PopupMenuItem::new(copy).on_click(run_id("project.copy")))
            .item(PopupMenuItem::new(copy_path).on_click({
                let weak = weak_menu.clone();
                let path = path.clone();
                move |_, _, cx| {
                    weak.update(cx, |tree, cx| tree.copy_path(&path, cx)).ok();
                }
            }))
            .item(PopupMenuItem::new(paste).on_click(run_id("project.paste")))
            .item(PopupMenuItem::new(jump_to_source).on_click(run_id("project.open")))
            .item(PopupMenuItem::new(find_usages).on_click({
                let weak = weak_menu.clone();
                let path = path.clone();
                move |_, _, cx| {
                    weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::FindUsagesOfFile(path.clone()))).ok();
                }
            }))
            .separator()
            // contextMenu.ts :372-374: find.inPath / find.replaceInPath on the
            // row's folder.
            .item(PopupMenuItem::new(tx("Find in Folder…")).on_click({
                let weak = weak_menu.clone();
                let path = path.clone();
                move |_, _, cx| {
                    weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::FindInFolder(path.clone()))).ok();
                }
            }))
            .item(PopupMenuItem::new(tx("Replace in Files…")).on_click(run_id("find.replaceInPath")))
            .separator()
            .item(PopupMenuItem::new(rename).on_click({
                let weak = weak_menu.clone();
                let path = path.clone();
                move |_, _, cx| {
                    weak.update(cx, |tree, cx| tree.begin_rename(path.clone(), cx)).ok();
                }
            }))
            .item(PopupMenuItem::new(move_file).on_click(run_id("project.move")))
            .item(PopupMenuItem::new(copy_element).on_click(run_id("project.copyElement")))
            .item(inert(safe_delete))
            .item(PopupMenuItem::new(delete).on_click({
                let weak = weak_menu.clone();
                let path = path.clone();
                move |_, _, cx| {
                    weak.update(cx, |tree, cx| tree.begin_delete(path.clone(), is_dir, cx)).ok();
                }
            }))
            .separator()
            .item(PopupMenuItem::new(reformat).on_click(run_id("project.reformatCode")))
            .item(PopupMenuItem::new(optimize).on_click(run_id("project.optimizeImports")))
            .separator()
            // contextMenu.ts :514-522 Open In ›: reveal, associated app and
            // terminal ride their shell drains; the Finder label is the
            // platform's (fileManager.ts revealInFileManagerLabel).
            .submenu_with_icon(None, tx("Open In"), _window, cx, {
                let weak = weak_menu.clone();
                let path = path.clone();
                move |mut menu: PopupMenu, _window: &mut Window, cx: &mut gpui_kit::Context<PopupMenu>| {
                    let t = i18n::text_catalogs(cx);
                    let reveal = t.tx("Reveal in Finder", &[]);
                    let associated = t.tx("Open in Associated Application", &[]);
                    let terminal = t.tx("Open in Terminal", &[]);
                    menu = menu
                        .item(PopupMenuItem::new(reveal).on_click({
                            let weak = weak.clone();
                            let path = path.clone();
                            move |_, _, cx| {
                                weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::RevealInFileManager(path.clone())))
                                    .ok();
                            }
                        }))
                        .item(PopupMenuItem::new(associated).on_click({
                            let weak = weak.clone();
                            let path = path.clone();
                            move |_, _, cx| {
                                weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::OpenWithAssociatedApp(path.clone())))
                                    .ok();
                            }
                        }))
                        .item(PopupMenuItem::new(terminal).on_click({
                            let weak = weak.clone();
                            let path = path.clone();
                            move |_, _, cx| {
                                weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::OpenInTerminal(path.clone()))).ok();
                            }
                        }));
                    menu
                }
            })
            // contextMenu.ts :442-445: Local History's Show History row on the
            // single selection's path.
            .item(PopupMenuItem::new(tx("Local History: Show History")).on_click({
                let weak = weak_menu.clone();
                let path = path.clone();
                move |_, _, cx| {
                    weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::ShowHistory(path.clone()))).ok();
                }
            }))
            .item(PopupMenuItem::new(reload).on_click({
                let weak = weak_menu.clone();
                let dir = create_target_dir(path.clone());
                move |_, _, cx| {
                    weak.update(cx, |tree, cx| tree.fetch(dir.clone(), cx)).ok();
                }
            }))
            // project.refresh (actions.ts:739, reloadAll): the whole tree
            // rescan, the reference's Reload Project Tree from Disk row.
            .item(PopupMenuItem::new(tx("Reload Project Tree from Disk")).on_click(run_id("project.refresh")))
            .separator()
            // The copy path family, contextMenu.ts :545-548's helper rows.
            .item(PopupMenuItem::new(copy_relative).on_click({
                let weak = weak_menu.clone();
                let path = path.clone();
                move |_, _, cx| {
                    weak.update(cx, |tree, cx| {
                        if let Some(text) = tree.copy_paths_text("relative", &path) {
                            tree.write_clipboard(&text, cx);
                        }
                    })
                    .ok();
                }
            }))
            .item(PopupMenuItem::new(copy_name).on_click({
                let weak = weak_menu.clone();
                let path = path.clone();
                move |_, _, cx| {
                    weak.update(cx, |tree, cx| {
                        if let Some(text) = tree.copy_paths_text("name", &path) {
                            tree.write_clipboard(&text, cx);
                        }
                    })
                    .ok();
                }
            }))
            .item(PopupMenuItem::new(copy_repo).on_click({
                let weak = weak_menu.clone();
                let path = path.clone();
                move |_, _, cx| {
                    weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::CopyRepositoryPath(path.clone()))).ok();
                }
            }))
            // project.copyReference (actions.ts:550): the Java qualified name
            // through the registry row.
            .item(PopupMenuItem::new(copy_ref).on_click(run_id("project.copyReference")))
            .separator()
            .item(PopupMenuItem::new(open_remote).on_click({
                let weak = weak_menu.clone();
                let path = path.clone();
                let dir = is_dir;
                move |_, _, cx| {
                    weak.update(cx, |_, cx| {
                        cx.emit(ProjectTreeEvent::RemotePage { path: path.clone(), dir, copy: false })
                    })
                    .ok();
                }
            }))
            .item(PopupMenuItem::new(copy_link).on_click({
                let weak = weak_menu.clone();
                let path = path.clone();
                let dir = is_dir;
                move |_, _, cx| {
                    weak.update(cx, |_, cx| {
                        cx.emit(ProjectTreeEvent::RemotePage { path: path.clone(), dir, copy: true })
                    })
                    .ok();
                }
            }))
            .item(PopupMenuItem::new(copy_absolute).on_click({
                let weak = weak_menu.clone();
                move |_, _, cx| {
                    weak.update(cx, |tree, cx| tree.copy_path(&path, cx)).ok();
                }
            }))
            // build.module (build/index.ts:208, projectView order 40): the
            // single selected path's module build, through the registry.
            .separator()
            .item(PopupMenuItem::new(tx("Build Module")).on_click(run_id("build.buildModule")))
            // build.compileFile (build/index.ts:219): a .java file's javac
            // recompile row (label carries the file name in TS; the registry
            // title is the row here until the arg plumbing lands).
            .item(PopupMenuItem::new(tx("Recompile")).on_click(run_id("build.compileFile")))
            // fcdddb1b9: the unlinked pom's Add as Maven Project row
            // (projectView order 30, unlinkedPom.ts): the pom is selected so
            // the maven.addFileAsProject drain resolves it, then the registry
            // action runs (one action, file and folder rows).
            .when(maven_row_pom.is_some(), |menu| {
                let weak = weak_menu.clone();
                let Some(pom) = maven_row_pom.clone() else { unreachable!() };
                menu.item(PopupMenuItem::new(tx("Add as Maven Project")).on_click(move |_, _, cx| {
                    weak.update(cx, |tree, cx| {
                        tree.set_selected(pom.clone(), cx);
                        cx.emit(ProjectTreeEvent::RunAction("maven.addFileAsProject".to_string()));
                    })
                    .ok();
                }))
            })
            // dotnet.project (dotnet/index.ts:282, order 45): the .NET
            // build/restore/clean rows; only when the path is a .NET project
            // or solution.
            .when(
                {
                    let lower = row_path_lower;
                    lower.ends_with(".csproj")
                        || lower.ends_with(".fsproj")
                        || lower.ends_with(".vbproj")
                        || lower.ends_with(".sln")
                        || lower.ends_with(".slnx")
                },
                |menu| {
                    let menu = menu
                        .separator()
                        .item(PopupMenuItem::new(tx("Build .NET Project")).on_click(run_id("dotnet.build")))
                        .item(PopupMenuItem::new(tx("Clean .NET Project")).on_click(run_id("dotnet.clean")))
                        .item(PopupMenuItem::new(tx("Run dotnet format")).on_click(run_id("dotnet.format")))
                        .item(PopupMenuItem::new(tx("Publish .NET Project…")).on_click(run_id("dotnet.publish")));
                    // projectToolItems (dotnet/index.ts:61-71, reached only
                    // through isDotnetProjectPath at :343): the EF rows under
                    // the "Entity Framework Core" submenu with their short
                    // menu labels (EF_ACTIONS at :54-59), then User Secrets,
                    // on project rows only.
                    if !is_dotnet_project_row {
                        return menu;
                    }
                    let ef_menu = tx("Entity Framework Core");
                    let add_migration = tx("Add Migration…");
                    let remove_migration = tx("Remove Last Migration…");
                    let list_migrations = tx("List Migrations");
                    let update_database = tx("Update Database…");
                    let manage_secrets = tx("Manage User Secrets");
                    let run_ef = {
                        let run_id = run_id.clone();
                        move |id: &'static str| run_id(id)
                    };
                    menu.submenu_with_icon(None, ef_menu, _window, cx, move |menu, _window, _cx| {
                        menu.item(PopupMenuItem::new(add_migration.clone()).on_click(run_ef("dotnet.ef.add")))
                            .item(PopupMenuItem::new(remove_migration.clone()).on_click(run_ef("dotnet.ef.remove")))
                            .item(PopupMenuItem::new(list_migrations.clone()).on_click(run_ef("dotnet.ef.list")))
                            .item(PopupMenuItem::new(update_database.clone()).on_click(run_ef("dotnet.ef.update")))
                    })
                    .item(PopupMenuItem::new(manage_secrets).on_click(run_id("dotnet.userSecrets")))
                },
            )
            // deployment (deployment/index.ts:98, order 60): the transfer
            // rows over the configured servers; the registry's when-clauses
            // and the drain decide what runs.
            .separator()
            .item(PopupMenuItem::new(tx("Upload to Default Server")).on_click(run_id("deployment.uploadToDefault")))
            .item(
                PopupMenuItem::new(tx("Download from Default Server"))
                    .on_click(run_id("deployment.downloadFromDefault")),
            )
            .item(PopupMenuItem::new(tx("Sync with Deployed…")).on_click(run_id("deployment.syncWith")))
            .item(
                PopupMenuItem::new(tx("Sync with Deployed to Default Server"))
                    .on_click(run_id("deployment.syncWithDefault")),
            )
            .item(
                PopupMenuItem::new(tx("Compare with Deployed Version"))
                    .on_click(run_id("deployment.compareWithDefault")),
            )
            .item(PopupMenuItem::new(tx("Delete from Server")).on_click(run_id("deployment.deleteFromServer")))
            .item(PopupMenuItem::new(tx("Browse Remote Host")).on_click(run_id("deployment.browseRemoteHost")))
            // contextMenu.ts:472: Compare File with Editor rides the
            // registered diff.compareFileWithEditor (compare.tsx:371); the
            // registry row and its drain own the live context.
            .separator()
            .item(PopupMenuItem::new(tx("Compare File with Editor")).on_click(run_id("diff.compareFileWithEditor")))
            // contextMenu.ts:496-499 markFileMenu (single file, in project,
            // no virtual folder): Excluded when the file is not excluded,
            // Cancel Exclusion when it is, hidden when a containing folder
            // is excluded. The shell owns the projectStructure.excluded
            // write on MarkFileExclusion.
            .when(mark_file_state.is_some(), |menu| {
                let weak = weak_menu.clone();
                let path = mark_path.clone();
                let excluded = mark_file_state.unwrap_or(false);
                let label = if excluded { "Cancel Exclusion" } else { "Excluded" };
                menu.submenu_with_icon(None, tx("Mark File as"), _window, cx, move |menu, _window, cx| {
                    let item = i18n::text_catalogs(cx).tx(label, &[]);
                    let weak = weak.clone();
                    let path = path.clone();
                    menu.item(PopupMenuItem::new(item).on_click(move |_, _window, cx| {
                        weak.update(cx, |_, cx| {
                            cx.emit(ProjectTreeEvent::MarkFileExclusion { path: path.clone(), excluded: !excluded })
                        })
                        .ok();
                    }))
                })
            })
            // contextMenu.ts:531 fileColorMenu: the palette rows over the row's
            // own scope, Clear when one is set, then Edit File Colors…
            // (file.editColors opens the settings page). Only rows inside the
            // project carry one (fileColor.ts's relativePath check).
            .submenu_with_icon(None, tx("File Color"), _window, cx, {
                let weak = weak_menu.clone();
                let path = row.path.clone();
                let labels = std::rc::Rc::new({
                    let tx = i18n::text_catalogs(cx);
                    crate::settings::scopes_page::FILE_COLOR_NAMES
                        .iter()
                        .map(|(name, label)| (*name, tx.tx(label, &[])))
                        .collect::<Vec<_>>()
                });
                move |mut menu: PopupMenu, _window: &mut Window, cx: &mut gpui_kit::Context<PopupMenu>| {
                    for &(name, ref label) in labels.iter() {
                        let weak = weak.clone();
                        let path = path.clone();
                        menu = menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, _window, cx| {
                            weak.update(cx, |_, cx| {
                                cx.emit(ProjectTreeEvent::FileColorPick {
                                    path: path.clone(),
                                    dir: is_dir,
                                    color: Some(name.to_string()),
                                })
                            })
                            .ok();
                        }));
                    }
                    let weak = weak.clone();
                    let clear_weak = weak.clone();
                    let path = path.clone();
                    let clear = i18n::text_catalogs(cx).tx("Clear File Color", &[]).to_string();
                    menu = menu.separator().item(PopupMenuItem::new(clear).on_click(move |_, _window, cx| {
                        clear_weak
                            .update(cx, |_, cx| {
                                cx.emit(ProjectTreeEvent::FileColorPick {
                                    path: path.clone(),
                                    dir: is_dir,
                                    color: None,
                                })
                            })
                            .ok();
                    }));
                    // file.editColors (actions.ts:767, fileColorMenu's last
                    // row): Settings on the File Colors page.
                    let edit_weak = weak.clone();
                    let edit = i18n::text_catalogs(cx).tx("Edit File Colors…", &[]).to_string();
                    menu.item(PopupMenuItem::new(edit).on_click(move |_, _window, cx| {
                        edit_weak
                            .update(cx, |_, cx| cx.emit(ProjectTreeEvent::RunAction("file.editColors".to_string())))
                            .ok();
                    }))
                }
            })
    }

    /// contextMenu.ts's full row order over one `Row`, the menu labels the
    /// registry titles resolve: New, Undo Move / Rename, clipboard, Find
    /// in Folder, Refactor, Reformat, Open In, Local History, Reload, copy
    /// family, build rows, deployment, File Color. Pure: the labels and the
    /// order only, no window, for the menu-order tests.
    #[allow(dead_code)]
    fn menu_labels() -> Vec<&'static str> {
        vec![
            "New",
            "Undo Move / Rename",
            "Cut",
            "Copy",
            "Copy Path",
            "Paste",
            "Jump to Source",
            "Find Usages of File",
            "Find in Folder…",
            "Replace in Files…",
            "Rename…",
            "Move File…",
            "Copy…",
            "Safe Delete…",
            "Delete…",
            "Reformat Code",
            "Optimize Imports in File",
            "Open In",
            "Local History: Show History",
            "Reload from Disk",
            "Reload Project Tree from Disk",
            "Path From Content Root",
            "Copy File Name",
            "Path From Repository Root",
            "Copy Reference",
            "Open on Git Remote",
            "Copy Link to Git Remote",
            "Copy Absolute Path",
            "Build Module",
            "Recompile",
            "Upload to Default Server",
            "Download from Default Server",
            "Sync with Deployed…",
            "Sync with Deployed to Default Server",
            "Compare with Deployed Version",
            "Delete from Server",
            "Browse Remote Host",
            "Compare File with Editor",
            "Mark File as",
            "File Color",
        ]
    }

    /// New File / New Directory: the inline input under `at` (the dir
    /// itself, or the file's parent).
    pub fn begin_create(&mut self, kind: FileOpKind, at: PathBuf, cx: &mut Context<Self>) {
        let dir = create_target_dir(at);
        self.pending = Some(PendingOp::Create { kind, dir });
        self.open_pending_input(String::new(), cx);
    }

    /// Rename: the inline input over the row, pre-filled with the current
    /// name.
    pub fn begin_rename(&mut self, from: PathBuf, cx: &mut Context<Self>) {
        let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.pending = Some(PendingOp::Rename { from });
        self.open_pending_input(name, cx);
    }

    /// Delete: the confirm modal's backing (operations.ts
    /// deleteSelection's confirm flow). The pending op arms, the modal
    /// request goes to the shell; the answer runs or drops it.
    fn begin_delete(&mut self, path: PathBuf, is_dir: bool, cx: &mut Context<Self>) {
        self.pending = Some(PendingOp::Delete { path: path.clone(), confirmed: false });
        cx.emit(ProjectTreeEvent::DeleteConfirmRequested(path, is_dir));
        cx.notify();
    }

    /// The confirm dialog's answer: Confirmed runs the pending Delete
    /// (the fs_delete path the inline confirm ran), Cancelled drops it
    /// (deleteSelection's early return).
    pub fn delete_answered(&mut self, path: &Path, ok: bool, cx: &mut Context<Self>) {
        if !ok {
            self.pending = None;
            self.pending_text.clear();
            cx.notify();
            return;
        }
        let matches_pending = matches!(&self.pending, Some(PendingOp::Delete { path: p, .. }) if p == path);
        if !matches_pending {
            return;
        }
        self.pending = None;
        self.pending_text.clear();
        self.run_op(FileOpKind::Delete, Some(path.to_path_buf()), path.to_path_buf(), cx);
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
            PendingOp::Delete { path, .. } => {
                // The modal owns the Delete flow now (begin_delete's
                // DeleteConfirmRequested); accept_pending never sees an
                // armed Delete, but a stale one (the dialog dismissed
                // without an event) drops here.
                self.pending = None;
                self.pending_text.clear();
                let _ = path;
                cx.notify();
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
        let detail = self.row_detail(&row, idx);
        let menu_row = row.clone();
        let chevron = if row.is_dir {
            let data = if self.model.is_expanded(&row.path) { CHEVRON_DOWN_SVG } else { CHEVRON_RIGHT_SVG };
            div().flex_none().child(Icon::default().data(data).with_size(px(ICON_SIZE)).text_color(theme.ink_muted()))
        } else {
            div().flex_none()
        };
        let kind_icon = if self.model.in_libraries(&row.path) {
            // The libraries section's rows: the library / archive glyph
            // (index.ts:74 GROUP_ICONS; one stand-in icon like the file
            // rows, per-languages glyphs are out of scope).
            Icon::default()
                .data(if row.depth == 0 { LIBRARY_SVG } else { FOLDER_SVG })
                .with_size(px(ICON_SIZE))
                .text_color(theme.ink_muted())
        } else {
            Icon::default()
                .data(if row.is_dir { FOLDER_SVG } else { FILE_SVG })
                .with_size(px(ICON_SIZE))
                .text_color(theme.ink_muted())
        };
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
            // The reference's muted right-aligned detail (ProjectView.tsx
            // :1187-1188): the root row's tildified location under Show
            // Root Paths, a file's size and modified time under File Details.
            .when_some(detail, |el, d| el.child(div().flex_1().min_w_0()).child(d))
    }

    /// The row's detail text, or None when no detail option applies.
    fn row_detail(&self, row: &Row, idx: usize) -> Option<AnyElement> {
        let typography = IslandsTheme::TYPOGRAPHY;
        let detail = if row.depth == 0 && self.options.show_root_paths {
            let home = std::env::var_os("HOME").map(|h| h.to_string_lossy().into_owned());
            crate::welcome::tildify(&row.path.parent().unwrap_or(&row.path).display().to_string(), home.as_deref())
        } else if self.options.show_file_details && !row.is_dir {
            format_file_details(row.size, row.mtime_ms)
        } else {
            return None;
        };
        Some(
            Label::new(detail)
                .id(("detail", idx))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(self.theme.palette.fg_subtle)
                .whitespace_nowrap()
                .into_any_element(),
        )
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
            PendingOp::Delete { path, .. } => {
                // The modal owns the flow (deleteSelection's confirmChecked);
                // the strip only names the pending target while the dialog
                // is up.
                (
                    tx.tx(
                        "Delete {name}?",
                        &[("name", &path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())],
                    ),
                    String::new(),
                    true,
                )
            }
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

/// The header button row (HeaderActions.tsx ProjectHeaderActions), rendered
/// at the tree's top: Select Opened File (hidden while Always Select Opened
/// File is on, like the reference), Expand Selected (needs a selection),
/// Collapse All. The ⋮ row opens the view-options menu (Behavior /
impl ProjectTree {
    /// The header row: the three icon buttons right-aligned (ToolWindows.tsx
    /// renders contributed header actions in the title bar's right slot),
    /// plus the ⋮ view-options menu.
    fn render_header(&self, cx: &Context<Self>) -> AnyElement {
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let always_select = self.options.autoscroll_from_source;
        let has_selection = self.selected.is_some();
        let weak = cx.entity().downgrade();
        // The pane switcher title (HeaderActions.tsx useProjectTitleMenu): the
        // active mode's label, a chevron, the modes as a checked menu.
        let title = self.mode_label(tx);
        let title_button = Button::new("tree-pane-title")
            .label(title)
            .icon(IconName::ChevronDown)
            .accessibility_label(tx.tx("Project", &[]))
            .tooltip(tx.tx("Project", &[]))
            .xsmall()
            .ghost()
            .dropdown_menu_with_anchor(Anchor::BottomLeft, {
                let weak = weak.clone();
                move |menu, _window, cx| Self::build_pane_menu(weak.clone(), menu, cx)
            });
        let mut row = div()
            .id("tree-header")
            .flex()
            .items_center()
            .justify_between()
            .gap(px(spacing.half))
            .px(px(spacing.two))
            .h(px(spacing.three))
            .flex_none()
            .child(div().id("tree-pane-title-slot").flex().items_center().min_w_0().child(title_button));
        if !always_select {
            let weak = weak.clone();
            row = row.child(Self::header_button_static(
                "select-opened",
                tx.tx("Select Opened File", &[]),
                LOCATE_SVG,
                false,
                move |_, cx: &mut gpui_kit::App| {
                    weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::RunAction("project.selectOpenedFile".into())))
                        .ok();
                },
            ));
        }
        {
            let weak = weak.clone();
            row = row.child(Self::header_button_static(
                "expand-selected",
                tx.tx("Expand Selected", &[]),
                EXPAND_ALL_SVG,
                !has_selection,
                move |_, cx: &mut gpui_kit::App| {
                    weak.update(cx, |tree, cx| tree.expand_selected(cx)).ok();
                },
            ));
        }
        {
            let weak_menu = weak.clone();
            row = row.child(Self::header_button_static(
                "collapse-all",
                tx.tx("Collapse All", &[]),
                COLLAPSE_ALL_SVG,
                false,
                move |_, cx: &mut gpui_kit::App| {
                    weak_menu.update(cx, |tree, cx| tree.collapse_all(cx)).ok();
                },
            ));
        }
        // The ⋮ view-options menu (useProjectHeaderMenu): the same context-menu
        // pattern the rows use, anchored to the header.
        row.context_menu({
            let weak = weak.clone();
            move |menu, window, cx| ProjectTree::build_options_menu(weak.clone(), menu, window, cx)
        })
        .into_any_element()
    }

    /// One header icon button: an 18px target with a 16px icon, the pane
    /// chrome row's metrics, focus-visible ring. The handler runs on the
    /// tree through its weak handle (the kit's on_click hands out an App).
    fn header_button_static(
        id: &'static str,
        label: String,
        icon: &'static [u8],
        disabled: bool,
        on_click: impl Fn(&mut Window, &mut gpui_kit::App) + Clone + 'static,
    ) -> impl IntoElement {
        let theme = IslandsTheme::light();
        let on_click = std::rc::Rc::new(on_click);
        div()
            .id(gpui_kit::gpui::ElementId::Name(format!("tree-header-{id}").into()))
            .role(gpui_kit::gpui::Role::Button)
            .tab_index(0)
            .aria_label(label.clone())
            .flex()
            .items_center()
            .justify_center()
            .size(px(18.))
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .when(disabled, |el| el.opacity(0.4))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .child(Icon::default().data(icon).with_size(px(ICON_SIZE)).text_color(theme.ink_secondary()))
            .on_click(move |_, window, cx: &mut gpui_kit::App| {
                on_click(window, cx);
            })
    }

    /// The view-options menu (useProjectHeaderMenu): Behavior, Appearance,
    /// Sort By submenus with the reference's rows, checked against the live
    /// options. Rows the tree cannot honor stay present, checked off, and
    /// notify the port gap on click.
    fn build_options_menu(
        weak: gpui_kit::WeakEntity<ProjectTree>,
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let options = weak.update(cx, |tree, _| tree.options.clone()).unwrap_or_default();
        // Behavior: every toggle the tree honors (HeaderActions.tsx
        // BEHAVIOR_OPTIONS).
        let behavior_menu = menu.submenu(i18n::text_catalogs(cx).tx("Behavior", &[]), window, cx, {
            let weak = weak.clone();
            let options = options.clone();
            move |m, _, cx| {
                let tx = i18n::text_catalogs(cx);
                let mut m = m;
                for (key, label, checked) in [
                    ("autoscrollFromSource", tx.tx("Always Select Opened File", &[]), options.autoscroll_from_source),
                    ("autoscrollToSource", tx.tx("Autoscroll to Source", &[]), options.autoscroll_to_source),
                    ("singleClickOpen", tx.tx("Open Files with Single Click", &[]), options.single_click_open),
                    (
                        "singleClickExpand",
                        tx.tx("Expand Directories with Single Click", &[]),
                        options.single_click_expand,
                    ),
                    ("previewTab", tx.tx("Enable Preview Tab", &[]), options.preview_tab),
                ] {
                    let weak = weak.clone();
                    m = m.item(PopupMenuItem::new(label).checked(checked).on_click(
                        move |_, _, cx: &mut gpui_kit::App| {
                            weak.update(cx, |tree, cx| tree.toggle_option(key, cx)).ok();
                        },
                    ));
                }
                m
            }
        });
        // Appearance: hidden/excluded flip live filtering, the rest state
        // the port gap (APPEARANCE_OPTIONS).
        let appearance_menu = behavior_menu.submenu(i18n::text_catalogs(cx).tx("Appearance", &[]), window, cx, {
            let weak = weak.clone();
            let options = options.clone();
            move |m, _, cx| {
                let tx = i18n::text_catalogs(cx);
                let mut m = m;
                for (key, label, checked) in [
                    ("showHidden", tx.tx("Show Hidden Files", &[]), options.show_hidden),
                    ("showExcluded", tx.tx("Show Excluded Files", &[]), options.show_excluded),
                    ("showRootPaths", tx.tx("Show Root Paths", &[]), options.show_root_paths),
                    ("showFileDetails", tx.tx("File Details", &[]), options.show_file_details),
                    ("horizontalScroll", tx.tx("Horizontal Scrolling", &[]), options.horizontal_scroll),
                ] {
                    let weak = weak.clone();
                    m = m.item(PopupMenuItem::new(label).checked(checked).on_click(
                        move |_, _, cx: &mut gpui_kit::App| {
                            weak.update(cx, |tree, cx| tree.toggle_option(key, cx)).ok();
                        },
                    ));
                }
                for label in [
                    // Inert: no backend in the port (see toggle_option).
                    tx.tx("Show Members", &[]),
                    tx.tx("Show Scratches and Consoles", &[]),
                    tx.tx("Compact Middle Packages", &[]),
                ] {
                    let weak = weak.clone();
                    m = m.item(PopupMenuItem::new(label).checked(false).on_click(
                        move |_, _, cx: &mut gpui_kit::App| {
                            weak.update(cx, |_, cx| cx.emit(ProjectTreeEvent::NotImplemented("view option"))).ok();
                        },
                    ));
                }
                m
            }
        });
        // Sort By: the three keys plus Sort Folders First (SORT_LABELS).
        appearance_menu.submenu(i18n::text_catalogs(cx).tx("Sort By", &[]), window, cx, {
            let weak = weak.clone();
            let options = options.clone();
            move |m, _, cx| {
                let tx = i18n::text_catalogs(cx);
                let mut m = m;
                for (key, label, checked) in [
                    (SortKey::Name, tx.tx("Name", &[]), options.sort_by == SortKey::Name),
                    (SortKey::Type, tx.tx("Type", &[]), options.sort_by == SortKey::Type),
                    (SortKey::Modified, tx.tx("Modification Time", &[]), options.sort_by == SortKey::Modified),
                ] {
                    let weak = weak.clone();
                    m = m.item(PopupMenuItem::new(label).checked(checked).on_click(
                        move |_, _, cx: &mut gpui_kit::App| {
                            weak.update(cx, |tree, cx| tree.set_sort_by(key, cx)).ok();
                        },
                    ));
                }
                let weak = weak.clone();
                m.separator().item(
                    PopupMenuItem::new(tx.tx("Sort Folders First", &[])).checked(options.folders_first).on_click(
                        move |_, _, cx: &mut gpui_kit::App| {
                            weak.update(cx, |tree, cx| tree.toggle_option("foldersFirst", cx)).ok();
                        },
                    ),
                )
            }
        })
    }

    /// The pane switcher menu (useProjectTitleMenu items): the builtin modes
    /// filtered by engine availability, each checked against the live mode,
    /// then the user scopes after a separator (HeaderActions.tsx:34-55).
    /// Plugin panes have no port contribution surface; the gap rides the
    /// absent pane registry.
    fn build_pane_menu(
        weak: gpui_kit::WeakEntity<ProjectTree>,
        menu: PopupMenu,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let modes = weak.update(cx, |tree, _| tree.pane_menu_rows()).unwrap_or_default();
        let scopes = weak.update(cx, |tree, _| tree.user_scopes.clone()).unwrap_or_default();
        let active = weak.update(cx, |tree, _| tree.mode.clone()).unwrap_or(ViewMode::Project);
        let tx = i18n::text_catalogs(cx);
        let mut menu = menu;
        for (mode, label) in modes {
            let checked = mode == active;
            let weak = weak.clone();
            menu = menu.item(PopupMenuItem::new(tx.tx(&label, &[])).checked(checked).on_click(
                move |_, _, cx: &mut gpui_kit::App| {
                    weak.update(cx, |tree, cx| tree.set_view_mode(mode.clone(), cx)).ok();
                },
            ));
        }
        if !scopes.is_empty() {
            menu = menu.separator();
            for (scope_name, _pattern) in scopes {
                let checked = active == ViewMode::Scope(scope_name.clone());
                let weak = weak.clone();
                menu = menu.item(PopupMenuItem::new(scope_name.clone()).checked(checked).on_click(
                    move |_, _, cx: &mut gpui_kit::App| {
                        weak.update(cx, |tree, cx| tree.set_view_mode(ViewMode::Scope(scope_name.clone()), cx)).ok();
                    },
                ));
            }
        }
        menu
    }

    /// The title's label (useProjectTitleMenu's label): the active mode's
    /// VIEW_MODES label, the scope's name, or the "Project" fallback.
    fn mode_label(&self, tx: &ide_gpui::platform::i18n::TextCatalogs) -> String {
        self.mode.label(tx)
    }
}

impl Render for ProjectTree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let focused = self.focus_handle.contains_focused(window, cx);
        let root_loading = self.loading.contains(self.model.root());
        let root_name = self
            .model
            .root()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.model.root.to_string_lossy().into_owned());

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
            // Filtered panes (HeaderActions.tsx isFilteredMode) render their
            // own flat model: buildPathsModel over the pane's file feed, or
            // the scratches listing. The tree model serves only the
            // Project and Project Files panes.
            let pane_rows: Vec<Row> = match &self.mode {
                ViewMode::OpenFiles => paths_rows(self.model.root(), &root_name, &self.open_files),
                ViewMode::ChangedFiles => paths_rows(self.model.root(), &root_name, &self.changed_files),
                ViewMode::Scope(_) => paths_rows(self.model.root(), &root_name, &self.scope_files),
                ViewMode::Scratches => self.scratch_rows.clone(),
                ViewMode::Project | ViewMode::ProjectFiles | ViewMode::Unity | ViewMode::Unreal => {
                    self.model.visible_rows()
                }
            };
            let filtered = self.speed.filter(&pane_rows);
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
                    // Horizontal Scrolling off: rows wrap (Tree.module.css
                    // hides the scrollbar and rows keep their ellipsis);
                    // on, wide names scroll sideways instead.
                    .overflow_y_scroll()
                    .when(self.options.horizontal_scroll, |el| el.overflow_x_scroll())
                    .when(!self.options.horizontal_scroll, |el| el.min_w_0())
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
            .child(self.render_header(cx))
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

    /// markDirectory.ts markFileMenu's decision over the user's excluded
    /// marks: Cancel Exclusion when marked, None under an excluded folder,
    /// Some(false) (Excluded) otherwise.
    #[test]
    fn file_exclusion_state_marks_and_hides() {
        let ps = Some(ide_core::settings::ProjectStructureSettings {
            excluded: vec!["build/out.log".into(), "vendor".into()],
            ..Default::default()
        });
        assert_eq!(file_exclusion_state_of(ps.as_ref(), "build/out.log"), Some(true));
        assert_eq!(file_exclusion_state_of(ps.as_ref(), "src/main.rs"), Some(false));
        // rootFor's kind excluded hides the menu (markFileMenu null).
        assert_eq!(file_exclusion_state_of(ps.as_ref(), "vendor/lib.rs"), None);
        assert_eq!(file_exclusion_state_of(ps.as_ref(), "./build/out.log/"), Some(true));
        assert_eq!(file_exclusion_state_of(None, "src/main.rs"), None);
    }

    fn file_with(dir: &Path, name: &str, mtime_ms: f64) -> FileEntry {
        let mut e = entry(dir, name, EntryKind::File);
        e.mtime_ms = mtime_ms;
        e
    }

    #[test]
    fn type_sort_orders_by_extension_then_name() {
        // model.ts sortEntries sortBy "type": extension compare, ties by
        // name; dot-at-0 names carry no extension (extensionOf).
        let dir = Path::new("/");
        let mut entries = vec![
            file_with(dir, "main.rs", 0.0),
            file_with(dir, ".hidden", 0.0),
            file_with(dir, "zeta.txt", 0.0),
            file_with(dir, "alpha.rs", 0.0),
            file_with(dir, "readme", 0.0),
        ];
        TreeModel::sort_entries(&mut entries, false, SortKey::Type);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        // No-extension names first (empty extension), then by extension,
        // ties by name.
        assert_eq!(names, vec![".hidden", "readme", "alpha.rs", "main.rs", "zeta.txt"]);
    }

    #[test]
    fn modified_sort_orders_newest_first_with_name_ties() {
        // model.ts sortBy "modified": (b.mtimeMs ?? 0) - (a.mtimeMs ?? 0)
        // descending, ties by name; 0.0 is the missing-mtime fallback.
        let dir = Path::new("/");
        let mut entries = vec![
            file_with(dir, "old.txt", 100.0),
            file_with(dir, "new.txt", 300.0),
            file_with(dir, "b-tie.txt", 200.0),
            file_with(dir, "a-tie.txt", 200.0),
            file_with(dir, "unknown.txt", 0.0),
        ];
        TreeModel::sort_entries(&mut entries, false, SortKey::Modified);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["new.txt", "a-tie.txt", "b-tie.txt", "old.txt", "unknown.txt"]);
    }

    #[test]
    fn folders_first_wins_over_type_and_modified() {
        // model.ts :154-155: the dirs-first gate returns before the sort
        // key under foldersFirst.
        let dir = Path::new("/");
        for key in [SortKey::Type, SortKey::Modified] {
            let mut entries = vec![
                file_with(dir, "latest.rs", 900.0),
                entry(dir, "zdir", EntryKind::Dir),
                file_with(dir, "aaa.txt", 100.0),
            ];
            TreeModel::sort_entries(&mut entries, true, key);
            assert_eq!(entries[0].name, "zdir", "dir first under {key:?}");
            assert_eq!(entries[1].name, "latest.rs", "mtime desc under {key:?}");
            assert_eq!(entries[2].name, "aaa.txt");
        }
        // Without foldersFirst the dirs mix into the sort.
        let mut entries = vec![
            file_with(dir, "latest.rs", 900.0),
            entry(dir, "zdir", EntryKind::Dir),
            file_with(dir, "aaa.txt", 100.0),
        ];
        TreeModel::sort_entries(&mut entries, false, SortKey::Modified);
        assert_eq!(entries[0].name, "latest.rs");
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
        // Skip the root row: its name comes from a random tempdir and can
        // accidentally contain the query.
        let rows: Vec<_> = rows.into_iter().skip(1).collect();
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
                .filter(&[Row {
                    path: PathBuf::from("/any"),
                    name: "gamma.rs".into(),
                    is_dir: false,
                    depth: 0,
                    size: 0,
                    mtime_ms: 0.0,
                }])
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
    fn context_menu_order_matches_the_ts_positions() {
        let labels = ProjectTree::menu_labels();
        // contextMenu.ts:266 New heads the menu, :354 Delete after the
        // Refactor submenu, :389 Open In, :437 Local History, :449 reload,
        // :531 File Color last.
        assert_eq!(labels.first(), Some(&"New"));
        assert_eq!(labels.last(), Some(&"File Color"));
        let at = |key: &str| labels.iter().position(|l| *l == key).unwrap();
        assert!(at("Undo Move / Rename") < at("Cut"));
        assert!(at("Cut") < at("Copy") && at("Copy") < at("Paste"));
        assert!(at("Paste") < at("Jump to Source"));
        assert!(at("Find Usages of File") < at("Find in Folder…"));
        assert!(at("Find in Folder…") < at("Replace in Files…"));
        assert!(at("Replace in Files…") < at("Rename…"));
        assert!(at("Rename…") < at("Delete…"));
        assert!(at("Delete…") < at("Reformat Code"));
        assert!(at("Reformat Code") < at("Open In"));
        assert!(at("Open In") < at("Local History: Show History"));
        assert!(at("Local History: Show History") < at("Reload from Disk"));
        assert!(at("Reload from Disk") < at("Reload Project Tree from Disk"));
        assert!(at("Path From Repository Root") < at("Copy Reference"));
        assert!(at("Copy Reference") < at("Build Module"));
        assert!(at("Browse Remote Host") < at("Compare File with Editor"));
    }

    #[test]
    fn context_menu_census_rows_present() {
        let labels = ProjectTree::menu_labels();
        // The census's 18 rows the menu wires: every one either drains
        // live or states its gap; none is missing from the order list.
        for key in [
            "New",
            "Undo Move / Rename",
            "Find in Folder…",
            "Open In",
            "Local History: Show History",
            "Reload from Disk",
            "Reload Project Tree from Disk",
            "Copy Path",
            "Copy Reference",
            "Mark File as",
            "File Color",
        ] {
            assert!(labels.contains(&key), "menu row {key} missing");
        }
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

    #[test]
    fn builtin_rows_filter_engine_panes_by_availability() {
        // HeaderActions.tsx:31: no engine, only the five plain modes.
        let plain = ViewMode::builtin_rows(false, false);
        assert_eq!(
            plain.iter().map(|(_, label)| *label).collect::<Vec<_>>(),
            ["Project", "Project Files", "Open Files", "All Changed Files", "Scratches and Consoles"]
        );
        // Engine panes lead the menu when available.
        let engines = ViewMode::builtin_rows(true, true);
        assert!(matches!(engines[0], (ViewMode::Unity, _)));
        assert!(matches!(engines[1], (ViewMode::Unreal, _)));
        assert_eq!(engines.len(), plain.len() + 2);
        assert_eq!(ViewMode::builtin_rows(true, false).len(), plain.len() + 1);
    }

    #[test]
    fn filtered_modes_match_the_ts_set() {
        // isFilteredMode (HeaderActions.tsx:7): open, changed, scope.
        assert!(!ViewMode::Project.is_filtered());
        assert!(!ViewMode::ProjectFiles.is_filtered());
        assert!(ViewMode::OpenFiles.is_filtered());
        assert!(ViewMode::ChangedFiles.is_filtered());
        assert!(ViewMode::Scope("s".into()).is_filtered());
    }

    #[test]
    fn mode_label_is_the_scope_name_or_mode_text() {
        // useProjectTitleMenu's label: scope name, else mode label, else
        // the "Project" fallback (an empty catalog returns the key).
        let tx = ide_gpui::platform::i18n::TextCatalogs::for_tests();
        assert_eq!(ViewMode::Scope("Tests".into()).label(&tx), "Tests");
        assert_eq!(ViewMode::OpenFiles.label(&tx), "Open Files");
        assert_eq!(ViewMode::Project.label(&tx), "Project");
    }

    #[test]
    fn paths_rows_builds_ancestor_dirs_and_depths() {
        // buildPathsModel (model.ts): root row, one row per ancestor dir,
        // the files under them, depth by component count.
        let root = PathBuf::from("/proj");
        let rows = paths_rows(&root, "proj", &[root.join("src/a/x.rs"), root.join("src/b/y.rs"), root.join("z.rs")]);
        assert_eq!(
            rows[0],
            Row { path: root.clone(), name: "proj".into(), is_dir: true, depth: 0, size: 0, mtime_ms: 0.0 }
        );
        let names: Vec<&str> = rows[1..].iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["src", "a", "b", "x.rs", "y.rs", "z.rs"]);
        let src = rows.iter().find(|r| r.name == "src").unwrap();
        assert_eq!(src.depth, 1);
        let x = rows.iter().find(|r| r.name == "x.rs").unwrap();
        assert_eq!(x.depth, 3);
        assert!(x.path.ends_with("src/a/x.rs"));
    }
}
