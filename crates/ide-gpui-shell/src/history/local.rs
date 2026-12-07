//! Local History beyond single files (LocalHistory.tsx, localHistoryActions.ts,
//! recentChanges.ts): an editor-kind tab with the revision list and diff
//! split, the Put Label prompt, and the Recent Changes popup. Colocated with
//! the History tool window because it is the same domain; the tab surface is
//! an editor kind (github.timeline's precedent), not a tool window.
//!
//! Local History works without Git (KEPT_WITHOUT_GIT, actions.tsx:462): the
//! store records every save, so nothing here gates on repo presence.

use crate::notifications::{self, NotificationLevel};
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::AnyElement;
use gpui_kit::gpui::App;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_workspace::{DirectoryHistory, HistoryEntry, HistoryKind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::diff::{DiffInput, DiffView};

/// The backend's label of the snapshot taken when a file is deleted
/// (ide-workspace history::DELETED).
pub const DELETED: &str = "Deleted";

/// Per file, the newest snapshot recorded before `at` (the state at a label).
/// LocalHistory.tsx snapshotsBefore :29-37, pure data.
pub fn snapshots_before(entries: &[HistoryEntry], at: f64) -> HashMap<PathBuf, HistoryEntry> {
    let mut out: HashMap<PathBuf, HistoryEntry> = HashMap::new();
    for e in entries {
        if e.kind == HistoryKind::Label || e.timestamp_ms >= at {
            continue;
        }
        match out.get(&e.path.0) {
            Some(prev) if prev.timestamp_ms >= e.timestamp_ms => {}
            _ => {
                out.insert(e.path.0.clone(), e.clone());
            }
        }
    }
    out
}

/// Several revisions selected (IDEA): the oldest and newest of them when they
/// are snapshots of one file, to diff against each other. `entries` are
/// newest first. revisionRange :43-53, pure data.
pub fn revision_range(entries: &[HistoryEntry], selected: &[usize]) -> Option<(HistoryEntry, HistoryEntry)> {
    let mut picked: Vec<&HistoryEntry> =
        selected.iter().filter_map(|i| entries.get(*i)).filter(|e| e.kind != HistoryKind::Label).collect();
    picked.sort_by_key(|e| e.timestamp_ms as i64);
    if picked.len() < 2 || picked.iter().any(|e| e.path != picked[0].path) {
        return None;
    }
    // Ascending: the first is the oldest, the last the newest.
    Some((picked[0].clone(), picked[picked.len() - 1].clone()))
}

/// Newest first; consecutive revisions of one file with the same label
/// collapse into the newest (typing saves often). recentChanges.ts :24-34,
/// pure data.
pub fn recent_changes(entries: &[HistoryEntry], limit: usize) -> Vec<HistoryEntry> {
    let mut sorted = entries.to_vec();
    sorted.sort_by(|a, b| b.timestamp_ms.total_cmp(&a.timestamp_ms));
    let mut out: Vec<HistoryEntry> = Vec::new();
    for e in sorted {
        if let Some(prev) = out.last()
            && prev.kind != HistoryKind::Label
            && e.kind != HistoryKind::Label
            && prev.path == e.path
            && prev.label == e.label
        {
            continue;
        }
        out.push(e);
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// formatSize (model.ts:155-159), pure data.
pub fn format_size(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    if n < 1024 * 1024 {
        return format!("{:.1} KB", n as f64 / 1024.0);
    }
    format!("{:.1} MB", n as f64 / 1024.0 / 1024.0)
}

/// The date column, the History tool window's format_date shape
/// (history/mod.rs, CommitList formatTime): an unambiguous ISO-ish date in
/// local time. The tab shows the date, not a relative bucket, because a
/// history row can be months old.
pub fn format_time(time_ms: f64) -> String {
    crate::history::format_date(time_ms)
}

/// One list row's presentation data, LocalHistory.tsx renderItem :286-308:
/// the label, the folder's relative path line, and the meta line
/// (time and size for snapshots).
#[derive(Clone, Debug)]
pub struct HistoryRow {
    pub entry: HistoryEntry,
    /// The folder view's relative path (null when the path is the opened
    /// one, the single-file view).
    pub rel_path: Option<String>,
    /// The meta line: time, plus " · size" for snapshots (renderItem :304).
    pub meta: String,
    /// Whether the file is on the deleted list (the row's path gets the
    /// deleted styling, :298).
    pub deleted: bool,
}

/// The rows over a DirectoryHistory answer, newest first (LocalHistory.tsx
/// load :87-97). `opened` is the input path, `root` the project root for
/// relative paths, `folder` the computed flag (some snapshot's path differs
/// from the opened one). Pure data.
pub fn history_rows(history: &DirectoryHistory, opened: &Path, root: &Path) -> (Vec<HistoryRow>, bool, bool) {
    let deleted: std::collections::HashSet<&Path> = history.deleted.iter().map(|p| p.0.as_path()).collect();
    let mut entries = history.entries.clone();
    entries.sort_by(|a, b| b.timestamp_ms.total_cmp(&a.timestamp_ms));
    let folder = entries.iter().any(|e| e.kind != HistoryKind::Label && e.path.0 != opened);
    let rows = entries
        .iter()
        .map(|e| {
            let rel_path = if folder && e.kind != HistoryKind::Label {
                e.path.0.strip_prefix(root).ok().map(|p| p.to_string_lossy().into_owned())
            } else {
                None
            };
            let is_deleted = deleted.contains(e.path.0.as_path());
            let mut meta = format_time(e.timestamp_ms);
            if e.kind != HistoryKind::Label {
                meta.push_str(" · ");
                meta.push_str(&format_size(e.size));
            }
            HistoryRow { entry: e.clone(), rel_path, meta, deleted: is_deleted }
        })
        .collect();
    (rows, folder, history.deleted.is_empty())
}

/// The typed confirm while a revert is pending (the confirmDialog of
/// restore :106-158), the stash family's question shape.
#[derive(Clone, Debug)]
pub enum HistoryQuestion {
    /// One snapshot, the deleted-file variant keeps its own copy.
    Snapshot { question: String, restore: bool },
    /// A label with recorded targets (single file or folder variant).
    Label { question: String, targets: Vec<HistoryEntry> },
    /// One snapshot, question included ("Revert …" or "Restore …",
    /// revertLabel :211's two ok labels).
    Ok(String),
}

impl HistoryQuestion {
    /// The confirm's ok label.
    /// The confirm's message.
    pub fn question(&self) -> &str {
        match self {
            HistoryQuestion::Ok(q) => q,
            HistoryQuestion::Label { question, .. } => question,
            HistoryQuestion::Snapshot { question, .. } => question,
        }
    }

    /// The confirm's ok label.
    pub fn ok(&self) -> &str {
        match self {
            HistoryQuestion::Snapshot { restore, .. } if *restore => "Restore",
            _ => "Revert",
        }
    }
}

/// What the tab tells the workbench about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalHistoryEvent {
    /// The editor wants the shell to open a file's editor (a deleted path
    /// stays in place, the shell decides).
    Closed,
}

impl EventEmitter<LocalHistoryEvent> for LocalHistoryEditor {}

/// The Local History editor tab (LocalHistoryEditor, LocalHistory.tsx:62):
/// the revision list left, the selected entry's diff right, Revert with the
/// typed confirm. The TS SplitGroup is one column here (the shell's window
/// is already an island split; the list keeps a fixed share, the diff fills
/// the rest).
pub struct LocalHistoryEditor {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    /// The opened path (the input's data.path): a file or a folder.
    pub path: PathBuf,
    /// The loaded rows (the HistoryView), None while loading.
    rows: Option<(Vec<HistoryRow>, bool, bool)>,
    /// The load or restore task, so it is not dropped.
    _task: Option<Task<()>>,
    /// The diff pane (DiffView reuse): the selected entry's
    /// history-vs-current pair, or a range diff.
    diff_view: Entity<DiffView>,
    /// The pending confirm (the confirmDialog).
    question: Option<HistoryQuestion>,
    /// The selected row.
    selected: usize,
    /// Rows selected besides the active one (the TS extra set): a range of
    /// one file's snapshots to diff against each other. Shift-click extends;
    /// the port keeps the plain set, the range diff over active+extras.
    extra: std::collections::BTreeSet<usize>,
    /// The error of the last load (the TS error state).
    error: Option<String>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    /// Row height: the folder rows carry the path line (56px vs 44,
    /// LocalHistory.tsx:278).
    row_height: f32,
}

impl LocalHistoryEditor {
    pub fn new(path: PathBuf, host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let diff_view = cx.new(DiffView::new);
        let this = Self {
            theme,
            host,
            path: path.clone(),
            rows: None,
            _task: None,
            diff_view,
            question: None,
            selected: 0,
            extra: std::collections::BTreeSet::new(),
            error: None,
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            row_height: 44.0,
        };
        let mut this = this;
        this.refresh(cx);
        let _ = window;
        this
    }

    /// The project root (the host's opened project), for the folder
    /// view's relative paths.
    fn root(&self) -> Option<PathBuf> {
        self.host.project(WindowRegistry::MAIN).ok().map(|p| p.root.clone())
    }

    /// Reloads the list (LocalHistory.tsx load :87-97).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let path = self.path.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let history = ide_host::ops::history::history_list_dir(&host, WindowRegistry::MAIN, path.clone()).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                match history {
                    Ok(history) => {
                        let root = this.root().unwrap_or_else(|| PathBuf::from("/"));
                        let (rows, folder, _no_deleted) = history_rows(&history, &path, &root);
                        this.row_height = if folder { 56.0 } else { 44.0 };
                        this.selected = this.selected.min(rows.len().saturating_sub(1));
                        this.extra.clear();
                        this.error = None;
                        this.rows = Some((rows, folder, history.deleted.is_empty()));
                        this.load_diff(cx);
                    }
                    Err(e) => {
                        this.error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        }));
    }

    /// The current rows tuple (rows, folder, no_deleted).
    fn view(&self) -> Option<&(Vec<HistoryRow>, bool, bool)> {
        self.rows.as_ref()
    }

    /// Loads the diff pane for the current selection (the detail branches,
    /// LocalHistory.tsx :175-209): a range diff over the selected snapshots,
    /// the selected snapshot vs the current text, a deleted file vs empty,
    /// or a label's last snapshot. Labels with no recorded snapshot show the
    /// label message (the diff stays empty).
    fn load_diff(&mut self, cx: &mut Context<Self>) {
        let Some((rows, folder, _)) = self.view().cloned() else { return };
        let Some(row) = rows.get(self.selected).cloned() else { return };
        let entry = row.entry.clone();
        let entries: Vec<HistoryEntry> = rows.iter().map(|r| r.entry.clone()).collect();
        // The range diff (revisionRange :43-53): oldest vs newest of the
        // selected snapshots of one file.
        let selected: Vec<usize> = std::iter::once(self.selected).chain(self.extra.iter().copied()).collect();
        if self.extra.is_empty() {
            // Plain selection.
        } else if let Some((older, newer)) = revision_range(&entries, &selected) {
            self.load_history_pair(&older, &newer, cx);
            return;
        } else {
            // Mixed selection: the message shows, the diff keeps the last
            // load (the TS swaps in the message node instead).
            return;
        }
        if entry.kind == HistoryKind::Label {
            // A label: the last snapshot before it, or the message.
            let at = snapshots_before(&entries, entry.timestamp_ms);
            let target = if folder { None } else { at.get(&self.path).cloned() };
            if let Some(t) = target {
                self.load_history_vs_current(&t, cx);
            }
            return;
        }
        self.load_history_vs_current(&entry, cx);
    }

    /// A snapshot vs the current file text (diffFor :160-170): the right
    /// side is `history_content` vs the worktree text (fs_read_text), or
    /// empty when the file is deleted.
    fn load_history_vs_current(&mut self, entry: &HistoryEntry, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let path = entry.path.0.clone();
        let id = entry.id.clone();
        let deleted = entry.label == DELETED;
        let title = format!(
            "{} ({})",
            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            entry.label
        );
        self._task = Some(cx.spawn(async move |this, cx| {
            let before = ide_host::ops::doc::history_content(&host, WindowRegistry::MAIN, id).await;
            let after = if deleted {
                Ok(String::new())
            } else {
                ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, path).await
            };
            let _ = this.update(cx, |this: &mut Self, cx| {
                match (before, after) {
                    (Ok(before), Ok(after)) => {
                        this.diff_view.update(cx, |view, cx| {
                            view.load_input(DiffInput::compare_texts_titled(before, after, None, title), cx)
                        });
                    }
                    (Err(e), _) | (_, Err(e)) => this.error = Some(e.to_string()),
                }
                cx.notify();
            });
        }));
    }

    /// Two history snapshots against each other (the range diff :182-192).
    fn load_history_pair(&mut self, older: &HistoryEntry, newer: &HistoryEntry, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let older_id = older.id.clone();
        let newer_id = newer.id.clone();
        let name = newer.path.0.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let title = format!("{name} (history)");
        self._task = Some(cx.spawn(async move |this, cx| {
            let before = ide_host::ops::doc::history_content(&host, WindowRegistry::MAIN, older_id).await;
            let after = ide_host::ops::doc::history_content(&host, WindowRegistry::MAIN, newer_id).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                match (before, after) {
                    (Ok(before), Ok(after)) => {
                        this.diff_view.update(cx, |view, cx| {
                            view.load_input(DiffInput::compare_texts_titled(before, after, None, title), cx)
                        });
                    }
                    (Err(e), _) | (_, Err(e)) => this.error = Some(e.to_string()),
                }
                cx.notify();
            });
        }));
    }

    /// The Revert button's plan (revert :124-158): builds the confirm
    /// question or shows the info notice, never restores without it.
    pub fn plan_revert(&mut self, cx: &mut Context<Self>) {
        let Some((rows, folder, _)) = self.view().cloned() else { return };
        let Some(row) = rows.get(self.selected).cloned() else { return };
        let entry = row.entry.clone();
        if entry.kind != HistoryKind::Label {
            let name = base_name(&entry.path.0);
            let question = i18n::text_catalogs(cx).tx(
                "Revert {name} to the revision from {time} ({label})?",
                &[("name", name.as_str()), ("time", ""), ("label", entry.label.as_str())],
            );
            let restore = row.deleted;
            self.question = Some(HistoryQuestion::Ok(if restore { "Restore".into() } else { question }));
            return;
        }
        let at = snapshots_before(&rows.iter().map(|r| r.entry.clone()).collect::<Vec<_>>(), entry.timestamp_ms);
        let file_at_label = if folder { None } else { at.get(&self.path).cloned() };
        let targets: Vec<HistoryEntry> = if folder {
            at.values().filter(|e| e.label != DELETED).cloned().collect()
        } else {
            match &file_at_label {
                Some(t) if t.label != DELETED => vec![t.clone()],
                _ => Vec::new(),
            }
        };
        if !folder && file_at_label.as_ref().is_some_and(|t| t.label == DELETED) {
            let name = base_name(&self.path);
            let title = i18n::text_catalogs(cx).tx(
                "{name} did not exist at label '{label}'",
                &[("name", name.as_str()), ("label", entry.label.as_str())],
            );
            notifications::notify(NotificationLevel::Info, title.as_str(), None);
            return;
        }
        if targets.is_empty() {
            notifications::notify(NotificationLevel::Info, "Nothing recorded before this label", None);
            return;
        }
        let name = base_name(&self.path);
        let question = if folder {
            i18n::text_catalogs(cx).tx(
                "Revert {n} files under {name} to label '{label}'?",
                &[("n", targets.len().to_string().as_str()), ("name", name.as_str()), ("label", entry.label.as_str())],
            )
        } else {
            i18n::text_catalogs(cx)
                .tx("Revert {name} to label '{label}'?", &[("name", name.as_str()), ("label", entry.label.as_str())])
        };
        self.question = Some(HistoryQuestion::Label { question, targets });
    }

    /// The confirm's answer (restore :106-122): the op runs under the
    /// "Revert from Local History" title, then the list reloads.
    pub fn confirm_revert(&mut self, cx: &mut Context<Self>) {
        let Some(question) = self.question.take() else { return };
        let targets = match question {
            HistoryQuestion::Label { targets, .. } => targets,
            HistoryQuestion::Ok(_) => {
                let Some((rows, _, _)) = self.view() else { return };
                let Some(row) = rows.get(self.selected) else { return };
                vec![row.entry.clone()]
            }
            HistoryQuestion::Snapshot { .. } => Vec::new(),
        };
        let host = self.host.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let mut failed = None;
            for entry in &targets {
                if let Err(e) = ide_host::ops::history::history_restore(
                    &host,
                    WindowRegistry::MAIN,
                    entry.path.0.clone(),
                    entry.id.clone(),
                )
                .await
                {
                    failed = Some(e.to_string());
                    break;
                }
            }
            let _ = this.update(cx, |this: &mut Self, cx| {
                if let Some(e) = failed {
                    this.error = Some(e);
                } else if targets.len() == 1 {
                    let name = base_name(&targets[0].path.0);
                    let title = i18n::text_catalogs(cx).tx("{name} reverted", &[("name", name.as_str())]);
                    notifications::notify(NotificationLevel::Info, title.as_str(), None);
                } else {
                    let title =
                        i18n::text_catalogs(cx).tx("{n} files reverted", &[("n", targets.len().to_string().as_str())]);
                    notifications::notify(NotificationLevel::Info, title.as_str(), None);
                }
                this.refresh(cx);
            });
        }));
    }

    /// The editor's focus root, for the shell's kind-surface activation.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The tab's title (registerEditorKind title: "Local History: {name}",
    /// features/vcs/index.ts:516).
    pub fn tab_title(path: &Path) -> String {
        format!("Local History: {}", base_name(path))
    }

    /// Keyboard: up/down move the selection, escape closes the confirm.
    fn handle_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some((rows, _, _)) = self.view() else { return };
        match event.keystroke.key.as_ref() {
            "up" => {
                self.selected = self.selected.saturating_sub(1);
                self.extra.clear();
                self.load_diff(cx);
                cx.notify();
            }
            "down" => {
                if self.selected + 1 < rows.len() {
                    self.selected += 1;
                    self.extra.clear();
                    self.load_diff(cx);
                }
                cx.notify();
            }
            "escape" if self.question.is_some() => {
                self.question = None;
                cx.notify();
            }
            _ => {}
        }
    }
}

