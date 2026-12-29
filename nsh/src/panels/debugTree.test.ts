/** The Debug Variables tree's pure shape: roots plus lazy children by path. */
import { expect, test } from "nsh/test";
import { childPath, variableId, variableItems } from "./debugTree";
import type { DebugVariable } from "./debugTree";

const v = (name: string, ref = 0): DebugVariable => ({
  name,
  value: `${name}!`,
  typeName: null,
  variablesReference: ref,
});

test("variableItems marks unfetched children expandable, fetched ones nested", () => {
  const loaded = new Map<string, DebugVariable[]>();
  loaded.set("0", [v("b")]);
  const items = variableItems([v("a", 5), v("x", 7)], (p) => loaded.get(p));
  const first = items[0]!;
  expect(first.id).toBe("v:0");
  // `a` has a loaded child `b`, so the row nests it.
  expect(first.children![0]!.id).toBe("v:0/0");
  expect(first.children![0]!.label).toBe("b");
  expect(first.children![0]!.children).toBeUndefined();
  // `x` has children to fetch, so it stays expandable without rows.
  expect(items[1]!.expandable).toBe(true);
  expect(items[1]!.children).toBeUndefined();
});

test("a plain leaf is neither expandable nor nested", () => {
  const items = variableItems([v("n")], () => undefined);
  expect(items[0]!.expandable).toBeUndefined();
  expect(items[0]!.children).toBeUndefined();
});

test("childPath and variableId compose the rows' paths", () => {
  expect(childPath("0", 1)).toBe("0/1");
  expect(variableId(childPath("0", 1))).toBe("v:0/1");
});
