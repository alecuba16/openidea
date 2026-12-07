//! Git Stashes (A5-4): the StashesPanel/Commit tab surface — the stash
//! list over `vcs_stashes`, the Stash Changes dialog (StashChanges.tsx)
//! over `vcs_stash_push`, the Unstash dialog (UnstashDialog, changeOps.tsx
//! showUnstashDialog) over `vcs_stash_apply`, and the Drop/Clear danger
//! confirms (dropStash/clearStashes). The shell's Commit tool window has
//! a single Changes tab today, so the surface is the center overlay the
//! Branches popup already uses: list on top, the open dialog below, the
//! same typed confirm family as A5-2/A5-3.

use crate::theme::IslandsTheme;
use gpui_kit::component::Sizable;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{App, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

use super::ROW_HEIGHT;

/// The overlay's geometry, the Branches popup's (no anchor coordinates on
/// the Commit tool window in the shell yet, so it centres the same way).
pub const PANEL_WIDTH: f32 = 460.0;
pub const PANEL_MAX_HEIGHT: f32 = 460.0;
/// The list's minimum footprint (StashesPanel's tree before the split).
const MIN_LIST_ROWS: f32 = 4.0;

/// What the overlay is showing: the rows list, one of the two dialogs, or
/// a typed danger confirm on top of whatever was open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StashView {
    /// The stash rows (StashesPanel's tree, empty note "No stashes").
    List,
    /// The Stash Changes dialog (StashChanges.tsx's StashDialog).
    Create,
    /// The Unstash Changes dialog (UnstashDialog).
    Unstash,
    /// The paths a stash affects (StashChanges.tsx): the tracked changes
    /// of the stash commit plus its untracked snapshot, over
    /// `vcs_commit_files`.
    ShowChanges,
}

/// One path in the Show Changes view (StashChanges.tsx's rows): the
/// change kind label and the file's repo-relative path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StashPathRow {
    pub kind: ide_vcs::ChangeKind,
    pub path: String,
    /// The row sits under the "Untracked Files" group.
    pub untracked: bool,
}

/// The Show Changes rows from a stash's two `vcs_commit_files` answers
/// (StashChanges.tsx's stashFiles): the tracked changes first, then the
/// untracked snapshot flagged for its "Untracked Files" group.
pub fn stash_paths(tracked: &[ide_vcs::ChangedFile], untracked: &[ide_vcs::ChangedFile]) -> Vec<StashPathRow> {
    tracked
        .iter()
        .map(|f| StashPathRow { kind: f.kind, path: f.path.clone(), untracked: false })
        .chain(untracked.iter().map(|f| StashPathRow { kind: f.kind, path: f.path.clone(), untracked: true }))
        .collect()
}

/// The row's kind label (model.ts KIND_COLOR's names).
pub fn stash_path_kind_label(cx: &App, kind: ide_vcs::ChangeKind) -> String {
    match kind {
        ide_vcs::ChangeKind::Added => i18n::text_catalogs(cx).tx("Added", &[]),
        ide_vcs::ChangeKind::Modified => i18n::text_catalogs(cx).tx("Modified", &[]),
        ide_vcs::ChangeKind::Deleted => i18n::text_catalogs(cx).tx("Deleted", &[]),
        ide_vcs::ChangeKind::Renamed => i18n::text_catalogs(cx).tx("Renamed", &[]),
        ide_vcs::ChangeKind::Untracked | ide_vcs::ChangeKind::Ignored => {
            i18n::text_catalogs(cx).tx("Untracked Files", &[])
        }
        ide_vcs::ChangeKind::Conflicted => i18n::text_catalogs(cx).tx("Conflict", &[]),
    }
}

/// A typed danger confirm (the confirmDialog of dropStash/clearStashes,
/// changeOps.tsx:1226/1244), the same family as the branch guards.
#[derive(Clone, Debug)]
pub enum StashQuestion {
    /// "Drop Stash" with the ref and message (or no message variant).
    Drop { question: String, ok: String, stash: ide_vcs::Stash },
    /// "Clear Stashes" with the repository name (or the no-name variant).
    Clear { question: String, ok: String },
    /// The unstash conflict disclosure after a pop that conflicted: the
    /// entry stays (git semantics, the reference routes to Resolve
    /// Conflicts): rows Resolve Conflicts / Close.
    Conflicted { repository: String, stash: String },
}

/// One stash row (StashesPanel's renderNode): the message text (the
/// "WIP on"/"On" prefix split, model.ts stashLabel), its relative time,
/// and the branch it was made on when the message says so.
#[derive(Clone, Debug)]
pub struct StashRow {
    pub stash: ide_vcs::Stash,
    /// stashLabel's text: the message after "On <branch>: ", or the whole
    /// message when it does not match.
    pub text: String,
    /// stashLabel's branch.
    pub branch: Option<String>,
    pub time: String,
}

impl StashRow {
    /// The row's identity, StashesPanel's stashKey input: index plus the
    /// entry's stable fields.
    pub fn key(&self) -> String {
        format!("{}:{}:{}:{}", self.stash.index, self.stash.id, self.stash.message, self.stash.time_ms)
    }
}

/// stashLabel (model.ts:173): "WIP on <branch>: <text>" / "On <branch>:
/// <text>" split into the branch and the text; anything else is the whole
/// message with no branch.
pub fn stash_label(message: &str) -> (Option<String>, String) {
    for prefix in ["WIP on ", "On "] {
        if let Some(rest) = message.strip_prefix(prefix)
            && let Some((branch, text)) = rest.split_once(':')
        {
            let text = text.trim();
            let text = if text.is_empty() { message.to_string() } else { text.to_string() };
            return (Some(branch.to_string()), text);
        }
    }
    (None, message.to_string())
}

