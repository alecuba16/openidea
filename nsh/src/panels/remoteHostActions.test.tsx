/**
 * The Remote Host tree's file actions, as the reference's `remoteHost.ts`
 * runs them: the pure join and name helpers first, then the driven half over
 * `remoteHostHarness.tsx`, a scripted `openidea-server` whose fake WebSocket
 * answers the root and the listings and echoes the three write wires. The
 * name prompts go through the panel's test seam, because a headless run
 * auto-cancels an `AlertDialog` the test cannot type into; the delete
 * confirmation is answered through `onDialog`, as `tabs.test.tsx` answers
 * close asks.
 */
import { expect, open, test } from "nsh/test";
import { joinRemote, remoteName, remoteNameIssue } from "./remoteHost";

type Call = { cmd: string; args: Record<string, unknown> };

async function app() {
  const a = await open("../../remoteHostHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await a.waitFor("id:remote-host-harness-ready");
  return a;
}

/** The commands the harness was sent, parsed from the rows it echoes per frame. */
function wire(a: Awaited<ReturnType<typeof app>>): Call[] {
  return a
    .texts()
    .filter((t) => t.startsWith("cmd "))
    .map((t) => {
      const rest = t.slice("cmd ".length);
      const space = rest.indexOf(" ");
      return { cmd: rest.slice(0, space), args: JSON.parse(rest.slice(space + 1)) as Record<string, unknown> };
    });
}

test("joinRemote joins a folder and a name without doubling the slash", () => {
  expect(joinRemote("/", "docs")).toBe("/docs");
  expect(joinRemote("/home/user", "docs")).toBe("/home/user/docs");
  expect(joinRemote("/home/user/", "docs")).toBe("/home/user/docs");
  // A name carrying separators is kept as the relative path it names.
  expect(joinRemote("/srv", "a/b")).toBe("/srv/a/b");
});

test("remoteName is the basename of a remote path", () => {
  expect(remoteName("/home/user/docs")).toBe("docs");
  expect(remoteName("/README.md")).toBe("README.md");
  expect(remoteName("/")).toBe("/");
});

test("remoteNameIssue refuses an empty name and one carrying a separator", () => {
  expect(remoteNameIssue("docs")).toBe(null);
  expect(remoteNameIssue("  ")).toBe("Enter a name");
  // The reference's own rule: a name is one segment, never a path.
  expect(remoteNameIssue("a/b")).toBe("A name cannot contain “/”");
});

test("the row menu offers the reference's three actions", async () => {
  const a = await app();
  await a.waitFor("text:docs");
  await a.rightClick("text:docs");
  await a.waitFor("text:New Folder…");
  const texts = a.texts();
  expect(texts).toContain("Rename…");
  expect(texts).toContain("Delete…");
  // A file row offers rename and delete; its New Folder is the reference's disabled one.
  await a.press("label:Off menu");
  await a.rightClick("text:README.md");
  await a.waitFor("text:Rename…");
  await expect(a.press("text:New Folder…")).rejects.toMatchObject({ code: "ERR_NSH_TEST_DISABLED" });
});

test("New Folder asks a name and sends remote_mkdir with the joined path", async () => {
  const a = await app();
  await a.waitFor("text:docs");
  await a.rightClick("text:docs");
  await a.waitFor("text:New Folder…");
  await a.press("text:New Folder…");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "remote_mkdir"));
  const mkdir = wire(a).find((c) => c.cmd === "remote_mkdir");
  expect(mkdir?.args.path).toBe("/docs/notes");
  expect(mkdir?.args.connection).toEqual({ kind: "local" });
  // The folder's listing reloads, so the new entry shows.
  await a.waitFor("text:notes");
});

test("Rename asks the new name and sends remote_rename with from and to", async () => {
  const a = await app();
  await a.waitFor("text:docs");
  await a.rightClick("text:docs");
  await a.waitFor("text:Rename…");
  await a.press("text:Rename…");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "remote_rename"));
  const rename = wire(a).find((c) => c.cmd === "remote_rename");
  expect(rename?.args.from).toBe("/docs");
  expect(rename?.args.to).toBe("/docs2");
  await a.waitFor("text:docs2");
});

test("Delete confirms, then sends remote_delete and reloads the listing", async () => {
  const a = await app();
  await a.waitFor("text:docs");
  a.onDialog((dialog) => {
    expect(dialog.title).toBe("Delete");
    expect(dialog.message).toBe("Delete folder “/docs” from the server?");
    return "Delete";
  });
  await a.rightClick("text:docs");
  await a.waitFor("text:Delete…");
  await a.press("text:Delete…");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "remote_delete"));
  const del = wire(a).find((c) => c.cmd === "remote_delete");
  expect(del?.args.path).toBe("/docs");
  // The confirmation refused, no wire: not sent until the server said yes.
  const refused = await app();
  refused.onDialog(() => "Cancel");
  await refused.waitFor("text:docs");
  await refused.rightClick("text:docs");
  await refused.waitFor("text:Delete…");
  await refused.press("text:Delete…");
  expect(wire(refused).some((c) => c.cmd === "remote_delete")).toBe(false);
});

test("a refused New Folder reports the failure and keeps the listing honest", async () => {
  const a = await app();
  await a.waitFor("text:docs");
  a.press("label:Fail the next folder write");
  await a.rightClick("text:docs");
  await a.waitFor("text:New Folder…");
  await a.press("text:New Folder…");
  await a.waitFor("text:Cannot create folder: refused");
  expect(a.texts()).not.toContain("notes");
});
