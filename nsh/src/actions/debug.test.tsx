/** The Debug menu's session actions, over the Debug window's own machinery. */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { registerDebugActions } from "./debug";

test("registers the session and breakpoint actions", () => {
  const undo = registerDebugActions();
  for (const id of [
    "debug.resume",
    "debug.stepOver",
    "debug.stepInto",
    "debug.stepOut",
    "debug.toggleBreakpoint",
    "debug.toggleTemporaryBreakpoint",
  ])
    expect(getAction(id)?.id).toBe(id);
  undo();
  expect(getAction("debug.toggleTemporaryBreakpoint")).toBeUndefined();
});
