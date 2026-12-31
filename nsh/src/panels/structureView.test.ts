/** The Structure view's pure helpers: sorting, view filters and narrow-down. */
import { expect, test } from "nsh/test";
import {
  applyViewFilter,
  hasFields,
  hasVisibility,
  narrowOutline,
  sortOutline,
  visibilityRank,
  type OutlineItem,
} from "./structureView";

const at = (line: number) => ({ line, col: 0 });
const range = (line: number) => ({ start: at(line), end: at(line) });

function item(
  name: string,
  kind: string,
  children: OutlineItem[] = [],
  visibility?: OutlineItem["visibility"],
): OutlineItem {
  return {
    name,
    detail: null,
    kind,
    range: range(0),
    selection_range: range(0),
    children,
    ...(visibility ? { visibility } : {}),
  };
}

test("sortOutline name sorts every level, case-insensitively", () => {
  const tree = [item("beta", "method"), item("Alpha", "method", [item("z", "field"), item("a", "field")])];
  const sorted = sortOutline(tree, "name");
  expect(sorted.map((i) => i.name)).toEqual(["Alpha", "beta"]);
  expect(sorted[0]!.children.map((i) => i.name)).toEqual(["a", "z"]);
});

test("sortOutline kind groups the kinds the menu names, names inside a kind", () => {
  const tree = [item("run", "function"), item("Sku", "struct"), item("Zed", "unknown")];
  const sorted = sortOutline(tree, "kind");
  expect(sorted.map((i) => i.name)).toEqual(["Sku", "run", "Zed"]);
});

test("sortOutline visibility ranks public first, unknown counts as public", () => {
  const priv = item("hidden", "method", [], "private");
  const pub = item("open", "method", [], "public");
  const unknown = item("mystery", "method");
  expect(visibilityRank(unknown)).toBe(visibilityRank(pub));
  const sorted = sortOutline([priv, unknown, pub], "visibility");
  expect(sorted.map((i) => i.name)).toEqual(["mystery", "open", "hidden"]);
});

test("sortOutline source keeps the server's order and does not copy", () => {
  const tree = [item("b", "method"), item("a", "method")];
  expect(sortOutline(tree, "source")).toBe(tree);
});

test("applyViewFilter hides fields and non-public symbols together with their members", () => {
  const tree = [
    item("qty", "field", [], "public"),
    item("secret", "field", [], "private"),
    item("run", "method", [item("inner", "method", [], "private")], "public"),
  ];
  const noFields = applyViewFilter(tree, { fields: false, nonPublic: true });
  expect(noFields.map((i) => i.name)).toEqual(["run"]);
  expect(noFields[0]!.children.map((i) => i.name)).toEqual(["inner"]);
  const publicOnly = applyViewFilter(tree, { fields: true, nonPublic: false });
  expect(publicOnly.map((i) => i.name)).toEqual(["qty", "run"]);
  expect(publicOnly[1]!.children).toEqual([]);
});

test("applyViewFilter with everything shown returns the input unchanged", () => {
  const tree = [item("a", "field")];
  expect(applyViewFilter(tree, { fields: true, nonPublic: true })).toBe(tree);
});

test("hasFields and hasVisibility look through children", () => {
  const tree = [item("Inv", "struct", [item("items", "field", [], "private")])];
  expect(hasFields(tree)).toBe(true);
  expect(hasVisibility(tree)).toBe(true);
  expect(hasFields([item("run", "method")])).toBe(false);
  expect(hasVisibility([item("run", "method")])).toBe(false);
});

test("narrowOutline keeps a matching symbol with its children, and ancestors of deeper matches", () => {
  const tree = [
    item("Inventory", "struct", [item("total_value", "method"), item("other", "method")]),
    item("Sku", "struct"),
  ];
  const narrowed = narrowOutline(tree, "total value");
  expect(narrowed.map((i) => i.name)).toEqual(["Inventory"]);
  expect(narrowed[0]!.children.map((i) => i.name)).toEqual(["total_value"]);
});

test("narrowOutline with an empty query returns the input unchanged", () => {
  const tree = [item("a", "method")];
  expect(narrowOutline(tree, "  ")).toBe(tree);
});
