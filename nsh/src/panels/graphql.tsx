/**
 * The GraphQL tool window, the reference's two views
 * (`src/features/graphql/GraphQLView.tsx`): "Schemas and Project Structure"
 * and "Query Result". Discovery is the reference's `discoverSchemasNow`
 * (`store.ts:222-269`): `find_files` finds the schema and graphql-config
 * files, `fs_read_text` reads them, the config parsing groups the files per
 * config (and per project of a multi-project config), each schema with the
 * discovery summary's definition counts and its endpoints.
 *
 * Query execution is the reference's `runQuery` (`store.ts:407-447`) over the
 * `http_execute` wire (`crates/ide-host/src/ops/http.rs:89`): the endpoint's
 * `.http` request text (`httpRequestText`, `model.ts:832-841`) posts
 * `{"query": …}` with the endpoint's headers, the answer shows in the Query
 * Result tab with the reference's header line and JSON body. In the reference
 * the query comes from the editor's toolbar and selection (`editor.tsx`);
 * this shell has no editor surface for GraphQL, so the tab holds the query
 * text itself, and the variables editor and the environment dialog stay out.
 *
 * Not ported, deliberately rather than faked: the schema graph the reference
 * computes from discovery's type references (an editor-linked surface this
 * panel does not draw), the diagnostics a language server reports (no graphql
 * server runs over this wire), and Add Schema Configuration / Help, whose
 * actions (create a config file, open a URL) are editor and web surfaces.
 */
import { computed, effect, signal, untracked, List, Text, View, token } from "nsh";
import { Button, Input, Select } from "nsh/base";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { projectRoot } from "./project";
import { metrics } from "../ui/metrics";
import { ToolWindowIconButton, ToolWindowRail, ToolWindowRailSep } from "./toolWindowChrome";
import { TabStrip } from "./panelTabs";
import plusIcon from "../../assets/icons/plus.svg";
import settingsIcon from "../../assets/icons/settings.svg";
import refreshIcon from "../../assets/icons/refresh.svg";
import expandAllIcon from "../../assets/icons/expandAll.svg";
import collapseAllIcon from "../../assets/icons/collapseAll.svg";
import helpIcon from "../../assets/icons/help.svg";
import {
  classifyGraphQLPaths,
  countDefinitions,
  discoverSchemas,
  formatBody,
  formatSize,
  httpRequestText,
  parseConfig,
  responseErrorCount,
  type Endpoint,
  type SchemaCounts,
  type SchemaProject,
} from "./graphqlModel";
import type { Panel } from "./types";

type FileMatch = { path: string; relPath: string };

/** The reference's `FILE_QUERIES`, the searches its discovery joins. */
const QUERIES = [".graphql", ".gql", "graphqlrc", "graphql.config"];
/** The reference's `READ_LIMIT`: files past it are listed without their counts. */
const READ_LIMIT = 500;

/** One schema file with its definition counts, as the summary row reports them. */
type SchemaFile = { path: string; relPath: string; counts: SchemaCounts | null };

/** `http_execute`'s answer, the fields this panel reads (bindings.ts). */
type HttpExchange = {
  entry: { totalMs: number | null; error: string | null };
  response: {
    status: number;
    body: string | null;
    size: number | null;
    totalMs: number | null;
    stopped: boolean;
  } | null;
};

/** The reference's `QueryResult` (`store.ts:44-54`). */
type QueryResult = {
  endpoint: Endpoint;
  status: number | null;
  totalMs: number | null;
  body: string | null;
  size: number | null;
  error: string | null;
};

const projects = signal<readonly SchemaProject[] | null>(null);
const scanning = signal(false);
const failure = signal("");
/** The rows' expanded state; null is the reference's default: every schema and its sections open. */
const expanded = signal<ReadonlySet<string> | null>(null);
const tab = signal<"schemas" | "result">("schemas");
const query = signal("");
const endpointName = signal("");
const running = signal(false);
const result = signal<QueryResult | null>(null);
/** The request this panel may cancel; the backend keys cancellation by it. */
let request: number | null = null;

