/**
 * The Database tool window: the project's data sources as a schema tree, a
 * table's data page, and a query editor with a result grid, ported from the
 * desktop app's `database` feature.
 *
 * Every backend call here exists on the server wire (verified against
 * `ide-host/src/ops/db.rs`): `db_sources`, `db_source_folders`,
 * `db_connected`, `db_connect`, `db_disconnect`, `db_databases`, `db_schemas`,
 * `db_tables`, `db_schema_objects`, `db_table_details`, `db_table_page`,
 * `db_release_result`, `db_statements`, `db_execute`, `cancel_request`, and
 * the data source dialog's `db_save_sources`, `db_test`, `db_set_password`
 * (`ui/dataSourceDialog.tsx`).
 *
 * Not ported, deliberately rather than faked: credential and host-key
 * prompts (`db_set_ssh_secret`, `db_trust_ssh_host`),
 * DuckLake and JDBC approval and their attached catalogs (`db_approve_*`,
 * `db_create_ducklake`, `db_database_catalog`, `db_catalog_table_details`,
 * `db_catalog_table_page`), row editing (`db_apply_edits`: the grid is
 * read-only), SQL completion (`db_completion`: `Input` has no completion
 * surface), query history, dump/restore tools, export,
 * manual-commit controls, packages and Snowflake-only object folders, and
 * in-editor results. The schema tree is a real tree (lazy children on
 * expansion) and the run's EXPLAIN plan shows as the reference's Query Plan
 * tab (`db_explain`).
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { Button, Input, Tree, type TreeEntry } from "nsh/base";
import { call, invoke, nextRequestId, onEvent } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import { Tooltip } from "nsh/base";
import { buildPlanTree, buildSchemaTree } from "./databaseTree";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import type { DbPlanNode } from "./databaseWire";
import type { Panel } from "./types";

export type Driver = "sqlite" | "postgres" | "mysql" | "sqlServer" | "clickhouse" | "oracle" | "snowflake" | "jdbc";

/** What `db_sources` returns, matching `bindings.ts`' `DataSource_Serialize` (the fields this panel reads; the wire sends more). */
export type DataSource = {
  id: string;
  name: string;
  driver: Driver;
  database: string;
  /** SQLite database file (absolute, or relative to the project root). */
  file: string | null;
  /** Connection fields the dialog edits; the backend fills the ones a source never set. */
  host?: string;
  port?: number | null;
  user?: string;
  vendor?: string;
  savePassword?: boolean;
  options?: { singleDatabase?: boolean };
  introspection?: { allSchemas?: boolean; schemas?: string[] };
};

export type SourceFolder = { id: string; name: string; order: number; sources: string[] };

type TableInfo = { name: string; kind: "table" | "view" | "materializedView"; comment?: string | null };

type ColumnInfo = {
  name: string;
  dataType: string;
  nullable: boolean;
  default: string | null;
  primaryKey: boolean;
  comment?: string | null;
};

type ForeignKey = {
  schema: string;
  table: string;
  columns: string[];
  refSchema: string;
  refTable: string;
  refColumns: string[];
};

type IndexInfo = { name: string; unique: boolean; columns: string[] };

type TriggerInfo = { name: string; timing: string; events: string };

type RoutineInfo = { name: string; kind: string; arguments: string; returns: string | null };

type SequenceInfo = { name: string; dataType: string };

type TableDetails = {
  comment?: string | null;
  columns: ColumnInfo[];
  indexes: IndexInfo[];
  foreignKeys: ForeignKey[];
  triggers: TriggerInfo[];
};

/** What `db_tables` / `db_table_page` answer, matching `bindings.ts`' types. */
type QueryResult = {
  statement: string;
  columns: { name: string; typeName: string }[];
  /** Cell text; `null` is SQL NULL. */
  rows: (string | null)[][];
  affected: number | null;
  hasMore: boolean;
  elapsedMs: number | null;
};

type StatementOutcome = {
  statement: { from: number; to: number; text: string };
  result: QueryResult | null;
  error: string | null;
};

type TablePage = { result: QueryResult; details: TableDetails; offset: number | null };

type Databases = { current: string; names: string[] };

type SchemaObjects = { routines: RoutineInfo[]; sequences: SequenceInfo[] };

type Folder = "tables" | "views" | "materializedViews" | "routines" | "sequences";
type Group = "columns" | "keys" | "foreignKeys" | "indexes" | "triggers";

export type Node =
  | { kind: "source"; key: string; source: DataSource }
  | { kind: "sourceFolder"; key: string; folder: SourceFolder }
  | { kind: "database"; key: string; id: string; name: string; current: boolean }
  | { kind: "schema"; key: string; id: string; schema: string }
  | { kind: "folder"; key: string; id: string; schema: string; folder: Folder }
  | { kind: "table"; key: string; id: string; schema: string; table: TableInfo }
  | { kind: "group"; key: string; id: string; schema: string; table: string; group: Group }
  | { kind: "column"; key: string; id: string; column: ColumnInfo }
  | { kind: "key"; key: string; id: string; columns: string[] }
  | { kind: "foreignKey"; key: string; id: string; fk: ForeignKey }
  | { kind: "index"; key: string; id: string; index: IndexInfo }
  | { kind: "trigger"; key: string; id: string; trigger: TriggerInfo }
  | { kind: "routine"; key: string; id: string; routine: RoutineInfo }
  | { kind: "sequence"; key: string; id: string; sequence: SequenceInfo }
  | { kind: "message"; key: string; text: string; error?: boolean };

