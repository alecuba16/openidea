/** The pure helpers the project tree's context-menu operations build paths with. */
import { expect, test } from "nsh/test";
import { ancestorDirs, childPath } from "./project";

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
