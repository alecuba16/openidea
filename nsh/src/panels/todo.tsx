/**
 * The TODO tool window: the project's TODO/FIXME/HACK/XXX items, grouped by file.
 *
 * Ported from `src/features/todo`, with its four tabs: Project (the
 * default) and Current File, which scans only the open document through the
 * same `search_start` with a `{ kind: "files", paths: [path] }` scope, as the
 * reference's `todoSearchScope` builds it for the tab; Scope Based over the
 * reference's builtin custom scopes; and Changes over the commit's changed
 * files, as the reference's `changedPathsOf` collects them. Matches are
 * filtered by the same comment-marker rules as `itemsFromMatches`.
 *
 * Not ported, deliberately rather than faked: the incremental per-file
 * refresh the reference does on save (its `rescanFiles` merges one file's
 * rows into the scan it already has); this port rescans the tab's whole
 * scope instead, with the same event and the same debounce.
 */
import { cleanup, computed, effect, signal, Text, View } from "nsh";
import { Button, Select, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent } from "../platform/ipc";
import { openDocument, openFile } from "../editor/EditorArea";
import { openDocuments } from "../editor/tabs";
import { metrics } from "../ui/metrics";
import { TabStrip, type HeaderTab } from "./panelTabs";
import type { Panel } from "./types";

type LineMatch = { line: number; text: string; ranges: [number, number][]; textOffset: number };
type FileMatches = { path: string; relPath: string; matches: LineMatch[] };
type SearchSummary = { files: number; matches: number; limitHit: boolean; cancelled: boolean; elapsedMs: number };
type SearchEvent = { type: "file"; file: FileMatches } | { type: "done"; summary: SearchSummary };

/** The wire's search scope, the shapes `search_start` takes. */
type SearchScope =
  | { kind: "project" }
  | { kind: "files"; paths: string[] }
  | { kind: "fileSet"; set: "production" | "test" }
  | { kind: "pattern"; pattern: string };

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
/** Which scope tab is shown; Project is the default, as in the reference. */
const scope = signal<TodoTab>("project");
/** The Scope Based tab's chosen scope, as the reference's `useTodoView` keeps it. */
const scopeChoice = signal<TodoScopeChoice>("projectFiles");
/** The Changes tab's file paths, from `vcs_status`; empty until it answers. */
const changedPaths = signal<readonly string[]>([]);

/** The tabs the reference's TODO header draws, in its order. */
const TODO_TABS: readonly HeaderTab[] = [
  { id: "project", label: "Project" },
  { id: "scope", label: "Scope Based" },
  { id: "changes", label: "Changes" },
];

/** The reference's builtin TODO scopes, the ones the wire's search can answer. */
const TODO_SCOPES: ReadonlyArray<{ value: TodoScopeChoice; title: string }> = [
  { value: "projectFiles", title: "Project Files" },
  { value: "productionFiles", title: "Project Production Files" },
  { value: "testFiles", title: "Project Test Files" },
  { value: "openFiles", title: "Open Files" },
];

/** The backend scope each builtin TODO scope scans, as the reference's `todoSearchScope` builds it. */
function scopeQuery(choice: TodoScopeChoice): SearchScope | null {
  switch (choice) {
    case "projectFiles":
      return { kind: "project" };
    case "productionFiles":
      return { kind: "fileSet", set: "production" };
    case "testFiles":
      return { kind: "fileSet", set: "test" };
    case "openFiles": {
      // The open documents of this shell's editor, as the reference's `openEditorPaths`.
      const paths = openDocuments()
        .filter((d: { page?: unknown; viewer?: unknown }) => !d.page && !d.viewer)
        .map((d: { path: string }) => d.path);
      return paths.length ? { kind: "files", paths } : null;
    }
  }
}

/** Sets the scope tab, as the reference's `setTab` does. */
export function setTodoTab(next: TodoTab) {
  if (scope() === next) return;
  scope.set(next);
  if (next !== "file") void scan();
}

/** For the driven tests: seeds the strip's tab without a backend. */
export const forTests = {
  setTodoTab: (next: TodoTab) => scope.set(next),
};

type TodoTab = "project" | "file" | "scope" | "changes";
type TodoScopeChoice = "projectFiles" | "productionFiles" | "testFiles" | "openFiles";

/** The request this panel may cancel; the backend keys cancellation by it. */
let request: number | null = null;

/*
 * The reference's live rescan (`store.ts:308-312`): `fsChanged` with a path
 * its `IGNORED` keeps re-scans, debounced as its `queueRefresh` does
 * (store.ts:248). Its 200-file cutoff between an incremental refresh and a
 * whole-project scan does not apply here: this port always rescans the tab's
 * own scope, so one path and a thousand take the same request.
 */
const IGNORED = /\/(\.git|node_modules|target|dist|build|\.idea|\.gradle|__pycache__)\//;

/** The paths a `fsChanged` event worth a rescan: the reference's filter over its three lists. */
export function rescanWorthyPaths(event: {
  created: readonly string[];
  modified: readonly string[];
  removed: readonly string[];
}): readonly string[] {
  const changed = [...event.created, ...event.modified].filter((p) => !IGNORED.test(p));
  const removed = event.removed.filter((p) => !IGNORED.test(p));
  return [...changed, ...removed];
}

