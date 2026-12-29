/** The Find Usages tree's pure shape: grouping and ids, as the reference nests them. */
import { expect, test } from "nsh/test";
import { groupByFile, usageId, usageItems, SUMMARY_ID, type UsageFileGroup } from "./usagesTree";
import type { Location } from "./usagesView";

const at = (line: number, col: number): Location => ({
  path: "",
  range: { start: { line, col }, end: { line, col } },
});

const loc = (path: string, line: number, col = 0): Location => ({ ...at(line, col), path });

test("groupByFile keeps the server's order and groups each file's usages", () => {
  const groups = groupByFile([loc("/a/lib.rs", 10), loc("/a/main.rs", 3), loc("/a/lib.rs", 40), loc("/a/lib.rs", 10)]);
  expect(groups.map((g) => g.path)).toEqual(["/a/lib.rs", "/a/main.rs"]);
  expect(groups[0]!.usages.map((u) => u.range.start.line)).toEqual([10, 40, 10]);
});

test("usageId keeps two usages on one line apart by column", () => {
  expect(usageId("/a/lib.rs", loc("/a/lib.rs", 10, 0))).not.toBe(usageId("/a/lib.rs", loc("/a/lib.rs", 10, 4)));
  expect(usageId("/a/lib.rs", loc("/a/lib.rs", 10, 0))).toBe(usageId("/a/lib.rs", loc("/a/lib.rs", 10, 0)));
});

test("usageItems nests summary > file > usage, the reference's three levels", () => {
  const groups: UsageFileGroup[] = [
    { path: "/a/lib.rs", usages: [loc("/a/lib.rs", 10), loc("/a/lib.rs", 40)] },
    { path: "/a/main.rs", usages: [loc("/a/main.rs", 3)] },
  ];
  const items = usageItems(groups, 3);
  expect(items).toHaveLength(1);
  const summary = items[0]!;
  expect(summary.id).toBe(SUMMARY_ID);
  expect(summary.children).toHaveLength(2);
  expect(summary.children![0]!.label).toBe("lib.rs");
  expect(summary.children![0]!.children![0]!.label).toBe("11:1");
  expect(summary.children![1]!.children).toHaveLength(1);
});
