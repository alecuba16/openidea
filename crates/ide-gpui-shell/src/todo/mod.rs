//! TODO tool window (src/features/todo): the project's TODO/FIXME-style
//! comments, found by one `search_start` scan with the TS query
//! (platform/todo.ts buildTodoQuery: enabled keywords, word-bounded
//! alternation, commentsOnly). Rows grouped by file, arrow navigation,
//! Enter/click opens the item's line — the problems pane's list machinery
//! on the find search feed.

pub mod settings;

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::RequestId;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::search::SearchEvent;
use ide_search::{SearchQuery, SearchScope};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Spinner glyph for the scanning state (Tree.tsx's Spinner stand-in).
const SPINNER_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2v4"/><path d="m16.2 7.8 2.9-2.9"/><path d="M18 12h4"/><path d="m16.2 16.2 2.9 2.9"/><path d="M12 18v4"/><path d="m4.9 19.1 2.9-2.9"/><path d="M2 12h4"/><path d="m4.9 4.9 2.9 2.9"/></svg>"#;
/// Toolbar rail glyphs (TodoView.tsx's IconButtons, ui/icons.tsx paths).
const EXPAND_ALL_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m7 20 5-5 5 5"/><path d="m7 4 5 5 5-5"/></svg>"#;
const COLLAPSE_ALL_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m17 20-5-5-5 5"/><path d="m17 4-5 5-5-5"/></svg>"#;
const FILTER_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="22 3 2 3 10 12.46 10 19 14 21 14 12.46 22 3"/></svg>"#;
const CASE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><text x="4" y="18" font-size="14" fill="currentColor" font-family="sans-serif">Aa</text></svg>"#;
const REFRESH_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-2.64-6.36"/><path d="M21 3v6h-6"/></svg>"#;
const ELLIPSIS_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.6"/><circle cx="12" cy="12" r="1.6"/><circle cx="19" cy="12" r="1.6"/></svg>"#;

/// Group-header chevrons, Tree.module.css .chevron's lucide paths.
const CHEVRON_RIGHT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
const CHEVRON_DOWN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;

/// todo.ts DEFAULT_PATTERNS: the shipped enabled keywords.
pub const DEFAULT_KEYWORDS: [&str; 4] = ["TODO", "FIXME", "HACK", "XXX"];

/// Row height, the problems pane's --h-row rhythm.
pub const ROW_HEIGHT: f32 = 24.0;

/// TodoView.tsx Tab: the scope the list filters to. The TS review tabs
/// (activeReview) are deferred with the review flow, which the shell does
/// not have; the three scan scopes port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodoScope {
    Project,
    CurrentFile,
    Changes,
}

impl TodoScope {
    /// TodoTabs' item order (TodoView.tsx:501-503).
    pub const ALL: [TodoScope; 3] = [TodoScope::Project, TodoScope::CurrentFile, TodoScope::Changes];

    pub fn label_key(self) -> &'static str {
        match self {
            TodoScope::Project => "Project",
            TodoScope::CurrentFile => "Current File",
            TodoScope::Changes => "Changes",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "project" => Some(Self::Project),
            "file" => Some(Self::CurrentFile),
            "changes" => Some(Self::Changes),
            _ => None,
        }
    }

    /// useTodoGroups(tab): the items the scope's list holds. Current File
    /// needs an open file, Changes the VCS change set (groupTodos' `paths`
    /// filter, TodoView.tsx:254); both degrade to empty rather than lying.
    fn rows<'a>(
        self,
        rows: &'a TodoRows,
        current: Option<&'a Path>,
        changed: &std::collections::HashSet<PathBuf>,
    ) -> Vec<&'a TodoItem> {
        let flat = rows.flat();
        match self {
            TodoScope::Project => flat,
            TodoScope::CurrentFile => match current {
                Some(current) => flat.into_iter().filter(|item| item.path == current).collect(),
                None => Vec::new(),
            },
            TodoScope::Changes => flat.into_iter().filter(|item| changed.contains(&item.path)).collect(),
        }
    }
}

/// changedPaths (model.ts:84) + localChangedPaths (contributions.ts:2538):
/// the chosen list's changed paths, the active list when unset or gone,
/// every changed file when there is only one list or none (the per-list
/// cut only matters with the chooser, TodoView.tsx:299).
fn changed_paths_set(
    list_count: usize,
    state: Option<&ide_vcs::ChangelistState>,
    active_id: Option<String>,
    selected: Option<&str>,
    rows: &[(PathBuf, String)],
) -> std::collections::HashSet<PathBuf> {
    if list_count < 2 {
        return rows.iter().map(|(path, _)| path.clone()).collect();
    }
    let Some(state) = state else {
        return rows.iter().map(|(path, _)| path.clone()).collect();
    };
    let chosen = selected
        .filter(|id| state.lists.iter().any(|l| l.id == *id))
        .map(str::to_string)
        .or(active_id)
        .unwrap_or_default();
    rows.iter()
        .filter(|(_, rel)| crate::vcs::changelists::list_of(state, rel) == chosen)
        .map(|(path, _)| path.clone())
        .collect()
}

/// One TODO comment, todo.ts TodoItem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoItem {
    pub path: PathBuf,
    /// 0-based line.
    pub line: u32,
    /// UTF-16 column of the keyword.
    pub col: u32,
    pub keyword: String,
    /// Comment preview beginning at the keyword, closing markers trimmed
    /// (todo.ts cleanText).
    pub text: String,
}

/// todo.ts todoRegexSource: longest-first, word-bounded alternation of the
/// enabled keywords, escaped; None when no keyword is active.
pub fn todo_regex(keywords: &[&str]) -> Option<String> {
    let mut kws: Vec<&str> = keywords.iter().map(|k| k.trim()).filter(|k| !k.is_empty()).collect();
    kws.sort_by_key(|k| std::cmp::Reverse(k.len()));
    if kws.is_empty() {
        return None;
    }
    let escaped: Vec<String> = kws
        .iter()
        .map(|k| k.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_string() } else { format!("\\{c}") }).collect())
        .collect();
    Some(format!(r"\b({})\b", escaped.join("|")))
}

/// buildTodoQuery (todo.ts): the project-scope scan the tool window runs,
/// case sensitivity from the settings store.
pub fn todo_query(keywords: &[&str], case_sensitive: bool) -> Option<SearchQuery> {
    let pattern = todo_regex(keywords)?;
    Some(SearchQuery {
        pattern,
        is_regex: true,
        case_sensitive,
        whole_word: false,
        include: Vec::new(),
        exclude: Vec::new(),
        scope: SearchScope::Project,
        max_matches: 0,
        context: Default::default(),
        include_excluded: false,
        skip_large_files: true,
    })
}

