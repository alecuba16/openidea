/**
 * The Logcat tool window: the device picker, the level and query filters, and
 * the streamed log below them, bounded and virtualised.
 *
 * Ported from `src/features/logcat`. The query language is the reference's
 * own parser (`logcatQuery.ts`, its `query.ts` verbatim, self-contained), with
 * `package:mine` reading the project's applicationIds from `android_modules`
 * on this wire. The iOS simulator picker is not ported rather than faked: the
 * reference reads booted simulators and their unified log through
 * `ios_booted_simulators` / `ios_simulator_log`, desktop-only commands
 * (`desktop_domain!`, `src-tauri/src/commands/android.rs:200-204`) this served
 * client's protocol does not carry. `android_logcat` streams line batches
 * through its `onLines` channel argument until cancelled, so switching
 * devices or closing the panel calls `cancel_request`, which frees the adb
 * process the backend spawned.
 */
import { cleanup, computed, effect, signal, List, Text, View } from "nsh";
import { Button, Input, Select } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import { compileQuery, filterLines, LEVELS, type LogcatLevel, type LogcatLine } from "./logcatModel";
import type { Panel } from "./types";

type AndroidDevice = {
  serial: string;
  state: string;
  model: string | null;
  product: string | null;
  device: string | null;
  transportId: string | null;
};

/** Severity order, least severe first; `unknown` always shows. */
const FILTER_LEVELS: readonly LogcatLevel[] = LEVELS.filter((level) => level !== "unknown");
const LEVEL_LABELS: Record<LogcatLevel, string> = {
  verbose: "Verbose",
  debug: "Debug",
  info: "Info",
  warn: "Warnings",
  error: "Errors",
  fatal: "Fatal",
  unknown: "Unknown",
};
/** The letter adb prints per level, shown with the colour: never colour alone. */
const LEVEL_LETTER: Record<LogcatLevel, string> = {
  verbose: "V",
  debug: "D",
  info: "I",
  warn: "W",
  error: "E",
  fatal: "F",
  unknown: "U",
};
const LEVEL_COLOR: Record<LogcatLevel, string> = {
  verbose: "text-fg-secondary",
  debug: "text-info",
  info: "text-success",
  warn: "text-warning",
  error: "text-danger",
  fatal: "text-danger",
  unknown: "text-fg-muted",
};

const MAX_LINES = 4000;

const devices = signal<readonly AndroidDevice[]>([]);
const devicesError = signal("");
const loadingDevices = signal(false);
const serial = signal("");
const level = signal<LogcatLevel>("verbose");
const query = signal("");
const follow = signal(true);
const streaming = signal(false);
const streamError = signal("");
const lines = signal<readonly LogcatLine[]>([]);
/** The project's applicationIds, what `package:mine` stands for. */
const mine = signal<readonly string[]>([]);
/** Bumped when the query is applied, so `age:` counts back from then, as the reference's `applied`. */
const applied = signal(0);
/** When the query was applied; `null` until it first is. */
let appliedAt: number | null = null;

let request: number | null = null;
let listRef: { scrollToEnd: (options?: { animated?: boolean }) => void } | null = null;

/** The rows the current filters keep, derived so a keystroke re-renders them. */
const rows = computed(() => filterLines(lines(), level(), query(), mine(), appliedAt ?? Date.now()));

/** Why an invalid query was ignored, the reference's status-line error. */
const queryError = computed(() => compileQuery(query(), mine()).error);

function appendLines(batch: readonly LogcatLine[]) {
  if (!batch.length) return;
  lines.update((all) => {
    const next = [...all, ...batch];
    return next.length > MAX_LINES ? next.slice(next.length - MAX_LINES) : next;
  });
}

