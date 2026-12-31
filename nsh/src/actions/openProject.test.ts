/**
 * `file.openProject` ("Open…") and `workspace.open` ("Open Workspace…"), the
 * wave 26 lane 1 ids: both pick a folder, then switch the window to it through
 * `open_project`.
 *
 * The picker is injected (`registerOpenProjectActions(pick)`), as lane 0's
 * `pickFolder` lands in its own module: the tests script the picker, so this
 * suite runs before that file exists.
 *
 * The wire is a scripted socket, as `deadEnds.test.tsx` drives it: the fake
 * answers `open_project` with the switch, or refuses it, so the tests read the
 * notification the refusal owes the user.
 */
import { expect, test } from "nsh/test";
import { getAction, runAction } from "../platform/actions";
import { registerOpenProjectActions, type FolderPicker } from "./openProject";
import { notifications } from "../platform/notifications";
import { projectRoot } from "../panels/projectRoot";

test("registers both ids with the reference's own titles", () => {
  const undo = registerOpenProjectActions(async () => null);
  expect(getAction("file.openProject")?.title).toBe("Open…");
  expect(getAction("workspace.open")?.title).toBe("Open Workspace…");
  undo();
  expect(getAction("file.openProject")).toBeUndefined();
  expect(getAction("workspace.open")).toBeUndefined();
});

/**
 * A scripted `openidea-server` socket, shared by the wiring tests below:
 * `connect` seals the module to its first socket, so one fake serves all.
 */
const wireCalls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
/** What `open_project` answers for the next call: a switch or a refusal. */
let refuseOpen = false;
let wired = false;

async function ensureWire() {
  if (wired) return;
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
      wireCalls.push({ cmd: frame.cmd, args: frame.args ?? {} });
      if (frame.cmd === "open_project" && refuseOpen) {
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id: frame.id,
            ok: false,
            error: { kind: "host", message: "the folder was refused" },
          }),
        });
        return;
      }
      // The switch the status bar reacts to asks the empty-list questions
      // (its servers, the tree's children); empty lists are honest answers.
      const data = frame.cmd === "open_project" ? { root: frame.args?.path ?? "" } : null;
      if (frame.cmd === "lsp_servers") {
        socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data: [] }) });
        return;
      }
      socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
    },
    close() {},
  };
  const globals = globalThis as unknown as { WebSocket: unknown };
  function FakeSocket() {
    queueMicrotask(() => socket.onopen?.({}));
    return socket;
  }
  globals.WebSocket = FakeSocket;
  const { connect } = await import("../platform/ipc");
  await connect("main");
  wired = true;
}

/** The titles the actions hand the picker, as the reference's dialogs name them. */
const pickerCalls: string[] = [];

/** A picker that answers the given paths in order; null answers a cancel. */
function scriptedPick(paths: (string | null)[]): FolderPicker {
  let next = 0;
  return async (title: string) => {
    pickerCalls.push(title);
    return paths[next++] ?? null;
  };
}

async function run() {
  // Different folders: `openProject` refuses to switch to the root it is on.
  const undo = registerOpenProjectActions(scriptedPick(["/p/new", "/p/wk"]));
  try {
    await runAction("file.openProject");
    await runAction("workspace.open");
  } finally {
    undo();
  }
}

test("a chosen folder opens the project over the wire, with the reference's dialog titles", async () => {
  await ensureWire();
  wireCalls.length = 0;
  pickerCalls.length = 0;
  projectRoot.set("/p/current");
  await run();
  expect(pickerCalls).toEqual(["Open Folder", "Open Workspace"]);
  const opens = wireCalls.filter((c) => c.cmd === "open_project");
  expect(opens.map((c) => c.args.path)).toEqual(["/p/new", "/p/wk"]);
  expect(projectRoot()).toBe("/p/wk");
});

test("a cancel sends nothing over the wire", async () => {
  await ensureWire();
  wireCalls.length = 0;
  projectRoot.set("/p/current");
  const undo = registerOpenProjectActions(scriptedPick([null, null]));
  try {
    await runAction("file.openProject");
    await runAction("workspace.open");
  } finally {
    undo();
  }
  expect(wireCalls.filter((c) => c.cmd === "open_project")).toHaveLength(0);
  expect(projectRoot()).toBe("/p/current");
});

test("a refused open reports the error text, not a silent nothing", async () => {
  await ensureWire();
  refuseOpen = true;
  notifications.set([]);
  projectRoot.set("/p/current");
  try {
    await run();
    expect(notifications().some((n) => n.text === "the folder was refused")).toBe(true);
    expect(projectRoot()).toBe("/p/current");
  } finally {
    refuseOpen = false;
  }
});