async function readText(path: string): Promise<string | null> {
  try {
    return await call(invoke<string>("fs_read_text", { path }));
  } catch {
    return null;
  }
}

/** (Re)discovers the schemas, the reference's `discoverSchemasNow`. */
async function discover() {
  const root = untracked(projectRoot);
  if (!root || untracked(scanning)) return;
  untracked(() => scanning.set(true));
  untracked(() => failure.set(""));
  try {
    const hits = await Promise.all(
      QUERIES.map((q) => call(invoke<FileMatch[]>("find_files", { query: q, limit: 200 }))),
    );
    const { schemaFiles, configFiles } = classifyGraphQLPaths(hits.flat().map((m) => m.relPath));
    const files: SchemaFile[] = [];
    for (const [i, rel] of schemaFiles.entries()) {
      const path = `${root}/${rel}`;
      const text = i < READ_LIMIT ? await readText(path) : null;
      files.push({ path, relPath: rel, counts: text === null ? null : countDefinitions(text) });
    }
    const configs = [] as Array<{ relPath: string; config: ReturnType<typeof parseConfig> }>;
    for (const rel of configFiles) {
      const text = await readText(`${root}/${rel}`);
      configs.push({ relPath: rel, config: parseConfig(rel, text ?? "") });
    }
    untracked(() => projects.set(discoverSchemas(root, configs, files)));
  } catch (e) {
    untracked(() => failure.set(e instanceof Error ? e.message : String(e)));
  } finally {
    untracked(() => scanning.set(false));
  }
}

/** The endpoints discovery found, the schemas' own, in discovery order. */
const endpoints = computed<Endpoint[]>(() => {
  const seen = new Map<string, Endpoint>();
  for (const p of projects() ?? []) for (const e of p.endpoints) if (!seen.has(e.name)) seen.set(e.name, e);
  return [...seen.values()];
});

/** The endpoint the Query Result tab runs against: the chosen one, else the first. */
function chosenEndpoint(): Endpoint | null {
  return endpoints().find((e) => e.name === endpointName()) ?? endpoints()[0] ?? null;
}

/** The schemas' schema rows grouped for the tree. */
function summary(p: SchemaProject): string {
  if (p.dynamic) return "the configuration is code and is not evaluated";
  if (!p.files.length) return "schema is empty";
  const total: SchemaCounts = { types: 0, inputs: 0, enums: 0, directives: 0 };
  for (const f of p.files)
    for (const k of ["types", "inputs", "enums", "directives"] as const) total[k] += f.counts?.[k] ?? 0;
  return `${total.types} types, ${total.inputs} inputs, ${total.enums} enums, ${total.directives} directives`;
}

type Row =
  | { kind: "project"; key: string; project: SchemaProject; depth: number }
  | { kind: "summary"; key: string; project: SchemaProject; depth: number }
  | { kind: "file"; key: string; file: SchemaFile; depth: number }
  | { kind: "endpoints"; key: string; project: SchemaProject; depth: number }
  | { kind: "endpoint"; key: string; endpoint: Endpoint; depth: number }
  | { kind: "noEndpoints"; key: string; project: SchemaProject; depth: number };

/** The tree's rows, the reference's `childNodes` (`model.ts:690-723`) flattened per expansion state. */
const rows = computed<Row[]>(() => {
  const list = projects();
  if (!list) return [];
  const open = expanded() ?? new Set(list.flatMap((p) => [`p:${p.key}`, `s:${p.key}`, `e:${p.key}`]));
  const out: Row[] = [];
  for (const p of list) {
    out.push({ kind: "project", key: `p:${p.key}`, project: p, depth: 0 });
    if (!open.has(`p:${p.key}`)) continue;
    out.push({ kind: "summary", key: `s:${p.key}`, project: p, depth: 1 });
    if (open.has(`s:${p.key}`))
      for (const f of p.files) out.push({ kind: "file", key: `s:${p.key}:${f.relPath}`, file: f, depth: 2 });
    out.push({ kind: "endpoints", key: `e:${p.key}`, project: p, depth: 1 });
    if (open.has(`e:${p.key}`)) {
      if (!p.endpoints.length) out.push({ kind: "noEndpoints", key: `e:${p.key}:none`, project: p, depth: 2 });
      else
        for (const e of p.endpoints) out.push({ kind: "endpoint", key: `e:${p.key}:${e.name}`, endpoint: e, depth: 2 });
    }
  }
  return out;
});

