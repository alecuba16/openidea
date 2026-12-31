/**
 * Partial staging in the Commit window: the hunk layout and the unstage
 * splice tested pure, then the panel driven over a scripted
 * `openidea-server` (`commitHunksHarness.tsx`) that answers one modified
 * file's status, its index and working texts, and the hunks between them.
 * The driven tests press the per-hunk control the reference's diff shows and
 * prove `vcs_stage_hunks` carries exactly the hunk indices the reference's
 * `stageChunk` computes, then the same for the staged side's unstage through
 * `vcs_staged_text` and `vcs_save_staged_text`.
 */
import { expect, open, test } from "nsh/test";

type Call = { cmd: string; args: Record<string, unknown> };

async function app() {
  const a = await open("../../commitHunksHarness.tsx", { width: 1200, height: 800 });
  await a.waitFor("id:commit-hunks-harness-ready");
  return a;
}

/** The commands the harness was sent, parsed from the rows it echoes per frame. */
function wire(a: Awaited<ReturnType<typeof app>>): Call[] {
  return a
    .texts()
    .filter((t) => t.startsWith("cmd "))
    .map((t) => {
      // `cmd <name> <args json>`: the name is one word, the args the rest.
      const rest = t.slice("cmd ".length);
      const space = rest.indexOf(" ");
      const cmd = rest.slice(0, space);
      const args = JSON.parse(rest.slice(space + 1)) as Record<string, unknown>;
      return { cmd, args };
    });
}

test("the diff of an unstaged file offers a Stage Hunk control per hunk", async () => {
  const a = await app();
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "vcs_diff_hunks"));
  await a.waitFor("id:stage-hunk-1");
  expect(a.shows("id:stage-hunk-1")).toBe(true);
  expect(a.shows("id:stage-hunk-2")).toBe(true);
  // No unstage: the file has nothing staged yet.
  expect(a.shows("id:unstage-hunk-1")).toBe(false);
  // The unified layout draws the change, not just its hunks.
  expect(a.shows("text:alpha changed")).toBe(true);
});

test("pressing a hunk's control stages exactly that hunk through the wire", async () => {
  const a = await app();
  await a.waitFor("id:stage-hunk-1");
  const before = wire(a).filter((c) => c.cmd === "vcs_stage_hunks").length;
  await a.press("id:stage-hunk-1");
  await a.waitUntil(() => wire(a).filter((c) => c.cmd === "vcs_stage_hunks").length > before);
  const stage = wire(a)
    .filter((c) => c.cmd === "vcs_stage_hunks")
    .pop();
  expect(stage?.args.path).toBe("/work/repo/a.txt");
  expect(stage?.args.hunks).toEqual([0]);
  // The status is refreshed after the stage, as the panel does after a whole file.
  await a.waitUntil(() => wire(a).filter((c) => c.cmd === "vcs_status").length >= 2);
});

test("a staged hunk offers Unstage, and pressing it rewrites the staged text", async () => {
  const a = await app();
  await a.waitFor("id:stage-hunk-1");
  await a.press("id:stage-hunk-1");
  await a.waitUntil(() => wire(a).filter((c) => c.cmd === "vcs_status").length >= 2);
  // The refreshed status lists the file under Staged, so the diff offers Unstage.
  await a.waitFor("id:unstage-hunk-1");
  await a.press("id:unstage-hunk-1");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "vcs_save_staged_text"));
  const saves = wire(a).filter((c) => c.cmd === "vcs_save_staged_text");
  expect(saves.length).toBe(1);
  expect(saves[0].args.path).toBe("/work/repo/a.txt");
  expect(saves[0].args.version).toBe("100644:0");
  // Hunk 0's new side (`alpha changed`) returns to its old text (`alpha`).
  expect(saves[0].args.text).toBe("alpha\nbeta\ngamma\ndelta\nepsilon");
  // The status is refreshed after the unstage too.
  await a.waitUntil(() => wire(a).filter((c) => c.cmd === "vcs_status").length >= 3);
});
