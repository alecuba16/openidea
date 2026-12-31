/**
 * The Coverage tool window: what a coverage report says about the project.
 *
 * `coverage_import(path)` reads an existing report (lcov, JaCoCo, Go profiles)
 * and returns the suite the backend parsed: per file, how many lines and
 * branches were covered, plus every executed line. This port is the report
 * viewer: pick a report file, see its files as the reference's directory
 * tree (`coverageTree.ts`), every directory summing its files, sorted by
 * name or a percentage, and the active suite's per-line stripes in the
 * editor gutter (`gutterMarks.ts`), hidden by the Hide Coverage toggle as
 * the reference's `coverage.hide` action does.
 */
import { computed, signal, Text, View } from "nsh";
import { Button, Input, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, onEvent } from "../platform/ipc";
import { openFile } from "../editor/EditorArea";
import { metrics } from "../ui/metrics";
import { coverageTreeItems, coverageTree as buildCoverageTree, sortTree, type CoverageNode } from "./coverageTree";
import { createCoverageSuites, suiteTabs } from "./coverageSuites";
import { TabStrip } from "./panelTabs";
import { projectRoot } from "./project";
import type { Panel } from "./types";

export type LineCoverage = { line: number; hits: number; branchesTotal: number; branchesCovered: number };

/** The reference's `LineState`: a line's stripe colour class drives on hit count and branch coverage. */
export function lineState(l: LineCoverage): "covered" | "partial" | "uncovered" {
  if (l.hits === 0) return "uncovered";
  return l.branchesCovered < l.branchesTotal ? "partial" : "covered";
}

export type FileCoverage = {
  path: string;
  lines: LineCoverage[];
  linesTotal: number;
  linesCovered: number;
  branchesTotal: number;
  branchesCovered: number;
};

type CoverageSuite = {
  /** The tool that produced it, e.g. `cargo-llvm-cov`, `JaCoCo`. */
  runner: string;
  /** Whether branch counts are meaningful (Go profiles only have blocks). */
  hasBranches: boolean;
  files: FileCoverage[];
};
type RunConfig = { id: string; name: string } & Record<string, unknown>;

type RunInfo = { id: number; running: boolean } & Record<string, unknown>;

type RunExitedEvent = { type: "runExited"; run: number; code: number | null };

type CoveragePrepared =
  | { status: "ready"; launch: RunConfig; report: Record<string, unknown> }
  | { status: "missingTool"; tool: string; message: string }
  | { status: "unsupported"; reason: string };

/*
 * The window's per-suite tabs, as the reference's coverage store owns them:
 * one tab per imported report, the active suites merged into one pseudo-suite
 * drawn first while it is the one shown, at most five recent kept.
 */
const suites = createCoverageSuites();
const suite = computed(() => suites.active()?.data ?? null);
const reportPath = signal("");
const loading = signal(false);
const failure = signal("");

/** Whether the active suite's stripes draw in the editors, the reference's `coverageVisible`. */
const coverageVisible = signal(true);

/** The sort the reference's view starts with: by name, directories first, ascending. */
const sortKey = signal<"name" | "lines" | "branches">("name");
const sortAscending = signal(true);

/**
 * The suite's files as the reference's tree: directories summing their files,
 * single-child chains compacted, sorted as the view asks. With no project root
 * known the files hang under the report's own paths, as the reference's
 * fallback does with an empty root.
 */
const nodes = computed((): CoverageNode[] => {
  const s = suite();
  if (!s) return [];
  const root = projectRoot() ?? "";
  return sortTree(buildCoverageTree(s, root), sortKey(), sortAscending());
});

/** The collapsed directories; the reference's `expanded === null` default opens every folder. */
const collapsedIds = signal<ReadonlySet<string>>(new Set());
const treeItems = computed(() => coverageTreeItems(nodes()));
const expandedIds = computed(() => {
  const out: string[] = [];
  const walk = (items: TreeItem[]) => {
    for (const item of items) {
      if ((item.children ?? []).length === 0) continue;
      if (!collapsedIds().has(item.id)) {
        out.push(item.id);
        walk(item.children ?? []);
      }
    }
  };
  walk(treeItems());
  return out;
});

function collectIds(items: TreeItem[], out: Set<string> = new Set()): Set<string> {
  for (const item of items) {
    if ((item.children ?? []).length > 0) {
      out.add(item.id);
      collectIds(item.children ?? [], out);
    }
  }
  return out;
}

