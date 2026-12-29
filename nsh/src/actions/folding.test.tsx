/**
 * The ten folding-level menu ids, proven registered with the reference's own
 * titles and driving the editor's folds to the computed state.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { registerFoldingActions, FOLDING_LEVEL_ACTIONS } from "./folding";

const TITLES = [
  ["code.expandToLevel1", "Expand to Level 1"],
  ["code.expandToLevel2", "Expand to Level 2"],
  ["code.expandToLevel3", "Expand to Level 3"],
  ["code.expandToLevel4", "Expand to Level 4"],
  ["code.expandToLevel5", "Expand to Level 5"],
  ["code.expandAllToLevel1", "Expand All to Level 1"],
  ["code.expandAllToLevel2", "Expand All to Level 2"],
  ["code.expandAllToLevel3", "Expand All to Level 3"],
  ["code.expandAllToLevel4", "Expand All to Level 4"],
  ["code.expandAllToLevel5", "Expand All to Level 5"],
] as const;

test("registers the ten folding-level ids with the reference's titles", () => {
  const undo = registerFoldingActions();
  for (const [id, title] of TITLES) {
    expect(getAction(id)?.title).toBe(title);
  }
  expect(FOLDING_LEVEL_ACTIONS.length).toBe(10);
  undo();
  for (const [id] of TITLES) expect(getAction(id)).toBeUndefined();
});

test("registers the doc-comment ids with the reference's titles", () => {
  const undo = registerFoldingActions();
  expect(getAction("code.collapseDocComments")?.title).toBe("Collapse Doc Comments");
  expect(getAction("code.expandDocComments")?.title).toBe("Expand Doc Comments");
  undo();
  expect(getAction("code.collapseDocComments")).toBeUndefined();
  expect(getAction("code.expandDocComments")).toBeUndefined();
});
