/**
 * The Terminal tool window: one PTY session per panel instance, spawned for the
 * project root on mount and killed on unmount. The emulator is `nsh/base`'s
 * `Terminal`; this panel only feeds it: backend output through its ref,
 * keystrokes back through `term_write`.
 *
 * `term_spawn` streams its output through a channel argument, which the wire
 * protocol carries as `{ "$channel": id }` with values arriving as
 * `{ type: "channel", id, data }` frames. `platform/ipc`'s `invoke` sends raw
 * args, so the channel is opened and watched here, in this file only.
 */
import { cleanup, effect, signal, Text, View } from "nsh";
import { Terminal, type TerminalRef } from "nsh/base";
import { call, invoke, type Result } from "../platform/ipc";
import { font, metrics } from "../ui/metrics";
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
type SourceFolder = { path: string };
type ProjectRoots = { roots: SourceFolder[]; detected: SourceFolder[] };

const nextChannelId = (() => {
  let next = 1;
  return () => next++;
})();

/** Watches the socket for this channel's frames until `stop` is called. */
function onChannel(id: number, onFrame: (data: unknown) => void): () => void {
  const socket = (globalThis as { __nshSocket?: WebSocket }).__nshSocket;
  if (!socket) return () => {};
  const handler = (event: Event) => {
    const data = (event as WebSocketMessageEvent).data;
    const raw = typeof data === "string" ? data : "";
    let message: { type: string; id?: number; data?: unknown };
    try {
      message = JSON.parse(raw);
    } catch {
      return;
    }
    if (message.type === "channel" && message.id === id) onFrame(message.data);
  };
  socket.addEventListener("message", handler);
  return () => socket.removeEventListener("message", handler);
}

/** Runs a streaming command, routing its channel frames to `onFrame`. */
function invokeStreamed<T>(
  cmd: string,
  args: Record<string, unknown>,
  onFrame: (data: unknown) => void,
): Promise<Result<T>> {
  const id = nextChannelId();
  const stop = onChannel(id, onFrame);
  const promise = invoke<T>(cmd, { ...args, onOutput: { $channel: id } });
  void promise.then(() => stop());
  return promise;
}

function TerminalPanel() {
  const error = signal("");
  const info = signal<TerminalInfo | null>(null);
  const cwd = signal("");

  let termRef: TerminalRef | null = null;
  let sessionId: number | null = null;

  async function spawn() {
    const roots = await call(invoke<ProjectRoots>("project_roots"));
    const dir = roots.roots[0]?.path ?? "";
    cwd.set(dir);
    const options: TerminalOptions = { cwd: dir, shell: null, args: [], env: {}, cols: 80, rows: 24 };
    const result = await invokeStreamed<TerminalInfo>("term_spawn", { options }, (data) => {
      if (typeof data === "string") termRef?.write(data);
    });
    if (result.status === "error") {
      error.set(result.error.message);
      return;
    }
    sessionId = result.data.id;
    info.set(result.data);
  }

  function kill() {
    if (sessionId === null) return;
    const id = sessionId;
    sessionId = null;
    void invoke("term_kill", { id });
  }

  effect(() => {
    void spawn();
  });
  cleanup(kill);

  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Text class="text-[12px] font-semibold text-fg">{info()?.title ?? "Terminal"}</Text>
        <Text class="text-[11px] text-fg-secondary">{cwd()}</Text>
      </View>
      <If when={!error()} else={<SpawnFailure message={error()} />}>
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
