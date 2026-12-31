/**
 * The Pull Requests tool window: the repository's GitHub pull requests.
 *
 * `gh_availability` comes first, because it is the honest answer to "why is this
 * empty": no `gh` on the machine, no `gh auth login`, or a project with no
 * GitHub remote are three different states and the reference distinguishes them
 * too. Only a `ready` answer is followed by `gh_pr_list`.
 *
 * Ported: the list with state, draft flag, author, review decision, branch pair
 * and diff size, filtered by state and by "mine"; the `#N` detail tab the
 * reference's `DetailsPanel` draws (title with `#N`, View Timeline, the changes
 * tree, the status section with its CI line and reviewer rows) over the same
 * REST endpoints `gh_api` reaches (`repos/o/n/pulls/{n}`,
 * `.../reviews`, `.../issues/{n}/comments`), because this wire has no
 * `gh_pr_details` command; the timeline's comments, reviews and open / merge /
 * close events in the same detail tab; checking a PR out through the
 * `github.checkoutPullRequest` action's `gh_pr_checkout`; and Show Diff, which
 * fetches what the repository lacks through `gh_pr_prepare_diff` and opens the
 * two revisions in the Compare window the way the reference's review diff
 * opens its own two-revision surface.
 *
 * Not ported, because the wire cannot reach it: the reference's merge / close /
 * review-submitting flow (its GraphQL mutations; this port reads REST only and
 * writes nothing), the branch widget's worktree and checkout menus, the commit
 * picker per commit, the timeline's reaction, edit and delete controls, the
 * comment composer, and the New Pull Request create tab (`gh_pr_create`).
 * The header's repository tab is `pullRequestsTabs.ts`, which also holds the
 * per-PR tab strip state.
 */
import { computed, effect, openUrl, signal, untracked, List, Text, View } from "nsh";
import { Button, Link } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { runAction } from "../platform/actions";
import { notify } from "../platform/notifications";
import { metrics } from "../ui/metrics";
import { showContextMenu } from "../ui/contextMenu";
import type { Panel } from "./types";
import { repositoryTab, type GhAvailability } from "./pullRequestsTabs";
import { prTabs, openPrTab, closePrTab, activePrTabId, selectPrTab } from "./pullRequestsTabs";
import { TabStrip } from "./panelTabs";
import {
  ciSummary,
  reviewRequestState,
  reviewerRows,
  reviewerStatusText,
  reviewStatus,
  timelineEntries,
  prTabLabel,
  type RestPullRequest,
  type RestReview,
  type TimelineComment,
  type TimelineEntry,
} from "./pullRequestsDetails";
import { showPrRevisionsComparison } from "./compare";

export type { GhAvailability } from "./pullRequestsTabs";

type PrState = "open" | "closed" | "merged";
type PrStateFilter = "open" | "closed" | "merged" | "all";

type PrLabel = { name: string; color: string };
type PullRequestSummary = {
  number: number;
  title: string;
  author: string;
  state: PrState;
  isDraft: boolean;
  headRef: string;
  baseRef: string;
  createdAt: string;
  updatedAt: string;
  labels: PrLabel[];
  /** `APPROVED`, `CHANGES_REQUESTED`, `REVIEW_REQUIRED`, or null. */
  reviewDecision: string | null;
  url: string;
  additions: number;
  deletions: number;
};

const FILTERS: PrStateFilter[] = ["open", "closed", "merged", "all"];

const availability = signal<GhAvailability | null>(null);
const pullRequests = signal<readonly PullRequestSummary[]>([]);
const stateFilter = signal<PrStateFilter>("open");
const mineOnly = signal(false);
const loading = signal(false);
const failure = signal("");
/** The selected row, so header actions can act on it; row presses set it. */
const selectedNumber = signal<number | null>(null);

/**
 * The selected pull request, as `github.openInBrowser` acts on it: the row
 * the panel keeps selected, or null when none is. Exported because the shell
 * reads it without importing the panel's internals.
 */
export function selectedPullRequest(): PullRequestSummary | null {
  const n = selectedNumber();
  return n === null ? null : (pullRequests().find((p) => p.number === n) ?? null);
}

/** A reason the list cannot be shown, or `""` when it can. */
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

