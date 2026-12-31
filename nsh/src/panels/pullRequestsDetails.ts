/**
 * The pure rules of the Pull Requests window's `#N` detail tab, ported from the
 * reference's `details/` and `timeline/` models (`src/features/github`).
 *
 * The reference reads its details, mergeability, reviewers and timeline through
 * one GraphQL document; this wire has no `gh_pr_details` command, so the panel
 * reaches the same GitHub REST endpoints through `gh_api` (the issues panel's
 * own route) and the rules here shape that data into the reference's sections.
 */

/** The `GET repos/{owner}/{name}/pulls/{n}` answer, the fields the view draws. */
export type RestPullRequest = {
  number: number;
  title: string;
  state: "open" | "closed";
  merged: boolean;
  draft: boolean;
  user: { login: string } | null;
  body: string | null;
  html_url: string;
  created_at: string;
  head: { ref: string; sha: string; label: string };
  base: { ref: string; sha: string };
  mergeable: boolean | null;
  mergeable_state: string;
  requested_reviewers: Array<{ login: string } | null>;
  comments: number;
  commits: number;
  additions: number;
  deletions: number;
};

/** The `GET .../pulls/{n}/reviews` answer entry, the fields the timeline draws. */
export type RestReview = {
  id: number;
  user: { login: string } | null;
  state: "APPROVED" | "CHANGES_REQUESTED" | "PENDING" | "DISMISSED" | "COMMENTED";
  body: string | null;
  submitted_at: string | null;
  html_url: string;
};

/** One comment of the timeline, an issue comment or a review comment's body. */
export type TimelineComment = {
  id: number;
  login: string | null;
  body: string | null;
  createdAt: string;
  /** A review this comment belongs to, with its state wording; null for a plain issue comment. */
  reviewState: RestReview["state"] | null;
};

/** The timeline entry kinds the panel draws, after the reference's `TimelineEntry`. */
export type TimelineEntry =
  | { kind: "comment"; key: string; comment: TimelineComment }
  | { kind: "commits"; key: string; count: number; author: string | null; date: string | null }
  | { kind: "merged"; key: string; author: string | null; date: string | null }
  | { kind: "closed"; key: string; author: string | null; date: string | null }
  | { kind: "opened"; key: string; author: string | null; date: string | null }
  | { kind: "review"; key: string; review: RestReview };

/** The request state of the detail's header, the reference's `ReviewRequestState`. */
export type ReviewRequestState = "OPENED" | "CLOSED" | "MERGED" | "DRAFT";

/** `reviewRequestState` (`details/model.ts:41`): a draft is DRAFT whatever its state. */
export function reviewRequestState(pr: Pick<RestPullRequest, "state" | "merged" | "draft">): ReviewRequestState {
  if (pr.draft) return "DRAFT";
  if (pr.merged) return "MERGED";
  if (pr.state === "closed") return "CLOSED";
  return "OPENED";
}

/** `reviewStatus` (`timeline/model.ts:291`): the footer a review's body carries. */
export function reviewStatus(state: RestReview["state"]): { text: string; tone: "success" | "danger" | "muted" } {
  switch (state) {
    case "APPROVED":
      return { text: "approved the changes", tone: "success" };
    case "CHANGES_REQUESTED":
      return { text: "requested changes", tone: "danger" };
    case "PENDING":
      return { text: "started a review", tone: "muted" };
    default:
      return { text: "reviewed the changes", tone: "muted" };
  }
}

/**
 * `ciSummary` (`details/model.ts:196`) over the PR's own check runs: the
 * reference's three states, from `statuses` GitHub reports per head sha.
 */
export function ciSummary(jobs: ReadonlyArray<{ status: string; success: boolean | null }>): {
  text: string;
  tone: "success" | "danger" | "muted";
} | null {
  if (!jobs.length) return null;
  const failed = jobs.some((j) => j.success === false);
  const pending = jobs.some((j) => j.success === null);
  if (!failed && !pending) return { text: "All required checks have passed", tone: "success" };
  if (pending && failed) return { text: "Checks in progress, and some already failed…", tone: "danger" };
  if (pending) return { text: "Checks in progress…", tone: "muted" };
  return { text: "Checks failed", tone: "danger" };
}

