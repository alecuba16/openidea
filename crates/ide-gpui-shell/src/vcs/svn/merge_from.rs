//! Merge From…, IntelliJ's Quick Merge (svnMergeFrom.tsx): the branch
//! list, the merge variant, the revisions to merge, the check against
//! local changes, `svn_merge` and the notice. One entity, one view per
//! step, the svn dialogs' centred-card geometry.

use super::super::remote::{dialog_heading, i18n_catalog};
use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::AnyElement;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement, KeyDownEvent, ParentElement,
    Render, SharedString, Styled, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::svn as ops;
use ide_host::ops::vcs as vcs_ops;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

/// Quick Manual Select lists this many revisions at first (RECENT_BUNCH);
/// the pre-filter loads eligible pages of this size (ELIGIBLE_PAGE).
const RECENT_BUNCH: u32 = 100;
const ELIGIBLE_PAGE: u32 = 200;

/// One revision row of the Choose Revision list (MergeRevision,
/// svnMergeFrom.tsx:38-45).
#[derive(Clone, Debug, PartialEq)]
pub struct MergeFromRevision {
    pub revision: u64,
    pub author: String,
    pub time_ms: f64,
    pub message: String,
}

impl MergeFromRevision {
    fn of_commit(c: &ide_vcs::Commit) -> Self {
        Self {
            revision: c.id.trim_start_matches('r').parse().unwrap_or(0),
            author: c.author.clone(),
            time_ms: c.time_ms,
            message: c.message.clone(),
        }
    }
}

/// Which step the flow shows, one at a time (merge.rs rule).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeFromView {
    /// `SelectBranchPopup`: trunk, each branch location, Configure Branches….
    Branch,
    /// `selectMergeVariant`.
    Variant,
    /// `ToBeMergedDialog`.
    Revisions,
    /// `selectLocalChangesAction`.
    LocalChanges,
    /// `showIntersectedLocalPaths`.
    Intersection,
}

impl MergeFromView {
    /// expect_svn_view numbering continues after the svn dialogs: 12
    /// branch, 13 variant, 14 revisions, 15 local changes, 16 intersection.
    pub fn number(self) -> usize {
        match self {
            MergeFromView::Branch => 12,
            MergeFromView::Variant => 13,
            MergeFromView::Revisions => 14,
            MergeFromView::LocalChanges => 15,
            MergeFromView::Intersection => 16,
        }
    }
}

/// What the flow tells the shell (SvnEvent's shape).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MergeFromEvent {
    Done {
        title: String,
    },
    Conflicts {
        title: String,
    },
    Failed {
        title: String,
        message: String,
    },
    /// The switched-paths confirm (svnMergeFrom.tsx:135-138): the shell's
    /// prompt overlay answers; yes proceeds to the variant question.
    ConfirmSwitched,
    Closed,
}

impl EventEmitter<MergeFromEvent> for MergeFromDialog {}

impl Focusable for MergeFromDialog {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// The Quick Merge flow over the live `svn_merge` op.
pub struct MergeFromDialog {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    repo: Option<PathBuf>,
    view: MergeFromView,
    focus_handle: FocusHandle,
    _op: Option<Task<()>>,
    _load: Option<Task<()>>,

    layout: Option<ops::SvnBranchLayout>,
    /// The picked branch url and the flow's title (`Merge from <tail>`).
    branch: String,
    title: String,
    /// Select With Pre-Filter's list holds only the not merged revisions.
    pre_filter: bool,
    revisions: Vec<MergeFromRevision>,
    selected: HashSet<u64>,
    /// Quick Manual Select marks the merged ones once the eligible set
    /// has loaded; `None` while it loads (svnMergeFrom.tsx:280).
    eligible: Option<HashSet<u64>>,
    all_loaded: bool,

    /// `all`: the merge is not restricted to the picked revisions; the
    /// local-changes question swaps its message and buttons (svnMergeFrom.tsx:420-436).
    merge_all: bool,
    /// The local changes the merge can touch, sorted (svnMergeFrom.tsx:505).
    intersection: Vec<PathBuf>,

    busy: bool,
    error: Option<String>,
}

impl MergeFromDialog {
    /// startSvnMergeFrom (svnMergeFrom.tsx:55-67): load the layout, then
    /// the branch list.
    pub fn start(repo: Option<PathBuf>, host: Arc<ide_host::Host>, cx: &mut Context<Self>) -> Self {
        let mut this = Self::empty(repo, host, cx);
        this.load_layout(cx);
        this
    }

    fn empty(repo: Option<PathBuf>, host: Arc<ide_host::Host>, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            host,
            repo,
            view: MergeFromView::Branch,
            focus_handle: cx.focus_handle(),
            _op: None,
            _load: None,
            layout: None,
            branch: String::new(),
            title: String::new(),
            pre_filter: false,
            revisions: Vec::new(),
            selected: HashSet::new(),
            eligible: None,
            all_loaded: true,
            merge_all: true,
            intersection: Vec::new(),
            busy: false,
            error: None,
        }
    }

    /// The current step as a stable number for expect_svn_view.
    pub fn uitest_view(&self) -> usize {
        self.view.number()
    }

