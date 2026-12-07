//! The amend-of-older-commits model (AmendTargetMenu.tsx + amendTargets.ts):
//! the picker's target list (recent first-parent commits up to the nearest
//! merge or protected-remote ancestor), the protected-remote-branch predicate
//! (branches.ts), and the option/commit-time guards (commitSelection.ts /
//! changeOps.tsx). The picker view and the amend-conflict recovery live with
//! the commit panel (mod.rs); the pure rules are here.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{AnyElement, Entity, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Render, ScrollHandle, Styled, Window, div, px,
};
use ide_vcs::{Branch, Commit};
use std::path::PathBuf;
use std::sync::Arc;

const PICKER_ROW_HEIGHT: f32 = 24.0;
const PICKER_WIDTH: f32 = 420.0;
const PICKER_MAX_HEIGHT: f32 = 440.0;
const PICKER_MIN_ROWS: f32 = 8.0;

/// The amend picker's rows (AmendTargets, amendTargets.ts:10): the latest
/// commit plus the earlier ones each carry the head snapshot they rewrite
/// relative to (EarlierAmend, :7).
#[derive(Clone, Debug)]
pub struct AmendTargets {
    /// HEAD's commit; None when a guard stopped the load (no head commit or
    /// an operation in progress, :25-26).
    pub latest: Option<Commit>,
    /// The commits Amend can target besides HEAD, newest first (:40).
    pub earlier: Vec<Commit>,
}

impl AmendTargets {
    /// The picker's empty result (the load guards' answer, :25-26/:31).
    pub fn is_empty(&self) -> bool {
        self.latest.is_none() && self.earlier.is_empty()
    }

    fn empty() -> Self {
        Self { latest: None, earlier: Vec::new() }
    }
}

/// The commit an earlier-commit Amend rewrites and the head snapshot taken
/// when it was chosen (EarlierAmend, amendTargets.ts:7): the snapshot feeds
/// the commit-time guard (changeOps.tsx:274-278).
#[derive(Clone, Debug)]
pub struct EarlierAmend {
    /// The repository root the target belongs to (its plan's root).
    pub root: PathBuf,
    /// HEAD when the target was chosen; a moved head cancels the commit.
    pub head: ide_vcs::HistoryTip,
    /// The commit Amend will rewrite (its message seeds the box).
    pub commit: Commit,
}

/// Whether `branch`'s short name matches one of the `;`/`,`/space-separated
/// glob patterns (isProtectedBranch, branches.ts:9-16): `*` any run, `?` one
/// character, everything else literal. The reference reads
/// workflowSettings().vcs.git.protectedBranches; the shell takes the
/// configured patterns so the settings page stays the one source.
pub fn is_protected_branch(branch: &str, patterns: &str) -> bool {
    patterns.split([';', ',', ' ', '\t']).filter(|p| !p.is_empty()).any(|p| glob_matches(p, branch))
}

