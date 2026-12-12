//! The New Pull Request tab (wave 6b B9 S4): the merge direction, the
//! commits and changes it collects locally, the title and description,
//! the branches check and the create actions — the state outlives nothing
//! (it drops with the panel), late results are ignored through the
//! generation counters.
//!
//! React reference: src/features/github/create — model.ts (the pure
//! direction rules, IntelliJ's `GHPRCreateMergeDirectionModel`), store.ts
//! (the load pipeline and `createFromForm`, `GHPRCreateViewModel`),
//! CreatePanel.tsx (the layout and the status line),
//! DirectionSelector.tsx (the base / head pickers), ChangesPanel.tsx
//! (the commit chooser and its changes tree).
//!
//! Host ops: `vcs_branches` / `vcs_branch_info` / `vcs_log` /
//! `vcs_commit_files` / `vcs_merge_base` / `vcs_diff_revisions`
//! (ops/vcs/commands.rs), `gh_pr_create` (ops/github.rs:116, pushes the
//! head first when asked and returns the URL) and `gh_api` (ops/github.rs:168)
//! for the template and the open pull request of the head.
//!
//! Corpus posture (ruling 4): the direction rules and the check are pure
//! and model-injected; every live git/gh hop lives behind the `load_*` /
//! `create` methods, env-gated outside the corpus.

use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_github::GhApiRequest;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::github::{gh_api, gh_pr_create};
use ide_host::ops::vcs::{
    vcs_branch_info, vcs_branches, vcs_commit_files, vcs_diff_revisions, vcs_log, vcs_merge_base,
};
use ide_vcs::{Branch, LogQuery};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// The direction model (create/model.ts)

/// A branch of a remote: `origin/main` is `{ remote: "origin", name: "main" }`
/// (create/model.ts:12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteBranchRef {
    pub remote: String,
    pub name: String,
}

/// The head: a local branch or a remote one (create/model.ts:18).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeadBranch {
    Local { name: String },
    Remote(RemoteBranchRef),
}

/// The merge direction: the base is always a branch of the connected
/// repository (create/model.ts:21).
#[derive(Clone, Debug, PartialEq)]
pub struct Direction {
    /// The base remote's name (`origin`).
    pub base_remote: String,
    pub base_branch: Option<RemoteBranchRef>,
    pub head_remote: Option<String>,
    pub head_branch: Option<HeadBranch>,
}

/// `origin/main` → `{ remote: "origin", name: "main" }`, the longest
/// matching remote name winning (create/model.ts:32).
pub fn split_remote_branch(full: &str, remotes: &[&str]) -> Option<RemoteBranchRef> {
    let remote =
        remotes.iter().filter(|r| !r.is_empty() && full.starts_with(&format!("{}/", r))).max_by_key(|r| r.len())?;
    Some(RemoteBranchRef { remote: (*remote).to_owned(), name: full[remote.len() + 1..].to_owned() })
}

/// What git calls the branch (create/model.ts:40).
pub fn remote_branch_name(b: &RemoteBranchRef) -> String {
    format!("{}/{}", b.remote, b.name)
}

/// The head as git names it (create/model.ts:40).
pub fn head_branch_name(b: &HeadBranch) -> String {
    match b {
        HeadBranch::Local { name } => name.clone(),
        HeadBranch::Remote(r) => remote_branch_name(r),
    }
}

/// The remote branch a local branch tracks, split by the known remotes
/// (create/model.ts:85 upstreamOf).
pub fn upstream_of(branches: &[Branch], local: &str, remotes: &[&str]) -> Option<RemoteBranchRef> {
    let upstream = branches.iter().find(|b| !b.remote && b.name == local)?.upstream.clone()?;
    split_remote_branch(&upstream, remotes)
}

/// The remote branch the head is or tracks (create/model.ts:95).
pub fn tracked_head(head: &HeadBranch, branches: &[Branch], remotes: &[&str]) -> Option<RemoteBranchRef> {
    match head {
        HeadBranch::Remote(r) => Some(r.clone()),
        HeadBranch::Local { name } => upstream_of(branches, name, remotes),
    }
}

/// The branches of `remote`, its `HEAD` pointer left out, sorted by name
/// (create/model.ts:52).
pub fn remote_branches_of(branches: &[Branch], remote: &str) -> Vec<RemoteBranchRef> {
    let mut out: Vec<RemoteBranchRef> = branches
        .iter()
        .filter(|b| b.remote)
        .filter_map(|b| split_remote_branch(&b.name, &[remote]))
        .filter(|b| b.name != "HEAD")
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Local branches, sorted by name (create/model.ts:63).
pub fn local_branches_of(branches: &[Branch]) -> Vec<HeadBranch> {
    let mut out: Vec<HeadBranch> =
        branches.iter().filter(|b| !b.remote).map(|b| HeadBranch::Local { name: b.name.clone() }).collect();
    out.sort_by_key(head_branch_name);
    out
}

/// `getDefaultRemoteBranch`: the repository's default branch on the base
/// remote, else `master`, else `main` (create/model.ts:74).
pub fn default_base_branch(branches: &[Branch], remote: &str, default_branch: Option<&str>) -> Option<RemoteBranchRef> {
    let names: Vec<String> = remote_branches_of(branches, remote).into_iter().map(|b| b.name).collect();
    [default_branch, Some("master"), Some("main")]
        .into_iter()
        .flatten()
        .find(|n| names.iter().any(|name| name == *n))
        .map(|name| RemoteBranchRef { remote: remote.to_owned(), name: name.to_owned() })
}

/// The default direction (create/model.ts:113): base the default branch
/// of the base remote, head the current branch in the repository of its
/// tracked remote (else the base one; the head repository choice is the
/// tracked remote's name, the single-remote corpus shape).
pub fn default_direction(
    base_remote: &str,
    branches: &[Branch],
    current_branch: Option<&str>,
    default_branch: Option<&str>,
) -> Direction {
    let mut direction = Direction {
        base_remote: base_remote.to_owned(),
        base_branch: default_base_branch(branches, base_remote, default_branch),
        head_remote: Some(base_remote.to_owned()),
        head_branch: None,
    };
    if let Some(current) = current_branch {
        direction.head_branch = Some(HeadBranch::Local { name: current.to_owned() });
        if let Some(tracked) = upstream_of(branches, current, &[base_remote]) {
            direction.head_remote = Some(tracked.remote);
        }
    }
    direction
}

/// The base as the selector shows it (create/model.ts:136).
pub fn base_text(d: &Direction, repo: &str) -> Option<String> {
    let branch = d.base_branch.as_ref()?;
    Some(format!("{}:{}", repo, branch.name))
}

/// The head as the selector shows it (create/model.ts:143).
pub fn head_text(d: &Direction, repo: &str) -> Option<String> {
    let head = d.head_branch.as_ref()?;
    Some(format!("{}:{}", repo, head_branch_name(head)))
}

/// `git log base..head` (create/model.ts:150).
pub fn commits_range(base: &RemoteBranchRef, head: &HeadBranch) -> String {
    format!("{}..{}", remote_branch_name(base), head_branch_name(head))
}

/// `generateTitle`: the subject of the only commit, else the branch name
/// (create/model.ts:154).
pub fn generate_title(commits: &[ide_vcs::Commit], head: &HeadBranch) -> String {
    if commits.len() == 1 { commits[0].summary.clone() } else { head_branch_name(head) }
}

/// `GitPushUtil.findPushTarget` (create/model.ts:167): the tracked branch
/// when it is on the head's remote.
pub fn push_target(branches: &[Branch], local: &str, head_remote: &str) -> Option<RemoteBranchRef> {
    let upstream = upstream_of(branches, local, &[head_remote])?;
    (upstream.remote == head_remote).then_some(upstream)
}

/// Whether the local branch differs from its push target, or the target
/// does not exist yet (create/model.ts:178).
pub fn needs_push(branches: &[Branch], local: &str, target: &RemoteBranchRef) -> bool {
    let local_tip = branches.iter().find(|b| !b.remote && b.name == local).map(|b| b.commit.as_str());
    let remote_tip =
        branches.iter().find(|b| b.remote && b.name == remote_branch_name(target)).map(|b| b.commit.as_str());
    match (local_tip, remote_tip) {
        (Some(l), Some(r)) => l != r,
        _ => true,
    }
}

/// `GitRefNameValidator.cleanUpBranchName` (create/model.ts:187): the
/// characters git refuses become `_`, leading/trailing separators drop,
/// `.lock` endings are broken up.
pub fn clean_up_branch_name(name: &str) -> String {
    let is_illegal = |c: char| {
        c <= ' ' || c == '\u{7f}' || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\' | ']') || c == '\u{7f}'
    };
    let replaced: String = name.trim().chars().map(|c| if is_illegal(c) { '_' } else { c }).collect();
    let trimmed = replaced.trim_matches(|c: char| c == '.' || c == '/' || c == '-');
    if let Some(stripped) = trimmed.strip_suffix(".lock") { format!("{stripped}_lock") } else { trimmed.to_owned() }
}

