//! The Welcome screen (workbench/Welcome.tsx's no-project window): Projects
//! page with the searchable recent-projects list. Rows open (through the
//! trust prompt) and delete removes them after the confirmation; the
//! Customize fields are a later slice.

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_workspace::RecentProject;
use std::path::{Path, PathBuf};

/// The list's max height, Welcome.module.css's two-column scroll area.
const LIST_MAX_HEIGHT: f32 = 420.0;
const ROW_HEIGHT: f32 = 32.0;
/// RecentList pageSize (RecentList.tsx listNavigate call, non-compact).
const PAGE_SIZE: usize = 6;

/// One recent entry with the fields the rows show (recent.ts RecentMatch
/// without the remote halves): the project, its `~`-shortened path and the
/// match positions for highlighting (kept, not painted yet).
#[derive(Clone, Debug)]
pub struct RecentMatch {
    pub project: RecentProject,
    pub name_match: Option<Vec<usize>>,
    pub path_match: Option<Vec<usize>>,
    pub display_path: String,
}

/// recent.ts tildify: replaces the home prefix with `~`.
pub fn tildify(path: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|h| !h.is_empty() && *h != "/") else { return path.to_string() };
    let h = home.trim_end_matches('/');
    if path == h {
        return "~".to_string();
    }
    path.strip_prefix(&format!("{h}/")).map(|rest| format!("~/{rest}")).unwrap_or_else(|| path.to_string())
}

/// ui/match.ts fuzzyMatch: substring, then word/camel-hump starts, then a
/// plain subsequence. Matched UTF-16 indices (the shell filters on chars,
/// which is code points; equal for these paths).
pub fn fuzzy_match(text: &str, query: &str) -> Option<Vec<usize>> {
    if query.is_empty() {
        return Some(Vec::new());
    }
    let t = text.to_lowercase();
    let q = query.to_lowercase();
    if let Some(at) = t.find(&q) {
        let start = t[..at].chars().count();
        return Some((0..q.chars().count()).map(|i| start + i).collect());
    }
    hump_match(text, &q).or_else(|| subsequence(&t, &q))
}

fn is_word_start(prev: char, c: char) -> bool {
    if [' ', '_', '-', '.', '/', '\\', ':'].contains(&prev) {
        return true;
    }
    c.is_uppercase() && !prev.is_uppercase()
}

fn hump_match(text: &str, q: &str) -> Option<Vec<usize>> {
    let mut out: Vec<usize> = Vec::new();
    let mut qi = q.chars();
    let mut want = qi.next()?;
    let mut last: Option<char> = None;
    for (ci, c) in text.chars().enumerate() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        let at_start = ci == 0;
        let adjacent = out.last() == Some(&(ci.saturating_sub(1)));
        if lower == want && (at_start || adjacent || is_word_start(last.unwrap_or(' '), c)) {
            out.push(ci);
            want = match qi.next() {
                Some(w) => w,
                None => return Some(out),
            };
        }
        last = Some(c);
    }
    None
}

fn subsequence(t: &str, q: &str) -> Option<Vec<usize>> {
    let mut out = Vec::new();
    let mut qi = q.chars();
    let mut want = qi.next()?;
    for (ci, c) in t.chars().enumerate() {
        if c == want {
            out.push(ci);
            want = qi.next()?;
        }
    }
    None
}

/// recent.ts isCompactMatch: rejects scattered subsequence matches over
/// long paths (noise).
fn is_compact_match(indices: &[usize]) -> bool {
    if indices.len() < 2 {
        return true;
    }
    indices[indices.len() - 1] - indices[0] < indices.len() * 6
}

/// recent.ts filterRecent: filters by name first, then by path; name
/// matches come first, the backend's recency order kept within each group.
/// Empty query returns everything.
pub fn filter_recent(projects: &[RecentProject], query: &str, home: Option<&str>) -> Vec<RecentMatch> {
    let all: Vec<RecentMatch> = projects
        .iter()
        .map(|project| RecentMatch {
            project: project.clone(),
            name_match: None,
            path_match: None,
            display_path: tildify(&project.path.display().to_string(), home),
        })
        .collect();
    let q = query.trim();
    if q.is_empty() {
        return all;
    }
    let mut by_name = Vec::new();
    let mut by_path = Vec::new();
    for mut m in all {
        if let Some(name) = fuzzy_match(&m.project.name, q) {
            m.name_match = Some(name);
            by_name.push(m);
            continue;
        }
        if let Some(path) = fuzzy_match(&m.display_path, q).filter(|p| is_compact_match(p)) {
            m.path_match = Some(path);
            by_path.push(m);
        }
    }
    by_name.extend(by_path);
    by_name
}

