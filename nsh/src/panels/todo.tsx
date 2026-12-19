/**
 * The TODO tool window: the project's TODO/FIXME/HACK/XXX items, grouped by file.
 *
 * Ported from `src/features/todo`, reduced to the project scan: `search_start`
 * with the keyword regex `buildTodoQuery` builds (`src/platform/todo.ts`), its
 * matches filtered by the same comment-marker rules as `itemsFromMatches`. The
 * stripe button and its layout key stay the shell's own copy of the tool-window
 * list, so no other file changes to add this panel.
 *
 * Not ported yet, deliberately rather than faked: the Current File, Scope Based
 * and Changes tabs (each needs editor or VCS wiring this port has not built)
 * and the live rescans on file events. The panel scans on demand, with the
 * reference's default patterns and settings.
 */
import { cleanup, computed, effect, signal, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import { call, invoke, invokeStream } from "../platform/ipc";
import { openFile } from "../editor/EditorArea";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type LineMatch = { line: number; text: string; ranges: [number, number][]; textOffset: number };
type FileMatches = { path: string; relPath: string; matches: LineMatch[] };
type SearchSummary = { files: number; matches: number; limitHit: boolean; cancelled: boolean; elapsedMs: number };
type SearchEvent = { type: "file"; file: FileMatches } | { type: "done"; summary: SearchSummary };

interface TodoItem {
  path: string;
  relPath: string;
  /** 0-based line. */
  line: number;
  keyword: string;
  /** Comment preview beginning at the keyword. */
  text: string;
}

// The reference's DEFAULT_PATTERNS and DEFAULT_TODO_SETTINGS, colours included.
const KEYWORD_COLOR: Record<string, string> = {
  TODO: "text-info",
  FIXME: "text-danger",
  HACK: "text-warning",
  XXX: "text-warning",
};
const KEYWORDS = Object.keys(KEYWORD_COLOR);
const CASE_SENSITIVE = true;

/** The same settings as `buildTodoQuery` and `itemsFromMatches`, fixed to the defaults. */
const QUERY = {
  pattern: `(${KEYWORDS.map((k) => `\\b${k}\\b`).join("|")})`,
  isRegex: true,
  caseSensitive: CASE_SENSITIVE,
  wholeWord: false,
  include: [],
  exclude: [],
  scope: { kind: "project" },
  maxMatches: 0,
  skipLargeFiles: true,
};

// The reference's marker rules: a keyword counts only on a line that already
// reads as a comment, so `TODO` in code or a string does not show up.
const INLINE_MARKER = /(?:^|\s)(?:\/\/|\/\*|<!--|#|--|\{-|\(\*)/;
const LINE_START_MARKER = /^\s*(?:\*|;|%|"""|''')/;
// A long line the backend truncated doesn't start at the real line start, so
// neither rule can apply: any marker counts, a false positive rather than a miss.
const LENIENT_MARKER = /(\/\/|\/\*|<!--|#|--|\{-|\(\*|\*|;|%|"""|''')/;

function looksLikeComment(prefix: string, truncated: boolean): boolean {
  if (truncated) return LENIENT_MARKER.test(prefix);
  return INLINE_MARKER.test(prefix) || LINE_START_MARKER.test(prefix);
}

function cleanText(text: string): string {
  return text.replace(/\s*(\*\/|-->|-\}|\*\)|"""|''')\s*$/, "").replace(/\s+$/, "");
}

/** The reference's `itemsFromMatches`, one keyword expected per range. */
function itemsFromMatches(file: FileMatches): TodoItem[] {
  const out: TodoItem[] = [];
  for (const lm of file.matches) {
    for (const [start, end] of lm.ranges) {
      const matched = lm.text.slice(start, end);
      if (!KEYWORDS.includes(matched)) continue;
      if (!looksLikeComment(lm.text.slice(0, start), lm.textOffset > 0)) continue;
      out.push({
        path: file.path,
        relPath: file.relPath,
        line: lm.line,
        keyword: matched,
        text: cleanText(lm.text.slice(start)),
      });
    }
  }
  return out;
}