/// todo.ts looksLikeComment, commentsOnly: the text before the keyword must
/// carry a comment marker. Simplified to the marker set: // /* <!-- # -- {-
/// (* anywhere after whitespace, or * ; % """ ''' at line start.
pub fn looks_like_comment(prefix: &str) -> bool {
    let inline = ["//", "/*", "<!--", "#", "--", "{-", "("].iter().any(|m| {
        prefix.contains(m) && (prefix.trim_start().starts_with(m.trim()) || has_leading_space_before(prefix, m))
    });
    let line_start = ["*", ";", "%"].iter().any(|m| prefix.trim_start().starts_with(*m))
        || prefix.contains("\"\"\"")
        || prefix.contains("'''");
    inline || line_start
}

fn has_leading_space_before(prefix: &str, marker: &str) -> bool {
    match prefix.find(marker) {
        Some(i) => prefix[..i].chars().rev().any(|c| c.is_whitespace()),
        None => false,
    }
}

/// todo.ts cleanText: trailing closing markers and whitespace trimmed.
pub fn clean_text(text: &str) -> String {
    let trimmed = text.trim_end();
    ["*/", "-->", "-}", "*)", "\"\"\"", "'''"]
        .iter()
        .find_map(|m| trimmed.strip_suffix(m))
        .unwrap_or(trimmed)
        .trim_end()
        .to_string()
}

/// UTF-16 column to byte index, the boundary-safe way to slice line text
/// built from ide-search ranges (AGENTS.md: IPC offsets are UTF-16).
fn utf16_to_char(text: &str, utf16_col: u32) -> usize {
    let mut units = 0u32;
    for (idx, c) in text.char_indices() {
        if units >= utf16_col {
            return idx;
        }
        units += c.len_utf16() as u32;
    }
    text.len()
}

/// itemsFromMatches (todo.ts): a file's search matches become TODO items
/// when the matched keyword is one of the configured ones and, commentsOnly,
/// its prefix looks like a comment. The keyword set / commentsOnly gate come
/// from the settings store (enabled patterns), matching stays case-folded
/// client-side the way todo.ts findPattern folds when caseSensitive is off.
pub fn items_from_matches(
    path: &Path,
    file: &ide_search::FileMatches,
    keywords: &[String],
    comments_only: bool,
) -> Vec<TodoItem> {
    let mut out = Vec::new();
    for lm in &file.matches {
        for (start_u16, end_u16) in &lm.ranges {
            // Ranges are UTF-16 columns (ide-search LineMatch), not byte
            // offsets: convert before slicing or multibyte text panics.
            let (start, end) = (utf16_to_char(lm.text.as_str(), *start_u16), utf16_to_char(lm.text.as_str(), *end_u16));
            let matched = &lm.text[start..end];
            let Some(keyword) = keywords.iter().find(|k| k.as_str() == matched) else { continue };
            if comments_only && !looks_like_comment(&lm.text[..start]) {
                continue;
            }
            out.push(TodoItem {
                path: path.to_path_buf(),
                line: lm.line,
                col: lm.text_offset + *start_u16,
                keyword: keyword.clone(),
                text: clean_text(&lm.text[start..]),
            });
        }
    }
    out
}

/// The window's flat rows, grouped by file (TodoView groups by path).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TodoRows {
    pub files: BTreeMap<PathBuf, Vec<TodoItem>>,
}

impl TodoRows {
    pub fn count(&self) -> usize {
        self.files.values().map(Vec::len).sum()
    }

    pub fn push(&mut self, items: Vec<TodoItem>) {
        for item in items {
            self.files.entry(item.path.clone()).or_default().push(item);
        }
    }

    /// Flat selection order: file group, then line order inside it.
    pub fn flat(&self) -> Vec<&TodoItem> {
        self.files.values().flat_map(|v| v.iter()).collect()
    }
}

/// What the window tells the shell about; the list's open stays the only
/// row action, the gear rows and Edit Filters… route through it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TodoToolWindowEvent {
    OpenFile(PathBuf, u32, u32),
    /// Edit Filters… (todoFilterMenu.ts): open Settings on the TODO page.
    EditFilters,
}

/// The tool window: scan on open, list grouped by file, keyboard rows.
pub struct TodoToolWindow {
    theme: IslandsTheme,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    root: PathBuf,
    rows: TodoRows,
    selected: usize,
    scanning: bool,
    request: Option<RequestId>,
    error: Option<String>,
    /// Scope selector tab, useTodoView's `tab` (TodoView.tsx:501-503).
    scope: TodoScope,
    /// The open file the Current File tab filters to (useEditorRegistry's
    /// active path); None until the shell feeds it.
    current_file: Option<PathBuf>,
    /// The VCS-changed files the Changes tab filters to (useChangedPaths,
    /// TodoView.tsx:231: the chosen change list's files; empty without VCS):
    /// absolute path with its repo-relative form, the changelist lookup key.
    changed_rows: Vec<(PathBuf, String)>,
    /// The change lists (useLocalChanges' lists), loaded over
    /// `vcs_changelists_load`; the bar shows with more than one (TodoView.tsx:299).
    changelists: Vec<ChangelistChoice>,
    /// The loaded lists' full state, the per-file lookup's source.
    changelist_state: Option<ide_vcs::ChangelistState>,
    /// The active list's id (initialChangelists' active).
    active_changelist: String,
    /// The Changes tab's chosen list (TodoView's `changelist`; None falls
    /// back to the active one, TodoView.tsx:312 / changedPaths).
    selected_changelist: Option<String>,
    /// The chooser's menu, the agent chip's PopupMenu pattern (agents/home.rs:553).
    changelist_menu: Option<gpui_kit::Entity<PopupMenu>>,
    changelist_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The changelist load slot (cx.spawn into Option<Task<()>>).
    _load: Option<gpui_kit::Task<()>>,
    scope_focus_handles: [FocusHandle; 3],
    /// useTodoViewOptions (TodoView.tsx:174-191): the pane's ⋮ gear rows.
    /// Not persisted (the TS store keeps them in localStorage; the pane
    /// options are view-local until the settings page owns them).
    show_preview: bool,
    autoscroll: bool,
    /// useTodoView's filter selection (`filterId`) and hidden keywords
    /// (`hidden`): a picked filter narrows the keywords, hidden ones toggle
    /// off one by one, None + empty = Show All.
    filter_id: Option<String>,
    hidden_keywords: std::collections::BTreeSet<String>,
    /// The filter / gear popup, when open (the changelist chip pattern).
    menu: Option<gpui_kit::Entity<PopupMenu>>,
    menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The preview pane's selection + load, the problems pane's shape
    /// (problems/mod.rs load_preview): path-keyed, stale loads drop.
    preview: Result<Option<String>, String>,
    preview_path: Option<PathBuf>,
    preview_line: u32,
    preview_running: bool,
    _preview_load: Option<gpui_kit::Task<()>>,
    preview_scroll_handle: ScrollHandle,
    /// Collapsed file groups (useTodoView `collapsed`): a group hides its
    /// items when its path is in the set.
    collapsed: std::collections::BTreeSet<PathBuf>,
}