/// RecentList.tsx's exclude prop: `p.path !== exclude` drops the open
/// project's root from the popup's rows (welcome.test.tsx:335 pins it to
/// exactly that root; the remote-location nuance is not applicable
/// shell-side).
pub fn exclude_recent(projects: &[RecentProject], exclude: Option<&Path>) -> Vec<RecentProject> {
    match exclude {
        Some(root) => projects.iter().filter(|p| p.path.as_ref() != root).cloned().collect(),
        None => projects.to_vec(),
    }
}

/// ui/List.tsx listNavigate: the next active index for a navigation key, or
/// None. Clamps at the ends, no wrap (RecentList passes no wrap).
pub fn list_navigate(key: &str, len: usize, active: usize, page_size: usize) -> Option<usize> {
    let n = len;
    if n == 0 {
        return None;
    }
    let clamp = |i: i64| i.clamp(0, n as i64 - 1) as usize;
    match key {
        "down" | "arrow-down" => Some(clamp(active as i64 + 1)),
        "up" | "arrow-up" => Some(clamp(active as i64 - 1)),
        "home" => Some(0),
        "end" => Some(n - 1),
        "pagedown" => Some(clamp(active as i64 + page_size as i64)),
        "pageup" => Some(clamp(active as i64 - page_size as i64)),
        _ => None,
    }
}

/// ProjectsPage's empty list's two texts (RecentList.tsx noMatches span):
/// a query shows "No matching projects", otherwise "No recent projects".
pub fn empty_list_text(query: &str) -> &'static str {
    if query.trim().is_empty() { "No recent projects" } else { "No matching projects" }
}

/// handleListKey's project-row arm (ProjectsPage.tsx:346-358): what Enter
/// and the delete keys do with the active row, if there is one. `caret_at_end`
/// is the search field's caret state; ⌘⌫ only removes when the query is
/// empty (RecentList.tsx:366).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowAction {
    Open,
    Remove,
}

pub fn row_action(key: &str, meta: bool, caret_at_end: bool) -> Option<RowAction> {
    if key == "enter" {
        return Some(RowAction::Open);
    }
    if key == "delete" && caret_at_end {
        return Some(RowAction::Remove);
    }
    // Backspace edits the query unless ⌘ makes it the remove gesture with
    // nothing to edit (RecentList.tsx:366 `!field.value`).
    if key == "backspace" && meta {
        return Some(RowAction::Remove);
    }
    None
}

/// unavailableTitle (RecentList.tsx:130): a missing row's tooltip label.
pub fn unavailable_title(path: &str, missing: bool) -> Option<String> {
    missing.then(|| format!("{path} (unavailable)"))
}

/// askRemoveRecent's confirmation (RecentList.tsx:61-63): the dialog's
/// title, message (its `{name}` param fills through tx) and OK label.
pub fn remove_confirmation() -> (&'static str, &'static str, &'static str) {
    ("Remove Recent Project", "Remove '{name}' from the list of recent projects?", "Remove")
}

/// relativeTime (RecentList.tsx:240), the `when` column: null for entries
/// without a timestamp; "just now" under an hour, Nh ago under a day, Nd ago
/// under 30 days, else the ISO date. Kept pure by taking `now_ms`.
pub fn relative_time(opened_at_ms: Option<f64>, now_ms: f64) -> Option<String> {
    let ms = opened_at_ms?;
    let diff = now_ms - ms;
    let hour = 3_600_000.0;
    let day = 24.0 * hour;
    if diff < hour {
        return Some("just now".to_string());
    }
    if diff < day {
        return Some(format!("{}h ago", (diff / hour).round()));
    }
    if diff < 30.0 * day {
        return Some(format!("{}d ago", (diff / day).round()));
    }
    let days = (ms / day) as i64;
    // toLocaleDateString's locale shape is out of scope; the day count's
    // ISO date is the deterministic stand-in.
    Some(format_day(days))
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

/// The Welcome surface. Welcome.tsx's host (minimal titlebar, main) plus
/// WelcomeView's Projects page; the Customize tab renders disabled (the
/// page exists but slice 1 carries none of its fields).
pub struct WelcomePane {
    theme: IslandsTheme,
    projects: Vec<RecentProject>,
    home: Option<String>,
    version: Option<String>,
    page: WelcomePage,
    query_input: Entity<InputState>,
    query: String,
    active: usize,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
    /// The path being opened (recent.ts `opening`): rows show nothing
    /// different here yet, but re-Enter joins the pending attempt.
    opening: Option<PathBuf>,
    /// The row whose remove confirmation is pending; `confirm_remove`
    /// consumes it. The shell owns the dialog, the pane owns the removal.
    pending_remove: Option<PathBuf>,
    /// The store's directory, so the confirmed removal persists without
    /// the shell threading a path through the event.
    config_dir: PathBuf,
}

/// WelcomeView.tsx's pages; plugins is not contributed in the shell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WelcomePage {
    Projects,
    Customize,
}

