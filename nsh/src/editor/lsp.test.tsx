import { expect, test } from "nsh/test";
import {
  applyDiagnosticsEvent,
  fileDiagnostics,
  problemsAt,
  signatureParts,
  sliceRange,
  toEditorCompletionItem,
  toEditorDiagnostic,
  toSignatureView,
} from "./lsp";

// Pure mappings and the diagnostics merge, tested without a server: everything
// else in lsp.ts is one backend command wrapped in a promise.

test("a backend diagnostic maps to the editor's shape", () => {
  const mapped = toEditorDiagnostic({
    range: { start: { line: 3, col: 7 }, end: { line: 3, col: 12 } },
    severity: "warning",
    message: "unused variable",
    source: "rust-analyzer",
    code: "E0308",
    unnecessary: true,
    deprecated: false,
  });
  expect(mapped).toEqual({
    range: { start: { line: 3, column: 7 }, end: { line: 3, column: 12 } },
    severity: "warning",
    message: "unused variable",
    source: "rust-analyzer",
    code: "E0308",
    tags: ["unnecessary"],
  });
});

test("a diagnostic without flags carries no tags key", () => {
  const mapped = toEditorDiagnostic({
    range: { start: { line: 0, col: 0 }, end: { line: 0, col: 1 } },
    severity: "error",
    message: "boom",
    source: null,
    code: null,
  });
  expect(mapped.tags).toBeUndefined();
  expect(mapped.severity).toBe("error");
});

test("diagnostics merge per file and source, deduped, worst severity first", () => {
  applyDiagnosticsEvent({
    type: "diagnostics",
    path: "/a.rs",
    source: "rust-analyzer",
    items: [
      {
        range: { start: { line: 1, col: 0 }, end: { line: 1, col: 4 } },
        severity: "warning",
        message: "w",
        source: "rust-analyzer",
        code: null,
      },
    ],
  });
  applyDiagnosticsEvent({
    type: "diagnostics",
    path: "/a.rs",
    source: "clippy",
    items: [
      {
        // Same place and message as rust-analyzer's: deduped away.
        range: { start: { line: 1, col: 0 }, end: { line: 1, col: 4 } },
        severity: "warning",
        message: "w",
        source: "clippy",
        code: null,
      },
      {
        range: { start: { line: 9, col: 2 }, end: { line: 9, col: 5 } },
        severity: "error",
        message: "e",
        source: "clippy",
        code: null,
      },
    ],
  });
  applyDiagnosticsEvent({
    type: "diagnostics",
    path: "/b.rs",
    source: "rust-analyzer",
    items: [],
  });
  const list = fileDiagnostics(() => "/a.rs")();
  expect(list.length).toBe(2);
  expect(list[0].severity).toBe("error");
  expect(list[0].message).toBe("e");
  expect(list[1].message).toBe("w");
  expect(fileDiagnostics(() => "/b.rs")().length).toBe(0);
  expect(fileDiagnostics(() => "/c.rs")().length).toBe(0);
});

test("an event that is not a diagnostics event changes nothing", () => {
  const before = fileDiagnostics(() => "/a.rs")().length;
  applyDiagnosticsEvent({ type: "other" });
  applyDiagnosticsEvent(null);
  expect(fileDiagnostics(() => "/a.rs")().length).toBe(before);
});

test("problemsAt keeps the diagnostics whose range holds the caret", () => {
  const at = (line: number, column: number) => ({ line, column });
  const list = [
    { range: { start: at(1, 4), end: at(1, 9) }, message: "inside", severity: "error" as const },
    { range: { start: at(2, 0), end: at(2, 3) }, message: "next line", severity: "warning" as const },
  ];
  expect(problemsAt(list, at(1, 5)).map((d) => d.message)).toEqual(["inside"]);
  // Both ends count: an empty range marks the caret sitting right at its edge.
  expect(problemsAt(list, at(1, 4)).map((d) => d.message)).toEqual(["inside"]);
  expect(problemsAt(list, at(1, 9)).map((d) => d.message)).toEqual(["inside"]);
  expect(problemsAt(list, at(1, 10))).toEqual([]);
  expect(problemsAt(list, at(0, 0))).toEqual([]);
});

test("a backend completion item maps to the editor's shape", () => {
  const mapped = toEditorCompletionItem({
    label: "foo",
    labelDetail: "(x: i32)",
    labelDescription: "mod::bar",
    detail: null,
    kind: "function",
    documentation: { kind: "plaintext", value: "does foo" },
    sortText: "1foo",
    filterText: null,
    insertText: "foo(${x})",
    replaceRange: { start: { line: 0, col: 4 }, end: { line: 0, col: 6 } },
  });
  expect(mapped).toEqual({
    label: "foo",
    kind: "function",
    detail: "mod::bar",
    documentation: "does foo",
    insertText: "foo()",
    filterText: null,
    sortText: "1foo",
    range: { start: { line: 0, column: 4 }, end: { line: 0, column: 6 } },
  });
});

test("a markdown documentation stays out of the plain-text field", () => {
  const mapped = toEditorCompletionItem({
    label: "foo",
    labelDetail: null,
    labelDescription: null,
    detail: "fn foo()",
    kind: "function",
    documentation: { kind: "markdown", value: "**foo**" },
    sortText: null,
    filterText: "foo",
    insertText: "foo",
    replaceRange: null,
  });
  expect(mapped.documentation).toBeNull();
  expect(mapped.detail).toBe("fn foo()");
  expect(mapped.range).toBeNull();
  expect(mapped.insertText).toBe("foo");
});

test("sliceRange reads a single-line range in UTF-16 columns", () => {
  expect(
    sliceRange("fn total_value(items: &[i32]) -> i32 {", { start: { line: 0, col: 3 }, end: { line: 0, col: 14 } }),
  ).toBe("total_value");
});

test("sliceRange reads a multi-line range", () => {
  const text = "let a = 1;\nlet total = a;\n";
  expect(sliceRange(text, { start: { line: 1, col: 4 }, end: { line: 1, col: 9 } })).toBe("total");
  expect(sliceRange(text, { start: { line: 0, col: 4 }, end: { line: 2, col: 0 } })).toBe("a = 1;\nlet total = a;\n");
});

test("the active signature's active parameter becomes the view", () => {
  const view = toSignatureView({
    signatures: [
      { label: "old(one: i32)", parameters: [[4, 12] as const] },
      { label: "fn(one: u8, two: u8)", parameters: [[3, 11] as const, [13, 21] as const] },
    ],
    activeSignature: 1,
    activeParameter: 1,
  });
  expect(view).toEqual({ label: "fn(one: u8, two: u8)", activeStart: 13, activeEnd: 21 });
});

test("a signature help with no signature answers null", () => {
  expect(toSignatureView({ signatures: [], activeSignature: 0, activeParameter: 0 })).toBeNull();
});

test("signatureParts cuts the label around the active span", () => {
  expect(signatureParts({ label: "fn(one: u8, two: u8)", activeStart: 3, activeEnd: 10 })).toEqual([
    ["fn(", false],
    ["one: u8", true],
    [", two: u8)", false],
  ]);
});

test("signatureParts falls back to the plain label without a span", () => {
  expect(signatureParts({ label: "fn()", activeStart: -1, activeEnd: -1 })).toEqual([["fn()", false]]);
  expect(signatureParts(null)).toEqual([["", false]]);
});
