/**
 * The Find tool window: Find in Files over the project.
 *
 * Ported from `src/features/search`, reduced to what the wire protocol supports
 * today. `search_start` streams `file` events as matches are found and ends with
 * `done`, over a `Channel<SearchEvent>`, so this panel uses the shell's shared
 * socket through `invokeStream` and cancels with `cancel_request` (the panel
 * allocates the `RequestId` itself, as the desktop app does).
 *
 * The search context filter is ported, the reference's funnel menu
 * (`Search Context`, `SEARCH_CONTEXTS` in `src/platform/search.ts`): its own
 * menu beside the mask, whose chosen entry rides the query's `context`, the
 * backend's own `SearchQuery.context` (`crates/ide-search/src/lib.rs`), so a
 * search can ask for matches only in comments or string literals, or outside
 * them. The mask's companions are ported in `findMasks.ts`: recent masks (the
 * reference keeps them in localStorage under
 * `openidea.search.fileMasks.v1`, reused here over nsh's `Storage`) offered
 * with the project mask suggestions (`index_file_extensions`, which this
 * panel's backend answers, `crates/ide-host/src/ops/nav.rs`), picked from a
 * menu at the mask's field and remembered when a search runs.
 *
 * Replace All goes through `replace_in_files` with `all_in_scope`, which
 * re-searches the scope on the backend and replaces every match in it, so the
 * panel sends no targets; the Preserve Case semantics stay the backend's.
 */
