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
import { cleanup, computed, effect, signal, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { openFile } from "../editor/EditorArea";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type Pos = { line: number; col: number };
type Range = { start: Pos; end: Pos };
type Severity = "error" | "warning" | "info" | "hint";

type Diagnostic = {
  range: Range;
  severity: Severity;
  message: string;
  source: string | null;
  code: string | null;
};

type InspectedFile = { path: string; relPath: string; diagnostics: Diagnostic[] };

type InspectEvent =
  | { type: "started"; total: number }
  | { type: "file"; file: InspectedFile; done: number }
  | { type: "done"; summary: { files: number } };

const SEVERITY_ORDER: Record<Severity, number> = { error: 0, warning: 1, info: 2, hint: 3 };
const SEVERITY_DOT: Record<Severity, string> = {
  error: "bg-danger",
  warning: "bg-warning",
  info: "bg-info",
  hint: "bg-fg-muted",
};

const total = signal(0);
const done = signal(0);
const found = signal<readonly InspectedFile[]>([]);
const running = signal(false);
const finished = signal(false);
const failure = signal("");
let request: number | null = null;

/** Files with at least one problem, worst first, as the reference lists them. */
const problems = computed(() =>
  found()
    .filter((file) => file.diagnostics.length > 0)
    .map((file) => ({
      ...file,
      diagnostics: [...file.diagnostics].sort(
        (a, b) => SEVERITY_ORDER[a.severity] - SEVERITY_ORDER[b.severity] || a.range.start.line - b.range.start.line,
      ),
    }))
    .sort((a, b) => SEVERITY_ORDER[a.diagnostics[0].severity] - SEVERITY_ORDER[b.diagnostics[0].severity]),
);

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
        if (e.file.diagnostics.length > 0) found.update((list) => [...list, e.file]);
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

function RowView(props: { file: InspectedFile }) {
  const name = () => props.file.relPath.split("/").pop() ?? props.file.relPath;
  return (
    <View class="rounded-sm">
      <View
        class="flex-row items-center gap-2 px-2 hover:bg-bg-tree-hover"
        style={{ height: metrics.row }}
        onPress={() => void openFile(props.file.path)}
      >
        <Text class="text-[12px] font-medium text-fg truncate">{name()}</Text>
        <Text class="text-[11px] text-fg-secondary">{String(props.file.diagnostics.length)}</Text>
      </View>
      <Each of={props.file.diagnostics.slice(0, 50)} key={(d) => `${d.range.start.line}:${d.message}`}>
        {(d) => (
          <View
            class="flex-row items-center gap-2 hover:bg-bg-tree-hover"
            style={{ height: metrics.row, paddingLeft: 20 }}
            onPress={() => void openFile(props.file.path)}
          >
            <View class={`w-2 h-2 rounded-full ${SEVERITY_DOT[d().severity]}`} />
            <Text class="flex-1 text-[11px] text-fg truncate">{d().message.split("\n")[0]}</Text>
            <Text class="text-[10px] text-fg-secondary" style={{ width: 120 }}>
              {d().source ?? ""}
            </Text>
            <Text class="text-[10px] text-fg-secondary" style={{ width: 50 }}>
              {`${d().range.start.line + 1}:${d().range.start.col + 1}`}
            </Text>
          </View>
        )}
      </Each>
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
  });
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
        <View class="flex-1" />
        <Progress />
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <List
        class="flex-1"
        each={problems()}
        keyExtractor={(file) => file.path}
        empty={<EmptyInspect />}
        accessibilityLabel="Inspection results"
      >
        {(file) => <RowView file={file()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "inspection",
  render: () => <InspectPanel />,
};
