/**
 * Test-only entry for `src/ui/folderPicker.test.tsx`: the folder picker against
 * a scripted backend over a fake WebSocket, which answers `fs_read_dir` for a
 * small tree (`/home/dev` with `src`, `docs` and a hidden `.git`, `src` with
 * `core`, `/home` with `dev`), refuses a read on demand, and echoes every
 * command it was sent, because the headless engine runs this harness in its
 * own world and the test can only read what it shows.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { FolderPickerDialog, pickFolder } from "./src/ui/folderPicker";

type Entry = {
  name: string;
  path: string;
  kind: "file" | "dir";
  size: number;
  mtimeMs: number | null;
  hidden: boolean;
  ignored: boolean;
  excluded: boolean;
};

const listing: Record<string, Entry[]> = {
  "/": [dir("home"), file("etc-hosts")],
  "/home": [dir("dev")],
  "/home/dev": [dir("src"), dir("docs"), dir("missing"), dir(".git"), file("main.rs")],
  "/home/dev/src": [dir("core"), file("lib.rs")],
  "/home/dev/src/core": [file("mod.rs")],
  "/home/dev/docs": [file("readme.md")],
};

function dir(name: string): Entry {
  return { name, path: "", kind: "dir", size: 0, mtimeMs: 0, hidden: false, ignored: false, excluded: false };
}

function file(name: string): Entry {
  return { name, path: "", kind: "file", size: 10, mtimeMs: 0, hidden: false, ignored: false, excluded: false };
}

/** The promise the last Open button press made, drawn as `picked <path|null>`. */
const picked = signal<string>("");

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
    // A real socket never answers inside `send`; a synchronous answer re-enters
    // the awaiting effects within the same tick and spins the engine.
    queueMicrotask(() => {
      const frame2 = frame;
      if (frame2.cmd !== "fs_read_dir") {
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id: frame2.id,
            ok: false,
            error: { kind: "unavailable", message: `no scripted answer for ${frame2.cmd}` },
          }),
        });
        return;
      }
      const path = (frame2.args as { path?: string } | undefined)?.path ?? "";
      if (listing[path]) {
        socket.onmessage?.({
          data: JSON.stringify({ type: "response", id: frame2.id, ok: true, data: listing[path] }),
        });
        return;
      }
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame2.id,
          ok: false,
          error: { kind: "fs", message: "No such file or directory (os error 2)" },
        }),
      });
    });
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
      <FolderPickerDialog />
      <View class="flex-row gap-2">
        <Button
          accessibilityLabel="Open picker"
          onPress={() => {
            void pickFolder("Choose a Folder", "/home/dev").then((path) =>
              picked.set(`picked ${path === null ? "null" : path}`),
            );
          }}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[12px] text-fg">open</Text>
        </Button>
      </View>
      <If when={picked() !== ""}>
        <Text testID="picked">{picked()}</Text>
      </If>
      <Text testID="picker-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
