/**
 * The Logcat tool window: the device picker, the level and query filters, and
 * the streamed log below them, bounded and virtualised.
 *
 * Ported from `src/features/logcat`. The query language is the reference's
 * own parser (`logcatQuery.ts`, its `query.ts` verbatim, self-contained), with
 * `package:mine` reading the project's applicationIds from `android_modules`
 * on this wire. The filter bar's autocomplete (`logcatCompletion.ts`, the
 * reference's `completion.ts` verbatim) offers the filter keys and the values
 * the current buffer observed, anchored to the input's caret; its filter
 * history lives in `Storage` under the reference's own key
 * (`logcatHistory.ts`, its `history.ts`), with the reference's `package:mine`
 * toolbar button applying `withMine`. The iOS simulator picker stays out
 * rather than faked: the reference reads booted simulators and their unified
 * log through `ios_booted_simulators` / `ios_simulator_log`, desktop-only
 * commands (`desktop_domain!`, `src-tauri/src/commands/android.rs:200-204`)
 * this served client's protocol does not carry; the iOS tag keys
 * (`subsystem:`, `process:` reading the tag paren suffix) are the parser's
 * own and work over `android_logcat` lines. `android_logcat` streams line
 * batches through its `onLines` channel argument until cancelled, so
 * switching devices or closing the panel calls `cancel_request`, which frees
 * the adb process the backend spawned.
 */
import { cleanup, computed, effect, signal, keymap, List, Text, View, Overlay, type Bounds, type InputRef } from "nsh";
import { Input, Select } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { ToolWindowIconButton } from "./toolWindowChrome";
import { compileQuery, filterLines, withMine, mineUse, LEVELS, type LogcatLevel, type LogcatLine } from "./logcatModel";
import { applyLogcatCompletion, logcatCompletions, type LogcatCompletion } from "./logcatCompletion";
import { forgetFilters, rememberFilter } from "./logcatHistory";
import packageIcon from "../../assets/icons/pythonPackages.svg";
import historyIcon from "../../assets/icons/history.svg";
import pauseIcon from "../../assets/icons/pause.svg";
import resumeIcon from "../../assets/icons/resume.svg";
import followIcon from "../../assets/icons/arrow-down.svg";
import softWrapIcon from "../../assets/icons/softWrap.svg";
import clearIcon from "../../assets/icons/trash.svg";
import refreshIcon from "../../assets/icons/refresh.svg";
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
/** Lines received while paused, applied on resume, as the reference's `pending`. */
const paused = signal(false);
let pausedLines: LogcatLine[] = [];
/** The console's soft-wrap, as the reference's `workflowSettings.console.softWrap`. */
const softWrap = signal(false);
const streaming = signal(false);
const streamError = signal("");
const lines = signal<readonly LogcatLine[]>([]);
/** The project's applicationIds, what `package:mine` stands for. */
const mine = signal<readonly string[]>([]);
/** Bumped when the query is applied, so `age:` counts back from then, as the reference's `applied`. */
const applied = signal(0);
/** When the query was applied; `null` until it first is. */
let appliedAt: number | null = null;
/** The remembered filters, the reference's `history`: newest first. */
const history = signal<readonly string[]>([]);
/** The completion popup: `cursor` is in the query, `activeIndex` its highlighted row. */
const completion = signal<{
  open: boolean;
  explicit: boolean;
  cursor: number;
  activeIndex: number;
} | null>(null);
/** Where the caret last was in the root view, the popup's anchor. */
const caretBounds = signal<Bounds | null>(null);
/** Where ↑/↓ are in the history; `null` while the box holds freshly typed text. */
let browse: { index: number; draft: string } | null = null;

/** The suggestions for the open completion state, the reference's `suggestions`. */
const suggestions = computed<LogcatCompletion[]>(() => {
  const state = completion();
  if (!state?.open) return [];
  return logcatCompletions(query(), state.cursor, lines(), mine(), state.explicit);
});
const completionVisible = computed(() => !!completion()?.open && suggestions().length > 0);
const activeCompletionIndex = computed(() =>
  suggestions().length
    ? ((completion()!.activeIndex % suggestions().length) + suggestions().length) % suggestions().length
    : 0,
);

/** Applies the query, as the reference's `applyFilter`: it fixes `age:`'s anchor and is remembered. */
function applyFilter(value: string) {
  browse = null;
  query.set(value);
  appliedAt = Date.now();
  applied.update((n) => n + 1);
  void rememberFilter(value).then((list) => history.set(list));
}

/** ↑ walks back in time, ↓ returns to what was typed (-1 is that draft), the reference's `recall`. */
function recall(step: 1 | -1) {
  const list = history();
  if (!list.length) return;
  if (!browse) browse = { index: -1, draft: query() };
  const index = Math.max(-1, Math.min(browse.index + step, list.length - 1));
  if (index === browse.index) return;
  browse.index = index;
  query.set(index < 0 ? browse.draft : list[index]!);
}

