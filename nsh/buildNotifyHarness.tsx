/**
 * Test-only entry for `src/panels/buildNotify.test.tsx`: the Build tool window
 * against a scripted backend over a fake WebSocket. `build_run` streams a
 * chunk then answers a `BuildResult` with one warning, the way the real
 * server does, so the panel raises the reference's finish balloon and the
 * tree's Show Warnings filter has a message to filter.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import { buildProject } from "./src/panels/build";
import { notifications } from "./src/platform/notifications";
import { runAction } from "./src/platform/actions";
import { registerTaskActions } from "./src/actions/tasks";
import { appendAndFocus, type DocumentInfo } from "./src/editor/tabs";
import "./src/panels";

active.update((a) => ({ ...a, bottom: "build" }));
shown.update((s) => ({ ...s, bottom: true }));
registerTaskActions();

/** The `file` argument `build_run` last received, as the module target. */
const buildFile = signal("");

const doc: DocumentInfo = {
  id: 1,
  path: "/tmp/rust-app/src/main.rs",
  text: "fn main() {}",
  version: 1,
  language: "rust",
  dirty: false,
  readOnly: false,
};
appendAndFocus(doc);

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const result = {
  success: true,
  errors: 0,
  warnings: 1,
  durationMs: 450,
  messages: [
    {
      severity: "warning",
      text: "unused variable: `x`",
      path: "/tmp/rust-app/src/main.rs",
      range: { start: { line: 2, col: 8 }, end: { line: 2, col: 9 } },
      code: null,
    },
  ],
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
    if (frame.cmd === "build_run") {
      const channelId = (frame.args?.onEvent as { $channel?: number } | undefined)?.$channel;
      const id = frame.id!;
      buildFile.set(String(frame.args?.file ?? "none"));
      queueMicrotask(() => {
        socket.onmessage?.({
          data: JSON.stringify({ type: "channel", id: channelId, data: { kind: "out", text: "Compiling app\n" } }),
        });
        socket.onmessage?.({ data: JSON.stringify({ type: "response", id, ok: true, data: result }) });
      });
      return;
    }
    queueMicrotask(() => {
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok: true,
          data: null,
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
        accessibilityLabel="Run build"
        onPress={() => buildProject("build", null)}
        class="h-6 rounded-md bg-bg-control px-2"
      >
        <Text class="text-[11px] text-fg-secondary">Build</Text>
      </Button>
      <Button
        accessibilityLabel="Run build module"
        onPress={() => void runAction("build.buildModule")}
        class="h-6 rounded-md bg-bg-control px-2"
      >
        <Text class="text-[11px] text-fg-secondary">Module</Text>
      </Button>
      <Text testID="build-harness-notifications">
        {notifications()
          .map((n) => `${n.kind}:${n.text}:${n.actions?.map((a) => a.label).join(",") ?? ""}`)
          .join(" | ")}
      </Text>
      <Text testID="build-harness-file">{buildFile()}</Text>
    </View>
  );
}

mount(Harness);
