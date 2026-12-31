import { expect, test } from "nsh/test";
import {
  at,
  describeField,
  emptyPageText,
  flatLeaves,
  leafWritePath,
  notAppliedNote,
  sectionsOf,
} from "./settingsDialog";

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

test("a nested object becomes a section with dotted leaf paths", () => {
  const sections = sectionsOf({ tabSize: 4, commit: { nonModal: true }, ruler: { width: 80 } });
  // The group's own scalars sit in the unnamed first section.
  expect(sections[0].name).toBe("");
  expect(sections[0].leaves.map((l) => l.path)).toEqual(["tabSize"]);
  const named = sections.filter((s) => s.name !== "");
  expect(named.map((s) => s.name).sort()).toEqual(["commit", "ruler"]);
  // Section leaves carry the backend's dotted key spelling.
  expect(named.flatMap((s) => s.leaves.map((l) => l.path)).sort()).toEqual(["commit.nonModal", "ruler.width"]);
});

test("an array stays opaque in the unnamed section, next to a named one", () => {
  const sections = sectionsOf({ servers: [{ host: "a" }], commit: { nonModal: true } });
  expect(sections.find((s) => s.name === "")?.opaque).toEqual(["servers (1 entries)"]);
  expect(sections.find((s) => s.name === "commit")?.leaves.map((l) => l.path)).toEqual(["commit.nonModal"]);
});

test("a nested object with nothing editable shows its opaque value under its own header", () => {
  const sections = sectionsOf({ onlyObjects: { a: { b: 1 } } });
  // No unnamed section is left behind: its only content was nothing editable at this level.
  expect(sections.find((s) => s.name === "")).toBeUndefined();
  expect(sections).toHaveLength(1);
  expect(sections[0].name).toBe("onlyObjects");
  expect(sections[0].opaque).toEqual(["a (nested)"]);
});

// `keymap`, `scopes`, `jsonSchemas`, `quickLists`, `runTargets`, `toolchains` and
// `externalTools` are scalar or array top-level groups. Their leaf path is the key
// itself, so prefixing it with the group name sent `keymap.keymap`, which the
// backend answers `unknown setting "keymap.keymap"`.
test("a scalar top-level group is written under its own name, not twice", () => {
  const group = { name: "keymap", sections: sectionsOf({ keymap: "intellij-macos" }), opaque: [] };
  expect(group.sections[0].leaves.map((leaf) => leafWritePath("keymap", leaf))).toEqual(["keymap"]);
  // A group that is an object still prefixes its leaves with the group's name.
  const appearance = sectionsOf({ theme: "dark" });
  expect(appearance[0].leaves.map((leaf) => leafWritePath("appearance", leaf))).toEqual(["appearance.theme"]);
  // A section's leaf already carries its section's name, so only the group is added.
  const editor = sectionsOf({ commit: { nonModal: true } });
  expect(editor.find((s) => s.name === "commit")!.leaves.map((leaf) => leafWritePath("vcs", leaf))).toEqual([
    "vcs.commit.nonModal",
  ]);
});

// The reference's Plugins page reads `No local plugin packages.` (measured on the
// web build), which is what `plugin_list` answers here: an empty list.
test("an empty page says what it has none of, and a search says it matched nothing", () => {
  expect(emptyPageText("plugins", false)).toBe("No local plugin packages");
  expect(emptyPageText("tools", false)).toBe("No settings on this page");
  expect(emptyPageText("plugins", true)).toBe("No setting matches the search");
});

// The keymap preset is fixed at the reference's macOS bindings, so a written
// value is stored and never applied.
test("the keymap preset is marked as stored only", () => {
  expect(notAppliedNote("keymap", { path: "keymap" })).toBe("Stored only: this shell binds the macOS preset");
  expect(notAppliedNote("appearance", { path: "theme" })).toBeNull();
});
