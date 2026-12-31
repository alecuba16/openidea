/**
 * Test-only entry for the title bar's build hammer: the workbench over the
 * default toolbar, with buttons that seed run configurations the way a
 * connected socket would, and a scripted socket whose `build_run` answer
 * waits for the test, so the `build.project` gate and its running rule are
 * measured over the real widget, without a server.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { Workbench } from "./src/workbench/Workbench";
import { configs } from "./src/panels/run";
import { projectRoot } from "./src/panels/projectRoot";
import { registerTaskActions } from "./src/actions/tasks";
import "./src/panels";

registerTaskActions();

type HarnessConfig = {
  id: string;
  name: string;
  kind: string;
  command: string;
  args: string[];
  cwd: string | null;
  env: Record<string, string>;
  detected: boolean;
  isTest: boolean;
  debugAdapter: string | null;
};

function config(id: string, name: string, kind: string, cwd: string | null): HarnessConfig {
  return { id, name, kind, command: "", args: [], cwd, env: {}, detected: true, isTest: false, debugAdapter: null };
}

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const result = { success: true, errors: 0, warnings: 0, durationMs: 10, messages: [] };

/** The pending `build_run` frame, answered by the Finish build button. */
let pendingBuild: { id: number; channel: number } | null = null;

const socket = {
  onopen: null as ((event: unknown) => void) | null,
  onmessage: null as ((event: { data: string }) => void) | null,
  onerror: null as ((event: unknown) => void) | null,
  onclose: null as ((event: unknown) => void) | null,
  send(raw: string) {
    const frame = JSON.parse(raw) as Frame;
    if (frame.type === "hello") {
      socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
      return;
    }
    if (frame.type !== "invoke" || !frame.cmd) return;
    if (frame.cmd === "build_run") {
      const channel = (frame.args?.onEvent as { $channel?: number } | undefined)?.$channel ?? 0;
      pendingBuild = { id: frame.id!, channel };
      return;
    }
    queueMicrotask(() => {
      // Unknown commands fail the way the real server answers them, so callers'
      // error paths run instead of receiving null payloads.
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok: false,
          error: { kind: "internal", message: `unknown command: ${frame.cmd}` },
        }),
      });
    });
  },
  close() {},
};

const globals = globalThis as unknown as { WebSocket: unknown };
globals.WebSocket = function fakeServer() {
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
};

function Harness() {
  const started = signal(false);
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Button
        accessibilityLabel="Seed cargo config"
        onPress={() => {
          projectRoot.set("/w/rust-app");
          configs.set([config("cargo:run", "cargo run app", "cargo", null)]);
        }}
      >
        <Text testID="build-harness-ready">ready</Text>
      </Button>
      <Button
        accessibilityLabel="Seed python config"
        onPress={() => {
          projectRoot.set("/w/py-app");
          configs.set([config("python:main", "python main", "python", null)]);
        }}
      >
        python
      </Button>
      <Button
        accessibilityLabel="Clear configs"
        onPress={() => {
          configs.set([]);
        }}
      >
        clear
      </Button>
      <Button
        accessibilityLabel="Finish build"
        onPress={() => {
          const pending = pendingBuild;
          if (!pending) return;
          pendingBuild = null;
          started.set(true);
          socket.onmessage?.({ data: JSON.stringify({ type: "response", id: pending.id, ok: true, data: result }) });
          socket.onmessage?.({ data: JSON.stringify({ type: "channelEnd", id: pending.channel }) });
        }}
      >
        finish
      </Button>
    </View>
  );
}

mount(Harness);

connect("main");
