/**
 * The Find tool window: Find in Files over the project.
 *
 * Ported from `src/features/search`, reduced to what the wire protocol supports
 * today. `search_start` streams `file` events as matches are found and ends with
 * `done`, over a `Channel<SearchEvent>`, so this panel uses the shell's shared
 * socket through `invokeStream` and cancels with `cancel_request` (the panel
 * allocates the `RequestId` itself, as the desktop app does).
 *
 * Not ported yet, deliberately rather than faked: the file mask fields and the
 * search context filter. Each one is a UI this port has not built, and no part
 * of them is simulated here.
 *
 * Replace All goes through `replace_in_files` with `all_in_scope`, which
 * re-searches the scope on the backend and replaces every match in it, so the
 * panel sends no targets; the Preserve Case semantics stay the backend's.
 */
import { cleanup, effect, signal, Clipboard, Text, View, List, type Signal } from "nsh";
import { Button, Input, Tooltip } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { openFile } from "../editor/EditorArea";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import {
  applyReplaceEvent,
  noProgress,
  replaceProgressLabel,
  replaceSummaryLabel,
  type ReplaceEvent,
  type ReplaceProgress,
} from "./replaceSummary";
import type { Panel } from "./types";

type LineMatch = { line: number; text: string; ranges: [number, number][]; textOffset: number };
type FileMatches = { path: string; relPath: string; matches: LineMatch[] };
type SearchSummary = { files: number; matches: number; limitHit: boolean; cancelled: boolean; elapsedMs: number };
type SearchEvent = { type: "file"; file: FileMatches } | { type: "done"; summary: SearchSummary };
/** `replace_in_files` args, minus the channel; the query reuses the search's. */
type ReplaceArgs = {
  request: number;
  query: ReturnType<typeof searchQuery>;
  replacement: string;
  preserveCase: boolean;
  targets: [];
  allInScope: true;
};

/** One result row: a file header, or one matching line inside it. */
type Row =
  | { kind: "file"; relPath: string; path: string; count: number }
  | { kind: "line"; relPath: string; path: string; match: LineMatch };

const pattern = signal("");
const caseSensitive = signal(false);
const wholeWord = signal(false);
const isRegex = signal(false);
const files = signal<readonly FileMatches[]>([]);
const summary = signal<SearchSummary | null>(null);
const running = signal(false);
const failure = signal("");
const replaceMode = signal(false);
const replacement = signal("");
const preserveCase = signal(false);
const replaceRunning = signal(false);
const replaceProgress = signal<ReplaceProgress | null>(null);
const replaceResult = signal("");

/** The request this panel may cancel; the backend keys cancellation by it. */
let request: number | null = null;
/** Rows in display order: each file header followed by its matching lines. */
function rows(): Row[] {
  const out: Row[] = [];
  for (const file of files()) {
    out.push({ kind: "file", relPath: file.relPath, path: file.path, count: file.matches.length });
    for (const match of file.matches) {
      out.push({ kind: "line", relPath: file.relPath, path: file.path, match });
    }
  }
  return out;
}

/** Splits a line around its match ranges, so the matched text can be emphasised. */
function segments(match: LineMatch): { text: string; hit: boolean }[] {
  const parts: { text: string; hit: boolean }[] = [];
  let at = 0;
  for (const [start, end] of [...match.ranges].sort((a, b) => a[0] - b[0])) {
    if (start > at) parts.push({ text: match.text.slice(at, start), hit: false });
    parts.push({ text: match.text.slice(start, end), hit: true });
    at = end;
  }
  if (at < match.text.length) parts.push({ text: match.text.slice(at), hit: false });
  return parts;
}

/** The search the panel sends, shared by Find and Replace All. */
function searchQuery() {
  return {
    pattern: pattern(),
    isRegex: isRegex(),
    caseSensitive: caseSensitive(),
    wholeWord: wholeWord(),
    include: [],
    exclude: [],
    scope: { kind: "project" },
    maxMatches: 0,
    skipLargeFiles: true,
  };
}

function stop() {
  if (request === null) return;
  const id = request;
  request = null;
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
  running.set(false);
}

