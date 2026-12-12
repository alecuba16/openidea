//! GitHub Pull Requests tool window pane (wave 6b B9): the connection gate
//! (GithubConnectionGate.tsx) plus the PR list with its search field and
//! filter row (ListPanel.tsx / SearchPanel.tsx / PullRequestRow.tsx). The
//! model lives in model.rs; this file is thin render + host-op hops.
//!
//! Host ops (ide-host ops/github.rs): `gh_availability` :48 on load and Retry,
//! `gh_pr_list` :59 for the list (the model's `PrListQuery` carries the
//! search), `gh_api` :168 for the paged `issueSearch` GraphQL, `gh_account_repos`
//! :43 for the repository picker, and ops/project.rs `gh_project_account_status`
//! :599 / `gh_set_project_account` :616 for the account row
//! (`github.changeRepository`, GHPRSwitchRemoteAction). `gh_pr_checkout` :92
//! streams its output for the checkout action.
//!
//! Deferred, honestly: PR details tabs, hover balloons, the sign-in dialog
//! (B10+ / follow-on slices).

use super::model::{
    AccountRepos, AccountStatus, GateState, GithubModel, ListPaging, PrRow, PrSearchReviewState, PrSearchSort,
    PrSearchState, PrSearchValue, QuickFilter, RepositoryCoordinates,
};
use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::gpui::AnyElement;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::github_auth::GhProjectAccountStatus;
use ide_host::ops::github::{gh_account_repos, gh_api, gh_availability, gh_pr_checkout, gh_pr_list};
use ide_host::ops::project::{gh_project_account_status, gh_set_project_account};
use ide_host::ops::vcs::vcs_remotes;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// Reference row height, --h-row (tokens.css:354) / 22px compact (:1593).
pub const ROW_HEIGHT: f32 = 24.0;

/// Toolbar strip height, the run pane's rhythm.
const TOOLBAR_HEIGHT: f32 = 30.0;

/// The filter row's height (SearchPanel.tsx chips row).
const FILTER_ROW_HEIGHT: f32 = 28.0;

/// The checkout's output lines, drained on the main thread like the run
/// pane's console queue.
type CheckoutQueue = Arc<Mutex<Vec<String>>>;

/// What the pane tells the shell: a checkout finished (VcsChanged follows
/// from the host; the shell may want to refresh git state), or the account
/// row changed (the connection re-resolves, GithubConnectionGate's
/// `revision` bump).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GithubPaneEvent {
    CheckedOut { number: u32 },
    CheckoutFailed { number: u32, message: String },
    AccountChanged,
}

impl EventEmitter<GithubPaneEvent> for GithubPane {}

/// A content tab of the tool window (store.ts:17 GhTab): the list tab is
/// always there and not closable, the New Pull Request tab opens at most
/// once. PR `#N` tabs are editor-kind tabs in this shell (timeline mounts,
/// main.rs open_kind_tab), not pane tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GhTab {
    Create,
}

/// A tab's identity (store.ts:18 GhTabId).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum GhTabId {
    #[default]
    List,
    Create,
}

impl GhTab {
    pub fn id(&self) -> GhTabId {
        match self {
            Self::Create => GhTabId::Create,
        }
    }
}

/// `parseGitHubRemote` (data/model.ts:421-439): `owner/name` of a GitHub
/// remote URL — https, ssh or scp-like — else `None`. The shell's
/// connection is always github.com (the host availability resolves it),
/// so no Enterprise host list is carried.
fn parse_github_remote(url: &str) -> Option<(String, String)> {
    let url = url.trim();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("git://"))
        .or_else(|| url.strip_prefix("ssh://"))?;
    let rest = rest.rsplit_once('@').map_or(rest, |(_, r)| r);
    let (host, path) = rest.split_once([':', '/'])?;
    let host = host.trim_start_matches("www.").trim_start_matches("ssh.");
    if !host.eq_ignore_ascii_case("github.com") && !host.eq_ignore_ascii_case("ssh.github.com") {
        return None;
    }
    let mut parts = path.trim_end_matches("/").trim_end_matches(".git").split('/');
    let owner = parts.next()?.to_owned();
    let name = parts.next()?.to_owned();
    if parts.next().is_some() || owner.is_empty() || name.is_empty() {
        return None;
    }
    Some((owner, name))
}

/// `repositoryDisplayName` (data/model.ts:407-414): `owner/name` while the
/// project's GitHub remotes span owners, else just the name.
fn repository_display_name(remotes: &[ide_vcs::Remote], repo: &RepositoryCoordinates) -> String {
    let owners: Vec<String> = remotes
        .iter()
        .filter_map(|r| parse_github_remote(r.resolved_url.as_deref().unwrap_or(&r.url)))
        .map(|(owner, _)| owner)
        .collect();
    let show_owner = owners.len() > 1 && owners.iter().any(|o| o != &owners[0]);
    if show_owner { format!("{}/{}", repo.owner, repo.name) } else { repo.name.clone() }
}

/// The pane: focus root, connection gate, search field, filter chips, PR
/// rows. The constructor is `github_pane` (run/pane.rs's `run_pane` shape).
pub struct GithubPane {
    theme: IslandsTheme,
    pub model: GithubModel,
    /// The search field (find pane's query input pattern).
    search_input: Entity<InputState>,
    /// The paged list (data/batches.ts): rows accumulate page by page.
    pub paging: ListPaging,
    /// The selected row (checkout acts on it).
    selected: Option<u32>,
    /// The account select of the account row (data/account.ts).
    account_select: Option<Entity<SelectState<Vec<String>>>>,
    /// The account status of the last `gh_project_account_status`.
    account: Option<AccountStatus>,
    /// The project's git remotes (repository.ts:173 projectGitHubRemotes),
    /// for the list tab's repository label.
    remotes: Vec<ide_vcs::Remote>,
    /// The repository picker: `gh_account_repos` answers, kept while open.
    repos: Option<AccountRepos>,
    /// A fetch or checkout is in flight.
    busy: bool,
    /// The mounted New Pull Request panel (`github.createPullRequest`'s
    /// tab, store.ts:51 openCreateTab — one at most).
    create_tab: Option<Entity<super::create::CreatePanel>>,
    /// The open content tabs beyond the list (store.ts:21 `tabs`).
    tabs: Vec<GhTab>,
    /// The selected tab (store.ts:22 `active`).
    active: GhTabId,
    /// The tab that was active before the current one: returning to the
    /// list refreshes it (PullRequestsToolWindow.tsx:63-65 useOnShown).
    prev_active: GhTabId,
    /// The running checkout's banner title (data/local.ts useGhBusy
    /// `busy.title`; `Checking out #N…`).
    busy_title: Option<String>,
    /// The banner's request id (data/local.ts:46 cancelBusy's cancel).
    busy_request: Option<ide_core::RequestId>,
    focus_handle: FocusHandle,
    refresh_handle: FocusHandle,
    checkout_handle: FocusHandle,
    quick_filter_handle: FocusHandle,
    state_chip_handle: FocusHandle,
    review_chip_handle: FocusHandle,
    sort_chip_handle: FocusHandle,
    account_row_handle: FocusHandle,
    scroll_handle: gpui_kit::gpui::ScrollHandle,
    /// The streamed checkout output, drained into `checkout_lines`.
    checkout_queue: CheckoutQueue,
    checkout_lines: Arc<Mutex<Vec<String>>>,
    _drain: Option<Task<()>>,
    /// The `VcsChanged` subscription (RAII, dropped with the pane); the
    /// checkout op emits it when it moves HEAD.
    _vcs_watch: ipc::Subscription,
    _event_task: Option<Task<()>>,
}

