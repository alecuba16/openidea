//! Git Branches popup (A5-1): the branch list, its filter and sort, and the
//! checkout guard plan — the pure core of BranchWidget.tsx's popup over
//! `vcs_branches`, plus the overlay entity the shell anchors above the work
//! (BranchesPopupHost). The rows are pluggable: a row resolves to a branch
//! name and an action callback so A5-2/3 (create/rename, delete+undo) can
//! add their own rows to the same popup instead of a new widget family.

use super::ROW_HEIGHT;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, InputState};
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

/// Popup geometry, the NavPickerOverlay panel's (the shell's overlay
/// precedent; the reference anchors to the branch widget, the port has
/// no anchor coordinates on the status bar yet so it centres like the
/// nav pickers).
pub const PANEL_WIDTH: f32 = 420.0;
pub const PANEL_MAX_HEIGHT: f32 = 440.0;
/// The popup's minimum visible height with data: one row plus padding.
const PANEL_MIN_ROWS: f32 = 8.0;

/// One pluggable popup row: a branch name plus what selecting it does.
/// The checkout popup fills `name` from `vcs_branches`; A5-2/3 rows
/// (New Branch, delete rows) carry their own kinds through `action`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchPopupRow {
    pub name: String,
    /// Secondary text right of the name: the upstream or "current" marker.
    pub detail: String,
    pub remote: bool,
    pub current: bool,
}

/// The popup's row list for a branch set: current first, then by name
/// (branches.ts byRank without favorites — the shell has no favorites
/// store yet), locals before remotes (sortLocal + sortRemote stacked).
pub fn popup_rows(branches: &[ide_vcs::Branch]) -> Vec<BranchPopupRow> {
    let mut local: Vec<&ide_vcs::Branch> = branches.iter().filter(|b| !b.remote).collect();
    let mut remote: Vec<&ide_vcs::Branch> =
        branches.iter().filter(|b| b.remote && !b.name.ends_with("/HEAD")).collect();
    local.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name)));
    remote.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name)));
    local
        .into_iter()
        .chain(remote)
        .map(|b| BranchPopupRow {
            name: b.name.clone(),
            detail: upstream_detail(b),
            remote: b.remote,
            current: b.current,
        })
        .collect()
}

fn rank(b: &ide_vcs::Branch) -> u8 {
    if b.current { 0 } else { 2 }
}

/// The row's right-hand detail: the upstream ref when one is configured
/// (BranchWidget's secondary text), else empty — no invented data.
fn upstream_detail(b: &ide_vcs::Branch) -> String {
    b.upstream.clone().unwrap_or_default()
}

/// The filter over the popup rows: case-insensitive substring on the name
/// (the add-popup filter's plain contains; branches.ts matches the same
/// way on the typed query).
pub fn filter_rows(rows: &[BranchPopupRow], query: &str) -> Vec<BranchPopupRow> {
    let query = query.trim();
    if query.is_empty() {
        return rows.to_vec();
    }
    let needle = query.to_lowercase();
    rows.iter().filter(|r| r.name.to_lowercase().contains(&needle)).cloned().collect()
}

/// What a checkout attempt means to the popup, the honest minimum of
/// reviewCheckout's outcome loop: the first attempt runs Normal; a
/// LocalChanges/UntrackedFiles answer asks the guard question (Smart or
/// cancel), a retry with Smart can still Conflicts (Smart Checkout left
/// conflicts to resolve — switched, with a warning).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckoutAttempt {
    /// `vcs_checkout` with these options.
    Run { mode: ide_vcs::CheckoutMode },
    /// The user cancelled at the guard question; nothing ran.
    Cancelled,
}

/// The guard question for a blocked first attempt: which files are in the
/// way (vcs_checkout_affected_files or the outcome's own list — same
/// shape, repository-relative paths) and what the retry should do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuardQuestion {
    pub files: Vec<String>,
    /// `true` when the blocking files would be removed by the checkout
    /// (CheckoutOutcome::UntrackedFiles with removed), the dialog's
    /// wording difference.
    pub removed: bool,
}

