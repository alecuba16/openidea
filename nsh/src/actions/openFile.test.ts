/**
 * `file.openFile` ("Open File…"), the wave 28 lane B id: the picker is
 * injected (`registerOpenFileActions(pick)`), so the tests script it and need
 * no dialog, as `openProject.test.ts` scripts its folder picker.
 *
 * The wire is a scripted socket, as `deadEnds.test.tsx` drives it: the fake
 * answers `fs_probe` and `doc_open`, so the tests read the opens the picked
 * paths owe the user.
 */
import { expect, test } from "nsh/test";
import { getAction, runAction } from "../platform/actions";
import { openFileStart, registerOpenFileActions, type FilePicker } from "./openFile";
import { projectRoot } from "../panels/projectRoot";
import { openDocuments } from "../editor/tabs";

test("registers the id with the reference's own title, and the disposer removes it", () => {
  const undo = registerOpenFileActions(async () => []);
  expect(getAction("file.openFile")?.title).toBe("Open File…");
  undo();
  expect(getAction("file.openFile")).toBeUndefined();
});

test("the picker starts at the focused file's directory, else the project root", () => {
  expect(openFileStart("/p/root", null)).toBe("/p/root");
  expect(openFileStart("/p/root", "/p/other/a.rs")).toBe("/p/other");
  expect(openFileStart("/p/root", "/p/root/src/a.rs")).toBe("/p/root/src");
  expect(openFileStart(null, null)).toBeUndefined();
});

/**
 * A scripted `openidea-server` socket, as `deadEnds.test.tsx` drives the
 * wire: `connect` seals the module to its first socket, so one fake serves
 * all the tests below.
 */
const wireCalls: string[] = [];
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
      const path = typeof frame.args?.path === "string" ? frame.args.path : null;
      if (frame.cmd === "doc_open") wireCalls.push(`doc_open:${path}`);
      const data =
        frame.cmd === "doc_open"
          ? { id: 1, path, text: "", version: 1, language: "rust", dirty: false, readOnly: false }
          : frame.cmd === "fs_probe"
            ? { size: 10, binary: false, tooLarge: false }
            : null;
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

/** What the action handed the picker: its title and where browsing began. */
const pickerCalls: Array<{ title: string; start?: string }> = [];

/** A picker that answers the given path sets in order; `[]` answers a cancel. */
function scriptedPick(pathSets: string[][]): FilePicker {
  let next = 0;
  return async (title: string, start?: string) => {
    pickerCalls.push({ title, start });
    return pathSets[next++] ?? [];
  };
}

test("a chosen file opens as a tab over the wire, with the reference's dialog title", async () => {
  await ensureWire();
  wireCalls.length = 0;
  pickerCalls.length = 0;
  openDocuments.set([]);
  projectRoot.set("/p/root");
  const undo = registerOpenFileActions(scriptedPick([["/p/root/a.rs"]]));
  try {
    await runAction("file.openFile");
    expect(pickerCalls).toEqual([{ title: "Open File…", start: "/p/root" }]);
    expect(wireCalls.filter((c) => c.startsWith("doc_open:"))).toEqual(["doc_open:/p/root/a.rs"]);
    expect(openDocuments().map((d) => d.path)).toEqual(["/p/root/a.rs"]);
  } finally {
    undo();
  }
});

test("three chosen files open in the picked order", async () => {
  await ensureWire();
  wireCalls.length = 0;
  openDocuments.set([]);
  const undo = registerOpenFileActions(scriptedPick([["/p/a.rs", "/p/b.rs", "/p/c.rs"]]));
  try {
    await runAction("file.openFile");
    expect(wireCalls.filter((c) => c.startsWith("doc_open:"))).toEqual([
      "doc_open:/p/a.rs",
      "doc_open:/p/b.rs",
      "doc_open:/p/c.rs",
    ]);
  } finally {
    undo();
  }
});

test("a cancel opens nothing", async () => {
  await ensureWire();
  wireCalls.length = 0;
  openDocuments.set([]);
  const undo = registerOpenFileActions(scriptedPick([[]]));
  try {
    await runAction("file.openFile");
    expect(wireCalls.filter((c) => c.startsWith("doc_open:"))).toHaveLength(0);
    expect(openDocuments()).toHaveLength(0);
  } finally {
    undo();
  }
});
