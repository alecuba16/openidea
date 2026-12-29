/**
 * The TODO tool window: the project's TODO/FIXME/HACK/XXX items, grouped by file.
 *
 * Ported from `src/features/todo`, with its two on-demand scopes: Project (the
 * default) and Current File, which scans only the open document through the
 * same `search_start` with a `{ kind: "files", paths: [path] }` scope, as the
 * reference's `todoSearchScope` builds it for the tab. Matches are filtered by
 * the same comment-marker rules as `itemsFromMatches`.
 *
 * Not ported yet, deliberately rather than faked: the Scope Based and Changes
 * tabs (each needs the custom-scope or VCS wiring this port has not built)
 * and the live rescans on file events. The panel scans on demand, with the
 * reference's default patterns and settings.
 */
import { cleanup, computed, effect, signal, Text, View } from "nsh";
import { Button, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { openDocument, openFile } from "../editor/EditorArea";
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
/** Which tab is shown; Project is the default, as in the reference. */
const scope = signal<"project" | "file">("project");

/** The request this panel may cancel; the backend keys cancellation by it. */
let request: number | null = null;
async function scan() {
  if (scanning()) return;
  const doc = openDocument();
  if (scope() === "file" && !doc) {
    // The reference's Current File tab with nothing open: no scope to scan.
    stop();
    files.set([]);
    scannedOnce.set(true);
    return;
  }
  stop();
  files.set([]);
  failure.set("");
  scanning.set(true);
  scannedOnce.set(true);
  const query = {
    ...QUERY,
    scope: scope() === "file" ? { kind: "files", paths: [doc!.path] } : QUERY.scope,
  };
  const id = nextRequestId();
  request = id;
  try {
    const result = await invokeStream<null>("search_start", { request: id, query }, "onEvent", (event) => {
      if (request !== id) return;
      const e = event as SearchEvent;
      if (e.type !== "file") return;
      const items = itemsFromMatches(e.file);
      if (items.length) files.update((list) => [...list, { path: e.file.path, relPath: e.file.relPath, items }]);
    });
    if (result.status === "error") {
      // A superseded scan's failure must not land on the live one, and its
      // finally must not clear the scanning state the new scan owns.
      if (request === id) failure.set(result.error.message);
      return;
    }
  } catch (e) {
    if (request === id) failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (request === id) {
      request = null;
      scanning.set(false);
    }
  }
}

/** Switches the tab, rescanning at once so the tab never shows the other scope's rows. */
async function switchScope(next: "project" | "file") {
  if (scope() === next) return;
  scope.set(next);
  // A running scan would make `scan` bail out and leave the old rows under the new tab.
  stop();
  await scan();
}

/** The files whose rows the user collapsed; the tree starts fully expanded. */
const collapsed = signal<ReadonlySet<string>>(new Set());
const expanded = computed(() =>
  files()
    .filter((f) => !collapsed().has(f.path))
    .map((f) => f.path),
);

/** The tree's selected row, owned here as the keyboard moves. */
const selected = signal<string | null>(null);

/** Collapses or expands every file group, as the reference's toolbar does. */
export function setAllCollapsed(value: boolean) {
  collapsed.set(value ? new Set(files().map((f) => f.path)) : new Set());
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

/** The tree's items: a file root per scanned file, its TODO items under it. */
const items = computed((): TreeItem[] =>
  files().map((file) => ({
    id: file.path,
    label: file.relPath,
    children: file.items.map((item, index) => ({
      id: `i:${file.path}:${item.line}:${index}`,
      label: item.text,
    })),
  })),
);

/** Every row's data by tree id: the file groups and the items under them. */
const byId = computed(() => {
  const rows = new Map<string, Row>();
  for (const file of files()) {
    rows.set(file.path, { kind: "file", file });
    file.items.forEach((item, index) =>
      rows.set(`i:${file.path}:${item.line}:${index}`, { kind: "item", file, item, index }),
    );
  }
  return rows;
});

/** Chevron for a file row: the Tree draws none on macOS, so the row draws its own. */
function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function RowView(props: { row: TreeEntry }) {
  const row = () => byId().get(props.row.id);
  return (
    <View class="flex-row items-center gap-2" style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}>
      <If when={props.row.folder}>
        <Chevron open={expanded().includes(props.row.id)} />
      </If>
      <If when={row()?.kind === "file"}>
        {() => {
          const r = row() as Extract<Row, { kind: "file" }>;
          return (
            <>
              <Text class="text-[12px] font-medium text-fg truncate">{props.row.label}</Text>
              <Text class="text-[11px] text-fg-secondary">{String(r.file.items.length)}</Text>
            </>
          );
        }}
      </If>
      <If when={row()?.kind === "item"}>
        {() => {
          const r = row() as Extract<Row, { kind: "item" }>;
          const item = r.item;
          return (
            <>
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
            </>
          );
        }}
      </If>
    </View>
  );
}

function EmptyTodo() {
  const text = () => {
    if (!scannedOnce()) return "Scan the project for TODOs";
    if (scope() === "file")
      return openDocument()
        ? `No TODOs in ${openDocument()!.path.split("/").pop() ?? openDocument()!.path}`
        : "No file is open";
    return "No TODOs in the project";
  };
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">{text()}</Text>
    </View>
  );
}

