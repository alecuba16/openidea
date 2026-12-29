/**
 * The structural search and replace action registrations: both ids proven
 * registered under the reference's titles, and the wire order of a search
 * driven against a scripted server socket (validate first, then the streamed
 * search), as `editorSurface.test.ts` scripts the wire.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { connect } from "../platform/ipc";
import { pickLanguage, registerStructuralActions, runStructural } from "./structural";
import type { StructuralLanguage } from "../panels/structuralSearch";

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
      if (frame.cmd === "structural_search") {
        // One file with one match, then the summary, over the channel the
        // request named, then the command's own response.
        const channel = (frame.args?.onEvent as { $channel?: number })?.$channel;
        socket.onmessage?.({
          data: JSON.stringify({
            type: "channel",
            id: channel,
            data: {
              type: "file",
              file: {
                path: "/r/a.rs",
                relPath: "a.rs",
                matches: [
                  {
                    range: { start: { line: 1, col: 0 }, end: { line: 1, col: 11 } },
                    text: "x.equals(y)",
                    replacement: null,
                  },
                ],
              },
            },
          }),
        });
        socket.onmessage?.({
          data: JSON.stringify({
            type: "channel",
            id: channel,
            data: {
              type: "done",
              summary: { files: 1, matches: 1, limitHit: false, cancelled: false, elapsedMs: 3 },
            },
          }),
        });
      }
      socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data: null }) });
    },
    close() {},
  };
  lastSocket = socket;
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}

test("registers both structural ids with the reference's titles", () => {
  const undo = registerStructuralActions();
  expect(getAction("find.structural")?.title).toBe("Search Structurally…");
  expect(getAction("find.replaceStructural")?.title).toBe("Replace Structurally…");
  undo();
  expect(getAction("find.structural")).toBeUndefined();
  expect(getAction("find.replaceStructural")).toBeUndefined();
});

test("pickLanguage prefers the open document's language when a grammar backs it", () => {
  const langs: StructuralLanguage[] = [
    { id: "rust", name: "Rust" },
    { id: "java", name: "Java" },
  ];
  // The list's own order answers when nothing open matches it.
  expect(pickLanguage(null, langs)).toBe("rust");
  // The document's language wins only when the list holds it.
  expect(pickLanguage("java", langs)).toBe("java");
  expect(pickLanguage("kotlin", langs)).toBe("rust");
});

test("a search validates the template, then streams the results", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  globals.WebSocket = fakeServerSocket;
  await connect("main");
  const undo = registerStructuralActions();
  const result = await runStructural({
    pattern: "$a$.equals($b$)",
    language: "java",
    replacement: null,
    maxMatches: 5000,
  });
  undo();
  globals.WebSocket = realSocket;
  expect(lastSocket!.calls.map((c) => c.cmd)).toEqual(["structural_validate", "structural_search"]);
  const validate = lastSocket!.calls[0]!.args as { query: { pattern: string; language: string } };
  expect(validate.query.pattern).toBe("$a$.equals($b$)");
  const search = lastSocket!.calls[1]!.args as {
    scope: { kind: string };
    query: { language: string; maxMatches: number };
  };
  expect(search.scope).toEqual({ kind: "project" });
  expect(search.query.language).toBe("java");
  expect(search.query.maxMatches).toBe(5000);
  // The streamed file and summary both arrived.
  if (!result) throw new Error("the search returned no result");
  expect(result.files.map((f) => f.relPath)).toEqual(["a.rs"]);
  expect(result.summary?.matches).toBe(1);
});
