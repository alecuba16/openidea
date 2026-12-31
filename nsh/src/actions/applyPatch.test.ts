/**
 * `vcs.applyPatch` ("Apply Patch…"), the wave 28 lane C id: pick a file
 * through the injected picker, read it with `vcs_read_patch`, then apply it
 * with the clipboard variant's wire and notifications
 * (`vcs.applyPatchFromClipboard`, `src/actions/shell.ts:925`).
 *
 * The picker is injected and the wire is a scripted socket, as
 * `openProject.test.ts` drives both: the default is lane A's `pickFile`, so
 * these tests script the picker instead of opening its dialog.
 */
import { expect, test } from "nsh/test";
import { getAction, runAction } from "../platform/actions";
import { registerApplyPatchActions, APPLY_PATCH_TITLE, PATCH_EXTENSIONS, type PatchPicker } from "./applyPatch";
import { notifications } from "../platform/notifications";
import { projectRoot } from "../panels/projectRoot";

test("registers the id with the reference's own title", () => {
  const undo = registerApplyPatchActions(async () => null);
  expect(getAction("vcs.applyPatch")?.title).toBe(APPLY_PATCH_TITLE);
  expect(APPLY_PATCH_TITLE).toBe("Apply Patch…");
  undo();
  expect(getAction("vcs.applyPatch")).toBeUndefined();
});

/**
 * A scripted `openidea-server` socket, shared by the wiring tests below:
 * `connect` seals the module to its first socket, so one fake serves all.
 */
const wireCalls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
/** What `vcs_read_patch` answers for the next call: text, or a refusal. */
let readText: string | null = null;
let refuseRead = false;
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
      wireCalls.push({ cmd: frame.cmd, args: frame.args ?? {} });
      if (frame.cmd === "vcs_read_patch" && refuseRead) {
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id: frame.id,
            ok: false,
            error: { kind: "host", message: "the patch was refused" },
          }),
        });
        return;
      }
      const data =
        frame.cmd === "vcs_read_patch"
          ? readText
          : frame.cmd === "vcs_apply_patch"
            ? { applied: ["/f/a"], conflicts: [] }
            : null;
      socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
    },
    close() {},
  };
  const globals = globalThis as unknown as { WebSocket: unknown };
  function FakeSocket() {
    queueMicrotask(() => socket.onopen?.({}));
    return socket;
  }
  globals.WebSocket = FakeSocket;
  const { connect } = await import("../platform/ipc");
  await connect("main");
  wired = true;
}

/** What the action handed the picker: its title, start and extensions. */
const pickerCalls: Array<{ title: string; start?: string; extensions?: string[] }> = [];

/** A picker that answers the given paths in order; null answers a cancel. */
function scriptedPick(paths: (string | null)[]): PatchPicker {
  let next = 0;
  return async (title: string, start?: string, extensions?: string[]) => {
    pickerCalls.push({ title, start, extensions });
    return paths[next++] ?? null;
  };
}

async function run(path: string | null) {
  const undo = registerApplyPatchActions(scriptedPick([path]));
  try {
    await runAction("vcs.applyPatch");
  } finally {
    undo();
  }
}

test("a picked patch is read then applied, with the reference's filter and notifications", async () => {
  await ensureWire();
  wireCalls.length = 0;
  pickerCalls.length = 0;
  notifications.set([]);
  projectRoot.set("/p/current");
  readText = "diff --git a/f b/f\n";
  await run("/p/fix.patch");
  expect(pickerCalls).toEqual([{ title: "Apply Patch…", start: "/p/current", extensions: PATCH_EXTENSIONS }]);
  // The wire's first call is the status bar's own `lsp_servers` (module
  // init), so the vcs commands are what these assertions read.
  const vcs = wireCalls.filter((c) => c.cmd.startsWith("vcs_"));
  expect(vcs.map((c) => c.cmd)).toEqual(["vcs_read_patch", "vcs_apply_patch"]);
  const read = vcs[0];
  expect(read.args).toEqual({ path: "/p/fix.patch" });
  const apply = vcs[1];
  expect(apply.args).toEqual({ repo: null, patch: readText, paths: null });
  expect(notifications().some((n) => n.text === "Applied to 1 file(s)")).toBe(true);
});

test("an empty patch file says so and never applies", async () => {
  await ensureWire();
  wireCalls.length = 0;
  notifications.set([]);
  readText = "  \n";
  await run("/p/empty.patch");
  expect(wireCalls.filter((c) => c.cmd.startsWith("vcs_")).map((c) => c.cmd)).toEqual(["vcs_read_patch"]);
  expect(notifications().some((n) => n.text === "The patch file is empty")).toBe(true);
});

test("a refused read reports the wire's own message, not a silent nothing", async () => {
  await ensureWire();
  wireCalls.length = 0;
  notifications.set([]);
  refuseRead = true;
  try {
    await run("/p/missing.patch");
    expect(wireCalls.filter((c) => c.cmd.startsWith("vcs_")).map((c) => c.cmd)).toEqual(["vcs_read_patch"]);
    expect(notifications().some((n) => n.text === "the patch was refused")).toBe(true);
  } finally {
    refuseRead = false;
  }
});

test("a cancel sends nothing over the wire", async () => {
  await ensureWire();
  wireCalls.length = 0;
  await run(null);
  expect(wireCalls).toHaveLength(0);
});