/**
 * `reviewerStatusText` (`details/model.ts:225`): the status line a reviewer's
 * row carries. The REST data has no `GHPRReviewerState`, so the three states
 * the panel can answer are mapped: an approval, a changes-requested review, or
 * a plain request.
 */
export function reviewerStatusText(
  state: "APPROVED" | "CHANGES_REQUESTED" | "PENDING" | "REQUESTED",
  name: string,
): string {
  switch (state) {
    case "APPROVED":
      return `${name} approved review`;
    case "CHANGES_REQUESTED":
      return `${name} is waiting for updates`;
    case "PENDING":
      return `${name} left comments`;
    case "REQUESTED":
      return `Waiting for review from ${name}`;
  }
}

/**
 * The reviewer rows the status section draws, one per requested reviewer with
 * the review they left, as `reviewersStates` builds them: a reviewer both
 * requested and reviewed keeps the review's state; a review without a request
 * is a row too (`COMMITTED` there becomes `PENDING` here, a comment-only review).
 */
export function reviewerRows(
  requested: ReadonlyArray<{ login: string; state?: "REQUESTED" } | null>,
  reviews: readonly RestReview[],
): Array<{ login: string; state: "APPROVED" | "CHANGES_REQUESTED" | "PENDING" | "REQUESTED" }> {
  const byLogin = new Map<string, "APPROVED" | "CHANGES_REQUESTED" | "PENDING" | "REQUESTED">(
    requested
      .filter((r): r is { login: string; state?: "REQUESTED" } => !!r)
      .map((r) => [r.login, r.state ?? "REQUESTED"] as const),
  );
  for (const review of reviews) {
    const login = review.user?.login;
    if (!login || review.state === "DISMISSED") continue;
    byLogin.set(login, review.state === "COMMENTED" ? "PENDING" : review.state);
  }
  return [...byLogin.entries()].map(([login, state]) => ({ login, state }));
}

/**
 * The timeline entries, ordered oldest first as the reference's `mergeTimeline`
 * keeps the raw order: the PR's own open/merge/close events, then one comment
 * entry per issue comment and one review entry per review, by their times.
 * Review comments themselves are comments GitHub lists with the issue's.
 */
export function timelineEntries(
  pr: RestPullRequest,
  comments: readonly TimelineComment[],
  reviews: readonly RestReview[],
): TimelineEntry[] {
  const entries: Array<TimelineEntry & { at: string }> = [
    {
      kind: "opened",
      key: "opened",
      author: pr.user?.login ?? null,
      date: pr.created_at,
      at: pr.created_at,
    },
    ...(pr.merged
      ? [
          {
            kind: "merged" as const,
            key: "merged",
            author: pr.user?.login ?? null,
            date: null as string | null,
            at: pr.created_at,
          },
        ]
      : []),
    ...(pr.state === "closed" && !pr.merged
      ? [
          {
            kind: "closed" as const,
            key: "closed",
            author: pr.user?.login ?? null,
            date: null as string | null,
            at: pr.created_at,
          },
        ]
      : []),
    ...comments.map((comment) => ({
      kind: "comment" as const,
      key: `comment:${comment.id}`,
      comment,
      at: comment.createdAt,
    })),
    ...reviews
      .filter((review) => review.submitted_at)
      .map((review) => ({
        kind: "review" as const,
        key: `review:${review.id}`,
        review,
        at: review.submitted_at!,
      })),
  ];
  entries.sort((a, b) => a.at.localeCompare(b.at));
  return entries.map(({ at: _at, ...entry }) => entry);
}

/** The `#N` tab's own label, as the reference's header tab for a PR reads it. */
export function prTabLabel(number: number): string {
  return `#${number}`;
}

/** The timeline tab's title, the reference's `{title} #N` (`timelineInput.ts:40`). */
export function timelineTitle(title: string, number: number): string {
  return `${title} #${number}`;
}
