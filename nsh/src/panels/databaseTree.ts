/**
 * The Database panel's two trees, ported from the reference's
 * `DatabaseView.tsx` schema tree and `ResultsView.tsx` Query Plan tab:
 * data sources as a lazy schema tree (a node's children load on expansion),
 * and an EXPLAIN plan as the operation tree IDEA shows, rooted in the
 * statement itself. No view, no ipc: the panel and its tests share these.
 */
import type { TreeItem } from "nsh/base";
import type { DataSource, Node, SourceFolder } from "./database";
import type { DbPlanNode } from "./databaseWire";

type Children = { status: "loading" } | { status: "ok"; nodes: Node[] } | { status: "error"; message: string };

export type SchemaTreeArgs = {
  folders: readonly SourceFolder[];
  sources: readonly DataSource[];
  /** The children loaded so far, by node key. */
  childrenOf: Record<string, Children | undefined>;
  /** The expanded node keys. */
  expanded: ReadonlySet<string>;
  /** The source ids grouped in folders, so they do not also show at the top. */
  groupedSources?: ReadonlySet<string>;
};

/**
 * The schema tree's items, as the reference's `getChildren` builds them: the
 * source folders and ungrouped sources at the top, and an expanded node's
 * loaded children under it; an expansion error shows as its message row.
 */
export function buildSchemaTree(args: SchemaTreeArgs): TreeItem[] {
  const grouped = args.groupedSources ?? new Set(args.folders.flatMap((f) => f.sources));
  const itemOf = (node: Node): TreeItem => {
    const open = args.expanded.has(node.key);
    const children = args.childrenOf[node.key];
    let childItems: TreeItem[] | undefined;
    if (open && children?.status === "ok") childItems = children.nodes.map(itemOf);
    else if (open && children?.status === "error")
      childItems = [{ id: `${node.key}/err`, label: children.message, disabled: true }];
    return {
      id: node.key,
      label: node.kind === "message" ? node.text : labelOf(node),
      ...(childItems ? { children: childItems } : { expandable: expandableOf(node) }),
    };
  };
  const roots: Node[] = [
    ...[...args.folders]
      .sort((a, b) => a.order - b.order || a.name.localeCompare(b.name))
      .map((folder): Node => ({ kind: "sourceFolder", key: `folder:${folder.id}`, folder })),
    ...args.sources
      .filter((s) => !grouped.has(s.id))
      .sort((a, b) => a.name.localeCompare(b.name))
      .map((source): Node => ({ kind: "source", key: source.id, source })),
  ];
  return roots.map(itemOf);
}

/** A node's label, as the reference's tree item titles read. */
function labelOf(node: Node): string {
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
      return FOLDER_LABELS[node.folder];
    case "table":
      return node.table.name;
    case "group":
      return GROUP_LABELS[node.group];
    case "column":
      return node.column.name;
    case "key":
      return node.columns.join(", ");
    case "foreignKey":
      return `${node.fk.schema}.${node.fk.table} → ${node.fk.refSchema}.${node.fk.refTable}`;
    case "index":
      return node.index.name;
    case "trigger":
      return node.trigger.name;
    case "routine":
      return node.routine.name;
    case "sequence":
      return node.sequence.name;
    default:
      return node.text;
  }
}

const FOLDER_LABELS: Record<string, string> = {
  tables: "Tables",
  views: "Views",
  materializedViews: "Materialized Views",
  routines: "Routines",
  sequences: "Sequences",
};

const GROUP_LABELS: Record<string, string> = {
  columns: "Columns",
  keys: "Keys",
  foreignKeys: "Foreign Keys",
  indexes: "Indexes",
  triggers: "Triggers",
};

/** The nodes a user can expand, as the reference's `isExpandable`. */
function expandableOf(node: Node): boolean {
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

/**
 * The EXPLAIN plan's items, as the reference's Query Plan tab builds it: the
 * operations rooted in the statement itself (its first word, `Select`),
 * each operation under the one its `parent` index names, every node expanded.
 */
export function buildPlanTree(statementText: string, plan: readonly DbPlanNode[]): TreeItem[] {
  const kind = /^\s*(\w+)/.exec(statementText)?.[1]?.toLowerCase() ?? "statement";
  const operation = (kind[0] ?? "s").toUpperCase() + kind.slice(1);
  const childrenOfParent = (parent: number | null): TreeItem[] =>
    plan
      .map((node, index): TreeItem | null =>
        node.parent === parent
          ? {
              id: String(index),
              label: node.operation,
              children: childrenOfParent(index),
            }
          : null,
      )
      .filter((item): item is TreeItem => item !== null);
  return [{ id: "statement", label: operation, children: childrenOfParent(null) }];
}