/// `BranchesCheckResult` (create/model.ts:196).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchesCheck {
    /// No commits over the base (or the head tracks the base).
    NoChanges {
        base: String,
        head: String,
    },
    /// The head already has an open pull request.
    AlreadyExists {
        number: u64,
    },
    Ok,
}

/// `checkBranches` (create/model.ts:205).
pub fn check_branches(
    base: &RemoteBranchRef,
    head: &HeadBranch,
    tracked: Option<&RemoteBranchRef>,
    commits: &[ide_vcs::Commit],
    existing: Option<u64>,
) -> BranchesCheck {
    if Some(base) == tracked {
        return BranchesCheck::NoChanges { base: base.name.clone(), head: head_branch_name(head) };
    }
    if commits.is_empty() {
        return BranchesCheck::NoChanges { base: base.name.clone(), head: head_branch_name(head) };
    }
    if let Some(number) = existing {
        return BranchesCheck::AlreadyExists { number };
    }
    BranchesCheck::Ok
}

/// The description part of a commit message (create/model.ts:221).
pub fn commit_description(message: &str) -> String {
    message.split("\n\n").nth(1).map(str::trim).unwrap_or_default().to_owned()
}

// ---------------------------------------------------------------------------
// The loadable states (store.ts Loadable / CreationState)

/// `Loadable<T>` (store.ts:59).
#[derive(Clone, Debug, PartialEq)]
pub enum Loadable<T> {
    Loading,
    Error(String),
    Ok(T),
}

impl<T> Loadable<T> {
    pub fn ok(self) -> Option<T> {
        match self {
            Self::Ok(value) => Some(value),
            _ => None,
        }
    }

    /// `Loadable::ok` over a reference (the borrow sites).
    pub fn ok_ref(&self) -> Option<&T> {
        match self {
            Self::Ok(value) => Some(value),
            _ => None,
        }
    }
}

/// `CreationState` (store.ts:71).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreationState {
    Collecting,
    Pushing,
    Creating,
    Metadata,
    Created,
    Error(String),
}

/// Whether the create button is enabled (store.ts:368 canCreate): the
/// check is OK and nothing runs (or the last attempt failed).
pub fn can_create(check: Option<&Loadable<BranchesCheck>>, creation: Option<&CreationState>) -> bool {
    let ok = matches!(check, Some(Loadable::Ok(BranchesCheck::Ok)));
    let idle = creation.is_none() || matches!(creation, Some(CreationState::Error(_)));
    ok && idle
}

// ---------------------------------------------------------------------------
// The panel's model (store.ts CreateState, GPUI-free)

/// The PR-create panel's whole state (store.ts:75).
#[derive(Debug, Default)]
pub struct CreateModel {
    pub ready: bool,
    pub init_error: Option<String>,
    pub branches: Vec<Branch>,
    /// The default branch of the connected repository (repository().
    /// defaultBranchRef.name, store.ts:160).
    pub default_branch: Option<String>,
    pub repo: String,
    pub direction: Option<Direction>,
    pub commits: Option<Loadable<Vec<ide_vcs::Commit>>>,
    pub check: Option<Loadable<BranchesCheck>>,
    /// The commit whose changes are shown; None: all commits.
    pub selected_commit: Option<String>,
    /// The changes of all commits (the three-dot diff) or of the selected
    /// one (store.ts:62 CreateChange, path + kind + diff input pair).
    pub changes: Option<Loadable<Vec<CreateChange>>>,
    pub title: String,
    /// The user typed a title: it no longer follows the commits (store.ts:89).
    pub title_edited: bool,
    pub description: String,
    pub description_edited: bool,
    pub template_loading: bool,
    pub draft: bool,
    pub creation: Option<CreationState>,
}

/// One changed file of the preview (store.ts:62): the path pair the diff
/// viewer compares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateChange {
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ide_vcs::ChangeKind,
}

/// One row of the status line: the key and its `{param}` bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusLine {
    pub key: &'static str,
    pub params: Vec<(&'static str, String)>,
}

impl StatusLine {
    fn plain(key: &'static str) -> Self {
        Self { key, params: Vec::new() }
    }

    /// The rendered row.
    pub fn text(&self, tx: &i18n::TextCatalogs) -> String {
        let params: Vec<(&str, &str)> = self.params.iter().map(|(k, v)| (*k, v.as_str())).collect();
        tx.tx(self.key, &params)
    }
}

