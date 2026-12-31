/**
 * Test-only entry for `src/panels/unitTests.test.tsx`: the Unit Tests panel
 * against a scripted `openidea-server` over a fake WebSocket, the unity
 * harness's shape. `run_configs` answers one .NET test project and one cargo
 * test configuration, and `run_dotnet_discover_tests` answers the project's
 * tests; `run_start` answers a finished run whose `run_test_reports` carries a
 * failure with a message, a stack trace and printed output; `debug_start` and
 * `coverage_prepare` answer what the context menu's Debug and Coverage entries
 * need. Every command is echoed as `cmd <name> <json>` for the wire checks.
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

const RUN = { id: 7, configId: "cargo:test", name: "cargo test inventory", pid: null, running: true, pty: false };

const REPORTS = [
  {
    className: "Shop.Tests.CartTests",
    name: "Takes(1)",
    status: "failed",
    durationMs: 12,
    message: "expected 3 items, found 2",
    output: "at CartTests.Takes(1) in CartTests.cs: line 12",
    stdout: "cart holds 2 items",
  },
  {
    className: "Shop.Tests.CartTests",
    name: "AddsUp",
    status: "passed",
    durationMs: 3,
    message: null,
    output: null,
    stdout: null,
  },
];

function answer(cmd: string): unknown {
  if (cmd === "run_configs") return CONFIGS;
  if (cmd === "run_dotnet_discover_tests") return DISCOVERY;
  if (cmd === "run_test_reports") return REPORTS;
  if (cmd === "debug_start") return 1;
  if (cmd === "coverage_prepare") return { status: "unsupported", reason: "no coverage tool" };
  if (cmd === "run_start") {
    // The run exits once the panel adopted it: a task later, so `running` is set
    // before the exit event arrives and the panel collects its reports.
    setTimeout(() => {
      socket.onmessage?.({
        data: JSON.stringify({ type: "event", event: { type: "runExited", run: RUN.id, code: 0 } }),
      });
    }, 0);
    return RUN;
  }
  return null;
}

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
    const data = answer(frame.cmd);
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