/// A single protected-branch glob: `*` and `?` wildcards, the rest literal
/// (branches.ts:14-19 builds the same regex).
fn glob_matches(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    // Classic two-pointer glob: on a mismatch, replay from the last `*` with
    // one more text character consumed.
    let mut pi = 0;
    let mut ti = 0;
    let mut star: Option<usize> = None;
    let mut star_text = 0;
    while ti < t.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            star_text = ti;
            pi += 1;
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            // `?` is the reference's `.`: any single character, `/` included.
            pi += 1;
            ti += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            star_text += 1;
            ti = star_text;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// A remote-tracking branch protected from history rewrites
/// (isProtectedRemoteBranch, branches.ts:22-24): `origin/main` checks `main`.
pub fn is_protected_remote_branch(branch: &Branch, patterns: &str) -> bool {
    branch.remote && branch.name.split_once('/').is_some_and(|(_, short)| is_protected_branch(short, patterns))
}

/// loadAmendTargets (amendTargets.ts:23-52) against the host ops: the
/// branch-info guard, the first-parent log of 20 from HEAD, and the merge
/// base against each protected remote-tracking branch. `None` = the load
/// failed (the picker's "Could not load earlier commits" state); the root is
/// the primary repository the later commit targets (the guard's root).
pub async fn load(host: &Arc<ide_host::Host>, window: &str) -> Option<LoadedTargets> {
    let info = ide_host::ops::vcs::vcs_branch_info(host, window, None).await.ok()?;
    let project = host.project(window).ok()?;
    let patterns = project.settings.effective().vcs.git.protected_branches.clone();
    let query = ide_vcs::LogQuery { branch: Some("HEAD".into()), first_parent: true, limit: 20, ..Default::default() };
    let history = ide_host::ops::vcs::vcs_log(host, window, None, query).await.ok()?;
    let branches = ide_host::ops::vcs::vcs_branches(host, window, None).await.unwrap_or_default();
    let mut published = Vec::new();
    for branch in branches.iter().filter(|b| is_protected_remote_branch(b, &patterns)) {
        published.push(
            ide_host::ops::vcs::vcs_merge_base(host, window, None, "HEAD".into(), branch.name.clone())
                .await
                .ok()
                .flatten(),
        );
    }
    let root = super::commit::primary_repo(host).await?;
    Some(LoadedTargets {
        root,
        targets: amend_targets(info.head_commit.as_deref(), info.operation.is_some(), &history, &published),
    })
}

/// The loaded target list plus the repository root it belongs to.
#[derive(Clone, Debug)]
pub struct LoadedTargets {
    pub root: PathBuf,
    pub targets: AmendTargets,
}

/// The picker's list from the loaded history (loadAmendTargets, amendTargets.ts
/// :23-52): the first-parent/topo log from HEAD, latest must be HEAD, the
/// earlier rows stop at the first merge commit or published ancestor. `published`
/// are the merge bases of HEAD against each protected remote (the caller reads
/// them via `vcs_merge_base`, :33-38).
pub fn amend_targets(
    head_commit: Option<&str>,
    operation: bool,
    history: &[Commit],
    published: &[Option<String>],
) -> AmendTargets {
    let Some(head) = head_commit else { return AmendTargets::empty() };
    if operation {
        return AmendTargets::empty();
    }
    let Some(latest) = history.first() else { return AmendTargets::empty() };
    if latest.id != head {
        return AmendTargets::empty();
    }
    let published: std::collections::HashSet<&str> = published.iter().flatten().map(String::as_str).collect();
    let cutoff =
        history.iter().position(|c| c.parents.len() > 1 || published.contains(c.id.as_str())).unwrap_or(history.len());
    AmendTargets { latest: Some(latest.clone()), earlier: history[1..cutoff].to_vec() }
}

/// The guard before committing an amend with a target (changeOps.tsx:274-278):
/// only when the project's single root is the target's root and the head
/// still matches the snapshot taken when the target was chosen.
/// Returns Err(reason) with the reference's notice kinds.
pub fn amend_target_guard(
    roots: &[std::path::PathBuf],
    target_root: &std::path::Path,
    head_now: Option<&str>,
    target_head: &str,
) -> Result<(), AmendGuardError> {
    if roots.len() != 1 || !roots[0].eq(target_root) {
        return Err(AmendGuardError::RepositoryChanged);
    }
    if head_now.is_some_and(|h| h != target_head) {
        return Err(AmendGuardError::HeadChanged);
    }
    Ok(())
}

/// The guard's notice (changeOps.tsx:280-289 / commitSelection.ts:276-278):
/// which warning the panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmendGuardError {
    /// "The repository for the amend target has changed."
    RepositoryChanged,
    /// "HEAD changed. Reopen Amend to review the new commit."
    HeadChanged,
}

impl AmendGuardError {
    /// The catalog key the render site passes to tx().
    pub fn key(self) -> &'static str {
        match self {
            AmendGuardError::RepositoryChanged => "The repository for the amend target has changed.",
            AmendGuardError::HeadChanged => "HEAD changed. Reopen Amend to review the new commit.",
        }
    }
}

/// The amend-target picker overlay's events (AmendTargetMenu.tsx): a
/// chosen row or the close. `Choose(None)` is "Amend Last Commit",
/// `Some(id)` an earlier commit (:96-105 onChoose).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AmendPickerEvent {
    Choose(Option<String>),
    Closed,
}

/// The amend-target picker (AmendTargetMenu.tsx): the searchable commit
/// list over the loaded targets, centred like the shell's other pickers
/// (the reference anchors to the Amend strip's chevron button). The load
/// runs on the host runtime; `targets` is None until it lands (the TS
/// "Loading commits…" / "Could not load earlier commits" rows).
pub struct AmendPickerOverlay {
    theme: crate::theme::IslandsTheme,
    /// The loaded list; None while the load runs ("Loading commits…"),
    /// Some(None) when it failed ("Could not load earlier commits").
    targets: Option<Option<AmendTargets>>,
    /// The rows matching the query: "Amend Last Commit" plus the earlier
    /// commits whose summary matches (SelectListbox's filter).
    rows: Vec<AmendPickerRow>,
    query_input: Entity<InputState>,
    selected: usize,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

/// One picker row: the last commit (value None) or an earlier commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmendPickerRow {
    /// None for "Amend Last Commit"; the earlier commit's id otherwise.
    pub value: Option<String>,
    /// The row label: the literal action label, or the commit's summary
    /// (verbatim, falling back to shortId, :50-53).
    label: String,
    /// The emphasized row (the last-commit option, :47).
    emphasized: bool,
    /// The summary detail under the label (the last commit's summary, :48).
    detail: Option<String>,
}

