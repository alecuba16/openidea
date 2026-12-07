//! Git Worktrees (round-2): the Worktrees overlay — the worktree rows
//! over `vcs_worktrees` (WorktreesPanel.tsx's tree, the honest minimum:
//! one repository, flat rows), the New Worktree form (NewWorktreeDialog
//! over `vcs_add_worktree`), Remove with the danger confirm and the
//! Force retry (vcs_remove_worktree), and Move (vcs_move_worktree).
//! The include-file flow (worktreeInclude.ts) needs an editor banner
//! surface the shell does not mount yet, so `vcs_worktree.include` /
//! `.addOpenIdeaSettings` / `.returnToDialog` register as actions with
//! the host load (`vcs_worktree_include`) surfaced as the form's note;
//! the deviation is on the report.

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{App, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

/// The overlay's geometry, the Stashes popup's.
pub const PANEL_WIDTH: f32 = 460.0;
const MIN_LIST_ROWS: f32 = 4.0;
const PANEL_MAX_HEIGHT: f32 = 460.0;
const ROW_HEIGHT: f32 = 28.0;

/// What the overlay is showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorktreeView {
    /// The worktree rows.
    List,
    /// The New Worktree form (NewWorktreeDialog).
    Create,
}

/// The typed danger confirm (confirmDialog of remove): the Remove row
/// plus Cancel. `force` arms the Force Remove retry after a failed
/// remove.
#[derive(Clone, Debug)]
pub enum WorktreeQuestion {
    /// "Remove Worktree" / "Remove Worktrees" with the path list.
    Remove { paths: Vec<String> },
    /// The retry after a failed remove: "Remove it anyway, discarding
    /// its changes?" (Force Remove).
    ForceRemove { path: String },
}

/// What the overlay tells the shell.
#[derive(Clone, Debug)]
pub enum WorktreeEvent {
    /// A worktree was added/removed/moved: the VCS surfaces refresh.
    Changed,
    /// A plain info/warning notification (title, optional body).
    Note {
        title: String,
        body: Option<String>,
    },
    /// An op failed on the host.
    Failed {
        message: String,
    },
    Closed,
}

impl EventEmitter<WorktreeEvent> for WorktreesOverlay {}

pub struct WorktreesOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    /// The rows over `vcs_worktrees` (the main repository's list).
    rows: Vec<ide_vcs::Worktree>,
    selected: usize,
    view: WorktreeView,
    question: Option<WorktreeQuestion>,
    /// The New Worktree form's fields: name, location, branch (the
    /// create-branch option; empty = check out the source as-is),
    /// commitish (the source ref; empty = HEAD).
    name_input: gpui_kit::gpui::Entity<InputState>,
    location_input: gpui_kit::gpui::Entity<InputState>,
    branch_input: gpui_kit::gpui::Entity<InputState>,
    source_input: gpui_kit::gpui::Entity<InputState>,
    /// The include-file answer's note (vcs_worktree_include).
    include_note: Option<String>,
    /// The host task while any worktree op runs.
    _op: Option<Task<()>>,
    /// The list load task.
    _load: Option<Task<()>>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
}