/// One change list with its changed-file count (LocalChangelist + files.length,
/// contributions.ts:2520: name, active; the count from the loaded rows).
#[derive(Clone, Debug, PartialEq, Eq)]
struct ChangelistChoice {
    id: String,
    name: String,
    files: usize,
}

impl EventEmitter<TodoToolWindowEvent> for TodoToolWindow {}

impl TodoToolWindow {
    pub fn new(root: PathBuf, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let mut pane = Self {
            theme,
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            root,
            rows: TodoRows::default(),
            selected: 0,
            scanning: false,
            request: None,
            error: None,
            scope: TodoScope::Project,
            current_file: None,
            changed_rows: Vec::new(),
            changelists: Vec::new(),
            changelist_state: None,
            active_changelist: crate::vcs::changelists::DEFAULT_LIST_ID.to_string(),
            selected_changelist: None,
            changelist_menu: None,
            changelist_menu_at: gpui_kit::point(px(0.), px(0.)),
            _load: None,
            scope_focus_handles: [crate::tabbable(cx), crate::tabbable(cx), crate::tabbable(cx)],
            // TodoView.tsx:191 defaults: preview on, autoscroll on.
            show_preview: true,
            autoscroll: true,
            filter_id: None,
            hidden_keywords: std::collections::BTreeSet::new(),
            menu: None,
            menu_at: gpui_kit::point(px(0.), px(0.)),
            preview: Ok(None),
            preview_path: None,
            preview_line: 0,
            preview_running: false,
            _preview_load: None,
            preview_scroll_handle: ScrollHandle::new(),
            collapsed: std::collections::BTreeSet::new(),
        };
        pane.scan(cx);
        pane.refresh_changelists(cx);
        pane
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// setTab (TodoView.tsx:501-503): the scope tab to filter the list by.
    pub fn select_scope(&mut self, scope: TodoScope, cx: &mut Context<Self>) {
        self.scope = scope;
        self.selected = 0;
        cx.notify();
    }

    /// The active scope, for actions.
    pub fn scope(&self) -> TodoScope {
        self.scope
    }

    /// The stripe badge (useTodoBadge, TodoView.tsx:361): the project
    /// scope's item count, `None` at zero like the TS `n || null`.
    pub fn badge_count(&self) -> Option<usize> {
        let changed = self.changes_set();
        let n = TodoScope::Project.rows(&self.rows, self.current_file.as_deref(), &changed).len();
        (n > 0).then_some(n)
    }

    /// The open file the Current File tab filters to (useEditorRegistry's
    /// active path feeding TodoTabs' file basename).
    pub fn set_current_file(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.current_file = path;
        self.selected = 0;
        cx.notify();
    }

    /// The VCS-changed files the Changes tab filters to (setLocalChanges
    /// feeding useChangedPaths, TodoView.tsx:231-235): the shell feeds the
    /// loaded status rows (absolute path + rel form) after every refresh
    /// cycle; the per-list counts reload with them.
    pub fn set_changed_paths(&mut self, rows: Vec<(PathBuf, String)>, cx: &mut Context<Self>) {
        self.changed_rows = rows;
        self.selected = 0;
        self.refresh_changelists(cx);
    }

    /// changedPaths (model.ts:84) + localChangedPaths: the chosen list's
    /// changed paths, the active list when unset or gone, every changed
    /// file when there is only one list or none (the per-list cut only
    /// matters with the chooser, TodoView.tsx:299).
    fn changes_set(&self) -> std::collections::HashSet<PathBuf> {
        changed_paths_set(
            self.changelists.len(),
            self.changelist_state.as_ref(),
            self.changelists
                .iter()
                .find(|l| l.id == self.active_changelist)
                .map(|l| l.id.clone())
                .or_else(|| self.changelists.first().map(|l| l.id.clone())),
            self.selected_changelist.as_deref(),
            &self.changed_rows,
        )
    }

    /// The chosen list's id (TodoView.tsx:312: selected, else active, else
    /// the first list).
    fn chosen_changelist(&self) -> String {
        self.selected_changelist
            .as_deref()
            .filter(|id| self.changelists.iter().any(|l| l.id == *id))
            .map(str::to_string)
            .or_else(|| {
                self.changelists
                    .iter()
                    .find(|l| l.id == self.active_changelist)
                    .map(|l| l.id.clone())
                    .or_else(|| self.changelists.first().map(|l| l.id.clone()))
            })
            .unwrap_or_default()
    }

    /// setChangelist (TodoView.tsx:318): the Changes tab's chosen list.
    pub fn select_changelist(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.selected_changelist = id;
        self.selected = 0;
        self.changelist_menu = None;
        cx.notify();
    }

    /// Loads the change lists (vcs_changelists_load) and keeps each list's
    /// changed-file count in step (useLocalChanges' lists over the vcs
    /// pane's rows). A gone selection falls back to the active list.
    fn refresh_changelists(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        self._load = Some(cx.spawn(async move |this, cx| {
            let state = ide_host::ops::vcs::vcs_changelists_load(&host, WindowRegistry::MAIN).await;
            let _ = this.update(cx, move |pane: &mut Self, cx| {
                let Ok(state) = state else { return };
                pane.active_changelist = crate::vcs::changelists::active_list(&state).id;
                pane.changelist_state = Some(state);
                pane.recount(cx);
            });
        }));
    }

    /// Recomputes the lists' file counts from the current rows and the
    /// loaded state, then drops a selection that no longer exists.
    fn recount(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.changelist_state.clone() else { return };
        self.changelists = state
            .lists
            .iter()
            .map(|list| ChangelistChoice {
                id: list.id.clone(),
                name: list.name.clone(),
                files: self
                    .changed_rows
                    .iter()
                    .filter(|(_, rel)| crate::vcs::changelists::list_of(&state, rel) == list.id)
                    .count(),
            })
            .collect();
        if let Some(id) = self.selected_changelist.as_deref()
            && !self.changelists.iter().any(|l| l.id == id)
        {
            self.selected_changelist = None;
        }
        self.selected = 0;
        cx.notify();
    }

    /// The items the active scope shows (useTodoGroups(tab)), refiltered
    /// client-side from the one project scan and by the keyword filter
    /// (todoFilterKeywords + hidden, TodoView.tsx:427-439).
    fn scoped_rows(&self) -> Vec<&TodoItem> {
        let changed = self.changes_set();
        self.scope
            .rows(&self.rows, self.current_file.as_deref(), &changed)
            .into_iter()
            .filter(|item| !self.hidden_keywords.contains(item.keyword.trim()))
            .collect()
    }

    /// The keywords the filter menu offers: the picked filter's narrowing
    /// when one is selected, else every active pattern keyword (keywordFilter,
    /// TodoView.tsx:222-228). Used by the filter menu's checks.
    #[allow(dead_code)]
    fn offered_keywords(&self) -> Vec<String> {
        let settings = settings::store().get();
        settings
            .filter_keywords(self.filter_id.as_deref())
            .unwrap_or_else(|| settings.active_patterns().into_iter().map(|p| p.keyword.trim().to_string()).collect())
    }

    /// Sets the filter selection and clears the hidden set (showAll then
    /// setTodoFilterSelection, TodoView.tsx:433-435).
    pub fn select_filter(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.filter_id = id;
        self.hidden_keywords.clear();
        self.selected = 0;
        cx.notify();
    }

    /// Toggles one keyword in the hidden set (toggleKeyword); picking a
    /// keyword of a filter drops the filter first, as in TodoView.tsx:437-444.
    pub fn toggle_keyword(&mut self, keyword: String, cx: &mut Context<Self>) {
        if self.filter_id.is_some() {
            self.filter_id = None;
            self.hidden_keywords.clear();
        }
        if !self.hidden_keywords.remove(keyword.trim()) {
            self.hidden_keywords.insert(keyword.trim().to_string());
        }
        self.selected = 0;
        cx.notify();
    }

    /// Expand All / Collapse All (TodoView.tsx:452-453's setShownCollapsed).
    pub fn set_all_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        if collapsed {
            self.collapsed = self.rows.files.keys().cloned().collect();
        } else {
            self.collapsed.clear();
        }
        cx.notify();
    }

