/** The Inspection Results tree's pure shape: the reference's severity > inspection > file > problem. */
import { expect, test } from "nsh/test";
import { inspectionItems, inspectionNodes, initiallyExpanded, kindOf, severityKey } from "./inspectionTree";
import type { Diagnostic, InspectedFile } from "./inspectionTree";

const at = (line: number, col: number) => ({ line, col });
const range = (line: number) => ({ start: at(line, 0), end: at(line, 0) });

function d(
  severity: Diagnostic["severity"],
  message: string,
  source: string | null = "rust-analyzer",
  code: string | null = null,
): Diagnostic {
  return { range: range(1), severity, message, source, code };
}

function file(path: string, diagnostics: Diagnostic[]): InspectedFile {
  return { path, relPath: path, diagnostics };
}

test("severityKey folds hint into info, as the reference does", () => {
  expect(severityKey(d("hint", "x"))).toBe("info");
  expect(severityKey(d("info", "x"))).toBe("info");
  expect(severityKey(d("warning", "x"))).toBe("warning");
});

test("kindOf names the check: source, or source(code)", () => {
  expect(kindOf(d("error", "x", "eslint", "no-unused-vars"))).toBe("eslint(no-unused-vars)");
  expect(kindOf(d("error", "x", null))).toBe("Language server");
});

test("inspectionNodes nests severity > inspection > file > problem", () => {
  const nodes = inspectionNodes([
    file("/a/lib.rs", [d("error", "missing field", "rust-analyzer", "E0382")]),
    file("/a/main.rs", [d("error", "missing field", "rust-analyzer", "E0382")]),
  ]);
  expect(nodes.map((n) => n.kind)).toEqual(["severity"]);
  expect(nodes[0]!.severity).toBe("error");
  expect(nodes[0]!.count).toBe(2);
  const inspection = nodes[0]!.children[0]!;
  expect(inspection.kind).toBe("inspection");
  expect(inspection.label).toBe("rust-analyzer(E0382)");
  expect(inspection.children.map((f) => f.label)).toEqual(["lib.rs", "main.rs"]);
  expect(inspection.children[0]!.children[0]!.d!.message).toBe("missing field");
  // A warning rides in the info-free warning group of its own.
  const warnings = inspectionNodes([file("/a/lib.rs", [d("warning", "unused var")])]);
  expect(warnings[0]!.severity).toBe("warning");
});

test("inspectionItems maps nodes to tree items with nested children", () => {
  const items = inspectionItems(inspectionNodes([file("/a/lib.rs", [d("error", "boom")])]));
  expect(items[0]!.children![0]!.children![0]!.children).toHaveLength(1);
  expect(items[0]!.children![0]!.children![0]!.children![0]!.label).toBe("boom");
});

test("initiallyExpanded opens severity and inspection levels, files stay closed", () => {
  const nodes = inspectionNodes([file("/a/lib.rs", [d("error", "boom")])]);
  const ids = initiallyExpanded(nodes);
  expect(ids).toContain(nodes[0]!.id);
  expect(ids).toContain(nodes[0]!.children[0]!.id);
  expect(ids).not.toContain(nodes[0]!.children[0]!.children[0]!.id);
});
