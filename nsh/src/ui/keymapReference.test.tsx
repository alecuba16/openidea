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
import { defaultBindings } from "../platform/keymap";
import { getAction, registerActions } from "../platform/actions";
import { registerKeymapReferenceActions } from "../actions/keymapReference";

const actions = [
  { id: "navigate.gotoFile", title: "Go to File" },
  { id: "code.commentLine", title: "Comment with Line Comment" },
];

const bindings = [
  { id: "navigate.gotoFile", keys: ["mod+shift+o"] },
  { id: "code.commentLine", keys: ["mod+/"] },
  { id: "misc.doodad", keys: ["mod+alt+`"] },
];

test("an unregistered id is humanised and grouped by its id prefix", () => {
  const groups = keymapReference(actions, bindings);
  const other = groups.find((g) => g.category === "Other");
  expect(other?.entries[0]?.title).toBe("Doodad");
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

test("the whole preset is listed, bound or not", () => {
  // `bindDefaultKeymap` skips an id with no registered action, but the dialog
  // still lists it: a key that does nothing yet still says which feature it
  // belongs to, the shape the reference's own dialog takes. `window.next` has
  // no action here, its row stays; a preset row is never dropped.
  const undo = [
    registerActions([{ id: "navigate.gotoFile", title: "Go to File", run: () => {} }]),
    registerKeymapReferenceActions(),
  ];
  const listed = boundBindings();
  expect(listed.some((b) => b.id === "navigate.gotoFile")).toBe(true);
  expect(listed.some((b) => b.id === "window.next")).toBe(true);
  expect(listed.some((b) => b.id === "agents.cycleEffort")).toBe(true);
  // One row per binding, the reference's 396 minus the 15 nsh cannot spell.
  expect(listed.length).toBe(defaultBindings().length);
  undo.reverse().forEach((u) => u());
});

test("registers help.keymapReference with the reference's title", () => {
  const undo = registerKeymapReferenceActions();
  expect(getAction("help.keymapReference")?.id).toBe("help.keymapReference");
  expect(getAction("help.keymapReference")?.title).toBe("Keymap Reference");
  undo();
  expect(getAction("help.keymapReference")).toBeUndefined();
});
