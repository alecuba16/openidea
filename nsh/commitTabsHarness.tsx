/**
 * Test-only entry for `src/panels/commitTabs.test.tsx` (the Shelf and Stash
 * tabs): the Commit tool window against a scripted `openidea-server` over a
 * fake WebSocket. The server answers one shelf with one modified file, one
 * stash with the same file, the shelf's before/after texts and the stash's
 * two revisions, so the trees and the preview's wires can be proven. Every
 * `vcs_*` command is echoed on screen as `cmd <name> <json>`, because the
 * headless engine runs this harness in its own world and the driven tests can
 * only read what it shows.
 */
import { mount, signal, Text, View } from "nsh";
import { connect } from "./src/platform/ipc";
import { projectRoot } from "./src/panels/projectRoot";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

const STASH = {
  index: 0,
  message: "On main: WIP on main: stash test",
  timeMs: 1798682596000,
  id: "a4a4",
  base: "32c5",
  untracked: null,
};
const SHELF = {
  id: "testshelf",
  name: "testshelf",
  timeMs: 1798682597973,
  branch: "main",
  files: [{ path: "a.txt", kind: "modified", oldPath: null }],
};
const SHELF_DIFF = [{ path: "a.txt", patch: "", before: "alpha\nbeta\n", after: "alpha changed\nbeta\n" }];
const HUNKS = [{ kind: "modified", start: 0, lines: 1, oldStart: 0, oldLines: 1, oldText: "alpha\n" }];

const BASE_TEXT = "alpha\nbeta\n";
const STASH_TEXT = "alpha changed\nbeta\n";

const rows = signal<readonly string[]>([]);

const answers: Record<string, (args?: Record<string, unknown>) => { data?: unknown }> = {
  vcs_status: () => ({
    data: [
      { path: "fixture/a.txt", relPath: "a.txt", staged: "modified", unstaged: null, renamedFrom: null },
      { path: "fixture/src/lib/b.ts", relPath: "src/lib/b.ts", staged: null, unstaged: "modified", renamedFrom: null },
      { path: "fixture/src/c.ts", relPath: "src/c.ts", staged: null, unstaged: "modified", renamedFrom: null },
      { path: "fixture/newdir", relPath: "newdir", staged: null, unstaged: "untracked", renamedFrom: null, dir: true },
      { path: "fixture/d.txt", relPath: "d.txt", staged: null, unstaged: "untracked", renamedFrom: null },
    ],
  }),
  project_roots: () => ({
    data: {
      roots: [{ path: "fixture", detectedFrom: "Cargo.toml" }],
      detected: [{ path: "fixture", detectedFrom: "Cargo.toml" }],
      linkedModules: [],
    },
  }),
  vcs_stashes: () => ({ data: [STASH] }),
  vcs_commit_files: () => ({ data: [{ path: "a.txt", kind: "modified", oldPath: null }] }),
  vcs_shelves: () => ({ data: [SHELF] }),
  vcs_shelf_diff: () => ({ data: SHELF_DIFF }),
  vcs_file_at: (args) => ({ data: args?.rev === STASH.id ? STASH_TEXT : BASE_TEXT }),
  vcs_diff_hunks: () => ({ data: HUNKS }),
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
    if (frame.cmd.startsWith("vcs_") || frame.cmd === "fs_read_text") {
      rows.update((all) => [...all, `cmd ${frame.cmd} ${JSON.stringify(frame.args ?? {})}`]);
    }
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
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok: true,
          data: answer(frame.args).data ?? null,
        }),
      });
    });
  },
  close() {},
};

const globals = globalThis as unknown as { WebSocket: unknown };
function FakeSocket() {
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}
globals.WebSocket = FakeSocket;
void connect("main");

active.update((a) => ({ ...a, left: "commit" }));
shown.update((s) => ({ ...s, left: true }));
// The real shell's launch opens the project, which sets the root; the
// harness's scripted server has no open_project, so the panels read it here.
projectRoot.set("fixture");

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => <Text testID={`sent-${row().split(" ")[1]}`}>{row()}</Text>}
      </Each>
      <Text testID="commit-tabs-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
