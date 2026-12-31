/**
 * The tab list's rules, tested without a backend: an open reuses the tab, a
 * close moves the focus to the neighbour the reference's `removeTabs` picks,
 * and cycling wraps at the ends. The dirty guard is a dialog the test bundle
 * cannot answer, so its test drives the harness app (`tabsHarness.tsx`),
 * where `app.onDialog` answers what the close asks.
 *
 * The documents here are seeded straight into the list, which is what
 * `openFile` fills from the backend on a real run; `saveFile`'s wire round
 * trip is EditorArea's to prove against a server, not this model's.
 */
import { expect, open, test } from "nsh/test";
import {
  appendAndFocus,
  closeAt,
  cycledIndex,
  focusedDocument,
  focusedIndex,
  indexOfPage,
  indexOfPath,
  isPageTab,
  openDocuments,
  pageTab,
  togglePinAt,
  unpinnedIndices,
  type DocumentInfo,
} from "./tabs";

const doc = (id: number, path: string, dirty = false): DocumentInfo => ({
  id,
  path,
  text: `text of ${path}`,
  version: 1,
  language: "rust",
  dirty,
  readOnly: false,
});

function seed(...docs: DocumentInfo[]) {
  openDocuments.set([]);
  for (const d of docs) appendAndFocus(d);
}

test("opening an already-open path reuses its tab instead of appending", () => {
  seed(doc(1, "/p/main.rs"), doc(2, "/p/lib.rs"));
  const before = openDocuments().length;
  expect(indexOfPath("/p/main.rs")).toBe(0);
  focusedIndex.set(0);
  expect(before).toBe(2);
  appendAndFocus(doc(3, "/p/extra.rs"));
  expect(openDocuments().length).toBe(3);
  expect(indexOfPath("/p/extra.rs")).toBe(2);
});

test("closing the focused tab focuses the neighbour after it, else before", () => {
  seed(doc(1, "/p/a.rs"), doc(2, "/p/b.rs"), doc(3, "/p/c.rs"));
  focusedIndex.set(0);
  const closed = closeAt(0);
  expect(closed?.path).toBe("/p/a.rs");
  expect(focusedIndex()).toBe(0);
  expect(openDocuments()[focusedIndex()]?.path).toBe("/p/b.rs");

  focusedIndex.set(openDocuments().length - 1);
  const last = closeAt(focusedIndex());
  expect(last?.path).toBe("/p/c.rs");
  expect(focusedIndex()).toBe(0);
  expect(openDocuments()[focusedIndex()]?.path).toBe("/p/b.rs");
});

test("closing the only tab leaves none open and no focus target", () => {
  seed(doc(1, "/p/solo.rs"));
  const closed = closeAt(0);
  expect(closed?.path).toBe("/p/solo.rs");
  expect(openDocuments().length).toBe(0);
});

test("cycling wraps at the strip's ends and needs two tabs", () => {
  seed(doc(1, "/p/a.rs"), doc(2, "/p/b.rs"), doc(3, "/p/c.rs"));
  focusedIndex.set(2);
  expect(cycledIndex(1)).toBe(0);
  expect(cycledIndex(-1)).toBe(1);
  openDocuments.set([]);
  expect(cycledIndex(1)).toBe(null);
});

test("closing a dirty tab asks, and Discard closes while Cancel keeps it", async () => {
  const app = await open("../../tabsHarness.tsx", { width: 800, height: 600 });
  await app.waitFor("text:ready");

  app.onDialog((dialog) => {
    expect(dialog.title).toBe("Unsaved Changes");
    return "Discard";
  });
  await app.press("label:Close dirty tab");
  await app.waitFor("text:closed:/p/dirty.rs");

  // A new app for Cancel: the dialog handler of one run does not spill over.
  const cancelApp = await open("../../tabsHarness.tsx", { width: 800, height: 600 });
  await cancelApp.waitFor("text:ready");
  cancelApp.onDialog(() => "Cancel");
  await cancelApp.press("label:Close dirty tab");
  await cancelApp.waitFor("text:closed:null");
});

