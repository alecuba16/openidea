//! GitHub pane model: repository/PR cache over the gh host ops, GPUI-free.
//!
//! React reference: src/features/github — data/model.ts (search value +
//! listSearchQuery), data/list.ts (the paged list), data/repository.ts (the
//! connection), toolwindow/GithubConnectionGate.tsx (the availability states).
//! Data flows through `gh_api` (ops/github.rs:168) like the TS api layer; the
//! availability gate comes from `gh_availability` (ops/github.rs:48), the
//! direct list from `gh_pr_list` (ops/github.rs:59), checkout from
//! `gh_pr_checkout` (ops/github.rs:92). No network here: the model folds in
//! whatever the host ops answered (canned JSON in tests).

use ide_github::{GhApiRequest, GhAvailability, PrListQuery, PrState, PrStateFilter, PullRequestSummary};
use serde::{Deserialize, Serialize};

/// PR_PAGE_SIZE, the list's page size (api/requests.ts:39).
pub const PR_PAGE_SIZE: u32 = 50;

// ---------------------------------------------------------------------------
// Search value (data/model.ts:41 PrSearchValue, :61 DEFAULT_SEARCH)

/// The list state chip (data/model.ts:37 PrSearchState).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrSearchState {
    Open,
    Closed,
    Merged,
}

impl PrSearchState {
    /// The search term, data/model.ts:57 STATE_TERMS.
    pub fn term(self) -> &'static str {
        match self {
            Self::Open => "is:open",
            Self::Closed => "is:closed",
            Self::Merged => "is:merged",
        }
    }
}

/// The list's quick-filter states (list/SearchPanel.tsx quickFilters: Open,
/// Your pull requests, Assigned to you, Review requests). Only the ones the
/// shell list surfaces so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickFilter {
    Open,
    Authored,
    Assigned,
    ReviewRequested,
}

impl QuickFilter {
    /// The search value each quick filter applies (SearchPanel.tsx:60-68).
    pub fn search(self) -> PrSearchValue {
        match self {
            Self::Open => PrSearchValue { state: Some(PrSearchState::Open), ..Default::default() },
            Self::Authored => PrSearchValue { state: Some(PrSearchState::Open), author_me: true, ..Default::default() },
            Self::Assigned => {
                PrSearchValue { state: Some(PrSearchState::Open), assignee_me: true, ..Default::default() }
            }
            Self::ReviewRequested => {
                PrSearchValue { state: Some(PrSearchState::Open), awaiting_review: true, ..Default::default() }
            }
        }
    }
}

/// The free-text + chips filter of the list; text plus the login-scoped chips
/// the gh list query can express (data/model.ts:41, the author/assignee chips
/// are `@me` here because gh runs as the signed-in user).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrSearchValue {
    pub search_query: String,
    pub state: Option<PrSearchState>,
    /// The "Your pull requests" chip, `author:@me`.
    pub author_me: bool,
    /// The "Assigned to you" chip, `assignee:@me`.
    pub assignee_me: bool,
    /// The "Review requests" chip, `review-requested:@me`.
    pub awaiting_review: bool,
}

impl PrSearchValue {
    /// `GHPRListSearchValue.DEFAULT`: "Open" (data/model.ts:61).
    pub fn open() -> Self {
        Self { state: Some(PrSearchState::Open), ..Default::default() }
    }

    /// The typed text with the chips dropped (SearchPanel.tsx withQuery,
    /// list.test.tsx:88).
    pub fn with_query(&self, text: &str) -> Self {
        Self { search_query: text.trim().to_owned(), ..self.clone_without_query() }
    }

    fn clone_without_query(&self) -> Self {
        Self {
            search_query: String::new(),
            state: self.state,
            author_me: self.author_me,
            assignee_me: self.assignee_me,
            awaiting_review: self.awaiting_review,
        }
    }

    /// How many filters are set, the Quick Filters badge and "Clear {n}
    /// Filters" (data/model.ts:96 filterCount).
    pub fn filter_count(&self) -> usize {
        let text = !self.search_query.trim().is_empty();
        [text, self.state.is_some(), self.author_me, self.assignee_me, self.awaiting_review]
            .into_iter()
            .filter(|set| *set)
            .count()
    }

