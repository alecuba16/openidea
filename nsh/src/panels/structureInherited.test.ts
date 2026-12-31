/**
 * The Python inheritance graph and the inherited-member walk: the name maps
 * `pythonGraph` builds, the `exact` base resolution the reference's index
 * answers without imports, and the members the walk collects from a
 * supertype's outline.
 */
import { expect, test } from "nsh/test";
import {
  classAt,
  inheritedMembers,
  pythonGraph,
  pythonSupertypes,
  typesIn,
  type InheritedDeps,
  type PythonClass,
} from "./structureInherited";
import type { OutlineItem, Pos } from "./structureView";

const at = (line: number, col = 0): Pos => ({ line, col });
const range = (line: number, col = 0) => ({ start: at(line, col), end: at(line, col) });

function item(name: string, kind: string, line: number, children: OutlineItem[] = []): OutlineItem {
  return { name, detail: null, kind, range: range(line), selection_range: range(line), children };
}

const cls = (path: string, name: string, line: number, col: number, ...bases: string[]): PythonClass => ({
  path,
  name,
  line,
  col,
  bases,
});

test("pythonGraph indexes classes by name and by path", () => {
  const graph = pythonGraph([
    cls("/proj/a.py", "Base", 0, 6),
    cls("/proj/b.py", "Base", 0, 6),
    cls("/proj/a.py", "Sub", 10, 6, "Base"),
  ]);
  expect(graph.byName.get("Base")?.map((c) => c.path)).toEqual(["/proj/a.py", "/proj/b.py"]);
  expect(graph.byPath.get("/proj/a.py")?.map((c) => c.name)).toEqual(["Base", "Sub"]);
});

test("classAt picks the class on the line, by column when two share it, alone otherwise", () => {
  const graph = pythonGraph([cls("/proj/a.py", "One", 0, 6), cls("/proj/a.py", "Two", 0, 10)]);
  expect(classAt(graph, "/proj/a.py", at(0, 10))?.name).toBe("Two");
  expect(classAt(graph, "/proj/a.py", at(0, 6))?.name).toBe("One");
  // A position with no column match and more than one class on the line stays unresolved.
  expect(classAt(graph, "/proj/a.py", at(0, 3))).toBe(null);
  expect(classAt(graph, "/proj/missing.py", at(0))).toBe(null);
});

test("pythonSupertypes resolves a same-file base first, then a name only one class has", () => {
  const graph = pythonGraph([
    cls("/proj/a.py", "Base", 0, 6),
    cls("/proj/b.py", "Base", 0, 6),
    cls("/proj/a.py", "Sub", 10, 6, "Base"),
    cls("/proj/a.py", "Named", 20, 6, "OnlyOne", "dict"),
    cls("/proj/other.py", "OnlyOne", 0, 6),
  ]);
  // Two classes named Base: the same-file one wins.
  const sameFile = pythonSupertypes(graph, "/proj/a.py", at(10));
  expect(sameFile.map((s) => `${s.name}@${s.path}`)).toEqual(["Base@/proj/a.py"]);
  // A name only one class has resolves from another file, as the reference's fallback.
  const unique = pythonSupertypes(graph, "/proj/a.py", at(20));
  expect(unique.map((s) => `${s.name}@${s.path}`)).toEqual(["OnlyOne@/proj/other.py"]);
  // A base nothing declares (a library class) answers nothing.
  expect(pythonSupertypes(graph, "/proj/a.py", at(0, 3))).toEqual([]);
});

test("inheritedMembers walks the graph's supertypes and hides a nearer declaration", async () => {
  const graph = pythonGraph([
    cls("/proj/a.py", "Sub", 0, 6, "Base"),
    cls("/proj/base.py", "Base", 0, 6, "Root"),
    cls("/proj/root.py", "Root", 0, 6),
  ]);
  const sub = item("Sub", "class", 0, [item("run", "method", 1)]);
  const base = item("Base", "class", 0, [item("run", "method", 1), item("stop", "method", 2)]);
  const root = item("Root", "class", 0, [item("stop", "method", 2), item("close", "method", 3)]);
  const outlines = new Map<string, readonly OutlineItem[]>([
    ["/proj/base.py", [base]],
    ["/proj/root.py", [root]],
  ]);
  const deps: InheritedDeps = {
    supertypes: (path, pos) => Promise.resolve(pythonSupertypes(graph, path, pos)),
    outline: (path) => Promise.resolve([...(outlines.get(path) ?? [])]),
  };
  const members = await inheritedMembers("/proj/a.py", sub, deps);
  // Sub's own `run` hides Base's; Base's `stop` stays and hides Root's, so
  // Root only adds `close`, nearest owner first as the reference walks it.
  expect(members.map((m) => `${m.item.name}↑${m.owner}`)).toEqual(["stop↑Base", "close↑Root"]);
  expect(members[0]?.path).toBe("/proj/base.py");
  expect(members[1]?.path).toBe("/proj/root.py");
});

test("typesIn collects nested types as the reference's walk starts from them", () => {
  const tree = [item("Outer", "class", 0, [item("Inner", "class", 1)])];
  expect(typesIn(tree).map((t) => t.name)).toEqual(["Outer", "Inner"]);
});
