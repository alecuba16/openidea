/**
 * The quick fix's wire order, against a scripted server socket: a tab that is
 * already open pushes its live text into the backend buffer before the server
 * is asked for its actions, while a file no tab holds is opened and asked with
 * no push, its buffer being the file itself.
 */
import { expect, test } from "nsh/test";
import { appendAndFocus, openDocuments } from "../editor/tabs";
import { connect } from "../platform/ipc";
import { quickFix } from "./problemsFixes";
import type { Diagnostic } from "./problemsFilters";

type WireFrame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

type ServerCalls = { cmd: string; args: Record<string, unknown> }[];

type FakeSocket = {
  onopen: ((event: unknown) => void) | null;
  onmessage: ((event: { data: string }) => void) | null;
  onerror: ((event: unknown) => void) | null;
  onclose: ((event: unknown) => void) | null;
  calls: ServerCalls;
  send: (raw: string) => void;
  close: () => void;
};

/**
 * A scripted `openidea-server`: the socket end of the wire, answering the
 * frames the shell sends with no backend running. One instance serves every
 * test, because `connect` reuses the socket it once opened; what each test
 * asked, and the args each command arrived with, stay in `calls`.
 */
const socket: FakeSocket = (() => {
  const made: FakeSocket = {
    onopen: null,
    onmessage: null,
    onerror: null,
    onclose: null,
    calls: [],
    send(raw) {
      const frame = JSON.parse(raw) as WireFrame;
      if (frame.type === "hello") {
        made.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
        return;
      }
      if (frame.type !== "invoke" || !frame.cmd) return;
      made.calls.push({ cmd: frame.cmd, args: frame.args ?? {} });
      if (frame.cmd === "doc_snapshot") reply(frame.id, { text: "backend text", version: 1 });
      else if (frame.cmd === "doc_edit") reply(frame.id, 2);
      else if (frame.cmd === "doc_open")
        reply(frame.id, {
          id: 9,
          path: "/p/b.rs",
          text: "file text",
          version: 1,
          language: "rust",
          dirty: false,
          readOnly: false,
        });
      else if (frame.cmd === "lsp_code_actions") reply(frame.id, []);
      else reply(frame.id, null);
    },
    close() {},
  };

  function reply(id: number | undefined, data: unknown) {
    made.onmessage?.({ data: JSON.stringify({ type: "response", id, ok: true, data }) });
  }

  return made;
})();

/** Starts a scripted exchange: a faked wire and a clean call log. */
function fakeServerSocket(): FakeSocket {
  socket.calls.length = 0;
  // The shell wires its handlers after the constructor returns.
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}

function diagnostic(): Diagnostic {
  return {
    range: { start: { line: 1, col: 2 }, end: { line: 1, col: 5 } },
    severity: "error",
    message: "m",
    source: null,
  };
}

test("quickFix pushes an open tab's unsaved text before the server is asked", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  globals.WebSocket = fakeServerSocket;
  const calls = socket.calls;
  calls.length = 0;
  await connect("main");
  openDocuments.set([]);
  appendAndFocus({
    id: 7,
    path: "/p/a.rs",
    text: "typed text",
    version: 3,
    language: "rust",
    dirty: true,
    readOnly: false,
  });
  await quickFix("/p/a.rs", diagnostic());
  globals.WebSocket = realSocket;
  // The unsaved text reaches the backend buffer first, based on its own
  // version, or the server answers stale text and the apply discards the typing.
  expect(calls.map((c) => c.cmd)).toEqual(["doc_snapshot", "doc_edit", "lsp_code_actions"]);
  const edit = calls[1]!.args as unknown as {
    baseVersion: number;
    changes: { changes: { from: number; to: number; insert: string }[] };
  };
  expect(edit.baseVersion).toBe(1);
  expect(edit.changes.changes[0]).toEqual({ from: 0, to: "backend text".length, insert: "typed text" });
  expect(calls[2]!.args).toMatchObject({ doc: 7 });
});

test("quickFix asks a file no tab holds without pushing any text", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  globals.WebSocket = fakeServerSocket;
  const calls = socket.calls;
  calls.length = 0;
  await connect("main");
  openDocuments.set([]);
  await quickFix("/p/b.rs", diagnostic());
  globals.WebSocket = realSocket;
  // A freshly opened document's buffer is the file itself; there is no
  // typing to lose, so no snapshot or edit runs before the ask.
  expect(calls.map((c) => c.cmd)).toEqual(["doc_open", "lsp_code_actions", "doc_close"]);
  expect(calls[1]!.args).toMatchObject({ doc: 9 });
});