/// The status line's rows (CreatePanel.tsx:202 StatusLine): the check's
/// state, then the creation progress.
pub fn status_lines(model: &CreateModel) -> Vec<StatusLine> {
    let mut out = Vec::new();
    match &model.check {
        Some(Loadable::Loading) => out.push(StatusLine::plain("Checking pull request branches")),
        Some(Loadable::Error(_)) => out.push(StatusLine::plain("Failed to check pull request branches")),
        Some(Loadable::Ok(BranchesCheck::AlreadyExists { number })) => {
            out.push(StatusLine::plain("Pull request already exists"));
            out.push(StatusLine { key: "#{n}", params: vec![("n", number.to_string())] });
        }
        Some(Loadable::Ok(BranchesCheck::NoChanges { base, head })) => out.push(StatusLine {
            key: "No changes between '{base}' and '{head}'",
            params: vec![("base", base.clone()), ("head", head.clone())],
        }),
        _ => {}
    }
    match &model.creation {
        Some(CreationState::Pushing) => out.push(StatusLine::plain("Pushing a pull request branch")),
        Some(CreationState::Creating) => out.push(StatusLine::plain("Creating a pull request")),
        Some(CreationState::Metadata) => out.push(StatusLine::plain("Updating pull request fields")),
        Some(CreationState::Error(_)) => out.push(StatusLine::plain("Failed to create a pull request")),
        _ => {}
    }
    out
}

/// The template GraphQL query (queries.ts:262 getPullRequestTemplates,
/// fragments.ts:413): the first template with a body wins
/// (repository.ts:456 loadPullRequestTemplate).
pub const TEMPLATES_QUERY: &str = "query($repoOwner: String!, $repoName: String!) { repository(owner: $repoOwner, name: $repoName) { pullRequestTemplates { body } } }";

/// The open pull request of the head (requests.ts:424
/// findOpenPullRequestsByHead): REST `pulls?state=open&head=owner:branch`,
/// the first row's number.
pub const OPEN_PR_BY_HEAD_ENDPOINT: &str = "pulls";

// ---------------------------------------------------------------------------
// The panel entity

/// What the panel tells the shell: the PR was created (its number rides
/// the URL `gh_pr_create` answered, data/operations.ts:378; the shell opens
/// its timeline tab and closes the create one, store.ts:436-437).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateEvent {
    Created { number: u64 },
    Failed { message: String },
}

impl EventEmitter<CreateEvent> for CreatePanel {}

/// The New Pull Request panel (CreatePanel.tsx): the direction selector,
/// the commits and changes, the title and description, the status line and
/// the create actions. The branch pickers are `Select`s; the create option
/// button renders both actions (`JBOptionButton`: "Create Pull Request"
/// and "Create Draft Pull Request").
pub struct CreatePanel {
    theme: IslandsTheme,
    pub model: CreateModel,
    /// The base branch picker (DirectionSelector's base dropdown).
    base_select: Option<Entity<SelectState<gpui_kit::component::select::SearchableVec<String>>>>,
    /// The head branch picker (DirectionSelector's HeadPopup), local first
    /// then the remote's branches.
    head_select: Option<Entity<SelectState<gpui_kit::component::select::SearchableVec<String>>>>,
    title_input: Entity<InputState>,
    description_input: Entity<InputState>,
    /// Late results for a dropped form are ignored (store.ts:123).
    generation: Arc<Mutex<u64>>,
    check_seq: Arc<Mutex<u64>>,
    changes_seq: Arc<Mutex<u64>>,
    focus_handle: FocusHandle,
    submit_handle: FocusHandle,
    _task: Option<Task<()>>,
}

/// Convenience constructor, `github_pane`'s shape.
pub fn create_panel(window: &mut Window, cx: &mut App) -> Entity<CreatePanel> {
    cx.new(|cx| CreatePanel::new(window, cx))
}

