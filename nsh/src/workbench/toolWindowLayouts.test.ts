/**
 * The named tool window layout store, ported from the reference's
 * `src/workbench/toolwindows/layouts.ts`: the pure state functions and the
 * persistence that keeps saved layouts across a restart.
 */
import { expect, test } from "nsh/test";
import { Storage } from "nsh";
import { active, DEFAULT_ACTIVE, DEFAULT_SIZES, shown, sizes } from "./Workbench";
import {
  LAYOUTS_STORAGE_KEY,
  layoutNameIssue,
  layoutNames,
  parseLayoutsState,
  putLayout,
  reloadLayouts,
  restoreCurrentLayout,
  restoreDefaultLayout,
  restoreFrom,
  restoreLayout,
  saveIntoActive,
  saveLayout,
  saveCurrentLayout,
  toolWindowLayouts,
} from "./toolWindowLayouts";

const empty: { layouts: []; active: null } = { layouts: [], active: null };

const snap = (bottom: number) => ({
  active: { ...DEFAULT_ACTIVE },
  shown: { left: true, right: false, bottom: bottom > 0 },
  sizes: { left: 240, right: 300, bottom },
});

test("putLayout appends, replaces the same name and makes it active", () => {
  let state = putLayout(empty, " A ", snap(400));
  expect(state.layouts.map((l) => l.name)).toEqual(["A"]);
  expect(state.active).toBe("A");
  state = putLayout(state, "B", snap(200));
  expect(state.layouts.map((l) => l.name)).toEqual(["A", "B"]);
  expect(state.active).toBe("B");
  state = putLayout(state, "A", snap(300));
  expect(state.layouts.map((l) => l.name)).toEqual(["A", "B"]);
  expect(state.layouts[0].layout.sizes.bottom).toBe(300);
  expect(state.active).toBe("A");
});

test("putLayout keeps the state for a name that is only spaces", () => {
  expect(putLayout(empty, "  ", snap(1))).toBe(empty);
});

test("restoreFrom returns the snapshot and the state with it active, or none", () => {
  const state = putLayout(empty, "Run", snap(320));
  const found = restoreFrom(state, "Run");
  expect(found?.snapshot.sizes.bottom).toBe(320);
  expect(found?.state.active).toBe("Run");
  expect(restoreFrom(state, "Missing")).toBeNull();
});

test("saveIntoActive needs an active layout and overwrites it", () => {
  const none = saveIntoActive(empty, snap(1));
  expect(none.saved).toBe(false);
  expect(none.state).toBe(empty);
  const state = putLayout(empty, "Run", snap(320));
  const next = saveIntoActive(state, snap(210));
  expect(next.saved).toBe(true);
  expect(next.state.layouts[0].layout.sizes.bottom).toBe(210);
  expect(next.state.active).toBe("Run");
});

test("layoutNameIssue carries the reference's two rejections", () => {
  expect(layoutNameIssue(["A"], "")).toBe("Enter a layout name");
  expect(layoutNameIssue(["A"], "  ")).toBe("Enter a layout name");
  expect(layoutNameIssue(["A", "B"], " B ", "A")).toBe("A layout with this name exists");
  expect(layoutNameIssue(["A"], "A", "A")).toBeNull();
  expect(layoutNameIssue(["A"], "C", "A")).toBeNull();
});

test("parseLayoutsState drops malformed entries and keeps only a saved active name", () => {
  const state = parseLayoutsState(
    JSON.stringify({ layouts: [{ name: "" }, { nope: 1 }, { name: "X", layout: 5 }], active: "X" }),
  );
  expect(state.layouts.map((l) => l.name)).toEqual(["X"]);
  expect(state.active).toBe("X");
  expect(state.layouts[0].layout.sizes).toEqual({ ...DEFAULT_SIZES });
  const noActive = parseLayoutsState(JSON.stringify({ layouts: [{ name: "X", layout: {} }], active: "Missing" }));
  expect(noActive.active).toBeNull();
  // A layout the previous version saved has no split records, so it loads with
  // the default: no split window open on either side.
  expect(noActive.layouts[0].layout.splitActive).toEqual({ left: null, right: null });
  expect(noActive.layouts[0].layout.splitShown).toEqual({ left: false, right: false });
  expect(parseLayoutsState("not json")).toEqual(empty);
  expect(parseLayoutsState(null)).toEqual(empty);
});

test("save and restore through the signals", async () => {
  await Storage.removeItem(LAYOUTS_STORAGE_KEY);
  await reloadLayouts();
  sizes.update((s) => ({ ...s, bottom: 460 }));
  active.set({ left: "terminal", right: null, bottom: null });
  expect(await saveLayout("Debugging")).toBe(true);
  expect(await saveLayout("  ")).toBe(false);
  sizes.update((s) => ({ ...s, bottom: 200 }));
  active.set({ ...DEFAULT_ACTIVE });
  expect(layoutNames()).toEqual(["Debugging"]);
  expect(await restoreLayout("Debugging")).toBe(true);
  expect(sizes().bottom).toBe(460);
  expect(active().left).toBe("terminal");
  expect(await restoreLayout("Missing")).toBe(false);
  await restoreDefaultLayout();
  expect(sizes()).toEqual({ ...DEFAULT_SIZES });
  expect(shown()).toEqual({ left: true, right: false, bottom: false });
  expect(toolWindowLayouts().active).toBeNull();
});

test("restoreCurrentLayout prefers the active layout and falls back to the default", async () => {
  await Storage.removeItem(LAYOUTS_STORAGE_KEY);
  await reloadLayouts();
  await restoreCurrentLayout();
  expect(sizes()).toEqual({ ...DEFAULT_SIZES });
  sizes.update((s) => ({ ...s, bottom: 460 }));
  await saveLayout("Debugging");
  sizes.update((s) => ({ ...s, bottom: 200 }));
  await restoreCurrentLayout();
  expect(sizes().bottom).toBe(460);
});

test("saveCurrentLayout overwrites the active layout and refuses without one", async () => {
  await Storage.removeItem(LAYOUTS_STORAGE_KEY);
  await reloadLayouts();
  expect(await saveCurrentLayout()).toBe(false);
  sizes.update((s) => ({ ...s, bottom: 460 }));
  await saveLayout("Debugging");
  sizes.update((s) => ({ ...s, bottom: 220 }));
  expect(await saveCurrentLayout()).toBe(true);
  sizes.update((s) => ({ ...s, bottom: 160 }));
  await restoreCurrentLayout();
  expect(sizes().bottom).toBe(220);
  expect(layoutNames()).toEqual(["Debugging"]);
});

test("saved layouts survive a reload through Storage", async () => {
  await Storage.removeItem(LAYOUTS_STORAGE_KEY);
  await saveLayout("Kept");
  await reloadLayouts();
  expect(layoutNames()).toEqual(["Kept"]);
  expect(toolWindowLayouts().active).toBe("Kept");
});
