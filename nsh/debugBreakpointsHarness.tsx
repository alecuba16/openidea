/**
 * Test-only entry for `src/panels/debugBreakpoints.test.tsx`: the Debug panel's
 * breakpoint rows against a scripted backend over a fake WebSocket (the clone
 * harness's shape), so `debug_set_breakpoints` answers verification states and
 * the sent frames can be read back. One document is seeded into the tab list,
 * as `openFile` fills it on a real run; no editor, so the caret-based toggles
 * stay out and the rows' own editing is what the test drives.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import { openDocuments, focusedIndex, type DocumentInfo } from "./src/editor/tabs";
import { breakpoints } from "./src/panels/breakpoints";
import { setAskBreakpointFieldForTests } from "./src/panels/debug";
import "./src/panels";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const doc = (id: number, path: string): DocumentInfo => ({
  id,
  path,
  text: `fn main() {\n    let count = 0;\n    let total = 0;\n}\n`,
  version: 1,
  language: "rust",
  dirty: false,
  readOnly: false,
});
openDocuments.set([doc(1, "/p/main.rs")]);
focusedIndex.set(0);
active.update((a) => ({ ...a, bottom: "debug" }));
shown.update((s) => ({ ...s, bottom: true }));

/**
 * The ask's scripted answer, set by the buttons below: a headless run
 * auto-cancels an `AlertDialog` the test cannot type into, so the panel's
 * seam answers with this instead. Null cancels the ask.
 */
const askAnswer = signal<string | null>(null);
setAskBreakpointFieldForTests(async () => askAnswer());

/** The frames the app sent, drawn as text rows the test reads. */
const rows = signal<{ id: number; text: string }[]>([]);
function record(cmd: string | undefined, args: Record<string, unknown> | undefined) {
  if (cmd !== "debug_set_breakpoints") return;
  const id = rows().length;
  rows.set([...rows(), { id, text: `bp ${JSON.stringify(args ?? {})}` }]);
}

const answers: Record<string, unknown> = {
  debug_set_breakpoints: [{ line: 1, verified: true, message: null }],
  debug_attachable_processes: [],
  debug_sessions: [],
  run_configs: [],
  lsp_servers: { data: [] },
  fs_read_dir: { data: [] },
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
      // The states answer for whatever lines were sent, so any list verifies.
      const list = (frame.args?.breakpoints as { line: number }[] | undefined) ?? [];
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok: true,
          data: list.map((b) => ({ line: b.line, verified: true, message: null })),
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

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Button
        accessibilityLabel="Add breakpoint"
        onPress={() => {
          breakpoints.set({ "/p/main.rs": [{ line: 1, enabled: true, temporary: false }] });
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">add</Text>
      </Button>
      <Button
        accessibilityLabel="Answer count over 3"
        onPress={() => {
          askAnswer.set("count > 3");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">answer count over 3</Text>
      </Button>
      <Button
        accessibilityLabel="Answer hit total"
        onPress={() => {
          askAnswer.set("hit {total}");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">answer hit total</Text>
      </Button>
      <Button
        accessibilityLabel="Answer empty"
        onPress={() => {
          askAnswer.set("");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">answer empty</Text>
      </Button>
      <Button
        accessibilityLabel="Answer cancel"
        onPress={() => {
          askAnswer.set(null);
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">answer cancel</Text>
      </Button>
      <Each of={rows()} key={(row: { id: number; text: string }) => row.id}>
        {(row: () => { id: number; text: string }) => <Text testID={`bp-sent-${row().id}`}>{row().text}</Text>}
      </Each>
      <Text testID="debug-bps-ready">ready</Text>
    </View>
  );
}

mount(Harness);
