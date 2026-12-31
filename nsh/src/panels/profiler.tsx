/**
 * The Profiler tool window: run a configuration under a profiler and read
 * where its time (or its allocations) went.
 *
 * `profiler_prepare` resolves how to launch the configuration under the
 * profiler its language uses, or names the tool that is missing; `run_start`
 * runs the prepared launch, and `profiler_collect` reads the profile the
 * finished run left behind. The profile shows in the three views of the
 * desktop's Profiler: the flame graph (rectangles of a tree layout, `flame.ts`),
 * the call tree nesting the profile's nodes with the hottest path expanded,
 * and the method list of functions ranked by self time, in the units and with
 * the sample or byte count the profile itself carries. The yappi thread
 * selector and the JVM live-objects mode stay out rather than faked.
 *
 * The reference's snapshot tabs are here: every opened `.cpuprofile` /
 * `.pstats` / `.jfr` file (`profiler.openSnapshot`) and every profiled run stay
 * open in the header's strip, one tab each, the newest active.
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { Button, Input, Select, Tree, type TreeEntry } from "nsh/base";
import { call, invoke, invokeStream, onEvent } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import { TabStrip, type HeaderTab } from "./panelTabs";
import { colorSlot, flameLayout, flameStep, frameLocation as flameFrameLocation, matchingFrames } from "./flame";
import { callTreeItems, initiallyExpanded, type Profile as CallTreeProfile, type ProfileFrame } from "./profilerTree";
import {
  activeSnapshot,
  activeSnapshotId,
  addSnapshot,
  closeSnapshot,
  snapshots,
  tabLabel,
  tabTooltip,
  treeNotice,
} from "./profilerSnapshots";
import type { Panel } from "./types";

type RunConfig = {
  id: string;
  name: string;
  kind: string;
  command: string;
  args: string[];
  cwd: string | null;
  env: { [key: string]: string };
  detected: boolean;
  isTest: boolean;
  debugAdapter: string | null;
  allowParallel?: boolean;
} & Record<string, unknown>;

type RunInfo = { id: number; configId: string; name: string; pid: number | null; running: boolean; pty: boolean };

type ProfileMode = "cpu" | "allocations";

/** How a finished run's profile is read again; passed back to the backend as it came. */
type ProfileSpec = Record<string, unknown>;

type ProfilerInstall = { command: string; args: string[]; cwd: string | null };

type ProfilePrepared =
  | { status: "ready"; profiler: string; launch: RunConfig; spec: ProfileSpec }
  | { status: "missingTool"; tool: string; message: string; install: ProfilerInstall | null; homepage: string | null }
  | { status: "unsupported"; reason: string };

type MethodStat = {
  frame: number;
  selfWeight: number | null;
  total: number | null;
  calls: number | null;
  primitiveCalls: number | null;
};

type Profile = CallTreeProfile & { methods: MethodStat[]; calls: unknown[] };

type RunExitedEvent = { type: "runExited"; run: number; code: number | null };

const MODES = [
  { value: "cpu", title: "CPU" },
  { value: "allocations", title: "Allocations" },
];

const configs = signal<readonly RunConfig[]>([]);
const selectedId = signal<string | null>(null);
const mode = signal<ProfileMode>("cpu");
const preparing = signal(false);
const running = signal<RunInfo | null>(null);
const collecting = signal(false);
const failure = signal("");
/** What `profiler_prepare` said besides a launch: a missing tool, or why not. */
const message = signal("");
const statusText = signal("");
const profile = signal<Profile | null>(null);

/**
 * The profile the views show: the active snapshot's while one is open, the
 * run's own while one is being collected, as the reference's active snapshot.
 */
const shownProfile = computed<Profile | null>(() => (activeSnapshot()?.profile as Profile | undefined) ?? profile());

/** The profile as the call tree reads it: frames, nodes and totals. */
const treeProfile = computed<CallTreeProfile | null>(() => shownProfile());