async function refreshDevices() {
  if (loadingDevices()) return;
  loadingDevices.set(true);
  try {
    const list = await call<AndroidDevice[]>(invoke("android_devices"));
    devicesError.set("");
    devices.set(list);
    const usable = list.filter((d) => d.state === "device");
    if (usable.length && !usable.some((d) => d.serial === serial())) serial.set(usable[0]!.serial);
    else if (!usable.length) serial.set("");
  } catch (e) {
    // adb missing or a trusted-project refusal: the picker shows the real reason.
    devicesError.set(e instanceof Error ? e.message : String(e));
    devices.set([]);
    serial.set("");
  } finally {
    loadingDevices.set(false);
  }
}

/** The project's applicationIds, `package:mine`'s own list, from the Gradle sync's cache. */
async function loadMine() {
  try {
    const modules = await call<Array<{ applicationId: string | null }>>(invoke("android_modules"));
    mine.set([...new Set(modules.flatMap((m) => (m.applicationId ? [m.applicationId] : [])))]);
  } catch {
    // No Gradle sync or no Android project: nothing is "mine", as the reference's empty list.
    mine.set([]);
  }
}

function stopStream() {
  if (request === null) return;
  const id = request;
  request = null;
  streaming.set(false);
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
}

/** One stream per device: clears when asked, then follows until stopped. */
async function startStream(clear: boolean) {
  stopStream();
  streamError.set("");
  if (clear) lines.set([]);
  const target = serial();
  if (!target) return;
  const id = nextRequestId();
  request = id;
  streaming.set(true);
  try {
    const result = await invokeStream<null>(
      "android_logcat",
      { request: id, serial: target, clear },
      "onLines",
      (value) => {
        if (request === id) appendLines(value as LogcatLine[]);
      },
    );
    if (request !== id) return;
    if (result.status === "error" && result.error.kind !== "cancelled") streamError.set(result.error.message);
  } catch (e) {
    if (request === id) streamError.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (request === id) {
      request = null;
      streaming.set(false);
    }
  }
}

function deviceItems() {
  return devices().map((d) => ({
    value: d.serial,
    title: d.model ? `${d.model} (${d.serial})` : d.serial,
    disabled: d.state !== "device",
  }));
}

function shortTime(time: string): string {
  return time.length > 6 ? time.slice(6) : time;
}

function LineView(props: { line: LogcatLine }) {
  const line = props.line;
  return (
    <View class="flex-row gap-2 px-1" style={{ minHeight: metrics.row }}>
      {/* Log rows: the console's --fs-code 13px mono (Logcat.module.css:33-39). */}
      <Text class={`w-14 shrink-0 text-[13px] ${LEVEL_COLOR[line.level]}`} style={{ fontFamily: "var(--font-mono)" }}>
        {`${LEVEL_LETTER[line.level]} ${shortTime(line.time)}`}
      </Text>
      <Text
        class="w-24 shrink-0 truncate text-[13px] text-fg-secondary"
        style={{ fontFamily: "var(--font-mono)" }}
      >{`${line.pid}/${line.tid}`}</Text>
      <Text class="w-40 shrink-0 truncate text-[13px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
        {line.tag}
      </Text>
      <Text class="flex-1 text-[13px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
        {line.message || " "}
      </Text>
    </View>
  );
}

function DevicesError(props: { message: string }) {
  return (
    <View class="flex-1 items-center justify-center gap-2 px-4">
      {/* Empty states: fs-ui 13px fg-muted (Feedback.module.css:79-93). */}
      <Text class="text-[13px] font-semibold text-fg-muted">No Android devices</Text>
      <Text class="text-[13px] text-fg-muted text-center">{props.message}</Text>
      <Button onPress={() => void refreshDevices()} class="px-2 py-1 rounded-md bg-bg-control">
        <Text class="text-[13px] text-fg-secondary">Retry</Text>
      </Button>
    </View>
  );
}

function EmptyLog() {
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[13px] text-fg-muted">
        {serial() ? (streaming() ? "Waiting for output…" : "Follow stopped") : "Choose a device to read its log"}
      </Text>
    </View>
  );
}