function toggle(key: string) {
  const open = new Set(
    expanded() ??
      rows()
        .filter((r) => r.kind !== "endpoint" && r.kind !== "file")
        .map((r) => r.key),
  );
  if (!open.delete(key)) open.add(key);
  expanded.set(open);
}

/** Expands or collapses every row, the reference's Expand All / Collapse All. */
function setAllExpanded(value: boolean) {
  if (!value) {
    expanded.set(new Set());
    return;
  }
  const open = new Set<string>();
  for (const r of rows()) if (r.kind === "project" || r.kind === "summary" || r.kind === "endpoints") open.add(r.key);
  expanded.set(open);
}

function RowView(props: { row: Row }) {
  const row = props.row;
  const label = () => {
    switch (row.kind) {
      case "project":
        return (
          row.project.name ??
          (row.project.configPath ? (row.project.root.split("/").pop() ?? "") : "Default project-wide schema")
        );
      case "summary":
        return "Schema discovery summary";
      case "file":
        return row.file.relPath.split("/").pop() ?? row.file.relPath;
      case "endpoints":
        return "Endpoints";
      case "endpoint":
        return row.endpoint.name;
      case "noEndpoints":
        return row.project.configPath
          ? "No endpoints available in this schema"
          : "No endpoints available in the default schema";
    }
  };
  const detail = () => {
    if (row.kind === "project") return row.project.configPath ?? "";
    if (row.kind === "summary") return `- ${summary(row.project)}`;
    if (row.kind === "file")
      return row.file.counts
        ? `${row.file.counts.types} types, ${row.file.counts.inputs} inputs, ${row.file.counts.enums} enums, ${row.file.counts.directives} directives`
        : "";
    if (row.kind === "endpoint") return row.endpoint.url;
    return "";
  };
  return (
    <View
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row, paddingLeft: 4 + 12 * row.depth }}
      onPress={() =>
        row.kind === "project" || row.kind === "summary" || row.kind === "endpoints" ? toggle(row.key) : undefined
      }
    >
      <If when={row.kind === "project" || row.kind === "summary" || row.kind === "endpoints"}>
        <Text class="text-[10px] text-fg-icon rotate-90">›</Text>
      </If>
      <Text class="text-[13px] text-fg truncate">{label()}</Text>
      <Text class="flex-1 text-[13px] text-fg-subtle truncate text-right">{detail()}</Text>
    </View>
  );
}

function EmptyGraphql() {
  const text = () =>
    failure()
      ? failure()
      : scanning() || projects() === null
        ? "Discovering GraphQL schemas…"
        : "No GraphQL schema or config files in the project";
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[13px] text-fg-muted text-center">{text()}</Text>
    </View>
  );
}

/** Runs the query over `http_execute`, the reference's `send` (`store.ts:391-404`). */
async function execute() {
  const endpoint = chosenEndpoint();
  const text = query().trim();
  if (!text) return;
  if (!endpoint) {
    notify({
      kind: "info",
      text: "No GraphQL endpoint. Declare one under extensions.endpoints in graphql.config.yml.",
      key: "graphql-run",
    });
    return;
  }
  if (running()) return;
  if (request !== null) void invoke<null>("cancel_request", { id: request });
  const id = nextRequestId();
  request = id;
  running.set(true);
  try {
    const ex = await call(
      invoke<HttpExchange>("http_execute", {
        request: id,
        path: null,
        text: httpRequestText(endpoint, text),
        index: 0,
        env: null,
        env_path: null,
        overrides: [],
      }),
    );
    if (ex.response?.stopped) return;
    const failed = !!ex.entry.error;
    if (failed) notify({ kind: "warn", text: `GraphQL request to ${endpoint.url} failed.`, key: "graphql-run" });
    result.set({
      endpoint,
      status: ex.response?.status ?? null,
      totalMs: ex.response?.totalMs ?? ex.entry.totalMs,
      body: ex.response?.body ?? null,
      size: ex.response?.size ?? null,
      error: ex.entry.error,
    });
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    if ((e as { kind?: string }).kind !== "cancelled") {
      notify({ kind: "warn", text: `GraphQL request to ${endpoint.url} failed.`, key: "graphql-run" });
      result.set({ endpoint, status: null, totalMs: null, body: null, size: null, error: message });
    }
  } finally {
    if (request === id) request = null;
    if (request === null) running.set(false);
  }
}

