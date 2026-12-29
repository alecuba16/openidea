/**
 * Test-only entry for `src/actions/shellMenus.test.tsx`: the five menu ids
 * wave 24 ported (`file.new`, `github.openInBrowser`, `vcs.operations`,
 * `deployment.configure`, `file.newProjectsSettings`), each run against a
 * scripted `openidea-server` socket, so the tests see the wire commands they
 * send (and only those).
 *
 * The project tree needs a root: `projectRoot` is `/p/app` and `fs_read_dir`
 * answers its children, so `folderForNew` reads a real folder. The settings
 * tree carries the `deployment` and `languages` groups the two settings ids
 * open, and the notifications stack is mounted so their honest no-op notices
 * are readable as `text:` matches too.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { runAction } from "./src/platform/actions";
import { connect } from "./src/platform/ipc";
import { registerShellMenuActions } from "./src/actions/shell";
import { forceInPageSettings, SettingsDialog } from "./src/ui/settingsDialog";
import { PickDialog } from "./src/ui/pickOne";
import { NotificationStack } from "./src/platform/notifications";
import { projectRoot } from "./src/panels/projectRoot";

forceInPageSettings(true);
registerShellMenuActions();
projectRoot.set("/p/app");

const tree: Record<string, unknown> = {
  appearance: { theme: "islands-light" },
  deployment: { servers: [] },
  languages: { java: {} },
};

const wireCalls = signal<string[]>([]);

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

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
    wireCalls.set([...wireCalls(), `${frame.cmd}:${JSON.stringify(frame.args ?? {})}`]);
    const data =
      frame.cmd === "settings_get" || frame.cmd === "settings_get_global"
        ? { ...tree }
        : frame.cmd === "fs_read_dir"
          ? [
              {
                name: "src",
                path: "/p/app/src",
                kind: "dir",
                size: 0,
                mtimeMs: 0,
                hidden: false,
                ignored: false,
                excluded: false,
              },
              {
                name: "main.rs",
                path: "/p/app/main.rs",
                kind: "file",
                size: 0,
                mtimeMs: 0,
                hidden: false,
                ignored: false,
                excluded: false,
              },
            ]
          : frame.cmd === "gh_availability"
            ? { kind: "ready", repo: { url: "https://github.com/me/app" }, login: "me" }
            : frame.cmd === "vcs_status"
              ? []
              : frame.cmd === "project_rename"
                ? { root: "/p/app", name: "Renamed", displayName: "Renamed" }
                : null;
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
    <View class="flex-1 bg-background gap-2 p-2">
      <SettingsDialog />
      <NotificationStack />
      <PickDialog />
      <View class="flex-row gap-2">
        <Button
          accessibilityLabel="Run file.new"
          onPress={() => void runAction("file.new")}
          class="px-2 py-1 rounded-md"
        >
          <Text class="text-[12px] text-fg">file.new</Text>
        </Button>
        <Button
          accessibilityLabel="Run github.openInBrowser"
          onPress={() => void runAction("github.openInBrowser")}
          class="px-2 py-1 rounded-md"
        >
          <Text class="text-[12px] text-fg">openInBrowser</Text>
        </Button>
        <Button
          accessibilityLabel="Run vcs.operations"
          onPress={() => void runAction("vcs.operations")}
          class="px-2 py-1 rounded-md"
        >
          <Text class="text-[12px] text-fg">vcs.operations</Text>
        </Button>
        <Button
          accessibilityLabel="Run deployment.configure"
          onPress={() => void runAction("deployment.configure")}
          class="px-2 py-1 rounded-md"
        >
          <Text class="text-[12px] text-fg">deployment.configure</Text>
        </Button>
        <Button
          accessibilityLabel="Run file.newProjectsSettings"
          onPress={() => void runAction("file.newProjectsSettings")}
          class="px-2 py-1 rounded-md"
        >
          <Text class="text-[12px] text-fg">newProjectsSettings</Text>
        </Button>
        <Button
          accessibilityLabel="Run file.renameProject"
          onPress={() => void runAction("file.renameProject")}
          class="px-2 py-1 rounded-md"
        >
          <Text class="text-[12px] text-fg">renameProject</Text>
        </Button>
      </View>
      <Each of={wireCalls()} key="index">
        {(c: () => string, i: () => number) => <Text testID={`call-${i()}`}>{c()}</Text>}
      </Each>
      <Text testID="menus-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
