/**
 * Test-only entry for `src/panels/stackTrace.test.tsx`: the Run panel with the
 * Analyze Stack Trace dialog, over a scripted `openidea-server` that answers
 * `run_configs` with nothing (no session runs; the trace is the tab the test
 * drives). Every command is echoed on screen as `cmd <name> <json>`, the
 * pythonPackages harness's shape.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import { openStackTraceDialog } from "./src/panels/stackTrace";
import { registerTaskActions } from "./src/actions/tasks";
import "./src/panels";

const rows = signal<readonly string[]>([]);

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
    rows.update((all) => [...all, `cmd ${frame.cmd} ${JSON.stringify(frame.args ?? {})}`]);
    // `run_configs` answers empty: no configuration, so the toolbar draws its
    // refusal and the trace tab is the only one to show.
    const data = frame.cmd === "run_configs" ? [] : null;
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

active.update((a) => ({ ...a, right: "run" }));
shown.update((s) => ({ ...s, right: true }));

// The action the menu's Analyze entry runs, registered as the app registers it.
registerTaskActions();

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Button
        accessibilityLabel="Open Analyze Stack Trace"
        onPress={() => void openStackTraceDialog()}
        class="h-6 rounded-md bg-bg-control px-2"
      >
        <Text class="text-[11px] text-fg">Open Analyze Stack Trace</Text>
      </Button>
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => <Text testID={`sent-${row().split(" ")[1]}`}>{row()}</Text>}
      </Each>
      <Text testID="stack-trace-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
