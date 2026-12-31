/**
 * The ten split ids, fail-first: every behaviour below is what the reference's
 * controller does over the group model, checked here before the module and
 * the rendering exist. The state is seeded straight into the signals, as
 * `openFile` fills them from the backend on a real run; no backend is
 * involved, so a split's buffer copy keeps the real buffer id and its
 * release rules are checked as list facts, not wire calls.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { focusedIndex, openDocuments, type DocumentInfo } from "../editor/tabs";
import { registerEditorSplitActions } from "./editorSplits";
import { activePaneTab, editorSplitView, resetEditorGroupsForTests } from "../editor/EditorArea";

const doc = (id: number, path: string): DocumentInfo => ({
  id,
  path,
  text: `text of ${path}`,
  version: 1,
  language: "rust",
  dirty: false,
  readOnly: false,
});

function seed(...docs: DocumentInfo[]) {
  openDocuments.set([]);
  for (const d of docs) openDocuments.update((all) => [...all, d]);
  focusedIndex.set(0);
  resetEditorGroupsForTests();
}

const TITLES: [string, string][] = [
  ["editor.splitRight", "Split Right"],
  ["editor.splitDown", "Split Down"],
  ["editor.unsplit", "Unsplit"],
  ["editor.unsplitAll", "Unsplit All"],
  ["editor.changeSplitOrientation", "Change Splitter Orientation"],
  ["editor.maximizeInSplit", "Maximize Editor / Normalize Splits"],
  ["editor.nextSplitter", "Go to Next Splitter"],
  ["editor.prevSplitter", "Go to Previous Splitter"],
  ["editor.moveToOppositeGroup", "Move to Opposite Group"],
  ["editor.openInOppositeGroup", "Open in Opposite Group"],
];

test("registers the ten split ids with the reference's titles, and undo unregisters them", () => {
  const undo = registerEditorSplitActions();
  for (const [id, title] of TITLES) expect(getAction(id)?.title).toBe(title);
  undo();
  for (const [id] of TITLES) expect(getAction(id)).toBeUndefined();
});

test("Split Right with one document opens a second group holding the active tab's copy", async () => {
  seed(doc(1, "/p/main.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.splitRight")!.run({});
  const view = editorSplitView();
  expect(view.paneIds.length).toBe(2);
  expect(view.layout.kind).toBe("split");
  if (view.layout.kind !== "split") return;
  expect(view.layout.dir).toBe("row");
  // The new group is active and its copy carries the real buffer id, not a minted copy id.
  expect(view.activePane).toBe(view.paneIds[1]);
  expect(openDocuments().map((d) => d.id)).toEqual([1]);
  // The active pane's tab keeps the source tab's path.
  expect(openDocuments()[focusedIndex()]?.path).toBe("/p/main.rs");
  undo();
});

test("Split Down splits in a column", async () => {
  seed(doc(1, "/p/main.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.splitDown")!.run({});
  const view = editorSplitView();
  expect(view.paneIds.length).toBe(2);
  expect(view.layout.kind).toBe("split");
  if (view.layout.kind !== "split") return;
  expect(view.layout.dir).toBe("column");
  undo();
});

test("Split Right with no documents is a clean no-op", async () => {
  seed();
  const undo = registerEditorSplitActions();
  await getAction("editor.splitRight")!.run({});
  expect(editorSplitView().paneIds.length).toBe(1);
  expect(openDocuments().length).toBe(0);
  undo();
});

test("Unsplit on one group is a silent no-op", async () => {
  seed(doc(1, "/p/main.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.unsplit")!.run({});
  expect(editorSplitView().paneIds.length).toBe(1);
  expect(openDocuments().map((d) => d.path)).toEqual(["/p/main.rs"]);
  undo();
});

test("Unsplit removes the active group and the neighbour becomes active", async () => {
  seed(doc(1, "/p/main.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.splitRight")!.run({});
  await getAction("editor.unsplit")!.run({});
  const view = editorSplitView();
  expect(view.paneIds.length).toBe(1);
  expect(view.activePane).toBe(view.paneIds[0]);
  undo();
});

test("Unsplit All with three groups leaves only the active group", async () => {
  seed(doc(1, "/p/main.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.splitRight")!.run({});
  await getAction("editor.splitRight")!.run({});
  await getAction("editor.unsplitAll")!.run({});
  const view = editorSplitView();
  expect(view.paneIds.length).toBe(1);
  expect(view.activePane).toBe(view.paneIds[0]);
  undo();
});

test("Change Splitter Orientation flips a row split into a column", async () => {
  seed(doc(1, "/p/main.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.splitRight")!.run({});
  await getAction("editor.changeSplitOrientation")!.run({});
  const view = editorSplitView();
  expect(view.layout.kind).toBe("split");
  if (view.layout.kind !== "split") return;
  expect(view.layout.dir).toBe("column");
  undo();
});

test("Maximize gives the active pane every split and a second press normalizes", async () => {
  seed(doc(1, "/p/main.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.splitRight")!.run({});
  await getAction("editor.maximizeInSplit")!.run({});
  let view = editorSplitView();
  expect(view.layout.kind).toBe("split");
  if (view.layout.kind !== "split") return;
  expect(view.layout.sizes).toEqual([0, 100]);
  await getAction("editor.maximizeInSplit")!.run({});
  view = editorSplitView();
  expect(view.layout.kind).toBe("split");
  if (view.layout.kind !== "split") return;
  expect(view.layout.sizes).toEqual([50, 50]);
  undo();
});

test("Go to Next / Previous Splitter walks and wraps the groups", async () => {
  seed(doc(1, "/p/main.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.splitRight")!.run({});
  await getAction("editor.splitRight")!.run({});
  // Three panes, active is the third: next wraps to the first.
  await getAction("editor.nextSplitter")!.run({});
  expect(editorSplitView().activePane).toBe(editorSplitView().paneIds[0]);
  // Prev from the first wraps to the last.
  await getAction("editor.prevSplitter")!.run({});
  expect(editorSplitView().activePane).toBe(editorSplitView().paneIds[2]);
  undo();
});

test("Next Splitter with one group changes nothing", async () => {
  seed(doc(1, "/p/main.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.nextSplitter")!.run({});
  expect(editorSplitView().paneIds.length).toBe(1);
  undo();
});

test("Move to Opposite Group moves the active tab, focus follows", async () => {
  seed(doc(1, "/p/main.rs"), doc(2, "/p/lib.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.splitRight")!.run({});
  // The new group holds the copy; back to the source, then move lib.rs over.
  const { activateEditorPane: activate } = await import("../editor/EditorArea");
  activate(editorSplitView().paneIds[0]);
  focusedIndex.set(1);
  await getAction("editor.moveToOppositeGroup")!.run({});
  const view = editorSplitView();
  expect(view.activePane).not.toBe(view.paneIds[0]);
  // The target held the copy of main.rs, so the moved lib.rs lands after it.
  expect(openDocuments().map((d) => d.path)).toEqual(["/p/main.rs", "/p/lib.rs"]);
  expect(openDocuments()[focusedIndex()]?.path).toBe("/p/lib.rs");
  undo();
});

test("Move to Opposite Group without a neighbour splits right and moves there", async () => {
  seed(doc(1, "/p/main.rs"), doc(2, "/p/lib.rs"));
  const undo = registerEditorSplitActions();
  focusedIndex.set(1);
  await getAction("editor.moveToOppositeGroup")!.run({});
  const view = editorSplitView();
  expect(view.paneIds.length).toBe(2);
  expect(view.activePane).toBe(view.paneIds[1]);
  expect(openDocuments().map((d) => d.path)).toEqual(["/p/lib.rs"]);
  undo();
});

test("Open in Opposite Group copies the tab without moving it, deduping by path", async () => {
  seed(doc(1, "/p/main.rs"), doc(2, "/p/lib.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.splitRight")!.run({});
  const { activateEditorPane: activate } = await import("../editor/EditorArea");
  activate(editorSplitView().paneIds[0]);
  focusedIndex.set(1);
  await getAction("editor.openInOppositeGroup")!.run({});
  // The source keeps its two tabs; the target focused the copy.
  expect(openDocuments().length).toBe(2);
  await getAction("editor.openInOppositeGroup")!.run({});
  // The target already holds the path: focus, not a duplicate.
  expect(openDocuments().length).toBe(2);
  undo();
});

test("Open in Opposite Group without a neighbour splits right with the active tab", async () => {
  seed(doc(1, "/p/main.rs"));
  const undo = registerEditorSplitActions();
  await getAction("editor.openInOppositeGroup")!.run({});
  const view = editorSplitView();
  expect(view.paneIds.length).toBe(2);
  expect(view.activePane).toBe(view.paneIds[1]);
  expect(openDocuments()[focusedIndex()]?.path).toBe("/p/main.rs");
  undo();
});

test("the active pane's active tab answers for the opposite-group ids", () => {
  seed(doc(1, "/p/main.rs"));
  const tab = activePaneTab();
  expect(tab?.tabId).toBe(1);
  openDocuments.set([]);
  expect(activePaneTab()).toBeNull();
});

test("every refusal path leaves the state unchanged without throwing", async () => {
  const undo = registerEditorSplitActions();
  seed();
  await getAction("editor.unsplit")!.run({});
  await getAction("editor.unsplitAll")!.run({});
  await getAction("editor.changeSplitOrientation")!.run({});
  await getAction("editor.maximizeInSplit")!.run({});
  await getAction("editor.nextSplitter")!.run({});
  await getAction("editor.prevSplitter")!.run({});
  await getAction("editor.moveToOppositeGroup")!.run({});
  await getAction("editor.openInOppositeGroup")!.run({});
  expect(editorSplitView().paneIds.length).toBe(1);
  seed(doc(1, "/p/main.rs"));
  await getAction("editor.splitDown")!.run({});
  await getAction("editor.unsplit")!.run({});
  await getAction("editor.unsplitAll")!.run({});
  await getAction("editor.changeSplitOrientation")!.run({});
  expect(editorSplitView().paneIds.length).toBe(1);
  expect(openDocuments().map((d) => d.path)).toEqual(["/p/main.rs"]);
  undo();
});

test("editorSplitView reports the main pane before any split", () => {
  seed(doc(1, "/p/main.rs"));
  expect(editorSplitView()).toEqual({
    paneIds: ["main"],
    layout: { kind: "pane", paneId: "main" },
    activePane: "main",
  });
  openDocuments.set([]);
  expect(editorSplitView().paneIds).toEqual(["main"]);
});
