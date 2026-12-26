/** The Back / Forward and edit-history rules, ported from the reference's two classes. */
import { expect, test } from "nsh/test";
import { EditHistory, MERGE_LINES, NavigationHistory } from "./navHistory";

const at = (path: string, line: number, col = 0) => ({ path, line, col });

test("a place becomes the first entry and a plain caret move only refreshes it", () => {
  const nav = new NavigationHistory();
  nav.update(at("a.ts", 0));
  expect(nav.entries).toHaveLength(1);
  expect(nav.canGoBack()).toBe(false);
  // Typing moves the caret: the entry follows it, no entry is added.
  nav.update(at("a.ts", 12));
  expect(nav.entries).toHaveLength(1);
  expect(nav.current()).toEqual(at("a.ts", 12));
});

test("a navigation that changes place adds an entry and drops the forward stack", () => {
  const nav = new NavigationHistory();
  nav.update(at("a.ts", 0), true);
  nav.update(at("b.ts", 0), true);
  nav.update(at("c.ts", 0), true);
  expect(nav.entries.map((e) => e.path)).toEqual(["a.ts", "b.ts", "c.ts"]);
  expect(nav.back()).toEqual(at("b.ts", 0));
  expect(nav.back()).toEqual(at("a.ts", 0));
  expect(nav.back()).toBeNull();
  expect(nav.forward()).toEqual(at("b.ts", 0));
  // A new navigation from the middle drops everything ahead of it.
  nav.update(at("d.ts", 0), true);
  expect(nav.entries.map((e) => e.path)).toEqual(["a.ts", "b.ts", "d.ts"]);
  expect(nav.forward()).toBeNull();
});

test("a place left behind merges into the entry before it when both are close", () => {
  const nav = new NavigationHistory();
  nav.update(at("a.ts", 0), true);
  // The first two entries stay: there is nothing before the place left behind.
  nav.update(at("a.ts", MERGE_LINES), true);
  expect(nav.entries.map((e) => e.line)).toEqual([0, MERGE_LINES]);
  // The third is within the merge window of the first, so only two remain.
  nav.update(at("a.ts", MERGE_LINES * 2 + 1), true);
  expect(nav.entries.map((e) => e.line)).toEqual([MERGE_LINES, MERGE_LINES * 2 + 1]);
});

test("lines on another file never merge, even at the same number", () => {
  const nav = new NavigationHistory();
  nav.update(at("a.ts", 4), true);
  nav.update(at("b.ts", 4), true);
  expect(nav.entries).toHaveLength(2);
});

test("removePath drops a deleted file and collapses what becomes adjacent", () => {
  const nav = new NavigationHistory();
  nav.update(at("a.ts", 0), true);
  nav.update(at("b.ts", 0), true);
  nav.update(at("a.ts", 1), true);
  nav.removePath("b.ts");
  // The two a.ts places are now adjacent and within the merge window.
  expect(nav.entries.map((e) => e.path)).toEqual(["a.ts"]);
  expect(nav.current()).toEqual(at("a.ts", 1));
});

test("the edit history walks back through older edits and forward again", () => {
  const edits = new EditHistory();
  edits.record(at("a.ts", 2));
  edits.record(at("b.ts", 0));
  // A repeated edit inside the merge window updates the newest entry in place.
  edits.record(at("b.ts", 1));
  expect(edits.entries).toEqual([at("a.ts", 2), at("b.ts", 1)]);
  expect(edits.back(at("c.ts", 0))).toEqual(at("b.ts", 1));
  expect(edits.back(at("c.ts", 0))).toEqual(at("a.ts", 2));
  expect(edits.back(at("c.ts", 0))).toBeNull();
  expect(edits.forward()).toEqual(at("b.ts", 1));
});

test("a caret already at the newest edit walks to the one before it", () => {
  const edits = new EditHistory();
  edits.record(at("a.ts", 2));
  edits.record(at("b.ts", 30));
  expect(edits.back(at("b.ts", 30))).toEqual(at("a.ts", 2));
});

test("an older edit on the same merged line is not recorded twice", () => {
  const edits = new EditHistory();
  edits.record(at("a.ts", 10));
  edits.record(at("b.ts", 0));
  // Editing near the older place again replaces it rather than adding a copy.
  edits.record(at("a.ts", 11));
  expect(edits.entries).toEqual([at("b.ts", 0), at("a.ts", 11)]);
});
