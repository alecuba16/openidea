//! Problems tool window, the ProblemsView.tsx slice: grouped by file, severity
//! label, click/Enter jumps to file:line in the editor. Diagnostics come from
//! the host's IdeEvent broadcast (the same stream the React app's
//! diagnostics.ts consumes), full per-(file, producer) replacements.

use crate::host::HostHandle;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{Diagnostic, IdeEvent, Severity};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Row height, the tree's 28px rhythm (tree/mod.rs ROW_HEIGHT).
pub const ROW_HEIGHT: f32 = 28.0;

/// One problem row. Plain data, unit-testable. `line`/`col` are 0-based
/// (IPC convention), `display` is the 1-based "line:col" IDEA shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemRow {
    pub path: PathBuf,
    pub line: u32,
    pub col: u32,
    pub message: String,
    pub severity: Severity,
}

impl ProblemRow {
    /// The 1-based line:col the row shows.
    pub fn position(&self) -> String {
        format!("{}:{}", self.line + 1, self.col + 1)
    }

    /// The severity label (error/warning/info/hint), lowercase like IDEA's filter tabs.
    pub fn severity_label(&self) -> &'static str {
        match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
            Severity::Hint => "hint",
        }
    }

    pub fn from_diagnostic(path: &Path, item: &Diagnostic) -> Self {
        Self {
            path: path.to_path_buf(),
            line: item.range.start.line,
            col: item.range.start.col,
            message: item.message.clone(),
            severity: item.severity,
        }
    }
}

/// The per-path, per-producer store diagnostics.ts keeps: each `Diagnostics`
/// event is a full replacement for one (path, source) pair; an empty list
/// removes the pair, and a path with no sources left disappears.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProblemsStore {
    by_path: BTreeMap<PathBuf, BTreeMap<String, Vec<ProblemRow>>>,
}

impl ProblemsStore {
    /// Applies one `Diagnostics` event, storeDiagnostics rules: empty items
    /// delete the source, a path left with no sources is dropped entirely.
    pub fn replace(&mut self, path: PathBuf, source: String, items: &[Diagnostic]) {
        if items.is_empty() {
            if let Some(sources) = self.by_path.get_mut(&path)
                && sources.remove(&source).is_some()
                && sources.is_empty()
            {
                self.by_path.remove(&path);
            }
            return;
        }
        let rows: Vec<ProblemRow> = items.iter().map(|item| ProblemRow::from_diagnostic(&path, item)).collect();
        self.by_path.entry(path).or_default().insert(source, rows);
    }

    /// The rows of one file, concatenated across producers, errors first
    /// then warnings, stable otherwise (sortProblems bySeverity).
    pub fn file_rows(&self, path: &Path) -> Vec<ProblemRow> {
        self.by_path
            .get(path)
            .map(|sources| {
                let mut rows: Vec<ProblemRow> = sources.values().flatten().cloned().collect();
                rows.sort_by_key(|row| severity_rank(row.severity));
                rows
            })
            .unwrap_or_default()
    }

    /// The grouped view the body renders: files in path order (BTreeMap),
    /// each with its concatenated, severity-sorted rows.
    pub fn groups(&self) -> Vec<(PathBuf, Vec<ProblemRow>)> {
        self.by_path
            .keys()
            .map(|path| (path.clone(), self.file_rows(path)))
            .filter(|(_, rows)| !rows.is_empty())
            .collect()
    }

    pub fn total(&self) -> usize {
        self.groups().iter().map(|(_, rows)| rows.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }
}

/// Error > warning > info > hint, sortProblems' severity order.
fn severity_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
        Severity::Hint => 3,
    }
}

/// What the body shows. Loading until the first event arrives (honest: no
/// source answered yet), Live afterwards even when empty ("No problems found").
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ProblemsState {
    /// No Diagnostics event has arrived yet; the backend said nothing so far.
    #[default]
    Loading,
    /// At least one producer published, possibly an empty set.
    Live(ProblemsStore),
}

