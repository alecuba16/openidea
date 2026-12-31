import { expect, test } from "nsh/test";
import { applySurrounder, surroundersFor } from "./surround";

test("a statement surrounder wraps a multi-line selection as an indented block", () => {
  const all = surroundersFor("java", { lines: true, inline: false });
  const s = all.find((x) => x.description === "if")!;
  const out = applySurrounder(s, "foo();\n\tbar();\n\tbaz();", 0, "\t");
  expect(out).not.toBeNull();
  if (!out) return;
  // $COND$ is undeclared, so it expands to nothing; the old indent is stripped
  // and the body's own tab re-indents the wrapped lines.
  expect(out.text).toBe("if () {\n\tfoo();\n\tbar();\n\tbaz();\n}");
  // The caret is where $END$ was: right after the closing brace.
  expect(out.caret).toBe(out.text.length);
  // The whole-line statement entry, not the expression ones.
  expect(all.every((x) => x.kind === "statement")).toBe(true);
});

test("an expression surrounder wraps a selection inside a line", () => {
  const all = surroundersFor("java", { lines: false, inline: true });
  const s = all.find((x) => x.description === "(expr)")!;
  expect(s.kind).toBe("expression");
  const out = applySurrounder(s, "a + b", 0);
  expect(out).toEqual({ text: "(a + b)", caret: 7 });
});

test("a variable takes its quoted default, an undeclared one nothing", () => {
  const all = surroundersFor("java", { lines: true, inline: false });
  const s = all.find((x) => x.description === "try / catch")!;
  const out = applySurrounder(s, "work();", 0);
  expect(out).not.toBeNull();
  if (!out) return;
  expect(out.text).toBe("try {\n\twork();\n} catch (Exception e) {\n\t\n}");
});

test("$END$ is removed and the caret lands where it was", () => {
  const all = surroundersFor("rust", { lines: true, inline: false });
  const s = all.find((x) => x.description === "if / else")!;
  const out = applySurrounder(s, "x();", 0);
  expect(out).not.toBeNull();
  if (!out) return;
  expect(out.text).not.toContain("$END$");
  // `} else {\n\t$END$\n}`: the caret sits inside the else block.
  expect(out.text.slice(out.caret, out.caret + 1)).toBe("\n");
  expect(out.text.slice(0, out.caret).endsWith("} else {\n\t")).toBe(true);
  // A body without $END$ puts the caret at the end, as the reference appends its final stop.
  const parens = all.find((x) => x.description === "(expr)");
  expect(parens).toBeUndefined();
  const block = all.find((x) => x.description === "{ }")!;
  const noEnd = applySurrounder({ ...block, body: "{\n\t$SELECTION$\n}" }, "y();", 0);
  expect(noEnd?.caret).toBe(noEnd?.text.length);
});

test("a whole single line offers statement and expression entries together", () => {
  const both = surroundersFor("java", { lines: true, inline: true });
  expect(both.some((x) => x.kind === "statement")).toBe(true);
  expect(both.some((x) => x.kind === "expression")).toBe(true);
});

test("an unknown language has no surrounders, and every ported one does", () => {
  expect(surroundersFor("plain", { lines: true, inline: false })).toEqual([]);
  expect(surroundersFor("prolog", { lines: true, inline: false })).toEqual([]);
  for (const lang of [
    "java",
    "kotlin",
    "python",
    "go",
    "zig",
    "rust",
    "typescript",
    "javascript",
    "vue",
    "svelte",
    "c",
    "cpp",
    "csharp",
    "swift",
    "scala",
    "dart",
    "php",
    "objective-c",
  ])
    expect(surroundersFor(lang, { lines: true, inline: false }).length > 0).toBe(true);
});
