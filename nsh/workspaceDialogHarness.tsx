/**
 * Test-only entry for `src/ui/workspaceDialog.test.tsx`: the New Workspace
 * dialog against a scripted backend over a fake WebSocket, the clone
 * harness's shape. The folder picker is scripted through the dialog's test
 * seam (`setFolderPickerForTests`), so the real `folderPicker.tsx` browser
 * is not driven here; every command is echoed as `cmd <name> <json>`,
 * because the headless engine runs this harness in its own world and the
 * test can only read what it shows.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { runAction } from "./src/platform/actions";
import { registerWorkspaceActions } from "./src/actions/workspace";
import { currentDraft, setFolderPickerForTests, WorkspaceDialog } from "./src/ui/workspaceDialog";
import { projectRoot } from "./src/panels/projectRoot";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const answers: Record<
  string,
  { data?: unknown; error?: { kind: string; message: string }; lines?: string[]; hang?: boolean }
> = {
  workspace_discover_projects: {
    data: {
      direct: [],
      projects: [{ path: "/work/p", root: "/work/p", relative_path: "p" }],
      truncated: false,
    },
  },
  // The panels that mount with the dialog ask these at boot.
  lsp_servers: { data: [] },
  fs_read_dir: { data: [] },
};

/** What each command was sent with, drawn as `cmd <name> <args>` rows. */
const rows = signal<{ id: number; text: string }[]>([]);
function record(cmd: string | undefined, args: Record<string, unknown> | undefined) {
  if (!cmd?.startsWith("workspace_")) return;
  const id = rows().length;
  rows.set([...rows(), { id, text: `cmd ${cmd} ${JSON.stringify(args ?? {})}` }]);
}

function respond(frame: Frame) {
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
        ok: !answer.error,
        data: answer.data ?? null,
        error: answer.error,
      }),
    });
  });
}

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
    record(frame.cmd, frame.args);
    respond(frame);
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

registerWorkspaceActions();

/** What the scripted picker answers, and what it was asked, one row per ask. */
const asks = signal<{ id: number; text: string }[]>([]);
let scripted: string | null = null;
setFolderPickerForTests(async (title, start) => {
  const id = asks().length;
  asks.set([...asks(), { id, text: `pick ${title} ${start ?? "-"}` }]);
  return scripted;
});

function Harness() {
  return (
    <View class="flex-1 bg-background gap-2 p-2">
      <Button
        accessibilityLabel="Open the dialog"
        onPress={() => {
          projectRoot.set("/work/repo");
          scripted = "/work";
          void runAction("workspace.create");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">create</Text>
      </Button>
      <Button
        accessibilityLabel="Cancel the pick"
        onPress={() => {
          projectRoot.set("/work/repo");
          scripted = null;
          void runAction("workspace.create");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">cancel</Text>
      </Button>
      <Each of={asks()} key={(row: { id: number; text: string }) => row.id}>
        {(row: () => { id: number; text: string }) => <Text testID={`pick-${row().id}`}>{row().text}</Text>}
      </Each>
      <Each of={rows()} key={(row: { id: number; text: string }) => row.id}>
        {(row: () => { id: number; text: string }) => <Text testID={`sent-${row().id}`}>{row().text}</Text>}
      </Each>
      <Text testID="draft">{`${currentDraft().path}|${currentDraft().projects.join(",")}`}</Text>
      <WorkspaceDialog />
    </View>
  );
}

mount(Harness);
