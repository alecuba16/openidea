/**
 * The five menu ids wave 24 ported into the shell's registration:
 * `file.new`, `github.openInBrowser`, `vcs.operations`,
 * `deployment.configure`, `file.newProjectsSettings`.
 *
 * Registration, titles and honest blockers are checked as unit tests (the
 * wire ones through a scripted socket, as `appWindow.test.tsx` drives
 * `settings_set`); the paths a headless run cannot walk because nothing can
 * press the text prompt's OK or the picker's row (the created-file chain, the
 * picker's choice) are driven through the harness `menusHarness.tsx` in the
 * `open` tests below.
 */
import { expect, open, test } from "nsh/test";
import { getAction, runAction } from "../platform/actions";
import { clearNotifications, notifications } from "../platform/notifications";
import { registerShellMenuActions } from "./shell";
import { projectRoot } from "../panels/projectRoot";
import { createFileAt, folderForNew } from "../panels/project";
import { applyProjectInfo, projectPath, projectNameOverride } from "../platform/session";

test("registers the six ids with the reference's titles", () => {
  const undo = registerShellMenuActions();
  const titles: Record<string, string> = {
    "file.new": "New…",
    "file.renameProject": "Rename Project…",
    "github.openInBrowser": "Open on GitHub",
    "vcs.operations": "VCS Operations…",
    "deployment.configure": "Deployment Configuration…",
    "file.newProjectsSettings": "Settings for New Projects…",
  };
  for (const [id, title] of Object.entries(titles)) {
    expect(getAction(id)?.id).toBe(id);
    expect(getAction(id)?.title).toBe(title);
  }
  undo();
  for (const id of Object.keys(titles)) expect(getAction(id)).toBeUndefined();
});

/**
 * A scripted `openidea-server` socket, as `appWindow.test.tsx` drives the
 * settings store: `gh_availability` answers ready (or not, for the blocker
 * case), `vcs_status` answers a repo or refuses (the not-a-repo case), and
 * every invoke is recorded so the tests see exactly what ran.
 */
const wireCalls: string[] = [];
let ghReady = true;
let repoIsGit = true;
/** Whether `fs_create_file` succeeds, for the refused-create case. */
let acceptCreates = true;

function fakeMenuSocket() {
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
      wireCalls.push(`${frame.cmd}:${JSON.stringify(frame.args ?? {})}`);
      let ok = true;
      let data: unknown = null;
      if (frame.cmd === "gh_availability") {
        data = ghReady
          ? { kind: "ready", repo: { url: "https://github.com/me/app" }, login: "me" }
          : { kind: "no_token" };
      } else if (frame.cmd === "vcs_status") {
        ok = repoIsGit;
        data = repoIsGit ? [] : null;
      } else if (frame.cmd === "fs_read_dir") {
        data = [];
      } else if (frame.cmd === "fs_create_file") {
        ok = acceptCreates;
      }
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok,
          data,
          error: ok
            ? undefined
            : frame.cmd === "fs_create_file"
              ? { kind: "fs", message: "the create was refused" }
              : { kind: "git", message: "project is not a git repository" },
        }),
      });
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

let wired = false;
async function ensureWire() {
  if (wired) return;
  fakeMenuSocket();
  const { connect } = await import("../platform/ipc");
  await connect("main");
  wired = true;
}

test("file.new without a project says so instead of guessing a folder", async () => {
  const undo = registerShellMenuActions();
  const was = projectRoot();
  projectRoot.set(null);
  clearNotifications();
  wireCalls.length = 0;
  await runAction("file.new");
  expect(notifications()[0]?.text).toBe("No project open");
  // The prompt never opened: no wire call ran.
  expect(wireCalls.length).toBe(0);
  projectRoot.set(was);
  undo();
});

test("folderForNew reads the tree's rules: dir is itself, file its parent, none the root", () => {
  const root = "/p/app";
  const was = projectRoot();
  projectRoot.set(root);
  // The cache only knows the root's children after a load, and this unit run
  // never loads one, so every path reads by the fallback rule.
  expect(folderForNew(null)).toBe(root);
  // An unknown path is a file's: its parent, the safe choice either way.
  expect(folderForNew(`${root}/src/lib.rs`)).toBe(`${root}/src`);
  expect(folderForNew(`${root}/main.rs`)).toBe(root);
  expect(folderForNew(`${root}/src`)).toBe(root);
  projectRoot.set(null);
  expect(folderForNew(root)).toBe(null);
  projectRoot.set(was);
});

test("applyProjectInfo keeps the server's naming rules", () => {
  const wasPath = projectPath();
  const wasOverride = projectNameOverride();
  // A named project overrides the folder-derived name.
  applyProjectInfo({ root: "/p/app", name: "Renamed", displayName: "Renamed, other" });
  expect(projectNameOverride()).toBe("Renamed, other");
  // A project the server names by its folder keeps the path-derived name.
  applyProjectInfo({ root: "/p/app", name: "app", displayName: "app" });
  expect(projectNameOverride()).toBe(null);
  projectPath.set(wasPath);
  projectNameOverride.set(wasOverride);
});

