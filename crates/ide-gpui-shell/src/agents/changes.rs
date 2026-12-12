//! The task's Changes tab (wave 6b B3): its changed files as a list over
//! `agent_changes` / `agent_grouped_changes`, accept and rollback per-file
//! through `agent_accept_changes` / `agent_rollback_changes`, diff open via
//! a `ChangesPaneEvent` the shell wires to diff/ (the pane does not touch
//! diff/; rhino owns that hop). React reference: session/ChangesTab.tsx
//! (ChangeRow :108-180, the group tree :382-445, the toolbar :455-530,
//! `useTaskChanges` :66, `openTaskChanges` :137), model.ts:38-40
//! (CHANGES_KIND, `changesKey`).
//!
//! Host ops (ide-host ops/agent.rs): `agent_changes` :830,
//! `agent_grouped_changes` :847, `agent_accept_changes` :881,
//! `agent_rollback_changes` :867. All hop through
//! `ipc::host(cx).runtime` (the B9 lesson, agents/list.rs fetch()).

use super::session::SessionInput;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{AnyElement, ScrollHandle, prelude::FluentBuilder};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_agent::{AgentChange, AgentChanges, AgentCommit};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::sync::Arc;

/// `CHANGES_KIND`, model.ts:38.
pub const CHANGES_KIND: &str = "agent-changes";

/// `changesKey`, model.ts:39: the editor input key of a task's changes tab.
pub fn changes_key(task: &str) -> String {
    format!("agent-changes:{task}")
}

/// A row of the changes list: a group header (ChangesTab.tsx:109's
/// `type: "group"`), a commit header, or a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeRow {
    /// `label: "Uncommitted"`, ChangesTab.tsx:165.
    Group { label: &'static str, count: usize, added: u32, removed: u32 },
    /// `type: "commit"`, ChangesTab.tsx:170-178.
    Commit { short_id: String, summary: String, count: usize },
    /// `type: "file"`, ChangesTab.tsx:436-445.
    File { rel_path: String, kind: ide_vcs::ChangeKind, added: u32, removed: u32 },
}

/// The changes tab's model, `useTaskChanges` (ChangesTab.tsx:66-77):
/// the uncommitted files (grouped view) or the since-start list, the
/// commits made since the task started. GPUI-free.
#[derive(Clone, Debug, Default)]
pub struct ChangesModel {
    pub loading: bool,
    pub error: Option<String>,
    pub changes: Vec<AgentChange>,
    pub commits: Vec<AgentCommit>,
}

impl ChangesModel {
    /// Seeds from `agent_grouped_changes` (refreshChanges, store.ts:223).
    pub fn seed(&mut self, changes: AgentChanges) {
        self.loading = false;
        self.error = None;
        self.changes = changes.uncommitted;
        self.commits = changes.commits;
    }

    /// Seeds from the flat `agent_changes` list (SinceStart view).
    pub fn seed_flat(&mut self, changes: Vec<AgentChange>) {
        self.loading = false;
        self.error = None;
        self.changes = changes;
        self.commits = Vec::new();
    }

    /// A failed fetch (refreshChanges' catch).
    pub fn seed_error(&mut self, error: String) {
        self.loading = false;
        self.error = Some(error);
    }

    /// Totals, the toolbar's `+added −removed` (ChangesTab.tsx:498-501).
    pub fn totals(&self) -> (u32, u32) {
        self.changes.iter().fold((0, 0), |(a, r), c| (a + c.added, r + c.removed))
    }

    /// The list rows, ChangeRow tree of ChangesTab.tsx:382-445: an
    /// Uncommitted group header, one file row per change, then a
    /// Committed group with one commit header and its files.
    pub fn rows(&self) -> Vec<ChangeRow> {
        let mut rows = Vec::new();
        let (added, removed) = self.totals();
        if !self.changes.is_empty() {
            rows.push(ChangeRow::Group { label: "Uncommitted", count: self.changes.len(), added, removed });
            rows.extend(self.changes.iter().map(|c| ChangeRow::File {
                rel_path: c.rel_path.clone(),
                kind: c.kind,
                added: c.added,
                removed: c.removed,
            }));
        }
        if !self.commits.is_empty() {
            let count: usize = self.commits.iter().map(|c| c.files.len()).sum();
            rows.push(ChangeRow::Group { label: "Committed", count: self.commits.len(), added: 0, removed: 0 });
            for commit in &self.commits {
                rows.push(ChangeRow::Commit {
                    short_id: commit.short_id.clone(),
                    summary: commit.summary.clone(),
                    count: commit.files.len().max(count.min(count)),
                });
                rows.extend(commit.files.iter().map(|c| ChangeRow::File {
                    rel_path: c.rel_path.clone(),
                    kind: c.kind,
                    added: c.added,
                    removed: c.removed,
                }));
            }
        }
        rows
    }

