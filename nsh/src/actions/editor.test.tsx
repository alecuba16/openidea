import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { registerEditorActions2 } from "./editor";

test("registers the editor and toolwindow menu actions", () => {
  const undo = registerEditorActions2();
  const registered = [
    "editor.copyPath",
    "editor.copyReference",
    "editor.contextInfo",
    "editor.closeTab",
    "editor.toggleZen",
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
  ];
  for (const id of registered) expect(getAction(id)?.id === id);
  // The ids with no real surface stay unregistered rather than stubbed.
  const unregistered = [
    "editor.closeAllTabs",
    "editor.closeOtherTabs",
    "editor.nextTab",
    "editor.prevTab",
    "editor.reopenClosedTab",
    "editor.pinTab",
    "editor.splitRight",
    "editor.splitDown",
    "editor.unsplit",
    "editor.unsplitAll",
    "editor.changeSplitOrientation",
    "editor.maximizeInSplit",
    "editor.nextSplitter",
    "editor.prevSplitter",
    "editor.moveToOppositeGroup",
    "editor.openInOppositeGroup",
    "editor.resetFontSize",
    "editor.resetFontSizeAll",
    "editor.toggleColumnSelection",
    "editor.toggleLocalGutterIcons",
    "editor.toggleLocalIndentGuides",
    "editor.toggleLocalLineNumbers",
    "editor.toggleLocalWhitespaces",
    "editor.toggleSoftWrap",
    "editor.toggleRenderedDocs",
  ];
  for (const id of unregistered) expect(getAction(id)).toBeUndefined();
  undo();
  for (const id of registered) expect(getAction(id)).toBeUndefined();
});
