/**
 * The Inspect Code tool window: run the language servers over the project and
 * collect what they report, file by file.
 *
 * `inspect_code(request, scope, onEvent)` streams `started` (how many files),
 * one `file` per file it finished (with or without problems) and a final `done`
 * summary. It is a `Channel<InspectEvent>`, so it runs over the shell's shared
 * socket and its `RequestId` lets the panel cancel it.
 *
 * Distinct from the Problems window on purpose: Problems mirrors the live
 * diagnostics the servers push while you work, this one is a deliberate pass over
 * the whole project that reports its own progress.
 */
import { cleanup, computed, effect, signal, Text, View } from "nsh";
import { Button, Select, Tree, type TreeEntry } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent, status } from "../platform/ipc";
import { openFile } from "../editor/EditorArea";
import { metrics } from "../ui/metrics";
import {
  SEVERITY_DOT,
  inspectionItems,
  inspectionNodes,
  initiallyExpanded,
  type InspectionNode,
  type InspectedFile,
} from "./inspectionTree";
import {
  activeProfile,
  applyProfileMixed,
  profileChoices,
  refreshInspectionSettings,
  setActiveProfile,
} from "./inspectionProfiles";
import type { Panel } from "./types";

type InspectEvent =
  | { type: "started"; total: number }
  | { type: "file"; file: InspectedFile; done: number }
  | { type: "done"; summary: { files: number } };

const total = signal(0);
const done = signal(0);
const found = signal<readonly InspectedFile[]>([]);
const running = signal(false);
const finished = signal(false);
const failure = signal("");
let request: number | null = null;

/** The tree: severity > inspection > file > problem, the reference's default grouping. */
const nodes = computed(() => inspectionNodes(found()));
const items = computed(() => inspectionItems(nodes()));

/** Every node by id, for the row renderer's own lookups. */
const byId = computed(() => {
  const rows = new Map<string, InspectionNode>();
  const visit = (list: readonly InspectionNode[]) => {
    for (const n of list) {
      rows.set(n.id, n);
      visit(n.children);
    }
  };
  visit(nodes());
  return rows;
});

/** The ids the user collapsed; the tree starts with severity and inspection open. */
const collapsed = signal<ReadonlySet<string>>(new Set());
const expandedIds = computed(() => initiallyExpanded(nodes()).filter((id) => !collapsed().has(id)));

/** The selected row of the tree, owned here and set as the keyboard moves. */
const selected = signal<string | null>(null);

function stop() {
  if (request === null) return;
  const id = request;
  request = null;
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
  running.set(false);
}

/** The menu's Inspect entry point, on the whole project or one file. */
export function inspectScope(scope: { kind: "project" } | { kind: "files"; paths: string[] }): void {
  void inspect(scope);
}

async function inspect(scope: { kind: "project" } | { kind: "files"; paths: string[] } = { kind: "project" }) {
  stop();
  total.set(0);
  done.set(0);
  found.set([]);
  failure.set("");
  finished.set(false);
  running.set(true);
  const id = nextRequestId();
  request = id;
  try {
    const result = await invokeStream<null>("inspect_code", { request: id, scope }, "onEvent", (event) => {
      if (request !== id) return;
      const e = event as InspectEvent;
      if (e.type === "started") total.set(e.total);
      else if (e.type === "file") {
        done.set(e.done);
        // The profile in effect filters what the pass reports, the reference's `applyProfileMixed`.
        const kept = applyProfileMixed(activeProfile().overrides, e.file.diagnostics);
        if (kept.length > 0) found.update((list) => [...list, { ...e.file, diagnostics: kept }]);
      } else if (e.type === "done") {
        running.set(false);
        finished.set(true);
        request = null;
      }
    });
    if (result.status === "error") {
      // A superseded run's failure must not land on the live one.
      if (request !== id) return;
      failure.set(result.error.message);
      running.set(false);
    }
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    running.set(false);
  } finally {
    if (request === id) request = null;
  }
}

function Progress() {
  const text = () => {
    if (running()) return `${done()} of ${total() || "?"} files`;
    if (finished()) return `${found().length} files with problems`;
    return "Not inspected yet";
  };
  return <Text class="text-[11px] text-fg-secondary">{text()}</Text>;
}

