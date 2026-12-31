/**
 * The GitHub Issues search history rule, ported from the reference's
 * `src/features/github/issues/searchHistory.ts`: `withIssueSearch` keeps the
 * last 10 searches newest first, skipping the empty and the default search
 * and moving a repeated one to the front, and the two per-project keys carry
 * the reference's own strings, so a desktop install's stored data reads back.
 */
import { expect, test } from "nsh/test";
import { issueSearchHistoryKey, issueLastSearchKey, withIssueSearch } from "./issueSearchHistory";
import type { IssueSearchValue } from "./githubIssues";

const v = (searchQuery: string): IssueSearchValue => ({ searchQuery });

test("withIssueSearch prepends, caps at 10 and moves a repeat to the front", () => {
  let history = Array.from({ length: 9 }, (_, i) => v(`q${i}`));
  history = withIssueSearch(history, v("new"));
  expect(history.map((h) => h.searchQuery)).toEqual(["new", "q0", "q1", "q2", "q3", "q4", "q5", "q6", "q7", "q8"]);
  // An 11th search pushes the oldest out.
  history = withIssueSearch(history, v("newer"));
  expect(history.length).toBe(10);
  expect(history[0].searchQuery).toBe("newer");
  expect(history[9].searchQuery).toBe("q7");
  // A repeat is moved to the front, not duplicated.
  history = withIssueSearch(history, v("q3"));
  expect(history.length).toBe(10);
  expect(history[0].searchQuery).toBe("q3");
  expect(history.filter((h) => h.searchQuery === "q3").length).toBe(1);
});

test("withIssueSearch keeps the history for the empty and the default search", () => {
  const history = [v("q0"), v("q1")];
  expect(withIssueSearch(history, v(""))).toEqual(history);
  expect(withIssueSearch(history, { state: "OPEN" })).toEqual(history);
  expect(withIssueSearch(history, { state: "OPEN" }, { state: "OPEN" })).toEqual(history);
  // Only the caller's own default is skipped: the reference's default is just one value.
  expect(withIssueSearch([], { state: "OPEN" }, { state: "CLOSED" })).toEqual([{ state: "OPEN" }]);
});

test("the keys are the reference's own, with the project root in them", () => {
  expect(issueSearchHistoryKey("/work/repo")).toBe("openidea.github.issueSearchHistory.v1:/work/repo");
  expect(issueLastSearchKey("/work/repo")).toBe("openidea.github.issueLastSearch.v1:/work/repo");
});
