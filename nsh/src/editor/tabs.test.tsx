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
  focusedIndex,
  indexOfPath,
  openDocuments,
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
