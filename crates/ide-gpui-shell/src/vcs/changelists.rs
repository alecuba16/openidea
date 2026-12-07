//! Changelists (b.md #29): the IDE-side change lists over
//! `vcs_changelists_load` / `vcs_changelists_save` (changelists.json) —
//! new/edit/delete/set-active/move with the pure state rules ported from
//! changelists.ts (listOf, validateListName, addList, removeList,
//! moveFiles, syncAssignments) and the New/Edit/Move dialogs'
//! honest-minimum forms. The backend changelist ops
//! (`vcs_backend_changelist_*`) belong to the working-copy backends and
//! are out of this surface's scope.

use crate::theme::IslandsTheme;
use gpui_kit::component::Sizable;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

use super::ROW_HEIGHT;

/// The default list's id (changelists.ts DEFAULT_LIST_ID).
pub const DEFAULT_LIST_ID: &str = ide_vcs::changelists::DEFAULT_ID;
/// The default list's name (DEFAULT_LIST_NAME).
pub const DEFAULT_LIST_NAME: &str = ide_vcs::changelists::DEFAULT_NAME;

/// The initial state (initialChangelists, changelists.ts:19), the
/// backend's own initial().
pub fn initial_state() -> ide_vcs::ChangelistState {
    ide_vcs::ChangelistState::initial()
}

/// The list a (project-relative) file belongs to (listOf, changelists.ts:24).
pub fn list_of(state: &ide_vcs::ChangelistState, rel: &str) -> String {
    match state.files.get(rel) {
        Some(id) if state.lists.iter().any(|l| l.id == *id) => id.clone(),
        _ => state.active.clone(),
    }
}

/// The active list (activeList), the first list as the honest fallback.
pub fn active_list(state: &ide_vcs::ChangelistState) -> ide_vcs::Changelist {
    state.lists.iter().find(|l| l.id == state.active).or_else(|| state.lists.first()).cloned().unwrap_or_else(|| {
        ide_vcs::Changelist {
            id: DEFAULT_LIST_ID.to_string(),
            name: DEFAULT_LIST_NAME.to_string(),
            comment: String::new(),
            applied_commit: None,
        }
    })
}

/// The name validation error's key (validateListName): None when the name
/// is free, one of the two keys otherwise.
pub fn validate_list_name(
    state: &ide_vcs::ChangelistState,
    name: &str,
    except_id: Option<&str>,
) -> Option<&'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Some("Name must not be empty");
    }
    if state.lists.iter().any(|l| l.id != except_id.unwrap_or("") && l.name.to_lowercase() == name.to_lowercase()) {
        return Some("A changelist named '{name}' already exists");
    }
    None
}

/// Adds a list (addList): a fresh id, the trimmed name, optional
/// make-active. The id is `cl-<ms36>-<counter>` like the TS's newId.
pub fn add_list(
    state: &ide_vcs::ChangelistState,
    name: &str,
    comment: &str,
    make_active: bool,
) -> (ide_vcs::ChangelistState, String) {
    let mut id;
    let mut counter = 0u64;
    loop {
        id = format!("cl-{:x}-{}", ms_now(), counter);
        if !state.lists.iter().any(|l| l.id == id) {
            break;
        }
        counter += 1;
        if counter > 16 {
            break;
        }
    }
    let list = ide_vcs::Changelist {
        id: id.clone(),
        name: name.trim().to_string(),
        comment: comment.to_string(),
        applied_commit: None,
    };
    let mut next = state.clone();
    next.lists.push(list);
    if make_active {
        next.active = id.clone();
    }
    (next, id)
}

/// Edits a list (editList).
pub fn edit_list(state: &ide_vcs::ChangelistState, id: &str, name: &str, comment: &str) -> ide_vcs::ChangelistState {
    let mut next = state.clone();
    next.lists = next
        .lists
        .iter()
        .map(|l| {
            if l.id == id {
                ide_vcs::Changelist { name: name.trim().to_string(), comment: comment.to_string(), ..l.clone() }
            } else {
                l.clone()
            }
        })
        .collect();
    next
}