/// The row list from a `vcs_stashes` answer, index order (StashesPanel's
/// flat map over the entries; the multi-repo grouping is out of scope).
pub fn stash_rows(stashes: &[ide_vcs::Stash], now_ms: f64) -> Vec<StashRow> {
    stashes
        .iter()
        .map(|stash| {
            let (branch, text) = stash_label(&stash.message);
            StashRow {
                stash: stash.clone(),
                text,
                branch,
                time: relative_time(stash.time_ms, now_ms).unwrap_or_default(),
            }
        })
        .collect()
}

/// The row's relative time, the welcome panel's bucket shape (the shell's
/// existing honest stand-in for formatTime's toLocaleDateString).
fn relative_time(opened_at_ms: f64, now_ms: f64) -> Option<String> {
    let diff = now_ms - opened_at_ms;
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
    Some(crate::welcome::relative_time(Some(opened_at_ms), now_ms).unwrap_or_default())
}

/// The drop confirm (dropStash, changeOps.tsx:1226-1230): the message
/// variant when the entry carries one, the plain ref otherwise; params
/// run through the catalog at the call site.
pub fn drop_question(cx: &App, stash: &ide_vcs::Stash) -> (String, String, ide_vcs::Stash) {
    let tx = i18n::text_catalogs(cx);
    let message = stash.message.trim();
    let question = if message.is_empty() {
        tx.tx("Drop {ref}? This cannot be undone.", &[("ref", &stash_ref(stash))])
    } else {
        tx.tx("Drop {ref} “{message}”? This cannot be undone.", &[("ref", &stash_ref(stash)), ("message", message)])
    };
    (question, tx.tx("Drop", &[]), stash.clone())
}

/// The clear confirm (clearStashes, changeOps.tsx:1244-1248): the
/// repository-name variant; the shell has one repo so the plain one.
pub fn clear_question(cx: &App) -> (String, String) {
    let tx = i18n::text_catalogs(cx);
    (tx.tx("Clear all stashes in this repository? This cannot be undone.", &[]), tx.tx("Clear", &[]))
}

/// The stash ref the TS surfaces use (`stash@{index}`).
pub fn stash_ref(stash: &ide_vcs::Stash) -> String {
    format!("stash@{{{}}}", stash.index)
}

/// What an unstash means, its titles (unstashTitles, changeOps.tsx:972-981).
pub fn unstash_title(cx: &App, stash: &ide_vcs::Stash, pop: bool, branch: Option<&str>) -> String {
    let tx = i18n::text_catalogs(cx);
    let reference = stash_ref(stash);
    if let Some(branch) = branch {
        return tx.tx("Unstash {ref} as branch {branch}", &[("ref", &reference), ("branch", branch)]);
    }
    if pop { tx.tx("Pop {ref}", &[("ref", &reference)]) } else { tx.tx("Apply {ref}", &[("ref", &reference)]) }
}

/// The success title of a finished unstash (unstashTitles' success half).
pub fn unstash_success(cx: &App, index: u32, pop: bool, branch: Option<&str>) -> String {
    let tx = i18n::text_catalogs(cx);
    let reference = format!("stash@{{{index}}}");
    if let Some(branch) = branch {
        return tx.tx("Unstashed {ref} on branch {branch}", &[("ref", &reference), ("branch", branch)]);
    }
    if pop { tx.tx("Unstashed {ref}", &[("ref", &reference)]) } else { tx.tx("Applied {ref}", &[("ref", &reference)]) }
}

/// The Dropped success title (dropStash's runOp success).
pub fn dropped_title(cx: &App, index: u32) -> String {
    i18n::text_catalogs(cx).tx("Dropped {ref}", &[("ref", &format!("stash@{{{index}}}"))])
}

/// What the Stashes overlay tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StashEvent {
    /// The stash list changed (push/apply/pop/drop/clear finished): the
    /// Changes window refreshes.
    Changed,
    /// A plain info notification (the runOp success titles).
    Note {
        title: String,
        body: Option<String>,
    },
    /// An operation failed on the host: the error notification.
    Failed {
        message: String,
    },
    /// An unstash conflicted: the entry stays; the message carries the
    /// repository and stash message for the Resolve Conflicts offer.
    Conflict {
        repository: String,
        stash: String,
    },
    Closed,
}

impl EventEmitter<StashEvent> for StashesOverlay {}

/// The Stashes overlay: list, Stash Changes dialog, Unstash dialog, and
/// the typed confirms — one surface the shell mounts over the work.
pub struct StashesOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    /// The rows over `vcs_stashes` (StashesPanel's tree).
    rows: Vec<StashRow>,
    /// The selected row (the tree's lead selection).
    selected: usize,
    /// The dialog currently open, or the rows list.
    view: StashView,
    /// The typed confirm while one is pending.
    question: Option<StashQuestion>,
    /// The Create dialog's fields (StashDialog's state).
    message_input: gpui_kit::gpui::Entity<InputState>,
    keep_index: bool,
    include_untracked: bool,
    /// The Unstash dialog's fields (UnstashDialog's state).
    unstash_index: usize,
    unstash_pop: bool,
    unstash_reinstate_index: bool,
    /// The Unstash dialog's As new branch field (UnstashDialog's Input).
    unstash_branch_input: gpui_kit::gpui::Entity<InputState>,
    /// vcs.stashSelected's paths (changeOps.tsx:854's `paths`): the Create
    /// dialog stashes only these when set.
    create_paths: Option<Vec<std::path::PathBuf>>,
    /// The stash whose paths the Show Changes view lists, and those
    /// paths once loaded (the empty state while the load runs).
    show_changes: Option<(ide_vcs::Stash, Vec<StashPathRow>)>,
    /// The host task while any stash op runs, so it is not dropped.
    _op: Option<gpui_kit::Task<()>>,
    /// The list load task.
    _load: Option<gpui_kit::Task<()>>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
}

