import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { registerDebugExtraActions } from "./debugExtra";

test("registers the remaining debug menu actions", () => {
  const undo = registerDebugExtraActions();
  const registered = [
    "debug.runToCursor",
    "debug.forceRunToCursor",
    "debug.forceStepOver",
    "debug.smartStepInto",
    "debug.resetFrame",
    "debug.evaluate",
    "debug.attachToProcess",
    "debug.showExecutionPoint",
    "debug.viewBreakpoints",
    "debug.toggleMethodBreakpoint",
    "debug.reloadChangedClasses",
  ];
  for (const id of registered) expect(getAction(id)?.id).toBe(id);
  // The ids with no real surface stay unregistered rather than stubbed.
  const unregistered = [
    "debug.quickEvaluate",
    "debug.forceStepInto",
    "debug.toggleTemporaryBreakpoint",
    "debug.toggleFieldWatchpoint",
    "macro.startRecording",
    "macro.stopRecording",
    "macro.playBack",
    "macro.playSaved",
    "macro.edit",
  ];
  for (const id of unregistered) expect(getAction(id)).toBeUndefined();
  undo();
  for (const id of registered) expect(getAction(id)).toBeUndefined();
});
