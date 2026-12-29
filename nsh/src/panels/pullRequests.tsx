/**
 * The Pull Requests tool window: the repository's GitHub pull requests.
 *
 * `gh_availability` comes first, because it is the honest answer to "why is this
 * empty": no `gh` on the machine, no `gh auth login`, or a project with no
 * GitHub remote are three different states and the reference distinguishes them
 * too. Only a `ready` answer is followed by `gh_pr_list`.
 *
 * Ported: the list with state, draft flag, author, review decision, branch pair
 * and diff size, filtered by state and by "mine", and checking a PR out through
 * the `github.checkoutPullRequest` action's `gh_pr_checkout`. Not ported yet:
 * the PR's own diff view, which needs `gh_pr_prepare_diff` and a two-revision
 * surface; the Compare window's diff works on the working copy, not on a PR.
 * The header's repository tab is `pullRequestsTabs.ts`, which also lists the
 * per-PR tabs this wire cannot fill.
 */
import { computed, effect, openUrl, signal, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { runAction } from "../platform/actions";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";
import { repositoryTab, type GhAvailability } from "./pullRequestsTabs";
import { TabStrip } from "./panelTabs";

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

function RowView(props: { pr: PullRequestSummary }) {
  const selected = () => selectedNumber() === props.pr.number;
  return (
    <View
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row }}
      accessibilityState={{ selected: selected() }}
      onPress={() => {
        // The browser is the one action that needs no extra state; checkout is
        // the documented gap. `openUrl` is nsh's own, checked against
        // `capabilities.openUrl` in nsh.json.
        selectedNumber.set(props.pr.number);
        void openUrl(props.pr.url).catch(() => {});
      }}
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

function PullRequestsPanel() {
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

function PrHeader() {
  // The gate is read inside JSX: a component body runs once, so an early
  // return before the first `gh_availability` answer would hide the strip for
  // good. As the reference, there is no strip without a connection.
  const tab = () => repositoryTab(availability());
  return (
    <>
      <If when={!!tab()} else={null}>
        <TabStrip
          testID="pull-requests-tabs"
          accessibilityLabel="Pull request tabs"
          items={[tab()!]}
          activeId="repo"
          onSelect={() => {}}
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
