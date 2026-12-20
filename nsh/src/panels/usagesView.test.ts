/** The Find Usages view's pure helpers: the option-to-flag mapping and the export report. */
import { expect, test } from "nsh/test";
import { DEFAULT_OPTIONS, exportFileName, referenceArgs, usagesReportText, type Location } from "./usagesView";

const at = (line: number, col: number) => ({ line, col });
const range = (line: number, col: number) => ({ start: at(line, col), end: at(line, col) });
const usage = (path: string, line: number, col: number): Location => ({ path, range: range(line, col) });

test("referenceArgs carries each option onto its lsp_references flag", () => {
  expect(referenceArgs(DEFAULT_OPTIONS)).toEqual({
    includeDeclaration: false,
    projectWide: true,
    libraries: false,
  });
  expect(referenceArgs({ includeDeclaration: true, projectWide: false, libraries: true })).toEqual({
    includeDeclaration: true,
    projectWide: false,
    libraries: true,
  });
});

test("exportFileName labels the scope the search ran in; the panel passes no symbol, since lsp_references answers locations only", () => {
  expect(exportFileName("take", DEFAULT_OPTIONS)).toBe("Usages of 'take' in Project Files.txt");
  expect(exportFileName("take", { includeDeclaration: false, projectWide: true, libraries: true })).toBe(
    "Usages of 'take' in Project and Libraries.txt",
  );
  expect(exportFileName("take", { includeDeclaration: false, projectWide: false, libraries: false })).toBe(
    "Usages of 'take'.txt",
  );
  expect(exportFileName("", DEFAULT_OPTIONS)).toBe("Usages.txt");
  expect(exportFileName("a/b", DEFAULT_OPTIONS)).toBe("Usages of 'a_b' in Project Files.txt");
});

test("usagesReportText groups by file with counts and positions", () => {
  const locations = [usage("/p/lib.rs", 30, 8), usage("/p/main.rs", 4, 12), usage("/p/lib.rs", 44, 4)];
  const text = usagesReportText("take", locations, DEFAULT_OPTIONS);
  const lines = text.split("\n");
  expect(lines[0]).toBe("Usages of 'take' in Project Files");
  expect(lines[1]).toBe("Found usages  (3 results)");
  expect(text).toContain("lib.rs  /p  (2 usages)");
  expect(text).toContain("main.rs  /p  (1 usage)");
  expect(text).toContain("31:9");
  expect(text).toContain("45:5");
  expect(text).toContain("5:13");
  expect(text.endsWith("\n")).toBe(true);
});

test("usagesReportText with no symbol is scope-only, the label the panel exports under", () => {
  const text = usagesReportText("", [usage("/p/lib.rs", 30, 8)], DEFAULT_OPTIONS);
  expect(text.split("\n")[0]).toBe("Usages");
});

test("usagesReportText says one result in the singular", () => {
  const text = usagesReportText("Sku", [usage("/p/lib.rs", 9, 4)], DEFAULT_OPTIONS);
  expect(text).toContain("Found usages  (1 result)");
  expect(text).toContain("(1 usage)");
});