/** Takes a chosen completion, as the reference's `acceptCompletion`. */
function acceptCompletion(item: LogcatCompletion) {
  const result = applyLogcatCompletion(query(), item);
  browse = null;
  query.set(result.query);
  // After inserting a key (`tag:`), keep the popup open so value suggestions appear immediately.
  completion.set({ open: item.kind === "key", explicit: false, cursor: result.cursor, activeIndex: 0 });
  filterInput?.setSelection(result.cursor);
}

let filterInput: InputRef | null = null;
/** The history-browse bindings held while the filter input has the focus. */
let focusUnbinds: Array<() => void> = [];

let request: number | null = null;
let listRef: { scrollToEnd: (options?: { animated?: boolean }) => void } | null = null;

/** The rows the current filters keep, derived so a keystroke re-renders them. */
const rows = computed(() => filterLines(lines(), level(), query(), mine(), appliedAt ?? Date.now()));

/** Why an invalid query was ignored, the reference's status-line error. */
const queryError = computed(() => compileQuery(query(), mine()).error);

function appendLines(batch: readonly LogcatLine[]) {
  if (!batch.length) return;
  // Paused lines wait, applied on resume, as the reference's `pending` buffer.
  if (paused()) {
    pausedLines = [...pausedLines, ...batch].slice(-MAX_LINES);
    return;
  }
  lines.update((all) => {
    const next = [...all, ...batch];
    return next.length > MAX_LINES ? next.slice(next.length - MAX_LINES) : next;
  });
}

/** Resumes or pauses; resuming first applies what arrived meanwhile. */
function setPaused(next: boolean) {
  if (!next && pausedLines.length) {
    const batch = pausedLines;
    pausedLines = [];
    paused.set(false);
    appendLines(batch);
    return;
  }
  pausedLines = [];
  paused.set(next);
}

/** Clears both the rows and anything paused, as the reference's `clearLines`. */
function clearLines() {
  pausedLines = [];
  lines.set([]);
}

async function refreshDevices() {
  // No `loadingDevices()` guard read here: the mount effect would subscribe to
  // it and re-run on every flip, restarting this call in a loop.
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
    <View class={`flex-row gap-2 px-1 ${softWrap() ? "" : "flex-none"}`} style={{ minHeight: metrics.row }}>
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
      <Text
        class={softWrap() ? "flex-1 text-[13px] text-fg" : "shrink-0 text-[13px] text-fg"}
        style={{ fontFamily: "var(--font-mono)" }}
      >
        {line.message || " "}
      </Text>
    </View>
  );
}

