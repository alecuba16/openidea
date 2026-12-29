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

test("vcs.clone draws the dialog, derives the folder from the URL and sends the wire's arguments", async () => {
  const app = await harness();
  await app.press("label:Run vcs.clone");
  await app.waitFor("text:Clone Repository");
  // The scripted picker answers Browse with /work, the parent the dialog joins.
  await app.press("label:Browse");
  await app.waitFor("text:/work");
  // The harness's scripted picker chose /work, so the Directory row is the
  // join the reference's `dir` computes.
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
