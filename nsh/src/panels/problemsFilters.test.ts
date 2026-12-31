/** The problems tree's pure filter rules, without the panel or the backend. */
import { expect, test } from "nsh/test";
import {
  FILTER_LABELS,
  matchesQuery,
  problemLocation,
  problemText,
  problemsEmptyText,
  scopedFiles,
  severityGroup,
  visibleRows,
  type Diagnostic,
  type ShowSeverities,
} from "./problemsFilters";

const at = (line: number, col: number) => ({ line, col });
const diag = (severity: Diagnostic["severity"], message: string, line = 0): Diagnostic => ({
  range: { start: at(line, 0), end: at(line, 3) },
  severity,
  message,
  source: "rust-analyzer",
});

const allShown: ShowSeverities = { error: true, warning: true, info: true };

test("severityGroup rides hint with info, as the reference's three filters do", () => {
  expect(severityGroup("hint")).toBe("info");
  expect(severityGroup("info")).toBe("info");
  expect(severityGroup("warning")).toBe("warning");
  expect(severityGroup("error")).toBe("error");
});

test("the filter labels name the reference's toolbar buttons", () => {
  expect(FILTER_LABELS.error).toBe("Show Errors");
  expect(FILTER_LABELS.warning).toBe("Show Warnings");
  expect(FILTER_LABELS.info).toBe("Show Infos and Hints");
});

test("a query matches only when every word occurs, in the message or the path", () => {
  const d = diag("error", "cannot find type `Foo` in this scope");
  expect(matchesQuery("/src/main.rs", d, "")).toBe(true);
  expect(matchesQuery("/src/main.rs", d, "cannot find")).toBe(true);
  expect(matchesQuery("/src/main.rs", d, "FIND type")).toBe(true);
  expect(matchesQuery("/src/main.rs", d, "main.rs type")).toBe(true);
  expect(matchesQuery("/src/main.rs", d, "missing")).toBe(false);
  expect(matchesQuery("/src/main.rs", d, "find type nowhere")).toBe(false);
});

test("visibleRows keeps the shown severities and the query's rows, dropping emptied files", () => {
  const files = [
    { path: "/a.rs", items: [diag("error", "one", 1), diag("warning", "two", 2)] },
    { path: "/b.rs", items: [diag("hint", "three", 3)] },
    { path: "/c.rs", items: [diag("info", "four", 4)] },
  ];
  const onlyErrors = visibleRows(files, { error: true, warning: false, info: false }, "");
  expect(onlyErrors).toHaveLength(1);
  expect(onlyErrors[0]?.d.message).toBe("one");
  const noHints = visibleRows(files, { error: false, warning: false, info: true }, "");
  expect(noHints.map((r) => r.d.message)).toEqual(["three", "four"]);
  const queried = visibleRows(files, allShown, "two");
  expect(queried.map((r) => r.d.message)).toEqual(["two"]);
  const byPath = visibleRows(files, allShown, "b.rs three");
  expect(byPath.map((r) => r.d.message)).toEqual(["three"]);
});

test("problemText copies the message with the source and its code, as the reference does", () => {
  const plain = { ...diag("error", "boom"), source: null };
  expect(problemText(plain)).toBe("boom");
  expect(problemText(diag("error", "boom"))).toBe("boom (rust-analyzer)");
  const coded = { ...diag("error", "boom"), code: 42 } as Diagnostic & { code: number };
  expect(problemText(coded)).toBe("boom (rust-analyzer(42))");
});

test("problemLocation is the reference's path:line:column, 1-based", () => {
  const d = diag("error", "boom", 9);
  d.range.start.col = 4;
  expect(problemLocation("/src/main.rs", d)).toBe("/src/main.rs:10:5");
});

// The scope tabs, one per kind: File holds the focused document alone, Project Errors every file's errors.
test("scopedFiles narrows each scope tab to its own kind of problem", () => {
  const files = [
    { path: "/a.rs", items: [diag("error", "one", 0), diag("warning", "two", 1)] },
    { path: "/b.rs", items: [diag("info", "three", 2)] },
  ];
  // File: only the focused document's rows, every severity.
  const fileTab = scopedFiles(files, "file", "/a.rs");
  expect(fileTab).toHaveLength(1);
  expect(fileTab[0]?.path).toBe("/a.rs");
  expect(fileTab[0]?.items.map((d) => d.message)).toEqual(["one", "two"]);
  // A focused document with no problems at all: the tab holds nothing.
  expect(scopedFiles(files, "file", "/c.rs")).toEqual([]);
  // No file open: the File tab holds nothing.
  expect(scopedFiles(files, "file", null)).toEqual([]);
  // Project Errors: every file's errors only, files with none drop out.
  const projectTab = scopedFiles(files, "project", null);
  expect(projectTab).toHaveLength(1);
  expect(projectTab[0]?.path).toBe("/a.rs");
  expect(projectTab[0]?.items.map((d) => d.message)).toEqual(["one"]);
});

test("the empty state names what each scope tab found nothing of", () => {
  expect(problemsEmptyText("file", null)).toBe("No file is open");
  expect(problemsEmptyText("file", "/a.rs")).toBe("No problems in this file");
  expect(problemsEmptyText("project", null)).toBe("No problems found");
});
