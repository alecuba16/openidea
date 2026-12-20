/**
 * The Terminal tool window: one PTY session per panel instance, spawned for the
 * project root on mount and killed on unmount. The emulator is `nsh/base`'s
 * `Terminal`; this panel only feeds it: backend output through its ref,
 * keystrokes back through `term_write`.
 *
 * `term_spawn` streams its output through a channel argument, which the wire
 * protocol carries as `{ "$channel": id }`, the values arriving as
 * `{ type: "channel", id, data }` frames on the connection that sent the
 * command. `platform/ipc`'s `invokeStream` runs it over the shell's own socket,
 * so the panel adds no handshake and no second window on the server.
 */
import { cleanup, effect, signal, Text, View } from "nsh";
import { Terminal, type TerminalRef } from "nsh/base";
import { font, metrics } from "../ui/metrics";
import { call, invoke, invokeStream } from "../platform/ipc";
import type { Panel } from "./types";

type TerminalInfo = { id: number; title: string; pid: number | null };
type TerminalOptions = {
  cwd: string;
  shell: string | null;
  args: string[];
  env: { [key: string]: string };
  cols: number;
  rows: number;
};
type ProjectInfo = { root: string } | null;

/**
 * Where the next session spawns: the project root, or a folder another panel
 * asked the terminal to open on (the project tree's Open in Terminal).
 */
const requestedCwd = signal<string | null>(null);

/** Makes the next spawn (a remount or a not-yet-started one) open at `dir`. */
export function setTerminalCwd(dir: string) {
  requestedCwd.set(dir);
}

function TerminalPanel() {
  const failure = signal("");
  const info = signal<TerminalInfo | null>(null);
  const cwd = signal("");

  let termRef: TerminalRef | null = null;
  let sessionId: number | null = null;
  let closing = false;

  async function spawn() {
    // An explicit folder wins over the project root; it is cleared after use,
    // so the panel's next own remount goes back to the root.
    const wanted = requestedCwd();
    requestedCwd.set(null);
    let dir = "";
    if (wanted) {
      dir = wanted;
    } else {
      try {
        dir = (await call<ProjectInfo>(invoke("project_current")))?.root ?? "";
      } catch (e) {
        failure.set(e instanceof Error ? e.message : String(e));
        return;
      }
    }
    cwd.set(dir);
    const options: TerminalOptions = { cwd: dir, shell: null, args: [], env: {}, cols: 80, rows: 24 };
    const result = await invokeStream<TerminalInfo>("term_spawn", { options }, "onOutput", (data) => {
      if (typeof data === "string") termRef?.write(data);
    });
    if (result.status === "error") {
      failure.set(result.error.message);
      return;
    }
    sessionId = result.data.id;
    info.set(result.data);
    // The panel may have gone while the spawn was in flight: `close` had nothing
    // to kill then, so the shell it just started is killed here instead.
    if (closing) void invoke("term_kill", { id: sessionId });
  }

  function close() {
    closing = true;
    if (sessionId === null) return;
    const id = sessionId;
    sessionId = null;
    void invoke("term_kill", { id });
  }

  effect(() => {
    void spawn();
  });
  cleanup(close);

  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Text class="text-[12px] font-semibold text-fg">{info()?.title ?? "Terminal"}</Text>
        <Text class="text-[11px] text-fg-secondary">{cwd()}</Text>
      </View>
      <If when={!failure()} else={<SpawnFailure message={failure()} />}>
        <Terminal
          ref={(r) => {
            termRef = r;
          }}
          class="flex-1"
          fontSize={font.mono}
          accessibilityLabel="Terminal"
          onData={(event) => {
            if (sessionId !== null) void invoke("term_write", { id: sessionId, data: event.data });
          }}
          onResize={(event) => {
            if (sessionId !== null) void invoke("term_resize", { id: sessionId, cols: event.cols, rows: event.rows });
          }}
        />
      </If>
    </View>
  );
}

function SpawnFailure(props: { message: string }) {
  return (
    <View class="flex-1 p-2">
      <Text class="text-[12px] text-destructive">{props.message}</Text>
    </View>
  );
}

export const panel: Panel = {
  id: "terminal",
  render: () => <TerminalPanel />,
};
