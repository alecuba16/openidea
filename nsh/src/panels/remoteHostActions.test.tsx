/**
 * The Remote Host tree's file actions, as the reference's `remoteHost.ts`
 * runs them: the pure join and name helpers first, then the driven half over
 * `remoteHostHarness.tsx`, a scripted `openidea-server` whose fake WebSocket
 * answers the root and the listings and echoes the write and transfer wires.
 * The name prompts go through the panel's test seam, because a headless run
 * auto-cancels an `AlertDialog` the test cannot type into; the delete
 * confirmation is answered through `onDialog`, as `tabs.test.tsx` answers
 * close asks, and the file pickers through the panel's picker seam, since a
 * headless run cannot open a native picker.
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

test("the row menu offers the reference's transfers", async () => {
  const a = await app();
  await a.waitFor("text:docs");
  await a.rightClick("text:docs");
  await a.waitFor("text:Upload Files…");
  expect(a.texts()).toContain("Upload Folder…");
  expect(a.texts()).toContain("Download to…");
  // The background menu keeps the transfers too: no row under the pointer
  // uploads into the root and downloads a copy of it.
  await a.press("label:Off menu");
  a.rightClick("label:Off menu");
  await a.waitFor("text:Upload Files…");
  await expect(a.press("text:Download to…")).resolves.toBe(undefined);
});

test("Upload Files… sends the picked paths into the row's folder and reloads it", async () => {
  const a = await app();
  await a.waitFor("text:README.md");
  // A file row uploads into its parent, the reference's `dest`.
  await a.rightClick("text:README.md");
  await a.waitFor("text:Upload Files…");
  await a.press("text:Upload Files…");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "remote_upload_into"));
  const upload = wire(a).find((c) => c.cmd === "remote_upload_into");
  expect(upload?.args.paths).toEqual(["/tmp/pick-a.txt", "/tmp/pick-b.txt"]);
  expect(upload?.args.target).toBe("/");
  expect(upload?.args.replace).toBe(false);
  await a.waitFor("text:Uploaded: 2 file(s)");
  // The folder reloads after the transfer, so the uploaded names show.
  await a.waitFor("text:pick-a.txt");
});

test("Upload Files… asks Replace Existing Files? when a name collides", async () => {
  const refused = await app();
  await refused.waitFor("text:README.md");
  // Land the picked names once, so the next upload of them collides.
  await refused.rightClick("text:README.md");
  await refused.waitFor("text:Upload Files…");
  await refused.press("text:Upload Files…");
  await refused.waitUntil(() => wire(refused).some((c) => c.cmd === "remote_upload_into"));
  let asked = 0;
  refused.onDialog((dialog) => {
    asked += 1;
    expect(dialog.title).toBe("Replace Existing Files?");
    return "Cancel";
  });
  await refused.rightClick("text:README.md");
  await refused.waitFor("text:Upload Files…");
  await refused.press("text:Upload Files…");
  // The ask itself is what the test waits for: a cancelled upload sends
  // nothing further to observe.
  await refused.waitUntil(() => asked > 0);
  const uploads = wire(refused).filter((c) => c.cmd === "remote_upload_into");
  expect(uploads).toHaveLength(1);
  expect(uploads.every((c) => c.args.replace === false)).toBe(true);
});

test("Replace confirms the upload and sends replace", async () => {
  const a = await app();
  await a.waitFor("text:README.md");
  await a.rightClick("text:README.md");
  await a.waitFor("text:Upload Files…");
  await a.press("text:Upload Files…");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "remote_upload_into"));
  a.onDialog(() => "Replace");
  await a.rightClick("text:README.md");
  await a.waitFor("text:Upload Files…");
  await a.press("text:Upload Files…");
  await a.waitUntil(() => wire(a).filter((c) => c.cmd === "remote_upload_into").length >= 2);
  const uploads = wire(a).filter((c) => c.cmd === "remote_upload_into");
  expect(uploads[1]?.args.replace).toBe(true);
});

test("Upload Folder… sends the picked folder as its one path", async () => {
  const a = await app();
  await a.waitFor("text:docs");
  // A folder row uploads into itself.
  await a.rightClick("text:docs");
  await a.waitFor("text:Upload Folder…");
  await a.press("text:Upload Folder…");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "remote_upload_into"));
  const upload = wire(a).find((c) => c.cmd === "remote_upload_into");
  expect(upload?.args.paths).toEqual(["/tmp/pick-folder"]);
  expect(upload?.args.target).toBe("/docs");
  await a.waitFor("text:Uploaded: 1 file(s)");
});

test("Download to… sends the row's path into the picked local folder", async () => {
  const a = await app();
  await a.waitFor("text:README.md");
  await a.rightClick("text:README.md");
  await a.waitFor("text:Download to…");
  await a.press("text:Download to…");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "remote_download_into"));
  const download = wire(a).find((c) => c.cmd === "remote_download_into");
  expect(download?.args.paths).toEqual(["/README.md"]);
  expect(download?.args.target).toBe("/tmp/downloads");
  await a.waitFor("text:Downloaded: 1 file(s)");
});

test("a background Download to… downloads a copy of the whole root", async () => {
  const a = await app();
  await a.waitFor("text:README.md");
  a.rightClick("label:Off menu");
  await a.waitFor("text:Download to…");
  await a.press("text:Download to…");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "remote_download_into"));
  const download = wire(a).find((c) => c.cmd === "remote_download_into");
  expect(download?.args.paths).toEqual(["/"]);
  expect(download?.args.target).toBe("/tmp/downloads");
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
