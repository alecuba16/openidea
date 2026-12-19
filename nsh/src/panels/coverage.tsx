/**
 * The Coverage tool window: what a coverage report says about the project.
 *
 * `coverage_import(path)` reads an existing report (lcov, JaCoCo, Go profiles)
 * and returns the suite the backend parsed: per file, how many lines and
 * branches were covered, plus every executed line. This port is the report
 * viewer: pick a report file, see the files sorted worst-first with their
 * percentages.
 *
 * Not ported yet, and not faked: running a configuration under coverage
 * (`coverage_prepare` + `coverage_collect`, which need the run pipeline this
 * port has partly built) and the per-line gutter decoration in the editor.
 */
import { computed, signal, List, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { openFile } from "../editor/EditorArea";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type LineCoverage = { line: number; hits: number; branchesTotal: number; branchesCovered: number };

type FileCoverage = {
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

const suite = signal<CoverageSuite | null>(null);
const reportPath = signal("");
const loading = signal(false);
const failure = signal("");

const percent = (covered: number, total: number) => (total === 0 ? 0 : Math.round((covered / total) * 100));

/** Worst-covered first, which is what a coverage window is for. */
const rows = computed((): readonly FileCoverage[] => {
  const files = suite()?.files ?? [];
  return [...files].sort((a, b) => {
    const pa = percent(a.linesCovered, a.linesTotal);
    const pb = percent(b.linesCovered, b.linesTotal);
    return pa - pb || a.path.localeCompare(b.path);
  });
});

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
    suite.set(await call(invoke<CoverageSuite>("coverage_import", { path })));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    suite.set(null);
  } finally {
    loading.set(false);
  }
}

/** A bar as wide as the covered share, in the accent ink; empty when none. */
function CoverageBar(props: { value: number }) {
  return (
    <View class="rounded-sm bg-bg-hover" style={{ width: 80, height: 6 }}>
      <View class="rounded-sm bg-accent" style={{ width: Math.max(0, Math.min(100, props.value)) * 0.8, height: 6 }} />
    </View>
  );
}

function RowView(props: { file: FileCoverage }) {
  const name = () => props.file.path.split("/").pop() ?? props.file.path;
  const dir = () => props.file.path.slice(0, Math.max(0, props.file.path.length - name().length - 1));
  const value = () => percent(props.file.linesCovered, props.file.linesTotal);
  return (
    <View
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row }}
      onPress={() => void openFile(props.file.path)}
    >
      <Text class="text-[12px] text-fg" style={{ width: 160 }}>
        {name()}
      </Text>
      <Text class="flex-1 text-[11px] text-fg-secondary truncate">{dir()}</Text>
      <CoverageBar value={value()} />
      <Text class="text-[11px] text-fg-secondary" style={{ width: 92 }}>
        {`${value()}% (${props.file.linesCovered}/${props.file.linesTotal})`}
      </Text>
      <If when={props.file.branchesTotal > 0}>
        <Text class="text-[10px] text-fg-secondary" style={{ width: 70 }}>
          {`br ${percent(props.file.branchesCovered, props.file.branchesTotal)}%`}
        </Text>
      </If>
    </View>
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

function CoveragePanel() {
  return (
    <View class="flex-1">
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
      </View>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Summary />
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <List
        class="flex-1"
        each={rows()}
        keyExtractor={(file) => file.path}
        empty={<EmptyCoverage />}
        accessibilityLabel="Coverage by file"
      >
        {(file) => <RowView file={file()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "coverage",
  render: () => <CoveragePanel />,
};
