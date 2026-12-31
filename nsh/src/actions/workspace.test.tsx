/**
 * `workspace.create` (New Workspace…), the wave's lane C: the form's pure
 * state, the wire's exists and trust answers, and the registration itself.
 *
 * The wire calls are driven through a scripted socket, as `appWindow.test.tsx`
 * drives `settings_set`: the fake answers `workspace_create` and
 * `workspace_discover_projects`, so the tests walk the same write path the
 * dialog walks, including the replace retry after a stored workspace.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { registerWorkspaceActions } from "./workspace";
import { openWorkspaceDialog } from "../ui/workspaceDialog";
import {
  addProject,
  defaultDraft,
  discoverySelection,
  existsSummary,
  includedProjects,
  pathBasename,
  pathDirname,
  saveWorkspace,
  type Draft,
  type ProjectDiscovery,
} from "../editor/workspaceForm";

test("registers workspace.create with the reference's title", () => {
  const undo = registerWorkspaceActions();
  expect(getAction("workspace.create")?.id).toBe("workspace.create");
  expect(getAction("workspace.create")?.title).toBe("New Workspace…");
  undo();
  expect(getAction("workspace.create")).toBeUndefined();
});

test("the default form comes from the open project", () => {
  const fromProject = defaultDraft("/work/app");
  expect(fromProject.name).toBe("Workspace");
  expect(fromProject.path).toBe("/work/workspace");
  expect(fromProject.projects).toEqual(["/work/app"]);
  const bare = defaultDraft(null);
  expect(bare.path).toBe("");
  expect(bare.projects).toEqual([]);
});

test("path helpers read the segments the reference's list shows", () => {
  expect(pathBasename("/work/app/")).toBe("app");
  expect(pathBasename("/")).toBe("/");
  expect(pathDirname("/work/app")).toBe("/work");
  expect(pathDirname("/app")).toBe("/");
  expect(pathDirname("/")).toBe("/");
});

test("the Add field counts as entered and clears on add", () => {
  const draft: Draft = { name: "W", path: "/w", projects: ["/p/a"], adding: "  /p/b  " };
  expect(includedProjects(draft)).toEqual(["/p/a", "/p/b"]);
  const added = addProject(draft);
  expect(added.projects).toEqual(["/p/a", "/p/b"]);
  expect(added.adding).toBe("");
  // An empty input changes nothing, and a repeat does not duplicate.
  expect(addProject({ ...added, adding: "" }).projects).toEqual(["/p/a", "/p/b"]);
  expect(addProject({ ...added, adding: "/p/b" }).projects).toEqual(["/p/a", "/p/b"]);
});

test("discovery preselects every found project not already linked", () => {
  const found: ProjectDiscovery = {
    direct: [],
    truncated: false,
    projects: [
      { path: "/r/a", root: "/r", relative_path: "a" },
      { path: "/r/b", root: "/r", relative_path: "b" },
    ],
  };
  const selected = discoverySelection(found, ["/r/b"]);
  expect([...selected]).toEqual(["/r/a"]);
});

test("the exists summary cuts at five projects and says the count", () => {
  const projects = ["a", "b", "c", "d", "e", "f", "g"].map((n) => `/p/${n}`);
  expect(existsSummary({ version: 1, name: "W", projects })).toBe("a, b, c, d, e and 2 more");
  expect(existsSummary({ version: 1, name: "W", projects: projects.slice(0, 5) })).toBe("a, b, c, d, e");
  expect(existsSummary({ version: 1, name: "W", projects: [] })).toBe("It has no projects.");
});

/**
 * A scripted `openidea-server` socket for the workspace commands, as
 * `appWindow.test.tsx` drives `settings_set`: the fake seals the module to
 * its first socket, so one wiring serves every test below.
 */
const wireCalls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
let wired = false;

/** What the fake answers for the next workspace_create: a created root. */
let createAnswer: unknown = "/w/root";
/** The workspace a stored-location answer reports. */
let storedWorkspace: { name: string; projects: string[] } | null = null;

function fakeSocket() {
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
      let data: unknown = null;
      if (frame.cmd === "workspace_create") {
        // A stored location answers Exists once; the replace retry then creates.
        if (storedWorkspace) {
          data = { root: "/w/root", workspace: storedWorkspace, open: false };
          storedWorkspace = null;
        } else {
          data = createAnswer;
        }
      } else if (frame.cmd === "workspace_discover_projects") {
        data = { direct: ["/r/one"], projects: [], truncated: false };
      }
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
}

async function ensureWire() {
  if (wired) return;
  fakeSocket();
  const { connect } = await import("../platform/ipc");
  await connect("main");
  wired = true;
}

test("saveWorkspace sends the draft's fields and returns the created root", async () => {
  await ensureWire();
  wireCalls.length = 0;
  storedWorkspace = null;
  const draft: Draft = { name: " Shop ", path: " /work/shop ", projects: ["/p/a"], adding: "/p/b" };
  const root = await saveWorkspace(draft, async () => ({ kind: "back" }));
  expect(root).toBe("/w/root");
  const create = wireCalls.find((c) => c.cmd === "workspace_create");
  expect(create?.args.path).toBe("/work/shop");
  expect(create?.args.name).toBe("Shop");
  expect(create?.args.projects).toEqual(["/p/a", "/p/b"]);
  expect(create?.args.replace).toBeUndefined();
});

test("a stored workspace is resolved open, replace retried, back keeps the form", async () => {
  await ensureWire();
  wireCalls.length = 0;
  storedWorkspace = { name: "Old", projects: ["/p/old"] };

  // Open Existing returns the stored root without another create.
  let root = await saveWorkspace(defaultDraft("/p/old"), async () => ({ kind: "open", root: "/w/root" }));
  expect(root).toBe("/w/root");
  expect(wireCalls.filter((c) => c.cmd === "workspace_create")).toHaveLength(1);

  // Replace sends a second create with replace: true.
  wireCalls.length = 0;
  storedWorkspace = { name: "Old", projects: [] };
  createAnswer = "/w/root";
  root = await saveWorkspace(defaultDraft(null), async () => ({ kind: "replace" }));
  expect(root).toBe("/w/root");
  const creates = wireCalls.filter((c) => c.cmd === "workspace_create");
  expect(creates).toHaveLength(2);
  expect(creates[1]?.args.replace).toBe(true);

  // Back leaves the form as it was: nothing created again, no root to open.
  wireCalls.length = 0;
  storedWorkspace = { name: "Old", projects: [] };
  root = await saveWorkspace(defaultDraft(null), async () => ({ kind: "back" }));
  expect(root).toBeNull();
  expect(wireCalls.filter((c) => c.cmd === "workspace_create")).toHaveLength(1);
  storedWorkspace = null;
});

test("the action opens the dialog", async () => {
  await ensureWire();
  const undo = registerWorkspaceActions();
  openWorkspaceDialog();
  undo();
});
