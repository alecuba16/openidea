/** Next / Previous Method over the document outline, as the reference walks it. */
import { expect, test } from "nsh/test";
import type { OutlineItem } from "../panels/structureView";
import type { HierarchyItem } from "../panels/hierarchy";
import { memberAt, methodSignature, methodStop, methodStops, superMethods, typeDefinesMethod } from "./structureNav";

const item = (name: string, kind: string, line: number, col = 0, children: OutlineItem[] = []): OutlineItem => ({
  name,
  detail: null,
  kind,
  range: { start: { line, col }, end: { line: line + 2, col: 0 } },
  selection_range: { start: { line, col }, end: { line, col: col + name.length } },
  children,
});

const outline: OutlineItem[] = [
  item("Thing", "struct", 0, 6, [
    item("count", "field", 2, 4),
    item("new", "method", 5, 7),
    item("total", "method", 9, 7),
  ]),
  item("helper", "function", 14, 3),
];

test("the stops are the types and methods in document order, without fields", () => {
  expect(methodStops(outline)).toEqual([
    { line: 0, col: 6 },
    { line: 5, col: 7 },
    { line: 9, col: 7 },
    { line: 14, col: 3 },
  ]);
});

test("Next Method lands on the first stop past the caret's line", () => {
  expect(methodStop(outline, { line: 0, col: 0 }, 1)).toEqual({ line: 5, col: 7 });
  expect(methodStop(outline, { line: 6, col: 0 }, 1)).toEqual({ line: 9, col: 7 });
  expect(methodStop(outline, { line: 14, col: 0 }, 1)).toBeNull();
});

test("Previous Method lands on the last stop before the caret, by line then column", () => {
  expect(methodStop(outline, { line: 14, col: 0 }, -1)).toEqual({ line: 9, col: 7 });
  expect(methodStop(outline, { line: 9, col: 8 }, -1)).toEqual({ line: 9, col: 7 });
  expect(methodStop(outline, { line: 9, col: 7 }, -1)).toEqual({ line: 5, col: 7 });
  expect(methodStop(outline, { line: 0, col: 6 }, -1)).toBeNull();
});

test("an outline with nothing to walk to answers null either way", () => {
  expect(methodStops([])).toEqual([]);
  expect(methodStop([], { line: 3, col: 0 }, 1)).toBeNull();
  expect(methodStop([], { line: 3, col: 0 }, -1)).toBeNull();
});

/** Super Method over the type hierarchy's supertypes and the files' outlines. */
const method = (name: string, detail: string | null, line: number, col = 4, to = line + 2): OutlineItem => ({
  ...item(name, "method", line, col),
  detail,
  range: { start: { line, col: 0 }, end: { line: to, col: 1 } },
});

type Range = { start: { line: number; col: number }; end: { line: number; col: number } };
const hier = (name: string, path: string, line: number): HierarchyItem => ({
  name,
  kind: "class",
  detail: null,
  path,
  range: { start: { line, col: 0 }, end: { line: line + 10, col: 1 } } as Range,
  selectionRange: { start: { line, col: 4 }, end: { line, col: 4 + name.length } } as Range,
  fromRanges: [],
});

test("methodSignature reads parameters from the name or from java-analyzer's detail", () => {
  expect(methodSignature("eat(String)")).toBe("eat(String)");
  expect(methodSignature("eat(String) : void")).toBe("eat(String)");
  expect(methodSignature("eat", "(String s): void")).toBe("eat(String)");
  expect(methodSignature("eat", "(String s, int times): void")).toBe("eat(String, int)");
  expect(methodSignature("save", "(Map<String, String> map, int n): void")).toBe("save(Map<String, String>, int)");
  expect(methodSignature("notify")).toBe("notify");
});