type FileTodos = { path: string; relPath: string; items: TodoItem[] };

const files = signal<readonly FileTodos[]>([]);
const scanning = signal(false);
const failure = signal("");
const scannedOnce = signal(false);

/** The request this panel may cancel; the backend keys cancellation by it. */
let request: number | null = null;
let requestSeq = 1;

async function scan() {
  if (scanning()) return;
  stop();
  files.set([]);
  failure.set("");
  scanning.set(true);
  scannedOnce.set(true);
  const id = requestSeq++;
  request = id;
  try {
    const result = await invokeStream<null>("search_start", { request: id, query: QUERY }, "onEvent", (event) => {
      if (request !== id) return;
      const e = event as SearchEvent;
      if (e.type !== "file") return;
      const items = itemsFromMatches(e.file);
      if (items.length) files.update((list) => [...list, { path: e.file.path, relPath: e.file.relPath, items }]);
    });
    if (result.status === "error") failure.set(result.error.message);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (request === id) request = null;
    scanning.set(false);
  }
}

function stop() {
  if (request === null) return;
  const id = request;
  request = null;
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
  scanning.set(false);
}

const total = computed(() => files().reduce((n, f) => n + f.items.length, 0));

function StatusLine() {
  const text = () => {
    if (scanning()) return "Scanning…";
    if (!scannedOnce()) return "";
    const one = total() === 1;
    return `${total()} TODO${one ? "" : "s"} in ${files().length} ${files().length === 1 ? "file" : "files"}`;
  };
  return <Text class="text-[11px] text-fg-secondary">{text()}</Text>;
}

type Row = { kind: "file"; file: FileTodos } | { kind: "item"; file: FileTodos; item: TodoItem; index: number };

/** Rows in display order: each file header followed by its items. */
const rows = computed(() => {
  const out: Row[] = [];
  for (const file of files()) {
    out.push({ kind: "file", file });
    file.items.forEach((item, index) => out.push({ kind: "item", file, item, index }));
  }
  return out;
});

function RowView(props: { row: Row }) {
  const { row } = props;
  if (row.kind === "file") {
    return (
      <View
        class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
        style={{ height: metrics.row }}
        onPress={() => void openFile(row.file.path)}
      >
        <Text class="text-[12px] font-medium text-fg truncate">{row.file.relPath}</Text>
        <Text class="text-[11px] text-fg-secondary">{String(row.file.items.length)}</Text>
      </View>
    );
  }
  const { item } = row;
  return (
    <View
      class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row, paddingLeft: 20 }}
      onPress={() => void openFile(item.path)}
    >
      <Text class="text-[11px] text-fg-secondary" style={{ width: 34 }}>
        {String(item.line + 1)}
      </Text>
      <Text
        class={`text-[12px] font-medium ${KEYWORD_COLOR[item.keyword] ?? "text-info"}`}
        style={{ fontFamily: "var(--font-mono)" }}
      >
        {item.text.slice(0, item.keyword.length)}
      </Text>
      <Text class="flex-1 text-[12px] text-fg truncate" style={{ fontFamily: "var(--font-mono)" }}>
        {item.text.slice(item.keyword.length)}
      </Text>
    </View>
  );
}

function EmptyTodo() {
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">
        {scannedOnce() ? "No TODOs in the project" : "Scan the project for TODOs"}
      </Text>
    </View>
  );
}

function TodoPanel() {
  // The scan is the panel's own, so an unopened panel costs nothing; the
  // running one dies with the panel.
  effect(() => cleanup(stop));
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button accessibilityLabel="Scan" onPress={() => void scan()} class="px-2 py-1 rounded-md bg-accent">
          <Text class="text-[11px] text-fg-on-accent">Scan</Text>
        </Button>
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
          row.kind === "file" ? `f:${row.file.path}` : `i:${row.item.path}:${row.item.line}:${row.index}`
        }
        empty={<EmptyTodo />}
        accessibilityLabel="TODOs"
      >
        {(row) => <RowView row={row()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "todo",
  render: () => <TodoPanel />,
};