type Prepared = { profiler: string; launch: RunConfig; spec: ProfileSpec };
const prepared = signal<Prepared | null>(null);

/** Guards async work started before an unmount against writing to the signals after it. */
let mounted = false;
/** Counts Profile presses; a newer one makes the older attempt's results count for nothing. */
let runSeq = 0;

const items = computed(() => configs().map((config) => ({ value: config.id, title: config.name })));
const selected = computed(() => configs().find((config) => config.id === selectedId()) ?? null);
const busy = computed(() => preparing() || !!running() || collecting());
/** The launch `profiler_prepare` resolved, shown as the command line that runs. */
const commandLine = computed(() => {
  const p = prepared();
  return p ? `${p.profiler}: ${[p.launch.command, ...p.launch.args].join(" ")}` : "";
});
/** A call-graph profile (cProfile, yappi) counts calls; a sampling one does not. */
const counted = computed(() => !!shownProfile()?.methods.some((m: MethodStat) => m.calls !== null));

const BYTE_UNITS = ["B", "KB", "MB", "GB", "TB"];

function formatBytes(bytes: number): string {
  let value = bytes;
  let unit = 0;
  // Compare the rounded value so 1048575 B becomes "1.0 MB", not "1024.0 KB".
  while (Math.abs(Number(value.toFixed(1))) >= 1024 && unit < BYTE_UNITS.length - 1) {
    value /= 1024;
    unit++;
  }
  return unit === 0 ? `${Math.round(value)} B` : `${value.toFixed(1)} ${BYTE_UNITS[unit]}`;
}

/** `12.3 ms`, `340 samples`, `1.2 GB`: by what the profile counted. */
function formatWeight(value: number, unit: string): string {
  if (unit === "bytes") return formatBytes(value);
  if (unit === "ms") {
    if (value >= 1000) return `${(value / 1000).toFixed(value >= 10_000 ? 1 : 2)} s`;
    return `${value >= 100 ? Math.round(value) : value.toFixed(1)} ms`;
  }
  const n = Math.round(value);
  return `${n} ${n === 1 ? "sample" : "samples"}`;
}

function share(value: number, total: number): string {
  if (total <= 0) return "0%";
  const p = (value / total) * 100;
  return p >= 10 ? `${Math.round(p)}%` : `${p.toFixed(1)}%`;
}

/** `12`, or `12/1` when some calls were recursive, as `pstats` prints it. */
function formatCalls(calls: number, primitive: number | null): string {
  const n = (v: number) => Math.round(v).toLocaleString("en-US");
  return primitive !== null && primitive !== calls ? `${n(calls)}/${n(primitive)}` : n(calls);
}

/** `index.js:12` of a frame; allocated types have no source, so they say what they are. */
function frameLocation(frame: ProfileFrame): string | null {
  if (frame.kind === "allocatedType") return "allocated type";
  if (!frame.file) return null;
  const name = frame.file.split("/").pop() ?? frame.file;
  return frame.line !== null ? `${name}:${frame.line + 1}` : name;
}