let rescanTimer: ReturnType<typeof setTimeout> | null = null;
function onFsChanged(event: unknown) {
  if (!rescanWorthyPaths(event as { created: string[]; modified: string[]; removed: string[] }).length) return;
  if (rescanTimer !== null) clearTimeout(rescanTimer);
  rescanTimer = setTimeout(() => {
    rescanTimer = null;
    // A scan still running belongs to an older tree state; the newest wins.
    stop();
    void scan();
  }, 600);
}

async function scan() {
  if (scanning()) return;
  const doc = openDocument();
  const tab = scope();
  if (tab === "file" && !doc) {
    // The reference's Current File tab with nothing open: no scope to scan.
    stop();
    files.set([]);
    scannedOnce.set(true);
    return;
  }
  // The Scope Based tab scans its chosen scope; the Changes tab the changed
  // files of the active changelist.
  const wireScope: SearchScope | null =
    tab === "file" ? { kind: "files", paths: [doc!.path] } : tab === "scope" ? scopeQuery(scopeChoice()) : null;
  const paths = tab === "changes" ? await changedPathsOf() : null;
  if (tab === "changes" && !paths?.length) {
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
    scope: paths ? { kind: "files", paths } : (wireScope ?? QUERY.scope),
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

/**
 * The changed files of the active changelist, as the reference's
 * `changedPaths` reduces `useLocalChanges`: `vcs_status` lists every change,
 * `vcs_changelists_load` the IDE's own lists (Git roots leave them to the
 * IDE). Unversioned and ignored files belong to no list, so they stay out.
 */
async function changedPathsOf(): Promise<readonly string[]> {
  type Status = { path: string; staged: string | null; unstaged: string | null };
  type Changelists = { lists: { id: string }[]; active: string; files: { [relPath: string]: string } };
  try {
    const status = await call(invoke<Status[]>("vcs_status"));
    let lists: Changelists | null = null;
    try {
      lists = await call(invoke<Changelists>("vcs_changelists_load"));
    } catch {
      lists = null;
    }
    // A root the backend leaves to the IDE: every listed file belongs to the
    // active list, the only one there is.
    const assigned = lists?.files ?? {};
    const activeId = lists?.active ?? null;
    const paths: string[] = [];
    for (const file of status) {
      // A change that is both staged and unstaged counts once, as `vcs_status`
      // reports it: one entry with both set.
      const memberOf = assigned[file.path];
      if (lists && memberOf !== undefined && memberOf !== activeId) continue;
      paths.push(file.path);
    }
    changedPaths.set(paths);
    return paths;
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    changedPaths.set([]);
    return [];
  }
}

/** Switches the tab, rescanning at once so the tab never shows the other scope's rows. */
async function switchScope(next: TodoTab) {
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
    if (scope() === "changes") return "No TODO items in changed files";
    if (scope() === "scope") return "No TODO items found in this scope";
    return "No TODOs in the project";
  };
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">{text()}</Text>
    </View>
  );
}

/**
 * The header's scope tab strip, as the reference's `TodoTabs`: Project, Scope
 * Based and Changes. (The reference's Current File and its per-commit review
 * tabs are left out: Current File was this port's own second toolbar button
 * before the strip, and a review tab needs the commit TODO commands this wire
 * has none of.)
 */
export function TodoTabs() {
  return (
    <TabStrip
      items={TODO_TABS}
      activeId={scope()}
      onSelect={(id) => void switchScope(id as TodoTab)}
      testID="todo-tabs"
      accessibilityLabel="TODO scope"
    />
  );
}

/**
 * The Scope Based tab's choice row, as the reference's `ScopeBar`: the
 * builtin scopes the wire can scan. The reference's custom scopes and its
 * Edit Scopes… button are left out: they need the custom-scope storage
 * (`useCustomScopeList`) no command on this wire answers.
 */
function ScopeBar() {
  return (
    <View class="flex-row items-center gap-2 px-2 py-1 border-b border-border">
      <Text class="text-[11px] text-fg-secondary">Scope:</Text>
      <Select
        items={TODO_SCOPES.map((s) => ({ value: s.value, title: s.title }))}
        value={scopeChoice()}
        onChange={(e) => {
          scopeChoice.set(e.value as TodoScopeChoice);
          void scan();
        }}
        accessibilityLabel="Scope"
        class="bg-bg-field border border-border rounded-md px-2 py-1"
      />
    </View>
  );
}

function TodoPanel() {
  // The scan is the panel's own, so an unopened panel costs nothing; the
  // running one dies with the panel.
  effect(() => {
    cleanup(stop);
    // Live rescans on external file changes, as the reference's index does
    // (`installTodoIndex`, store.ts:307-312). IndexState events say the project
    // index moved; its own scan is the file events this panel already reads.
    cleanup(onEvent("fsChanged", onFsChanged));
    cleanup(() => {
      if (rescanTimer !== null) clearTimeout(rescanTimer);
    });
  });
  const active = () => scope();
  return (
    <View class="flex-1">
      {scope() === "scope" ? <ScopeBar /> : null}
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        {/*
         * The reference keeps its scope switch in the header strip; its
         * Current File scope (this port's own second toolbar button before the
         * strip) stays a body button because the strip carries the reference's
         * three header tabs only.
         */}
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
  header: () => <TodoTabs />,
};