    /// The flow's current heading (the confirm dialog's title,
    /// svnMergeFrom.tsx:135).
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The overlay's Esc seam (uitest svn_cancel).
    pub fn uitest_cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(MergeFromEvent::Closed);
    }

    /// The layout's trunk and branch urls, in the branch list's order.
    pub fn branch_items(&self) -> Vec<(String, String)> {
        let Some(layout) = &self.layout else { return Vec::new() };
        let mut items = Vec::new();
        if let Some(trunk) = &layout.trunk_url {
            items.push((trunk.clone(), format!("{} (trunk)", url_tail(trunk))));
        }
        for location in &layout.branch_locations {
            items.push((location.clone(), format!("{}…", url_tail(location))));
        }
        items
    }

    /// mergeFrom (svnMergeFrom.tsx:120-145): the branch's source url and
    /// the self-merge refusal. A switched path inside the root asks the
    /// confirm (svnMergeFrom.tsx:131-138) before the variant question;
    /// the pre-1.5 format gate rides `svn_working_copy_info`'s formats.
    pub fn pick_branch(&mut self, branch: String, cx: &mut Context<Self>) {
        let Some(layout) = self.layout.clone() else { return };
        self.branch = branch.clone();
        let tail = url_tail(&branch);
        self.title = i18n::text_catalogs(cx).tx("Merge from {branch}", &[("branch", tail.as_str())]).to_string();
        let source = source_url_in(&layout, &branch);
        if merges_from_self(&source, &layout.current_url) {
            self.error = Some(i18n_catalog(cx, "Cannot merge from self"));
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let repo = self.repo.clone();
        self.busy = true;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let copies =
                ops::svn_working_copy_info(&host, WindowRegistry::MAIN, ide_core::RequestId::next(), repo.clone())
                    .await
                    .unwrap_or_default();
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                let root = this.repo.clone().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                // svnMergeFrom.tsx:131-132: a switched copy inside the root
                // (`root/...`), the root itself never counts.
                let inside = copies.iter().any(|c| {
                    c.is_switched
                        && !c.root.is_empty()
                        && c.root != root
                        && (c.root.starts_with(&format!("{root}/")) || c.root.starts_with(&format!("{root}\\")))
                });
                if inside {
                    cx.emit(MergeFromEvent::ConfirmSwitched);
                } else {
                    this.show_variant(cx);
                }
                cx.notify();
            });
        }));
    }

    /// The variant question after the switched-paths answer (the confirm's
    /// yes branch, svnMergeFrom.tsx:139-144).
    pub fn proceed_after_switched(&mut self, cx: &mut Context<Self>) {
        self.show_variant(cx);
    }

    fn show_variant(&mut self, cx: &mut Context<Self>) {
        self.view = MergeFromView::Variant;
        self.error = None;
        cx.notify();
    }

    /// askVariant's finish (svnMergeFrom.tsx:148-195): Merge All skips the
    /// revision dialog.
    pub fn pick_variant(&mut self, all: bool, cx: &mut Context<Self>) {
        self.merge_all = all;
        self.pre_filter = !all;
        if all {
            self.merge_and_commit(cx);
        } else {
            self.view = MergeFromView::Revisions;
            self.load_revisions(cx);
        }
        cx.notify();
    }

    /// Merge Selected / the pre-filter's Merge All (ToBeMergedDialog's
    /// buttons, svnMergeFrom.tsx:322-331).
    pub fn pick_revisions(&mut self, all: bool, cx: &mut Context<Self>) {
        self.merge_all = all;
        if all {
            self.selected.clear();
        }
        self.merge_and_commit(cx);
    }

    /// The local-changes answer (askLocalChanges, svnMergeFrom.tsx:419-456):
    /// Shelve Changes shelves silently then merges, Inspect Changes shows
    /// the intersection list, Continue Merge proceeds, Cancel closes.
    pub fn pick_local_changes(&mut self, choice: LocalChangesChoice, cx: &mut Context<Self>) {
        match choice {
            LocalChangesChoice::Shelve => self.shelve_and_merge(cx),
            LocalChangesChoice::Inspect => {
                self.view = MergeFromView::Intersection;
                cx.notify();
            }
            LocalChangesChoice::Proceed => self.merge_and_commit(cx),
            LocalChangesChoice::Cancel => cx.emit(MergeFromEvent::Closed),
        }
    }

    fn load_layout(&mut self, cx: &mut Context<Self>) {
        self.load_layout_inner(false, cx);
    }

    /// The branch list's Refresh (svnMergeFrom.tsx:106-113): reload the
    /// layout from the repository again; a failure notifies
    /// "Loading branches failed", the initial load's "Merge From failed"
    /// (svnMergeFrom.tsx:61-63).
    pub fn refresh_branches(&mut self, cx: &mut Context<Self>) {
        self.load_layout_inner(true, cx);
    }

    fn load_layout_inner(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let repo = self.repo.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_branch_layout(&host, WindowRegistry::MAIN, ide_core::RequestId::next(), repo).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                match result {
                    Ok(layout) => {
                        this.layout = Some(layout);
                        this.error = None;
                    }
                    Err(e) => {
                        if refresh {
                            let title = i18n_catalog(cx, "Loading branches failed").to_string();
                            cx.emit(MergeFromEvent::Failed { title, message: e.message.clone() });
                        } else {
                            let title = i18n_catalog(cx, "Merge From failed").to_string();
                            cx.emit(MergeFromEvent::Failed { title, message: e.message.clone() });
                        }
                        this.error = Some(e.message.clone());
                    }
                }
                cx.notify();
            });
        }));
    }

    /// The revision list's first load (ToBeMergedDialog's effect,
    /// svnMergeFrom.tsx:250-278): the pre-filter lists the eligible
    /// revisions, all ticked; Quick Manual Select lists the remote log
    /// and marks the merged ones once the eligible set has loaded.
    fn load_revisions(&mut self, cx: &mut Context<Self>) {
        let source = self.source();
        let repo = self.repo.clone();
        let host = self.host.clone();
        let pre_filter = self.pre_filter;
        self.busy = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let (revisions, eligible) = if pre_filter {
                let list = eligible_revisions(&host, repo, &source).await.unwrap_or_default();
                let set = list.iter().map(|r| r.revision).collect::<HashSet<_>>();
                (list, Some(set))
            } else {
                let log = ops::svn_remote_log(
                    &host,
                    WindowRegistry::MAIN,
                    ide_core::RequestId::next(),
                    source.clone(),
                    None,
                    Some(RECENT_BUNCH),
                )
                .await
                .unwrap_or_default()
                .iter()
                .map(MergeFromRevision::of_commit)
                .collect::<Vec<_>>();
                let eligible = eligible_revisions(&host, repo, &source)
                    .await
                    .map(|list| list.iter().map(|r| r.revision).collect::<HashSet<_>>())
                    .unwrap_or_default();
                (log, Some(eligible))
            };
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this.all_loaded = pre_filter || (revisions.len() as u32) < RECENT_BUNCH;
                this.selected = revisions.iter().map(|r| r.revision).collect();
                this.eligible = eligible;
                this.revisions = revisions;
                this.error = None;
                cx.notify();
            });
        }));
    }

    /// Load +100 / Load +500 (loadMore, svnMergeFrom.tsx:294-307).
    pub fn load_more(&mut self, count: u32, cx: &mut Context<Self>) {
        if self.busy || self.loading_more() {
            return;
        }
        let Some(oldest) = self.revisions.last().map(|r| r.revision) else { return };
        let source = self.source();
        let host = self.host.clone();
        self.busy = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_remote_log(
                &host,
                WindowRegistry::MAIN,
                ide_core::RequestId::next(),
                source,
                Some(oldest.saturating_sub(1).to_string()),
                Some(count),
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                match result {
                    Ok(more) => {
                        this.all_loaded = (more.len() as u32) < count
                            || more.last().map(|c| c.id.clone()).unwrap_or_else(|| "2".to_string()) == "1";
                        this.revisions.extend(more.iter().map(MergeFromRevision::of_commit));
                        this.error = None;
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// Select All / Unselect All (svnMergeFrom.tsx:335-341).
    pub fn select_all(&mut self, on: bool, cx: &mut Context<Self>) {
        self.selected = if on { self.revisions.iter().map(|r| r.revision).collect() } else { HashSet::new() };
        cx.notify();
    }

    pub fn loading_more(&self) -> bool {
        self.busy && self.view == MergeFromView::Revisions
    }

    /// The picked source url inside the chosen branch (sourceUrlIn).
    fn source(&self) -> String {
        match &self.layout {
            Some(layout) => source_url_in(layout, &self.branch),
            None => self.branch.clone(),
        }
    }

    /// Shelve Changes then merge (shelveSilently, shelf.tsx:160-178):
    /// one shelf of the intersecting files under the default name.
    fn shelve_and_merge(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let host = self.host.clone();
        let paths = self.intersection.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let shelved =
                vcs_ops::vcs_shelve(&host, WindowRegistry::MAIN, "Uncommitted changes".to_string(), paths).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                match shelved {
                    Ok(_) => {
                        this.intersection.clear();
                        this.merge_and_commit(cx);
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// mergeAndCommit (svnMergeFrom.tsx:484-559): the local-changes
    /// check first, then `svn_merge` and the notice. The intersection
    /// would come from `svn_source_revisions` (svnMergeFrom.tsx:502);
    /// wiring it here changes what Continue offers, so this lane only
    /// adds the op: a selected merge still offers Continue against all
    /// local changes of the repository (svnMergeFrom.tsx:502 with
    /// mergedPaths null); the merge itself is untouched.
    fn merge_and_commit(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if !self.merge_all && self.selected.is_empty() {
            self.error = Some(i18n_catalog(cx, "No revisions to merge"));
            cx.notify();
            return;
        }
        if self.branch.is_empty() {
            return;
        }
        let source = self.source();
        let repo = self.repo.clone();
        let host = self.host.clone();
        let mut picked = self.selected.iter().copied().collect::<Vec<u64>>();
        picked.sort_unstable();
        let merge_all = self.merge_all;
        self.busy = true;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let intersection = vcs_ops::vcs_status(&host, WindowRegistry::MAIN)
                .await
                .map(|status| local_change_paths(&status, repo.as_deref()))
                .unwrap_or_default();
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                if intersection.is_empty() {
                    this.run_merge(source, picked, merge_all, cx);
                } else {
                    this.intersection = intersection;
                    this.view = MergeFromView::LocalChanges;
                }
                cx.notify();
            });
        }));
    }

    /// The `svn_merge` call and its aftermath (svnMergeFrom.tsx:510-539):
    /// the conflicts warning, the up-to-date notice for a merge that
    /// changed nothing, else the merged notice. The Commit dialog with
    /// the generated message stays out: the port has no commit dialog to
    /// prefill (svnMergeFrom.tsx:549-559).
    fn run_merge(&mut self, source: String, picked: Vec<u64>, merge_all: bool, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let repo = self.repo.clone();
        let branch = url_tail(&self.branch);
        let revision_list = picked.iter().map(|r| r.to_string()).collect::<Vec<_>>().join(",");
        let branch_for_title = branch.clone();
        let revision_list_for_title = revision_list.clone();
        self.busy = true;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let options = ops::SvnMergeOptions {
                source_url: source,
                revisions: (!merge_all).then_some(revision_list),
                reintegrate: false,
                dry_run: false,
                record_only: false,
                ignore_ancestry: false,
                force: false,
                ignore_whitespace: None,
                depth: None,
            };
            let result = ops::svn_merge(
                &host,
                WindowRegistry::MAIN,
                repo,
                ide_core::RequestId::next(),
                options,
                ide_host::ops::Channel::new(|_| {}),
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                let t = i18n::text_catalogs(cx);
                match result {
                    Ok(res) if res.conflicted > 0 => {
                        let title = t.tx(
                            "Merge finished with {conflicted} conflicts",
                            &[("conflicted", res.conflicted.to_string().as_str())],
                        );
                        this.error = None;
                        cx.emit(MergeFromEvent::Conflicts { title: title.to_string() });
                    }
                    Ok(res) if res.updated + res.added + res.deleted > 0 => {
                        let title = t.tx("Merged from {trimmedSource}", &[("trimmedSource", branch.as_str())]);
                        this.error = None;
                        cx.emit(MergeFromEvent::Done { title: title.to_string() });
                    }
                    Ok(_) => {
                        let title = t.tx("Everything is up to date", &[]);
                        this.error = None;
                        cx.emit(MergeFromEvent::Done { title: title.to_string() });
                    }
                    Err(e) => {
                        // runOp's error title (ops.ts:109/126):
                        // the Merging description, " failed" after it.
                        let description = if merge_all {
                            t.tx("Merging all from {branch}", &[("branch", branch_for_title.as_str())])
                        } else {
                            t.tx(
                                "Merging r{revisionList} from {branch}",
                                &[
                                    ("revisionList", revision_list_for_title.as_str()),
                                    ("branch", branch_for_title.as_str()),
                                ],
                            )
                        };
                        let title = format!("{description} failed");
                        this.error = None;
                        cx.emit(MergeFromEvent::Failed { title, message: e.message.clone() });
                    }
                }
                cx.notify();
            });
        }));
    }
}

