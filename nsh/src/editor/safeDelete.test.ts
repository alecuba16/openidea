import { expect, test } from "nsh/test";
import { deletionRange, outlineItemAt, usagesOutside } from "./safeDelete";
import type { OutlineItem, Pos, Range } from "../panels/structureView";

/** Removes `deletionRange` of the `needle` span from `text`. */
function cut(text: string, needle: string, comments?: { line: string | null; block: [string, string] | null }) {
  const from = text.indexOf(needle);
  const range = deletionRange(text, from, from + needle.length, comments);
  return range && text.slice(0, range.from) + text.slice(range.to);
}

const pos = (line: number, col: number): Pos => ({ line, col });
const range = (startLine: number, startCol: number, endLine: number, endCol: number): Range => ({
  start: pos(startLine, startCol),
  end: pos(endLine, endCol),
});

function item(
  name: string,
  decl: { start: number; end: number; nameAt: number; nameEnd: number },
  children: OutlineItem[] = [],
): OutlineItem {
  const lineOf = (offset: number): Pos => pos(0, offset);
  return {
    name,
    detail: null,
    kind: "function",
    range: { start: lineOf(decl.start), end: lineOf(decl.end) },
    selection_range: { start: lineOf(decl.nameAt), end: lineOf(decl.nameEnd) },
    children,
  };
}

test("removes whole lines plus the trailing blank line and the comments above", () => {
  expect(cut("fn a() {}\n\nfn unused() {}\n\nfn b() {}\n", "fn unused() {}")).toBe("fn a() {}\n\nfn b() {}\n");
  const docComment = "fn a() {}\n\n/**\n * Docs.\n */\n#[inline]\nfn unused() {}\n\nfn b() {}\n";
  expect(cut(docComment, "fn unused() {}")).toBe("fn a() {}\n\nfn b() {}\n");
});

test("an indented declaration keeps its block's shape", () => {
  const java = "class A {\n  // keep\n\n  /// doc\n  @Deprecated\n  void unused() {}\n\n  void b() {}\n}\n";
  expect(cut(java, "void unused() {}")).toBe("class A {\n  // keep\n\n  void b() {}\n}\n");
});

test("takes the blank line above when the declaration ends its block", () => {
  expect(cut("fn f() {\n    a();\n\n    let x = 1;\n}\n", "let x = 1;")).toBe("fn f() {\n    a();\n}\n");
});

test("the first declaration in a file and the last line of the document", () => {
  expect(cut("fn unused() {}\n\nfn a() {}\n", "fn unused() {}")).toBe("fn a() {}\n");
  expect(cut("fn a() {}\n\nfn unused() {}", "fn unused() {}")).toBe("fn a() {}");
  expect(cut("fn a() {}\nfn unused() {}", "fn unused() {}")).toBe("fn a() {}");
});

test("uses the language's comment syntax", () => {
  const py = "import x\n\n# helper\n@cache\ndef unused():\n    pass\n\ndef b():\n    pass\n";
  expect(cut(py, "def unused():\n    pass", { line: "#", block: null })).toBe("import x\n\ndef b():\n    pass\n");
});

test("accepts a trailing separator or comment but refuses shared lines", () => {
  expect(cut("let a = 1;\nlet b = 2; // note\nlet c = 3;\n", "let b = 2")).toBe("let a = 1;\nlet c = 3;\n");
  expect(cut("struct S {\n    a: i32,\n    b: i32,\n}\n", "a: i32")).toBe("struct S {\n    b: i32,\n}\n");
  expect(cut("let a = 1; let b = 2;\n", "let b = 2;")).toBeNull();
  expect(cut("f(a, b);\n", "a")).toBeNull();
});

test("outlineItemAt finds the innermost item whose name contains the position", () => {
  const m = item("m", { start: 8, end: 19, nameAt: 11, nameEnd: 12 });
  const s = item("S", { start: 0, end: 21, nameAt: 5, nameEnd: 6 }, [m]);
  const at = (col: number) => pos(0, col);
  expect(outlineItemAt([s], at(11))).toBe(m);
  expect(outlineItemAt([s], at(5))).toBe(s);
  expect(outlineItemAt([s], at(20))).toBeNull();
});

test("usagesOutside keeps only the references deleting the declaration would break", () => {
  const decl = range(0, 0, 3, 1);
  const locations = [
    { path: "/a.rs", range: range(1, 0, 1, 4) },
    { path: "/b.rs", range: range(0, 2, 0, 6) },
  ];
  expect(usagesOutside(locations, "/a.rs", decl)).toEqual([{ path: "/b.rs", range: range(0, 2, 0, 6) }]);
  expect(usagesOutside([...locations, { path: "/a.rs", range: range(5, 0, 5, 4) }], "/a.rs", decl)).toHaveLength(2);
});