/// Maps a checkout outcome to the next step of the review loop
/// (branchOps.ts reviewCheckout's switch): Done/Conflicts/RestoreFailed
/// end it (Conflicts with a warning note), the blockers re-ask as the
/// guard question, CheckedOutInWorktree ends with the worktree note,
/// LocalBranchAhead is A5-later (checkout-and-rebase), cancelled here.
pub fn next_step(outcome: &ide_vcs::CheckoutOutcome) -> NextStep {
    use ide_vcs::CheckoutOutcome;
    match outcome {
        CheckoutOutcome::Done => NextStep::Done,
        CheckoutOutcome::Conflicts { files } => NextStep::DoneWithWarning { files: files.clone() },
        CheckoutOutcome::RestoreFailed { message } => NextStep::DoneWithWarning { files: vec![message.clone()] },
        CheckoutOutcome::LocalChanges { files } => {
            NextStep::Ask(GuardQuestion { files: files.clone(), removed: false })
        }
        CheckoutOutcome::UntrackedFiles { files, removed } => {
            NextStep::Ask(GuardQuestion { files: files.clone(), removed: *removed })
        }
        CheckoutOutcome::LocalBranchAhead { local, remote } => {
            NextStep::Ask(GuardQuestion { files: vec![format!("{local} vs {remote}")], removed: false })
        }
        CheckoutOutcome::CheckedOutInWorktree { branch, path } => {
            NextStep::DoneWithWarning { files: vec![format!("{branch}: {}", path.display())] }
        }
    }
}

/// The review loop's verdict for one outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextStep {
    /// Switched; the popup closes and the shell refreshes.
    Done,
    /// Switched, but the listed files need attention (conflicts, restore
    /// failure, worktree note): close plus a notification, the reference's
    /// warning-class outcome.
    DoneWithWarning { files: Vec<String> },
    /// The checkout was blocked; the guard question decides the retry.
    Ask(GuardQuestion),
}

/// What the popup tells the shell: a checkout happened (refresh the
/// Changes window and the branch label), or the close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchPopupEvent {
    /// A checkout completed (Done or DoneWithWarning); `warning` carries
    /// the note's file list when it did not land clean.
    CheckedOut {
        branch: String,
        warning: Option<Vec<String>>,
    },
    Closed,
}

impl EventEmitter<BranchPopupEvent> for BranchPopupOverlay {}

/// The Branches popup overlay: filter field, pluggable rows, keyboard
/// navigation (up/down/enter/escape), the same shape as NavPickerOverlay
/// with branch rows instead of location rows and a checkout action
/// instead of an open.
pub struct BranchPopupOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    branches: Vec<BranchPopupRow>,
    /// The filtered rows for the current query.
    rows: Vec<BranchPopupRow>,
    query_input: gpui_kit::gpui::Entity<InputState>,
    selected: usize,
    /// The checkout task while `vcs_checkout` runs, so it is not dropped.
    _checkout: Option<gpui_kit::Task<()>>,
    /// The guard question while the retry decision is pending; the rows
    /// list is replaced by the question + Smart/Cancel rows.
    guard: Option<GuardQuestion>,
    /// The branch the guard question is about.
    guard_branch: String,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