/** The Query Result tab's header line, the reference's `QueryResultView` header. */
function resultHeader(): string {
  const r = result();
  if (!r) return running() ? "Running GraphQL query" : "No query results. Run a query with Execute GraphQL.";
  if (r.error) return `GraphQL error: ${r.error}`;
  const errors = responseErrorCount(r.body);
  const ms = r.totalMs === null ? "?" : String(Math.round(r.totalMs));
  return `${r.endpoint.name}: ${ms} ms execution time, ${formatSize(r.size ?? r.body?.length ?? 0)} response${
    errors === 1 ? ", 1 error" : errors > 1 ? `, ${errors} errors` : ""
  }`;
}

function QueryResultView() {
  const failed = () => {
    const r = result();
    if (!r) return false;
    return !!r.error || responseErrorCount(r.body) > 0 || (r.status !== null && r.status >= 400);
  };
  const body = () => (result()?.error ? (result()?.error ?? "") : formatBody(result()?.body ?? null));
  const lines = () => body().split("\n").length;
  return (
    <View class="flex-col flex-1 min-h-0">
      <View class="flex-row items-center gap-2 px-2.5 border-b border-border flex-none" style={{ height: 28 }}>
        <If when={failed()} else={<Text class="text-[13px] text-accent">✓</Text>}>
          <View
            style={{ width: 7, height: 7, borderRadius: 4, marginHorizontal: 4, backgroundColor: token("danger") }}
          />
        </If>
        <Text
          class="flex-1 text-[13px] text-fg truncate"
          tooltip={`${result()?.endpoint.name ?? ""} - ${result()?.endpoint.url ?? ""}`}
        >
          {resultHeader()}
        </Text>
      </View>
      <View class="flex-row flex-1 min-h-0 bg-bg-editor">
        <View
          class="flex-none text-right"
          style={{ minWidth: 36, paddingTop: 6, paddingBottom: 6, paddingLeft: 8, paddingRight: 10 }}
        >
          <Each of={Array.from({ length: lines() }, (_, i) => i + 1)} key={(n: number) => n}>
            {(n: () => number) => (
              <Text class="text-[13px] text-fg-subtle" style={{ fontFamily: "var(--font-mono)", lineHeight: 1.6 }}>
                {String(n())}
              </Text>
            )}
          </Each>
        </View>
        <View class="flex-1" style={{ paddingTop: 6, paddingBottom: 6, paddingRight: 10 }}>
          <Each of={body().split("\n")}>
            {(line: () => string) => (
              <Text
                class="text-[13px] text-fg"
                style={{ fontFamily: "var(--font-mono)", lineHeight: 1.6 }}
                accessibilityLabel="Query result"
              >
                {line() || " "}
              </Text>
            )}
          </Each>
        </View>
      </View>
    </View>
  );
}

function SchemasView() {
  return (
    <View class="flex-col flex-1 min-w-0 min-h-0">
      <View class="flex-row items-center gap-1.5 px-2.5 flex-none" style={{ height: 26 }}>
        <Text class="text-[13px] text-fg-subtle truncate flex-1">{scanning() ? "Scanning…" : ""}</Text>
      </View>
      <List
        class="flex-1"
        each={rows()}
        keyExtractor={(row) => row.key}
        estimatedItemSize={metrics.row}
        empty={<EmptyGraphql />}
        accessibilityLabel="Schemas and Project Structure"
      >
        {(row) => <RowView row={row()} />}
      </List>
    </View>
  );
}