impl ProblemsState {
    pub fn empty_note(&self) -> Option<String> {
        match self {
            Self::Loading => Some("Waiting for diagnostics…".into()),
            Self::Live(store) if store.is_empty() => Some("No problems found".into()),
            Self::Live(_) => None,
        }
    }
}

/// What the tool window tells the shell; the same deep link a find match uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProblemsToolWindowEvent {
    OpenFile { path: PathBuf, line: u32, col: u32 },
}

impl EventEmitter<ProblemsToolWindowEvent> for ProblemsToolWindow {}

/// Problems tool window: file-grouped rows, severity labels, click/Enter opens
/// file at line. Fed by the IdeEvent broadcast, no polling.
pub struct ProblemsToolWindow {
    theme: IslandsTheme,
    state: ProblemsState,
    /// Project root, to shorten group headers to relative paths.
    root: PathBuf,
    /// Consumes the host's IdeEvent broadcast; Diagnostics events fold in.
    _events: Option<Task<()>>,
    focus_handle: FocusHandle,
    /// One focus handle per rendered row, so each problem is a tab stop.
    row_focus_handles: Vec<FocusHandle>,
}

impl ProblemsToolWindow {
    pub fn new(
        host: Arc<HostHandle>,
        theme: IslandsTheme,
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut events = host.subscribe();
        let event_task = cx.spawn_in(window, async move |this, cx| {
            loop {
                match events.recv().await {
                    Ok(IdeEvent::Diagnostics { path, source, items }) => {
                        let path = path.into_path_buf();
                        let _ = this.update_in(cx, |problems, _window, cx| {
                            problems.apply(path, &source, &items, cx);
                        });
                    }
                    // The host went away: stop listening instead of spinning.
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Ok(_) => continue,
                }
            }
        });
        Self {
            theme,
            state: ProblemsState::default(),
            root,
            _events: Some(event_task),
            focus_handle: cx.focus_handle(),
            row_focus_handles: Vec::new(),
        }
    }

    /// Theme swap from the shell (the tree/find pane pattern).
    pub fn set_theme(&mut self, theme: IslandsTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    /// Folds one Diagnostics event in; first event flips Loading to Live.
    fn apply(&mut self, path: PathBuf, source: &str, items: &[Diagnostic], cx: &mut Context<Self>) {
        if matches!(self.state, ProblemsState::Loading) {
            self.state = ProblemsState::Live(ProblemsStore::default());
        }
        if let ProblemsState::Live(store) = &mut self.state {
            store.replace(path, source.to_string(), items);
        }
        let rows = self.state.groups_total();
        if self.row_focus_handles.len() != rows {
            self.row_focus_handles = (0..rows).map(|_| cx.focus_handle()).collect();
        }
        cx.notify();
    }

    fn activate_row(&mut self, path: PathBuf, line: u32, col: u32, cx: &mut Context<Self>) {
        cx.emit(ProblemsToolWindowEvent::OpenFile { path, line, col });
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, _cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            window.prevent_default();
        }
    }