test("memberAt finds the innermost method and its type at the caret", () => {
  const wide = (name: string, kind: string, line: number, to: number, children: OutlineItem[] = []): OutlineItem => ({
    name,
    detail: null,
    kind,
    range: { start: { line, col: 0 }, end: { line: to, col: 0 } },
    selection_range: { start: { line, col: 0 }, end: { line, col: name.length } },
    children,
  });
  const nested = [wide("Foo", "class", 0, 30, [wide("Inner", "class", 10, 25, [method("c", null, 12, 0, 14)])])];
  expect(memberAt(nested, { line: 13, col: 2 })).toMatchObject({
    method: { name: "c" },
    type: { name: "Inner" },
  });
  expect(memberAt(nested, { line: 5, col: 0 })).toMatchObject({ method: null, type: { name: "Foo" } });
});

test("Super Method looks for the method in supertypes, level by level", async () => {
  const outlines: Record<string, OutlineItem[]> = {
    "/Base.java": [item("Base", "class", 0, 0, [method("other", null, 2)])],
    "/Root.java": [item("Root", "interface", 0, 0, [method("a", null, 4)])],
  };
  const supers: Record<string, HierarchyItem[]> = {
    "/Foo.java": [hier("Base", "/Base.java", 0)],
    "/Base.java": [hier("Root", "/Root.java", 0)],
  };
  const deps = {
    supertypes: async (path: string) => supers[path] ?? [],
    outline: async (path: string) => outlines[path] ?? [],
  };
  expect(await superMethods("/Foo.java", { line: 0, col: 4 }, "a", deps)).toEqual([
    { path: "/Root.java", range: { start: { line: 4, col: 4 }, end: { line: 4, col: 5 } } },
  ]);
  expect(await superMethods("/Foo.java", { line: 0, col: 4 }, "missing", deps)).toEqual([]);
  // jdtls names methods with their parameters.
  expect(await superMethods("/Foo.java", { line: 0, col: 4 }, "a() : void", deps)).toHaveLength(1);
});

test("a withdrawn supertype level still lets the sibling find the method", async () => {
  const supers: Record<string, HierarchyItem[]> = {
    "/Foo.java": [hier("Left", "/Left.java", 0), hier("Right", "/Right.java", 0)],
    "/Right.java": [hier("Root", "/Root.java", 0)],
  };
  const deps = {
    supertypes: async (path: string) => {
      if (path === "/Left.java") throw new Error("ContentModified");
      return supers[path] ?? [];
    },
    outline: async (path: string) =>
      path === "/Root.java" ? [item("Root", "class", 0, 0, [method("a", null, 4)])] : [],
  };
  expect(await superMethods("/Foo.java", { line: 0, col: 4 }, "a", deps)).toHaveLength(1);
});

test("an overload with another parameter count is not the super method", async () => {
  const deps = {
    supertypes: async () => [hier("Base", "/Base.java", 0)],
    outline: async () => [
      item("Base", "class", 0, 0, [method("notify", "(ServerMetaInfo info): void", 4), method("notify", null, 8)]),
    ],
  };
  const targets = await superMethods("/Foo.java", { line: 0, col: 4 }, "notify()", deps);
  expect(targets.map((t) => t.range.start.line)).toEqual([8]);
});

test("typeDefinesMethod tells a type that lists methods from one whose outline cannot", () => {
  // Thing's outline lists its methods: `total` is there, `save` is not.
  expect(typeDefinesMethod(outline, hier("Thing", "/a/lib.rs", 0), "total")).toBe(true);
  expect(typeDefinesMethod(outline, hier("Thing", "/a/lib.rs", 0), "save")).toBe(false);
  // Rust nests methods under an `impl` block, so the struct lists none: unknown.
  const rust = [item("Item", "struct", 10, 7, [item("sku", "field", 12, 4)])];
  expect(typeDefinesMethod(rust, hier("Item", "/a/lib.rs", 10), "total_value")).toBe(null);
  // No type at that line: unknown.
  expect(typeDefinesMethod(outline, hier("Nope", "/a/lib.rs", 200), "total")).toBe(null);
});
