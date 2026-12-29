/**
 * The Git window's content tabs, tested without the backend: the order
 * IntelliJ's `ChangesViewContentManager` weights give them, the fallback to
 * the Log when the shown tab is no longer listed, and the labels the extra
 * log tabs and worktree rows take. The strip and the bodies need the mounted
 * panel, so they stay with the app's own verification.
 */
import { expect, test } from "nsh/test";
import { baseName, gitTabs, logTabLabel, shownTab, worktreeName } from "./gitTabs";

test("the tabs are Local Changes, Log and Worktrees, in IntelliJ's order", () => {
  expect(gitTabs()).toEqual([
    { id: "changes", label: "Local Changes" },
    { id: "log", label: "Log" },
    { id: "worktrees", label: "Worktrees" },
  ]);
});

test("a tab no longer listed falls back to the Log, a listed one stays", () => {
  const tabs = gitTabs();
  expect(shownTab("console", tabs)).toBe("log");
  expect(shownTab("incoming", tabs)).toBe("log");
  expect(shownTab("stashes", tabs)).toBe("log");
  expect(shownTab("changes", tabs)).toBe("changes");
  expect(shownTab("worktrees", tabs)).toBe("worktrees");
});

test("the labels of the log tabs name their kind and target as the reference does", () => {
  expect(logTabLabel("log", "origin/main")).toBe("Log: origin/main");
  expect(logTabLabel("history", "src/panels/git.tsx")).toBe("History: git.tsx");
  expect(logTabLabel("update", "12:34")).toBe("Update Info: 12:34");
});

test("a worktree row is named by its folder, separators and trailing slash aside", () => {
  expect(worktreeName("/repos/openidea/w19")).toBe("w19");
  expect(worktreeName("C:\\repos\\openidea")).toBe("openidea");
  expect(worktreeName("/repos/openidea/")).toBe("openidea");
  expect(worktreeName("/")).toBe("/");
  expect(baseName("src/panels/")).toBe("panels");
});