function GraphqlPanel() {
  effect(() => {
    void projectRoot();
    void untracked(discover);
  });
  return (
    <View class="flex-row flex-1 min-h-0 min-w-0">
      {/*
       * The reference's 32px icon rail (GraphQLView.tsx:230-267,
       * GraphQL.module.css:11-18): Add Schema Configuration, a separator,
       * Open Configuration File, Restart Schema Discovery, Help, a separator,
       * Expand All and Collapse All. Add Schema Configuration and Help open
       * editor or web features this port has no surface for; the disabled
       * placeholder keeps their place in the rail.
       */}
      <ToolWindowRail label="GraphQL actions">
        <ToolWindowIconButton label="Add Schema Configuration" icon={plusIcon} disabled={true} onPress={() => {}} />
        <ToolWindowRailSep />
        <ToolWindowIconButton
          label="Open Configuration File"
          icon={settingsIcon}
          disabled={!projects()?.some((p) => p.configPath)}
          onPress={() => {}}
        />
        <ToolWindowIconButton
          label="Restart Schema Discovery"
          icon={refreshIcon}
          disabled={scanning()}
          onPress={() => void discover()}
        />
        <ToolWindowIconButton label="Help" icon={helpIcon} disabled={true} onPress={() => {}} />
        <ToolWindowRailSep />
        <ToolWindowIconButton
          label="Expand All"
          icon={expandAllIcon}
          disabled={!projects()?.length}
          onPress={() => setAllExpanded(true)}
        />
        <ToolWindowIconButton
          label="Collapse All"
          icon={collapseAllIcon}
          disabled={!projects()?.length}
          onPress={() => setAllExpanded(false)}
        />
      </ToolWindowRail>
      <View class="flex-col flex-1 min-w-0">
        <If when={tab() === "result"} else={<SchemasView />}>
          <QueryResultView />
        </If>
      </View>
    </View>
  );
}

/** The tool window header's two tabs, the reference's `GraphQLTabs` (GraphQLView.tsx:30-45). */
function GraphqlTabs() {
  return (
    <TabStrip
      testID="graphql-tabs"
      accessibilityLabel="GraphQL views"
      items={[
        { id: "schemas", label: "Schemas and Project Structure" },
        { id: "result", label: "Query Result" },
      ]}
      activeId={tab()}
      onSelect={(id) => tab.set(id as "schemas" | "result")}
    />
  );
}

/** The Query Result tab's query editor and endpoint picker, standing in for the reference's editor toolbar. */
function QueryBar() {
  return (
    <View class="flex-row items-center gap-2 px-2 flex-none" style={{ height: metrics.row }}>
      <Input
        value={query()}
        multiline
        placeholder="query { hero { name } }"
        onChange={(e) => query.set(e.value)}
        accessibilityLabel="GraphQL query"
        class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[13px] text-fg"
        style={{ height: 64, fontFamily: "var(--font-mono)" }}
      />
      <View class="flex-col gap-2">
        <Select
          items={endpoints().map((e) => ({ title: `${e.name} - ${e.url}`, value: e.name }))}
          value={chosenEndpoint()?.name ?? ""}
          placeholder="No endpoints"
          onChange={(e) => endpointName.set(String(e.value))}
          disabled={endpoints().length === 0}
          class="bg-bg-field border border-border rounded-md px-2 py-1"
          style={{ width: 180 }}
        />
        <Button
          accessibilityLabel="Execute GraphQL"
          disabled={!query().trim() || !chosenEndpoint() || running()}
          onPress={() => void execute()}
          class="rounded-md bg-accent px-3 py-1"
        >
          <Text class="text-[12px] text-fg-on-accent">Execute GraphQL</Text>
        </Button>
      </View>
    </View>
  );
}

export const panel: Panel = {
  id: "graphql",
  render: () => (
    <View class="flex-col flex-1 min-h-0">
      <If when={tab() === "result"}>
        <QueryBar />
      </If>
      <GraphqlPanel />
    </View>
  ),
  header: () => <GraphqlTabs />,
};
