/**
 * Test-only entry for `src/panels/mavenMenu.test.tsx`: the maven panel against
 * a scripted `openidea-server` over a fake WebSocket, the sbt harness's shape.
 * The server answers one project with its lifecycle phases, and every write
 * wire echoed as `cmd <name> <json>`, so the driven tests can only read what
 * the harness shows: the row menu's wires and the Execute Maven Goal popup.
 */
import { mount, signal, Text, View } from "nsh";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

const rows = signal<readonly string[]>([]);

const project = {
  projectRoot: null,
  pom: "pom.xml",
  dir: "",
  displayName: "maven-app",
  aggregated: false,
  modules: [],
  plugins: [],
  dependencies: [],
  command: "mvn",
  groupId: "com.example",
  artifactId: "maven-app",
  version: "0.1.0",
  prefix: "maven-app",
  goals: [],
};

const model = { projects: [project], profiles: [], syncedAt: 1, stale: false };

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
    if (frame.cmd === "build_model") return reply({ maven: model });
    if (frame.cmd === "run_configs") return reply([]);
    if (frame.cmd === "build_sync") {
      // The reload's sync streams one progress line, then succeeds.
      const channel = (args.onProgress as { $channel?: number } | undefined)?.$channel;
      socket.onmessage?.({
        data: JSON.stringify({ type: "channel", id: channel, data: { message: "Reading", fraction: 0.4, line: null } }),
      });
      socket.onmessage?.({ data: JSON.stringify({ type: "channelEnd", id: channel }) });
      return reply({ maven: model });
    }
    if (frame.cmd === "settings_get")
      return reply({ languages: { java: { maven: { unlinkedProjects: [], linkedProjects: ["pom.xml"] } } } });
    if (frame.cmd === "settings_set") return reply(null);
    if (frame.cmd === "fs_probe") return reply({ size: 100, binary: false, tooLarge: false });
    if (frame.cmd === "doc_open")
      return reply({
        id: 1,
        path: String(args.path),
        text: "<project/>",
        version: 1,
        language: "xml",
        dirty: false,
        readOnly: false,
      });
    if (frame.cmd === "open_file") return reply(null);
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

active.update((a) => ({ ...a, right: "maven" }));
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
      <Text testID="maven-menu-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