    /// The search terms (`GHPRListSearchValue.toQuery`, data/model.ts:119
    /// searchTerms): the typed text grouped in parentheses (GitHub gives OR
    /// the lowest precedence), then the terms; null when nothing is set.
    pub fn search_terms(&self) -> Option<String> {
        let mut terms = Vec::new();
        let text = self.search_query.trim();
        if !text.is_empty() {
            terms.push(format!("({text})"));
        }
        if let Some(state) = self.state {
            terms.push(state.term().to_owned());
        }
        if self.author_me {
            terms.push("author:@me".into());
        }
        if self.assignee_me {
            terms.push("assignee:@me".into());
        }
        if self.awaiting_review {
            terms.push("review-requested:@me".into());
        }
        (!terms.is_empty()).then(|| terms.join(" "))
    }

    /// The `issueSearch` query of the list: `type:pr repo:owner/name` plus the
    /// filter's terms (data/model.ts:131 listSearchQuery) — the gh `--search`
    /// text here, repo implied by the working directory.
    pub fn list_search_query(&self, repo: &RepositoryCoordinates) -> String {
        let head = format!("repo:{}/{} ", repo.owner, repo.name);
        match self.search_terms() {
            Some(terms) => format!("{head}{terms}"),
            None => head.trim_end().to_owned(),
        }
    }

    /// The `PrListQuery` for `gh_pr_list` (ops/github.rs:59): the state the
    /// chip selects, `@me` chips as booleans, the text as search.
    pub fn list_query(&self) -> PrListQuery {
        PrListQuery {
            state: match self.state {
                Some(PrSearchState::Open) | None => PrStateFilter::Open,
                Some(PrSearchState::Closed) => PrStateFilter::Closed,
                Some(PrSearchState::Merged) => PrStateFilter::Merged,
            },
            author_me: self.author_me,
            review_requested: self.awaiting_review,
            assignee_me: self.assignee_me,
            search: self.search_query.trim().to_owned(),
            limit: PR_PAGE_SIZE,
        }
    }
}

/// `owner/name` of a repository (api/types.ts:146 GHRepositoryCoordinates).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryCoordinates {
    pub owner: String,
    pub name: String,
}

impl RepositoryCoordinates {
    /// The display name, `nameWithOwner` (data/repository.ts:113).
    pub fn name_with_owner(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

// ---------------------------------------------------------------------------
// Availability gate (GithubConnectionGate.tsx `Unavailable`)

/// The pane's view of `GhAvailability` (ide-github model.rs:9): the
/// honest-absence surface renders from this, never from an error string.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum GateState {
    /// Not checked yet (GithubConnectionGate.tsx `availability` null).
    #[default]
    Checking,
    /// `gh` was found and signed in; carries the repository.
    Ready { repo: RepositoryCoordinates, login: Option<String> },
    /// No `gh` executable (GhAvailability::NotInstalled).
    MissingBinary,
    /// `gh auth login` not run / token expired (NotLoggedIn).
    Unauthenticated { message: String },
    /// No GitHub remote (NotGitHub).
    NotGitHub { message: String },
    /// gh failed (Error).
    Error { message: String },
}

impl GateState {
    /// Maps the host op's answer onto the gate.
    pub fn from_availability(a: &GhAvailability) -> Self {
        match a {
            GhAvailability::Ready { repo, login } => {
                let coords = name_with_owner(&repo.name_with_owner);
                Self::Ready { repo: coords, login: login.clone() }
            }
            GhAvailability::NotInstalled => Self::MissingBinary,
            GhAvailability::NotLoggedIn { message } => Self::Unauthenticated { message: message.clone() },
            GhAvailability::NotGitHub { message } => Self::NotGitHub { message: message.clone() },
            GhAvailability::Error { message } => Self::Error { message: message.clone() },
        }
    }

    /// Whether the pane can show the list (the gate's `children`).
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }

    /// The gate's kind as a stable string, for asserts: which arm the
    /// connection gate renders (uitest's expect_gh_gate).
    pub fn term(&self) -> &'static str {
        match self {
            Self::Checking => "checking",
            Self::MissingBinary => "missing-binary",
            Self::Unauthenticated { .. } => "unauthenticated",
            Self::NotGitHub { .. } => "not-github",
            Self::Error { .. } => "error",
            Self::Ready { .. } => "ready",
        }
    }
}