/// Convenience constructor mirroring run/pane.rs's `run_pane`.
pub fn github_pane(window: &mut Window, cx: &mut App) -> Entity<GithubPane> {
    cx.new(|cx| GithubPane::new(window, cx))
}

impl GithubPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search pull requests", &[])));
        cx.subscribe(&search_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let checkout_queue: CheckoutQueue = Arc::default();
        let checkout_lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let _vcs_watch = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "vcsChanged",
            Arc::new(|_event: &ide_core::IdeEvent| {}),
        );
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: GithubModel { search: PrSearchValue::open(), ..Default::default() },
            search_input,
            paging: ListPaging::new(),
            selected: None,
            account_select: None,
            account: None,
            remotes: Vec::new(),
            repos: None,
            busy: false,
            create_tab: None,
            tabs: Vec::new(),
            active: GhTabId::List,
            prev_active: GhTabId::List,
            busy_title: None,
            busy_request: None,
            focus_handle: cx.focus_handle(),
            refresh_handle: tabbable(cx),
            checkout_handle: tabbable(cx),
            quick_filter_handle: tabbable(cx),
            state_chip_handle: tabbable(cx),
            review_chip_handle: tabbable(cx),
            sort_chip_handle: tabbable(cx),
            account_row_handle: tabbable(cx),
            scroll_handle: gpui_kit::gpui::ScrollHandle::new(),
            checkout_queue,
            checkout_lines,
            _drain: None,
            _vcs_watch,
            _event_task: None,
        }
        .load_account(cx)
    }

    /// The account row's `gh_project_account_status` (ops/project.rs:599):
    /// the pane loads it on construction like data/account.ts
    /// `loadProjectGithubAccount`, plus the project's git remotes for the
    /// list tab's repository label (repository.ts:173 projectGitHubRemotes).
    fn load_account(mut self, cx: &mut Context<Self>) -> Self {
        let host = ipc::host(cx);
        let remotes_host = host.clone();
        let runtime = host.runtime.clone();
        let task = cx.spawn(async move |this, cx| {
            let result =
                runtime.spawn(async move { gh_project_account_status(&host, WindowRegistry::MAIN).await }).await;
            let remotes =
                runtime.spawn(async move { vcs_remotes(&remotes_host, WindowRegistry::MAIN, None).await }).await;
            let _ = this.update_in(cx, |pane, _window, _cx| {
                if let Ok(Ok(ref status)) = result {
                    let status: &GhProjectAccountStatus = status;
                    pane.account = Some(AccountStatus {
                        gh_installed: status.gh_installed,
                        accounts: status.accounts.iter().map(|a| (a.login.clone(), a.active)).collect(),
                        configured_account: status.configured_account.clone(),
                        effective_account: status.effective_account.clone(),
                        suggested_account: status.suggested_account.clone(),
                    });
                }
                if let Ok(Ok(ref list)) = remotes {
                    pane.remotes = list.clone();
                }
            });
        });
        self._event_task = Some(task);
        self
    }

    /// The account select entity, built when the account row first renders
    /// (data/account.ts projectAccountOptions).
    fn account_select_state(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<SelectState<Vec<String>>>> {
        if self.account_select.is_none() {
            let account = self.account.clone()?;
            let options = account.options();
            let labels: Vec<String> = options.iter().map(|o| o.label.clone()).collect();
            let index = Some(gpui_kit::base::IndexPath::default().row(account.selected_index()));
            let select = cx.new(|cx| {
                let mut state = SelectState::new(labels, index, window, cx);
                state.set_selected_index(index, window, cx);
                state
            });
            cx.subscribe(&select, |pane, _, event: &SelectEvent<Vec<String>>, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    pane.apply_account_choice(label.clone(), cx);
                }
            })
            .detach();
            self.account_select = Some(select);
        }
        self.account_select.clone()
    }

    /// One account choice applied (data/account.ts setProjectGithubAccount):
    /// `gh_set_project_account` (ops/project.rs:616) writes the login, the
    /// returned status folds back, and the connection re-resolves.
    fn apply_account_choice(&mut self, label: String, cx: &mut Context<Self>) {
        let Some(account) = self.account.clone() else { return };
        let login = account.options().into_iter().find(|o| o.label == label).map(|o| o.value).unwrap_or_default();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.busy = true;
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let result =
                runtime.spawn(async move { gh_set_project_account(&host, WindowRegistry::MAIN, login).await }).await;
            let _ = this.update_in(cx, |pane, _window, cx| {
                pane.busy = false;
                if let Ok(Ok(status)) = result {
                    let status: &GhProjectAccountStatus = &status;
                    pane.account = Some(AccountStatus {
                        gh_installed: status.gh_installed,
                        accounts: status.accounts.iter().map(|a| (a.login.clone(), a.active)).collect(),
                        configured_account: status.configured_account.clone(),
                        effective_account: status.effective_account.clone(),
                        suggested_account: status.suggested_account.clone(),
                    });
                    pane.account_select = None;
                    pane.refresh(cx);
                    cx.emit(GithubPaneEvent::AccountChanged);
                }
                cx.notify();
            });
        });
        self._event_task = Some(task);
    }

    /// `refreshConnection` (data/repository.ts:189) + `reloadList`
    /// (data/list.ts): availability first, then the list when the gate is
    /// ready. Runs on the host runtime; only the fold hops back.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.busy = true;
        cx.notify();
        let search = self.model.search.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    let gate = gh_availability(&host, WindowRegistry::MAIN, None)
                        .await
                        .map(|a| GateState::from_availability(&a))
                        .unwrap_or_else(GateState::from_error);
                    let list = if gate.is_ready() {
                        gh_pr_list(&host, WindowRegistry::MAIN, None, search.list_query()).await.ok()
                    } else {
                        None
                    };
                    (gate, list)
                })
                .await;
            let (gate, list) = match result {
                Ok(pair) => pair,
                Err(e) => (GateState::from_error(ide_core::IdeError::internal(e.to_string())), None),
            };
            let _ = this.update_in(cx, |pane, _window, cx| {
                pane.model.set_availability(gate);
                match list {
                    Some(rows) => pane.model.apply_list(&rows),
                    None if pane.model.gate.is_ready() => pane.model.set_error("Can't load pull requests".to_string()),
                    _ => {}
                }
                pane.busy = false;
                cx.notify();
            });
        });
        self._event_task = Some(task);
        self.load_repos(cx);
    }

    /// The repository picker's `gh_account_repos` (ops/github.rs:43): loaded
    /// once per pane, most recently pushed first (the host sorts).
    fn load_repos(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime.spawn(async move { gh_account_repos().await }).await;
            let _ = this.update_in(cx, |pane, _window, cx| {
                if let Ok(Ok(repos)) = result {
                    pane.repos = Some(AccountRepos::from_account_repos(&repos));
                    cx.notify();
                }
            });
        });
        self._event_task = Some(task);
    }

    /// The repository picker's rows (GithubConnectionGate's repository
    /// select): the current repository plus the account's others, one per
    /// GitHub repository (`gh_account_repos`).
    pub fn repo_choices(&self) -> Vec<RepositoryChoice> {
        let mut out = Vec::new();
        if let GateState::Ready { repo, .. } = &self.model.gate {
            out.push(RepositoryChoice { name: repo.name_with_owner(), current: true });
        }
        if let Some(AccountRepos::Ready { repos }) = &self.repos {
            for repo in repos {
                if !out.iter().any(|c| c.name == repo.name_with_owner()) {
                    out.push(RepositoryChoice { name: repo.name_with_owner(), current: false });
                }
            }
        }
        out
    }

    /// The next `issueSearch` page (api/requests.ts:240 searchPullRequests
    /// through `gh_api`): the cursor rides the variables. The page folds
    /// into `paging`; more load while `!done` and the scroll crosses 70%.
    fn load_next_page(&mut self, cx: &mut Context<Self>) {
        if self.paging.loading || self.paging.done || !self.model.gate.is_ready() {
            return;
        }
        let GateState::Ready { repo, .. } = self.model.gate.clone() else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let search = self.model.search.clone();
        let cursor = self.paging.cursor.clone();
        self.paging.loading = true;
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    let variables = super::model::issue_search_variables(&repo, &search, cursor.as_deref());
                    let request = super::model::graphql_request(super::model::ISSUE_SEARCH_QUERY, &variables);
                    gh_api(&host, WindowRegistry::MAIN, None, request).await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, |pane, _window, cx| {
                match result.ok().as_deref().and_then(super::model::parse_issue_search_page) {
                    Some(page) => pane.paging.apply_page(&page),
                    None => pane.paging.fail(),
                }
                pane.model.loaded = true;
                cx.notify();
            });
        });
        self._event_task = Some(task);
    }

    /// Enter in the search field: apply the typed text to the current search
    /// (SearchPanel.tsx onKeyDown -> withQuery), then reload.
    fn apply_search(&mut self, cx: &mut Context<Self>) {
        let text = self.search_input.read(cx).value().to_string();
        let next = self.model.search.with_query(&text);
        self.apply(next, cx);
    }

    /// One search value applied (SearchPanel.tsx `apply`): a change reloads
    /// from scratch (data/list.ts setListSearch), including the paging.
    fn apply(&mut self, search: PrSearchValue, cx: &mut Context<Self>) {
        let changed = search != self.model.search;
        self.model.set_search(search);
        self.selected = None;
        if changed {
            self.paging = ListPaging::new();
            self.refresh(cx);
            self.load_next_page(cx);
        }
        cx.notify();
    }

    /// One quick filter applied (SearchPanel.tsx QuickFilterButton run ->
    /// `apply(q.filter)`), scoped to the signed-in login (list/model.ts:33).
    fn apply_quick_filter(&mut self, filter: QuickFilter, cx: &mut Context<Self>) {
        let login = self
            .model
            .gate
            .login()
            .or_else(|| self.account.as_ref().and_then(|a| a.effective_account.clone()))
            .unwrap_or_default();
        self.apply(filter.search(&login), cx);
    }

    /// The State chip's next option (SearchPanel.tsx OptionChip STATE_OPTIONS).
    fn cycle_state(&mut self, cx: &mut Context<Self>) {
        let next = match self.model.search.state {
            Some(PrSearchState::Open) | None => Some(PrSearchState::Closed),
            Some(PrSearchState::Closed) => Some(PrSearchState::Merged),
            Some(PrSearchState::Merged) => None,
        };
        let mut next_search = self.model.search.clone();
        next_search.state = next;
        self.apply(next_search, cx);
    }

    /// The Review chip's next option (REVIEW_OPTIONS, list/model.ts:65).
    fn cycle_review(&mut self, cx: &mut Context<Self>) {
        let order = [
            None,
            Some(PrSearchReviewState::NoReview),
            Some(PrSearchReviewState::Required),
            Some(PrSearchReviewState::Approved),
            Some(PrSearchReviewState::ChangesRequested),
            Some(PrSearchReviewState::ReviewedByMe),
            Some(PrSearchReviewState::NotReviewedByMe),
            Some(PrSearchReviewState::AwaitingReview),
        ];
        let current = order.iter().position(|o| *o == self.model.search.review_state).unwrap_or(0);
        let next = order[(current + 1) % order.len()].clone();
        let mut next_search = self.model.search.clone();
        next_search.review_state = next;
        self.apply(next_search, cx);
    }

    /// The Sort chip's next option (SORT_OPTIONS, list/model.ts:75).
    fn cycle_sort(&mut self, cx: &mut Context<Self>) {
        let order = [
            None,
            Some(PrSearchSort::Newest),
            Some(PrSearchSort::Oldest),
            Some(PrSearchSort::MostCommented),
            Some(PrSearchSort::LeastCommented),
            Some(PrSearchSort::RecentlyUpdated),
            Some(PrSearchSort::LeastRecentlyUpdated),
        ];
        let current = order.iter().position(|o| *o == self.model.search.sort).unwrap_or(0);
        let next = order[(current + 1) % order.len()];
        let mut next_search = self.model.search.clone();
        next_search.sort = next;
        self.apply(next_search, cx);
    }

    /// The pane's focus root (DebugPane's accessor shape): the shell focuses
    /// this when the tool window activates, and reads it for contains_focused.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Whether the pane (or a child inside it) holds focus.
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// The selected row's PR number, `github.pullRequest.showTimeline`'s
    /// target (index.ts:220-226 resolves the row the pane selected).
    pub fn selected_pr(&self) -> Option<u32> {
        self.selected
    }

    /// The selected row itself (the shell's github.pullRequest.* arms read
    /// its URL and title; the row-menu arg shape of runtime.ts's runs).
    pub fn selected_row(&self) -> Option<PrRow> {
        let number = self.selected?;
        self.model.rows.iter().find(|row| row.number == number).cloned()
    }

    /// The selected row's URL (withPullRequest's prUrl, local.ts:55):
    /// the `withPullRequest` rows act on it (openInBrowser / copyUrl).
    pub fn selected_pr_url(&self) -> Option<String> {
        Some(self.selected_row()?.url)
    }

    /// newIssue's page URL (issues/actions.ts:18):
    /// `${repository.url}/issues/new/choose`, from the gate's repository.
    pub fn new_issue_url(&self) -> Option<String> {
        match &self.model.gate {
            GateState::Ready { repo, .. } => {
                Some(format!("https://github.com/{}/issues/new/choose", repo.name_with_owner()))
            }
            _ => None,
        }
    }

    /// `githubPrTab` (toolwindow/store.ts:73-74): the pane's active tab
    /// as the tab-specific shortcut gates read it ("list" or "create");
    /// "pr" comes from the shell's mounted timeline tab.
    pub fn pr_tab(&self) -> &'static str {
        match self.active {
            GhTabId::List => "list",
            GhTabId::Create => "create",
        }
    }

    /// `github.selectOpenedPullRequest` (open.ts:38): the pane selects the PR
    /// whose timeline is the active editor. The shell calls this with the
    /// timeline's number; the row is selected (and scrolled into view by the
    /// row focus) without reopening the timeline.
    pub fn select_opened_pull_request(&mut self, number: u32, cx: &mut Context<Self>) {
        self.selected = Some(number);
        cx.notify();
    }

    /// `github.checkoutPullRequest` (index.ts:137) on the list's selection —
    /// the same funnel the row's checkout button takes.
    pub fn checkout_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            self.checkout_selected(window, cx);
        }
    }

    /// `github.createPullRequest` (open.ts:47 openCreatePullRequest) mounts
    /// the New Pull Request tab once (store.ts:51 openCreateTab); the pane
    /// keeps the mounted panel entity so a second invocation selects, the
    /// create tab does not stack.
    pub fn open_create_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.create_tab.is_none() {
            self.create_tab = Some(super::create::create_panel(window, cx));
        }
        if !self.tabs.contains(&GhTab::Create) {
            self.tabs.push(GhTab::Create);
        }
        self.select_tab(GhTabId::Create, cx);
    }

    /// store.ts:33 selectTab.
    pub fn select_tab(&mut self, id: GhTabId, cx: &mut Context<Self>) {
        if self.active != id {
            self.prev_active = self.active.clone();
            // Returning to the list re-shown refreshes it
            // (PullRequestsToolWindow.tsx:62-65 useOnShown -> reloadList).
            let returning_to_list = id == GhTabId::List && self.prev_active != GhTabId::List;
            self.active = id;
            if returning_to_list && self.model.loaded && !self.busy {
                self.refresh(cx);
            }
            cx.notify();
        }
    }

    /// store.ts:44 closeTab: a closed tab's neighbour (here: the list)
    /// becomes active.
    pub fn close_tab(&mut self, id: GhTabId, cx: &mut Context<Self>) {
        if id == GhTabId::List {
            return;
        }
        if let Some(i) = self.tabs.iter().position(|t| t.id() == id) {
            self.tabs.remove(i);
        }
        if self.active == id {
            self.select_tab(GhTabId::List, cx);
        }
    }

    /// The close-all of the tab strip's context menu
    /// (PullRequestsToolWindow.tsx:88-95 tabMenu: Close Other Tabs on the
    /// list is disabled, on a tab closes every other one).
    pub fn close_other_tabs(&mut self, keep: GhTabId, cx: &mut Context<Self>) {
        self.tabs.retain(|t| t.id() == keep);
        if self.active != keep && self.active != GhTabId::List {
            self.select_tab(GhTabId::List, cx);
        }
    }

    /// data/local.ts:45 cancelBusy: the banner's Cancel button stops the
    /// running checkout through its request id.
    pub fn cancel_busy(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.busy_request.take() {
            ipc::host(cx).cancel_request(request);
        }
        cx.notify();
    }

    /// The mounted New Pull Request panel, if any (the tab strip render
    /// switches on its presence).
    pub fn create_panel(&self) -> Option<&Entity<super::create::CreatePanel>> {
        self.create_tab.as_ref()
    }

    /// Checkout of the selected pull request (`github.checkoutPullRequest`,
    /// index.ts:102 "Checkout Pull Request…"; the streaming op is
    /// ops/github.rs:92). Output streams into the pane's line list.
    fn checkout_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(number) = self.selected else { return };
        self.checkout_pr(number, window, cx);
    }

    /// Checkout of a given pull request number: the same funnel the list's
    /// selection takes, fed by the github.dialogs number prompt
    /// (runtime.ts:54 checkoutPullRequest's `numberDialog` answer) and
    /// `github.pullRequest.checkoutBranch` (index.ts:301).
    pub fn checkout_pr(&mut self, number: u32, window: &mut Window, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let request = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request);
        let queue = self.checkout_queue.clone();
        let subscription = stream.subscribe({
            let queue = queue.clone();
            Arc::new(move |value: &serde_json::Value| {
                if let Some(line) = value.as_str() {
                    queue.lock().unwrap().push(line.to_owned());
                }
            })
        });
        let channel = stream.ops_channel::<String>();
        self.busy = true;
        self.busy_title =
            Some(i18n::text_catalogs(cx).tx("Checking out #{number}…", &[("number", &number.to_string())]));
        self.busy_request = Some(request);
        cx.notify();
        let drain = cx.spawn_in(window, async move |this, cx| {
            let _subscription = subscription;
            let runtime = host.runtime.clone();
            let result = runtime
                .spawn(async move { gh_pr_checkout(&host, WindowRegistry::MAIN, None, request, number, channel).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let lines: Vec<String> = std::mem::take(&mut *queue.lock().unwrap());
            let _ = this.update_in(cx, move |pane, _window, cx| {
                pane.busy = false;
                pane.busy_title = None;
                pane.busy_request = None;
                pane.checkout_lines.lock().unwrap().extend(lines);
                match result {
                    Ok(()) => cx.emit(GithubPaneEvent::CheckedOut { number }),
                    Err(e) => cx.emit(GithubPaneEvent::CheckoutFailed { number, message: e.to_string() }),
                }
                cx.notify();
            });
        });
        self._drain = Some(drain);
    }

    /// The gate surface: `GithubConnectionGate.tsx` `Unavailable` cases plus
    /// the loading state, honest absence for a missing `gh` (ruling 4).
    fn render_gate(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let (title, hint) = match &self.model.gate {
            GateState::Checking => {
                return div()
                    .flex_1()
                    .p(px(spacing.two))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Connecting to GitHub…", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    )
                    .into_any_element();
            }
            GateState::Ready { .. } => return div().into_any_element(),
            GateState::MissingBinary => (
                "GitHub CLI is not installed",
                // GithubConnectionGate.tsx:146-148: two tx segments around
                // `gh` / `gh auth login` code nodes, joined here in one hint
                // line without the code styling.
                format!(
                    "{} gh {} gh auth login.",
                    tx.tx("Pull requests use the", &[]),
                    tx.tx("command line tool. Install it, then run", &[]),
                ),
            ),
            GateState::GitIntegrationDisabled => (
                "Git integration is disabled",
                "Enable Git integration in Settings › Version Control › Git to view pull requests.".to_owned(),
            ),
            GateState::Unauthenticated { .. } => {
                ("Not logged in to GitHub", "Sign in with GitHub CLI to view and review pull requests.".to_owned())
            }
            GateState::NotGitHub { message } => ("No GitHub repository", message.clone()),
            GateState::Error { message } => ("Could not reach GitHub", message.clone()),
        };
        let radius = IslandsTheme::RADIUS;
        div()
            .id("github-gate")
            .flex_1()
            .p(px(spacing.three))
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(
                Label::new(i18n::text_catalogs(cx).tx(title, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(i18n::text_catalogs(cx).tx(&hint, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted()),
            )
            .child(
                div()
                    .id("github-retry")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.refresh_handle.clone())
                    .aria_label(i18n::text_catalogs(cx).tx("Retry", &[]))
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .rounded(px(radius.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _e: &ClickEvent, _window, cx| pane.refresh(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                        if key_activates(event) {
                            pane.refresh(cx);
                        }
                    }))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Retry", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .into_any_element()
    }

    /// One PR row (PullRequestRow.tsx:79): state tag, title, the
    /// `#N · created <date>, by <author>` info line (list/model.ts:179
    /// infoLine); click/Enter selects, checkout acts on the selection.
    fn pr_row(&self, row: &PrRow, index: usize, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let selected = self.selected == Some(row.number);
        let number = row.number;
        let state_tag = row.state_tag().unwrap_or("").to_owned();
        let info = info_line(row, cx);
        div()
            .id(("github-pr", index))
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .h(px(row_height(&self.theme)))
            .px(px(spacing.two))
            .justify_center()
            .when(selected, |row| row.bg(theme.palette.bg_tree_selected))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |pane, _e: &ClickEvent, _window, cx| {
                pane.selected = Some(number);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, _window, cx| {
                if key_activates(event) {
                    pane.selected = Some(number);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(
                        div().flex_1().child(
                            Label::new(row.title.as_str())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        ),
                    )
                    .when(!state_tag.is_empty(), |line| {
                        line.child(
                            // chips.tsx:23: raw text, stateTagText's value —
                            // no tx in TS.
                            Label::new(state_tag.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        )
                    }),
            )
            .child(
                Label::new(info)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            )
            .into_any_element()
    }

    /// One filter chip (SearchPanel.tsx FilterChip): the title while unset,
    /// else the value; Enter/Space cycles, Backspace/Delete resets.
    #[allow(clippy::too_many_arguments)]
    fn filter_chip(
        &self,
        id: &'static str,
        title: &'static str,
        value: Option<String>,
        handle: &FocusHandle,
        on_cycle: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        on_reset: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let text = value.unwrap_or_else(|| i18n::text_catalogs(cx).tx(title, &[]).to_owned());
        let aria_label = i18n::text_catalogs(cx).tx(title, &[]).to_owned();
        let on_cycle = Rc::new(on_cycle);
        let on_cycle_key = on_cycle.clone();
        let on_reset = Rc::new(on_reset);
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .track_focus(&handle.clone())
            .aria_label(aria_label)
            .flex()
            .items_center()
            .h(px(22.0))
            .px(px(spacing.two))
            .rounded(px(radius.control))
            .text_color(theme.ink_secondary())
            .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(move |pane, _e: &ClickEvent, _window, cx| on_cycle(pane, cx)))
            .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, _window, cx| {
                if key_activates(event) {
                    on_cycle_key(pane, cx);
                } else if event.keystroke.key == "backspace" || event.keystroke.key == "delete" {
                    on_reset(pane, cx);
                }
            }))
            .child(Label::new(text).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .into_any_element()
    }

    /// The Quick Filters funnel (SearchPanel.tsx QuickFilterButton): one
    /// cycling button; the badge count shows the set filters.
    fn render_quick_filters(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let tx = i18n::text_catalogs(cx);
        let count = self.model.search.filter_count();
        let title = tx.tx("Quick Filters", &[]).to_owned();
        let filters: [QuickFilter; 4] =
            [QuickFilter::Open, QuickFilter::Authored, QuickFilter::Assigned, QuickFilter::ReviewRequested];
        // The next quick filter in menu order (the menu's first unchecked
        // item from the current selection, wrapping).
        let login = self
            .model
            .gate
            .login()
            .or_else(|| self.account.as_ref().and_then(|a| a.effective_account.clone()))
            .unwrap_or_default();
        let current_index = filters.iter().position(|f| f.search(&login) == self.model.search);
        let next_index = current_index.map(|i| (i + 1) % filters.len()).unwrap_or(0);
        let mut chip = div()
            .id("github-quick-filters")
            .role(Role::Button)
            .tab_index(0)
            .track_focus(&self.quick_filter_handle.clone())
            .aria_label(title.clone())
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .h(px(22.0))
            .px(px(spacing.two))
            .rounded(px(radius.control))
            .text_color(theme.ink_secondary())
            .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, _window, cx| {
                if key_activates(event) {
                    pane.apply_quick_filter(filters[next_index], cx);
                }
            }))
            .on_click(cx.listener(move |pane, _e: &ClickEvent, _window, cx| {
                pane.apply_quick_filter(filters[next_index], cx);
            }))
            .child(Label::new(title).font_family(typography.font_ui).text_size(px(typography.fs_small)));
        if count > 0 {
            chip = chip.child(
                Label::new(count.to_string())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );
        }
        chip.into_any_element()
    }

    /// The filter row (SearchPanel.tsx filterRow): Quick Filters funnel,
    /// State/Author/Label/Assignee/Review/Sort chips, keyboard operable.
    fn render_filter_row(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let spacing = IslandsTheme::SPACING;
        let search = self.model.search.clone();
        let tx = i18n::text_catalogs(cx);

        let state_value = search.state.map(|s| match s {
            PrSearchState::Open => tx.tx("Open", &[]).to_owned(),
            PrSearchState::Closed => tx.tx("Closed", &[]).to_owned(),
            PrSearchState::Merged => tx.tx("Merged", &[]).to_owned(),
        });
        let review_value = search.review_state.as_ref().map(|r| tx.tx(r.option_text(), &[]).to_owned());
        let sort_value = search.sort.map(|s| tx.tx(s.option_text(), &[]).to_owned());
        let state_chip = self.filter_chip(
            "github-state-chip",
            "State",
            state_value,
            &self.state_chip_handle.clone(),
            |pane, cx| pane.cycle_state(cx),
            |pane, cx| {
                let mut next = pane.model.search.clone();
                next.state = None;
                pane.apply(next, cx);
            },
            cx,
        );

        let author_chip = self.filter_chip(
            "github-author-chip",
            "Author",
            search.author.filter(|a| !a.is_empty()),
            &self.state_chip_handle.clone(),
            |pane, cx| {
                // No chooser data source yet (collaborators batch); the chip
                // toggles `@me` (the signed-in user, data/model.ts searchTerms).
                let mut next = pane.model.search.clone();
                next.author = if next.author.as_deref() != Some("@me") { Some("@me".to_owned()) } else { None };
                pane.apply(next, cx);
            },
            |pane, cx| {
                let mut next = pane.model.search.clone();
                next.author = None;
                pane.apply(next, cx);
            },
            cx,
        );

        let label_chip = self.filter_chip(
            "github-label-chip",
            "Label",
            search.label.clone(),
            &self.state_chip_handle.clone(),
            |_pane, _cx| {
                // Same honest posture: without the labels batch the chip
                // stays a display of what is set.
            },
            |pane, cx| {
                let mut next = pane.model.search.clone();
                next.label = None;
                pane.apply(next, cx);
            },
            cx,
        );

        let assignee_chip = self.filter_chip(
            "github-assignee-chip",
            "Assignee",
            search.assignee.clone(),
            &self.state_chip_handle.clone(),
            |pane, cx| {
                let mut next = pane.model.search.clone();
                next.assignee = if next.assignee.as_deref() != Some("@me") { Some("@me".to_owned()) } else { None };
                pane.apply(next, cx);
            },
            |pane, cx| {
                let mut next = pane.model.search.clone();
                next.assignee = None;
                pane.apply(next, cx);
            },
            cx,
        );

        let review_chip = self.filter_chip(
            "github-review-chip",
            "Review",
            review_value,
            &self.review_chip_handle.clone(),
            |pane, cx| pane.cycle_review(cx),
            |pane, cx| {
                let mut next = pane.model.search.clone();
                next.review_state = None;
                pane.apply(next, cx);
            },
            cx,
        );

        let sort_chip = self.filter_chip(
            "github-sort-chip",
            "Sort",
            sort_value,
            &self.sort_chip_handle.clone(),
            |pane, cx| pane.cycle_sort(cx),
            |pane, cx| {
                let mut next = pane.model.search.clone();
                next.sort = None;
                pane.apply(next, cx);
            },
            cx,
        );

        div()
            .id("github-filter-row")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .h(px(FILTER_ROW_HEIGHT))
            .px(px(spacing.two))
            .flex_none()
            .overflow_x_scroll()
            .child(self.render_quick_filters(cx))
            .child(state_chip)
            .child(author_chip)
            .child(label_chip)
            .child(assignee_chip)
            .child(review_chip)
            .child(sort_chip)
            .into_any_element()
    }

    /// The account row (GithubConnectionGate.tsx ProjectAccountInline): the
    /// repository picker's choices plus the account select. Both are
    /// display-only for now: account changes go through the select.
    fn render_account_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let Some(account) = self.account.clone() else { return div().into_any_element() };
        if account.accounts.is_empty() {
            return div().into_any_element();
        }
        let account_label = tx.tx("GitHub account", &[]).to_owned();
        let suggested = account.suggested_account.clone();
        let suggested_label =
            suggested.as_ref().map(|s| tx.tx("Use {suggested} for this project", &[("suggested", s.as_str())]));
        let select = self.account_select_state(window, cx);
        let mut row = div()
            .id("github-account-row")
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .h(px(FILTER_ROW_HEIGHT))
            .px(px(spacing.two))
            .flex_none()
            .track_focus(&self.account_row_handle.clone())
            .child(
                Label::new(account_label.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );
        if let Some(select) = select {
            row = row.child(
                Select::new(&select)
                    .id("github-account-select")
                    .accessibility_label(account_label.clone())
                    .appearance(true)
                    .disabled(self.busy)
                    .w(px(160.0)),
            );
        }
        // The suggested account's one-click apply (ProjectAccountInline's
        // primary button).
        if let Some(suggested) = account.suggested_account.clone() {
            let suggested_label = suggested_label.unwrap_or_default();
            let suggested_click = suggested.clone();
            let suggested_key = suggested.clone();
            row = row.child(
                div()
                    .id("github-suggested-account")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.account_row_handle.clone())
                    .aria_label(suggested_label.clone())
                    .flex()
                    .items_center()
                    .h(px(22.0))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _window, cx| {
                        pane.apply_account_choice(suggested_click.clone(), cx);
                    }))
                    .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, _window, cx| {
                        if key_activates(event) {
                            pane.apply_account_choice(suggested_key.clone(), cx);
                        }
                    }))
                    .child(
                        Label::new(suggested_label).font_family(typography.font_ui).text_size(px(typography.fs_small)),
                    ),
            );
        }
        row.into_any_element()
    }
}

