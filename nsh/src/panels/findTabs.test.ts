/**
 * The Find window's per-search tabs (`findTabs.ts`, the reference's
 * `windowStore.ts`): one tab per search, a new search replacing the selected
 * tab unless it is pinned, the `MAX_TABS` cap with the earliest unpinned tab
 * going, the `describeQuery` title over this port's project-wide queries, and
 * the neighbour rule the reference's close computes. Pure state, so the test
 * drives it with no backend.
 */
import { expect, test } from "nsh/test";
import { createFindTabs, findTabTitle, type FindQuery } from "./findTabs";

const query = (pattern: string, over: Partial<FindQuery> = {}): FindQuery => ({
  pattern,
  isRegex: false,
  caseSensitive: false,
  wholeWord: false,
  scope: { kind: "project" },
  ...over,
});

const search = (over: { running?: boolean; pinned?: boolean } = {}) => ({
  files: [],
  summary: null,
  running: false,
  failure: "",
  collapsed: new Set<string>(),
  selected: null,
  ...over,
});

test("findTabTitle is the reference's describeQuery over a project-wide query", () => {
  expect(findTabTitle(query("inventory"))).toBe("'inventory' in Project");
});

test("findTabTitle adds the mask parenthetical and the context note the query carries", () => {
  expect(findTabTitle(query("inventory", { include: ["*.rs"] }))).toBe("'inventory' in Project (*.rs)");
  expect(findTabTitle(query("inventory", { context: "inComments" }))).toBe("'inventory' in Project, inComments");
  expect(findTabTitle(query("inventory", { include: ["*.rs", "*.toml"], context: "exceptComments" }))).toBe(
    "'inventory' in Project (*.rs, *.toml), exceptComments",
  );
});

test("a new search replaces the selected tab unless it is pinned", () => {
  const tabs = createFindTabs();
  tabs.openTab(1, search(), query("first"));
  expect(tabs.openTab(2, search(), query("second"))).toBe(2);
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([2]);
  expect(tabs.state().tabs[0]!.title).toBe("'second' in Project");
});

test("a pinned tab stays and a new search opens beside it", () => {
  const tabs = createFindTabs();
  tabs.openTab(1, search(), query("first"));
  tabs.pinTab(1, true);
  tabs.openTab(2, search(), query("second"));
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([1, 2]);
  expect(tabs.state().active).toBe(2);
});

test("past MAX_TABS the first tab goes once no unpinned one can", () => {
  const tabs = createFindTabs();
  // A new search replaces the selected unpinned tab, so only pinned ones
  // accumulate: pin each as it opens, as the reference's Pin Tab does.
  for (let i = 1; i <= 8; i++) {
    tabs.openTab(i, search(), query(`q${i}`));
    tabs.pinTab(i, true);
  }
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
  tabs.openTab(9, search(), query("q9"));
  // Eight pinned tabs held the cap, so the ninth drops the earliest: tab 1.
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([2, 3, 4, 5, 6, 7, 8, 9]);
  expect(tabs.state().active).toBe(9);
});

test("an unpinned tab goes before a pinned one past MAX_TABS", () => {
  const tabs = createFindTabs();
  tabs.openTab(1, search(), query("a"));
  tabs.pinTab(1, true);
  // Tabs 2..8 stay unpinned but accumulate only while the selection is the
  // pinned tab: select it before each open, as the reference's user does.
  for (let i = 2; i <= 8; i++) {
    tabs.selectTab(1);
    tabs.openTab(i, search(), query(`q${i}`));
  }
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
  tabs.selectTab(1);
  tabs.openTab(9, search(), query("q9"));
  // The pinned tab stays; the earliest unpinned one (2) goes.
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([1, 3, 4, 5, 6, 7, 8, 9]);
});

test("closeTab selects the neighbour after it, else the one before it", () => {
  const tabs = createFindTabs();
  tabs.openTab(1, search(), query("a"));
  tabs.pinTab(1, true);
  tabs.openTab(2, search(), query("b"));
  tabs.pinTab(2, true);
  tabs.openTab(3, search(), query("c"));
  tabs.selectTab(2);
  tabs.closeTab(2);
  expect(tabs.state().active).toBe(3);
  tabs.closeTab(3);
  expect(tabs.state().active).toBe(1);
  tabs.closeTab(1);
  expect(tabs.state().active).toBe(null);
  expect(tabs.state().tabs).toEqual([]);
});

test("patchTab updates one tab's results without touching the others", () => {
  const tabs = createFindTabs();
  tabs.openTab(1, search(), query("a"));
  tabs.pinTab(1, true);
  tabs.openTab(2, search(), query("b"));
  tabs.patchTab(2, { running: true, files: [{ path: "/x", relPath: "x", matches: [] }] });
  const t = tabs.state().tabs.find((x) => x.id === 2);
  expect(t?.running).toBe(true);
  expect(t?.files.length).toBe(1);
  expect(tabs.state().tabs.find((x) => x.id === 1)?.running).toBe(false);
});
