/**
 * The three menu ids this lane registers, ported from the reference's
 * `app.quit` (its close guard runs desktop-only, and `Application.quit` is
 * the nsh form), `window.toggleFullScreen` and `file.togglePowerSave`: each
 * proven registered with the reference's title, the power-save toggle proven
 * writing `general.powerSaveMode` through `settings_set`, and the off-desktop
 * paths proven honest (a notification, not a silent no-op).
 */
import { expect, test } from "nsh/test";
import { getAction, runAction } from "../platform/actions";
import { clearNotifications, notifications } from "../platform/notifications";
import { registerAppWindowActions, powerSaveMode } from "./appWindow";

test("registers the three ids with the reference's titles", () => {
  const undo = registerAppWindowActions();
  const titles: Record<string, string> = {
    "app.quit": "Quit OpenIDEA",
    "window.toggleFullScreen": "Toggle Full Screen",
    "file.togglePowerSave": "Power Save Mode",
  };
  for (const [id, title] of Object.entries(titles)) {
    expect(getAction(id)?.id).toBe(id);
    expect(getAction(id)?.title).toBe(title);
  }
  undo();
  for (const id of Object.keys(titles)) expect(getAction(id)).toBeUndefined();
});

/**
 * A scripted settings tree, as `view.test.tsx` drives the wire: the fake
 * socket answers `settings_get_global` and takes `settings_set`, so the
 * toggle walks the same write path the app walks.
 */
let tree: Record<string, unknown> = {};
const writes: Array<{ key: string; value: string }> = [];
let wired = false;

/** Whether the fake store refuses the next `settings_set`, for the failure case. */
let refuseWrites = false;

function fakeSettingsSocket() {
  const socket = {
    onopen: null as ((event: unknown) => void) | null,
    onmessage: null as ((event: { data: string }) => void) | null,
    onerror: null,
    onclose: null,
    send(raw: string) {
      const frame = JSON.parse(raw) as { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };
      if (frame.type === "hello") {
        socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
        return;
      }
      if (frame.type !== "invoke" || !frame.cmd) return;
      const ok = !(frame.cmd === "settings_set" && refuseWrites);
      if (ok && frame.cmd === "settings_set") {
        writes.push({ key: String(frame.args?.key), value: String(frame.args?.value) });
        const [group, leaf] = String(frame.args?.key).split(".");
        tree = {
          ...tree,
          [group]: { ...((tree[group] as object) ?? {}), [leaf]: JSON.parse(String(frame.args?.value)) },
        };
      }
      const data = ok && (frame.cmd === "settings_get_global" || frame.cmd === "settings_set") ? { ...tree } : null;
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok,
          data,
          error: ok ? undefined : { kind: "settings", message: "the store refused the write" },
        }),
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
}

async function ensureWire() {
  if (wired) return;
  fakeSettingsSocket();
  const { connect } = await import("../platform/ipc");
  await connect("main");
  wired = true;
}

test("Power Save Mode toggles its leaf through settings_set", async () => {
  await ensureWire();
  writes.length = 0;
  tree = {};
  const undo = registerAppWindowActions();
  await runAction("file.togglePowerSave");
  expect(writes).toEqual([{ key: "general.powerSaveMode", value: "true" }]);
  // Read through the accessor, never a value captured at mount.
  expect(powerSaveMode()).toBe(true);
  await runAction("file.togglePowerSave");
  expect(writes[1]).toEqual({ key: "general.powerSaveMode", value: "false" });
  expect(powerSaveMode()).toBe(false);
  undo();
});

test("a refused Power Save write rolls the mode back and reports it", async () => {
  await ensureWire();
  refuseWrites = true;
  clearNotifications();
  const undo = registerAppWindowActions();
  const before = powerSaveMode();
  await runAction("file.togglePowerSave");
  expect(powerSaveMode()).toBe(before);
  expect(notifications().some((n) => n.text === "the store refused the write")).toBe(true);
  refuseWrites = false;
  undo();
});

test("Toggle Full Screen reports honestly off the desktops", async () => {
  const undo = registerAppWindowActions();
  clearNotifications();
  await runAction("window.toggleFullScreen");
  // The test engine is off the desktops, so the window has no mode to read:
  // the action says so instead of silently doing nothing.
  expect(notifications()[0]?.text).toBe("Full screen needs the desktop app");
  undo();
});

test("Quit runs without an error on a surface where it does nothing", async () => {
  const undo = registerAppWindowActions();
  clearNotifications();
  await runAction("app.quit");
  expect(notifications()).toEqual([]);
  undo();
});