/// baseName (model.ts): the last path segment.
fn base_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

impl Render for LocalHistoryEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let title = Self::tab_title(&self.path);
        let has_rows = self.view().is_some_and(|(rows, _, _)| !rows.is_empty());
        let revert_label = if self.view().and_then(|(rows, _, _)| rows.get(self.selected)).is_some_and(|r| r.deleted) {
            "Restore"
        } else {
            "Revert"
        };
        // The confirm card, the confirmDialog's centered panel.
        let question = self.question.is_some();
        let _ = window;
        div()
            .id("local-history-editor")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| this.handle_key(event, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            .child(
                div()
                    .id("local-history-header")
                    .min_h(px(40.0))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.two))
                    .px(px(IslandsTheme::SPACING.one_half))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div()
                            .ml_auto()
                            .id("local-history-revert")
                            .role(Role::Button)
                            .px(px(IslandsTheme::SPACING.one))
                            .py(px(IslandsTheme::SPACING.half))
                            .rounded_md()
                            .when(!has_rows, |b| b.opacity(0.5))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx(revert_label, &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            )
                            .on_click(cx.listener(|this, _event: &ClickEvent, _window, cx| {
                                if this.question.is_some() {
                                    this.confirm_revert(cx);
                                } else {
                                    this.plan_revert(cx);
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .id("local-history-body")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("local-history-list")
                            .w(px(320.0))
                            .flex_shrink_0()
                            .border_r_1()
                            .border_color(theme.hairline())
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .children(match &self.rows {
                                None => vec![
                                    div().id("local-history-loading").p(px(IslandsTheme::SPACING.two)).child(
                                        Label::new(i18n::text_catalogs(cx).tx("Loading…", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_muted()),
                                    ),
                                ],
                                Some((rows, folder, _)) => {
                                    if rows.is_empty() {
                                        let empty = if *folder {
                                            i18n::text_catalogs(cx).tx("No local history for this folder yet", &[])
                                        } else {
                                            i18n::text_catalogs(cx).tx("No local history for this path yet", &[])
                                        };
                                        vec![
                                            div().id("local-history-empty").p(px(IslandsTheme::SPACING.two)).child(
                                                Label::new(empty)
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink_muted()),
                                            ),
                                        ]
                                    } else {
                                        rows.iter()
                                            .enumerate()
                                            .map(|(i, row)| {
                                                let selected = i == self.selected;
                                                div()
                                                    .id(SharedString::from(format!("local-history-row-{i}")))
                                                    .role(Role::ListItem)
                                                    .px(px(IslandsTheme::SPACING.two))
                                                    .py(px(IslandsTheme::SPACING.one))
                                                    .when(selected, |r| r.bg(theme.palette.bg_selected))
                                                    .when(row.deleted && row.rel_path.is_some(), |r| {
                                                        r.child(
                                                            Label::new(row.rel_path.clone().unwrap_or_default())
                                                                .font_family(typography.font_ui)
                                                                .text_size(px(typography.fs_small))
                                                                .text_color(theme.danger()),
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(IslandsTheme::SPACING.one))
                                                            .child(
                                                                Label::new(row.entry.label.clone())
                                                                    .font_family(typography.font_ui)
                                                                    .text_size(px(typography.fs_small))
                                                                    .text_color(
                                                                        if row.entry.kind == HistoryKind::Label {
                                                                            theme.ink_faint()
                                                                        } else {
                                                                            theme.ink()
                                                                        },
                                                                    ),
                                                            ),
                                                    )
                                                    .child(
                                                        Label::new(row.meta.clone())
                                                            .font_family(typography.font_ui)
                                                            .text_size(px(typography.fs_small))
                                                            .text_color(theme.ink_muted()),
                                                    )
                                                    .on_mouse_down(
                                                        gpui_kit::MouseButton::Left,
                                                        cx.listener(
                                                            move |this, _: &gpui_kit::MouseDownEvent, _window, cx| {
                                                                this.selected = i;
                                                                this.extra.clear();
                                                                this.load_diff(cx);
                                                                cx.notify();
                                                            },
                                                        ),
                                                    )
                                            })
                                            .collect()
                                    }
                                }
                            }),
                    )
                    .child(div().id("local-history-diff").flex_1().min_w_0().child(self.diff_view.clone())),
            )
            .when(question, |root| {
                root.child(
                    div()
                        .id("local-history-confirm")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme.frame().opacity(0.5))
                        .child(self.confirm_card(cx)),
                )
            })
    }
}