import { cleanup, effect, signal, computed, Clipboard, Text, View, type Signal } from "nsh";
import { Button, Checkbox, Input, Tooltip, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { openFile } from "../editor/EditorArea";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import { buildFindTree, type Node } from "./findTree";
import { TabStrip } from "./panelTabs";
import { createFindTabs, type FindQuery, type SearchSummary } from "./findTabs";
import {
  SEARCH_CONTEXTS,
  latestMask,
  loadRecentMasks,
  maskSuggestions,
  refreshProjectMasks,
  rememberMask,
  type SearchContextValue,
} from "./findMasks";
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
type SearchEvent = { type: "file"; file: FileMatches } | { type: "done"; summary: SearchSummary };
/** `replace_in_files` args, minus the channel; the query reuses the search's. */
type ReplaceArgs = {
  request: number;
  query: SearchQuery;
  replacement: string;
  preserveCase: boolean;
  targets: [];
  allInScope: true;
};

/** The search the wire runs, as `search_start` takes it (`includeExcluded` optional on it). */
type SearchQuery = FindQuery & {
  include: string[];
  exclude: [];
  maxMatches: number;
  skipLargeFiles: boolean;
  includeExcluded?: boolean;
  /** The backend's context filter, `SearchQuery.context`; absent = anywhere. */
  context?: SearchContextValue;
};

const pattern = signal("");
const caseSensitive = signal(false);
const wholeWord = signal(false);
const isRegex = signal(false);
/* The mask, as the reference's FindOptions hold it: off until the checkbox
   turns it on, the text free while it is off. */
const maskEnabled = signal(false);
const mask = signal("");
/* Also search what the ignore rules leave out, the reference's `includeExcluded`. */
const includeExcluded = signal(false);
/* The context filter, the reference's `FindOptions.context` ("any" = anywhere). */
const searchContext = signal<SearchContextValue>("any");
const failure = signal("");
const replaceMode = signal(false);
const replacement = signal("");
const preserveCase = signal(false);
const replaceRunning = signal(false);
const replaceProgress = signal<ReplaceProgress | null>(null);
const replaceResult = signal("");

/** The window's searches, one tab each: the strip reads this, the body the active one. */
const tabs = createFindTabs();

/** Monotonic tab ids, as the reference's `nextTab`. */
let nextTabId = 1;

/** The request this panel may cancel; the backend keys cancellation by it. */
let request: number | null = null;

/** The result tree of the active tab, as the reference's `findTree.ts` builds it. */
const roots = computed(() => buildFindTree(tabs.activeTab()?.files ?? []));

/** Every node by key, for the row renderer. */
const byId = computed(() => {
  const map = new Map<string, Node>();
  for (const root of roots()) {
    map.set(root.key, root);
    for (const child of root.children) map.set(child.key, child);
  }
  return map;
});

/** The file roots the user collapsed in the active tab; every file starts open, as the reference's does. */
const collapsed = computed(() => tabs.activeTab()?.collapsed ?? new Set<string>());
const expanded = computed(() =>
  roots()
    .filter((n) => !collapsed().has(n.key))
    .map((n) => n.key),
);

/** The tree's selected row in the active tab, owned here as the keyboard moves. */
const selected = computed(() => tabs.activeTab()?.selected ?? null);

/** The tree's items, nested as the builder's nodes are. */
const items = computed((): TreeItem[] =>
  roots().map((file) => ({
    id: file.key,
    label: file.dir ? `${file.dir}/${file.name}` : file.name,
    children: file.children.map((m): TreeItem => ({
      id: m.key,
      label: m.kind === "match" ? m.text : m.key,
    })),
  })),
);

/** Splits a trimmed match line around its match ranges, so the matched text can be emphasised. */
function segments(text: string, ranges: Array<[number, number]>): { text: string; hit: boolean }[] {
  const parts: { text: string; hit: boolean }[] = [];
  let at = 0;
  for (const [start, end] of [...ranges].sort((a, b) => a[0] - b[0])) {
    if (start > at) parts.push({ text: text.slice(at, start), hit: false });
    parts.push({ text: text.slice(start, end), hit: true });
    at = end;
  }
  if (at < text.length) parts.push({ text: text.slice(at), hit: false });
  return parts;
}

/** The query's `include`, the reference's `buildQuery` mask line. */
export function maskInclude(o: { maskEnabled: boolean; mask: string }): string[] {
  return o.maskEnabled && o.mask.trim() ? [o.mask.trim()] : [];
}

/** The search the panel sends, shared by Find and Replace All. */
function searchQuery(): SearchQuery {
  return {
    pattern: pattern(),
    isRegex: isRegex(),
    caseSensitive: caseSensitive(),
    wholeWord: wholeWord(),
    scope: { kind: "project" },
    include: maskInclude({ maskEnabled: maskEnabled(), mask: mask() }),
    exclude: [],
    maxMatches: 0,
    skipLargeFiles: true,
    /* The wire's optional fields, as the reference's buildQuery adds them only on. */
    ...(includeExcluded() ? { includeExcluded: true } : {}),
    ...(searchContext() !== "any" ? { context: searchContext() } : {}),
  };
}

function stop() {
  if (request === null) return;
  const id = request;
  request = null;
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
  const active = tabs.activeTab();
  if (active) tabs.patchTab(active.id, { running: false });
}

async function search() {
  const query = pattern();
  if (!query.trim()) {
    /* An empty pattern searches nothing, as before; the open tabs stay. */
    return;
  }
  stop();
  failure.set("");
  /* The mask was used, so the reference's `rememberMask` keeps it first. */
  if (maskEnabled()) await rememberMask(mask());
  const id = nextTabId++;
  const runningTab = {
    files: [],
    summary: null,
    running: true,
    failure: "",
    collapsed: new Set<string>(),
    selected: null,
  };
  /* The tab exists before its first event, as the reference's does, so the
     events of a fast search land on a tab that is there. */
  tabs.openTab(id, runningTab, searchQuery());
  const requestId = nextRequestId();
  request = requestId;
  try {
    const result = await invokeStream<null>(
      "search_start",
      {
        request: requestId,
        query: searchQuery(),
      },
      "onEvent",
      (event) => {
        if (request !== requestId) return;
        const e = event as SearchEvent;
        if (e.type === "file") {
          const tab = tabs.state().tabs.find((t) => t.id === id);
          if (tab) tabs.patchTab(id, { files: [...tab.files, e.file] });
        } else if (e.type === "done") {
          tabs.patchTab(id, { summary: e.summary, running: false });
          if (request === requestId) request = null;
        }
      },
    );
    if (result.status === "error") {
      // A superseded run's failure must not land on the live one.
      if (request !== requestId) return;
      failure.set(result.error.message);
      tabs.patchTab(id, { running: false, failure: result.error.message });
    }
  } catch (e) {
    if (request === requestId) request = null;
    failure.set(e instanceof Error ? e.message : String(e));
    tabs.patchTab(id, { running: false, failure: e instanceof Error ? e.message : String(e) });
  } finally {
    if (request === requestId) request = null;
  }
}

async function replaceAll() {
  if (!pattern().trim() || replaceRunning()) return;
  stop();
  failure.set("");
  replaceResult.set("");
  if (maskEnabled()) await rememberMask(mask());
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
  const tab = () => tabs.activeTab();
  const text = () => {
    if (replaceRunning()) {
      const p = replaceProgress();
      return p ? replaceProgressLabel(p) : "Replacing…";
    }
    if (replaceResult()) return replaceResult();
    if (tab()?.running) return "Searching…";
    const s = tab()?.summary;
    if (!s) return "";
    if (s.cancelled) return "Cancelled";
    const files = s.files === 1 ? "1 file" : `${s.files} files`;
    const matches = s.matches === 1 ? "1 match" : `${s.matches} matches`;
    return `${matches} in ${files}${s.limitHit ? " (limit reached)" : ""}`;
  };
  return <Text class="text-[11px] text-fg-secondary">{text()}</Text>;
}

/** The mask menu: recent masks first, then the project's file types, as the reference's `maskItems`. */
function showMaskMenu(at: { x: number; y: number }) {
  const items = maskSuggestions().map((m): ContextMenuItem<string> => ({ value: m, label: m, checked: m === mask() }));
  if (!items.length) return;
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    mask.set(picked);
    maskEnabled.set(true);
  });
}

