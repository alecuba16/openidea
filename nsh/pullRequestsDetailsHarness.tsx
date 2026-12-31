/**
 * Test-only entry for `src/panels/pullRequestsDetails.test.tsx`: the Pull
 * Requests panel's `#N` detail tab against a scripted backend over a fake
 * WebSocket, the githubIssues harness's shape. `gh_pr_list` answers one open
 * pull request, and `gh_api` answers the four REST endpoints the detail tab
 * reads (the pull request, its reviews, its issue comments and its head's
 * combined status), keyed by the endpoint string in the invoke frame. Show
 * Diff's `gh_pr_prepare_diff` answers the merge base, the head and two changed
 * files, so the Compare tab opens from the same fetch the reference's review
 * diff stands on.
 */
import { mount, signal, Text, View } from "nsh";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { connect } from "./src/platform/ipc";
import { projectRoot } from "./src/panels/projectRoot";
import { panel as pullRequests } from "./src/panels/pullRequests";
import { panel as compare } from "./src/panels/compare";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const restPull = {
  number: 1,
  title: "Fix the widget",
  state: "open",
  draft: false,
  merged: false,
  created_at: "2026-12-01T10:00:00Z",
  closed_at: null,
  user: { login: "ada" },
  body: "It broke, now it does not",
  html_url: "https://github.com/me/app/pull/1",
  head: { ref: "fix-widget", sha: "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef", label: "me:fix-widget" },
  base: { ref: "main", sha: "cafebabecafebabecafebabecafebabecafebabe" },
  mergeable: true,
  mergeable_state: "clean",
  requested_reviewers: [{ login: "bob" }],
  comments: 1,
  commits: 2,
  additions: 10,
  deletions: 2,
};

const answers: Record<string, unknown> = {
  gh_availability: {
    kind: "ready",
    repo: { owner: "me", name: "app" },
    login: "me",
  },
  vcs_log: [],
  gh_pr_list: [
    {
      number: 1,
      title: "Fix the widget",
      author: "ada",
      state: "open",
      isDraft: false,
      headRef: "fix-widget",
      baseRef: "main",
      createdAt: "2026-12-01T10:00:00Z",
      updatedAt: "2026-12-02T10:00:00Z",
      labels: [],
      reviewDecision: "REVIEW_REQUIRED",
      url: "https://github.com/me/app/pull/1",
      additions: 10,
      deletions: 2,
    },
  ],
};

/** The REST endpoints the detail tab reads, keyed by their path. */
const rest: Record<string, unknown> = {
  "repos/me/app/pulls/1": restPull,
  "repos/me/app/pulls/1/reviews": [
    { id: 11, user: { login: "bob" }, state: "APPROVED", body: null, submitted_at: "2026-12-02T09:00:00Z" },
    {
      id: 12,
      user: { login: "eve" },
      state: "CHANGES_REQUESTED",
      body: "Please add a test",
      submitted_at: "2026-12-02T09:30:00Z",
    },
  ],
  "repos/me/app/issues/1/comments": [
    { id: 21, user: { login: "eve" }, body: "First line\nSecond line", created_at: "2026-12-02T09:10:00Z" },
  ],
  "repos/me/app/commits/deadbeefdeadbeefdeadbeefdeadbeefdeadbeef/status": {
    statuses: [
      { state: "success", status: "build" },
      { state: "pending", status: "e2e" },
    ],
  },
};

const socket = {
  onopen: null as ((event: unknown) => void) | null,
  onmessage: null as ((event: { data: string }) => void) | null,
  onerror: null,
  onclose: null,
  send(raw: string) {
    const frame = JSON.parse(raw) as Frame;
    if (frame.type === "hello") {
      socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
      return;
    }
    if (frame.type !== "invoke" || !frame.cmd) return;
    sent.update((all) => [...all, `${frame.cmd} ${JSON.stringify(frame.args?.request ?? {})}`]);
    let data: unknown = answers[frame.cmd] ?? null;
    if (frame.cmd === "gh_api") {
      const endpoint = String((frame.args?.request as { endpoint?: string } | undefined)?.endpoint ?? "");
      data = JSON.stringify(rest[endpoint] ?? null);
    }
    if (frame.cmd === "gh_pr_prepare_diff") {
      data = {
        base: "cafebabecafebabecafebabecafebabecafebabe",
        head: "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef",
        files: [
          { path: "src/lib.rs", kind: "modified", oldPath: null },
          { path: "src/added.rs", kind: "added", oldPath: null },
        ],
        root: "/work/repo",
      };
    }
    queueMicrotask(() => {
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok: data !== undefined,
          data: data ?? null,
          error:
            data === undefined ? { kind: "unavailable", message: `no scripted answer for ${frame.cmd}` } : undefined,
        }),
      });
    });
  },
  close() {},
};

const globals = globalThis as unknown as { WebSocket: unknown };
function FakeSocket() {
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}
globals.WebSocket = FakeSocket;
void connect("main");

projectRoot.set("/work/repo");

/** The frames the app sent, drawn as text rows the test reads back. */
const sent = signal<readonly string[]>([]);

function Harness() {
  return (
    <View class="flex-1 bg-background">
      {pullRequests.render()}
      {compare.render()}
      {compare.header?.()}
      <NotificationStack />
      <ContextMenuHost />
      <Text testID="pull-requests-harness-ready">ready</Text>
      <Each of={sent()} key={(row: string) => row}>
        {(row: () => string) => <Text>{row()}</Text>}
      </Each>
    </View>
  );
}

mount(Harness);
