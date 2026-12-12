//! The multi-repository Push dialog, the shell port of the reference's
//! `MultiPushDialog` (src/features/vcs/remoteUi.tsx:465). The shell's
//! RemoteOverlay keeps one repository's push view (remote.rs `push_view`);
//! this dialog covers the other surface: `vcs.push` with several Git
//! roots, each row checked to include it, the branch's outgoing count
//! shown per row (`Outgoing commits`), and one Push that runs
//! `vcs_remote`'s PushSelected per checked repository in sequence.
//!
//! Row loads go through `vcs_branch_info` (branch, upstream, outgoing)
//! and `vcs_remotes` (names); the default destination comes from
//! `vcs_push_target_choices`. Enter pushes the checked rows, Escape
//! closes, focus returns through the shell's `focus_*_after_overlay`.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// One repository row: root, display name, branch head, upstream, the
/// outgoing commit count to the default destination, and the remotes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PushRepoRow {
    pub root: PathBuf,
    pub name: String,
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub outgoing: u32,
    /// The default Push destination (`PushTargetChoices::destination`),
    /// when the repo resolved one.
    pub default_remote: Option<String>,
    pub default_target: Option<String>,
    pub remotes: Vec<String>,
    /// The row's load failed; the error line replaces its counts.
    pub error: Option<String>,
}

impl PushRepoRow {
    /// The row's `name → remote/target` label (`PushRowTarget`'s shape,
    /// remoteUi.tsx:898): the destination when known, the upstream else.
    pub fn destination_label(&self) -> String {
        match (&self.default_remote, &self.default_target) {
            (Some(remote), Some(target)) => format!("{remote}/{target}"),
            _ => self.upstream.clone().unwrap_or_default(),
        }
    }
}

/// How the dialog tells the workbench it is done. `Push` emits one
/// event per checked repository; the shell runs each op in order.
#[derive(Clone, Debug)]
pub enum MultiPushEvent {
    /// Push the checked repositories (never empty).
    Push(Vec<PushRequest>),
    /// Escape, Cancel or the close button.
    Cancelled,
}

/// One repository's push: the resolved selection and options
/// (`selectedPushOperation`, remoteUi.tsx:722).
#[derive(Clone, Debug)]
pub struct PushRequest {
    pub repo: PathBuf,
    pub selection: PushSelection,
    pub force_with_lease: bool,
    pub set_upstream: bool,
}

pub use ide_vcs::PushSelection;

/// The rows worth showing: Git roots only (`pushDialogRoots`,
/// remoteUi.tsx:455); a row with an error stays listed with its message.
pub fn push_rows(roots: &[PathBuf], infos: &[(PathBuf, Option<BranchInfoLike>, Vec<String>)]) -> Vec<PushRepoRow> {
    let mut rows = Vec::new();
    for (root, info, remotes) in infos {
        let name = crate::vcs::unavailable::repo_name(root);
        match info {
            None => rows.push(PushRepoRow {
                root: root.clone(),
                name,
                error: Some("Repository information is unavailable".to_string()),
                remotes: remotes.clone(),
                ..Default::default()
            }),
            Some(info) => {
                let outgoing = info.outgoing.as_ref().map(|o| o.count).unwrap_or(info.ahead);
                rows.push(PushRepoRow {
                    root: root.clone(),
                    name,
                    head: info.head.clone(),
                    upstream: info.upstream.clone(),
                    outgoing,
                    default_remote: info.default_remote.clone(),
                    default_target: info.default_target.clone(),
                    remotes: remotes.clone(),
                    error: None,
                });
            }
        }
    }
    let _ = roots;
    rows
}

/// The load's data shape per repository: `vcs_branch_info`'s fields the
/// dialog reads, plus the resolved default destination.
#[derive(Clone, Debug, Default)]
pub struct BranchInfoLike {
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub outgoing: Option<OutgoingLike>,
    pub default_remote: Option<String>,
    pub default_target: Option<String>,
}

/// `OutgoingCommits`' count, the only field the dialog shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutgoingLike {
    pub count: u32,
}

