/** The Find Usages view's pure helpers: the option-to-flag mapping and the export report. */
import { expect, test } from "nsh/test";
import {
  ALL_ACCESS,
  DEFAULT_OPTIONS,
  exportFileName,
  filterUsageAccess,
  hasImportStatements,
  isImportStatement,
  keepsHandedUsages,
  referenceArgs,
  supportsUsageAccess,
  usagesReportText,
  type Location,
} from "./usagesView";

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

// Safe Delete's View Usages computes the list itself and hands it over, so the
// panel must not search again over it for the file it was computed for.
test("keepsHandedUsages holds only for the file the list was computed for", () => {
  expect(keepsHandedUsages("/p/lib.rs", "/p/lib.rs")).toBe(true);
  expect(keepsHandedUsages("/p/lib.rs", "/p/main.rs")).toBe(false);
  // No handoff, and no focus to match it against, both search for the caret.
  expect(keepsHandedUsages(null, "/p/lib.rs")).toBe(false);
  expect(keepsHandedUsages("/p/lib.rs", null)).toBe(false);
});

// The reference's `filterUsageAccess` (UsageAccessFilter.tsx:101-116): each
// rule of what stays and what the toggles drop.
test("filterUsageAccess keeps unclassified usages and follows the read/write toggles", () => {
  const read = { location: usage("/p/a.rs", 1, 1), access: "read" };
  const write = { location: usage("/p/a.rs", 2, 1), access: "write" };
  const readWrite = { location: usage("/p/a.rs", 3, 1), access: "readWrite" };
  const unknown = { location: usage("/p/a.rs", 4, 1), access: "unknown" };
  const bare = { location: usage("/p/a.rs", 5, 1) };
  const all = [read, write, readWrite, unknown, bare];
  // Everything on: the whole list.
  expect(filterUsageAccess(all, ALL_ACCESS).length).toBe(5);
  // Writes off: only reads, and the ones the rule never drops.
  const noWrite = filterUsageAccess(all, { read: true, write: false, imports: true });
  expect(noWrite).toEqual([read, readWrite, unknown, bare]);
  // Reads off: writes and the never-dropped ones.
  const noRead = filterUsageAccess(all, { read: false, write: true, imports: true });
  expect(noRead).toEqual([write, readWrite, unknown, bare]);
});

test("filterUsageAccess drops import lines only while imports are off, and isImportStatement matches the reference's line shapes", () => {
  const plain = { location: usage("/p/a.py", 1, 1), text: "value = take(x)" };
  const pyImport = { location: usage("/p/a.py", 2, 1), text: "from lib import take" };
  const jsImport = { location: usage("/p/b.ts", 3, 1), text: 'import { take } from "./lib";' };
  const indented = { location: usage("/p/b.ts", 4, 1), text: "    importThing()" };
  expect(isImportStatement(pyImport)).toBe(true);
  expect(isImportStatement(jsImport)).toBe(true);
  expect(isImportStatement(plain)).toBe(false);
  // `import(` and `important` are not import statements: the reference's negative lookahead.
  expect(isImportStatement(indented)).toBe(false);
  const all = [plain, pyImport, jsImport];
  expect(filterUsageAccess(all, { read: true, write: true, imports: false })).toEqual([plain]);
  expect(filterUsageAccess(all, ALL_ACCESS).length).toBe(3);
});

test("supportsUsageAccess and hasImportStatements gate the filter as the reference's toolbar does", () => {
  expect(supportsUsageAccess([{ location: usage("/p/a.rs", 1, 1) }])).toBe(false);
  expect(supportsUsageAccess([{ location: usage("/p/a.rs", 1, 1), access: "unknown" }])).toBe(false);
  expect(supportsUsageAccess([{ location: usage("/p/a.rs", 1, 1), access: "read" }])).toBe(true);
  expect(hasImportStatements([{ location: usage("/p/a.py", 1, 1), text: "from lib import take" }])).toBe(true);
  expect(hasImportStatements([{ location: usage("/p/a.py", 1, 1), text: "take(x)" }])).toBe(false);
});
