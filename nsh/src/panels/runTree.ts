/**
 * The test-results tree's pure shape: the reports `run_test_reports` parsed
 * out of a finished run's JUnit XML, grouped class > test under the run, with
 * each case's own status. Separate so the nesting is testable without a
 * backend; `run.tsx` and `unitTests.tsx` share it.
 */
import type { TreeItem } from "nsh/base";

export type TestCaseStatus = "passed" | "failed" | "skipped";

export type TestCaseReport = {
  className: string;
  name: string;
  status: TestCaseStatus;
  durationMs: number | null;
  message: string | null;
  output: string | null;
  stdout: string | null;
};

/** One class group, first-seen order, as the reports arrive. */
export type ClassGroup = { className: string; cases: TestCaseReport[] };

/** Groups reports by class, keeping the reports' own order inside a class. */
export function groupByClass(reports: readonly TestCaseReport[]): ClassGroup[] {
  const byClass = new Map<string, TestCaseReport[]>();
  for (const r of reports) {
    const list = byClass.get(r.className);
    if (list) list.push(r);
    else byClass.set(r.className, [r]);
  }
  return [...byClass.entries()].map(([className, cases]) => ({ className, cases }));
}

/** One case's id: its class and name, so same-named cases in two classes stay two rows. */
export function caseId(className: string, name: string): string {
  return `t:${className}:${name}`;
}

/**
 * The tree the panels draw: run > class > test, each leaf's label naming the
 * case and its status, as the reference's test results tree nests.
 */
export function testResultItems(runName: string, reports: readonly TestCaseReport[]): TreeItem[] {
  if (!reports.length) return [];
  return [
    {
      id: "t:root",
      label: runName,
      children: groupByClass(reports).map((group) => ({
        id: `t:class:${group.className}`,
        label: group.className,
        children: group.cases.map((c) => ({
          id: caseId(group.className, c.name),
          label: c.name,
        })),
      })),
    },
  ];
}

/** A class group's aggregate status, as the reference's `nodeStatus` folds: failed beats passed beats skipped. */
export function classStatus(cases: readonly TestCaseReport[]): TestCaseStatus | null {
  if (!cases.length) return null;
  if (cases.some((c) => c.status === "failed")) return "failed";
  if (cases.some((c) => c.status === "passed")) return "passed";
  return "skipped";
}
