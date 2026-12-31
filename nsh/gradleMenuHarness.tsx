/**
 * Test-only entry for `src/panels/gradleMenu.test.tsx`: the gradle panel
 * against a scripted `openidea-server` over a fake WebSocket, the maven
 * harness's shape. The server answers one build with its root project and a
 * build script, and every write wire echoed as `cmd <name> <json>`, so the
 * driven tests can only read what the harness shows: the row menu's wires,
 * the Execute Gradle Task popup and the unlink confirm.
 */
import { mount, signal, Text, View } from "nsh";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

const rows = signal<readonly string[]>([]);

const model = {
  dir: "",
  projects: [
    { path: ":", name: "gradle-app", dir: "", tasks: [], testTasks: null, build: null, buildFile: "build.gradle.kts" },
  ],
  command: "gradlew",
  syncError: null,
  stale: false,
  syncedAt: 1,
};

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
    const args = frame.args ?? {};
    rows.update((all) => [...all, `cmd ${frame.cmd} ${JSON.stringify(args)}`]);
    const reply = (data: unknown) =>
      socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
    if (frame.cmd === "build_model") return reply({ gradle: [model] });
    if (frame.cmd === "run_configs") return reply([]);
    if (frame.cmd === "build_sync") {
      const channel = (args.onProgress as { $channel?: number } | undefined)?.$channel;
      socket.onmessage?.({
        data: JSON.stringify({ type: "channel", id: channel, data: { message: "Syncing", fraction: 0.5, line: null } }),
      });
      socket.onmessage?.({ data: JSON.stringify({ type: "channelEnd", id: channel }) });
      return reply({ gradle: [model] });
    }
    if (frame.cmd === "gradle_unlink_projects") return reply({ gradle: [] });
    if (frame.cmd === "fs_probe") return reply({ size: 100, binary: false, tooLarge: false });
    if (frame.cmd === "doc_open")
      return reply({
        id: 1,
        path: String(args.path),
        text: "plugins {}",
        version: 1,
        language: "kotlin",
        dirty: false,
        readOnly: false,
      });
    if (frame.cmd === "run_start")
      return reply({ id: 1, name: String((args.config as { name?: string } | undefined)?.name ?? ""), running: true });
    return reply(null);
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

active.update((a) => ({ ...a, right: "gradle" }));
shown.update((s) => ({ ...s, right: true }));

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => <Text testID={`sent-${row().split(" ")[1]}`}>{row()}</Text>}
      </Each>
      <Text testID="gradle-menu-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