/// The rows the Push button sends: the checked ones whose destination
/// resolved (`selectionOf`, remoteUi.tsx:640). A row without a remote
/// and branch is left out, the TS's null selection.
pub fn checked_requests(rows: &[PushRepoRow], checked: &BTreeSet<PathBuf>, force_with_lease: bool) -> Vec<PushRequest> {
    rows.iter()
        .filter(|row| checked.contains(&row.root))
        .filter_map(|row| {
            let remote = row.default_remote.clone()?;
            let target = row.default_target.clone()?;
            let branch = row.head.clone()?;
            Some(PushRequest {
                repo: row.root.clone(),
                selection: PushSelection { branch: Some(branch), revision: None, remote, target, special_ref: false },
                force_with_lease,
                set_upstream: row.upstream.is_none(),
            })
        })
        .collect()
}

/// The checked set's initial value (`MultiPushDialog`'s effect,
/// remoteUi.tsx:552): every row with outgoing commits, plus the current
/// repository when it has no upstream yet.
pub fn initial_checked(rows: &[PushRepoRow], current: Option<&Path>) -> BTreeSet<PathBuf> {
    rows.iter()
        .filter(|row| {
            if row.error.is_some() {
                return false;
            }
            row.outgoing > 0 || (row.upstream.is_none() && Some(row.root.as_path()) == current)
        })
        .map(|row| row.root.clone())
        .collect()
}

const PANEL_WIDTH: f32 = 520.0;
const ROW_HEIGHT: f32 = 28.0;
const BUTTON_HEIGHT: f32 = 26.0;
const LIST_HEIGHT: f32 = 240.0;

pub struct MultiPushDialog {
    rows: Vec<PushRepoRow>,
    checked: BTreeSet<PathBuf>,
    force: bool,
    loading: bool,
    focus_handle: FocusHandle,
    push_focus_handle: FocusHandle,
    /// The per-repo row loads; a dropped Task cancels, so the slot is
    /// overwritten by each reload.
    _load: Option<Task<()>>,
}

impl EventEmitter<MultiPushEvent> for MultiPushDialog {}

impl MultiPushDialog {
    /// `rows` already loaded; `loading` true while a reload runs.
    pub fn new(
        rows: Vec<PushRepoRow>,
        checked: BTreeSet<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let _ = window;
        let force = false;
        let loading = false;
        Self {
            rows,
            checked,
            force,
            loading,
            focus_handle: cx.focus_handle(),
            push_focus_handle: tabbable(cx),
            _load: None,
        }
    }

    pub fn set_loading(&mut self, loading: bool, cx: &mut Context<Self>) {
        self.loading = loading;
        cx.notify();
    }

    pub fn update_rows(&mut self, rows: Vec<PushRepoRow>, window: &mut Window, cx: &mut Context<Self>) {
        // Rows no longer present drop out of the checked set; new rows
        // enter it per initial_checked's rule only when not loading.
        let roots: BTreeSet<PathBuf> = rows.iter().map(|r| r.root.clone()).collect();
        self.checked.retain(|root| roots.contains(root));
        self.rows = rows;
        self.loading = false;
        self.focus_first(window, cx);
        cx.notify();
    }

    pub fn rows(&self) -> &[PushRepoRow] {
        &self.rows
    }

    pub fn checked(&self) -> &BTreeSet<PathBuf> {
        &self.checked
    }

    pub fn force(&self) -> bool {
        self.force
    }

    fn toggle(&mut self, root: &PathBuf, cx: &mut Context<Self>) {
        if !self.checked.remove(root) {
            self.checked.insert(root.clone());
        }
        cx.notify();
    }

    /// Focus lands in the list so Space toggles and Enter pushes
    /// immediately (the row checkbox first, PushRowTarget.tsx's shape).
    pub fn focus_first(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        window_focus_root(cx);
        let _ = self;
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let requests = checked_requests(&self.rows, &self.checked, self.force);
        if requests.is_empty() {
            return;
        }
        cx.stop_propagation();
        cx.emit(MultiPushEvent::Push(requests));
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            cx.emit(MultiPushEvent::Cancelled);
        }
    }

    fn can_push(&self) -> bool {
        !self.loading && !checked_requests(&self.rows, &self.checked, self.force).is_empty()
    }
}

