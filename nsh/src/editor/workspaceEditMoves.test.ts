/**
 * The workspace edit's moves, fail-first: a `workspaceEditApplied` event takes
 * the open tabs with it, as the reference's `editorsFollowAppliedMoves`
 * (src/editor/fileMoves.ts:90) does, so a tab open on a renamed file reopens at
 * its new path before the watcher reports the old one gone. The rule is pure
 * (`movedPath`), the wire order is proven against a scripted server socket the
 * way `docPatch.test.ts` proves its own.
 */
import { expect, test } from "nsh/test";
import { openDocuments, type DocumentInfo } from "./tabs";
import { connect } from "../platform/ipc";
import { installWorkspaceEditMoves, movedPath } from "./EditorArea";

const doc = (id: number, path: string): DocumentInfo => ({
  id,
  path,
  text: "fn main() {}",
  version: 1,
  language: "rust",
  dirty: false,
  readOnly: false,
});

test("a move rewrites the file itself and the files inside it, and leaves the rest", () => {
  const moves = [{ from: "/p/src", to: "/p/lib" }];
  expect(movedPath("/p/src/main.rs", moves)).toBe("/p/lib/main.rs");
  expect(movedPath("/p/src", moves)).toBe("/p/lib");
  expect(movedPath("/p/srcx/main.rs", moves)).toBe("/p/srcx/main.rs");
  expect(movedPath("/p/tests/t.rs", moves)).toBe("/p/tests/t.rs");
  expect(movedPath("/p/main.rs", [])).toBe("/p/main.rs");
});

type WireFrame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

type FakeSocket = {
  onopen: ((event: unknown) => void) | null;
  onmessage: ((event: { data: string }) => void) | null;
  onerror: ((event: unknown) => void) | null;
  onclose: (() => void) | null;
  send: (raw: string) => void;
  close: () => void;
};

/** The socket `connect` last created, so a test can play server-originated frames into it. */
let wired: FakeSocket | null = null;

/** A scripted `openidea-server`: the socket end of the wire, with no backend running. */
function fakeServerSocket(): FakeSocket {
  const socket: FakeSocket = {
    onopen: null,
    onmessage: null,
    onerror: null,
    onclose: null,
    send(raw) {
      const frame = JSON.parse(raw) as WireFrame;
      if (frame.type === "hello") {
        socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
        return;
      }
    },
    close() {},
  };
  wired = socket;
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}

/** Delivers a server-originated event, as the socket's `message` handler does. */
function frame(event: unknown) {
  wired?.onmessage?.({ data: JSON.stringify({ type: "event", window: "main", event }) });
}

test("workspaceEditApplied moves the open tabs to their new paths", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  globals.WebSocket = fakeServerSocket;
  await connect("main");
  openDocuments.set([doc(1, "/p/src/main.rs"), doc(2, "/p/src/deep/util.rs"), doc(3, "/p/tests/t.rs")]);
  const undo = installWorkspaceEditMoves();

  frame({
    type: "workspaceEditApplied",
    id: 5,
    paths: ["/p/src"],
    moves: [{ from: "/p/src", to: "/p/lib" }],
    byAgent: false,
  });
  const paths = openDocuments().map((d) => d.path);
  expect(paths).toEqual(["/p/lib/main.rs", "/p/lib/deep/util.rs", "/p/tests/t.rs"]);
  // The buffers keep their ids; only the tab's path moved.
  expect(openDocuments().map((d) => d.id)).toEqual([1, 2, 3]);

  // An edit that moved nothing leaves the tabs alone.
  frame({ type: "workspaceEditApplied", id: 6, paths: ["/p/other"], moves: [], byAgent: false });
  expect(openDocuments().map((d) => d.path)).toEqual(paths);

  undo();
});