async function search() {
  const query = pattern();
  if (!query.trim()) {
    files.set([]);
    summary.set(null);
    return;
  }
  stop();
  files.set([]);
  summary.set(null);
  failure.set("");
  running.set(true);
  const id = nextRequestId();
  request = id;
  try {
    const result = await invokeStream<null>(
      "search_start",
      {
        request: id,
        query: searchQuery(),
      },
      "onEvent",
      (event) => {
        if (request !== id) return;
        const e = event as SearchEvent;
        if (e.type === "file") files.update((list) => [...list, e.file]);
        else if (e.type === "done") {
          summary.set(e.summary);
          running.set(false);
          request = null;
        }
      },
    );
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

async function replaceAll() {
  if (!pattern().trim() || replaceRunning()) return;
  stop();
  failure.set("");
  replaceResult.set("");
  replaceRunning.set(true);
  replaceProgress.set(noProgress);
  const id = nextRequestId();
  request = id;
  const args: ReplaceArgs = {
    request: id,
    query: searchQuery(),
    replacement: replacement(),
    preserveCase: preserveCase(),
    targets: [],
    allInScope: true,
  };
  try {
    const result = await invokeStream<null>("replace_in_files", args, "onEvent", (event) => {
      if (request !== id) return;
      const e = event as ReplaceEvent;
      if (e.type === "done") {
        replaceResult.set(replaceSummaryLabel(e.summary));
        if (e.summary.failed) failure.set(`${e.summary.failed} file${e.summary.failed === 1 ? "" : "s"} failed`);
        return;
      }
      replaceProgress.update((p) => applyReplaceEvent(p ?? noProgress, e));
    });
    if (result.status === "error") {
      if (request !== id) return;
      failure.set(result.error.message);
    }
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (request === id) request = null;
    replaceRunning.set(false);
    replaceProgress.set(null);
    // The list shows what the search found, so it must follow what disk holds now.
    await search();
  }
}

function StatusLine() {
  const text = () => {
    if (replaceRunning()) {
      const p = replaceProgress();
      return p ? replaceProgressLabel(p) : "Replacing…";
    }
    if (replaceResult()) return replaceResult();
    if (running()) return "Searching…";
    const s = summary();
    if (!s) return "";
    if (s.cancelled) return "Cancelled";
    const files = s.files === 1 ? "1 file" : `${s.files} files`;
    const matches = s.matches === 1 ? "1 match" : `${s.matches} matches`;
    return `${matches} in ${files}${s.limitHit ? " (limit reached)" : ""}`;
  };
  return <Text class="text-[11px] text-fg-secondary">{text()}</Text>;
}

/*
 * The reference's result-row menu (Exclude / Include, Replace Selected, Export
 * to Text File) needs the marks, replace mode and export this port has not
 * built, so its rows keep only what the panel can genuinely do.
 */
function showResultMenu(row: Row, at: { x: number; y: number }) {
  const items: Array<ContextMenuItem<"jump" | "copy-path" | "copy-line">> = [
    { value: "jump", label: "Jump to Source" },
    { kind: "separator" },
    { value: "copy-path", label: "Copy Path" },
    { value: "copy-line", label: "Copy Line Text", disabled: row.kind !== "line" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "jump") void openFile(row.path);
    else if (picked === "copy-path") void Clipboard.writeText(row.path);
    else if (picked === "copy-line" && row.kind === "line") void Clipboard.writeText(row.match.text);
  });
}

function ResultRow(props: { row: Row }) {
  if (props.row.kind === "file") {
    return (
      <View
        class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
        style={{ height: metrics.row }}
        onPress={() => void openFile(props.row.path)}
        onContextMenu={(e) => showResultMenu(props.row, e.pagePosition)}
      >
        <Text class="text-[12px] font-medium text-fg truncate">{props.row.relPath}</Text>
        <Text class="text-[11px] text-fg-secondary">{String(props.row.count)}</Text>
      </View>
    );
  }
  const match = props.row.match;
  return (
    <View
      class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row, paddingLeft: 20 }}
      onPress={() => void openFile(props.row.path)}
      onContextMenu={(e) => showResultMenu(props.row, e.pagePosition)}
    >
      <Text class="text-[11px] text-fg-secondary" style={{ width: 34 }}>
        {String(match.line + 1)}
      </Text>
      <View class="flex-row items-center">
        <ForSegments match={match} />
      </View>
    </View>
  );
}