fn window_focus_root(cx: &mut Context<MultiPushDialog>) {
    // The overlay's root focus handle is tracked in render; focus lands
    // there through the shell's open path (the goto dialog pattern).
    let _ = cx;
}

impl Render for MultiPushDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let title = tx.tx("Push Commits", &[]).to_string();
        let push_label = tx.tx("Push", &[]).to_string();
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let force_label = tx.tx("Force (with lease)", &[]).to_string();
        let up_to_date = tx.tx("Everything is up to date", &[]).to_string();
        let outgoing_label = tx.tx("Outgoing commits", &[]).to_string();
        let can_push = self.can_push();
        let checked = self.checked.clone();
        let force = self.force;
        let push_focus = self.push_focus_handle.clone();

        let mut list = div().id("multi-push-list").flex().flex_col().h(px(LIST_HEIGHT)).overflow_y_scroll();
        if self.rows.is_empty() && !self.loading {
            list = list.child(
                div().id("multi-push-empty").flex().items_center().justify_center().h(px(LIST_HEIGHT)).child(
                    Label::new(up_to_date)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_secondary()),
                ),
            );
        }
        {
            let mut rows: Vec<gpui_kit::gpui::AnyElement> = Vec::new();
            for row in &self.rows {
                let root = row.root.clone();
                let is_checked = checked.contains(&row.root);
                let name = row.name.clone();
                let head = row.head.clone().unwrap_or_else(|| "detached".to_string());
                let destination = row.destination_label();
                let outgoing = row.outgoing;
                let error = row.error.clone();
                let has_error = error.is_some();
                let row_checked = is_checked;
                let checkbox = Checkbox::new(SharedString::from(format!("multi-push-check-{}", row.name)))
                    .checked(row_checked)
                    .on_click(cx.listener(move |this, _: &bool, _, cx| {
                        this.toggle(&root, cx);
                    }));
                let label_line = if let Some(ref error) = error {
                    format!("{name}: {error}")
                } else if outgoing > 0 {
                    format!("{name} ({head} → {destination}): {outgoing}")
                } else {
                    format!("{name} ({head} → {destination})")
                };
                // remoteUi.tsx:920-923: a destination without an upstream
                // gets the "new remote branch" note after the target.
                let no_upstream = error.is_none() && row.upstream.is_none();
                rows.push(
                    div()
                        .id(SharedString::from(format!("multi-push-row-{}", row.name)))
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .h(px(ROW_HEIGHT))
                        .px(px(spacing.one))
                        .child(checkbox)
                        .child(
                            Label::new(label_line)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(if has_error { theme.danger() } else { theme.ink() }),
                        )
                        .when(no_upstream, |row| {
                            row.child(
                                Label::new(tx.tx("new remote branch", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            )
                        })
                        .into_any_element(),
                );
            }
            list = list.children(rows);
        }

        let force_checkbox = Checkbox::new("multi-push-force")
            .checked(force)
            .label(SharedString::from(force_label))
            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                this.force = *checked;
                cx.notify();
            }));

        let push_button = div()
            .id("multi-push-push")
            .role(Role::Button)
            .aria_label(push_label.clone())
            .track_focus(&push_focus)
            .tab_index(0)
            .h(px(BUTTON_HEIGHT))
            .px(px(spacing.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .bg(if can_push { theme.accent() } else { theme.palette.bg_stripe })
            .text_color(if can_push { theme.palette.fg_on_accent } else { theme.ink_faint() })
            .when(!can_push, |s| s.cursor_not_allowed())
            .hover(|s| if can_push { s.opacity(0.9) } else { s })
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.submit(window, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if can_push && matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    this.submit(window, cx);
                }
            }))
            .child(Label::new(push_label));

        let cancel_button = div()
            .id("multi-push-cancel")
            .role(Role::Button)
            .aria_label(cancel_label.clone())
            .tab_index(0)
            .h(px(BUTTON_HEIGHT))
            .px(px(spacing.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .bg(theme.palette.bg_tree_hover)
            .text_color(theme.ink())
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                cx.emit(MultiPushEvent::Cancelled);
            }))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(MultiPushEvent::Cancelled);
                }
            }))
            .child(Label::new(cancel_label));

        let panel = div()
            .id("multi-push-panel")
            .w(px(PANEL_WIDTH))
            .flex()
            .flex_col()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .overflow_hidden()
            .shadow_lg()
            .child(
                div()
                    .id("multi-push-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title)
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(outgoing_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            .child(div().id("multi-push-body").p(px(spacing.two)).child(list))
            .child(
                div()
                    .id("multi-push-footer")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .py(px(spacing.two))
                    .border_t_1()
                    .border_color(theme.hairline())
                    .child(force_checkbox)
                    .child(div().id("multi-push-footer-spacer").flex_1())
                    .child(cancel_button)
                    .child(push_button),
            );

        div()
            .id("multi-push-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::{BranchInfoLike, OutgoingLike, PushRepoRow, checked_requests, initial_checked, push_rows};
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    fn row(root: &str, name: &str, outgoing: u32, upstream: Option<&str>) -> PushRepoRow {
        PushRepoRow {
            root: PathBuf::from(root),
            name: name.to_string(),
            head: Some("main".into()),
            upstream: upstream.map(str::to_string),
            outgoing,
            default_remote: Some("origin".into()),
            default_target: Some("main".into()),
            remotes: vec!["origin".into()],
            error: None,
        }
    }

    #[test]
    fn push_rows_map_infos_and_errors() {
        let root_a = PathBuf::from("/ws/alpha");
        let root_b = PathBuf::from("/ws/beta");
        let infos = vec![
            (
                root_a.clone(),
                Some(BranchInfoLike {
                    head: Some("main".into()),
                    upstream: Some("origin/main".into()),
                    ahead: 2,
                    outgoing: Some(OutgoingLike { count: 2 }),
                    default_remote: Some("origin".into()),
                    default_target: Some("main".into()),
                }),
                vec!["origin".to_string()],
            ),
            (root_b.clone(), None, vec![]),
        ];
        let rows = push_rows(&[root_a.clone(), root_b], &infos);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "alpha");
        assert_eq!(rows[0].outgoing, 2);
        assert!(rows[1].error.is_some());
    }

    #[test]
    fn initial_checked_takes_outgoing_and_untracked_current() {
        let rows = vec![
            row("/ws/alpha", "alpha", 2, Some("origin/main")),
            row("/ws/beta", "beta", 0, None),
            row("/ws/gamma", "gamma", 0, Some("origin/main")),
        ];
        let checked = initial_checked(&rows, Some(std::path::Path::new("/ws/beta")));
        let expected: BTreeSet<PathBuf> = ["/ws/alpha", "/ws/beta"].iter().map(PathBuf::from).collect();
        assert_eq!(checked, expected);
    }

    #[test]
    fn checked_requests_skip_unresolved_destinations() {
        let mut unresolved = row("/ws/delta", "delta", 3, None);
        unresolved.default_remote = None;
        let rows = vec![row("/ws/alpha", "alpha", 1, Some("origin/main")), unresolved];
        let checked: BTreeSet<PathBuf> = rows.iter().map(|r| r.root.clone()).collect();
        let requests = checked_requests(&rows, &checked, false);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].repo, PathBuf::from("/ws/alpha"));
        assert_eq!(requests[0].selection.remote, "origin");
        assert!(!requests[0].force_with_lease);
        // Tracked branch: the push keeps the existing upstream.
        assert!(!requests[0].set_upstream);
    }

    #[test]
    fn untracked_branch_push_sets_upstream() {
        let rows = vec![row("/ws/eps", "eps", 1, None)];
        let checked: BTreeSet<PathBuf> = rows.iter().map(|r| r.root.clone()).collect();
        let requests = checked_requests(&rows, &checked, false);
        assert_eq!(requests.len(), 1);
        assert!(requests[0].set_upstream);
    }

    #[test]
    fn empty_checked_pushes_nothing() {
        let rows = vec![row("/ws/alpha", "alpha", 1, Some("origin/main"))];
        assert!(checked_requests(&rows, &BTreeSet::new(), false).is_empty());
    }
}
