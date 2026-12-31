/**
 * Test-only entry for `src/panels/unitTests.test.tsx`: the Unit Tests panel
 * against a scripted `openidea-server` over a fake WebSocket, the unity
 * harness's shape. `run_configs` answers one .NET test project and one cargo
 * test configuration, and `run_dotnet_discover_tests` answers the project's
 * tests; every command is echoed as `cmd <name> <json>` for the wire checks.
 */
import { mount, signal, Text, View } from "nsh";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { panel as unitTests } from "./src/panels/unitTests";
import "./src/panels";

const rows = signal<readonly string[]>([]);

const CONFIGS = [
  {
    id: "cargo:test",
    name: "cargo test inventory",
    kind: "cargo",
    command: "cargo",
    args: ["test"],
    cwd: null,
    env: {},
    detected: true,
    isTest: true,
    debugAdapter: null,
  },
  {
    id: "dotnet:test:tests:Shop.Tests.csproj",
    name: "dotnet test (Shop.Tests)",
    kind: "dotnet-test",
    command: "dotnet",
    args: ["test", "tests/Shop.Tests.csproj"],
    cwd: null,
    env: {},
    detected: true,
    isTest: true,
    debugAdapter: "netcoredbg",
    params: { project: "tests/Shop.Tests.csproj", framework: "net8.0" },
  },
];

const DISCOVERY = {
  targetPath: "/work/tests/bin/Debug/Shop.Tests.dll",
  error: null,
  tests: [
    { className: "Shop.Tests.CartTests", method: "AddsUp", case: null, file: null, line: null },
    { className: "Shop.Tests.CartTests", method: "Takes", case: "Takes(1)", file: null, line: null },
    { className: "Shop.Tests.CartTests", method: "Takes", case: "Takes(2)", file: null, line: null },
  ],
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
    rows.update((all) => [...all, `cmd ${frame.cmd} ${JSON.stringify(frame.args ?? {})}`]);
    const data = frame.cmd === "run_configs" ? CONFIGS : frame.cmd === "run_dotnet_discover_tests" ? DISCOVERY : null;
    socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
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

function Harness() {
  return (
    <View class="flex-1 bg-background">
      {unitTests.render()}
      <NotificationStack />
      <ContextMenuHost />
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => <Text testID={`sent-${row().split(" ")[1]}`}>{row()}</Text>}
      </Each>
      <Text testID="unit-tests-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
