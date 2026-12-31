/**
 * The server-driven patch, fail-first: the applier over UTF-16 offsets, the
 * base-version rule that keeps the view from diverging from the backend, and
 * the wire order a `docPatched` frame leads to (the patch applied in place, a
 * mismatch answered by a `doc_snapshot` re-read), against a scripted server
 * socket the way `editorSurface.test.ts` proves its own wire order.
 */
import { expect, test } from "nsh/test";
import { appendAndFocus, openDocuments, type DocumentInfo } from "./tabs";
import { connect } from "../platform/ipc";
import { applyTextChanges, patchDocument, type DocPatchedEvent, type TextChange } from "./docPatch";
import { installDocPatch } from "./EditorArea";

const doc = (id: number, text: string, version: number): DocumentInfo => ({
  id,
  path: `/p/${id}.rs`,
  text,
  version,
  language: "rust",
  dirty: false,
  readOnly: false,
});

test("applies a single insert, delete and replace", () => {
  expect(applyTextChanges("hello world", [{ from: 5, to: 5, insert: "," }])).toBe("hello, world");
  expect(applyTextChanges("hello, world", [{ from: 5, to: 6, insert: "" }])).toBe("hello world");
  expect(applyTextChanges("hello world", [{ from: 6, to: 11, insert: "there" }])).toBe("hello there");
});

test("applies several ordered changes in one patch, each against the base text", () => {
  const changes: TextChange[] = [
    { from: 0, to: 3, insert: "ONE" },
    { from: 4, to: 7, insert: "TWO" },
    { from: 8, to: 13, insert: "THREE" },
  ];
  expect(applyTextChanges("one two three", changes)).toBe("ONE TWO THREE");
});

test("an empty change list, and a change that replaces nothing with nothing, are no-ops", () => {
  expect(applyTextChanges("same", [])).toBe("same");
  expect(applyTextChanges("same", [{ from: 2, to: 2, insert: "" }])).toBe("same");
});

test("counts UTF-16 code units, not bytes, as the protocol does", () => {
  // The rocket is two code units in a JS string, four bytes in UTF-8.
  const text = "a\u{1F680}c";
  expect(text.length).toBe(4);
  expect(applyTextChanges(text, [{ from: 1, to: 3, insert: "b" }])).toBe("abc");
});

test("a patch on the document's own version applies in place and marks it dirty", () => {
  const event: Pick<DocPatchedEvent, "baseVersion" | "version" | "changes"> = {
    baseVersion: 3,
    version: 4,
    changes: [{ from: 8, to: 9, insert: "2" }],
  };
  const outcome = patchDocument(doc(1, "let x = 1;", 3), event);
  expect(outcome.kind).toBe("apply");
  if (outcome.kind !== "apply") return;
  expect(outcome.doc.text).toBe("let x = 2;");
  expect(outcome.doc.version).toBe(4);
  expect(outcome.doc.dirty).toBe(true);
});

test("a patch whose base the view has left behind asks for a re-read instead", () => {
  const event: Pick<DocPatchedEvent, "baseVersion" | "version" | "changes"> = {
    baseVersion: 3,
    version: 4,
    changes: [{ from: 8, to: 9, insert: "2" }],
  };
  expect(patchDocument(doc(1, "let x = 1;", 5), event).kind).toBe("reread");
});

test("a frame for a document this shell does not have open changes nothing", () => {
  openDocuments.set([]);
  appendAndFocus(doc(1, "one", 1));
  const undo = installDocPatch();
  frame({ type: "docPatched", doc: 9, baseVersion: 1, version: 2, changes: [{ from: 0, to: 3, insert: "two" }] });
  expect(openDocuments()[0]?.text).toBe("one");
  undo();
});

type WireFrame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

type ServerCalls = { cmd: string; args: Record<string, unknown> }[];

type FakeSocket = {
  onopen: ((event: unknown) => void) | null;
  onmessage: ((event: { data: string }) => void) | null;
  onerror: ((event: unknown) => void) | null;
  onclose: (() => void) | null;
  calls: ServerCalls;
  send: (raw: string) => void;
  close: () => void;
};

/** The socket `connect` last created, so a test can play server-originated frames into it. */
let wired: FakeSocket | null = null;

/**
 * A scripted `openidea-server`: the socket end of the wire, answering the
 * frames the shell sends with no backend running. `doc_snapshot` answers the
 * server's own text, as the re-read a version mismatch asks for.
 */
function fakeServerSocket(): FakeSocket {
  const socket: FakeSocket = {
    onopen: null,
    onmessage: null,
    onerror: null,
    onclose: null,
    calls: [],
    send(raw) {
      const frame = JSON.parse(raw) as WireFrame;
      if (frame.type === "hello") {
        socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
        return;
      }
      if (frame.type !== "invoke" || !frame.cmd) return;
      socket.calls.push({ cmd: frame.cmd, args: frame.args ?? {} });
      if (frame.cmd === "doc_snapshot")
        reply(frame.id, { id: 1, path: "/p/1.rs", text: "server text", version: 7, dirty: true, readOnly: false });
      else reply(frame.id, null);
    },
    close() {},
  };
  function reply(id: number | undefined, data: unknown) {
    socket.onmessage?.({ data: JSON.stringify({ type: "response", id, ok: true, data }) });
  }
  wired = socket;
  // The shell wires its handlers after the constructor returns.
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}

/** Delivers a server-originated event, as the socket's `message` handler does. */
function frame(event: unknown) {
  wired?.onmessage?.({ data: JSON.stringify({ type: "event", window: "main", event }) });
}

test("docPatched frames update the open document, and a stale base re-reads it", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  globals.WebSocket = fakeServerSocket;
  await connect("main");
  openDocuments.set([]);
  appendAndFocus(doc(1, "let x = 1;", 3));
  const undo = installDocPatch();

  // A clean view on the patch's base version: the patch lands in the text.
  frame({ type: "docPatched", doc: 1, baseVersion: 3, version: 4, changes: [{ from: 8, to: 9, insert: "2" }] });
  const patched = openDocuments()[0]!;
  expect(patched.text).toBe("let x = 2;");
  expect(patched.version).toBe(4);
  expect(patched.dirty).toBe(true);
  expect(wired!.calls.map((c) => c.cmd)).toEqual([]);

  // The view has moved past the patch's base: the server's text is re-read,
  // not the patch applied over text it was not made against.
  frame({ type: "docPatched", doc: 1, baseVersion: 1, version: 2, changes: [{ from: 0, to: 4, insert: "done" }] });
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  expect(wired!.calls.map((c) => c.cmd)).toEqual(["doc_snapshot"]);
  expect(openDocuments()[0]?.text).toBe("server text");
  expect(openDocuments()[0]?.version).toBe(7);
  expect(openDocuments()[0]?.dirty).toBe(true);

  // A dirty view re-reads even on a matching base: typing marks a document
  // dirty without moving its version, so the base alone does not prove the
  // patch was made against this text.
  wired!.calls.length = 0;
  appendAndFocus({ ...doc(2, "typed", 9), dirty: true });
  frame({ type: "docPatched", doc: 2, baseVersion: 9, version: 10, changes: [{ from: 0, to: 1, insert: "T" }] });
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  expect(wired!.calls.map((c) => c.cmd)).toEqual(["doc_snapshot"]);
  expect(openDocuments().find((d) => d.id === 2)?.text).toBe("server text");
  expect(openDocuments().find((d) => d.id === 2)?.version).toBe(7);

  undo();
  globals.WebSocket = realSocket;
});
