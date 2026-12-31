import { expect, test } from "nsh/test";
import {
  addEntry,
  customizeItems,
  defaultLayout,
  editableLayout,
  hiddenEntries,
  moveEntry,
  moveToGroup,
  newSeparator,
  removeEntry,
  resolveToolbar,
  SEARCH_ENTRY,
  toggleWidget,
  VCS_WIDGET,
  PROJECT_WIDGET,
  BUILD_WIDGET,
  RUN_WIDGET,
  NEW_TASK_WIDGET,
} from "./mainToolbar";

// The reference's own default (`defaultToolbar`, mainToolbar.ts:80): project and
// VCS left; build, run, New Task and Search Everywhere right, in that order.
test("the default layout is the reference's", () => {
  expect(resolveToolbar(null)).toEqual({
    left: [PROJECT_WIDGET, VCS_WIDGET],
    center: [],
    right: [BUILD_WIDGET, RUN_WIDGET, NEW_TASK_WIDGET, SEARCH_ENTRY],
  });
});

// Measured on the reference after unticking VCS Widget: the bar loses it, the
// layout remembers it as hidden, and the customize list moves it to the end.
test("a saved layout whose VCS widget was unticked keeps it hidden at the end of the list", () => {
  const saved = {
    left: [PROJECT_WIDGET],
    center: [],
    right: [BUILD_WIDGET, RUN_WIDGET, NEW_TASK_WIDGET, SEARCH_ENTRY],
    hidden: [VCS_WIDGET],
  };
  const shown = resolveToolbar(saved);
  expect(shown.left).toEqual([PROJECT_WIDGET]);
  expect(shown.right).toEqual([BUILD_WIDGET, RUN_WIDGET, NEW_TASK_WIDGET, SEARCH_ENTRY]);
  expect(customizeItems(shown, saved.hidden)).toEqual([
    { id: PROJECT_WIDGET, label: "Project Widget", checked: true },
    { id: BUILD_WIDGET, label: "Build Project", checked: true },
    { id: RUN_WIDGET, label: "Run Widget", checked: true },
    { id: NEW_TASK_WIDGET, label: "New Agent Task", checked: true },
    { id: SEARCH_ENTRY, label: "Search Everywhere", checked: true },
    { id: VCS_WIDGET, label: "VCS Widget", checked: false },
  ]);
});

// Measured on the reference: unticking Search Everywhere drops it for good, so
// the customize list no longer names it (an action entry is not "hidden").
test("an unticked action entry leaves the bar and is not offered again", () => {
  const layout = toggleWidget(editableLayout(null), SEARCH_ENTRY, "right");
  expect(layout.right).not.toContain(SEARCH_ENTRY);
  expect(layout.hidden).toEqual([]);
  expect(customizeItems(resolveToolbar(layout), layout.hidden).map((item) => item.label)).not.toContain(
    "Search Everywhere",
  );
});

// A widget saved by the reference shell and not drawn here stays in the layout:
// dropping it would silently rewrite another shell's toolbar.
test("an entry this shell does not draw is kept, and never listed", () => {
  const saved = {
    left: [PROJECT_WIDGET, "vcs.mergeRebase"],
    center: [],
    right: [RUN_WIDGET],
    hidden: ["plugin.thing"],
  };
  const shown = resolveToolbar(saved);
  expect(shown.left).toContain("vcs.mergeRebase");
  const labels = customizeItems(shown, saved.hidden).map((item) => item.label);
  // The unknown ids are kept in the layout and left out of the list; the widgets
  // the layout never named land at their default places.
  expect(labels).toEqual(["Project Widget", "VCS Widget", "Build Project", "Run Widget", "New Agent Task"]);
});

// A widget added since the layout was saved goes next to its default neighbour,
// as the reference's `insertAtDefault` does.
test("a widget missing from the saved layout lands at its default place", () => {
  const shown = resolveToolbar({
    left: [PROJECT_WIDGET],
    center: [],
    right: [BUILD_WIDGET, SEARCH_ENTRY],
    hidden: [VCS_WIDGET],
  });
  // VCS is hidden, so it is not reinserted; New Task slots in after Build, Run after it.
  expect(shown.left).toEqual([PROJECT_WIDGET]);
  expect(shown.right).toEqual([BUILD_WIDGET, RUN_WIDGET, NEW_TASK_WIDGET, SEARCH_ENTRY]);
});

test("toggling a widget back on returns it to its own side and un-hides it", () => {
  const off = toggleWidget(defaultLayout(), VCS_WIDGET, "left");
  expect(off.hidden).toEqual([VCS_WIDGET]);
  const on = toggleWidget(off, VCS_WIDGET, "left");
  expect(on.hidden).toEqual([]);
  expect(on.left).toEqual([PROJECT_WIDGET, VCS_WIDGET]);
});

test("the dialog moves entries between groups, reorders and removes them", () => {
  const layout = defaultLayout();
  // Move Run Widget to the centre group.
  const centred = moveToGroup(layout, "right", 1, "center");
  expect(centred.center).toEqual([RUN_WIDGET]);
  expect(centred.right).toEqual([BUILD_WIDGET, NEW_TASK_WIDGET, SEARCH_ENTRY]);
  // Move it down inside the right group, then remove it: a widget becomes hidden.
  const swapped = moveEntry(layout, "right", 0, 1);
  expect(swapped.right).toEqual([RUN_WIDGET, BUILD_WIDGET, NEW_TASK_WIDGET, SEARCH_ENTRY]);
  const removed = removeEntry(layout, "left", 1);
  expect(removed.left).toEqual([PROJECT_WIDGET]);
  expect(removed.hidden).toEqual([VCS_WIDGET]);
});

test("Add… puts an entry back after the selection and offers only hidden widgets", () => {
  const off = toggleWidget(defaultLayout(), VCS_WIDGET, "left");
  expect(hiddenEntries(off)).toEqual([VCS_WIDGET]);
  const back = addEntry(off, "left", 0, VCS_WIDGET);
  expect(back.left).toEqual([PROJECT_WIDGET, VCS_WIDGET]);
  expect(back.hidden).toEqual([]);
  expect(hiddenEntries(back)).toEqual([]);
});

test("a separator takes the first unused number", () => {
  const layout = defaultLayout();
  expect(newSeparator(layout)).toBe("separator:1");
  expect(newSeparator({ ...layout, right: ["separator:1", ...layout.right] })).toBe("separator:2");
});