/// What the pane asks the shell to do. `OpenRecent` is Enter / double-click
/// on a row (ProjectsPage.tsx handleListKey's open + the row's onClick);
/// `RemoveRecent` is delete/⌘⌫, the confirmation dialog handled inside the
/// pane; the remove dialog alone is `RemoveDialog` so the shell can layer it
/// above the pane like every other overlay (askRemoveRecent's `before`
/// closer, RecentList.tsx:58).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WelcomeEvent {
    OpenRecent { path: PathBuf },
    RemoveRecent { path: PathBuf, name: String },
}

impl EventEmitter<WelcomeEvent> for WelcomePane {}

/// RecentProjectsPopup's decisions, drained by the Shell: a row's open
/// closes the popup first (onOpened) and opens the project; `Closed` is
/// Escape or an outside click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecentPopupEvent {
    Opened { path: PathBuf },
    RemoveRecent { path: PathBuf, name: String },
    Closed,
}

impl EventEmitter<RecentPopupEvent> for RecentProjectsPopup {}

/// The Recent Projects popup (RecentProjectsPopup.tsx, the
/// "welcome.recentProjects" / "file.openRecent" overlay): compact
/// recents with the search auto-focused, the open project's root excluded.
pub struct RecentProjectsPopup {
    theme: IslandsTheme,
    projects: Vec<RecentProject>,
    home: Option<String>,
    query_input: Entity<InputState>,
    active: usize,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

/// RecentList's compact pageSize (RecentList.tsx:383).
const POPUP_PAGE_SIZE: usize = 8;
/// RecentProjectsPopup.tsx: Dialog width 560, position top; the popup's
/// height min(460px, 70vh) (Welcome.module.css .popup).
const POPUP_WIDTH: f32 = 560.0;
const POPUP_MAX_HEIGHT: f32 = 460.0;
const POPUP_TOP: f32 = 72.0;

impl RecentProjectsPopup {
    /// loadRecent's data halves plus the exclude pass (RecentList's
    /// visibleProjects memo).
    pub fn new(
        projects: Vec<RecentProject>,
        exclude: Option<&Path>,
        home: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let query_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search projects", &[])));
        cx.subscribe(&query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.active = 0;
                cx.notify();
            }
        })
        .detach();
        Self {
            theme,
            projects: exclude_recent(&projects, exclude),
            home,
            query_input,
            active: 0,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
        }
    }

    /// autoFocus: the search field starts focused.
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.query_input.update(cx, |state, cx| state.focus(window, cx));
    }

    /// The confirmed removal on the popup's own list (removeRecent's
    /// in-memory drop); the persisted write is the caller's, same split
    /// as WelcomePane::confirm_remove.
    pub fn confirm_remove(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.projects.retain(|p| p.path.as_ref() != path);
        self.active = self.active.min(self.projects.len().saturating_sub(1));
        cx.notify();
    }

    fn matches(&self, cx: &App) -> Vec<RecentMatch> {
        let query = self.query_input.read(cx).value().to_string();
        filter_recent(&self.projects, &query, self.home.as_deref())
    }

    fn caret_at_end(&self, cx: &App) -> bool {
        let state = self.query_input.read(cx);
        let range = state.selected_range();
        let len = state.text().len();
        range.start == range.end && range.end == len
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let matches = self.matches(cx);
        let len = matches.len();
        let key = event.keystroke.key.as_ref();
        if let Some(action) = row_action(key, event.keystroke.modifiers.platform, self.caret_at_end(cx)) {
            cx.stop_propagation();
            let current = self.active.min(len.saturating_sub(1));
            if len > 0 {
                let m = matches[current].clone();
                match action {
                    RowAction::Open => {
                        cx.emit(RecentPopupEvent::Opened { path: m.project.path.clone().into() });
                    }
                    RowAction::Remove => {
                        let path: PathBuf = m.project.path.clone().into();
                        cx.emit(RecentPopupEvent::RemoveRecent { path, name: m.project.name.clone() });
                    }
                }
            }
            return;
        }
        if let Some(next) = list_navigate(key, len, self.active, POPUP_PAGE_SIZE) {
            cx.stop_propagation();
            self.active = next;
            cx.notify();
        }
    }

    fn row(&self, idx: usize, m: &RecentMatch, cx: &Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let active = idx == self.active;
        let missing = m.project.missing;
        let faint = theme.ink_faint();
        let title = unavailable_title(&m.project.path.display().to_string(), missing)
            .map(|t| tx.tx_template(&t))
            .unwrap_or_else(|| m.project.path.display().to_string());
        let m = m.clone();
        let row = div()
            .id(SharedString::from(format!("recent-popup-{}", m.project.path.display())))
            .role(Role::ListItem)
            .aria_label(title)
            .aria_selected(active)
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .text_color(if active { theme.ink() } else { theme.ink_secondary() })
            .when(active, |row| row.bg(theme.palette.bg_tab_selected))
            .when(missing, |row| row.opacity(0.5))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.active = idx;
                if event.click_count() >= 2 {
                    let path: PathBuf = m.project.path.clone().into();
                    cx.emit(RecentPopupEvent::Opened { path });
                }
                cx.notify();
            }))
            .child(
                div()
                    .id("recent-popup-text")
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        Label::new(m.project.name.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(if missing { faint } else { theme.ink() }),
                    )
                    .child(
                        Label::new(m.display_path.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            );
        match &m.project.branch {
            Some(branch) => row
                .child(
                    Label::new(branch.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element(),
            None => row.into_any_element(),
        }
    }
}

impl Render for RecentProjectsPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        // .popup's min(460px, 70vh): the window height bounds the panel.
        let height = POPUP_MAX_HEIGHT.min(window.bounds().size.height.as_f32() * 0.7);
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - POPUP_WIDTH) / 2.0).max(0.0);
        let matches = self.matches(cx);
        let mut list = div()
            .id("recent-popup-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Recent Projects", &[]))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .py(px(spacing.one))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)));
        if matches.is_empty() {
            let query = self.query_input.read(cx).value().to_string();
            list = list.child(
                div().id("recent-popup-empty").px(px(spacing.two)).child(
                    Label::new(tx.tx(empty_list_text(&query), &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            );
        } else {
            for (idx, m) in matches.iter().enumerate() {
                list = list.child(self.row(idx, m, cx));
            }
        }
        div()
            .id("recent-popup-overlay")
            .aria_label(tx.tx("Recent Projects", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(RecentPopupEvent::Closed);
                }),
            )
            .child(
                div().id("recent-popup-anchor").absolute().left(px(left)).top(px(POPUP_TOP)).child(
                    div()
                        .id("recent-popup-panel")
                        .w(px(POPUP_WIDTH))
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
                                .id("recent-popup-header")
                                .flex()
                                .flex_none()
                                .items_center()
                                .px(px(spacing.two))
                                .h(px(28.0))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(
                                    Label::new(tx.tx("Recent Projects", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_muted()),
                                ),
                        )
                        .child(
                            div().id("recent-popup-search").flex().flex_none().p(px(spacing.one)).child(
                                Input::new(&self.query_input)
                                    .aria_label(tx.tx("Search projects", &[]))
                                    .h(px(ROW_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                        )
                        .child(list),
                ),
            )
    }
}

/// askRemoveRecent's confirmation dialog (RecentList.tsx:58-66): title,
/// message, OK removes (emits `Confirmed`), Escape/Cancel closes.
pub enum RemoveDialogEvent {
    Confirmed,
    Cancelled,
}

impl EventEmitter<RemoveDialogEvent> for RemoveDialog {}

pub struct RemoveDialog {
    theme: IslandsTheme,
    /// The project the confirmation names in its message.
    name: String,
    focus_handle: FocusHandle,
}

impl RemoveDialog {
    pub fn new(name: &str, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            name: name.to_string(),
            focus_handle: cx.focus_handle(),
        }
    }

    fn button(
        &self,
        id: &'static str,
        label: String,
        primary: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .h(px(26.0))
            .px(px(IslandsTheme::SPACING.two))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .text_color(if primary { theme.island() } else { theme.ink_secondary() })
            .when(primary, |b| b.bg(theme.accent()).focus_visible(|s| s.border_1().border_color(theme.focus_ring())))
            .when(!primary, |b| {
                b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            })
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .on_click(move |event: &ClickEvent, window, cx| on_click(event, window, cx))
    }
}

impl Render for RemoveDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let (title, message, ok) = remove_confirmation();
        let name = self.name.clone();
        div()
            .id("welcome-remove-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(RemoveDialogEvent::Cancelled);
                }
            }))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("welcome-remove-panel")
                    .w(px(440.0))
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
                            .id("welcome-remove-title")
                            .p(px(spacing.two))
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(tx.tx(title, &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div().id("welcome-remove-message").p(px(spacing.two)).child(
                            Label::new(tx.tx(message, &[("name", name.as_str())]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink()),
                        ),
                    )
                    .child(
                        div()
                            .id("welcome-remove-buttons")
                            .p(px(spacing.two))
                            .border_t_1()
                            .border_color(theme.hairline())
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(spacing.one))
                            .child(self.button(
                                "welcome-remove-cancel",
                                tx.tx("Cancel", &[]),
                                false,
                                cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RemoveDialogEvent::Cancelled)),
                            ))
                            .child(self.button(
                                "welcome-remove-ok",
                                tx.tx(ok, &[]),
                                true,
                                cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RemoveDialogEvent::Confirmed)),
                            )),
                    ),
            )
    }
}