type Children = { status: "loading" } | { status: "ok"; nodes: Node[] } | { status: "error"; message: string };

const sources = signal<DataSource[]>([]);
const folders = signal<SourceFolder[]>([]);
const connected = signal<Set<string>>(new Set());
const loaded = signal(false);
const childrenOf = signal<Record<string, Children | undefined>>({});
/** The expanded node keys. */
const expandedKeys = signal<ReadonlySet<string>>(new Set());
const selected = signal<string | null>(null);
const failure = signal("");

const tablesBySchema = signal<Record<string, TableInfo[]>>({});
const objectsBySchema = signal<Record<string, SchemaObjects | null>>({});
const detailsByTable = signal<Record<string, TableDetails>>({});

/** Monotonic request ids: the backend keys cancellation and replies by them. */
const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** A connection target: a data source id, or `<id>:<database>` (backend `split_target`). */
function splitTarget(target: string): { id: string; database: string | null } {
  const i = target.indexOf(":");
  return i < 0 ? { id: target, database: null } : { id: target.slice(0, i), database: target.slice(i + 1) || null };
}

/** The target of database `database` of data source `id`; the connected one is the id itself. */
function targetOf(id: string, database: string, current: string): string {
  return database === current ? id : `${id}:${database}`;
}

/** PostgreSQL, SQL Server and Snowflake list their databases in the tree (the reference's `listsDatabases`). */
function listsDatabases(source: DataSource): boolean {
  return (
    (source.driver === "postgres" || source.driver === "sqlServer" || source.driver === "snowflake") &&
    !source.options?.singleDatabase
  );
}

const DRIVER_LABEL: Record<Driver, string> = {
  sqlite: "SQLite",
  postgres: "PostgreSQL",
  mysql: "MySQL",
  sqlServer: "SQL Server",
  clickhouse: "ClickHouse",
  oracle: "Oracle",
  snowflake: "Snowflake",
  jdbc: "JDBC",
};

const FOLDER_LABEL: Record<Folder, string> = {
  tables: "tables",
  views: "views",
  materializedViews: "materialized views",
  routines: "routines",
  sequences: "sequences",
};

const GROUP_LABEL: Record<Group, string> = {
  columns: "columns",
  keys: "keys",
  foreignKeys: "foreign keys",
  indexes: "indexes",
  triggers: "triggers",
};

const tableFolder = (kind: TableInfo["kind"]): Folder =>
  kind === "view" ? "views" : kind === "materializedView" ? "materializedViews" : "tables";

const primaryKey = (d: TableDetails) => d.columns.filter((c) => c.primaryKey).map((c) => c.name);

async function refresh() {
  failure.set("");
  try {
    const [list, folderList, live] = await Promise.all([
      call(invoke<DataSource[]>("db_sources")),
      call(invoke<SourceFolder[]>("db_source_folders")),
      call(invoke<string[]>("db_connected")),
    ]);
    sources.set(list);
    folders.set(folderList);
    connected.set(new Set(live));
    loaded.set(true);
  } catch (e) {
    failure.set(msg(e));
    loaded.set(true);
  }
}

/** Reloads the sources and the loaded children, as the reference's `loadSources` after a save. */
export { refresh };

/** Connects `id` (fails with `permissionDenied` when the password is missing or wrong). */
async function connect(id: string): Promise<void> {
  if (connected().has(id)) return;
  await call(invoke("db_connect", { id }));
  connected.update((c) => new Set(c).add(id));
}

async function disconnect() {
  const target = selectedTarget();
  if (!target) return;
  failure.set("");
  try {
    await call(invoke("db_disconnect", { id: splitTarget(target).id, wholeSource: true }));
    const gone = splitTarget(target).id;
    connected.update((c) => {
      const next = new Set(c);
      for (const t of next) if (splitTarget(t).id === gone) next.delete(t);
      return next;
    });
  } catch (e) {
    failure.set(msg(e));
  }
}

function ensure(node: Node) {
  if (childrenOf()[node.key] !== undefined) return;
  childrenOf.update((c) => ({ ...c, [node.key]: { status: "loading" } }));
  loadChildren(node)
    .then((nodes) => childrenOf.update((c) => ({ ...c, [node.key]: { status: "ok", nodes } })))
    .catch((e) => childrenOf.update((c) => ({ ...c, [node.key]: { status: "error", message: msg(e) } })));
}