/// The local-changes dialog's answers (LocalChangesChoice,
/// svnMergeFrom.tsx:35).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalChangesChoice {
    Shelve,
    Inspect,
    Proceed,
    Cancel,
}

impl Render for MergeFromDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - super::core::PANEL_WIDTH) / 2.0).max(0.0);
        let (height, title, body) = self.view_body(cx);
        div()
            .id("svn-merge-from-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" && this._op.is_none() {
                    cx.stop_propagation();
                    cx.emit(MergeFromEvent::Closed);
                }
            }))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("svn-merge-from-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("svn-merge-from-panel")
                        .w(px(super::core::PANEL_WIDTH))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .bg(theme.island())
                        .border_1()
                        .border_color(theme.hairline())
                        .shadow_sm()
                        .overflow_hidden()
                        .child(
                            div()
                                .id("svn-merge-from-title")
                                .flex()
                                .items_center()
                                .px(px(IslandsTheme::SPACING.one_half))
                                .h(px(36.0))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(dialog_heading(&theme, title)),
                        )
                        .child(body),
                ),
            )
    }
}

impl MergeFromDialog {
    /// The card's height, title and body per step.
    fn view_body(&mut self, cx: &mut Context<Self>) -> (f32, String, AnyElement) {
        match self.view {
            MergeFromView::Branch => {
                (360.0, i18n_catalog(cx, "Select Branch"), self.branch_view(cx).into_any_element())
            }
            MergeFromView::Variant => {
                (320.0, i18n_catalog(cx, "Select Merge Variant"), self.variant_view(cx).into_any_element())
            }
            MergeFromView::Revisions => (520.0, self.title.clone(), self.revisions_view(cx).into_any_element()),
            MergeFromView::LocalChanges => (240.0, self.title.clone(), self.local_changes_view(cx).into_any_element()),
            MergeFromView::Intersection => (
                420.0,
                i18n::text_catalogs(cx)
                    .tx("{title}, Local Changes Intersection", &[("title", self.title.as_str())])
                    .to_string(),
                self.intersection_view(cx).into_any_element(),
            ),
        }
    }

