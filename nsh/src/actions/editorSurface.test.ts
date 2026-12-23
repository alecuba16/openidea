/**
 * The title predicates that narrow the server's code actions for the two member
 * menus, as the reference's `IMPLEMENT_TITLE` / `OVERRIDE_TITLE` do.
 *
 * The runner's wire order is covered too, against a scripted server socket: the
 * focused tab's unsaved text reaches the backend buffer before the server is
 * asked for its actions. The half past the picker needs the mounted shell, so
 * it stays with the app's own verification.
 */
import { expect, test } from "nsh/test";
import { appendAndFocus, openDocuments } from "../editor/tabs";
import { getAction } from "../platform/actions";
import { connect } from "../platform/ipc";
import {
  GENERATE_KIND,
  GENERATE_TITLE,
  hasImplementMethodsId,
  IMPLEMENT_TITLE,
  isGenerateAction,
  OVERRIDE_TITLE,
  registerEditorSurfaceActions,
} from "./editorSurface";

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

let lastSocket: { calls: ServerCalls } | null = null;

/**
 * A scripted `openidea-server`: the socket end of the wire, answering the
 * frames the shell sends with no backend running. What was asked, and the
 * args each command arrived with, stay in `calls` for the assertions.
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
      if (frame.cmd === "doc_snapshot") reply(frame.id, { text: "backend text", version: 1 });
      else if (frame.cmd === "doc_edit") reply(frame.id, 2);
      else if (frame.cmd === "lsp_code_actions") reply(frame.id, []);
      else reply(frame.id, null);
    },
    close() {},
  };

  function reply(id: number | undefined, data: unknown) {
    socket.onmessage?.({ data: JSON.stringify({ type: "response", id, ok: true, data }) });
  }

  lastSocket = socket;
  // The shell wires its handlers after the constructor returns.
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}

test("Implement Methods keeps the server's implement and missing-member actions", () => {
  for (const title of [
    "Implement methods",
    "Implement missing members",
    "Add missing methods",
    "Generate missing trait items",
    "Implement interface",
  ])
    expect(IMPLEMENT_TITLE.test(title)).toBe(true);
  for (const title of ["Extract method", "Introduce variable", "Organize imports"])
    expect(IMPLEMENT_TITLE.test(title)).toBe(false);
  // java-analyzer names its assist in `data.id` instead of the title.
  expect(hasImplementMethodsId({ data: { id: "implement_methods" } })).toBe(true);
  expect(hasImplementMethodsId({ data: { id: "other" } })).toBe(false);
  expect(hasImplementMethodsId({ data: null })).toBe(false);
  expect(hasImplementMethodsId({})).toBe(false);
});

test("Override Methods keeps only the actions that say override", () => {
  expect(OVERRIDE_TITLE.test("Override methods")).toBe(true);
  expect(OVERRIDE_TITLE.test("Implement interface")).toBe(false);
});

test("Generate keeps the generate family, by kind, data id or title", () => {
  for (const action of [
    { title: "anything", kind: "source.generate" },
    { title: "anything", kind: "source.addTest" },
    { title: "anything", kind: null, data: { id: "implement_methods" } },
    { title: "Generate constructor" },
    { title: "Add getter" },
    { title: "Override methods" },
    { title: "Declare missing methods" },
  ])
    expect(isGenerateAction(action)).toBe(true);
  for (const action of [
    { title: "Extract method", kind: "refactor.extract" },
    { title: "Organize imports", kind: "source.organizeImports" },
    { title: "Quick Fix", kind: "quickfix" },
  ])
    expect(isGenerateAction(action)).toBe(false);
  expect(GENERATE_KIND.test("source.generate.impl")).toBe(true);
  expect(GENERATE_TITLE.test("generate test")).toBe(true);
});

test("registers both member menus", () => {
  const undo = registerEditorSurfaceActions();
  expect(getAction("code.implementMethods")?.id).toBe("code.implementMethods");
  expect(getAction("code.overrideMethods")?.id).toBe("code.overrideMethods");
  expect(getAction("code.generate")?.id).toBe("code.generate");
  undo();
  expect(getAction("code.implementMethods")).toBeUndefined();
  expect(getAction("code.overrideMethods")).toBeUndefined();
  expect(getAction("code.generate")).toBeUndefined();
});

test("Show Context Actions pushes the tab's unsaved text before the server is asked", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  globals.WebSocket = fakeServerSocket;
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
  const undo = registerEditorSurfaceActions();
  await getAction("code.showIntentions")!.run({});
  undo();
  globals.WebSocket = realSocket;
  // The unsaved text reaches the backend buffer first, based on its own version,
  // or the server answers stale text and the apply discards the typing.
  expect(lastSocket!.calls.map((c) => c.cmd)).toEqual(["doc_snapshot", "doc_edit", "lsp_code_actions"]);
  const edit = lastSocket!.calls[1]!.args as unknown as {
    baseVersion: number;
    changes: { changes: { from: number; to: number; insert: string }[] };
  };
  expect(edit.baseVersion).toBe(1);
  expect(edit.changes.changes[0]).toEqual({ from: 0, to: "backend text".length, insert: "typed text" });
});