/** The children of one node, from the backend commands the reference's store uses. */
async function loadChildren(node: Node): Promise<Node[]> {
  switch (node.kind) {
    case "sourceFolder": {
      const members = node.folder.sources.flatMap((id) => {
        const source = sources().find((s) => s.id === id);
        return source ? [{ kind: "source" as const, key: source.id, source }] : [];
      });
      members.sort((a, b) => a.source.name.localeCompare(b.source.name));
      return members.length ? members : [{ kind: "message", key: `${node.key}/empty`, text: "Empty" }];
    }
    case "source": {
      const id = node.source.id;
      await connect(id);
      if (listsDatabases(node.source)) {
        const v = await call(invoke<Databases>("db_databases", { id }));
        return v.names.map((name) => ({
          kind: "database" as const,
          key: `${id}/@${name}`,
          id: targetOf(id, name, v.current),
          name,
          current: name === v.current,
        }));
      }
      const schemas = await call(invoke<string[]>("db_schemas", { id }));
      return schemas.length
        ? schemas.map((schema) => ({ kind: "schema" as const, key: `${id}/${schema}`, id, schema }))
        : [{ kind: "message", key: `${node.key}/empty`, text: "Empty" }];
    }
    case "database": {
      await connect(node.id);
      const schemas = await call(invoke<string[]>("db_schemas", { id: node.id }));
      return schemas.length
        ? schemas.map((schema) => ({ kind: "schema" as const, key: `${node.key}/${schema}`, id: node.id, schema }))
        : [{ kind: "message", key: `${node.key}/empty`, text: "Empty" }];
    }
    case "schema": {
      const at = `${node.id}/${node.schema}`;
      const tables = await call(invoke<TableInfo[]>("db_tables", { id: node.id, schema: node.schema }));
      tablesBySchema.update((t) => ({ ...t, [at]: tables }));
      // A server refusing the routines catalog still lists tables, as in the reference's store.
      const objects = await call(invoke<SchemaObjects>("db_schema_objects", { id: node.id, schema: node.schema }))
        .then((o) => {
          objectsBySchema.update((all) => ({ ...all, [at]: o }));
          return o;
        })
        .catch(() => {
          objectsBySchema.update((all) => ({ ...all, [at]: null }));
          return null;
        });
      const kinds = new Set(tables.map((t) => tableFolder(t.kind)));
      const out: Node[] = [];
      for (const folder of ["tables", "views", "materializedViews"] as const)
        if (kinds.has(folder))
          out.push({ kind: "folder", key: `${node.key}/${folder}`, id: node.id, schema: node.schema, folder });
      if (objects?.routines.length)
        out.push({ kind: "folder", key: `${node.key}/routines`, id: node.id, schema: node.schema, folder: "routines" });
      if (objects?.sequences.length)
        out.push({
          kind: "folder",
          key: `${node.key}/sequences`,
          id: node.id,
          schema: node.schema,
          folder: "sequences",
        });
      return out.length ? out : [{ kind: "message", key: `${node.key}/empty`, text: "Empty" }];
    }
    case "folder": {
      const at = `${node.id}/${node.schema}`;
      if (node.folder === "routines") {
        const routines = objectsBySchema()[at]?.routines ?? [];
        return routines.map((routine) => ({
          kind: "routine" as const,
          key: `${node.key}/${routine.name}(${routine.arguments})`,
          id: node.id,
          routine,
        }));
      }
      if (node.folder === "sequences") {
        const sequences = objectsBySchema()[at]?.sequences ?? [];
        return sequences.map((sequence) => ({
          kind: "sequence" as const,
          key: `${node.key}/${sequence.name}`,
          id: node.id,
          sequence,
        }));
      }
      return (tablesBySchema()[at] ?? [])
        .filter((t) => tableFolder(t.kind) === node.folder)
        .map((table) => ({
          kind: "table" as const,
          key: `${node.key}/${table.name}`,
          id: node.id,
          schema: node.schema,
          table,
        }));
    }
    case "table": {
      const details = await call(
        invoke<TableDetails>("db_table_details", { id: node.id, schema: node.schema, table: node.table.name }),
      );
      detailsByTable.update((d) => ({ ...d, [`${node.id}/${node.schema}/${node.table.name}`]: details }));
      const groups: Group[] = ["columns"];
      if (primaryKey(details).length) groups.push("keys");
      if (details.foreignKeys.length) groups.push("foreignKeys");
      if (details.indexes.length) groups.push("indexes");
      if (details.triggers.length) groups.push("triggers");
      return groups.map((group) => ({
        kind: "group" as const,
        key: `${node.key}/${group}`,
        id: node.id,
        schema: node.schema,
        table: node.table.name,
        group,
      }));
    }
    case "group": {
      const d = detailsByTable()[`${node.id}/${node.schema}/${node.table}`];
      if (!d) return [{ kind: "message", key: `${node.key}/empty`, text: "Empty" }];
      const at = { id: node.id };
      switch (node.group) {
        case "columns":
          return d.columns.map((column) => ({
            kind: "column" as const,
            key: `${node.key}/${column.name}`,
            column,
            ...at,
          }));
        case "keys":
          return [{ kind: "key" as const, key: `${node.key}/pk`, columns: primaryKey(d), ...at }];
        case "foreignKeys":
          return d.foreignKeys.map((fk, i) => ({ kind: "foreignKey" as const, key: `${node.key}/${i}`, fk, ...at }));
        case "indexes":
          return d.indexes.map((index) => ({ kind: "index" as const, key: `${node.key}/${index.name}`, index, ...at }));
        case "triggers":
          return d.triggers.map((trigger) => ({
            kind: "trigger" as const,
            key: `${node.key}/${trigger.name}`,
            trigger,
            ...at,
          }));
      }
      return [{ kind: "message", key: `${node.key}/empty`, text: "Empty" }];
    }
    default:
      return [];
  }
}

function expandable(node: Node): boolean {
  return (
    node.kind === "source" ||
    node.kind === "sourceFolder" ||
    node.kind === "database" ||
    node.kind === "schema" ||
    node.kind === "folder" ||
    node.kind === "table" ||
    node.kind === "group"
  );
}

