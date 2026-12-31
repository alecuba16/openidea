/**
 * Test-only entry for `src/ui/svnDialog.test.tsx`: the svn dialogs against a
 * scripted backend over a fake WebSocket, so the four `svn.*` actions are
 * proven to send the wire's own argument names and to draw the reference's
 * own dialog rows. The open document is planted through the editor's tab
 * state, which is what `svnTargetPath` reads. Every command the fake answers
 * is echoed on screen as `cmd <name> <json>`, because the headless engine
 * runs this harness in its own world and the test can only read what it shows.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { appendAndFocus } from "./src/editor/tabs";
import { registerCodeActions } from "./src/actions/code";
import { runAction } from "./src/platform/actions";
import { SvnDialogs, setExportDestinationPicker } from "./src/ui/svnDialog";
import { projectRoot } from "./src/panels/projectRoot";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const answers: Record<string, { data?: unknown; error?: { kind: string; message: string }; lines?: string[] }> = {
  svn_lock: {},
  svn_unlock: {},
  svn_relocate: {},
  svn_switch_url: { data: 7 },
  svn_branch_layout: {
    data: {
      currentUrl: "https://svn.example.org/repo/trunk",
      repositoryRoot: "https://svn.example.org/repo",
      trunkUrl: "https://svn.example.org/repo/trunk",
      branchLocations: ["https://svn.example.org/repo/branches"],
      branches: [
        { name: "feat", url: "https://svn.example.org/repo/branches/feat", kind: "branch", revision: 5, timeMs: 0 },
      ],
    },
  },
  // The panels that mount with the dialogs ask these at boot; the fake
  // answers what they need, so no unhandled rejection kills the engine.
  lsp_servers: { data: [] },
  fs_read_dir: { data: [] },
  svn_repository_info: {
    data: {
      url: "https://svn.example.org/repo",
      rootUrl: "https://svn.example.org/repo",
      uuid: "u",
      revision: 4,
      depth: "infinity",
      format: null,
    },
  },
  svn_update_options: {
    data: { revision: 5, updated: 2, added: 0, deleted: 0, merged: 1, conflicted: 0, output: [] },
    lines: ["Updating '.':", "At revision 5."],
  },
  svn_export: {
    data: null,
    lines: ["Exported revision 7.", "Export completed."],
  },
};

/** What each command was sent with, drawn as `cmd <name> <args>` rows. */
const rows = signal<{ id: number; text: string }[]>([]);
// Only the svn commands are echoed: in the headless engine each echoed row
// re-runs the status bar's effect, which asks `lsp_servers` again, whose echo
// would add another row and spin until the engine's JS budget dies. The boot
// commands are answered but not drawn, so the cycle never starts.
function record(cmd: string | undefined, args: Record<string, unknown> | undefined) {
  if (!cmd?.startsWith("svn_")) return;
  const id = rows().length;
  rows.set([...rows(), { id, text: `cmd ${cmd} ${JSON.stringify(args ?? {})}` }]);
}

/** A delivered stream line, drawn as `out <line>`: the dialog closes on
 * success as the reference's does, so the log inside it is not what a test
 * can read; the echo proves the lines crossed the channel. */
function recordOut(line: string) {
  const id = rows().length;
  rows.set([...rows(), { id, text: `out ${line}` }]);
}

function respond(frame: Frame) {
  // A real socket never answers inside `send`; the synchronous answer
  // re-enters the awaiting effects within the same tick and the engine
  // spins until its JS budget dies, so every frame goes out on a microtask.
  queueMicrotask(() => {
    const frame2 = frame;
    const cmd = frame2.cmd ?? "";
    let answer = answers[cmd];
    // The export wire's own refusal: a source the svn command would reject
    // fails honestly, so the failure row the dialog reports is scripted.
    if (cmd === "svn_export" && String(frame2.args?.source ?? "").includes("/missing")) {
      answer = { error: { kind: "failed", message: "svn export failed: repository not found" } };
    }
    // An unknown command is refused: answering `data: null` with `ok: true`
    // crashes the consumers that dereference the answer (the project tree's
    // `sortEntries`, the status bar's `summarize`) and takes the engine down.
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
// `connect` constructs the socket, so the fake stands in as the constructor.
function FakeSocket() {
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}
globals.WebSocket = FakeSocket;
void connect("main");
// The channel frames the fake delivers are echoed too: `connect` owns
// `onmessage`, so the echo wraps the handler it installed.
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

registerCodeActions();
// The export dialog's destination picker is `pickFolder` by default; the
// harness scripts the pick instead of driving the folder browser on screen.
setExportDestinationPicker(() => Promise.resolve("/work/exports"));
appendAndFocus({
  id: 1,
  path: "/work/repo/src/main.rs",
  text: "",
  version: 1,
  language: "rust",
  dirty: false,
  readOnly: false,
});

// `projectRoot` is set by the buttons, not here: setting it at module scope
// wakes the project panel's load effect before the fake socket can answer
// its `fs_read_dir`, and the engine never paints.
function Harness() {
  return (
    <View class="flex-1 bg-background gap-2 p-2">
      <Button
        accessibilityLabel="Run svn.lock"
        onPress={() => {
          projectRoot.set("/work/repo");
          void runAction("svn.lock");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">lock</Text>
      </Button>
      <Button
        accessibilityLabel="Run svn.unlock"
        onPress={() => {
          projectRoot.set("/work/repo");
          void runAction("svn.unlock");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">unlock</Text>
      </Button>
      <Button
        accessibilityLabel="Run svn.relocate"
        onPress={() => {
          projectRoot.set("/work/repo");
          void runAction("svn.relocate");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">relocate</Text>
      </Button>
      <Button
        accessibilityLabel="Run svn.updateOptions"
        onPress={() => {
          projectRoot.set("/work/repo");
          void runAction("svn.updateOptions");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">update</Text>
      </Button>
      <Button
        accessibilityLabel="Run svn.switchUrl"
        onPress={() => {
          projectRoot.set("/work/repo");
          void runAction("svn.switchUrl");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">switch</Text>
      </Button>
      <Button
        accessibilityLabel="Run svn.export"
        onPress={() => {
          projectRoot.set("/work/repo");
          void runAction("svn.export");
        }}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">export</Text>
      </Button>
      <Each of={rows()} key={(row: { id: number; text: string }) => row.id}>
        {(row: () => { id: number; text: string }) => <Text testID={`sent-${row().id}`}>{row().text}</Text>}
      </Each>
      <SvnDialogs />
    </View>
  );
}

mount(Harness);
