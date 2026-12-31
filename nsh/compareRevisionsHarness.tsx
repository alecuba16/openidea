/**
 * Test-only entry for `src/panels/compareRevisions.test.tsx`: the Compare panel
 * against a scripted backend over a fake WebSocket, so a two-revision
 * comparison loads from the `vcs_diff_revisions` answer the server echoes. The
 * recent-commits buttons offer the scripted `vcs_log` rows, and the panel is
 * already open in the left strip, as the Compare window stands on a real run.
 */
import { mount, signal, Text, View } from "nsh";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

/** The frames the app sent, drawn as text rows the test reads back. */
const rows = signal<readonly string[]>([]);

const commits = [
  {
    id: "4d5e6f7890123456789012345678901234567890",
    shortId: "4d5e6f7",
    parents: ["1a2b3c4567890123456789012345678901234567"],
    author: "Ada",
    summary: "second",
  },
  { id: "1a2b3c4567890123456789012345678901234567", shortId: "1a2b3c4", parents: [], author: "Ada", summary: "first" },
];

const socket = {
  onopen: null as ((event: unknown) => void) | null,
  onmessage: null as ((event: { data: string }) => void) | null,
  onerror: null,
  onclose: null,
  send(raw: string) {
    const frame = JSON.parse(raw) as { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };
    if (frame.type === "hello") {
      socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
      return;
    }
    if (frame.type !== "invoke" || !frame.cmd) return;
    rows.update((all) => [...all, `${frame.cmd} ${JSON.stringify(frame.args ?? {})}`]);
    const data =
      frame.cmd === "vcs_log"
        ? commits
        : frame.cmd === "vcs_diff_revisions"
          ? [
              { path: "src/lib.rs", kind: "modified", oldPath: null },
              { path: "src/added.rs", kind: "added", oldPath: null },
            ]
          : null;
    socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
  },
  close() {},
};

const globals = globalThis as unknown as { WebSocket: unknown };
// `connect` constructs the socket, so the fake stands in as the constructor.
function FakeSocket() {
  // The shell wires its handlers after the constructor returns.
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}
globals.WebSocket = FakeSocket;
void connect("main");

active.update((a) => ({ ...a, left: "compare" }));
shown.update((s) => ({ ...s, left: true }));

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => <Text testID={`sent-${row().split(" ")[0]}`}>{row()}</Text>}
      </Each>
      <Text testID="compare-revisions-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