    /// Whether accept can run: only a worktree task has files to accept
    /// (ChangesTab.tsx:513's `task.isolation === "worktree"` guard).
    pub fn can_accept(&self, worktree: bool) -> bool {
        worktree && (!self.changes.is_empty() || !self.commits.is_empty())
    }

    /// Whether rollback can run (ChangesTab.tsx:521: `!changes?.length`).
    pub fn can_rollback(&self) -> bool {
        !self.changes.is_empty()
    }

    /// `relPath` of the change at `path`, for per-file ops: accept/rollback
    /// of one file passes `[path]` (ChangesTab.tsx:303's picked-paths arm).
    pub fn paths_for(&self, rel_paths: &[String]) -> Option<Vec<String>> {
        if rel_paths.is_empty() {
            return None;
        }
        Some(rel_paths.to_vec())
    }
}

/// What the pane tells the shell: the diff of a changed file should open
/// (the file row's click, ChangesTab.tsx:669 `openDiff`); accept or
/// rollback finished (the shell refreshes git state, and the pane
/// refetches itself).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangesPaneEvent {
    OpenDiff {
        task: String,
        path: String,
    },
    ChangesAccepted {
        task: String,
        skipped: Vec<String>,
    },
    ChangesRolledBack {
        task: String,
    },
    /// `rollBackToMessage` finished: the dropped turn's prompt text goes
    /// back to the composer (store.ts:2188).
    RollbackPrompt {
        task: String,
        prompt: Option<String>,
    },
    OpFailed {
        title: String,
        body: String,
    },
}

impl EventEmitter<ChangesPaneEvent> for ChangesPane {}

/// One finished accept/rollback: the task and the files accept left
/// alone (AgentAcceptOutcome.skipped). Shared by both ops so the spawned
/// task reports one shape.
enum OpOutcome {
    Accepted {
        task: String,
        skipped: Vec<String>,
    },
    RolledBack {
        task: String,
    },
    /// `rollBackToMessage`: the dropped turn's prompt text, for the composer
    /// (store.ts:2188 `prompt?.text ?? text`).
    RolledBackToMessage {
        prompt: Option<String>,
    },
    /// `agent_checkout_branch`'s outcome (AgentBranchPicker.tsx:76-130).
    CheckedOut {
        outcome: ide_vcs::CheckoutOutcome,
    },
}

/// The Changes tab pane: the model above, thin render, host-op hops.
pub struct ChangesPane {
    theme: IslandsTheme,
    input: SessionInput,
    pub model: ChangesModel,
    /// A worktree task can accept (ChangesTab.tsx:513).
    worktree: bool,
    /// Selected file rows (the picked set, ChangesTab.tsx:245).
    selected: Vec<String>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    /// The live `!` command request ids of the session (store.ts:1889
    /// `shellRuns`): Stop and rollBackToMessage cancel them first.
    shell_requests: Vec<ide_core::RequestId>,
    _load: Option<Task<()>>,
    _op: Option<Task<()>>,
}

/// Convenience constructor, `agents_pane`'s shape; the editor-kind
/// registration is rhino's main.rs hunk.
pub fn changes_pane(input: SessionInput, window: &mut Window, cx: &mut App) -> Entity<ChangesPane> {
    cx.new(|cx| ChangesPane::new(input, window, cx))
}

async fn load_changes(host: Arc<Host>, task: String) -> ide_core::IdeResult<AgentChanges> {
    ide_host::ops::agent::agent_grouped_changes(&host, WindowRegistry::MAIN, task).await
}