/// Sets the active list (setActiveList): unchanged when the id is unknown.
pub fn set_active_list(state: &ide_vcs::ChangelistState, id: &str) -> ide_vcs::ChangelistState {
    if state.lists.iter().any(|l| l.id == id) {
        let mut next = state.clone();
        next.active = id.to_string();
        next
    } else {
        state.clone()
    }
}

/// Deletes a list, never the active one (removeList): its files move to
/// the active list.
pub fn remove_list(state: &ide_vcs::ChangelistState, id: &str) -> ide_vcs::ChangelistState {
    if id == state.active || !state.lists.iter().any(|l| l.id == id) {
        return state.clone();
    }
    let mut next = state.clone();
    next.lists.retain(|l| l.id != id);
    let active = next.active.clone();
    next.files = next
        .files
        .iter()
        .map(|(rel, list)| (rel.clone(), if list == id { active.clone() } else { list.clone() }))
        .collect();
    next
}

/// Moves files to a list (moveFiles): unchanged when the id is unknown.
pub fn move_files(state: &ide_vcs::ChangelistState, rels: &[String], id: &str) -> ide_vcs::ChangelistState {
    if !state.lists.iter().any(|l| l.id == id) {
        return state.clone();
    }
    let mut next = state.clone();
    for rel in rels {
        next.files.insert(rel.clone(), id.to_string());
    }
    next
}

/// Pins files that just became changed to the active list and forgets
/// files that are no longer changed (syncAssignments, changelists.ts:39).
/// Returns None when nothing changed.
pub fn sync_assignments(
    state: &ide_vcs::ChangelistState,
    changed: &[String],
    keep_gone: bool,
) -> Option<ide_vcs::ChangelistState> {
    let live: std::collections::HashSet<&String> = changed.iter().collect();
    let mut files = std::collections::BTreeMap::new();
    let mut dirty = false;
    for (rel, id) in &state.files {
        if (keep_gone || live.contains(rel)) && state.lists.iter().any(|l| &l.id == id) {
            files.insert(rel.clone(), id.clone());
        } else {
            dirty = true;
        }
    }
    for rel in changed {
        if !files.contains_key(rel) {
            files.insert(rel.clone(), state.active.clone());
            dirty = true;
        }
    }
    dirty.then(|| {
        let mut next = state.clone();
        next.files = files;
        next
    })
}

/// The delete confirm's parts when the list holds changes (deleteChangelist,
/// changelistsUi.tsx:259-269): one key per plural variant.
pub fn delete_question_parts(list: &str, count: usize, active: &str) -> (&'static str, Vec<(&'static str, String)>) {
    if count == 1 {
        (
            "Changelist '{name}' contains {count} change. It will be moved to '{target}'. Delete the changelist?",
            vec![("name", list.to_string()), ("count", count.to_string()), ("target", active.to_string())],
        )
    } else {
        (
            "Changelist '{name}' contains {count} changes. They will be moved to '{target}'. Delete the changelist?",
            vec![("name", list.to_string()), ("count", count.to_string()), ("target", active.to_string())],
        )
    }
}

/// What the surface tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangelistEvent {
    /// The state changed and was saved (the Changes panel refreshes).
    Changed,
    /// A plain info notification.
    Note {
        title: String,
        body: Option<String>,
    },
    /// An operation failed on the host.
    Failed {
        message: String,
    },
    /// Commit Changelist (commitChangelist, changelistsUi.tsx:294-301):
    /// the shell sets the commit panel's checks to the list's changed
    /// paths and opens the commit window.
    RequestCommit {
        list_id: String,
    },
    Closed,
}

impl EventEmitter<ChangelistEvent> for ChangelistOverlay {}

