/**
 * The outdated-versions check and the upgrade wire: the newer map and the row
 * labelling tested pure, then the panel driven over a scripted
 * `openidea-server` (`pythonPackagesHarness.tsx`) that answers the
 * interpreter, its list and the outdated check. The driven tests watch the
 * check asked with `outdated: true` after the list, the row's
 * `Upgrade to <latest>` button, and the pip call it sends. What the buttons
 * then do to a real interpreter stays with a real `openidea-server`, as the
 * smoke tests prove.
 */
import { expect, open, test } from "nsh/test";
import { newerMap, rowLatest, runTargetOf } from "./pythonPackages";

type Call = { cmd: string; args: Record<string, unknown> };

async function app(mode?: "container" | "markdown" | "browse") {
  const a = await open("../../pythonPackagesHarness.tsx", {
    width: 1200,
    height: 800,
    ...(mode ? { storage: { "python-packages-harness-mode": mode } } : {}),
  });
  await a.waitFor("id:python-packages-harness-ready");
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

test("newerMap takes each outdated package's latest, falling back to its version", () => {
  const outdated = [
    { name: "requests", version: "2.31.0", latestVersion: "2.34.2" },
    { name: "six", version: "1.16.0", latestVersion: null },
  ];
  expect(newerMap(outdated)).toEqual(
    new Map([
      ["requests", "2.34.2"],
      ["six", "1.16.0"],
    ]),
  );
});

test("rowLatest names a newer release only: the check's answer, the check's failure and sameness all hide the upgrade", () => {
  const newer = new Map([
    ["requests", "2.34.2"],
    ["six", "1.16.0"],
  ]);
  expect(rowLatest({ name: "requests", version: "2.31.0" }, newer)).toBe("2.34.2");
  // Same version: nothing to upgrade to, as the reference's listRows.
  expect(rowLatest({ name: "six", version: "1.16.0" }, newer)).toBe(null);
  // A package the check did not report is up to date.
  expect(rowLatest({ name: "urllib3", version: "2.2.1" }, newer)).toBe(null);
  // A failed check answers null, so no row offers an upgrade.
  expect(rowLatest({ name: "requests", version: "2.31.0" }, null)).toBe(null);
});

test("the panel asks the index for outdated packages after the list lands", async () => {
  const a = await app();
  // The list first, then its check, in the order the rows were drawn.
  await a.waitUntil(() => wire(a).filter((c) => c.cmd === "sdk_python_packages").length >= 2);
  const list = wire(a).filter((c) => c.cmd === "sdk_python_packages");
  expect(list[0].args.outdated).toBe(false);
  expect(list[1].args.outdated).toBe(true);
  // Its own request id, so the check is cancellable apart from the list.
  expect(typeof list[1].args.request).toBe("number");
  expect(list[1].args.request).not.toBe(list[0].args.request);
  expect(list[1].args.python).toBe("/usr/bin/python3");
});

test("an installed row with a newer release offers Upgrade to <latest>, and pressing it upgrades", async () => {
  const a = await app();
  await a.waitFor("label:Upgrade requests to 2.34.2");
  // The button's label is the reference's wording, with the latest release.
  expect(a.shows("text:Upgrade to 2.34.2")).toBe(true);
  // Nothing newer was found for six, so no second upgrade button.
  expect(a.shows("label:Upgrade six to 2.34.2")).toBe(false);

  await a.press("label:Upgrade requests to 2.34.2");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "sdk_python_pip"));
  const pip = wire(a).find((c) => c.cmd === "sdk_python_pip");
  expect(pip?.args.python).toBe("/usr/bin/python3");
  expect(pip?.args.requirement).toBe("requests");
  expect(pip?.args.uninstall).toBe(false);
  expect(pip?.args.upgrade).toBe(true);
  expect(pip?.args.editable).toBe(false);
});

test("the job line says Upgrading while the upgrade runs", async () => {
  const a = await app();
  await a.waitFor("label:Upgrade requests to 2.34.2");
  await a.press("label:Upgrade requests to 2.34.2");
  await a.waitFor("text:Upgrading requests…");
});

