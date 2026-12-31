/**
 * The three menu ids this wave ported from the reference's dead-menu list:
 * `layout.restoreDefault`, `file.newUntitled` and `editor.reopenClosedTab`,
 * each proven registered and doing what its title says, plus the reopen's
 * nothing-recorded case.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { registerEditorActions2 } from "./editor";
import { registerEditorTabActions } from "./editorTabs";
import { registerShellMenuActions } from "./shell";
import { appendAndFocus, openDocuments, type DocumentInfo } from "../editor/tabs";
import { resetClosedTabs } from "../editor/closedTabs";

const doc = (id: number, path: string): DocumentInfo => ({
  id,
  path,
  text: "",
  version: 1,
  language: "rust",
  dirty: false,
  readOnly: false,
});

/**
 * A scripted `openidea-server` socket, as `editorSurface.test.ts` drives the
 * wire, shared by the tests below: `connect` seals the module to its first
 * socket, so a second fake would never be talked to.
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
      if (frame.cmd === "doc_open" || frame.cmd === "doc_open_untitled") {
        wireCalls.push(`${frame.cmd}:${path}`);
      }
      const data =
        frame.cmd === "doc_open_untitled"
          ? {
              id: 9,
              path: "untitled:Untitled-1",
              text: "",
              version: 1,
              language: "plain_text",
              dirty: false,
              readOnly: false,
            }
          : frame.cmd === "doc_open"
            ? { id: 1, path, text: "", version: 1, language: "rust", dirty: false, readOnly: false }
            : frame.cmd === "fs_probe"
              ? { size: 10, binary: false, tooLarge: false }
              : null;
      socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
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
  const { connect } = await import("../platform/ipc");
  await connect("main");
  wired = true;
}

test("Restore Default Layout puts the panels, sizes and maximize back", async () => {
  const undo = registerEditorActions2();
  const { DEFAULT_ACTIVE, DEFAULT_SHOWN, DEFAULT_SIZES, active, shown, sizes } = await import("../workbench/Workbench");
  active.set({ left: "terminal", right: "debug", bottom: null });
  shown.set({ left: false, right: true, bottom: true });
  sizes.update((s) => ({ ...s, bottom: 500 }));
  await getAction("layout.restoreDefault")!.run({});
  expect(active()).toEqual({ ...DEFAULT_ACTIVE });
  expect(shown()).toEqual({ ...DEFAULT_SHOWN });
  expect(sizes()).toEqual({ ...DEFAULT_SIZES });
  undo();
});

test("registers file.newUntitled with the reference's title", () => {
  const undo = registerShellMenuActions();
  expect(getAction("file.newUntitled")?.id).toBe("file.newUntitled");
  expect(getAction("file.newUntitled")?.title).toBe("New Untitled File");
  undo();
  expect(getAction("file.newUntitled")).toBeUndefined();
});

test("New Untitled File opens the returned untitled document as a tab", async () => {
  await ensureWire();
  wireCalls.length = 0;
  openDocuments.set([]);

  const undo = registerShellMenuActions();
  await getAction("file.newUntitled")!.run({});
  expect(wireCalls).toEqual(["doc_open_untitled:null"]);
  const opened = openDocuments();
  expect(opened.length).toBe(1);
  expect(opened[0]?.path).toBe("untitled:Untitled-1");
  undo();
});

test("Reopen Closed Tab replays the recorded closes in order, newest first", async () => {
  await ensureWire();
  wireCalls.length = 0;
  resetClosedTabs();
  openDocuments.set([]);

  const undo = [registerEditorActions2(), registerEditorTabActions()];
  // Two tabs open, closed one at a time through the menu's own close path.
  appendAndFocus(doc(1, "/p/a.rs"));
  appendAndFocus(doc(2, "/p/b.rs"));
  await getAction("editor.closeTab")!.run({});
  await getAction("editor.closeTab")!.run({});
  expect(openDocuments().length).toBe(0);
  // The last close reopens first, as the reference's stack pops: a went last.
  await getAction("editor.reopenClosedTab")!.run({});
  expect(wireCalls).toEqual(["doc_open:/p/a.rs"]);
  await getAction("editor.reopenClosedTab")!.run({});
  expect(wireCalls).toEqual(["doc_open:/p/a.rs", "doc_open:/p/b.rs"]);
  undo.forEach((u) => u());
  resetClosedTabs();
});

test("Reopen Closed Tab with nothing recorded does nothing rather than throwing", async () => {
  const undo = registerEditorActions2();
  resetClosedTabs();
  openDocuments.set([]);
  // No socket, no backend: the action must resolve without sending anything.
  await getAction("editor.reopenClosedTab")!.run({});
  expect(openDocuments().length).toBe(0);
  undo();
});