function DevicesError(props: { message: string }) {
  return (
    <View class="flex-1 items-center justify-center gap-2 px-6 py-6">
      {/* The reference's EmptyState: title and body both fg-muted, no actions. */}
      <Text class="text-[13px] text-fg-muted">No Android devices</Text>
      <View class="items-center" style={{ maxWidth: 320 }}>
        <Text class="text-[13px] text-fg-muted text-center">{props.message}</Text>
      </View>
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
    void rememberFilter("").then((list) => history.set(list));
    cleanup(stopStream);
  });
  // The stream follows the selection, as the reference's serial effect: a
  // device picked or auto-picked starts the log, and the mount cleanup above
  // stops it when the window closes.
  effect(() => {
    if (!serial()) return;
    void startStream(false);
  });
  // New lines land on the end while following, after the rows are laid out.
  effect(() => {
    rows();
    if (follow()) listRef?.scrollToEnd({ animated: false });
  });
  // The completion popup's keys, bound while it is visible (the reference's
  // own ArrowDown/ArrowUp/Tab/Enter/Escape block in its onKeyDown).
  effect(() => {
    if (!completionVisible()) return;
    const move = (step: number) => completion.update((s) => (s ? { ...s, activeIndex: s.activeIndex + step } : s));
    const unbinds = [
      keymap.bind("down", () => move(1), { overFocused: true }),
      keymap.bind("up", () => move(-1), { overFocused: true }),
      keymap.bind("enter", () => acceptCompletion(suggestions()[activeCompletionIndex()]!), {
        overFocused: true,
      }),
      keymap.bind("tab", () => acceptCompletion(suggestions()[activeCompletionIndex()]!), {
        overFocused: true,
      }),
    ];
    cleanup(() => unbinds.forEach((unbind) => unbind()));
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
          onChange={(e) => {
            browse = null;
            query.set(e.value);
            completion.set({ open: true, explicit: false, cursor: e.value.length, activeIndex: 0 });
          }}
          onSelectionChange={(e) => completion.update((s) => (s ? { ...s, cursor: e.end } : s))}
          onCaretMove={(e) => caretBounds.set(e.pageBounds)}
          onKeyPress={(e) => {
            // The input's own key report: ↑/↓ browse the history unless the
            // popup is open (its keymap bindings take them first then).
            if (e.key === "ArrowUp") recall(1);
            else if (e.key === "ArrowDown") recall(-1);
          }}
          onFocus={() => {
            focusUnbinds.forEach((unbind) => unbind());
            focusUnbinds = [
              keymap.bind("up", () => recall(1), { forFocus: true }),
              keymap.bind("down", () => recall(-1), { forFocus: true }),
            ];
          }}
          onBlur={() => {
            focusUnbinds.forEach((unbind) => unbind());
            focusUnbinds = [];
          }}
          onSubmit={() => {
            if (completionVisible()) {
              acceptCompletion(suggestions()[activeCompletionIndex()]!);
              return;
            }
            applyFilter(query());
          }}
          accessibilityLabel="Filter log lines"
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[13px] text-fg"
          ref={(r) => {
            filterInput = r;
          }}
        />
        {/* Android Studio's default filter: the project's own app, whatever
            its PID is (the reference's package IconButton, LogcatView.tsx:452). */}
        <ToolWindowIconButton
          label="Show only the project's app (package:mine)"
          icon={packageIcon}
          pressed={mineUse(query()) === "filter"}
          disabled={!mine().length}
          onPress={() => applyFilter(withMine(query()))}
        />
        <ToolWindowIconButton
          label="Filter history"
          icon={historyIcon}
          disabled={!history().length}
          onPress={(at) => {
            const items: Array<ContextMenuItem<string>> = [
              ...history().map((entry) => ({ value: entry, label: entry })),
              { kind: "separator" },
              { value: "__clear__", label: "Clear History" },
            ];
            void showContextMenu({
              x: at.x,
              y: at.y,
              items,
            }).then((picked) => {
              if (picked === "__clear__") void forgetFilters().then((list) => history.set(list));
              else if (picked !== null) applyFilter(picked);
            });
          }}
        />
        <ToolWindowIconButton
          label={paused() ? "Resume" : "Pause"}
          icon={paused() ? resumeIcon : pauseIcon}
          pressed={paused()}
          onPress={() => setPaused(!paused())}
        />
        <ToolWindowIconButton
          label={follow() ? "Following the end (click to stop)" : "Scroll to end"}
          icon={followIcon}
          pressed={follow()}
          onPress={() => follow.set(!follow())}
        />
        <ToolWindowIconButton
          label="Soft-Wrap"
          icon={softWrapIcon}
          pressed={softWrap()}
          onPress={() => softWrap.set(!softWrap())}
        />
        <ToolWindowIconButton label="Clear" icon={clearIcon} onPress={() => clearLines()} />
        <ToolWindowIconButton
          label="Refresh devices"
          icon={refreshIcon}
          disabled={loadingDevices()}
          onPress={() => void refreshDevices()}
        />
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
          <If when={paused()}>
            <Text class="text-[12px] text-warning">Paused</Text>
          </If>
          <If when={!!streamError()}>
            <Text class="text-[12px] text-destructive truncate flex-1">{streamError()}</Text>
          </If>
          <Text class="text-[12px] text-fg-muted ml-auto">{rows().length}</Text>
          <If when={!!queryError()}>
            <Text class="text-[12px] text-warning truncate">{`Filter ignored: ${queryError() ?? ""}`}</Text>
          </If>
        </View>
      </If>
      {/* The completion popup, as the reference's `Popup` under the filter
          bar: its rows are the suggestions, the highlighted one first in the
          keyboard's reach, a row press keeps the focus on the input. */}
      <If when={completionVisible()}>
        <Overlay
          anchor={
            caretBounds()
              ? {
                  origin: { x: caretBounds()!.origin.x, y: caretBounds()!.origin.y + caretBounds()!.size.height },
                  size: caretBounds()!.size,
                }
              : null
          }
          placement="bottom"
          align="start"
          margin={4}
          onPressOutside={() => completion.update((s) => (s ? { ...s, open: false, explicit: false } : s))}
          onCancel={() => completion.update((s) => (s ? { ...s, open: false, explicit: false } : s))}
        >
          <View
            role="listbox"
            accessibilityLabel="Filter log lines"
            class="rounded-md bg-bg-tooltip border border-border-tooltip shadow-lg py-1"
            style={{ minWidth: 220, maxHeight: 200 }}
          >
            <Each of={suggestions()}>
              {(item) => (
                <View
                  role="option"
                  accessibilityLabel={item().label}
                  accessibilityState={{ selected: suggestions()[activeCompletionIndex()]?.label === item().label }}
                  class={
                    "flex-row items-center gap-2 rounded-sm px-2 mx-1.5 " +
                    (suggestions()[activeCompletionIndex()]?.label === item().label
                      ? "bg-bg-tree-selected"
                      : "hover:bg-bg-tree-hover")
                  }
                  style={{ height: metrics.listRow }}
                  onPress={() => acceptCompletion(item())}
                >
                  <Text class="text-[13px] text-fg truncate">{item().label}</Text>
                  <If when={!!item().detail}>
                    <Text class="text-[11px] text-fg-muted truncate flex-1">{item().detail}</Text>
                  </If>
                </View>
              )}
            </Each>
          </View>
        </Overlay>
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "logcat",
  render: () => <LogcatPanel />,
};