/** The line with its matched spans in the accent ink. */
function ForSegments(props: { match: LineMatch }) {
  return (
    <>
      <Each of={segments(props.match)} key={(part) => `${part.text}:${part.hit}`}>
        {(part) => (
          <Text
            class={part().hit ? "text-[12px] text-accent font-medium" : "text-[12px] text-fg"}
            style={{ fontFamily: "var(--font-mono)" }}
          >
            {part().text}
          </Text>
        )}
      </Each>
    </>
  );
}

function EmptyFind() {
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">Search the project for text</Text>
    </View>
  );
}

function FindPanel() {
  // The pattern field is the panel's own; a search never starts on its own, so
  // an empty project costs nothing until the user types.
  effect(() => {
    cleanup(stop);
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Input
          value={pattern()}
          placeholder="Search"
          onChange={(e) => pattern.set(e.value)}
          onSubmit={() => void search()}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
        />
        <Button accessibilityLabel="Search" onPress={() => void search()} class="px-2 py-1 rounded-md bg-accent">
          <Text class="text-[11px] text-fg-on-accent">Search</Text>
        </Button>
        <Button
          accessibilityLabel="Replace"
          selected={replaceMode()}
          onPress={() => replaceMode.set(!replaceMode())}
          class="px-2 py-1 rounded-md selected:bg-bg-selected hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg">Replace</Text>
        </Button>
      </View>
      <If when={replaceMode()} else={null}>
        <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
          <Input
            value={replacement()}
            placeholder="Replace"
            onChange={(e) => replacement.set(e.value)}
            class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
          />
          <Toggle label="Preserve Case" on={preserveCase} />
          <Button
            accessibilityLabel="Replace All"
            disabled={!pattern().trim() || running() || replaceRunning()}
            onPress={() => void replaceAll()}
            class="px-2 py-1 rounded-md bg-accent disabled:bg-bg-control"
          >
            <Text class="text-[11px] text-fg-on-accent disabled:text-fg-secondary">Replace All</Text>
          </Button>
        </View>
      </If>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Toggle label="Match case" on={caseSensitive} />
        <Toggle label="Words" on={wholeWord} />
        <Toggle label="Regex" on={isRegex} />
        <View class="flex-1" />
        <StatusLine />
      </View>
      <If when={failure()} else={null}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <List
        class="flex-1"
        each={rows()}
        keyExtractor={(row) =>
          row.kind === "file" ? `f:${row.path}` : `l:${row.path}:${row.match.line}:${row.match.textOffset}`
        }
        empty={<EmptyFind />}
        accessibilityLabel="Find results"
      >
        {(row) => <ResultRow row={row()} />}
      </List>
    </View>
  );
}

/** A small on/off chip; the reference's search options are the same three. */
function Toggle(props: { label: string; on: Signal<boolean> }) {
  return (
    <View
      role="button"
      accessibilityLabel={props.label}
      accessibilityState={{ selected: props.on() }}
      onPress={() => props.on.set(!props.on())}
      class="px-2 rounded-md hover:bg-bg-hover selected:bg-bg-selected"
      style={{ height: 20 }}
      tooltip={
        <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
          <Text class="text-[11px] text-fg-secondary">{props.label}</Text>
        </Tooltip>
      }
    >
      <Text class={props.on() ? "text-[11px] text-accent" : "text-[11px] text-fg-secondary"}>{props.label}</Text>
    </View>
  );
}

export const panel: Panel = {
  id: "find",
  render: () => <FindPanel />,
};

/** Starts Find in Files with `query`, as Find in Path's menu entry does. */
export function setPattern(query: string) {
  pattern.set(query);
  void search();
}

/** Opens the panel in replace mode, as Replace in Path does. */
export function enterReplaceMode() {
  replaceMode.set(true);
}
