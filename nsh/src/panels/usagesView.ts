/**
 * The Find Usages view's pure helpers: the search options the backend's
 * `lsp_references` flags stand for, and the report its export writes.
 */
export type Pos = { line: number; col: number };
export type Range = { start: Pos; end: Pos };

export type Location = {
  /** File path, or the URI itself for a virtual document. */
  path: string;
  range: Range;
  /** Set for non-`file:` targets, e.g. `jdt://contents/…`. */
  uri?: string | null;
};

export type References = {
  locations: Location[];
  /** Why the search may have missed usages, when the server reports it. */
  incomplete: string | null;
};

/** The options the panel's controls own, in the wire shape `lsp_references` takes. */
export type SearchOptions = {
  /** The declaration itself counts as a usage (LSP `context.includeDeclaration`). */
  includeDeclaration: boolean;
  /** Also search project files outside the language server's analysis scope. */
  projectWide: boolean;
  /** Also search the dependencies and the JDK (Java). */
  libraries: boolean;
};

export const DEFAULT_OPTIONS: SearchOptions = { includeDeclaration: false, projectWide: true, libraries: false };

/** The flags the panel sends, checked against the order `lsp_references` takes them. */
export function referenceArgs(options: SearchOptions): {
  includeDeclaration: boolean;
  projectWide: boolean;
  libraries: boolean;
} {
  return {
    includeDeclaration: options.includeDeclaration,
    projectWide: options.projectWide,
    libraries: options.libraries,
  };
}

/** The default file name of an export, from the label the reference gives a tab. */
export function exportFileName(symbol: string, options: SearchOptions): string {
  const scope = options.libraries ? "in Project and Libraries" : options.projectWide ? "in Project Files" : "";
  const label = symbol ? `Usages of '${symbol}' ${scope}`.trim() : "Usages";
  return `${label.replace(/[/\\:*?"<>|]/g, "_")}.txt`;
}

const fileName = (path: string) => path.split("/").pop() ?? path;

/**
 * Whether the panel keeps the list an action handed over for `handed`'s file
 * instead of searching again for the focus: only while that same file is the
 * focused one, so any switch searches its own symbol.
 */
export function keepsHandedUsages(handed: string | null, focusedPath: string | null): boolean {
  return handed !== null && handed === focusedPath;
}

/** The report `exportUsagesToTextFile` writes, as the reference's `usagesReportText`. */
export function usagesReportText(symbol: string, locations: readonly Location[], options: SearchOptions): string {
  const byFile = new Map<string, Location[]>();
  for (const location of locations) {
    const list = byFile.get(location.path);
    if (list) list.push(location);
    else byFile.set(location.path, [location]);
  }
  const note = "The lines' own text is not part of this port's answer";
  const lines = [
    exportFileName(symbol, options).replace(/\.txt$/, ""),
    `Found usages  (${locations.length} ${locations.length === 1 ? "result" : "results"})`,
    `  ${note}`,
  ];
  for (const [path, list] of byFile) {
    const dir = path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
    lines.push(
      `    ${fileName(path)}${dir ? `  ${dir}` : ""}  (${list.length} ${list.length === 1 ? "usage" : "usages"})`,
    );
    for (const u of list) lines.push(`        ${u.range.start.line + 1}:${u.range.start.col + 1}`);
  }
  return `${lines.join("\n")}\n`;
}

/**
 * The access classifications the wire's `References.classified` entries carry
 * (`ReferenceAccess`), and the usage's own line, when the server has it. The
 * panel's `Location` alone cannot answer these, so the filter takes the pair
 * the search result keeps alongside it.
 */
export type UsageAccess = {
  location: Location;
  access?: "read" | "write" | "readWrite" | "unknown" | null;
  /** The usage's line text, when the search result carried it. */
  text?: string | null;
};

export type UsageAccessOptions = { read: boolean; write: boolean; imports: boolean };
export const ALL_ACCESS: UsageAccessOptions = { read: true, write: true, imports: true };

/** A usage on a line that begins an import statement, the reference's `IMPORT_LINE`. */
const IMPORT_LINE = /^\s*(?:import(?![\w$])|from\b.*\bimport\b)/;
export const isImportStatement = (u: UsageAccess) => !!u.text && IMPORT_LINE.test(u.text);

/**
 * The reference's `filterUsageAccess` (`UsageAccessFilter.tsx:101-116`): a
 * usage with no classification stays (never infer access from a name), an
 * import line stays only while imports are shown, and a classified one follows
 * its read/write toggles. The file-set half is not ported: `inFileSet` needs
 * the roots the backend never sends this client, so the panel shows every file.
 */
export function filterUsageAccess(items: readonly UsageAccess[], options: UsageAccessOptions): UsageAccess[] {
  return items.filter((u) => {
    if (isImportStatement(u) && !options.imports) return false;
    if (!u.access || u.access === "unknown" || u.access === "readWrite") return true;
    return u.access === "read" ? options.read : options.write;
  });
}

/** The filter can show at all once any usage is classified or an import, the reference's own gates. */
export const supportsUsageAccess = (items: readonly UsageAccess[]) =>
  items.some((u) => !!u.access && u.access !== "unknown");
export const hasImportStatements = (items: readonly UsageAccess[]) => items.some(isImportStatement);