    /// The path shown as the group header, relative to the project root.
    fn rel(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| path.to_string_lossy().into_owned())
    }

    fn severity_color(&self, severity: Severity) -> gpui_kit::gpui::Hsla {
        match severity {
            Severity::Error => self.theme.danger().hsla(),
            Severity::Warning => self.theme.warning().hsla(),
            Severity::Info | Severity::Hint => self.theme.ink_secondary().hsla(),
        }
    }

    fn group_header(&self, path: &Path, count: usize) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let rel = self.rel(path);
        div()
            .id(format!("problems-group-{rel}"))
            .h(px(ROW_HEIGHT))
            .pl(px(spacing.two))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one_half))
            .overflow_hidden()
            .child(
                Label::new(rel)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary().hsla()),
            )
            .child(
                Label::new(count.to_string())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint().hsla()),
            )
    }

    /// One problem row: severity label, line:col, message. Click and
    /// Enter/space open the file at the problem; each row is a tab stop.
    fn problem_row(&self, row: &ProblemRow, index: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = self.row_focus_handles.get(index).cloned();
        let (path, key_path) = (row.path.clone(), row.path.clone());
        let (line, col) = (row.line, row.col);
        let color = self.severity_color(row.severity);
        let mut element = div()
            .id(format!("problems-row-{index}"))
            .h(px(ROW_HEIGHT))
            .pl(px(spacing.two))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one_half))
            .overflow_hidden()
            .hover(|s| s.bg(theme.palette.bg_tree_hover.hsla()))
            .on_click(cx.listener(move |problems, _: &ClickEvent, _, cx| {
                problems.activate_row(path.clone(), line, col, cx);
            }))
            .on_key_down(cx.listener(move |problems, event: &KeyDownEvent, _, cx| {
                if key_activates(event) {
                    problems.activate_row(key_path.clone(), line, col, cx);
                }
            }))
            .child(
                Label::new(row.severity_label())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(color),
            )
            .child(
                Label::new(row.position())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint().hsla()),
            )
            .child(
                div().flex_1().min_w_0().overflow_hidden().child(
                    Label::new(row.message.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink().hsla()),
                ),
            );
        if let Some(focus) = focus {
            element = element.track_focus(&focus).tab_index(0).focus_visible(|s| {
                s.bg(theme.palette.bg_stripe_hover.hsla()).border_1().border_color(theme.focus_ring().hsla())
            });
        }
        element
    }

    fn body(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        match &self.state {
            ProblemsState::Live(store) if !store.is_empty() => {
                let mut list = div().id("problems-list").flex_1().min_h_0().overflow_y_scroll().flex().flex_col();
                let mut index = 0;
                for (path, rows) in store.groups() {
                    list = list.child(self.group_header(&path, rows.len())).children(
                        rows.iter()
                            .map(|row| {
                                let element = self.problem_row(row, index, cx);
                                index += 1;
                                element
                            })
                            .collect::<Vec<_>>(),
                    );
                }
                list.into_any_element()
            }
            state => {
                let note = state.empty_note().unwrap_or_else(|| "No problems found".to_string());
                div()
                    .flex_1()
                    .p(px(spacing.two))
                    .child(
                        Label::new(note)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted().hsla()),
                    )
                    .into_any_element()
            }
        }
    }
}

impl ProblemsState {
    /// Row count across groups, for focus-handle allocation.
    fn groups_total(&self) -> usize {
        match self {
            Self::Loading => 0,
            Self::Live(store) => store.total(),
        }
    }
}

/// Enter or space activates a control, the stripe-button key rule.
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