async function loadConfigs() {
  failure.set("");
  try {
    const list = await call(invoke<RunConfig[]>("run_configs"));
    configs.set(list);
    if (list.length && !list.some((config) => config.id === selectedId())) selectedId.set(list[0].id);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** The menu's Profile entry point: the panel's selection, as its Profile button. */
export async function startSelected(): Promise<void> {
  await loadConfigs();
  await start();
}

/** Prepares the launch and runs it; the exit event collects the profile. */
async function start() {
  const config = selected();
  if (!config || busy()) return;
  const seq = ++runSeq;
  preparing.set(true);
  failure.set("");
  message.set("");
  statusText.set("");
  profile.set(null);
  prepared.set(null);
  try {
    const plan = await call(invoke<ProfilePrepared>("profiler_prepare", { config, mode: mode() }));
    if (seq !== runSeq) return;
    if (plan.status !== "ready") {
      message.set(plan.status === "missingTool" ? `${plan.tool} is not installed: ${plan.message}` : plan.reason);
      return;
    }
    prepared.set({ profiler: plan.profiler, launch: plan.launch, spec: plan.spec });
    const result = await invokeStream<RunInfo>(
      "run_start",
      { config: plan.launch, request: null },
      "onOutput",
      () => undefined,
    );
    if (seq !== runSeq) return;
    if (result.status === "error") {
      failure.set(result.error.message);
      return;
    }
    running.set(result.data);
    statusText.set(`Profiling ${config.name}…`);
  } catch (e) {
    if (seq === runSeq) failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (seq === runSeq) preparing.set(false);
  }
}

async function stop() {
  const info = running();
  if (!info) return;
  try {
    await call(invoke("run_stop", { id: info.id }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Reads the profile the finished run left behind, unless a newer run or an unmount intervened. */
function collect(seq: number, spec: ProfileSpec, name: string) {
  collecting.set(true);
  statusText.set("Collecting the profile…");
  void (async () => {
    try {
      const p = await call(invoke<Profile>("profiler_collect", { spec }));
      if (!mounted || seq !== runSeq) return;
      profile.set(null);
      addSnapshot(name, p, treeNotice(p));
      statusText.set("");
    } catch (e) {
      if (!mounted || seq !== runSeq) return;
      failure.set(e instanceof Error ? e.message : String(e));
    } finally {
      if (mounted && seq === runSeq) collecting.set(false);
    }
  })();
}

/** The ids the user collapsed; the hottest path starts expanded, as the reference's tree. */
const collapsed = signal<ReadonlySet<string>>(new Set());
const expandedIds = computed(() => {
  const p = treeProfile();
  return p ? initiallyExpanded(p).filter((id) => !collapsed().has(id)) : [];
});

/** The selected row of the call tree, owned here and set as the keyboard moves. */
const selectedRow = signal<string | null>(null);

/** The view the profile shows in, the reference's `ProfilerTab`; it opens on the flame graph. */
const viewTab = signal<"flame" | "tree" | "methods">("flame");
/** The flame graph's search, shared with the method list as the reference's `query`. */
const query = signal("");
/** The flame graph's zoom focus, 0 the whole profile. */
const flameFocus = signal(0);
/** The flame graph's current frame, the keyboard moves' anchor. */
const flameCurrent = signal(0);

/** The reference's view tabs: Flame Graph, Call Tree, Method List. */
const VIEW_TABS: HeaderTab[] = [
  { id: "flame", label: "Flame Graph" },
  { id: "tree", label: "Call Tree" },
  { id: "methods", label: "Method List" },
];

/** The node index a tree row's id carries. */
function nodeIndex(id: string): number | null {
  const n = Number(id.slice(2));
  return id.startsWith("n:") && Number.isInteger(n) ? n : null;
}

/** One row of the call tree: share, name, location, weights, as the reference renders it. */
function CallRow(props: { row: TreeEntry }) {
  const p = treeProfile();
  const index = nodeIndex(props.row.id);
  const n = index !== null ? p?.nodes[index] : undefined;
  const frame = n ? p?.frames[n.frame] : undefined;
  if (!p || !n || !frame) return null;
  const total = p.total ?? 0;
  const pad = { paddingLeft: 4 + 12 * props.row.depth };
  return (
    <View class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover" style={{ height: metrics.row, ...pad }}>
      <Text class="text-[11px] text-accent" style={{ width: 40 }}>
        {share(n.total, total)}
      </Text>
      <Text class="flex-1 text-[12px] text-fg truncate">{frame.name}</Text>
      <If when={frame.kind === "allocatedType"}>
        <Text class="text-[11px] text-fg-secondary">allocated</Text>
      </If>
      <Text class="text-[11px] text-fg-secondary truncate" style={{ width: 120 }}>
        {frameLocation(frame) ?? ""}
      </Text>
      <Text class="text-[11px] text-fg-secondary" style={{ width: 130 }}>
        {formatWeight(n.total, p.unit)}
        {n.selfWeight > 0 ? ` · self ${formatWeight(n.selfWeight, p.unit)}` : ""}
      </Text>
    </View>
  );
}

function Toolbar() {
  return (
    <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
      <Select
        items={items()}
        value={selectedId()}
        placeholder="Run configuration"
        disabled={busy()}
        onChange={(e) => selectedId.set(e.value)}
        class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1"
      />
      <Select
        items={MODES}
        value={mode()}
        disabled={busy()}
        onChange={(e) => mode.set(e.value as ProfileMode)}
        class="bg-bg-field border border-border rounded-md px-2"
        accessibilityLabel="Profile mode"
      />
      <If
        when={!running()}
        else={
          <Button accessibilityLabel="Stop" onPress={() => void stop()} class="px-2 py-1 rounded-md bg-bg-control">
            <Text class="text-[11px] text-danger">Stop</Text>
          </Button>
        }
      >
        <Button
          accessibilityLabel="Profile"
          disabled={!selected() || preparing()}
          onPress={() => void start()}
          class="px-2 py-1 rounded-md bg-accent"
        >
          <Text class="text-[11px] text-fg-on-accent">{preparing() ? "Preparing…" : "Profile"}</Text>
        </Button>
      </If>
    </View>
  );
}

/** The profile's own totals line, with what its numbers mean. */
function Summary() {
  const text = () => {
    const p = shownProfile();
    if (!p) return "";
    const total = formatWeight(p.total ?? 0, p.unit);
    const sampling = counted() ? "" : " · sampling profile, no call counts";
    return `${p.profiler} · ${total}${sampling}`;
  };
  return <Text class="text-[11px] text-fg-secondary truncate">{text()}</Text>;
}

function MethodRow(props: { method: MethodStat }) {
  const m = props.method;
  const p = shownProfile();
  const frame = p?.frames[m.frame];
  const total = p?.total ?? 0;
  const self = m.selfWeight ?? 0;
  const selfPct = total > 0 ? Math.max(0, Math.min(100, (self / total) * 100)) : 0;
  return (
    <View class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover" style={{ height: metrics.row }}>
      <Text class="flex-1 text-[12px] text-fg truncate">{frame?.name ?? "?"}</Text>
      <Text class="text-[11px] text-fg-secondary truncate" style={{ width: 130 }}>
        {(frame && frameLocation(frame)) ?? ""}
      </Text>
      <View class="rounded-sm bg-bg-hover" style={{ width: 60, height: 6 }}>
        <View class="rounded-sm bg-accent" style={{ width: selfPct * 0.6, height: 6 }} />
      </View>
      <Text class="text-[11px] text-fg-secondary" style={{ width: 104 }}>
        {`${formatWeight(self, p?.unit ?? "samples")} (${share(self, total)})`}
      </Text>
      <Text class="text-[11px] text-fg-secondary" style={{ width: 104 }}>
        {`${formatWeight(m.total ?? 0, p?.unit ?? "samples")} (${share(m.total ?? 0, total)})`}
      </Text>
      <If when={!!counted()}>
        <Text class="text-[11px] text-fg-secondary" style={{ width: 56 }}>
          {m.calls !== null ? formatCalls(m.calls, m.primitiveCalls) : ""}
        </Text>
      </If>
    </View>
  );
}

function EmptyProfile() {
  const text = () => {
    if (collecting()) return "Collecting the profile…";
    if (preparing()) return "Preparing…";
    if (running()) return "The profiled run is going; it is collected when it exits";
    return "Profile a run configuration or open a snapshot file to see where it spends its time";
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

function ProfilerPanel() {
  effect(() => {
    mounted = true;
    void loadConfigs();
    const off = onEvent("runExited", (raw) => {
      const e = raw as RunExitedEvent;
      const info = running();
      if (!info || info.id !== e.run) return;
      running.set(null);
      const spec = prepared()?.spec;
      if (!spec) return;
      collect(runSeq, spec, info.name);
    });
    return () => {
      mounted = false;
      off();
    };
  });
  return (
    <View class="flex-1">
      <Toolbar />
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <If when={!!message()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary">{message()}</Text>
        </View>
      </If>
      <If when={!!statusText()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">{statusText()}</Text>
        </View>
      </If>
      <If when={!!commandLine()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-fg truncate" style={{ fontFamily: "var(--font-mono)" }}>
            {commandLine()}
          </Text>
        </View>
      </If>
      <If when={!!shownProfile()}>
        <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
          <Summary />
        </View>
      </If>
      <If when={!!shownProfile()}>
        <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
          <TabStrip
            items={VIEW_TABS}
            activeId={viewTab()}
            onSelect={(id) => viewTab.set(id as "flame" | "tree" | "methods")}
            accessibilityLabel="Profiler views"
          />
          <View class="flex-1" />
          <If when={viewTab() !== "tree"}>
            <Input
              value={query()}
              placeholder="Search frames"
              accessibilityLabel="Search frames"
              onChange={(e) => query.set(e.value)}
              class="bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
              style={{ width: 160 }}
            />
          </If>
        </View>
      </If>
      <If when={viewTab() === "flame" && !!shownProfile()}>
        <FlameGraph profile={shownProfile()!} />
      </If>
      <If when={viewTab() === "tree" && !!treeProfile()}>
        <Tree
          class="flex-1"
          items={callTreeItems(treeProfile()!)}
          expanded={expandedIds()}
          selected={selectedRow()}
          onSelectedChange={(e) => selectedRow.set(e.selected)}
          onExpandedChange={(e) =>
            collapsed.set(new Set(initiallyExpanded(treeProfile()!).filter((id) => !e.expanded.includes(id))))
          }
          accessibilityLabel="Call tree"
          itemClass="rounded-md hover:bg-bg-hover selected:bg-bg-selected"
          renderItem={(row) => <CallRow row={row} />}
          empty={<EmptyProfile />}
        />
      </If>
      <If when={viewTab() === "methods"}>
        <List
          class="flex-1"
          each={shownProfile()?.methods ?? []}
          keyExtractor={(m) => String(m.frame)}
          estimatedItemSize={metrics.row}
          accessibilityLabel="Functions by self time"
          empty={<EmptyProfile />}
        >
          {(m) => <MethodRow method={m()} />}
        </List>
      </If>
      <If when={!shownProfile()}>
        <EmptyProfile />
      </If>
    </View>
  );
}

/** Height of one flame graph row, as the reference's `ROW`. */
const FLAME_ROW = 18;

/**
 * The flame graph: absolutely-positioned rectangles of the tree layout, no
 * canvas, one per node with the search dimming the frames that do not match.
 * A press zooms to a frame, a second press on the root zooms back out, the
 * keyboard walks the tree as the reference's `flameStep` moves do.
 */
function FlameGraph(props: { profile: Profile }) {
  const width = signal(0);
  const layout = () => flameLayout(props.profile, flameFocus(), width() > 0 ? 1 / width() : 0.002);
  const matches = () => matchingFrames(props.profile, query());
  const current = () => {
    const rects = layout().rects;
    return rects.some((r) => r.node === flameCurrent()) ? flameCurrent() : (rects[0]?.node ?? 0);
  };
  const pick = (node: number) => {
    if (node === flameFocus()) {
      // Pressing the focused frame again zooms back out, as IDEA's does.
      if (node !== 0) {
        flameFocus.set(0);
        flameCurrent.set(0);
      }
      return;
    }
    flameFocus.set(node);
    flameCurrent.set(node);
  };
  const onKey = (e: { key: string }) => {
    const moves: Record<string, "deeper" | "shallower" | "previous" | "next"> = {
      ArrowUp: "shallower",
      ArrowDown: "deeper",
      ArrowLeft: "previous",
      ArrowRight: "next",
    };
    const move = moves[e.key];
    if (!move) return;
    const next = flameStep(layout().rects, current(), move);
    if (next !== current()) flameCurrent.set(next);
  };
  const rects = () => layout().rects;
  return (
    <View
      class="flex-1 overflow-hidden"
      onLayout={(e) => width.set(e.bounds.size.width)}
      accessibilityLabel="Flame graph"
      role="tree"
      onKeyDown={(e) => onKey(e)}
      focusable
    >
      {rects().map((r) => (
        <FlameRectView
          profile={props.profile}
          rect={r}
          width={width()}
          current={r.node === current()}
          match={(() => {
            const set = matches();
            return set === null ? undefined : set.has(props.profile.nodes[r.node]!.frame);
          })()}
          onPick={() => pick(r.node)}
        />
      ))}
    </View>
  );
}

/** One rectangle of the flame graph: its slot's ink, the frame's name when it fits. */
function FlameRectView(props: {
  profile: Profile;
  rect: { node: number; depth: number; x: number; width: number };
  width: number;
  current: boolean;
  match: boolean | undefined;
  onPick: () => void;
}) {
  const node = props.profile.nodes[props.rect.node]!;
  const frame = props.profile.frames[node.frame]!;
  const total = props.profile.total ?? 0;
  const w = props.rect.width * props.width;
  const location = flameFrameLocation(props.profile, node.frame);
  const label = props.rect.node === 0 ? `all (${formatWeight(total, props.profile.unit)})` : frame.name;
  const klass = [
    `bg-flame-${colorSlot(frame.name)}`,
    props.current ? "ring-1 ring-accent" : "",
    frame.kind === "allocatedType" ? "bg-flame-type" : "",
    props.match === undefined ? "" : props.match ? "" : "opacity-30",
  ]
    .filter(Boolean)
    .join(" ");
  return (
    <View
      class={`absolute rounded-sm ${klass}`}
      style={{
        left: props.rect.x * props.width,
        width: Math.max(w - 1, 1),
        bottom: props.rect.depth * FLAME_ROW,
        height: FLAME_ROW - 1,
      }}
      accessibilityLabel={label}
      tooltip={
        <View class="gap-0.5">
          <Text class="text-[11px] text-fg-tooltip">{`${frame.name}${location ? ` (${location})` : ""}`}</Text>
          <Text class="text-[11px] text-fg-tooltip">{`Total: ${formatWeight(node.total ?? 0, props.profile.unit)} (${share(node.total ?? 0, total)})`}</Text>
          <Text class="text-[11px] text-fg-tooltip">{`Self: ${formatWeight(node.selfWeight ?? 0, props.profile.unit)}`}</Text>
        </View>
      }
      onPress={props.onPick}
    >
      {w > 28 ? <Text class="text-[10px] text-flame-fg truncate px-0.5">{label}</Text> : null}
    </View>
  );
}

export const panel: Panel = {
  id: "profiler",
  render: () => <ProfilerPanel />,
  header: () => <SnapshotTabs />,
};

/**
 * The header's snapshot tabs, as the reference's `ProfilerTabs`: one per open
 * snapshot, the name with its mode when it is not CPU samples, a press
 * activating it and the close button closing it.
 */
function SnapshotTabs() {
  const list = snapshots();
  if (!list.length) return null;
  const items: HeaderTab[] = list.map((s) => ({
    id: s.id,
    label: tabLabel(s),
    tooltip: tabTooltip(s),
  }));
  return (
    <TabStrip
      items={items}
      activeId={activeSnapshotId()}
      onSelect={(id) => activeSnapshotId.set(id)}
      onClose={(id) => closeSnapshot(id)}
      testID="profiler-snapshot-tabs"
      accessibilityLabel="Profiler snapshots"
    />
  );
}