    /// SelectBranchPopup (svnMergeFrom.tsx:70-94): trunk, each branch
    /// location, Configure Branches… below. The locations list their
    /// branches in a second step; the port opens Configure Branches… by
    /// closing into the svn overlay's ConfigureBranches dialog, which
    /// the shell routes from this event.
    fn branch_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let items = self.branch_items();
        let mut list = div().id("merge-from-branches").flex().flex_col().p(px(IslandsTheme::SPACING.one_half));
        for (url, label) in items {
            list = list.child(self.row(format!("merge-from-branch-{}", url.replace('/', "_")).as_str(), label, cx, {
                let url = std::sync::Arc::new(url.clone());
                move |this, cx| {
                    this.pick_branch((*url).clone(), cx);
                }
            }));
        }
        list = list.child(self.row("merge-from-configure", "Configure Branches…".to_string(), cx, |_, cx| {
            cx.emit(MergeFromEvent::Closed);
            crate::actions::push(crate::actions::ShellAction::OpenSvnConfigureBranches);
        }));
        // The Refresh row (svnMergeFrom.tsx:106-113): reload the layout
        // from the repository again.
        list = list.child(self.row("merge-from-refresh", i18n_catalog(cx, "Refresh").to_string(), cx, |this, cx| {
            this.refresh_branches(cx);
        }));
        if let Some(error) = self.error.clone() {
            list = list.child(
                div()
                    .id("merge-from-branches-error")
                    .p(px(IslandsTheme::SPACING.one_half))
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                    .text_color(theme.danger())
                    .child(error),
            );
        }
        list
    }

    /// selectMergeVariant (svnMergeFrom.tsx:154-195): one row per
    /// variant, its button and its explanation.
    fn variant_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let variants: [(&str, &str, bool); 3] = [
            (
                "Merge All",
                r"All not merged revisions will be merged.
Subversion will find not merged revisions using svn:mergeinfo property recorded in local copy.",
                true,
            ),
            (
                "Quick Manual Select",
                r"Shows all revisions from target branch, merged and not merged.
For manual selection. Very quick.",
                false,
            ),
            (
                "Select With Pre-Filter",
                r"Finds where one of involved branches was copied from another.
Loads only not yet merged revisions for selection. Can take long time for execution.",
                false,
            ),
        ];
        let theme = self.theme.clone();
        let mut body = div()
            .id("merge-from-variants")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.two))
            .p(px(IslandsTheme::SPACING.one_half));
        for (label, explanation, all) in variants {
            body = body.child(
                div()
                    .id(SharedString::from(format!("merge-from-variant-{}", label.replace(' ', "-"))))
                    .flex()
                    .flex_col()
                    .gap(px(IslandsTheme::SPACING.half))
                    .child(self.row(
                        format!("merge-from-variant-{}-button", label.replace(' ', "-")).as_str(),
                        label.to_string(),
                        cx,
                        move |this, cx| {
                            this.pick_variant(all, cx);
                        },
                    ))
                    .child(
                        Label::new(SharedString::from(i18n_catalog(cx, explanation)))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            );
        }
        body
    }

    /// ToBeMergedDialog (svnMergeFrom.tsx:226-412): Select All /
    /// Unselect All / Load +100 / Load +500, the revision rows with
    /// their checkboxes, the merged tag, the empty and error states.
    fn revisions_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let loading = self.busy;
        let all_loaded = self.all_loaded;
        let chosen_empty = self.selected.is_empty();
        let mut bar = div().id("merge-from-revisions-bar").flex().gap(px(IslandsTheme::SPACING.one_half));
        bar = bar
            .child(self.row("merge-from-select-all", i18n_catalog(cx, "Select All"), cx, |this, cx| {
                this.select_all(true, cx);
            }))
            .child(self.row("merge-from-unselect-all", i18n_catalog(cx, "Unselect All"), cx, |this, cx| {
                this.select_all(false, cx);
            }));
        if !all_loaded {
            bar = bar
                .child(self.row("merge-from-load-100", i18n_catalog(cx, "Load +100"), cx, |this, cx| {
                    this.load_more(100, cx);
                }))
                .child(self.row("merge-from-load-500", i18n_catalog(cx, "Load +500"), cx, |this, cx| {
                    this.load_more(500, cx);
                }));
        }
        let pre_filter = self.pre_filter;
        let rows: Vec<(MergeFromRevision, bool)> = self
            .revisions
            .iter()
            .map(|r| {
                let merged = !pre_filter && self.eligible.as_ref().is_some_and(|e| !e.contains(&r.revision));
                (r.clone(), merged)
            })
            .collect();
        let mut list = div().id("merge-from-revisions-list").flex().flex_col().max_h(px(360.0)).overflow_y_scroll();
        if let Some(error) = self.error.clone() {
            list = list.child(
                div()
                    .id("merge-from-revisions-error")
                    .p(px(IslandsTheme::SPACING.one))
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                    .text_color(theme.danger())
                    .child(error),
            );
        } else if loading {
            list = list.child(
                div()
                    .id("merge-from-revisions-loading")
                    .p(px(IslandsTheme::SPACING.one))
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                    .text_color(theme.ink_faint())
                    .child(i18n_catalog(cx, "Loading…")),
            );
        } else if rows.is_empty() {
            list = list.child(
                div()
                    .id("merge-from-revisions-empty")
                    .p(px(IslandsTheme::SPACING.one))
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                    .text_color(theme.ink_faint())
                    .child(i18n_catalog(cx, "No revisions to merge")),
            );
        } else {
            for (row, merged) in rows {
                let revision = row.revision;
                let checked = self.selected.contains(&revision);
                let label = row.message.trim().split('\n').next().unwrap_or("").to_string();
                let label = if label.is_empty() { i18n_catalog(cx, "(no comment)") } else { label };
                list = list.child(
                    div()
                        .id(SharedString::from(format!("merge-from-revision-{revision}")))
                        .flex()
                        .items_center()
                        .gap(px(IslandsTheme::SPACING.one))
                        .h(px(super::super::ROW_HEIGHT))
                        .px(px(IslandsTheme::SPACING.one))
                        .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                        .child(
                            Checkbox::new(SharedString::from(format!("merge-from-check-{revision}")))
                                .checked(checked)
                                .accessibility_label(format!("r{revision}"))
                                .on_click(cx.listener(move |this, on: &bool, _, cx| {
                                    if *on != this.selected.contains(&revision) {
                                        if !this.selected.remove(&revision) {
                                            this.selected.insert(revision);
                                        }
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Label::new(SharedString::from(format!("r{revision}")))
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                .text_color(theme.accent()),
                        )
                        .child(
                            Label::new(SharedString::from(row.author.clone()))
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                        .child(
                            Label::new(SharedString::from(label))
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                .text_color(theme.ink()),
                        )
                        .when(merged, |s| {
                            s.child(
                                Label::new(SharedString::from(i18n_catalog(cx, "already merged")))
                                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                        }),
                );
            }
        }
        let mut footer = div()
            .id("merge-from-revisions-footer")
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .px(px(IslandsTheme::SPACING.one_half))
            .py(px(IslandsTheme::SPACING.one))
            .child(self.row("merge-from-cancel", i18n_catalog(cx, "Cancel"), cx, |_, cx| {
                cx.emit(MergeFromEvent::Closed);
            }));
        if pre_filter {
            footer = footer.child(self.row("merge-from-merge-all", i18n_catalog(cx, "Merge All"), cx, |this, cx| {
                this.pick_revisions(true, cx);
            }));
        }
        let submit_disabled = chosen_empty;
        footer = footer.child(
            div()
                .id("merge-from-merge-selected")
                .role(Role::Button)
                .tab_index(0)
                .aria_label(i18n_catalog(cx, "Merge Selected"))
                .track_focus(&tabbable(cx))
                .h(px(super::super::ROW_HEIGHT))
                .flex()
                .items_center()
                .px(px(IslandsTheme::SPACING.two))
                .rounded(px(IslandsTheme::RADIUS.small))
                .when(!submit_disabled && !loading, |s| {
                    s.bg(theme.accent()).text_color(theme.palette.fg_on_accent).hover(|s| s.opacity(0.9))
                })
                .when(submit_disabled || loading, |s| s.text_color(theme.ink_faint()))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if !this.busy && !this.selected.is_empty() {
                        this.pick_revisions(false, cx);
                    }
                }))
                .child(Label::new(SharedString::from(i18n_catalog(cx, "Merge Selected")))),
        );
        div()
            .id("merge-from-revisions")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(bar)
            .child(list)
            .child(footer)
    }

    /// askLocalChanges (svnMergeFrom.tsx:419-456): the message swaps with
    /// `all`; the buttons follow the reference's choice set.
    fn local_changes_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let merge_all = self.merge_all;
        let message = if merge_all {
            r"There are local changes that can potentially intersect with merge changes.
Do you want to continue?"
        } else {
            r"There are local changes that will intersect with merge changes.
Do you want to continue?"
        };
        let mut body = div()
            .id("merge-from-local-changes")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.two))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(Label::new(SharedString::from(i18n_catalog(cx, message))))
            .child(
                div().id("merge-from-local-buttons").flex().items_center().gap(px(IslandsTheme::SPACING.one)).child(
                    self.row("merge-from-shelve", i18n_catalog(cx, "Shelve Changes"), cx, |this, cx| {
                        this.pick_local_changes(LocalChangesChoice::Shelve, cx);
                    }),
                ),
            );
        if !merge_all {
            body = body.child(self.row("merge-from-inspect", i18n_catalog(cx, "Inspect Changes"), cx, |this, cx| {
                this.pick_local_changes(LocalChangesChoice::Inspect, cx);
            }));
        }
        body = body
            .child(div().id("merge-from-local-row").flex().items_center().gap(px(IslandsTheme::SPACING.one)).child(
                self.row("merge-from-continue", i18n_catalog(cx, "Continue Merge"), cx, |this, cx| {
                    this.pick_local_changes(LocalChangesChoice::Proceed, cx);
                }),
            ))
            .child(div().id("merge-from-local-cancel-row").flex().items_center().child(self.row(
                "merge-from-cancel-local",
                i18n_catalog(cx, "Cancel"),
                cx,
                |_, cx| {
                    cx.emit(MergeFromEvent::Closed);
                },
            )))
            .when(self.busy, |s| {
                s.child(
                    div()
                        .id("merge-from-local-busy")
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                        .text_color(theme.ink_faint())
                        .child("…"),
                )
            });
        body
    }

    /// showIntersectedLocalPaths (svnMergeFrom.tsx:458-482): the intro
    /// line and the file list, Close only.
    fn intersection_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let mut list = div().id("merge-from-intersection-files").flex().flex_col().max_h(px(280.0)).overflow_y_scroll();
        for path in &self.intersection {
            list = list.child(
                div()
                    .id(SharedString::from(format!(
                        "merge-from-intersection-{}",
                        path.to_string_lossy().replace('/', "_")
                    )))
                    .h(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(IslandsTheme::SPACING.one))
                    .child(
                        Label::new(SharedString::from(path.to_string_lossy().into_owned()))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink()),
                    ),
            );
        }
        div()
            .id("merge-from-intersection")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.two))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(Label::new(SharedString::from(i18n_catalog(
                cx,
                "The following file(s) have local changes that will intersect with merge changes:",
            ))))
            .child(list)
            .child(self.row("merge-from-intersection-close", i18n_catalog(cx, "Close"), cx, |_, cx| {
                cx.emit(MergeFromEvent::Closed);
            }))
    }

    /// One list row that acts (the branch and variant lists' items).
    fn row(
        &self,
        id: &str,
        label: String,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let run = Arc::new(run);
        let run_for_keys = run.clone();
        div()
            .id(SharedString::from(id))
            .role(Role::Button)
            .tab_index(0)
            .track_focus(&tabbable(cx))
            .aria_label(label.clone())
            .h(px(super::super::ROW_HEIGHT))
            .flex()
            .items_center()
            .px(px(IslandsTheme::SPACING.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .text_color(theme.ink())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| run(this, cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    window.prevent_default();
                    run_for_keys(this, cx);
                }
            }))
            .child(Label::new(SharedString::from(label)))
            .into_any_element()
    }
}

