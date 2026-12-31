/**
 * The clone dialog end to end, against `cloneHarness.tsx`'s scripted
 * backend: the frames the dialog sends are read back so the wire's own
 * argument names are checked (a renamed `dest`, a missing `request` fails
 * here, not on a real server), a cancelled clone sends `cancel_request`
 * with the running id, a failed clone shows the server's own message, and
 * a finished clone opens the cloned folder through `open_project`. The
 * picker is scripted through the dialog's test seam, so the real
 * `folderPicker` browser is not what these tests drive.
 */
import { expect, open, test } from "nsh/test";

async function harness() {
  const app = await open("../../cloneHarness.tsx", { width: 800, height: 600, network: "live" });
  await app.wait(1200);
  await app.waitFor("text:clone");
  return app;
}

/** The frame text of the command `cmd` once it has been sent. */
async function sentFrame(app: Awaited<ReturnType<typeof harness>>, cmd: string): Promise<string> {
  await app.waitUntil(() => app.texts().some((t) => t.startsWith(`cmd ${cmd} `)));
  return app.texts().find((t) => t.startsWith(`cmd ${cmd} `)) ?? "";
}

test("vcs.clone draws the reference chrome: sidebar, VCS selector, derived Directory and the wire's arguments", async () => {
  const app = await harness();
  await app.press("label:Run vcs.clone");
  await app.waitFor("text:Clone Repository");
  // The sidebar's two sources, as the reference's clone-source list.
  expect(app.shows("label:Repository URL")).toBe(true);
  expect(app.shows("label:GitHub")).toBe(true);
  // The VCS selector and the reference's own labels.
  expect(app.shows("text:Version control:")).toBe(true);
  expect(app.shows("text:Directory:")).toBe(true);
  expect(app.shows("text:Shallow clone with a history truncated to")).toBe(true);
  // The scripted picker answers Browse with /work, the parent the dialog joins.
  await app.press("label:Browse");
  await app.waitFor("text:/work");
  await app.type("label:URL", "https://github.com/user/other.git");
  await app.submit("label:URL");
  await app.press("label:Clone");
  const frame = await sentFrame(app, "vcs_clone");
  const args = JSON.parse(frame.slice("cmd vcs_clone ".length)) as {
    request: number;
    url: string;
    dest: string;
    depth: number | null;
    githubLogin: string | null;
  };
  expect(args.request).toBeGreaterThan(0);
  expect(args.url).toBe("https://github.com/user/other.git");
  expect(args.dest).toBe("/work/other");
  expect(args.depth).toBeNull();
  expect(args.githubLogin).toBeNull();
  // The streamed lines crossed the channel and the clone finished.
  await app.waitUntil(() => app.texts().some((t) => t === "out done"));
  // The cloned folder opens, as the reference's `openCloned` opens it: the
  // wire frame, not the balloon, is the durable proof.
  const opened = await sentFrame(app, "open_project");
  expect(JSON.parse(opened.slice("cmd open_project ".length))).toEqual({ path: "/work/other" });
});

test("a typed Directory overrides the derived one and Browse goes back to deriving", async () => {
  const app = await harness();
  await app.press("label:Run vcs.clone");
  await app.waitFor("text:Clone Repository");
  await app.press("label:Browse");
  await app.waitFor("text:/work");
  await app.type("label:URL", "https://github.com/user/repo.git");
  await app.submit("label:URL");
  // The Directory row carries the derived value first.
  expect(app.value("label:Directory")).toBe("/work/repo");
  await app.clear("label:Directory");
  await app.type("label:Directory", "/somewhere/typed");
  await app.submit("label:Directory");
  expect(app.value("label:Directory")).toBe("/somewhere/typed");
  await app.press("label:Clone");
  const frame = await sentFrame(app, "vcs_clone");
  const args = JSON.parse(frame.slice("cmd vcs_clone ".length)) as { dest: string };
  expect(args.dest).toBe("/somewhere/typed");
  // Browse resets the typed directory, as the reference's `browse` clears `customDir`.
  await app.press("label:Run vcs.cloneProject");
  await app.waitFor("text:Clone Repository");
  await app.press("label:Browse");
  await app.waitFor("text:/work");
  await app.type("label:URL", "https://github.com/user/repo.git");
  await app.submit("label:URL");
  expect(app.value("label:Directory")).toBe("/work/repo");
});