impl ChangesPane {
    pub fn new(input: SessionInput, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            input,
            model: ChangesModel::default(),
            worktree: false,
            selected: Vec::new(),
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            shell_requests: Vec::new(),
            _load: None,
            _op: None,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        pane
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn input(&self) -> &SessionInput {
        &self.input
    }

    /// Sets the task's isolation bit (accept only for worktrees,
    /// ChangesTab.tsx:513).
    pub fn set_worktree(&mut self, worktree: bool) {
        self.worktree = worktree;
    }

    /// `fetch`, the list.rs shape: `agent_grouped_changes` on the host
    /// runtime. After an accept or rollback the pane refetches
    /// (refreshChanges, ChangesTab.tsx:302-304).
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        self.model.loading = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(load_changes(host, task))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                match result {
                    Ok(changes) => pane.model.seed(changes),
                    Err(e) => pane.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Accepts the task's changes (all, or the selected files) through
    /// `agent_accept_changes` (ChangesTab.tsx:303-324), on the host
    /// runtime; the outcome event reports files left alone
    /// (AgentAcceptOutcome.skipped).
    pub fn accept(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let task = self.input.task.clone();
        let paths = self.model.paths_for(&self.selected);
        self.run_op(cx, async move {
            let outcome =
                ide_host::ops::agent::agent_accept_changes(&host, WindowRegistry::MAIN, task.clone(), paths).await?;
            Ok::<_, ide_core::IdeError>(OpOutcome::Accepted {
                task,
                skipped: outcome.skipped.into_iter().map(|s| s.path).collect(),
            })
        });
    }

    /// Rolls the task's changes back (all, or the selected files) through
    /// `agent_rollback_changes` (ChangesTab.tsx:251-290).
    pub fn rollback(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let task = self.input.task.clone();
        let paths = self.model.paths_for(&self.selected);
        self.run_op(cx, async move {
            ide_host::ops::agent::agent_rollback_changes(&host, WindowRegistry::MAIN, task.clone(), paths, None)
                .await?;
            Ok::<_, ide_core::IdeError>(OpOutcome::RolledBack { task })
        });
    }

    /// `agents.rollBackToMessage` on the open conversation
    /// (replyActions.ts:75-103): `agent_rollback(task, turn, files=true)`
    /// after the running turn stops (store.ts:2185 `stopForEdit`); the
    /// returned prompt text goes back to the composer (store.ts:2188,
    /// `restoreComposer`).
    pub fn roll_back_to_message(&mut self, turn: u32, busy: bool, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let task = self.input.task.clone();
        let requests = std::mem::take(&mut self.shell_requests);
        self.run_op(cx, async move {
            if busy {
                super::session::stop_task(host.clone(), task.clone(), true, requests).await;
            }
            let prompt = ide_host::ops::agent::agent_rollback(&host, WindowRegistry::MAIN, task.clone(), turn, true)
                .await?
                .map(|p| p.text);
            Ok::<_, ide_core::IdeError>(OpOutcome::RolledBackToMessage { prompt })
        });
    }

    /// `agent_checkout_branch` on the task's working directory
    /// (AgentBranchPicker.tsx:138): the outcome's notice rides
    /// [`super::rollback::checkout_title`].
    pub fn checkout_branch(&mut self, branch: String, create: bool, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let task = self.input.task.clone();
        self.run_op(cx, async move {
            let outcome =
                ide_host::ops::agent::agent_checkout_branch(&host, WindowRegistry::MAIN, task, branch, create).await?;
            Ok::<_, ide_core::IdeError>(OpOutcome::CheckedOut { outcome })
        });
    }

    /// Runs one accept/rollback on the host runtime and emits its outcome,
    /// then refetches (ChangesTab.tsx:302-304 refreshes after both).
    fn run_op<F>(&mut self, cx: &mut Context<Self>, op: F)
    where
        F: std::future::Future<Output = ide_core::IdeResult<OpOutcome>> + Send + 'static,
    {
        let runtime = ipc::host(cx).runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime.spawn(op).await.unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                pane.emit_op_result(result, cx);
                pane.fetch(cx);
            })
            .ok();
        }));
    }

    fn emit_op_result(&mut self, result: ide_core::IdeResult<OpOutcome>, cx: &mut Context<Self>) {
        let tx = i18n::text_catalogs(cx);
        match result {
            Ok(OpOutcome::Accepted { task, skipped }) => {
                cx.emit(ChangesPaneEvent::ChangesAccepted { task, skipped });
            }
            Ok(OpOutcome::RolledBack { task }) => {
                cx.emit(ChangesPaneEvent::ChangesRolledBack { task });
            }
            Ok(OpOutcome::RolledBackToMessage { prompt }) => {
                cx.emit(ChangesPaneEvent::RollbackPrompt { task: self.input.task.clone(), prompt });
            }
            Ok(OpOutcome::CheckedOut { outcome }) => {
                if let Some(title) = super::rollback::checkout_title(&outcome) {
                    cx.emit(ChangesPaneEvent::OpFailed {
                        title: tx.tx(title, &[]),
                        body: super::rollback::checkout_body(&outcome).unwrap_or_default(),
                    });
                }
            }
            Err(e) => {
                cx.emit(ChangesPaneEvent::OpFailed {
                    title: tx.tx("Cannot accept the changes", &[]),
                    body: e.to_string(),
                });
            }
        }
    }

    /// Toggle a file row's picked state (the NO_SELECTION set,
    /// ChangesTab.tsx:243).
    fn toggle_selected(&mut self, rel_path: &str) {
        if let Some(pos) = self.selected.iter().position(|p| p == rel_path) {
            self.selected.remove(pos);
        } else {
            self.selected.push(rel_path.to_owned());
        }
    }

    /// The vcs kind colour, KIND_COLOR (ChangesTab.tsx:46-53): the theme's
    /// `--vcs-*` tokens (conflicted reads the conflict token).
    fn kind_color(&self, kind: ide_vcs::ChangeKind) -> gpui_kit::Hsla {
        let palette = self.theme.palette;
        match kind {
            ide_vcs::ChangeKind::Added => palette.vcs_added,
            ide_vcs::ChangeKind::Untracked => palette.vcs_untracked,
            ide_vcs::ChangeKind::Modified | ide_vcs::ChangeKind::Renamed => palette.vcs_modified,
            ide_vcs::ChangeKind::Deleted => palette.vcs_deleted,
            ide_vcs::ChangeKind::Conflicted => palette.vcs_conflict,
            ide_vcs::ChangeKind::Ignored => self.theme.ink_faint(),
        }
    }

    fn render_row(&self, row: &ChangeRow, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        match row {
            ChangeRow::Group { label, count, added, removed } => div()
                .id(format!("changes-group:{label}"))
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .px(px(spacing.two))
                .h(px(24.0))
                .child(
                    Label::new(tx.tx(label, &[]))
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted())
                        .font_family(typography.font_ui),
                )
                .child(
                    Label::new(if *count == 1 { tx.tx("file", &[]) } else { tx.tx("files", &[]) })
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint())
                        .font_family(typography.font_ui),
                )
                .when(*label == "Committed" && *count > 1, |el| {
                    el.child(
                        Label::new(tx.tx("{count} commits", &[("count", &count.to_string())]))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint())
                            .font_family(typography.font_ui),
                    )
                })
                .when(*added > 0, |el| {
                    el.child(
                        Label::new(format!("+{added}"))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.success())
                            .font_family(typography.font_ui),
                    )
                })
                .when(*removed > 0, |el| {
                    el.child(
                        Label::new(format!("−{removed}"))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger())
                            .font_family(typography.font_ui),
                    )
                })
                .into_any_element(),
            ChangeRow::Commit { short_id, summary, .. } => div()
                .id(format!("changes-commit:{short_id}"))
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .px(px(spacing.two))
                .h(px(24.0))
                .child(
                    Label::new(short_id.clone())
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint())
                        .font_family(typography.font_ui),
                )
                .child(
                    Label::new(summary.clone())
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted())
                        .font_family(typography.font_ui),
                )
                .into_any_element(),
            ChangeRow::File { rel_path, kind, added, removed } => {
                let selected = self.selected.contains(rel_path);
                let task = self.input.task.clone();
                let path = rel_path.clone();
                let toggle = rel_path.clone();
                div()
                    .id(format!("changes-file:{rel_path}"))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .h(px(24.0))
                    .rounded(px(5.0))
                    .when(selected, |el| el.bg(theme.selection_wash()))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                        pane.toggle_selected(&toggle);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .id(format!("changes-kind-dot:{rel_path}"))
                            .flex_none()
                            .size(px(6.0))
                            .rounded_full()
                            .bg(self.kind_color(*kind))
                            .aria_label(format!("{kind:?}")),
                    )
                    .child(
                        Label::new(path.clone())
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink())
                            .font_family(typography.font_ui),
                    )
                    .when(*added > 0, |el| {
                        el.child(
                            Label::new(format!("+{added}"))
                                .text_size(px(typography.fs_small))
                                .text_color(theme.success())
                                .font_family(typography.font_ui),
                        )
                    })
                    .when(*removed > 0, |el| {
                        el.child(
                            Label::new(format!("−{removed}"))
                                .text_size(px(typography.fs_small))
                                .text_color(theme.danger())
                                .font_family(typography.font_ui),
                        )
                    })
                    .child(
                        div()
                            .id(format!("changes-open-diff:{rel_path}"))
                            .role(Role::Button)
                            .tab_index(0)
                            .flex()
                            .items_center()
                            .h(px(20.0))
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                            .on_click(cx.listener(move |_pane, _e: &ClickEvent, _w, cx| {
                                cx.emit(ChangesPaneEvent::OpenDiff { task: task.clone(), path: path.clone() });
                            }))
                            .child(
                                Label::new(tx.tx("Open Diff", &[]))
                                    .text_size(px(typography.fs_small))
                                    .font_family(typography.font_ui),
                            ),
                    )
                    .into_any_element()
            }
        }
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let changes_label = tx.tx("Changes", &[]);
        let picked = !self.selected.is_empty();
        let accept_title = if picked { "Accept Selected Changes…" } else { "Accept All Changes…" };
        let rollback_title = if picked { "Rollback Selected Changes…" } else { "Rollback All Changes…" };
        div()
            .id("changes-toolbar")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(30.0))
            .flex_none()
            .child(
                self.toolbar_button(accept_title, self.model.can_accept(self.worktree), cx, |pane, cx| pane.accept(cx)),
            )
            .child(self.toolbar_button(rollback_title, self.model.can_rollback(), cx, |pane, cx| pane.rollback(cx)))
            .child(self.toolbar_button("Refresh", true, cx, |pane, cx| pane.fetch(cx)))
            .child(
                Label::new(changes_label)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint())
                    .font_family(typography.font_ui),
            )
            .into_any_element()
    }

    fn toolbar_button(
        &self,
        title: &str,
        enabled: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut ChangesPane, &mut Context<ChangesPane>) + 'static + Copy,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let label = i18n::text_catalogs(cx).tx(title, &[]);
        div()
            .id(format!("changes-action:{title}"))
            .role(Role::Button)
            .tab_index(0)
            .flex()
            .items_center()
            .h(px(24.0))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.control))
            .text_color(if enabled { theme.ink_secondary() } else { theme.ink_faint() })
            .when(enabled, |el| {
                el.hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| on_click(pane, cx)))
            })
            .child(Label::new(label).text_size(px(typography.fs_small)).font_family(typography.font_ui))
            .into_any_element()
    }
}

