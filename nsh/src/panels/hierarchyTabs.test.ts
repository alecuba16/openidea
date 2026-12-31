/**
 * The Hierarchy window's content tabs (`HierarchyTabs` in the reference's
 * `HierarchyView.tsx`, the `tabs` slice of its `hierarchy.ts` store): one tab
 * per hierarchy, a new one taking the selected tab's place unless it is
 * pinned. Each tab saves its own tree when it stops being selected, and
 * `tabHierarchy` answers the tree a tab owns. Pure state, no backend.
 */
import { expect, test } from "nsh/test";
import { createHierarchyTabs, hierarchyTitle, rootLabel, type SavedHierarchy } from "./hierarchyTabs";

const saved = (name: string, over: Partial<SavedHierarchy> = {}): SavedHierarchy => ({
  mode: "call",
  direction: "incoming",
  root: { name, method: null, path: "/p/a.rs", line: 1, col: 1 },
  children: new Map(),
  failed: new Set(),
  loading: false,
  expanded: ["root"],
  ...over,
});

test("hierarchyTitle names the mode, direction and root, as the reference's does", () => {
  expect(hierarchyTitle("call", "incoming", "main")).toBe("Callers of main");
  expect(hierarchyTitle("call", "outgoing", "main")).toBe("Callees of main");
  expect(hierarchyTitle("type", "incoming", "Shape")).toBe("Supertypes of Shape");
  expect(hierarchyTitle("type", "outgoing", "Shape")).toBe("Subtypes of Shape");
  expect(hierarchyTitle("method", "outgoing", "Shape.draw")).toBe("Method Hierarchy of Shape.draw");
});

test("rootLabel is Class.method for a method hierarchy's root, else the class name", () => {
  expect(rootLabel({ name: "Shape", method: "draw(&self, g: &Gfx)", path: "/p/a.rs", line: 1, col: 1 })).toBe(
    "Shape.draw",
  );
  expect(rootLabel({ name: "Shape", method: null, path: "/p/a.rs", line: 1, col: 1 })).toBe("Shape");
});

test("a new hierarchy takes the selected tab's place unless it is pinned, then opens beside it", () => {
  const tabs = createHierarchyTabs();
  expect(tabs.state().tabs.length).toBe(0);
  tabs.openTab();
  tabs.live(saved("foo"));
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([1]);
  tabs.openTab();
  tabs.live(saved("bar"));
  // The second hierarchy replaced the first, not opened beside it.
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([1]);
  tabs.pinTab(1, true);
  tabs.openTab();
  tabs.live(saved("baz"));
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([1, 2]);
  expect(tabs.state().active).toBe(2);
});

test("selecting another tab swaps the saved tree in and the live tree out", () => {
  const tabs = createHierarchyTabs();
  tabs.openTab();
  tabs.live(saved("foo", { mode: "type", direction: "outgoing" }));
  tabs.pinTab(1, true);
  tabs.openTab();
  tabs.live(saved("bar", { mode: "call", direction: "incoming" }));
  tabs.selectTab(1);
  const live = tabs.state().live;
  expect(live?.mode).toBe("type");
  expect(live?.direction).toBe("outgoing");
  // Back again: the second tab's tree is still its own.
  tabs.selectTab(2);
  expect(tabs.state().live?.mode).toBe("call");
});

test("closing the selected tab selects the one after it, else the one before", () => {
  const tabs = createHierarchyTabs();
  tabs.openTab();
  tabs.live(saved("a"));
  tabs.pinTab(1, true);
  tabs.openTab();
  tabs.live(saved("b"));
  tabs.openTab();
  tabs.live(saved("c"));
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([1, 2]);
  tabs.closeTab(2);
  expect(tabs.state().active).toBe(1);
  expect(tabs.state().live?.root?.name).toBe("a");
  tabs.closeTab(1);
  expect(tabs.state().tabs).toEqual([]);
  expect(tabs.state().live).toBeNull();
});

test("closeTab on the last tab closes the window: no tabs and no live tree left", () => {
  const tabs = createHierarchyTabs();
  tabs.openTab();
  tabs.live(saved("a"));
  tabs.closeTab(1);
  expect(tabs.state().tabs).toEqual([]);
  expect(tabs.state().active).toBeNull();
  expect(tabs.state().live).toBeNull();
});
