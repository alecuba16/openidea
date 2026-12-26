/** The pure helpers the project tree's context-menu operations build paths with. */
import { expect, test } from "nsh/test";
import { ancestorDirs, childPath, splitExtension, uniqueName } from "./project";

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
