/**
 * Test-only entry for `src/panels/pythonPackages.test.tsx`: the Python Packages
 * panel against a scripted `openidea-server` over a fake WebSocket. The
 * server answers the interpreter and its package list, then the outdated
 * check, and every command is echoed on screen as `cmd <name> <json>`, because
 * the headless engine runs this harness in its own world and the driven tests
 * can only read what it shows.
 *
 * The test seeds the mode through `open({ storage })`, key
 * `python-packages-harness-mode`: "container" answers a `target:devbox`
 * interpreter setting, so the panel reads the container snapshot instead;
 * "markdown" makes `pypi_package` answer a Markdown description; "browse"
 * lists one directory so the folder picker has something to pick.
 */
import { mount, signal, Text, View } from "nsh";
import { Storage } from "nsh";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import { FolderPickerDialog } from "./src/ui/folderPicker";
import "./src/panels";

// The mode the test seeded through `open({ storage })`; the app mounts only
// once it is read, so the panel's first command answers the seeded mode.
let containerMode = false;
let markdownMode = false;
let browseMode = false;
const modeRead = Storage.getItem("python-packages-harness-mode").then((mode) => {
  containerMode = mode === "container";
  markdownMode = mode === "markdown";
  browseMode = mode === "browse";
});

const rows = signal<readonly string[]>([]);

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
    const outdated = frame.cmd === "sdk_python_packages" && frame.args?.outdated === true;
    const data =
      frame.cmd === "settings_get"
        ? { languages: { python: { interpreter: containerMode ? "target:devbox" : "/usr/bin/python3" } } }
        : frame.cmd === "sdk_container_python"
          ? {
              target: "devbox",
              name: "Dev Container",
              version: "3.12.1",
              image: "python:3.12",
              executable: "/usr/local/bin/python",
              folders: [],
              packages: [
                { name: "requests", version: "2.31.0", latestVersion: null },
                { name: "six", version: "1.16.0", latestVersion: null },
              ],
              stubsPython: null,
              updating: false,
            }
          : frame.cmd === "pypi_package"
            ? {
                name: "markdown-render",
                summary: "Renders text",
                latest: "1.0",
                versions: ["1.0"],
                description: markdownMode ? "# Title\n\nSome **bold** text." : "Plain text description.",
                markdown: markdownMode,
                links: [],
              }
            : frame.cmd === "fs_read_dir"
              ? browseMode
                ? [{ name: "pkg", kind: "dir" }]
                : []
              : frame.cmd === "sdk_python_effective"
                ? "/usr/bin/python3"
                : frame.cmd === "sdk_python_packages"
                  ? outdated
                    ? [{ name: "requests", version: "2.31.0", latestVersion: "2.34.2" }]
                    : [
                        { name: "requests", version: "2.31.0", latestVersion: null },
                        { name: "six", version: "1.16.0", latestVersion: null },
                      ]
                  : null;
    // The pip run takes a moment, so the job line draws while it is pending.
    const answer = () =>
      socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
    if (frame.cmd === "sdk_python_pip") setTimeout(answer, 300);
    else answer();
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

active.update((a) => ({ ...a, right: "pythonPackages" }));
shown.update((s) => ({ ...s, right: true }));

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <FolderPickerDialog />
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => <Text testID={`sent-${row().split(" ")[1]}`}>{row()}</Text>}
      </Each>
      <Text testID="python-packages-harness-ready">ready</Text>
    </View>
  );
}

void modeRead.then(() => mount(Harness));
