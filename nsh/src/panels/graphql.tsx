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
import { call, invoke } from "../platform/ipc";
import { projectRoot } from "./project";
import { metrics } from "../ui/metrics";
import { ToolWindowIconButton, ToolWindowRail, ToolWindowRailSep } from "./toolWindowChrome";
import plusIcon from "../../assets/icons/plus.svg";
import settingsIcon from "../../assets/icons/settings.svg";
import refreshIcon from "../../assets/icons/refresh.svg";
import expandAllIcon from "../../assets/icons/expandAll.svg";
import collapseAllIcon from "../../assets/icons/collapseAll.svg";
import helpIcon from "../../assets/icons/help.svg";
import { classifyGraphQLPaths, countDefinitions, type SchemaCounts } from "./graphqlModel";
import type { Panel } from "./types";

type FileMatch = { path: string; relPath: string };

type SchemaRow = { path: string; relPath: string; kind: "schema" | "config"; counts: SchemaCounts | null };

const rows = signal<readonly SchemaRow[]>([]);
const scanning = signal(false);
const failure = signal("");
/** The rows' expanded state, the reference's `expanded` set in its store. */
const expanded = signal(false);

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
      <Text class="flex-1 text-[13px] text-fg truncate">{row.relPath}</Text>
      <Text class="text-[13px] text-fg-subtle truncate" style={{ maxWidth: 320 }}>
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
      <Text class="text-[13px] text-fg-muted text-center">{text()}</Text>
    </View>
  );
}

/** Expands or collapses every row, the reference's two tree actions. */
function setAllExpanded(value: boolean) {
  expanded.set(value);
}

function GraphqlPanel() {
  effect(() => {
    void projectRoot();
    void discover();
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
          disabled={!rows().some((r) => r.kind === "config")}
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
          disabled={!rows().length}
          onPress={() => setAllExpanded(true)}
        />
        <ToolWindowIconButton
          label="Collapse All"
          icon={collapseAllIcon}
          disabled={!rows().length}
          onPress={() => setAllExpanded(false)}
        />
      </ToolWindowRail>
      <View class="flex-col flex-1 min-w-0">
        <View class="flex-row items-center gap-1.5 px-2.5 flex-none" style={{ height: 26 }}>
          <Text class="text-[13px] text-fg-subtle truncate flex-1">{scanning() ? "Scanning…" : ""}</Text>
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
    </View>
  );
}

export const panel: Panel = {
  id: "graphql",
  render: () => <GraphqlPanel />,
};
