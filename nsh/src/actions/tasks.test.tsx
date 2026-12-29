import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { registerTaskActions } from "./tasks";

test("registers the task-family menu actions", () => {
  const undo = registerTaskActions();
  const registered = [
    "build.buildProject",
    "build.buildModule",
    "build.rebuildProject",
    "build.buildArtifacts",
    "build.compileFile",
    "run.run",
    "run.debug",
    "run.coverage",
    "run.profile",
    "run.stop",
    "analyze.inspectCode",
    "analyze.inspectFile",
    "analyze.locateDuplicates",
    "code.cleanup",
    "code.reformat",
    "code.commentLine",
    "code.commentBlock",
    "code.moveLineUp",
    "code.moveLineDown",
    "code.duplicateLine",
    "code.deleteLine",
    "code.sortLines",
    "code.reverseLines",
    "code.autoIndentLines",
    "code.foldAll",
    "code.unfoldAll",
    "code.foldToggle",
    "code.foldSelection",
    "code.optimizeImports",
    "code.collapseBlock",
    "code.completion",
    "code.extendSelection",
    "code.shrinkSelection",
    "code.rearrange",
    "code.showErrorDescription",
    "http.showToolWindow",
    "http.newRequest",
    "run.chooseConfig",
    "run.chooseDebugConfig",
    "run.editConfigs",
    "db.openConsole",
    "db.showToolWindow",
    "deployment.browseRemoteHost",
    "deployment.openInBrowser",
    "deployment.toggleAutoUpload",
    "deployment.uploadTo",
    "deployment.uploadToDefault",
    "deployment.downloadFrom",
    "deployment.downloadFromDefault",
    "deployment.deleteFromServer",
    "deployment.compareWithDefault",
    "deployment.compareWith",
    "deployment.syncWith",
  ];
  for (const id of registered) expect(getAction(id)?.id).toBe(id);
  // The ids with no real surface stay unregistered rather than stubbed
  // (`deployment.configure` moved to the shell's registration: it opens the
  // settings dialog's deployment page).
  const unregistered = [
    "build.cmake",
    "run.updateApplication",
    "analyze.stackTrace",
    "code.expandToLevel1",
    "code.insertLiveTemplate",
    "code.quickDocumentation",
    "db.newDataSource",
  ];
  for (const id of unregistered) expect(getAction(id)).toBeUndefined();
  undo();
  for (const id of registered) expect(getAction(id)).toBeUndefined();
});
