/**
 * The svn dialogs: the reference's own rules, pinned where a port is easiest
 * to get wrong. The URL and revision validation are the wire's contract (a
 * refused value must not reach `svn_relocate` or `svn_update_options`), the
 * notices are the reference's wording, and the depth rows are its labels.
 *
 * The mounted part runs against `svnHarness.tsx`: a scripted backend over a
 * fake WebSocket, where the `svn.*` actions are driven end to end and the
 * frames they send are read back, so an argument the wire does not know
 * (a renamed flag, a missing `request` id) fails here instead of on a real
 * server.
 */
import { expect, open, test } from "nsh/test";
import {
  DEPTH_OPTIONS,
  EXPORT_DEPTH_OPTIONS,
  SWITCH_DEPTH_OPTIONS,
  branchChoiceOptions,
  svnRevisionError,
  repositoryUrlError,
  revisionError,
  switchUrlError,
  unlockedText,
  updatedText,
  type SvnBranchLayout,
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

test("the switch depth rows are the reference's: keep current first, then the four", () => {
  expect(SWITCH_DEPTH_OPTIONS.map((o: { value: string }) => o.value)).toEqual([
    "working",
    "infinity",
    "immediates",
    "files",
    "empty",
  ]);
  expect(SWITCH_DEPTH_OPTIONS[0]!.title).toBe("Working copy depth (keep current)");
});

// The reference's own layout, as `svn_branch_layout` serializes it: trunk,
// a branch and a tag.
const layout: SvnBranchLayout = {
  currentUrl: "https://svn.example.org/repo/trunk",
  repositoryRoot: "https://svn.example.org/repo",
  trunkUrl: "https://svn.example.org/repo/trunk",
  branchLocations: ["https://svn.example.org/repo/branches"],
  branches: [
    { name: "feat", url: "https://svn.example.org/repo/branches/feat", kind: "branch", revision: 5, timeMs: 0 },
    { name: "v1", url: "https://svn.example.org/repo/tags/v1", kind: "tag", revision: 3, timeMs: 0 },
  ],
};

test("known branches list trunk first, then branch and tag entries with the reference's labels", () => {
  expect(branchChoiceOptions(layout)).toEqual([
    { value: "https://svn.example.org/repo/trunk", title: "trunk (https://svn.example.org/repo/trunk)" },
    { value: "https://svn.example.org/repo/branches/feat", title: "branch: feat" },
    { value: "https://svn.example.org/repo/tags/v1", title: "tag: v1" },
  ]);
  // A refused layout draws no select, not an empty picker.
  expect(branchChoiceOptions(null)).toEqual([]);
});

test("the export depth rows are the reference's SVN_DEPTH_OPTIONS labels", () => {
  expect(EXPORT_DEPTH_OPTIONS.map((o: { value: string }) => o.value)).toEqual([
    "infinity",
    "immediates",
    "files",
    "empty",
  ]);
  expect(EXPORT_DEPTH_OPTIONS[0]!.title).toBe("Infinity (full recursion)");
  expect(EXPORT_DEPTH_OPTIONS[3]!.title).toBe("Empty (target only)");
});

test("the export revision rule takes a date, unlike the update dialog's", () => {
  expect(svnRevisionError("")).toBeNull();
  expect(svnRevisionError("HEAD")).toBeNull();
  expect(svnRevisionError(" 42 ")).toBeNull();
  expect(svnRevisionError("{2026-12-29}")).toBeNull();
  expect(svnRevisionError("{2026-12-29T10:30Z}")).toBeNull();
  expect(svnRevisionError("r42")).toBe("Enter HEAD, a numeric revision, or {YYYY-MM-DD}");
  expect(svnRevisionError("yesterday")).toBe("Enter HEAD, a numeric revision, or {YYYY-MM-DD}");
});

test("the switch URL rule matches the reference: a scheme then something", () => {
  expect(switchUrlError("https://svn.example.org/repo/branches/feat")).toBeNull();
  expect(switchUrlError("  svn+ssh://host/trunk  ")).toBeNull();
  expect(switchUrlError("")).toBe("Enter a valid Subversion repository URL");
  expect(switchUrlError("repo/branches/feat")).toBe("Enter a valid Subversion repository URL");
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

test("svn.switchUrl fills the picker from svn_branch_layout and sends the wire's arguments", async () => {
  const app = await harness();
  await app.press("label:Run svn.switchUrl");
  await app.waitFor("text:Switch Working Copy URL");
  // The layout answered, so the Known Branches row draws: a picker with real
  // choices, not an empty select. The engine's headless run cannot open a
  // Select popup, so the choices themselves are pinned by the unit tests.
  expect(app.shows("text:Known Branches")).toBe(true);
  await app.clear("label:To URL");
  await app.type("label:To URL", "https://svn.example.org/repo/branches/feat");
  await app.submit("label:To URL");
  // The prefill came from the layout's current URL; the typed URL replaces it.
  await app.press("label:Ignore ancestry");
  await app.press("label:Switch");
  const layoutFrame = await sentFrame(app, "svn_branch_layout");
  expect(layoutFrame).toContain("cmd svn_branch_layout ");
  const layoutArgs = JSON.parse(layoutFrame.slice("cmd svn_branch_layout ".length)) as {
    request: number;
    repo: string;
  };
  expect(layoutArgs.request).toBeGreaterThan(0);
  expect(layoutArgs.repo).toBe("/work/repo");
  const frame = await sentFrame(app, "svn_switch_url");
  expect(frame).toContain("cmd svn_switch_url ");
  const args = JSON.parse(frame.slice("cmd svn_switch_url ".length)) as {
    request: number;
    repo: string;
    url: string;
    revision: string | null;
    depth: string | null;
    ignoreAncestry: boolean;
  };
  expect(args.request).toBeGreaterThan(0);
  expect(args.repo).toBe("/work/repo");
  expect(args.url).toBe("https://svn.example.org/repo/branches/feat");
  expect(args.revision).toBeNull();
  expect(args.depth).toBeNull();
  expect(args.ignoreAncestry).toBe(true);
});

test("the switch dialog takes the reference's date revision form, as its export dialog does", async () => {
  const app = await harness();
  await app.press("label:Run svn.switchUrl");
  await app.waitFor("text:Switch Working Copy URL");
  await app.clear("label:To URL");
  await app.type("label:To URL", "https://svn.example.org/repo/branches/feat");
  await app.clear("label:Revision");
  await app.type("label:Revision", "{2026-12-29}");
  await app.submit("label:Revision");
  await app.press("label:Switch");
  // The reference's validateSvnRevision accepts the date form, so the wire is asked.
  const frame = await sentFrame(app, "svn_switch_url");
  const args = JSON.parse(frame.slice("cmd svn_switch_url ".length)) as { revision: string | null };
  expect(args.revision).toBe("{2026-12-29}");
});

test("svn.switchUrl refuses an invalid URL without asking the wire", async () => {
  const app = await harness();
  await app.press("label:Run svn.switchUrl");
  await app.waitFor("text:Switch Working Copy URL");
  await app.clear("label:To URL");
  await app.type("label:To URL", "not-a-url");
  await app.submit("label:To URL");
  await app.press("label:Switch");
  expect(app.shows("text:Enter a valid Subversion repository URL")).toBe(true);
  expect(app.texts().some((t) => t.startsWith("cmd svn_switch_url "))).toBe(false);
});

test("svn.export draws the reference's rows and fills its destination from the picker", async () => {
  const app = await harness();
  await app.press("label:Run svn.export");
  await app.waitFor("text:Export from Subversion");
  // The reference's own rows: source, destination, revision, depth, the two
  // checkboxes and the picker button on the destination.
  expect(app.shows("label:From URL / Path")).toBe(true);
  expect(app.shows("label:To directory")).toBe(true);
  expect(app.shows("label:Revision")).toBe(true);
  expect(app.shows("text:Depth")).toBe(true);
  expect(app.shows("text:Ignore externals")).toBe(true);
  expect(app.shows("text:Overwrite existing files")).toBe(true);
  // The picker's chosen folder lands in the destination row, as the
  // reference's `open({directory:true})` fill does.
  await app.press("label:Choose export destination");
  expect(app.shows("text:/\\/work\\/exports/")).toBe(true);
  await app.type("label:From URL / Path", "https://svn.example.org/repo/trunk");
  await app.submit("label:From URL / Path");
  await app.press("label:Ignore externals");
  await app.press("label:Overwrite existing files");
  await app.press("label:Export");
  const frame = await sentFrame(app, "svn_export");
  expect(frame).toContain("cmd svn_export ");
  const args = JSON.parse(frame.slice("cmd svn_export ".length)) as {
    request: number;
    source: string;
    dest: string;
    revision: string | null;
    depth: string;
    ignoreExternals: boolean;
    overwrite: boolean;
  };
  expect(args.request).toBeGreaterThan(0);
  expect(args.source).toBe("https://svn.example.org/repo/trunk");
  expect(args.dest).toBe("/work/exports");
  expect(args.revision).toBeNull();
  expect(args.depth).toBe("infinity");
  expect(args.ignoreExternals).toBe(true);
  expect(args.overwrite).toBe(true);
  // The export's own streamed lines crossed the channel; the harness echoes
  // them, as the dialog closes on success like the reference's does.
  await app.waitUntil(() => app.texts().some((t) => t === "out Export completed."));
  expect(app.texts()).toContain("out Exported revision 7.");
});

test("svn.export refuses a missing source with the reference's own string", async () => {
  const app = await harness();
  await app.press("label:Run svn.export");
  await app.waitFor("text:Export from Subversion");
  await app.press("label:Choose export destination");
  await app.press("label:Export");
  expect(app.shows("text:Enter a Subversion URL or working copy path to export")).toBe(true);
  expect(app.texts().some((t) => t.startsWith("cmd svn_export "))).toBe(false);
});

test("svn.export refuses a missing destination with the reference's own string", async () => {
  const app = await harness();
  await app.press("label:Run svn.export");
  await app.waitFor("text:Export from Subversion");
  await app.type("label:From URL / Path", "https://svn.example.org/repo/trunk");
  await app.submit("label:From URL / Path");
  await app.press("label:Export");
  expect(app.shows("text:Select a destination directory")).toBe(true);
  expect(app.texts().some((t) => t.startsWith("cmd svn_export "))).toBe(false);
});

test("svn.export refuses a bad revision with the reference's own string", async () => {
  const app = await harness();
  await app.press("label:Run svn.export");
  await app.waitFor("text:Export from Subversion");
  await app.press("label:Choose export destination");
  await app.type("label:From URL / Path", "https://svn.example.org/repo/trunk");
  await app.submit("label:From URL / Path");
  await app.type("label:Revision", "yesterday");
  await app.submit("label:Revision");
  await app.press("label:Export");
  expect(app.shows("text:Enter HEAD, a numeric revision, or {YYYY-MM-DD}")).toBe(true);
  expect(app.texts().some((t) => t.startsWith("cmd svn_export "))).toBe(false);
});

test("svn.export keeps a bad revision after a failed export is reported", async () => {
  const app = await harness();
  await app.press("label:Run svn.export");
  await app.waitFor("text:Export from Subversion");
  await app.press("label:Choose export destination");
  await app.type("label:From URL / Path", "https://svn.example.org/repo/missing");
  await app.submit("label:From URL / Path");
  await app.press("label:Export");
  // The wire's refusal is the failure row, not the wire's own JSON, and the
  // dialog stays open for the fix, as the reference's does.
  await app.waitUntil(() => app.shows("text:svn export failed: repository not found"));
  await app.type("label:Revision", "yesterday");
  await app.submit("label:Revision");
  await app.press("label:Export");
  expect(app.shows("text:Enter HEAD, a numeric revision, or {YYYY-MM-DD}")).toBe(true);
  const frames = app.texts().filter((t) => t.startsWith("cmd svn_export "));
  expect(frames.length).toBe(1);
});