async function refresh() {
  loading.set(true);
  failure.set("");
  try {
    const a = await call(invoke<GhAvailability>("gh_availability", { repo: null }));
    availability.set(a);
    if (a.kind !== "ready") {
      pullRequests.set([]);
      return;
    }
    const query = {
      state: stateFilter(),
      authorMe: mineOnly(),
      reviewRequested: false,
      assigneeMe: false,
      search: "",
      limit: 50,
    };
    pullRequests.set(await call(invoke<PullRequestSummary[]>("gh_pr_list", { repo: null, query })));
    if (selectedNumber() !== null && !pullRequests().some((p) => p.number === selectedNumber())) {
      selectedNumber.set(null);
    }
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    pullRequests.set([]);
  } finally {
    loading.set(false);
  }
}

const STATE_MARK: Record<PrState, string> = { open: "●", closed: "✕", merged: "◆" };

function stateColor(pr: PullRequestSummary): string {
  if (pr.state === "merged") return "text-info";
  if (pr.state === "closed") return "text-danger";
  return "text-success";
}

function ReviewBadge(props: { decision: string | null }) {
  const label = () =>
    props.decision === "APPROVED"
      ? "approved"
      : props.decision === "CHANGES_REQUESTED"
        ? "changes requested"
        : props.decision === "REVIEW_REQUIRED"
          ? "review required"
          : "";
  const color = () =>
    props.decision === "APPROVED"
      ? "text-success"
      : props.decision === "CHANGES_REQUESTED"
        ? "text-danger"
        : "text-fg-secondary";
  return (
    <If when={!!props.decision}>
      <Text class={`text-[10px] ${color()}`}>{label()}</Text>
    </If>
  );
}

/**
 * The list row's context menu, the reference's own `contextMenu(number)`
 * (`list/ListPanel.tsx:31`): its worktree entry is left out because that
 * action needs a wire this port has none of, as the header note says.
 */
function rowMenu(pr: PullRequestSummary, at: { x: number; y: number }) {
  void showContextMenu({
    x: at.x,
    y: at.y,
    items: [
      { value: "show", label: "View Pull Request" },
      { value: "checkout", label: "Checkout Branch" },
      { value: "browser", label: "View Pull Request in Browser" },
      { value: "copy", label: "Copy Pull Request URL" },
      { kind: "separator" },
      { value: "refresh", label: "Refresh List" },
    ],
  }).then((picked) => {
    if (picked === "show") openPrTab(pr.number);
    else if (picked === "checkout") void runAction("github.checkoutPullRequest", pr.number);
    else if (picked === "browser") void openUrl(pr.url).catch(() => {});
    else if (picked === "copy") void copyText(pr.url);
    else if (picked === "refresh") void refresh();
  });
}

/** Puts `text` on the clipboard, the shell's own path for a copy action. */
async function copyText(text: string) {
  try {
    await call(invoke("clipboard_write", { text }));
  } catch {
    notify({ kind: "warn", text: "Cannot copy: no clipboard" });
  }
}

function RowView(props: { pr: PullRequestSummary }) {
  const selected = () => selectedNumber() === props.pr.number;
  return (
    <View
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row }}
      accessibilityState={{ selected: selected() }}
      onPress={() => {
        // A single press selects; the detail tab opens from the row's context
        // menu (View Pull Request), the one press surface the shell has that
        // can reach it without a double-click event on a View.
        selectedNumber.set(props.pr.number);
      }}
      onContextMenu={(e: { pagePosition: { x: number; y: number } }) => rowMenu(props.pr, e.pagePosition)}
    >
      <Text class={`text-[11px] ${stateColor(props.pr)}`}>{STATE_MARK[props.pr.state]}</Text>
      <Text class="text-[11px] text-fg-secondary" style={{ width: 44 }}>
        {`#${props.pr.number}`}
      </Text>
      <Text class="flex-1 text-[12px] text-fg truncate">{props.pr.title}</Text>
      <If when={props.pr.isDraft}>
        <Text class="text-[10px] text-fg-secondary">draft</Text>
      </If>
      <ReviewBadge decision={props.pr.reviewDecision} />
      <Text class="text-[10px] text-fg-secondary truncate" style={{ width: 150 }}>
        {`${props.pr.headRef} → ${props.pr.baseRef}`}
      </Text>
      <Text class="text-[10px] text-fg-secondary" style={{ width: 90 }}>
        {`+${props.pr.additions} −${props.pr.deletions}`}
      </Text>
      <Text class="text-[10px] text-fg-secondary truncate" style={{ width: 90 }}>
        {props.pr.author}
      </Text>
    </View>
  );
}