    /// Toggles one file group's collapsed state (a group header click).
    fn toggle_group(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&path) {
            self.collapsed.insert(path);
        }
        cx.notify();
    }

    /// Match Case (TodoView.tsx:473-476): flips the stored flag and rescans.
    pub fn toggle_match_case(&mut self, cx: &mut Context<Self>) {
        settings::store().update(|s| s.case_sensitive = !s.case_sensitive);
        self.scan(cx);
    }

    /// Refresh (TodoView.tsx:478-481): rescan, disabled while scanning.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.scanning {
            self.scan(cx);
        }
    }

    /// Loads the selected row's file for the preview pane (the problems
    /// pane's load_preview shape: path-keyed, stale loads drop at fold).
    fn load_preview(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.scoped_rows().get(self.selected).cloned() else { return };
        let item_path = item.path.clone();
        if self.preview_running && self.preview_path.as_ref() == Some(&item_path) {
            self.preview_line = item.line;
            return;
        }
        let line = item.line;
        self.preview_path = Some(item_path.clone());
        self.preview = Ok(None);
        self.preview_running = true;
        let spawn = crate::problems::spawn_read_text(cx, item_path.clone());
        let drain = cx.spawn(async move |this, cx| {
            let result = spawn.await.unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update(cx, move |pane: &mut Self, cx| {
                pane.preview_running = false;
                if pane.preview_path.as_ref() != Some(&item_path) {
                    return;
                }
                pane.preview = result.map(Some).map_err(|e| e.to_string());
                pane.preview_line = line;
                cx.notify();
            });
        });
        self._preview_load = Some(drain);
    }

    /// The preview strip (PreviewEditor.tsx): the selected item's file lines
    /// around its line, the problems pane's preview_pane shape.
    fn preview_pane(&self) -> Option<impl IntoElement> {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let text = match &self.preview {
            Ok(None) => return None,
            Ok(Some(text)) => text,
            Err(e) => {
                return Some(
                    div()
                        .id("todo-preview")
                        .flex_none()
                        .h(px(120.))
                        .border_t_1()
                        .border_color(theme.hairline())
                        .p(px(spacing.two))
                        .child(
                            Label::new(e.clone())
                                .id("todo-preview-error")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.danger()),
                        ),
                );
            }
        };
        let rows = crate::problems::preview_lines(text, self.preview_line);
        if rows.is_empty() {
            return None;
        }
        let line = self.preview_line;
        Some(
            div()
                .id("todo-preview")
                .flex_none()
                .h(px(120.))
                .overflow_y_scroll()
                .track_scroll(&self.preview_scroll_handle)
                .border_t_1()
                .border_color(theme.hairline())
                .px(px(spacing.two))
                .py(px(spacing.one))
                .flex()
                .flex_col()
                .children(rows.into_iter().map(move |(no, text)| {
                    let center = no == line + 1;
                    div()
                        .id(gpui_kit::gpui::SharedString::from(format!("todo-preview-line-{no}")))
                        .flex()
                        .gap(px(spacing.one_half))
                        .overflow_hidden()
                        .child(
                            Label::new(no.to_string())
                                .id(gpui_kit::gpui::SharedString::from(format!("todo-preview-no-{no}")))
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                        .child(
                            Label::new(text)
                                .id(gpui_kit::gpui::SharedString::from(format!("todo-preview-text-{no}")))
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_small))
                                .text_color(if center { theme.ink() } else { theme.ink_secondary() }),
                        )
                })),
        )
    }

    /// The gear menu (useTodoHeaderMenu): Show Preview, Autoscroll to
    /// Source, checked against the pane's live flags.
    fn open_gear_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.is_some() {
            self.menu = None;
            cx.notify();
            return;
        }
        let show_preview = self.show_preview;
        let autoscroll = self.autoscroll;
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            let tx = i18n::text_catalogs(_cx);
            menu = menu
                .item(PopupMenuItem::new(tx.tx("Show Preview", &[])).checked(show_preview).on_click({
                    let weak = weak.clone();
                    move |_, _, cx: &mut gpui_kit::App| {
                        weak.update(cx, |pane, cx| {
                            pane.show_preview = !pane.show_preview;
                            cx.notify();
                        })
                        .ok();
                    }
                }))
                .item(PopupMenuItem::new(tx.tx("Autoscroll to Source", &[])).checked(autoscroll).on_click({
                    let weak = weak.clone();
                    move |_, _, cx: &mut gpui_kit::App| {
                        weak.update(cx, |pane, cx| {
                            pane.autoscroll = !pane.autoscroll;
                            cx.notify();
                        })
                        .ok();
                    }
                }));
            menu
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.menu = Some(menu);
        self.menu_at = position;
        cx.notify();
    }

    /// The filter menu (todoFilterMenu.ts): Show All, one row per saved
    /// filter, the Filter by Keyword submenu, Edit Filters…
    fn open_filter_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.is_some() {
            self.menu = None;
            cx.notify();
            return;
        }
        let selected = self.filter_id.clone();
        let hidden: Vec<String> = self.hidden_keywords.iter().cloned().collect();
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let menu = PopupMenu::build(window, cx, move |mut menu, window, cx| {
            let tx = i18n::text_catalogs(cx);
            let stored = settings::store().get();
            // Show All: no filter, nothing hidden (todoFilterChoices).
            let show_all = selected.is_none() && hidden.is_empty();
            menu = menu.item(PopupMenuItem::new(tx.tx("Show All", &[])).checked(show_all).on_click({
                let weak = weak.clone();
                move |_, _, cx: &mut gpui_kit::App| {
                    weak.update(cx, |pane, cx| pane.select_filter(None, cx)).ok();
                }
            }));
            for filter in &stored.filters {
                let id = filter.id.clone();
                let empty = stored.filter_keywords(Some(id.as_str())).map(|k| k.is_empty()).unwrap_or(true);
                let weak = weak.clone();
                let is_selected = Some(id.clone()) == selected;
                menu =
                    menu.item(PopupMenuItem::new(filter.name.clone()).checked(is_selected).disabled(empty).on_click({
                        let weak = weak.clone();
                        move |_, _, cx: &mut gpui_kit::App| {
                            weak.update(cx, |pane, cx| pane.select_filter(Some(id.clone()), cx)).ok();
                        }
                    }));
            }
            // Filter by Keyword: one checked row per active pattern keyword
            // (TodoView.tsx:423-445's submenu).
            let patterns: Vec<String> =
                stored.active_patterns().into_iter().map(|p| p.keyword.trim().to_string()).collect();
            // todoFilterKeywords: a selected filter's narrowing, else None.
            let offered = stored.filter_keywords(selected.as_deref());
            let keyword_label = tx.tx("Filter by Keyword", &[]).to_string();
            let edit_label = tx.tx("Edit Filters…", &[]).to_string();
            let keyword_menu = menu.submenu(keyword_label, window, cx, {
                let weak = weak.clone();
                move |m, _window, _cx| {
                    let mut m = m;
                    for keyword in &patterns {
                        let checked =
                            offered.as_ref().map(|o| o.contains(keyword)).unwrap_or(!hidden.contains(keyword));
                        let weak = weak.clone();
                        let kw = keyword.clone();
                        m = m.item(PopupMenuItem::new(kw.clone()).checked(checked).on_click(
                            move |_, _, cx: &mut gpui_kit::App| {
                                weak.update(cx, |pane, cx| pane.toggle_keyword(kw.clone(), cx)).ok();
                            },
                        ));
                    }
                    m
                }
            });
            keyword_menu.separator().item(PopupMenuItem::new(edit_label).on_click({
                let weak = weak.clone();
                move |_, _, cx: &mut gpui_kit::App| {
                    weak.update(cx, |_, cx| cx.emit(TodoToolWindowEvent::EditFilters)).ok();
                }
            }))
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.menu = Some(menu);
        self.menu_at = position;
        cx.notify();
    }

    /// One search_start scan (store.ts scanProject): streamed file matches
    /// fold into `rows` batched, the summary ends the run.
    fn scan(&mut self, cx: &mut Context<Self>) {
        let stored = settings::store().get();
        let keywords: Vec<String> =
            stored.active_patterns().into_iter().map(|p| p.keyword.trim().to_string()).collect();
        let comments_only = stored.comments_only;
        let Some(query) = todo_query(&keywords.iter().map(String::as_str).collect::<Vec<_>>(), stored.case_sensitive)
        else {
            self.error = Some("no TODO keywords".into());
            return;
        };
        let request = ipc::next_request_id();
        self.request = Some(request);
        self.scanning = true;
        self.rows = TodoRows::default();
        self.selected = 0;
        let host = ipc::host(cx);
        let queue: Arc<Mutex<Vec<SearchEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let stream = ipc::Stream::new(cx, request);
        let events = queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            let Ok(event) = serde_json::from_value::<SearchEvent>(value.clone()) else { return };
            events.lock().unwrap().push(event);
        }));
        let channel = stream.ops_channel::<SearchEvent>();
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let _subscription = subscription;
            let _ = ide_host::ops::search::search_start(&host, WindowRegistry::MAIN, request, query, channel).await;
            let events: Vec<SearchEvent> = std::mem::take(&mut *queue.lock().unwrap());
            let _ = this.update(cx, move |pane, cx| {
                pane.scanning = false;
                pane.request = None;
                for event in &events {
                    if let SearchEvent::File { file } = event {
                        pane.rows.push(items_from_matches(&root, file, &keywords, comments_only));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let flat = self.scoped_rows();
        if flat.is_empty() {
            return;
        }
        match event.keystroke.key.as_ref() {
            "down" | "up" => {
                let delta = if event.keystroke.key == "down" { 1 } else { usize::MAX };
                self.selected = self.selected.wrapping_add(delta) % flat.len();
                self.load_preview(cx);
                cx.notify();
            }
            "enter" => self.open_selected(window, cx),
            _ => {}
        }
    }

    fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let flat = self.scoped_rows();
        let Some(item) = flat.get(self.selected) else { return };
        cx.emit(TodoToolWindowEvent::OpenFile(item.path.clone(), item.line, item.col));
        window.prevent_default();
    }

    /// One header icon button, the tree's header_button_static shape: an
    /// 18px target with a 16px icon, focus-visible ring. The handler runs
    /// on the pane through its weak handle (the kit's on_click hands out
    /// an App).
    fn header_button(
        id: &'static str,
        label: String,
        icon: &'static [u8],
        on_click: impl Fn(&mut Window, &mut gpui_kit::App) + Clone + 'static,
    ) -> impl IntoElement {
        let theme = IslandsTheme::light();
        let on_click = std::rc::Rc::new(on_click);
        div()
            .id(gpui_kit::gpui::ElementId::Name(format!("todo-header-{id}").into()))
            .role(Role::Button)
            .tab_index(0)
            .aria_label(label)
            .flex()
            .items_center()
            .justify_center()
            .size(px(18.))
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .child(Icon::default().data(icon).with_size(px(16.)).text_color(theme.ink_secondary()))
            .on_click(move |_, window, cx: &mut gpui_kit::App| {
                on_click(window, cx);
            })
    }

    /// A file group header (TodoView.tsx's group rows): the collapse
    /// chevron, the file name, the item count on the right.
    fn group_header(
        &self,
        #[allow(clippy::ptr_arg)] path: &PathBuf,
        count: usize,
        collapsed: bool,
        cx: &Context<Self>,
    ) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let path = path.clone();
        div()
            .id(gpui_kit::gpui::SharedString::from(format!("todo-group-{}", path.display())))
            .role(Role::ListItem)
            .flex()
            .flex_none()
            .h(px(ROW_HEIGHT))
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .bg(theme.palette.bg_stripe)
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                pane.toggle_group(path.to_path_buf(), cx);
            }))
            .child(
                Icon::default()
                    .data(if collapsed { CHEVRON_RIGHT_SVG } else { CHEVRON_DOWN_SVG })
                    .with_size(px(14.))
                    .text_color(theme.ink_faint()),
            )
            .child(
                Label::new(name)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                div().flex_1().child(
                    Label::new(count.to_string())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            )
            .into_any_element()
    }

    fn row(&self, index: usize, item: &TodoItem, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let selected = index == self.selected;
        let index_for_click = index;
        let path = item.path.clone();
        let line = item.line;
        let col = item.col;
        div()
            .id(("todo-row", index))
            .role(Role::ListItem)
            .flex()
            .flex_none()
            .h(px(ROW_HEIGHT))
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .when(selected, |s| s.bg(theme.palette.bg_stripe_hover))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.selected = index_for_click;
                this.load_preview(cx);
                cx.emit(TodoToolWindowEvent::OpenFile(path.clone(), line, col));
                window.prevent_default();
            }))
            .child(
                Label::new(item.keyword.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.accent()),
            )
            .child(
                Label::new(item.text.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_secondary()),
            )
            .child(
                div().flex_1().child(
                    Label::new(item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                ),
            )
            .into_any_element()
    }
}