/// What the overlay shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangelistView {
    List,
    /// New Changelist (ChangelistForm).
    New,
    /// Edit Changelist.
    Edit,
    /// Move to Another Changelist (the TargetListDialog's honest form).
    Move,
}

/// The typed confirm for a delete with changes (deleteChangelist).
#[derive(Clone, Debug)]
pub struct ChangelistQuestion {
    pub question: String,
    pub id: String,
}

/// The changelists surface: the lists with their file counts, the
/// New/Edit/Move forms, and the delete confirm. Mounted like the Shelf.
pub struct ChangelistOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    state: ide_vcs::ChangelistState,
    view: ChangelistView,
    question: Option<ChangelistQuestion>,
    selected: usize,
    /// The form's name field (ChangelistForm's FormValue).
    name_input: gpui_kit::gpui::Entity<InputState>,
    comment: String,
    make_active: bool,
    /// The files the Move dialog carries (rel paths).
    move_rels: Vec<String>,
    /// The list currently being edited (None for New).
    editing: Option<String>,
    _load: Option<gpui_kit::Task<()>>,
    _op: Option<gpui_kit::Task<()>>,
    focus_handle: FocusHandle,
}

impl ChangelistOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let name_input = cx.new(|cx| InputState::new(window, cx));
        let focus_handle = cx.focus_handle();
        let mut this = Self {
            theme,
            host,
            state: initial_state(),
            view: ChangelistView::List,
            question: None,
            selected: 0,
            name_input,
            comment: String::new(),
            make_active: false,
            move_rels: Vec::new(),
            editing: None,
            _load: None,
            _op: None,
            focus_handle,
        };
        this.refresh(cx);
        this
    }

    /// Loads the persisted state (`vcs_changelists_load`).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let state = ide_host::ops::vcs::vcs_changelists_load(&host, WindowRegistry::MAIN).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                if let Ok(state) = state {
                    this.state = state;
                }
                cx.notify();
            });
        }));
    }

    /// Saves the state (`vcs_changelists_save`), then emits Changed. The
    /// op is synchronous on purpose in the host (saves land in order on
    /// the calling thread), so the call runs inside the task, off the
    /// UI's key path.
    fn save(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let state = self.state.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let saved = ide_host::ops::vcs::vcs_changelists_save(&host, WindowRegistry::MAIN, state);
            let _ = this.update(cx, |this: &mut Self, cx| match saved {
                Ok(()) => cx.emit(ChangelistEvent::Changed),
                Err(e) => {
                    this.refresh(cx);
                    cx.emit(ChangelistEvent::Failed { message: e.to_string() });
                }
            });
        }));
        cx.notify();
    }

    /// Opens the New form (newChangelist). `move_rels` carries files the
    /// caller wants in the new list once created (moveToNewChangelist).
    pub fn open_new(&mut self, move_rels: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.view = ChangelistView::New;
        self.editing = None;
        self.comment = String::new();
        self.make_active = false;
        self.move_rels = move_rels;
        self.name_input.update(cx, |state, cx| state.set_value(String::new(), window, cx));
        cx.notify();
    }

    /// Opens the Edit form on the selected list (editChangelist).
    pub fn open_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.state.lists.get(self.selected).cloned() else { return };
        if self.state.lists.len() < 2 {
            return;
        }
        self.view = ChangelistView::Edit;
        self.editing = Some(list.id.clone());
        self.comment = list.comment.clone();
        self.make_active = self.state.active == list.id;
        self.move_rels.clear();
        self.name_input.update(cx, |state, cx| state.set_value(list.name, window, cx));
        cx.notify();
    }

    /// Opens the Move form for the given changes' rels
    /// (showMoveToChangelist).
    pub fn open_move(&mut self, rels: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if rels.is_empty() {
            let tx = i18n::text_catalogs(cx);
            cx.emit(ChangelistEvent::Note { title: tx.tx("Select changes to move", &[]), body: None });
            return;
        }
        self.view = ChangelistView::Move;
        self.move_rels = rels;
        // The form starts on the active list's name (TargetListDialog's
        // initial value).
        let name = active_list(&self.state).name;
        self.name_input.update(cx, |state, cx| state.set_value(name, window, cx));
        cx.notify();
    }

    /// The form's validation error (validateListName through the catalog).
    fn form_error(&self, cx: &gpui_kit::App) -> Option<String> {
        let name = self.name_input.read(cx).value().to_string();
        let editing = self.editing.as_deref();
        let key = match self.view {
            ChangelistView::Move => {
                // The Move form accepts an existing list's name or a new one
                // (TargetListDialog: target found by name, else created).
                let target = self.state.lists.iter().find(|l| l.name.to_lowercase() == name.trim().to_lowercase());
                if target.is_some() {
                    return None;
                }
                validate_list_name(&self.state, &name, None)
            }
            _ => validate_list_name(&self.state, &name, editing),
        }?;
        let params: Vec<(&str, String)> =
            if key.contains("{name}") { vec![("name", name.trim().to_string())] } else { Vec::new() };
        let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
        Some(i18n::text_catalogs(cx).tx(key, &borrowed))
    }

    /// The New/Edit form's submit (create/save of NewChangelistDialog /
    /// EditChangelistDialog).
    fn submit_form(&mut self, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().to_string();
        if self.form_error(cx).is_some() {
            return;
        }
        let next = match (&self.view, self.editing.clone()) {
            (ChangelistView::New, None) => {
                let (next, id) = add_list(&self.state, &name, &self.comment, self.make_active);
                let rels = std::mem::take(&mut self.move_rels);
                if rels.is_empty() { next } else { move_files(&next, &rels, &id) }
            }
            (ChangelistView::Edit, Some(id)) => {
                let edited = edit_list(&self.state, &id, &name, &self.comment);
                if self.make_active { set_active_list(&edited, &id) } else { edited }
            }
            _ => return,
        };
        self.state = next;
        self.view = ChangelistView::List;
        self.save(cx);
    }

    /// The Move form's submit (TargetListDialog's choose): an existing
    /// list by name, else a new one carrying the moved files.
    fn submit_move(&mut self, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().to_string();
        let rels = std::mem::take(&mut self.move_rels);
        if rels.is_empty() {
            return;
        }
        let target =
            self.state.lists.iter().find(|l| l.name.to_lowercase() == name.trim().to_lowercase()).map(|l| l.id.clone());
        self.view = ChangelistView::List;
        match target {
            Some(id) => {
                self.state = move_files(&self.state, &rels, &id);
                self.save(cx);
            }
            None => {
                if self.form_error(cx).is_some() {
                    self.move_rels = rels;
                    self.view = ChangelistView::Move;
                    return;
                }
                let (next, id) = add_list(&self.state, &name, &self.comment, false);
                self.state = move_files(&next, &rels, &id);
                self.save(cx);
            }
        }
    }

    /// Set Active (setActiveChangelist).
    pub fn set_active(&mut self, id: &str, cx: &mut Context<Self>) {
        self.state = set_active_list(&self.state, id);
        self.save(cx);
    }

    /// Commit Changelist (commitChangelist, changelistsUi.tsx:294-301): the
    /// selected list's id goes to the shell, which sets the commit checks to
    /// the list's changed paths and opens the commit window.
    pub fn request_commit(&mut self, cx: &mut Context<Self>) {
        let Some(list) = self.state.lists.get(self.selected).cloned() else { return };
        cx.emit(ChangelistEvent::RequestCommit { list_id: list.id });
    }

    /// Delete with the guard + confirm (deleteChangelist): the active list
    /// refuses, a list with changes confirms, an empty one deletes at once.
    pub fn ask_delete(&mut self, cx: &mut Context<Self>) {
        let Some(list) = self.state.lists.get(self.selected).cloned() else { return };
        if list.id == self.state.active {
            let tx = i18n::text_catalogs(cx);
            cx.emit(ChangelistEvent::Note {
                title: tx.tx("The active changelist cannot be deleted", &[]),
                body: Some(tx.tx("Make another changelist active first.", &[])),
            });
            return;
        }
        let count = self.state.files.values().filter(|l| *l == &list.id).count();
        if count > 0 {
            let (key, params) = delete_question_parts(&list.name, count, &active_list(&self.state).name);
            let borrowed: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
            self.question =
                Some(ChangelistQuestion { question: i18n::text_catalogs(cx).tx(key, &borrowed), id: list.id.clone() });
            cx.notify();
            return;
        }
        self.state = remove_list(&self.state, &list.id);
        if self.selected >= self.state.lists.len() {
            self.selected = self.state.lists.len().saturating_sub(1);
        }
        self.save(cx);
    }

    fn accept_question(&mut self, cx: &mut Context<Self>) {
        let Some(question) = self.question.take() else { return };
        self.state = remove_list(&self.state, &question.id);
        if self.selected >= self.state.lists.len() {
            self.selected = self.state.lists.len().saturating_sub(1);
        }
        self.save(cx);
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
            } else if self.view != ChangelistView::List {
                self.view = ChangelistView::List;
                cx.notify();
            } else {
                cx.emit(ChangelistEvent::Closed);
            }
            return;
        }
        let len = if self.question.is_some() {
            2
        } else if self.view == ChangelistView::List {
            self.state.lists.len()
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
                        ChangelistView::List => {
                            if let Some(list) = self.state.lists.get(self.selected).cloned() {
                                self.set_active(&list.id, cx);
                            }
                        }
                        ChangelistView::Move => self.submit_move(cx),
                        _ => self.submit_form(cx),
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
        let _ = window;
    }

    // ---- uitest seams ----

    pub fn list_count(&self) -> usize {
        self.state.lists.len()
    }

    pub fn active_id(&self) -> &str {
        &self.state.active
    }

    /// The selected list's id (the palette ids act on it; no selection is
    /// impossible — the list always has a cursor).
    pub fn selected_id(&self) -> &str {
        self.state.lists.get(self.selected).map(|l| l.id.as_str()).unwrap_or("")
    }

    pub fn view_kind(&self) -> u8 {
        match self.view {
            ChangelistView::List => 1,
            ChangelistView::New => 2,
            ChangelistView::Edit => 3,
            ChangelistView::Move => 4,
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
        if index < self.state.lists.len() {
            self.selected = index;
            cx.notify();
        }
    }

    pub fn uitest_open_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_new(Vec::new(), window, cx);
    }

    pub fn uitest_open_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_edit(window, cx);
    }

    pub fn uitest_open_move(&mut self, rels: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_move(rels, window, cx);
    }

    pub fn uitest_set_name(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.name_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        cx.notify();
    }

    pub fn uitest_set_active_flag(&mut self, on: bool, cx: &mut Context<Self>) {
        self.make_active = on;
        cx.notify();
    }

    pub fn uitest_submit(&mut self, cx: &mut Context<Self>) {
        match self.view {
            ChangelistView::Move => self.submit_move(cx),
            ChangelistView::List => {}
            _ => self.submit_form(cx),
        }
    }

    pub fn uitest_set_active(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(list) = self.state.lists.get(index).cloned() {
            self.set_active(&list.id, cx);
        }
    }

    pub fn uitest_ask_delete(&mut self, cx: &mut Context<Self>) {
        self.ask_delete(cx);
    }

    fn form_fields(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let name = self.name_input.clone();
        let active = self.make_active;
        let error = self.form_error(cx);
        let title = match self.view {
            ChangelistView::New => tx.tx("New Changelist", &[]),
            ChangelistView::Edit => tx.tx("Edit Changelist", &[]),
            _ => tx.tx("Move Changes to Another Changelist", &[]),
        };
        div()
            .id("changelist-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                Label::new(title)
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
            .child(Input::new(&name).h(px(28.)).w_full().aria_label(tx.tx("Name", &[])))
            .when_some(error, |form, error| {
                form.child(
                    Label::new(error)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.danger()),
                )
            })
            .when(self.view != ChangelistView::Move, |form| {
                form.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing.one_half))
                        .child(
                            Checkbox::new(SharedString::from("changelist-form-active"))
                                .checked(active)
                                .accessibility_label(tx.tx("Set active", &[]))
                                .with_size(gpui_kit::component::Size::Small)
                                .on_click(cx.listener(|this, on: &bool, _, cx| {
                                    this.make_active = *on;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Label::new(tx.tx("Set active", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .gap(px(spacing.one))
                    .pt(px(spacing.half))
                    .child(
                        div()
                            .id("changelist-form-submit")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("OK", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.uitest_submit(cx)))
                            .child(
                                Label::new(tx.tx("OK", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("changelist-form-cancel")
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
                                this.view = ChangelistView::List;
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

    fn question_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let question = self.question.as_ref().map(|q| q.question.clone()).unwrap_or_default();
        div()
            .id("changelist-question")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.two))
            .child(
                Label::new(tx.tx("Delete Changelist", &[]))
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
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .pt(px(spacing.one))
                    .child(
                        div()
                            .id("changelist-question-primary")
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
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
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
                            .id("changelist-question-cancel")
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
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_question(cx)))
                            .child(
                                Label::new(tx.tx("Cancel", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    ),
            )
    }

    fn list_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let active = self.state.active.clone();
        let rows: Vec<_> = self
            .state
            .lists
            .iter()
            .enumerate()
            .map(|(index, list)| {
                let count = self.state.files.values().filter(|l| *l == &list.id).count();
                let is_active = list.id == active;
                let selected = index == self.selected;
                div()
                    .id(SharedString::from(format!("changelist-row-{index}")))
                    .role(Role::ListItem)
                    .aria_label(list.name.clone())
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(selected, |s| s.bg(theme.palette.bg_tab_selected))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.selected = index;
                        cx.notify();
                    }))
                    .child(
                        Label::new(if is_active {
                            tx.tx("{name} (active)", &[("name", list.name.as_str())])
                        } else {
                            list.name.clone()
                        })
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if selected {
                            theme.ink()
                        } else {
                            theme.ink_secondary()
                        }),
                    )
                    .child(
                        div().flex_1().min_w_0().flex().justify_end().child(
                            Label::new(count.to_string())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        ),
                    )
            })
            .collect::<Vec<_>>();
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
            .id("changelist-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(spacing.one_half))
            .gap(px(spacing.one))
            .child(
                div()
                    .id("changelist-toolbar")
                    .role(Role::Toolbar)
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(toolbar_button("changelist-toolbar-new", tx.tx("New Changelist…", &[]), false).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_new(Vec::new(), window, cx);
                        }),
                    ))
                    .child(
                        toolbar_button(
                            "changelist-toolbar-edit",
                            tx.tx("Edit Changelist…", &[]),
                            self.state.lists.len() < 2,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_edit(window, cx))),
                    )
                    .child(
                        toolbar_button("changelist-toolbar-setactive", tx.tx("Set Active Changelist", &[]), false)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if let Some(list) = this.state.lists.get(this.selected).cloned() {
                                    this.set_active(&list.id, cx);
                                }
                            })),
                    )
                    .child(
                        toolbar_button("changelist-toolbar-delete", tx.tx("Delete Changelist", &[]), false)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask_delete(cx))),
                    ),
            )
            .child(div().id("changelist-rows").flex().flex_col().gap(px(spacing.half)).children(rows))
    }
}

