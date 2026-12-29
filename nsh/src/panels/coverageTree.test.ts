/**
 * The coverage tree, as the reference's `coverageTree`/`sortTree` build it:
 * files under their directories, single-child chains compacted, directories
 * summing their files, sorted by name (directories first) or a percentage.
 */
import { expect, test } from "nsh/test";
import { coverageTree, coverageTreeItems, sortTree, type CoverageNode } from "./coverageTree";
import type { FileCoverage } from "./coverage";

function file(path: string, covered: number, total: number, bCovered = 0, bTotal = 0): FileCoverage {
  return {
    path,
    lines: [],
    linesTotal: total,
    linesCovered: covered,
    branchesTotal: bTotal,
    branchesCovered: bCovered,
  };
}

test("coverageTree nests files under their directories and sums every directory", () => {
  const nodes = coverageTree(
    { files: [file("/p/src/a.rs", 4, 10), file("/p/src/b.rs", 5, 10), file("/p/tests/t.rs", 0, 2)] },
    "/p",
  );
  expect(nodes.map((n) => n.name)).toEqual(["src", "tests"]);
  const src = nodes[0]!;
  expect(src.dir).toBe(true);
  // A directory sums its files, as the reference's `sum` does.
  expect([src.linesCovered, src.linesTotal]).toEqual([9, 20]);
  expect(src.children.map((c) => c.name)).toEqual(["a.rs", "b.rs"]);
  expect(src.children[1]?.linesCovered).toBe(5);
});

test("coverageTree compacts single-child directory chains, as the reference does", () => {
  const nodes = coverageTree({ files: [file("/p/src/main/java/x/F.java", 1, 2)] }, "/p");
  expect(nodes.length).toBe(1);
  // The whole chain src/main/java/x becomes one node.
  expect(nodes[0]?.name).toBe("src/main/java/x");
  expect(nodes[0]?.children.map((c) => c.name)).toEqual(["F.java"]);
  expect(nodes[0]?.linesTotal).toBe(2);
});

test("sortTree puts directories first by name, and sorts by a percentage elsewhere", () => {
  const nodes: CoverageNode[] = [
    {
      path: "/p/z.rs",
      name: "z.rs",
      dir: false,
      children: [],
      linesTotal: 10,
      linesCovered: 9,
      branchesTotal: 0,
      branchesCovered: 0,
    },
    {
      path: "/p/a.rs",
      name: "a.rs",
      dir: false,
      children: [],
      linesTotal: 10,
      linesCovered: 2,
      branchesTotal: 0,
      branchesCovered: 0,
    },
    {
      path: "/p/dir",
      name: "dir",
      dir: true,
      children: [],
      linesTotal: 4,
      linesCovered: 4,
      branchesTotal: 0,
      branchesCovered: 0,
    },
  ];
  expect(sortTree(nodes, "name", true).map((n) => n.name)).toEqual(["dir", "a.rs", "z.rs"]);
  // Worst percentage first (ascending).
  expect(sortTree(nodes, "lines", true).map((n) => n.name)).toEqual(["a.rs", "z.rs", "dir"]);
});

test("coverageTreeItems keeps the nodes' paths as ids and nests their children", () => {
  const nodes = coverageTree({ files: [file("/p/src/a.rs", 1, 2)] }, "/p");
  const items = coverageTreeItems(nodes);
  expect(items[0]?.id).toBe("/p/src");
  expect(items[0]?.children?.[0]?.id).toBe("/p/src/a.rs");
});
