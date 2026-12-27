/**
 * The Run tool window: pick a configuration, start it, read its console.
 *
 * Ported from `src/features/run`, reduced to the core loop. `run_start`
 * streams `OutputChunk`s through its `onOutput` channel argument over the
 * shared socket (`invokeStream`), and the process's exit arrives both as a
 * final `system` chunk (the exit line) and as the `runExited` event, which
 * resets the buttons.
 *
 * Not ported yet, deliberately rather than faked: stdin input, PTY
 * configurations rendered as a terminal, rerun, multiple sessions with tabs,
 * and build output routing. `run_stdin` exists on the backend but this console
 * has no input line, so a program that waits on stdin shows its prompt and
 * nothing more until stopped. Configurations themselves are edited in
 * `RunConfigDialog` (the header's Edit button), not here.
 */
import { effect, signal, computed, List, Text, View } from "nsh";
import { Button, Select } from "nsh/base";
import { call, invoke, invokeStream, onEvent, status } from "../platform/ipc";
import { metrics } from "../ui/metrics";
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

type OutputChunk = { kind: "stdout" | "stderr" | "system"; text: string };

type RunExitedEvent = { type: "runExited"; run: number; code: number | null };

type Line = { key: number; kind: OutputChunk["kind"]; text: string };

/** Why `start` did or did not launch: the console holds one run, and its button is disabled meanwhile. */
export type StartOutcome = "started" | "busy" | "failed";

export const configs = signal<readonly RunConfig[]>([]);
const selectedId = signal<string | null>(null);
const failure = signal("");
const running = signal<RunInfo | null>(null);
const lines = signal<readonly Line[]>([]);

let nextKey = 1;
/** Partial line per stream, kept until its closing newline arrives. */
const pending = new Map<OutputChunk["kind"], string>();
const MAX_LINES = 4000;

const items = computed(() => configs().map((config) => ({ value: config.id, title: config.name })));
const selected = computed(() => configs().find((config) => config.id === selectedId()) ?? null);

/** Splits a chunk into complete lines, buffering the unterminated tail. */
function append(kind: OutputChunk["kind"], text: string) {
  let rest = (pending.get(kind) ?? "") + text;
  const done: Line[] = [];
  let at = rest.indexOf("\n");
  while (at !== -1) {
    done.push({ key: nextKey++, kind, text: rest.slice(0, at) });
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

export async function reloadConfigs() {
  await loadConfigs();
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

async function start(config: RunConfig | null): Promise<StartOutcome> {
  if (!config) return "failed";
  if (running()) return "busy";
  failure.set("");
  lines.set([]);
  pending.clear();
  const result = await invokeStream<RunInfo>("run_start", { config, request: null }, "onOutput", (chunk) => {
    const c = chunk as OutputChunk;
    if (typeof c?.text === "string") append(c.kind ?? "stdout", c.text);
  });
  if (result.status === "error") {
    failure.set(result.error.message);
    return "failed";
  }
  running.set(result.data);
  return "started";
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

/** Opens the configurations editor on the panel's selection, as Edit does. */
async function editConfigs() {
  const { openRunConfigEditor } = await import("../ui/runConfigDialog");
  await openRunConfigEditor(selectedId() ?? undefined);
}

/** The menu's Run entry point: the selected configuration, as the panel's Run button. */
export async function startSelected(): Promise<void> {
  await loadConfigs();
  await start(selected());
}

/** Starts a given configuration directly, the context action's entry; `busy` when the console is taken. */
export async function startConfig(config: RunConfig): Promise<StartOutcome> {
  return start(config);
}

/** The menu's Stop, when this panel's own run is the one to stop. */
export async function stopRun(): Promise<boolean> {
  const info = running();
  if (!info) return false;
  await stop();
  return true;
}

/** The selection the menu's Run starts, or null when none is picked. */
export function selectedConfig(): RunConfig | null {
  return selected();
}

/**
 * Picks a configuration by name for the Choose Configuration action, as the
 * reference's picker does, and makes it the panel's selection. Returns the pick,
 * or null when the list is empty or the user dismissed it.
 */
export async function chooseConfig(): Promise<RunConfig | null> {
  await loadConfigs();
  const list = configs();
  if (!list.length) return null;
  const { pickOne } = await import("../ui/pickOne");
  const picked = await pickOne<RunConfig>({
    title: "Run Configuration",
    items: list.map((config) => ({
      key: config.id,
      label: config.name,
      detail: [config.kind, config.command, ...config.args].filter(Boolean).join(" "),
      value: config,
    })),
  });
  if (!picked) return null;
  selectedId.set(picked.id);
  return picked;
}

function LineView(props: { line: Line }) {
  const line = props.line;
  const color = line.kind === "stderr" ? "text-danger" : line.kind === "system" ? "text-fg-secondary" : "text-fg";
  return (
    <View class="px-1" style={{ minHeight: metrics.row }}>
      <Text class={`text-[12px] ${color}`} style={{ fontFamily: "var(--font-mono)" }}>
        {line.text || " "}
      </Text>
    </View>
  );
}

function EmptyConsole() {
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">
        {configs().length ? "Run a configuration to see its output" : "No run configurations found"}
      </Text>
    </View>
  );
}

/** The panel may read `run_configs` only with a socket: before `connect` there is none. */
export const canLoadConfigs = (connection: string): boolean => connection === "connected";

function RunPanel() {
  effect(() => {
    // The window draws its islands before `connect` resolves, so this panel can
    // mount with no socket and its first read would answer `unavailable` forever
    // (the status bar said connected while the window offered no configuration).
    // Reading `status()` makes the effect re-run when the connection comes up.
    if (!canLoadConfigs(status())) return;
    void loadConfigs();
    const off = onEvent("runExited", (event) => {
      const e = event as RunExitedEvent;
      if (running()?.id !== e.run) return;
      running.set(null);
    });
    return off;
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Select
          items={items()}
          value={selectedId()}
          placeholder="Run configuration"
          disabled={!!running()}
          onChange={(e) => selectedId.set(e.value)}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1"
        />
        <Button
          accessibilityLabel="Edit configurations"
          onPress={() => void editConfigs()}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg">Edit</Text>
        </Button>
        <If
          when={!!running()}
          else={
            <Button
              accessibilityLabel="Run"
              disabled={!selected()}
              onPress={() => void start(selected())}
              class="px-2 py-1 rounded-md bg-accent"
            >
              <Text class="text-[11px] text-fg-on-accent">Run</Text>
            </Button>
          }
        >
          <Button accessibilityLabel="Stop" onPress={() => void stop()} class="px-2 py-1 rounded-md bg-bg-control">
            <Text class="text-[11px] text-danger">Stop</Text>
          </Button>
        </If>
      </View>
      <If when={!!failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <List
        each={lines()}
        keyExtractor={(line) => String(line.key)}
        estimatedItemSize={metrics.row}
        initialScrollAtEnd
        class="flex-1 bg-bg-editor"
        contentClass="p-1"
        accessibilityLabel="Run console"
        empty={<EmptyConsole />}
      >
        {(line) => <LineView line={line()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "run",
  render: () => <RunPanel />,
};