impl WorktreesOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let name_input = cx.new(|cx| InputState::new(window, cx));
        let location_input = cx.new(|cx| InputState::new(window, cx));
        let branch_input = cx.new(|cx| InputState::new(window, cx));
        let source_input = cx.new(|cx| InputState::new(window, cx).placeholder(SharedString::from("HEAD")));
        let focus_handle = cx.focus_handle();
        let mut this = Self {
            theme,
            host,
            rows: Vec::new(),
            selected: 0,
            view: WorktreeView::List,
            question: None,
            name_input,
            location_input,
            branch_input,
            source_input,
            include_note: None,
            _op: None,
            _load: None,
            focus_handle,
            scroll_handle: ScrollHandle::new(),
        };
        this.refresh(cx);
        this
    }

    /// Reloads the rows (`vcs_worktrees`, WorktreesPanel's reload).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let worktrees = ide_host::ops::vcs::vcs_worktrees(&host, WindowRegistry::MAIN, None).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.rows = worktrees.unwrap_or_default();
                if this.selected >= this.rows.len() {
                    this.selected = this.rows.len().saturating_sub(1);
                }
                cx.notify();
            });
        }));
    }

    /// The New Worktree form (NewWorktreeDialog): the name and location
    /// default from the main worktree's path (newWorktreeLocation +
    /// worktreePath), the include note loads alongside.
    pub fn open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = WorktreeView::Create;
        let main = self.rows.iter().find(|w| w.main).map(|w| w.path.to_string_lossy().into_owned());
        let location = main.as_deref().map(worktree_location).unwrap_or_default();
        for (input, value) in
            [(&self.name_input, ""), (&self.location_input, location.as_str()), (&self.branch_input, "")].into_iter()
        {
            input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
        }
        self.name_input.update(cx, |state, cx| state.focus(window, cx));
        // The include note (vcs_worktree_include): the copy-config
        // checkbox's availability line in the form.
        let host = self.host.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let include = ide_host::ops::vcs::vcs_worktree_include(&host, WindowRegistry::MAIN, None).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.include_note = include.ok().map(|include| {
                    if include.exists { include.path.to_string_lossy().into_owned() } else { String::new() }
                });
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The form's submit (Create): `vcs_add_worktree` with the target
    /// path, the source ref, and the optional new branch name.
    pub fn submit_create(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().trim().to_string();
        let location = self.location_input.read(cx).value().trim().to_string();
        let branch = self.branch_input.read(cx).value().trim().to_string();
        let source = {
            let value = self.source_input.read(cx).value().trim().to_string();
            if value.is_empty() { "HEAD".to_string() } else { value }
        };
        if let Some(error) = validate_worktree_form(&name, &location) {
            let message = error.params_text(cx);
            cx.emit(WorktreeEvent::Failed { message });
            return;
        }
        let target = worktree_path(&location, &name);
        let new_branch = (!branch.is_empty()).then_some(branch);
        self.view = WorktreeView::List;
        let host = self.host.clone();
        let created_path = target.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let created = ide_host::ops::vcs::vcs_add_worktree(
                &host,
                WindowRegistry::MAIN,
                None,
                std::path::PathBuf::from(created_path.clone()),
                source,
                new_branch,
                None,
                None,
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| match created {
                Ok(result) => {
                    this.refresh(cx);
                    let title =
                        i18n::text_catalogs(cx).tx("Created worktree at {target}", &[("target", &created_path)]);
                    cx.emit(WorktreeEvent::Note { title, body: None });
                    cx.emit(WorktreeEvent::Changed);
                    if let Some(warning) = result.copy_warning {
                        let title = i18n::text_catalogs(cx).tx("Some worktree configuration could not be copied", &[]);
                        cx.emit(WorktreeEvent::Note { title, body: Some(warning) });
                    }
                }
                Err(e) => {
                    cx.emit(WorktreeEvent::Failed { message: e.message });
                }
            });
        }));
        cx.notify();
    }

    /// Remove's danger confirm (WorktreesPanel remove): the paths of the
    /// selected row.
    pub fn ask_remove(&mut self, cx: &mut Context<Self>) {
        let Some(worktree) = self.rows.get(self.selected) else { return };
        let path = worktree.path.to_string_lossy().into_owned();
        self.question = Some(WorktreeQuestion::Remove { paths: vec![path] });
        cx.notify();
    }

    /// The confirm's primary (Remove / Force Remove): `vcs_remove_worktree`;
    /// a failed remove re-asks as Force Remove (WorktreesPanel's retry).
    pub fn accept_question(&mut self, cx: &mut Context<Self>) {
        let question = self.question.take();
        match question {
            Some(WorktreeQuestion::Remove { paths }) => {
                self.remove_worktrees(paths, false, cx);
            }
            Some(WorktreeQuestion::ForceRemove { path }) => {
                self.remove_worktrees(vec![path], true, cx);
            }
            None => {}
        }
        cx.notify();
    }

    pub fn cancel_question(&mut self, cx: &mut Context<Self>) {
        self.question = None;
        cx.notify();
    }

    fn remove_worktrees(&mut self, paths: Vec<String>, force: bool, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            for path in &paths {
                let removed = ide_host::ops::vcs::vcs_remove_worktree(
                    &host,
                    WindowRegistry::MAIN,
                    None,
                    std::path::PathBuf::from(path),
                    force,
                )
                .await;
                if let Err(e) = removed {
                    let _ = this.update(cx, |this: &mut Self, cx| {
                        if force {
                            cx.emit(WorktreeEvent::Failed { message: e.message });
                        } else {
                            // The retry offer (WorktreesPanel's
                            // confirmDialog after a failed remove).
                            this.question = Some(WorktreeQuestion::ForceRemove { path: path.clone() });
                        }
                        cx.notify();
                    });
                    return;
                }
            }
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.refresh(cx);
                let title = i18n::text_catalogs(cx).tx("Remove Worktree", &[]);
                cx.emit(WorktreeEvent::Note { title, body: None });
                cx.emit(WorktreeEvent::Changed);
            });
        }));
        cx.notify();
    }

    /// Move Worktree (WorktreesPanel move): the OS folder picker for the
    /// target, then `vcs_move_worktree`.
    pub fn move_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(worktree) = self.rows.get(self.selected) else { return };
        if worktree.main {
            return;
        }
        let path = worktree.path.to_path_buf();
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        let host = self.host.clone();
        self._op = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(to) = paths.into_iter().next() else { return };
            let moved =
                ide_host::ops::vcs::vcs_move_worktree(&host, WindowRegistry::MAIN, None, path.clone(), to).await;
            let _ = this.update_in(cx, |_this: &mut Self, _window, cx| match moved {
                Ok(()) => {
                    cx.emit(WorktreeEvent::Changed);
                }
                Err(e) => {
                    cx.emit(WorktreeEvent::Failed { message: e.message });
                }
            });
        }));
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            if self.question.is_some() {
                self.cancel_question(cx);
            } else if self.view != WorktreeView::List {
                self.view = WorktreeView::List;
                cx.notify();
            } else {
                cx.emit(WorktreeEvent::Closed);
            }
            return;
        }
        let len = if self.question.is_some() {
            2
        } else if self.view == WorktreeView::List {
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
                        WorktreeView::List => {}
                        WorktreeView::Create => self.submit_create(window, cx),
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

    /// The visible rows (the uitest row assert).
    pub fn visible_rows(&self) -> &[ide_vcs::Worktree] {
        &self.rows
    }

    /// The open view: 1 list, 2 create.
    pub fn view_kind(&self) -> u8 {
        match self.view {
            WorktreeView::List => 1,
            WorktreeView::Create => 2,
        }
    }

    /// The pending confirm's kind: 0 none, 1 remove, 2 force remove.
    pub fn question_pending(&self) -> u8 {
        match &self.question {
            None => 0,
            Some(WorktreeQuestion::Remove { .. }) => 1,
            Some(WorktreeQuestion::ForceRemove { .. }) => 2,
        }
    }

    pub fn uitest_open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_create(window, cx);
    }

    pub fn uitest_set_name(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.name_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_set_location(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.location_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_set_branch(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.branch_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_set_source(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.source_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_submit_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit_create(window, cx);
    }

    pub fn uitest_select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.rows.len() {
            self.selected = index;
            cx.notify();
        }
    }

    pub fn uitest_ask_remove(&mut self, cx: &mut Context<Self>) {
        self.ask_remove(cx);
    }

    pub fn uitest_accept_question(&mut self, cx: &mut Context<Self>) {
        self.accept_question(cx);
    }

    fn list_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let has_rows = !self.rows.is_empty();
        let rows: Vec<_> = self.rows.iter().enumerate().map(|(i, _)| self.row(i, cx)).collect();
        let empty = if has_rows { String::new() } else { tx.tx("No worktrees", &[]) };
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
            .id("worktree-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(spacing.one_half))
            .gap(px(spacing.one))
            .child(
                div()
                    .id("worktree-toolbar")
                    .role(Role::Toolbar)
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(toolbar_button("worktree-toolbar-create", tx.tx("New Worktree…", &[]), false).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_create(window, cx);
                        }),
                    ))
                    .child(
                        toolbar_button("worktree-toolbar-remove", tx.tx("Remove Worktree", &[]), !has_rows).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.ask_remove(cx);
                            }),
                        ),
                    )
                    .child(toolbar_button("worktree-toolbar-move", tx.tx("Move Worktree…", &[]), !has_rows).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.move_selected(window, cx);
                        }),
                    )),
            )
            .child(
                div()
                    .id("worktree-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .when(!has_rows, |list| {
                        list.child(
                            div().id("worktree-rows-empty").px(px(spacing.two)).py(px(spacing.one)).child(
                                Label::new(empty)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            ),
                        )
                    })
                    .children(rows),
            )
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let active = index == self.selected;
        let worktree = &self.rows[index];
        let path = worktree.path.to_string_lossy().into_owned();
        let label = worktree.branch.clone().unwrap_or_else(|| worktree.head.clone().unwrap_or_else(|| path.clone()));
        div()
            .id(SharedString::from(format!("worktree-row-{index}")))
            .role(Role::ListItem)
            .aria_label(label.clone())
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .when(active, |s| s.bg(theme.palette.bg_tab_selected))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = index;
                cx.notify();
            }))
            .child(
                Label::new(label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() }),
            )
            .child(
                div().flex_1().min_w_0().overflow_hidden().flex().justify_end().gap(px(spacing.one)).child(
                    Label::new(path)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            )
            .into_any_element()
    }

    /// The New Worktree form (NewWorktreeDialog's fields, the honest
    /// minimum): name, location, branch, source.
    fn create_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let name = self.name_input.clone();
        let location = self.location_input.clone();
        let branch = self.branch_input.clone();
        let source = self.source_input.clone();
        div()
            .id("worktree-create-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                Label::new(tx.tx("Name:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&name).h(px(28.)).w_full().aria_label(tx.tx("Name:", &[])))
            .child(
                Label::new(tx.tx("Location:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&location).h(px(28.)).w_full().aria_label(tx.tx("Location:", &[])))
            .child(
                Label::new(tx.tx("Branch:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&branch).h(px(28.)).w_full().aria_label(tx.tx("Branch:", &[])))
            .child(
                Label::new(tx.tx("Commit:", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(Input::new(&source).h(px(28.)).w_full().aria_label(tx.tx("Commit:", &[])))
            .when_some(self.include_note.clone(), |form, note| {
                if note.is_empty() {
                    form
                } else {
                    form.child(
                        div().id("worktree-include-note").child(
                            Label::new(note)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        ),
                    )
                }
            })
            .child(
                div()
                    .id("worktree-create-footer")
                    .flex()
                    .flex_none()
                    .justify_end()
                    .gap(px(spacing.one))
                    .p(px(spacing.one_half))
                    .child(
                        div()
                            .id("worktree-create-submit")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Create", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.submit_create(window, cx);
                            }))
                            .child(
                                Label::new(tx.tx("Create", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .id("worktree-create-cancel")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Cancel", &[]))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.view = WorktreeView::List;
                                cx.notify();
                            }))
                            .child(
                                Label::new(tx.tx("Cancel", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
    }

    /// The confirm's two rows: the primary (danger ink) and Cancel.
    fn question_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let (question, ok) = match &self.question {
            Some(WorktreeQuestion::Remove { paths }) => {
                let joined = paths.join("\n");
                (
                    tx.tx("Remove the worktree at {path}? Its folder is deleted.", &[("path", &joined)]),
                    tx.tx("Remove", &[]),
                )
            }
            Some(WorktreeQuestion::ForceRemove { path }) => {
                let message = format!("{}\n\n{}", tx.tx("Remove it anyway, discarding its changes?", &[]), path);
                (message, tx.tx("Force Remove", &[]))
            }
            None => (String::new(), String::new()),
        };
        div()
            .id("worktree-question")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.one_half))
            .child(
                div().id("worktree-question-text").child(
                    Label::new(question)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                ),
            )
            .child(
                div()
                    .id("worktree-question-ok")
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(ok.clone())
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.one))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.accept_question(cx);
                    }))
                    .child(
                        Label::new(ok)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    ),
            )
            .child(
                div()
                    .id("worktree-question-cancel")
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(tx.tx("Cancel", &[]))
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.one))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.cancel_question(cx);
                    }))
                    .child(
                        Label::new(tx.tx("Cancel", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
    }
}

impl Render for WorktreesOverlay {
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
                WorktreeView::List => list_h,
                WorktreeView::Create => 340.0,
            }
        };
        let body = if question {
            self.question_view(cx).into_any_element()
        } else {
            match view {
                WorktreeView::List => self.list_view(cx).into_any_element(),
                WorktreeView::Create => self.create_view(cx).into_any_element(),
            }
        };
        let tx = i18n::text_catalogs(cx);
        let title = if question {
            String::new()
        } else {
            match view {
                WorktreeView::List => tx.tx("Worktrees", &[]),
                WorktreeView::Create => tx.tx("New Worktree", &[]),
            }
        };
        div()
            .id("worktrees-overlay")
            .aria_label(tx.tx("Worktrees", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(WorktreeEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("worktrees-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("worktrees-panel")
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
                                .id("worktrees-header")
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
                        .child(div().id("worktrees-body").flex_1().min_h_0().flex().flex_col().child(body)),
                ),
            )
    }
}