/// The last segment of a url, decoded (urlTail, svnMergeFromModel.ts:11-19).
pub fn url_tail(url: &str) -> String {
    let tail = trim_slash(url).rsplit('/').next().unwrap_or("");
    percent_decode(tail)
}

/// `url` is `base` or below it (isAncestorOrSame, svnMergeFromModel.ts:22-27).
pub fn is_ancestor_or_same(base: &str, url: &str) -> bool {
    let b = trim_slash(base);
    let u = trim_slash(url);
    u == b || u.starts_with(&format!("{b}/"))
}

/// Merging from `source` into `target` when either holds the other
/// (mergesFromSelf, svnMergeFromModel.ts:30-33).
pub fn merges_from_self(source: &str, target: &str) -> bool {
    is_ancestor_or_same(source, target) || is_ancestor_or_same(target, source)
}

/// Where the working copy's place is in the chosen branch
/// (sourceUrlIn, svnMergeFromModel.ts:39-49): the branch holding
/// `current_url` is swapped for `branch_url`, so a working copy of
/// `trunk/app` merges from `branches/x/app`. A working copy outside
/// every branch merges from the branch itself.
pub fn source_url_in(layout: &ops::SvnBranchLayout, branch_url: &str) -> String {
    let mut bases: Vec<&str> = layout.branches.iter().map(|b| b.url.as_str()).collect();
    if let Some(trunk) = &layout.trunk_url {
        bases.push(trunk.as_str());
    }
    let holder = bases
        .iter()
        .filter(|base| is_ancestor_or_same(base, &layout.current_url))
        .max_by_key(|base| trim_slash(base).len());
    match holder {
        Some(holder) => {
            format!("{}{}", trim_slash(branch_url), &trim_slash(&layout.current_url)[trim_slash(holder).len()..])
        }
        None => trim_slash(branch_url).to_string(),
    }
}