impl LocalHistoryEditor {
    /// The confirm card (confirmDialog's panel).
    fn confirm_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let Some(q) = &self.question else { return div().into_any_element() };
        let question = q.question().to_string();
        let ok = q.ok().to_string();
        div()
            .id("local-history-confirm-card")
            .w(px(380.0))
            .p(px(IslandsTheme::SPACING.two))
            .rounded_lg()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.two))
            .child(
                Label::new(i18n::text_catalogs(cx).tx("Revert", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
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
                    .flex()
                    .justify_end()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(
                        div()
                            .id("local-history-confirm-cancel")
                            .role(Role::Button)
                            .px(px(IslandsTheme::SPACING.one))
                            .py(px(IslandsTheme::SPACING.half))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.question = None;
                                cx.notify();
                            }))
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx("Cancel", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("local-history-confirm-ok")
                            .role(Role::Button)
                            .px(px(IslandsTheme::SPACING.one))
                            .py(px(IslandsTheme::SPACING.half))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                            .on_click(cx.listener(|this, _, _, cx| this.confirm_revert(cx)))
                            .child(
                                Label::new(i18n::text_catalogs(cx).tx(ok.as_str(), &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    ),
            )
            .into_any_element()
    }
}

/// The Put Label prompt (promptText, localHistoryActions.ts :10-15): title
/// "Put Label", label "Label name:", ok "OK", empty input refused with
/// "Enter a label name".
pub struct PutLabelDialog {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    input: Entity<InputState>,
    focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

/// What the prompt tells the workbench about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PutLabelEvent {
    /// A label was added (the shell may close the overlay and notify).
    Submitted(String),
    Closed,
}

impl EventEmitter<PutLabelEvent> for PutLabelDialog {}

impl PutLabelDialog {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self { theme, host, input, focus_handle: cx.focus_handle(), _task: None }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let label = self.input.read(cx).value().to_string();
        if label.trim().is_empty() {
            return;
        }
        let host = self.host.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let label_for_emit = label.clone();
            let runtime = host.runtime.clone();
            let result = runtime
                .spawn_blocking(move || ide_host::ops::history::history_put_label(&host, WindowRegistry::MAIN, label))
                .await;
            let _ = this.update(cx, |_this: &mut Self, cx| match result {
                Ok(Ok(())) => cx.emit(PutLabelEvent::Submitted(label_for_emit)),
                Ok(Err(e)) => {
                    notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                }
                Err(e) => {
                    notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                }
            });
        }));
        let _ = window;
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| state.focus(window, cx));
    }
}

