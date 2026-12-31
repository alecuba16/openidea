/**
 * Test-only entry for `src/panels/githubIssues.test.tsx`: the GitHub Issues
 * panel's search history against a scripted backend over a fake WebSocket,
 * the clone harness's shape. `open()` runs a bundle of its own, so the panel
 * must be mounted from inside this entry; only this panel mounts, as the
 * workspace dialog's harness mounts only the dialog, so no other panel's
 * boot commands are in play. The two storage keys are seeded through
 * `open()`'s `storage` option, so the restore reads what a desktop install
 * left there. Commands without a scripted answer get an error.
 *
 * The wire the applied search reaches is not echoed: recording every boot
 * command in one tick overruns the engine's JS budget, so the tests read the
 * panel's own empty view instead, and the endpoint itself stays untested.
 */
import { mount, Text, View } from "nsh";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { connect } from "./src/platform/ipc";
import { projectRoot } from "./src/panels/projectRoot";
import { panel as githubIssues } from "./src/panels/githubIssues";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const answers: Record<string, { data?: unknown; error?: { kind: string; message: string } }> = {
  gh_availability: {
    data: { kind: "ready", repo: { nameWithOwner: "me/app", url: "https://github.com/me/app" }, login: "me" },
  },
  gh_api: { data: JSON.stringify({ items: [] }) },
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
    const answer = answers[frame.cmd];
    queueMicrotask(() => {
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok: !answer?.error,
          data: answer?.data ?? null,
          error: answer?.error ?? { kind: "unavailable", message: `no scripted answer for ${frame.cmd}` },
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

function Harness() {
  return (
    <View class="flex-1 bg-background">
      {githubIssues.render()}
      <NotificationStack />
      <ContextMenuHost />
      <Text testID="issues-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
