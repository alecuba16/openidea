/**
 * The Keymap Reference builder, pinning the reference's own rules: every bound
 * id, titled from the action registry or humanised, grouped by the id prefix,
 * rows sorted by title, the fallback group last, and the filter matching a
 * title, an id and a formatted shortcut.
 *
 * A hidden action is never skipped here: the port's Action type has no `hidden`,
 * so the builder has nothing to skip on (the reference skips its own).
 */
import { expect, test } from "nsh/test";
import { boundBindings, formatShortcut, keymapReference } from "./keymapReference";
import { getAction, registerActions } from "../platform/actions";
import { registerKeymapReferenceActions } from "../actions/keymapReference";

const actions = [
  { id: "navigate.gotoFile", title: "Go to File" },
  { id: "code.commentLine", title: "Comment with Line Comment" },
];

const bindings = [
  { id: "navigate.gotoFile", keys: ["mod+shift+o"] },
  { id: "code.commentLine", keys: ["mod+/"] },
  { id: "window.next", keys: ["mod+alt+`"] },
];

test("an unregistered id is humanised and grouped by its id prefix", () => {
  const groups = keymapReference(actions, bindings);
  const other = groups.find((g) => g.category === "Other");
  expect(other?.entries[0]?.title).toBe("Next");
  const navigate = groups.find((g) => g.category === "Navigate");
  expect(navigate?.entries[0]?.title).toBe("Go to File");
});

test("the Other group sorts last", () => {
  const groups = keymapReference(actions, bindings);
  expect(groups[groups.length - 1]?.category).toBe("Other");
});

test("the filter matches a title, an id and a shortcut", () => {
  const byTitle = keymapReference(actions, bindings, "go to file");
  expect(byTitle.flatMap((g) => g.entries.map((e) => e.id))).toEqual(["navigate.gotoFile"]);
  const byId = keymapReference(actions, bindings, "gotofile");
  expect(byId.flatMap((g) => g.entries.map((e) => e.id))).toEqual(["navigate.gotoFile"]);
  const byShortcut = keymapReference(actions, bindings, "⇧⌘O");
  expect(byShortcut.flatMap((g) => g.entries.map((e) => e.id))).toEqual(["navigate.gotoFile"]);
});

test("rows sort by title within a group", () => {
  const rows = [
    { id: "navigate.zLast", keys: ["f13"] },
    { id: "navigate.aFirst", keys: ["f14"] },
  ];
  const groups = keymapReference([], rows);
  expect(groups[0]?.entries.map((e) => e.id)).toEqual(["navigate.aFirst", "navigate.zLast"]);
});

test("the macOS glyphs come in the reference's order", () => {
  expect(formatShortcut("mod+shift+o")).toBe("⇧⌘O");
  expect(formatShortcut("ctrl+alt+h")).toBe("⌃⌥H");
  expect(formatShortcut("escape")).toBe("⎋");
  expect(formatShortcut("shift+escape")).toBe("⇧⎋");
  expect(formatShortcut("f3")).toBe("F3");
});

test("only the shortcuts the port really binds are listed", () => {
  // `bindDefaultKeymap` skips an id with no registered action, so a row for one
  // would advertise a key the user cannot press. `boundBindings` is the list the
  // dialog draws from: `navigate.gotoFile` answers, `window.next` does not.
  const undo = [
    registerActions([{ id: "navigate.gotoFile", title: "Go to File", run: () => {} }]),
    registerKeymapReferenceActions(),
  ];
  const listed = boundBindings().map((b) => b.id);
  expect(listed.includes("navigate.gotoFile")).toBe(true);
  expect(listed.includes("window.next")).toBe(false);
  undo.reverse().forEach((u) => u());
});

test("registers help.keymapReference with the reference's title", () => {
  const undo = registerKeymapReferenceActions();
  expect(getAction("help.keymapReference")?.id).toBe("help.keymapReference");
  expect(getAction("help.keymapReference")?.title).toBe("Keymap Reference");
  undo();
  expect(getAction("help.keymapReference")).toBeUndefined();
});