/** One row of the tree, as the reference's `renderNode` reads each kind. */
function RowView(props: { row: TreeEntry }) {
  const n = () => byId().get(props.row.id);
  const node = n();
  if (!node) return null;
  const pad = { paddingLeft: 4 + 12 * props.row.depth };
  if (node.kind === "severity") {
    return (
      <View
        class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
        style={{ height: metrics.row, ...pad }}
      >
        <View class={`w-2 h-2 rounded-full ${SEVERITY_DOT[node.severity]}`} />
        <Text class="text-[12px] font-medium text-fg">{node.label}</Text>
        <Text class="text-[11px] text-fg-secondary">{String(node.count)}</Text>
      </View>
    );
  }
  if (node.kind === "inspection") {
    return (
      <View
        class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
        style={{ height: metrics.row, ...pad }}
      >
        <Text class="text-[12px] text-fg truncate">{node.label}</Text>
        <Text class="text-[11px] text-fg-secondary">{String(node.count)}</Text>
      </View>
    );
  }
  if (node.kind === "file") {
    return (
      <View
        class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
        style={{ height: metrics.row, ...pad }}
        onPress={() => void openFile(node.path!)}
      >
        <Text class="text-[12px] text-fg truncate">{node.label}</Text>
        <Text class="text-[11px] text-fg-secondary">{String(node.count)}</Text>
      </View>
    );
  }
  const d = node.d!;
  return (
    <View
      class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row, ...pad }}
      onPress={() => void openFile(node.path!)}
    >
      <View class={`w-2 h-2 rounded-full ${SEVERITY_DOT[d.severity]}`} />
      <Text class="flex-1 text-[11px] text-fg truncate">{d.message.split("\n")[0]}</Text>
      <Text class="text-[10px] text-fg-secondary" style={{ width: 50 }}>
        {`${d.range.start.line + 1}:${d.range.start.col + 1}`}
      </Text>
    </View>
  );
}

function EmptyInspect() {
  const text = () => {
    if (running()) return "Inspecting the project…";
    if (finished()) return "No problems found";
    return "Run Inspect Code to look for problems in the project";
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

function InspectPanel() {
  // A pass over the project must not outlive the panel: the backend keeps
  // walking until it is told otherwise.
  effect(() => {
    cleanup(stop);
    // The profile filters the results; re-read it whenever the settings change.
    cleanup(onEvent("settingsChanged", () => void refreshInspectionSettings()));
  });
  effect(() => {
    if (status() !== "connected") return;
    void refreshInspectionSettings();
  });
  const profileItems = () => profileChoices().map((p) => ({ value: p.id, title: p.label }));
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button
          accessibilityLabel="Inspect Code"
          disabled={running()}
          onPress={() => void inspect()}
          class="px-2 rounded-md bg-bg-field"
        >
          <Text class="text-[11px] text-fg">Inspect Code</Text>
        </Button>
        <If when={running()}>
          <Button accessibilityLabel="Stop inspection" onPress={() => stop()} class="px-2 rounded-md bg-bg-field">
            <Text class="text-[11px] text-danger">Stop</Text>
          </Button>
        </If>
        <Select
          items={profileItems()}
          value={activeProfile().id}
          placeholder="Default"
          accessibilityLabel="Inspection profile"
          onChange={(e) => {
            if (e.value) void setActiveProfile(e.value);
          }}
          class="h-6 rounded-md bg-bg-field border border-border px-2"
        />
        <View class="flex-1" />
        <Progress />
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <Tree
        class="flex-1"
        items={items()}
        expanded={expandedIds()}
        selected={selected()}
        onSelectedChange={(e) => selected.set(e.selected)}
        onExpandedChange={(e) =>
          collapsed.set(new Set(initiallyExpanded(nodes()).filter((id) => !e.expanded.includes(id))))
        }
        // A problem's row opens its file; groups have no source of their own.
        onAction={(e) => {
          const node = byId().get(e.id);
          if (node?.path) void openFile(node.path);
        }}
        accessibilityLabel="Inspection results"
        itemClass="rounded-md hover:bg-bg-hover selected:bg-bg-selected"
        renderItem={(row) => <RowView row={row} />}
        empty={<EmptyInspect />}
      />
    </View>
  );
}

export const panel: Panel = {
  id: "inspection",
  render: () => <InspectPanel />,
};
