/**
 * Test-only entry for `src/panels/profilerFlame.test.tsx`: the Profiler panel
 * against a scripted `openidea-server` over a fake WebSocket, the remote host
 * harness's shape. The server answers one run configuration, a ready
 * `profiler_prepare` plan, `run_start` that answers one RunInfo, then emits
 * `runExited` so the panel collects the scripted cProfile profile, whose flame
 * graph view this harness exists for.
 */
import { mount, Text, View } from "nsh";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

const CONFIG = {
  id: "run:app",
  name: "app",
  kind: "binary",
  command: "python",
  args: ["app.py"],
  cwd: null,
  env: {},
  detected: true,
  isTest: false,
  debugAdapter: null,
};

const RUN = { id: 41, configId: "run:app", name: "app", pid: null, running: true, pty: false };

const PROFILE = {
  profiler: "cProfile",
  unit: "samples",
  mode: "cpu",
  total: 100,
  frames: [
    { name: "main", file: null, line: null, kind: "function" },
    { name: "work", file: "w.py", line: 3, kind: "function" },
    { name: "helper", file: "h.py", line: 7, kind: "function" },
    { name: "search_target", file: "s.py", line: 1, kind: "function" },
  ],
  nodes: [
    { frame: 0, total: 100, selfWeight: 10, children: [1, 2] },
    { frame: 1, total: 60, selfWeight: 20, children: [3] },
    { frame: 2, total: 40, selfWeight: 40, children: [] },
    { frame: 3, total: 25, selfWeight: 25, children: [] },
  ],
  methods: [
    { frame: 0, selfWeight: 10, total: 100, calls: 1, primitiveCalls: 1 },
    { frame: 1, selfWeight: 20, total: 60, calls: 1, primitiveCalls: 1 },
    { frame: 2, selfWeight: 40, total: 40, calls: 1, primitiveCalls: 1 },
    { frame: 3, selfWeight: 25, total: 25, calls: 2, primitiveCalls: 2 },
  ],
  calls: [],
};

const answers: Record<string, () => { data?: unknown }> = {
  run_configs: () => ({ data: [CONFIG] }),
  profiler_prepare: () => ({
    data: { status: "ready", profiler: "cProfile", launch: CONFIG, spec: { profiler: "cProfile", path: "/tmp/p" } },
  }),
  run_start: () => ({ data: RUN }),
  profiler_collect: () => ({ data: PROFILE }),
  settings_get: () => ({ data: {} }),
};

const socket = {
  onopen: null as ((event: unknown) => void) | null,
  onmessage: null as ((event: { data: string }) => void) | null,
  onerror: null,
  onclose: null,
  send(raw: string) {
    const frame = JSON.parse(raw) as { type: string; id?: number; cmd?: string };
    if (frame.type === "hello") {
      socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
      return;
    }
    if (frame.type !== "invoke" || !frame.cmd) return;
    // A real socket never answers inside `send`: the synchronous answer
    // re-enters awaiting effects within the same tick and the engine spins.
    queueMicrotask(() => {
      const answer = answers[frame.cmd ?? ""];
      if (!answer) {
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
      socket.onmessage?.({
        data: JSON.stringify({ type: "response", id: frame.id, ok: true, data: answer().data ?? null }),
      });
      // The scripted run finishes right after run_start answers: the panel
      // collects on the runExited event, as a real profiling run does.
      if (frame.cmd === "run_start") {
        queueMicrotask(() => {
          socket.onmessage?.({
            data: JSON.stringify({ type: "event", event: { type: "runExited", run: 41, code: 0 } }),
          });
        });
      }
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

active.update((a) => ({ ...a, right: "profiler" }));
shown.update((s) => ({ ...s, right: true }));

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Text testID="profiler-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
