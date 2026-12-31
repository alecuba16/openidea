/**
 * The deployed comparison's wire: the `FsConnection` a server's settings map
 * to (the reference's `deploymentConnection`), and `compareWithServer`'s path
 * through `deploy_compare`, `fs_probe`, `remote_read_bytes` and `fs_read_text`
 * against a scripted `openidea-server`, including every refusal shape.
 */
import { expect, test } from "nsh/test";
import { compareWithServer, deploymentConnection, type DeployServer } from "./deployedCompare";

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

/** The socket constructor the scripted server stands in as. */
type SocketConstructor = new () => FakeSocket;

let calls: ServerCall[] = [];

const server = (over: Partial<DeployServer> = {}): DeployServer => ({
  id: "prod",
  name: "Production",
  kind: "sftp",
  sshConfig: "prod-host",
  ftp: { host: "", port: null, user: "", passive: true },
  ...over,
});

const entry = {
  path: "src/a.rs",
  remotePath: "/srv/src/a.rs",
  local: { size: 4, mtime: 100 },
  remote: { size: 6, mtime: 90 },
  status: "different",
};

const b64 = (text: string) => {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
};

/**
 * The scripted `openidea-server`: every command this lane needs, with the
 * answer each test wants (`answer` is consulted before the defaults).
 */
const answers: Array<(cmd: string, args: Record<string, unknown>) => unknown> = [];

function scriptedSocket(): SocketConstructor {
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
      calls.push({ cmd: frame.cmd, args: frame.args ?? {} });
      const data =
        answers[answers.length - 1]?.(frame.cmd, frame.args ?? {}) ??
        (frame.cmd === "deploy_compare"
          ? [entry]
          : frame.cmd === "fs_probe"
            ? { size: 4, binary: false, tooLarge: false }
            : frame.cmd === "remote_read_bytes"
              ? b64("remote")
              : frame.cmd === "fs_read_text"
                ? "local"
                : null);
      socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
    },
    close() {},
  };
  return function FakeSocket() {
    // The shell wires its handlers after the constructor returns.
    queueMicrotask(() => socket.onopen?.({}));
    return socket;
  } as unknown as SocketConstructor;
}

let wired = false;

async function ensureWire(answer?: (cmd: string, args: Record<string, unknown>) => unknown) {
  if (answer) answers.push(answer);
  if (wired) return;
  const globals = globalThis as unknown as { WebSocket: unknown };
  globals.WebSocket = scriptedSocket();
  const { connect } = await import("../platform/ipc");
  await connect("main");
  wired = true;
}

test("deploymentConnection maps each server kind as the reference's deploymentConnection does", () => {
  expect(deploymentConnection(server())).toEqual({ kind: "sftp", ssh: "prod-host" });
  expect(deploymentConnection(server({ kind: "local" }))).toEqual({ kind: "local" });
  expect(
    deploymentConnection(server({ kind: "ftp", ftp: { host: "ftp.example", port: 21, user: "u", passive: true } })),
  ).toEqual({
    kind: "ftp",
    server: "prod",
    secure: false,
    ftp: { host: "ftp.example", port: 21, user: "u", passive: true },
  });
  expect(
    deploymentConnection(server({ kind: "ftps", ftp: { host: "ftp.example", port: null, user: "", passive: false } })),
  ).toEqual({
    kind: "ftp",
    server: "prod",
    secure: true,
    ftp: { host: "ftp.example", port: null, user: "", passive: false },
  });
  // A server whose settings carry no connection answers null, not a guess.
  expect(deploymentConnection(server({ sshConfig: "" }))).toBe(null);
  expect(deploymentConnection(server({ kind: "ftp" }))).toBe(null);
});

test("compareWithServer reads both texts through the wire and labels the sides", async () => {
  await ensureWire();
  calls = [];
  const preview = await compareWithServer(server(), "/p", "/p/src/a.rs");
  expect(preview).toEqual({
    kind: "text",
    local: "local",
    remote: "remote",
    localLabel: "Local: src/a.rs",
    remoteLabel: "Production: /srv/src/a.rs",
    title: "src/a.rs",
  });
  expect(calls.map((c) => c.cmd)).toEqual(["deploy_compare", "fs_probe", "remote_read_bytes", "fs_read_text"]);
  const compare = calls[0]?.args ?? {};
  expect(compare.path).toBe("/p/src/a.rs");
  expect(compare.server).toBe("prod");
  expect(typeof compare.request).toBe("number");
  expect(calls[2]?.args).toEqual({
    connection: { kind: "sftp", ssh: "prod-host" },
    path: "/srv/src/a.rs",
    maxBytes: 8 * 1024 * 1024,
  });
});

test("compareWithServer refuses a file the server does not cover", async () => {
  await ensureWire(() => []);
  const preview = await compareWithServer(server(), "/p", "/p/src/a.rs");
  expect(preview).toEqual({ kind: "noCoverage" });
});

test("compareWithServer opens a local-only file against an empty remote side", async () => {
  calls = [];
  await ensureWire((cmd) => (cmd === "deploy_compare" ? [{ ...entry, remote: null, status: "localOnly" }] : undefined));
  const preview = await compareWithServer(server(), "/p", "/p/src/a.rs");
  expect(preview).toEqual({
    kind: "text",
    local: "local",
    remote: "",
    localLabel: "Local: src/a.rs",
    remoteLabel: "Production: (does not exist)",
    title: "src/a.rs",
  });
  expect(calls.map((c) => c.cmd)).toEqual(["deploy_compare", "fs_probe", "fs_read_text"]);
});

test("compareWithServer refuses a server whose settings carry no connection", async () => {
  await ensureWire();
  calls = [];
  const preview = await compareWithServer(server({ sshConfig: "" }), "/p", "/p/src/a.rs");
  expect(preview).toEqual({ kind: "noConnection" });
  expect(calls).toEqual([]);
});

test("compareWithServer refuses a binary or oversized side with the reference's own gates", async () => {
  calls = [];
  await ensureWire((cmd) => (cmd === "fs_probe" ? { size: 4, binary: true, tooLarge: false } : undefined));
  expect(await compareWithServer(server(), "/p", "/p/src/a.rs")).toEqual({ kind: "binary" });
  await ensureWire((cmd) => (cmd === "fs_probe" ? { size: 4, binary: false, tooLarge: true } : undefined));
  expect(await compareWithServer(server(), "/p", "/p/src/a.rs")).toEqual({ kind: "tooLarge" });
  await ensureWire(() => [{ ...entry, remote: { size: 9 * 1024 * 1024, mtime: 90 } }]);
  expect(await compareWithServer(server(), "/p", "/p/src/a.rs")).toEqual({ kind: "tooLarge" });
  // A binary head on the remote side, once the local probe is text.
  await ensureWire((cmd) =>
    cmd === "remote_read_bytes" ? b64("\u0000\u0001\u0002\u0003\u0000\u0000\ufffd\u0010") : undefined,
  );
  expect(await compareWithServer(server(), "/p", "/p/src/a.rs")).toEqual({ kind: "binary" });
});