impl Render for ChangelistOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let vw = window.bounds().size.width.as_f32();
        let width = 420.0;
        let left = ((vw - width) / 2.0).max(0.0);
        let height = if self.question.is_some() {
            170.0
        } else {
            match self.view {
                ChangelistView::List => (self.state.lists.len() as f32 * ROW_HEIGHT + 120.0).min(360.0),
                _ => 240.0,
            }
        };
        let body = if self.question.is_some() {
            self.question_view(cx).into_any_element()
        } else {
            match self.view {
                ChangelistView::List => self.list_view(cx).into_any_element(),
                _ => self.form_fields(cx).into_any_element(),
            }
        };
        let tx = i18n::text_catalogs(cx);
        let title = match self.view {
            ChangelistView::List => tx.tx("Changelists", &[]),
            ChangelistView::New => tx.tx("New Changelist…", &[]),
            ChangelistView::Edit => tx.tx("Edit Changelist…", &[]),
            ChangelistView::Move => tx.tx("Move Changes to Another Changelist…", &[]),
        };
        div()
            .id("changelist-overlay")
            .aria_label(tx.tx("Changelists", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ChangelistEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("changelist-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("changelist-panel")
                        .w(px(width))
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
                                .id("changelist-header")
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
                        .child(div().id("changelist-body").flex_1().min_h_0().flex().flex_col().child(body)),
                ),
            )
    }
}

