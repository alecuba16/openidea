/**
 * Test-only entry for `src/panels/debugWatches.test.tsx`: the Debug panel's
 * Watches pane against a scripted backend over a fake WebSocket (the
 * breakpoints harness's shape). One paused session is driven through the
 * backend's own `stopped` event, so the threads and frames arrive the way
 * the panel reads them on a real run, and `debug_evaluate_in` answers from a
 * table the buttons below set. No editor: the pane's own field and rows are
 * what the test drives.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, sizes, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

active.update((a) => ({ ...a, bottom: "debug" }));
shown.update((s) => ({ ...s, bottom: true }));
// The watch rows need room the default 280px bottom dock cannot give its
// flex children, so this harness opens the dock as the user drags it tall.
sizes.update((s) => ({ ...s, bottom: 520 }));

/** The Evaluate answer a press of the buttons below arms: a value or an error. */
const evaluateAnswer = signal<{ value: string; error: string | null } | null>(null);
/** The expressions the app evaluated, drawn as text rows the test reads back. */
const rows = signal<{ id: number; text: string }[]>([]);
function recordEval(args: Record<string, unknown> | undefined) {
  const id = rows().length;
  rows.set([...rows(), { id, text: `eval ${JSON.stringify(args ?? {})}` }]);
}

const answers: Record<string, unknown> = {
  // One live session, as `debug_sessions` reports it, so the panel adopts it
  // and the events below find it known.
  debug_sessions: [{ id: 1, name: "fixture", adapter: "cppdbg", parent: null }],
  run_configs: [],
  lsp_servers: { data: [] },
  fs_read_dir: { data: [] },
  debug_threads: [{ id: 7, name: "main" }],
  debug_stack_trace: [{ id: 1, name: "main", path: "/p/main.rs", line: 3 }],
  debug_scopes: [],
  debug_variables: [],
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
    queueMicrotask(() => {
      if (frame.cmd === "debug_evaluate" || frame.cmd === "debug_evaluate_in") {
        recordEval(frame.args);
        const answer = evaluateAnswer();
        if (!answer) {
          socket.onmessage?.({
            data: JSON.stringify({
              type: "response",
              id: frame.id,
              ok: false,
              error: { kind: "unavailable", message: "no scripted answer" },
            }),
          });
          return;
        }
        if (answer.error) {
          socket.onmessage?.({
            data: JSON.stringify({
              type: "response",
              id: frame.id,
              ok: false,
              error: { kind: "internal", message: answer.error },
            }),
          });
          return;
        }
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id: frame.id,
            ok: true,
            data: { name: null, value: answer.value, variablesReference: 0, type: null },
          }),
        });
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

/** Pushes one of the backend's own events, as a real adapter would. */
function emit(event: { type: string; session: number; event: Record<string, unknown> }) {
  socket.onmessage?.({ data: JSON.stringify({ type: "event", event }) });
}

const globals = globalThis as unknown as { WebSocket: unknown };
function FakeSocket() {
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}
globals.WebSocket = FakeSocket;
void connect("main");

// The session arrives as the backend reports it: adopted from `debug_sessions`
// on mount, then stopped, which the panel answers by reading threads and
// frames, as it does on a real run.
setTimeout(() => {
  emit({
    type: "debug",
    session: 1,
    event: { kind: "stopped", threadId: 7, reason: "breakpoint", description: null, allThreadsStopped: false },
  });
}, 0);

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Button
        accessibilityLabel="Answer value"
        onPress={() => evaluateAnswer.set({ value: "42", error: null })}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">answer 42</Text>
      </Button>
      <Button
        accessibilityLabel="Answer error"
        onPress={() => evaluateAnswer.set({ value: "", error: "cannot evaluate" })}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">answer error</Text>
      </Button>
      <Each of={rows()} key={(row: { id: number; text: string }) => String(row.id)}>
        {(row: () => { id: number; text: string }) => <Text testID={`eval-sent-${row().id}`}>{row().text}</Text>}
      </Each>
      <Text testID="debug-watches-ready">ready</Text>
    </View>
  );
}

mount(Harness);
