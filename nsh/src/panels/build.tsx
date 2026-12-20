/**
 * The Build tool window: Build Project, its streamed console and the outcome.
 *
 * Ported from `src/features/build`, reduced to the core loop. `build_run`
 * streams `BuildEvent`s (started / step / output / message / progress) through
 * its `onEvent` channel argument, so it runs over the shared socket
 * (`invokeStream`) and answers with the `BuildResult` once the build ends;
 * `cancel_request(request)` stops it mid-run.
 *
 * Not ported yet, deliberately rather than faked: Build Module (the module of
 * the active file), the CMake and .NET variants, the message tree (compiler
 * messages still reach the Problems view as `build` diagnostics published by
 * the backend), clickable file links, rerun and the status-bar title item.
 */
import { cleanup, effect, signal, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type BuildEvent =
  | { kind: "started"; system: string; title: string }
  | { kind: "step"; command: string; cwd: unknown }
  | { kind: "output"; text: string; stderr: boolean }
  | { kind: "message"; message: { severity: string; text: string } }
  | { kind: "progress"; message: string; fraction: number | null };

type BuildResult = { success: boolean; errors: number; warnings: number; durationMs: number | null };

type Line = { key: number; kind: "out" | "err" | "system"; text: string };

const running = signal(false);
const failure = signal("");
const summary = signal<{ text: string; success: boolean } | null>(null);
const lines = signal<readonly Line[]>([]);

let nextKey = 1;
let request: number | null = null;
/** Partial line per stream, kept until its closing newline arrives. */
const pending = new Map<Line["kind"], string>();
const MAX_LINES = 4000;

/** Splits a chunk into complete lines, buffering the unterminated tail. */
function append(kind: Line["kind"], text: string) {
  let rest = (pending.get(kind) ?? "") + text;
  const done: Line[] = [];
  let at = rest.indexOf("\n");
  while (at !== -1) {
    done.push({ key: nextKey++, kind, text: rest.slice(0, at).replace(/\r$/, "") });
    rest = rest.slice(at + 1);
    at = rest.indexOf("\n");
  }
  pending.set(kind, rest);
  if (!done.length) return;
  lines.update((all) => {
    const next = [...all, ...done];
    return next.length > MAX_LINES ? next.slice(next.length - MAX_LINES) : next;
  });
}

function appendEvent(event: BuildEvent) {
  switch (event.kind) {
    case "started":
      append("system", `${event.title}\n`);
      break;
    case "step":
      append("system", `$ ${event.command}\n`);
      break;
    case "output":
      append(event.stderr ? "err" : "out", event.text);
      break;
    case "message":
      append(event.message.severity === "error" ? "err" : "system", `${event.message.text}\n`);
      break;
    case "progress":
      if (event.message) append("system", `${event.message}\n`);
      break;
  }
}

/** `450 ms`, `3 s 120 ms`, `1 m 5 s` (the desktop's `formatDuration`). */
function formatDuration(ms: number): string {
  const total = Math.max(0, Math.round(ms));
  if (total < 1000) return `${total} ms`;
  const m = Math.floor(total / 60_000);
  const s = Math.floor((total % 60_000) / 1000);
  const rest = total % 1000;
  if (m > 0) return s ? `${m} m ${s} s` : `${m} m`;
  return rest ? `${s} s ${rest} ms` : `${s} s`;
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** The summary line of a finished build (the desktop's `finishSummary`). */
function finishSummary(result: BuildResult): string {
  const duration = formatDuration(result.durationMs ?? 0);
  if (result.success) {
    return result.warnings
      ? `Build completed successfully with ${plural(result.warnings, "warning")} in ${duration}`
      : `Build completed successfully in ${duration}`;
  }
  if (!result.errors) return "Build failed";
  return result.warnings
    ? `Build failed: ${plural(result.errors, "error")}, ${plural(result.warnings, "warning")}`
    : `Build failed: ${plural(result.errors, "error")}`;
}

function stop() {
  if (request === null) return;
  const id = request;
  request = null;
  running.set(false);
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
}

/** The menu's Build / Rebuild / Artifacts entry points, feeding this console. */
export function buildProject(kind: "build" | "rebuild" | "artifacts", file: string | null): void {
  void build(kind, file);
}

/** The menu's Recompile entry point: one Java file with javac. */
export function compileFile(file: string): void {
  void build("build", null, file);
}

async function build(
  kind: "build" | "rebuild" | "artifacts" = "build",
  file: string | null = null,
  compileFile: string | null = null,
) {
  if (running()) return;
  stop();
  failure.set("");
  summary.set(null);
  lines.set([]);
  pending.clear();
  running.set(true);
  const id = nextRequestId();
  request = id;
  try {
    const result = compileFile
      ? await invokeStream<BuildResult>(
          "build_compile_file",
          { file: compileFile, request: id, clear: [] },
          "onEvent",
          (value) => {
            if (request !== id) return;
            appendEvent(value as BuildEvent);
          },
        )
      : await invokeStream<BuildResult>(
          "build_run",
          { kind, file, cmake: null, request: id, clear: [] },
          "onEvent",
          (value) => {
            if (request !== id) return;
            appendEvent(value as BuildEvent);
          },
        );
    if (request !== id) return;
    if (result.status === "error") {
      failure.set(result.error.kind === "cancelled" ? "" : result.error.message);
    } else {
      summary.set({ text: finishSummary(result.data), success: result.data.success });
    }
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (request === id) request = null;
    running.set(false);
  }
}

function LineView(props: { line: Line }) {
  const line = props.line;
  const color = line.kind === "err" ? "text-danger" : line.kind === "system" ? "text-fg-secondary" : "text-fg";
  return (
    <View class="px-1" style={{ minHeight: metrics.row }}>
      <Text class={`text-[12px] ${color}`} style={{ fontFamily: "var(--font-mono)" }}>
        {line.text || " "}
      </Text>
    </View>
  );
}

function SummaryView() {
  return (
    <If when={summary()}>
      <View class="px-2" style={{ height: metrics.row }}>
        <Text class={summary()?.success ? "text-fg" : "text-danger"}>{summary()?.text}</Text>
      </View>
    </If>
  );
}

function EmptyConsole() {
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">
        {running() ? "Building…" : "Run Build to compile the project with its build system"}
      </Text>
    </View>
  );
}

function BuildPanel() {
  // A build must not outlive the panel: the backend keeps running until it is told otherwise.
  effect(() => {
    cleanup(stop);
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <If
          when={running()}
          else={
            <Button accessibilityLabel="Build" onPress={() => void build()} class="px-2 py-1 rounded-md bg-accent">
              <Text class="text-[11px] text-fg-on-accent">Build</Text>
            </Button>
          }
        >
          <Button accessibilityLabel="Stop" onPress={() => stop()} class="px-2 py-1 rounded-md bg-bg-control">
            <Text class="text-[11px] text-danger">Stop</Text>
          </Button>
        </If>
      </View>
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <SummaryView />
      <List
        each={lines()}
        keyExtractor={(line) => String(line.key)}
        estimatedItemSize={metrics.row}
        initialScrollAtEnd
        class="flex-1 bg-bg-editor"
        contentClass="p-1"
        accessibilityLabel="Build console"
        empty={<EmptyConsole />}
      >
        {(line) => <LineView line={line()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "build",
  render: () => <BuildPanel />,
};