impl BranchPopupOverlay {
    pub fn new(
        host: Arc<ide_host::Host>,
        branches: Vec<ide_vcs::Branch>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query_input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.selected = 0;
                this.rows = filter_rows(&this.branches, &this.query(cx));
                cx.notify();
            }
        })
        .detach();
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            host,
            branches: Vec::new(),
            rows: Vec::new(),
            query_input,
            selected: 0,
            _checkout: None,
            guard: None,
            guard_branch: String::new(),
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
        };
        this.branches = popup_rows(&branches);
        this.rows = this.branches.clone();
        this
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.query_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn query(&self, cx: &App) -> String {
        self.query_input.read(cx).value().to_string()
    }

    /// The visible rows the uitest asserts and the keyboard nav walks.
    pub fn visible_rows(&self) -> &[BranchPopupRow] {
        &self.rows
    }

    /// The guard question pending, if any (the uitest guard assert).
    pub fn guard_pending(&self) -> Option<&GuardQuestion> {
        self.guard.as_ref()
    }

    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.guard.is_some() {
            // Enter on the guard question = Smart Checkout (the dialog's
            // primary button); Escape cancels.
            self.retry_guarded(ide_vcs::CheckoutMode::Smart, window, cx);
            return;
        }
        let Some(row) = self.rows.get(self.selected).cloned() else {
            return;
        };
        if row.current {
            // Checking out the branch that is already checked out is a
            // no-op the reference skips (checkoutBranch's current guard).
            cx.emit(BranchPopupEvent::Closed);
            return;
        }
        self.start_checkout(row.name.clone(), ide_vcs::CheckoutMode::Normal, window, cx);
    }

    /// Runs `vcs_checkout` on the host runtime and folds the outcome
    /// through the review loop: blockers become the guard question,
    /// switched outcomes emit CheckedOut and close.
    fn start_checkout(
        &mut self,
        branch: String,
        mode: ide_vcs::CheckoutMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = self.host.clone();
        self._checkout = Some(cx.spawn_in(window, async move |this, cx| {
            let inner = host.clone();
            let name = branch.clone();
            let outcome = ide_host::ops::vcs::vcs_checkout(
                &inner,
                WindowRegistry::MAIN,
                None,
                name.clone(),
                false,
                Some(ide_vcs::CheckoutOptions { mode, ..Default::default() }),
                None,
            )
            .await;
            let _ = this.update_in(cx, |this: &mut Self, _window, cx| match outcome {
                Ok(outcome) => match next_step(&outcome) {
                    NextStep::Done => {
                        cx.emit(BranchPopupEvent::CheckedOut { branch: name, warning: None });
                    }
                    NextStep::DoneWithWarning { files } => {
                        cx.emit(BranchPopupEvent::CheckedOut { branch: name, warning: Some(files) });
                    }
                    NextStep::Ask(question) => {
                        this.guard = Some(question);
                        this.guard_branch = name;
                        cx.notify();
                    }
                },
                Err(e) => {
                    // The honest error surface: close with the message as
                    // the warning list, the reference's error notification.
                    cx.emit(BranchPopupEvent::CheckedOut { branch: name, warning: Some(vec![e.message]) });
                }
            });
        }));
    }

    /// The guard question's decision: Smart retries the checkout with
    /// stashing (vcs_checkout mode smart), Cancelled closes the question
    /// back to the row list.
    fn retry_guarded(&mut self, mode: ide_vcs::CheckoutMode, window: &mut Window, cx: &mut Context<Self>) {
        let branch = self.guard_branch.clone();
        self.guard = None;
        if mode == ide_vcs::CheckoutMode::Normal {
            // Cancel: back to the rows, nothing ran.
            cx.notify();
            return;
        }
        self.start_checkout(branch, mode, window, cx);
    }

    fn cancel_guard(&mut self, cx: &mut Context<Self>) {
        self.guard = None;
        cx.notify();
    }

    /// The uitest row selection: index into the visible rows.
    pub fn uitest_select(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.guard.is_some() {
            // 0 = Smart, 1 = Cancel on the question.
            if idx == 0 {
                self.retry_guarded(ide_vcs::CheckoutMode::Smart, window, cx);
            } else {
                self.cancel_guard(cx);
            }
            return;
        }
        if idx < self.rows.len() {
            self.selected = idx;
            self.accept(window, cx);
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let len = if self.guard.is_some() { 2 } else { self.rows.len() };
        match event.keystroke.key.as_ref() {
            "escape" => {
                cx.stop_propagation();
                if self.guard.is_some() {
                    self.cancel_guard(cx);
                } else {
                    cx.emit(BranchPopupEvent::Closed);
                }
            }
            "enter" => {
                cx.stop_propagation();
                self.accept(window, cx);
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

    fn branch_row(&self, idx: usize, cx: &Context<Self>) -> gpui_kit::gpui::AnyElement {
        let theme = &self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let active = idx == self.selected;
        let row = self.rows[idx].clone();
        div()
            .id(SharedString::from(format!("branch-popup-row-{idx}")))
            .role(Role::ListItem)
            .aria_label(format!("{} {}", row.name, row.detail))
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .when(active, |s| s.bg(theme.palette.bg_tab_selected))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.selected = idx;
                this.accept(window, cx);
            }))
            .child(
                Label::new(row.name.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() }),
            )
            .child(
                div().flex_1().min_w_0().overflow_hidden().child(
                    Label::new(row.detail.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            )
            .into_any_element()
    }

    /// The guard question's body: the LocalChangesReviewDialog's honest
    /// minimum, the listed files plus the Smart/Cancel rows.
    fn guard_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let question = self.guard.clone().unwrap_or(GuardQuestion { files: Vec::new(), removed: false });
        let title = if question.removed {
            tx.tx("The checkout would remove the untracked files:", &[])
        } else {
            tx.tx("Checkout would overwrite the local changes in these files:", &[])
        };
        let mut files = div().id("branch-popup-guard-files").flex().flex_col().gap(px(spacing.half));
        for file in &question.files {
            files = files.child(
                Label::new(file.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            );
        }
        let mut rows = div().id("branch-popup-guard-rows").flex().flex_col().gap(px(spacing.half)).pt(px(spacing.one));
        for (idx, (label, key)) in
            [("Smart Checkout", "Smart Checkout"), ("Don't Checkout", "Don't Checkout")].into_iter().enumerate()
        {
            let theme_row = theme.clone();
            let active = idx == self.selected;
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("branch-popup-guard-row-{idx}")))
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(label)
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(active, |s| s.bg(theme_row.palette.bg_tab_selected))
                    .hover(|s| s.bg(theme_row.palette.bg_stripe_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.uitest_select(idx, window, cx);
                    }))
                    .child(
                        Label::new(tx.tx(key, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme_row.ink()),
                    ),
            );
        }
        div()
            .id("branch-popup-guard")
            .flex()
            .flex_col()
            .p(px(spacing.one))
            .child(
                Label::new(title)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(files)
            .child(rows)
    }
}

