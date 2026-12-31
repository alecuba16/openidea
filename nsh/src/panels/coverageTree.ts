/**
 * The coverage tree, ported from the reference's
 * `src/features/coverage/model.ts`: the suite's files as a directory tree
 * relative to the report's root, single-child directory chains compacted
 * (`src/main/java/com/x`), every directory summing its files, and the
 * reference's sort (directories first by name, or by a percentage with
 * files without data last). No view, no ipc: the panel and its tests share
 * these.
 */
import type { TreeItem } from "nsh/base";
import type { FileCoverage } from "./coverage";

export interface CoverageNode {
  /** Absolute path (directories too). */
  path: string;
  name: string;
  dir: boolean;
  children: CoverageNode[];
  linesTotal: number;
  linesCovered: number;
  branchesTotal: number;
  branchesCovered: number;
}

const join = (a: string, b: string) => (a ? `${a.replace(/\/$/, "")}/${b}` : b);

/**
 * The suite's files as a directory tree relative to `root` (files elsewhere
 * under their absolute directories); single-child directory chains are
 * compacted and every directory sums its files, as the reference's
 * `coverageTree` does.
 */
export function coverageTree(suite: { files: FileCoverage[] }, root: string, compactDirs = true): CoverageNode[] {
  const top: CoverageNode = {
    path: root,
    name: "",
    dir: true,
    children: [],
    linesTotal: 0,
    linesCovered: 0,
    branchesTotal: 0,
    branchesCovered: 0,
  };
  const prefix = root.replace(/\/$/, "") + "/";
  for (const f of suite.files) {
    const inside = f.path.startsWith(prefix);
    const rel = inside ? f.path.slice(prefix.length) : f.path.replace(/^\//, "");
    const parts = rel.split("/");
    let node = top;
    let base = inside ? root : "";
    for (const part of parts.slice(0, -1)) {
      base = inside || base ? join(base, part) : `/${part}`;
      let child = node.children.find((c) => c.dir && c.name === part);
      if (!child) {
        child = {
          path: base,
          name: part,
          dir: true,
          children: [],
          linesTotal: 0,
          linesCovered: 0,
          branchesTotal: 0,
          branchesCovered: 0,
        };
        node.children.push(child);
      }
      node = child;
    }
    node.children.push({
      path: f.path,
      name: parts[parts.length - 1]!,
      dir: false,
      children: [],
      linesTotal: f.linesTotal,
      linesCovered: f.linesCovered,
      branchesTotal: f.branchesTotal,
      branchesCovered: f.branchesCovered,
    });
  }
  const sum = (n: CoverageNode) => {
    if (!n.dir) return;
    n.children.forEach(sum);
    n.linesTotal = n.children.reduce((a, c) => a + c.linesTotal, 0);
    n.linesCovered = n.children.reduce((a, c) => a + c.linesCovered, 0);
    n.branchesTotal = n.children.reduce((a, c) => a + c.branchesTotal, 0);
    n.branchesCovered = n.children.reduce((a, c) => a + c.branchesCovered, 0);
  };
  const compact = (n: CoverageNode): CoverageNode => {
    let cur = n;
    while (cur.dir && cur.children.length === 1 && cur.children[0]!.dir) {
      const only = cur.children[0]!;
      cur = { ...only, name: `${cur.name}/${only.name}` };
    }
    return { ...cur, children: cur.children.map(compact) };
  };
  sum(top);
  return compactDirs ? top.children.map(compact) : top.children;
}

export type SortKey = "name" | "lines" | "branches";

const percent = (covered: number, total: number) => (total > 0 ? (covered * 100) / total : null);

/** Sorted copy: by name (directories first) or by a percentage (files without data last), as the reference's `sortTree`. */
export function sortTree(nodes: readonly CoverageNode[], key: SortKey, ascending: boolean): CoverageNode[] {
  const dir = ascending ? 1 : -1;
  const value = (n: CoverageNode) =>
    key === "lines" ? percent(n.linesCovered, n.linesTotal) : percent(n.branchesCovered, n.branchesTotal);
  const cmp = (a: CoverageNode, b: CoverageNode) => {
    if (key === "name") {
      if (a.dir !== b.dir) return a.dir ? -1 : 1;
      return dir * a.name.localeCompare(b.name);
    }
    const va = value(a);
    const vb = value(b);
    if (va === null || vb === null) return va === vb ? a.name.localeCompare(b.name) : va === null ? 1 : -1;
    return dir * (va - vb) || a.name.localeCompare(b.name);
  };
  return [...nodes].sort(cmp).map((n) => (n.dir ? { ...n, children: sortTree(n.children, key, ascending) } : n));
}

/** The tree nodes as `Tree` items, their paths as ids and their percentages kept for the rows. */
export function coverageTreeItems(nodes: readonly CoverageNode[]): TreeItem[] {
  return nodes.map((n) => ({
    id: n.path,
    label: n.name,
    ...(n.dir ? { children: coverageTreeItems(n.children), expandable: true } : {}),
  }));
}
