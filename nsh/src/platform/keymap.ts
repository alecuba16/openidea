/**
 * The default keymap, ported from the desktop app's macOS preset
 * (`src/platform/keymaps/intellij-macos.ts`): `Meta` becomes `mod`, `Ctrl`/`Alt`/
 * `Shift` keep their names. Keystrokes nsh cannot spell (chords, double
 * modifiers, mouse buttons) and keys nsh reserves are dropped, not invented.
 *
 * Only ids that are registered get a binding: nsh's keymap has no contexts, so
 * a keystroke bound to a missing action would swallow that key everywhere.
 * Panels and lanes register their actions first; a lane that lands later and
 * registers its ids before `bindDefaultKeymap()` runs needs no change here.
 */
import { keymap } from "nsh";
import { getAction, runAction } from "./actions";

// One owner per keystroke: nsh's keymap has no contexts, so where the reference
// splits a key between focused views, the global winner from its own comments stays.
// `always` is for the chords nsh hands to the focused text field as its own key
// (anything that types, moves the caret or deletes): they mean the same thing in
// the editor and in a dialog, so the binding takes them back.
type Binding = { id: string; keys: string[]; always?: boolean; overFocused?: boolean };

const bindings: Binding[] = [
  // Navigate
  { id: "navigate.gotoClass", keys: ["mod+o"] },
  { id: "navigate.gotoFile", keys: ["mod+shift+o"] },
  { id: "navigate.gotoSymbol", keys: ["mod+alt+o"] },
  // Shifted letters are still the editor's own keys, so the palette takes theirs back.
  { id: "navigate.findAction", keys: ["mod+shift+a"], always: true },
  { id: "navigate.recentFiles", keys: ["mod+e"] },
  { id: "navigate.recentLocations", keys: ["mod+shift+e"] },
  { id: "navigate.back", keys: ["mod+[", "mod+alt+left"], always: true, overFocused: true },
  { id: "navigate.forward", keys: ["mod+]", "mod+alt+right"], always: true, overFocused: true },
  // The editor binds mod+l (select line) itself, so the binding comes first.
  { id: "navigate.gotoLine", keys: ["mod+l"], always: true, overFocused: true },
  { id: "navigate.declaration", keys: ["mod+b"] },
  { id: "navigate.implementation", keys: ["mod+alt+b"] },
  { id: "navigate.typeDeclaration", keys: ["mod+shift+b", "ctrl+shift+b"] },
  { id: "navigate.fileStructure", keys: ["mod+f12"] },
  { id: "navigate.nextError", keys: ["f2"] },
  { id: "navigate.prevError", keys: ["shift+f2"] },
  { id: "navigate.callHierarchy", keys: ["ctrl+alt+h"] },
  { id: "navigate.typeHierarchy", keys: ["ctrl+h"] },
  { id: "navigate.methodHierarchy", keys: ["mod+shift+h"] },
  { id: "navigate.toggleBookmark", keys: ["f3"] },
  { id: "navigate.showBookmarks", keys: ["mod+f3"] },
  { id: "navigate.toggleBookmarkWithMnemonic", keys: ["alt+f3"] },
  { id: "navigate.selectIn", keys: ["alt+f1"] },
  { id: "navigate.showFilePath", keys: ["mod+alt+f12"] },
  // The editor binds mod+shift+backspace as a delete, so the navigation asks for it back.
  { id: "navigate.lastEditLocation", keys: ["mod+shift+backspace"], always: true, overFocused: true },
  { id: "navigate.gotoTest", keys: ["mod+shift+t"] },
  { id: "navigate.superMethod", keys: ["mod+u"] },
  // These arrows move the caret, which the focused text field owns, so they ask for the key back.
  { id: "navigate.relatedSymbol", keys: ["ctrl+mod+up"], always: true },
  { id: "navigate.nextMethod", keys: ["ctrl+shift+down"], always: true },
  { id: "navigate.previousMethod", keys: ["ctrl+shift+up"], always: true },
  { id: "navigate.customRegion", keys: ["mod+alt+."] },

  // Find
  // The editor owns mod+r as its own key, so the replace chord asks for it back,
  // the same class as the other mod+<letter> chords that must fire from the editor.
  { id: "find.inFile", keys: ["mod+f"] },
  { id: "find.replaceInFile", keys: ["mod+r"], always: true },
  { id: "find.inPath", keys: ["mod+shift+f"] },
  { id: "find.replaceInPath", keys: ["mod+shift+r"] },
  { id: "find.usages", keys: ["alt+f7"] },
  { id: "find.showUsages", keys: ["mod+alt+f7"] },

  // Code
  { id: "code.completion", keys: ["ctrl+space"] },
  { id: "code.smartTypeCompletion", keys: ["ctrl+shift+space"] },
  { id: "code.parameterInfo", keys: ["mod+p"] },
  { id: "code.quickDocumentation", keys: ["f1", "ctrl+j"] },
  { id: "code.quickDefinition", keys: ["alt+space", "mod+y"] },
  { id: "code.showIntentions", keys: ["alt+enter"] },
  { id: "code.reformat", keys: ["mod+alt+l"] },
  { id: "code.optimizeImports", keys: ["ctrl+alt+o"] },
  { id: "code.commentLine", keys: ["mod+/"] },
  { id: "code.commentBlock", keys: ["mod+alt+/", "ctrl+shift+/"] },
  // The editor binds alt+Up / alt+Down as line moves itself, so both pairs ask for them back.
  { id: "code.extendSelection", keys: ["alt+up"], always: true, overFocused: true },
  { id: "code.shrinkSelection", keys: ["alt+down"], always: true, overFocused: true },
  { id: "code.duplicateLine", keys: ["mod+d"] },
  { id: "code.deleteLine", keys: ["mod+backspace"] },
  { id: "code.moveLineUp", keys: ["alt+shift+up"], always: true, overFocused: true },
  { id: "code.moveLineDown", keys: ["alt+shift+down"], always: true, overFocused: true },
  // Arrows move the caret, which the focused text field owns, so these four ask for the key back.
  { id: "code.moveStatementUp", keys: ["mod+shift+up"], always: true },
  { id: "code.moveStatementDown", keys: ["mod+shift+down"], always: true },
  { id: "code.moveElementLeft", keys: ["mod+alt+shift+left"], always: true },
  { id: "code.moveElementRight", keys: ["mod+alt+shift+right"], always: true },
  { id: "code.surroundWith", keys: ["mod+alt+t"] },
  { id: "code.insertLiveTemplate", keys: ["mod+j"] },
  { id: "code.surroundWithLiveTemplate", keys: ["mod+alt+j"] },
  { id: "code.foldAll", keys: ["mod+shift+-"] },
  { id: "code.unfoldAll", keys: ["mod+shift+="] },
  { id: "editor.contextInfo", keys: ["ctrl+shift+q"] },
  { id: "code.collapseBlock", keys: ["mod+shift+."] },
  { id: "code.autoIndentLines", keys: ["ctrl+alt+i"] },
  { id: "analyze.inspectFile", keys: ["alt+shift+i"] },
  { id: "code.showErrorDescription", keys: ["mod+f1"] },
  { id: "code.pasteFromHistory", keys: ["mod+shift+v"] },
  // Delete is the editor's own key, so this one only fires with `always`.
  { id: "code.unwrap", keys: ["mod+shift+delete"], always: true },
  { id: "code.foldSelection", keys: ["mod+."] },
  { id: "editor.toggleColumnSelection", keys: ["mod+shift+8"] },
  { id: "code.cyclicExpandWord", keys: ["alt+/"] },
  { id: "code.cyclicExpandWordBackward", keys: ["alt+shift+/"] },
  { id: "editor.copyReference", keys: ["mod+alt+shift+c"] },
  { id: "code.pasteAsPlainText", keys: ["mod+alt+shift+v"] },
  { id: "code.expressionTypeInfo", keys: ["ctrl+shift+p"] },
  { id: "code.implementMethods", keys: ["ctrl+i"] },
  { id: "code.overrideMethods", keys: ["ctrl+o"] },
  { id: "code.generate", keys: ["mod+n"] },

  // Refactor
  { id: "refactor.thisMenu", keys: ["ctrl+t"] },
  { id: "refactor.rename", keys: ["shift+f6"] },
  { id: "refactor.changeSignature", keys: ["mod+f6"] },
  { id: "refactor.extractVariable", keys: ["mod+alt+v"] },
  { id: "refactor.extractMethod", keys: ["mod+alt+m"] },
  { id: "refactor.extractConstant", keys: ["mod+alt+c"] },
  { id: "refactor.extractField", keys: ["mod+alt+f"] },
  { id: "refactor.extractParameter", keys: ["mod+alt+p"] },
  { id: "refactor.inline", keys: ["mod+alt+n"] },
  { id: "refactor.move", keys: ["f6"] },
  // Delete is the editor's own key, so this one only fires with `always`.
  { id: "refactor.safeDelete", keys: ["mod+delete"], always: true },

  // File / editor tabs
  { id: "file.saveAs", keys: ["mod+shift+s"] },
  { id: "file.save", keys: ["mod+s"] },
  { id: "file.reloadFromDisk", keys: ["mod+alt+y"] },
  { id: "file.settings", keys: ["mod+,"] },
  { id: "file.projectStructure", keys: ["mod+;"] },
  { id: "file.openProject", keys: ["mod+shift+alt+o"] },
  { id: "file.newScratchFile", keys: ["mod+shift+n"] },
  { id: "editor.closeTab", keys: ["mod+w"] },
  { id: "toolwindow.closeContent", keys: ["ctrl+shift+f4"] },
  // Ctrl+arrows move a word in a text field; the reference gives them to the tabs.
  { id: "editor.nextTab", keys: ["ctrl+right", "mod+shift+]"], always: true },
  { id: "editor.prevTab", keys: ["ctrl+left", "mod+shift+["], always: true },
  { id: "editor.splitRight", keys: ["mod+\\"] },
  { id: "editor.nextSplitter", keys: ["alt+tab"] },
  { id: "editor.prevSplitter", keys: ["alt+shift+tab"] },
  { id: "window.next", keys: ["mod+alt+`"] },
  { id: "window.previous", keys: ["mod+alt+shift+`"] },
  { id: "window.nextTab", keys: ["mod+alt+pagedown"] },
  { id: "window.previousTab", keys: ["mod+alt+pageup"] },
  { id: "project.copyElement", keys: ["f5"] },

  // Tool windows
  { id: "toolwindow.project", keys: ["mod+1"] },
  { id: "toolwindow.bookmarks", keys: ["mod+2"] },
  { id: "toolwindow.find", keys: ["mod+3"] },
  { id: "toolwindow.run", keys: ["mod+4"] },
  { id: "toolwindow.debug", keys: ["mod+5"] },
  { id: "toolwindow.problems", keys: ["mod+6"] },
  { id: "toolwindow.structure", keys: ["mod+7"] },
  { id: "toolwindow.services", keys: ["mod+8"] },
  { id: "toolwindow.git", keys: ["mod+9"] },
  { id: "toolwindow.commit", keys: ["mod+0"] },
  { id: "toolwindow.terminal", keys: ["alt+f12"] },
  { id: "toolwindow.hideAll", keys: ["mod+shift+f12"] },
  { id: "toolwindow.maximize", keys: ["mod+shift+'"] },
  // They resize the tool window that last had the focus, along its own edge only.
  { id: "toolwindow.resizeLeft", keys: ["ctrl+alt+left"], always: true },
  { id: "toolwindow.resizeRight", keys: ["ctrl+alt+right"], always: true },
  { id: "toolwindow.resizeUp", keys: ["ctrl+alt+up"], always: true },
  { id: "toolwindow.resizeDown", keys: ["ctrl+alt+down"], always: true },
  { id: "db.openConsole", keys: ["mod+shift+l"] },
  { id: "layout.restoreCurrent", keys: ["shift+f12"] },
  { id: "toolwindow.jumpToLast", keys: ["f12"] },
  // Escape blurs the focused text field, so the binding takes it back.
  { id: "toolwindow.hideActive", keys: ["shift+escape"], always: true },

  // Build
  { id: "build.buildProject", keys: ["mod+f9"] },
  { id: "build.compileFile", keys: ["mod+shift+f9"] },

  // Run / debug
  { id: "run.run", keys: ["ctrl+r"] },
  { id: "run.debug", keys: ["ctrl+d"] },
  { id: "run.runContext", keys: ["ctrl+shift+r"] },
  { id: "run.debugContext", keys: ["ctrl+shift+d"] },
  { id: "run.stop", keys: ["mod+f2"] },
  { id: "run.updateApplication", keys: ["mod+f10"] },
  { id: "run.chooseConfig", keys: ["ctrl+alt+r"] },
  { id: "run.chooseDebugConfig", keys: ["ctrl+alt+d"] },
  { id: "run.editConfigs", keys: ["ctrl+alt+shift+r"] },
  { id: "debug.toggleBreakpoint", keys: ["mod+f8"] },
  { id: "debug.viewBreakpoints", keys: ["mod+shift+f8"] },
  { id: "debug.resume", keys: ["mod+alt+r", "f9"] },
  { id: "debug.stepOver", keys: ["f8"] },
  { id: "debug.stepInto", keys: ["f7"] },
  { id: "debug.stepOut", keys: ["shift+f8"] },
  { id: "debug.runToCursor", keys: ["alt+f9"] },
  { id: "debug.forceRunToCursor", keys: ["mod+alt+f9"] },
  { id: "debug.forceStepOver", keys: ["alt+shift+f8"] },
  { id: "debug.forceStepInto", keys: ["alt+shift+f7"] },
  { id: "debug.smartStepInto", keys: ["shift+f7"] },
  { id: "debug.showExecutionPoint", keys: ["alt+f10"] },
  { id: "debug.toggleTemporaryBreakpoint", keys: ["mod+alt+shift+f8"] },
  { id: "debug.attachToProcess", keys: ["alt+shift+f5"] },
  { id: "debug.evaluate", keys: ["alt+f8"] },
  { id: "debug.quickEvaluate", keys: ["mod+alt+f8"] },

  // VCS
  { id: "vcs.commit", keys: ["mod+k"] },
  { id: "vcs.push", keys: ["mod+shift+k"] },
  { id: "vcs.update", keys: ["mod+t"] },
  { id: "vcs.rollback", keys: ["mod+alt+z"] },
  { id: "vcs.addToVcs", keys: ["mod+alt+a"] },
  // Alt+Shift+C types a character, so the focused text field owns it and the binding takes it back.
  { id: "localHistory.recentChanges", keys: ["alt+shift+c"], always: true },

  // View
  { id: "view.quickSwitchScheme", keys: ["ctrl+`"] },
  { id: "view.zoomIn", keys: ["ctrl+alt+="] },
  { id: "view.zoomOut", keys: ["ctrl+alt+-"] },
  { id: "view.resetZoom", keys: ["ctrl+alt+0"] },

  // The rest of the reference's macOS preset, every dialog row nsh can spell:
  // chords, double modifiers, mouse buttons and reserved keys are dropped, and
  // where a stroke is already owned above, the row keeps the display only.
  // Agents
  { id: "agents.cycleEffort", keys: ["alt+t"] },
  { id: "agents.findInConversation", keys: ["mod+f"] },
  { id: "agents.focusInput", keys: ["mod+l"] },
  { id: "agents.newTask", keys: ["mod+shift+i"] },
  { id: "agents.review.nextChange", keys: ["alt+shift+pagedown"] },
  { id: "agents.review.previousChange", keys: ["alt+shift+pageup"] },
  { id: "agents.review.undoChange", keys: ["alt+shift+backspace"] },
  // Bookmarks
  { id: "navigate.gotoBookmark0", keys: ["ctrl+0"] },
  { id: "navigate.gotoBookmark1", keys: ["ctrl+1"] },
  { id: "navigate.gotoBookmark2", keys: ["ctrl+2"] },
  { id: "navigate.gotoBookmark3", keys: ["ctrl+3"] },
  { id: "navigate.gotoBookmark4", keys: ["ctrl+4"] },
  { id: "navigate.gotoBookmark5", keys: ["ctrl+5"] },
  { id: "navigate.gotoBookmark6", keys: ["ctrl+6"] },
  { id: "navigate.gotoBookmark7", keys: ["ctrl+7"] },
  { id: "navigate.gotoBookmark8", keys: ["ctrl+8"] },
  { id: "navigate.gotoBookmark9", keys: ["ctrl+9"] },
  { id: "navigate.toggleBookmark0", keys: ["ctrl+shift+0"] },
  { id: "navigate.toggleBookmark1", keys: ["ctrl+shift+1"] },
  { id: "navigate.toggleBookmark2", keys: ["ctrl+shift+2"] },
  { id: "navigate.toggleBookmark3", keys: ["ctrl+shift+3"] },
  { id: "navigate.toggleBookmark4", keys: ["ctrl+shift+4"] },
  { id: "navigate.toggleBookmark5", keys: ["ctrl+shift+5"] },
  { id: "navigate.toggleBookmark6", keys: ["ctrl+shift+6"] },
  { id: "navigate.toggleBookmark7", keys: ["ctrl+shift+7"] },
  { id: "navigate.toggleBookmark8", keys: ["ctrl+shift+8"] },
  { id: "navigate.toggleBookmark9", keys: ["ctrl+shift+9"] },
  // Code
  { id: "code.applyQuickFix", keys: ["alt+shift+enter"] },
  { id: "editor.inlineCompletion.trigger", keys: ["alt+\\"] },
  { id: "code.completeStatement", keys: ["mod+shift+enter"] },
  { id: "code.cycleCase", keys: ["alt+shift+u"] },
  { id: "code.externalDocumentation", keys: ["shift+f1"] },
  { id: "code.joinLines", keys: ["ctrl+shift+j"] },
  { id: "code.nextMethodOverload", keys: ["alt+down"] },
  { id: "code.previousMethodOverload", keys: ["alt+up"] },
  { id: "code.reformatDialog", keys: ["mod+alt+shift+l"] },
  { id: "code.splitLine", keys: ["mod+enter"] },
  { id: "code.startNewLine", keys: ["shift+enter"] },
  { id: "code.startNewLineBefore", keys: ["mod+alt+enter"] },
  { id: "code.toggleCase", keys: ["mod+shift+u"] },
  // Code Completion
  { id: "editor.chooseLookupItemReplace", keys: ["tab"] },
  // Database
  { id: "db.compareSchemas", keys: ["mod+d"] },
  { id: "db.copyAggregationResult", keys: ["mod+shift+c"] },
  { id: "db.copyReference", keys: ["mod+alt+shift+c"] },
  { id: "db.properties", keys: ["shift+enter"] },
  { id: "db.disconnect", keys: ["mod+f2"] },
  { id: "db.drop", keys: ["delete", "mod+backspace"] },
  { id: "db.duplicateSource", keys: ["mod+d"] },
  { id: "db.editData", keys: ["f4"] },
  { id: "db.findInValue", keys: ["mod+f"] },
  { id: "db.ddlToClipboard", keys: ["mod+alt+shift+g"] },
  { id: "db.ddlToConsole", keys: ["mod+alt+shift+b"] },
  { id: "db.goToDdl", keys: ["mod+b"] },
  { id: "db.jumpToConsole", keys: ["mod+shift+f10"] },
  { id: "db.modifyTable", keys: ["mod+f6"] },
  { id: "db.new", keys: ["mod+n"] },
  { id: "db.quickDoc", keys: ["f1"] },
  { id: "db.reformatValue", keys: ["mod+alt+l"] },
  { id: "db.refresh", keys: ["mod+r"] },
  { id: "db.rename", keys: ["shift+f6"] },
  { id: "db.nextResultTab", keys: [""] },
  { id: "db.previousResultTab", keys: ["mod+shift+[", "ctrl+left"] },
  { id: "db.setCellDefault", keys: ["mod+shift+backspace"] },
  { id: "db.setCellNull", keys: ["mod+alt+n"] },
  { id: "db.showDiagram", keys: ["mod+alt+shift+u"] },
  { id: "db.showDiagramPopup", keys: ["mod+alt+u"] },
  { id: "db.toggleBooleanCell", keys: ["space"] },
  // Debug
  { id: "debug.browseConsoleHistory", keys: ["mod+alt+e"] },
  { id: "debug.jumpToSource", keys: ["f4", "mod+down"] },
  { id: "debug.jumpToTypeSource", keys: ["shift+f4"] },
  { id: "debug.markObject", keys: ["f3"] },
  { id: "debug.moveWatchDown", keys: ["alt+shift+down"] },
  { id: "debug.moveWatchUp", keys: ["alt+shift+up"] },
  { id: "debug.rerun", keys: ["mod+r"] },
  { id: "debug.setValue", keys: ["f2"] },
  // Diff
  { id: "diff.applyLeftSide", keys: ["ctrl+mod+right"] },
  { id: "diff.applyRightSide", keys: ["ctrl+mod+left"] },
  { id: "diff.nextFile", keys: ["ctrl+shift+right"] },
  { id: "diff.prevFile", keys: ["ctrl+shift+left"] },
  { id: "diff.showSettings", keys: ["mod+shift+d"] },
  { id: "diff.jumpToSource", keys: ["f4", "mod+down"] },
  { id: "diff.nextDifference", keys: ["f7"] },
  { id: "diff.prevDifference", keys: ["shift+f7"] },
  { id: "diff.focusOppositePane", keys: ["ctrl+shift+tab"] },
  { id: "diff.dirs.synchronizeAll", keys: ["mod+enter"] },
  // Edit
  { id: "code.addCaretsToLineEnds", keys: ["alt+shift+g"] },
  { id: "code.addCaretNextOccurrence", keys: ["ctrl+g"] },
  { id: "editor.copyPathReference", keys: ["mod+shift+c"] },
  { id: "tool.pasteFromHistory", keys: ["mod+alt+shift+v"] },
  { id: "code.selectAllOccurrences", keys: ["ctrl+mod+g"] },
  { id: "code.unselectOccurrence", keys: ["ctrl+shift+g"] },
  // Editor Actions
  { id: "code.cutLineEnd", keys: ["ctrl+k"] },
  { id: "editor.codeBlockEnd", keys: [""] },
  { id: "editor.codeBlockEndWithSelection", keys: [""] },
  { id: "editor.codeBlockStart", keys: ["mod+alt+["] },
  { id: "editor.codeBlockStartWithSelection", keys: ["mod+alt+shift+["] },
  { id: "editor.matchBrace", keys: ["ctrl+m"] },
  { id: "editor.moveToPageBottom", keys: ["mod+pagedown"] },
  { id: "editor.moveToPageBottomWithSelection", keys: ["mod+shift+pagedown"] },
  { id: "editor.moveToPageTop", keys: ["mod+pageup"] },
  { id: "editor.moveToPageTopWithSelection", keys: ["mod+shift+pageup"] },
  { id: "editor.scrollToCenter", keys: ["ctrl+l"] },
  { id: "editor.toggleInsertState", keys: ["insert"] },
  // File
  { id: "project.newFile", keys: ["mod+n"] },
  { id: "project.newInThisDirectory", keys: ["ctrl+alt+n"] },
  // Find
  { id: "find.next", keys: ["mod+g"] },
  { id: "find.previous", keys: ["mod+shift+g"] },
  { id: "find.usagesInFile", keys: ["mod+f7"] },
  { id: "find.usagesSettings", keys: ["mod+alt+shift+f7"] },
  { id: "find.highlightUsages", keys: ["mod+shift+f7"] },
  { id: "find.openInWindow", keys: ["alt+f7"] },
  { id: "usages.rerun", keys: ["mod+r"] },
  { id: "find.rerun", keys: ["mod+r"] },
  // Folding
  { id: "code.fold", keys: ["mod+-"] },
  { id: "code.collapseRecursively", keys: ["mod+alt+-"] },
  { id: "code.unfold", keys: ["mod+="] },
  { id: "code.expandRecursively", keys: ["mod+alt+="] },
  // Git
  { id: "vcs.toggleAmend", keys: ["ctrl+alt+m"] },
  { id: "vcs.commitAndPush", keys: ["mod+alt+k"] },
  { id: "vcs.changelist.edit", keys: ["f2", "shift+f6"] },
  { id: "vcs.changelist.move", keys: ["mod+shift+m"] },
  { id: "vcs.newBranch", keys: ["mod+alt+n"] },
  { id: "vcs.nextChange", keys: ["ctrl+alt+shift+down"] },
  { id: "vcs.prevChange", keys: ["ctrl+alt+shift+up"] },
  { id: "vcs.reformatCommitMessage", keys: ["mod+alt+l"] },
  { id: "vcs.shelveSilently", keys: ["mod+shift+h"] },
  { id: "vcs.showMessageHistory", keys: ["ctrl+m"] },
  { id: "vcs.showDiff", keys: ["mod+d"] },
  { id: "vcs.unshelveSilently", keys: ["mod+alt+u"] },
  { id: "vcs.operations", keys: ["ctrl+v"] },
  // Git Log
  { id: "vcs.log.copyRevision", keys: ["mod+alt+shift+c"] },
  { id: "vcs.log.editMessage", keys: ["f2", "shift+f6"] },
  { id: "vcs.log.focusTextFilter", keys: ["ctrl+l"] },
  { id: "vcs.log.goToChild", keys: ["left"] },
  { id: "vcs.log.goToRef", keys: ["mod+f"] },
  { id: "vcs.log.goToParent", keys: ["right"] },
  { id: "vcs.log.newBranch", keys: ["mod+alt+n"] },
  { id: "vcs.log.refresh", keys: ["mod+r"] },
  // GitHub
  { id: "github.createPullRequest", keys: ["mod+n"] },
  { id: "github.issue.refresh", keys: ["mod+r"] },
  { id: "github.pullRequest.refresh", keys: ["mod+r"] },
  { id: "github.refresh", keys: ["mod+r"] },
  { id: "github.pullRequest.timeline.refresh", keys: ["mod+r"] },
  { id: "github.pullRequest.toggleViewed", keys: ["mod+shift+s"] },
  // Image
  { id: "image.actualSize", keys: ["mod+/"] },
  { id: "image.zoomIn", keys: ["mod+="] },
  { id: "image.zoomOut", keys: ["mod+-"] },
  // Inline Completion
  { id: "editor.inlineCompletion.dismiss", keys: ["escape"] },
  { id: "editor.inlineCompletion.accept", keys: ["tab"] },
  { id: "editor.inlineCompletion.acceptWord", keys: ["mod+right"] },
  { id: "editor.inlineCompletion.next", keys: [""] },
  { id: "editor.inlineCompletion.previous", keys: ["alt+["] },
  // Markdown
  { id: "markdown.toggleBold", keys: ["mod+b"] },
  { id: "markdown.toggleCodeSpan", keys: ["mod+shift+c"] },
  { id: "markdown.createLink", keys: ["mod+shift+u"] },
  { id: "markdown.preview.decreaseFontSize", keys: ["mod+-"] },
  { id: "markdown.preview.increaseFontSize", keys: ["mod+="] },
  { id: "markdown.toggleItalic", keys: ["mod+i"] },
  { id: "markdown.toggleStrikethrough", keys: ["mod+shift+s"] },
  // Merge
  { id: "merge.apply", keys: ["mod+enter"] },
  // Navigate
  { id: "navigate.navigationBar", keys: ["mod+up", "alt+home"] },
  { id: "emmet.nextEditPoint", keys: ["ctrl+alt+right"] },
  { id: "navigate.nextHighlightedUsage", keys: ["ctrl+alt+down"] },
  { id: "navigate.nextOccurrence", keys: ["mod+alt+down"] },
  { id: "emmet.previousEditPoint", keys: ["ctrl+alt+left"] },
  { id: "navigate.prevHighlightedUsage", keys: ["ctrl+alt+up"] },
  { id: "navigate.prevOccurrence", keys: ["mod+alt+up"] },
  { id: "navigate.searchText", keys: ["mod+alt+shift+e"] },
  { id: "navigate.headerSource", keys: ["f10"] },
  { id: "navigate.switcher", keys: ["ctrl+tab"] },
  // Project View
  { id: "project.collapseAll", keys: ["mod+-"] },
  { id: "project.copy", keys: ["mod+c"] },
  { id: "project.copyAbsolutePath", keys: ["mod+shift+c"] },
  { id: "project.cut", keys: ["mod+x"] },
  { id: "project.delete", keys: ["delete", "backspace", "mod+backspace"] },
  { id: "project.expandAll", keys: ["mod+="] },
  { id: "project.findUsages", keys: ["alt+f7"] },
  { id: "project.open", keys: ["f4", "mod+down"] },
  { id: "project.move", keys: ["f6"] },
  { id: "project.openInRightSplit", keys: ["shift+enter"] },
  { id: "project.paste", keys: ["mod+v"] },
  { id: "project.quickPreview", keys: ["space"] },
  { id: "project.reloadFromDisk", keys: ["mod+alt+y"] },
  { id: "project.rename", keys: ["shift+f6"] },
  // Run
  { id: "run.collapseAllTests", keys: ["mod+-"] },
  { id: "graphql.runQuery", keys: ["mod+enter"] },
  { id: "run.expandAllTests", keys: ["mod+="] },
  { id: "coverage.manageReports", keys: ["mod+alt+f6"] },
  { id: "run.recentTests", keys: ["mod+shift+;"] },
  { id: "run.rerun", keys: ["mod+r"] },
  { id: "notebook.runCell", keys: ["mod+enter", "ctrl+enter"] },
  { id: "notebook.runCellSelectBelow", keys: ["shift+enter"] },
  // Services
  { id: "services.addService", keys: ["mod+n"] },
  // Terminal
  { id: "terminal.new", keys: ["mod+t"] },
  { id: "terminal.runHighlightedCommand", keys: ["mod+enter"] },
  // Tools
  { id: "db.addRow", keys: ["mod+n"] },
  { id: "db.cancelRunningStatements", keys: ["mod+f2"] },
  { id: "db.deleteRows", keys: ["mod+backspace"] },
  { id: "db.duplicateRows", keys: ["mod+d"] },
  { id: "python.console.executeSelection", keys: ["alt+shift+e"] },
  { id: "db.execute", keys: ["mod+enter"] },
  { id: "db.goToColumn", keys: ["mod+f12"] },
  { id: "db.nextPage", keys: ["mod+alt+down"] },
  { id: "db.previousPage", keys: ["mod+alt+up"] },
  { id: "db.reloadPage", keys: ["mod+r"] },
  { id: "db.revertChanges", keys: ["mod+alt+z"] },
  { id: "db.revertSelected", keys: ["mod+alt+z"] },
  { id: "http.runRequest", keys: ["mod+enter"] },
  { id: "db.submitChanges", keys: ["mod+enter"] },
  // View
  { id: "editor.highlightingLevel", keys: ["mod+alt+shift+h"] },
  { id: "editor.decreaseFontSizeAll", keys: ["ctrl+shift+,"] },
  { id: "editor.increaseFontSizeAll", keys: ["ctrl+shift+."] },
  { id: "web.openInBrowser", keys: ["ctrl+shift+r"] },
  // Window
  { id: "toolwindow.focusEditor", keys: ["escape"] },
  { id: "workbench.stopBackgroundProcesses", keys: ["mod+shift+f2"] },
];