function toggle(node: Node) {
  const open = !expandedKeys().has(node.key);
  expandedKeys.update((e) => {
    const next = new Set(e);
    if (open) next.add(node.key);
    else next.delete(node.key);
    return next;
  });
  if (open) ensure(node);
}

/** The schema tree's items: the roots, an expanded node's loaded children under it, as `buildSchemaTree` builds them. */
const treeItems = computed(() =>
  buildSchemaTree({ folders: folders(), sources: sources(), childrenOf: childrenOf(), expanded: expandedKeys() }),
);

/** The expanded items of the schema tree: every key `buildSchemaTree` nests children under. */
const expandedIds = computed(() => {
  const out: string[] = [];
  const walk = (items: ReturnType<typeof buildSchemaTree>) => {
    for (const item of items) {
      if ((item.children ?? []).length === 0 && !item.expandable) continue;
      if (expandedKeys().has(item.id)) {
        out.push(item.id);
        walk(item.children ?? []);
      }
    }
  };
  walk(treeItems());
  return out;
});

/** Every node by key, roots and loaded children alike, as a row or press reads one. */
const nodesByKey = computed(() => {
  const out = new Map<string, Node>();
  const walk = (nodes: Node[]) => {
    for (const node of nodes) {
      out.set(node.key, node);
      const children = childrenOf()[node.key];
      if (expandedKeys().has(node.key) && children?.status === "ok") walk(children.nodes);
    }
  };
  walk([
    ...[...folders()]
      .sort((a, b) => a.order - b.order || a.name.localeCompare(b.name))
      .map((folder): Node => ({ kind: "sourceFolder", key: `folder:${folder.id}`, folder })),
    ...sources()
      .filter((s) => !new Set(folders().flatMap((f) => f.sources)).has(s.id))
      .sort((a, b) => a.name.localeCompare(b.name))
      .map((source): Node => ({ kind: "source", key: source.id, source })),
  ]);
  return out;
});

const nodeOf = (key: string | null): Node | null => (key ? (nodesByKey().get(key) ?? null) : null);

/** The connection target a node belongs to, as the reference's `nodeTarget`. */
function nodeTarget(node: Node | null): string | null {
  if (!node) return null;
  if (node.kind === "source") return node.source.id;
  if (node.kind === "sourceFolder" || node.kind === "message") return null;
  return node.id;
}

function selectedTarget(): string | null {
  return nodeTarget(nodeOf(selected()));
}

function selectedSchema(): string | null {
  const node = nodeOf(selected());
  return node && "schema" in node ? node.schema : null;
}

/** ------------------------------------------------------------------ Query */

const query = signal("");
const running = signal(false);
const outcomes = signal<StatementOutcome[]>([]);
/** The last run's EXPLAIN plan, as the reference's Query Plan tab shows it. */
const plan = signal<readonly DbPlanNode[] | null>(null);
const planStatement = signal("");
let planRequest: number | null = null;
let runRequest: number | null = null;
/** The SQL field's ref, so the Query Console action can put the caret in it. */
let queryField: { focus: () => void } | null = null;
/** Whether that field is mounted, so a focus request waits instead of being lost. */
const queryFieldReady = signal(false);
const focusQuery = signal(false);

/** The last outcome that produced a grid, which is the one shown. */
const gridOutcome = computed(() => {
  const list = outcomes();
  for (let i = list.length - 1; i >= 0; i--) if (list[i].result?.columns.length) return list[i].result ?? null;
  return null;
});

async function runQuery() {
  const target = selectedTarget();
  const text = query().trim();
  if (!target || !text || running()) return;
  failure.set("");
  const id = nextRequestId();
  if (runRequest !== null) void call(invoke("cancel_request", { id: runRequest })).catch(() => {});
  runRequest = id;
  running.set(true);
  try {
    await connect(target);
    // `from < to` answers every statement in the range: the whole editor here.
    const statements = await call(
      invoke<StatementOutcome["statement"][]>("db_statements", {
        id: target,
        text: query(),
        from: 0,
        to: query().length,
      }),
    );
    if (runRequest !== id) return;
    if (!statements.length) {
      outcomes.set([]);
      return;
    }
    const result = await call(
      invoke<StatementOutcome[]>("db_execute", {
        request: id,
        id: target,
        statements,
        skip: 0,
        maxRows: 500,
        schema: selectedSchema(),
        cellLimit: null,
        console: null,
        consoleManual: null,
      }),
    );
    if (runRequest !== id) return;
    outcomes.set(result);
    void explainPlan(target, text);
  } catch (e) {
    if (runRequest === id) {
      failure.set(msg(e));
      outcomes.set([]);
    }
  } finally {
    if (runRequest === id) {
      runRequest = null;
      running.set(false);
    }
  }
}

function stopQuery() {
  if (runRequest === null) return;
  void call(invoke("cancel_request", { id: runRequest })).catch(() => {});
}

/**
 * The run's EXPLAIN plan, as the reference's Query Plan tab builds it
 * (`db_explain`): the statement's operations nested under it. A driver that
 * cannot explain a statement leaves the plan it had, not an error.
 */
async function explainPlan(target: string, statement: string) {
  const id = nextRequestId();
  if (planRequest !== null) void call(invoke("cancel_request", { id: planRequest })).catch(() => {});
  planRequest = id;
  try {
    const nodes = await call(
      invoke<DbPlanNode[]>("db_explain", {
        request: id,
        id: target,
        statement,
        schema: selectedSchema(),
        console: null,
        consoleManual: null,
      }),
    );
    if (planRequest !== id) return;
    plan.set(nodes);
    planStatement.set(statement);
  } catch {
    if (planRequest === id) plan.set(null);
  } finally {
    if (planRequest === id) planRequest = null;
  }
}

