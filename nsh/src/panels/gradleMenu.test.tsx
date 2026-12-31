/**
 * The gradle row context menu and the Execute Gradle Task popup, driven over a
 * scripted `openidea-server` (`gradleMenuHarness.tsx`): the menu offers the
 * reference's own entries (BuildToolView.tsx:512-529), Open build.gradle.kts
 * opens the buffer, Reload runs `build_sync` scoped to the build, Execute
 * opens the popup whose return key runs the task, and the root project's
 * Unlink sends `gradle_unlink_projects` only after the reference's own confirm.
 */
import { expect, open, test } from "nsh/test";

type Call = { cmd: string; args: Record<string, unknown> };

async function app() {
  const a = await open("../../gradleMenuHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await a.waitFor("id:gradle-menu-harness-ready");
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

test("the root project row offers the reference's menu, and Open opens the build script", async () => {
  const a = await app();
  await a.waitFor("text:gradle-app");
  await a.rightClick("text:gradle-app");
  await a.waitFor("text:Open build.gradle.kts");
  const texts = a.texts();
  expect(texts).toContain("Unlink Gradle Project");
  expect(texts).toContain("Reload Gradle Project");
  expect(texts).toContain("Execute Gradle Task…");
  await a.press("text:Open build.gradle.kts");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "doc_open"));
  const opened = wire(a).find((c) => c.cmd === "doc_open");
  expect(opened?.args.path).toContain("build.gradle.kts");
});

test("Reload Gradle Project runs the build sync scoped to the build", async () => {
  const a = await app();
  await a.waitFor("text:gradle-app");
  await a.rightClick("text:gradle-app");
  await a.press("text:Reload Gradle Project");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "build_sync"));
  const sync = wire(a).find((c) => c.cmd === "build_sync");
  expect(sync?.args.tool).toBe("gradle");
  // The build's folder is the project root, and `dir || null` keeps the
  // reference's own null for it, so the sync runs over the whole build.
  expect(sync?.args.buildDir).toBe(null);
});

test("Execute Gradle Task opens the popup, and the return key runs the task", async () => {
  const a = await app();
  await a.waitFor("text:gradle-app");
  await a.rightClick("text:gradle-app");
  await a.press("text:Execute Gradle Task…");
  await a.waitFor("label:Gradle command line");
  await a.type("label:Gradle command line", "help");
  // A line break types the input's return key, the popup's Enter to run.
  await a.type("label:Gradle command line", "\n");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "run_start"));
  const started = wire(a).find((c) => c.cmd === "run_start");
  expect(JSON.stringify(started?.args.config)).toContain("help");
});

test("Unlink asks the reference's own confirm, and only then sends the wire", async () => {
  const a = await app();
  await a.waitFor("text:gradle-app");
  // Cancelled: no wire leaves.
  a.onDialog((dialog) => {
    expect(dialog.title).toBe("Unlink Gradle project?");
    expect(dialog.message).toBe(
      "Remove this build from Gradle? Files will remain in the Project view; link its build file again to restore it.",
    );
    return "Cancel";
  });
  await a.rightClick("text:gradle-app");
  await a.waitFor("text:Unlink Gradle Project");
  await a.press("text:Unlink Gradle Project");
  expect(wire(a).some((c) => c.cmd === "gradle_unlink_projects")).toBe(false);
  // Confirmed: the unlink goes out and the empty model the answer carries
  // replaces the tree.
  a.onDialog(() => "Unlink");
  await a.rightClick("text:gradle-app");
  await a.press("text:Unlink Gradle Project");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "gradle_unlink_projects"));
  await a.waitUntil(() => !a.texts().includes("gradle-app"));
});