/** The context filter's own menu, the reference's `contextItems` over `SEARCH_CONTEXTS`. */
function showSearchContextMenu(at: { x: number; y: number }) {
  const items = SEARCH_CONTEXTS.map((c): ContextMenuItem<SearchContextValue> => ({
    value: c.value,
    label: c.label,
    checked: c.value === searchContext(),
  }));
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked !== null) searchContext.set(picked);
  });
}

/*
 * The reference's result-row menu (Exclude / Include, Replace Selected, Export
 * to Text File) needs the marks, replace mode and export this port has not
 * built, so its rows keep only what the panel can genuinely do.
 */
function showResultMenu(node: Node, at: { x: number; y: number }) {
  const items: Array<ContextMenuItem<"jump" | "copy-path" | "copy-line">> = [
    { value: "jump", label: "Jump to Source" },
    { kind: "separator" },
    { value: "copy-path", label: "Copy Path" },
    { value: "copy-line", label: "Copy Line Text", disabled: node.kind !== "match" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "jump") void openFile(node.path);
    else if (picked === "copy-path") void Clipboard.writeText(node.path);
    else if (picked === "copy-line" && node.kind === "match") void Clipboard.writeText(node.text);
  });
}

/** Chevron for a file row: the Tree draws none on macOS, so the row draws its own. */
function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function ResultRow(props: { row: TreeEntry }) {
  const node = () => byId().get(props.row.id);
  return (
    <View
      class="flex-row items-center gap-2"
      style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}
      onContextMenu={(e) => {
        const n = node();
        if (n) showResultMenu(n, e.pagePosition);
      }}
    >
      <If when={props.row.folder}>
        <Chevron open={expanded().includes(props.row.id)} />
      </If>
      <If when={node()?.kind === "file"}>
        {() => {
          const file = node() as Extract<Node, { kind: "file" }>;
          return (
            <>
              <Text class="text-[12px] font-medium text-fg truncate">{props.row.label}</Text>
              <Text class="text-[11px] text-fg-secondary">{String(file.count)}</Text>
            </>
          );
        }}
      </If>
      <If when={node()?.kind === "match"}>
        {() => {
          const match = node() as Extract<Node, { kind: "match" }>;
          return (
            <>
              <Text class="text-[11px] text-fg-secondary" style={{ width: 34 }}>
                {String(match.line + 1)}
              </Text>
              <View class="flex-row items-center">
                <ForSegments text={match.text} ranges={match.ranges} />
              </View>
            </>
          );
        }}
      </If>
    </View>
  );
}

