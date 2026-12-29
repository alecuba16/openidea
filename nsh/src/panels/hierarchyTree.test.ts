/** The hierarchy tree's pure helpers: keys, navigation targets and row flattening. */
import { expect, test } from "nsh/test";
import {
  CALLABLE_KINDS,
  enclosingDeclaration,
  expandable,
  methodRoot,
  hierarchyItems,
  hierarchyRows,
  idOf,
  itemKey,
  targetOf,
  type OutlineItem,
} from "./hierarchyTree";
import type { HierarchyItem } from "./hierarchy";

const at = (line: number, col: number) => ({ line, col });
const range = (line: number, col: number) => ({ start: at(line, col), end: at(line, col) });

function item(
  name: string,
  path: string,
  line: number,
  fromRanges: Array<{ start: { line: number; col: number }; end: { line: number; col: number } }> = [],
): HierarchyItem {
  return {
    name,
    kind: "function",
    detail: null,
    path,
    range: range(line, 0),
    selectionRange: range(line, 3),
    fromRanges,
  };
}

test("itemKey names the same symbol the same on every branch", () => {
  expect(itemKey(item("take", "/a/lib.rs", 60))).toBe(itemKey(item("take", "/a/lib.rs", 60)));
  expect(itemKey(item("take", "/a/lib.rs", 60))).not.toBe(itemKey(item("take", "/a/lib.rs", 70)));
});

test("idOf chains the parent, so one symbol on two branches stays two nodes", () => {
  const it = item("take", "/a/lib.rs", 60);
  expect(idOf("root", it)).toBe(`root/${itemKey(it)}`);
  expect(idOf("root", it)).not.toBe(idOf("root/x", it));
});

test("targetOf lands on the first call site of an incoming call, else the identifier", () => {
  const caller = item("total_value", "/a/lib.rs", 20, [range(31, 8), range(44, 12)]);
  expect(targetOf("call", "incoming", caller)).toEqual(at(31, 8));
  expect(targetOf("call", "outgoing", caller)).toEqual(at(20, 3));
  expect(targetOf("type", "incoming", caller)).toEqual(at(20, 3));
});

test("hierarchyRows flattens the expanded levels with depth and leaf marks", () => {
  const root = item("take", "/a/lib.rs", 60);
  const caller = item("total_value", "/a/lib.rs", 20);
  const grand = item("main", "/a/main.rs", 3);
  const children = new Map([
    ["root", [caller]],
    [`root/${itemKey(caller)}`, [grand]],
  ]);
  const rows = hierarchyRows(
    { id: "root", item: root, ancestors: [itemKey(root)] },
    children,
    new Set(),
    "call",
    "incoming",
  );
  expect(rows.map((r) => [r.depth, r.item.name, r.kind])).toEqual([
    [0, "take", "node"],
    [1, "total_value", "node"],
    [2, "main", "leaf"],
  ]);
});

test("hierarchyRows keeps a collapsed node's children out and its arrow on", () => {
  const root = item("take", "/a/lib.rs", 60);
  const caller = item("total_value", "/a/lib.rs", 20);
  const grand = item("main", "/a/main.rs", 3);
  const callerId = `root/${itemKey(caller)}`;
  const children = new Map([
    ["root", [caller]],
    [callerId, [grand]],
  ]);
  const rows = hierarchyRows(
    { id: "root", item: root, ancestors: [itemKey(root)] },
    children,
    new Set([callerId]),
    "call",
    "incoming",
  );
  expect(rows.map((r) => r.item.name)).toEqual(["take", "total_value"]);
  expect(rows[1]!.kind).toBe("node");
});

test("hierarchyRows shows an empty loaded level as a leaf with no expand arrow", () => {
  const root = item("take", "/a/lib.rs", 60);
  const rows = hierarchyRows(
    { id: "root", item: root, ancestors: [itemKey(root)] },
    new Map([["root", []]]),
    new Set(),
    "call",
    "outgoing",
  );
  expect(rows).toHaveLength(1);
  expect(rows[0]!.kind).toBe("leaf");
});

test("hierarchyRows marks a node repeating an ancestor recursive and keeps it a leaf", () => {
  const root = item("main", "/a/main.rs", 3);
  const mid = item("run", "/a/main.rs", 10);
  const again = item("main", "/a/main.rs", 3);
  const children = new Map([
    ["root", [mid]],
    [`root/${itemKey(mid)}`, [again]],
  ]);
  const rows = hierarchyRows(
    { id: "root", item: root, ancestors: [itemKey(root)] },
    children,
    new Set(),
    "call",
    "outgoing",
  );
  const last = rows[rows.length - 1]!;
  expect(last.recursion).toBe(true);
  expect(last.kind).toBe("leaf");
  expect(rows).toHaveLength(3);
});

const outline = (name: string, kind: string, from: number, to: number, children: OutlineItem[] = []): OutlineItem => ({
  name,
  kind,
  detail: null,
  range: { start: at(from, 0), end: at(to, 0) },
  selection_range: { start: at(from, 4), end: at(from, 8) },
  children,
});