impl Render for BranchPopupOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let row_h = (self.rows.len() as f32 * ROW_HEIGHT + spacing.two * 2.0)
            .clamp(PANEL_MIN_ROWS * ROW_HEIGHT, PANEL_MAX_HEIGHT);
        let height = row_h + 64.0;
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - PANEL_WIDTH) / 2.0).max(0.0);
        let input = self.query_input.clone();
        let guard = self.guard.is_some();
        div()
            .id("branch-popup-overlay")
            .aria_label(tx.tx("Branches…", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(BranchPopupEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("branch-popup-anchor").absolute().left(px(left)).top(px(112.0)).child(
                    div()
                        .id("branch-popup-panel")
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
                                .id("branch-popup-header")
                                .flex()
                                .flex_none()
                                .items_center()
                                .px(px(spacing.one_half))
                                .h(px(28.0))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(
                                    Label::new(tx.tx("Branches…", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme.ink()),
                                ),
                        )
                        .child(
                            div()
                                .id("branch-popup-query")
                                .flex_none()
                                .p(px(spacing.one_half))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(input),
                        )
                        .child(if guard {
                            self.guard_view(cx).into_any_element()
                        } else {
                            div()
                                .id("branch-popup-list")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(&self.list_scroll)
                                .py(px(spacing.one))
                                .when(self.rows.is_empty(), |list| {
                                    list.child(
                                        div().id("branch-popup-empty").px(px(spacing.two)).child(
                                            Label::new(tx.tx("No matches", &[]))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_ui))
                                                .text_color(theme.ink_faint()),
                                        ),
                                    )
                                })
                                .children(
                                    self.rows
                                        .iter()
                                        .enumerate()
                                        .map(|(idx, _)| self.branch_row(idx, cx))
                                        .collect::<Vec<_>>(),
                                )
                                .into_any_element()
                        }),
                ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str, remote: bool, current: bool, upstream: Option<&str>) -> ide_vcs::Branch {
        ide_vcs::Branch {
            name: name.into(),
            remote,
            current,
            upstream: upstream.map(Into::into),
            tracked_tip: None,
            ahead: 0,
            behind: 0,
            outgoing: None,
            last_commit_ms: 0.0,
            commit: String::new(),
        }
    }

    #[test]
    fn popup_rows_current_first_then_name_locals_before_remotes() {
        // branches.ts byRank: current first, then by name; sortLocal then
        // sortRemote stack locals before remotes.
        let rows = popup_rows(&[
            branch("zeta", false, false, None),
            branch("main", false, true, Some("origin/main")),
            branch("beta", true, false, None),
            branch("alpha", false, false, None),
        ]);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["main", "alpha", "zeta", "beta"]);
        assert!(rows[0].current);
        assert_eq!(rows[0].detail, "origin/main");
        assert_eq!(rows[1].detail, "", "no upstream renders no detail, not invented data");
    }

    #[test]
    fn popup_rows_drop_remote_head_pointers() {
        // sortRemote filters `*/HEAD` (branches.ts:207).
        let rows = popup_rows(&[branch("origin/HEAD", true, false, None), branch("origin/dev", true, false, None)]);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["origin/dev"]);
    }

    #[test]
    fn filter_rows_case_insensitive_substring_and_empty_passes_all() {
        let rows = vec![
            BranchPopupRow { name: "feature/One".into(), detail: String::new(), remote: false, current: false },
            BranchPopupRow { name: "main".into(), detail: String::new(), remote: false, current: true },
        ];
        assert_eq!(filter_rows(&rows, "").len(), 2);
        assert_eq!(filter_rows(&rows, "   ").len(), 2);
        assert_eq!(filter_rows(&rows, "ONE").len(), 1);
        assert_eq!(filter_rows(&rows[0..1], "one")[0].name, "feature/One");
        assert!(filter_rows(&rows, "zeta").is_empty());
    }

    #[test]
    fn next_step_maps_the_review_loop_verdicts() {
        use ide_vcs::CheckoutOutcome;
        assert_eq!(next_step(&CheckoutOutcome::Done), NextStep::Done);
        assert_eq!(
            next_step(&CheckoutOutcome::Conflicts { files: vec!["a.rs".into()] }),
            NextStep::DoneWithWarning { files: vec!["a.rs".into()] }
        );
        assert_eq!(
            next_step(&CheckoutOutcome::LocalChanges { files: vec!["a.rs".into()] }),
            NextStep::Ask(GuardQuestion { files: vec!["a.rs".into()], removed: false })
        );
        assert_eq!(
            next_step(&CheckoutOutcome::UntrackedFiles { files: vec!["new.txt".into()], removed: true }),
            NextStep::Ask(GuardQuestion { files: vec!["new.txt".into()], removed: true })
        );
        assert_eq!(
            next_step(&CheckoutOutcome::CheckedOutInWorktree { branch: "dev".into(), path: "/wt".into() }),
            NextStep::DoneWithWarning { files: vec!["dev: /wt".into()] }
        );
    }

    /// The dirty-tree guard through the real host: checkout with a modified
    /// tracked file in the way asks the guard question, and Smart Checkout
    /// (the retry) completes the switch.
    #[test]
    fn blocked_checkout_maps_to_the_guard_question() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        let ok = |args: &[&str]| {
            std::process::Command::new("git").args(args).current_dir(&root).output().unwrap().status.success()
        };
        // A second branch with a different committed file content, and a
        // local modification in the way.
        assert!(ok(&["checkout", "-q", "-b", "other"]));
        std::fs::write(root.join("committed.txt"), "other\n").unwrap();
        assert!(ok(&["commit", "-q", "-am", "other"]));
        assert!(
            ok(&["checkout", "-q", "-"]) || {
                let _ = ok(&["checkout", "-q", "master"]);
                ok(&["checkout", "-q", "main"])
            }
        );
        std::fs::write(root.join("committed.txt"), "dirty\n").unwrap();

        let branches = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_branches(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
            ))
            .unwrap();
        let rows = popup_rows(&branches);
        assert!(rows.iter().any(|r| r.name == "other"), "the second branch is listed: {rows:?}");

        // Normal checkout: blocked, the guard question carries the file.
        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_checkout(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "other".into(),
                false,
                Some(ide_vcs::CheckoutOptions::default()),
                None,
            ))
            .unwrap();
        match next_step(&outcome) {
            NextStep::Ask(question) => assert_eq!(question.files, ["committed.txt"]),
            other => panic!("expected the guard question, got {other:?}"),
        }

        // Smart checkout: stashes, switches, restores.
        let outcome = host
            .runtime()
            .block_on(ide_host::ops::vcs::vcs_checkout(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                "other".into(),
                false,
                Some(ide_vcs::CheckoutOptions { mode: ide_vcs::CheckoutMode::Smart, ..Default::default() }),
                None,
            ))
            .unwrap();
        assert!(matches!(next_step(&outcome), NextStep::Done | NextStep::DoneWithWarning { .. }));
        drop(base);
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;
    use gpui_kit::{Bounds, TestAppContext, WindowBounds, WindowOptions, size};

    /// The popup's entity surface without a host hop: rows sort through
    /// popup_rows, the filter input narrows visible_rows, and selecting
    /// the current branch closes without a checkout (the reference's
    /// current-branch guard, checkoutBranch's no-op).
    #[gpui_kit::test]
    fn popup_filters_rows_and_skips_the_current_branch(cx: &mut TestAppContext) {
        let events: std::sync::Arc<std::sync::Mutex<Vec<BranchPopupEvent>>> = Default::default();
        let host = {
            // A no-op host shell: the test only exercises the entity's row
            // surface, no checkout runs (selecting the current branch and
            // the filter never call the host).
            let base = tempfile::tempdir().unwrap();
            let root = base.path().join("repo");
            std::fs::create_dir_all(&root).unwrap();
            crate::test_host::TestHost::adopting_base(base, &root)
        };
        let branches = vec![
            ide_vcs::Branch {
                name: "main".into(),
                remote: false,
                current: true,
                upstream: Some("origin/main".into()),
                tracked_tip: None,
                ahead: 0,
                behind: 0,
                outgoing: None,
                last_commit_ms: 0.0,
                commit: String::new(),
            },
            ide_vcs::Branch {
                name: "feature/one".into(),
                remote: false,
                current: false,
                upstream: None,
                tracked_tip: None,
                ahead: 0,
                behind: 0,
                outgoing: None,
                last_commit_ms: 0.0,
                commit: String::new(),
            },
        ];
        let bounds = Bounds { origin: Default::default(), size: size(gpui_kit::px(900.), gpui_kit::px(700.)) };
        let for_subscription = events.clone();
        let (_window, popup) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.background_executor().allow_parking();
                ide_gpui::platform::theme::init(
                    cx,
                    ide_gpui::platform::theme::Theme::new(ide_gpui::platform::theme::ThemeMode::Light),
                );
                let _ = ide_gpui::platform::i18n::init(
                    cx,
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
                    None,
                    "en",
                );
                gpui_kit::open_window(
                    WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                    cx,
                    |window, cx| {
                        let host = host.host().clone();
                        let branches = branches.clone();
                        let popup = cx.new(|cx| BranchPopupOverlay::new(host, branches, window, cx));
                        cx.subscribe(&popup, move |_, event: &BranchPopupEvent, _| {
                            for_subscription.lock().unwrap().push(event.clone());
                        })
                        .detach();
                        popup
                    },
                )
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(_window, |_, window, cx| {
            // Sorted: current first, then the feature branch.
            let names: Vec<&str> = popup.read(cx).visible_rows().iter().map(|r| r.name.as_str()).collect();
            assert_eq!(names, ["main", "feature/one"]);
            // Selecting the current branch: closed, no checkout event.
            popup.update(cx, |popup, cx| popup.uitest_select(0, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
        let logged = events.lock().unwrap();
        assert_eq!(*logged, vec![BranchPopupEvent::Closed], "current-branch select closes without checkout");
    }
}
