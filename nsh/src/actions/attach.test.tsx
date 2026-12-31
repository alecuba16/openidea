/**
 * `project.attach` ("Attach Project…"), the wave 26 lane 4 id: a chosen
 * folder goes over `workspace_attach` (`always` / `project_host`,
 * commands.snap:1317), the shell re-reads the project through
 * `project_current` as the reference's `attachProject` does
 * (`features/app/windows.ts:262`), and a folder the tree cannot draw ends in
 * the honest notice instead of a silent pretend.
 *
 * The picker is injected, so the tests script it (as lane 1's `openProject`
 * tests do); the wire is a scripted socket, as `appWindow.test.tsx` drives
 * `settings_set`.
 */
import { expect, test } from "nsh/test";
import { getAction, runAction } from "../platform/actions";
import { clearNotifications, notifications } from "../platform/notifications";
import { projectNameOverride } from "../platform/session";
import { projectRoot } from "../panels/projectRoot";
import { selectedPath } from "../panels/project";
import { attachNotice, attachable, registerAttachProjectActions, type FolderPicker } from "./attachProject";

test("registers project.attach with the reference's own title", () => {
  const undo = registerAttachProjectActions(async () => null);
  expect(getAction("project.attach")?.id).toBe("project.attach");
  expect(getAction("project.attach")?.title).toBe("Attach Project…");
  undo();
  expect(getAction("project.attach")).toBeUndefined();
});

test("attachable refuses empty paths, no project, and the root itself", () => {
  expect(attachable(null, "/p/app")).toBe(false);
  expect(attachable("/p/other", null)).toBe(false);
  expect(attachable("/p/app", "/p/app")).toBe(false);
  // A trailing slash is not a different folder.
  expect(attachable("/p/app/", "/p/app")).toBe(false);
  expect(attachable("/p/other", "/p/app")).toBe(true);
});

test("attachNotice names the folder and the tree's limit", () => {
  expect(attachNotice("/p/other")).toBe(
    "Attached /p/other. This shell's project tree shows only the primary project, so the attached folder is not drawn.",
  );
});

/**
 * A scripted `openidea-server` socket, as `openProject.test.ts` drives it:
 * `connect` seals the module to its first socket, so one fake serves all.
 */
const wireCalls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
/** What `workspace_attach` refuses the next call with, null to accept it. */
let attachRefusal: string | null = null;
/** What `project_current` answers once an attach lands. */
const currentAnswer: unknown = { root: "/p/app", name: "app", displayName: "app, other" };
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
      if (frame.cmd === "workspace_attach" && attachRefusal) {
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id: frame.id,
            ok: false,
            error: { kind: "workspace", message: attachRefusal },
          }),
        });
        return;
      }
      const data =
        frame.cmd === "workspace_attach" ? projectRoot() : frame.cmd === "project_current" ? currentAnswer : [];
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

/** The titles the action hands the picker, as the reference's dialog names it. */
const pickerCalls: Array<{ title: string; start?: string }> = [];

/** A picker that answers the given paths in order; null answers a cancel. */
function scriptedPick(paths: (string | null)[]): FolderPicker {
  let next = 0;
  return async (title: string, start?: string) => {
    pickerCalls.push({ title, start });
    return paths[next++] ?? null;
  };
}

test("a chosen folder attaches over the wire and the shell re-reads the project", async () => {
  await ensureWire();
  wireCalls.length = 0;
  pickerCalls.length = 0;
  clearNotifications();
  projectRoot.set("/p/app");
  projectNameOverride.set(null);
  const undo = registerAttachProjectActions(scriptedPick(["/p/other"]));
  try {
    await runAction("project.attach");
  } finally {
    undo();
  }
  expect(pickerCalls).toEqual([{ title: "Attach Project…", start: "/p/app" }]);
  const attach = wireCalls.find((c) => c.cmd === "workspace_attach");
  expect(attach?.args.path).toBe("/p/other");
  expect(wireCalls.some((c) => c.cmd === "project_current")).toBe(true);
  expect(projectNameOverride()).toBe("app, other");
  expect(projectRoot()).toBe("/p/app");
  // A folder outside the root has no row, so the attach ends in the honest notice.
  expect(notifications()[0]?.text).toBe(attachNotice("/p/other"));
});

test("a cancel sends nothing over the wire", async () => {
  await ensureWire();
  wireCalls.length = 0;
  pickerCalls.length = 0;
  clearNotifications();
  projectRoot.set("/p/app");
  const undo = registerAttachProjectActions(scriptedPick([null]));
  try {
    await runAction("project.attach");
  } finally {
    undo();
  }
  expect(pickerCalls).toEqual([{ title: "Attach Project…", start: "/p/app" }]);
  expect(wireCalls).toHaveLength(0);
  expect(notifications()).toHaveLength(0);
});

test("the primary root picked again is a no-op: no wire call", async () => {
  await ensureWire();
  wireCalls.length = 0;
  clearNotifications();
  projectRoot.set("/p/app");
  const undo = registerAttachProjectActions(scriptedPick(["/p/app"]));
  try {
    await runAction("project.attach");
    expect(wireCalls).toHaveLength(0);
    expect(notifications()).toHaveLength(0);
  } finally {
    undo();
  }
});

test("a refused attach reports the wire's own message", async () => {
  await ensureWire();
  attachRefusal = "Trust the project before attaching it";
  wireCalls.length = 0;
  clearNotifications();
  projectRoot.set("/p/app");
  const undo = registerAttachProjectActions(scriptedPick(["/p/other"]));
  try {
    await runAction("project.attach");
    expect(notifications()[0]?.text).toBe("Trust the project before attaching it");
    // The refusal stopped the chain before the project was re-read.
    expect(wireCalls.some((c) => c.cmd === "project_current")).toBe(false);
  } finally {
    attachRefusal = null;
    undo();
  }
});

test("without a project the action says so instead of attaching", async () => {
  await ensureWire();
  wireCalls.length = 0;
  pickerCalls.length = 0;
  clearNotifications();
  const was = projectRoot();
  projectRoot.set(null);
  const undo = registerAttachProjectActions(scriptedPick(["/p/other"]));
  try {
    await runAction("project.attach");
    expect(notifications()[0]?.text).toBe("No project open");
    expect(wireCalls).toHaveLength(0);
    // The `when` clause's spirit: no project means the picker never opened.
    expect(pickerCalls).toHaveLength(0);
  } finally {
    projectRoot.set(was);
    undo();
  }
});

test("a folder inside the root is revealed in the tree instead of notified", async () => {
  await ensureWire();
  wireCalls.length = 0;
  pickerCalls.length = 0;
  clearNotifications();
  projectRoot.set("/p/app");
  const undo = registerAttachProjectActions(scriptedPick(["/p/app/src"]));
  try {
    await runAction("project.attach");
    // The reveal path: the tree drew the attached folder, so no notice.
    expect(notifications()).toHaveLength(0);
    expect(selectedPath()).toBe("/p/app/src");
  } finally {
    undo();
  }
});