impl PrSearchReviewState {
    /// The chip's text (list/model.ts:65 REVIEW_OPTIONS `text`).
    pub fn option_text(&self) -> &'static str {
        match self {
            Self::NoReview => "No reviews",
            Self::Required => "Review required",
            Self::Approved => "Approved review",
            Self::ChangesRequested => "Changes requested",
            Self::ReviewedByMe => "Reviewed by you",
            Self::NotReviewedByMe => "Not reviewed by you",
            Self::AwaitingReview => "Awaiting review from you",
        }
    }
}

impl PrSearchSort {
    /// The chip's text (list/model.ts:75 SORT_OPTIONS `text`).
    pub fn option_text(&self) -> &'static str {
        match self {
            Self::Newest => "Newest",
            Self::Oldest => "Oldest",
            Self::MostCommented => "Most commented",
            Self::LeastCommented => "Least commented",
            Self::RecentlyUpdated => "Recently updated",
            Self::LeastRecentlyUpdated => "Least recently updated",
        }
    }
}

impl GateState {
    /// The signed-in login (ListPanel.tsx:88 `connection?.currentUser.login`).
    pub fn login(&self) -> Option<String> {
        match self {
            Self::Ready { login, .. } => login.clone(),
            _ => None,
        }
    }
}

/// One repository of the picker's list (`owner/name`, whether it is the
/// current repository).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryChoice {
    pub name: String,
    pub current: bool,
}

