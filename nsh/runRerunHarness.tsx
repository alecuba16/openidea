/**
 * Test-only entry for `src/panels/runRerun.test.tsx`: the Run panel's Rerun
 * against a scripted `openidea-server` over a fake WebSocket (the gradle
 * harness's shape). One configuration is scripted, `run_start` answers a fresh
 * session id per call (the run ids the test reads), and every write wire is
 * echoed as `cmd <name> <json>` rows, so the driven test reads the run_start
 * and run_stop frames back: the reference's rerun stops the live session
 * first and repeats its launch (`rerunSession`, store.ts:2488-2491): the
 * repeat goes through the same stop-then-start its `startRun` runs for a
 * live configuration, one `run_stop` before the second `run_start`.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import { startSelected } from "./src/panels/run";
import "./src/panels";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const rows = signal<readonly string[]>([]);

/** The next session id `run_start` answers, so each run adopts its own. */
let nextRun = 1;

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
    const args = frame.args ?? {};
    rows.update((all) => [...all, `cmd ${frame.cmd} ${JSON.stringify(args)}`]);
    const reply = (data: unknown) =>
      socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
    if (frame.cmd === "run_configs")
      return reply([{ id: "cargo:run", name: "cargo run probe", kind: "cargo", command: "cargo", args: ["run"] }]);
    if (frame.cmd === "run_start") {
      const id = nextRun++;
      const channel = (args.onOutput as { $channel?: number } | undefined)?.$channel;
      socket.onmessage?.({
        data: JSON.stringify({ type: "channel", id: channel, data: { kind: "stdout", text: "hello\n" } }),
      });
      socket.onmessage?.({ data: JSON.stringify({ type: "channelEnd", id: channel }) });
      return reply({ id, configId: "cargo:run", name: "cargo run probe", pid: 1, running: true, pty: false });
    }
    if (frame.cmd === "run_stop") return reply(null);
    return reply(null);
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

active.update((a) => ({ ...a, bottom: "run" }));
shown.update((s) => ({ ...s, bottom: true }));

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => (
          <Text testID={`sent-${row().split(" ")[1]}-${row().split(" ")[3] ?? ""}`}>{row()}</Text>
        )}
      </Each>
      {/* The window's toolbar lives on a session (the reference's empty state
          shows only the hints), so the first run needs its own way in. */}
      <Button accessibilityLabel="Start first run" onPress={() => void startSelected()}>
        <Text>Start first run</Text>
      </Button>
      <Text testID="run-rerun-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