test("a shallow clone sends the parsed depth and an invalid depth refuses", async () => {
  const app = await harness();
  await app.press("label:Run vcs.clone");
  await app.waitFor("text:Clone Repository");
  await app.press("label:Browse");
  await app.waitFor("text:/work");
  await app.type("label:URL", "https://github.com/user/repo.git");
  await app.submit("label:URL");
  await app.press("label:Shallow clone with a history truncated to");
  await app.clear("label:Clone depth");
  await app.type("label:Clone depth", "2");
  await app.submit("label:Clone depth");
  await app.press("label:Clone");
  const frame = await sentFrame(app, "vcs_clone");
  const args = JSON.parse(frame.slice("cmd vcs_clone ".length)) as { depth: number | null };
  expect(args.depth).toBe(2);
  await app.waitUntil(() => app.texts().some((t) => t === "out done"));
});

test("a cancelled clone stops through cancel_request and says so", async () => {
  const app = await harness();
  await app.press("label:Hang the clone");
  await app.waitFor("text:Clone Repository");
  // The scripted picker answers Browse with /work, the parent the dialog joins.
  await app.press("label:Browse");
  await app.waitFor("text:/work");
  await app.type("label:URL", "https://github.com/user/repo.git");
  await app.submit("label:URL");
  await app.press("label:Clone");
  // The clone hangs, so Cancel stops it through the running request id.
  await app.press("label:Cancel");
  const frame = await sentFrame(app, "cancel_request");
  const args = JSON.parse(frame.slice("cmd cancel_request ".length)) as { id: number };
  expect(args.id).toBeGreaterThan(0);
  await app.waitUntil(() => app.texts().some((t) => t === "Clone cancelled"));
});

test("Run in Background moves the hung clone behind the dialog instead of cancelling it", async () => {
  const app = await harness();
  await app.press("label:Hang the clone");
  await app.waitFor("text:Clone Repository");
  await app.press("label:Browse");
  await app.waitFor("text:/work");
  await app.type("label:URL", "https://github.com/user/repo.git");
  await app.submit("label:URL");
  await app.press("label:Clone");
  await app.waitFor("label:Run in Background");
  await app.press("label:Run in Background");
  const frame = await sentFrame(app, "vcs_clone_background");
  const args = JSON.parse(frame.slice("cmd vcs_clone_background ".length)) as { request: number };
  expect(args.request).toBeGreaterThan(0);
  // The dialog went away and the clone was never cancelled.
  await app.waitUntil(() => !app.shows("text:Clone Repository"));
  expect(app.texts().some((t) => t.startsWith("cmd cancel_request"))).toBe(false);
});

test("a failed clone shows the server's own message", async () => {
  const app = await harness();
  await app.press("label:Fail the clone");
  await app.waitFor("text:Clone Repository");
  // The scripted picker answers Browse with /work, the parent the dialog joins.
  await app.press("label:Browse");
  await app.waitFor("text:/work");
  await app.type("label:URL", "https://github.com/user/repo.git");
  await app.submit("label:URL");
  await app.press("label:Clone");
  await app.waitUntil(() => app.texts().some((t) => t === "repository not found"));
  // The dialog stays open with the failure, as the reference's does.
  expect(app.shows("text:Clone Repository")).toBe(true);
});

test("the GitHub pane lists the account's repositories and a pick fills the URL", async () => {
  const app = await harness();
  await app.press("label:Ready the gh account");
  await app.press("label:Run vcs.clone");
  await app.waitFor("text:Clone Repository");
  // The pane loads on mount, as the reference's GitHub source does.
  await app.press("label:GitHub");
  await app.waitUntil(() => app.texts().some((t) => t === "me/app"));
  expect(app.shows("text:me")).toBe(true);
  // A pick sets the URL, and the derived Directory follows it, as the reference's onUrl.
  await app.press("label:me/app");
  await app.press("label:Repository URL");
  expect(app.value("label:URL")).toBe("https://github.com/me/app.git");
  expect(app.value("label:Directory")).toBe("app");
});

test("the Subversion side keeps the reference's empty state and an inert Check Out", async () => {
  const app = await harness();
  // The engine's headless run cannot open a Select popup, so the Subversion
  // side is reached the way the reference's command palette does: `vcs.clone`
  // with an svn URL, which `showCloneDialog` maps to the Subversion system.
  await app.press("label:Run vcs.clone with an svn URL");
  await app.waitUntil(() => app.texts().some((t) => t === "Repositories:"));
  await app.waitUntil(() => app.texts().some((t) => t === "No repository locations added."));
  expect(app.shows("text:URL:")).toBe(false);
  // Check Out is inert without a repository selected, as the reference's is.
  expect(app.enabled("label:Check Out")).toBe(false);
});