impl StashesOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let message_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("WIP", &[])));
        let unstash_branch_input = cx.new(|cx| InputState::new(window, cx));
        let focus_handle = cx.focus_handle();
        let mut this = Self {
            theme,
            host,
            rows: Vec::new(),
            selected: 0,
            view: StashView::List,
            question: None,
            message_input,
            keep_index: false,
            include_untracked: false,
            unstash_index: 0,
            unstash_pop: false,
            unstash_reinstate_index: false,
            unstash_branch_input,
            create_paths: None,
            show_changes: None,
            _op: None,
            _load: None,
            focus_handle,
            scroll_handle: ScrollHandle::new(),
        };
        this.refresh(cx);
        this
    }

    /// Reloads the rows (`vcs_stashes`, StashesPanel's effect).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let stashes = ide_host::ops::vcs::vcs_stashes(&host, WindowRegistry::MAIN, None).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                let now_ms = chrono_based_now_ms();
                this.rows = stash_rows(&stashes.unwrap_or_default(), now_ms);
                if this.selected >= this.rows.len() {
                    this.selected = this.rows.len().saturating_sub(1);
                }
                cx.notify();
            });
        }));
    }

    /// The Stash Changes dialog (StashChanges.tsx's StashDialog +
    /// stashChanges, changeOps.tsx:854): message, Keep index, Include
    /// untracked files, Create Stash.
    pub fn open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = StashView::Create;
        self.message_input.update(cx, |state, cx| state.set_value(String::new(), window, cx));
        self.keep_index = false;
        self.include_untracked = false;
        self.focus_message(window, cx);
        cx.notify();
    }

    /// vcs.stashSelected (Stash Selected Files…, actions.tsx:1573): the
    /// same Create dialog, but the stash is scoped to the passed paths
    /// (stashChanges(paths)); a plain open clears the scope.
    pub fn open_create_for(&mut self, paths: Vec<std::path::PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.create_paths = (!paths.is_empty()).then_some(paths);
        self.open_create(window, cx);
    }

    /// The Unstash Changes dialog (showUnstashDialog).
    pub fn open_unstash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = StashView::Unstash;
        self.unstash_index = 0;
        self.unstash_pop = false;
        self.unstash_reinstate_index = false;
        self.unstash_branch_input.update(cx, |state, cx| state.set_value(String::new(), window, cx));
        cx.notify();
    }

    /// vcs.unstashAs (Unstash As…, actions.tsx:1640, showUnstashAsDialog):
    /// the Unstash dialog on the selected row with the branch field focused
    /// (the TS seeds it with `stash-as-<index>`-style intent: the user types
    /// the new branch name; the shell leaves the field empty like open_unstash
    /// but lands on the same form). Honest error when no row is selected.
    pub fn open_unstash_as(&mut self, cx: &mut Context<Self>) -> bool {
        if self.rows.get(self.selected).is_none() {
            return false;
        }
        self.view = StashView::Unstash;
        self.unstash_index = self.selected;
        self.unstash_pop = false;
        self.unstash_reinstate_index = false;
        cx.notify();
        true
    }

    /// The selected row's stash, for the palette row-context ids
    /// (the standing ruling: the action operates on the selected stash row).
    pub fn selected_stash(&self) -> Option<ide_vcs::Stash> {
        self.rows.get(self.selected).map(|row| row.stash.clone())
    }

    /// The Clear danger confirm from the palette (clearStashes): the
    /// same confirm the list's Clear button asks, so one accept path.
    pub fn ask_clear_all(&mut self, cx: &mut Context<Self>) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        self.ask_clear(cx);
        true
    }

    /// The paths a stash affects (showStashChanges, StashChanges.tsx):
    /// the stash commit's tracked changes (`vcs_commit_files` on its id)
    /// plus the untracked snapshot (the same call on the third parent).
    pub fn open_show_changes(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(stash) = self.rows.get(self.selected).map(|row| row.stash.clone()) else { return };
        self.view = StashView::ShowChanges;
        self.show_changes = Some((stash.clone(), Vec::new()));
        let host = self.host.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let tracked =
                ide_host::ops::vcs::vcs_commit_files(&host, WindowRegistry::MAIN, None, stash.id.clone()).await;
            let untracked_id = stash.untracked.clone();
            let untracked = match untracked_id {
                Some(id) => ide_host::ops::vcs::vcs_commit_files(&host, WindowRegistry::MAIN, None, id).await,
                None => Ok(Vec::new()),
            };
            let _ = this.update(cx, |this: &mut Self, cx| {
                let rows = stash_paths(&tracked.unwrap_or_default(), &untracked.unwrap_or_default());
                if let Some((_, paths)) = this.show_changes.as_mut() {
                    *paths = rows;
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn focus_message(&mut self, window: &mut Window, cx: &mut App) {
        self.message_input.update(cx, |state, cx| state.focus(window, cx));
    }

    /// The Create dialog's submit (Create Stash): `vcs_stash_push` with
    /// the fields (stashChanges' onDone, changeOps.tsx:861-871).
    pub fn submit_create(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let message = self.message_input.read(cx).value().trim().to_string();
        let message = (!message.is_empty()).then_some(message);
        let include_untracked = self.include_untracked;
        let keep_index = self.keep_index;
        let create_paths = self.create_paths.take();
        self.view = StashView::List;
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let pushed = ide_host::ops::vcs::vcs_stash_push(
                &host,
                WindowRegistry::MAIN,
                None,
                message,
                include_untracked,
                keep_index,
                create_paths,
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| match pushed {
                Ok(()) => {
                    this.refresh(cx);
                    cx.emit(StashEvent::Note { title: i18n_catalog(cx, "Changes stashed"), body: None });
                    cx.emit(StashEvent::Changed);
                }
                Err(e) => {
                    cx.emit(StashEvent::Failed { message: e.message });
                }
            });
        }));
        cx.notify();
    }

    /// An unstash (Apply/Pop Stash, the Unstash dialog's submit): save-all
    /// is out of scope (no open editors in this shell lane), the call is
    /// `vcs_stash_apply` with the dialog's flags. As new branch is the
    /// dialog's branch field — a plain input, so it is in scope.
    fn start_apply(&mut self, pop: bool, reinstate_index: bool, branch: Option<String>, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(self.unstash_index).cloned() else { return };
        let stash = row.stash.clone();
        self.view = StashView::List;
        let host = self.host.clone();
        let as_branch = branch.map(|b| b.trim().to_string()).filter(|b| !b.is_empty());
        let effective_pop = pop || as_branch.is_some();
        let effective_reinstate = reinstate_index || as_branch.is_some();
        self._op = Some(cx.spawn(async move |this, cx| {
            let applied = ide_host::ops::vcs::vcs_stash_apply(
                &host,
                WindowRegistry::MAIN,
                None,
                stash,
                effective_pop,
                effective_reinstate,
                as_branch.clone(),
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| match applied {
                Ok(result) => match result.outcome {
                    ide_vcs::StashApplyOutcome::Done => {
                        this.refresh(cx);
                        let title = unstash_success(cx, result.index, effective_pop, as_branch.as_deref());
                        cx.emit(StashEvent::Note { title, body: None });
                        cx.emit(StashEvent::Changed);
                    }
                    ide_vcs::StashApplyOutcome::Conflicts { repository } => {
                        // git semantics (write.rs unstash_selected): a
                        // conflicting apply leaves the entry; a pop only
                        // drops it after a clean apply, so the entry stays
                        // here too. The reference routes to Resolve
                        // Conflicts — the shell offers that on the event.
                        this.refresh(cx);
                        cx.emit(StashEvent::Conflict {
                            repository: repository.display().to_string(),
                            stash: result.index.to_string(),
                        });
                        cx.emit(StashEvent::Changed);
                    }
                },
                Err(e) => {
                    cx.emit(StashEvent::Failed { message: e.message });
                }
            });
        }));
        cx.notify();
    }

    /// Drop with the danger confirm first (dropStash).
    fn ask_drop(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(self.selected).cloned() else { return };
        let (question, ok, stash) = drop_question(cx, &row.stash);
        self.question = Some(StashQuestion::Drop { question, ok, stash });
        cx.notify();
    }

    /// Clear all with the danger confirm first (clearStashes).
    fn ask_clear(&mut self, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let (question, ok) = clear_question(cx);
        self.question = Some(StashQuestion::Clear { question, ok });
        cx.notify();
    }

    /// The confirm's primary answer (Drop / Clear).
    fn accept_question(&mut self, cx: &mut Context<Self>) {
        match self.question.take() {
            Some(StashQuestion::Drop { stash, .. }) => {
                let host = self.host.clone();
                self._op = Some(cx.spawn(async move |this, cx| {
                    let dropped = ide_host::ops::vcs::vcs_stash_drop(&host, WindowRegistry::MAIN, None, stash).await;
                    let _ = this.update(cx, |this: &mut Self, cx| match dropped {
                        Ok(index) => {
                            this.refresh(cx);
                            cx.emit(StashEvent::Note { title: dropped_title(cx, index), body: None });
                            cx.emit(StashEvent::Changed);
                        }
                        Err(e) => {
                            cx.emit(StashEvent::Failed { message: e.message });
                        }
                    });
                }));
            }
            Some(StashQuestion::Clear { .. }) => {
                let host = self.host.clone();
                self._op = Some(cx.spawn(async move |this, cx| {
                    let cleared = ide_host::ops::vcs::vcs_stash_clear(&host, WindowRegistry::MAIN, None).await;
                    let _ = this.update(cx, |this: &mut Self, cx| match cleared {
                        Ok(()) => {
                            this.rows.clear();
                            this.selected = 0;
                            cx.emit(StashEvent::Note { title: i18n_catalog(cx, "Stashes cleared"), body: None });
                            cx.emit(StashEvent::Changed);
                        }
                        Err(e) => {
                            cx.emit(StashEvent::Failed { message: e.message });
                        }
                    });
                }));
            }
            Some(StashQuestion::Conflicted { .. }) | None => {}
        }
        cx.notify();
    }

    fn cancel_question(&mut self, cx: &mut Context<Self>) {
        self.question = None;
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            if self.question.is_some() {
                self.cancel_question(cx);
            } else if self.view != StashView::List {
                self.view = StashView::List;
                self.show_changes = None;
                cx.notify();
            } else {
                cx.emit(StashEvent::Closed);
            }
            return;
        }
        let len = if self.question.is_some() {
            2
        } else if self.view == StashView::List {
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
                        StashView::List => self.activate_row(window, cx),
                        StashView::Create => self.submit_create(window, cx),
                        StashView::Unstash => self.submit_unstash(cx),
                        StashView::ShowChanges => {
                            self.view = StashView::List;
                            self.show_changes = None;
                            cx.notify();
                        }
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

    /// The Unstash dialog's primary (Apply Stash / Pop Stash depending on
    /// the checkbox).
    fn submit_unstash(&mut self, cx: &mut Context<Self>) {
        let branch = self.unstash_branch_input.read(cx).value().to_string();
        self.start_apply(self.unstash_pop, self.unstash_reinstate_index, Some(branch), cx);
    }

    /// A list row's activation: Enter opens the Show Changes view for
    /// the selected stash (the reference's showStashChanges).
    fn activate_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_show_changes(window, cx);
    }

    // ---- uitest seams ----

    /// The visible rows (the uitest row assert).
    pub fn visible_rows(&self) -> &[StashRow] {
        &self.rows
    }

    /// The pending confirm's kind: 0 none, 1 drop, 2 clear.
    pub fn question_pending(&self) -> u8 {
        match self.question {
            None => 0,
            Some(StashQuestion::Drop { .. }) => 1,
            Some(StashQuestion::Clear { .. }) => 2,
            Some(StashQuestion::Conflicted { .. }) => 3,
        }
    }

    /// The open view: 1 list, 2 create, 3 unstash, 4 show changes.
    pub fn view_kind(&self) -> u8 {
        match self.view {
            StashView::List => 1,
            StashView::Create => 2,
            StashView::Unstash => 3,
            StashView::ShowChanges => 4,
        }
    }

    pub fn uitest_open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_create(window, cx);
    }

    pub fn uitest_open_unstash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_unstash(window, cx);
    }

    pub fn uitest_set_message(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.message_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        cx.notify();
    }

    pub fn uitest_toggle_keep_index(&mut self, cx: &mut Context<Self>) {
        self.keep_index = !self.keep_index;
        cx.notify();
    }

    pub fn uitest_toggle_untracked(&mut self, cx: &mut Context<Self>) {
        self.include_untracked = !self.include_untracked;
        cx.notify();
    }

    pub fn uitest_submit_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit_create(window, cx);
    }

    /// Select the unstash dialog's entry (its radio list).
    pub fn uitest_select_unstash(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.rows.len() {
            self.unstash_index = index;
            cx.notify();
        }
    }

    pub fn uitest_toggle_pop(&mut self, cx: &mut Context<Self>) {
        self.unstash_pop = !self.unstash_pop;
        cx.notify();
    }

    pub fn uitest_toggle_reinstate(&mut self, cx: &mut Context<Self>) {
        self.unstash_reinstate_index = !self.unstash_reinstate_index;
        cx.notify();
    }

    pub fn uitest_set_branch(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.unstash_branch_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        cx.notify();
    }

    pub fn uitest_submit_unstash(&mut self, cx: &mut Context<Self>) {
        self.submit_unstash(cx);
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

    /// The list's Drop Stash (the toolbar trash / the row menu).
    pub fn uitest_drop(&mut self, cx: &mut Context<Self>) {
        self.ask_drop(cx);
    }

    /// The list's Clear Stashes.
    pub fn uitest_clear(&mut self, cx: &mut Context<Self>) {
        self.ask_clear(cx);
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let active = index == self.selected;
        let row = &self.rows[index];
        let tooltip = format!("stash@{{{}}}: {}\n{}", row.stash.index, row.stash.message, row.time);
        div()
            .id(SharedString::from(format!("stash-row-{index}")))
            .role(Role::ListItem)
            .aria_label(tooltip.clone())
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
                Label::new(row.text.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() }),
            )
            .child(
                div().flex_1().min_w_0().overflow_hidden().flex().justify_end().gap(px(spacing.one)).child(
                    Label::new(row.time.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            )
            .when_some(row.branch.clone(), |row_el, branch| {
                row_el.child(
                    Label::new(branch)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
            })
            .into_any_element()
    }

    /// The confirm's two rows: the primary (danger ink) and Cancel.
    fn question_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let (title, body, ok) = match self.question.clone() {
            Some(StashQuestion::Drop { question, ok, .. }) => (tx.tx("Drop Stash", &[]), question, ok),
            Some(StashQuestion::Clear { question, ok }) => (tx.tx("Clear Stashes", &[]), question, ok),
            Some(StashQuestion::Conflicted { .. }) => (
                tx.tx("Unstash Changes", &[]),
                tx.tx(
                    "The stash could not be applied cleanly. Resolve the conflicts, then apply or drop the stash.",
                    &[],
                ),
                tx.tx("Resolve Conflicts", &[]),
            ),
            None => (String::new(), String::new(), String::new()),
        };
        div()
            .id("stash-question")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.two))
            .child(
                Label::new(title)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(body)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(
                div()
                    .id("stash-question-rows")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .pt(px(spacing.one))
                    .child(
                        div()
                            .id("stash-question-primary")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(ok.clone())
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
                                Label::new(ok)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.danger()),
                            ),
                    )
                    .child(
                        div()
                            .id("stash-question-cancel")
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
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.cancel_question(cx);
                            }))
                            .child(
                                Label::new(tx.tx("Cancel", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    ),
            )
    }

    /// The Stash Changes dialog body (StashDialog's form).
    fn create_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let message = self.message_input.clone();
        let keep_index = self.keep_index;
        let include_untracked = self.include_untracked;
        div()
            .id("stash-create-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                Label::new(tx.tx("Stash", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(tx.tx("Message:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&message).h(px(28.)).w_full().aria_label(tx.tx("Message", &[])))
            .child(
                div()
                    .id("stash-create-options")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing.one_half))
                    .child(
                        Checkbox::new(SharedString::from("stash-keep-index"))
                            .checked(keep_index)
                            .accessibility_label(tx.tx("Keep index", &[]))
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.keep_index = *on;
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(tx.tx("Keep index", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Checkbox::new(SharedString::from("stash-include-untracked"))
                            .checked(include_untracked)
                            .accessibility_label(tx.tx("Include untracked files", &[]))
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.include_untracked = *on;
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(tx.tx("Include untracked files", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            .child(
                div()
                    .id("stash-create-buttons")
                    .flex()
                    .gap(px(spacing.one))
                    .pt(px(spacing.half))
                    .child(
                        div()
                            .id("stash-create-submit")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Create Stash", &[]))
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
                                Label::new(tx.tx("Create Stash", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("stash-create-cancel")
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
                                this.view = StashView::List;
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

    /// The Unstash dialog body (UnstashDialog's form, single repo).
    fn unstash_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let chosen = self.unstash_index;
        let pop = self.unstash_pop;
        let reinstate = self.unstash_reinstate_index;
        let branch_input = self.unstash_branch_input.clone();
        let primary = if pop { tx.tx("Pop Stash", &[]) } else { tx.tx("Apply Stash", &[]) };
        let mut list = div()
            .id("stash-unstash-entries")
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .max_h(px(140.0))
            .overflow_y_scroll();
        for (index, row) in self.rows.iter().enumerate() {
            let name = format!("stash@{{{}}}: {}", row.stash.index, row.stash.message);
            let active = index == chosen;
            list = list.child(
                div()
                    .id(SharedString::from(format!("stash-unstash-entry-{index}")))
                    .role(Role::RadioButton)
                    .tab_index(0)
                    .aria_label(name.clone())
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(active, |s| s.bg(theme.palette.bg_tab_selected))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.unstash_index = index;
                        cx.notify();
                    }))
                    .child(
                        Label::new(name)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(if active { theme.ink() } else { theme.ink_secondary() }),
                    ),
            );
        }
        div()
            .id("stash-unstash-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                Label::new(tx.tx("Unstash Changes", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(tx.tx("Stashes:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(list)
            .child(
                div()
                    .id("stash-unstash-options")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing.one_half))
                    .child(
                        Checkbox::new(SharedString::from("stash-pop"))
                            .checked(pop)
                            .accessibility_label(tx.tx("Pop stash", &[]))
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.unstash_pop = *on;
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(tx.tx("Pop stash", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Checkbox::new(SharedString::from("stash-reinstate"))
                            .checked(reinstate)
                            .accessibility_label(tx.tx("Reinstate index", &[]))
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.unstash_reinstate_index = *on;
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(tx.tx("Reinstate index", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            .child(
                Label::new(tx.tx("As new branch:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&branch_input).h(px(28.)).w_full().aria_label(tx.tx("As new branch", &[])))
            .child(
                div()
                    .id("stash-unstash-buttons")
                    .flex()
                    .gap(px(spacing.one))
                    .pt(px(spacing.half))
                    .child(
                        div()
                            .id("stash-unstash-submit")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(primary.clone())
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.submit_unstash(cx);
                            }))
                            .child(
                                Label::new(primary)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("stash-unstash-cancel")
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
                                this.view = StashView::List;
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

    /// The list body: the toolbar (StashesPanel's toolbar buttons) and
    /// the rows.
    fn list_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let has_rows = !self.rows.is_empty();
        let rows: Vec<_> = self.rows.iter().enumerate().map(|(i, _)| self.row(i, cx)).collect();
        let empty = if has_rows { String::new() } else { tx.tx("No stashes", &[]) };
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
            .id("stash-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(spacing.one_half))
            .gap(px(spacing.one))
            .child(
                div()
                    .id("stash-toolbar")
                    .role(Role::Toolbar)
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child({
                        let theme = theme.clone();
                        let typography = IslandsTheme::TYPOGRAPHY;
                        div().id("stash-toolbar-title").flex_1().child(
                            Label::new(tx.tx("Stashes", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.ink()),
                        )
                    })
                    .child(toolbar_button("stash-toolbar-create", tx.tx("Stash Changes…", &[]), false))
                    .child(toolbar_button("stash-toolbar-show", tx.tx("Show Changes", &[]), !has_rows).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_show_changes(window, cx);
                        }),
                    ))
                    .child(toolbar_button("stash-toolbar-unstash", tx.tx("Unstash Changes…", &[]), !has_rows).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_unstash(window, cx);
                        }),
                    ))
                    .child(toolbar_button("stash-toolbar-apply", tx.tx("Apply Stash", &[]), !has_rows).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.start_apply(false, false, None, cx);
                        }),
                    ))
                    .child(toolbar_button("stash-toolbar-pop", tx.tx("Pop Stash", &[]), !has_rows).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.start_apply(true, false, None, cx);
                        }),
                    ))
                    .child(toolbar_button("stash-toolbar-drop", tx.tx("Drop Stash", &[]), !has_rows).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.ask_drop(cx);
                        }),
                    ))
                    .child(toolbar_button("stash-toolbar-clear", tx.tx("Clear Stashes…", &[]), !has_rows).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.ask_clear(cx);
                        }),
                    )),
            )
            .child(
                div()
                    .id("stash-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .when(!has_rows, |list| {
                        list.child(
                            div().id("stash-rows-empty").px(px(spacing.two)).py(px(spacing.one)).child(
                                Label::new(empty)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            ),
                        )
                    })
                    .children(rows)
                    .child(
                        div().id("stash-rows-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll_handle)
                                .id("stash-scrollbar-thumb")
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

    /// The paths a stash affects (StashChanges.tsx): the kind-labelled
    /// rows, the "Untracked Files" group header before its rows, and a
    /// Close button (the dialog's single cancel button).
    fn show_changes_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let rows: Vec<_> = self.show_changes.as_ref().map(|(_, paths)| paths.as_slice()).unwrap_or(&[]).to_vec();
        let mut rendered = Vec::with_capacity(rows.len() + 1);
        let mut untracked_header_done = false;
        for (i, row) in rows.iter().enumerate() {
            if row.untracked && !untracked_header_done {
                untracked_header_done = true;
                rendered.push(
                    div()
                        .id("stash-show-untracked-header")
                        .mt(px(spacing.one))
                        .px(px(spacing.two))
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx("Untracked Files", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.ink_secondary()),
                        )
                        .into_any_element(),
                );
            }
            let kind = stash_path_kind_label(cx, row.kind);
            let path = row.path.clone();
            rendered.push(
                div()
                    .id(SharedString::from(format!("stash-show-row-{i}")))
                    .role(Role::ListItem)
                    .aria_label(path.clone())
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .child(
                        Label::new(kind)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        div().flex_1().min_w_0().overflow_hidden().child(
                            Label::new(path)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                    )
                    .into_any_element(),
            );
        }
        div()
            .id("stash-show-changes")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(spacing.one_half))
            .gap(px(spacing.one))
            .child(
                div()
                    .id("stash-show-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .children(rendered)
                    .child(
                        div().id("stash-show-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll_handle)
                                .id("stash-show-scrollbar-thumb")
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
            .child(
                div().id("stash-show-footer").flex().flex_none().justify_end().p(px(spacing.one_half)).child(
                    div()
                        .id("stash-show-close")
                        .role(Role::Button)
                        .tab_index(0)
                        .aria_label(i18n::text_catalogs(cx).tx("Close", &[]))
                        .h(px(ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .px(px(spacing.one))
                        .rounded(px(IslandsTheme::RADIUS.small))
                        .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.view = StashView::List;
                            this.show_changes = None;
                            cx.notify();
                        }))
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx("Close", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                ),
            )
    }
}

impl Render for StashesOverlay {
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
                StashView::List => list_h,
                StashView::Create => 260.0,
                StashView::Unstash => 380.0,
                StashView::ShowChanges => PANEL_MAX_HEIGHT,
            }
        };
        let body = if question {
            self.question_view(cx).into_any_element()
        } else {
            match view {
                StashView::List => self.list_view(cx).into_any_element(),
                StashView::Create => self.create_view(cx).into_any_element(),
                StashView::Unstash => self.unstash_view(cx).into_any_element(),
                StashView::ShowChanges => self.show_changes_view(cx).into_any_element(),
            }
        };
        let tx = i18n::text_catalogs(cx);
        let title = if question {
            String::new()
        } else {
            match view {
                StashView::List => tx.tx("Stashes", &[]),
                StashView::Create => tx.tx("Stash Changes…", &[]),
                StashView::Unstash => tx.tx("Unstash Changes…", &[]),
                StashView::ShowChanges => {
                    let reference = self.show_changes.as_ref().map(|(stash, _)| stash_ref(stash)).unwrap_or_default();
                    tx.tx("Paths Affected by {ref}", &[("ref", &reference)])
                }
            }
        };
        div()
            .id("stashes-overlay")
            .aria_label(tx.tx("Stashes", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(StashEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("stashes-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("stashes-panel")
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
                                .id("stashes-header")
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
                        .child(div().id("stashes-body").flex_1().min_h_0().flex().flex_col().child(body)),
                ),
            )
    }
}

/// The catalog lookup the overlay's async arms share.
fn i18n_catalog(cx: &App, key: &str) -> String {
    i18n::text_catalogs(cx).tx(key, &[])
}

/// Wall-clock ms, the host's `SystemTime` (no chrono dependency in the
/// shell; the stash times come from the same clock the host reads).
fn chrono_based_now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stash(index: u32, message: &str, time_ms: f64) -> ide_vcs::Stash {
        ide_vcs::Stash {
            index,
            message: message.to_string(),
            time_ms,
            id: format!("id{index}"),
            base: Some("base".into()),
            untracked: None,
        }
    }

    #[test]
    fn stash_label_splits_the_wip_prefix() {
        // model.ts:173: "WIP on"/"On <branch>: <text>" splits; anything
        // else is the whole message.
        assert_eq!(
            stash_label("WIP on main: fix the parser"),
            (Some("main".to_string()), "fix the parser".to_string())
        );
        assert_eq!(
            stash_label("On feature/x: chase the bug"),
            (Some("feature/x".to_string()), "chase the bug".to_string())
        );
        assert_eq!(stash_label("On main:"), (Some("main".to_string()), "On main:".to_string()));
        assert_eq!(stash_label("custom note"), (None, "custom note".to_string()));
    }

    #[test]
    fn stash_rows_carry_the_ref_and_time() {
        let now = 10_000_000.0;
        let rows = stash_rows(&[stash(0, "WIP on main: wip", 9_000_000.0), stash(1, "note", now)], now);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].text, "wip");
        assert_eq!(rows[0].branch.as_deref(), Some("main"));
        assert_eq!(rows[0].time, "just now");
        assert_eq!(rows[1].text, "note");
        assert_eq!(rows[1].branch, None);
        assert_eq!(rows[1].key(), format!("1:id1:note:{}", now));
    }

    #[test]
    fn stash_paths_orders_tracked_then_untracked_group() {
        let file = |path: &str, kind: ide_vcs::ChangeKind| ide_vcs::ChangedFile {
            path: path.to_string(),
            kind,
            old_path: None,
            link: None,
        };
        let tracked =
            vec![file("src/a.rs", ide_vcs::ChangeKind::Modified), file("old.txt", ide_vcs::ChangeKind::Deleted)];
        let untracked = vec![file("new.txt", ide_vcs::ChangeKind::Added)];
        let rows = stash_paths(&tracked, &untracked);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].path, "src/a.rs");
        assert!(!rows[0].untracked);
        assert_eq!(rows[2].path, "new.txt");
        assert!(rows[2].untracked);
    }

    /// The full stash cycle through the real host (vcs_stash_push →
    /// vcs_stashes → vcs_stash_apply), the ops the overlay's create and
    /// unstash dialogs drive. Git's reflog ordering makes the newest
    /// stash index 0; a pop removes the entry.
    #[test]
    fn stash_create_list_and_apply_through_the_host() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        // A local modification to stash, then a different one so the apply
        // lands clean.
        std::fs::write(root.join("committed.txt"), "one\nstashed\n").unwrap();

        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_stash_push(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                Some("my stash".into()),
                false,
                false,
                None,
            ))
            .unwrap();

        let stashes = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_stashes(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        assert_eq!(stashes.len(), 1);
        assert_eq!(stashes[0].message, "On main: my stash");
        assert_eq!(stash_ref(&stashes[0]), "stash@{0}");
        // The stashed change left the working tree.
        assert_eq!(std::fs::read_to_string(root.join("committed.txt")).unwrap(), "one\n");

        // Apply on the clean base: the change is back, the entry stays.
        let result = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_stash_apply(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                stashes[0].clone(),
                false,
                false,
                None,
            ))
            .unwrap();
        assert!(matches!(result.outcome, ide_vcs::StashApplyOutcome::Done));
        let after = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_stashes(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        assert_eq!(after.len(), 1, "an apply keeps the entry");
        drop(base);
    }

    /// A pop removes the entry after a clean apply; a conflicting apply
    /// reports Conflicts and keeps it (write.rs unstash_selected, the
    /// mapping the overlay's Conflicted question carries).
    #[test]
    fn pop_removes_the_entry_and_conflicts_keep_it() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        let push = |message: &str| {
            std::fs::write(root.join("committed.txt"), format!("one\n{message}\n")).unwrap();
            host.runtime()
                .block_on(ide_host::ops::vcs::vcs_stash_push(
                    host.host(),
                    ide_gpui::platform::window::WindowRegistry::MAIN,
                    None,
                    Some(message.into()),
                    false,
                    false,
                    None,
                ))
                .unwrap();
        };
        push("first");
        push("second");
        let stashes = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_stashes(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        assert_eq!(stashes.len(), 2);
        assert_eq!(stashes[0].message, "On main: second", "reflog newest first");

        // A clean pop: the working tree matches the stashed content's base,
        // so the pop lands and the entry is gone.
        let result = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_stash_apply(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                stashes[0].clone(),
                true,
                false,
                None,
            ))
            .unwrap();
        assert!(matches!(result.outcome, ide_vcs::StashApplyOutcome::Done));
        let after = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_stashes(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        assert_eq!(after.len(), 1, "a clean pop drops the entry");

        // A conflicting pop: a local modification in the way makes the
        // apply fail with conflicts and the entry stays (write.rs
        // unstash_selected's Conflicts arm).
        std::fs::write(root.join("committed.txt"), "one\nlocal conflict\n").unwrap();
        let result = host.runtime().block_on(ide_host::ops::vcs::vcs_stash_apply(
            host.host(),
            ide_gpui::platform::window::WindowRegistry::MAIN,
            None,
            after[0].clone(),
            true,
            false,
            None,
        ));
        match result {
            Ok(result) => assert!(
                matches!(result.outcome, ide_vcs::StashApplyOutcome::Conflicts { .. }),
                "expected conflicts, got {:?}",
                result.outcome
            ),
            // A hard abort (git refuses the merge) still means the entry
            // stays; the overlay's Failed event covers it the same way.
            Err(e) => assert!(e.message.contains("would be overwritten"), "unexpected error: {e:?}"),
        }
        let conflicted = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_stashes(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        assert_eq!(conflicted.len(), 1, "the entry survives a failed apply");
        drop(base);
    }

    /// Drop and clear through the host: the two danger confirms' ops.
    #[test]
    fn drop_and_clear_stashes_through_the_host() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        let push = |message: &str| {
            std::fs::write(root.join("committed.txt"), format!("one\n{message}\n")).unwrap();
            host.runtime()
                .block_on(ide_host::ops::vcs::vcs_stash_push(
                    host.host(),
                    ide_gpui::platform::window::WindowRegistry::MAIN,
                    None,
                    Some(message.into()),
                    false,
                    false,
                    None,
                ))
                .unwrap();
        };
        push("first");
        push("second");
        let stashes = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_stashes(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        assert_eq!(stashes.len(), 2);

        let index = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_stash_drop(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                stashes[0].clone(),
            ))
            .unwrap();
        assert_eq!(index, stashes[0].index, "the drop reports the entry it removed");
        let after = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_stashes(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        assert_eq!(after.len(), 1);

        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_stash_clear(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        let empty = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_stashes(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        assert!(empty.is_empty());
        drop(base);
    }
}
