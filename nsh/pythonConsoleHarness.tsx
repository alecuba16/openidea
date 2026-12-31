/**
 * Test-only entry for `src/panels/pythonConsole.test.tsx`: the Python Console
 * panel against a scripted backend over a fake WebSocket, the databaseOutput
 * harness's shape. `project_current` answers one root, `sdk_python_effective`
 * one interpreter and `run_start` a run id, so the panel starts its driver the
 * way it does against a real server; `run_stop` is recorded, which is what the
 * Stop button sends and what a restart would send again.
 */
import { mount, signal, Text, View } from "nsh";
import { connect } from "./src/platform/ipc";
import { NotificationStack } from "./src/platform/notifications";
import { panel as pythonConsole } from "./src/panels/pythonConsole";
import "./src/panels";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };
/** The counts live on `globalThis` so a module re-run cannot lose them; `tick` makes them reactive. */
const totals = globalThis as unknown as { __pyConsoleProbe?: { starts: number; stops: number } };
totals.__pyConsoleProbe = { starts: 0, stops: 0 };
const seen = totals.__pyConsoleProbe;
const tick = signal(0);

/** How many times the panel asked to start a driver. */
export const starts = () => seen.starts;

/** How many times it asked to stop one. */
export const stops = () => seen.stops;

const answers: Record<string, { data?: unknown; error?: { kind: string; message: string } }> = {
  project_current: { data: { root: "/proj" } },
  sdk_python_effective: { data: "/proj/.venv/bin/python" },
  run_start: { data: { id: 7 } },
  run_stop: { data: null },
  run_stdin: { data: null },
  run_list: { data: [] },
};

const socket = {
  onopen: null as ((event: unknown) => void) | null,
  onmessage: null as ((event: { data: string }) => void) | null,
  onclose: null as ((event: unknown) => void) | null,
  onerror: null as ((event: unknown) => void) | null,
  readyState: 1,
  send(raw: string) {
    const frame = JSON.parse(raw) as Frame;
    if (frame.type === "hello") {
      socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
      return;
    }
    if (frame.type !== "invoke" || !frame.cmd) return;
    if (frame.cmd === "run_start") seen.starts += 1;
    if (frame.cmd === "run_stop") seen.stops += 1;
    tick.set(tick() + 1);
    const answer = answers[frame.cmd];
    const id = frame.id;
    queueMicrotask(() => {
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id,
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

function Probe() {
  const readout = () => {
    void tick();
    return `S${String(starts())}T${String(stops())}`;
  };
  return (
    <View class="flex-1" style={{ width: 900, height: 600 }}>
      <View style={{ height: 24 }}>
        <Text testID="probe-counters">{readout()}</Text>
      </View>
      <View class="flex-1">{pythonConsole.render()}</View>
      <NotificationStack />
    </View>
  );
}

mount(Probe);