/** ------------------------------------------------------------- Table page */

type PageRef = { id: string; schema: string; table: string; offset: number };

const PAGE_SIZE = 50;
const page = signal<PageRef | null>(null);
const pageData = signal<TablePage | null>(null);
const pageError = signal("");
let pageRequest: number | null = null;
/** The page whose result keeps a cursor open on the server, released when left. */
let openPage: { ref: PageRef; statement: string } | null = null;

function releaseOpenPage() {
  if (!openPage) return;
  const { ref, statement } = openPage;
  openPage = null;
  void call(invoke("db_release_result", { id: ref.id, statement, schema: ref.schema, console: null })).catch(() => {});
}

function cancelPage() {
  if (pageRequest === null) return;
  void call(invoke("cancel_request", { id: pageRequest })).catch(() => {});
  pageRequest = null;
}

function openTable(node: Extract<Node, { kind: "table" }>) {
  releaseOpenPage();
  cancelPage();
  pageError.set("");
  pageData.set(null);
  const ref: PageRef = { id: node.id, schema: node.schema, table: node.table.name, offset: 0 };
  page.set(ref);
  void loadPage(ref);
}

function turnPage(delta: 1 | -1) {
  const current = page();
  if (!current) return;
  releaseOpenPage();
  cancelPage();
  pageError.set("");
  const ref: PageRef = { ...current, offset: Math.max(0, current.offset + delta * PAGE_SIZE) };
  page.set(ref);
  void loadPage(ref);
}

function closePage() {
  releaseOpenPage();
  cancelPage();
  page.set(null);
  pageData.set(null);
  pageError.set("");
}

async function loadPage(ref: PageRef) {
  const id = nextRequestId();
  pageRequest = id;
  try {
    await connect(ref.id);
    const result = await call(
      invoke<TablePage>("db_table_page", {
        request: id,
        id: ref.id,
        schema: ref.schema,
        table: ref.table,
        filter: null,
        sort: [],
        offset: ref.offset,
        limit: PAGE_SIZE,
      }),
    );
    if (pageRequest !== id || page()?.table !== ref.table || page()?.offset !== ref.offset) return;
    pageData.set(result);
    openPage = { ref, statement: result.result.statement };
  } catch (e) {
    if (pageRequest === id) pageError.set(msg(e));
  } finally {
    if (pageRequest === id) pageRequest = null;
  }
}

/** ------------------------------------------------------------------ Views */

function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function label(node: Node): string {
  switch (node.kind) {
    case "source":
      return node.source.name;
    case "sourceFolder":
      return node.folder.name;
    case "database":
      return node.name;
    case "schema":
      return node.schema;
    case "folder":
      return FOLDER_LABEL[node.folder];
    case "table":
      return node.table.name;
    case "group":
      return GROUP_LABEL[node.group];
    case "column":
      return node.column.name;
    case "key":
      return "primary key";
    case "foreignKey":
      return `foreign-key #${Number(node.key.slice(node.key.lastIndexOf("/") + 1)) + 1}`;
    case "index":
      return node.index.name;
    case "trigger":
      return node.trigger.name;
    case "routine":
      return node.routine.name;
    case "sequence":
      return node.sequence.name;
    case "message":
      return node.text;
  }
}

function detail(node: Node): string | null {
  switch (node.kind) {
    case "source":
      return DRIVER_LABEL[node.source.driver];
    case "sourceFolder":
      return String(node.folder.sources.length);
    case "database":
      return node.current ? "current" : null;
    case "column":
      return node.column.default ? `${node.column.dataType} = ${node.column.default}` : node.column.dataType;
    case "key":
      return `(${node.columns.join(", ")})`;
    case "foreignKey":
      return `(${node.fk.columns.join(", ")}) → ${node.fk.refTable} (${node.fk.refColumns.join(", ")})`;
    case "index":
      return `${node.index.unique ? "unique " : ""}(${node.index.columns.join(", ")})`;
    case "trigger":
      return `${node.trigger.timing} ${node.trigger.events}`.trim();
    case "routine":
      return `(${node.routine.arguments})${node.routine.returns ? `: ${node.routine.returns}` : ""}`;
    case "sequence":
      return node.sequence.dataType;
    default:
      return null;
  }
}

function RowView(props: { row: TreeEntry }) {
  const node = () => nodesByKey().get(props.row.id) ?? messageNode(props.row);
  return <If when={node()}>{(n) => <SchemaRow node={n} row={props.row} />}</If>;
}

/** An expansion error's message row, drawn from the item the tree passes. */
function messageNode(row: TreeEntry): Node | null {
  return row.id.endsWith("/err") ? { kind: "message", key: row.id, text: row.label, error: true } : null;
}

/** Reloads `node` and its loaded children, as the reference's `db.refresh` does. */
function refreshNode(node: Node) {
  childrenOf.update((c) => {
    const next = { ...c };
    const walk = (key: string) => {
      delete next[key];
      for (const child of c[key]?.status === "ok" ? c[key]!.nodes : []) walk(child.key);
    };
    walk(node.key);
    return next;
  });
  if (expandedKeys().has(node.key)) {
    const known = nodesByKey().get(node.key);
    if (known)
      void loadChildren(known).then(
        (nodes) => childrenOf.update((c) => ({ ...c, [node.key]: { status: "ok", nodes } })),
        (e) => childrenOf.update((c) => ({ ...c, [node.key]: { status: "error", message: msg(e) } })),
      );
  }
}

