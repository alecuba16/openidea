/**
 * The Endpoints tool window: send HTTP requests and read their responses,
 * over the same `.http` grammar the HTTP Client editor uses.
 *
 * The wire (`crates/ide-host/src/ops/http.rs` plus `web_server/commands.rs`,
 * which registers two more) carries requests as text, not files: there is no
 * `http_list_files` or endpoint listing command on it (the `http` domain names
 * its commands at `crates/ide-host/src/ops/http.rs:830-848`, none lists
 * endpoints), so the tree's file level is built the way the GraphQL panel
 * builds its list (the reference's fallback module is the project name):
 * `find_files(".http")` finds the files, `fs_read_text` reads each and
 * `http_requests` parses it into blocks. Framework endpoint rows
 * (`searchEndpoints`, `src/workbench/contributions`) are a desktop-contribution
 * API, so the request level comes from the `.http` files only. The search is
 * the reference's own client-side filter over rows it has already fetched
 * (`filterEndpoints`, `src/features/http-client/endpointsWindow/model.ts:51-58:
 * every whitespace-separated word against method, path, target and handler),
 * so it filters this tree's already-fetched requests the same way. Request
 * text can also be typed here directly, and `http_requests` parses it into
 * blocks as the reference's gutter does.
 *
 * Ported: the request tree (module > file > request), writing request text,
 * parsing it into request blocks, picking one, the search filter over the
 * fetched requests ("Search endpoints", the reference's own client-side
 * `filterEndpoints`), the Show Details toggle over the request editor and
 * response pane (the reference's `viewState.ts` `details` option, default on),
 * environments from `http_environments`, sending with `http_execute` and
 * cancelling with `cancel_request`, the response (status, headers, body,
 * timing, size) and its error states, history (`http_history`, replay,
 * `http_history_clear`) and the file's environments. Not ported, deliberately
 * rather than faked: framework endpoint rows (`searchEndpoints` is a
 * desktop-contribution API, so no endpoint rows exist here to search), the
 * Module / Type / Framework filter menus (they only have entries when
 * framework providers report), per-variable navigation (`http_variable_definitions`
 * needs an editor surface), `run` expansion (`http_run_steps`), cURL
 * conversion (`http_curl`), environment file management
 * (`http_environment_file`), script results and redirects.
 */
import { computed, effect, signal, Text, View } from "nsh";
import { Button, Input, Select, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, nextRequestId, onEvent } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import { projectRoot } from "./project";
import type { Panel } from "./types";

/** One request of the text, as `http_requests` parses it (bindings.ts). */
export type RequestBlock = {
  index: number;
  name: string | null;
  method: string;
  url: string;
  line: number;
};

/** `http_execute`'s answer, the fields this panel reads (bindings.ts). */
type HttpExchange = {
  entry: { id: string; method: string; url: string; status: number | null; error: string | null };
  request: { method: string; url: string };
  response: {
    status: number;
    statusText: string;
    headers: [string, string][];
    body: string | null;
    size: number | null;
    ttfbMs: number | null;
    totalMs: number | null;
    truncated: boolean;
  } | null;
};

/** One saved exchange, as `http_history` lists it (bindings.ts). */
type HistoryItem = { id: string; method: string; url: string; status: number | null; error: string | null };

const text = signal("GET https://example.com/\n");
const blocks = signal<readonly RequestBlock[]>([]);
const selectedIndex = signal(-1);
const environments = signal<readonly string[]>([]);
const env = signal("");
const exchange = signal<HttpExchange | null>(null);
const history = signal<readonly HistoryItem[]>([]);
const sending = signal(false);
const failure = signal("");
const search = signal("");
/** The reference's `details` option (`viewState.ts:19`, default on): whether the request editor and response pane draw. */
const details = signal(true);

/** One project `.http` file with its parsed request blocks, as the tree nests it. */
export type HttpFile = { path: string; relPath: string; blocks: readonly RequestBlock[] };
const files = signal<readonly HttpFile[]>([]);

