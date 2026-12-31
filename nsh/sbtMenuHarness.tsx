/**
 * Test-only entry for `src/panels/sbtMenu.test.tsx`: the sbt panel against a
 * scripted `openidea-server` over a fake WebSocket, the python packages
 * harness's shape. The server answers one build with its root project, the
 * sync's progress lines and every write wire echoed as `cmd <name> <json>`,
 * because the headless engine runs this harness in its own world and the
 * driven tests can only read what it shows.
 */
import { mount, signal, Text, View } from "nsh";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

const rows = signal<readonly string[]>([]);

/** The one build the model carries; the unlink empties it. */
const build = {
  dir: "",
  command: "sbt",
  version: "1.9.7",
  syncedAt: 1,
  stale: false,
  projects: [{ id: "sbt-app", dir: "", root: true }],
};

const runConfig = {
  id: "sbt:compile",
  name: "sbt compile",
  kind: "sbt",
  command: "sbt",
  args: ["compile"],
  cwd: null,
  env: {},
  detected: true,
  isTest: false,
  debugAdapter: null,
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
    if (frame.cmd === "build_model") return reply({ sbt: [build] });
    if (frame.cmd === "run_configs") return reply([runConfig]);
    if (frame.cmd === "sbt_sync") {
      // The sync streams two progress lines, then the model it produced. The
      // channel id is the client's own, inside the args' $channel marker.
      const channel = (args.onProgress as { $channel?: number } | undefined)?.$channel;
      socket.onmessage?.({
        data: JSON.stringify({
          type: "channel",
          id: channel,
          data: { message: "Resolving", fraction: 0.5, line: null },
        }),
      });
      socket.onmessage?.({
        data: JSON.stringify({
          type: "channel",
          id: channel,
          data: { message: null, fraction: null, line: "Resolving sbt-app / sync" },
        }),
      });
      socket.onmessage?.({ data: JSON.stringify({ type: "channelEnd", id: channel }) });
      return reply({ sbt: [build] });
    }
    if (frame.cmd === "sbt_unlink_projects") return reply({ sbt: [] });
    if (frame.cmd === "sbt_link_projects") return reply({ sbt: [build] });
    if (frame.cmd === "run_save_configs") return reply([runConfig]);
    if (frame.cmd === "run_start")
      return reply({ id: 1, name: String((args.config as { name?: string } | undefined)?.name ?? ""), running: true });
    if (frame.cmd === "run_stop") return reply(null);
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

active.update((a) => ({ ...a, right: "sbt" }));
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
      <Text testID="sbt-menu-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
