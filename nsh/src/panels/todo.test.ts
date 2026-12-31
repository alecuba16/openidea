/**
 * The TODO panel's rescan predicate: which `fsChanged` paths are worth a
 * rescan, the reference's `IGNORED` filter over its three lists
 * (`store.ts:308-312`).
 */
import { expect, test } from "nsh/test";
import { rescanWorthyPaths } from "./todo";

test("rescanWorthyPaths keeps project files and drops the ignored folders", () => {
  expect(rescanWorthyPaths({ created: ["/proj/src/main.rs"], modified: [], removed: [] })).toEqual([
    "/proj/src/main.rs",
  ]);
  // Every ignored folder the reference's IGNORED names, in all three lists.
  const event = {
    created: ["/proj/.git/config", "/proj/node_modules/x.js", "/proj/target/debug", "/proj/dist/b.js"],
    modified: ["/proj/build/out", "/proj/.idea/x.xml", "/proj/.gradle/y", "/proj/__pycache__/z.pyc"],
    removed: ["/proj/target/x", "/proj/src/gone.rs"],
  };
  expect(rescanWorthyPaths(event)).toEqual(["/proj/src/gone.rs"]);
});

test("rescanWorthyPaths is empty when only ignored paths changed, so no rescan runs", () => {
  expect(
    rescanWorthyPaths({
      created: ["/proj/.git/hooks/x"],
      modified: ["/proj/__pycache__/z.pyc"],
      removed: ["/proj/node_modules/gone.js"],
    }),
  ).toEqual([]);
});
