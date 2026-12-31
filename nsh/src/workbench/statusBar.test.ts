/**
 * The status bar's document items, tested without a backend: the indent and
 * read-only items show what the focused document carries and nothing when it
 * does not, and they sort where the reference puts them on the right side.
 *
 * The three ported items (breadcrumbs, language servers, background tasks)
 * are tested against the scripted wire here too: each renders what the
 * command or event reports and hides when the backend answers an error or
 * the project is closed, because an item must never show an error string.
 */
import { expect, test } from "nsh/test";
import { setCaret, setStatusDocument, statusItems, statusText } from "./statusBar";
import { focusedIndex, openDocuments } from "../editor/tabs";
import { projectRoot } from "../panels/project";
import { connect } from "../platform/ipc";
import type { OutlineItem } from "../panels/structureView";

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
 * A scripted `openidea-server`: the wire's other end, answering the frames
 * this bar sends. One connection per test (the engine is fresh per test, so a
 * second `connect` would short-circuit on the first socket); `answers` may
 * read and change shared state to serve a later frame differently.
 */
function scriptServer(
  answers: Record<string, (args: Record<string, unknown>) => unknown>,
  failing: ReadonlySet<string>,
): FakeSocket {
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
      if (failing.has(frame.cmd)) {
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id: frame.id,
            ok: false,
            error: { kind: "failed", message: "backend says no" },
          }),
        });
        return;
      }
      const answer = answers[frame.cmd];
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok: true,
          data: answer ? answer(frame.args ?? {}) : null,
        }),
      });
    },
    close() {},
  };
  // The shell wires its handlers after the constructor returns.
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}

/** Wires the connection to `socket` and answers a restore for the real constructor. */
async function wired(socket: FakeSocket): Promise<() => void> {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  globals.WebSocket = function wiredSocket() {
    return socket;
  };
  await connect("main");
  return () => {
    globals.WebSocket = realSocket;
  };
}

/**
 * The scripted wire shared by the tests that need one: the engine seals a
 * window to its first connection, so each test answers through this socket
 * by changing what `answers` says rather than opening another.
 */
const scripted: Record<string, (args: Record<string, unknown>) => unknown> = {
  lsp_servers: () => [],
  doc_outline: () => [],
  cancel_task: () => true,
};

/** The commands the wire answers with an error right now. */
const failing = new Set<string>();

let connected = false;

/** The shared socket once connected, for the tests that push events through it. */
let wire: FakeSocket | null = null;

/** Connects to the shared socket once, as the engine itself would on start. */
async function ensureConnected() {
  if (connected) return;
  wire = scriptServer(scripted, failing);
  await wired(wire);
  connected = true;
}

/** Answers through the shared socket, replacing what a command says. */
function answer(cmd: string, value: (args: Record<string, unknown>) => unknown) {
  scripted[cmd] = value;
}

/** Marks a command as failing on the wire, as a backend error does. */
function failCommand(cmd: string) {
  failing.add(cmd);
}

/** Lets a command answer again after `failCommand`. */
function passCommand(cmd: string) {
  failing.delete(cmd);
}

/** Sets the open documents to one file, as the editor area does when it opens it. */
function openAFile(path = "/p/a.rs") {
  openDocuments.set([
    { id: 7, path, text: "fn main() {}", version: 1, language: "rust", dirty: false, readOnly: false },
  ]);
  focusedIndex.set(0);
}

/** One outline answer, as `doc_outline` shapes it. */
const outline = (name: string, startLine: number, endLine: number, children: OutlineItem[] = []): OutlineItem => ({
  name,
  detail: null,
  kind: "module",
  range: { start: { line: startLine, col: 0 }, end: { line: endLine, col: 0 } },
  selection_range: { start: { line: startLine, col: 0 }, end: { line: startLine, col: 4 } },
  children,
});

/** `main` nested inside `Mod`, the chain the bar should show at the caret. */
const nestedOutline = () => [outline("Mod", 0, 4, [outline("main", 1, 3)])];

/** Awaits the answers the bar asked for, the microtasks the wire resolves in. */
const flushed = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

const leftItem = (id: string) => statusItems("left")().find((entry) => entry.id === id);

const item = (id: string) => statusItems("right")().find((entry) => entry.id === id);

test("the indent item shows the document's indentation, or nothing without one", () => {
  setStatusDocument(null);
  expect(statusText(item("editor.indent")!)).toBe("");

  setStatusDocument({ indent: { style: "space", size: 4 } });
  expect(statusText(item("editor.indent")!)).toBe("4 spaces");

  setStatusDocument({ indent: { style: "space", size: 1 } });
  expect(statusText(item("editor.indent")!)).toBe("1 space");

  setStatusDocument({ indent: { style: "tab", size: 2 } });
  expect(statusText(item("editor.indent")!)).toBe("Tab (2)");
});

test("the read-only item shows only while the focused document is read-only", () => {
  setStatusDocument({ readOnly: false });
  expect(statusText(item("editor.readOnly")!)).toBe("");

  setStatusDocument({ readOnly: true });
  expect(statusText(item("editor.readOnly")!)).toBe("Read-only");

  setStatusDocument(null);
  expect(statusText(item("editor.readOnly")!)).toBe("");
});