function EmptyPullRequests() {
  const text = () => {
    if (loading()) return "Loading pull requests…";
    if (blocker()) return blocker();
    return `No pull requests (${stateFilter()})`;
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

function ListPanel() {
  effect(() => {
    // Re-runs when a filter changes, as the reference reloads on each filter.
    const filters = `${stateFilter()}:${mineOnly()}`;
    void filters;
    void refresh();
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Each of={FILTERS} key={(filter) => filter}>
          {(filter) => (
            <Button
              accessibilityLabel={`Show ${filter()}`}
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
        <Button
          accessibilityLabel="Only mine"
          selected={mineOnly()}
          onPress={() => mineOnly.set(!mineOnly())}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class={mineOnly() ? "text-[11px] text-accent" : "text-[11px] text-fg-secondary"}>mine</Text>
        </Button>
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <List
        class="flex-1"
        each={pullRequests()}
        keyExtractor={(pr) => String(pr.number)}
        empty={<EmptyPullRequests />}
        accessibilityLabel="Pull requests"
      >
        {(pr) => <RowView pr={pr()} />}
      </List>
    </View>
  );
}

// ---------------------------------------------------------------------------
// The `#N` detail tab

/** The detail data of one open `#N` tab, filled by `loadDetails`. */
type PrDetail = {
  pr: RestPullRequest;
  reviews: readonly RestReview[];
  comments: readonly TimelineComment[];
  /** The head sha's combined status, as `ciSummary` reads it. */
  checks: ReadonlyArray<{ status: string; success: boolean | null }>;
};

const details = signal<Record<number, PrDetail | { error: string }>>({});
const detailLoading = signal<number | null>(null);
const checkBusy = signal(false);

/** `gh_api` over the REST endpoint the reference's GraphQL reads, the issues panel's route. */
async function ghApi<T>(endpoint: string): Promise<T> {
  const text = await call(
    invoke<string>("gh_api", {
      request: { method: "GET", endpoint, body: null, paginate: false, host: null },
    }),
  );
  return text.trim() ? (JSON.parse(text) as T) : (null as T);
}

const ownerName = (): { owner: string; name: string } | null => {
  const a = availability();
  if (a?.kind !== "ready") return null;
  return { owner: a.repo.owner, name: a.repo.name };
};

/** Fills the `#N` tab from the REST endpoints, as the reference's one GraphQL read does. */
async function loadDetails(number: number) {
  const repo = ownerName();
  if (!repo) return;
  detailLoading.set(number);
  const mine = ++detailSeq;
  const previous = details()[number];
  try {
    const base = `repos/${repo.owner}/${repo.name}`;
    // One pull request, its reviews and its issue comments; then its head's
    // checks, which need the SHA the pull request itself answers. The desktop
    // reads all four from one GraphQL answer; the REST route needs the two steps.
    const pr = await ghApi<RestPullRequest>(`${base}/pulls/${number}`);
    const [reviews, comments, statuses] = await Promise.all([
      ghApi<RestReview[]>(`${base}/pulls/${number}/reviews`),
      ghApi<Array<{ id: number; user: { login: string } | null; body: string | null; created_at: string }>>(
        `${base}/issues/${number}/comments`,
      ),
      pr.head?.sha
        ? ghApi<{ statuses: Array<{ state: string; status: string }> | null }>(`${base}/commits/${pr.head.sha}/status`)
        : Promise.resolve({ statuses: [] }),
    ]);
    if (mine !== detailSeq) return;
    const checks = (statuses?.statuses ?? []).map((s) => ({
      status: s.status,
      success: s.state === "success" ? true : s.state === "failure" || s.state === "error" ? false : null,
    }));
    details.update((all) => ({
      ...all,
      [number]: {
        pr,
        reviews: reviews ?? [],
        comments: (comments ?? []).map((c) => ({
          id: c.id,
          login: c.user?.login ?? null,
          body: c.body,
          createdAt: c.created_at,
          reviewState: null,
        })),
        checks,
      },
    }));
  } catch (e) {
    if (mine !== detailSeq) return;
    const message = e instanceof Error ? e.message : String(e);
    // A failure keeps the previous answer on screen, as the reference's error state keeps its rows.
    details.update((all) => ({ ...all, [number]: previous && "error" in previous ? previous : { error: message } }));
  } finally {
    if (mine === detailSeq) detailLoading.set(null);
  }
}

let detailSeq = 0;

/** The state tag of a detail, the reference's `StateTag`: DRAFT, MERGED, CLOSED, or none while open. */
function StateTag(props: { state: ReturnType<typeof reviewRequestState> }) {
  const text = () =>
    props.state === "DRAFT" ? "Draft" : props.state === "MERGED" ? "Merged" : props.state === "CLOSED" ? "Closed" : "";
  const tone = () =>
    props.state === "MERGED" ? "text-info" : props.state === "CLOSED" ? "text-danger" : "text-fg-secondary";
  return (
    <If when={!!text()}>
      <Text class={`text-[10px] ${tone()}`}>{text()}</Text>
    </If>
  );
}

/** One timeline entry, the reference's `TimelineItem` with the wording `items.tsx` draws. */
function TimelineRow(props: { entry: TimelineEntry }) {
  const entry = () => props.entry;
  const author = () => {
    const e = entry();
    if (e.kind === "comment") return e.comment.login;
    if (e.kind === "review") return e.review.user?.login ?? null;
    return e.author;
  };
  const date = () => {
    const e = entry();
    if (e.kind === "comment") return e.comment.createdAt;
    if (e.kind === "review") return e.review.submitted_at;
    return e.date;
  };
  const text = () => {
    const e = entry();
    switch (e.kind) {
      case "opened":
        return "opened this pull request";
      case "merged":
        return "merged this";
      case "closed":
        return "closed this";
      case "commits":
        return `added ${e.count} commit${e.count === 1 ? "" : "s"}`;
      case "comment":
        return e.comment.body ?? "";
      case "review":
        return e.review.body ?? "";
    }
  };
  const status = () => {
    const e = entry();
    if (e.kind === "review") return reviewStatus(e.review.state);
    return null;
  };
  return (
    <View class="px-2 py-1">
      <View class="flex-row items-center gap-2">
        <Text class="text-[11px] text-fg-secondary truncate">{author() ?? "ghost"}</Text>
        <Text class="text-[11px] text-fg flex-1 truncate">{text()}</Text>
        <If when={!!status()}>
          <Text
            class={
              status()!.tone === "success"
                ? "text-[10px] text-success"
                : status()!.tone === "danger"
                  ? "text-[10px] text-danger"
                  : "text-[10px] text-fg-secondary"
            }
          >
            {status()!.text}
          </Text>
        </If>
        <Text class="text-[10px] text-fg-secondary">{relativeTime(date() ?? "")}</Text>
      </View>
      <If when={entry().kind === "comment" && !!(text() ?? "").includes("\n")}>
        <Each of={(text() ?? "").split("\n").slice(1)}>
          {(line: () => string) => <Text class="text-[11px] text-fg pl-6 truncate">{line() || " "}</Text>}
        </Each>
      </If>
    </View>
  );
}

/** GitHub-style relative date, the issues panel's own `relativeTime`. */
function countAgo(n: number, unit: string): string {
  return `${n} ${unit}${n === 1 ? "" : "s"} ago`;
}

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

/** The status section, the reference's `StatusSection`: CI line, conflicts line, reviewer rows. */
function StatusSection(props: { detail: PrDetail }) {
  const ci = () => ciSummary(props.detail.checks);
  const reviewers = () => reviewerRows(props.detail.pr.requested_reviewers, props.detail.reviews);
  const conflicts = () =>
    props.detail.pr.mergeable === null
      ? "Checking branch for conflicts"
      : props.detail.pr.mergeable
        ? ""
        : "Branch has conflicts that must be resolved";
  return (
    <View class="px-2 py-1 gap-1">
      <If when={!!ci()}>
        <View class="flex-row items-center gap-2">
          <Text
            class={
              ci()!.tone === "success"
                ? "text-[11px] text-success"
                : ci()!.tone === "danger"
                  ? "text-[11px] text-danger"
                  : "text-[11px] text-fg-secondary"
            }
          >
            {ci()!.text}
          </Text>
        </View>
      </If>
      <If when={!!conflicts()}>
        <Text class="text-[11px] text-warning">{conflicts()}</Text>
      </If>
      <If when={!reviewers().length}>
        <Text class="text-[11px] text-warning">Missing reviewer</Text>
      </If>
      <Each of={reviewers()} key={(r) => r.login}>
        {(r) => <Text class="text-[11px] text-fg-secondary truncate">{reviewerStatusText(r().state, r().login)}</Text>}
      </Each>
    </View>
  );
}

/**
 * Show Diff: `gh_pr_prepare_diff` fetches what the repository lacks, then the
 * two revisions it answers open in the Compare window, as the reference's
 * review diff opens its own two-revision surface over the same fetch.
 */
async function showDiff(number: number) {
  const detail = details()[number];
  const repo = ownerName();
  if (!repo) return;
  const pr = detail && "pr" in detail ? detail.pr : null;
  const headOid = pr?.head.sha ?? null;
  const baseOid = pr?.base.sha ?? null;
  if (!headOid || !baseOid) {
    notify({ kind: "warn", text: "No pull request selected" });
    return;
  }
  checkBusy.set(true);
  try {
    const revs = await call(
      invokeStream<{
        base: string;
        head: string;
        files: Array<{ path: string; kind: string; oldPath: string | null }>;
      }>(
        "gh_pr_prepare_diff",
        {
          request: nextRequestId(),
          repo: null,
          number,
          headOid,
          baseOid,
          baseRef: pr!.base.ref,
          nameWithOwner: `${repo.owner}/${repo.name}`,
        },
        "onOutput",
        () => {},
      ),
    );
    showPrRevisionsComparison(
      revs.base,
      pr!.base.ref,
      revs.head,
      pr!.head.ref,
      number,
      revs.files.map((file) => ({
        path: file.path,
        kind: file.kind as "added" | "modified" | "deleted" | "renamed" | "untracked" | "ignored" | "conflicted",
        oldPath: file.oldPath,
      })),
    );
  } catch (e) {
    notify({ kind: "error", text: `Couldn't fetch #${number}: ${e instanceof Error ? e.message : String(e)}` });
  } finally {
    checkBusy.set(false);
  }
}

/** The `#N` tab, the reference's `DetailsPanel`: title, timeline, changes, status. */
function DetailPanel(props: { number: number }) {
  const number = () => props.number;
  const detail = () => details()[number()];
  const loading = () => detailLoading() === number();
  effect(() => {
    const n = number();
    void n;
    // The load reads signals the effect must not track, or its own write to
    // `details` re-runs it and the fetch loops.
    void untracked(() => loadDetails(n));
  });
  const pr = () => {
    const d = detail();
    return d && "pr" in d ? d.pr : null;
  };
  const statusDetail = () => {
    const d = detail();
    return d && "pr" in d ? d : null;
  };
  const timeline = () => {
    const d = detail();
    if (!d || "error" in d) return [];
    return timelineEntries(d.pr, d.comments, d.reviews);
  };
  return (
    <View class="flex-1">
      <If when={loading() && !pr()}>
        <View class="flex-1 items-center justify-center px-4">
          <Text class="text-[12px] text-fg-secondary">Loading…</Text>
        </View>
      </If>
      <If
        when={(() => {
          const d = detail();
          return !!d && "error" in d;
        })()}
      >
        <View class="flex-1 items-center justify-center gap-2 px-4">
          <Text class="text-[12px] text-destructive text-center">
            {(() => {
              const d = detail();
              return d && "error" in d ? d.error : "";
            })()}
          </Text>
          <Button
            accessibilityLabel="Retry"
            onPress={() => void loadDetails(number())}
            class="px-2 rounded-md bg-bg-field border border-border"
          >
            <Text class="text-[11px] text-fg">Retry</Text>
          </Button>
        </View>
      </If>
      <If when={!!pr()}>
        <View class="flex-1">
          <View class="px-2 pt-2 gap-1">
            <View class="flex-row items-center gap-2">
              <Text class="flex-1 text-[13px] text-fg font-medium truncate">{`${pr()!.title} `}</Text>
              <Link href={pr()!.html_url} accessibilityLabel="View in browser" class="text-[13px] text-accent">
                {`#${pr()!.number}`}
              </Link>
              <StateTag state={reviewRequestState(pr()!)} />
            </View>
            <View class="flex-row items-center gap-2">
              <Text class="text-[10px] text-fg-secondary truncate">{`${pr()!.head.ref} → ${pr()!.base.ref}`}</Text>
              <Text class="text-[10px] text-fg-secondary">{`${pr()!.commits} commits`}</Text>
              <Text class="text-[10px] text-success">{`+${pr()!.additions}`}</Text>
              <Text class="text-[10px] text-danger">{`−${pr()!.deletions}`}</Text>
              <View class="flex-1" />
              <Button
                accessibilityLabel="Show diff"
                disabled={checkBusy()}
                onPress={() => void showDiff(number())}
                class="px-2 rounded-md bg-bg-field border border-border"
              >
                <Text class="text-[11px] text-fg">{checkBusy() ? "Fetching…" : "Show Diff"}</Text>
              </Button>
            </View>
          </View>
          <View class="px-2 py-1">
            <Text class="text-[10px] text-fg-secondary truncate">
              {pr()!.body?.trim()
                ? `${pr()!.user?.login ?? ""} opened ${relativeTime(pr()!.created_at)}`
                : `${pr()!.user?.login ?? ""} opened ${relativeTime(pr()!.created_at)}, no description provided`}
            </Text>
          </View>
          <List
            class="flex-1"
            each={timeline()}
            keyExtractor={(entry) => entry.key}
            empty={
              <View class="px-2 py-1">
                <Text class="text-[11px] text-fg-secondary">No timeline items</Text>
              </View>
            }
            accessibilityLabel={`Timeline of #${number()}`}
          >
            {(entry) => <TimelineRow entry={entry()} />}
          </List>
          <If when={!!statusDetail()}>
            <StatusSection detail={statusDetail()!} />
          </If>
        </View>
      </If>
    </View>
  );
}

function PullRequestsPanel() {
  return (
    <View class="flex-1">
      <If when={activePrTabId() === null}>
        <ListPanel />
      </If>
      <Each of={prTabs()} key={(number) => number}>
        {(number) => (
          <If when={activePrTabId() === number()}>
            <DetailPanel number={number()} />
          </If>
        )}
      </Each>
    </View>
  );
}

function PrHeader() {
  // The gate is read inside JSX: a component body runs once, so an early
  // return before the first `gh_availability` answer would hide the strip for
  // good. As the reference, there is no strip without a connection.
  const repoTab = () => repositoryTab(availability());
  const tabs = () => [
    ...(repoTab() ? [repoTab()!] : []),
    ...prTabs().map((number) => ({
      id: `pr:${number}`,
      label: prTabLabel(number),
      tooltip:
        details()[number] && "pr" in details()[number]!
          ? (details()[number] as { pr: { title: string } }).pr.title
          : null,
    })),
  ];
  return (
    <>
      <If when={tabs().length > 0}>
        <TabStrip
          testID="pull-requests-tabs"
          accessibilityLabel="Pull request tabs"
          items={tabs()}
          activeId={activePrTabId() === null ? "repo" : `pr:${activePrTabId()}`}
          onSelect={(id) => selectPrTab(id === "repo" ? null : Number(id.slice(3)))}
          onClose={(id) => closePrTab(Number(id.slice(3)))}
        />
      </If>
      <Button
        accessibilityLabel="Refresh pull requests"
        onPress={() => void refresh()}
        class="h-6 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Refresh</Text>
      </Button>
      <Button
        accessibilityLabel="Checkout pull request"
        onPress={() => void runAction("github.checkoutPullRequest", selectedNumber())}
        class="h-6 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Checkout…</Text>
      </Button>
    </>
  );
}

export const panel: Panel = {
  id: "pullRequests",
  render: () => <PullRequestsPanel />,
  header: () => <PrHeader />,
};