/// The row's info line, list/model.ts:179 infoLine: `#N · created <date>,
/// by <author>`, dropping the author half when the data has none. The date
/// is prettyDate's relative form (prettyDate.ts:34-53, `o.pretty`).
fn info_line(row: &PrRow, cx: &App) -> String {
    let tx = i18n::text_catalogs(cx);
    let date = pretty_date(row.created_at.as_str(), tx);
    let id = format!("#{}", row.number);
    if row.author.is_empty() {
        tx.tx("{id} · created {date}", &[("id", id.as_str()), ("date", date.as_str())])
    } else {
        tx.tx(
            "{id} · created {date}, by {author}",
            &[("id", id.as_str()), ("date", date.as_str()), ("author", row.author.as_str())],
        )
    }
}

/// Relative date text, prettyDate.ts:34-53: "just now" under a minute,
/// minutes/hours/days ago, "yesterday", else the ISO day. `gh api
/// graphql` timestamps are `YYYY-MM-DDTHH:MM:SSZ` strings; the manual
/// parse keeps the crate free of a date dep for one format.
fn pretty_date(iso: &str, tx: &i18n::TextCatalogs) -> String {
    let (minutes, day) = match parse_gh_timestamp(iso) {
        Some(parsed) => parsed,
        None => return String::new(),
    };
    if minutes < 1 {
        tx.tx("just now", &[])
    } else if minutes < 60 {
        if minutes == 1 {
            tx.tx("1 minute ago", &[])
        } else {
            tx.tx("{n} minutes ago", &[("n", minutes.to_string().as_str())])
        }
    } else {
        let hours = minutes / 60;
        if hours < 24 {
            if hours == 1 {
                tx.tx("1 hour ago", &[])
            } else {
                tx.tx("{n} hours ago", &[("n", hours.to_string().as_str())])
            }
        } else {
            match hours / 24 {
                1 => tx.tx("yesterday", &[]),
                2..=29 => tx.tx("{n} days ago", &[("n", (hours / 24).to_string().as_str())]),
                _ => day,
            }
        }
    }
}

