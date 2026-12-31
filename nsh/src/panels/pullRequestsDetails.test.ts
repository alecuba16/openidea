/**
 * The `#N` detail tab's pure rules (`pullRequestsDetails.ts`): the review
 * request state, the review status wording, the CI summary, the reviewer rows
 * and the timeline's order, each against the reference's own wording
 * (`src/features/github/details/model.ts`, `timeline/model.ts`).
 */
import { expect, test } from "nsh/test";
import {
  ciSummary,
  reviewerRows,
  reviewerStatusText,
  reviewRequestState,
  reviewStatus,
  timelineEntries,
  type RestPullRequest,
  type RestReview,
} from "./pullRequestsDetails";

const pr = (over: Partial<RestPullRequest> = {}): RestPullRequest => ({
  number: 4,
  title: "port the workbench",
  state: "open",
  merged: false,
  draft: false,
  user: { login: "ada" },
  body: null,
  html_url: "https://github.com/me/app/pull/4",
  created_at: "2026-12-20T17:02:20Z",
  head: { ref: "feat/nsh", sha: "aaa", label: "me:feat/nsh" },
  base: { ref: "main", sha: "bbb" },
  mergeable: true,
  mergeable_state: "clean",
  requested_reviewers: [{ login: "bob" }],
  comments: 1,
  commits: 2,
  additions: 10,
  deletions: 4,
  ...over,
});

const review = (over: Partial<RestReview> = {}): RestReview => ({
  id: 9,
  user: { login: "bob" },
  state: "APPROVED",
  body: "lgtm",
  submitted_at: "2026-12-21T10:00:00Z",
  html_url: "https://github.com/me/app/pull/4#pullrequestreview-9",
  ...over,
});

test("a draft is DRAFT whatever its state, as reviewRequestState reads it", () => {
  expect(reviewRequestState(pr())).toBe("OPENED");
  expect(reviewRequestState(pr({ draft: true }))).toBe("DRAFT");
  expect(reviewRequestState(pr({ state: "closed" }))).toBe("CLOSED");
  expect(reviewRequestState(pr({ merged: true, state: "closed" }))).toBe("MERGED");
  expect(reviewRequestState(pr({ draft: true, merged: true, state: "closed" }))).toBe("DRAFT");
});

test("reviewStatus carries the reference's wording per state", () => {
  expect(reviewStatus("APPROVED").text).toBe("approved the changes");
  expect(reviewStatus("CHANGES_REQUESTED").text).toBe("requested changes");
  expect(reviewStatus("PENDING").text).toBe("started a review");
  expect(reviewStatus("COMMENTED").text).toBe("reviewed the changes");
  expect(reviewStatus("DISMISSED").text).toBe("reviewed the changes");
});

test("ciSummary keeps the reference's three states", () => {
  expect(ciSummary([])).toBe(null);
  expect(ciSummary([{ status: "done", success: true }])).toEqual({
    text: "All required checks have passed",
    tone: "success",
  });
  expect(ciSummary([{ status: "running", success: null }])).toEqual({ text: "Checks in progress…", tone: "muted" });
  expect(
    ciSummary([
      { status: "running", success: null },
      { status: "done", success: false },
    ]),
  ).toEqual({
    text: "Checks in progress, and some already failed…",
    tone: "danger",
  });
  expect(ciSummary([{ status: "done", success: false }])).toEqual({ text: "Checks failed", tone: "danger" });
});

test("reviewerStatusText carries the reference's sentences", () => {
  expect(reviewerStatusText("APPROVED", "bob")).toBe("bob approved review");
  expect(reviewerStatusText("CHANGES_REQUESTED", "bob")).toBe("bob is waiting for updates");
  expect(reviewerStatusText("REQUESTED", "bob")).toBe("Waiting for review from bob");
  expect(reviewerStatusText("PENDING", "bob")).toBe("bob left comments");
});

test("reviewerRows keeps a requested reviewer and adds the review they left", () => {
  expect(reviewerRows([{ login: "bob" }, { login: "cat" }], [review()])).toEqual([
    { login: "bob", state: "APPROVED" },
    { login: "cat", state: "REQUESTED" },
  ]);
  // A review without a request is a row too; a dismissed one is not.
  expect(reviewerRows([], [review({ state: "DISMISSED" })])).toEqual([]);
  expect(reviewerRows([], [review({ state: "CHANGES_REQUESTED" })])).toEqual([
    { login: "bob", state: "CHANGES_REQUESTED" },
  ]);
  expect(reviewerRows([], [review({ state: "COMMENTED" })])).toEqual([{ login: "bob", state: "PENDING" }]);
  // A requested reviewer with no login is dropped, not drawn as null.
  expect(reviewerRows([null], [])).toEqual([]);
});

test("timelineEntries orders the open event, comments and reviews by their time", () => {
  const entries = timelineEntries(
    pr(),
    [{ id: 1, login: "cat", body: "first", createdAt: "2026-12-20T18:00:00Z", reviewState: null }],
    [review(), review({ id: 10, body: "", submitted_at: "2026-12-22T10:00:00Z" })],
  );
  // A bodyless review stays, as the reference draws its status line alone.
  expect(entries.map((e) => e.key)).toEqual(["opened", "comment:1", "review:9", "review:10"]);
  const open = entries[0]!;
  expect(open.kind).toBe("opened");
  if (open.kind === "opened") {
    expect(open.author).toBe("ada");
    expect(open.date).toBe("2026-12-20T17:02:20Z");
  }
});

test("a merged pull request carries its merged event; a closed one its closed event", () => {
  const merged = timelineEntries(pr({ merged: true, state: "closed" }), [], []);
  expect(merged.map((e) => e.kind)).toEqual(["opened", "merged"]);
  const closed = timelineEntries(pr({ state: "closed" }), [], []);
  expect(closed.map((e) => e.kind)).toEqual(["opened", "closed"]);
});
