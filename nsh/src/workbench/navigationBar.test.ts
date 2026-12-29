/**
 * The View > Appearance > Navigation Bar picker: the three positions the
 * reference's `appearanceRuntime.ts` registers, each proven registered with
 * its title, each writing the `appearance.navigationBar` leaf through the
 * settings path, and the workbench drawing the file path chain where the
 * position puts it: the status item, the top row, or nowhere.
 *
 * The settings cases run against a scripted settings tree, as `view.test.tsx`
 * wires one: `settings_get_global` answers it, `settings_set` applies the
 * write, and the drawing case runs the workbench through `navigationBarHarness`
 * for the same reason the appearance cases walk `appearanceHarness.tsx`.
 */
import { expect, open, test } from "nsh/test";
import { getAction, runAction } from "../platform/actions";
import { clearNotifications, notifications } from "../platform/notifications";
import { navigationBarPosition, refreshNavigationBar, setNavigationBarPosition } from "../workbench/navigationBar";
import { registerNavigationBarActions } from "../actions/navigationBar";
import { setCaret, setStatusDocument, statusItems, statusText } from "../workbench/statusBar";
import { focusedIndex, openDocuments } from "../editor/tabs";

/**
 * A scripted settings tree: `settings_get_global` answers it, `settings_set`
 * applies a written leaf, and each write lands in `writes` for the assertions.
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

/** Sets the open document to one file, as the editor does when it opens it. */
function openAFile() {
  openDocuments.set([
    { id: 7, path: "/p/a.rs", text: "fn main() {}", version: 1, language: "rust", dirty: false, readOnly: false },
  ]);
  focusedIndex.set(0);
  setStatusDocument(null);
  setCaret({ line: 0, col: 0, selected: 0 });
}

test("the position defaults to statusBar and reads a written leaf", async () => {
  await ensureWire();
  writes.length = 0;
  tree = {};
  await refreshNavigationBar();
  expect(navigationBarPosition()).toBe("statusBar");
  tree = { appearance: { navigationBar: "top" } };
  await refreshNavigationBar();
  expect(navigationBarPosition()).toBe("top");
});

test("registers the three ids with the reference's titles", async () => {
  await ensureWire();
  const undo = registerNavigationBarActions();
  const titles: Record<string, string> = {
    "view.navigationBarTop": "Top",
    "view.navigationBarStatusBar": "Status Bar",
    "view.navigationBarHidden": "Don't Show",
  };
  for (const [id, title] of Object.entries(titles)) {
    expect(getAction(id)?.id).toBe(id);
    expect(getAction(id)?.title).toBe(title);
  }
  undo();
  for (const id of Object.keys(titles)) expect(getAction(id)).toBeUndefined();
});

test("selecting top writes the leaf with the position's JSON string", async () => {
  await ensureWire();
  writes.length = 0;
  tree = {};
  await refreshNavigationBar();
  const undo = registerNavigationBarActions();
  await runAction("view.navigationBarTop");
  expect(writes).toEqual([{ key: "appearance.navigationBar", value: '"top"' }]);
  expect(navigationBarPosition()).toBe("top");
  await runAction("view.navigationBarHidden");
  expect(writes[1]).toEqual({ key: "appearance.navigationBar", value: '"hidden"' });
  expect(navigationBarPosition()).toBe("hidden");
  undo();
});

test("a refused write restores the previous position and does not throw", async () => {
  await ensureWire();
  refuseWrites = true;
  clearNotifications();
  const before = navigationBarPosition();
  const wrote = await setNavigationBarPosition(before === "top" ? "statusBar" : "top");
  expect(wrote).toBe(false);
  expect(navigationBarPosition()).toBe(before);
  expect(notifications().some((n) => n.text === "the store refused the write")).toBe(true);
  refuseWrites = false;
});

test("the chain is drawn per the position: status item, top row, or nowhere", async () => {
  await ensureWire();
  openAFile();
  const statusItem = () => statusItems("left")().find((entry) => entry.id === "editor.breadcrumbs");
  expect(statusItem()).toBeDefined();

  // statusBar: the item shows the chain, and no top row is drawn.
  tree = {};
  await refreshNavigationBar();
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  expect(statusText(statusItem()!)).toContain("a.rs");

  // hidden: the item shows nothing either.
  tree = { appearance: { navigationBar: "hidden" } };
  await refreshNavigationBar();
  expect(statusText(statusItem()!)).toBe("");

  tree = { appearance: { navigationBar: "statusBar" } };
  await refreshNavigationBar();
  expect(statusText(statusItem()!)).toContain("a.rs");
});

test("the workbench draws the top row only for the top position", async () => {
  const app = await open("../../navigationBarHarness.tsx", { width: 1000, height: 600 });
  await app.waitFor("id:harness-ready");
  await app.waitFor("id:statusbar");

  // Default statusBar: no top row, the chain sits in the status bar.
  await app.waitUntil(() => !app.shows("id:navigationbar"));
  await app.press("label:Nav Top");
  await app.waitUntil(() => app.shows("id:navigationbar"));
  await app.press("label:Nav Hidden");
  await app.waitUntil(() => !app.shows("id:navigationbar"));
  await app.press("label:Nav Status Bar");
  await app.waitUntil(() => !app.shows("id:navigationbar"));
});
