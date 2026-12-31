/**
 * The Run panel reads its configuration list only once the connection is up.
 *
 * The window draws its islands before `connect` resolves, so this panel can
 * mount with no socket: its first `run_configs` then answers `unavailable`, and
 * the panel kept that error for good while the status bar said connected.
 */
import { expect, test } from "nsh/test";
import { connect } from "../platform/ipc";
import { canLoadConfigs, configs, reloadConfigs } from "./run";

type WireFrame = { type: string; id?: number; cmd?: string };

const calls: string[] = [];

const socket = {
  onopen: null as ((event: unknown) => void) | null,
  onmessage: null as ((event: { data: string }) => void) | null,
  onerror: null as ((event: unknown) => void) | null,
  onclose: null as ((event: unknown) => void) | null,
  send(raw: string) {
    const frame = JSON.parse(raw) as WireFrame;
    if (frame.type === "hello") {
      socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
      return;
    }
    if (frame.type !== "invoke" || !frame.cmd) return;
    calls.push(frame.cmd);
    const data =
      frame.cmd === "run_configs"
        ? [{ id: "cargo:run", name: "cargo run inventory", kind: "cargo", command: "cargo", args: ["run"] }]
        : null;
    socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
  },
  close() {},
};

test("the panel reads run_configs only with a socket under it", () => {
  // `connect` sets `status()` to connecting first and connected only on the
  // server's ready, so the panel's effect must not read before that.
  expect(canLoadConfigs("connected")).toBe(true);
  expect(canLoadConfigs("idle")).toBe(false);
  expect(canLoadConfigs("connecting")).toBe(false);
  expect(canLoadConfigs("reconnecting")).toBe(false);
  expect(canLoadConfigs("superseded")).toBe(false);
});

test("the configurations reach the panel's list", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  globals.WebSocket = class {
    constructor() {
      queueMicrotask(() => socket.onopen?.({}));
      return socket;
    }
  };
  calls.length = 0;
  await connect("main");
  await reloadConfigs();
  globals.WebSocket = realSocket;
  expect(calls).toContain("run_configs");
  expect(configs().map((c) => c.name)).toEqual(["cargo run inventory"]);
});
