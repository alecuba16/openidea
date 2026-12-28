/**
 * The Git log's filter fields, driven over a scripted server socket: what the
 * panel sends as its `vcs_log` query when each filter changes, and that the
 * debounce coalesces a burst of keystrokes into one reload. The branch picker
 * and the LogFilters row need the mounted panel, so they stay with the app's
 * own verification (docs/panel-audit.md); this covers the wire the reload runs.
 */
import { expect, test } from "nsh/test";

type WireFrame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

let logQueries: Record<string, unknown>[] = [];
let wired = false;

/**
 * A scripted `openidea-server`, as `editorSurface.test.ts` drives the wire:
 * `connect` seals the module to its first socket, so one fake serves all the
 * tests below. `vcs_log` args are kept, everything else answers null.
 */
async function ensureWire() {
  if (wired) return;
  logQueries = [];
  const socket = {
    onopen: null as ((event: unknown) => void) | null,
    onmessage: null as ((event: { data: string }) => void) | null,
    onerror: null,
    onclose: null,
    send(raw: string) {
      const frame = JSON.parse(raw) as WireFrame;
      if (frame.type === "hello") {
        socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
        return;
      }
      if (frame.type !== "invoke" || !frame.cmd) return;
      if (frame.cmd === "vcs_log") logQueries.push((frame.args?.query ?? {}) as Record<string, unknown>);
      const data =
        frame.cmd === "vcs_status"
          ? []
          : frame.cmd === "vcs_branch_info"
            ? { head: "main" }
            : frame.cmd === "vcs_log"
              ? []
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

/** The last `vcs_log` query the server was asked, or null when it was never asked. */
function lastLogQuery(): Record<string, unknown> | null {
  return logQueries.length ? logQueries[logQueries.length - 1]! : null;
}

test("typing in the message field narrows the query the backend runs", async () => {
  await ensureWire();
  const { logQuery, setLogTextFilter } = await import("./git");
  expect(logQuery().text).toBe(null);

  // A burst of keystrokes: the field updates at once, one reload once the burst settles.
  setLogTextFilter("text", "inv");
  setLogTextFilter("text", "invent");
  expect(logQuery().text).toBe("invent");
  const reloadsBefore = logQueries.length;
  await new Promise((r) => setTimeout(r, 400));
  expect(logQueries.length).toBe(reloadsBefore + 1);
  expect(lastLogQuery()).toMatchObject({ text: "invent", author: null, branch: null });
});

test("the user and branch filters narrow their own query fields", async () => {
  await ensureWire();
  const { logQuery, setLogBranchFilter, setLogTextFilter } = await import("./git");
  const reloadsBefore = logQueries.length;

  await setLogBranchFilter("release");
  expect(logQuery().branch).toBe("release");
  expect(logQueries.length).toBe(reloadsBefore + 1);
  expect(lastLogQuery()).toMatchObject({ branch: "release" });

  setLogTextFilter("author", "Ada");
  await new Promise((r) => setTimeout(r, 400));
  expect(logQuery().author).toBe("Ada");
  expect(lastLogQuery()).toMatchObject({ author: "Ada", branch: "release" });
});

test("an empty filter sends null, not an empty string", async () => {
  await ensureWire();
  const { logQuery, setLogTextFilter } = await import("./git");
  setLogTextFilter("text", "");
  await new Promise((r) => setTimeout(r, 400));
  expect(logQuery().text).toBe(null);
  expect(lastLogQuery()).toMatchObject({ text: null });
});