const percent = (covered: number, total: number) => (total === 0 ? 0 : Math.round((covered / total) * 100));

const totals = computed(() => {
  const files = suite()?.files ?? [];
  let covered = 0;
  let total = 0;
  let branchCovered = 0;
  let branchTotal = 0;
  for (const file of files) {
    covered += file.linesCovered;
    total += file.linesTotal;
    branchCovered += file.branchesCovered;
    branchTotal += file.branchesTotal;
  }
  return { covered, total, branchCovered, branchTotal };
});

async function load() {
  const path = reportPath().trim();
  if (!path) return;
  loading.set(true);
  failure.set("");
  try {
    const data = await call(invoke<CoverageSuite>("coverage_import", { path }));
    suites.import(path.split("/").pop() ?? path, data, path);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    loading.set(false);
  }
}

/** The run the Coverage menu entry started, so its exit collects the report. */
let pendingReport: { run: number; report: Record<string, unknown> } | null = null;

// Subscribed for the module's lifetime: the run can outlive the panel view.
onEvent("runExited", (raw) => {
  const e = raw as RunExitedEvent;
  if (!pendingReport || e.run !== pendingReport.run) return;
  const { report } = pendingReport;
  pendingReport = null;
  void (async () => {
    try {
      const data = await call(invoke<CoverageSuite>("coverage_collect", { report }));
      suites.import("Run result", data);
      loading.set(false);
    } catch (err) {
      loading.set(false);
      failure.set(err instanceof Error ? err.message : String(err));
    }
  })();
});

/**
 * The Coverage menu entry: prepare the configuration, run the launch the backend
 * built, and collect the report it named when the run exits.
 */
export async function runWithCoverage(): Promise<void> {
  const configs = await call(invoke<RunConfig[]>("run_configs"));
  const config = configs[0];
  if (!config) {
    failure.set("No run configurations found");
    return;
  }
  await runConfigWithCoverage(config);
}

/**
 * Runs one configuration with coverage, as the Coverage menu entry runs the
 * first configuration: prepare it, run the launch the backend built, and
 * collect the report it named when the run exits.
 */