function TodoPanel() {
  // The scan is the panel's own, so an unopened panel costs nothing; the
  // running one dies with the panel.
  effect(() => cleanup(stop));
  const active = () => scope();
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button
          accessibilityLabel="Project"
          selected={active() === "project"}
          onPress={() => void switchScope("project")}
          class="px-2 py-1 rounded-md hover:bg-bg-hover selected:bg-bg-selected"
        >
          <Text class="text-[11px] text-fg">Project</Text>
        </Button>
        <Button
          accessibilityLabel="Current File"
          selected={active() === "file"}
          onPress={() => void switchScope("file")}
          class="px-2 py-1 rounded-md hover:bg-bg-hover selected:bg-bg-selected"
        >
          <Text class="text-[11px] text-fg">Current File</Text>
        </Button>
        <View class="flex-1" />
        {/* The reference's TODO actions, minus its filter menu (that popup is a
            surface this port has not built) and its prev/next occurrence buttons
            (no action registered for them). */}
        <Button
          accessibilityLabel="Expand All"
          disabled={files().length === 0}
          onPress={() => setAllCollapsed(false)}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Expand</Text>
        </Button>
        <Button
          accessibilityLabel="Collapse All"
          disabled={files().length === 0}
          onPress={() => setAllCollapsed(true)}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Collapse</Text>
        </Button>
        <Button accessibilityLabel="Scan" onPress={() => void scan()} class="px-2 py-1 rounded-md bg-accent">
          <Text class="text-[11px] text-fg-on-accent">Scan</Text>
        </Button>
        <StatusLine />
      </View>
      <If when={failure()} else={null}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      {/*
       * The tree is keyed by scope: a new one on tab switch builds fresh cells,
       * so the other tab's rows can never linger under this one's results.
       */}
      <Each of={[scope()]} key={(s) => s}>
        {() => (
          <Tree
            class="flex-1"
            items={items()}
            expanded={expanded()}
            selected={selected()}
            onSelectedChange={(e) => selected.set(e.selected)}
            onExpandedChange={(e) =>
              collapsed.set(
                new Set(
                  files()
                    .map((f) => f.path)
                    .filter((p) => !e.expanded.includes(p)),
                ),
              )
            }
            onItemPress={(e) => {
              if (e.clicks > 1) return;
              const r = byId().get(e.id);
              if (r) void openFile(r.kind === "file" ? r.file.path : r.item.path);
            }}
            accessibilityLabel="TODOs"
            itemClass="rounded-sm hover:bg-bg-tree-hover"
            renderItem={(row) => <RowView row={row} />}
            empty={<EmptyTodo />}
          />
        )}
      </Each>
    </View>
  );
}

export const panel: Panel = {
  id: "todo",
  render: () => <TodoPanel />,
};
