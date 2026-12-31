/**
 * Test-only entry for `src/panels/debugRerun.test.tsx`: the Debug panel's
 * Rerun against a scripted backend over a fake WebSocket (the watches
 * harness's shape). One launch is scripted so `debug_start` answers a session
 * id and the panel adopts it, then the test presses Rerun and reads the
 * `debug_start` and `debug_stop` frames back: the reference's rerun stops the
 * live root first and repeats its launch (state.ts:1343 `rerunSession`).
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, sizes, Workbench } from "./src/workbench/Workbench";
import { startConfigDebug, type RunConfig } from "./src/panels/debug";
import "./src/panels";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

active.update((a) => ({ ...a, bottom: "debug" }));
shown.update((s) => ({ ...s, bottom: true }));
sizes.update((s) => ({ ...s, bottom: 520 }));

/** The `debug_start` frames the app sent, drawn as text rows the test reads. */
const rows = signal<{ id: number; text: string }[]>([]);
/** The `debug_stop` frames, drawn the same way. */
const stops = signal<{ id: number; text: string }[]>([]);
function record(cmd: string | undefined, args: Record<string, unknown> | undefined) {
  if (cmd === "debug_start")
    rows.set([...rows(), { id: rows().length, text: `start ${JSON.stringify(args?.config ?? {})}` }]);
  if (cmd === "debug_stop") stops.set([...stops(), { id: stops().length, text: `stop ${JSON.stringify(args ?? {})}` }]);
}

/** The session id the next `debug_start` answers, so each rerun adopts a new one. */
let nextSession = 1;

const answers: Record<string, unknown> = {
  debug_sessions: [],
  run_configs: [],
  lsp_servers: { data: [] },
  fs_read_dir: { data: [] },
  debug_attachable_processes: [],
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
    record(frame.cmd, frame.args);
    queueMicrotask(() => {
      if (frame.cmd === "debug_start") {
        socket.onmessage?.({
          data: JSON.stringify({ type: "response", id: frame.id, ok: true, data: nextSession++ }),
        });
        return;
      }
      if (frame.cmd === "debug_stop") {
        socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data: null }) });
        return;
      }
      const answer = answers[frame.cmd ?? ""];
      if (answer === undefined) {
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id: frame.id,
            ok: false,
            error: { kind: "unavailable", message: `no scripted answer for ${frame.cmd}` },
          }),
        });
        return;
      }
      socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data: answer }) });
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

/** The launch the Start button below asks for, as a detected js-debug one is. */
const config: RunConfig = {
  id: "npm start",
  name: "start",
  kind: "npm",
  cwd: "",
  command: "node",
  args: ["src/index.ts"],
  env: {},
  detected: true,
  isTest: false,
  debugAdapter: "js-debug",
};

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Button
        accessibilityLabel="Launch"
        onPress={() => void startConfigDebug(config)}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">launch</Text>
      </Button>
      <Each of={rows()} key={(row: { id: number; text: string }) => String(row.id)}>
        {(row: () => { id: number; text: string }) => <Text testID={`start-sent-${row().id}`}>{row().text}</Text>}
      </Each>
      <Each of={stops()} key={(row: { id: number; text: string }) => String(row.id)}>
        {(row: () => { id: number; text: string }) => <Text testID={`stop-sent-${row().id}`}>{row().text}</Text>}
      </Each>
      <Text testID="debug-rerun-ready">ready</Text>
    </View>
  );
}

mount(Harness);
