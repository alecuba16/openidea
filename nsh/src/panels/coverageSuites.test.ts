/**
 * The Coverage window's per-suite tabs (`CoverageTabs` in the reference's
 * `CoverageView.tsx` over its `store.ts`): one closable tab per imported
 * report, the active suites merged into one pseudo-suite drawn first while it
 * is the one shown. Pure state, no backend.
 */
import { expect, test } from "nsh/test";
import { createCoverageSuites, MERGED_ID, suiteTabs, type SuiteData } from "./coverageSuites";

const data = (name: string, linesCovered = 1): SuiteData => ({
  runner: name === "go" ? "go test" : "cargo-llvm-cov",
  hasBranches: true,
  files: [
    {
      path: `/p/${name}.rs`,
      lines: [{ line: 3, hits: linesCovered, branchesTotal: 0, branchesCovered: 0 }],
      linesTotal: 2,
      linesCovered: linesCovered,
      branchesTotal: 0,
      branchesCovered: 0,
    },
  ],
});

test("importing a report shows its suite alone, and the strip is null while none", () => {
  const suites = createCoverageSuites();
  expect(suites.state().active).toBeNull();
  const a = suites.import("run a", data("a"));
  expect(suites.state().tabs.map((s) => s.name)).toEqual(["run a"]);
  expect(suites.state().active?.id).toBe(a.id);
  expect(suites.state().active?.data.files.length).toBe(1);
});

test("a second import shows the newest suite, keeping the earlier tab", () => {
  const suites = createCoverageSuites();
  suites.import("run a", data("a"));
  suites.import("run b", data("b"));
  const { tabs, active } = suites.state();
  expect(tabs.map((s) => s.name)).toEqual(["run b", "run a"]);
  expect(active?.name).toBe("run b");
});

test("two selected suites merge into a Merged tab drawn first", () => {
  const suites = createCoverageSuites();
  const a = suites.import("run a", data("a"));
  const b = suites.import("run b", data("b"));
  suites.show([a.id, b.id]);
  const { active } = suites.state();
  expect(active?.id).toBe(MERGED_ID);
  // The merged pseudo-suite is listed first, as the reference's strip does.
  const items = suiteTabs(suites.state());
  expect(items[0]?.id).toBe(MERGED_ID);
  expect(items.map((s) => s.id).slice(1)).toEqual([b.id, a.id]);
  // The merged data sums its parts.
  const totals = active?.data.files.reduce((sum, f) => sum + f.linesCovered, 0) ?? 0;
  expect(totals).toBe(2);
});

test("closing a suite shows the newest one left; closing the merged tab shows the newest part", () => {
  const suites = createCoverageSuites();
  const a = suites.import("run a", data("a"));
  const b = suites.import("run b", data("b"));
  suites.show([a.id, b.id]);
  suites.close(MERGED_ID);
  expect(suites.state().active?.id).toBe(b.id);
  suites.close(b.id);
  expect(suites.state().active?.id).toBe(a.id);
  suites.close(a.id);
  expect(suites.state().active).toBeNull();
  expect(suites.state().tabs).toEqual([]);
});

test("suiteTabs draws the strip items: label from the name, tooltip from the runner and time", () => {
  const suites = createCoverageSuites();
  const a = suites.import("run a", data("a"));
  const b = suites.import("run b", data("b"));
  suites.show([a.id, b.id]);
  const items = suiteTabs(suites.state());
  expect(items[0]?.id).toBe(MERGED_ID);
  expect(items[0]?.label).toBe("run b + run a");
  expect(items[1]?.label).toBe("run b");
  expect(items[1]?.tooltip).toContain("cargo-llvm-cov");
});