export async function runConfigWithCoverage(config: RunConfig): Promise<void> {
  loading.set(true);
  failure.set("");
  try {
    const plan = await call(invoke<CoveragePrepared>("coverage_prepare", { config }));
    if (plan.status === "unsupported") {
      loading.set(false);
      failure.set(plan.reason);
      return;
    }
    if (plan.status === "missingTool") {
      loading.set(false);
      failure.set(`${plan.tool} is not installed: ${plan.message}`);
      return;
    }
    const result = await invokeStream<RunInfo>(
      "run_start",
      { config: plan.launch, request: null },
      "onOutput",
      () => undefined,
    );
    loading.set(false);
    if (result.status === "error") {
      failure.set(result.error.message);
      return;
    }
    pendingReport = { run: result.data.id, report: plan.report };
    loading.set(true);
  } catch (e) {
    loading.set(false);
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/**
 * The file's coverage of `path` in the suite shown, or null: what the editor's
 * gutter stripes read, as the reference's `shownFileCoverage` does for its view.
 */
export function fileCoverageOf(path: string): FileCoverage | null {
  const files = suite()?.files ?? [];
  return files.find((f) => f.path === path) ?? null;
}

/** Whether the gutter stripes draw, the reference's `setCoverageVisible` action flag. */
export function isCoverageVisible(): boolean {
  return coverageVisible();
}

/** Turns the gutter stripes on, the reference's `coverage.show` action. */
export function showCoverage(): void {
  coverageVisible.set(true);
}

/** Turns the gutter stripes off, the reference's `coverage.hide` action. */
export function hideCoverage(): void {
  coverageVisible.set(false);
}

/** A bar as wide as the covered share, in the accent ink; empty when none. */
function CoverageBar(props: { value: number }) {
  return (
    <View class="rounded-sm bg-bg-hover" style={{ width: 80, height: 6 }}>
      <View class="rounded-sm bg-accent" style={{ width: Math.max(0, Math.min(100, props.value)) * 0.8, height: 6 }} />
    </View>
  );
}

/** Every tree node by path, so a row reads its counts without walking. */
const nodesByPath = computed(() => {
  const out = new Map<string, CoverageNode>();
  const walk = (list: readonly CoverageNode[]) => {
    for (const n of list) {
      out.set(n.path, n);
      walk(n.children);
    }
  };
  walk(nodes());
  return out;
});

/** The row of the coverage tree: a directory with its summed percentage, or a file. */
function RowView(props: { row: TreeEntry }) {
  const n = () => nodesByPath().get(props.row.id);
  return (
    <If when={n()}>
      {(node) => (
        <View
          class="flex-row items-center gap-2 rounded-sm px-2 hover:bg-bg-tree-hover"
          style={{ height: metrics.row, paddingLeft: 4 + 12 * props.row.depth }}
          onPress={() => {
            if (!node().dir) void openFile(node().path);
          }}
        >
          <If when={node().dir}>
            <Text class={"text-[10px] text-fg-icon" + (expandedIds().includes(props.row.id) ? " rotate-90" : "")}>
              ›
            </Text>
          </If>
          <Text class="text-[12px] text-fg truncate" style={{ maxWidth: 200 }}>
            {node().name}
          </Text>
          <CoverageBar value={percent(node().linesCovered, node().linesTotal)} />
          <Text class="text-[11px] text-fg-secondary" style={{ width: 92 }}>
            {`${percent(node().linesCovered, node().linesTotal)}% (${node().linesCovered}/${node().linesTotal})`}
          </Text>
          <If when={node().branchesTotal > 0}>
            <Text class="text-[10px] text-fg-secondary" style={{ width: 70 }}>
              {`br ${percent(node().branchesCovered, node().branchesTotal)}%`}
            </Text>
          </If>
        </View>
      )}
    </If>
  );
}

function Summary() {
  const text = () => {
    const s = suite();
    if (!s) return "";
    const t = totals();
    const branches = s.hasBranches && t.branchTotal > 0 ? `, branches ${percent(t.branchCovered, t.branchTotal)}%` : "";
    return `${s.runner}: ${percent(t.covered, t.total)}% of ${t.total} lines${branches}`;
  };
  return <Text class="text-[11px] text-fg-secondary truncate">{text()}</Text>;
}

function EmptyCoverage() {
  const text = () => {
    if (loading()) return "Reading the report…";
    return "Import a coverage report to see it here";
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

/** The reference's `CoverageTabs`: one closable tab per suite, the merged results first while shown. */
function CoverageTabs() {
  // The gate and the items are read inside JSX: a component body runs once, so
  // an early return while no suite exists would keep the strip out for good.
  return (
    <If when={suites.state().tabs.length > 0} else={null}>
      <TabStrip
        accessibilityLabel="Coverage suites"
        items={suiteTabs(suites.state())}
        activeId={suites.state().active?.id ?? null}
        onSelect={(id) => suites.select(id)}
        onClose={(id) => suites.close(id)}
      />
    </If>
  );
}

function CoveragePanel() {
  return (
    <View class="flex-1">
      <CoverageTabs />
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Input
          value={reportPath()}
          placeholder="Report path (lcov.info, jacoco.xml, coverage.out)"
          onChange={(e) => reportPath.set(e.value)}
          onSubmit={() => void load()}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
        />
        <Button accessibilityLabel="Import this report" onPress={() => void load()} class="px-2 rounded-md bg-bg-field">
          <Text class="text-[11px] text-fg">Import</Text>
        </Button>
        <Button
          accessibilityLabel={coverageVisible() ? "Hide coverage data" : "Show coverage data"}
          onPress={() => (coverageVisible() ? hideCoverage() : showCoverage())}
          class="px-2 rounded-md bg-bg-field"
        >
          <Text class="text-[11px] text-fg">{coverageVisible() ? "Hide Coverage" : "Show Coverage"}</Text>
        </Button>
      </View>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Summary />
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <Tree
        class="flex-1"
        items={treeItems()}
        expanded={expandedIds()}
        onExpandedChange={(e) =>
          collapsedIds.set(new Set([...collectIds(treeItems())].filter((id) => !e.expanded.includes(id))))
        }
        renderItem={(row) => <RowView row={row} />}
        empty={<EmptyCoverage />}
        accessibilityLabel="Coverage by file"
      />
    </View>
  );
}

export const panel: Panel = {
  id: "coverage",
  render: () => <CoveragePanel />,
};
