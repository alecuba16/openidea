import { expect, test } from "nsh/test";
import { createDebugTabs, sessionTabGroups, type DebugSession } from "./debugTabs";

const session = (id: number, over: Partial<DebugSession> = {}): DebugSession => ({
  id,
  name: `s${id}`,
  status: "running",
  parent: null,
  ...over,
});

test("sessionTabGroups makes one tab per root session, in arrival order", () => {
  const groups = sessionTabGroups([session(1), session(2)]);
  expect(groups.map((g) => g.owner).join()).toBe("1,2");
});

test("sessionTabGroups groups children and descendants under their root's tab", () => {
  const groups = sessionTabGroups([session(1), session(2, { parent: 1 }), session(3, { parent: 2 }), session(4)]);
  expect(groups.map((g) => g.owner).join()).toBe("1,4");
  expect(groups[0]!.children.map((s) => s.id).join()).toBe("2,3");
});

test("sessionTabGroups gives an orphaned child its own tab instead of dropping it", () => {
  const groups = sessionTabGroups([session(2, { parent: 1 }), session(3, { parent: 2 })]);
  expect(groups.map((g) => g.owner).join()).toBe("2,3");
});

test("createDebugTabs feeds the strip from the sessions it is given", () => {
  const tabs = createDebugTabs();
  tabs.setSessions([session(1), session(2, { parent: 1 })]);
  expect(
    tabs
      .state()
      .map((g) => g.owner)
      .join(),
  ).toBe("1");
  expect(
    tabs
      .state()[0]!
      .children.map((s) => s.id)
      .join(),
  ).toBe("2");
});

test("createDebugTabs maps a session to its root's tab, as an active child selects it", () => {
  const tabs = createDebugTabs();
  tabs.setSessions([session(1), session(2), session(3, { parent: 2 })]);
  expect(tabs.ownerOf(3)).toBe(2);
  expect(tabs.ownerOf(1)).toBe(1);
  expect(tabs.ownerOf(9)).toBeNull();
});

test("createDebugTabs collects the sessions a tab's close takes", () => {
  const tabs = createDebugTabs();
  tabs.setSessions([session(1), session(2), session(3, { parent: 2 }), session(4, { parent: 3 })]);
  expect(
    tabs
      .closingGroup(2)
      .map((s) => s.id)
      .join(),
  ).toBe("2,3,4");
  expect(tabs.closingGroup(9).length).toBe(0);
});

test("createDebugTabs selects the tab on the closed one's left, else the one on its right", () => {
  const tabs = createDebugTabs();
  tabs.setSessions([session(1), session(2), session(3)]);
  expect(tabs.neighbourAfterClose(2, [session(1), session(3)])).toBe(1);
  expect(tabs.neighbourAfterClose(3, [session(1), session(2)])).toBe(2);
  expect(tabs.neighbourAfterClose(1, [session(2), session(3)])).toBe(2);
  expect(tabs.neighbourAfterClose(1, [])).toBeNull();
});

test("createDebugTabs pins and unpins a tab", () => {
  const tabs = createDebugTabs();
  tabs.setSessions([session(1), session(2)]);
  tabs.pinTab(2, true);
  expect(tabs.state().find((g) => g.owner === 2)?.pinned).toBe(true);
  tabs.pinTab(2, false);
  expect(tabs.state().find((g) => g.owner === 2)?.pinned).toBe(false);
});
