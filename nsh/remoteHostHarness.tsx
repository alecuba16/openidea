/**
 * Test-only entry for `src/panels/remoteHostActions.test.tsx`: the Remote
 * Host panel against a scripted `openidea-server` over a fake WebSocket, the
 * python packages harness's shape. The server answers the root and the two
 * listings, then echoes every write wire as `cmd <name> <json>`, because the
 * headless engine runs this harness in its own world and the driven tests
 * can only read what it shows. The name prompts are scripted through the
 * panel's test seam, since a headless `AlertDialog` input cannot be typed
 * into; the harness's own button arms the seam's answers.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { setAskNameForTests, setPickersForTests, showRowMenu } from "./src/panels/remoteHost";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

const rows = signal<readonly string[]>([]);

/** The scripted server's folders: the root, then what the writes claim. */
const folders: Record<string, { name: string; path: string; isDir: boolean }[]> = {
  "/": [
    { name: "docs", path: "/docs", isDir: true },
    { name: "README.md", path: "/README.md", isDir: false },
  ],
};

/** Whether the next folder write refuses, as a server would report it. */
let failNextWrite = false;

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
    const reply = (ok: boolean, data: unknown) =>
      socket.onmessage?.({
        data: JSON.stringify(
          ok
            ? { type: "response", id: frame.id, ok: true, data }
            : { type: "response", id: frame.id, ok: false, error: { kind: "fs", message: "refused" } },
        ),
      });
    if (frame.cmd === "settings_get") return reply(true, {});
    if (frame.cmd === "remote_resolve_root") return reply(true, "/");
    if (frame.cmd === "remote_list") return reply(true, folders[String(args.path)] ?? []);
    if (frame.cmd === "remote_upload_into") {
      // The panel lists the destination first; an upload landing in the root
      // counts as colliding only when its name is already listed there.
      const target = String(args.target);
      const base = (path: string) => path.slice(path.lastIndexOf("/") + 1);
      const names = (args.paths as string[]).map(base).filter(Boolean);
      for (const name of names) {
        // A replace upload lands the same names again; keep the listing at one
        // row per name, as a real listing always is.
        const listed = (folders[target] ?? []).filter((e) => e.name !== name);
        folders[target] = [...listed, { name, path: target === "/" ? `/${name}` : `${target}/${name}`, isDir: false }];
      }
      return reply(true, { files: names.length, skipped: 0, errors: [] });
    }
    if (frame.cmd === "remote_download_into")
      return reply(true, { files: (args.paths as string[]).length, skipped: 0, errors: [] });
    if (frame.cmd === "remote_mkdir" || frame.cmd === "remote_rename" || frame.cmd === "remote_delete") {
      // A refused write never touches the scripted listings, so the reload
      // the panel does after it stays honest.
      if (failNextWrite) {
        failNextWrite = false;
        return reply(false, null);
      }
      const dirOf = (p: string) => {
        const at = p.lastIndexOf("/");
        return at <= 0 ? "/" : p.slice(0, at);
      };
      if (frame.cmd === "remote_mkdir") {
        const path = String(args.path);
        const dir = dirOf(path);
        folders[dir] = [...(folders[dir] ?? []), { name: path.slice(path.lastIndexOf("/") + 1), path, isDir: true }];
      }
      if (frame.cmd === "remote_rename") {
        const from = String(args.from);
        const to = String(args.to);
        const dir = dirOf(from);
        folders[dir] = (folders[dir] ?? []).map((e) =>
          e.path === from ? { name: to.slice(to.lastIndexOf("/") + 1), path: to, isDir: e.isDir } : e,
        );
      }
      if (frame.cmd === "remote_delete") {
        const dir = dirOf(String(args.path));
        folders[dir] = (folders[dir] ?? []).filter((e) => e.path !== args.path);
      }
      return reply(true, null);
    }
    return reply(true, null);
  },
  close() {},
};

const globals = globalThis as unknown as { WebSocket: unknown };
function FakeSocket() {
  // The shell wires its handlers after the constructor returns.
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}
globals.WebSocket = FakeSocket;
void connect("main");

active.update((a) => ({ ...a, right: "remoteHost" }));
shown.update((s) => ({ ...s, right: true }));

// The name prompt seam, scripted per title: the folder ask answers "notes",
// the rename ask "docs2".
setAskNameForTests(async (title) => (title === "New Folder" ? "notes" : title === "Rename" ? "docs2" : null));

// The picker seam, the same trick as the name prompt: a headless run cannot
// open a native picker, so the harness answers what the tests upload and
// where they download. Every title answers, so a test that does not script
// its pick fails loudly instead of hanging.
setPickersForTests({
  uploadFiles: async (title) => (title === "Upload Files" ? ["/tmp/pick-a.txt", "/tmp/pick-b.txt"] : []),
  uploadFolder: async (title) => (title === "Upload Folder" ? "/tmp/pick-folder" : null),
  downloadFolder: async (title) => (title === "Download to" ? "/tmp/downloads" : null),
});

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <View
        class="h-24"
        accessibilityLabel="Off menu"
        onPress={() => undefined}
        onContextMenu={(e) => showRowMenu(null, e.pagePosition)}
      />
      <Button
        accessibilityLabel="Fail the next folder write"
        class="m-2 rounded-md bg-bg-control px-2 py-1"
        onPress={() => {
          failNextWrite = true;
        }}
      >
        <Text class="text-[11px] text-fg">Fail the next folder write</Text>
      </Button>
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => <Text testID={`sent-${row().split(" ")[1]}`}>{row()}</Text>}
      </Each>
      <Text testID="remote-host-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
