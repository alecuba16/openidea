/**
 * Test-only entry for `src/panels/commitHunks.test.tsx`: the Commit tool
 * window against a scripted `openidea-server` over a fake WebSocket. The
 * server answers one modified file's status, its two texts and the hunks
 * between them, so the per-hunk stage control and the wires it opens can be
 * proven. Every `vcs_*` command is echoed on screen as `cmd <name> <json>`,
 * because the headless engine runs this harness in its own world and the
 * driven tests can only read what it shows.
 */
import { mount, signal, Text, View } from "nsh";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

const INDEX_TEXT = "alpha\nbeta\ngamma\ndelta";
const WORK_TEXT = "alpha changed\nbeta\ngamma\ndelta\nepsilon";
const HUNKS = [
  { kind: "modified", start: 0, lines: 1, oldStart: 0, oldLines: 1, oldText: "alpha\n" },
  { kind: "added", start: 4, lines: 1, oldStart: 4, oldLines: 0, oldText: "" },
];
const FILE = {
  path: "/work/repo/a.txt",
  relPath: "a.txt",
  staged: null,
  unstaged: "modified",
  renamedFrom: null,
};

const rows = signal<readonly string[]>([]);
let stagedOnce = false;

const answers: Record<string, () => { data?: unknown }> = {
  vcs_status: () => ({
    // Once a hunk is staged the file is partially staged: both sides carry a
    // kind, as `vcs_status` reports a file that moved only in part.
    data: stagedOnce ? [{ ...FILE, staged: "modified", unstaged: "modified" }] : [FILE],
  }),
  vcs_file_at: () => ({ data: INDEX_TEXT }),
  fs_read_text: () => ({ data: WORK_TEXT }),
  vcs_diff_hunks: () => ({ data: HUNKS }),
  vcs_stage_hunks: () => {
    stagedOnce = true;
    return { data: null };
  },
  vcs_staged_text: () => ({ data: { text: WORK_TEXT, version: "100644:0" } }),
  vcs_save_staged_text: () => ({ data: "100644:1" }),
  vcs_stashes: () => ({ data: [] }),
  vcs_shelves: () => ({ data: [] }),
  lsp_servers: () => ({ data: [] }),
  fs_read_dir: () => ({ data: [] }),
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
    // Only the commit panel's own commands are echoed: in the headless engine
    // each echoed row re-runs the workbench's effects, and a boot command's
    // echo would add rows until the engine's JS budget dies.
    if (frame.cmd.startsWith("vcs_") || frame.cmd === "fs_read_text") {
      rows.update((all) => [...all, `cmd ${frame.cmd} ${JSON.stringify(frame.args ?? {})}`]);
    }
    // A real socket never answers inside `send`: the synchronous answer
    // re-enters awaiting effects within the same tick and the engine spins.
    queueMicrotask(() => {
      const answer = answers[frame.cmd ?? ""];
      if (!answer) {
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id: frame.id,
            ok: false,
            error: { kind: "unavailable", message: `no scripted answer for ${frame.cmd}` },
          }),
        });
        return;
      }
      socket.onmessage?.({
        data: JSON.stringify({ type: "response", id: frame.id, ok: true, data: answer().data ?? null }),
      });
    });
  },
  close() {},
};

const globals = globalThis as unknown as { WebSocket: unknown };
// `connect` constructs the socket, so the fake stands in as the constructor.
function FakeSocket() {
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}
globals.WebSocket = FakeSocket;
void connect("main");

active.update((a) => ({ ...a, left: "commit" }));
shown.update((s) => ({ ...s, left: true }));

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => <Text testID={`sent-${row().split(" ")[1]}`}>{row()}</Text>}
      </Each>
      <Text testID="commit-hunks-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