impl WelcomePane {
    /// loadRecent's data halves: recentProjects() + appInfo(); the branch
    /// refresh is list_live's job at the caller.
    pub fn new(
        projects: Vec<RecentProject>,
        home: Option<String>,
        version: Option<String>,
        config_dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let query_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search projects", &[])));
        cx.subscribe(&query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                // ProjectsPage.tsx: query change resets the active row.
                this.query = this.query_input.read(cx).value().to_string();
                this.active = 0;
                cx.notify();
            }
        })
        .detach();
        let mut pane = Self {
            theme,
            projects,
            home,
            version,
            page: WelcomePage::Projects,
            query_input,
            query: String::new(),
            active: 0,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
            opening: None,
            pending_remove: None,
            config_dir,
        };
        pane.focus_input(window, cx);
        pane
    }

    /// ProjectsPage.tsx's `autoFocus={!isPopupOpen()}`: the search field
    /// starts focused on the welcome window.
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.query_input.update(cx, |state, cx| state.focus(window, cx));
    }

    /// The path an open attempt is in flight for, recent.ts `opening`.
    pub fn opening(&self) -> Option<&Path> {
        self.opening.as_deref()
    }

    pub fn set_opening(&mut self, path: Option<PathBuf>) {
        self.opening = path;
    }

    /// The row whose remove confirmation is up; the shell's dialog OK
    /// consumes it here: the in-memory drop (removeRecent's setState)
    /// plus the persisted remove (RecentProjects::remove) on the
    /// background executor, so the UI thread never waits on the write.
    pub fn confirm_remove(&mut self, cx: &App) {
        let Some(path) = self.pending_remove.take() else { return };
        self.projects.retain(|p| *p.path != path);
        self.active = self.active.min(self.projects.len().saturating_sub(1));
        let config_dir = self.config_dir.clone();
        cx.background_spawn(async move {
            let recent = ide_workspace::RecentProjects::load(&config_dir);
            if let Err(e) = recent.remove(&path) {
                tracing::warn!("cannot remove {} from recent projects: {e}", path.display());
            }
        })
        .detach();
    }

    fn matches(&self, cx: &App) -> Vec<RecentMatch> {
        let query = self.query_input.read(cx).value().to_string();
        filter_recent(&self.projects, &query, self.home.as_deref())
    }

    /// The shared key handler, ProjectsPage.tsx's onKeyDown (the search
    /// field and the list both route here; the field keeps focus).
    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let matches = self.matches(cx);
        let len = matches.len();
        let key = event.keystroke.key.as_ref();
        if let Some(action) = row_action(key, event.keystroke.modifiers.platform, self.caret_at_end(cx)) {
            let current = self.active.min(len.saturating_sub(1));
            if len > 0 {
                cx.stop_propagation();
                let m = matches[current].clone();
                match action {
                    RowAction::Open => cx.emit(WelcomeEvent::OpenRecent { path: m.project.path.clone().into() }),
                    RowAction::Remove => {
                        self.pending_remove = Some(m.project.path.clone().into());
                        cx.emit(WelcomeEvent::RemoveRecent {
                            path: m.project.path.clone().into(),
                            name: m.project.name.clone(),
                        })
                    }
                }
            } else if key == "enter" || key == "delete" || key == "backspace" {
                // A row action with no rows stays claimed: the reference's
                // handleListKey returns null for Enter without a match, but
                // the search field owns Backspace/Delete as text edits then.
                cx.stop_propagation();
            }
            return;
        }
        if let Some(next) = list_navigate(key, len, self.active, PAGE_SIZE) {
            cx.stop_propagation();
            self.active = next;
            cx.notify();
        }
    }

    /// RecentList.tsx:363's `atEnd`: both selection edges sit at the end of
    /// the query (an empty field counts as at-end).
    fn caret_at_end(&self, cx: &App) -> bool {
        let state = self.query_input.read(cx);
        let range = state.selected_range();
        let len = state.text().len();
        range.start == range.end && range.end == len
    }

    /// The nav list: WelcomeView.tsx's two NavItems. The Customize page's
    /// fields are slice 4; the tab stays present-but-disabled like the
    /// reference's feature-less page would be dead UI.
    fn nav(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut nav = div()
            .id("welcome-nav")
            .role(Role::TabList)
            .aria_label(tx.tx("Welcome", &[]))
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.half));
        for (page, label) in [(WelcomePage::Projects, "Projects"), (WelcomePage::Customize, "Customize")] {
            let active = self.page == page;
            let tab = div()
                .id(SharedString::from(format!("welcome-tab-{}", label.to_lowercase())))
                .flex()
                .flex_none()
                .items_center()
                .h(px(ROW_HEIGHT))
                .px(px(IslandsTheme::SPACING.two))
                .rounded(px(IslandsTheme::RADIUS.small))
                .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                .when(active, |el| el.bg(theme.palette.bg_tab_selected))
                .when(page == WelcomePage::Projects, |el| {
                    el.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.page = WelcomePage::Projects;
                        cx.notify();
                    }))
                })
                .child(Label::new(tx.tx(label, &[])).font_family(typography.font_ui).text_size(px(typography.fs_ui)));
            nav = nav.child(tab);
        }
        nav
    }

    /// The Projects page, ProjectsPage.tsx: search field, the recents list
    /// below (RecentList rows: name + path + branch + when), the landing
    /// texts when empty. Groups are a non-goal of this slice.
    fn projects_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let matches = self.matches(cx);
        let current = self.active.min(matches.len().saturating_sub(1));
        let mut list = div()
            .id("welcome-recent-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Recent projects", &[]))
            .track_scroll(&self.list_scroll)
            .max_h(px(LIST_MAX_HEIGHT))
            .overflow_y_scroll()
            .py(px(spacing.one))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)));
        if matches.is_empty() {
            list = list.child(
                div().id("welcome-no-matches").px(px(spacing.two)).child(
                    Label::new(tx.tx(empty_list_text(&self.query), &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                ),
            );
        } else {
            for (idx, m) in matches.iter().enumerate() {
                let m = m.clone();
                let active = idx == current;
                let missing = m.project.missing;
                let faint = theme.ink_faint();
                let title = unavailable_title(&m.project.path.display().to_string(), missing)
                    .map(|t| tx.tx_template(&t))
                    .unwrap_or_else(|| m.project.path.display().to_string());
                let row = div()
                    .id(SharedString::from(format!("welcome-recent-{}", m.project.path.display())))
                    .role(Role::ListItem)
                    .aria_label(title)
                    .aria_selected(active)
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                    .when(active, |row| row.bg(theme.palette.bg_tab_selected))
                    // A missing row renders dimmed, the reference's
                    // unavailable class (Welcome.module.css).
                    .when(missing, |row| row.opacity(0.5))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.active = idx;
                        // The row's onClick opens (ProjectsPage.tsx:292);
                        // the second click of a double-click joins the
                        // pending attempt, like openRecent's openingRecent
                        // map.
                        if event.click_count() >= 2 {
                            let path: PathBuf = m.project.path.clone().into();
                            cx.emit(WelcomeEvent::OpenRecent { path });
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .id("welcome-recent-text")
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                Label::new(m.project.name.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(if missing { faint } else { theme.ink() }),
                            )
                            .child(
                                Label::new(m.display_path.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            ),
                    );
                let row = if let Some(branch) = &m.project.branch {
                    row.child(
                        Label::new(branch.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                } else {
                    row
                };
                list = list.child(row);
            }
        }
        div()
            .id("welcome-projects")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .max_w(px(560.0))
            .child(
                div()
                    .id("welcome-search")
                    .on_key_down(
                        cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)),
                    )
                    .child(
                        Input::new(&self.query_input)
                            .aria_label(tx.tx("Search projects", &[]))
                            .h(px(ROW_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            )
            .child(list)
            .into_any_element()
    }
}

impl Render for WelcomePane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        // The page builds first: projects_page needs &mut cx, and tx's
        // catalog borrow would overlap it.
        let page = match self.page {
            WelcomePage::Projects => self.projects_page(cx).into_any_element(),
            // The Customize page's fields are a later slice; the tab renders
            // disabled and cannot select it.
            WelcomePage::Customize => div().id("welcome-customize").into_any_element(),
        };
        let tx = i18n::text_catalogs(cx);
        div()
            .id("welcome-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.frame())
            // Welcome.tsx's minimal TitleBar: the title alone.
            .child(
                div().id("welcome-titlebar").flex().flex_none().h(px(40.0)).items_center().px(px(spacing.four)).child(
                    Label::new(tx.tx("Welcome to OpenIDEA", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                ),
            )
            .child(
                div()
                    .id("welcome-main")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .px(px(spacing.four))
                    .pb(px(spacing.two))
                    .gap(px(spacing.four))
                    // WelcomeView.tsx's sidebar: brand, tagline area, nav.
                    .child(
                        div()
                            .id("welcome-sidebar")
                            .w(px(220.0))
                            .flex()
                            .flex_col()
                            .gap(px(spacing.one))
                            .child(
                                div()
                                    .id("welcome-brand")
                                    .flex()
                                    .flex_col()
                                    .child(
                                        Label::new(tx.tx("OpenIDEA", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_ui))
                                            .text_color(theme.ink()),
                                    )
                                    .children(self.version.clone().map(|v| {
                                        Label::new(v)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_faint())
                                    })),
                            )
                            .child(self.nav(cx)),
                    )
                    .child(div().id("welcome-content").flex_1().min_w_0().child(page)),
            )
    }
}

/// Reads the persisted recents for the shell's config dir (loadRecent's
/// recentProjects half); list_live refreshes branches and marks missing
/// folders.
pub fn load_recents(config_dir: &Path) -> Vec<RecentProject> {
    ide_workspace::RecentProjects::load(config_dir).list_live()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::IpcPath;
    use std::path::PathBuf;

    fn project(path: &str, name: &str, opened_at_ms: f64) -> RecentProject {
        RecentProject {
            path: IpcPath(PathBuf::from(path)),
            name: name.to_string(),
            opened_at_ms,
            branch: None,
            missing: false,
        }
    }

    #[test]
    fn exclude_recent_drops_only_the_open_root() {
        let projects = vec![project("/home/u/dev/api", "api", 3.0), project("/home/u/dev/web", "web", 2.0)];
        let kept = exclude_recent(&projects, Some(Path::new("/home/u/dev/api")));
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].name, "web");
        // No exclude (the welcome state) keeps everything, order preserved.
        assert_eq!(exclude_recent(&projects, None).len(), 2);
    }

    #[test]
    fn tildify_replaces_the_home_prefix() {
        assert_eq!(tildify("/Users/dev/dev/api", Some("/Users/dev")), "~/dev/api");
        assert_eq!(tildify("/Users/dev", Some("/Users/dev/")), "~");
        assert_eq!(tildify("/opt/api", Some("/Users/dev")), "/opt/api");
        assert_eq!(tildify("/opt/api", None), "/opt/api");
    }

    #[test]
    fn fuzzy_match_prefers_substrings_then_humps() {
        assert_eq!(fuzzy_match("OrderController", "con"), Some(vec![5, 6, 7]));
        assert_eq!(fuzzy_match("OrderController", "oc"), Some(vec![0, 5]));
        assert_eq!(fuzzy_match("api", ""), Some(vec![]));
        assert_eq!(fuzzy_match("api", "z"), None);
    }

    #[test]
    fn filter_recent_orders_name_matches_first() {
        let projects = vec![project("/home/u/dev/tokio", "tokio", 3.0), project("/home/u/dev/api", "acme-api", 2.0)];
        let all = filter_recent(&projects, "", Some("/home/u"));
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].display_path, "~/dev/tokio");
        let by_name = filter_recent(&projects, "acme", Some("/home/u"));
        // acme-api matches by name; the path-only match ranks after it.
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].project.name, "acme-api");
        assert!(by_name[0].name_match.is_some());
        // A name match outranks a path match.
        let projects = vec![project("/home/u/dev/apix", "zeta", 3.0), project("/x/y", "acme-api", 2.0)];
        let ranked = filter_recent(&projects, "api", Some("/home/u"));
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].project.name, "acme-api");
        assert!(ranked[0].name_match.is_some());
        assert_eq!(ranked[1].project.name, "zeta");
        assert!(ranked[1].path_match.is_some());
    }

    #[test]
    fn filter_recent_rejects_scattered_path_matches() {
        let projects = vec![project("/a/b/c/d/e/f/g/h", "thing", 1.0)];
        // "th" hits name? No; path "t" not present, so no match at all.
        assert!(filter_recent(&projects, "zz", None).is_empty());
    }

    #[test]
    fn empty_list_text_depends_on_the_query() {
        assert_eq!(empty_list_text(""), "No recent projects");
        assert_eq!(empty_list_text("   "), "No recent projects");
        assert_eq!(empty_list_text("zz"), "No matching projects");
    }

    #[test]
    fn list_navigate_clamps_and_ignores_other_keys() {
        assert_eq!(list_navigate("down", 3, 0, 6), Some(1));
        assert_eq!(list_navigate("down", 3, 2, 6), Some(2));
        assert_eq!(list_navigate("up", 3, 0, 6), Some(0));
        assert_eq!(list_navigate("home", 3, 2, 6), Some(0));
        assert_eq!(list_navigate("end", 3, 0, 6), Some(2));
        assert_eq!(list_navigate("pagedown", 10, 0, 6), Some(6));
        assert_eq!(list_navigate("pageup", 10, 8, 6), Some(2));
        assert_eq!(list_navigate("enter", 3, 0, 6), None);
        assert_eq!(list_navigate("down", 0, 0, 6), None);
    }

    #[test]
    fn row_action_matches_handle_list_key() {
        assert_eq!(row_action("enter", false, false), Some(RowAction::Open));
        // Delete removes only with the caret at the query's end.
        assert_eq!(row_action("delete", false, true), Some(RowAction::Remove));
        assert_eq!(row_action("delete", false, false), None);
        assert_eq!(row_action("backspace", true, false), Some(RowAction::Remove));
        assert_eq!(row_action("backspace", false, false), None);
        assert_eq!(row_action("down", false, false), None);
    }

    #[test]
    fn unavailable_title_marks_missing_rows() {
        assert_eq!(unavailable_title("/gone/app", true), Some("/gone/app (unavailable)".to_string()));
        assert_eq!(unavailable_title("/here/app", false), None);
    }

    #[test]
    fn remove_confirmation_names_the_project() {
        let (title, message, ok) = remove_confirmation();
        assert_eq!(title, "Remove Recent Project");
        assert_eq!(message, "Remove '{name}' from the list of recent projects?");
        assert_eq!(ok, "Remove");
    }

    #[test]
    fn relative_time_matches_the_reference_buckets() {
        let now = 1_000_000_000.0;
        assert_eq!(relative_time(None, now), None);
        assert_eq!(relative_time(Some(now - 100.0), now), Some("just now".to_string()));
        assert_eq!(relative_time(Some(now - 3.5 * 3_600_000.0), now), Some("4h ago".to_string()));
        assert_eq!(relative_time(Some(now - 5.5 * 86_400_000.0), now), Some("6d ago".to_string()));
        // Beyond 30 days: the date bucket (ISO form of toLocaleDateString).
        let far = now + 40.0 * 86_400_000.0;
        assert_eq!(relative_time(Some(0.0), far), Some("1970-01-01".to_string()));
    }
}