/// Splits `owner/name` (empty halves make an empty name, `parseNameWithOwner`
/// data/repository.ts:163 tolerates null).
fn name_with_owner(s: &str) -> RepositoryCoordinates {
    let (owner, name) = s.split_once('/').unwrap_or((s, ""));
    RepositoryCoordinates { owner: owner.to_owned(), name: name.to_owned() }
}

// ---------------------------------------------------------------------------
// PR rows

/// One list row: number, title, author, state (PullRequestRow.tsx:79).
#[derive(Clone, Debug, PartialEq)]
pub struct PrRow {
    pub number: u32,
    pub title: String,
    pub author: String,
    /// OPEN / CLOSED / MERGED; drafts render as their own state tag.
    pub state: PrState,
    pub is_draft: bool,
    pub head_ref: String,
    pub base_ref: String,
    pub url: String,
    /// ISO timestamp; the row's info line renders it through
    /// [`pretty_date`](list::pretty_date) like PullRequestRow.tsx:130.
    pub created_at: String,
}

impl PrRow {
    /// The state tag's text, or None for an open pull request (draft wins
    /// over open) — data/model.ts:394 stateTagText.
    pub fn state_tag(&self) -> Option<&'static str> {
        match self.state {
            PrState::Merged => Some("MERGED"),
            PrState::Closed => Some("CLOSED"),
            PrState::Open => self.is_draft.then_some("DRAFT"),
        }
    }
}

// ---------------------------------------------------------------------------
// The cache (data/repository.ts + data/list.ts folded into one pane model)

/// Everything the pane knows: the gate state, the loaded rows, the search.
/// The shell folds host-op results in; nothing here talks to gh itself.
#[derive(Debug, Default)]
pub struct GithubModel {
    /// The last `gh_availability` answer, `Checking` before the first one.
    pub gate: GateState,
    /// The rows of the current search (data/list.ts `items`).
    pub rows: Vec<PrRow>,
    /// A fetch is in flight (data/list.ts `loading`).
    pub loading: bool,
    /// The first page of the current search arrived (`loaded`): the rows
    /// belong to `search`.
    pub loaded: bool,
    /// The host error of the last fetch, shown instead of the list.
    pub error: Option<String>,
    /// The active filter, "Open" first (data/model.ts:61).
    pub search: PrSearchValue,
}

impl GithubModel {
    /// Applies an availability answer (a refresh lands this).
    pub fn set_availability(&mut self, gate: GateState) {
        let was_ready = self.gate.is_ready();
        self.gate = gate;
        // A different repository invalidates the list (data/repository.ts
        // refreshConnection resets it).
        if was_ready && !self.gate.is_ready() {
            self.rows.clear();
            self.loaded = false;
        }
    }

    /// A new search: rows drop until the first page answers (data/list.ts
    /// setListSearch, sameSearch keeps them).
    pub fn set_search(&mut self, search: PrSearchValue) {
        if search != self.search {
            self.rows.clear();
            self.loaded = false;
        }
        self.search = search;
    }

    /// The first page arrived (data/list.ts fetchPage reset: replace).
    pub fn set_rows(&mut self, rows: Vec<PrRow>) {
        self.rows = rows;
        self.loaded = true;
        self.error = None;
    }

    /// A fetch failed (data/list.ts fetchPage catch).
    pub fn set_error(&mut self, message: String) {
        self.loading = false;
        self.loaded = true;
        self.error = Some(message);
        self.rows.clear();
    }

    /// One `gh_pr_list` answer folded in: rows from the typed filter (the
    /// direct list path; the search field drives `search`).
    pub fn apply_list(&mut self, list: &[PullRequestSummary]) {
        let rows = list.iter().map(pr_row).collect();
        self.set_rows(rows);
    }

