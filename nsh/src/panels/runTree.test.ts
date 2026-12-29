/** The test-results tree's pure shape: run > class > test, statuses folded. */
import { expect, test } from "nsh/test";
import { caseId, classStatus, groupByClass, testResultItems } from "./runTree";
import type { TestCaseReport } from "./runTree";

const c = (className: string, name: string, status: TestCaseReport["status"]): TestCaseReport => ({
  className,
  name,
  status,
  durationMs: 1,
  message: null,
  output: null,
  stdout: null,
});

test("groupByClass keeps first-seen class order and report order inside a class", () => {
  const groups = groupByClass([c("BTest", "one", "passed"), c("ATest", "x", "failed"), c("BTest", "two", "failed")]);
  expect(groups.map((g) => g.className)).toEqual(["BTest", "ATest"]);
  expect(groups[0]!.cases.map((x) => x.name)).toEqual(["one", "two"]);
});

test("testResultItems nests run > class > test", () => {
  const items = testResultItems("cargo test", [c("ATest", "x", "failed")]);
  expect(items).toHaveLength(1);
  expect(items[0]!.label).toBe("cargo test");
  const cls = items[0]!.children![0]!;
  expect(cls.label).toBe("ATest");
  expect(cls.children![0]!.label).toBe("x");
  expect(cls.children![0]!.id).toBe(caseId("ATest", "x"));
});

test("testResultItems is empty without reports, as an untimed console run is", () => {
  expect(testResultItems("cargo test", [])).toEqual([]);
});

test("classStatus folds: failed beats passed, passed beats skipped", () => {
  expect(classStatus([c("A", "x", "passed"), c("A", "y", "failed")])).toBe("failed");
  expect(classStatus([c("A", "x", "passed")])).toBe("passed");
  expect(classStatus([c("A", "x", "skipped")])).toBe("skipped");
  expect(classStatus([])).toBeNull();
});
