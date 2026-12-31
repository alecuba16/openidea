/**
 * The Commit tool window's content tabs: which tabs the header draws for the
 * counts and the selected tab, and how a stash subject splits into the branch
 * and text its row shows. The reference's own tests of `gitTabs.ts` cover the
 * combined case this shell cannot reach (no settings surface for the combine
 * switch), so the separate-tab cases are the ones asserted here.
 */
import { expect, test } from "nsh/test";
import { stashLabel, stashTabs } from "./commitTabs";

test("the stash tabs are Shelf and Stash when not combined, in that order", () => {
  const tabs = stashTabs({ combine: false, shelfCount: 0, stashCount: 3, tab: "changes" });
  expect(tabs.map((t) => t.id)).toEqual(["stashes"]);
  expect(tabs[0]!.label).toBe("Stash");
  expect(tabs[0]!.count).toBe(3);
});

test("an empty shelf hides its tab until one exists or it is shown", () => {
  expect(stashTabs({ combine: false, shelfCount: 0, stashCount: 0, tab: "changes" })).toEqual([
    { id: "stashes", label: "Stash" },
  ]);
  // An empty Shelf tab stays while it is the tab shown, as the reference keeps it.
  const shown = stashTabs({ combine: false, shelfCount: 0, stashCount: 0, tab: "shelf" });
  expect(shown.map((t) => t.id)).toEqual(["shelf", "stashes"]);
  expect(shown[0]!.count).toBeUndefined();
});

test("a shelf with entries shows its tab with its count", () => {
  const tabs = stashTabs({ combine: false, shelfCount: 2, stashCount: 0, tab: "changes" });
  expect(tabs.map((t) => t.id)).toEqual(["shelf", "stashes"]);
  expect(tabs[0]!.count).toBe(2);
});

test("a stash subject splits into the branch and the user-facing text", () => {
  expect(stashLabel("WIP on main: 1a2b3c fix the row")).toEqual({
    branch: "main",
    text: "1a2b3c fix the row",
  });
  expect(stashLabel("On feature/x: thing")).toEqual({ branch: "feature/x", text: "thing" });
  // A plain message has no branch to show, and an empty subject keeps the whole message.
  expect(stashLabel("just a message")).toEqual({ branch: null, text: "just a message" });
  expect(stashLabel("On main: ")).toEqual({ branch: "main", text: "On main: " });
});
