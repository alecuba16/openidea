/** The pure helpers the project tree's context-menu operations build paths with. */
import { expect, open, test } from "nsh/test";
import { ancestorDirs, childPath, entryVisible, PROJECT_OPTION_LABELS, splitExtension, uniqueName } from "./project";

test("childPath joins a folder and a name without doubling the slash", () => {
  expect(childPath("/tmp/rust-app/src", "main.rs")).toBe("/tmp/rust-app/src/main.rs");
  expect(childPath("/tmp/rust-app/src/", "main.rs")).toBe("/tmp/rust-app/src/main.rs");
});

// Select In has to open every folder above the file for its row to be drawn.
test("ancestorDirs lists the folders above a path, outermost first", () => {
  expect(ancestorDirs("/tmp/rust-app", "/tmp/rust-app/src/main.rs")).toEqual(["/tmp/rust-app/src"]);
  expect(ancestorDirs("/tmp/rust-app", "/tmp/rust-app/a/b/c.rs")).toEqual(["/tmp/rust-app/a", "/tmp/rust-app/a/b"]);
  expect(ancestorDirs("/tmp/rust-app/", "/tmp/rust-app/main.rs")).toEqual([]);
  // The root itself has no folder above it.
  expect(ancestorDirs("/tmp/rust-app", "/tmp/rust-app")).toEqual([]);
  expect(ancestorDirs("/tmp/rust-app", "/etc/hosts")).toBeNull();
  // A sibling whose name only shares a prefix is outside the root.
  expect(ancestorDirs("/tmp/rust-app", "/tmp/rust-app-two/main.rs")).toBeNull();
});

// The Copy dialog's default name, as the reference's uniqueName picks it.
test("the default copy name is Finder-style and avoids a name already taken", () => {
  const taken =
    (...names: string[]) =>
    (candidate: string) =>
      names.includes(candidate);
  expect(uniqueName("main.rs", taken("other.rs"))).toBe("main.rs");
  expect(uniqueName("main.rs", taken("main.rs"))).toBe("main copy.rs");
  expect(uniqueName("main.rs", taken("main.rs", "main copy.rs"))).toBe("main copy 2.rs");
  // A folder keeps its whole name as the stem.
  expect(uniqueName("src", taken("src"), true)).toBe("src copy");
  // A Java source keeps a name its type can take.
  expect(uniqueName("Foo.java", taken("Foo.java"))).toBe("FooCopy.java");
  expect(uniqueName("Foo.java", taken("Foo.java", "FooCopy.java"))).toBe("FooCopy2.java");
});

test("splitExtension splits at the last dot, keeping a leading dot in the name", () => {
  expect(splitExtension("main.rs")).toEqual(["main", ".rs"]);
  expect(splitExtension("archive.tar.gz")).toEqual(["archive.tar", ".gz"]);
  expect(splitExtension("Makefile")).toEqual(["Makefile", ""]);
  expect(splitExtension(".gitignore")).toEqual([".gitignore", ""]);
});

// The header's options carry IDEA's own titles.
test("the option labels are the reference's", () => {
  expect(PROJECT_OPTION_LABELS.showHidden).toBe("Show Hidden Files");
  expect(PROJECT_OPTION_LABELS.showExcluded).toBe("Show Excluded Files");
  expect(PROJECT_OPTION_LABELS.foldersFirst).toBe("Sort Folders First");
});

// The off switches hide: a hidden or ignored entry is outside the tree until its switch is on.
test("entryVisible hides what the off switches hide, read live off the signals", async () => {
  const { showHidden, showExcluded } = await import("./project");
  const entry = (over: Partial<Parameters<typeof entryVisible>[0]>) =>
    ({ name: "x", path: "/p/x", kind: "file", hidden: false, ignored: false, excluded: false, ...over }) as Parameters<
      typeof entryVisible
    >[0];
  expect(entryVisible(entry({ hidden: true }))).toBe(false);
  expect(entryVisible(entry({ ignored: true }))).toBe(false);
  expect(entryVisible(entry({ excluded: true }))).toBe(false);
  expect(entryVisible(entry({}))).toBe(true);

  // Accessors, not mount-time values: flipping the signals changes the answer.
  showHidden.set(true);
  expect(entryVisible(entry({ hidden: true }))).toBe(true);
  showExcluded.set(true);
  expect(entryVisible(entry({ ignored: true }))).toBe(true);
  expect(entryVisible(entry({ excluded: true }))).toBe(true);
  showHidden.set(false);
  showExcluded.set(false);
});

/**
 * The Project header's own row (`panelsHeaderHarness.tsx`): the reference's
 * four actions, all reachable and in the reference's order, and the Options
 * menu carrying the three options a folder listing answers. No project root
 * and no backend: the header draws on the summary the panel already holds.
 */
test("the header offers the reference's four actions and its Options menu", async () => {
  const app = await open("../../panelsHeaderHarness.tsx", { width: 900, height: 600 });
  await app.waitFor("text:ready");
  for (const title of ["Select Opened File", "Expand Selected", "Collapse All"]) await app.press(`label:${title}`);
  // The options menu opens at the press point with the three checked rows.
  await app.press("label:Options");
  await app.waitFor("text:Show Hidden Files");
  const texts = app.texts();
  expect(texts).toContain("Show Excluded Files");
  expect(texts).toContain("Sort Folders First");
  await app.press("text:Sort Folders First");
});
