/**
 * The pinned tab's real resistance, tested without a backend: Close All and
 * Close Others keep a pinned tab, the close of a pinned tab is refused, and
 * the project switch's force close takes it anyway. The dirty guard is a
 * dialog the test bundle cannot answer, so every tab here is clean.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { clearNotifications, notifications } from "../platform/notifications";
import { appendAndFocus, focusedIndex, openDocuments, togglePinAt, type DocumentInfo } from "./tabs";
import { registerEditorTabActions } from "../actions/editorTabs";
import { registerEditorActions2 } from "../actions/editor";
import { closeAllTabsForce, closeFocusedTabRefusingPinned, closeOtherTabsGuarded } from "./EditorArea";
import { recordedTabs, resetClosedTabs } from "./closedTabs";

const doc = (id: number, path: string): DocumentInfo => ({
  id,
  path,
  text: "",
  version: 1,
  language: "rust",
  dirty: false,
  readOnly: false,
});

function seed(...docs: DocumentInfo[]) {
  openDocuments.set([]);
  for (const d of docs) appendAndFocus(d);
  focusedIndex.set(0);
}

const paths = () => openDocuments().map((d) => d.path);

test("a pinned tab survives Close All Tabs, which says it stayed", async () => {
  const undoTabs = registerEditorTabActions();
  seed(doc(1, "/p/a.rs"), doc(2, "/p/b.rs"));
  togglePinAt(0);
  clearNotifications();
  await getAction("editor.closeAllTabs")!.run({});
  expect(paths()).toEqual(["/p/a.rs"]);
  expect(notifications()[0]?.text).toBe("Tab is pinned: pinned tabs stay open");
  undoTabs();
});

test("a pinned tab survives Close Other Tabs and the kept tab keeps focus", async () => {
  seed(doc(1, "/p/a.rs"), doc(2, "/p/b.rs"), doc(3, "/p/c.rs"));
  togglePinAt(0);
  focusedIndex.set(2);
  const closed = await closeOtherTabsGuarded(focusedIndex());
  // From c, the close takes b: a is pinned, c is the tab the close keeps.
  expect(closed.map((d) => d.path)).toEqual(["/p/b.rs"]);
  expect(paths()).toEqual(["/p/a.rs", "/p/c.rs"]);
  expect(openDocuments()[focusedIndex()]?.path).toBe("/p/c.rs");
});

test("the single-tab close of a pinned tab is refused, and unpinning closes it", async () => {
  const undoEditor = registerEditorActions2();
  const undoTabs = registerEditorTabActions();
  seed(doc(1, "/p/a.rs"));
  togglePinAt(0);
  clearNotifications();
  await getAction("editor.closeTab")!.run({});
  expect(paths()).toEqual(["/p/a.rs"]);
  expect(notifications()[0]?.text).toBe("Tab is pinned: a.rs");
  await getAction("editor.pinTab")!.run({});
  expect(openDocuments()[0]?.pinned).toBe(false);
  // The close itself runs through the exported refuser, not the action: its
  // `doc_close` release needs a server, and this bundle has none, as
  // `tabs.test.tsx` keeps the wire out of the model's tests.
  resetClosedTabs();
  const closed = await closeFocusedTabRefusingPinned();
  expect(closed?.path).toBe("/p/a.rs");
  expect(paths()).toEqual([]);
  expect(recordedTabs()).toEqual(["/p/a.rs"]);
  undoTabs();
  undoEditor();
});

test("editor.pinTab toggles the focused tab and reports no tab open", async () => {
  const undoTabs = registerEditorTabActions();
  seed(doc(1, "/p/a.rs"));
  await getAction("editor.pinTab")!.run({});
  expect(openDocuments()[0]?.pinned).toBe(true);
  await getAction("editor.pinTab")!.run({});
  expect(openDocuments()[0]?.pinned).toBe(false);
  openDocuments.set([]);
  clearNotifications();
  await getAction("editor.pinTab")!.run({});
  expect(notifications()[0]?.text).toBe("No file is open");
  undoTabs();
});

test("the project switch's close takes pinned tabs too", async () => {
  seed(doc(1, "/p/a.rs"), doc(2, "/p/b.rs"));
  togglePinAt(0);
  const closed = await closeAllTabsForce();
  expect(closed.map((d) => d.path)).toEqual(["/p/a.rs", "/p/b.rs"]);
  expect(paths()).toEqual([]);
});
