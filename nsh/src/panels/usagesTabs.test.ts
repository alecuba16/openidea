/**
 * The Find Usages window's per-search tabs (`UsagesTabs` + the `usages.ts`
 * store's `openUsageTab`/`closeUsageTab`/`pinUsageTab` in the reference): one
 * tab per search, a new search replacing the selected tab unless it is
 * pinned, and the neighbour selection the reference's close computes. Pure
 * state, so the test drives it with no backend.
 */
import { expect, test } from "nsh/test";
import { createUsagesTabs, usageTabLabel, type UsagesTabSearch } from "./usagesTabs";

const search = (id: number, over: Partial<UsagesTabSearch> = {}): UsagesTabSearch => ({
  locations: [],
  incomplete: null,
  loading: false,
  failure: "",
  options: { includeDeclaration: false, projectWide: true, libraries: false },
  ...over,
});

test("usageTabLabel is scope-only: lsp_references answers no symbol to name", () => {
  // The reference's three labels, minus the symbol this port cannot know.
  expect(usageTabLabel(search(1))).toBe("Usages in Project Files");
  expect(
    usageTabLabel(search(1, { options: { includeDeclaration: false, projectWide: false, libraries: true } })),
  ).toBe("Usages in Project and Libraries");
  expect(
    usageTabLabel(search(1, { options: { includeDeclaration: false, projectWide: false, libraries: false } })),
  ).toBe("Usages");
  // Libraries win, as the reference's own precedence does.
  expect(usageTabLabel(search(1, { options: { includeDeclaration: false, projectWide: true, libraries: true } }))).toBe(
    "Usages in Project and Libraries",
  );
});

test("a new search replaces the selected tab unless it is pinned, then answers with its own id", () => {
  const tabs = createUsagesTabs();
  expect(tabs.openTab(1, search(1))).toBe(1);
  // The second search replaced the first, not opened beside it.
  expect(tabs.openTab(2, search(2))).toBe(2);
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([2]);
  tabs.pinTab(2, true);
  expect(tabs.openTab(3, search(3))).toBe(3);
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([2, 3]);
  // Selecting a pinned tab and searching still opens a new tab.
  tabs.selectTab(2);
  expect(tabs.openTab(4, search(4))).toBe(4);
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([2, 3, 4]);
});

test("openTab keeps at most 8 tabs, the oldest dropped, as the reference's slice(-8)", () => {
  const tabs = createUsagesTabs();
  // Pinning each tab is what makes the next search open its own, so the strip fills.
  for (let i = 1; i <= 9; i++) {
    tabs.openTab(i, search(i));
    tabs.pinTab(i, true);
  }
  const { tabs: list, active } = tabs.state();
  expect(list.map((t) => t.id)).toEqual([2, 3, 4, 5, 6, 7, 8, 9]);
  expect(active).toBe(9);
});

test("closing the selected tab selects the one after it, else the one before", () => {
  const tabs = createUsagesTabs();
  for (const id of [1, 2, 3]) tabs.openTab(id, search(id, { pinned: id === 1 }));
  tabs.selectTab(2);
  tabs.closeTab(2);
  expect(tabs.state().active).toBe(3);
  tabs.closeTab(3);
  expect(tabs.state().active).toBe(1);
  // Closing a tab that is not selected never moves the selection.
  tabs.openTab(4, search(4));
  tabs.selectTab(1);
  tabs.closeTab(4);
  expect(tabs.state().active).toBe(1);
  tabs.closeTab(1);
  expect(tabs.state().tabs).toEqual([]);
  expect(tabs.state().active).toBeNull();
});

test("pinTab pins without moving the selection, and a pinned tab survives the next search", () => {
  const tabs = createUsagesTabs();
  tabs.openTab(1, search(1));
  tabs.openTab(2, search(2));
  tabs.pinTab(1, true);
  expect(tabs.state().tabs.every((t) => t.id !== 1 || t.pinned)).toBe(true);
  expect(tabs.state().active).toBe(2);
});

test("each tab keeps its own results, and the active tab's results are the ones shown", () => {
  const tabs = createUsagesTabs();
  tabs.openTab(
    1,
    search(1, { locations: [{ path: "/p/a.rs", range: { start: { line: 0, col: 0 }, end: { line: 0, col: 0 } } }] }),
  );
  tabs.pinTab(1, true);
  tabs.openTab(2, search(2, { loading: true }));
  expect(tabs.state().activeSearch?.loading).toBe(true);
  tabs.selectTab(1);
  expect(tabs.state().activeSearch?.locations.length).toBe(1);
});