/// Enter or space activates a scope tab, the toolbar-button key rule.
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

impl TodoToolWindow {
    /// ChangelistBar (TodoView.tsx:297-322): the "Changelist:" chooser row
    /// above the Changes tab, only with more than one list. The TS Select
    /// becomes the chip + PopupMenu pattern (Choose Agent menu,
    /// agents/home.rs:488): each option the list's name with its file count
    /// (Select's `detail`), the chosen one checked.
    fn changelist_bar(&self, cx: &mut Context<Self>) -> Option<gpui_kit::gpui::AnyElement> {
        if self.changelists.len() < 2 {
            return None;
        }
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS.control;
        let tx = i18n::text_catalogs(cx);
        let chosen_id = self.chosen_changelist();
        let chosen = self.changelists.iter().find(|l| l.id == chosen_id);
        let name = chosen.map(|l| l.name.clone()).unwrap_or_default();
        let files = chosen.map(|l| l.files).unwrap_or(0);
        let files_label =
            tx.tx(if files == 1 { "{count} file" } else { "{count} files" }, &[("count", files.to_string().as_str())]);
        Some(
            div()
                .id("todo-changelist-bar")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(spacing.two))
                .px(px(spacing.two))
                .h(px(24.))
                .border_b_1()
                .border_color(theme.hairline())
                .child(
                    Label::new(tx.tx("Changelist:", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .child(
                    div()
                        .id("todo-changelist-choice")
                        .role(Role::Button)
                        .tab_index(0)
                        .aria_label(tx.tx("Changelist", &[]).to_string())
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .h(px(20.))
                        .px(px(spacing.two))
                        .rounded(px(radius))
                        .text_color(theme.ink())
                        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                        .on_click(cx.listener(|pane, e: &ClickEvent, window, cx| {
                            pane.open_changelist_menu(
                                gpui_kit::Point { x: e.position().x, y: e.position().y },
                                window,
                                cx,
                            );
                        }))
                        .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                            if key_activates(event) {
                                pane.open_changelist_menu(
                                    gpui_kit::Point { x: gpui_kit::px(0.), y: gpui_kit::px(0.) },
                                    window,
                                    cx,
                                );
                            }
                        }))
                        .child(
                            Label::new(format!("{name} ({files_label})"))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .whitespace_nowrap(),
                        )
                        .child(
                            Label::new("▾")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The chooser's menu (Select's options): one row per list, name +
    /// file count detail, the chosen one checked; a pick sets the list
    /// (useTodoView.setState({ changelist }), TodoView.tsx:318).
    fn open_changelist_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.changelist_menu.is_some() {
            self.changelist_menu = None;
            cx.notify();
            return;
        }
        let chosen = self.chosen_changelist();
        let lists = self.changelists.clone();
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            for list in lists {
                let label = format!("{}  {}", list.name, list.files);
                let id = list.id.clone();
                let is_chosen = id == chosen;
                let weak_row = weak.clone();
                menu = menu.item(PopupMenuItem::new(label).checked(is_chosen).on_click(
                    move |_, _window, cx: &mut gpui_kit::App| {
                        weak_row.update(cx, |pane, cx| pane.select_changelist(Some(id.clone()), cx)).ok();
                    },
                ));
            }
            menu
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.changelist_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.changelist_menu = Some(menu);
        self.changelist_menu_at = position;
        cx.notify();
    }

    /// TodoTabs (TodoView.tsx:493-530): the scope selector strip, Project /
    /// Current File / Changes, each with the scope's item count badge. The
    /// TS review tabs ride on the review flow the shell does not have.
    fn scope_tabs(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.small;
        let tx = i18n::text_catalogs(cx);
        let mut row = div()
            .id("todo-scope-tabs")
            .role(Role::TabList)
            .aria_label(tx.tx("TODO scope", &[]))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(28.))
            .overflow_x_scroll()
            .border_b_1()
            .border_color(theme.hairline());
        for (index, scope) in TodoScope::ALL.into_iter().enumerate() {
            let active = self.scope == scope;
            let changed = self.changes_set();
            let count = self.scope.rows(&self.rows, self.current_file.as_deref(), &changed).len();
            let label_key = scope.label_key();
            let file_name = if scope == TodoScope::CurrentFile {
                self.current_file.as_deref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned())
            } else {
                None
            };
            let title = match &file_name {
                Some(name) => format!("{} {}", tx.tx(label_key, &[]), name),
                None => tx.tx(label_key, &[]),
            };
            let mut tab = div()
                .id(SharedString::from(format!("todo-scope-{index}")))
                .role(Role::Tab)
                .aria_label(title.clone())
                .aria_selected(active)
                .track_focus(&self.scope_focus_handles[index])
                .tab_index(0)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(spacing.one))
                .h(px(20.))
                .px(px(spacing.two))
                .rounded(px(radius))
                .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                .when(active, |el| {
                    el.bg(theme.palette.bg_tab_selected).border_1().border_color(theme.palette.border_tab_selected)
                })
                .when(!active, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_scope(scope, cx)))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    if key_activates(event) {
                        this.select_scope(scope, cx);
                    }
                }))
                .child(
                    Label::new(title)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .whitespace_nowrap(),
                );
            if count > 0 {
                tab = tab.child(
                    Label::new(count.to_string())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                );
            }
            row = row.child(tab);
        }
        row
    }
}