    /// The rows after the local text filter (the reference filters server
    /// side; the pane filters what it already has so typing never refetches).
    pub fn filtered_rows(&self) -> Vec<&PrRow> {
        let needle = self.search.search_query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return self.rows.iter().collect();
        }
        self.rows
            .iter()
            .filter(|r| {
                r.title.to_ascii_lowercase().contains(&needle)
                    || r.author.to_ascii_lowercase().contains(&needle)
                    || r.number.to_string().contains(&needle)
            })
            .collect()
    }

    /// The row of `number`, if loaded (checkout looks the head ref up here).
    pub fn find(&self, number: u32) -> Option<&PrRow> {
        self.rows.iter().find(|r| r.number == number)
    }
}

/// One `PullRequestSummary` (ide-github model.rs:73) as a row.
fn pr_row(p: &PullRequestSummary) -> PrRow {
    PrRow {
        number: p.number,
        title: p.title.clone(),
        author: p.author.clone(),
        state: p.state,
        is_draft: p.is_draft,
        head_ref: p.head_ref.clone(),
        base_ref: p.base_ref.clone(),
        url: p.url.clone(),
        created_at: p.created_at.clone(),
    }
}

// ---------------------------------------------------------------------------
// gh_api plumbing (api/client.ts graphql over `gh api graphql`)

/// The `gh_api` request of a GraphQL call: POST `graphql` with the query and
/// variables as the body (api/client.ts, ops/github.rs:168 passthrough).
pub fn graphql_request(query: &str, variables: &serde_json::Value) -> GhApiRequest {
    GhApiRequest {
        method: "POST".to_owned(),
        endpoint: "graphql".to_owned(),
        body: Some(serde_json::json!({ "query": query, "variables": variables }).to_string()),
        paginate: false,
        host: None,
    }
}

/// The `issueSearch` document sent through `gh_api` (api/queries.ts:314):
/// rows carry the list fields of GHPullRequestShort (api/types.ts:194), the
/// search text rides in variables (api/requests.ts:240).
pub const ISSUE_SEARCH_QUERY: &str = "query issueSearch($query: String!, $pageSize: Int = 50, $cursor: String) { \
 search(first: $pageSize, after: $cursor, type: ISSUE, query: $query) { \
 issueCount pageInfo { endCursor hasNextPage } \
 nodes { ... on PullRequest { id url number title state isDraft createdAt author { login } headRefName baseRefName } } } }";

/// The variables of one `issueSearch` call: the full search string
/// (`type:pr repo:o/r …`, data/model.ts:131), the cursor, the page size.
pub fn issue_search_variables(
    repo: &RepositoryCoordinates,
    search: &PrSearchValue,
    cursor: Option<&str>,
) -> serde_json::Value {
    serde_json::json!({
        "query": format!("type:pr {}", search.list_search_query(repo)),
        "cursor": cursor,
        "pageSize": PR_PAGE_SIZE,
    })
}

/// The GraphQL answer page: nodes plus the cursor (api/types.ts GHConnection).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueSearchPage {
    /// `data.search.nodes`, raw so callers keep every field.
    #[serde(default)]
    pub nodes: Vec<serde_json::Value>,
    pub page_info: IssueSearchPageInfo,
    #[serde(default)]
    pub issue_count: u64,
}

/// `data.search.pageInfo` (api/types.ts GHPageInfo).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueSearchPageInfo {
    pub end_cursor: Option<String>,
    pub has_next_page: bool,
}

/// Parses one `issueSearch` answer body (api/requests.ts:241 unwraps
/// `data.search`) into rows.
pub fn parse_issue_search_page(body: &str) -> Option<IssueSearchPage> {
    #[derive(serde::Deserialize)]
    struct Wrapper {
        data: WrapperData,
    }
    #[derive(serde::Deserialize)]
    struct WrapperData {
        search: IssueSearchPage,
    }
    serde_json::from_str::<Wrapper>(body).ok().map(|w| w.data.search)
}