impl CreatePanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Title", &[])));
        let description_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Description", &[])));
        for input in [&title_input, &description_input] {
            cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: CreateModel::default(),
            base_select: None,
            head_select: None,
            title_input,
            description_input,
            generation: Arc::default(),
            check_seq: Arc::default(),
            changes_seq: Arc::default(),
            focus_handle: cx.focus_handle(),
            submit_handle: crate::tabbable(cx),
            _task: None,
        }
    }

    /// The panel's focus root.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The head's branch list as the picker shows it (HeadPopup.tsx:103):
    /// local branches first, then the remote's.
    pub fn head_choices(&self) -> Vec<String> {
        let mut out: Vec<String> = local_branches_of(&self.model.branches).iter().map(head_branch_name).collect();
        if let Some(remote) = self.model.direction.as_ref().and_then(|d| d.head_remote.clone()) {
            out.extend(remote_branches_of(&self.model.branches, &remote).iter().map(remote_branch_name));
        }
        out
    }

    /// One branch of a choice applied: base or head (setBaseBranch /
    /// setHead, store.ts:183/:190 — same choice: no reload).
    fn apply_branch(&mut self, base: bool, choice: &str, cx: &mut Context<Self>) {
        let Some(direction) = self.model.direction.clone() else { return };
        if base {
            let Some(branch) = split_remote_branch(choice, &[direction.base_remote.as_str()]) else { return };
            if direction.base_branch.as_ref() == Some(&branch) {
                return;
            }
            self.model.direction = Some(Direction { base_branch: Some(branch), ..direction });
        } else {
            let remote = direction.head_remote.clone().unwrap_or_else(|| direction.base_remote.clone());
            let branch = match split_remote_branch(choice, &[remote.as_str()]) {
                Some(r) => HeadBranch::Remote(r),
                None => HeadBranch::Local { name: choice.to_owned() },
            };
            if direction.head_branch.as_ref() == Some(&branch) {
                return;
            }
            self.model.direction = Some(Direction { head_branch: Some(branch), ..direction });
        }
        self.reload_branches_state(cx);
    }

    /// The Refresh of a failed check (refreshBranchesState, store.ts:198):
    /// reads the branches again and checks them.
    pub fn refresh_branches_state(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime.spawn(async move { vcs_branches(&host, WindowRegistry::MAIN, None).await }).await;
            let _ = this.update_in(cx, move |panel, _window, cx| {
                if let Ok(Ok(branches)) = result {
                    panel.model.branches = branches;
                }
                panel.reload_branches_state(cx);
            });
        });
        self._task = Some(task);
    }

    /// The repository changed: reloads the commits when the base or head
    /// moved (onRepositoryChanged, store.ts:207). The shell calls it on
    /// `VcsChanged`.
    pub fn on_repository_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_branches_state(cx);
    }

    /// `reloadBranchesState` (store.ts:227): the commits, the open pull
    /// request of the head and the check. Tracking-base heads short-cut
    /// to NoChanges.
    fn reload_branches_state(&mut self, cx: &mut Context<Self>) {
        let mut seq = self.check_seq.lock().unwrap();
        *seq += 1;
        let check_seq = *seq;
        drop(seq);
        let Some(direction) = self.model.direction.clone() else { return };
        let (Some(base), Some(head)) = (&direction.base_branch, &direction.head_branch) else {
            self.model.commits = None;
            self.model.check = None;
            self.model.changes = None;
            self.model.selected_commit = None;
            cx.notify();
            return;
        };
        let remotes: Vec<&str> = vec![direction.base_remote.as_str()];
        let tracked = tracked_head(head, &self.model.branches, &remotes);
        let tracking_base = tracked.as_ref() == Some(base);
        self.model.commits = Some(Loadable::Loading);
        self.model.changes = Some(Loadable::Loading);
        self.model.selected_commit = None;
        if tracking_base {
            self.model.check = Some(Loadable::Ok(check_branches(base, head, tracked.as_ref(), &[], None)));
        } else {
            self.model.check = Some(Loadable::Loading);
        }
        cx.notify();

        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let base = base.clone();
        let head = head.clone();
        let repo = self.model.repo.clone();
        let range = commits_range(&base, &head);
        let task = cx.spawn(async move |this, cx| {
            let log_host = host.clone();
            let commits = runtime
                .spawn(async move {
                    let query = LogQuery { range: Some(range), limit: 10_000, ..Default::default() };
                    vcs_log(&log_host, WindowRegistry::MAIN, None, query).await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            // The open pull request of the head (findOpenPullRequestsByHead,
            // requests.ts:424): REST `pulls?state=open&head=owner:branch`,
            // only for a head that already tracks a remote branch
            // (store.ts:247).
            let existing = if tracked.is_none() {
                None
            } else {
                let branch = head_branch_name(&head);
                let name = branch.rsplit('/').next().unwrap_or(&branch).to_owned();
                let owner = repo.split('/').next().unwrap_or_default().to_owned();
                let endpoint = format!("{OPEN_PR_BY_HEAD_ENDPOINT}?state=open&head={owner}:{name}&per_page=1");
                let api_host = host.clone();
                runtime
                    .spawn(async move {
                        let request = GhApiRequest {
                            method: "GET".to_owned(),
                            endpoint,
                            body: None,
                            paginate: false,
                            host: None,
                        };
                        gh_api(&api_host, WindowRegistry::MAIN, None, request).await
                    })
                    .await
                    .ok()
                    .and_then(|body| body.ok())
                    .and_then(|body| {
                        serde_json::from_str::<serde_json::Value>(&body)
                            .ok()
                            .and_then(|v| v.as_array()?.first()?["number"].as_u64())
                    })
            };
            let _ = this.update_in(cx, move |panel, window, cx| {
                let stale = *panel.check_seq.lock().unwrap() != check_seq;
                if stale {
                    return;
                }
                let commits = match commits {
                    Ok(list) => list,
                    Err(e) => {
                        panel.model.commits = Some(Loadable::Error(e.to_string()));
                        panel.model.changes = None;
                        panel.model.check = Some(Loadable::Error(e.to_string()));
                        cx.notify();
                        return;
                    }
                };
                if !panel.model.title_edited {
                    panel.model.title = generate_title(&commits, &head);
                    panel.title_input.update(cx, |state, cx| state.set_value(panel.model.title.as_str(), window, cx));
                }
                panel.model.commits = Some(Loadable::Ok(commits.clone()));
                // The check completes with the commits and the existing
                // pull request (store.ts:276): tracking-base already ok.
                if !matches!(panel.model.check, Some(Loadable::Ok(_))) {
                    panel.model.check =
                        Some(Loadable::Ok(check_branches(&base, &head, tracked.as_ref(), &commits, existing)));
                }
                panel.load_changes(cx);
                cx.notify();
            });
        });
        self._task = Some(task);
    }

    /// `getDiff` (store.ts:313 loadChanges): the three-dot diff of all
    /// commits (the merge base ↔ the head), or the selected commit's
    /// changes. Live host hops; the results ride the panel's changes list.
    fn load_changes(&mut self, cx: &mut Context<Self>) {
        let mut seq = self.changes_seq.lock().unwrap();
        *seq += 1;
        let changes_seq = *seq;
        drop(seq);
        let Some(direction) = self.model.direction.clone() else { return };
        let (Some(base), Some(head)) = (&direction.base_branch, &direction.head_branch) else { return };
        let Some(commits) = self.model.commits.as_ref().and_then(Loadable::ok_ref) else { return };
        if commits.is_empty() {
            let _ = &head;
            self.model.changes = None;
            cx.notify();
            return;
        }
        self.model.changes = Some(Loadable::Loading);
        cx.notify();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let base = base.clone();
        let selected = self.model.selected_commit.clone();
        let commit = selected.as_ref().and_then(|id| commits.iter().find(|c| &c.id == id).cloned());
        let head_id = commits[0].id.clone();
        let task = cx.spawn(async move |this, cx| {
            let files_host = host.clone();
            let result = runtime
                .spawn(async move {
                    if let Some(commit) = commit {
                        vcs_commit_files(&files_host, WindowRegistry::MAIN, None, commit.id).await.map(|files| {
                            files
                                .into_iter()
                                .map(|f| CreateChange { path: f.path, old_path: f.old_path, kind: f.kind })
                                .collect()
                        })
                    } else {
                        // The three-dot diff: the merge base ↔ the head
                        // (store.ts:332-338); no common ancestor is an
                        // error (store.ts:335).
                        let base_name = remote_branch_name(&base);
                        let merge_base =
                            vcs_merge_base(&files_host, WindowRegistry::MAIN, None, base_name, head_id.clone())
                                .await
                                .and_then(|b| {
                                b.ok_or_else(|| ide_core::IdeError::internal("Unrelated branches".to_owned()))
                            })?;
                        vcs_diff_revisions(&files_host, WindowRegistry::MAIN, None, merge_base, head_id).await.map(
                            |files| {
                                files
                                    .into_iter()
                                    .map(|f| CreateChange { path: f.path, old_path: f.old_path, kind: f.kind })
                                    .collect()
                            },
                        )
                    }
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |panel, _window, cx| {
                if *panel.changes_seq.lock().unwrap() != changes_seq {
                    return;
                }
                panel.model.changes = Some(match result {
                    Ok(changes) => Loadable::Ok(changes),
                    Err(e) => Loadable::Error(e.to_string()),
                });
                cx.notify();
            });
        });
        self._task = Some(task);
    }

    /// One commit's changes shown (selectCommit, store.ts:288); None: all.
    pub fn select_commit(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.model.selected_commit == id {
            return;
        }
        self.model.selected_commit = id;
        self.load_changes(cx);
    }

    /// Reads the branches and picks the default direction (initCreate,
    /// store.ts:146); the template loads after.
    pub fn init(&mut self, cx: &mut Context<Self>) {
        if self.model.ready {
            return;
        }
        let mut generation = self.generation.lock().unwrap();
        *generation += 1;
        let generation = *generation;
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let repo = self.model.repo.clone();
        let task = cx.spawn(async move |this, cx| {
            let repo = repo.clone();
            let init_host = host.clone();
            let result = runtime
                .spawn(async move {
                    let branches = vcs_branches(&init_host, WindowRegistry::MAIN, None).await;
                    let info = vcs_branch_info(&init_host, WindowRegistry::MAIN, None).await;
                    (branches, info)
                })
                .await
                .unwrap_or_else(|e| {
                    (Err(ide_core::IdeError::internal(e.to_string())), Err(ide_core::IdeError::internal(e.to_string())))
                });
            let template = runtime
                .spawn(async move {
                    let (owner, name) = repo.split_once('/')?;
                    let request = GhApiRequest {
                        method: "POST".to_owned(),
                        endpoint: "graphql".to_owned(),
                        body: Some(
                            serde_json::json!({
                                "query": TEMPLATES_QUERY,
                                "variables": {"repoOwner": owner, "repoName": name}
                            })
                            .to_string(),
                        ),
                        paginate: false,
                        host: None,
                    };
                    gh_api(&host, WindowRegistry::MAIN, None, request)
                        .await
                        .ok()
                        .and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok())
                })
                .await
                .ok()
                .flatten()
                .and_then(|v| {
                    v["repository"]["pullRequestTemplates"].as_array()?.iter().find_map(|t| {
                        let body = t["body"].as_str()?;
                        (!body.trim().is_empty()).then_some(body.to_owned())
                    })
                });
            let _ = this.update_in(cx, move |panel, window, cx| {
                if *panel.generation.lock().unwrap() != generation {
                    return;
                }
                match result {
                    (Ok(branches), info) => {
                        let head = info.ok().and_then(|i| i.head).filter(|h| !h.is_empty());
                        let remote = panel.base_remote();
                        panel.model.branches = branches;
                        panel.model.direction = Some(default_direction(
                            &remote,
                            &panel.model.branches,
                            head.as_deref(),
                            panel.model.default_branch.as_deref(),
                        ));
                        panel.model.ready = true;
                        panel.model.init_error = None;
                        panel.model.template_loading = false;
                        if !panel.model.description_edited {
                            panel.model.description = template.clone().unwrap_or_default();
                            panel
                                .description_input
                                .update(cx, |state, cx| state.set_value(panel.model.description.as_str(), window, cx));
                        }
                        panel.reload_branches_state(cx);
                    }
                    (Err(e), _) => {
                        panel.model.init_error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        });
        self._task = Some(task);
    }

    /// The base remote of the connected repository: `origin` (store.ts:139
    /// baseRemote's fallback remote name).
    fn base_remote(&self) -> String {
        "origin".to_owned()
    }

    /// The state of the base branch picker, rebuilt when the branches move.
    fn base_select_state(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<SelectState<gpui_kit::component::select::SearchableVec<String>>>> {
        let remote = self.base_remote();
        let options = remote_branches_of(&self.model.branches, &remote);
        if options.is_empty() {
            self.base_select = None;
            return None;
        }
        let labels: Vec<String> = options.iter().map(|b| b.name.clone()).collect();
        let selected = self
            .model
            .direction
            .as_ref()
            .and_then(|d| d.base_branch.as_ref())
            .and_then(|b| labels.iter().position(|l| *l == b.name))
            .unwrap_or(0);
        let index = Some(gpui_kit::base::IndexPath::default().row(selected));
        let select = cx.new(|cx| {
            let mut state = gpui_kit::component::select::SelectState::new(
                gpui_kit::component::select::SearchableVec::new(labels),
                index,
                window,
                cx,
            );
            state.set_selected_index(index, window, cx);
            state
        });
        cx.subscribe(
            &select,
            |panel, _, event: &SelectEvent<gpui_kit::component::select::SearchableVec<String>>, cx| {
                if let gpui_kit::component::select::SelectEvent::Confirm(Some(label)) = event {
                    panel.apply_branch(true, label, cx);
                }
            },
        )
        .detach();
        self.base_select = Some(select);
        self.base_select.clone()
    }

    /// The state of the head branch picker (local first, then the remote).
    fn head_select_state(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<SelectState<gpui_kit::component::select::SearchableVec<String>>>> {
        let labels = self.head_choices();
        if labels.is_empty() {
            self.head_select = None;
            return None;
        }
        let selected = self
            .model
            .direction
            .as_ref()
            .and_then(|d| d.head_branch.as_ref())
            .and_then(|b| labels.iter().position(|l| *l == head_branch_name(b)))
            .unwrap_or(0);
        let index = Some(gpui_kit::base::IndexPath::default().row(selected));
        let select = cx.new(|cx| {
            let mut state = gpui_kit::component::select::SelectState::new(
                gpui_kit::component::select::SearchableVec::new(labels),
                index,
                window,
                cx,
            );
            state.set_selected_index(index, window, cx);
            state
        });
        cx.subscribe(
            &select,
            |panel, _, event: &SelectEvent<gpui_kit::component::select::SearchableVec<String>>, cx| {
                if let gpui_kit::component::select::SelectEvent::Confirm(Some(label)) = event {
                    panel.apply_branch(false, label, cx);
                }
            },
        )
        .detach();
        self.head_select = Some(select);
        self.head_select.clone()
    }

    /// "Create Pull Request" / "Create Draft Pull Request"
    /// (createFromForm, store.ts:408): the check must be OK; `gh_pr_create`
    /// pushes the head first when asked. A remote head needs no push;
    /// a local one pushes with `set_upstream` when it has no target.
    pub fn create(&mut self, draft: bool, cx: &mut Context<Self>) {
        if !can_create(self.model.check.as_ref(), self.model.creation.as_ref()) {
            return;
        }
        let Some(direction) = self.model.direction.clone() else { return };
        let (Some(base), Some(head)) = (direction.base_branch, direction.head_branch) else { return };
        self.model.draft = draft;
        self.model.creation = Some(CreationState::Collecting);
        cx.notify();
        let host = ipc::host(cx);
        let request = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request);
        let queue: Arc<Mutex<Vec<String>>> = Arc::default();
        let output_queue = queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            if let Some(line) = value.as_str() {
                output_queue.lock().unwrap().push(line.to_owned());
            }
        }));
        let channel = stream.ops_channel::<String>();
        let runtime = host.runtime.clone();
        let title = self.model.title.clone();
        let body = self.model.description.clone();
        let push = matches!(head, HeadBranch::Local { .. });
        let generation = *self.generation.lock().unwrap();
        let task = cx.spawn(async move |this, cx| {
            let _subscription = subscription;
            let result = runtime
                .spawn(async move {
                    gh_pr_create(
                        &host,
                        WindowRegistry::MAIN,
                        None,
                        request,
                        ide_github::CreatePullRequest {
                            // A blank title falls back to the branch name
                            // (operations.ts:391); the op rejects empty ones.
                            title,
                            body,
                            base: base.name,
                            draft,
                            push,
                        },
                        channel,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _lines: Vec<String> = std::mem::take(&mut *queue.lock().unwrap());
            let _ = this.update_in(cx, move |panel, _window, cx| {
                match result {
                    Ok(url) => {
                        panel.model.creation = Some(CreationState::Created);
                        // The PR number of `https://github.com/o/r/pull/123`
                        // (openPullRequest's tab, store.ts:436).
                        let number = url.rsplit('/').next().and_then(|s| s.parse().ok()).unwrap_or_default();
                        cx.emit(CreateEvent::Created { number });
                    }
                    Err(e) => {
                        if *panel.generation.lock().unwrap() == generation {
                            panel.model.creation = Some(CreationState::Error(e.to_string()));
                            cx.emit(CreateEvent::Failed { message: e.to_string() });
                        }
                    }
                }
                cx.notify();
            });
        });
        self._task = Some(task);
    }

    fn run_create(&mut self, draft: bool, cx: &mut Context<Self>) {
        self.create(draft, cx);
    }
}

impl Render for CreatePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let tx = i18n::text_catalogs(cx);

        if let Some(error) = self.model.init_error.clone() {
            return div()
                .id("github-create-error")
                .track_focus(&self.focus_handle.clone())
                .flex()
                .flex_col()
                .items_center()
                .gap(px(spacing.two))
                .p(px(spacing.four))
                .h_full()
                .child(
                    Label::new(error)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.danger()),
                )
                .child(
                    div()
                        .id("github-create-retry")
                        .role(Role::Button)
                        .tab_index(0)
                        .track_focus(&self.submit_handle.clone())
                        .aria_label(tx.tx("Retry", &[]))
                        .flex()
                        .items_center()
                        .h(px(24.0))
                        .px(px(spacing.two))
                        .rounded(px(radius.control))
                        .text_color(theme.ink_secondary())
                        .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                        .on_click(cx.listener(|panel, _e: &ClickEvent, _window, cx| panel.init(cx)))
                        .on_key_down(cx.listener(|panel, event: &KeyDownEvent, _window, cx| {
                            if event.keystroke.key == "enter" || event.keystroke.key == "space" {
                                panel.init(cx);
                            }
                        }))
                        .child(
                            Label::new(tx.tx("Retry", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small)),
                        ),
                )
                .into_any_element();
        }
        if !self.model.ready {
            return div()
                .id("github-create-loading")
                .track_focus(&self.focus_handle.clone())
                .flex()
                .items_center()
                .justify_center()
                .h_full()
                .child(
                    Label::new(tx.tx("Loading…", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element();
        }

        let repo = self.model.repo.clone();
        let select_hint = tx.tx("Select…", &[]);
        let base_text =
            self.model.direction.as_ref().and_then(|d| base_text(d, &repo)).unwrap_or_else(|| select_hint.clone());
        let head_text =
            self.model.direction.as_ref().and_then(|d| head_text(d, &repo)).unwrap_or_else(|| select_hint.clone());
        let base_label = tx.tx("Base branch", &[]);
        let head_label = tx.tx("Head branch", &[]);
        let create_label = tx.tx("Create Pull Request", &[]);
        let draft_label = tx.tx("Create Draft Pull Request", &[]);
        let changes_hint = tx.tx("Changes from", &[]);
        let changes_single = tx.tx("Changes", &[]);
        let commits_hint = tx.tx("{count} commits", &[("count", "0")]);
        let title_hint = tx.tx("Title", &[]);
        let description_hint = tx.tx("Description", &[]);
        let base_select = self.base_select_state(window, cx);
        let head_select = self.head_select_state(window, cx);
        let hover_palette = theme.palette;
        let focus_theme = theme.clone();
        let status_rows: Vec<String> = {
            let tx = i18n::text_catalogs(cx);
            status_lines(&self.model).iter().map(|line| line.text(tx)).collect()
        };
        let enabled = can_create(self.model.check.as_ref(), self.model.creation.as_ref());
        let draft_checked = self.model.draft;
        let changes_label = match self.model.commits.as_ref().map(|c| c.clone().ok().map(|v| v.len())) {
            Some(Some(1)) => changes_single.clone(),
            _ => changes_hint.clone(),
        };
        let commit_chooser = match self.model.commits.as_ref().and_then(Loadable::ok_ref) {
            Some(commits) if commits.len() > 1 => {
                // CommitChooser (ChangesPanel.tsx:97): `{n} commits`; the
                // chooser popup is the picker pattern, kept out of the row.
                let selected = self.model.selected_commit.clone();
                let text = selected
                    .as_ref()
                    .and_then(|id| commits.iter().find(|c| &c.id == id))
                    .map(|c| c.short_id.clone())
                    .unwrap_or_else(|| commits_hint.replace("{count}", &commits.len().to_string()));
                Label::new(text)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary())
                    .into_any_element()
            }
            _ => div().into_any_element(),
        };
        let commits_list = match self.model.commits.as_ref().and_then(Loadable::ok_ref) {
            Some(commits) => commits
                .iter()
                .take(3)
                .map(|c| {
                    Label::new(c.summary.as_str())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary())
                })
                .collect::<Vec<_>>(),
            None => Vec::new(),
        };
        // The changes list (ChangesPanel's ChangesTree): path rows with
        // the change kind's colour.
        let changes = self.model.changes.as_ref().and_then(Loadable::ok_ref).map(|c| c.to_vec()).unwrap_or_default();
        let pane_focus = self.focus_handle.clone();

        div()
            .id("github-create-panel")
            .track_focus(&self.focus_handle.clone())
            .key_context("githubCreate")
            .on_click(cx.listener(move |_panel, _e: &ClickEvent, window, cx| {
                window.focus(&pane_focus.clone(), cx);
            }))
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .p(px(spacing.three))
            .h_full()
            .overflow_y_scroll()
            // The direction selector (DirectionSelector.tsx:51).
            .child(
                div()
                    .id("github-create-direction")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(
                        Label::new(base_text)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new("←")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    )
                    .child(
                        Label::new(head_text)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .when_some(base_select, |row, select| {
                        row.child(
                            Select::new(&select)
                                .id("github-create-base-select")
                                .accessibility_label(base_label)
                                .appearance(true)
                                .w(px(140.0)),
                        )
                    })
                    .when_some(head_select, |row, select| {
                        row.child(
                            Select::new(&select)
                                .id("github-create-head-select")
                                .accessibility_label(head_label)
                                .appearance(true)
                                .w(px(140.0)),
                        )
                    }),
            )
            // The commits and changes (ChangesPanel.tsx:61).
            .child(
                div()
                    .id("github-create-changes")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .child(
                        div()
                            .id("github-create-changes-header")
                            .flex()
                            .items_center()
                            .gap(px(spacing.two))
                            .child(
                                Label::new(changes_label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            )
                            .child(commit_chooser),
                    )
                    .children(commits_list)
                    .children(changes.iter().enumerate().map(|(index, change)| {
                        let color = crate::vcs::ChangeKind::from(change.kind).token(&theme);
                        let title = match &change.old_path {
                            Some(old) => format!("{} → {}", old, change.path),
                            None => change.path.clone(),
                        };
                        div().id(("github-create-change", index)).flex().items_center().gap(px(spacing.one)).child(
                            Label::new(title)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(color),
                        )
                    })),
            )
            // The title and description (CreatePanel.tsx:107 TextPanel).
            .child(
                div()
                    .id("github-create-text")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .child(
                        Label::new(title_hint.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    )
                    .child(div().id("github-create-title").child(self.title_input.clone()))
                    .child(
                        Label::new(description_hint.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    )
                    .child(div().id("github-create-description").child(self.description_input.clone())),
            )
            // The status line (CreatePanel.tsx:202).
            .when(!status_rows.is_empty(), |pane| {
                pane.child(div().id("github-create-status").flex().flex_col().gap(px(spacing.half)).children(
                    status_rows.into_iter().map(|line| {
                        Label::new(line)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary())
                    }),
                ))
            })
            // The create actions (CreatePanel.tsx:249 CreateButton).
            .child(
                div()
                    .id("github-create-actions")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(
                        div()
                            .id("github-create-submit")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.submit_handle.clone())
                            .aria_label(create_label.clone())
                            .flex()
                            .items_center()
                            .h(px(24.0))
                            .px(px(spacing.two))
                            .rounded(px(radius.control))
                            .text_color(if enabled { theme.ink_secondary() } else { theme.ink_muted() })
                            .hover(move |s| {
                                if enabled { s.bg(hover_palette.bg_tree_hover).text_color(hover_palette.fg) } else { s }
                            })
                            .focus_visible(|s| s.border_1().border_color(focus_theme.focus_ring()))
                            .on_click(cx.listener(move |panel, _e: &ClickEvent, _window, cx| {
                                panel.run_create(false, cx);
                            }))
                            .on_key_down(cx.listener(move |panel, event: &KeyDownEvent, _window, cx| {
                                if enabled && (event.keystroke.key == "enter" || event.keystroke.key == "space") {
                                    panel.run_create(false, cx);
                                }
                            }))
                            .child(
                                Label::new(create_label.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    )
                    .child(
                        div()
                            .id("github-create-draft")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.submit_handle.clone())
                            .aria_label(draft_label.clone())
                            .flex()
                            .items_center()
                            .h(px(24.0))
                            .px(px(spacing.two))
                            .rounded(px(radius.control))
                            .text_color(if enabled { theme.ink_secondary() } else { theme.ink_muted() })
                            .hover(move |s| {
                                if enabled { s.bg(hover_palette.bg_tree_hover).text_color(hover_palette.fg) } else { s }
                            })
                            .focus_visible(|s| s.border_1().border_color(focus_theme.focus_ring()))
                            .on_click(cx.listener(move |panel, _e: &ClickEvent, _window, cx| {
                                panel.run_create(true, cx);
                            }))
                            .on_key_down(cx.listener(move |panel, event: &KeyDownEvent, _window, cx| {
                                if enabled && (event.keystroke.key == "enter" || event.keystroke.key == "space") {
                                    panel.run_create(true, cx);
                                }
                            }))
                            .child(
                                Label::new(draft_label.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    )
                    .child(
                        Checkbox::new("github-create-draft-toggle")
                            .accessibility_label(draft_label.clone())
                            .checked(draft_checked)
                            .on_click(cx.listener(|panel, value: &bool, _window, cx| {
                                panel.model.draft = *value;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_vcs::Branch;

    fn branch(name: &str, remote: bool, upstream: Option<&str>) -> Branch {
        Branch {
            name: name.into(),
            remote,
            current: !remote && name == "feature",
            upstream: upstream.map(str::to_owned),
            tracked_tip: None,
            ahead: 0,
            behind: 0,
            outgoing: None,
            last_commit_ms: 0.0,
            // The branch and its upstream sit on the same commit unless the
            // test wants otherwise.
            commit: name.rsplit('/').next().unwrap_or(name).into(),
        }
    }

    fn commit(id: &str, summary: &str) -> ide_vcs::Commit {
        ide_vcs::Commit {
            id: id.into(),
            short_id: id.into(),
            parents: Vec::new(),
            graph_parents: None,
            graph_dashed: Vec::new(),
            history_path: None,
            log_position: None,
            log_total: None,
            log_merge_time_ms: None,
            graph_boundary_parents: Vec::new(),
            on_current_branch: None,
            author: "ann".into(),
            email: "a@b".into(),
            committer: "ann".into(),
            committer_email: "a@b".into(),
            time_ms: 0.0,
            summary: summary.into(),
            message: summary.into(),
            message_truncated: false,
            refs: Vec::new(),
            commit_time_ms: 0.0,
            dashed: Vec::new(),
        }
    }

    #[test]
    fn split_remote_branch_longest_remote_wins() {
        // create/model.ts:32.
        let r = split_remote_branch("origin/main", &["origin", "orig"]).unwrap();
        assert_eq!(r, RemoteBranchRef { remote: "origin".into(), name: "main".into() });
        assert_eq!(split_remote_branch("main", &["origin"]), None);
    }

    #[test]
    fn remote_and_local_branch_lists_are_sorted_and_filtered() {
        // create/model.ts:52 / :63; the HEAD pointer is left out.
        let branches = vec![
            branch("origin/b", true, None),
            branch("origin/HEAD", true, None),
            branch("origin/a", true, None),
            branch("zeta", false, None),
            branch("alpha", false, None),
        ];
        let remote = remote_branches_of(&branches, "origin");
        assert_eq!(remote.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        let local = local_branches_of(&branches);
        assert_eq!(local.iter().map(head_branch_name).collect::<Vec<_>>(), ["alpha", "zeta"]);
    }

    #[test]
    fn default_base_branch_prefers_repo_default_then_master_then_main() {
        // create/model.ts:74.
        let branches = vec![
            branch("origin/main", true, None),
            branch("origin/master", true, None),
            branch("origin/dev", true, None),
        ];
        let d = default_base_branch(&branches, "origin", Some("dev")).unwrap();
        assert_eq!(d.name, "dev");
        let d = default_base_branch(&branches, "origin", None).unwrap();
        assert_eq!(d.name, "master");
        let branches = vec![branch("origin/main", true, None), branch("origin/x", true, None)];
        let d = default_base_branch(&branches, "origin", None).unwrap();
        assert_eq!(d.name, "main");
    }

    #[test]
    fn default_direction_heads_the_current_branch() {
        // create/model.ts:113.
        let branches = vec![
            branch("origin/main", true, None),
            branch("feature", false, Some("origin/feature")),
            branch("other", false, None),
        ];
        let d = default_direction("origin", &branches, Some("feature"), Some("main"));
        assert_eq!(d.base_branch.as_ref().unwrap().name, "main");
        assert_eq!(head_branch_name(d.head_branch.as_ref().unwrap()), "feature");
    }

    #[test]
    fn title_follows_the_only_commit_else_the_branch() {
        // create/model.ts:154.
        let head = HeadBranch::Local { name: "feature".into() };
        assert_eq!(generate_title(&[commit("a", "One")], &head), "One");
        assert_eq!(generate_title(&[commit("a", "One"), commit("b", "Two")], &head), "feature");
    }

    #[test]
    fn push_target_and_needs_push() {
        // create/model.ts:167 / :178.
        let branches = vec![
            branch("feature", false, Some("origin/feature")),
            branch("origin/feature", true, None),
            branch("local", false, None),
        ];
        let target = push_target(&branches, "feature", "origin").unwrap();
        assert_eq!(target.name, "feature");
        assert!(!needs_push(&branches, "feature", &target));
        assert!(push_target(&branches, "local", "origin").is_none());
        assert!(needs_push(&branches, "local", &target));
    }

    #[test]
    fn clean_up_branch_name_matches_the_validator() {
        // create/model.ts:187: illegal characters become `_`, leading and
        // trailing separators drop, `.lock` endings break up.
        assert_eq!(clean_up_branch_name(" feature "), "feature");
        assert_eq!(clean_up_branch_name("fea ture"), "fea_ture");
        assert_eq!(clean_up_branch_name("-feature."), "feature");
        assert_eq!(clean_up_branch_name("feature.lock"), "feature_lock");
    }

    #[test]
    fn check_branches_order_of_verdicts() {
        // create/model.ts:205: tracking base, no commits, existing, ok.
        let base = RemoteBranchRef { remote: "origin".into(), name: "main".into() };
        let head = HeadBranch::Local { name: "feature".into() };
        let tracked = Some(RemoteBranchRef { remote: "origin".into(), name: "main".into() });
        assert_eq!(
            check_branches(&base, &head, tracked.as_ref(), &[commit("a", "One")], None),
            BranchesCheck::NoChanges { base: "main".into(), head: "feature".into() }
        );
        assert_eq!(
            check_branches(&base, &head, None, &[], None),
            BranchesCheck::NoChanges { base: "main".into(), head: "feature".into() }
        );
        assert_eq!(
            check_branches(&base, &head, None, &[commit("a", "One")], Some(7)),
            BranchesCheck::AlreadyExists { number: 7 }
        );
        assert_eq!(check_branches(&base, &head, None, &[commit("a", "One")], None), BranchesCheck::Ok);
    }

    #[test]
    fn can_create_needs_ok_check_and_idle_creation() {
        // store.ts:368.
        assert!(can_create(Some(&Loadable::Ok(BranchesCheck::Ok)), None));
        assert!(!can_create(Some(&Loadable::Ok(BranchesCheck::Ok)), Some(&CreationState::Creating)));
        assert!(can_create(Some(&Loadable::Ok(BranchesCheck::Ok)), Some(&CreationState::Error("x".into()))));
        assert!(!can_create(
            Some(&Loadable::Ok(BranchesCheck::NoChanges { base: "m".into(), head: "f".into() })),
            None
        ));
        assert!(!can_create(Some(&Loadable::Loading), None));
        assert!(!can_create(None, None));
    }

    #[test]
    fn commit_description_takes_the_part_after_the_blank_line() {
        // create/model.ts:221.
        assert_eq!(commit_description("subject\n\nbody"), "body");
        assert_eq!(commit_description("subject"), "");
    }

    #[test]
    fn status_lines_follow_the_check_and_creation() {
        // CreatePanel.tsx:202: one row per state, check first.
        let mut model = CreateModel {
            check: Some(Loadable::Loading),
            creation: Some(CreationState::Pushing),
            ..CreateModel::default()
        };
        let lines = status_lines(&model);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].key, "Checking pull request branches");
        assert_eq!(lines[1].key, "Pushing a pull request branch");
        model.check = Some(Loadable::Ok(BranchesCheck::Ok));
        model.creation = None;
        assert!(status_lines(&model).is_empty());
        model.check = Some(Loadable::Ok(BranchesCheck::AlreadyExists { number: 12 }));
        let lines = status_lines(&model);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].key, "#{n}");
        assert_eq!(lines[1].params[0].1, "12");
        model.check = Some(Loadable::Ok(BranchesCheck::NoChanges { base: "main".into(), head: "feature".into() }));
        let lines = status_lines(&model);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].key, "No changes between '{base}' and '{head}'");
        assert_eq!(lines[0].params[0].1, "main");
        assert_eq!(lines[0].params[1].1, "feature");
    }

    #[test]
    fn base_and_head_texts_join_repo_and_branch() {
        // create/model.ts:136 / :143.
        let d = Direction {
            base_remote: "origin".into(),
            base_branch: Some(RemoteBranchRef { remote: "origin".into(), name: "main".into() }),
            head_remote: Some("origin".into()),
            head_branch: Some(HeadBranch::Local { name: "feature".into() }),
        };
        assert_eq!(base_text(&d, "o/r").unwrap(), "o/r:main");
        assert_eq!(head_text(&d, "o/r").unwrap(), "o/r:feature");
        assert_eq!(
            commits_range(d.base_branch.as_ref().unwrap(), d.head_branch.as_ref().unwrap()),
            "origin/main..feature"
        );
    }

    #[test]
    fn tracked_head_resolves_local_and_remote() {
        // create/model.ts:95.
        let branches = vec![branch("feature", false, Some("origin/feature"))];
        let tracked = tracked_head(&HeadBranch::Local { name: "feature".into() }, &branches, &["origin"]).unwrap();
        assert_eq!(tracked.name, "feature");
        let remote = HeadBranch::Remote(RemoteBranchRef { remote: "origin".into(), name: "x".into() });
        assert_eq!(tracked_head(&remote, &[], &[]).unwrap().name, "x");
    }
}
