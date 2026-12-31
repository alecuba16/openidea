/**
 * The Run window's per-session tabs (`runTabs.ts`'s strip, the reference's
 * `closeSessionTab` / `closeSession` in `src/features/run/store.ts`): one tab
 * per run session, the live one stopping before its tab drops, and the
 * neighbour rule the reference's close computes. Pure state, so the test drives
 * it with no backend.
 */
import { expect, test } from "nsh/test";
import { createRunTabs, type RunTab } from "./runTabs";

const tab = (id: number, name: string, running = false, over: Partial<RunTab> = {}): RunTab => ({
  id,
  name,
  running,
  lines: [],
  cwd: null,
  reports: [],
  isTest: false,
  ...over,
});

test("openTab adds each session and selects it, keeping earlier ones", () => {
  const tabs = createRunTabs();
  tabs.openTab(tab(1, "cargo run inventory"));
  tabs.openTab(tab(2, "cargo test"));
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([1, 2]);
  expect(tabs.state().active).toBe(2);
});

test("selectTab switches the console's tab; an unknown id changes nothing", () => {
  const tabs = createRunTabs();
  tabs.openTab(tab(1, "a"));
  tabs.openTab(tab(2, "b"));
  tabs.selectTab(1);
  expect(tabs.state().active).toBe(1);
  tabs.selectTab(99);
  expect(tabs.state().active).toBe(1);
});

test("closeTab reports a live session and drops it, the neighbour after it first", () => {
  const tabs = createRunTabs();
  tabs.openTab(tab(1, "a"));
  tabs.openTab(tab(2, "b", true));
  tabs.openTab(tab(3, "c"));
  tabs.selectTab(2);
  const closed = tabs.closeTab(2);
  expect(closed.running).toBe(true);
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([1, 3]);
  expect(tabs.state().active).toBe(3);
});

test("closeTab of the last one selects the one before it, and null on the only one", () => {
  const tabs = createRunTabs();
  tabs.openTab(tab(1, "a"));
  tabs.openTab(tab(2, "b"));
  tabs.selectTab(2);
  tabs.closeTab(2);
  expect(tabs.state().active).toBe(1);
  tabs.closeTab(1);
  expect(tabs.state().active).toBe(null);
  expect(tabs.state().tabs).toEqual([]);
});

test("liveOf answers the tab's own state, null for a tab it never held", () => {
  const tabs = createRunTabs();
  tabs.openTab(tab(1, "a", true));
  expect(tabs.liveOf(1)).toBe(true);
  tabs.patchTab(1, { running: false });
  expect(tabs.liveOf(1)).toBe(false);
  expect(tabs.liveOf(9)).toBe(null);
});

test("pinTab keeps a tab while closeTab drops the unpinned ones", () => {
  const tabs = createRunTabs();
  tabs.openTab(tab(1, "a"));
  tabs.openTab(tab(2, "b"));
  tabs.pinTab(1, true);
  expect(tabs.state().tabs.find((t) => t.id === 1)?.pinned).toBe(true);
  // The strip's Close Other Tabs drops every unpinned tab but this one.
  for (const other of tabs.state().tabs) if (other.id !== 1 && !other.pinned) tabs.closeTab(other.id);
  expect(tabs.state().tabs.map((t) => t.id)).toEqual([1]);
});