/// `nodes` of a parsed page as rows (GHPullRequestShort's list fields,
/// api/types.ts:194; author may be null, a deleted user).
pub fn page_rows(page: &IssueSearchPage) -> Vec<PrRow> {
    page.nodes
        .iter()
        .map(|n| {
            let author =
                n.get("author").and_then(|a| a.get("login")).and_then(|l| l.as_str()).unwrap_or_default().to_owned();
            PrRow {
                number: n.get("number").and_then(|v| v.as_u64()).unwrap_or_default() as u32,
                title: n.get("title").and_then(|v| v.as_str()).unwrap_or_default().to_owned(),
                author,
                state: match n.get("state").and_then(|v| v.as_str()) {
                    Some("MERGED") => PrState::Merged,
                    Some("CLOSED") => PrState::Closed,
                    _ => PrState::Open,
                },
                is_draft: n.get("isDraft").and_then(|v| v.as_bool()).unwrap_or(false),
                head_ref: n.get("headRefName").and_then(|v| v.as_str()).unwrap_or_default().to_owned(),
                base_ref: n.get("baseRefName").and_then(|v| v.as_str()).unwrap_or_default().to_owned(),
                url: n.get("url").and_then(|v| v.as_str()).unwrap_or_default().to_owned(),
                created_at: n.get("createdAt").and_then(|v| v.as_str()).unwrap_or_default().to_owned(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_github::{GhRepo, PullRequestSummary};

    fn summary(number: u32, title: &str, author: &str, state: PrState) -> PullRequestSummary {
        PullRequestSummary {
            number,
            title: title.to_owned(),
            author: author.to_owned(),
            state,
            is_draft: false,
            head_ref: format!("pr-{number}"),
            base_ref: "main".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-02T00:00:00Z".into(),
            labels: Vec::new(),
            review_decision: None,
            url: format!("https://github.com/org/app/pull/{number}"),
            additions: 1,
            deletions: 0,
        }
    }

    #[test]
    fn search_terms_group_text_and_chips() {
        // data/model.ts:119 searchTerms: text in parentheses, then terms.
        let v = PrSearchValue {
            search_query: "fix crash OR leak".into(),
            state: Some(PrSearchState::Open),
            author_me: true,
            assignee_me: false,
            awaiting_review: true,
        };
        assert_eq!(v.search_terms().unwrap(), "(fix crash OR leak) is:open author:@me review-requested:@me");
        assert_eq!(PrSearchValue::default().search_terms(), None);
    }

    #[test]
    fn default_search_is_open() {
        // data/model.ts:61 DEFAULT_SEARCH.
        assert_eq!(PrSearchValue::open(), PrSearchValue { state: Some(PrSearchState::Open), ..Default::default() });
    }

    #[test]
    fn list_search_query_prefixes_repo() {
        // data/model.ts:131 listSearchQuery.
        let repo = RepositoryCoordinates { owner: "org".into(), name: "app".into() };
        let v = PrSearchValue { search_query: "fix".into(), state: Some(PrSearchState::Open), ..Default::default() };
        assert_eq!(v.list_search_query(&repo), "repo:org/app (fix) is:open");
        assert_eq!(PrSearchValue::default().list_search_query(&repo), "repo:org/app");
    }

    #[test]
    fn filter_count_counts_set_chips() {
        // data/model.ts:96 filterCount.
        let empty = PrSearchValue::default();
        assert_eq!(empty.filter_count(), 0);
        let three = PrSearchValue {
            search_query: "fix".into(),
            state: Some(PrSearchState::Merged),
            assignee_me: true,
            ..Default::default()
        };
        assert_eq!(three.filter_count(), 3);
    }

    #[test]
    fn with_query_keeps_chips() {
        // SearchPanel.tsx withQuery, list.test.tsx:88.
        let base = PrSearchValue { state: Some(PrSearchState::Open), ..Default::default() };
        let with = base.with_query("fix");
        assert_eq!(with.search_query, "fix");
        assert_eq!(with.state, Some(PrSearchState::Open));
        let cleared = with.with_query("");
        assert_eq!(cleared.search_query, "");
        assert_eq!(cleared.state, Some(PrSearchState::Open));
    }

    #[test]
    fn quick_filters_map_to_search_values() {
        // SearchPanel.tsx:60-68 quickFilters.
        assert!(QuickFilter::Authored.search().author_me);
        assert!(QuickFilter::Assigned.search().assignee_me);
        assert!(QuickFilter::ReviewRequested.search().awaiting_review);
        assert_eq!(QuickFilter::Open.search().state, Some(PrSearchState::Open));
    }

    #[test]
    fn gate_maps_every_availability_variant() {
        // GithubConnectionGate.tsx `Unavailable` cases.
        let ready = GhAvailability::Ready {
            repo: GhRepo {
                name_with_owner: "org/app".into(),
                url: "https://github.com/org/app".into(),
                default_branch: Some("main".into()),
                merge_commit_allowed: true,
                squash_merge_allowed: true,
                rebase_merge_allowed: true,
                viewer_permission: "WRITE".into(),
            },
            login: Some("ann".into()),
        };
        match GateState::from_availability(&ready) {
            GateState::Ready { repo, login } => {
                assert_eq!(repo.name_with_owner(), "org/app");
                assert_eq!(login.as_deref(), Some("ann"));
            }
            other => panic!("ready gate, got {other:?}"),
        }
        assert_eq!(GateState::from_availability(&GhAvailability::NotInstalled), GateState::MissingBinary);
        assert_eq!(
            GateState::from_availability(&GhAvailability::NotLoggedIn { message: "no token".into() }),
            GateState::Unauthenticated { message: "no token".into() }
        );
        assert_eq!(
            GateState::from_availability(&GhAvailability::NotGitHub { message: "not a repo".into() }),
            GateState::NotGitHub { message: "not a repo".into() }
        );
        assert_eq!(
            GateState::from_availability(&GhAvailability::Error { message: "boom".into() }),
            GateState::Error { message: "boom".into() }
        );
        assert!(!GateState::MissingBinary.is_ready());
    }

    #[test]
    fn model_folds_rows_and_filters_by_text() {
        let mut model = GithubModel::default();
        model.apply_list(&[
            summary(3, "Fix crash", "ann", PrState::Open),
            summary(2, "Add feature", "bob", PrState::Merged),
        ]);
        assert!(model.loaded);
        assert_eq!(model.rows.len(), 2);
        // The local text filter is a view over the loaded rows (the pane
        // refetches through set_search; here only the view changes).
        model.search.search_query = "crash".into();
        assert_eq!(model.filtered_rows().len(), 1);
        assert_eq!(model.filtered_rows()[0].number, 3);
        // number text matches too
        model.search.search_query = "2".into();
        assert_eq!(model.filtered_rows().len(), 1);
        assert_eq!(model.filtered_rows()[0].number, 2);
    }

    #[test]
    fn model_search_reset_clears_rows() {
        // data/list.ts setListSearch: different search drops rows.
        let mut model = GithubModel::default();
        model.apply_list(&[summary(1, "One", "ann", PrState::Open)]);
        model.set_search(PrSearchValue::open());
        assert!(model.rows.is_empty());
        assert!(!model.loaded);
        // same search keeps them
        model.apply_list(&[summary(1, "One", "ann", PrState::Open)]);
        model.set_search(PrSearchValue::open());
        assert_eq!(model.rows.len(), 1);
    }

    #[test]
    fn model_error_clears_list() {
        let mut model = GithubModel::default();
        model.apply_list(&[summary(1, "One", "ann", PrState::Open)]);
        model.set_error("HTTP 404".into());
        assert!(model.rows.is_empty());
        assert_eq!(model.error.as_deref(), Some("HTTP 404"));
    }

    #[test]
    fn gate_flip_drops_rows() {
        let mut model = GithubModel::default();
        model.set_availability(GateState::Ready {
            repo: RepositoryCoordinates { owner: "org".into(), name: "app".into() },
            login: Some("ann".into()),
        });
        model.apply_list(&[summary(1, "One", "ann", PrState::Open)]);
        model.set_availability(GateState::MissingBinary);
        assert!(model.rows.is_empty());
        assert!(!model.loaded);
    }

    #[test]
    fn state_tag_text() {
        // data/model.ts:394 stateTagText.
        let open = PrRow { state: PrState::Open, is_draft: false, ..row_stub() };
        assert_eq!(open.state_tag(), None);
        let draft = PrRow { state: PrState::Open, is_draft: true, ..row_stub() };
        assert_eq!(draft.state_tag(), Some("DRAFT"));
        let merged = PrRow { state: PrState::Merged, ..row_stub() };
        assert_eq!(merged.state_tag(), Some("MERGED"));
        let closed = PrRow { state: PrState::Closed, ..row_stub() };
        assert_eq!(closed.state_tag(), Some("CLOSED"));
    }

    fn row_stub() -> PrRow {
        PrRow {
            number: 1,
            title: "T".into(),
            author: "a".into(),
            state: PrState::Open,
            is_draft: false,
            head_ref: "b".into(),
            base_ref: "main".into(),
            url: "u".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn parse_issue_search_page_from_canned_gh_api_json() {
        // api/queries.ts:314 issueSearch shape (camelCase GraphQL fields),
        // one page with two nodes, one closed.
        let body = r#"{
            "data": {
                "search": {
                    "issueCount": 2,
                    "pageInfo": { "endCursor": "CUR", "hasNextPage": false },
                    "nodes": [
                        {
                            "id": "PR_1",
                            "url": "https://github.com/org/app/pull/1",
                            "number": 1,
                            "title": "Fix crash",
                            "state": "OPEN",
                            "isDraft": false,
                            "createdAt": "2026-12-05T12:00:00Z",
                            "author": { "login": "ann" },
                            "headRefName": "fix",
                            "baseRefName": "main"
                        },
                        {
                            "id": "PR_2",
                            "number": 2,
                            "title": "Old thing",
                            "state": "MERGED",
                            "isDraft": true,
                            "createdAt": "2026-12-01T09:30:00Z",
                            "author": null,
                            "headRefName": "old",
                            "baseRefName": "main"
                        }
                    ]
                }
            }
        }"#;
        let page = parse_issue_search_page(body).expect("parses");
        assert_eq!(page.issue_count, 2);
        assert_eq!(page.page_info.end_cursor.as_deref(), Some("CUR"));
        assert!(!page.page_info.has_next_page);
        let rows = page_rows(&page);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Fix crash");
        assert_eq!(rows[0].author, "ann");
        assert_eq!(rows[0].state_tag(), None);
        assert_eq!(rows[1].author, "");
        assert_eq!(rows[1].state, PrState::Merged);
        assert!(rows[1].is_draft);
        assert!(parse_issue_search_page("{}").is_none());
    }

    #[test]
    fn issue_search_variables_carry_the_full_query() {
        // requests.ts:240 searchPullRequests: the full search string
        // (`type:pr repo:o/r …`, data/model.ts:131).
        let repo = RepositoryCoordinates { owner: "org".into(), name: "app".into() };
        let v = issue_search_variables(&repo, &PrSearchValue::open(), None);
        assert_eq!(v["query"], "type:pr repo:org/app is:open");
        assert_eq!(v["pageSize"], PR_PAGE_SIZE);
        assert!(v["cursor"].is_null());
    }

    #[test]
    fn graphql_request_posts_the_query() {
        // api/client.ts: the query + variables as the body, endpoint graphql.
        let req = graphql_request("query issueSearch", &serde_json::json!({"query": "x"}));
        assert_eq!(req.method, "POST");
        assert_eq!(req.endpoint, "graphql");
        let body: serde_json::Value = serde_json::from_str(req.body.as_deref().unwrap()).unwrap();
        assert_eq!(body["query"], "query issueSearch");
        assert_eq!(body["variables"]["query"], "x");
    }

    #[test]
    fn list_query_maps_search_value() {
        // ops/github.rs:59 gh_pr_list's PrListQuery (ide-github lib.rs:144).
        let q = PrSearchValue {
            search_query: "fix".into(),
            state: Some(PrSearchState::Merged),
            author_me: true,
            awaiting_review: true,
            ..Default::default()
        }
        .list_query();
        assert_eq!(q.state, PrStateFilter::Merged);
        assert!(q.author_me && q.review_requested);
        assert_eq!(q.search, "fix");
        assert_eq!(q.limit, PR_PAGE_SIZE);
    }

    #[test]
    fn find_row_by_number() {
        let mut model = GithubModel::default();
        model.apply_list(&[summary(7, "Seven", "ann", PrState::Open)]);
        assert_eq!(model.find(7).map(|r| r.number), Some(7));
        assert!(model.find(8).is_none());
    }
}