/** The line with its matched spans in the accent ink. */
function ForSegments(props: { text: string; ranges: Array<[number, number]> }) {
  return (
    <>
      <Each of={segments(props.text, props.ranges)} key={(part) => `${part.text}:${part.hit}`}>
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

/** The header's search strip, as the reference's Find tabs: one per search. */
function FindTabs() {
  // The gate and the items are read inside JSX: a component body runs once, so
  // an early return while no search exists would keep the strip out for good.
  return (
    <If when={tabs.state().tabs.length > 0} else={null}>
      <TabStrip
        testID="find-tabs"
        accessibilityLabel="Find searches"
        items={tabs.state().tabs.map((t) => ({ id: String(t.id), label: t.title, pinned: t.pinned }))}
        activeId={tabs.state().active === null ? null : String(tabs.state().active)}
        onSelect={(id) => tabs.selectTab(Number(id))}
        onClose={(id) => tabs.closeTab(Number(id))}
        onTogglePin={(id) => {
          const t = tabs.state().tabs.find((x) => x.id === Number(id));
          if (t) tabs.pinTab(t.id, !t.pinned);
        }}
      />
    </If>
  );
}

function FindPanel() {
  // The pattern field is the panel's own; a search never starts on its own, so
  // an empty project costs nothing until the user types.
  effect(() => {
    cleanup(stop);
  });
  // The mask's companions: the stored history once, the project's file types
  // when the index has them.
  effect(() => {
    loadRecentMasks();
    void refreshProjectMasks();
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
        <View class="flex-row items-center gap-1">
          {/* The box needs its own size, as the dialogs' checkboxes do. */}
          <Checkbox
            checked={maskEnabled()}
            class="h-4 w-4"
            accessibilityLabel="File mask"
            onChange={(e: { checked: boolean }) => {
              const on = e.checked;
              maskEnabled.set(on);
              /* Enabling the mask with none set fills the latest one, as the reference's `enableMask`. */
              if (on && !mask().trim() && latestMask()) mask.set(latestMask()!);
            }}
          />
          <Input
            value={mask()}
            placeholder="File mask"
            onChange={(e) => {
              /* Typing a mask implies the checkbox, as the reference's input does. */
              mask.set(e.value);
              maskEnabled.set(true);
            }}
            onSubmit={() => void search()}
            onBlur={() => {
              /* A committed mask is remembered on blur, as the reference's input. */
              if (maskEnabled()) void rememberMask(mask());
            }}
            class="w-32 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg disabled:opacity-50"
            disabled={!maskEnabled()}
          />
          <View
            role="button"
            accessibilityLabel="Recent file masks"
            tooltip={
              <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
                <Text class="text-[11px] text-fg-secondary">Recent file masks</Text>
              </Tooltip>
            }
            onPress={(e: { pagePosition: { x: number; y: number } }) => void showMaskMenu(e.pagePosition)}
            class="px-1 rounded-md hover:bg-bg-hover"
          >
            <Text class="text-[11px] text-fg-secondary">▾</Text>
          </View>
        </View>
        <View
          role="button"
          accessibilityLabel="Search Context"
          accessibilityState={{ selected: searchContext() !== "any" }}
          tooltip={
            <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
              <Text class="text-[11px] text-fg-secondary">Search Context</Text>
            </Tooltip>
          }
          onPress={(e: { pagePosition: { x: number; y: number } }) => showSearchContextMenu(e.pagePosition)}
          class="px-2 rounded-md hover:bg-bg-hover selected:bg-bg-selected"
          style={{ height: 20 }}
        >
          <Text class={searchContext() === "any" ? "text-[11px] text-fg-secondary" : "text-[11px] text-accent"}>
            {SEARCH_CONTEXTS.find((c) => c.value === searchContext())?.label ?? "Anywhere"}
          </Text>
        </View>
        <View class="flex-row items-center gap-1">
          <Checkbox
            checked={includeExcluded()}
            class="h-4 w-4"
            accessibilityLabel="Include ignored files"
            onChange={(e: { checked: boolean }) => includeExcluded.set(e.checked)}
          />
          <Text class="text-[11px] text-fg-secondary">Include ignored files</Text>
        </View>
        <View class="flex-1" />
        <StatusLine />
      </View>
      <If when={failure()} else={null}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <Tree
        class="flex-1"
        items={items()}
        expanded={expanded()}
        selected={selected()}
        onSelectedChange={(e) => patchActive({ selected: e.selected })}
        onExpandedChange={(e) =>
          patchActive({
            collapsed: new Set(
              roots()
                .map((n) => n.key)
                .filter((k) => !e.expanded.includes(k)),
            ),
          })
        }
        onItemPress={(e) => {
          if (e.clicks > 1) return;
          const node = byId().get(e.id);
          if (node) void openFile(node.path);
        }}
        accessibilityLabel="Find results"
        itemClass="rounded-sm hover:bg-bg-tree-hover"
        renderItem={(row) => <ResultRow row={row} />}
        empty={<EmptyFind />}
      />
    </View>
  );
}

/** Patches the active tab's view state, as the keyboard and the tree move it. */
function patchActive(patch: { collapsed?: ReadonlySet<string>; selected?: string | null }) {
  const tab = tabs.activeTab();
  if (tab) tabs.patchTab(tab.id, patch);
}

/** Whether the active tab's search is running, the Replace All gate. */
const running = computed(() => !!tabs.activeTab()?.running);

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
  header: () => <FindTabs />,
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

/** Seeds one search tab without a backend, for the header strip's own tests. */
export const forTests = {
  seedSearch: (text: string) => {
    const query: FindQuery = {
      pattern: text,
      isRegex: false,
      caseSensitive: false,
      wholeWord: false,
      scope: { kind: "project" },
    };
    tabs.openTab(
      nextTabId++,
      { files: [], summary: null, running: false, failure: "", collapsed: new Set(), selected: null },
      query,
    );
  },
};
