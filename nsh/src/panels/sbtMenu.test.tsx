/**
 * The sbt row context menu, Sync Output strip and Unlink confirm, driven over
 * a scripted `openidea-server` (`sbtMenuHarness.tsx`): the menu offers the
 * reference's own entries (SbtView.tsx:106-130), Run sends `run_start`, Create
 * Run Configuration saves the task's configuration over `run_save_configs`,
 * Unlink asks the reference's own confirm before `sbt_unlink_projects`, and a
 * sync's progress lines land in the Sync Output strip behind Show Output.
 */
import { expect, open, test } from "nsh/test";

type Call = { cmd: string; args: Record<string, unknown> };

async function app() {
  const a = await open("../../sbtMenuHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await a.waitFor("id:sbt-menu-harness-ready");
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
      return { cmd: rest.slice(0, space), args: JSON.parse(rest.slice(space + 1) || "{}") };
    });
}

test("a root project row offers the reference's menu, and Reload syncs", async () => {
  const a = await app();
  await a.waitFor("text:sbt-app");
  await a.rightClick("text:sbt-app");
  await a.waitFor("text:Open build.sbt");
  const texts = a.texts();
  expect(texts).toContain("Unlink sbt Project");
  expect(texts).toContain("Reload sbt Projects");
  await a.press("text:Reload sbt Projects");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "sbt_sync"));
});

test("a task's Run starts it and Create Run Configuration saves it", async () => {
  const a = await app();
  await a.waitFor("text:sbt-app");
  await a.press("text:sbt-app");
  await a.waitFor("text:Tasks");
  await a.press("text:Tasks");
  await a.waitFor("text:compile");
  await a.rightClick("text:compile");
  await a.waitFor("text:Run 'sbt-app [compile]'");
  await a.press("text:Run 'sbt-app [compile]'");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "run_start"));
  // The menu's Create Run Configuration: the task's configuration saved as
  // the user's own, then the edit configurations dialog opens on it.
  await a.rightClick("text:compile");
  await a.waitFor("text:Create Run Configuration…");
  await a.press("text:Create Run Configuration…");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "run_save_configs"));
  const saved = wire(a).find((c) => c.cmd === "run_save_configs");
  expect(JSON.stringify(saved?.args.configs)).toContain("sbt-app [compile]");
});

test("Unlink asks the reference's own confirm, and only then sends the wire", async () => {
  const a = await app();
  await a.waitFor("text:sbt-app");
  // Cancelled: no wire leaves.
  a.onDialog((dialog) => {
    expect(dialog.title).toBe("Unlink sbt project?");
    expect(dialog.message).toBe(
      "Remove this build from sbt? Files will remain in the Project view; link its build.sbt again to restore it.",
    );
    return "Cancel";
  });
  await a.rightClick("text:sbt-app");
  await a.waitFor("text:Unlink sbt Project");
  await a.press("text:Unlink sbt Project");
  expect(wire(a).some((c) => c.cmd === "sbt_unlink_projects")).toBe(false);
  // Confirmed: the unlink goes out and the empty model the answer carries
  // replaces the tree.
  a.onDialog(() => "Unlink");
  await a.rightClick("text:sbt-app");
  await a.press("text:Unlink sbt Project");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "sbt_unlink_projects"));
  await a.waitUntil(() => !a.texts().includes("sbt-app"));
});

test("the sync's lines land in the Sync Output strip behind Show Output", async () => {
  const a = await app();
  await a.waitFor("text:sbt-app");
  await a.press("label:Reload");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "sbt_sync"));
  await a.waitFor("text:Sync Output");
  // Hidden until Show Output opens the strip; the sync's whole log is in it.
  expect(a.texts()).not.toContain("Resolving sbt-app / sync");
  await a.press("label:Show Output");
  await a.waitFor("text:Resolving sbt-app / sync");
  expect(a.texts()).toContain("Resolving 50%");
  await a.press("label:Hide Output");
  expect(a.texts()).not.toContain("Resolving sbt-app / sync");
});