function LogcatPanel() {
  effect(() => {
    void refreshDevices();
    void loadMine();
    cleanup(stopStream);
  });
  // New lines land on the end while following, after the rows are laid out.
  effect(() => {
    rows();
    if (follow()) listRef?.scrollToEnd({ animated: false });
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Select
          items={deviceItems()}
          value={serial() || null}
          placeholder={devicesError() ? "No devices" : loadingDevices() ? "Looking for devices…" : "No devices"}
          disabled={!devices().length}
          onChange={(e) => {
            serial.set(e.value ?? "");
            lines.set([]);
            void startStream(false);
          }}
          class="w-56 bg-bg-field border border-border rounded-md px-2 py-1"
        />
        <Select
          items={FILTER_LEVELS.map((value) => ({ value, title: LEVEL_LABELS[value] }))}
          value={level()}
          onChange={(e) => level.set((e.value ?? "verbose") as LogcatLevel)}
          class="w-32 bg-bg-field border border-border rounded-md px-2 py-1"
        />
        <Input
          value={query()}
          placeholder="Filter, e.g. tag:glide -message:bitmap level:error"
          onChange={(e) => query.set(e.value)}
          onSubmit={() => {
            // Applying fixes `age:`'s reference point, as the reference's `applyFilter`.
            appliedAt = Date.now();
            applied.update((n) => n + 1);
          }}
          accessibilityLabel="Filter log lines"
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[13px] text-fg"
        />
        <If
          when={streaming()}
          else={
            <Button
              accessibilityLabel="Follow log"
              disabled={!serial()}
              onPress={() => void startStream(true)}
              class="px-2 py-1 rounded-md bg-accent"
            >
              <Text class="text-[13px] text-fg-on-accent">Start</Text>
            </Button>
          }
        >
          <Button
            accessibilityLabel="Stop following"
            onPress={() => stopStream()}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[13px] text-danger">Stop</Text>
          </Button>
        </If>
        <Button
          accessibilityLabel="Clear log"
          disabled={!lines().length}
          onPress={() => lines.set([])}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[13px] text-fg-secondary">Clear</Text>
        </Button>
        <Button
          accessibilityLabel="Refresh devices"
          disabled={loadingDevices()}
          onPress={() => void refreshDevices()}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[13px] text-fg-secondary">Refresh</Text>
        </Button>
      </View>
      <If when={!!devicesError()}>
        <DevicesError message={devicesError()} />
      </If>
      <If when={!devicesError()}>
        <List
          each={rows()}
          keyExtractor={(line) => `${line.time}-${line.pid}-${line.tid}-${line.tag}-${line.message}`}
          estimatedItemSize={metrics.row}
          initialScrollAtEnd
          onScroll={(e) => {
            // Moving off the end is the user's: following resumes only through Start.
            if (follow() && e.offset.y < e.contentSize.height - e.size.height - 4) follow.set(false);
          }}
          class="flex-1 bg-bg-editor"
          contentClass="p-1"
          accessibilityLabel="Device log"
          empty={<EmptyLog />}
          ref={(r) => {
            listRef = r;
          }}
        >
          {(line) => <LineView line={line()} />}
        </List>
        <View class="flex-row items-center gap-2 border-t border-border px-2" style={{ height: metrics.row }}>
          {/* Status strip: fs-small 12px fg-subtle (Logcat.module.css:175-182). */}
          <Text class="text-[12px] text-fg-subtle">{streaming() ? "Streaming" : "Idle"}</Text>
          <If when={!!streamError()}>
            <Text class="text-[12px] text-destructive truncate flex-1">{streamError()}</Text>
          </If>
          <Text class="text-[12px] text-fg-muted ml-auto">{rows().length}</Text>
          <If when={!!queryError()}>
            <Text class="text-[12px] text-warning truncate">{`Filter ignored: ${queryError() ?? ""}`}</Text>
          </If>
        </View>
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "logcat",
  render: () => <LogcatPanel />,
};
