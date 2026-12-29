/**
 * The panels' own tab state, tested without the backend: the Commit window's
 * tab switch (the header and the body read the same signal) and the Compare
 * window's open / activate / close rules, which need no server round trip to
 * assert. The file lists the commands load stay untested here: a real
 * `openidea-server` owns them, as the smoke tests prove.
 */
import { expect, test } from "nsh/test";
import { currentCommitTab, setCommitTab } from "./commit";
import {
  activeComparisonId,
  comparisonTabs,
  showWorktreeComparison,
  closeComparison,
  activateComparison,
  resetComparisons,
} from "./compare";

test("the Commit window starts on the Commit tab and switches with the setter", () => {
  expect(currentCommitTab()).toBe("changes");
  setCommitTab("stashes");
  expect(currentCommitTab()).toBe("stashes");
  setCommitTab("shelf");
  expect(currentCommitTab()).toBe("shelf");
  setCommitTab("changes");
});

test("opening a comparison adds a closable tab and activates it", () => {
  showWorktreeComparison("1a2b3c", "1a2b3c");
  const opened = comparisonTabs().at(-1)!;
  expect(opened.title).toBe("Changes between 1a2b3c and Local Working Tree");
  expect(activeComparisonId()).toBe(opened.id);

  showWorktreeComparison("main", "main");
  const second = comparisonTabs().at(-1)!;
  expect(second.id).not.toBe(opened.id);
  expect(activeComparisonId()).toBe(second.id);

  // A tab is reactivated by id, not by reopening it.
  activateComparison(opened.id);
  expect(activeComparisonId()).toBe(opened.id);
  expect(comparisonTabs()).toHaveLength(2);
});

test("closing the active comparison activates the last remaining one", () => {
  resetComparisons();
  showWorktreeComparison("1a2b3c", "1a2b3c");
  showWorktreeComparison("main", "main");
  const [first, second] = comparisonTabs();
  expect(activeComparisonId()).toBe(second!.id);
  closeComparison(second!.id);
  expect(activeComparisonId()).toBe(first!.id);
  expect(comparisonTabs()).toHaveLength(1);
});

test("closing the last comparison leaves none active", () => {
  resetComparisons();
  showWorktreeComparison("1a2b3c", "1a2b3c");
  const [first] = comparisonTabs();
  closeComparison(first!.id);
  expect(activeComparisonId()).toBe(null);
  expect(comparisonTabs()).toHaveLength(0);
});
