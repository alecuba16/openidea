//! TODO tool window (src/features/todo): the project's TODO/FIXME-style
//! comments, found by one `search_start` scan with the TS query
//! (platform/todo.ts buildTodoQuery: enabled keywords, word-bounded
//! alternation, commentsOnly). Rows grouped by file, arrow navigation,
//! Enter/click opens the item's line — the problems pane's list machinery
//! on the find search feed.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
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

/// buildTodoQuery (todo.ts): the project-scope scan the tool window runs.
pub fn todo_query(keywords: &[&str]) -> Option<SearchQuery> {
    let pattern = todo_regex(keywords)?;
    Some(SearchQuery {
        pattern,
        is_regex: true,
        case_sensitive: true,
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
/// its prefix looks like a comment.
pub fn items_from_matches(path: &Path, file: &ide_search::FileMatches) -> Vec<TodoItem> {
    let mut out = Vec::new();
    for lm in &file.matches {
        for (start_u16, end_u16) in &lm.ranges {
            // Ranges are UTF-16 columns (ide-search LineMatch), not byte
            // offsets: convert before slicing or multibyte text panics.
            let (start, end) = (utf16_to_char(lm.text.as_str(), *start_u16), utf16_to_char(lm.text.as_str(), *end_u16));
            let matched = &lm.text[start..end];
            let Some(keyword) = DEFAULT_KEYWORDS.iter().find(|k| **k == matched) else { continue };
            if !looks_like_comment(&lm.text[..start]) {
                continue;
            }
            out.push(TodoItem {
                path: path.to_path_buf(),
                line: lm.line,
                col: lm.text_offset + *start_u16,
                keyword: keyword.to_string(),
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

/// Open-file event, the problems pane's OpenFile shape.
pub struct TodoToolWindowEvent {
    pub path: PathBuf,
    pub line: u32,
    pub col: u32,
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
    /// TodoView.tsx:231: the chosen change list's files; empty without VCS).
    changed_paths: std::collections::HashSet<PathBuf>,
    scope_focus_handles: [FocusHandle; 3],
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
            changed_paths: Default::default(),
            scope_focus_handles: [crate::tabbable(cx), crate::tabbable(cx), crate::tabbable(cx)],
        };
        pane.scan(cx);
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
        let changed = std::collections::HashSet::new();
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
    /// loaded status rows' paths after every refresh cycle.
    pub fn set_changed_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.changed_paths = paths.into_iter().collect();
        self.selected = 0;
        cx.notify();
    }

    /// The items the active scope shows (useTodoGroups(tab)), refiltered
    /// client-side from the one project scan.
    fn scoped_rows(&self) -> Vec<&TodoItem> {
        self.scope.rows(&self.rows, self.current_file.as_deref(), &self.changed_paths)
    }

    /// One search_start scan (store.ts scanProject): streamed file matches
    /// fold into `rows` batched, the summary ends the run.
    fn scan(&mut self, cx: &mut Context<Self>) {
        let Some(query) = todo_query(&DEFAULT_KEYWORDS) else {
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
                        pane.rows.push(items_from_matches(&root, file));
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
                cx.notify();
            }
            "enter" => self.open_selected(window, cx),
            _ => {}
        }
    }

    fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let flat = self.scoped_rows();
        let Some(item) = flat.get(self.selected) else { return };
        cx.emit(TodoToolWindowEvent { path: item.path.clone(), line: item.line, col: item.col });
        window.prevent_default();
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
                cx.emit(TodoToolWindowEvent { path: path.clone(), line, col });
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
            let count = self.scope.rows(&self.rows, self.current_file.as_deref(), &self.changed_paths).len();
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
            let rows: Vec<_> = scoped.iter().enumerate().map(|(i, item)| self.row(i, item, cx)).collect();
            div()
                .id("todo-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll_handle)
                .flex()
                .flex_col()
                .children(rows)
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
            .child(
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
                    ),
            )
            .child(div().id("todo-list-wrap").relative().flex_1().min_h_0().flex().flex_col().child(body_state))
            .children(self.error.as_ref().map(|error| {
                div().id("todo-error").flex_none().px(px(spacing.two)).child(
                    Label::new(error.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.danger()),
                )
            }))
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
        let items = items_from_matches(Path::new("/p/a.rs"), &file);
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
}
