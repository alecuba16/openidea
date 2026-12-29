/**
 * The svn dialogs: the reference's own rules, pinned where a port is easiest
 * to get wrong. The URL and revision validation are the wire's contract (a
 * refused value must not reach `svn_relocate` or `svn_update_options`), the
 * notices are the reference's wording, and the depth rows are its labels.
 *
 * The mounted part runs against `svnHarness.tsx`: a scripted backend over a
 * fake WebSocket, where the four `svn.*` actions are driven end to end and
 * the frames they send are read back, so an argument the wire does not know
 * (a renamed flag, a missing `request` id) fails here instead of on a real
 * server.
 */
import { expect, open, test } from "nsh/test";
import {
  DEPTH_OPTIONS,
  repositoryUrlError,
  revisionError,
  unlockedText,
  updatedText,
  type SvnUpdateResult,
} from "./svnDialog";

test("the reference's URL rule: a scheme then something, nothing else", () => {
  expect(repositoryUrlError("https://svn.example.org/repo")).toBeNull();
  expect(repositoryUrlError("  http://x/y  ")).toBeNull();
  expect(repositoryUrlError("svn+ssh://host/trunk")).toBeNull();
  // A bare host, a path and an empty value are all refused.
  expect(repositoryUrlError("svn.example.org/repo")).toBe("Enter a repository URL");
  expect(repositoryUrlError("")).toBe("Enter a repository URL");
  expect(repositoryUrlError("https://")).toBe("Enter a repository URL");
});

test("the revision field accepts HEAD and numbers, refuses the rest", () => {
  expect(revisionError("")).toBeNull();
  expect(revisionError("HEAD")).toBeNull();
  expect(revisionError("head")).toBeNull();
  expect(revisionError(" 42 ")).toBeNull();
  expect(revisionError("r42")).toBe("Enter HEAD or a numeric revision");
  expect(revisionError("4.2")).toBe("Enter HEAD or a numeric revision");
});

test("the unlock notice counts, singular when it is one file", () => {
  expect(unlockedText(1)).toBe("Unlocked 1 file");
  expect(unlockedText(3)).toBe("Unlocked 3 files");
});

test("the update notice warns on conflicts, else names the revision", () => {
  const base: SvnUpdateResult = {
    revision: 5,
    updated: 2,
    added: 0,
    deleted: 0,
    merged: 0,
    conflicted: 0,
    output: [],
  };
  expect(updatedText(base)).toEqual({ kind: "info", text: "Updated to r5" });
  expect(updatedText({ ...base, revision: null })).toEqual({ kind: "info", text: "Updated working copy" });
  expect(updatedText({ ...base, conflicted: 2 })).toEqual({
    kind: "warn",
    text: "Update finished with 2 conflicts",
  });
});

test("the depth rows carry the reference's four values and labels", () => {
  expect(DEPTH_OPTIONS.map((o: { value: string }) => o.value)).toEqual(["infinity", "immediates", "files", "empty"]);
  expect(DEPTH_OPTIONS[0]!.title).toBe("Fully recursive (infinity)");
  expect(DEPTH_OPTIONS[3]!.title).toBe("Only this item (empty)");
});

/**
 * The four dialogs end to end, over the harness's scripted backend. Each
 * step reads a sent frame back, so the argument names are checked against
 * what the wire declares, not what the dialog happens to spell.
 */
async function harness() {
  const app = await open("../../svnHarness.tsx", { width: 800, height: 600, network: "live" });
  // The harness registers actions and plants a document at boot; the first
  // step waits for its quiet, as the steps runner's own wrapper does.
  await app.wait(1200);
  await app.waitFor("text:lock");
  return app;
}

/** The frame text of the command `cmd` once it has been sent. */
async function sentFrame(app: Awaited<ReturnType<typeof harness>>, cmd: string): Promise<string> {
  await app.waitUntil(() => app.texts().some((t) => t.startsWith(`cmd ${cmd} `)));
  return app.texts().find((t) => t.startsWith(`cmd ${cmd} `)) ?? "";
}

