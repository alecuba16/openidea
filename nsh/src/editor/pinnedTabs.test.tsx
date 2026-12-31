/**
 * The pinned editor tab's rules, as the reference's `Tabs.tsx` and `model/tabs.ts`
 * apply them to the editor variant: a pinned tab moves into the pinned group,
 * survives Close Others and Close To the Right (both protect pinned tabs), and
 * closes like any other tab on Close Tab and Close All (the reference's
 * `protectPinned` is false for the editor variant, `closeAll` defaults to
 * `keepPinned: false`). The dirty guard is a dialog the test bundle cannot
 * answer, so every tab here is clean.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { clearNotifications, notifications } from "../platform/notifications";
import { appendAndFocus, focusedIndex, openDocuments, togglePinAt, type DocumentInfo } from "./tabs";
import { registerEditorTabActions } from "../actions/editorTabs";
import { closeAllTabsForce, closeFocusedTab, closeOtherTabsGuarded } from "./EditorArea";
import { resetClosedTabs } from "./closedTabs";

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

test("Close All Tabs closes a pinned editor tab, as the reference's closeAll does", async () => {
  const undoTabs = registerEditorTabActions();
  seed(doc(1, "/p/a.rs"), doc(2, "/p/b.rs"));
  togglePinAt(0);
  clearNotifications();
  await getAction("editor.closeAllTabs")!.run({});
  expect(paths()).toEqual([]);
  expect(notifications().map((n) => n.text)).not.toContain("Tab is pinned: pinned tabs stay open");
  undoTabs();
});

test("Close Other Tabs keeps a pinned tab, as the reference's closeOthers does", async () => {
  seed(doc(1, "/p/a.rs"), doc(2, "/p/b.rs"), doc(3, "/p/c.rs"));
  togglePinAt(0);
  focusedIndex.set(2);
  const closed = await closeOtherTabsGuarded(focusedIndex());
  // From c, the close takes b: a is pinned, c is the tab the close keeps.
  expect(closed.map((d) => d.path)).toEqual(["/p/b.rs"]);
  expect(paths()).toEqual(["/p/a.rs", "/p/c.rs"]);
  expect(openDocuments()[focusedIndex()]?.path).toBe("/p/c.rs");
});

test("Close Tab closes a pinned editor tab without a refusal", async () => {
  seed(doc(1, "/p/a.rs"));
  togglePinAt(0);
  clearNotifications();
  // The action's own `doc_close` needs a server this bundle has none of, so the
  // model's helper is what proves the close, as `tabs.test.tsx` keeps the wire
  // out of the model's tests.
  resetClosedTabs();
  const closed = await closeFocusedTab();
  expect(closed?.path).toBe("/p/a.rs");
  expect(paths()).toEqual([]);
  expect(notifications().map((n) => n.text)).not.toContain("Tab is pinned: a.rs");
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