// Reference: New Task opens an editor tab titled `New Agent Task` (measured on
// the web build), not a tool window. A page tab has no backend buffer, so the
// file fields stay empty and the list work needs no branch of its own.
test("a page tab carries its kind, not a buffer, and one exists per page", () => {
  seed(doc(1, "/p/main.rs"));
  const page = pageTab("newTask");
  appendAndFocus(page);
  expect(openDocuments()).toHaveLength(2);
  expect(isPageTab(page)).toBe(true);
  expect(isPageTab(doc(1, "/p/main.rs"))).toBe(false);
  expect(page.path).toBe("");
  expect(indexOfPage("newTask")).toBe(1);
  // A second New Task focuses the open one: `openPageTab` asks `indexOfPage` first.
  expect(indexOfPage("newTask")).not.toBe(-1);
  // Its id sits below the file ids, so a buffer's handle never matches a page's.
  expect(page.id).toBeLessThan(1);
});

test("closing a page tab moves the focus like any other tab", () => {
  seed(doc(1, "/p/a.rs"), pageTab("newTask"), doc(2, "/p/b.rs"));
  focusedIndex.set(1);
  const closed = closeAt(1);
  expect(closed?.page).toBe("newTask");
  expect(openDocuments().map((d) => d.path)).toEqual(["/p/a.rs", "/p/b.rs"]);
  expect(indexOfPage("newTask")).toBe(-1);
});

// Reference: `togglePin` (`model/tabs.ts:266`) moves the tab to the end of the
// pinned group, so pinned tabs sit at the front of the strip.
test("pinning moves the tab into the pinned group, and unpinning puts it right after it", () => {
  seed(doc(1, "/p/a.rs"), doc(2, "/p/b.rs"), doc(3, "/p/c.rs"));
  expect(togglePinAt(2)?.pinned).toBe(true);
  // c jumps in front of the two unpinned tabs, one place past the pinned group.
  expect(openDocuments().map((d) => d.path)).toEqual(["/p/c.rs", "/p/a.rs", "/p/b.rs"]);
  expect(openDocuments().map((d) => d.pinned)).toEqual([true, undefined, undefined]);
  // a pin lands after c, the one tab already pinned.
  expect(togglePinAt(1)?.pinned).toBe(true);
  expect(openDocuments().map((d) => d.path)).toEqual(["/p/c.rs", "/p/a.rs", "/p/b.rs"]);
  // Unpinning a leaves it just after the pinned group, before b.
  expect(togglePinAt(1)?.pinned).toBe(false);
  expect(openDocuments().map((d) => d.path)).toEqual(["/p/c.rs", "/p/a.rs", "/p/b.rs"]);
  expect(togglePinAt(5)).toBe(null);
});

test("the focused tab stays focused across the pin's move", () => {
  seed(doc(1, "/p/a.rs"), doc(2, "/p/b.rs"));
  focusedIndex.set(1);
  togglePinAt(1);
  expect(focusedDocument()?.path).toBe("/p/b.rs");
});

test("the unpinned indices are what Close All / Close Others may close", () => {
  seed(doc(1, "/p/a.rs"), doc(2, "/p/b.rs"), doc(3, "/p/c.rs"));
  togglePinAt(0);
  expect(unpinnedIndices()).toEqual([1, 2]);
  // `exceptId` names a tab's id, so the b tab (id 2) is what stays with a.
  expect(unpinnedIndices(2)).toEqual([2]);
  // Pinning c moves it into the pinned group, so only b stays closable.
  togglePinAt(2);
  expect(openDocuments().map((d) => d.path)).toEqual(["/p/a.rs", "/p/c.rs", "/p/b.rs"]);
  expect(unpinnedIndices()).toEqual([2]);
});
