/**
 * The Terminal tool window: one PTY session per panel instance, spawned for the
 * project root on mount and killed on unmount. The emulator is `nsh/base`'s
 * `Terminal`; this panel only feeds it: backend output through its ref,
 * keystrokes back through `term_write`.
 *
 * `term_spawn` streams its output through a channel argument, which the wire
 * protocol carries as `{ "$channel": id }`, the values arriving as
 * `{ type: "channel", id, data }` frames on the connection that sent the
 * command. The shell's `platform/ipc` socket is private to it, so the panel
 * opens its own connection to the same backend (window "terminal-panel"; the
 * server seeds it with its default project) and routes the frames below.
 */
import process from "process";
import { cleanup, effect, signal, Text, View } from "nsh";
import { Terminal, type TerminalRef } from "nsh/base";
import { font, metrics } from "../ui/metrics";
import type { Panel } from "./types";

type IdeError = { kind: string; message: string };
type Result<T> = { status: "ok"; data: T } | { status: "error"; error: IdeError };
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

const pending = new Map<number, (value: Result<unknown>) => void>();
const channels = new Map<number, (data: unknown) => void>();

function receive(socket: WebSocket) {
  socket.onmessage = (event) => {
    const raw = typeof event.data === "string" ? event.data : "";
    let message: { type?: string; id?: number; ok?: boolean; data?: unknown; error?: IdeError };
    try {
      message = JSON.parse(raw);
    } catch {
      return;
    }
    if (message.type === "channel" && typeof message.id === "number") {
      channels.get(message.id)?.(message.data);
      return;
    }
    if (message.type === "response" && typeof message.id === "number") {
      pending.get(message.id)?.(
        message.ok
          ? { status: "ok", data: message.data }
          : { status: "error", error: message.error ?? { kind: "internal", message: "no error body" } },
      );
      pending.delete(message.id);
    }
  };
}

let nextId = 1;

/** Runs one command on the panel's own connection; the server answers on it. */
function invoke<T>(cmd: string, args: unknown, socket: WebSocket): Promise<Result<T>> {
  const id = nextId++;
  return new Promise((resolve) => {
    pending.set(id, resolve as (value: Result<unknown>) => void);
    socket.send(JSON.stringify({ type: "invoke", id, cmd, args }));
  });
}

let nextChannelId = 1;

/** Sends a command whose `onOutput` argument is a channel, routing its frames to `onFrame`. */
function invokeStreamed<T>(
  cmd: string,
  args: Record<string, unknown>,
  socket: WebSocket,
  onFrame: (data: unknown) => void,
): Promise<Result<T>> {
  const id = nextChannelId++;
  channels.set(id, onFrame);
  const promise = invoke<T>(cmd, { ...args, onOutput: { $channel: id } }, socket);
  void promise.then(() => channels.delete(id));
  return promise;
}

function serverEndpoint(): string {
  const host = (globalThis as { host?: { params?: { server?: string; token?: string } } }).host;
  const env: Record<string, string> = process.env ?? {};
  const server = host?.params?.server ?? env.OPENIDEA_SERVER ?? "http://127.0.0.1:8931";
  const token = host?.params?.token ?? env.OPENIDEA_TOKEN;
  const query = token ? `?token=${encodeURIComponent(token)}` : "";
  return server.replace(/^http/, "ws").replace(/\/$/, "") + "/api/ws" + query;
}

async function connectPanel(): Promise<WebSocket> {
  const socket = new WebSocket(serverEndpoint());
  await new Promise<void>((resolve, reject) => {
    socket.onopen = () => resolve();
    socket.onerror = (event) => reject(new Error(event.message || "socket error"));
  });
  socket.send(JSON.stringify({ type: "hello", window: "terminal-panel" }));
  receive(socket);
  return socket;
}

function TerminalPanel() {
  const failure = signal("");
  const info = signal<TerminalInfo | null>(null);
  const cwd = signal("");

  let termRef: TerminalRef | null = null;
  let sessionId: number | null = null;
  let socket: WebSocket | null = null;

  async function spawn() {
    try {
      socket = await connectPanel();
    } catch (e) {
      failure.set(e instanceof Error ? e.message : String(e));
      return;
    }
    const project = await invoke<ProjectInfo>("project_current", {}, socket);
    if (project.status === "error") {
      failure.set(project.error.message);
      return;
    }
    const dir = project.data?.root ?? "";
    cwd.set(dir);
    const options: TerminalOptions = { cwd: dir, shell: null, args: [], env: {}, cols: 80, rows: 24 };
    const result = await invokeStreamed<TerminalInfo>("term_spawn", { options }, socket, (data) => {
      if (typeof data === "string") termRef?.write(data);
    });
    if (result.status === "error") {
      failure.set(result.error.message);
      return;
    }
    sessionId = result.data.id;
    info.set(result.data);
  }

  function close() {
    if (sessionId !== null) {
      const id = sessionId;
      sessionId = null;
      if (socket) void invoke("term_kill", { id }, socket);
    }
    socket?.close();
    socket = null;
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
            if (sessionId !== null && socket) void invoke("term_write", { id: sessionId, data: event.data }, socket);
          }}
          onResize={(event) => {
            if (sessionId !== null && socket)
              void invoke("term_resize", { id: sessionId, cols: event.cols, rows: event.rows }, socket);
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