/// The new-id clock (newId's Date.now()).
fn ms_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_with_extra() -> ide_vcs::ChangelistState {
        let base = initial_state();
        let (state, id) = add_list(&base, "Second", "", false);
        move_files(&state, &["a.txt".to_string()], &id)
    }

    #[test]
    fn initial_state_is_the_default_list() {
        let state = initial_state();
        assert_eq!(state.lists.len(), 1);
        assert_eq!(state.lists[0].id, DEFAULT_LIST_ID);
        assert_eq!(state.lists[0].name, DEFAULT_LIST_NAME);
        assert_eq!(state.active, DEFAULT_LIST_ID);
        assert!(state.files.is_empty());
    }

    #[test]
    fn list_of_falls_back_to_the_active_list() {
        let state = state_with_extra();
        let second = state.lists.iter().find(|l| l.name == "Second").unwrap().id.clone();
        assert_eq!(list_of(&state, "a.txt"), second);
        assert_eq!(list_of(&state, "unassigned.txt"), DEFAULT_LIST_ID);
        // An assignment whose list vanished falls back to the active one.
        let mut orphan = state.clone();
        orphan.files.insert("gone.txt".to_string(), "cl-nope".to_string());
        assert_eq!(list_of(&orphan, "gone.txt"), DEFAULT_LIST_ID);
    }

    #[test]
    fn validate_list_name_rejects_empty_and_duplicates_case_insensitively() {
        let state = state_with_extra();
        assert_eq!(validate_list_name(&state, "", None), Some("Name must not be empty"));
        assert_eq!(validate_list_name(&state, "changes", None), Some("A changelist named '{name}' already exists"));
        assert_eq!(validate_list_name(&state, "SECOND", None), Some("A changelist named '{name}' already exists"));
        assert_eq!(
            validate_list_name(&state, "SECOND", Some("cl-x")),
            Some("A changelist named '{name}' already exists")
        );
        let second_id = state.lists.iter().find(|l| l.name == "Second").unwrap().id.clone();
        assert_eq!(validate_list_name(&state, "SECOND", Some(&second_id)), None);
        assert_eq!(validate_list_name(&state, "third", None), None);
    }

    #[test]
    fn add_list_trims_and_can_become_active() {
        let (state, id) = add_list(&initial_state(), "  Fresh  ", "note", true);
        assert_eq!(state.lists.len(), 2);
        assert_eq!(state.lists[1].name, "Fresh");
        assert_eq!(state.lists[1].comment, "note");
        assert_eq!(state.active, id);
    }

    #[test]
    fn remove_list_moves_its_files_to_the_active_list_and_never_drops_the_active() {
        let state = state_with_extra();
        let second = state.lists.iter().find(|l| l.name == "Second").unwrap().id.clone();
        let next = remove_list(&state, &second);
        assert_eq!(next.lists.len(), 1);
        assert_eq!(next.files.get("a.txt").map(String::as_str), Some(DEFAULT_LIST_ID));
        // The active list is a no-op (deleteChangelist's guard).
        assert_eq!(remove_list(&state, DEFAULT_LIST_ID).lists.len(), 2);
    }

    #[test]
    fn move_files_requires_a_known_list() {
        let state = state_with_extra();
        let second = state.lists.iter().find(|l| l.name == "Second").unwrap().id.clone();
        let moved = move_files(&state, &["b.txt".to_string()], &second);
        assert_eq!(moved.files.get("b.txt").map(String::as_str), Some(second.as_str()));
        assert_eq!(move_files(&state, &["c.txt".to_string()], "cl-unknown"), state);
    }

    #[test]
    fn sync_assignments_pins_new_changes_and_forgets_gone_files() {
        let state = state_with_extra();
        let next = sync_assignments(&state, &["a.txt".to_string(), "new.txt".to_string()], false).unwrap();
        assert_eq!(next.files.get("new.txt").map(String::as_str), Some(DEFAULT_LIST_ID));
        // keepGone keeps an assignment whose file is no longer changed, but only
        // returns a state when something actually changed (TS returns null).
        assert!(sync_assignments(&state, &[], true).is_none());
        let mut orphan = state.clone();
        orphan.files.insert("gone.txt".to_string(), "cl-nope".to_string());
        let kept = sync_assignments(&orphan, &[], true).unwrap();
        assert!(kept.files.contains_key("a.txt"));
        assert!(!kept.files.contains_key("gone.txt"));
        assert!(sync_assignments(&initial_state(), &[], false).is_none());
    }

    #[test]
    fn delete_question_parts_match_the_reference_plurals() {
        let (key, params) = delete_question_parts("mine", 1, "Changes");
        assert_eq!(
            key,
            "Changelist '{name}' contains {count} change. It will be moved to '{target}'. Delete the changelist?"
        );
        assert!(params.contains(&("name", "mine".to_string())));
        let (key, _) = delete_question_parts("mine", 3, "Changes");
        assert_eq!(
            key,
            "Changelist '{name}' contains {count} changes. They will be moved to '{target}'. Delete the changelist?"
        );
    }

    /// The state round-trips through the host's load/save pair, the
    /// changelists.json persistence the TS's flushChangelists drives.
    #[test]
    fn changelists_round_trip_through_the_host() {
        let (base, root) = crate::vcs::tests::temp_repo();
        let host = crate::vcs::tests::open_host(&root);
        let state = state_with_extra();
        // The save op is synchronous on purpose (host comments: saves land
        // in order on the calling thread).
        ide_host::ops::vcs::vcs_changelists_save(host.host(), WindowRegistry::MAIN, state.clone()).unwrap();
        let loaded = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_changelists_load(host.host(), WindowRegistry::MAIN))
            .unwrap();
        assert_eq!(loaded, state);
        drop(base);
    }

    /// A saved state reloads after a fresh host opens the same project,
    /// the persisted changelists.json across sessions.
    #[test]
    fn changelists_persist_across_hosts() {
        let (base, root) = crate::vcs::tests::temp_repo();
        {
            let host = crate::vcs::tests::open_host(&root);
            let (state, _) = add_list(&initial_state(), "Feature", "", true);
            ide_host::ops::vcs::vcs_changelists_save(host.host(), WindowRegistry::MAIN, state).unwrap();
        }
        let host = crate::vcs::tests::open_host(&root);
        let loaded = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_changelists_load(host.host(), WindowRegistry::MAIN))
            .unwrap();
        assert_eq!(loaded.lists.len(), 2);
        assert_eq!(loaded.lists[1].name, "Feature");
        assert_eq!(loaded.active, loaded.lists[1].id);
        drop(base);
    }
}