/// worktreeLocation (worktrees.ts:3): the parent directory of a repo
/// root, drive-root aware.
pub fn worktree_location(repo_root: &str) -> String {
    let trimmed = repo_root.trim_end_matches(['/', '\\']);
    let cut = trimmed.rfind('/').or_else(|| trimmed.rfind('\\'));
    match cut {
        None => repo_root.to_string(),
        Some(0) => "/".to_string(),
        Some(cut) => {
            let head = &trimmed[..cut];
            if head.len() == 2 && head.ends_with(':') { format!("{}\\", head) } else { head.to_string() }
        }
    }
}

/// worktreePath (worktrees.ts:37): join location + name with the
/// location's own separator.
pub fn worktree_path(location: &str, name: &str) -> String {
    let sep = if location.contains('\\') && !location.contains('/') { "\\" } else { "/" };
    if location.ends_with('/') || location.ends_with('\\') {
        format!("{location}{name}")
    } else {
        format!("{location}{sep}{name}")
    }
}

/// The form's validation (NewWorktreeDialog nameError/locationError).
pub fn validate_worktree_form(name: &str, location: &str) -> Option<WorktreeFormError> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\\') {
        return Some(WorktreeFormError::Name);
    }
    let absolute = location.starts_with('/') || (location.len() > 2 && location.as_bytes()[1] == b':');
    if !absolute {
        return Some(WorktreeFormError::Location);
    }
    None
}

