/**
 * The Default Server transfer ids (`deployment.uploadToDefault`,
 * `deployment.downloadFromDefault`), driven over a scripted `openidea-server`
 * socket: the default the settings name is used without a picker, and an
 * unknown or empty default falls back to the picker's own path, as the
 * reference's `resolveServer` does.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { connect } from "../platform/ipc";
import { registerTaskActions, resolveDefaultServer } from "./tasks";

type WireFrame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

type ServerCall = { cmd: string; args: Record<string, unknown> };

type FakeSocket = {
  onopen: ((event: unknown) => void) | null;
  onmessage: ((event: { data: string }) => void) | null;
  onerror: ((event: unknown) => void) | null;
  onclose: ((event: unknown) => void) | null;
  send: (raw: string) => void;
  close: () => void;
};

let lastCalls: ServerCall[] = [];

/** The socket constructor the scripted server stands in as. */
type SocketConstructor = new () => FakeSocket;

/**
 * A scripted `openidea-server`: two servers configured, the default one
 * `prod`, one changed file the coverage of `prod` maps.
 */
function fakeServerSocket(defaultServer: string, serverCount = 2): SocketConstructor {
  const allServers = [
    { id: "prod", name: "Production" },
    { id: "staging", name: "Staging" },
  ];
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
      if (frame.type !== "invoke" || !frame.cmd) return;
      lastCalls.push({ cmd: frame.cmd, args: frame.args ?? {} });
      if (frame.cmd === "settings_get")
        reply(frame.id, {
          deployment: {
            servers: allServers.slice(0, serverCount),
            defaultServer,
          },
        });
      else if (frame.cmd === "vcs_status") reply(frame.id, [{ path: "/p/src/a.rs" }]);
      else if (frame.cmd === "deploy_coverage")
        reply(frame.id, [{ server: "prod", paths: ["/p/src/a.rs"], skipped: [] }]);
      else if (frame.cmd === "deploy_upload" || frame.cmd === "deploy_download")
        reply(frame.id, { files: 1, skipped: 0, errors: [] });
      else reply(frame.id, null);
    },
    close() {},
  };

  function reply(id: number | undefined, data: unknown) {
    socket.onmessage?.({ data: JSON.stringify({ type: "response", id, ok: true, data }) });
  }

  return function FakeSocket() {
    // The shell wires its handlers after the constructor returns.
    queueMicrotask(() => socket.onopen?.({}));
    return socket;
  } as unknown as SocketConstructor;
}

test("registers both Default Server ids with the reference's titles", () => {
  const undo = registerTaskActions();
  expect(getAction("deployment.uploadToDefault")?.title).toBe("Upload to Default Server");
  expect(getAction("deployment.downloadFromDefault")?.title).toBe("Download from Default Server");
  undo();
  expect(getAction("deployment.uploadToDefault")).toBeUndefined();
  expect(getAction("deployment.downloadFromDefault")).toBeUndefined();
});

test("Upload to Default Server transfers to the default server without asking", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  lastCalls = [];
  globals.WebSocket = fakeServerSocket("prod");
  await connect("main");
  const undo = registerTaskActions();
  // The picker needs a user; the default resolves without one, so the run
  // settles with no dialog open.
  await getAction("deployment.uploadToDefault")!.run({});
  undo();
  globals.WebSocket = realSocket;
  const upload = lastCalls.find((c) => c.cmd === "deploy_upload");
  expect(upload?.args.server).toBe("prod");
  expect(upload?.args.paths).toEqual(["/p/src/a.rs"]);
});

test("Download from Default Server transfers from the default server without asking", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  lastCalls = [];
  globals.WebSocket = fakeServerSocket("prod");
  await connect("main");
  const undo = registerTaskActions();
  await getAction("deployment.downloadFromDefault")!.run({});
  undo();
  globals.WebSocket = realSocket;
  const download = lastCalls.find((c) => c.cmd === "deploy_download");
  expect(download?.args.server).toBe("prod");
  expect(download?.args.paths).toEqual(["/p/src/a.rs"]);
});

// The reference's `resolveServer`: the default names a configured server, or nothing.
test("resolveDefaultServer takes only a configured server", () => {
  const servers = [
    { id: "prod", name: "Production" },
    { id: "staging", name: "Staging" },
  ];
  expect(resolveDefaultServer(servers, "prod")).toBe(servers[0]);
  expect(resolveDefaultServer(servers, "staging")).toBe(servers[1]);
  // An unknown or empty default resolves to nothing: the picker asks instead.
  expect(resolveDefaultServer(servers, "gone")).toBeNull();
  expect(resolveDefaultServer(servers, "")).toBeNull();
  expect(resolveDefaultServer(servers, null)).toBeNull();
});

// With no usable default, the reference asks; one configured server needs no picker.
test("an empty default falls back to the configured server the picker would take", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  lastCalls = [];
  globals.WebSocket = fakeServerSocket("", 1);
  await connect("main");
  const undo = registerTaskActions();
  await getAction("deployment.uploadToDefault")!.run({});
  undo();
  globals.WebSocket = realSocket;
  const upload = lastCalls.find((c) => c.cmd === "deploy_upload");
  expect(upload?.args.server).toBe("prod");
});
