/**
 * `diff.compareWithClipboard`, proven registered and titled as the reference's
 * own Compare with Clipboard, the wave's ported partial menu id.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { registerDiffActions } from "./diff";

test("Compare with Clipboard is registered with the reference's title", () => {
  const undo = registerDiffActions();
  expect(getAction("diff.compareWithClipboard")?.title).toBe("Compare with Clipboard");
  undo();
  expect(getAction("diff.compareWithClipboard")).toBeUndefined();
});
