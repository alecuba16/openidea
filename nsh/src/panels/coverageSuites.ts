/**
 * The Coverage window's per-suite tabs: the port of the reference's
 * `store.ts` suite slice and `CoverageTabs`'s items. One tab per imported
 * report, the active suites merged into one pseudo-suite (IDEA's merged
 * results) drawn first while it is the one shown. Pure state over the
 * `CoverageSuite` shape `coverage_import` answers, so the test drives it
 * with no backend.
 */
import { signal } from "nsh";
import type { FileCoverage } from "./coverage";

/** The id of the suite `active` merges from several active ones. */
export const MERGED_ID = "merged";

/** The reference keeps five recent suites. */
const MAX_SUITES = 5;

/** The suite data the backend answers, as `coverage.tsx` defines it. */
export type SuiteData = {
  runner: string;
  hasBranches: boolean;
  files: FileCoverage[];
};

/** One imported report: the data plus what its tab says. */
export type Suite = {
  id: string;
  name: string;
  createdAt: number;
  /** The report file it came from, so a re-import replaces it. */
  file?: string;
  data: SuiteData;
};

/** Lines of the same file in two suites, as the reference's `mergeFile`. */
function mergeFile(a: FileCoverage, b: FileCoverage, blocks: boolean): FileCoverage {
  const complete = (l: FileCoverage["lines"][number]) => blocks && l.hits > 0 && l.branchesTotal === 0;
  const byLine = new Map(a.lines.map((l) => [l.line, l]));
  for (const l of b.lines) {
    const other = byLine.get(l.line);
    if (!other) {
      byLine.set(l.line, l);
      continue;
    }
    const all = complete(other) || complete(l);
    byLine.set(l.line, {
      line: l.line,
      hits: Math.min(other.hits + l.hits, 0xffffffff),
      branchesTotal: all ? 0 : Math.max(other.branchesTotal, l.branchesTotal),
      branchesCovered: all ? 0 : Math.max(other.branchesCovered, l.branchesCovered),
    });
  }
  const lines = [...byLine.values()].sort((x, y) => x.line - y.line);
  return {
    path: a.path,
    lines,
    linesTotal: lines.length,
    linesCovered: lines.filter((l) => l.hits > 0).length,
    branchesTotal: lines.reduce((n, l) => n + l.branchesTotal, 0),
    branchesCovered: lines.reduce((n, l) => n + l.branchesCovered, 0),
  };
}

/** Several suites as one, as the reference's `mergeSuites`: a line is covered if any of them executed it. */
export function mergeSuites(suites: readonly SuiteData[]): SuiteData {
  const files = new Map<string, { file: FileCoverage; hasBranches: boolean }>();
  // Suites that count blocks first, among themselves, so the order of the suites doesn't matter.
  const ordered = [...suites].sort((a, b) => Number(a.hasBranches) - Number(b.hasBranches));
  for (const { files: own, hasBranches } of ordered) {
    for (const file of own) {
      const other = files.get(file.path);
      const branches = hasBranches || !!other?.hasBranches;
      files.set(file.path, { file: other ? mergeFile(other.file, file, !branches) : file, hasBranches: branches });
    }
  }
  return {
    runner: [...new Set(suites.map((s) => s.runner))].join(", "),
    hasBranches: suites.some((s) => s.hasBranches),
    files: [...files.values()].map((f) => f.file),
  };
}

/** The strip's items: the merged pseudo-suite first while it is the one shown, then the suites newest first. */
export function suiteTabs(s: { tabs: readonly Suite[]; active: Suite | null }) {
  return (s.active?.id === MERGED_ID ? [s.active, ...s.tabs] : s.tabs).map((suite) => ({
    id: suite.id,
    label: suite.name,
    tooltip:
      suite.id === MERGED_ID
        ? `Merged coverage: ${suite.name}`
        : `${suite.data.runner}, ${new Date(suite.createdAt).toLocaleTimeString()}`,
  }));
}

/**
 * The suite state of one Coverage window: `import` is the reference's
 * `addSuite` (newest first, its suite shown, at most five kept), `show` its
 * `showSuites` (several active merge), `close` its `closeSuite` (the merged
 * tab shows the newest part; a closed suite shows the newest one left).
 */
export function createCoverageSuites() {
  const suites = signal<Suite[]>([]);
  const activeIds = signal<string[]>([]);
  /** The merged pseudo-suite, kept until the selection changes, as the reference caches it. */
  let merged: { parts: readonly Suite[]; suite: Suite } | null = null;
  let seq = 0;

  /** The active suite, or the active suites merged; `null` while none is shown. */
  const active = (): Suite | null => {
    const parts = suites().filter((x) => activeIds().includes(x.id));
    if (parts.length < 2) {
      merged = null;
      return parts[0] ?? null;
    }
    if (merged?.parts.length !== parts.length || merged.parts.some((p, i) => p !== parts[i])) {
      const name = parts.map((p) => p.name).join(" + ");
      merged = {
        parts,
        suite: { id: MERGED_ID, name, createdAt: Date.now(), data: mergeSuites(parts.map((p) => p.data)) },
      };
    }
    return merged.suite;
  };

  const state = () => ({ tabs: suites(), active: active(), activeIds: activeIds() });

  return {
    state,
    /** The suite the panel body shows. */
    active,
    /** Adds an imported report as the newest suite and shows it alone. */
    import: (name: string, data: SuiteData, file?: string) => {
      const suite: Suite = { id: `suite${++seq}`, name, createdAt: Date.now(), data };
      suites.set([suite, ...suites().filter((x) => !file || x.file !== file)].filter((x, i) => i < MAX_SUITES));
      activeIds.set([suite.id]);
      return suite;
    },
    /** Shows the suites `ids`, merged when there are several. */
    show: (ids: readonly string[]) => {
      const next = ids.filter((id) => suites().some((x) => x.id === id));
      if (next.length) activeIds.set(next);
    },
    select: (id: string) => {
      if (id === MERGED_ID) return; // The merged tab is already the shown one.
      activeIds.set([id]);
    },
    /** Closes `id`: the merged tab shows its newest part, a suite the newest one left. */
    close: (id: string) => {
      if (id === MERGED_ID) {
        const parts = suites().filter((x) => activeIds().includes(x.id));
        activeIds.set(parts.slice(0, 1).map((p) => p.id));
        return;
      }
      suites.set(suites().filter((x) => x.id !== id));
      const rest = activeIds().filter((x) => x !== id);
      activeIds.set(
        rest.length
          ? rest
          : suites()
              .slice(0, 1)
              .map((x) => x.id),
      );
    },
  };
}
