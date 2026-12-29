/**
 * The Database panel's trees, as `buildSchemaTree` and `buildPlanTree` build
 * them: data sources with their lazy children under them, and an EXPLAIN
 * plan rooted in the statement with each operation under its parent.
 */
import { expect, test } from "nsh/test";
import { buildPlanTree, buildSchemaTree } from "./databaseTree";
import type { DataSource, Node, SourceFolder } from "./database";
import type { DbPlanNode } from "./databaseWire";

const source = (id: string, name: string): DataSource => ({
  id,
  name,
  driver: "sqlite",
  database: "main",
  file: `${id}.db`,
});

const sourceOf = (id: string, name: string): DataSource => source(id, name);

test("buildSchemaTree shows folders then ungrouped sources, and hides sources a folder holds", () => {
  const folders: SourceFolder[] = [
    { id: "f2", name: "Zeta", order: 2, sources: ["b"] },
    { id: "f1", name: "Alpha", order: 1, sources: ["a"] },
  ];
  const items = buildSchemaTree({
    folders,
    sources: [sourceOf("a", "In folder"), sourceOf("b", "Also foldered"), sourceOf("c", "Loose")],
    childrenOf: {},
    expanded: new Set(),
  });
  // Folders by order, then ungrouped sources by name; a and b live in folders.
  expect(items.map((i) => i.id)).toEqual(["folder:f1", "folder:f2", "c"]);
  expect(items[0]?.label).toBe("Alpha");
  expect(items[2]?.label).toBe("Loose");
});

test("buildSchemaTree nests a loaded node's children only while it is expanded", () => {
  const child: Node = {
    kind: "database",
    key: "src:main",
    id: "src",
    name: "main",
    current: true,
  };
  const items = buildSchemaTree({
    folders: [],
    sources: [sourceOf("src", "Local DB")],
    childrenOf: { src: { status: "ok", nodes: [child] } },
    expanded: new Set(),
  });
  // Collapsed: a lazy folder, no children.
  expect(items[0]).toEqual({ id: "src", label: "Local DB", expandable: true });
  const open = buildSchemaTree({
    folders: [],
    sources: [sourceOf("src", "Local DB")],
    childrenOf: { src: { status: "ok", nodes: [child] } },
    expanded: new Set(["src"]),
  });
  expect(open[0]?.children?.map((c) => c.id)).toEqual(["src:main"]);
  expect(open[0]?.children?.[0]?.label).toBe("main");
});

test("buildSchemaTree shows an expansion error as its message row", () => {
  const items = buildSchemaTree({
    folders: [],
    sources: [sourceOf("src", "Local DB")],
    childrenOf: { src: { status: "error", message: "offline" } },
    expanded: new Set(["src"]),
  });
  expect(items[0]?.children?.[0]?.id).toBe("src/err");
  expect(items[0]?.children?.[0]?.label).toBe("offline");
  expect(items[0]?.children?.[0]?.disabled).toBe(true);
});

test("buildPlanTree roots the operations in the statement, each under its parent index", () => {
  const plan: DbPlanNode[] = [
    { parent: null, operation: "Hash Join", params: "", properties: [] },
    { parent: 0, operation: "Seq Scan", params: "table: t", properties: [] },
    { parent: 0, operation: "Index Scan", params: "table: u", properties: [] },
    { parent: 2, operation: "Sort", params: "", properties: [] },
  ];
  const items = buildPlanTree("select * from t", plan);
  const [statement, hash, seq, idx, sort] = [
    items[0],
    items[0]?.children?.[0],
    items[0]?.children?.[0]?.children?.[0],
    items[0]?.children?.[0]?.children?.[1],
    items[0]?.children?.[0]?.children?.[1]?.children?.[0],
  ];
  expect(statement?.id).toBe("statement");
  expect(statement?.label).toBe("Select");
  expect(hash?.label).toBe("Hash Join");
  expect(seq?.label).toBe("Seq Scan");
  expect(idx?.label).toBe("Index Scan");
  expect(sort?.label).toBe("Sort");
});

test("buildPlanTree names a statement it cannot read the first word of Statement", () => {
  expect(buildPlanTree("  ", [])[0]?.label).toBe("Statement");
});