/// `(minutes ago, "YYYY-MM-DD")` of a `YYYY-MM-DDTHH:MM:SSZ` stamp,
/// against the current UTC time (JS `Number(value)` parses this form;
/// Rust does not, so the fields read out by hand).
fn parse_gh_timestamp(iso: &str) -> Option<(i64, String)> {
    let bytes = iso.as_bytes();
    if bytes.len() < 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let year: i64 = iso.get(0..4)?.parse().ok()?;
    let month: i64 = iso.get(5..7)?.parse().ok()?;
    let day: i64 = iso.get(8..10)?.parse().ok()?;
    let hour: i64 = iso.get(11..13)?.parse().ok()?;
    let minute: i64 = iso.get(14..16)?.parse().ok()?;
    let second: i64 = iso.get(17..19)?.parse().ok()?;
    // Days since epoch (Hinnant's days_from_civil), then minutes.
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let stamp_minutes = days * 1440 + hour * 60 + minute + second / 60;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
    let now_minutes = now.as_secs() / 60;
    let minutes = now_minutes as i64 - stamp_minutes;
    let (y, m, d) = civil_from_days(days);
    Some((minutes.max(0), format!("{y:04}-{m:02}-{d:02}")))
}

/// Days since epoch → civil date (Hinnant's `civil_from_days`).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// Row height the pane renders with, density-aware (problems pane pattern).
pub fn row_height(theme: &IslandsTheme) -> f32 {
    theme.density_tokens().h_row
}