test("file.renameProject without a project says so instead of prompting", async () => {
  const undo = registerShellMenuActions();
  const was = projectRoot();
  projectRoot.set(null);
  clearNotifications();
  wireCalls.length = 0;
  await runAction("file.renameProject");
  expect(notifications()[0]?.text).toBe("No project open");
  expect(wireCalls.length).toBe(0);
  projectRoot.set(was);
  undo();
});

test("createFileAt creates through fs_create_file and reports a refusal", async () => {
  await ensureWire();
  acceptCreates = true;
  const path = await createFileAt("/p/app", "lib.rs");
  expect(path).toBe("/p/app/lib.rs");
  expect(wireCalls.some((c) => c.startsWith("fs_create_file:"))).toBe(true);
  // A refused create returns null and says so: the honest failure path.
  acceptCreates = false;
  clearNotifications();
  const refused = await createFileAt("/p/app", "taken.rs");
  expect(refused).toBe(null);
  expect(notifications()[0]?.text).toBe("the create was refused");
  acceptCreates = true;
});

test("github.openInBrowser warns when GitHub is not available", async () => {
  await ensureWire();
  ghReady = false;
  const undo = registerShellMenuActions();
  clearNotifications();
  await runAction("github.openInBrowser");
  expect(notifications()[0]?.text).toBe("GitHub is not available: no_token");
  undo();
  ghReady = true;
});

test("vcs.operations without a repo names the blocker honestly", async () => {
  await ensureWire();
  repoIsGit = false;
  const undo = registerShellMenuActions();
  clearNotifications();
  wireCalls.length = 0;
  await runAction("vcs.operations");
  expect(notifications()[0]?.text).toBe("Not a git repository, and Create Repository is not available here");
  // Only the probe ran; the picker never opened.
  expect(wireCalls).toEqual(["vcs_status:{}"]);
  repoIsGit = true;
  undo();
});

/** The harness run: the app world, where the prompt, picker and dialog draw. */
async function app() {
  const a = await open("../../menusHarness.tsx", { width: 1000, height: 700 });
  await a.waitFor("id:menus-harness-ready");
  return a;
}

test("file.new asks for the name and a cancel sends nothing", async () => {
  const a = await app();
  a.onDialog((dialog) => {
    // The reference's beginNew(file) prompt: its own title.
    expect(dialog.title).toBe("New File");
    expect(dialog.buttons).toEqual(["OK", "Cancel"]);
    return "Cancel";
  });
  await a.press("label:Run file.new");
  // Cancelled: no create was asked of the backend.
  expect(a.texts().some((t) => t.startsWith("fs_create_file"))).toBe(false);
});

test("github.openInBrowser opens the repository's page when no PR is selected", async () => {
  const a = await app();
  await a.press("label:Run github.openInBrowser");
  await a.waitUntil(() => a.openedUrls().length > 0);
  expect(a.openedUrls()).toEqual(["https://github.com/me/app"]);
});

test("vcs.operations offers the Git operations in the reference's order", async () => {
  const a = await app();
  await a.press("label:Run vcs.operations");
  await a.waitFor("text:VCS Operations");
  // The picker's rows: the ordered ids, each with its registered title.
  for (const title of [
    "Commit",
    "Rollback",
    "Show History",
    "Annotate with Git Blame",
    "Show Diff",
    "Compare with Branch",
    "Branches",
    "Push",
    "Stash Changes",
    "Unstash Changes",
    "Worktrees",
    "Add to VCS",
  ])
    expect(a.shows(`text:${title}`)).toBe(true);
  // Choosing Push runs it: the query narrows the rows, Enter picks the top one,
  // and the wire records the `vcs_remote` invoke.
  await a.type("label:VCS Operations", "push");
  await a.submit("label:VCS Operations");
  await a.waitUntil(() => a.texts().some((t) => t.startsWith("vcs_remote:")));
  const call = a.texts().find((t) => t.startsWith("vcs_remote:"));
  expect(call).toContain('"op":{"op":"push"');
});

test("deployment.configure opens Settings at the deployment page", async () => {
  const a = await app();
  await a.press("label:Run deployment.configure");
  await a.waitFor("text:Deployment");
  expect(a.shows("text:This project")).toBe(true);
  // The scope's own command ran, not the global layer's.
  expect(a.texts().some((t) => t.startsWith("settings_get:"))).toBe(true);
});

test("file.newProjectsSettings opens the global languages page", async () => {
  const a = await app();
  await a.press("label:Run file.newProjectsSettings");
  await a.waitFor("text:Languages");
  expect(a.shows("text:All projects")).toBe(true);
  expect(a.texts().some((t) => t.startsWith("settings_get_global:"))).toBe(true);
});

test("file.renameProject renames through the wire and re-titles the shell", async () => {
  const a = await app();
  a.onDialog((dialog) => {
    // The reference's prompt, empty allowed: the folder name is the default.
    expect(dialog.title).toBe("Rename Project");
    return "OK";
  });
  await a.press("label:Run file.renameProject");
  await a.waitUntil(() => a.texts().some((t) => t.startsWith("project_rename:")));
  // The empty answer went over the wire, and the server's own naming is
  // what the shell now shows.
  expect(a.texts().some((t) => t === 'project_rename:{"name":""}')).toBe(true);
  await a.waitFor("text:Project renamed to Renamed");
});