test("the line ending item shows the document's separator, or nothing without one", () => {
  setStatusDocument(null);
  expect(statusText(item("editor.lineEnding")!)).toBe("");

  setStatusDocument({ lineEnding: "lf" });
  expect(statusText(item("editor.lineEnding")!)).toBe("LF");

  setStatusDocument({ lineEnding: "crLf" });
  expect(statusText(item("editor.lineEnding")!)).toBe("CRLF");

  setStatusDocument({ lineEnding: "cr" });
  expect(statusText(item("editor.lineEnding")!)).toBe("CR");

  setStatusDocument({ lineEnding: "lf" });
  expect(item("editor.lineEnding")!.action).toBeUndefined();
});

test("the encoding item shows the document's encoding, or nothing without one", () => {
  setStatusDocument(null);
  expect(statusText(item("editor.encoding")!)).toBe("");

  setStatusDocument({ encoding: "UTF-8" });
  expect(statusText(item("editor.encoding")!)).toBe("UTF-8");
});

test("the position item words a selection as the reference does: chars, then line breaks", () => {
  setCaret(null);
  expect(statusText(item("editor.position")!)).toBe("");

  setCaret({ line: 2, col: 4, selected: 0 });
  expect(statusText(item("editor.position")!)).toBe("3:5");

  setCaret({ line: 2, col: 4, selected: 7 });
  expect(statusText(item("editor.position")!)).toBe("3:5 (7 chars)");

  setCaret({ line: 2, col: 4, selected: 12, breaks: 1 });
  expect(statusText(item("editor.position")!)).toBe("3:5 (12 chars, 1 line break)");

  setCaret({ line: 2, col: 4, selected: 30, breaks: 3 });
  expect(statusText(item("editor.position")!)).toBe("3:5 (30 chars, 3 line breaks)");

  setCaret(null);
});

test("both items sit on the right after the position, as the reference orders them", () => {
  const ids = statusItems("right")().map((entry) => entry.id);
  const indentAt = ids.indexOf("editor.indent");
  const readOnlyAt = ids.indexOf("editor.readOnly");
  expect(indentAt).toBeGreaterThan(-1);
  expect(readOnlyAt).toBe(indentAt + 1);
  expect(ids.indexOf("editor.position")).toBeLessThan(indentAt);
  expect(statusItems("left")().some((entry) => entry.id === "editor.indent")).toBe(false);
});

test("the servers item summarizes `lsp_servers`, and hides when the command fails or the project is closed", async () => {
  await ensureConnected();
  answer("lsp_servers", () => [
    { id: 1, name: "rust-analyzer", root: "/p", languages: ["rust"], status: "ready", pid: 12, label: null },
    { id: 2, name: "taplo", root: "/p", languages: ["toml"], status: "starting", pid: null, label: null },
  ]);
  projectRoot.set("/p");
  await flushed();
  expect(statusText(item("code-insight.servers")!)).toBe("rust-analyzer +1");
  expect(item("code-insight.servers")!.hint?.()).toBe("rust-analyzer, taplo");

  // A failed command hides the item: the bar never shows an error string.
  failCommand("lsp_servers");
  projectRoot.set("/p2");
  await flushed();
  expect(statusText(item("code-insight.servers")!)).toBe("");
  passCommand("lsp_servers");

  // No project: the backend answers an error, which hides the item the same way.
  projectRoot.set(null);
  await flushed();
  expect(statusText(item("code-insight.servers")!)).toBe("");
});

test("the breadcrumbs item joins the file and the symbols at the caret, falling back to the file name", async () => {
  await ensureConnected();
  const state: { empty: boolean; fail: boolean } = { empty: false, fail: false };
  answer("doc_outline", () => {
    if (state.fail) throw new Error("scripted failure");
    return state.empty ? [] : nestedOutline();
  });
  openAFile();
  setCaret({ line: 1, col: 2, selected: 0 });
  await flushed();
  expect(statusText(leftItem("editor.breadcrumbs")!)).toBe("a.rs › Mod › main");

  // A page tab has no file and no buffer: nothing to say.
  openDocuments.set([]);
  await flushed();
  expect(statusText(leftItem("editor.breadcrumbs")!)).toBe("");

  // An outline without the caret's line falls back to the file name, and so does a failed answer.
  openAFile();
  setCaret({ line: 3, col: 0, selected: 0 });
  state.empty = true;
  setCaret({ line: 4, col: 0, selected: 0 });
  await flushed();
  expect(statusText(leftItem("editor.breadcrumbs")!)).toBe("a.rs");

  state.fail = true;
  setCaret({ line: 5, col: 0, selected: 0 });
  await flushed();
  expect(statusText(leftItem("editor.breadcrumbs")!)).toBe("a.rs");
  answer("doc_outline", () => []);
});

test("the tasks item shows a running background task from `Task` events and empties when it ends", async () => {
  await ensureConnected();
  expect(statusText(item("workbench.tasks")!)).toBe("");

  const emit = (event: Record<string, unknown>) =>
    wire?.onmessage?.({ data: JSON.stringify({ type: "event", window: "main", event }) });
  emit({ type: "task", id: 3, title: "Indexing", message: null, fraction: 0.5, done: false, cancellable: true });
  await flushed();
  expect(statusText(item("workbench.tasks")!)).toBe("Indexing 50%");

  emit({ type: "task", id: 3, title: "Indexing", message: null, fraction: null, done: true, cancellable: false });
  await flushed();
  expect(statusText(item("workbench.tasks")!)).toBe("");
});
