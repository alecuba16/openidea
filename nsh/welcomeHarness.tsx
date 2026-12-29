/**
 * Test-only entry for `src/actions/welcome.test.ts`: `welcome.recentProjects`,
 * the wave 25 lane 4 chooser over the recent projects, run against a scripted
 * `openidea-server` socket, so the tests see the wire commands they send.
 *
 * `recent_projects` answers three projects with `/p/current` open (the header
 * of the reference's popup hides the open one), `open_project` answers the
 * switch, and the two toggle buttons drive the empty and refused lists so
 * their honest notifications are readable as `text:` matches.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { runAction } from "./src/platform/actions";
import { connect } from "./src/platform/ipc";
import { registerWelcomeActions } from "./src/actions/welcome";
import { PickDialog } from "./src/ui/pickOne";
import { NotificationStack } from "./src/platform/notifications";
import { projectRoot } from "./src/panels/projectRoot";

registerWelcomeActions();
projectRoot.set("/p/current");

type Project = { path: string; name: string; openedAtMs: number; branch: string | null; missing?: boolean };

const recents: Project[] = [
  { path: "/p/app", name: "app", openedAtMs: 30, branch: "main", missing: false },
  { path: "/p/current", name: "current", openedAtMs: 20, branch: null, missing: false },
  { path: "/p/gone", name: "gone", openedAtMs: 10, branch: null, missing: true },
];

/** What `recent_projects` answers for the next run, as the toggles below set. */
const answer = signal<{ kind: "list" } | { kind: "empty" } | { kind: "refuse" }>({ kind: "list" });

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
    // A real socket never reacts inside `send`: the reply lands on its own turn,
    // so a reactive write here re-enters render while `openProject`'s own
    // signal cascade is still on the stack and the engine stops the loop.
    queueMicrotask(() => wireCalls.set([...wireCalls(), `${frame.cmd}:${JSON.stringify(frame.args ?? {})}`]));
    const state = answer();
    if (frame.cmd === "recent_projects") {
      if (state.kind === "refuse") {
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id: frame.id,
            ok: false,
            error: { kind: "host", message: "the recent list was refused" },
          }),
        });
        return;
      }
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok: true,
          data: state.kind === "empty" ? [] : recents,
        }),
      });
      return;
    }
    if (frame.cmd === "open_project") {
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok: true,
          data: { root: frame.args?.path ?? "", name: null, displayName: null },
        }),
      });
      return;
    }
    // The shell asks the empty-list questions when a root lands (the status
    // bar's servers, the tree's children); empty lists are honest answers.
    const emptyList = ["lsp_servers", "fs_read_dir"].includes(frame.cmd) ? [] : null;
    socket.onmessage?.({
      data: JSON.stringify({ type: "response", id: frame.id, ok: true, data: emptyList }),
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
  const empty = () => answer().kind === "empty";
  const refuse = () => answer().kind === "refuse";
  return (
    <View class="flex-1 bg-background gap-2 p-2">
      <NotificationStack />
      <PickDialog />
      <View class="flex-row gap-2">
        <Button
          accessibilityLabel="Run welcome.recentProjects"
          onPress={() => void runAction("welcome.recentProjects")}
          class="px-2 py-1 rounded-md"
        >
          <Text class="text-[12px] text-fg">recentProjects</Text>
        </Button>
        <Button
          accessibilityLabel="Recents empty"
          onPress={() => answer.set(empty() ? { kind: "list" } : { kind: "empty" })}
          class="px-2 py-1 rounded-md"
        >
          <Text class="text-[12px] text-fg">{empty() ? "list" : "empty"}</Text>
        </Button>
        <Button
          accessibilityLabel="Recents refuse"
          onPress={() => answer.set(refuse() ? { kind: "list" } : { kind: "refuse" })}
          class="px-2 py-1 rounded-md"
        >
          <Text class="text-[12px] text-fg">{refuse() ? "list" : "refuse"}</Text>
        </Button>
      </View>
      <Each of={wireCalls()} key="index">
        {(c: () => string, i: () => number) => <Text testID={`call-${i()}`}>{c()}</Text>}
      </Each>
      <Text testID="welcome-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