/**
 * The blocks whose method, url or name matches every whitespace-separated word
 * of `query`, the reference's own client-side `filterEndpoints`
 * (`src/features/http-client/endpointsWindow/model.ts:51-58`) with the
 * endpoint's method, path, target and handler standing for a request's method,
 * url and name.
 */
export function filterBlocks(list: readonly RequestBlock[], query: string): RequestBlock[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [...list];
  return list.filter((b) => {
    const label = b.name ?? `${b.method} ${b.url}`;
    const haystack = `${b.method} ${b.url} ${label}`.toLowerCase();
    return words.every((w) => haystack.includes(w));
  });
}

/**
 * The tree, as the reference's Endpoints window nests it: one module node
 * (the project name, its fallback when no framework modules report), a file
 * node per `.http` file, a request node per parsed block. Every node starts
 * expanded, as the reference's empty collapsed set has it.
 */
export function buildEndpointTree(files: readonly HttpFile[], project: string | null): TreeItem[] {
  if (files.length === 0) return [];
  const name = project ? (project.split("/").filter(Boolean).pop() ?? project) : "Project";
  return [
    {
      id: "module:project",
      label: name,
      children: files.map((f) => ({
        id: `file:${f.relPath}`,
        label: f.relPath.split("/").pop() ?? f.relPath,
        children: f.blocks.map((b) => ({
          id: `req:${f.relPath}:${String(b.index)}`,
          label: b.name ?? `${b.method} ${b.url}`,
        })),
      })),
    },
  ];
}

/** The files the search keeps, a file holding only its matching requests, as the reference's tree redraws filtered. */
const visibleFiles = computed(() => {
  const query = search().trim();
  if (!query) return files();
  return files()
    .map((f) => ({ ...f, blocks: filterBlocks(f.blocks, query) }))
    .filter((f) => f.blocks.length > 0);
});

const treeItems = computed(() => buildEndpointTree(visibleFiles(), projectRoot()));
/** The collapsed nodes; a node not in it is expanded, as the reference's `collapsed` set. */
const collapsedIds = signal<ReadonlySet<string>>(new Set());
const expandedIds = computed(() => [...collectIds(treeItems())].filter((id) => !collapsedIds().has(id)));

function collectIds(items: readonly TreeItem[]): Set<string> {
  const out = new Set<string>();
  for (const item of items) {
    out.add(item.id);
    for (const child of item.children ?? []) out.add(child.id);
  }
  return out;
}