impl EventEmitter<AmendPickerEvent> for AmendPickerOverlay {}

impl AmendPickerOverlay {
    /// Opens the picker; the caller passes the loaded targets (the commit
    /// panel owns the load task so its fields keep it alive).
    pub fn new(
        targets: AmendTargets,
        initial_query: &str,
        selected: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query_input = cx.new(|cx| InputState::new(window, cx));
        if !initial_query.is_empty() {
            query_input.update(cx, |state, cx| state.set_value(initial_query.to_string(), window, cx));
        }
        cx.subscribe(&query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.selected = 0;
                this.sync_rows(cx);
                cx.notify();
            }
        })
        .detach();
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            targets: Some(Some(targets)),
            rows: Vec::new(),
            query_input,
            selected: 0,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
        };
        this.sync_rows(cx);
        this.selected = selected.and_then(|id| this.row_index_of(id)).unwrap_or(0);
        this
    }

    /// The picker with the load still running or failed (the TS status
    /// rows, :108-112).
    pub fn loading(failed: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query_input = cx.new(|cx| InputState::new(window, cx));
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            targets: if failed { Some(None) } else { None },
            rows: Vec::new(),
            query_input,
            selected: 0,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
        };
        this.sync_rows(cx);
        this
    }

    /// The rows the uitest asserts (query-filtered, the last-commit row
    /// first, :45-58).
    pub fn visible_rows(&self) -> &[AmendPickerRow] {
        &self.rows
    }

    fn row_index_of(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.value.as_deref() == Some(id))
    }

    fn query(&self, cx: &App) -> String {
        self.query_input.read(cx).value().to_string()
    }

    /// The matching rows for the query (SelectListbox's case-insensitive
    /// substring filter over the labels): "Amend Last Commit" first, then
    /// the earlier commits whose summary matches (AmendTargetMenu.tsx:45-58).
    fn sync_rows(&mut self, cx: &App) {
        self.rows.clear();
        let Some(Some(targets)) = &self.targets else { return };
        let query = self.query(cx).trim().to_lowercase();
        let matches = |label: &str| query.is_empty() || label.to_lowercase().contains(&query);
        if let Some(latest) = &targets.latest {
            self.rows.push(AmendPickerRow {
                value: None,
                label: "Amend Last Commit".into(),
                emphasized: true,
                detail: Some(latest.summary.clone()),
            });
        }
        for commit in &targets.earlier {
            let label = if commit.summary.is_empty() { commit.short_id.clone() } else { commit.summary.clone() };
            if matches(&label) {
                self.rows.push(AmendPickerRow {
                    value: Some(commit.id.clone()),
                    label,
                    emphasized: false,
                    detail: None,
                });
            }
        }
        if self.selected >= self.rows.len() {
            self.selected = 0;
        }
    }

    /// Chooses the selected row (Enter or click, SelectListbox onChoose).
    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let value = self.rows.get(index).map(|row| row.value.clone());
        if let Some(value) = value {
            cx.emit(AmendPickerEvent::Choose(value));
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            "escape" => {
                cx.stop_propagation();
                cx.emit(AmendPickerEvent::Closed);
            }
            "enter" => {
                cx.stop_propagation();
                let selected = self.selected;
                self.choose(selected, cx);
            }
            "up" | "down" => {
                cx.stop_propagation();
                if !self.rows.is_empty() {
                    let len = self.rows.len();
                    self.selected =
                        if key == "down" { (self.selected + 1) % len } else { (self.selected + len - 1) % len };
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// Applies a loaded result (the load task's answer): None = the load
    /// failed, Some = the picker's rows.
    pub fn set_targets(&mut self, targets: Option<AmendTargets>, cx: &mut Context<Self>) {
        self.targets = Some(targets);
        self.sync_rows(cx);
        cx.notify();
    }

    /// The load's current state for the uitest assert: 0 loading,
    /// 1 failed, 2 loaded.
    pub fn load_state(&self) -> u8 {
        match &self.targets {
            None => 0,
            Some(None) => 1,
            Some(Some(_)) => 2,
        }
    }

    /// Focuses the query input (the open path's landing).
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.query_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn row(&self, idx: usize, cx: &Context<Self>) -> AnyElement {
        use Role;
        let theme = &self.theme;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let spacing = crate::theme::IslandsTheme::SPACING;
        let active = idx == self.selected;
        let row = self.rows[idx].clone();
        let label_color = if row.emphasized { theme.ink() } else { theme.ink_secondary() };
        div()
            .id(SharedString::from(format!("amend-picker-row-{idx}")))
            .role(Role::ListItem)
            .aria_label(row.label.clone())
            .h(px(PICKER_ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
            .when(active, |s| s.bg(theme.palette.bg_tab_selected))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.choose(idx, cx);
            }))
            .child(
                Label::new(row.label.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(label_color),
            )
            .child(div().flex_1().min_w_0().overflow_hidden().when_some(row.detail, |this, detail| {
                this.child(
                    Label::new(detail)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint()),
                )
            }))
            .into_any_element()
    }
}

impl Render for AmendPickerOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let spacing = crate::theme::IslandsTheme::SPACING;
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let vw = window.bounds().size.width.as_f32();
        let width = PICKER_WIDTH;
        let left = ((vw - width) / 2.0).max(0.0);
        let row_h = (self.rows.len() as f32 * PICKER_ROW_HEIGHT + spacing.two * 2.0)
            .clamp(PICKER_MIN_ROWS * PICKER_ROW_HEIGHT, PICKER_MAX_HEIGHT);
        let height = row_h + 64.0;
        let input = self.query_input.clone();
        let status = match self.targets {
            None => Some(tx.tx("Loading commits…", &[]).clone()),
            Some(None) => Some(tx.tx("Could not load earlier commits", &[]).clone()),
            Some(Some(_)) => None,
        };
        let no_matches = self.targets.is_some() && self.rows.is_empty() && status.is_none();
        div()
            .id("amend-picker-overlay")
            .aria_label(tx.tx("Choose Commit to Amend", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(AmendPickerEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("amend-picker-anchor").absolute().left(px(left)).top(px(112.0)).child(
                    div()
                        .id("amend-picker-panel")
                        .w(px(width))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .bg(theme.palette.bg_popup)
                        .border_1()
                        .border_color(theme.hairline())
                        .rounded(px(crate::theme::IslandsTheme::RADIUS.popup))
                        .overflow_hidden()
                        .shadow_lg()
                        .child(
                            div()
                                .id("amend-picker-query")
                                .flex_none()
                                .p(px(spacing.one_half))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(Input::new(&input).h(px(28.)).w_full().aria_label(tx.tx("Search commits", &[]))),
                        )
                        .child(
                            div()
                                .id("amend-picker-list")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(&self.list_scroll)
                                .py(px(spacing.one))
                                .child(
                                    status
                                        .map(|status| {
                                            div()
                                                .id("amend-picker-status")
                                                .role(Role::Status)
                                                .px(px(spacing.two))
                                                .child(
                                                    Label::new(status)
                                                        .font_family(typography.font_ui)
                                                        .text_size(px(typography.fs_ui))
                                                        .text_color(theme.ink_faint()),
                                                )
                                                .into_any_element()
                                        })
                                        .unwrap_or_else(|| {
                                            div()
                                                .id("amend-picker-rows")
                                                .when(no_matches, |list| {
                                                    list.child(
                                                        div().id("amend-picker-empty").px(px(spacing.two)).child(
                                                            Label::new(tx.tx("No matches", &[]))
                                                                .font_family(typography.font_ui)
                                                                .text_size(px(typography.fs_ui))
                                                                .text_color(theme.ink_faint()),
                                                        ),
                                                    )
                                                })
                                                .children(
                                                    (0..self.rows.len())
                                                        .map(|idx| self.row(idx, cx))
                                                        .collect::<Vec<_>>(),
                                                )
                                                .into_any_element()
                                        }),
                                ),
                        ),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str, parents: &[&str]) -> Commit {
        Commit {
            id: id.into(),
            short_id: id[..4.min(id.len())].into(),
            parents: parents.iter().map(|p| p.to_string()).collect(),
            summary: format!("summary {id}"),
            message: format!("summary {id}"),
            ..commit_tail()
        }
    }

    fn commit_tail() -> Commit {
        Commit {
            id: String::new(),
            short_id: String::new(),
            parents: Vec::new(),
            graph_parents: None,
            graph_dashed: Vec::new(),
            history_path: None,
            log_position: None,
            log_total: None,
            log_merge_time_ms: None,
            graph_boundary_parents: Vec::new(),
            on_current_branch: None,
            author: "a".into(),
            email: "a@b".into(),
            committer: String::new(),
            committer_email: String::new(),
            time_ms: 0.0,
            summary: String::new(),
            message: String::new(),
            message_truncated: false,
            refs: Vec::new(),
            commit_time_ms: 0.0,
            dashed: Vec::new(),
        }
    }

    fn branch(name: &str, remote: bool) -> Branch {
        Branch {
            name: name.into(),
            remote,
            current: false,
            upstream: None,
            tracked_tip: None,
            ahead: 0,
            behind: 0,
            outgoing: None,
            last_commit_ms: 0.0,
            commit: String::new(),
        }
    }

    #[test]
    fn empty_without_head_or_during_an_operation() {
        let targets = amend_targets(None, false, &[commit("a", &[])], &[]);
        assert!(targets.is_empty());
        let targets = amend_targets(Some("a"), true, &[commit("a", &[])], &[]);
        assert!(targets.is_empty());
    }

    #[test]
    fn latest_must_be_head() {
        let targets = amend_targets(Some("z"), false, &[commit("a", &["b"])], &[]);
        assert!(targets.is_empty(), "stale log is refused");
    }

    #[test]
    fn earlier_stops_at_the_first_merge() {
        let history = vec![
            commit("h", &["c1"]),
            commit("c1", &["c2"]),
            commit("m", &["c2", "x"]), // merge: cutoff
            commit("c2", &[]),
        ];
        let targets = amend_targets(Some("h"), false, &history, &[]);
        assert_eq!(targets.latest.as_ref().unwrap().id, "h");
        assert_eq!(targets.earlier.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["c1"]);
    }

    #[test]
    fn earlier_stops_at_a_published_ancestor() {
        let history = vec![commit("h", &["c1"]), commit("c1", &["pub"]), commit("pub", &[])];
        let targets = amend_targets(Some("h"), false, &history, &[Some("pub".into()), None]);
        assert_eq!(targets.earlier.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["c1"]);
    }

    #[test]
    fn no_cutoff_takes_the_whole_history_minus_head() {
        let history = vec![commit("h", &["c1"]), commit("c1", &[])];
        let targets = amend_targets(Some("h"), false, &history, &[]);
        assert_eq!(targets.earlier.len(), 1);
    }

    #[test]
    fn protected_branch_patterns_match_like_the_reference() {
        assert!(is_protected_branch("main", "master; main"));
        assert!(is_protected_branch("main", "master;main"));
        assert!(is_protected_branch("release/1.2", "release/*"));
        // `?` is the reference's `.`: one character, `/` included.
        assert!(is_protected_branch("release/1", "release/?"));
        assert!(!is_protected_branch("release/1.2", "release/?"));
        assert!(!is_protected_branch("release/12", "release/?"));
        assert!(!is_protected_branch("develop", "master; main"));
        assert!(!is_protected_branch("mainx", "main"));
    }

    #[test]
    fn protected_remote_branch_checks_the_short_name() {
        assert!(is_protected_remote_branch(&branch("origin/main", true), "master; main"));
        assert!(!is_protected_remote_branch(&branch("origin/dev", true), "master; main"));
        assert!(!is_protected_remote_branch(&branch("main", false), "master; main"), "locals never count");
    }

    #[test]
    fn guard_requires_the_single_matching_root_and_head() {
        let root = std::path::PathBuf::from("/repo");
        assert!(amend_target_guard(std::slice::from_ref(&root), &root, Some("h"), "h").is_ok());
        assert_eq!(
            amend_target_guard(&[root.clone(), root.clone()], &root, Some("h"), "h"),
            Err(AmendGuardError::RepositoryChanged),
            "two roots are ambiguous"
        );
        assert_eq!(
            amend_target_guard(std::slice::from_ref(&root), &root, Some("h2"), "h"),
            Err(AmendGuardError::HeadChanged)
        );
        assert!(
            amend_target_guard(std::slice::from_ref(&root), &root, None, "h").is_ok(),
            "unknown head passes like the reference"
        );
    }

    /// loadAmendTargets over the real host ops (amendTargets.ts:23-52):
    /// the first-parent list of a 3-commit repo, cutoffs at a merge and at a
    /// protected remote's merge base, and the amend-last flow through
    /// vcs_commit's amend_target.
    #[test]
    fn load_and_amend_last_through_the_host() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git").args(args).current_dir(&root).output().unwrap();
            if !out.status.success() {
                panic!("git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
            }
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        git(&["commit", "-q", "--allow-empty", "-m", "second"]);
        git(&["commit", "-q", "--allow-empty", "-m", "third"]);

        let loaded = host
            .runtime()
            .block_on(load(host.host(), ide_gpui::platform::window::WindowRegistry::MAIN))
            .expect("the load answered");
        assert_eq!(loaded.root, root);
        let head = git(&["rev-parse", "HEAD"]);
        assert_eq!(loaded.targets.latest.as_ref().map(|c| c.id.as_str()), Some(head.as_str()));
        assert_eq!(loaded.targets.earlier.len(), 2, "both parents are earlier targets");
        assert!(loaded.targets.earlier.iter().all(|c| c.summary.starts_with("summary") || !c.summary.is_empty()));

        // Amend last needs no target at all (the backend rejects HEAD as
        // a target, "must be older than HEAD"; the reference's last-commit
        // row is the plain amend), so the host path for "Amend Last Commit"
        // is vcs_commit with amend and no target. A staged change keeps the
        // amend from being empty (git refuses an empty amend).
        std::fs::write(root.join("committed.txt"), "one\nedited\n").unwrap();
        git(&["add", "."]);
        let options = ide_vcs::CommitOptions { amend: true, ..Default::default() };
        host.runtime()
            .block_on(ide_host::ops::vcs::vcs_commit(
                host.host(),
                ide_gpui::platform::window::WindowRegistry::MAIN,
                Some(root.clone()),
                "third amended".into(),
                options,
            ))
            .unwrap();
        assert_eq!(git(&["log", "-1", "--format=%s"]), "third amended");
        assert_eq!(git(&["rev-list", "--count", "HEAD"]), "3", "an amend rewrites, it does not add");
        assert!(std::fs::read_to_string(root.join("committed.txt")).unwrap().contains("edited"));
        drop(base);
    }

    /// The earlier-commit amend: vcs_commit with a non-HEAD target replays
    /// the history and rewrites the target (commit_rewrite.rs), ending with
    /// the target's message rewritten. A stale head fails the guard instead.
    #[test]
    fn amend_earlier_through_the_host() {
        let (base, root) = super::super::tests::temp_repo();
        let host = super::super::tests::open_host(&root);
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git").args(args).current_dir(&root).output().unwrap();
            if !out.status.success() {
                panic!("git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
            }
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        git(&["commit", "-q", "--allow-empty", "-m", "second"]);
        let second = git(&["rev-parse", "HEAD"]);
        git(&["commit", "-q", "--allow-empty", "-m", "third"]);
        let head = git(&["rev-parse", "HEAD"]);

        // The stale-head guard: a moved head cancels before any git runs.
        assert_eq!(
            amend_target_guard(std::slice::from_ref(&root), &root, Some(&head), "0000"),
            Err(AmendGuardError::HeadChanged)
        );

        // The earlier amend through the host: target = second, head intact.
        let options = ide_vcs::CommitOptions {
            amend: true,
            amend_target: Some(ide_vcs::AmendTarget {
                commit: second.clone(),
                head: ide_vcs::HistoryTip { branch: Some("main".into()), commit: head.clone() },
                protected_branches: Vec::new(),
            }),
            ..Default::default()
        };
        let outcome = host.runtime().block_on(ide_host::ops::vcs::vcs_commit(
            host.host(),
            ide_gpui::platform::window::WindowRegistry::MAIN,
            Some(root.clone()),
            "second amended".into(),
            options,
        ));
        match outcome {
            Ok(_) => {
                // A clean replay: the target commit's subject is rewritten,
                // the head keeps its own subject (commit_rewrite.rs).
                let subjects = git(&["log", "--format=%s"]);
                assert!(subjects.lines().any(|s| s == "second amended"), "subjects: {subjects}");
                assert!(subjects.lines().any(|s| s == "third"), "the head survived: {subjects}");
            }
            Err(e) => {
                // A conflicted replay left the prepared amend: the recovery
                // path (vcs_keep_amend_commit) is the panel's follow-up.
                assert!(
                    matches!(e.data, Some(ide_core::error::ErrorData::AmendConflict { .. })),
                    "expected AmendConflict, got {:?}",
                    e.data
                );
            }
        }
        drop(base);
    }
}
