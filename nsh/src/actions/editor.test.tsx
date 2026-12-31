import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { clearNotifications, notifications } from "../platform/notifications";
import { DEFAULT_ACTIVE, DEFAULT_SHOWN, DEFAULT_SIZES, active, shown, sizes } from "../workbench/Workbench";
import { registerEditorActions2 } from "./editor";

test("registers the editor and toolwindow menu actions", () => {
  const undo = registerEditorActions2();
  const registered = [
    "edit.undo",
    "edit.redo",
    "edit.cut",
    "edit.copy",
    "edit.paste",
    "edit.selectAll",
    "editor.copyPath",
    "editor.copyReference",
    "editor.contextInfo",
    "editor.closeTab",
    "editor.toggleZen",
    "view.toggleZenMode",
    "toolwindow.hideAll",
    "toolwindow.hideSide",
    "toolwindow.hideActive",
    "toolwindow.jumpToLast",
    "toolwindow.focusEditor",
    "toolwindow.closeContent",
    "toolwindow.maximize",
    "toolwindow.resizeLeft",
    "toolwindow.resizeRight",
    "toolwindow.resizeUp",
    "toolwindow.resizeDown",
    "layout.save",
    "layout.saveCurrent",
    "layout.restoreCurrent",
    "layout.restoreDefault",
    "editor.reopenClosedTab",
    "editor.resetFontSizeAll",
  ];
  for (const id of registered) expect(getAction(id)?.id === id);
  // The ids with no real surface stay unregistered rather than stubbed.
  const unregistered = [
    "editor.closeAllTabs",
    "editor.closeOtherTabs",
    "editor.nextTab",
    "editor.prevTab",
    "editor.toggleColumnSelection",
    "editor.toggleLocalGutterIcons",
    "editor.toggleLocalIndentGuides",
    "editor.toggleLocalLineNumbers",
    "editor.toggleLocalWhitespaces",
    "editor.toggleRenderedDocs",
  ];
  for (const id of unregistered) expect(getAction(id)).toBeUndefined();
  undo();
  for (const id of registered) expect(getAction(id)).toBeUndefined();
});

test("the edit menu commands report when no editor is open", async () => {
  const undo = registerEditorActions2();
  clearNotifications();
  await getAction("edit.undo")!.run({});
  expect(notifications()[0]?.text).toBe("No file is open");
  undo();
});

test("Restore Current Layout puts the panels, sizes and maximize back", async () => {
  const undo = registerEditorActions2();
  active.set({ left: "terminal", right: "debug", bottom: null });
  shown.set({ left: false, right: true, bottom: true });
  sizes.update((s) => ({ ...s, bottom: 500 }));
  await getAction("layout.restoreCurrent")!.run({});
  expect(active()).toEqual({ ...DEFAULT_ACTIVE });
  expect(shown()).toEqual({ ...DEFAULT_SHOWN });
  expect(sizes()).toEqual({ ...DEFAULT_SIZES });
  undo();
});

test("Save Changes in Current Layout refuses without an active layout", async () => {
  const undo = registerEditorActions2();
  clearNotifications();
  await getAction("layout.saveCurrent")!.run({});
  expect(notifications()[0]?.text).toBe("No layout is active");
  undo();
});

test("view.toggleZenMode flips the panels and its title follows the mode", async () => {
  const undo = registerEditorActions2();
  const { DEFAULT_SHOWN, shown } = await import("../workbench/Workbench");
  expect(getAction("view.toggleZenMode")?.title).toBe("Enter Zen Mode");
  shown.set({ ...DEFAULT_SHOWN, left: true });
  await getAction("view.toggleZenMode")!.run({});
  expect(shown()).toEqual({ left: false, right: false, bottom: false });
  expect(getAction("view.toggleZenMode")?.title).toBe("Exit Zen Mode");
  await getAction("view.toggleZenMode")!.run({});
  expect(shown()).toEqual({ ...DEFAULT_SHOWN, left: true });
  expect(getAction("view.toggleZenMode")?.title).toBe("Enter Zen Mode");
  undo();
  expect(getAction("view.toggleZenMode")).toBeUndefined();
});

test("Close Tool Window Tab hides only the focused window's slot", async () => {
  const undo = registerEditorActions2();
  const { DEFAULT_ACTIVE, DEFAULT_SHOWN, DEFAULT_SPLIT_ACTIVE, DEFAULT_SPLIT_SHOWN, splitActive, splitShown } =
    await import("../workbench/Workbench");
  // The left anchor shows a primary window and a split one, as a dock with
  // Project beside Structure does; the split is the window used last.
  active.set({ ...DEFAULT_ACTIVE, left: "project" });
  shown.set({ ...DEFAULT_SHOWN, left: true });
  splitActive.set({ ...DEFAULT_SPLIT_ACTIVE, left: "structure" });
  splitShown.set({ ...DEFAULT_SPLIT_SHOWN, left: true });
  await getAction("toolwindow.closeContent")!.run({});
  // The split the focused window took is hidden, the primary beside it stays:
  // the reference's `hideToolWindow` hides one window, not the whole anchor.
  expect(shown()).toEqual({ ...DEFAULT_SHOWN, left: true });
  expect(splitShown()).toEqual({ ...DEFAULT_SPLIT_SHOWN, left: false });
  undo();
});