impl Render for TodoToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let title = i18n::text_catalogs(cx).tx("TODO", &[]);
        let scoped = self.scoped_rows();
        let status_text = format!("{} {}", scoped.len(), title);
        // TodoView.tsx:573-591: the body's explicit states, the reference's
        // EmptyState centred grey lines and the scanning spinner row.
        let body_state: gpui_kit::gpui::AnyElement = if self.scanning {
            div()
                .id("todo-scanning")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(spacing.two))
                .child(Icon::default().data(SPINNER_SVG).with_size(px(14.)).text_color(theme.palette.fg_subtle))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Scanning for TODO items…", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.palette.fg_subtle),
                )
                .into_any_element()
        } else if scoped.is_empty() {
            // Feedback.module.css .empty: centred, fg-subtle title.
            div()
                .id("todo-empty")
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .p(px(spacing.four))
                .overflow_y_scroll()
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("No TODO items found", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.palette.fg_subtle),
                )
                .into_any_element()
        } else {
            // TodoView.tsx groups by file: a clickable header row (name +
            // count, collapse toggle) above its items (useTodoGroups).
            let mut list = Vec::new();
            let mut index = 0;
            let mut groups: Vec<(&PathBuf, Vec<&TodoItem>)> = Vec::new();
            for item in &scoped {
                match groups.last_mut() {
                    Some((path, items)) if *path == &item.path => items.push(item),
                    _ => groups.push((&item.path, vec![item])),
                }
            }
            for (path, items) in &groups {
                let collapsed = self.collapsed.contains(*path);
                list.push(self.group_header(path, items.len(), collapsed, cx).into_any_element());
                if collapsed {
                    // Hidden rows keep their flat index so the keyboard
                    // selection does not shift under a collapsed group.
                    index += items.len();
                    continue;
                }
                for item in items {
                    list.push(self.row(index, item, cx));
                    index += 1;
                }
            }
            div()
                .id("todo-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll_handle)
                .flex()
                .flex_col()
                .children(list)
                .child(
                    div().id("todo-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                        Scrollbar::vertical(&self.scroll_handle)
                            .id("todo-scrollbar-thumb")
                            .styles(|styles| {
                                styles
                                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb))
                                    .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                    .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                            })
                            .viewport_from_layout(),
                    ),
                )
                .into_any_element()
        };
        div()
            .id("todo-tool-window")
            .role(Role::Group)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            .child(self.scope_tabs(cx))
            // TodoView.tsx:607: the bar rides the Changes tab only.
            .when(self.scope == TodoScope::Changes, |el| el.when_some(self.changelist_bar(cx), |el, bar| el.child(bar)))
            .child({
                // TodoView.tsx:449-481's rail buttons in the header row:
                // Expand All / Collapse All, the filter menu, Match Case,
                // Refresh, the ⋮ gear menu. The navigate-prev/next rows
                // ride the review flow the port defers, so they stay off.
                let weak = std::rc::Rc::new(cx.entity().downgrade());
                let weak_expand = weak.clone();
                let weak_collapse = weak.clone();
                let weak_filter = weak.clone();
                let weak_case = weak.clone();
                let weak_refresh = weak.clone();
                let weak_gear = weak.clone();
                let tx = i18n::text_catalogs(cx);
                div()
                    .id("todo-header")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .h(px(28.))
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.ink()),
                    )
                    .child(
                        div().flex_1().child(
                            Label::new(status_text)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_muted()),
                        ),
                    )
                    .child(Self::header_button(
                        "expand-all",
                        tx.tx("Expand All", &[]).to_string(),
                        EXPAND_ALL_SVG,
                        move |_, cx: &mut gpui_kit::App| {
                            weak_expand.update(cx, |pane, cx| pane.set_all_collapsed(false, cx)).ok();
                        },
                    ))
                    .child(Self::header_button(
                        "collapse-all",
                        tx.tx("Collapse All", &[]).to_string(),
                        COLLAPSE_ALL_SVG,
                        move |_, cx: &mut gpui_kit::App| {
                            weak_collapse.update(cx, |pane, cx| pane.set_all_collapsed(true, cx)).ok();
                        },
                    ))
                    .child(Self::header_button(
                        "filter",
                        tx.tx("Filter TODO Items", &[]).to_string(),
                        FILTER_SVG,
                        move |window, cx: &mut gpui_kit::App| {
                            weak_filter
                                .update(cx, |pane, cx| {
                                    pane.open_filter_menu(
                                        gpui_kit::Point { x: gpui_kit::px(0.), y: gpui_kit::px(28.) },
                                        window,
                                        cx,
                                    )
                                })
                                .ok();
                        },
                    ))
                    .child(Self::header_button(
                        "match-case",
                        tx.tx("Match Case", &[]).to_string(),
                        CASE_SVG,
                        move |_, cx: &mut gpui_kit::App| {
                            weak_case.update(cx, |pane, cx| pane.toggle_match_case(cx)).ok();
                        },
                    ))
                    .child(Self::header_button(
                        "refresh",
                        tx.tx("Refresh", &[]).to_string(),
                        REFRESH_SVG,
                        move |_, cx: &mut gpui_kit::App| {
                            weak_refresh.update(cx, |pane, cx| pane.refresh(cx)).ok();
                        },
                    ))
                    .child(Self::header_button(
                        "gear",
                        tx.tx("Show Preview", &[]).to_string(),
                        ELLIPSIS_SVG,
                        move |window, cx: &mut gpui_kit::App| {
                            weak_gear
                                .update(cx, |pane, cx| {
                                    pane.open_gear_menu(
                                        gpui_kit::Point { x: gpui_kit::px(0.), y: gpui_kit::px(28.) },
                                        window,
                                        cx,
                                    )
                                })
                                .ok();
                        },
                    ))
                    // The gear menu (useTodoHeaderMenu): Show Preview,
                    // Autoscroll to Source, checked against the live flags.
                    .when_some(self.menu.clone(), |el, menu| {
                        let at = self.menu_at;
                        el.child(div().id("todo-gear-menu").absolute().top(at.y).left(at.x).child(menu))
                    })
            })
            .child(div().id("todo-list-wrap").relative().flex_1().min_h_0().flex().flex_col().child(body_state))
            // The preview strip under the list (PreviewEditor.tsx), only
            // under Show Preview with a loaded file (the problems pane's
            // preview_pane shape).
            .when(self.show_preview, |el| el.when_some(self.preview_pane(), |el, pane| el.child(pane)))
            .children(self.error.as_ref().map(|error| {
                div().id("todo-error").flex_none().px(px(spacing.two)).child(
                    Label::new(error.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.danger()),
                )
            }))
            .when_some(self.changelist_menu.clone(), |el, menu| {
                let at = self.changelist_menu_at;
                el.child(div().id("todo-changelist-menu").absolute().top(at.y).left(at.x).child(menu))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, line: u32, keyword: &str) -> TodoItem {
        TodoItem { path: PathBuf::from(path), line, col: 0, keyword: keyword.into(), text: format!("{keyword} later") }
    }

    #[test]
    fn regex_orders_longest_first_and_bounds_words() {
        assert_eq!(todo_regex(&["FIXME", "TODO"]), Some(r"\b(FIXME|TODO)\b".into()));
        assert_eq!(todo_regex(&["AB", "ABC"]), Some(r"\b(ABC|AB)\b".into()));
        assert_eq!(todo_regex(&["", " "]), None);
    }

    #[test]
    fn comment_rule_accepts_markers_and_rejects_code() {
        assert!(looks_like_comment("// "));
        assert!(looks_like_comment("  # "));
        assert!(looks_like_comment("* "));
        assert!(!looks_like_comment("let x = "));
        assert!(!looks_like_comment("TODO elsewhere"));
    }

    #[test]
    fn clean_text_trims_closing_markers() {
        assert_eq!(clean_text("TODO fix it */"), "TODO fix it");
        assert_eq!(clean_text("TODO fix it"), "TODO fix it");
        assert_eq!(clean_text("TODO fix it   "), "TODO fix it");
    }

    #[test]
    fn rows_group_by_file_and_count() {
        let mut rows = TodoRows::default();
        rows.push(vec![item("/p/a.rs", 3, "TODO"), item("/p/b.rs", 1, "FIXME")]);
        rows.push(vec![item("/p/a.rs", 9, "XXX")]);
        assert_eq!(rows.count(), 3);
        assert_eq!(rows.files.len(), 2);
        let flat = rows.flat();
        assert_eq!(flat[0].line, 3);
        assert_eq!(flat[1].line, 9);
        assert_eq!(flat[2].line, 1);
    }

    #[test]
    fn items_from_matches_slices_utf16_offsets_on_multibyte_text() {
        // TODO preceded by CJK text: the keyword's UTF-16 columns do not land on
        // byte boundaries, the crash repro (todo/mod.rs:118 panicked inside 内).
        let text = "// 内部 TODO 修正";
        let keyword_start_u16 = "// 内部 ".encode_utf16().count() as u32;
        let keyword_end_u16 = keyword_start_u16 + "TODO".encode_utf16().count() as u32;
        let lm = ide_search::LineMatch {
            line: 0,
            text: text.to_string(),
            ranges: vec![(keyword_start_u16, keyword_end_u16)],
            text_offset: 0,
        };
        let file = ide_search::FileMatches {
            path: PathBuf::from("/p/a.rs").into(),
            rel_path: "a.rs".into(),
            matches: vec![lm],
        };
        let items = items_from_matches(Path::new("/p/a.rs"), &file, &["TODO".to_string()], false);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].keyword, "TODO");
        assert_eq!(items[0].text, "TODO 修正");
    }

    #[test]
    fn scope_rows_filter_project_current_file_and_changes() {
        let mut rows = TodoRows::default();
        rows.push(vec![item("/p/a.rs", 1, "TODO"), item("/p/b.rs", 2, "FIXME")]);
        let empty = std::collections::HashSet::new();
        let all = TodoScope::Project.rows(&rows, None, &empty);
        assert_eq!(all.len(), 2, "project scope keeps the scan's items");
        let file = TodoScope::CurrentFile.rows(&rows, Some(Path::new("/p/a.rs")), &empty);
        assert_eq!(file.len(), 1, "current file filters to the open file's items");
        assert!(TodoScope::Changes.rows(&rows, None, &empty).is_empty(), "no vcs feed, no items");
        assert!(TodoScope::CurrentFile.rows(&rows, None, &empty).is_empty(), "no open file, no items");
        // The VCS change set feeds the Changes scope (useChangedPaths).
        let changed: std::collections::HashSet<PathBuf> = [PathBuf::from("/p/b.rs")].into_iter().collect();
        let changes = TodoScope::Changes.rows(&rows, None, &changed);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].line, 2);
    }

    /// changedPaths (model.ts:84): with two lists only the chosen list's
    /// files count (TodoView.tsx:299-322); one list means all changed files.
    #[test]
    fn changed_paths_set_cuts_per_changelist() {
        let rows = vec![(PathBuf::from("/p/a.rs"), "a.rs".to_string()), (PathBuf::from("/p/b.rs"), "b.rs".to_string())];
        let state = ide_vcs::ChangelistState {
            lists: vec![
                ide_vcs::Changelist {
                    id: "cl-a".into(),
                    name: "A".into(),
                    comment: String::new(),
                    applied_commit: None,
                },
                ide_vcs::Changelist {
                    id: "cl-b".into(),
                    name: "B".into(),
                    comment: String::new(),
                    applied_commit: None,
                },
            ],
            active: "cl-a".into(),
            files: [("b.rs".to_string(), "cl-b".to_string())].into_iter().collect(),
        };
        // No selection: the active list (cl-a) keeps a.rs only.
        let active = changed_paths_set(2, Some(&state), Some("cl-a".into()), None, &rows);
        assert!(active.contains(Path::new("/p/a.rs")));
        assert!(!active.contains(Path::new("/p/b.rs")));
        // Selected cl-b: only b.rs (TodoView.tsx:318).
        let chosen = changed_paths_set(2, Some(&state), Some("cl-a".into()), Some("cl-b"), &rows);
        assert!(chosen.contains(Path::new("/p/b.rs")));
        assert!(!chosen.contains(Path::new("/p/a.rs")));
        // A gone selection falls back to the active list (changedPaths).
        let gone = changed_paths_set(2, Some(&state), Some("cl-a".into()), Some("cl-gone"), &rows);
        assert_eq!(gone, active);
        // With one list only, every changed file counts (bar hidden).
        let all = changed_paths_set(1, Some(&state), None, None, &rows);
        assert!(all.contains(Path::new("/p/a.rs")) && all.contains(Path::new("/p/b.rs")));
        // No state loaded yet: honest all-changed.
        let unloaded = changed_paths_set(2, None, None, None, &rows);
        assert_eq!(unloaded.len(), 2);
    }
}