impl Render for ChangesPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let rows = self.model.rows();

        let body: AnyElement = if let Some(error) = self.model.error.clone() {
            let typography = IslandsTheme::TYPOGRAPHY;
            div()
                .id("changes-error")
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(tx.tx("Cannot roll back the changes", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.danger()),
                )
                .child(
                    Label::new(error)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element()
        } else if self.model.loading {
            div()
                .id("changes-loading")
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(tx.tx("Loading…", &[]))
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element()
        } else if rows.is_empty() {
            let typography = IslandsTheme::TYPOGRAPHY;
            div()
                .id("changes-empty")
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(tx.tx("No changes yet", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element()
        } else {
            let row_els: Vec<AnyElement> = rows.iter().map(|row| self.render_row(row, cx)).collect();
            div()
                .id("changes-body")
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .py(px(spacing.half))
                .children(row_els)
                .into_any_element()
        };

        div()
            .id("changes-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(self.render_toolbar(cx))
            .child(body)
            .child(Scrollbar::vertical(&self.scroll).id("changes-scrollbar-thumb").styles(|styles| {
                styles
                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(5.)).bg(theme.palette.scrollbar_thumb))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::IpcPath;
    use std::path::PathBuf;

    fn change(rel: &str, kind: ide_vcs::ChangeKind, added: u32, removed: u32) -> AgentChange {
        AgentChange {
            path: IpcPath(PathBuf::from(rel)),
            rel_path: rel.to_owned(),
            kind,
            added,
            removed,
            old_path: None,
            repo: None,
        }
    }

    fn commit(id: &str, files: Vec<AgentChange>) -> AgentCommit {
        AgentCommit {
            id: id.to_owned(),
            short_id: id[..4.min(id.len())].to_owned(),
            summary: format!("Summary of {id}"),
            message: format!("Summary of {id}"),
            time_ms: 0.0,
            parent: None,
            files,
        }
    }

    #[test]
    fn changes_key_prefixes_the_task_id() {
        assert_eq!(changes_key("t1"), "agent-changes:t1");
    }

    #[test]
    fn empty_model_renders_no_rows_and_blocks_ops() {
        let model = ChangesModel::default();
        assert!(model.rows().is_empty());
        assert!(!model.can_accept(true));
        assert!(!model.can_rollback());
    }

    #[test]
    fn accept_needs_a_worktree() {
        let mut model = ChangesModel::default();
        model.seed_flat(vec![change("a.rs", ide_vcs::ChangeKind::Modified, 1, 1)]);
        assert!(!model.can_accept(false));
        assert!(model.can_accept(true));
        assert!(model.can_rollback());
    }

    #[test]
    fn rollback_needs_uncommitted_changes() {
        let mut model = ChangesModel::default();
        let grouped = AgentChanges { uncommitted: Vec::new(), commits: vec![commit("abc123", Vec::new())] };
        model.seed(grouped);
        assert!(!model.can_rollback());
        assert!(model.can_accept(true));
    }

    #[test]
    fn rows_group_uncommitted_then_committed() {
        let mut model = ChangesModel::default();
        model.seed(AgentChanges {
            uncommitted: vec![change("a.rs", ide_vcs::ChangeKind::Modified, 3, 1)],
            commits: vec![commit("abc123", vec![change("b.rs", ide_vcs::ChangeKind::Added, 2, 0)])],
        });
        let rows = model.rows();
        assert_eq!(rows.len(), 5);
        assert!(matches!(&rows[0], ChangeRow::Group { label: "Uncommitted", count: 1, added: 3, removed: 1 }));
        assert!(matches!(&rows[1], ChangeRow::File { rel_path, .. } if rel_path == "a.rs"));
        assert!(matches!(&rows[2], ChangeRow::Group { label: "Committed", .. }));
        assert!(matches!(&rows[3], ChangeRow::Commit { short_id, .. } if short_id == "abc1"));
        assert!(matches!(&rows[4], ChangeRow::File { rel_path, .. } if rel_path == "b.rs"));
    }

    #[test]
    fn totals_sum_the_uncommitted_counts() {
        let mut model = ChangesModel::default();
        model.seed_flat(vec![
            change("a.rs", ide_vcs::ChangeKind::Modified, 3, 1),
            change("b.rs", ide_vcs::ChangeKind::Added, 2, 0),
        ]);
        assert_eq!(model.totals(), (5, 1));
    }

    #[test]
    fn paths_for_picked_files_and_none_for_all() {
        let model = ChangesModel::default();
        assert_eq!(model.paths_for(&[]), None);
        assert_eq!(model.paths_for(&["a.rs".to_owned()]), Some(vec!["a.rs".to_owned()]));
    }

    #[test]
    fn seed_error_loads_the_error_state() {
        let mut model = ChangesModel::default();
        model.seed_error("boom".to_owned());
        assert_eq!(model.error.as_deref(), Some("boom"));
        assert!(!model.loading);
    }
}