/** The row context menu, as the reference's source and folder menus (treeMenu.ts:353-404). */
function showNodeMenu(node: Node, at: { x: number; y: number }) {
  if (node.kind === "message") return;
  type Choice = "properties" | "refresh" | "disconnect" | "newSource" | "queryConsole" | "new";
  const items: Array<ContextMenuItem<Choice>> = [];
  if (node.kind === "source") {
    const live = [...connected()].some((t) => splitTarget(t).id === node.source.id);
    items.push({ value: "properties", label: "Properties" });
    items.push({ kind: "separator" });
    // The reference's New submenu parent (treeMenu.ts:372-383); `new` itself resolves to nothing.
    items.push({
      value: "new",
      label: "New",
      submenu: [
        { value: "queryConsole", label: "Query Console" },
        { kind: "separator" },
        { value: "newSource", label: "Data Source" },
      ],
    });
    items.push({ value: "refresh", label: "Refresh" });
    items.push({ value: "disconnect", label: "Deactivate", disabled: !live });
  } else {
    items.push({ value: "refresh", label: "Refresh" });
  }
  void showContextMenu<Choice>({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null || picked === "new") return;
    if (picked === "properties") {
      if (node.kind !== "source") return;
      void import("../ui/dataSourceDialog").then((m) => m.openDataSourceDialog(node.source));
    } else if (picked === "refresh") {
      refreshNode(node);
    } else if (picked === "disconnect") {
      selected.set(node.key);
      void disconnect();
    } else if (picked === "newSource") {
      void import("../ui/dataSourceDialog").then((m) => m.openNewDataSourceDialog());
    } else if (picked === "queryConsole") {
      selected.set(node.key);
      void openQueryConsole();
    }
  });
}

function SchemaRow(props: { node: () => Node; row: TreeEntry }) {
  const node = props.node;
  const open = () => expandedKeys().has(node().key);
  const loading = () => expandable(node()) && open() && childrenOf()[node().key]?.status === "loading";
  const canExpand = expandable(node());
  const messageNode = () => (node().kind === "message" ? node() : null);
  const isMessage = messageNode() !== null;
  const isError = (node() as Extract<Node, { kind: "message" }>).error === true;
  const textClass = isMessage
    ? isError
      ? "text-[12px] text-danger"
      : "text-[13px] text-fg-muted"
    : "text-[13px] text-fg";
  const isConnected = () =>
    node().kind === "source" &&
    [...connected()].some((t) => splitTarget(t).id === (node() as Extract<Node, { kind: "source" }>).source.id);
  return (
    <View
      class={
        "flex-row items-center gap-1 rounded-sm px-2 hover:bg-bg-tree-hover " +
        (selected() === node().key && !isMessage ? "bg-bg-tree-selected" : "")
      }
      style={{ height: metrics.row, paddingLeft: 8 + props.row.depth * 12 }}
      onContextMenu={(e) => showNodeMenu(node(), e.pagePosition)}
    >
      {canExpand ? <Chevron open={open()} /> : <View class="w-[10px]" />}
      <If when={isConnected()}>
        <View class="rounded-full bg-success" style={{ width: 6, height: 6 }} />
      </If>
      <Text class={textClass + " truncate"}>{label(node())}</Text>
      <If when={loading()}>
        <Text class="text-[11px] text-fg-muted">…</Text>
      </If>
      <View class="flex-1" />
      <If when={!!detail(node())}>
        <Text class="text-[13px] text-fg-muted truncate">{detail(node()) ?? ""}</Text>
      </If>
    </View>
  );
}

function DatabaseTree() {
  return (
    <Tree
      class="flex-1"
      items={treeItems()}
      expanded={expandedIds()}
      onExpandedChange={(e) => {
        const open = new Set(e.expanded);
        for (const key of [...expandedKeys()].filter((k) => !open.has(k))) {
          const node = nodesByKey().get(key);
          if (node) toggle(node);
        }
        for (const key of [...open].filter((k) => !expandedKeys().has(k))) {
          const node = nodesByKey().get(key);
          if (node) toggle(node);
        }
      }}
      selected={selected()}
      onSelectedChange={(e) => {
        const node = nodesByKey().get(e.selected);
        if (node && node.kind !== "message") selected.set(e.selected);
      }}
      onItemPress={(e) => {
        // A table opens on a double press, as before; folders the tree itself expands.
        if (e.clicks === 2) {
          const node = nodesByKey().get(e.id);
          if (node?.kind === "table") openTable(node);
        }
      }}
      renderItem={(row) => <RowView row={row} />}
      accessibilityLabel="Data sources"
      empty={
        loaded() ? (
          <View class="flex-1 items-center justify-center px-4">
            <Text class="text-[13px] text-fg-muted text-center">No data sources</Text>
          </View>
        ) : (
          <View class="flex-1 items-center justify-center px-4">
            <Text class="text-[13px] text-fg-muted">Loading…</Text>
          </View>
        )
      }
    />
  );
}