export function bindDefaultKeymap(): () => void {
  const undo: (() => void)[] = [];
  // One owner per keystroke, in table order: where the reference splits a key
  // between focused views, its global winner stays and the later row keeps only
  // the display, since the newest binding would otherwise steal the key.
  const claimed = new Set<string>();
  for (const { id, keys, always, overFocused } of bindings) {
    if (!getAction(id)) continue;
    const strokes = keys.filter((k) => !claimed.has(k));
    keys.forEach((k) => claimed.add(k));
    if (!strokes.length) continue;
    const run = () => void runAction(id);
    const options = {
      ...(always ? { when: "always" as const } : {}),
      ...(overFocused ? { overFocused: true } : {}),
    };
    undo.push(keymap.bind(Object.fromEntries(strokes.map((k) => [k, run])), options));
  }
  return () => undo.forEach((unbind) => unbind());
}

/** The default bindings, for the test that pins the ones nsh hands to the editor. */
export function defaultBindings(): Array<{ id: string; keys: string[]; always?: boolean; overFocused?: boolean }> {
  return bindings.map((b) => ({ ...b }));
}

/**
 * The bindings whose action is not registered, so a key that does nothing can
 * say which feature it belongs to instead of falling through in silence.
 *
 * `bindDefaultKeymap` skips these on purpose (a shortcut must never land on a
 * dead action), but skipping quietly made ⌘F and ⌘R indistinguishable from keys
 * nothing ever bound. Kept for the test, and any surface that wants to report
 * the gap, which no surface currently does.
 */
export function unboundShortcuts(): Array<{ id: string; keys: string[] }> {
  return bindings.filter(({ id }) => !getAction(id)).map(({ id, keys }) => ({ id, keys }));
}
