/**
 * The backend connection: speaks `openidea-server`'s `api/ws` protocol over nsh's
 * native `WebSocket`. The Tauri app reaches the same backend through
 * `window.__TAURI_INTERNALS__`; this client talks to the wire protocol directly,
 * so it runs on QuickJS with no DOM.
 *
 * Wire shape (see crates/ide-host/src/web_server):
 *   -> { type: "hello", window }
 *   <- { type: "ready", window, instance, server }
 *   -> { type: "invoke", id, cmd, args }
 *   <- { type: "response", id, ok, data | error }
 *   <- { type: "event", window, event }
 *   <- { type: "channel", id, data }        streaming argument
 *   <- { type: "channelEnd", id }
 *   <- { type: "superseded" }               another tab took this window
 */
import process from "process";
import { platform, signal } from "nsh";

export type IdeError = { kind: string; message: string; data?: unknown };

/** A command result, matching `bindings.ts`' `{status, data | error}`. */
export type Result<T> = { status: "ok"; data: T } | { status: "error"; error: IdeError };

export type ConnectionStatus = "idle" | "connecting" | "connected" | "reconnecting" | "superseded";

export const status = signal<ConnectionStatus>("idle");
export const serverHome = signal("");
export const serverOs = signal("");

type Pending = {
  resolve: (value: Result<unknown>) => void;
  /** Channel ids this command opened, so a failed command can close them. */
  channels: number[];
};

let socket: WebSocket | null = null;
let nextId = 1;
/** Reconnect attempts since the last successful hello. */
let retries = 0;
/** Enough for a server restart; a dead backend is not chased forever. */
const RECONNECT_LIMIT = 8;

/**
 * An id for a cancellable request.
 *
 * The server tracks running requests in one map keyed by id
 * (`ide-host/src/requests.rs`), and `begin` cancels whatever already holds that
 * id. A panel counting from 1 on its own would therefore cancel another panel's
 * request the moment two ids matched, so every request id comes from here.
 */
export function nextRequestId(): number {
  return nextId++;
}
const pending = new Map<number, Pending>();
/**
 * Channel receivers by channel id, outside `pending` on purpose: a command may
 * answer before it finishes streaming (`run_start` returns the session, then
 * keeps sending its output), so the receiver must outlive the response and end
 * only when the server says `channelEnd`.
 */
const channels = new Map<number, (value: unknown) => void>();
const handlers = new Map<string, Set<(event: unknown) => void>>();

/**
 * The server this client talks to, and its sign-in token.
 *
 * The token comes from `host.params.token` when a host launches the app, else
 * from `OPENIDEA_TOKEN` in the environment (what `scripts/start-web.sh` and
 * `openidea-server --web` print), so a local launch needs no wiring:
 *   OPENIDEA_TOKEN=… nsh run . --target macos
 * The server address too: `host.params.server`, else `OPENIDEA_SERVER`.
 *
 * On the web the server is the page's own origin: `openidea-server --web`
 * serves this bundle and its `api/ws` from one port, so a bundle moved to
 * another port or host follows it instead of reaching for a fixed dev port.
 * The token for that case is the `?token=` the server prints on start-up.
 *
 * A packaged app starts its own server (`./boot.ts`), which wins over the two
 * above: that server is on an ephemeral port this launch picked.
 */
function params(): { server?: string; token?: string } {
  if (bundled) return bundled;
  const host = (globalThis as { host?: { params?: { server?: string; token?: string } } }).host;
  const env: Record<string, string> = process.env ?? {};
  return {
    server: host?.params?.server ?? env.OPENIDEA_SERVER ?? webOrigin(),
    token: host?.params?.token ?? env.OPENIDEA_TOKEN ?? webToken(),
  };
}

/** The server a packaged app started itself, and the token it gave it. */
let bundled: { server: string; token: string } | null = null;

/** Points the client at the server this app started. */
export function setBundledServer(server: string, token: string) {
  bundled = { server, token };
}

/** Whether something named the server to use, so the app starts none itself. */
export function namedServer(): boolean {
  const host = (globalThis as { host?: { params?: { server?: string } } }).host;
  const env: Record<string, string> = process.env ?? {};
  return Boolean(host?.params?.server ?? env.OPENIDEA_SERVER ?? webOrigin());
}

function webOrigin(): string | undefined {
  if (platform.os !== "web") return undefined;
  // The app runs in a sandboxed `about:blank` iframe, whose own `location` is an
  // opaque origin that reads as the string "null". `document.baseURI` is
  // inherited from the page that embedded it, so it still names the server.
  const doc = (globalThis as { document?: { baseURI?: string } }).document;
  if (doc?.baseURI) {
    try {
      return new URL(doc.baseURI).origin;
    } catch {
      // fall through to the fixed port below
    }
  }
  return undefined;
}

/** The `?token=` the server prints, read from the page's own URL. */
function webToken(): string | undefined {
  if (platform.os !== "web") return undefined;
  const doc = (globalThis as { document?: { baseURI?: string } }).document;
  if (!doc?.baseURI) return undefined;
  try {
    return new URL(doc.baseURI).searchParams.get("token") ?? undefined;
  } catch {
    return undefined;
  }
}

function endpoint(): string {
  const { server, token } = params();
  const base = server ?? "http://127.0.0.1:8931";
  const query = token ? `?token=${encodeURIComponent(token)}` : "";
  return base.replace(/^http/, "ws").replace(/\/$/, "") + "/api/ws" + query;
}

export function onEvent(type: string, handler: (event: unknown) => void): () => void {
  let set = handlers.get(type);
  if (!set) handlers.set(type, (set = new Set()));
  set.add(handler);
  return () => set?.delete(handler);
}

