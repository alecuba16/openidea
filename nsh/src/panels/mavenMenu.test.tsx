/**
 * The maven row context menu and the Execute Maven Goal popup, driven over a
 * scripted `openidea-server` (`mavenMenuHarness.tsx`): the menu offers the
 * reference's own entries (BuildToolView.tsx:484-506), Open pom.xml opens the
 * buffer, Reload runs `build_sync`, Execute opens the popup whose Enter runs
 * the goal, and Unlink moves the pom to `unlinkedProjects` over
 * `settings_set` only after the reference's own confirm.
 */
import { expect, open, test } from "nsh/test";

type Call = { cmd: string; args: Record<string, unknown> };

async function app() {
  const a = await open("../../mavenMenuHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await a.waitFor("id:maven-menu-harness-ready");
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

test("a project row offers the reference's menu, and Open pom.xml opens the buffer", async () => {
  const a = await app();
  await a.waitFor("text:maven-app");
  await a.rightClick("text:maven-app");
  await a.waitFor("text:Open pom.xml");
  const texts = a.texts();
  expect(texts).toContain("Reload All Maven Projects");
  expect(texts).toContain("Execute Maven Goal…");
  expect(texts).toContain("Unlink Maven Projects");
  await a.press("text:Open pom.xml");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "doc_open"));
  const opened = wire(a).find((c) => c.cmd === "doc_open");
  expect(opened?.args.path).toContain("pom.xml");
});

test("Reload All Maven Projects runs the build sync", async () => {
  const a = await app();
  await a.waitFor("text:maven-app");
  await a.rightClick("text:maven-app");
  await a.press("text:Reload All Maven Projects");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "build_sync"));
  const sync = wire(a).find((c) => c.cmd === "build_sync");
  expect(sync?.args.tool).toBe("maven");
});

test("Execute Maven Goal opens the popup, and Enter runs the goal", async () => {
  const a = await app();
  await a.waitFor("text:maven-app");
  await a.rightClick("text:maven-app");
  await a.press("text:Execute Maven Goal…");
  await a.waitFor("label:Maven command line");
  await a.type("label:Maven command line", "clean");
  await a.waitFor("text:clean");
  // A line break types the input's return key, the popup's Enter to run.
  await a.type("label:Maven command line", "\n");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "run_start"));
  const started = wire(a).find((c) => c.cmd === "run_start");
  expect(JSON.stringify(started?.args.config)).toContain("clean");
});

test("Unlink asks the reference's own confirm, and only then moves the pom", async () => {
  const a = await app();
  await a.waitFor("text:maven-app");
  // Cancelled: nothing is written.
  a.onDialog((dialog) => {
    expect(dialog.title).toBe("Unlink Maven projects?");
    expect(dialog.message).toBe(
      "Remove this project and its modules from Maven? Files will remain in the Project view.",
    );
    return "Cancel";
  });
  await a.rightClick("text:maven-app");
  await a.waitFor("text:Unlink Maven Projects");
  await a.press("text:Unlink Maven Projects");
  expect(wire(a).some((c) => c.cmd === "settings_set")).toBe(false);
  // Confirmed: the pom moves to the unlinked list, with the read of the
  // tree before it.
  a.onDialog(() => "Unlink");
  await a.rightClick("text:maven-app");
  await a.press("text:Unlink Maven Projects");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "settings_set"));
  const written = wire(a).find((c) => c.cmd === "settings_set");
  expect(written?.args.key).toBe("languages.java.maven.unlinkedProjects");
  expect(written?.args.value).toContain("pom.xml");
  expect(wire(a).some((c) => c.cmd === "settings_get")).toBe(true);
});