/// Enter or space activates a control, the run pane's key rule.
fn key_activates(event: &KeyDownEvent) -> bool {
    event.keystroke.key == "enter" || event.keystroke.key == "space"
}

impl Render for GithubPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;

        let account_row = self.render_account_row(window, cx);
        let filter_row = self.render_filter_row(cx);

        let body = if self.model.gate.is_ready() {
            if let Some(error) = self.model.error.clone() {
                div()
                    .flex_1()
                    .p(px(spacing.two))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx(&error, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    )
                    .into_any_element()
            } else {
                let rows = self.model.filtered_rows();
                if rows.is_empty() {
                    // ListPanel.tsx:121: raw title, no tx in TS either.
                    let note_key = if self.model.loaded { "No pull requests matching filters" } else { "Loading…" };
                    div()
                        .flex_1()
                        .p(px(spacing.two))
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx(note_key, &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_muted()),
                        )
                        .into_any_element()
                } else {
                    let mut list = div()
                        .id("github-pr-list")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll_handle)
                        .flex()
                        .flex_col();
                    for (index, row) in self.model.filtered_rows().into_iter().enumerate() {
                        list = list.child(self.pr_row(row, index, cx));
                    }
                    // The 70% scroll threshold (list/model.ts:210) loads
                    // the next `issueSearch` page while one is due.
                    let more_due = !self.paging.done && !self.paging.loading && !self.paging.rows.is_empty();
                    div()
                        .id("github-pr-list-wrap")
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(list)
                        .child(
                            div().id("github-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                                Scrollbar::vertical(&self.scroll_handle)
                                    .id("github-scrollbar-thumb")
                                    .styles(|styles| {
                                        styles
                                            .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                            .thumb(|thumb| {
                                                thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb)
                                            })
                                            .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                            .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                    })
                                    .viewport_from_layout(),
                            ),
                        )
                        .when(more_due, |wrap| {
                            wrap.child(
                                div()
                                    .id("github-load-more")
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .track_focus(&self.refresh_handle.clone())
                                    .aria_label(i18n::text_catalogs(cx).tx("Load more", &[]))
                                    .flex()
                                    .items_center()
                                    .h(px(24.0))
                                    .px(px(spacing.two))
                                    .text_color(theme.ink_secondary())
                                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                    .on_click(cx.listener(|pane, _e: &ClickEvent, _window, cx| {
                                        pane.load_next_page(cx);
                                    }))
                                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                                        if key_activates(event) {
                                            pane.load_next_page(cx);
                                        }
                                    }))
                                    .child(
                                        Label::new(i18n::text_catalogs(cx).tx("Load more", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small)),
                                    ),
                            )
                        })
                        .into_any_element()
                }
            }
        } else {
            self.render_gate(cx)
        };

        // The toolbar: search field, Refresh, Checkout.
        let can_checkout = self.selected.is_some() && !self.busy;
        let toolbar = div()
            .id("github-toolbar")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .h(px(TOOLBAR_HEIGHT))
            .px(px(spacing.two))
            .flex_none()
            .child(div().flex_1().child(self.search_input.clone()))
            .child(
                div()
                    .id("github-refresh")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.refresh_handle.clone())
                    .aria_label(i18n::text_catalogs(cx).tx("Refresh List", &[]))
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .rounded(px(radius.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _e: &ClickEvent, _window, cx| pane.refresh(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                        if key_activates(event) {
                            pane.refresh(cx);
                        }
                    }))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Refresh List", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .when(self.model.gate.is_ready(), |bar| {
                bar.child(
                    div()
                        .id("github-checkout")
                        .role(Role::Button)
                        .tab_index(0)
                        .track_focus(&self.checkout_handle.clone())
                        .aria_label(i18n::text_catalogs(cx).tx("Checkout Pull Request…", &[]))
                        .flex()
                        .items_center()
                        .h(px(24.0))
                        .px(px(spacing.two))
                        .rounded(px(radius.control))
                        .text_color(if can_checkout { theme.ink_secondary() } else { theme.ink_muted() })
                        .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                        .on_click(cx.listener(move |pane, _e: &ClickEvent, window, cx| {
                            if pane.selected.is_some() {
                                pane.checkout_selected(window, cx);
                            }
                        }))
                        .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, window, cx| {
                            if key_activates(event) && pane.selected.is_some() {
                                pane.checkout_selected(window, cx);
                            }
                        }))
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx("Checkout Pull Request…", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small)),
                        ),
                )
            });

        // Enter in the search field applies the query (SearchPanel.tsx's
        // onKeyDown Enter -> withQuery). The pane is the focus root: clicking
        // it focuses (run pane's pattern).
        let pane_focus = self.focus_handle.clone();
        let tab_strip = self.render_tab_strip(cx);
        let busy_banner = self.render_busy_banner(cx);
        let create_panel = (self.active == GhTabId::Create).then(|| self.create_tab.clone()).flatten();
        div()
            .id("github-pane")
            .track_focus(&self.focus_handle.clone())
            .key_context("githubToolWindow")
            .on_click(cx.listener(move |_pane, _e: &ClickEvent, window, cx| {
                window.focus(&pane_focus.clone(), cx);
            }))
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "enter" {
                    pane.apply_search(cx);
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .h_full()
            .child(toolbar)
            .children(busy_banner)
            .children(tab_strip)
            .map(|pane| {
                if self.active != GhTabId::List {
                    pane.child(create_panel.map(|p| p.into_any_element()).unwrap_or_else(|| div().into_any_element()))
                } else {
                    pane.child(account_row).child(filter_row).child(body)
                }
            })
    }
}

