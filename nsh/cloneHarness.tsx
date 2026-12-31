/**
 * Test-only entry for `src/ui/cloneDialog.test.tsx`: the clone dialog against
 * a scripted backend over a fake WebSocket, the svn harness's shape. The
 * folder picker is scripted through the dialog's test seam
 * (`setFolderPickerForTests`), so the real `folderPicker.tsx` browser is not
 * driven here; every command is echoed as `cmd <name> <json>` and every
 * channel line as `out <line>`, because the headless engine runs this
 * harness in its own world and the test can only read what it shows.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { runAction } from "./src/platform/actions";
import { registerCloneActions } from "./src/actions/clone";
import { registerCodeActions } from "./src/actions/code";
import { CloneDialogs, setFolderPickerForTests } from "./src/ui/cloneDialog";
import { projectRoot } from "./src/panels/projectRoot";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const answers: Record<
  string,
  { data?: unknown; error?: { kind: string; message: string }; lines?: string[]; hang?: boolean }
> = {
  vcs_clone: { data: null, lines: ["Cloning into 'other'...", "done"] },
  cancel_request: {},
  vcs_clone_background: {},
  gh_account_repos: { data: { kind: "notLoggedIn" } },
  open_project: { data: { root: "/work/other", name: "other", displayName: null } },
  // The panels that mount with the dialog ask these at boot.
  lsp_servers: { data: [] },
  fs_read_dir: { data: [] },
};

/** The hung `vcs_clone` frame, answered as cancelled once Cancel stops it. */
let hung: Frame | null = null;

/** What each command was sent with, drawn as `cmd <name> <args>` rows. */
const rows = signal<{ id: number; text: string }[]>([]);
function record(cmd: string | undefined, args: Record<string, unknown> | undefined) {
  if (!cmd?.startsWith("vcs_") && cmd !== "cancel_request" && cmd !== "open_project" && cmd !== "gh_account_repos")
    return;
  const id = rows().length;
  rows.set([...rows(), { id, text: `cmd ${cmd} ${JSON.stringify(args ?? {})}` }]);
}

function recordOut(line: string) {
  const id = rows().length;
  rows.set([...rows(), { id, text: `out ${line}` }]);
}

function respond(frame: Frame) {
  queueMicrotask(() => {
    const frame2 = frame;
    if (frame2.cmd === "cancel_request" && hung) {
      // The real server's cancelled command answers with this error, which
      // is what the dialog's "Clone cancelled" reads.
      const id = hung.id;
      queueMicrotask(() => {
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id,
            ok: false,
            error: { kind: "cancelled", message: "cancelled" },
          }),
        });
      });
      hung = null;
    }
    const answer = answers[frame2.cmd ?? ""];
    if (!answer) {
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
    if (answer.hang) {
      hung = frame2;
      return;
    }
    if (frame2.args && typeof (frame2.args as { onOutput?: { $channel?: number } }).onOutput?.$channel === "number") {
      const channelId = (frame2.args.onOutput as { $channel: number }).$channel;
      for (const line of answer.lines ?? []) {
        queueMicrotask(() =>
          socket.onmessage?.({ data: JSON.stringify({ type: "channel", id: channelId, data: line }) }),
        );
      }
      queueMicrotask(() => socket.onmessage?.({ data: JSON.stringify({ type: "channelEnd", id: channelId }) }));
    }
    socket.onmessage?.({
      data: JSON.stringify({
        type: "response",
        id: frame2.id,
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
{
  const inner = socket.onmessage;
  socket.onmessage = (event: { data: string }) => {
    try {
      const message = JSON.parse(event.data) as { type?: string; data?: unknown };
      if (message.type === "channel" && typeof message.data === "string") recordOut(message.data);
    } catch {
      // Not JSON; the handler below decides what it is.
    }
    inner?.(event);
  };
}

registerCloneActions();
registerCodeActions();
// The scripted picker: the dialog sees a parent directory chosen for it.
const scripted: string | null = "/work";
setFolderPickerForTests(async () => scripted);

function Harness() {
  return (
    <View class="flex-1 bg-background gap-2 p-2">
      <Button
        accessibilityLabel="Run vcs.clone"
        onPress={() => {
          projectRoot.set("/work/repo");
          void runAction("vcs.clone");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">clone</Text>
      </Button>
      <Button
        accessibilityLabel="Run vcs.cloneProject"
        onPress={() => {
          projectRoot.set("/work/repo");
          void runAction("vcs.cloneProject");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">cloneProject</Text>
      </Button>
      <Button
        accessibilityLabel="Ready the gh account"
        onPress={() => {
          answers.gh_account_repos = {
            data: {
              kind: "ready",
              login: "me",
              repos: [{ nameWithOwner: "me/app", cloneUrl: "https://github.com/me/app.git" }],
            },
          };
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">ghready</Text>
      </Button>
      <Button
        accessibilityLabel="Run vcs.clone with an svn URL"
        onPress={() => {
          projectRoot.set("/work/repo");
          void runAction("vcs.clone", "svn://svn.example.org/repo/trunk");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">svn</Text>
      </Button>
      <Button
        accessibilityLabel="Fail the clone"
        onPress={() => {
          projectRoot.set("/work/repo");
          answers.vcs_clone = { data: null, error: { kind: "git", message: "repository not found" } };
          void runAction("vcs.clone");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">fail</Text>
      </Button>
      <Button
        accessibilityLabel="Hang the clone"
        onPress={() => {
          projectRoot.set("/work/repo");
          answers.vcs_clone = { data: null, lines: [], hang: true };
          void runAction("vcs.clone");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">hang</Text>
      </Button>
      <Each of={rows()} key={(row: { id: number; text: string }) => row.id}>
        {(row: () => { id: number; text: string }) => <Text testID={`sent-${row().id}`}>{row().text}</Text>}
      </Each>
      <CloneDialogs />
    </View>
  );
}

mount(Harness);
