/** The pure helpers the project tree's context-menu operations build paths with. */
import { expect, test } from "nsh/test";
import { childPath } from "./project";

test("childPath joins a folder and a name without doubling the slash", () => {
  expect(childPath("/tmp/rust-app/src", "main.rs")).toBe("/tmp/rust-app/src/main.rs");
  expect(childPath("/tmp/rust-app/src/", "main.rs")).toBe("/tmp/rust-app/src/main.rs");
});
