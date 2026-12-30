/**
 * The title bar's run combo reads a real configuration name at boot, not the
 * reference's "Current File" fallback, on a project that has a detected one.
 *
 * The reference loads the list when the run feature activates
 * (`if (hasProject()) void loadConfigs()`, src/features/run/index.ts:1795), so
 * its title bar shows `cargo run inventory` on the rust-app fixture. This port
 * only read `run_configs` when the Run panel mounted, and Run is an onUse
 * window: the combo stayed on the fallback until the user opened Run.
 */
import { expect, test } from "nsh/test";
import { connect } from "../platform/ipc";
import { configs } from "../panels/run";
import { projectRoot } from "../panels/projectRoot";
import { configLabel, currentFileMode, installRunConfigs } from "./runWidget";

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

test("a project open on a connected socket fills the combo with its detected configuration", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  globals.WebSocket = class {
    constructor() {
      queueMicrotask(() => socket.onopen?.({}));
      return socket;
    }
  };
  calls.length = 0;
  configs.set([]);
  projectRoot.set(null);
  installRunConfigs();
  await connect("main");
  // No project yet: the install effect stays still, as the reference's
  // `hasProject()` guard does.
  expect(calls).not.toContain("run_configs");
  expect(configLabel()).toBe("Current File");
  expect(currentFileMode()).toBe(true);
  projectRoot.set("/fixture");
  await Promise.resolve();
  await Promise.resolve();
  globals.WebSocket = realSocket;
  expect(calls.filter((c) => c === "run_configs").length).toBe(1);
  expect(configLabel()).toBe("cargo run inventory");
  // The hammer and the Run and Debug labels follow, so the widget is out of
  // the reference's Current File state.
  expect(currentFileMode()).toBe(false);
  projectRoot.set(null);
});
