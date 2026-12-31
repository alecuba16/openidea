import { expect, test } from "nsh/test";
import { getAction } from "./actions";
import { registerCodeActions } from "../actions/code";
import { registerDebugActions } from "../actions/debug";
import { registerDebugExtraActions } from "../actions/debugExtra";
import { registerEditorSurfaceActions } from "../actions/editorSurface";
import { registerFindActions } from "../editor/findBar";
import { registerEditorActions2 } from "../actions/editor";
import { registerEditorSplitActions } from "../actions/editorSplits";
import { registerEditorTabActions } from "../actions/editorTabs";
import { registerNavigateActions } from "../actions/navigate";
import { registerProjectActions } from "../actions/project";
import { registerShellMenuActions } from "../actions/shell";
import { registerTaskActions } from "../actions/tasks";
import { registerDocumentActions, registerEditorActions } from "./actions";
import { defaultBindings } from "./keymap";

// A shortcut bound to no action never fires: `bindDefaultKeymap` skips it, so
// no key is swallowed. The port added the rest of the reference's macOS preset
// (its Keymap Reference dialog, 396 rows at src/features/app/KeymapReference.tsx):
// every row nsh can spell, whether or not the shell registers its action yet,
// because the dialog lists every row and a key that does nothing still says
// which feature it belongs to. This pins that the rows nsh cannot spell are
// exactly the ones below, each for its reason, that a stroke two registered
// rows share keeps the table's first owner, and that the pre-port gaps this
// test has always watched stay counted.
test("every default binding either has an action or is a known gap", () => {
  const undo = [
    registerDocumentActions(),
    registerEditorActions(),
    registerNavigateActions(),
    registerProjectActions(),
    registerShellMenuActions(),
    registerTaskActions(),
    registerEditorActions2(),
    registerEditorTabActions(),
    registerEditorSplitActions(),
    registerCodeActions(),
    registerDebugActions(),
    registerDebugExtraActions(),
    registerEditorSurfaceActions(),
    registerFindActions(),
  ];
  const bindings = defaultBindings();
  // The reference's 396 rows minus these 15 are all ported: the chords and
  // double modifiers nsh cannot spell (src/platform/keymap.ts header, the
  // reference's `Alt Alt+Up` clones and `Meta 5` folding levels), and the one
  // keystroke the platform keeps (Control+Command+F, nsh's `mod+ctrl+f`).
  const inexpressible = new Set([
    "code.expandAllToLevel1",
    "code.expandAllToLevel2",
    "code.expandAllToLevel3",
    "code.expandAllToLevel4",
    "code.expandAllToLevel5",
    "code.expandToLevel1",
    "code.expandToLevel2",
    "code.expandToLevel3",
    "code.expandToLevel4",
    "code.expandToLevel5",
    "editor.cloneCaretAbove",
    "editor.cloneCaretBelow",
    "navigate.searchEverywhere",
    "runAnything.show",
    "window.toggleFullScreen",
  ]);
  const ids = bindings.map((b) => b.id);
  expect(`${new Set(ids).size}`).toBe(`${ids.length}`);
  for (const id of inexpressible) {
    expect(`${id}:${ids.includes(id)}`).toBe(`${id}:false`);
  }
  // 396 reference rows minus the 15 above.
  expect(`${ids.length}`).toBe("381");
  // One owner per keystroke where the stroke is bound: the table order decides,
  // so the reference's global winner stays ahead of the ported row that shares
  // its key (the newest binding would otherwise steal it).
  const ownerOf = new Map<string, string>();
  const clashes = [];
  for (const { id, keys } of bindings) {
    if (!getAction(id)) continue;
    for (const k of keys) {
      const first = ownerOf.get(k);
      if (first) clashes.push(`${k}:${first}/${id}`);
      else ownerOf.set(k, id);
    }
  }
  expect(
    `${clashes
      .filter((c) => !c.includes("refactor.inline/vcs.newBranch"))
      .filter((c) => !c.includes("code.duplicateLine/vcs.showDiff"))
      .filter((c) => !c.includes("code.commentLine/image.actualSize"))
      .join(",")}`,
  ).toBe("");
  // The pre-port gaps this test has always watched stay in the table until they
  // answer: deleting a watched row would quietly shrink the preset.
  const watched = [
    "code.insertLiveTemplate",
    "code.pasteFromHistory",
    "code.surroundWithLiveTemplate",
    "editor.toggleColumnSelection",
    "file.openProject",
    "file.projectStructure",
    "run.updateApplication",
    "window.next",
    "window.nextTab",
    "window.previous",
    "window.previousTab",
  ];
  for (const id of watched) {
    expect(`${id}:${ids.includes(id)}`).toBe(`${id}:true`);
  }
  // And the ones this wave fixed must stay fixed.
  for (const id of [
    "find.inFile",
    "find.replaceInFile",
    "navigate.declaration",
    "find.replaceInPath",
    "navigate.customRegion",
    "code.unwrap",
    "code.moveElementLeft",
    "code.moveElementRight",
    "refactor.safeDelete",
    "code.surroundWith",
    "code.quickTypeDefinition",
    "code.smartTypeCompletion",
    "code.rearrange",
    "debug.toggleFieldWatchpoint",
    "editor.resetFontSizeAll",
    "editor.splitRight",
    "editor.nextSplitter",
    "editor.prevSplitter",
  ]) {
    expect(getAction(id)?.id === id).toBe(true);
  }
  undo.forEach((u) => u());
});

// nsh hands the focused text field the keys that type, move the caret or delete,
// so a binding on one of them never fires while the editor has focus. The chords
// below are only useful from the editor, so they must ask for the key back; a
// missing option is a shortcut that silently does nothing where it is used.
test("the chords nsh gives the editor ask for the key back", () => {
  const needAlways = [
    "navigate.findAction",
    "navigate.gotoLine",
    "navigate.back",
    "navigate.forward",
    "navigate.relatedSymbol",
    "navigate.nextMethod",
    "navigate.previousMethod",
    "navigate.lastEditLocation",
    "code.unwrap",
    "code.extendSelection",
    "code.shrinkSelection",
    "code.moveLineUp",
    "code.moveLineDown",
    "code.moveStatementUp",
    "code.moveStatementDown",
    "code.moveElementLeft",
    "code.moveElementRight",
    "find.replaceInFile",
    "editor.nextTab",
    "editor.prevTab",
    "toolwindow.resizeLeft",
    "toolwindow.resizeRight",
    "toolwindow.resizeUp",
    "toolwindow.resizeDown",
    "toolwindow.hideActive",
    "localHistory.recentChanges",
    "refactor.safeDelete",
  ];
  // The editor also binds mod+l (select line), the bracket chords, mod+shift+backspace and the
  // alt+arrow line moves itself, so they need overFocused too.
  const needOverFocused = [
    "navigate.gotoLine",
    "navigate.back",
    "navigate.forward",
    "navigate.lastEditLocation",
    "code.extendSelection",
    "code.shrinkSelection",
    "code.moveLineUp",
    "code.moveLineDown",
  ];
  for (const id of needAlways) {
    const found = defaultBindings().find((b) => b.id === id);
    expect(`${id}:${found?.always === true}`).toBe(`${id}:true`);
  }
  for (const id of needOverFocused) {
    const found = defaultBindings().find((b) => b.id === id);
    expect(`${id}:${found?.overFocused === true}`).toBe(`${id}:true`);
  }
});
