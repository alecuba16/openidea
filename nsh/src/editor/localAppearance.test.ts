/**
 * The local appearance switches: the defaults are the values the editor drew
 * before any toggle, each id flips its own flag alone, and the titles are the
 * reference's (`src/editor/core/gutterMenu.ts:58`).
 *
 * The editor-prop test goes through the harness files, because the signals
 * only reach the `Editor` element inside EditorArea's tree.
 */
import { expect, test } from "nsh/test";
import { indentGuides, lineNumbers, whitespaceMarks } from "./localAppearance";
import { getAction, runAction } from "../platform/actions";
import { registerLocalAppearanceActions } from "../actions/localAppearance";

const DEFAULTS = { lineNumbers: true, whitespaceMarks: false, indentGuides: true };

function reset() {
  lineNumbers.set(DEFAULTS.lineNumbers);
  whitespaceMarks.set(DEFAULTS.whitespaceMarks);
  indentGuides.set(DEFAULTS.indentGuides);
}

test("the defaults are the values the editor drew before any toggle", () => {
  reset();
  expect(lineNumbers()).toBe(true);
  expect(whitespaceMarks()).toBe(false);
  expect(indentGuides()).toBe(true);
});

test("each toggle flips its own flag and leaves the others alone", () => {
  reset();
  lineNumbers.update(() => false);
  whitespaceMarks.update(() => true);
  indentGuides.update(() => false);
  expect(lineNumbers()).toBe(false);
  expect(whitespaceMarks()).toBe(true);
  expect(indentGuides()).toBe(false);
  reset();
  expect(lineNumbers()).toBe(DEFAULTS.lineNumbers);
  expect(whitespaceMarks()).toBe(DEFAULTS.whitespaceMarks);
  expect(indentGuides()).toBe(DEFAULTS.indentGuides);
});

test("registers the three ids with the reference's titles", () => {
  const undo = registerLocalAppearanceActions();
  const titles: Record<string, string> = {
    "editor.toggleLocalLineNumbers": "Show Line Numbers",
    "editor.toggleLocalWhitespaces": "Show Whitespaces",
    "editor.toggleLocalIndentGuides": "Show Indent Guides",
  };
  for (const [id, title] of Object.entries(titles)) {
    expect(getAction(id)?.id).toBe(id);
    expect(getAction(id)?.title).toBe(title);
  }
  undo();
  for (const id of Object.keys(titles)) expect(getAction(id)).toBeUndefined();
});

test("each id flips its own signal and leaves the others", async () => {
  reset();
  const undo = registerLocalAppearanceActions();
  await runAction("editor.toggleLocalLineNumbers");
  expect(lineNumbers()).toBe(false);
  expect(whitespaceMarks()).toBe(false);
  expect(indentGuides()).toBe(true);
  await runAction("editor.toggleLocalWhitespaces");
  expect(lineNumbers()).toBe(false);
  expect(whitespaceMarks()).toBe(true);
  expect(indentGuides()).toBe(true);
  await runAction("editor.toggleLocalIndentGuides");
  expect(lineNumbers()).toBe(false);
  expect(whitespaceMarks()).toBe(true);
  expect(indentGuides()).toBe(false);
  undo();
  reset();
});

test("a second run of the same id flips its flag back", async () => {
  reset();
  const undo = registerLocalAppearanceActions();
  await runAction("editor.toggleLocalLineNumbers");
  await runAction("editor.toggleLocalLineNumbers");
  expect(lineNumbers()).toBe(true);
  undo();
  reset();
});