test("svn.lock draws the reference's dialog and sends the wire's arguments", async () => {
  const app = await harness();
  await app.press("label:Run svn.lock");
  await app.waitFor("text:Lock Files");
  // The comment field and the steal checkbox are the reference's own rows.
  expect(app.shows("label:Lock comment")).toBe(true);
  expect(app.shows("text:Steal existing locks")).toBe(true);
  await app.type("label:Lock comment", "held while editing");
  await app.submit("label:Lock comment");
  await app.press("label:Steal existing locks");
  await app.press("label:Lock");
  const frame = await sentFrame(app, "svn_lock");
  expect(frame).toContain("cmd svn_lock ");
  expect(JSON.parse(frame.slice("cmd svn_lock ".length))).toEqual({
    paths: ["/work/repo/src/main.rs"],
    comment: "held while editing",
    steal: true,
  });
});

test("svn.unlock draws the force row and sends the force flag", async () => {
  const app = await harness();
  await app.press("label:Run svn.unlock");
  await app.waitFor("text:Unlock File");
  expect(app.shows("text:Break existing locks owned by other users (--force)"));
  await app.press("label:Break existing locks owned by other users");
  await app.press("label:Unlock");
  const frame = await sentFrame(app, "svn_unlock");
  expect(frame).toContain("cmd svn_unlock ");
  expect(JSON.parse(frame.slice("cmd svn_unlock ".length))).toEqual({
    paths: ["/work/repo/src/main.rs"],
    force: true,
  });
});

test("svn.relocate prefills from svn_repository_info and sends the typed URL", async () => {
  const app = await harness();
  await app.press("label:Run svn.relocate");
  await app.waitFor("text:Relocate Working Copy");
  // The prefill: the wire's own answer, not a placeholder.
  expect(app.shows("text:https://svn.example.org/repo")).toBe(true);
  // The typed URL replaces the prefill, as selecting it and typing does.
  await app.clear("label:New URL of the working copy");
  await app.type("label:New URL of the working copy", "https://svn2.example.org/repo");
  await app.submit("label:New URL of the working copy");
  await app.press("label:Relocate");
  const info = await sentFrame(app, "svn_repository_info");
  expect(info).toContain("cmd svn_repository_info ");
  expect(JSON.parse(info.slice("cmd svn_repository_info ".length))).toEqual({ repo: "/work/repo" });
  const frame = await sentFrame(app, "svn_relocate");
  expect(frame).toContain("cmd svn_relocate ");
  expect(JSON.parse(frame.slice("cmd svn_relocate ".length))).toEqual({
    repo: "/work/repo",
    url: "https://svn2.example.org/repo",
  });
});

test("svn.updateOptions streams the log lines and sends the options the wire takes", async () => {
  const app = await harness();
  await app.press("label:Run svn.updateOptions");
  await app.waitFor("text:Update Directory");
  // The depth field, the two flag rows and the streamed log are the reference's own.
  expect(app.shows("text:Update depth permanently (--set-depth)")).toBe(true);
  expect(app.shows("text:Ignore externals")).toBe(true);
  await app.press("label:Ignore externals");
  await app.press("label:Update");
  const frame = await sentFrame(app, "svn_update_options");
  expect(frame).toContain("cmd svn_update_options ");
  const args = JSON.parse(frame.slice("cmd svn_update_options ".length)) as {
    repo: string;
    request: number;
    paths: string[];
    options: { revision: string | null; depth: string; setDepth: boolean; ignoreExternals: boolean };
  };
  expect(args.repo).toBe("/work/repo");
  expect(args.request).toBeGreaterThan(0);
  expect(args.paths).toEqual(["/work/repo/src/main.rs"]);
  expect(args.options).toEqual({
    revision: null,
    depth: "infinity",
    setDepth: false,
    ignoreExternals: true,
  });
  // The streamed lines crossed the channel: the dialog closes on success as
  // the reference's does, so the harness echoes what it delivered.
  await app.waitUntil(() => app.texts().some((t) => t === "out At revision 5."));
  expect(app.texts()).toContain("out Updating '.':");
});

test("the open file is what the path dialogs act on", async () => {
  // The harness plants it through the tab state, which is what `svnTargetPath`
  // reads; the rule itself is that no open file means nothing to act on.
  const { svnTargetPath: target } = await import("./svnDialog");
  const { appendAndFocus } = await import("../editor/tabs");
  appendAndFocus({
    id: 2,
    path: "/work/repo/src/lib.rs",
    text: "",
    version: 1,
    language: "rust",
    dirty: false,
    readOnly: false,
  });
  expect(target()).toBe("/work/repo/src/lib.rs");
});