/// The local changes of one repository from the status snapshot
/// (groupOf "changes" + rootOf, svnMergeFrom.tsx:487-488): the rows in
/// the Changes group whose path belongs to the repository.
pub fn local_change_paths(status: &[ide_vcs::FileStatus], repo: Option<&std::path::Path>) -> Vec<PathBuf> {
    status
        .iter()
        .filter(|fs| {
            matches!(
                effective_kind(fs),
                Some(
                    ide_vcs::ChangeKind::Added
                        | ide_vcs::ChangeKind::Modified
                        | ide_vcs::ChangeKind::Deleted
                        | ide_vcs::ChangeKind::Renamed
                )
            )
        })
        .map(|fs| fs.path.clone().into_path_buf())
        .filter(|path| match repo {
            Some(repo) => path.starts_with(repo),
            None => true,
        })
        .collect()
}

/// effectiveKind (changes.ts): conflicts win, then untracked/ignored, a
/// staged addition stays added, deletions, renames, else modified.
fn effective_kind(fs: &ide_vcs::FileStatus) -> Option<ide_vcs::ChangeKind> {
    use ide_vcs::ChangeKind as K;
    match (fs.staged, fs.unstaged) {
        (None, None) | (None, Some(K::Ignored)) | (Some(K::Ignored), None) => None,
        (Some(K::Conflicted), _) | (_, Some(K::Conflicted)) => Some(K::Conflicted),
        (None, Some(K::Untracked)) => Some(K::Untracked),
        (Some(K::Added), None) => Some(K::Added),
        (Some(K::Deleted) | Some(K::Renamed), _) | (_, Some(K::Deleted) | Some(K::Renamed)) => {
            Some(fs.staged.or(fs.unstaged).unwrap_or(K::Modified))
        }
        (Some(_), _) | (_, Some(_)) => Some(K::Modified),
    }
}