impl ProblemsToolWindow {
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ProblemsToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .id("problems-tool-window")
            .role(Role::Group)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island().hsla())
            .child(self.body(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{ProblemRow, ProblemsState, ProblemsStore};
    use ide_core::{Diagnostic, Pos, Range, Severity};
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn item(message: &str, severity: Severity) -> Diagnostic {
        Diagnostic {
            range: Range::new(Pos::new(3, 7), Pos::new(3, 9)),
            severity,
            message: message.to_string(),
            source: Some("test-server".into()),
            code: None,
            unnecessary: false,
            deprecated: false,
            server: None,
        }
    }

    #[test]
    fn rows_carry_the_zero_based_position_and_one_based_display() {
        let row = ProblemRow::from_diagnostic(PathBuf::from("/p/a.rs").as_path(), &item("boom", Severity::Error));
        assert_eq!((row.line, row.col), (3, 7));
        assert_eq!(row.position(), "4:8");
        assert_eq!(row.severity_label(), "error");
    }

    #[test]
    fn severity_labels_cover_every_variant() {
        let labels = [
            (Severity::Error, "error"),
            (Severity::Warning, "warning"),
            (Severity::Info, "info"),
            (Severity::Hint, "hint"),
        ];
        for (severity, label) in labels {
            let row = ProblemRow { path: PathBuf::from("/p/a"), line: 0, col: 0, message: String::new(), severity };
            assert_eq!(row.severity_label(), label);
        }
    }

    #[test]
    fn replacements_follow_store_diagnostics_rules() {
        let mut store = ProblemsStore::default();
        // First publication: the pair lands, Loading is the caller's concern.
        store.replace(PathBuf::from("/p/a.rs"), "rust-analyzer".into(), &[item("boom", Severity::Error)]);
        assert_eq!(store.total(), 1);
        // A second producer on the same file: rows concatenate, errors first.
        store.replace(PathBuf::from("/p/a.rs"), "eslint".into(), &[item("unused", Severity::Warning)]);
        let rows = store.file_rows(PathBuf::from("/p/a.rs").as_path());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].message, "boom", "errors sort before warnings");
        assert_eq!(rows[0].severity, Severity::Error);
        assert_eq!(rows[1].message, "unused");
        // Same producer republishes a full replacement, not an append.
        store.replace(PathBuf::from("/p/a.rs"), "eslint".into(), &[]);
        assert_eq!(store.file_rows(PathBuf::from("/p/a.rs").as_path()).len(), 1, "empty items delete the source");
        // Last source emptied: the file disappears entirely.
        store.replace(PathBuf::from("/p/a.rs"), "rust-analyzer".into(), &[]);
        assert!(store.is_empty());
    }

    #[test]
    fn groups_are_path_ordered_and_skip_empty_files() {
        let mut store = ProblemsStore::default();
        store.replace(PathBuf::from("/p/b.rs"), "s".into(), &[item("b", Severity::Warning)]);
        store.replace(PathBuf::from("/p/a.rs"), "s".into(), &[item("a", Severity::Error)]);
        // A file whose only items are gone is not a group.
        store.replace(PathBuf::from("/p/c.rs"), "s".into(), &[]);
        let groups = store.groups();
        let paths: Vec<&PathBuf> = groups.iter().map(|(p, _)| p).collect();
        assert_eq!(paths, [&PathBuf::from("/p/a.rs"), &PathBuf::from("/p/b.rs")]);
        assert_eq!(store.total(), 2);
    }

    #[test]
    fn state_notes_are_honest_per_state() {
        assert_eq!(ProblemsState::Loading.empty_note().as_deref(), Some("Waiting for diagnostics…"));
        let mut state = ProblemsState::Live(ProblemsStore::default());
        assert_eq!(state.empty_note().as_deref(), Some("No problems found"));
        let mut store = ProblemsStore::default();
        store.replace(PathBuf::from("/p/a.rs"), "s".into(), &[item("boom", Severity::Error)]);
        state = ProblemsState::Live(store);
        assert_eq!(state.empty_note(), None, "a populated list shows rows, not a note");
    }

    /// Mirrors the store semantics the event loop exercises, without a host:
    /// a HashMap of events applied in arrival order.
    #[test]
    fn event_sequence_end_to_end_folding() {
        let mut store = ProblemsStore::default();
        let mut events: HashMap<PathBuf, Vec<(String, Vec<Diagnostic>)>> = HashMap::new();
        events.insert(
            PathBuf::from("/p/src/main.rs"),
            vec![
                ("rust-analyzer".to_string(), vec![item("cannot find x", Severity::Error)]),
                ("rust-analyzer".to_string(), vec![]),
                ("spell".to_string(), vec![item("typo", Severity::Hint)]),
            ],
        );
        for (path, publications) in &events {
            for (source, items) in publications {
                store.replace(path.clone(), source.clone(), items);
            }
        }
        assert_eq!(store.total(), 1);
        let rows = store.file_rows(PathBuf::from("/p/src/main.rs").as_path());
        assert_eq!(rows[0].message, "typo");
        assert_eq!(rows[0].severity, Severity::Hint);
    }
}