/** A result grid: column names on top, the rows' cell text under them. */
function Grid(props: { result: QueryResult }) {
  const rowsWithKeys = props.result.rows.map((cells, i) => ({ i, cells }));
  return (
    <View class="flex-1">
      <View class="flex-row items-center border-b border-border bg-bg-hover" style={{ minHeight: metrics.row }}>
        <Each of={props.result.columns} key={(column) => column.name}>
          {(column) => (
            <Text class="flex-1 truncate px-1 text-[11px] font-medium text-fg-secondary">{column().name}</Text>
          )}
        </Each>
      </View>
      <List
        each={rowsWithKeys}
        keyExtractor={(row) => String(row.i)}
        estimatedItemSize={metrics.row}
        class="flex-1"
        empty={
          <View class="p-2">
            <Text class="text-[11px] text-fg-secondary">No rows</Text>
          </View>
        }
      >
        {(row) => (
          <View class="flex-row items-center border-b border-border" style={{ minHeight: metrics.row }}>
            <Each of={row().cells} key={(_, i) => String(i)}>
              {(cell) => (
                <Text class={"flex-1 truncate px-1 text-[11px] " + (cell() === null ? "text-fg-muted" : "text-fg")}>
                  {cell() ?? "NULL"}
                </Text>
              )}
            </Each>
          </View>
        )}
      </List>
    </View>
  );
}

function OutcomeLine(props: { outcome: StatementOutcome; index: number }) {
  const text = props.outcome.statement.text.replace(/\s+/g, " ").trim();
  const summary = props.outcome.error
    ? props.outcome.error
    : props.outcome.result?.columns.length
      ? `${props.outcome.result.rows.length} rows`
      : `${props.outcome.result?.affected ?? 0} rows changed`;
  return (
    <View class="flex-row gap-1 px-2" style={{ minHeight: metrics.row }}>
      <Text class={"text-[11px] truncate " + (props.outcome.error ? "text-danger" : "text-fg-secondary")}>
        {`${props.index + 1}. ${summary} · ${text}`}
      </Text>
    </View>
  );
}

/** The run's EXPLAIN plan, as the reference's Query Plan tab: the operation tree with each node's params. */
function PlanView() {
  const nodes = () => (plan() ? plan()! : []);
  const items = () => buildPlanTree(planStatement(), nodes());
  const collapsed = signal<ReadonlySet<string>>(new Set());
  const allKeys = (): string[] => {
    const out: string[] = [];
    const walk = (list: ReturnType<typeof buildPlanTree>) => {
      for (const item of list) {
        out.push(item.id);
        walk(item.children ?? []);
      }
    };
    walk(items());
    return out;
  };
  return (
    <View class="flex-col border-t border-border" style={{ height: 160 }}>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] text-fg-secondary">Query Plan</Text>
      </View>
      <Tree
        class="flex-1"
        items={items()}
        expanded={allKeys().filter((k) => !collapsed().has(k))}
        onExpandedChange={(e) => collapsed.set(new Set(allKeys().filter((k) => !e.expanded.includes(k))))}
        renderItem={(row) => {
          const params = nodes()[Number(row.id)]?.params ?? "";
          return (
            <View class="flex-row items-center gap-2" style={{ paddingLeft: 4 + 12 * row.depth, height: metrics.row }}>
              {row.folder ? <Chevron open={!collapsed().has(row.id)} /> : <View class="w-[10px]" />}
              <Text class="text-[12px] text-fg truncate" style={{ maxWidth: 160 }}>
                {row.label}
              </Text>
              <If when={row.id !== "statement"}>
                <Text class="flex-1 text-[11px] text-fg-secondary truncate">{params}</Text>
              </If>
            </View>
          );
        }}
        accessibilityLabel="Query plan"
      />
    </View>
  );
}

/** The query editor and the run's outcomes, for the selected data source. */
function QueryBox() {
  const target = () => selectedTarget();
  const sourceName = () => {
    const source = sources().find((s) => s.id === splitTarget(target() ?? "").id);
    return source ? source.name : "";
  };
  return (
    <If when={!!target()}>
      <View class="gap-1 border-t border-border pt-1">
        <View class="flex-row items-center gap-2 px-2">
          <Text class="flex-1 text-[11px] text-fg-secondary truncate">{sourceName()}</Text>
          <If
            when={running()}
            else={
              <Button
                disabled={!query().trim()}
                onPress={() => void runQuery()}
                class="h-6 rounded-md bg-bg-button-primary px-2 text-[11px] text-fg-button-primary hover:bg-bg-button-primary-hover disabled:bg-bg-control disabled:text-fg-secondary"
              >
                Run
              </Button>
            }
          >
            <Button accessibilityLabel="Stop" onPress={stopQuery} class="h-6 rounded-md bg-bg-control px-2">
              <Text class="text-[11px] text-danger">Stop</Text>
            </Button>
          </If>
        </View>
        <Input
          value={query()}
          multiline
          ref={(r) => {
            queryField = r;
            queryFieldReady.set(!!r);
          }}
          placeholder="SQL statement"
          onChange={(e) => query.set(e.value)}
          class="bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
          style={{ height: 52 }}
        />
        <If when={!!failure()}>
          <Text class="px-2 text-[11px] text-danger">{failure()}</Text>
        </If>
        <Each of={outcomes()} key={(_, i) => String(i)}>
          {(outcome, i) => <OutcomeLine outcome={outcome()} index={i()} />}
        </Each>
        <If when={!!gridOutcome()}>
          <View class="border-t border-border" style={{ height: 180 }}>
            <Grid result={gridOutcome()!} />
          </View>
        </If>
        <If when={!!plan()}>
          <PlanView />
        </If>
      </View>
    </If>
  );
}

