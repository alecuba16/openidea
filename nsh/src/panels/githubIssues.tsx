/**
 * The GitHub Issues tool window: the connected repository's issues, ported from
 * `src/features/github/issues`.
 *
 * `gh_availability` gates the list first (no gh, no login and no GitHub remote
 * are three different answers), then `gh_api` reads the REST endpoints the
 * reference reaches through GraphQL: `repos/o/n/issues` while only the state
 * and quick filters are set, `search/issues` once the query has text. Rows with
 * a `pull_request` field are pull requests the issues endpoint returns too.
 *
 * Not ported: the context menu and New Issue, whose reference actions
 * (`github.issue.*`) are workbench actions, not backend commands; and search
 * history, which the reference keeps in localStorage, with no nsh equivalent
 * yet. A row press opens the issue in the browser: nsh's View has no
 * double-click event, and `openUrl` is the open path it does have.
 *
 * The header carries the reference's `IssuesHeaderTabs`: one non-closable
 * repository tab, drawn only while `gh_availability` answers `ready`, beside
 * the Refresh button. Not ported from that header: the account badge and the
 * New Issue button, both workbench actions this window has no wire for.
 */
import { computed, cleanup, effect, openUrl, signal, List, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { metrics } from "../ui/metrics";
import { TabStrip } from "./panelTabs";
import { issuesHeaderTabs } from "./issuesHeaderTabs";
import type { Panel } from "./types";

export type GhRepo = { nameWithOwner: string; url: string };

export type GhAvailability =
  | { kind: "ready"; repo: GhRepo; login: string | null }
  | { kind: "notInstalled" }
  | { kind: "notLoggedIn"; message: string }
  | { kind: "notGitHub"; message: string }
  | { kind: "error"; message: string };

type IssueLabel = { name: string };

type IssueItem = {
  number: number;
  title: string;
  state: "open" | "closed";
  html_url?: string;
  user?: { login?: string } | null;
  labels?: IssueLabel[];
  comments?: number;
  created_at?: string;
  /** Present when the row is a pull request: the issues endpoint returns those too. */
  pull_request?: unknown;
};

const PAGE_SIZE = 30;
const STATE_FILTERS = ["open", "closed", "all"] as const;
const QUICK_FILTERS = [
  { id: "none", title: "Open" },
  { id: "yours", title: "Your issues" },
  { id: "assigned", title: "Assigned to you" },
] as const;

type StateFilter = (typeof STATE_FILTERS)[number];
type QuickFilter = (typeof QUICK_FILTERS)[number]["id"];

const availability = signal<GhAvailability | null>(null);
const issues = signal<readonly IssueItem[]>([]);
const stateFilter = signal<StateFilter>("open");
const quickFilter = signal<QuickFilter>("none");
const queryInput = signal("");
const appliedQuery = signal("");
const loading = signal(false);
const failure = signal("");
const loaded = signal(false);
const page = signal(1);
const hasMore = signal(true);
let seq = 0;

const login = computed((): string | null => {
  const a = availability();
  return a?.kind === "ready" ? a.login : null;
});

/** A reason the list cannot be shown, or "" when it can. */
const blocker = computed((): string => {
  const a = availability();
  if (!a) return "";
  switch (a.kind) {
    case "ready":
      return "";
    case "notInstalled":
      return "GitHub CLI (gh) is not installed";
    case "notLoggedIn":
      return "Not signed in to GitHub: run `gh auth login`";
    case "notGitHub":
      return "This project has no GitHub remote";
    default:
      return a.message;
  }
});

async function ghApi<T>(endpoint: string): Promise<T> {
  const text = await call(
    invoke<string>("gh_api", {
      request: { method: "GET", endpoint, body: null, paginate: false, host: null },
    }),
  );
  return text.trim() ? (JSON.parse(text) as T) : (null as T);
}

function toRows(list: unknown): IssueItem[] {
  return (Array.isArray(list) ? list : []).filter(
    (row): row is IssueItem => !!row && typeof row.number === "number" && !row.pull_request,
  );
}

async function loadPage(repo: GhRepo, viewerLogin: string | null, next: number, mine: number): Promise<void> {
  const [owner, name] = repo.nameWithOwner.split("/");
  const text = appliedQuery().trim();
  const exact = /^#(\d+)$/.exec(text);
  let rows: IssueItem[];
  let more = false;
  if (exact) {
    const one = await ghApi<IssueItem | null>(`repos/${owner}/${name}/issues/${exact[1]}`);
    rows = one && !one.pull_request ? [one] : [];
  } else if (text) {
    const terms = [`repo:${owner}/${name}`, "is:issue"];
    if (stateFilter() !== "all") terms.push(`is:${stateFilter()}`);
    if (quickFilter() === "yours" && viewerLogin) terms.push(`author:${viewerLogin}`);
    if (quickFilter() === "assigned" && viewerLogin) terms.push(`assignee:${viewerLogin}`);
    terms.push(text);
    // Each term goes through `encodeURIComponent`: a bare `&`, `#` or `+` in what
    // the user typed would otherwise end the `q` parameter early.
    const q = terms.map(encodeURIComponent).join("+");
    const found = await ghApi<{ items?: unknown } | null>(`search/issues?q=${q}&per_page=${PAGE_SIZE}&page=${next}`);
    rows = toRows(found?.items);
    more = rows.length === PAGE_SIZE;
  } else {
    const params = [`state=${stateFilter()}`, `per_page=${PAGE_SIZE}`, `page=${next}`];
    if (quickFilter() === "yours" && viewerLogin) params.push(`creator=${viewerLogin}`);
    if (quickFilter() === "assigned" && viewerLogin) params.push(`assignee=${viewerLogin}`);
    rows = toRows(await ghApi<unknown>(`repos/${owner}/${name}/issues?${params.join("&")}`));
    more = rows.length === PAGE_SIZE;
  }
  if (mine !== seq) {
    console.error("ghi: stale page result", mine, seq, next);
    return;
  }
  console.error("ghi: page rows", next, rows.length, rows[0]?.number);
  page.set(next);
  if (next === 1) {
    issues.set(rows);
  } else {
    const seen = new Set(issues().map((issue) => issue.number));
    issues.set([...issues(), ...rows.filter((issue) => !seen.has(issue.number))]);
  }
  hasMore.set(more);
  loaded.set(true);
}

/** Reloads from the first page, re-asking availability so a fresh login is picked up. */
async function run(): Promise<void> {
  const mine = ++seq;
  loading.set(true);
  failure.set("");
  try {
    const a = await call(invoke<GhAvailability>("gh_availability", {}));
    if (mine !== seq) return;
    availability.set(a);
    if (a.kind !== "ready") {
      issues.set([]);
      hasMore.set(false);
      loaded.set(true);
      return;
    }
    await loadPage(a.repo, a.login, 1, mine);
  } catch (e) {
    if (mine !== seq) return;
    failure.set(e instanceof Error ? e.message : String(e));
    issues.set([]);
    hasMore.set(false);
    loaded.set(true);
  } finally {
    if (mine === seq) loading.set(false);
  }
}

async function loadMore(): Promise<void> {
  const a = availability();
  if (a?.kind !== "ready" || loading() || !hasMore() || !loaded()) return;
  const mine = ++seq;
  loading.set(true);
  try {
    await loadPage(a.repo, a.login, page() + 1, mine);
  } catch (e) {
    // Keep the rows already on screen; only the next page failed.
    if (mine === seq) failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (mine === seq) loading.set(false);
  }
}

function clearFilters() {
  queryInput.set("");
  appliedQuery.set("");
  quickFilter.set("none");
  stateFilter.set("all");
}

function countAgo(n: number, unit: string): string {
  return `${n} ${unit}${n === 1 ? "" : "s"} ago`;
}

/** GitHub-style relative date, like the reference's `prettyDate`. */
function relativeTime(date: string): string {
  const ms = Date.parse(date);
  if (Number.isNaN(ms)) return "";
  const delta = Math.max(0, Date.now() - ms);
  const minute = 60_000;
  const hour = 60 * minute;
  const day = 24 * hour;
  if (delta < minute) return "just now";
  if (delta < hour) return countAgo(Math.floor(delta / minute), "minute");
  if (delta < day) return countAgo(Math.floor(delta / hour), "hour");
  if (delta < 2 * day) return "yesterday";
  if (delta < 30 * day) return countAgo(Math.floor(delta / day), "day");
  return `on ${new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" })}`;
}

function openInBrowser(issue: IssueItem) {
  if (!issue.html_url) return;
  // A refused open (the app's `openUrl` capability, a browser target) is worth
  // saying out loud: the row otherwise looks inert.
  void openUrl(issue.html_url).catch((e) => {
    notify({ kind: "error", text: `Cannot open ${issue.html_url}: ${e instanceof Error ? e.message : String(e)}` });
  });
}

function IssueRowView(props: { issue: IssueItem }) {
  const issue = props.issue;
  const open = issue.state === "open";
  const created = issue.created_at ? relativeTime(issue.created_at) : "";
  const author = issue.user?.login ?? null;
  const comments = issue.comments ?? 0;
  return (
    <View class="px-2 py-1 rounded-sm hover:bg-bg-tree-hover" onPress={() => openInBrowser(issue)}>
      <View class="flex-row items-center gap-2">
        <Text class={`text-[11px] ${open ? "text-success" : "text-danger"}`}>{open ? "●" : "✕"}</Text>
        <Text class="flex-1 text-[12px] text-fg truncate">{issue.title}</Text>
        <Each of={(issue.labels ?? []).slice(0, 2)} key={(label) => label.name}>
          {(label) => (
            <View class="rounded-sm bg-bg-field border border-border px-1">
              <Text class="text-[10px] text-fg-secondary">{label().name}</Text>
            </View>
          )}
        </Each>
        <If when={!open}>
          <Text class="text-[10px] text-danger">closed</Text>
        </If>
        <If when={comments > 0}>
          <Text class="text-[10px] text-fg-secondary">{comments === 1 ? "1 comment" : `${comments} comments`}</Text>
        </If>
      </View>
      <View class="flex-row items-center gap-2">
        <Text class="text-[10px] text-fg-secondary">{`#${issue.number}`}</Text>
        <Text class="flex-1 text-[10px] text-fg-secondary truncate">
          {created ? (author ? `created ${created}, by ${author}` : `created ${created}`) : ""}
        </Text>
      </View>
    </View>
  );
}

function IssuesEmpty() {
  const filtered = () => stateFilter() !== "all" || quickFilter() !== "none" || !!appliedQuery();
  const text = () => {
    if (loading()) return "Loading issues…";
    if (blocker()) return blocker();
    return filtered() ? "No issues matching the filters" : "No issues in this repository";
  };
  return (
    <View class="flex-1 items-center justify-center gap-2 px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
      <If when={!loading() && !blocker() && filtered()}>
        <Button
          accessibilityLabel="Clear issue filters"
          onPress={() => clearFilters()}
          class="px-2 rounded-md bg-bg-field border border-border"
        >
          <Text class="text-[11px] text-fg">Clear filters</Text>
        </Button>
      </If>
    </View>
  );
}

function IssuesPanel() {
  effect(() => {
    const key = `${stateFilter()}|${quickFilter()}|${appliedQuery()}`;
    void key;
    void run();
    // A reply the panel will not see must not land: the next run, or the
    // unmount, retires whatever is still in flight.
    cleanup(() => {
      seq++;
    });
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Input
          value={queryInput()}
          onChange={(e) => queryInput.set(e.value)}
          onSubmit={(e) => appliedQuery.set(e.text.trim())}
          placeholder="Title or #number"
          accessibilityLabel="Search issues"
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[11px] text-fg"
        />
      </View>
      <View class="flex-row flex-wrap items-center gap-1 px-2 pb-1">
        <Each of={STATE_FILTERS} key={(filter) => filter}>
          {(filter) => (
            <Button
              accessibilityLabel={`Show ${filter()} issues`}
              selected={stateFilter() === filter()}
              onPress={() => stateFilter.set(filter())}
              class="px-2 rounded-md hover:bg-bg-hover"
            >
              <Text class={stateFilter() === filter() ? "text-[11px] text-accent" : "text-[11px] text-fg-secondary"}>
                {filter()}
              </Text>
            </Button>
          )}
        </Each>
        <View class="w-2" />
        <Each of={QUICK_FILTERS} key={(filter) => filter.id}>
          {(filter) => (
            <Button
              accessibilityLabel={filter().title}
              selected={quickFilter() === filter().id && stateFilter() === "open"}
              disabled={filter().id !== "none" && !login()}
              onPress={() => {
                stateFilter.set("open");
                quickFilter.set(filter().id);
              }}
              class="px-2 rounded-md hover:bg-bg-hover"
            >
              <Text
                class={
                  quickFilter() === filter().id && stateFilter() === "open"
                    ? "text-[11px] text-accent"
                    : "text-[11px] text-fg-secondary"
                }
              >
                {filter().title}
              </Text>
            </Button>
          )}
        </Each>
      </View>
      <If when={loading() && issues().length > 0}>
        <View class="px-2 pb-1">
          <Text class="text-[11px] text-fg-secondary">Loading…</Text>
        </View>
      </If>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <List
        class="flex-1"
        each={issues()}
        keyExtractor={(issue) => String(issue.number)}
        empty={<IssuesEmpty />}
        onLoadMore={() => void loadMore()}
        accessibilityLabel="GitHub Issues"
      >
        {(issue) => <IssueRowView issue={issue()} />}
      </List>
    </View>
  );
}

/**
 * The header's repository tab strip, the reference's `IssuesHeaderTabs`:
 * hidden while there is no connection, as its `if (!connection) return null`.
 * Gate and items are read inside JSX because a component body runs once.
 */
function IssuesHeaderTabs() {
  const items = () => issuesHeaderTabs(availability());
  return (
    <If when={items().length > 0} else={null}>
      <TabStrip items={items()} activeId="list" onSelect={() => {}} accessibilityLabel="GitHub Issues repository" />
    </If>
  );
}

export const panel: Panel = {
  id: "githubIssues",
  render: () => <IssuesPanel />,
  header: () => (
    <>
      <IssuesHeaderTabs />
      <Button
        accessibilityLabel="Refresh issues"
        onPress={() => void run()}
        class="h-6 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Refresh</Text>
      </Button>
    </>
  ),
};
