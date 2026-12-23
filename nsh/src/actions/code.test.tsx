import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { registerCodeActions } from "./code";

test("registers the refactor, vcs, svn and local-history actions it can run", () => {
  const undo = registerCodeActions();
  const registered = [
    "code.moveElementLeft",
    "code.moveElementRight",
    "refactor.rename",
    "vcs.cherryPick.continue",
    "vcs.cherryPick.abort",
    "vcs.revert.continue",
    "vcs.revert.abort",
    "svn.cleanup",
    "svn.copyUrl",
    "localHistory.putLabel",
    "localHistory.recentChanges",
  ];
  for (const id of registered) expect(getAction(id)?.id).toBe(id);
  // The ids with no real surface stay unregistered rather than stubbed.
  const unregistered = [
    "refactor.changeSignature",
    "refactor.extractMethod",
    "refactor.extractVariable",
    "refactor.extractConstant",
    "refactor.extractField",
    "refactor.extractParameter",
    "refactor.extractInterface",
    "refactor.extractTypeAlias",
    "refactor.inline",
    "refactor.move",
    "refactor.pullMembersUp",
    "refactor.pushMembersDown",
    "refactor.safeDelete",
    "refactor.thisMenu",
    "svn.lock",
    "svn.unlock",
    "svn.relocate",
    "svn.switchUrl",
    "svn.merge",
    "svn.browseRepository",
    "svn.export",
    "svn.properties",
    "svn.compareWithBranch",
    "svn.configureBranches",
    "svn.updateOptions",
    "vcs.localHistory",
  ];
  for (const id of unregistered) expect(getAction(id)).toBeUndefined();
  undo();
  for (const id of registered) expect(getAction(id)).toBeUndefined();
});