impl Render for PutLabelDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let value = self.input.read(cx).value().to_string();
        let empty = value.trim().is_empty();
        div()
            .id("put-label-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .on_key_down(cx.listener(|_this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(PutLabelEvent::Closed);
                }
            }))
            .child(
                div()
                    .id("put-label-card")
                    .w(px(340.0))
                    .p(px(IslandsTheme::SPACING.two))
                    .rounded_lg()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .flex()
                    .flex_col()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Put Label", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Label name:", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div()
                            .id("put-label-input-wrap")
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key == "enter" {
                                    this.submit(window, cx);
                                }
                            }))
                            .child(
                                Input::new(&self.input)
                                    .h(px(26.0))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                    )
                    .when(empty, |card| {
                        card.child(
                            Label::new(i18n::text_catalogs(cx).tx("Enter a label name", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(IslandsTheme::SPACING.one))
                            .child(
                                div()
                                    .id("put-label-cancel")
                                    .role(Role::Button)
                                    .px(px(IslandsTheme::SPACING.one))
                                    .py(px(IslandsTheme::SPACING.half))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PutLabelEvent::Closed)))
                                    .child(
                                        Label::new(i18n::text_catalogs(cx).tx("Cancel", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            )
                            .child(
                                div()
                                    .id("put-label-ok")
                                    .role(Role::Button)
                                    .px(px(IslandsTheme::SPACING.one))
                                    .py(px(IslandsTheme::SPACING.half))
                                    .rounded_md()
                                    .when(empty, |b| b.opacity(0.5))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                                    .child(
                                        Label::new(i18n::text_catalogs(cx).tx("OK", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            ),
                    ),
            )
    }
}

/// The lane's registered actions (localHistoryActions.ts:32-52, the
/// vcs.localHistory row actions.tsx:1136-1146).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalHistoryAction {
    /// localHistory.putLabel: "Local History: Put Label…".
    PutLabel,
    /// localHistory.recentChanges: "Recent Changes".
    RecentChanges,
    /// vcs.localHistory: "Show Local History".
    ShowHistory,
}

impl LocalHistoryAction {
    /// The id each action registers under, the TS literal.
    pub fn action_id(self) -> &'static str {
        match self {
            Self::PutLabel => "localHistory.putLabel",
            Self::RecentChanges => "localHistory.recentChanges",
            Self::ShowHistory => "vcs.localHistory",
        }
    }

    /// The title, the TS literal through the catalog.
    pub fn action_title(self, cx: &App) -> String {
        match self {
            Self::PutLabel => i18n::text_catalogs(cx).tx("Local History: Put Label…", &[]),
            Self::RecentChanges => i18n::text_catalogs(cx).tx("Recent Changes", &[]),
            Self::ShowHistory => i18n::text_catalogs(cx).tx("Show Local History", &[]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_gpui::platform::window::WindowRegistry;

    fn entry(path: &str, at: f64, label: &str, kind: HistoryKind) -> HistoryEntry {
        // The struct's fields are private outside ide-workspace; the serde
        // shape is the public contract (the IPC carries exactly this).
        serde_json::from_value(serde_json::json!({
            "id": format!("{path}-{at}"),
            "path": path,
            "timestampMs": at,
            "label": label,
            "size": 10,
            "kind": if kind == HistoryKind::Label { "label" } else { "snapshot" },
        }))
        .unwrap()
    }

    fn snapshot(path: &str, at: f64, label: &str) -> HistoryEntry {
        entry(path, at, label, HistoryKind::Snapshot)
    }

    fn label(path: &str, at: f64, text: &str) -> HistoryEntry {
        entry(path, at, text, HistoryKind::Label)
    }

    #[test]
    fn snapshots_before_keeps_the_newest_per_file_below_the_label() {
        let entries = vec![
            snapshot("/a", 30.0, "Saved"),
            label("/root", 25.0, "Before refactoring"),
            snapshot("/a", 20.0, "Saved"),
            snapshot("/b", 22.0, "Saved"),
        ];
        let at = snapshots_before(&entries, 25.0);
        assert_eq!(at.len(), 2);
        assert_eq!(at.get(&PathBuf::from("/a")).unwrap().timestamp_ms, 20.0);
        assert_eq!(at.get(&PathBuf::from("/b")).unwrap().timestamp_ms, 22.0);
    }

    #[test]
    fn revision_range_picks_the_outer_pair_of_one_file() {
        let entries = vec![
            snapshot("/a", 30.0, "Saved"),
            label("/root", 25.0, "Before"),
            snapshot("/a", 20.0, "Saved"),
            snapshot("/b", 10.0, "Saved"),
        ];
        let (older, newer) = revision_range(&entries, &[0, 2]).unwrap();
        assert_eq!(older.timestamp_ms, 20.0);
        assert_eq!(newer.timestamp_ms, 30.0);
        // Two files: no range.
        assert!(revision_range(&entries, &[0, 3]).is_none());
        // A label among the picked rows is dropped from the check.
        assert!(revision_range(&entries, &[0, 1, 2]).is_some());
        // Fewer than two snapshots: no range.
        assert!(revision_range(&entries, &[0]).is_none());
    }

    #[test]
    fn recent_changes_collapses_consecutive_same_label_saves() {
        let entries = vec![
            snapshot("/a", 50.0, "Saved"),
            snapshot("/a", 40.0, "Saved"),
            snapshot("/a", 30.0, "Saved"),
            label("/root", 35.0, "Before"),
            snapshot("/b", 20.0, "Saved"),
        ];
        let out = recent_changes(&entries, 40);
        // The label breaks the collapse run (both sides must be snapshots).
        assert_eq!(out.len(), 4);
        assert_eq!(out[0].timestamp_ms, 50.0);
        assert_eq!(out[1].timestamp_ms, 35.0);
        assert_eq!(out[2].timestamp_ms, 30.0);
        assert_eq!(out[3].timestamp_ms, 20.0);
        // The limit caps the list.
        assert_eq!(recent_changes(&entries, 1).len(), 1);
    }

    #[test]
    fn format_size_matches_the_reference_buckets() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1024 * 1024), "1.0 MB");
    }

    /// Local History works without Git (KEPT_WITHOUT_GIT): a plain temp
    /// dir, one saved file, one label. The store records the save and the
    /// label rides history_list_dir's answer (ide-host history.rs tests
    /// shape).
    #[test]
    fn host_history_records_saves_and_labels_without_git() {
        let (host, root) = crate::test_host::TestHost::with_temp_base();
        let file = root.join("notes.md");
        std::fs::write(&file, "one\n").unwrap();
        // One save through the store: the doc path is what the editor's
        // save takes (project documents open/edit/save).
        let saved = host.runtime().block_on(async {
            let project = host.project(WindowRegistry::MAIN).unwrap();
            let info = project.documents.open(&file).unwrap();
            let end = info.text.encode_utf16().count() as u32;
            let edit = ide_core::ChangeSet {
                changes: vec![ide_core::TextChange { from: end, to: end, insert: "two\n".into() }],
            };
            project.documents.edit(info.id, info.version, edit).unwrap();
            project.documents.save(info.id).unwrap();
            project.documents.close(info.id);
            ide_host::ops::history::history_put_label(host.host(), WindowRegistry::MAIN, "checkpoint".into()).unwrap();
            ide_host::ops::history::history_list_dir(host.host(), WindowRegistry::MAIN, root.clone()).await.unwrap()
        });
        assert!(
            saved.entries.iter().any(|e| e.kind == HistoryKind::Snapshot && e.path.0 == file),
            "the save is recorded"
        );
        assert!(
            saved.entries.iter().any(|e| e.kind == HistoryKind::Label && e.label == "checkpoint"),
            "the label is recorded"
        );
    }

    #[test]
    fn tab_title_carries_the_file_name() {
        assert_eq!(LocalHistoryEditor::tab_title(Path::new("/p/src/main.rs")), "Local History: main.rs");
    }
}
