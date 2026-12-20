/**
 * The GraphQL tool window, the reference's "Schemas and Project Structure"
 * tab (`src/features/graphql/GraphQLView.tsx`), scoped to what the wire
 * carries: schema discovery over `find_files` and `fs_read_text`, exactly as
 * the reference's `discoverSchemasNow` searches (`.graphql`, `.gql`,
 * `graphqlrc`, `graphql.config`) and reads what it finds.
 *
 * Each schema file shows the definition counts the reference's discovery
 * summary reports, and each graphql-config file its own row, since the
 * config's globs decide which files belong to it. Not ported, deliberately
 * rather than faked: the config parsing that groups files per config and
 * lists its endpoints (a YAML reader is its own surface), the diagnostics the
 * language server reports per file (no graphql server runs over this wire),
 * and the Query Result tab (a query runs from the editor, which this shell's
 * surface does not offer for GraphQL).
 */
import { effect, signal, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { projectRoot } from "./project";
import { metrics } from "../ui/metrics";
import { classifyGraphQLPaths, countDefinitions, type SchemaCounts } from "./graphqlModel";
import type { Panel } from "./types";

type FileMatch = { path: string; relPath: string };

type SchemaRow = { path: string; relPath: string; kind: "schema" | "config"; counts: SchemaCounts | null };

const rows = signal<readonly SchemaRow[]>([]);
const scanning = signal(false);
const failure = signal("");

/** The reference's `FILE_QUERIES`, the searches its discovery joins. */
const QUERIES = [".graphql", ".gql", "graphqlrc", "graphql.config"];
/** The reference's `READ_LIMIT`: files past it are listed without their counts. */
const READ_LIMIT = 500;

async function discover() {
  const root = projectRoot();
  if (!root || scanning()) return;
  scanning.set(true);
  failure.set("");
  try {
    const hits = await Promise.all(
      QUERIES.map((q) => call(invoke<FileMatch[]>("find_files", { query: q, limit: 200 }))),
    );
    const { schemaFiles, configFiles } = classifyGraphQLPaths(hits.flat().map((m) => m.relPath));
    const out: SchemaRow[] = [];
    for (const rel of configFiles) out.push({ path: `${root}/${rel}`, relPath: rel, kind: "config", counts: null });
    for (const [i, rel] of schemaFiles.entries()) {
      const counts = i < READ_LIMIT ? await readCounts(`${root}/${rel}`) : null;
      out.push({ path: `${root}/${rel}`, relPath: rel, kind: "schema", counts });
    }
    rows.set(out.sort((a, b) => a.relPath.localeCompare(b.relPath)));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    scanning.set(false);
  }
}

async function readCounts(path: string): Promise<SchemaCounts | null> {
  try {
    const text = await call(invoke<string>("fs_read_text", { path }));
    return countDefinitions(text);
  } catch {
    return null;
  }
}

function RowView(props: { row: SchemaRow }) {
  const row = props.row;
  const counts = () =>
    row.counts
      ? `${row.counts.types} types, ${row.counts.inputs} inputs, ${row.counts.enums} enums, ${row.counts.directives} directives`
      : "";
  return (
    <View class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover" style={{ height: metrics.row }}>
      <Text
        class={"text-[11px] font-medium " + (row.kind === "config" ? "text-accent" : "text-fg-secondary")}
        style={{ width: 44 }}
      >
        {row.kind === "config" ? "cfg" : "sdl"}
      </Text>
      <Text class="flex-1 text-[12px] text-fg truncate">{row.relPath}</Text>
      <Text class="text-[11px] text-fg-secondary truncate" style={{ maxWidth: 320 }}>
        {counts()}
      </Text>
    </View>
  );
}

function EmptyGraphql() {
  const text = () =>
    failure() ? failure() : scanning() ? "Discovering schemas…" : "No GraphQL schema or config files in the project";
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

function GraphqlPanel() {
  effect(() => {
    void projectRoot();
    void discover();
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Text class="flex-1 text-[11px] text-fg-secondary">
          {rows().length ? `${rows().length} file(s), ${rows().filter((r) => r.kind === "schema").length} schema` : ""}
        </Text>
        {/* The reference's Restart Schema Discovery, its discovery rerun. */}
        <Button
          accessibilityLabel="Restart Schema Discovery"
          disabled={scanning()}
          onPress={() => void discover()}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">{scanning() ? "Scanning…" : "Rediscover"}</Text>
        </Button>
      </View>
      <List
        class="flex-1"
        each={rows()}
        keyExtractor={(row) => row.path}
        estimatedItemSize={metrics.row}
        empty={<EmptyGraphql />}
        accessibilityLabel="Schemas and Project Structure"
      >
        {(row) => <RowView row={row()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "graphql",
  render: () => <GraphqlPanel />,
};