fn trim_slash(url: &str) -> &str {
    url.trim_end_matches('/')
}

/// Percent-decoding for the url tail (decodeURIComponent,
/// svnMergeFromModel.ts:15-18).
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex =
                std::str::from_utf8(&bytes[index + 1..index + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(byte) = hex {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Every revision `svn mergeinfo` reports as not merged, newest first
/// (eligibleRevisions, svnMergeFrom.tsx:198-206), a page at a time.
async fn eligible_revisions(
    host: &Arc<ide_host::Host>,
    repo: Option<PathBuf>,
    source: &str,
) -> Option<Vec<MergeFromRevision>> {
    let mut out = Vec::new();
    let mut before: Option<u64> = None;
    loop {
        let page = ops::svn_eligible_revisions(
            host,
            WindowRegistry::MAIN,
            repo.clone(),
            source.to_string(),
            Some(ELIGIBLE_PAGE),
            before,
            ide_core::RequestId::next(),
        )
        .await
        .ok()?;
        let oldest = page.items.last().map(|i| i.revision);
        out.extend(page.items.iter().map(|i| MergeFromRevision {
            revision: i.revision,
            author: i.author.clone(),
            time_ms: i.time_ms,
            message: i.message.clone(),
        }));
        if !page.has_more || oldest.is_none() {
            return Some(out);
        }
        before = oldest;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> ops::SvnBranchLayout {
        ops::SvnBranchLayout {
            current_url: "https://x.com/trunk/app".into(),
            repository_root: "https://x.com".into(),
            trunk_url: Some("https://x.com/trunk".into()),
            branch_locations: vec!["https://x.com/branches".into()],
            branches: vec![],
        }
    }

    #[test]
    fn url_tails_decode_and_trim() {
        assert_eq!(url_tail("https://x.com/trunk"), "trunk");
        assert_eq!(url_tail("https://x.com/branches/a%20b/"), "a b");
        assert_eq!(url_tail("https://x.com/branches/%E6%96%87"), "文");
    }

    #[test]
    fn self_merge_is_refused_when_either_holds_the_other() {
        assert!(merges_from_self("https://x.com/trunk", "https://x.com/trunk/app"));
        assert!(merges_from_self("https://x.com/trunk/app", "https://x.com/trunk"));
        assert!(!merges_from_self("https://x.com/branches/feature", "https://x.com/trunk"));
    }

    #[test]
    fn source_url_keeps_the_working_copy_place() {
        assert_eq!(source_url_in(&layout(), "https://x.com/branches/fix"), "https://x.com/branches/fix/app");
        let outside = ops::SvnBranchLayout { current_url: "https://y.com/wc".into(), ..layout() };
        assert_eq!(source_url_in(&outside, "https://x.com/branches/fix"), "https://x.com/branches/fix");
    }

    #[test]
    fn local_changes_take_the_changes_group_of_the_repo() {
        use ide_vcs::ChangeKind as K;
        let file = |staged: Option<K>, unstaged: Option<K>, path: &str| ide_vcs::FileStatus {
            path: ide_core::IpcPath::from(PathBuf::from(path)),
            rel_path: path.trim_start_matches("/wc/").into(),
            staged,
            unstaged,
            renamed_from: None,
            dir: false,
        };
        let status = vec![
            file(Some(K::Modified), None, "/wc/a"),
            file(None, Some(K::Untracked), "/wc/b"),
            file(None, Some(K::Ignored), "/wc/c"),
            file(Some(K::Modified), None, "/other/d"),
        ];
        let paths = local_change_paths(&status, Some(std::path::Path::new("/wc")));
        assert_eq!(paths, vec![PathBuf::from("/wc/a")]);
    }

    #[test]
    fn merge_from_view_numbers_continue_the_svn_views() {
        assert_eq!(MergeFromView::Branch.number(), 12);
        assert_eq!(MergeFromView::Variant.number(), 13);
        assert_eq!(MergeFromView::Revisions.number(), 14);
        assert_eq!(MergeFromView::LocalChanges.number(), 15);
        assert_eq!(MergeFromView::Intersection.number(), 16);
    }
}