/** One table's rows: the reference opens this as a table editor input. */
function TablePageView() {
  const ref = page();
  const data = pageData();
  if (!ref) return <View class="flex-1" />;
  const shown = data ? data.result.rows.length : 0;
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button onPress={closePage} class="h-6 rounded-md bg-bg-control px-2">
          <Text class="text-[11px] text-fg">Back</Text>
        </Button>
        <Text class="flex-1 text-[12px] font-semibold text-fg truncate">{ref.table}</Text>
        <Button disabled={ref.offset === 0} onPress={() => turnPage(-1)} class="h-6 rounded-md bg-bg-control px-2">
          <Text class="text-[11px] text-fg">Prev</Text>
        </Button>
        <Text class="text-[11px] text-fg-secondary">{`${ref.offset + 1}${shown ? `–${ref.offset + shown}` : ""}`}</Text>
        <Button disabled={!data?.result.hasMore} onPress={() => turnPage(1)} class="h-6 rounded-md bg-bg-control px-2">
          <Text class="text-[11px] text-fg">Next</Text>
        </Button>
      </View>
      <If when={!!pageError()}>
        <View class="p-2">
          <Text class="text-[11px] text-danger">{pageError()}</Text>
        </View>
      </If>
      <If
        when={!!data}
        else={
          <View class="flex-1 items-center justify-center">
            <Text class="text-[13px] text-fg-muted">Loading…</Text>
          </View>
        }
      >
        <Grid result={data!.result} />
      </If>
    </View>
  );
}

/** The header's "+" menu, as the reference's `newMenu` (treeMenu.ts:120-131) reduced to what this shell has. */
function showNewMenu(at: { x: number; y: number }) {
  type Choice = "queryConsole" | "newSource";
  void showContextMenu<Choice>({
    x: at.x,
    y: at.y,
    items: [
      { value: "queryConsole", label: "Query Console" },
      { kind: "separator" },
      { value: "newSource", label: "Data Source" },
    ],
  }).then((picked) => {
    if (picked === "queryConsole") void openQueryConsole();
    else if (picked === "newSource") void import("../ui/dataSourceDialog").then((m) => m.openNewDataSourceDialog());
  });
}

function DatabasePanel() {
  effect(() => {
    void refresh();
    const off = onEvent("dbSourcesChanged", () => void refresh());
    // Leaving the panel must stop what it started: an in-flight query would keep
    // running, and the open table page holds a cursor on the server.
    return () => {
      off();
      stopQuery();
      cancelPage();
      releaseOpenPage();
    };
  });
  // The Query Console action asks for the field's focus; the panel may have just
  // mounted, so this waits until the ref exists and clears itself after one go.
  effect(() => {
    if (!focusQuery() || !queryFieldReady() || !queryField) return;
    queryField.focus();
    focusQuery.set(false);
  });
  const activeConnected = () => {
    const target = selectedTarget();
    return !!target && [...connected()].some((t) => splitTarget(t).id === splitTarget(target).id);
  };
  return (
    <View class="flex-1">
      <If
        when={!!page()}
        else={
          <View class="flex-1">
            <View class="flex-row items-center gap-0.5 px-2 py-0.5" style={{ minHeight: 32 }}>
              <View
                role="button"
                accessibilityLabel="New"
                onPress={(e) => showNewMenu(e.pagePosition)}
                tooltip={
                  <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
                    <Text class="text-[11px] text-fg-secondary">New</Text>
                  </Tooltip>
                }
                class="flex-row items-center justify-center rounded-md hover:bg-bg-hover"
                style={{ height: 20, minWidth: 20 }}
              >
                <Text class="text-[13px] text-fg">+</Text>
              </View>
              <Button
                onPress={() => void refresh()}
                class="rounded-sm hover:bg-bg-hover px-[3px]"
                style={{ height: 20 }}
              >
                <Text class="text-[12px] font-medium text-fg">Refresh</Text>
              </Button>
              <Button
                disabled={!activeConnected()}
                onPress={() => void disconnect()}
                class="rounded-sm hover:bg-bg-hover px-[3px] disabled:opacity-40"
                style={{ height: 20 }}
              >
                <Text class="text-[12px] font-medium text-fg">Disconnect</Text>
              </Button>
              <View class="flex-1" />
              <If when={!!failure()}>
                <Text class="text-[11px] text-danger truncate">{failure()}</Text>
              </If>
            </View>
            <DatabaseTree />
            <QueryBox />
          </View>
        }
      >
        <TablePageView />
      </If>
    </View>
  );
}

/**
 * Query Console (Cmd+Shift+L): picks the data source the way the reference's
 * `db.openConsole` does (the selected node's, else the only source), leaves the
 * table page when it is open, and puts the caret in the SQL field.
 *
 * Returns the target it focused, or null when no source is available.
 */
export async function openQueryConsole(): Promise<string | null> {
  if (!loaded()) await refresh();
  const target = selectedTarget() ?? (sources().length === 1 ? sources()[0]!.id : null);
  if (!target) return null;
  page.set(null);
  focusQuery.set(true);
  return target;
}

export const panel: Panel = {
  id: "database",
  render: () => <DatabasePanel />,
};
