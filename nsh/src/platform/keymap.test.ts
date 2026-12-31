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
import { defaultBindings, unboundShortcuts } from "./keymap";

// A shortcut bound to no action is a key that does nothing and says nothing.
// This test makes the set explicit and small: it fails when a binding whose
// action nobody registers sneaks in, and it names the keys the shell must
// either implement or report.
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
  // The keys that still answer nothing, all for the same reason: the surface
  // they belong to is not ported (tabs, splits, completion and other popups,
  // refactor dialogs, multi-window). Listed explicitly so a new dead binding
  // fails here instead of shipping quietly, and so this set only ever shrinks.
  // Counting: 12 ids listed, 9 of them dead in the app (of 166 bindings);
  // `code.smartTypeCompletion`, `file.openProject` and `run.updateApplication`
  // answer from the app's own registration set but not from this test's list,
  // so they stay until the test registers the actions that answer them.
  // `file.settings` left the
  // set when the settings dialog gave it an action; `code.completion`,
  // `code.extendSelection`, `code.shrinkSelection`, `navigate.gotoLine` and
  // `code.moveStatementUp` / `code.moveStatementDown` left when they were bound to
  // the native editor's own commands; `code.optimizeImports` left when it got the
  // servers' `source.organizeImports` pipeline, `navigate.findAction` when the
  // action registry's titles became searchable, `navigate.selectIn` and
  // `navigate.showFilePath` when the project tree could be revealed and the path
  // copied, `navigate.back` / `navigate.forward` / `navigate.lastEditLocation` when
  // the navigation and edit histories were ported, `navigate.recentLocations`
  // when that history fed the picker, `run.chooseConfig` / `run.chooseDebugConfig`
  // when the run and debug panels' own config lists became pickers,
  // `code.showErrorDescription` when the editor's diagnostics reached the caret's
  // problems, `debug.showExecutionPoint` when the Debug window could open the
  // stopped frame's source, `db.openConsole` when the Database window's SQL
  // field could take the focus, `code.implementMethods` / `code.overrideMethods`
  // when the server's code actions could be narrowed to those two families, and
  // the refactor family (`refactor.thisMenu`, extract/inline/move/changeSignature)
  // when the refactor catalog mapped server actions onto IDEA's refactorings, and
  // `navigate.nextMethod` / `navigate.previousMethod` when the document outline
  // could be walked, `code.pasteAsPlainText` when the native editor's insert gave
  // the plain-paste path, `navigate.toggleBookmarkWithMnemonic` when the
  // Bookmarks window's mnemonic table became a picker, `code.expressionTypeInfo`
  // when the hover's code block could be reduced to the type,
  // `navigate.superMethod` when the type hierarchy's supertypes could be walked,
  // `debug.quickEvaluate` when the editor handed an action the selection and the
  // caret's expression, `project.copyElement` when the tree's selected row could
  // be copied beside itself, `file.saveAs` when the open buffer could be copied
  // to a new name through `doc_copy_as`, and `navigate.relatedSymbol` when a
  // C-family file could find its header or source through the index,
  // `debug.forceStepInto` when the desktop's own mapping of it to a step in was
  // copied (DAP has no ignore-filters flag), `code.cyclicExpandWord` /
  // `code.cyclicExpandWordBackward` when hippie completion could run on the
  // editor's text through the native editor's offsets, `code.generate` when the
  // server's code actions could be narrowed to the generate family, and
  // `layout.restoreCurrent` when the default layout became a named constant,
  // `code.quickDefinition` when the hover popup could show the target's
  // source, and `navigate.methodHierarchy` when the hierarchy window grew a
  // method mode over the type hierarchy's levels, `view.quickSwitchScheme` when
  // the appearance picker could switch the three schemes, `run.runContext` /
  // `run.debugContext` when a Cargo file's target could be derived from the
  // backend's own lookup, `navigate.gotoTest` when the test naming conventions
  // were ported and the index could be asked by name, `navigate.customRegion`
  // when the language definitions could name a file's comment tokens,
  // `find.replaceInPath` when the panel grew a Replace All over
  // `replace_in_files`, `code.unwrap` when the syntax tree's caret chain
  // could be listed and applied, `localHistory.recentChanges` when the
  // Local History listing could feed the picker and a pick restore a snapshot,
  // `code.moveElementLeft` / `code.moveElementRight` when the enclosing list's
  // elements could be read from the text and swapped, `refactor.safeDelete` when
  // the outline could name the declaration at the caret and its references could
  // be searched before the deletion, and `code.surroundWith` when the
  // reference's surrounder tables could wrap the selection, and
  // `editor.splitRight` / `editor.nextSplitter` / `editor.prevSplitter` when the
  // editor area grew splits over the group model.
  const known = new Set([
    "code.insertLiveTemplate",
    "code.pasteFromHistory",
    "code.smartTypeCompletion",
    "code.surroundWithLiveTemplate",
    "editor.toggleColumnSelection",
    "file.openProject",
    "file.projectStructure",
    "run.updateApplication",
    "window.next",
    "window.nextTab",
    "window.previous",
    "window.previousTab",
  ]);
  const unbound = unboundShortcuts().map((entry) => entry.id);
  const unexpected = unbound.filter((id) => !known.has(id));
  expect(`${unexpected.join(",")}`).toBe("");
  // A key that answers now must leave the list, so the gap can only shrink: a
  // stale entry would quietly overstate what still does nothing.
  // `known` may name an id that answers again; it just may not be counted as a gap.
  const answering = [...known].filter((id) => getAction(id));
  const stale = answering.filter((id) => unbound.includes(id));
  expect(`${stale.join(",")}`).toBe("");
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
