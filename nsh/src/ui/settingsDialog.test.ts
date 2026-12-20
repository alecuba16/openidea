import { expect, test } from "nsh/test";
import { at, describeField, flatLeaves } from "./settingsDialog";

// The dialog generates its controls from the settings tree, so the mapping from
// a value to the control that edits it is the part worth pinning: a boolean
// must not edit as text, a number must not be sent as a JSON string, and a list
// of objects must be reported as uneditable rather than half-edited.

test("a leaf is described by the control that can edit it", () => {
  expect(describeField({ path: "tabSize", value: 4 }).kind).toBe("number");
  expect(describeField({ path: "insertSpaces", value: true }).kind).toBe("boolean");
  expect(describeField({ path: "keymap", value: "intellij-macos" }).kind).toBe("text");
  expect(describeField({ path: "excludeFiles", value: ["a", "b"] }).kind).toBe("list");
});

test("the JSON literal sent for a leaf matches its type", () => {
  // A number leaves as a bare literal, because the backend parses the value as JSON.
  expect(describeField({ path: "tabSize", value: 4 }).literal("6")).toBe("6");
  // Text is quoted, or the backend would reject it as invalid JSON.
  expect(describeField({ path: "keymap", value: "x" }).literal("intellij")).toBe('"intellij"');
  expect(describeField({ path: "insertSpaces", value: true }).literal("false")).toBe("false");
  // A list is split on commas and quoted per entry.
  expect(describeField({ path: "excludeFiles", value: [] }).literal("a, b")).toBe('["a","b"]');
});

test("a nested group is flattened to dotted keys, objects reported as opaque", () => {
  const leaves = flatLeaves("editor", { tabSize: 4, showLineNumbers: true, ruler: { width: 80 } });
  expect(leaves.leaves.map((leaf) => leaf.path).sort()).toEqual(["showLineNumbers", "tabSize"]);
  expect(leaves.opaque).toHaveLength(1);
});

test("a dotted path resolves the way the backend's key does", () => {
  const tree = { editor: { tabSize: 4 } };
  expect(at(tree, "editor.tabSize")).toBe(4);
  expect(at(tree, "editor.missing")).toBeUndefined();
});