impl GithubPane {
    /// The BusyBanner (PullRequestsToolWindow.tsx:25-36): the running
    /// checkout's title, its latest streamed line and Cancel.
    fn render_busy_banner(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let title = self.busy_title.clone()?;
        let line = self.checkout_queue.lock().unwrap().last().cloned().unwrap_or_default();
        Some(
            div()
                .id("github-busy-banner")
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .h(px(TOOLBAR_HEIGHT))
                .px(px(spacing.two))
                .flex_none()
                .child(
                    Label::new(title)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink()),
                )
                .child(
                    div().flex_1().overflow_hidden().child(
                        Label::new(line)
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
                )
                .child(
                    div()
                        .id("github-busy-cancel")
                        .role(Role::Button)
                        .tab_index(0)
                        .track_focus(&self.refresh_handle.clone())
                        .aria_label(i18n::text_catalogs(cx).tx("Cancel", &[]))
                        .flex()
                        .items_center()
                        .h(px(24.0))
                        .px(px(spacing.two))
                        .rounded(px(IslandsTheme::RADIUS.control))
                        .text_color(theme.ink_secondary())
                        .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                        .on_click(cx.listener(|pane, _e: &ClickEvent, _window, cx| pane.cancel_busy(cx)))
                        .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                            if key_activates(event) {
                                pane.cancel_busy(cx);
                            }
                        }))
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx("Cancel", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small)),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The content tab strip (PullRequestsTabs, PullRequestsToolWindow.tsx:110-140):
    /// the list tab named after the repository (not closable), then the open
    /// tabs. Rendered only while the gate is ready (the strip's TS returns
    /// null without a connection).
    fn render_tab_strip(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let GateState::Ready { repo, .. } = &self.model.gate else { return None };
        let list_label = repository_display_name(&self.remotes, repo);
        let mut strip = div()
            .id("github-tab-strip")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .h(px(TOOLBAR_HEIGHT))
            .px(px(spacing.two))
            .flex_none()
            .border_b_1()
            .border_color(theme.hairline())
            .overflow_x_scroll()
            .child(
                div()
                    .id("github-tab-list")
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(22.0))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.tab))
                    .text_color(if self.active == GhTabId::List { theme.ink() } else { theme.ink_secondary() })
                    .when(self.active == GhTabId::List, |el| {
                        el.bg(theme.palette.bg_tab_selected).border_1().border_color(theme.palette.border_tab_selected)
                    })
                    .when(self.active != GhTabId::List, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .on_click(cx.listener(|pane, _e: &ClickEvent, _window, cx| {
                        pane.select_tab(GhTabId::List, cx);
                    }))
                    .child(
                        Label::new(list_label.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .truncate(),
                    ),
            );
        for tab in &self.tabs {
            let id = tab.id();
            let select_id = id.clone();
            let close_id = id.clone();
            let close_key_id = id.clone();
            let label = i18n::text_catalogs(cx).tx("New Pull Request at {repo}", &[("repo", &list_label)]);
            strip = strip.child(
                div()
                    .id("github-tab-create")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing.half))
                    .h(px(22.0))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.tab))
                    .text_color(if self.active == id { theme.ink() } else { theme.ink_secondary() })
                    .when(self.active == id, |el| {
                        el.bg(theme.palette.bg_tab_selected).border_1().border_color(theme.palette.border_tab_selected)
                    })
                    .when(self.active != id, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _window, cx| {
                        pane.select_tab(select_id.clone(), cx);
                    }))
                    .child(
                        Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)).truncate(),
                    )
                    .child(
                        div()
                            .id("github-tab-create-close")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.refresh_handle.clone())
                            .aria_label(i18n::text_catalogs(cx).tx("Close Tab", &[]))
                            .flex()
                            .items_center()
                            .text_color(theme.ink_muted())
                            .hover(|s| s.text_color(theme.ink()))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(move |pane, _e: &ClickEvent, _window, cx| {
                                pane.close_tab(close_id.clone(), cx);
                            }))
                            .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, _window, cx| {
                                if key_activates(event) {
                                    pane.close_tab(close_key_id.clone(), cx);
                                }
                            }))
                            .child(
                                Label::new("\u{d7}".to_string())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                    ),
            );
        }
        Some(strip.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::IssueSearchPage;

    use super::*;

    #[test]
    fn gh_timestamp_parses_to_minutes_and_day() {
        let (minutes, day) = parse_gh_timestamp("1970-01-01T00:00:00Z").unwrap();
        // The epoch is decades back: minutes huge, day "1970-01-01".
        assert!(minutes > 20_000_000);
        assert_eq!(day, "1970-01-01");

        // Future stamps clamp to zero (Math.max(0, delta) in TS).
        let (minutes, _) = parse_gh_timestamp("2999-01-01T00:00:00Z").unwrap();
        assert_eq!(minutes, 0);

        assert!(parse_gh_timestamp("not a date").is_none());
        assert!(parse_gh_timestamp("2026-01-01").is_none());
    }

    #[test]
    fn civil_from_days_round_trips_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(20_663), (2026, 7, 29));
    }

    #[test]
    fn paging_accumulates_pages_until_done() {
        // data/batches.ts: pages append in order; done when hasNextPage
        // is false; the cursor only set while more pages follow.
        let mut paging = ListPaging::new();
        assert!(paging.rows.is_empty() && !paging.done);

        let first = IssueSearchPage {
            nodes: vec![serde_json::json!({ "number": 1, "title": "One", "state": "OPEN" })],
            page_info: super::super::model::IssueSearchPageInfo { end_cursor: Some("C1".into()), has_next_page: true },
            issue_count: 3,
        };
        paging.apply_page(&first);
        assert_eq!(paging.rows.len(), 1);
        assert_eq!(paging.issue_count, 3);
        assert_eq!(paging.cursor.as_deref(), Some("C1"));
        assert!(!paging.done);

        let second = IssueSearchPage {
            nodes: vec![serde_json::json!({ "number": 2, "title": "Two", "state": "OPEN" })],
            page_info: super::super::model::IssueSearchPageInfo { end_cursor: Some("C2".into()), has_next_page: false },
            issue_count: 3,
        };
        paging.apply_page(&second);
        assert_eq!(paging.rows.len(), 2);
        assert!(paging.done);
        assert!(paging.cursor.is_none());
        assert_eq!(paging.rows[1].number, 2);
    }

    #[test]
    fn paging_failure_keeps_rows() {
        // batches.ts catch: loading drops, the items stay.
        let mut paging = ListPaging::new();
        paging.loading = true;
        paging.rows = vec![PrRow {
            number: 1,
            title: "T".into(),
            author: "a".into(),
            state: ide_github::PrState::Open,
            is_draft: false,
            head_ref: "b".into(),
            base_ref: "main".into(),
            url: "u".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
        }];
        paging.fail();
        assert!(!paging.loading);
        assert_eq!(paging.rows.len(), 1);
    }

    #[test]
    fn past_threshold_matches_70_percent_rule() {
        // list/model.ts:210.
        assert!(ListPaging::past_threshold(0.0, 0.0, 0.0));
        assert!(ListPaging::past_threshold(70.0, 30.0, 100.0));
        assert!(!ListPaging::past_threshold(0.0, 60.0, 100.0));
        assert!(!ListPaging::past_threshold(0.0, 69.9, 100.0));
    }

    #[test]
    fn account_options_lead_with_automatic() {
        // data/account.ts:83 projectAccountOptions.
        let status = AccountStatus {
            gh_installed: true,
            accounts: vec![("ann".to_owned(), true), ("bob".to_owned(), false)],
            configured_account: "ann".to_owned(),
            effective_account: Some("ann".to_owned()),
            suggested_account: None,
        };
        let options = status.options();
        assert_eq!(options[0].value, "");
        assert_eq!(options[0].label, "Automatic");
        assert_eq!(options[1].value, "ann");
        assert_eq!(options[2].value, "bob");
        assert_eq!(status.selected_index(), 1);

        // A configured account that is not signed in still lists.
        let stale = AccountStatus { configured_account: "gone".to_owned(), ..status };
        assert_eq!(stale.options().last().unwrap().value, "gone");
        assert_eq!(stale.selected_index(), 3);
    }

    #[test]
    fn quick_filter_matches_open_search_only() {
        // list/model.ts:46 isQuickFilterSelected: exact equality with the
        // quick filter's search value.
        let login = "ann".to_owned();
        assert_eq!(QuickFilter::Open.search(&login), PrSearchValue::open());
        assert_eq!(QuickFilter::Authored.search(&login).author.as_deref(), Some("ann"));
        assert_eq!(QuickFilter::Assigned.search(&login).assignee.as_deref(), Some("ann"));
        assert_eq!(QuickFilter::ReviewRequested.search(&login).review_state, Some(PrSearchReviewState::AwaitingReview));
        assert_ne!(QuickFilter::Open.search(&login), QuickFilter::Authored.search(&login));
    }
}