test("Install from Version Control prefixes git+, and only a VCS URL enables Install", async () => {
  const a = await app();
  await a.waitFor("label:Install from Version Control or Disk");
  await a.press("label:Install from Version Control or Disk");
  await a.waitFor("text:Install from Version Control…");
  await a.press("text:Install from Version Control…");
  await a.waitFor("label:Repository URL");
  // A dash-leading line is never a requirement, so Install stays disabled.
  await a.type("label:Repository URL", "-bad");
  await expect(a.press("label:Install")).rejects.toMatchObject({ code: "ERR_NSH_TEST_DISABLED" });
  expect(wire(a).some((c) => c.cmd === "sdk_python_pip")).toBe(false);
  // A fresh dialog, because typing appends: the reference's `vcsRequirement`
  // prefixes git+ onto a plain URL, which `isVcsUrl` takes.
  await a.press("label:Cancel");
  await a.press("label:Install from Version Control or Disk");
  await a.waitFor("text:Install from Version Control…");
  await a.press("text:Install from Version Control…");
  await a.waitFor("label:Repository URL");
  await a.type("label:Repository URL", "https://github.com/owner/project.git");
  await a.press("label:Install");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "sdk_python_pip"));
  const pip = wire(a).find((c) => c.cmd === "sdk_python_pip");
  expect(pip?.args.requirement).toBe("git+https://github.com/owner/project.git");
  expect(pip?.args.uninstall).toBe(false);
  expect(pip?.args.upgrade).toBe(false);
  expect(pip?.args.editable).toBe(false);
});

test("Install from Disk takes a directory, editable only when it is one", async () => {
  const a = await app();
  await a.waitFor("label:Install from Version Control or Disk");
  await a.press("label:Install from Version Control or Disk");
  await a.waitFor("text:Install from Disk…");
  await a.press("text:Install from Disk…");
  await a.waitFor("label:Path");
  // An archive can install but never editable: the checkbox stays disabled.
  await a.type("label:Path", "pkg-1.0.tar.gz");
  expect(a.accessibility("label:Install as editable (-e)")?.disabled).toBe(true);
  // A fresh dialog, because typing appends: a directory installs editable
  // when the checkbox says so.
  await a.press("label:Cancel");
  await a.press("label:Install from Version Control or Disk");
  await a.waitFor("text:Install from Disk…");
  await a.press("text:Install from Disk…");
  await a.waitFor("label:Path");
  await a.type("label:Path", "/tmp/pkg");
  await a.press("label:Install as editable (-e)");
  await a.press("label:Install");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "sdk_python_pip"));
  const pip = wire(a).find((c) => c.cmd === "sdk_python_pip");
  expect(pip?.args.requirement).toBe("/tmp/pkg");
  expect(pip?.args.editable).toBe(true);
});

test("runTargetOf names the target of a target:-prefixed setting, as the reference's run_target", () => {
  expect(runTargetOf("target:web")).toBe("web");
  expect(runTargetOf(" target: web ")).toBe("web");
  // The reference's own not-a-target list: a blank after the prefix, a path,
  // a target-looking directory and an unset setting are all local.
  for (const local of ["", "target:", "/usr/bin/python3", ".venv/bin/python", "targets/python", null, undefined])
    expect(runTargetOf(local)).toBe(null);
});

test("a target: interpreter lists the container's packages read-only, no pip", async () => {
  const a = await app("container");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "sdk_container_python"));
  // The snapshot's packages, from the container answer, not sdk_python_packages.
  await a.waitFor("text:requests");
  await a.waitFor("text:Dev Container");
  expect(wire(a).some((c) => c.cmd === "sdk_python_packages")).toBe(false);
  expect(wire(a).some((c) => c.cmd === "sdk_python_effective")).toBe(false);
  // Read-only: no Install toolbar button, no pip action on a row.
  expect(a.shows("label:Install from Version Control or Disk")).toBe(false);
  await a.press("text:requests");
  expect(a.shows("label:Uninstall requests")).toBe(false);
  // The reference's own note.
  expect(a.shows("text:Packages come from the container image and are read-only here.")).toBe(true);
});

test("Browse picks a folder into the Install from Disk dialog", async () => {
  const a = await app("browse");
  await a.waitFor("label:Install from Version Control or Disk");
  await a.press("label:Install from Version Control or Disk");
  await a.waitFor("text:Install from Disk…");
  await a.press("text:Install from Disk…");
  await a.waitFor("label:Path");
  await a.press("label:Browse");
  // The picker lists the directory the fake server answers; opening the pkg
  // folder and choosing it puts its path in the dialog's input.
  await a.waitFor("text:pkg");
  await a.press("text:pkg");
  await a.press("label:Choose folder");
  await a.waitFor("text:/pkg");
  await a.press("label:Install");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "sdk_python_pip"));
  const pip = wire(a).find((c) => c.cmd === "sdk_python_pip");
  expect(pip?.args.requirement).toBe("/pkg");
});

test("a Markdown description renders through TextView, not the plain mono text", async () => {
  const a = await app("markdown");
  // The harness's interpreter lists requests, whose pypi_package answer is
  // the markdown-render package only when typed by name.
  await a.type("label:Search packages", "markdown-render");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "pypi_package"));
  await a.waitFor("text:markdown-render");
  await a.press("text:markdown-render");
  // The description renders as Markdown: its heading, drawn by TextView.
  await a.waitFor("text:Title");
  expect(a.shows("text:Plain text description.")).toBe(false);
});
