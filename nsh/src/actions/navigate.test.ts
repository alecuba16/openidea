import { expect, test } from "nsh/test";
import { getAction, registeredActions } from "../platform/actions";
import { isVirtualUri, parseLineCol, registerNavigateActions } from "./navigate";

// The reference's `parseLineCol` (`src/editor/core/view/GotoLineDialog.tsx`):
// `line[:column]` or `line[,column]`, 1-based in, 0-based out.
test("Go to Line:Column parses line[:column] the way the reference does", () => {
  expect(parseLineCol("12")).toEqual({ line: 11, col: 0 });
  expect(parseLineCol("12:5")).toEqual({ line: 11, col: 4 });
  expect(parseLineCol(" 12 , 5 ")).toEqual({ line: 11, col: 4 });
  expect(parseLineCol("1")).toEqual({ line: 0, col: 0 });
  for (const bad of ["", "0", "0:5", "12:0", "-3", "abc", "12:", "12:5:1"]) expect(parseLineCol(bad)).toBeNull();
});

test("registers navigate.gotoLine", () => {
  const undo = registerNavigateActions();
  expect(getAction("navigate.gotoLine")?.id).toBe("navigate.gotoLine");
  undo();
  expect(getAction("navigate.gotoLine")).toBeUndefined();
});

// The reference names the search action's entry id in mainToolbar.ts:22 (`SEARCH_ENTRY`).
test("registers navigate.searchEverywhere", () => {
  const undo = registerNavigateActions();
  expect(getAction("navigate.searchEverywhere")?.title).toBe("Search Everywhere");
  undo();
  expect(getAction("navigate.searchEverywhere")).toBeUndefined();
});

test("Find Action lists the registered actions that carry a title", () => {
  const undo = registerNavigateActions();
  expect(getAction("navigate.findAction")?.title).toBe("Find Action");
  const titled = registeredActions().filter((a) => a.title);
  expect(titled.length).toBeGreaterThan(0);
  // Every row the picker draws carries the id it would run.
  for (const action of titled) expect(getAction(action.id)?.id).toBe(action.id);
  undo();
  expect(getAction("navigate.findAction")).toBeUndefined();
});

// A server document URI is not a path: jdt's library sources live at `jdt://…`.
test("isVirtualUri tells a server document URI from a file path", () => {
  expect(isVirtualUri("jdt://contents/java.base/java.util/List.class?=java.base")).toBe(true);
  expect(isVirtualUri("untitled:Untitled-1")).toBe(true);
  expect(isVirtualUri("/tmp/rust-app/src/main.rs")).toBe(false);
  expect(isVirtualUri("C:/proj/Main.java")).toBe(false);
  // A decompiled `.class` file: the reference reads URIs, so a bare path has no
  // scheme and is a path, while the `file:` URI of a class is a server document.
  expect(isVirtualUri("/tmp/out/Main.class")).toBe(false);
  expect(isVirtualUri("file:///tmp/Main.class")).toBe(true);
  expect(isVirtualUri("file:///tmp/Main.java")).toBe(false);
  // `plugin-diff:/` is a virtual document as well, whatever its extension.
  expect(isVirtualUri("plugin-diff:/tmp/patch.java")).toBe(true);
  expect(isVirtualUri("main.rs")).toBe(false);
});

test("registers navigate.sourceDefinition over lsp_source_definition", () => {
  const undo = registerNavigateActions();
  expect(getAction("navigate.sourceDefinition")?.title).toBe("Go to Source Definition");
  undo();
  expect(getAction("navigate.sourceDefinition")).toBeUndefined();
});