test("enclosingDeclaration finds the innermost callable containing the position", () => {
  const items = [
    outline("Inventory", "struct", 10, 100, [outline("take", "method", 74, 82), outline("get", "method", 84, 86)]),
    outline("format_price", "function", 110, 112),
  ];
  // Inside `take`'s body: `take`, not `Inventory`.
  expect(enclosingDeclaration(items, at(78, 9), CALLABLE_KINDS)?.name).toBe("take");
  // Inside `Inventory` but outside any method: the struct itself, no callable.
  expect(enclosingDeclaration(items, at(70, 2), CALLABLE_KINDS)).toBe(null);
  // A type hierarchy asks for the struct.
  expect(enclosingDeclaration(items, at(78, 9), new Set(["struct"]))?.name).toBe("Inventory");
  // Outside everything: nothing.
  expect(enclosingDeclaration(items, at(105, 0), CALLABLE_KINDS)).toBe(null);
});

test("methodRoot is the type declaring the method at the caret", () => {
  const items = [
    outline("Inventory", "struct", 10, 100, [outline("take", "method", 74, 82), outline("get", "method", 84, 86)]),
    outline("format_price", "function", 110, 112),
  ];
  // Inside `take`'s body: the root is Inventory, the method `take`.
  expect(methodRoot(items, at(78, 9))).toEqual({
    name: "Inventory",
    pos: at(10, 4),
    method: "take",
    inMethod: at(74, 4),
  });
  // Inside the struct but outside its methods: no method to root on.
  expect(methodRoot(items, at(70, 2))).toBe(null);
  // A method with no outline type around it still roots on the method's own
  // position, which the server resolves the declaring type from.
  const impl = [outline("impl Item", "variable", 60, 110, [outline("total_value", "method", 100, 103)])];
  expect(methodRoot(impl, at(101, 8))).toMatchObject({ name: "total_value", inMethod: at(100, 4) });
});

// The Tree's items: the same levels `hierarchyRows` flattens, nested.
test("hierarchyItems nests the loaded levels under the root", () => {
  const root = item("take", "/a/lib.rs", 60);
  const caller = item("total_value", "/a/lib.rs", 20);
  const grand = item("main", "/a/main.rs", 3);
  const callerId = `root/${itemKey(caller)}`;
  const children = new Map([
    ["root", [caller]],
    [callerId, [grand]],
  ]);
  expect(
    hierarchyItems({ id: "root", item: root, ancestors: [itemKey(root)] }, children, new Set(), new Set()),
  ).toEqual([
    {
      id: "root",
      label: "take",
      children: [
        {
          id: callerId,
          label: "total_value",
          children: [{ id: `${callerId}/${itemKey(grand)}`, label: "main", expandable: true }],
        },
      ],
    },
  ]);
});

// A level the backend has not answered yet must still offer its arrow.
test("hierarchyItems marks an unloaded level expandable and a loaded empty one a leaf", () => {
  const root = item("take", "/a/lib.rs", 60);
  const loaded = new Map([["root", []]]);
  expect(
    hierarchyItems({ id: "root", item: root, ancestors: [itemKey(root)] }, new Map(), new Set(), new Set()),
  ).toEqual([{ id: "root", label: "take", expandable: true }]);
  expect(hierarchyItems({ id: "root", item: root, ancestors: [itemKey(root)] }, loaded, new Set(), new Set())).toEqual([
    { id: "root", label: "take" },
  ]);
});

// A failed level shows no arrow, as the reference's failed rows do.
test("expandable stays false for a failed level and true for an unloaded one", () => {
  expect(expandable(new Map(), new Set(), "root")).toBe(true);
  expect(expandable(new Map(), new Set(["root"]), "root")).toBe(false);
  expect(expandable(new Map([["root", []]]), new Set(), "root")).toBe(false);
  expect(expandable(new Map([["root", [item("x", "/a/a.rs", 1)]]]), new Set(), "root")).toBe(true);
});

// A collapsed node keeps its loaded level out of the items, as the Tree shows it.
test("hierarchyItems keeps a collapsed node's level out and its arrow on", () => {
  const root = item("take", "/a/lib.rs", 60);
  const caller = item("total_value", "/a/lib.rs", 20);
  const children = new Map([["root", [caller]]]);
  expect(
    hierarchyItems({ id: "root", item: root, ancestors: [itemKey(root)] }, children, new Set(), new Set(["root"])),
  ).toEqual([{ id: "root", label: "take", expandable: true }]);
});

// A recursion repeat keeps its place but never expands, as the reference marks it.
test("hierarchyItems nests a recursion repeat as a plain leaf", () => {
  const root = item("main", "/a/main.rs", 3);
  const mid = item("run", "/a/main.rs", 10);
  const midId = `root/${itemKey(mid)}`;
  const children = new Map([
    ["root", [mid]],
    [midId, [root]],
  ]);
  const items = hierarchyItems({ id: "root", item: root, ancestors: [itemKey(root)] }, children, new Set(), new Set());
  const repeat = items[0]!.children![0]!.children![0]!;
  expect(repeat.id).toBe(`${midId}/${itemKey(root)}`);
  expect("expandable" in repeat).toBe(false);
  expect(repeat.children).toBeUndefined();
});