/** Loads the project's `.http` files and their request blocks for the tree. */
async function discoverFiles() {
  const root = projectRoot();
  if (!root) return;
  try {
    const hits = await call(invoke<{ path: string; relPath: string }[]>("find_files", { query: ".http", limit: 200 }));
    const seen = new Set<string>();
    const out: HttpFile[] = [];
    for (const hit of hits.sort((a, b) => a.relPath.localeCompare(b.relPath))) {
      if (seen.has(hit.relPath)) continue;
      seen.add(hit.relPath);
      try {
        const content = await call(invoke<string>("fs_read_text", { path: hit.path }));
        const parsed = await call(invoke<RequestBlock[]>("http_requests", { text: content }));
        out.push({ path: hit.path, relPath: hit.relPath, blocks: parsed });
      } catch {
        // A file that cannot be read or parsed is skipped, not faked.
      }
    }
    files.set(out);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Puts a tree request into the editor, as the reference opens its source. */
async function openTreeRequest(id: string) {
  const match = /^req:(.+):(\d+)$/.exec(id);
  if (!match) return;
  const file = files().find((f) => f.relPath === match[1]);
  if (!file) return;
  try {
    const content = await call(invoke<string>("fs_read_text", { path: file.path }));
    text.set(content);
    await parse();
    selectedIndex.set(Number(match[2]));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** The request this panel may cancel; the backend keys cancellation by it. */
let request: number | null = null;
async function parse() {
  const result = await call(invoke<RequestBlock[]>("http_requests", { text: text() }));
  blocks.set(result);
  if (result.length === 0) selectedIndex.set(-1);
  else if (selectedIndex() < 0 || selectedIndex() >= result.length) selectedIndex.set(0);
}

async function loadEnvironments() {
  const result = await call(invoke<string[]>("http_environments", { path: null }));
  environments.set(result);
  if (!result.includes(env())) env.set(result[0] ?? "");
}

async function loadHistory() {
  history.set(await call(invoke<HistoryItem[]>("http_history")));
}

/** Where the selected request runs from; picking the row before writing text is a request of its own. */
function effectiveIndex(): number {
  return selectedIndex() >= 0 ? selectedIndex() : 0;
}

async function send() {
  if (sending()) return;
  if (blocks().length === 0) {
    failure.set("No request in the editor; write one first (GET https://…)");
    return;
  }
  if (request !== null) void invoke<null>("cancel_request", { id: request });
  const id = nextRequestId();
  request = id;
  sending.set(true);
  failure.set("");
  // `http_execute` takes no streaming argument; a plain `invoke` carries the
  // `RequestId`, so cancellation goes through `cancel_request` like any other.
  try {
    const result = await invoke<HttpExchange>("http_execute", {
      request: id,
      path: null,
      text: text(),
      index: effectiveIndex(),
      env: env() || null,
      env_path: null,
      overrides: [],
    });
    if (result.status === "error") {
      if (!cancelled(result.error.kind)) failure.set(result.error.message);
      exchange.set(null);
    } else {
      exchange.set(result.data);
    }
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (request === id) request = null;
    // Only the request that owns the flag may clear it: a Stop then Send
    // leaves the first one's finally running after the second started.
    if (request === null) sending.set(false);
    void loadHistory();
  }
}

/** The wire's own name for a cancelled request (`IdeError.kind`). */
function cancelled(kind: string): boolean {
  return kind === "cancelled" || kind === "Cancelled";
}

async function stop() {
  if (request === null) return;
  await invoke<null>("cancel_request", { id: request });
  request = null;
  sending.set(false);
}

async function replay(id: string) {
  try {
    exchange.set(await call(invoke<HttpExchange>("http_history_get", { id })));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

async function clearHistory() {
  try {
    await call(invoke<null>("http_history_clear"));
    history.set([]);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Status line of the shown exchange; `ok` colours it. */
function responseStatus(): { text: string; ok: boolean } {
  const e = exchange();
  if (!e) return { text: "", ok: true };
  const r = e.response;
  return r
    ? { text: `${String(r.status)} ${r.statusText}`.trim(), ok: true }
    : { text: e.entry.error ? "Request failed" : "No response", ok: false };
}

function requestLine(): string {
  const e = exchange();
  return e ? `${e.request.method} ${e.request.url}` : "";
}

function bytes(size: number | null): string {
  if (size === null) return "";
  return size >= 1024 ? `${(size / 1024).toFixed(1)} KB` : `${String(size)} B`;
}

function responseMeta(): string {
  const r = exchange()?.response;
  if (!r) return "";
  return `${bytes(r.size)}${r.truncated ? " (truncated)" : ""}${
    r.ttfbMs !== null ? ` · first byte ${String(r.ttfbMs)} ms` : ""
  }${r.totalMs !== null ? ` · total ${String(r.totalMs)} ms` : ""}`;
}

function responseHeaders(): string {
  const r = exchange()?.response;
  return r ? r.headers.map(([name, value]) => `${name}: ${value}`).join("  ") : "";
}

function responseBody(): string {
  return exchange()?.response?.body ?? "";
}

/** Reads `exchange` only inside JSX expressions: a signal read in the body of a
 * component runs once, so the pane would never appear after the first render. */
function ResponseView() {
  return (
    <If when={exchange()} else={null}>
      <View class="flex-1 border-t border-border px-2 py-1" accessibilityLabel="HTTP response">
        <View class="flex-row items-center gap-2" style={{ height: metrics.row }}>
          {/* Response status: fs-small 12px mono (HttpClient.module.css:96-100);
               the request line beside it is fs-small mono fg-muted
               (HttpClient.module.css:150-157). */}
          <Text
            class={responseStatus().ok ? "text-[12px] font-medium text-accent" : "text-[12px] font-medium text-danger"}
            style={{ fontFamily: "var(--font-mono)" }}
          >
            {responseStatus().text}
          </Text>
          <Text class="flex-1 truncate text-[12px] text-fg-secondary" style={{ fontFamily: "var(--font-mono)" }}>
            {requestLine()}
          </Text>
        </View>
        <If when={!!exchange()?.response} else={null}>
          <View class="flex-1">
            {/* Response meta and headers: fs-small 12px fg-secondary
                 (HttpClient.module.css:142-148). */}
            <View class="flex-row items-center gap-2" style={{ height: metrics.row }}>
              <Text class="flex-1 truncate text-[12px] text-fg-secondary">{responseMeta()}</Text>
            </View>
            <View class="flex-row items-center gap-2" style={{ height: metrics.row }}>
              <Text class="flex-1 truncate text-[12px] text-fg-secondary">{responseHeaders()}</Text>
            </View>
            {/* The body: the request pane's fs-code 13px mono
                 (EndpointsView.module.css:184-190). */}
            <Text class="flex-1 text-[13px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
              {responseBody()}
            </Text>
          </View>
        </If>
      </View>
    </If>
  );
}

function HistoryRow(props: { item: HistoryItem }) {
  return (
    <View
      class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row, paddingLeft: 8 }}
      onPress={() => void replay(props.item.id)}
    >
      {/* History rows: the base fs-ui 13px with fs-small 12px mono status
           (HttpClient.module.css:75-99; `font: inherit` from --fs-ui). */}
      <Text
        class={props.item.error || props.item.status === null ? "text-[12px] text-danger" : "text-[12px] text-accent"}
        style={{ width: 34, fontFamily: "var(--font-mono)" }}
      >
        {props.item.status === null ? "err" : String(props.item.status)}
      </Text>
      <Text class="flex-1 text-[13px] text-fg truncate">{`${props.item.method} ${props.item.url}`}</Text>
    </View>
  );
}

/** The row of the request tree: a module or file node with its count, or a request. */
function TreeRow(props: { row: TreeEntry }) {
  const kind = () => props.row.id.split(":")[0];
  const count = () => {
    if (kind() === "module") return files().length;
    if (kind() === "file") return files().find((f) => `file:${f.relPath}` === props.row.id)?.blocks.length ?? 0;
    return null;
  };
  return (
    <View class="flex-row items-center gap-2" style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}>
      <If when={props.row.folder}>
        <Text class={"text-[10px] text-fg-icon" + (expandedIds().includes(props.row.id) ? " rotate-90" : "")}>›</Text>
      </If>
      {/* Group rows: fs-ui 13px label, fs-small 12px fg-subtle count
           (EndpointsView.module.css:101-113; global.css:90 base). */}
      <Text class="flex-1 text-[13px] text-fg truncate">{props.row.label}</Text>
      <If when={count() !== null}>
        <Text class="text-[12px] text-fg-subtle">{String(count())}</Text>
      </If>
    </View>
  );
}

function EndpointsPanel() {
  effect(() => {
    void parse();
  });
  effect(() => {
    void discoverFiles();
    void loadEnvironments();
    void loadHistory();
    return () => {
      if (request !== null) void invoke<null>("cancel_request", { id: request });
    };
  });
  effect(() => onEvent("httpEnvironmentChanged", () => void loadEnvironments()));
  return (
    <View class="flex-1">
      <If when={details()}>
        <View class="gap-2 px-2 py-1">
          <Input
            value={text()}
            multiline
            placeholder="GET https://example.com/"
            onChange={(e) => text.set(e.value)}
            accessibilityLabel="HTTP request text"
            class="bg-bg-field border border-border rounded-md px-2 py-1 text-[13px] text-fg"
            style={{ height: 88, fontFamily: "var(--font-mono)" }}
          />
          <View class="flex-row items-center gap-2" style={{ height: metrics.row }}>
            <Select
              items={blocks().map((b) => ({ title: `${b.method} ${b.name ?? b.url}`, value: String(b.index) }))}
              value={selectedIndex() >= 0 ? String(selectedIndex()) : ""}
              placeholder="Request"
              onChange={(e) => selectedIndex.set(Number(e.value))}
              disabled={blocks().length === 0}
              class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1"
            />
            <If when={environments().length > 0} else={null}>
              <Select
                items={environments().map((name) => ({ title: name, value: name }))}
                value={env()}
                placeholder="Environment"
                onChange={(e) => env.set(String(e.value))}
                class="bg-bg-field border border-border rounded-md px-2 py-1"
                style={{ width: 120 }}
              />
            </If>
            <If
              when={!sending()}
              else={
                <Button
                  accessibilityLabel="Cancel request"
                  onPress={() => void stop()}
                  class="rounded-md bg-bg-control px-3 py-1"
                >
                  <Text class="text-[12px] text-danger">Stop</Text>
                </Button>
              }
            >
              <Button
                accessibilityLabel="Send request"
                onPress={() => void send()}
                class="rounded-md bg-accent px-3 py-1"
              >
                <Text class="text-[12px] text-fg-on-accent">Send</Text>
              </Button>
            </If>
          </View>
        </View>
      </If>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[12px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Input
          value={search()}
          placeholder="Search endpoints"
          onChange={(e) => search.set(e.value)}
          accessibilityLabel="Search endpoints"
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[13px] text-fg"
        />
        <Button
          accessibilityLabel="Show Details"
          accessibilityState={{ checked: details() }}
          onPress={() => details.set(!details())}
          class="rounded-md bg-bg-control px-2 py-1"
        >
          <Text class={`text-[12px] ${details() ? "text-fg" : "text-fg-muted"}`}>Show Details</Text>
        </Button>
      </View>
      <View class="flex-1" style={{ minHeight: 96 }}>
        <Tree
          class="flex-1"
          items={treeItems()}
          expanded={expandedIds()}
          onExpandedChange={(e) =>
            collapsedIds.set(new Set([...collectIds(treeItems())].filter((id) => !e.expanded.includes(id))))
          }
          onAction={(e) => void openTreeRequest(e.id)}
          renderItem={(row) => <TreeRow row={row} />}
          accessibilityLabel="Endpoints"
          empty={
            <View class="flex-1 items-center justify-center">
              <Text class="text-[13px] text-fg-muted">
                {/* The reference's own two empty states (EndpointsView.tsx:489-492): a
                     project with no endpoints, or one whose endpoints the filter removed. */}
                {files().length ? "No endpoints match the filters" : "No endpoints found"}
              </Text>
            </View>
          }
        />
      </View>
      <If when={details()}>
        <ResponseView />
      </If>
      <View class="border-t border-border px-2" style={{ maxHeight: 140 }}>
        <View class="flex-row items-center gap-2" style={{ height: metrics.row }}>
          <Text class="flex-1 text-[13px] text-fg-muted">History</Text>
          <Button
            accessibilityLabel="Clear history"
            disabled={history().length === 0}
            onPress={() => void clearHistory()}
            class="rounded-md px-2 py-0.5 disabled:text-fg-secondary"
          >
            <Text class="text-[13px] text-fg-secondary">Clear</Text>
          </Button>
        </View>
        <Each of={history()} key={(h) => h.id}>
          {(item) => <HistoryRow item={item()} />}
        </Each>
      </View>
    </View>
  );
}

export const panel: Panel = {
  id: "endpoints",
  render: () => <EndpointsPanel />,
};