/// The form's error kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeFormError {
    Name,
    Location,
}

impl WorktreeFormError {
    pub fn parts(self) -> (&'static str, Vec<(&'static str, String)>) {
        match self {
            WorktreeFormError::Name => ("Enter a valid worktree name", Vec::new()),
            WorktreeFormError::Location => ("Enter an absolute location", Vec::new()),
        }
    }

    pub fn params_text(&self, cx: &App) -> String {
        let (key, params) = self.parts();
        let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
        i18n::text_catalogs(cx).tx(key, &borrowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_location_returns_the_parent_directory() {
        assert_eq!(worktree_location("/a/b/repo"), "/a/b");
        assert_eq!(worktree_location("/repo"), "/");
        assert_eq!(worktree_location("C:\\repo"), "C:\\");
    }

    #[test]
    fn worktree_path_joins_with_the_locations_separator() {
        assert_eq!(worktree_path("/a/b", "name"), "/a/b/name");
        assert_eq!(worktree_path("/a/b/", "name"), "/a/b/name");
        assert_eq!(worktree_path("C:\\a\\b", "name"), "C:\\a\\b\\name");
    }

    #[test]
    fn validate_worktree_form_follows_the_ts_rules() {
        assert_eq!(validate_worktree_form("wt", "/tmp"), None);
        assert_eq!(validate_worktree_form("", "/tmp"), Some(WorktreeFormError::Name));
        assert_eq!(validate_worktree_form("..", "/tmp"), Some(WorktreeFormError::Name));
        assert_eq!(validate_worktree_form("a/b", "/tmp"), Some(WorktreeFormError::Name));
        assert_eq!(validate_worktree_form("wt", "rel/path"), Some(WorktreeFormError::Location));
        assert_eq!(validate_worktree_form("wt", "C:\\tmp"), None);
    }

    /// A real add/remove cycle on a temp repository: `vcs_add_worktree`
    /// creates the linked checkout, `vcs_remove_worktree` takes it away.
    #[test]
    fn worktree_add_and_remove_through_the_host() {
        let (_base, root) = crate::vcs::tests::temp_repo();
        let host = crate::vcs::tests::open_host(&root);
        let target = _base.path().join("wt-branch");
        let added = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_add_worktree(
                host.host(),
                "main",
                None,
                target.clone(),
                "HEAD".to_string(),
                Some("wt-branch".to_string()),
                None,
                None,
            ))
            .unwrap();
        assert!(added.copy_warning.is_none() && added.setup_warning.is_none());
        let worktrees = host.runtime().block_on(ide_host::ops::vcs::vcs_worktrees(host.host(), "main", None)).unwrap();
        assert_eq!(worktrees.len(), 2);
        assert!(worktrees.iter().any(|w| w.path.as_ref() == target));
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_remove_worktree(host.host(), "main", None, target, false))
            .unwrap();
        let worktrees = host.runtime().block_on(ide_host::ops::vcs::vcs_worktrees(host.host(), "main", None)).unwrap();
        assert_eq!(worktrees.len(), 1);
    }
}