function dispatch(event: { type?: string }) {
  const name = event.type ?? "*";
  handlers.get(name)?.forEach((h) => h(event));
  handlers.get("*")?.forEach((h) => h(event));
}

function settled(id: number, result: Result<unknown>) {
  const entry = pending.get(id);
  if (!entry) return;
  pending.delete(id);
  entry.resolve(result);
}

function receive(raw: string) {
  let message: {
    type: string;
    id?: number;
    ok?: boolean;
    data?: unknown;
    error?: IdeError;
    event?: { type?: string };
    window?: string;
  };
  try {
    message = JSON.parse(raw);
  } catch {
    return;
  }
  switch (message.type) {
    case "ready":
      status.set("connected");
      break;
    case "response":
      if (typeof message.id === "number") {
        settled(
          message.id,
          message.ok
            ? { status: "ok", data: message.data }
            : { status: "error", error: message.error ?? { kind: "internal", message: "no error body" } },
        );
      }
      break;
    case "channel": {
      if (typeof message.id !== "number") break;
      channels.get(message.id)?.(message.data);
      break;
    }
    case "channelEnd":
      if (typeof message.id === "number") channels.delete(message.id);
      break;
    case "event":
      if (message.event) dispatch(message.event);
      break;
    case "superseded":
      status.set("superseded");
      break;
  }
}

/** Opens the socket; commands wait for `ready`. */
export function connect(windowLabel = "main"): Promise<void> {
  if (socket) return Promise.resolve();
  status.set("connecting");
  const ws = new WebSocket(endpoint());
  socket = ws;
  return new Promise((resolve, reject) => {
    const greeted = () => {
      ws.send(JSON.stringify({ type: "hello", window: windowLabel }));
      retries = 0;
      resolve();
    };
    ws.onopen = greeted;
    ws.onmessage = (e) => {
      const data = typeof e.data === "string" ? e.data : "";
      receive(data);
    };
    ws.onerror = (e) => {
      status.set("reconnecting");
      reject(new Error(e.message || "socket error"));
    };
    ws.onclose = () => {
      socket = null;
      if (status() === "superseded") return;
      status.set("reconnecting");
      scheduleReconnect(windowLabel);
    };
  });
}

/**
 * Reconnects after the socket drops.
 *
 * A server restart or a sleeping laptop used to leave the app connected to
 * nothing until a reload: every command answered `unavailable` while the status
 * said `reconnecting` and nothing retried. The delay doubles up to 8s and stops
 * after `RECONNECT_LIMIT` tries; panels that follow `status()` refetch when it
 * turns `connected` again.
 */
function scheduleReconnect(windowLabel: string) {
  if (retries >= RECONNECT_LIMIT) return;
  const delay = Math.min(500 * 2 ** retries, 8000);
  retries += 1;
  setTimeout(() => {
    if (socket || status() === "superseded") return;
    void connect(windowLabel).catch(() => {
      // `connect` already reported `reconnecting`; the next attempt follows from
      // the close handler, so a failure here needs no handling of its own.
    });
  }, delay);
}

/** Runs one backend command, as `bindings.ts`' `commands.*` do. */
export function invoke<T>(cmd: string, args: unknown = {}): Promise<Result<T>> {
  const ws = socket;
  if (!ws) {
    return Promise.resolve({
      status: "error",
      error: { kind: "unavailable", message: "not connected to openidea-server" },
    } as Result<T>);
  }
  const id = nextId++;
  return new Promise((resolve) => {
    pending.set(id, { resolve: resolve as (value: Result<unknown>) => void, channels: [] });
    ws.send(JSON.stringify({ type: "invoke", id, cmd, args }));
  });
}

/**
 * Runs a command whose streaming argument arrives as `channel` frames.
 *
 * A `Channel<T>` parameter is a `{ "$channel": id }` in the args and its values
 * come back as `{ type: "channel", id, data }` on this same connection, so a
 * panel streams over the shared socket instead of opening one of its own: the
 * server seals each window to its first connection and a second socket is both
 * a wasted handshake and a second window the server seeds separately.
 */
export function invokeStream<T>(
  cmd: string,
  args: Record<string, unknown>,
  channelArg: string,
  onData: (value: unknown) => void,
): Promise<Result<T>> {
  const ws = socket;
  if (!ws) {
    return Promise.resolve({
      status: "error",
      error: { kind: "unavailable", message: "not connected to openidea-server" },
    } as Result<T>);
  }
  const id = nextId++;
  const channelId = nextId++;
  channels.set(channelId, onData);
  return new Promise((resolve) => {
    pending.set(id, {
      resolve: ((value: Result<unknown>) => {
        // A failed command sends no `channelEnd`, so drop its receiver here.
        if (value.status === "error") {
          channels.delete(channelId);
          pending.delete(id);
        }
        resolve(value as Result<T>);
      }) as (value: Result<unknown>) => void,
      channels: [channelId],
    });
    ws.send(
      JSON.stringify({
        type: "invoke",
        id,
        cmd,
        args: { ...args, [channelArg]: { $channel: channelId } },
      }),
    );
  });
}

/** Unwraps a result, throwing `IpcError` as the Tauri client does. */
export class IpcError extends Error {
  readonly kind: string;
  constructor(error: IdeError) {
    super(error.message);
    this.name = "IpcError";
    this.kind = error.kind;
  }
}

export async function call<T>(result: Promise<Result<T>>): Promise<T> {
  const r = await result;
  if (r.status === "error") throw new IpcError(r.error);
  return r.data;
}
