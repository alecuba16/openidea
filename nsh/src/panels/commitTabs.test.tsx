/**
 * The Commit window's Shelf and Stash tabs, driven over a scripted
 * `openidea-server` (`commitTabsHarness.tsx`): each entry's tree of files, the
 * shelf's diff over `vcs_shelf_diff`, the stash's over `vcs_file_at` at the
 * stash commit and its base, and the unified rows the preview draws.
 */
import { expect, open, test } from "nsh/test";

type Call = { cmd: string; args: Record<string, unknown> };

async function app() {
  const a = await open("../../commitTabsHarness.tsx", { width: 1200, height: 800 });
  await a.waitFor("id:commit-tabs-harness-ready");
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
      const cmd = rest.slice(0, space);
      const args = JSON.parse(rest.slice(space + 1)) as Record<string, unknown>;
      return { cmd, args };
    });
}

test("the Shelf tab expands a shelf into its files", async () => {
  const a = await app();
  await a.press("label:Shelf");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "vcs_shelves"));
  await a.waitFor("text:testshelf");
  expect(a.shows("text:testshelf")).toBe(true);
  expect(a.shows("text:a.txt")).toBe(true);
});

test("selecting a shelved file loads its diff over vcs_shelf_diff and draws the unified rows", async () => {
  const a = await app();
  await a.press("label:Shelf");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "vcs_shelves"));
  await a.press("text:a.txt");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "vcs_shelf_diff"));
  const diff = wire(a)
    .filter((c) => c.cmd === "vcs_shelf_diff")
    .pop();
  expect(diff?.args.id).toBe("testshelf");
  // The two texts are laid into unified rows by vcs_diff_hunks.
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "vcs_diff_hunks"));
  await a.waitFor("text:alpha changed");
  expect(a.shows("text:alpha changed")).toBe(true);
});

test("the Stash tab expands a stash into its tracked files and selects load both revisions", async () => {
  const a = await app();
  await a.press("label:Stash");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "vcs_stashes"));
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "vcs_commit_files"));
  await a.waitFor("text:stash@{0}");
  expect(a.shows("text:stash@{0}")).toBe(true);
  await a.press("text:a.txt");
  // Both sides of the stash's file diff come over vcs_file_at.
  await a.waitUntil(() => wire(a).filter((c) => c.cmd === "vcs_file_at").length >= 2);
  await a.waitFor("text:alpha changed");
  expect(a.shows("text:alpha changed")).toBe(true);
});

test("the Commit tab groups the changes by directory by default", async () => {
  const a = await app();
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "vcs_status"));
  await a.waitFor("text:Staged Changes");
  // The staged file sits under its group, the unstaged under theirs with
  // one row per directory and single-directory chains compacted.
  const texts = a.texts();
  const order = ["Staged Changes", "a.txt", "Unstaged Changes", "newdir", "src", "lib", "b.ts", "c.ts", "d.txt"];
  let at = 0;
  for (const label of order) {
    const found = texts.indexOf(label, at);
    expect(found).toBeGreaterThan(at - 1);
    at = found + 1;
  }
});

test("View Options turns the directory nesting off, the staging groups stay", async () => {
  const a = await app();
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "vcs_status"));
  await a.waitFor("text:Staged Changes");
  await a.press("label:View Options");
  await a.waitFor("text:Directory");
  await a.press("text:Directory");
  await a.waitUntil(() => !a.shows("text:lib"));
  // The staging groups stay; the directory rows go, the files flatten.
  expect(a.shows("text:Staged Changes")).toBe(true);
  expect(a.shows("text:Unstaged Changes")).toBe(true);
  expect(a.shows("text:src")).toBe(false);
  expect(a.shows("text:newdir")).toBe(true);
  expect(a.shows("text:b.ts")).toBe(true);
});

test("View Options groups by module above the directories", async () => {
  const a = await app();
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "vcs_status"));
  await a.waitFor("text:Staged Changes");
  await a.press("label:View Options");
  // The module item shows once project_roots reported the roots.
  await a.waitFor("text:Module");
  await a.press("text:Module");
  await a.waitUntil(() => {
    const texts = a.texts();
    const staged = texts.indexOf("Staged Changes");
    const module = texts.indexOf("fixture", staged);
    return module > staged && module < texts.indexOf("a.txt", staged);
  });
});
